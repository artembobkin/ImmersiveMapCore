// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Version 1 of the road tile, IMRD.
//!
//! All integers and floats are little-endian, none aligned. A tile is its
//! header and then its sections, each of the count the header gives, in this
//! order: the styles, the objects, the lines, the marks, the hatches, the
//! deck vertices, the plain vertices, the indices, the shadow
//! vertices, the shadow indices. Nothing follows the last.
//!
//! Header, `HEADER_BYTE_COUNT` bytes:
//!
//! ```text
//!     0   4 bytes  magic "IMRD"
//!     4   u32      version, 1
//!     8   u32 x 3  tile zoom, x, y
//!     20  i32      base height: centimetres above the map's plane that a
//!                  stored height of 0 stands at
//!     24  u32      object count
//!     28  u32      deck vertex count
//!     32  u32      plain vertex count
//!     36  u32      index count
//!     40  u32      shadow vertex count
//!     44  u32      shadow index count
//!     48  u32      line count
//!     52  u32      mark count
//!     56  u16      style count
//!     58  u16      hatch count
//! ```
//!
//! # Places
//!
//! A place across the tile is a step of a grid that is the tile's own, not an
//! object's: the tile's west and south edges are the step `GRID_ORIGIN`, and
//! the tile is `GRID_TILE` steps wide, x to the east and y to the north. So
//! a vertex on the edge two tiles share is the same step of both grids to
//! the bit, and what stands a little outside its tile still has a place: the
//! grid runs a sixth of a tile past every edge.
//!
//! A height is centimetres above the tile's base height, which is a whole
//! number of centimetres above the map's plane, so two tiles of different
//! bases still agree on a height to the bit.
//!
//! # Styles
//!
//! A line style, `STYLE_BYTE_COUNT` bytes, kept once a tile:
//!
//! ```text
//!     0   u8       colour, a code the engine's style has the colour of:
//!                  0 white, 1 yellow
//!     1   u8       zero
//!     2   u16      width of a stripe, millimetres
//!     4   u16      length of a dash, centimetres, 0 for a solid line
//!     6   u16      length of the gap after a dash, centimetres, 0 for a
//!                  solid line
//!     8   u16      the clear space between the two stripes of a double
//!                  line, millimetres, 0 for a single one
//! ```
//!
//! # Objects
//!
//! An object is a run of the tile's triangles drawn as one: a piece of a
//! road's deck, or of what holds it up. A road that lies in four tiles is
//! four objects of one id.
//!
//! ```text
//!     0   u16      byte count of the id
//!     2            the id, UTF-8: the road's, the same in every tile
//!         u32      the fragment: which piece of the road this is
//!         u8       kind: 0 deck, 1 underside, 2 side, 3 rail, 4 pier,
//!                  5 structure
//!         i8       level: which of the roads over one another this is, 0 on
//!                  the ground. It orders, and says nothing of a height
//!         u8       flags: 1 casts a shadow, 2 takes shadows
//!         u8       material, a code the engine's style has the colour
//!                  of: 0 asphalt, 1 concrete deck, 2 boards, 3 cycle lane,
//!                  4 body, 5 rail, 6 pier, 7 steel, 8 stone, 9 cable,
//!                  10 tunnel: a road under the ground, kept as a pale
//!                  flat deck on it
//!         u32 x 2  first vertex and vertex count, 65535 at most: of the
//!                  deck vertices for a deck, of the plain ones for the rest
//!         u32 x 2  first index and index count, a multiple of three
//!         u32      first line
//!         u16      line count, `MOST_LINES` at most, 0 for what is no deck
//!         u16      mark count, `MOST_MARKS` at most, 0 for what is no deck
//!         u32      first mark
//!         u32      first hatch
//!         u16      hatch count, `MOST_HATCHES` at most, 0 for what is no
//!                  deck
//!         u16      zero
//!         u32 x 2  first shadow index and shadow index count, a multiple of
//!                  three: 0 for an object with no shadow mesh of its own
//! ```
//!
//! The indices are a triangle list of u16, counter-clockwise front faces seen
//! from outside, each counted from its object's first vertex.
//!
//! # Vertices
//!
//! A deck vertex, `DECK_VERTEX_STRIDE` bytes, as the GPU takes it:
//!
//! ```text
//!     0   u16 x 2  place, x and y
//!     4   u16      height
//!     6   i8 x 2   normal, signed normalized, octahedral
//!     8   f32      u: metres across the road from its reference line,
//!                  positive to the right as v grows
//!     12  f32      v: metres along the reference line from its start
//! ```
//!
//! A plain vertex, `PLAIN_VERTEX_STRIDE` bytes, is the same first eight: its
//! colour is its object's material's. A v may be less than 0: a line runs a
//! little past the ends of its road, so a slanted end is painted to its
//! edge.
//!
//! # Markings
//!
//! A line, `LINE_BYTE_COUNT` bytes, is a straight run of paint in u and v:
//!
//! ```text
//!     0   u16      style
//!     2   u16      zero
//!     4   f32 x 2  v where it starts and where it ends, the first less
//!     12  f32 x 2  u of its middle at the start and at the end: between
//!                  them it runs evenly
//!     20  f32      phase, metres
//! ```
//!
//! A dash is painted where `(v + phase) mod (dash + gap) < dash`: v is the
//! road's own and never starts over at a tile's edge, so neither does a
//! dash. A line that bends in u is as many records as it has straight runs.
//!
//! A mark, `MARK_BYTE_COUNT` bytes, is a figure painted once, in a rectangle
//! of the deck:
//!
//! ```text
//!     0   u8       kind: 0 stop line, 1 crossing, 3 arrow, 4 text
//!     1   u8       detail: for an arrow 1 ahead, 2 left, 4 right, added;
//!                  for a text which one: 0 BUS ONLY
//!     2   u8       colour, as a style's
//!     3   u8       zero
//!     4   f32 x 2  u and v of the rectangle's middle
//!     12  f32      turn, radians from the direction of v to the right
//!     16  f32 x 2  width across and length along, metres
//!     24  f32      step of the stripes of a crossing, metres: half of
//!                  it is painted
//! ```
//!
//! A hatch is stripes painted inside a ring of the deck:
//!
//! ```text
//!     0   u8       colour, as a style's
//!     1   u8       point count, 3 to `MOST_HATCH_POINTS`
//!     2   u16      zero
//!     4   f32 x 2  width of a stripe and of the gap after it, metres
//!     12  f32      turn of the stripes, radians
//!     16  f32 x 2  each point of the ring, v and u
//! ```
//!
//! A stripe is painted where `(v sin(turn) - u cos(turn)) mod (stripe + gap)
//! < stripe`. A mark or a hatch that lies over a tile's edge is in both
//! tiles, and each paints it on its own part of the deck.
//!
//! # The flat map under a tile
//!
//! There are tiles at the zooms `COARSEST_ZOOM` to `DEEPEST_ZOOM`. A tile of
//! `EVERY_ROAD_ZOOM` or finer holds every road of its square. While it is
//! drawn, the flat map draws no road of its own inside the square, of any
//! kind or level, so a tile with a flyover holds the street under it too.
//!
//! A coarser tile holds the bridges of its square alone: the parts of the
//! bridges, the decks of the roads they carry and what holds those up, with
//! no marking. The flat map draws its own roads under it as it does where
//! there is no tile. The format is the same one, and the tile's zoom alone
//! says which of the two it is.
//!
//! A tile coarser than `DEEPEST_ZOOM` always comes in pieces, each a tile of
//! the square by a maker of its own, and the flat map draws no road in the
//! cells the pieces cover, not in the whole square (`pieces`). A tile of
//! `DEEPEST_ZOOM` always comes bare.
//!
//! # Shadows
//!
//! An object casts by a mesh of its own, coarser than what is drawn. A shadow
//! vertex is `SHADOW_VERTEX_STRIDE` bytes, a place and a height and two zero
//! bytes, and the shadow indices are u32, counted from the tile's first
//! shadow vertex, so the tile's shadows draw in one call.

