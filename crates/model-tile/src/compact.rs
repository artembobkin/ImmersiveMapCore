// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Version 7 of the model tile, for models of plain colours. This comment is
//! its reference. Version 6 (`crate::contents`) stays for models with
//! textures and for the tiles baked before.
//!
//! It holds no texture: a vertex has its colour, how shaded it is and the
//! light it belongs to. Every model is a piece whole in itself, its positions
//! in its own box, its colours in its own table, its indices counted from its
//! own first vertex, so a tile is its header and the pieces of its models one
//! after another, put together or taken apart by copying bytes
//! (`assemble`, `pieces`).
//!
//! A piece is written for the way: its vertices column by column, each value
//! as its difference from the one before, which a general compressor (the
//! tile is served gzipped) packs into some 60% of version 6. `decode` makes
//! the vertices and the indices a GPU draws out of it: one mesh for the tile,
//! its indices counted from the tile's first vertex and every vertex saying
//! how tall its model is, so a tile whole in the view is one draw. The models
//! come out of it in the order of the cells of a grid over the tile
//! (`CompactTile::cells`), so what a camera sees of a tile at the view's edge
//! is a few runs of its indices. None of that is in the bytes: the grid is
//! the decoder's (`CompactTile::cells_per_side`), and a tile written before
//! it reads the same.
//!
//! All integers and floats are little-endian, none aligned.
//!
//! Header, `HEADER_BYTE_COUNT` bytes:
//!
//! ```text
//!     0   4 bytes  magic "IMMT"
//!     4   u32      version, 7
//!     8   u32 x 3  tile zoom, x, y
//!     20  u32      model count
//! ```
//!
//! Then the models, each:
//!
//! ```text
//!     0   u32      byte count of the piece, these four included
//!     4   f64 x 2  latitude, longitude of the model's origin, degrees
//!     20  f32      altitude of the origin above the map surface, meters,
//!                  already in the vertices
//!     24  f32 x 3  minimum of the model's bounding box, tile space
//!     36  f32 x 3  maximum of the model's bounding box, tile space
//!     48  u32      vertex count, 65535 at most
//!     52  u32      index count, a multiple of three
//!     56  u16      byte count of the id
//!     58  u16      colour count, 256 at most, in the low fourteen bits. The
//!                  top bit says the vertices have the windows' columns, the
//!                  next (0x4000) that the model casts a shadow of its own
//!                  and the piece ends with its shadow mesh
//!     60  u32      replaced building count
//!     64           the id, UTF-8
//!                  the replaced buildings: u64 element, u32 map tile zoom
//!                  the colours: u8 x 3 each, red, green, blue
//!                  the vertices' columns
//!                  the indices' columns
//!                  the shadow mesh, in a piece that says it has one
//! ```
//!
//! A replaced building's element is as in version 6.
//!
//! The vertices' columns, each of the vertex count:
//!
//! ```text
//!     u16  position x, across the model's box as in version 6
//!     u16  position y
//!     u16  position z
//!     u8   normal, octahedral x (`octahedral`)
//!     u8   normal, octahedral y
//!     u8   colour, a place in the model's table
//!     u8   shade: what the colour is multiplied by, 255 for 1
//!     u8   light: the row of the map's lights the vertex burns by (0 to
//!          23), 255 for none
//! ```
//!
//! A column holds the differences of each value from the one before it (from
//! 0 for the first), wrapping, zigzag coded: 0, -1, 1, -2 as 0, 1, 2, 3. A
//! column of u16 is two of bytes, every low byte and then every high one.
//!
//! The indices are a triangle list, counter-clockwise front faces seen from
//! outside, and the vertices come in the order the indices first name them.
//! So an index is at most the next vertex not yet named, and what is written
//! is how far below that one it lies, 0 for a vertex named for the first
//! time: a u16 column, its low bytes and then its high ones.
//!
//! The corners of a triangle are of one light.
//!
//! The windows of a wall may be drawn, not modelled: the face is plain, and
//! its vertices say where on it they stand, counted in windows. A piece that
//! has such a face has seven more columns after the light's, and says so in
//! the top bit of its colour count:
//!
//! ```text
//!     u16  the bay: how many windows along the wall the vertex stands, in
//!          256ths of one (a column of u16, as a position's)
//!     u16  the storey: how many rows of windows up, in 256ths of one
//!     u8   the window, 0 for a face with none: in its low four bits how
//!          wide it is in sixteenths of a bay (1 to 15), in the next three
//!          how tall, `(2 + n) / 10` of a storey, and in the top bit
//!          whether its head is an arch
//!     u8 x 3  the glass, red, green, blue: three columns
//! ```
//!
//! A window code of 0x20 (width zero) selects a shared surface instead.
//! The two wall coordinates are repeat UVs in 256ths, and the glass bytes
//! are the colour layer, normal layer (255 for none), and strength / 255.
//! Equal layer numbers name a packed layer with the tint in alpha and the
//! tangent-space normal in RGB. Otherwise the colour layer supplies RGB.
//! Unknown layers fall back to plain paint. No image is in the tile.
//!
//! 0x30 identifies a modelled pane. Its first argument is the painted
//! window shape. Its base colour is the glass and the cell identifies the
//! same room as at the painted levels, including for the light lottery.
//!
//! The bay and the storey run evenly between the corners of a face, so a
//! fragment knows which window's cell it is in and where in the cell, and a
//! window stands in the middle of its cell. A face over five windows and
//! three storeys has corners (0, 0), (5, 0), (5, 3) and (0, 3) times 256, or
//! the same counted from any other numbers: a face need not start or end at
//! a cell's edge, and which of a wall's windows are lit at night is told by
//! the cells' whole numbers, so two walls that start from different ones
//! light different windows. The light of such a face is its windows', the
//! row they burn by: the wall itself never burns, and the face's colour is
//! the wall's between the windows.
//!
//! A model that stands in for no building casts a shadow of its own: no box
//! of a building is there to cast it. Such a piece says so in the bit 0x4000
//! of its colour count, and after its indices comes the mesh it casts by,
//! positions alone:
//!
//! ```text
//!     0   u32      shadow vertex count, 65535 at most
//!     4   u32      shadow index count, a multiple of three
//!     8            the shadow vertices' columns: u16 position x, y and z,
//!                  across the model's box and written as the positions above
//!                  the shadow indices' columns, written as the indices above
//! ```
//!
//! The model's box holds the shadow mesh too. Both counts 0 say the model
//! casts by the mesh it is drawn by: a model's coarsest mesh is written so,
//! and its finer ones carry the coarsest as their shadow mesh, so a shadow
//! costs the fewest triangles the model has at every zoom. A model with no
//! such bit casts nothing itself: the buildings it stands in for do.

