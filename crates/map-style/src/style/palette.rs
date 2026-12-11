// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The colours a style draws its fills, lines and buildings in
//! (`ImmersiveMapPalette` of the Swift engine). A feature's style names a
//! colour by its place in the palette (`ColorId`), the prepared tiles keep
//! the place, and the frame reads the colour from the palette, resolved on
//! the CPU for the surface and the camera zoom. So a palette changed on an
//! open map recolours it in the next frame with no tile prepared again.

use crate::{Float3, Float4};

/// A colour of a style's palette, as a feature's style names it
/// (`FillStyle::color`, `LinePass::color`, `ExtrusionStyle::color`): a place
/// in the palette, never the colour itself.
///
/// An identity comes from the palette it names (`Palette::add`,
/// `Palette::id_of_style_color_at`) or is one of the engine's own
/// (`ColorId::TRANSPARENT`, `ColorId::DEBUG_BORDER`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
#[serde(transparent)]
pub struct ColorId(u16);

impl ColorId {
    /// Nothing at all: alpha zero, on every surface.
    pub const TRANSPARENT: ColorId = ColorId(0);
    /// The frame the engine draws around every tile when the settings ask
    /// for the debug borders.
    pub const DEBUG_BORDER: ColorId = ColorId(1);

    /// The place in the frame's palette: the engine's own colours first
    /// (`Palette::ENGINE_COLOR_COUNT`), then the style's.
    pub const fn index(self) -> u16 {
        self.0
    }
}

/// One colour of a palette, with the look it wears on the globe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaletteColor {
    /// The colour on the plane, RGBA in 0...1.
    pub color: Float4,
    /// The colour on the globe, `None` for `color`'s: the day's ocean under
    /// a night palette, so the planet keeps its daylight while the plane is
    /// dark. It holds through the globe's view, the unroll into the plane
    /// included, and is handed over to `color` with the globe's air at the
    /// end of the unroll. The alpha stays `color`'s.
    pub globe_color: Option<Float3>,
    /// The share of the alpha the colour keeps on the globe, in `0...1`:
    /// one, the default, is the same colour on both surfaces, and less is a
    /// veil the globe's view lays over what is drawn in it, so the ground
    /// stays the picture of a continent and the roads a net over it. Handed
    /// over to the plane's whole alpha with `globe_color`.
    pub globe_alpha: f32,
    /// The camera zoom the colour keeps its globe look up to, on the plane
    /// as well as on the globe: `globe_color` and `globe_alpha` below it,
    /// `color` from it, switched at once with no blend, so the change lands
    /// where the style wants it rather than with the globe's air. `None`,
    /// the default, hands the look over with the air and draws the plane in
    /// `color`.
    pub globe_look_until_zoom: Option<f32>,
}

impl PaletteColor {
    /// A colour that is the same on both surfaces.
    pub const fn new(color: Float4) -> Self {
        PaletteColor { color, globe_color: None, globe_alpha: 1.0, globe_look_until_zoom: None }
    }

    /// A colour with a look of its own on the globe, `None` for the same.
    pub const fn with_globe(color: Float4, globe_color: Option<Float3>) -> Self {
        PaletteColor { color, globe_color, globe_alpha: 1.0, globe_look_until_zoom: None }
    }

    /// Whether the colour is opaque on the plane. The prepared tiles draw
    /// an opaque colour in the passes that write no blend, so a palette
    /// changed across it prepares the tiles again.
    pub fn is_opaque(&self) -> bool {
        self.color[3] >= 1.0
    }

    /// Whether the colour keeps less than its whole alpha on the globe. The
    /// sphere draws the strokes of such a colour in the two phases that
    /// blend a stroke once, so it is part of the prepared tiles too.
    pub fn is_globe_veiled(&self) -> bool {
        self.globe_alpha < 1.0
    }

    /// The colour a frame draws: on the surface the air has handed over to
    /// by `handover` (0 the globe's look, 1 the plane's, always 1 on the
    /// plane), at the camera zoom a look switched by the zoom
    /// (`globe_look_until_zoom`) reads.
    pub fn resolved(&self, handover: f32, camera_zoom: f32) -> Float4 {
        let plane: Float3 = [self.color[0], self.color[1], self.color[2]];
        let globe = self.globe_color.unwrap_or(plane);
        if let Some(until_zoom) = self.globe_look_until_zoom
            && until_zoom > 0.0
        {
            return if camera_zoom < until_zoom {
                [globe[0], globe[1], globe[2], self.color[3] * self.globe_alpha]
            } else {
                self.color
            };
        }
        let t = handover.clamp(0.0, 1.0);
        let rgb: Float3 = [0, 1, 2].map(|i| globe[i] + (plane[i] - globe[i]) * t);
        let alpha_share = self.globe_alpha + (1.0 - self.globe_alpha) * t;
        [rgb[0], rgb[1], rgb[2], self.color[3] * alpha_share]
    }
}

