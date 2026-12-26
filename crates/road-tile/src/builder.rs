// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! A tile made of meshes whose places are numbers: shares of the tile to the
//! east and to the north, 0 at its west and south edges and 1 at the others,
//! and metres above the map's plane. The builder puts them on the tile's
//! grid, so a place on an edge two tiles share is given to both as the same
//! number, 1 in one and 0 in the other, and comes back from both the same.

use crate::error::{RoadTileError, malformed};
use crate::tile::{LineStyle, ObjectKind, RoadHatch, RoadLine, RoadMark, RoadObject, RoadTile};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeckVertex {
    pub position: [f64; 3],
    pub normal: [f32; 3],
    pub u: f32,
    pub v: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlainVertex {
    pub position: [f64; 3],
    pub normal: [f32; 3],
}

/// The vertices of an object: a deck's, with u and v, or plain ones.
#[derive(Debug, Clone, PartialEq)]
pub enum Surface {
    Deck(Vec<DeckVertex>),
    Plain(Vec<PlainVertex>),
}

/// The mesh an object casts its shadow by.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShadowMesh {
    pub positions: Vec<[f64; 3]>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjectMesh {
    pub id: String,
    pub fragment: u32,
    pub kind: ObjectKind,
    pub level: i8,
    pub takes_shadows: bool,
    pub material: u8,
    pub surface: Surface,
    /// A triangle list, counted from the object's first vertex.
    pub indices: Vec<u32>,
    pub lines: Vec<RoadLine>,
    pub marks: Vec<RoadMark>,
    pub hatches: Vec<RoadHatch>,
    /// `None` for an object that casts nothing.
    pub shadow: Option<ShadowMesh>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoadTileBuilder {
    pub zoom: u32,
    pub x: u32,
    pub y: u32,
    pub styles: Vec<LineStyle>,
    pub objects: Vec<ObjectMesh>,
}

impl RoadTileBuilder {
    pub fn new(zoom: u32, x: u32, y: u32) -> RoadTileBuilder {
        RoadTileBuilder { zoom, x, y, styles: Vec::new(), objects: Vec::new() }
    }

    /// The tile, refused if a place is past the grid, a height past what a
    /// tile holds over its lowest one, or the tile is not one.
    pub fn build(&self) -> Result<RoadTile, RoadTileError> {
        let centimetres = |metres: f64| (metres * 100.0).round();
        let heights = self.objects.iter().flat_map(|object| {
            let drawn: Vec<f64> = match &object.surface {
                Surface::Deck(vertices) => vertices.iter().map(|vertex| vertex.position[2]).collect(),
                Surface::Plain(vertices) => vertices.iter().map(|vertex| vertex.position[2]).collect(),
            };
            drawn.into_iter().chain(object.shadow.iter().flat_map(|shadow| shadow.positions.iter().map(|position| position[2])))
        });
        let lowest = heights.map(centimetres).fold(f64::INFINITY, f64::min);
        let base = if lowest.is_finite() { lowest } else { 0.0 };
        if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&base) {
            return Err(malformed("the tile's lowest height is not one"));
        }
        let place = |id: &str, position: [f64; 3]| -> Result<[u8; 6], RoadTileError> {
            let height = centimetres(position[2]) - base;
            let (Some(x), Some(y), true) = (RoadTile::grid_step(position[0]), RoadTile::grid_step(position[1]), (0.0..=65_535.0).contains(&height)) else {
                return Err(malformed(format!("object {id}: a vertex at {position:?} is past the tile's grid or its heights")));
            };
            let mut bytes = [0; 6];
            for (axis, stored) in [x, y, height as u16].into_iter().enumerate() {
                bytes[axis * 2..axis * 2 + 2].copy_from_slice(&stored.to_le_bytes());
            }
            Ok(bytes)
        };

        let mut tile = RoadTile {
            zoom: self.zoom,
            x: self.x,
            y: self.y,
            base_height_cm: base as i32,
            styles: self.styles.clone(),
            objects: Vec::new(),
            lines: Vec::new(),
            marks: Vec::new(),
            hatches: Vec::new(),
            deck_vertices: Vec::new(),
            plain_vertices: Vec::new(),
            indices: Vec::new(),
            shadow_vertices: Vec::new(),
            shadow_indices: Vec::new(),
        };
        for object in &self.objects {
            let id = object.id.as_str();
            let (first_vertex, vertex_count) = match &object.surface {
                Surface::Deck(vertices) => {
                    if object.kind != ObjectKind::Deck {
                        return Err(malformed(format!("object {id}: only a deck has a deck's vertices")));
                    }
                    let first = tile.deck_vertex_count();
                    for vertex in vertices {
                        tile.deck_vertices.extend_from_slice(&place(id, vertex.position)?);
                        tile.deck_vertices.extend_from_slice(&octahedral(vertex.normal).map(|byte| byte as u8));
                        tile.deck_vertices.extend_from_slice(&vertex.u.to_le_bytes());
                        tile.deck_vertices.extend_from_slice(&vertex.v.to_le_bytes());
                    }
                    (first, vertices.len())
                }
                Surface::Plain(vertices) => {
                    if object.kind == ObjectKind::Deck {
                        return Err(malformed(format!("object {id}: a deck has a deck's vertices")));
                    }
                    let first = tile.plain_vertex_count();
                    for vertex in vertices {
                        tile.plain_vertices.extend_from_slice(&place(id, vertex.position)?);
                        tile.plain_vertices.extend_from_slice(&octahedral(vertex.normal).map(|byte| byte as u8));
                    }
                    (first, vertices.len())
                }
            };
            let first_index = tile.indices.len();
            for index in &object.indices {
                // An index past the vertices is refused by the tile's own check; one past u16 here.
                tile.indices.push(u16::try_from(*index).map_err(|_| malformed(format!("object {id}: an index names a vertex there is not")))?);
            }
            let first_shadow_index = tile.shadow_indices.len();
            if let Some(shadow) = &object.shadow {
                let first = tile.shadow_vertex_count();
                for position in &shadow.positions {
                    tile.shadow_vertices.extend_from_slice(&place(id, *position)?);
                    tile.shadow_vertices.extend_from_slice(&[0, 0]);
                }
                for index in &shadow.indices {
                    if *index as usize >= shadow.positions.len() {
                        return Err(malformed(format!("object {id}: a shadow index names a vertex there is not")));
                    }
                    tile.shadow_indices.push(first as u32 + index);
                }
            }
            tile.objects.push(RoadObject {
                id: object.id.clone(),
                fragment: object.fragment,
                kind: object.kind,
                level: object.level,
                casts_shadow: object.shadow.is_some(),
                takes_shadows: object.takes_shadows,
                material: object.material,
                first_vertex,
                vertex_count,
                first_index,
                index_count: object.indices.len(),
                first_line: tile.lines.len(),
                line_count: object.lines.len(),
                first_mark: tile.marks.len(),
                mark_count: object.marks.len(),
                first_hatch: tile.hatches.len(),
                hatch_count: object.hatches.len(),
                first_shadow_index,
                shadow_index_count: tile.shadow_indices.len() - first_shadow_index,
            });
            tile.lines.extend_from_slice(&object.lines);
            tile.marks.extend_from_slice(&object.marks);
            tile.hatches.extend_from_slice(&object.hatches);
        }
        tile.check()?;
        Ok(tile)
    }
}

/// A unit normal in two bytes: its place on the octahedron, the lower half
/// folded over the upper, signed normalized.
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