use crate::error::malformed;
use crate::{ByteWriter, ModelTileContents, ModelTileElement, ModelTileFormatError, ReplacedBuilding};

/// A corner of a model as version 7 keeps it, its place not yet a share of
/// the model's box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompactVertex {
    /// In tile space.
    pub position: [f32; 3],
    /// A unit vector in tile space.
    pub normal: [f32; 3],
    /// A place in the model's colours.
    pub colour: u8,
    /// What the colour is multiplied by, 255 for 1.
    pub shade: u8,
    /// The row of the map's lights it burns by, `CompactTile::UNLIT` for none.
    /// On a face with drawn windows, the row its windows burn by.
    pub light: u8,
    /// Where on a wall with drawn windows the corner stands: the bay and the
    /// storey, in 256ths of a window's cell. Zero on any other face.
    pub wall: [u16; 2],
    /// The drawn window (`CompactTile::window`), 0 for a face with none.
    pub window: u8,
    /// The drawn window's glass, red, green, blue.
    pub glass: [u8; 3],
}

/// The mesh a model casts its shadow by (`CompactModel::shadow`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CompactShadow {
    /// In tile space. With no position and no index the model casts by the
    /// mesh it is drawn by.
    pub positions: Vec<[f32; 3]>,
    /// A triangle list. Corners that come out the same are made one vertex.
    pub indices: Vec<u32>,
}

/// A model to be written: what a baker hands over.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactModel {
    pub id: String,
    pub latitude: f64,
    pub longitude: f64,
    pub altitude_meters: f32,
    pub replaced_buildings: Vec<ReplacedBuilding>,
    pub colours: Vec<[u8; 3]>,
    pub vertices: Vec<CompactVertex>,
    /// A triangle list. Corners that come out the same are made one vertex.
    pub indices: Vec<u32>,
    /// The mesh the model casts a shadow of its own by: for a model that
    /// stands in for no building. `None` casts none.
    pub shadow: Option<CompactShadow>,
}

/// A model of a decoded tile: its description and its part of the tile's
/// vertices and indices.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedModel {
    pub id: String,
    pub latitude: f64,
    pub longitude: f64,
    pub altitude_meters: f32,
    pub replaced_buildings: Vec<ReplacedBuilding>,
    /// The model's first vertex of the tile's.
    pub first_vertex: usize,
    pub vertex_count: usize,
    pub first_index: usize,
    pub index_count: usize,
    /// The model's part of the tile's shadow indices: none for a model that
    /// casts no shadow of its own.
    pub first_shadow_index: usize,
    pub shadow_index_count: usize,
    /// In tile space.
    pub bounds_minimum: [f32; 3],
    pub bounds_maximum: [f32; 3],
}

/// A cell of the grid over a decoded tile: the models whose origins lie in
/// it, as one run of the tile's indices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileCell {
    pub first_index: usize,
    /// 0 for a cell with no model.
    pub index_count: usize,
    /// The box of the cell's models, in tile space: what a camera sees the
    /// cell by. A model is never cut, so the box may reach past the cell's
    /// square and past the tile's.
    pub bounds_minimum: [f32; 3],
    pub bounds_maximum: [f32; 3],
}

/// A tile of version 7, decoded into what a GPU draws.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactTile {
    pub zoom: u32,
    pub x: u32,
    pub y: u32,
    /// In the order of the cells, and in the tile's own order inside a cell.
    pub models: Vec<DecodedModel>,
    /// The cells a side of the grid over the tile (`cells_per_side`).
    pub cells_per_side: u32,
    /// The grid's cells, `cells_per_side` squared, along the Z-order curve
    /// (`cell_order`): the cells one after another are the tile's indices one
    /// after another, so cells next to each other on the curve draw as one
    /// run, and the cells of a quarter are a run of their own. A model lies
    /// in the cell of its origin, as it lies in the tile of its origin, so
    /// the cells over the ground of a finer tile hold that tile's models and
    /// no others: a tile gives a finer one its ground by leaving those cells
    /// out. From zoom 15 down to 12 a cell is the ground of a tile of zoom 16,
    /// and in a deeper tile the ground of a tile a zoom deeper than it.
    pub cells: Vec<TileCell>,
    /// The box of every model, in tile space: what the vertices' positions
    /// are shares of.
    pub bounds_minimum: [f32; 3],
    pub bounds_maximum: [f32; 3],
    /// The vertices, `VERTEX_STRIDE` bytes each:
    ///
    /// ```text
    ///     0   u16 x 3  position, unsigned normalized across the tile's box
    ///     6   i8 x 2   normal, signed normalized, octahedral
    ///     8   u8 x 3   colour, shaded
    ///     11  u8       light, 255 for none
    ///     12  u16 x 2  the bay and the storey of a wall with drawn windows,
    ///                  in 256ths of a window's cell
    ///     16  u8       the drawn window, 0 for none
    ///     17  u8 x 3   the drawn window's glass
    ///     20  u16      the height of the model's top over the ground, whole
    ///                  metres (`model_height`), 0 for one not known
    ///     22  u16      zero
    /// ```
    pub vertices: Vec<u8>,
    /// A triangle list counted from the tile's first vertex, so the tile
    /// draws in one call.
    pub indices: Vec<u32>,
    /// The vertices of the meshes the tile's models cast their own shadows
    /// by, `SHADOW_VERTEX_STRIDE` bytes each: the position as a vertex has
    /// it, u16 x 3 across the tile's box, and two bytes of zero. A model that
    /// casts by the mesh it is drawn by has that mesh's positions here.
    pub shadow_vertices: Vec<u8>,
    /// The shadow meshes' indices, a triangle list counted from the tile's
    /// first shadow vertex, so the models' shadows draw in one call.
    pub shadow_indices: Vec<u32>,
}