/// The colours a style draws in, each one place a feature's style names
/// (`ColorId`). The style hands it over whole (`VectorTileStyle::palette`),
/// and the frame reads it on the CPU into one buffer every tile draws by,
/// so a change of colours is a change of the palette alone: the map
/// recolours in the next frame, with no tile prepared again. A change that
/// makes a colour opaque or not, or veils it on the globe or not, or adds
/// or removes a colour, prepares the tiles again, since the tiles are drawn
/// in other passes by it (`layout_fingerprint`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Palette {
    /// The style's colours, in the order their identities name them.
    colors: Vec<PaletteColor>,
}

impl Palette {
    /// The engine's own colours, ahead of the style's in the frame's
    /// palette: `ColorId::TRANSPARENT` and the debug border.
    pub const ENGINE_COLORS: [PaletteColor; 2] =
        [PaletteColor::new([0.0, 0.0, 0.0, 0.0]), PaletteColor::new([1.0, 0.0, 0.0, 1.0])];
    pub const ENGINE_COLOR_COUNT: usize = Self::ENGINE_COLORS.len();

    /// The floats of one colour in the frame's palette buffer: RGBA.
    pub const FRAME_FLOATS_PER_COLOR: usize = 4;

    pub fn new(colors: Vec<PaletteColor>) -> Self {
        Palette { colors }
    }

    /// The style's colours, in the order their identities name them.
    pub fn colors(&self) -> &[PaletteColor] {
        &self.colors
    }

    /// Adds a colour and returns the identity a feature's style names it by.
    pub fn add(&mut self, color: PaletteColor) -> ColorId {
        self.colors.push(color);
        Self::id_of_style_color_at(self.colors.len() - 1)
    }

    /// The identity of the style's colour at `index` of `colors`.
    pub fn id_of_style_color_at(index: usize) -> ColorId {
        ColorId((Self::ENGINE_COLOR_COUNT + index).min(u16::MAX as usize) as u16)
    }

    /// The colour an identity names: the style's own, or the engine's. An
    /// identity this palette does not hold reads as transparent.
    pub fn get(&self, id: ColorId) -> PaletteColor {
        let index = id.0 as usize;
        if index < Self::ENGINE_COLOR_COUNT {
            return Self::ENGINE_COLORS[index];
        }
        self.colors.get(index - Self::ENGINE_COLOR_COUNT).copied().unwrap_or(Self::ENGINE_COLORS[0])
    }

    /// Replaces the colour an identity names, when the palette holds it.
    pub fn set(&mut self, id: ColorId, color: PaletteColor) {
        let index = id.0 as usize;
        if index >= Self::ENGINE_COLOR_COUNT
            && let Some(slot) = self.colors.get_mut(index - Self::ENGINE_COLOR_COUNT)
        {
            *slot = color;
        }
    }

    /// How many colours the frame's palette holds: the engine's and the
    /// style's.
    pub fn frame_color_count(&self) -> usize {
        Self::ENGINE_COLOR_COUNT + self.colors.len()
    }

    /// Every colour of the frame's palette, the engine's first, in the order
    /// the identities name them.
    pub fn frame_colors(&self) -> impl Iterator<Item = &PaletteColor> {
        Self::ENGINE_COLORS.iter().chain(self.colors.iter())
    }

    /// The frame's palette as the tile shaders read it: one RGBA per place,
    /// each resolved for the frame (`PaletteColor::resolved`) at the globe's
    /// handover to the plane and the camera's planning zoom.
    pub fn resolve_frame(&self, handover: f32, camera_zoom: f32) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.frame_color_count() * Self::FRAME_FLOATS_PER_COLOR);
        for color in self.frame_colors() {
            out.extend(color.resolved(handover, camera_zoom));
        }
        out
    }

    /// What of the palette the prepared tiles are drawn by: how many colours
    /// there are, and which are opaque and which veiled on the globe. The
    /// colours themselves are not part of it.
    pub fn layout_fingerprint(&self) -> u32 {
        let mut hash: u64 = 1_469_598_103_934_665_603;
        let mut mix = |value: u64| {
            hash ^= value;
            hash = hash.wrapping_mul(1_099_511_628_211);
        };
        mix(self.colors.len() as u64);
        for color in &self.colors {
            mix(u64::from(color.is_opaque()) | (u64::from(color.is_globe_veiled()) << 1));
        }
        let folded = (hash as u32) ^ ((hash >> 32) as u32);
        if folded == 0 { 1 } else { folded }
    }
}
