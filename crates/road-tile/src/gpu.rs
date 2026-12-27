// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! A road tile as a GPU draws it (road-tile.wgsl): one vertex buffer and one
//! index buffer for the whole tile, drawn in one call, and a table the
//! fragment reads what a deck is painted with from.
//!
//! A vertex, `VERTEX_STRIDE` bytes:
//!
//! ```text
//!     0   u16 x 2  place, x and y, steps of the tile's grid
//!     4   u16      height, centimetres above the tile's base height
//!     6   u16      which of the tile's objects it is of
//!     8   i8 x 2   normal, signed normalized, octahedral
//!     10  u8 x 2   zero
//!     12  f32 x 2  u and v, 0 for what is no deck
//! ```
//!
//! The deck vertices come first, then the plain ones, and an index counts
//! from the tile's first vertex.
//!
//! The paint table is records of four floats. An object is `OBJECT_RECORDS`
//! of them, the objects first and in the tile's order, so an object's are at
//! its number times that:
//!
//! ```text
//!     0   material, kind, flags, line count
//!     1   record of its first line, mark count, record of its first mark,
//!         hatch count
//!     2   record of its first hatch, 0, 0, 0
//! ```
//!
//! A line is `LINE_RECORDS`, its style written into it, in metres:
//!
//! ```text
//!     0   v0, v1, u0, u1
//!     1   phase, width of a stripe, dash, dash and gap together (0 solid)
//!     2   clear space between the two stripes (0 single), colour, 0, 0
//! ```
//!
//! A mark is `MARK_RECORDS`:
//!
//! ```text
//!     0   u, v, sine of its turn, cosine of its turn
//!     1   width, length, step, kind + 16 * detail + 4096 * colour
//! ```
//!
//! A hatch is `HATCH_RECORDS`: its first two, then its ring two points a
//! record, v and u of each:
//!
//! ```text
//!     0   stripe, stripe and gap together, sine of its turn, cosine
//!     1   colour, point count, 0, 0
//! ```

use crate::error::RoadTileError;
use crate::tile::{ObjectKind, RoadTile};

pub const VERTEX_STRIDE: usize = 20;
pub const OBJECT_RECORDS: usize = 3;
pub const LINE_RECORDS: usize = 3;
pub const MARK_RECORDS: usize = 2;
pub const HATCH_RECORDS: usize = 2 + RoadTile::MOST_HATCH_POINTS / 2;

/// A tile decoded, checked and laid out for the GPU.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedRoadTile {
    pub zoom: u32,
    pub x: u32,
    pub y: u32,
    /// Metres above the map's plane a stored height of 0 stands at.
    pub base_height: f32,
    /// Metres above the map's plane of the tile's highest vertex.
    pub top_height: f32,
    pub object_count: usize,
    /// `VERTEX_STRIDE` bytes each.
    pub vertices: Vec<u8>,
    pub indices: Vec<u32>,
    /// Four floats a record.
    pub paint: Vec<f32>,
    /// The tile's own shadow vertices and the indices of the objects that
    /// cast, counted from the first vertex.
    pub shadow_vertices: Vec<u8>,
    pub shadow_indices: Vec<u32>,
    /// The ids of the tile's objects that stand in for buildings
    /// (`STAND_IN_PREFIX`), each once, in the tile's order.
    pub stand_in_ids: Vec<String>,
}

/// An object whose id starts so stands in for buildings: a building that
/// names the id as its model is not drawn while the object's tile is, as a
/// building a model of a model tile stands in for is not.
pub const STAND_IN_PREFIX: &str = "road:";

/// A string as JSON writes one.
fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            character if (character as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", character as u32)),
            character => out.push(character),
        }
    }
    out.push('"');
    out
}

impl PreparedRoadTile {
    pub fn vertex_count(&self) -> usize {
        self.vertices.len() / VERTEX_STRIDE
    }