impl CompactTile {
    pub const VERSION: u32 = 7;
    pub const HEADER_BYTE_COUNT: usize = 24;
    /// The bytes of a piece before its id.
    pub const MODEL_HEADER_BYTE_COUNT: usize = 64;
    pub const REPLACED_BUILDING_BYTE_COUNT: usize = 12;
    /// The bytes a vertex takes in a piece, and an index.
    pub const PACKED_VERTEX_BYTE_COUNT: usize = 11;
    /// The same in a piece with the windows' columns.
    pub const PACKED_WINDOWED_VERTEX_BYTE_COUNT: usize = 19;
    /// The bit of a piece's colour count that says it has them.
    pub const WINDOWS_FLAG: u16 = 0x8000;
    /// The bit of a piece's colour count that says the model casts a shadow
    /// of its own, and the piece ends with its shadow mesh.
    pub const SHADOW_FLAG: u16 = 0x4000;
    /// The bytes of a shadow mesh before its columns.
    pub const SHADOW_HEADER_BYTE_COUNT: usize = 8;
    pub const PACKED_SHADOW_VERTEX_BYTE_COUNT: usize = 6;
    /// The bytes of a decoded shadow vertex.
    pub const SHADOW_VERTEX_STRIDE: usize = 8;
    pub const PACKED_INDEX_BYTE_COUNT: usize = 2;
    /// The bytes of a decoded vertex.
    pub const VERTEX_STRIDE: usize = 24;
    pub const NORMAL_OFFSET: usize = 6;
    pub const COLOUR_OFFSET: usize = 8;
    pub const LIGHT_OFFSET: usize = 11;
    pub const WALL_OFFSET: usize = 12;
    pub const WINDOW_OFFSET: usize = 16;
    pub const GLASS_OFFSET: usize = 17;
    pub const HEIGHT_OFFSET: usize = 20;
    /// A face mapped from the renderer's shared material library.
    pub const SHARED_SURFACE: u8 = 0x20;
    /// A physical pane lit by the room at the given wall coordinates.
    /// The first glass byte is its corresponding drawn window's shape.
    pub const MODELLED_PANE: u8 = 0x30;
    /// The steps of a window's cell a wall's coordinate counts in.
    pub const WALL_STEPS: f32 = 256.0;
    pub const MOST_VERTICES: usize = 65_535;
    /// The rows of the map's lights.
    pub const LIGHT_COUNT: u8 = 24;
    pub const UNLIT: u8 = 255;

    /// The cells a side of the grid over a tile of `zoom`: more in a coarser
    /// tile, which is more ground, so a cell is some 600 metres of the
    /// equator from zoom 15 down to 12, half that at 16 and a quarter at 17.
    /// Under zoom 12 the grid stays 16 a side. A power of two.
    pub fn cells_per_side(zoom: u32) -> u32 {
        match zoom {
            0..=12 => 16,
            13 => 8,
            14 => 4,
            _ => 2,
        }
    }

    /// The place on the Z-order curve of the cell in `column` and `row` of
    /// the grid, both counted from the tile's corner at (0, 0) of tile
    /// space, its south-west: the bits of the two taken in turn, the
    /// column's lowest.
    /// The cell of the grid of the tile `zoom`/`x`/`y` a model with its
    /// origin at `latitude` and `longitude` lies in, as its place on the
    /// curve. An origin outside the tile is in the cell nearest to it.
    pub fn cell_of_origin(latitude: f64, longitude: f64, zoom: u32, x: u32, y: u32) -> usize {
        let cells = Self::cells_per_side(zoom);
        let tiles = 2f64.powi(zoom as i32);
        let east = (longitude + 180.0) / 360.0 * tiles - f64::from(x);
        let south = (1.0 - latitude.to_radians().tan().asinh() / std::f64::consts::PI) / 2.0 * tiles - f64::from(y);
        let place = |share: f64| ((share * f64::from(cells)).floor().max(0.0) as u32).min(cells - 1);
        Self::cell_order(place(east), place(1.0 - south))
    }

    pub fn cell_order(column: u32, row: u32) -> usize {
        let mut order = 0;
        for bit in 0..16 {
            order |= ((column >> bit) & 1) << (2 * bit) | ((row >> bit) & 1) << (2 * bit + 1);
        }
        order as usize
    }

    /// The height of a model's top over the ground as its vertices say it,
    /// in whole metres from 1 to 4095, which model-tile.wgsl shades its walls
    /// toward the ground by: `top` is the z of the maximum of the model's
    /// box, in tile space, of a model at `latitude` in a tile of `zoom`. 0 is
    /// a height not known.
    pub fn model_height(top: f32, latitude: f64, zoom: u32) -> u32 {
        const EQUATOR_METERS: f64 = 40_075_016.686;
        let meters_per_unit = EQUATOR_METERS * latitude.to_radians().cos() / (f64::from(ModelTileContents::TILE_EXTENT) * 2f64.powi(zoom as i32));
        let meters = f64::from(top) * meters_per_unit;
        if meters.is_finite() { meters.round().clamp(1.0, 4095.0) as u32 } else { 0 }
    }

    /// A drawn window's byte: `width` of the bay and `height` of the storey
    /// it takes, each a share from 0 to 1, taken to the nearest step there
    /// is. Never 0, which is a face with no windows.
    pub fn window(width: f32, height: f32, arched: bool) -> u8 {
        let wide = (width * 16.0).round().clamp(1.0, 15.0) as u8;
        let tall = (height * 10.0 - 2.0).round().clamp(0.0, 7.0) as u8;
        wide | tall << 4 | u8::from(arched) << 7
    }