use crate::error::{RoadTileError, malformed};

/// The coarsest zoom there are tiles at: the bridges alone.
pub const COARSEST_ZOOM: u32 = 13;
/// The coarsest zoom whose tiles hold every road of their square, and so
/// stand in place of the flat map's roads there.
pub const EVERY_ROAD_ZOOM: u32 = 14;
/// The deepest zoom there are tiles at.
pub const DEEPEST_ZOOM: u32 = 16;

/// What an object is a piece of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ObjectKind {
    /// What is driven or walked on: the only kind with u, v and markings.
    Deck = 0,
    Underside = 1,
    Side = 2,
    Rail = 3,
    Pier = 4,
    Structure = 5,
}

impl ObjectKind {
    fn of(code: u8) -> Option<ObjectKind> {
        Some(match code {
            0 => ObjectKind::Deck,
            1 => ObjectKind::Underside,
            2 => ObjectKind::Side,
            3 => ObjectKind::Rail,
            4 => ObjectKind::Pier,
            5 => ObjectKind::Structure,
            _ => return None,
        })
    }
}

/// A figure painted once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MarkKind {
    StopLine = 0,
    Crossing = 1,
    Arrow = 3,
    Text = 4,
}

impl MarkKind {
    fn of(code: u8) -> Option<MarkKind> {
        Some(match code {
            0 => MarkKind::StopLine,
            1 => MarkKind::Crossing,
            3 => MarkKind::Arrow,
            4 => MarkKind::Text,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineStyle {
    pub colour: u8,
    pub width_mm: u16,
    pub dash_cm: u16,
    pub gap_cm: u16,
    pub pair_mm: u16,
}

impl LineStyle {
    /// Whether the line has paint `v` metres along the road, for a line of
    /// `phase`: the rule every shader paints a dash by.
    pub fn is_painted_at(&self, v: f64, phase: f64) -> bool {
        if self.dash_cm == 0 {
            return true;
        }
        let (dash, gap) = (f64::from(self.dash_cm) / 100.0, f64::from(self.gap_cm) / 100.0);
        (v + phase).rem_euclid(dash + gap) < dash
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoadLine {
    pub style: u16,
    pub v0: f32,
    pub v1: f32,
    pub u0: f32,
    pub u1: f32,
    pub phase: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoadMark {
    pub kind: MarkKind,
    pub detail: u8,
    pub colour: u8,
    pub u: f32,
    pub v: f32,
    pub turn: f32,
    pub width: f32,
    pub length: f32,
    pub step: f32,
}

/// Stripes inside a ring of a deck.
#[derive(Debug, Clone, PartialEq)]
pub struct RoadHatch {
    pub colour: u8,
    pub stripe: f32,
    pub gap: f32,
    pub turn: f32,
    /// Each point v and then u.
    pub ring: Vec<[f32; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoadObject {
    pub id: String,
    pub fragment: u32,
    pub kind: ObjectKind,
    pub level: i8,
    pub casts_shadow: bool,
    pub takes_shadows: bool,
    pub material: u8,
    pub first_vertex: usize,
    pub vertex_count: usize,
    pub first_index: usize,
    pub index_count: usize,
    pub first_line: usize,
    pub line_count: usize,
    pub first_mark: usize,
    pub mark_count: usize,
    pub first_hatch: usize,
    pub hatch_count: usize,
    pub first_shadow_index: usize,
    pub shadow_index_count: usize,
}

/// A road tile, read or about to be written: `decode` and `encode` hold it to
/// the same checks.
#[derive(Debug, Clone, PartialEq)]
pub struct RoadTile {
    pub zoom: u32,
    pub x: u32,
    pub y: u32,
    pub base_height_cm: i32,
    pub styles: Vec<LineStyle>,
    pub objects: Vec<RoadObject>,
    pub lines: Vec<RoadLine>,
    pub marks: Vec<RoadMark>,
    pub hatches: Vec<RoadHatch>,
    /// `DECK_VERTEX_STRIDE` bytes each.
    pub deck_vertices: Vec<u8>,
    /// `PLAIN_VERTEX_STRIDE` bytes each.
    pub plain_vertices: Vec<u8>,
    /// Each counted from its object's first vertex.
    pub indices: Vec<u16>,
    /// `SHADOW_VERTEX_STRIDE` bytes each.
    pub shadow_vertices: Vec<u8>,
    /// Counted from the tile's first shadow vertex.
    pub shadow_indices: Vec<u32>,
}

impl RoadTile {
    pub const MAGIC: [u8; 4] = *b"IMRD";
    pub const VERSION: u32 = 1;
    pub const HEADER_BYTE_COUNT: usize = 60;
    pub const STYLE_BYTE_COUNT: usize = 10;
    /// The bytes of an object after its id.
    pub const OBJECT_BYTE_COUNT: usize = 52;
    pub const LINE_BYTE_COUNT: usize = 24;
    pub const MARK_BYTE_COUNT: usize = 28;
    pub const DECK_VERTEX_STRIDE: usize = 16;
    pub const PLAIN_VERTEX_STRIDE: usize = 8;
    pub const SHADOW_VERTEX_STRIDE: usize = 8;
    /// The step of the grid the tile's west and south edges are.
    pub const GRID_ORIGIN: u16 = 8192;
    /// The steps of the grid across the tile.
    pub const GRID_TILE: u16 = 49152;
    pub const MOST_VERTICES: usize = 65_535;
    /// The lines and the marks an object may have: what a fragment of its
    /// deck is asked about, each one.
    pub const MOST_LINES: usize = 8;
    pub const MOST_MARKS: usize = 8;
    pub const MOST_HATCHES: usize = 4;
    pub const MOST_HATCH_POINTS: usize = 16;
    pub const CASTS_SHADOW: u8 = 1;
    pub const TAKES_SHADOWS: u8 = 2;

    /// The step of the grid a share of the tile is nearest to: 0 at the west
    /// or the south edge, 1 at the east or the north one. `None` past the
    /// grid.
    pub fn grid_step(share: f64) -> Option<u16> {
        let step = (f64::from(Self::GRID_ORIGIN) + share * f64::from(Self::GRID_TILE)).round();
        (step.is_finite() && (0.0..=65_535.0).contains(&step)).then_some(step as u16)
    }

    /// The share of the tile a step of the grid is at.
    pub fn grid_share(step: u16) -> f64 {
        (f64::from(step) - f64::from(Self::GRID_ORIGIN)) / f64::from(Self::GRID_TILE)
    }

    /// Metres above the map's plane of a stored height.
    pub fn height(&self, stored: u16) -> f64 {
        (f64::from(self.base_height_cm) + f64::from(stored)) / 100.0
    }

    pub fn deck_vertex_count(&self) -> usize {
        self.deck_vertices.len() / Self::DECK_VERTEX_STRIDE
    }

    pub fn plain_vertex_count(&self) -> usize {
        self.plain_vertices.len() / Self::PLAIN_VERTEX_STRIDE
    }

    pub fn shadow_vertex_count(&self) -> usize {
        self.shadow_vertices.len() / Self::SHADOW_VERTEX_STRIDE
    }

    /// Where a vertex of `vertices`, `stride` bytes each, stands: its shares
    /// of the tile to the east and to the north, and its metres above the
    /// map's plane.
    fn position(&self, vertices: &[u8], stride: usize, vertex: usize) -> [f64; 3] {
        let at = vertex * stride;
        let stored = |axis: usize| u16::from_le_bytes([vertices[at + axis * 2], vertices[at + axis * 2 + 1]]);
        [Self::grid_share(stored(0)), Self::grid_share(stored(1)), self.height(stored(2))]
    }

    pub fn deck_position(&self, vertex: usize) -> [f64; 3] {
        self.position(&self.deck_vertices, Self::DECK_VERTEX_STRIDE, vertex)
    }

    pub fn plain_position(&self, vertex: usize) -> [f64; 3] {
        self.position(&self.plain_vertices, Self::PLAIN_VERTEX_STRIDE, vertex)
    }

    pub fn shadow_position(&self, vertex: usize) -> [f64; 3] {
        self.position(&self.shadow_vertices, Self::SHADOW_VERTEX_STRIDE, vertex)
    }

    /// The u and the v of a deck vertex.
    pub fn deck_uv(&self, vertex: usize) -> [f32; 2] {
        let at = vertex * Self::DECK_VERTEX_STRIDE + 8;
        [0, 4].map(|offset| f32::from_le_bytes(*self.deck_vertices[at + offset..].first_chunk::<4>().expect("a vertex is whole")))
    }

    /// The tile as bytes, refused if it is not one `decode` would read.
    pub fn encode(&self) -> Result<Vec<u8>, RoadTileError> {
        self.check()?;
        let mut out = Vec::new();
        let u32_of = |count: usize| count as u32;
        out.extend_from_slice(&Self::MAGIC);
        out.extend_from_slice(&Self::VERSION.to_le_bytes());
        for value in [self.zoom, self.x, self.y] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&self.base_height_cm.to_le_bytes());
        for count in [self.objects.len(), self.deck_vertex_count(), self.plain_vertex_count(), self.indices.len(), self.shadow_vertex_count(), self.shadow_indices.len(), self.lines.len(), self.marks.len()] {
            out.extend_from_slice(&u32_of(count).to_le_bytes());
        }
        out.extend_from_slice(&(self.styles.len() as u16).to_le_bytes());
        out.extend_from_slice(&(self.hatches.len() as u16).to_le_bytes());
        debug_assert_eq!(out.len(), Self::HEADER_BYTE_COUNT);

        for style in &self.styles {
            out.extend_from_slice(&[style.colour, 0]);
            for value in [style.width_mm, style.dash_cm, style.gap_cm, style.pair_mm] {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        for object in &self.objects {
            out.extend_from_slice(&(object.id.len() as u16).to_le_bytes());
            out.extend_from_slice(object.id.as_bytes());
            out.extend_from_slice(&object.fragment.to_le_bytes());
            let flags = if object.casts_shadow { Self::CASTS_SHADOW } else { 0 } | if object.takes_shadows { Self::TAKES_SHADOWS } else { 0 };
            out.extend_from_slice(&[object.kind as u8, object.level as u8, flags, object.material]);
            for count in [object.first_vertex, object.vertex_count, object.first_index, object.index_count, object.first_line] {
                out.extend_from_slice(&u32_of(count).to_le_bytes());
            }
            out.extend_from_slice(&(object.line_count as u16).to_le_bytes());
            out.extend_from_slice(&(object.mark_count as u16).to_le_bytes());
            for count in [object.first_mark, object.first_hatch] {
                out.extend_from_slice(&u32_of(count).to_le_bytes());
            }
            out.extend_from_slice(&(object.hatch_count as u16).to_le_bytes());
            out.extend_from_slice(&[0, 0]);
            for count in [object.first_shadow_index, object.shadow_index_count] {
                out.extend_from_slice(&u32_of(count).to_le_bytes());
            }
        }
        for line in &self.lines {
            out.extend_from_slice(&line.style.to_le_bytes());
            out.extend_from_slice(&[0, 0]);
            for value in [line.v0, line.v1, line.u0, line.u1, line.phase] {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        for mark in &self.marks {
            out.extend_from_slice(&[mark.kind as u8, mark.detail, mark.colour, 0]);
            for value in [mark.u, mark.v, mark.turn, mark.width, mark.length, mark.step] {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        for hatch in &self.hatches {
            out.extend_from_slice(&[hatch.colour, hatch.ring.len() as u8, 0, 0]);
            for value in [hatch.stripe, hatch.gap, hatch.turn].into_iter().chain(hatch.ring.iter().flatten().copied()) {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        out.extend_from_slice(&self.deck_vertices);
        out.extend_from_slice(&self.plain_vertices);
        for index in &self.indices {
            out.extend_from_slice(&index.to_le_bytes());
        }
        out.extend_from_slice(&self.shadow_vertices);
        for index in &self.shadow_indices {
            out.extend_from_slice(&index.to_le_bytes());
        }
        Ok(out)
    }

    /// Reads a tile and everything in it, checked: nothing of it names what
    /// is not there, so what comes back may be handed to the GPU as it is.
    pub fn decode(data: &[u8]) -> Result<RoadTile, RoadTileError> {
        let mut reader = Reader { data };
        if reader.bytes(4)? != Self::MAGIC {
            return Err(RoadTileError::BadMagic);
        }
        let version = reader.u32()?;
        if version != Self::VERSION {
            return Err(RoadTileError::UnsupportedVersion(version));
        }
        let (zoom, x, y) = (reader.u32()?, reader.u32()?, reader.u32()?);
        let base_height_cm = reader.u32()? as i32;
        let mut counts = [0usize; 8];
        for count in &mut counts {
            *count = reader.count()?;
        }
        let [object_count, deck_vertex_count, plain_vertex_count, index_count, shadow_vertex_count, shadow_index_count, line_count, mark_count] = counts;
        let style_count = usize::from(reader.u16()?);
        let hatch_count = usize::from(reader.u16()?);

        // A count is the tile's word: nothing is reserved by it before its bytes are there.
        let mut styles = Vec::new();
        for record in reader.many(style_count, Self::STYLE_BYTE_COUNT)?.as_chunks::<{ Self::STYLE_BYTE_COUNT }>().0 {
            let field = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
            styles.push(LineStyle { colour: record[0], width_mm: field(2), dash_cm: field(4), gap_cm: field(6), pair_mm: field(8) });
        }
        let mut objects = Vec::new();
        for _ in 0..object_count {
            let id_byte_count = usize::from(reader.u16()?);
            let id = std::str::from_utf8(reader.bytes(id_byte_count)?).map_err(|_| malformed("an object's id is not text"))?.to_owned();
            let fragment = reader.u32()?;
            let [kind, level, flags, material] = *reader.bytes(4)?.first_chunk::<4>().expect("four bytes");
            let kind = ObjectKind::of(kind).ok_or_else(|| malformed(format!("object {id}: its kind {kind} is none there is")))?;
            if flags & !(Self::CASTS_SHADOW | Self::TAKES_SHADOWS) != 0 {
                return Err(malformed(format!("object {id}: its flags {flags} are none there are")));
            }
            let (first_vertex, vertex_count, first_index, index_count, first_line) = (reader.count()?, reader.count()?, reader.count()?, reader.count()?, reader.count()?);
            let (line_count, mark_count) = (usize::from(reader.u16()?), usize::from(reader.u16()?));
            let (first_mark, first_hatch) = (reader.count()?, reader.count()?);
            let hatch_count = usize::from(reader.u16()?);
            if reader.u16()? != 0 {
                return Err(malformed(format!("object {id}: its spare bytes are not zero")));
            }
            let (first_shadow_index, shadow_index_count) = (reader.count()?, reader.count()?);
            objects.push(RoadObject {
                id,
                fragment,
                kind,
                level: level as i8,
                casts_shadow: flags & Self::CASTS_SHADOW != 0,
                takes_shadows: flags & Self::TAKES_SHADOWS != 0,
                material,
                first_vertex,
                vertex_count,
                first_index,
                index_count,
                first_line,
                line_count,
                first_mark,
                mark_count,
                first_hatch,
                hatch_count,
                first_shadow_index,
                shadow_index_count,
            });
        }
        let mut lines = Vec::new();
        for record in reader.many(line_count, Self::LINE_BYTE_COUNT)?.as_chunks::<{ Self::LINE_BYTE_COUNT }>().0 {
            if record[2..4] != [0, 0] {
                return Err(malformed("a line's spare bytes are not zero"));
            }
            let field = |at: usize| f32::from_le_bytes(*record[at..].first_chunk::<4>().expect("four bytes"));
            lines.push(RoadLine { style: u16::from_le_bytes([record[0], record[1]]), v0: field(4), v1: field(8), u0: field(12), u1: field(16), phase: field(20) });
        }
        let mut marks = Vec::new();
        for record in reader.many(mark_count, Self::MARK_BYTE_COUNT)?.as_chunks::<{ Self::MARK_BYTE_COUNT }>().0 {
            let kind = MarkKind::of(record[0]).ok_or_else(|| malformed(format!("a mark's kind {} is none there is", record[0])))?;
            let field = |at: usize| f32::from_le_bytes(*record[at..].first_chunk::<4>().expect("four bytes"));
            marks.push(RoadMark { kind, detail: record[1], colour: record[2], u: field(4), v: field(8), turn: field(12), width: field(16), length: field(20), step: field(24) });
        }
        let mut hatches = Vec::new();
        for _ in 0..hatch_count {
            let [colour, point_count, ..] = *reader.bytes(4)?.first_chunk::<4>().expect("four bytes");
            let field = |bytes: &[u8; 4]| f32::from_le_bytes(*bytes);
            let [stripe, gap, turn] = *reader.bytes(12)?.as_chunks::<4>().0.first_chunk::<3>().expect("three numbers");
            let ring = reader.many(usize::from(point_count), 8)?.as_chunks::<8>().0.iter().map(|point| [field(point.first_chunk::<4>().expect("four bytes")), field(point.last_chunk::<4>().expect("four bytes"))]).collect();
            hatches.push(RoadHatch { colour, stripe: field(&stripe), gap: field(&gap), turn: field(&turn), ring });
        }
        let deck_vertices = reader.many(deck_vertex_count, Self::DECK_VERTEX_STRIDE)?.to_vec();
        let plain_vertices = reader.many(plain_vertex_count, Self::PLAIN_VERTEX_STRIDE)?.to_vec();
        let indices = reader.many(index_count, 2)?.as_chunks::<2>().0.iter().map(|index| u16::from_le_bytes(*index)).collect();
        let shadow_vertices = reader.many(shadow_vertex_count, Self::SHADOW_VERTEX_STRIDE)?.to_vec();
        let shadow_indices = reader.many(shadow_index_count, 4)?.as_chunks::<4>().0.iter().map(|index| u32::from_le_bytes(*index)).collect();
        if !reader.data.is_empty() {
            return Err(malformed("bytes follow the tile's last section"));
        }
        let tile = RoadTile { zoom, x, y, base_height_cm, styles, objects, lines, marks, hatches, deck_vertices, plain_vertices, indices, shadow_vertices, shadow_indices };
        tile.check()?;
        Ok(tile)
    }

    /// Whether the tile is one: every count within its format's, and nothing
    /// naming a vertex, a line, a mark or a style there is not.
    pub fn check(&self) -> Result<(), RoadTileError> {
        if self.zoom > 24 || self.x >> self.zoom != 0 || self.y >> self.zoom != 0 {
            return Err(malformed("the tile coordinate is outside its zoom"));
        }
        if self.styles.len() > usize::from(u16::MAX) {
            return Err(malformed("more styles than a tile holds"));
        }
        for (at, style) in self.styles.iter().enumerate() {
            if style.width_mm == 0 || (style.dash_cm == 0) != (style.gap_cm == 0) {
                return Err(malformed(format!("style {at}: its sizes are not a line's")));
            }
        }
        for (vertices, stride, name) in [(&self.deck_vertices, Self::DECK_VERTEX_STRIDE, "deck"), (&self.plain_vertices, Self::PLAIN_VERTEX_STRIDE, "plain"), (&self.shadow_vertices, Self::SHADOW_VERTEX_STRIDE, "shadow")] {
            if vertices.len() % stride != 0 {
                return Err(malformed(format!("the {name} vertices are not whole")));
            }
        }
        if (0..self.deck_vertex_count()).any(|vertex| self.deck_uv(vertex).iter().any(|value| !value.is_finite())) {
            return Err(malformed("a deck vertex's u or v is not a number"));
        }
        let within = |first: usize, count: usize, len: usize| first.checked_add(count).is_some_and(|end| end <= len);
        for object in &self.objects {
            let wrong = |what: &str| Err(malformed(format!("object {}: {what}", object.id)));
            if object.id.len() > usize::from(u16::MAX) {
                return wrong("its id is longer than an id may be");
            }
            let is_deck = object.kind == ObjectKind::Deck;
            let vertex_count = if is_deck { self.deck_vertex_count() } else { self.plain_vertex_count() };
            if object.vertex_count > Self::MOST_VERTICES || !within(object.first_vertex, object.vertex_count, vertex_count) {
                return wrong("its vertices are not the tile's");
            }
            if object.index_count % 3 != 0 || !within(object.first_index, object.index_count, self.indices.len()) {
                return wrong("its indices are not whole triangles of the tile's");
            }
            if self.indices[object.first_index..object.first_index + object.index_count].iter().any(|index| usize::from(*index) >= object.vertex_count) {
                return wrong("an index names a vertex there is not");
            }
            // What a deck is painted with: no more of a kind than a fragment is asked about, the tile's, and a deck's alone.
            for (first, count, most, len, name) in [
                (object.first_line, object.line_count, Self::MOST_LINES, self.lines.len(), "lines"),
                (object.first_mark, object.mark_count, Self::MOST_MARKS, self.marks.len(), "marks"),
                (object.first_hatch, object.hatch_count, Self::MOST_HATCHES, self.hatches.len(), "hatches"),
            ] {
                if count > most || !within(first, count, len) || (!is_deck && count != 0) {
                    return wrong(&format!("its {name} are not a deck's of the tile's"));
                }
            }
            if object.shadow_index_count % 3 != 0 || !within(object.first_shadow_index, object.shadow_index_count, self.shadow_indices.len()) {
                return wrong("its shadow indices are not whole triangles of the tile's");
            }
        }
        for (at, line) in self.lines.iter().enumerate() {
            let numbers = [line.v0, line.v1, line.u0, line.u1, line.phase];
            if usize::from(line.style) >= self.styles.len() || numbers.iter().any(|value| !value.is_finite()) || line.v0 >= line.v1 {
                return Err(malformed(format!("line {at}: it is not a run of a style there is")));
            }
        }
        for (at, mark) in self.marks.iter().enumerate() {
            let numbers = [mark.u, mark.v, mark.turn, mark.width, mark.length, mark.step];
            if numbers.iter().any(|value| !value.is_finite()) || mark.width <= 0.0 || mark.length <= 0.0 || mark.step < 0.0 {
                return Err(malformed(format!("mark {at}: its sizes are not a figure's")));
            }
        }
        if self.hatches.len() > usize::from(u16::MAX) {
            return Err(malformed("more hatches than a tile holds"));
        }
        for (at, hatch) in self.hatches.iter().enumerate() {
            let numbers = [hatch.stripe, hatch.gap, hatch.turn].into_iter().chain(hatch.ring.iter().flatten().copied());
            if !(3..=Self::MOST_HATCH_POINTS).contains(&hatch.ring.len()) || numbers.into_iter().any(|value| !value.is_finite()) || hatch.stripe <= 0.0 || hatch.gap < 0.0 {
                return Err(malformed(format!("hatch {at}: it is not stripes in a ring")));
            }
        }
        let shadow_vertex_count = self.shadow_vertex_count();
        if self.shadow_indices.iter().any(|index| *index as usize >= shadow_vertex_count) {
            return Err(malformed("a shadow index names a vertex there is not"));
        }
        Ok(())
    }
}

/// Reads little-endian values in order, each checked to be there.
struct Reader<'a> {
    data: &'a [u8],
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Result<&'a [u8], RoadTileError> {
        let (taken, rest) = self.data.split_at_checked(count).ok_or(RoadTileError::Truncated)?;
        self.data = rest;
        Ok(taken)
    }

    /// `count` records of `size` bytes each.
    fn many(&mut self, count: usize, size: usize) -> Result<&'a [u8], RoadTileError> {
        self.bytes(count.checked_mul(size).ok_or(RoadTileError::Truncated)?)
    }

    fn u16(&mut self) -> Result<u16, RoadTileError> {
        Ok(u16::from_le_bytes(*self.bytes(2)?.first_chunk::<2>().expect("two bytes")))
    }

    fn u32(&mut self) -> Result<u32, RoadTileError> {
        Ok(u32::from_le_bytes(*self.bytes(4)?.first_chunk::<4>().expect("four bytes")))
    }

    /// A count or a place among the tile's records, stored as a `u32`.
    fn count(&mut self) -> Result<usize, RoadTileError> {
        Ok(self.u32()? as usize)
    }
}
