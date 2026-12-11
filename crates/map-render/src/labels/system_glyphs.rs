// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The map's text in the system's fonts (the web's
//! `labels/glyphs/system-glyph-atlas.ts`, the Swift `DynamicGlyphAtlas`):
//! a host that brings its fonts ([`SystemFonts`]) has the tiles' names set
//! with them (`system_glyphs::SystemGlyphSource`), and their pictures drawn
//! into one atlas of one channel when a tile first shows them.
//!
//! A tile's vertices name their glyphs and carry each picture's own texels.
//! Before the tile is uploaded its glyphs are held here and its vertices
//! moved to the pictures' places ([`SystemGlyphAtlas::place`]). A picture
//! the atlas lacks is drawn by the host, turned into a distance field and
//! written to the texture. The tile holds its glyphs until it goes
//! ([`GlyphLease`]): a glyph nothing holds stays where it is, and is given
//! up only when the atlas is full.
//!
//! The pieces of more than one character are numbered in the source's own
//! list (`Numbering::Global`): the parse threads share it, and no prepared
//! tile outlives the process (the disk cache keeps the tiles as served).

use std::sync::{Arc, Mutex};

use system_glyphs::{Numbering, SystemGlyphSource};
use text_layout::glyph_atlas::{GlyphAtlasBook, Hold, Placed};
use text_layout::{TextLayout, distance_field::distance_field, placement};

pub use system_glyphs::{DISTANCE_RANGE, EM_TEXELS, GlyphHost, MARGIN, MAXIMUM_PICTURE_HEIGHT, MAXIMUM_PICTURE_WIDTH};

use super::tile_labels::{LABEL_VERTEX_BYTES, LabelRuns};

/// The side of the atlas's texture, in texels: 16 MB of one channel, made
/// once and never resized. About three thousand pictures of an ideograph
/// fit, more of smaller letters.
pub const ATLAS_SIDE: u32 = 4096;

/// The host's fonts: what measures a piece of text (`GlyphHost`), and
/// draws it. Measured from the parse threads, drawn from the render thread.
pub trait SystemFonts: GlyphHost {
    /// The coverage of a piece drawn white on nothing at the atlas's em
    /// (`system_glyphs::EM_TEXELS`), in the box `measure` gave it: `width`
    /// by `height` bytes, the top row first, the piece's place on the
    /// baseline `left` texels from the box's left edge (so at `-left`) and
    /// `top` texels below its top edge. Fewer bytes draw nothing.
    fn draw(&self, text: &str, bold: bool, left: i32, top: i32, width: u32, height: u32) -> Vec<u8>;
}

/// Where the glyphs of the map's text come from.
#[derive(Clone, Default)]
pub enum GlyphChoice {
    /// The baked atlases of Latin and Cyrillic the host ships
    /// (`TileSettings::label_images`): the same look everywhere.
    #[default]
    Baked,
    /// The host's fonts: every script the system has a font for, as the
    /// system draws it.
    System(Arc<dyn SystemFonts>),
}