    /// Reads a tile and everything in it, checked: no index names a vertex
    /// past its model's, no vertex a colour or a light there is not.
    pub fn decode(data: &[u8]) -> Result<CompactTile, ModelTileFormatError> {
        let Pieces { zoom, x, y, models: pieces } = pieces(data)?;
        let mut read = Vec::with_capacity(pieces.len());
        for bytes in pieces {
            read.push(Piece::read(bytes)?);
        }
        // The models in the order of their cells, each cell's as they came.
        let cells_per_side = Self::cells_per_side(zoom);
        let cell_of = |piece: &Piece| Self::cell_of_origin(piece.latitude, piece.longitude, zoom, x, y);
        let mut read: Vec<(usize, Piece)> = read.into_iter().map(|piece| (cell_of(&piece), piece)).collect();
        read.sort_by_key(|(cell, _)| *cell);
        let mut minimum = [f32::INFINITY; 3];
        let mut maximum = [f32::NEG_INFINITY; 3];
        for (_, piece) in &read {
            for axis in 0..3 {
                minimum[axis] = minimum[axis].min(piece.minimum[axis]);
                maximum[axis] = maximum[axis].max(piece.maximum[axis]);
            }
        }
        if read.is_empty() {
            (minimum, maximum) = ([0.0; 3], [0.0; 3]);
        }
        let vertex_count = read.iter().map(|(_, piece)| piece.vertex_count).sum::<usize>();
        let index_count = read.iter().map(|(_, piece)| piece.index_count).sum::<usize>();
        if u32::try_from(vertex_count).is_err() {
            return Err(malformed("the tile has more vertices than an index counts"));
        }
        let mut vertices = vec![0; vertex_count * Self::VERTEX_STRIDE];
        let mut indices = Vec::with_capacity(index_count);
        let mut models = Vec::with_capacity(read.len());
        let mut shadow_vertices = Vec::new();
        let mut shadow_indices = Vec::new();
        let mut first_vertex = 0;
        let mut cells: Vec<TileCell> = Vec::with_capacity((cells_per_side * cells_per_side) as usize);
        let nothing = |first_index| TileCell { first_index, index_count: 0, bounds_minimum: [0.0; 3], bounds_maximum: [0.0; 3] };
        for (cell, piece) in read {
            let first_index = indices.len();
            let end = first_vertex + piece.vertex_count;
            piece.vertices(minimum, maximum, &mut vertices[first_vertex * Self::VERTEX_STRIDE..end * Self::VERTEX_STRIDE])?;
            let height = (Self::model_height(piece.maximum[2], piece.latitude, zoom) as u16).to_le_bytes();
            for vertex in vertices[first_vertex * Self::VERTEX_STRIDE..end * Self::VERTEX_STRIDE].as_chunks_mut::<{ Self::VERTEX_STRIDE }>().0 {
                vertex[Self::HEIGHT_OFFSET..Self::HEIGHT_OFFSET + 2].copy_from_slice(&height);
            }
            piece.indices(first_vertex as u32, &mut indices)?;
            while cells.len() <= cell {
                cells.push(nothing(first_index));
            }
            let own = &mut cells[cell];
            if own.index_count == 0 {
                (own.bounds_minimum, own.bounds_maximum) = (piece.minimum, piece.maximum);
            }
            for axis in 0..3 {
                own.bounds_minimum[axis] = own.bounds_minimum[axis].min(piece.minimum[axis]);
                own.bounds_maximum[axis] = own.bounds_maximum[axis].max(piece.maximum[axis]);
            }
            own.index_count += piece.index_count;
            let first_shadow_index = shadow_indices.len();
            match &piece.shadow {
                None => {}
                // The mesh the model is drawn by: its positions, as decoded.
                Some(shadow) if shadow.index_count == 0 => {
                    let first = (shadow_vertices.len() / Self::SHADOW_VERTEX_STRIDE) as u32;
                    for vertex in vertices[first_vertex * Self::VERTEX_STRIDE..end * Self::VERTEX_STRIDE].as_chunks::<{ Self::VERTEX_STRIDE }>().0 {
                        shadow_vertices.extend_from_slice(&vertex[..6]);
                        shadow_vertices.extend_from_slice(&[0, 0]);
                    }
                    shadow_indices.extend(indices[first_index..].iter().map(|index| first + (*index - first_vertex as u32)));
                }
                Some(shadow) => {
                    let first = shadow_vertices.len() / Self::SHADOW_VERTEX_STRIDE;
                    shadow_vertices.resize((first + shadow.vertex_count) * Self::SHADOW_VERTEX_STRIDE, 0);
                    let out = shadow_vertices[first * Self::SHADOW_VERTEX_STRIDE..].as_chunks_mut::<{ Self::SHADOW_VERTEX_STRIDE }>().0;
                    positions(shadow.vertex_columns, shadow.vertex_count, piece.minimum, piece.maximum, minimum, maximum, out);
                    read_indices(piece.id, shadow.index_columns, shadow.index_count, shadow.vertex_count, first as u32, &mut shadow_indices)?;
                }
            }
            models.push(DecodedModel {
                id: piece.id.to_owned(),
                latitude: piece.latitude,
                longitude: piece.longitude,
                altitude_meters: piece.altitude_meters,
                replaced_buildings: piece.replaced,
                first_vertex,
                vertex_count: piece.vertex_count,
                first_index,
                index_count: piece.index_count,
                first_shadow_index,
                shadow_index_count: shadow_indices.len() - first_shadow_index,
                bounds_minimum: piece.minimum,
                bounds_maximum: piece.maximum,
            });
            first_vertex = end;
        }
        while cells.len() < (cells_per_side * cells_per_side) as usize {
            cells.push(nothing(indices.len()));
        }
        Ok(CompactTile { zoom, x, y, models, cells_per_side, cells, bounds_minimum: minimum, bounds_maximum: maximum, vertices, indices, shadow_vertices, shadow_indices })
    }