    /// What a host reads of the tile beside its blocks, as JSON.
    pub fn meta(&self) -> String {
        format!(
            r#"{{"zoom":{},"x":{},"y":{},"baseHeight":{},"topHeight":{},"objectCount":{},"vertexCount":{},"indexCount":{},"paintRecordCount":{},"shadowVertexCount":{},"shadowIndexCount":{},"standInIds":[{}]}}"#,
            self.zoom,
            self.x,
            self.y,
            self.base_height,
            self.top_height,
            self.object_count,
            self.vertex_count(),
            self.indices.len(),
            self.paint.len() / 4,
            self.shadow_vertices.len() / RoadTile::SHADOW_VERTEX_STRIDE,
            self.shadow_indices.len(),
            self.stand_in_ids.iter().map(|id| json_string(id)).collect::<Vec<_>>().join(","),
        )
    }
}

/// Decodes and checks a tile fetched for z/x/y and lays it out for the GPU.
pub fn prepare(bytes: &[u8], z: u32, x: u32, y: u32) -> Result<PreparedRoadTile, RoadTileError> {
    let tile = RoadTile::decode(bytes)?;
    if (tile.zoom, tile.x, tile.y) != (z, x, y) {
        return Err(RoadTileError::Malformed(format!("the tile says it is {}/{}/{}", tile.zoom, tile.x, tile.y)));
    }
    if tile.objects.len() > usize::from(u16::MAX) {
        return Err(RoadTileError::Malformed("more objects than a vertex can name".to_owned()));
    }
    Ok(lay_out(&tile))
}

/// What was fetched for z/x/y, laid out for the GPU: its pieces, each drawn
/// as a tile of its own in the one square, and the cells the flat map draws
/// no road of its own in (`pieces`).
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedRoadSquare {
    pub pieces: Vec<PreparedRoadTile>,
    /// The square's cells of the deepest zoom its pieces cover
    /// (`pieces::covered_cells`).
    pub cells: u16,
}

/// Decodes and checks what was fetched for z/x/y, a tile in pieces or the
/// bare one of the deepest zoom (`pieces::split`), and lays every piece out. One piece that is not a readable tile of z/x/y
/// refuses the whole answer.
pub fn prepare_square(bytes: &[u8], z: u32, x: u32, y: u32) -> Result<PreparedRoadSquare, RoadTileError> {
    let pieces = crate::pieces::split(bytes, z)?;
    let cells = crate::pieces::covered_cells(z, &pieces);
    let pieces = pieces.iter().map(|piece| prepare(piece.tile, z, x, y)).collect::<Result<Vec<_>, _>>()?;
    Ok(PreparedRoadSquare { pieces, cells })
}