impl PartialEq for GlyphChoice {
    fn eq(&self, other: &GlyphChoice) -> bool {
        match (self, other) {
            (GlyphChoice::Baked, GlyphChoice::Baked) => true,
            (GlyphChoice::System(a), GlyphChoice::System(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl std::fmt::Debug for GlyphChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GlyphChoice::Baked => f.write_str("Baked"),
            GlyphChoice::System(fonts) => write!(f, "System({})", fonts.identity()),
        }
    }
}

pub type Source = SystemGlyphSource<Arc<dyn SystemFonts>>;

struct Atlas {
    book: GlyphAtlasBook<u32>,
    /// Whether a glyph found no room was logged: once, then it draws nothing.
    full_warned: bool,
}

/// The atlas of the system's glyphs: its texture, which the label
/// pipelines draw from, and its books. A handle: clones share the atlas.
#[derive(Clone)]
pub struct SystemGlyphAtlas {
    source: Arc<Source>,
    layout: Arc<TextLayout>,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    atlas: Arc<Mutex<Atlas>>,
}

/// A tile's hold of its glyphs, given back when it goes.
pub struct GlyphLease {
    atlas: Arc<Mutex<Atlas>>,
    keys: Vec<u32>,
}

impl Drop for GlyphLease {
    fn drop(&mut self) {
        let mut atlas = self.atlas.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for key in &self.keys {
            atlas.book.release(key);
        }
    }
}

impl SystemGlyphAtlas {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, fonts: Arc<dyn SystemFonts>) -> SystemGlyphAtlas {
        let source = Arc::new(SystemGlyphSource::new(fonts, Numbering::Global));
        let layout = Arc::new(TextLayout::with_source(source.clone()));
        let book = GlyphAtlasBook::new(ATLAS_SIDE);
        // Zeroed by the device: the corner a glyph the atlas cannot show is drawn from stays empty.
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("label glyph atlas"),
            size: wgpu::Extent3d { width: book.side(), height: book.side(), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        SystemGlyphAtlas { source, layout, queue: queue.clone(), texture, view, atlas: Arc::new(Mutex::new(Atlas { book, full_warned: false })) }
    }

    /// The layout the tiles are parsed with.
    pub fn layout(&self) -> Arc<TextLayout> {
        self.layout.clone()
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// The glyphs that have a picture in the atlas.
    pub fn glyph_count(&self) -> usize {
        self.lock().book.glyph_count()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Atlas> {
        self.atlas.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Holds the glyphs of a prepared tile's names, drawing the ones not in
    /// yet, and moves its vertices to them in the arena, before the tile is
    /// uploaded. Returns the tile's hold of its glyphs.
    pub fn place(&self, arena: &mut [u8], runs: &LabelRuns) -> GlyphLease {
        let spans: Vec<(usize, usize)> = runs
            .glyph_runs
            .iter()
            .chain([&runs.road_glyphs, &runs.surface_glyphs])
            .filter(|span| span.vertex_count > 0)
            .map(|span| (span.byte_offset as usize, span.vertex_count as usize * LABEL_VERTEX_BYTES as usize))
            .filter(|&(offset, length)| offset + length <= arena.len())
            .collect();
        let mut keys: Vec<u32> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for &(offset, length) in &spans {
            keys.extend(placement::glyph_keys(&arena[offset..offset + length]).into_iter().filter(|key| seen.insert(*key)));
        }
        let mut origins: std::collections::HashMap<u32, [f32; 2]> = std::collections::HashMap::new();
        let mut held = Vec::new();
        let mut atlas = self.lock();
        for key in keys {
            let mut hold = atlas.book.hold(&key);
            if hold == Hold::Absent {
                self.draw(&mut atlas, key);
                hold = atlas.book.hold(&key);
            }
            if let Hold::Held(origin) = hold {
                origins.insert(key, origin);
                held.push(key);
            }
        }
        let side = atlas.book.side() as f32;
        drop(atlas);
        for (offset, length) in spans {
            placement::place(&mut arena[offset..offset + length], side, |key| origins.get(&key).copied());
        }
        GlyphLease { atlas: self.atlas.clone(), keys: held }
    }

    /// Draws a glyph's picture and takes it in, held by nothing yet; a key
    /// that names no glyph, or a picture the host does not draw, is blank.
    fn draw(&self, atlas: &mut Atlas, key: u32) {
        let Some(glyph) = self.source.glyph(key) else {
            atlas.book.place(key, 0, 0);
            return;
        };
        let [advance, left, bottom, right, top] = self.source.host().measure(&glyph.text, glyph.bold);
        let (width, height) = ((right - left).max(0.0) as u32, (top - bottom).max(0.0) as u32);
        let coverage = if advance.is_finite() && width > 0 && height > 0 { self.source.host().draw(&glyph.text, glyph.bold, left as i32, top as i32, width, height) } else { Vec::new() };
        if coverage.len() != (width * height) as usize || width == 0 || height == 0 {
            atlas.book.place(key, 0, 0);
            return;
        }
        let field = distance_field(&coverage, width as usize, height as usize, DISTANCE_RANGE);
        match atlas.book.place(key, width, height) {
            Placed::Cell(cell) => self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.texture, mip_level: 0, origin: wgpu::Origin3d { x: cell.x, y: cell.y, z: 0 }, aspect: wgpu::TextureAspect::All },
                &field,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width), rows_per_image: Some(height) },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            ),
            Placed::Nothing => {}
            Placed::NoRoom => {
                if !atlas.full_warned {
                    atlas.full_warned = true;
                    log::warn!("the label glyph atlas is full: glyphs not in it draw nothing until tiles go");
                }
            }
        }
    }
}