    /// A stored position into tile space, column-major
    /// (`ModelTileContents::position_matrix`).
    #[rustfmt::skip]
    pub fn position_matrix(&self) -> [f32; 16] {
        let [min_x, min_y, min_z] = self.bounds_minimum;
        let [max_x, max_y, max_z] = self.bounds_maximum;
        [
            max_x - min_x, 0.0, 0.0, 0.0,
            0.0, max_y - min_y, 0.0, 0.0,
            0.0, 0.0, max_z - min_z, 0.0,
            min_x, min_y, min_z, 1.0,
        ]
    }
}

/// A tile's bytes out of its models' pieces (`CompactModel::piece`).
pub fn assemble<'a>(zoom: u32, x: u32, y: u32, pieces: impl IntoIterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.bytes(&ModelTileContents::MAGIC);
    writer.u32(CompactTile::VERSION);
    writer.u32(zoom);
    writer.u32(x);
    writer.u32(y);
    let mut count = 0;
    let mut body = Vec::new();
    for piece in pieces {
        body.extend_from_slice(piece);
        count += 1;
    }
    writer.u32(count);
    writer.bytes(&body);
    writer.into_data()
}

/// A tile taken apart: its place and the bytes of each of its models' pieces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pieces<'a> {
    pub zoom: u32,
    pub x: u32,
    pub y: u32,
    pub models: Vec<&'a [u8]>,
}

/// Takes a tile apart, its models' pieces not read into.
pub fn pieces(data: &[u8]) -> Result<Pieces<'_>, ModelTileFormatError> {
    let mut reader = Reader { data };
    if reader.bytes(4)? != ModelTileContents::MAGIC {
        return Err(ModelTileFormatError::BadMagic);
    }
    let version = reader.u32()?;
    if version != CompactTile::VERSION {
        return Err(ModelTileFormatError::UnsupportedVersion(version));
    }
    let (zoom, x, y, count) = (reader.u32()?, reader.u32()?, reader.u32()?, reader.u32()?);
    if zoom > 24 || x >= 1 << zoom || y >= 1 << zoom {
        return Err(malformed("the tile coordinate is outside its zoom"));
    }
    let mut models = Vec::new();
    for _ in 0..count {
        let length = Reader { data: reader.data }.u32()? as usize;
        if length < CompactTile::MODEL_HEADER_BYTE_COUNT {
            return Err(malformed("a model's piece is shorter than its header"));
        }
        models.push(reader.bytes(length)?);
    }
    if !reader.data.is_empty() {
        return Err(malformed("bytes follow the tile's last model"));
    }
    Ok(Pieces { zoom, x, y, models })
}

impl CompactModel {
    /// The model's piece: its bytes in every tile that holds it. Its corners
    /// that come out the same are one vertex, the vertices are put in the
    /// order the indices name them, and the triangles stay in theirs.
    pub fn piece(&self) -> Result<Vec<u8>, ModelTileFormatError> {
        let refuse = |reason: &str| Err(malformed(format!("model {}: {reason}", self.id)));
        if self.colours.len() > 256 {
            return refuse("more than 256 colours");
        }
        let windowed = self.vertices.iter().any(|vertex| vertex.window != 0);
        if self.id.len() > usize::from(u16::MAX) {
            return refuse("its id is too long");
        }
        if !self.indices.len().is_multiple_of(3) {
            return refuse("its indices are not whole triangles");
        }
        let mut minimum = [f32::INFINITY; 3];
        let mut maximum = [f32::NEG_INFINITY; 3];
        for vertex in &self.vertices {
            if !vertex.position.iter().chain(&vertex.normal).all(|v| v.is_finite()) {
                return refuse("a vertex is not a number");
            }
            if usize::from(vertex.colour) >= self.colours.len() {
                return refuse("a vertex names a colour there is not");
            }
            if vertex.light != CompactTile::UNLIT && vertex.light >= CompactTile::LIGHT_COUNT {
                return refuse("a vertex names a light there is not");
            }
            for axis in 0..3 {
                minimum[axis] = minimum[axis].min(vertex.position[axis]);
                maximum[axis] = maximum[axis].max(vertex.position[axis]);
            }
        }
        // The model's box holds the mesh it casts by too.
        for position in self.shadow.iter().flat_map(|shadow| &shadow.positions) {
            if !position.iter().all(|v| v.is_finite()) {
                return refuse("a shadow vertex is not a number");
            }
            for axis in 0..3 {
                minimum[axis] = minimum[axis].min(position[axis]);
                maximum[axis] = maximum[axis].max(position[axis]);
            }
        }
        if minimum[0] > maximum[0] {
            (minimum, maximum) = ([0.0; 3], [0.0; 3]);
        }

        let mut order: Vec<Packed> = Vec::new();
        let mut known = std::collections::HashMap::new();
        let mut steps = Vec::with_capacity(self.indices.len());
        for index in &self.indices {
            let Some(vertex) = self.vertices.get(*index as usize) else {
                return refuse("an index names a vertex there is not");
            };
            let packed = Packed::new(vertex, minimum, maximum);
            let next = order.len();
            let place = *known.entry(packed).or_insert_with(|| {
                order.push(packed);
                next
            });
            steps.push(next - place);
        }
        if order.len() > CompactTile::MOST_VERTICES {
            return refuse(&format!("{} vertices, and {} is the most", order.len(), CompactTile::MOST_VERTICES));
        }

        let mut writer = ByteWriter::new();
        writer.f64(self.latitude);
        writer.f64(self.longitude);
        writer.f32(self.altitude_meters);
        for value in minimum.iter().chain(&maximum) {
            writer.f32(*value);
        }
        writer.u32(order.len() as u32);
        writer.u32(steps.len() as u32);
        writer.bytes(&(self.id.len() as u16).to_le_bytes());
        let flags = if windowed { CompactTile::WINDOWS_FLAG } else { 0 } | if self.shadow.is_some() { CompactTile::SHADOW_FLAG } else { 0 };
        writer.bytes(&(self.colours.len() as u16 | flags).to_le_bytes());
        writer.u32(self.replaced_buildings.len() as u32);
        writer.bytes(self.id.as_bytes());
        for replaced in &self.replaced_buildings {
            writer.u64(replaced.element.entry());
            writer.u32(replaced.map_tile_zoom);
        }
        writer.bytes(self.colours.as_flattened());
        for axis in 0..3 {
            let mut last = 0;
            let column: Vec<u16> = order.iter().map(|v| zigzag16(v.position[axis].wrapping_sub(std::mem::replace(&mut last, v.position[axis])))).collect();
            write_planes(&mut writer, &column);
        }
        let bytes_column = |writer: &mut ByteWriter, column: usize| {
            let mut last = 0;
            let bytes: Vec<u8> = order.iter().map(|v| zigzag8(v.bytes[column].wrapping_sub(std::mem::replace(&mut last, v.bytes[column])))).collect();
            writer.bytes(&bytes);
        };
        for column in 0..5 {
            bytes_column(&mut writer, column);
        }
        if windowed {
            for axis in 0..2 {
                let mut last = 0;
                let column: Vec<u16> = order.iter().map(|v| zigzag16(v.wall[axis].wrapping_sub(std::mem::replace(&mut last, v.wall[axis])))).collect();
                write_planes(&mut writer, &column);
            }
            for column in 5..9 {
                bytes_column(&mut writer, column);
            }
        }
        let steps: Vec<u16> = steps.into_iter().map(|step| step as u16).collect();
        write_planes(&mut writer, &steps);
        if let Some(shadow) = &self.shadow {
            if !shadow.indices.len().is_multiple_of(3) {
                return refuse("its shadow indices are not whole triangles");
            }
            let mut order: Vec<[u16; 3]> = Vec::new();
            let mut known = std::collections::HashMap::new();
            let mut steps = Vec::with_capacity(shadow.indices.len());
            for index in &shadow.indices {
                let Some(position) = shadow.positions.get(*index as usize) else {
                    return refuse("a shadow index names a vertex there is not");
                };
                let packed = packed_position(*position, minimum, maximum);
                let next = order.len();
                let place = *known.entry(packed).or_insert_with(|| {
                    order.push(packed);
                    next
                });
                steps.push((next - place) as u16);
            }
            if order.len() > CompactTile::MOST_VERTICES {
                return refuse(&format!("{} shadow vertices, and {} is the most", order.len(), CompactTile::MOST_VERTICES));
            }
            writer.u32(order.len() as u32);
            writer.u32(steps.len() as u32);
            for axis in 0..3 {
                let mut last = 0;
                let column: Vec<u16> = order.iter().map(|v| zigzag16(v[axis].wrapping_sub(std::mem::replace(&mut last, v[axis])))).collect();
                write_planes(&mut writer, &column);
            }
            write_planes(&mut writer, &steps);
        }
        let body = writer.into_data();
        let mut piece = Vec::with_capacity(body.len() + 4);
        piece.extend_from_slice(&(body.len() as u32 + 4).to_le_bytes());
        piece.extend_from_slice(&body);
        Ok(piece)
    }
}