/// The tile laid out. It has passed its checks, so every range is the tile's.
pub fn lay_out(tile: &RoadTile) -> PreparedRoadTile {
    let deck_count = tile.deck_vertex_count();
    let vertex_count = deck_count + tile.plain_vertex_count();
    let mut vertices = vec![0u8; vertex_count * VERTEX_STRIDE];
    let mut top = 0u16;
    for vertex in 0..vertex_count {
        let stored = if vertex < deck_count {
            &tile.deck_vertices[vertex * RoadTile::DECK_VERTEX_STRIDE..][..RoadTile::DECK_VERTEX_STRIDE]
        } else {
            &tile.plain_vertices[(vertex - deck_count) * RoadTile::PLAIN_VERTEX_STRIDE..][..RoadTile::PLAIN_VERTEX_STRIDE]
        };
        let out = &mut vertices[vertex * VERTEX_STRIDE..][..VERTEX_STRIDE];
        out[..6].copy_from_slice(&stored[..6]);
        out[8..10].copy_from_slice(&stored[6..8]);
        if stored.len() > 8 {
            out[12..20].copy_from_slice(&stored[8..16]);
        }
        top = top.max(u16::from_le_bytes([stored[4], stored[5]]));
    }

    let line_base = tile.objects.len() * OBJECT_RECORDS;
    let mark_base = line_base + tile.lines.len() * LINE_RECORDS;
    let hatch_base = mark_base + tile.marks.len() * MARK_RECORDS;
    let mut paint: Vec<f32> = Vec::with_capacity((hatch_base + tile.hatches.len() * HATCH_RECORDS) * 4);
    let mut indices: Vec<u32> = Vec::with_capacity(tile.indices.len());
    let mut shadow_indices: Vec<u32> = Vec::new();
    for (number, object) in tile.objects.iter().enumerate() {
        let first = if object.kind == ObjectKind::Deck { object.first_vertex } else { deck_count + object.first_vertex };
        for vertex in first..first + object.vertex_count {
            vertices[vertex * VERTEX_STRIDE + 6..][..2].copy_from_slice(&(number as u16).to_le_bytes());
        }
        indices.extend(tile.indices[object.first_index..object.first_index + object.index_count].iter().map(|index| (first + usize::from(*index)) as u32));
        if object.casts_shadow {
            shadow_indices.extend_from_slice(&tile.shadow_indices[object.first_shadow_index..object.first_shadow_index + object.shadow_index_count]);
        }
        let flags = u8::from(object.casts_shadow) * RoadTile::CASTS_SHADOW + u8::from(object.takes_shadows) * RoadTile::TAKES_SHADOWS;
        paint.extend_from_slice(&[f32::from(object.material), f32::from(object.kind as u8), f32::from(flags), object.line_count as f32]);
        paint.extend_from_slice(&[
            (line_base + object.first_line * LINE_RECORDS) as f32,
            object.mark_count as f32,
            (mark_base + object.first_mark * MARK_RECORDS) as f32,
            object.hatch_count as f32,
        ]);
        paint.extend_from_slice(&[(hatch_base + object.first_hatch * HATCH_RECORDS) as f32, 0.0, 0.0, 0.0]);
    }
    for line in &tile.lines {
        let style = tile.styles[usize::from(line.style)];
        let (width, dash, gap, pair) = (f32::from(style.width_mm) / 1000.0, f32::from(style.dash_cm) / 100.0, f32::from(style.gap_cm) / 100.0, f32::from(style.pair_mm) / 1000.0);
        paint.extend_from_slice(&[line.v0, line.v1, line.u0, line.u1]);
        paint.extend_from_slice(&[line.phase, width, dash, dash + gap]);
        paint.extend_from_slice(&[pair, f32::from(style.colour), 0.0, 0.0]);
    }
    for mark in &tile.marks {
        let code = u32::from(mark.kind as u8) + 16 * u32::from(mark.detail) + 4096 * u32::from(mark.colour);
        paint.extend_from_slice(&[mark.u, mark.v, mark.turn.sin(), mark.turn.cos()]);
        paint.extend_from_slice(&[mark.width, mark.length, mark.step, code as f32]);
    }
    for hatch in &tile.hatches {
        paint.extend_from_slice(&[hatch.stripe, hatch.stripe + hatch.gap, hatch.turn.sin(), hatch.turn.cos()]);
        paint.extend_from_slice(&[f32::from(hatch.colour), hatch.ring.len() as f32, 0.0, 0.0]);
        for point in 0..RoadTile::MOST_HATCH_POINTS {
            paint.extend_from_slice(&hatch.ring.get(point).copied().unwrap_or([0.0, 0.0]));
        }
    }

    let mut stand_in_ids: Vec<String> = Vec::new();
    for object in &tile.objects {
        if object.id.starts_with(STAND_IN_PREFIX) && !stand_in_ids.contains(&object.id) {
            stand_in_ids.push(object.id.clone());
        }
    }

    PreparedRoadTile {
        zoom: tile.zoom,
        x: tile.x,
        y: tile.y,
        base_height: tile.height(0) as f32,
        top_height: tile.height(top) as f32,
        object_count: tile.objects.len(),
        vertices,
        indices,
        paint,
        shadow_vertices: if shadow_indices.is_empty() { Vec::new() } else { tile.shadow_vertices.clone() },
        shadow_indices,
        stand_in_ids,
    }
}