/// A vertex as a piece keeps it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Packed {
    position: [u16; 3],
    /// The normal's two, the colour, the shade, the light, the window, the
    /// glass's three.
    bytes: [u8; 9],
    wall: [u16; 2],
}

impl Packed {
    fn new(vertex: &CompactVertex, minimum: [f32; 3], maximum: [f32; 3]) -> Packed {
        let position = packed_position(vertex.position, minimum, maximum);
        let [x, y] = octahedral(vertex.normal);
        // A face with no windows keeps nothing of them, so two corners that
        // differ only there are one vertex.
        let (wall, [red, green, blue]) = if vertex.window == 0 { ([0; 2], [0; 3]) } else { (vertex.wall, vertex.glass) };
        Packed { position, bytes: [x as u8, y as u8, vertex.colour, vertex.shade, vertex.light, vertex.window, red, green, blue], wall }
    }
}

/// A position in tile space as a piece keeps it: a share of the model's box.
fn packed_position(position: [f32; 3], minimum: [f32; 3], maximum: [f32; 3]) -> [u16; 3] {
    std::array::from_fn(|axis| {
        let size = f64::from(maximum[axis]) - f64::from(minimum[axis]);
        if size <= 0.0 { 0 } else { ((f64::from(position[axis]) - f64::from(minimum[axis])) / size * 65_535.0).round() as u16 }
    })
}

/// A unit vector as two signed normalized bytes: its place on the octahedron
/// |x| + |y| + |z| = 1 seen from above, the lower half folded out over the
/// corners.
pub fn octahedral(normal: [f32; 3]) -> [i8; 2] {
    let [x, y, z] = normal;
    let sum = x.abs() + y.abs() + z.abs();
    if sum <= 0.0 {
        return [0, 0];
    }
    let (x, y) = (x / sum, y / sum);
    let (x, y) = if z < 0.0 { ((1.0 - y.abs()) * 1.0f32.copysign(x), (1.0 - x.abs()) * 1.0f32.copysign(y)) } else { (x, y) };
    [x, y].map(|v| (v * 127.0).round().clamp(-127.0, 127.0) as i8)
}

/// The unit vector of `octahedral`'s two bytes, as the shader reads them.
pub fn from_octahedral(stored: [i8; 2]) -> [f32; 3] {
    let [x, y] = stored.map(|v| (f32::from(v) / 127.0).max(-1.0));
    let z = 1.0 - x.abs() - y.abs();
    let fold = (-z).max(0.0);
    let (x, y) = (x - fold.copysign(x), y - fold.copysign(y));
    let length = (x * x + y * y + z * z).sqrt();
    [x / length, y / length, z / length]
}

fn zigzag16(difference: u16) -> u16 {
    (difference << 1) ^ ((difference as i16 >> 15) as u16)
}

fn zigzag8(difference: u8) -> u8 {
    (difference << 1) ^ ((difference as i8 >> 7) as u8)
}

fn unzigzag16(coded: u16) -> u16 {
    (coded >> 1) ^ (coded & 1).wrapping_neg()
}

fn unzigzag8(coded: u8) -> u8 {
    (coded >> 1) ^ (coded & 1).wrapping_neg()
}

fn write_planes(writer: &mut ByteWriter, column: &[u16]) {
    writer.bytes(&column.iter().map(|v| *v as u8).collect::<Vec<_>>());
    writer.bytes(&column.iter().map(|v| (*v >> 8) as u8).collect::<Vec<_>>());
}

/// A piece's description read and checked, its columns still as written.
struct Piece<'a> {
    id: &'a str,
    latitude: f64,
    longitude: f64,
    altitude_meters: f32,
    minimum: [f32; 3],
    maximum: [f32; 3],
    vertex_count: usize,
    index_count: usize,
    replaced: Vec<ReplacedBuilding>,
    colours: &'a [[u8; 3]],
    /// Whether the vertices have the windows' columns.
    windowed: bool,
    vertex_columns: &'a [u8],
    index_columns: &'a [u8],
    /// The mesh the model casts its own shadow by, if it casts one.
    shadow: Option<ShadowPiece<'a>>,
}

/// A piece's shadow mesh, its columns still as written. No vertex and no
/// index says the model casts by the mesh it is drawn by.
struct ShadowPiece<'a> {
    vertex_count: usize,
    index_count: usize,
    vertex_columns: &'a [u8],
    index_columns: &'a [u8],
}

/// The positions of `count` vertices out of their six columns, shares of a
/// model's box, into the first six bytes of each of `out` as shares of the
/// tile's.
fn positions<const N: usize>(columns: &[u8], count: usize, minimum: [f32; 3], maximum: [f32; 3], tile_minimum: [f32; 3], tile_maximum: [f32; 3], out: &mut [[u8; N]]) {
    let column = |k: usize| &columns[k * count..(k + 1) * count];
    for axis in 0..3 {
        let tile_size = f64::from(tile_maximum[axis]) - f64::from(tile_minimum[axis]);
        let size = f64::from(maximum[axis]) - f64::from(minimum[axis]);
        let (start, step) = if tile_size > 0.0 { ((f64::from(minimum[axis]) - f64::from(tile_minimum[axis])) / tile_size * 65_535.0, size / tile_size) } else { (0.0, 0.0) };
        let (low, high) = (column(axis * 2), column(axis * 2 + 1));
        let mut value = 0u16;
        for ((vertex, low), high) in out.iter_mut().zip(low).zip(high) {
            value = value.wrapping_add(unzigzag16(u16::from_le_bytes([*low, *high])));
            // Both terms are not negative, so adding a half and cutting rounds.
            let place = (start + f64::from(value) * step + 0.5) as u16;
            vertex[axis * 2..axis * 2 + 2].copy_from_slice(&place.to_le_bytes());
        }
    }
}

/// The indices out of their columns, added to `out` counted from `first`
/// before their mesh's first vertex.
fn read_indices(id: &str, columns: &[u8], index_count: usize, vertex_count: usize, first: u32, out: &mut Vec<u32>) -> Result<(), ModelTileFormatError> {
    let (low, high) = columns.split_at(index_count);
    let mut next = 0usize;
    for (low, high) in low.iter().zip(high) {
        let step = usize::from(u16::from_le_bytes([*low, *high]));
        if step > next || (step == 0 && next >= vertex_count) {
            return Err(malformed(format!("model {id}: an index names a vertex there is not")));
        }
        out.push(first + (next - step) as u32);
        next += usize::from(step == 0);
    }
    Ok(())
}

impl<'a> Piece<'a> {
    fn read(data: &'a [u8]) -> Result<Piece<'a>, ModelTileFormatError> {
        let mut reader = Reader { data };
        reader.u32()?;
        let (latitude, longitude, altitude_meters) = (reader.f64()?, reader.f64()?, reader.f32()?);
        let (minimum, maximum) = (reader.vector()?, reader.vector()?);
        let (vertex_count, index_count) = (reader.u32()? as usize, reader.u32()? as usize);
        let (id_length, colour_field) = (usize::from(reader.u16()?), reader.u16()?);
        let windowed = colour_field & CompactTile::WINDOWS_FLAG != 0;
        let casts = colour_field & CompactTile::SHADOW_FLAG != 0;
        let colour_count = usize::from(colour_field & !(CompactTile::WINDOWS_FLAG | CompactTile::SHADOW_FLAG));
        let replaced_count = reader.u32()? as usize;
        let id = std::str::from_utf8(reader.bytes(id_length)?).map_err(|_| malformed("a model's id is not text"))?;
        let wrong = |reason: &str| malformed(format!("model {id}: {reason}"));
        if vertex_count > CompactTile::MOST_VERTICES || colour_count > 256 || !index_count.is_multiple_of(3) {
            return Err(wrong("its counts are not a model's"));
        }
        if !latitude.is_finite()
            || !longitude.is_finite()
            || latitude.abs() > 90.0
            || longitude.abs() > 180.0
            || !altitude_meters.is_finite()
            || !minimum.iter().chain(&maximum).all(|v| v.is_finite())
            || (0..3).any(|axis| minimum[axis] > maximum[axis])
        {
            return Err(wrong("its placement is not a number"));
        }
        let entries = reader.many(replaced_count, CompactTile::REPLACED_BUILDING_BYTE_COUNT)?;
        let mut replaced = Vec::with_capacity(replaced_count);
        for entry in entries.as_chunks::<{ CompactTile::REPLACED_BUILDING_BYTE_COUNT }>().0 {
            let mut entry = Reader { data: entry };
            let (coded, map_tile_zoom) = (entry.u64()?, entry.u32()?);
            let shift = ModelTileContents::REPLACED_BUILDING_KIND_SHIFT;
            let element = ModelTileElement::from_kind(coded >> shift, coded & ((1 << shift) - 1)).ok_or_else(|| wrong("a replaced building is an element of an unknown kind"))?;
            if map_tile_zoom > 24 {
                return Err(wrong("a replaced building is listed for a zoom no map tile has"));
            }
            replaced.push(ReplacedBuilding { element, map_tile_zoom });
        }
        let colours = reader.many(colour_count, 3)?.as_chunks::<3>().0;
        let vertex_columns = reader.many(vertex_count, if windowed { CompactTile::PACKED_WINDOWED_VERTEX_BYTE_COUNT } else { CompactTile::PACKED_VERTEX_BYTE_COUNT })?;
        let index_columns = reader.many(index_count, CompactTile::PACKED_INDEX_BYTE_COUNT)?;
        let shadow = if casts {
            let (vertex_count, index_count) = (reader.u32()? as usize, reader.u32()? as usize);
            if vertex_count > CompactTile::MOST_VERTICES || !index_count.is_multiple_of(3) {
                return Err(wrong("its shadow's counts are not a mesh's"));
            }
            let vertex_columns = reader.many(vertex_count, CompactTile::PACKED_SHADOW_VERTEX_BYTE_COUNT)?;
            let index_columns = reader.many(index_count, CompactTile::PACKED_INDEX_BYTE_COUNT)?;
            Some(ShadowPiece { vertex_count, index_count, vertex_columns, index_columns })
        } else {
            None
        };
        if !reader.data.is_empty() {
            return Err(wrong("bytes follow its indices"));
        }
        Ok(Piece { id, latitude, longitude, altitude_meters, minimum, maximum, vertex_count, index_count, replaced, colours, windowed, vertex_columns, index_columns, shadow })
    }

    /// The vertices as the GPU draws them, their positions shares of the
    /// tile's box, into `out`.
    fn vertices(&self, tile_minimum: [f32; 3], tile_maximum: [f32; 3], out: &mut [u8]) -> Result<(), ModelTileFormatError> {
        let count = self.vertex_count;
        if count == 0 {
            return Ok(());
        }
        let out = out.as_chunks_mut::<{ CompactTile::VERTEX_STRIDE }>().0;
        let column = |k: usize| &self.vertex_columns[k * count..(k + 1) * count];
        positions(self.vertex_columns, count, self.minimum, self.maximum, tile_minimum, tile_maximum, out);
        for k in 0..2 {
            let mut value = 0u8;
            for (vertex, coded) in out.iter_mut().zip(column(6 + k)) {
                value = value.wrapping_add(unzigzag8(*coded));
                vertex[CompactTile::NORMAL_OFFSET + k] = value;
            }
        }
        let (mut colour, mut shade, mut light) = (0u8, 0u8, 0u8);
        for (((vertex, c), s), l) in out.iter_mut().zip(column(8)).zip(column(9)).zip(column(10)) {
            colour = colour.wrapping_add(unzigzag8(*c));
            shade = shade.wrapping_add(unzigzag8(*s));
            light = light.wrapping_add(unzigzag8(*l));
            let Some(base) = self.colours.get(usize::from(colour)) else {
                return Err(malformed(format!("model {}: a vertex names a colour there is not", self.id)));
            };
            if light != CompactTile::UNLIT && light >= CompactTile::LIGHT_COUNT {
                return Err(malformed(format!("model {}: a vertex names a light there is not", self.id)));
            }
            for (k, channel) in base.iter().enumerate() {
                vertex[CompactTile::COLOUR_OFFSET + k] = ((u32::from(*channel) * u32::from(shade) + 127) / 255) as u8;
            }
            vertex[CompactTile::LIGHT_OFFSET] = light;
        }
        // A piece without the columns leaves the eight bytes as they came, zero.
        // The four after them are the decoder's (`CompactTile::decode`).
        if self.windowed {
            for axis in 0..2 {
                let (low, high) = (column(11 + axis * 2), column(12 + axis * 2));
                let mut value = 0u16;
                for ((vertex, low), high) in out.iter_mut().zip(low).zip(high) {
                    value = value.wrapping_add(unzigzag16(u16::from_le_bytes([*low, *high])));
                    vertex[CompactTile::WALL_OFFSET + axis * 2..CompactTile::WALL_OFFSET + axis * 2 + 2].copy_from_slice(&value.to_le_bytes());
                }
            }
            for k in 0..4 {
                let mut value = 0u8;
                for (vertex, coded) in out.iter_mut().zip(column(15 + k)) {
                    value = value.wrapping_add(unzigzag8(*coded));
                    vertex[CompactTile::WINDOW_OFFSET + k] = value;
                }
            }
        }
        Ok(())
    }

    /// The indices, added to `out` counted from the tile's first vertex:
    /// `first` is the model's own first vertex of the tile's.
    fn indices(&self, first: u32, out: &mut Vec<u32>) -> Result<(), ModelTileFormatError> {
        read_indices(self.id, self.index_columns, self.index_count, self.vertex_count, first, out)
    }
}

/// Reads little-endian values in order, each checked to be there.
struct Reader<'a> {
    data: &'a [u8],
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Result<&'a [u8], ModelTileFormatError> {
        let (bytes, rest) = self.data.split_at_checked(count).ok_or(ModelTileFormatError::Truncated)?;
        self.data = rest;
        Ok(bytes)
    }

    /// `count` things of `size` bytes, the product checked.
    fn many(&mut self, count: usize, size: usize) -> Result<&'a [u8], ModelTileFormatError> {
        self.bytes(count.checked_mul(size).ok_or(ModelTileFormatError::Truncated)?)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ModelTileFormatError> {
        let (array, rest) = self.data.split_first_chunk::<N>().ok_or(ModelTileFormatError::Truncated)?;
        self.data = rest;
        Ok(*array)
    }

    fn u16(&mut self) -> Result<u16, ModelTileFormatError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32, ModelTileFormatError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64, ModelTileFormatError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    fn f32(&mut self) -> Result<f32, ModelTileFormatError> {
        Ok(f32::from_bits(self.u32()?))
    }

    fn f64(&mut self) -> Result<f64, ModelTileFormatError> {
        Ok(f64::from_bits(self.u64()?))
    }

    fn vector(&mut self) -> Result<[f32; 3], ModelTileFormatError> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }
}
