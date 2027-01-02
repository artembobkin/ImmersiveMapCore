// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! What the sunken water's geometry is put together with.

use std::collections::HashMap;

pub(super) const EXTENT: f64 = crate::coordinate_space::TILE_EXTENT_F64;

/// What a vertex belongs to, mirrored by sunken-water.wgsl. From `BUILDING`
/// on it is a building's wall, the rest its colour's place in the palette.
pub mod surface {
    pub const WATER: f32 = 0.0;
    pub const WALL: f32 = 1.0;
    pub const DECK_SIDE: f32 = 2.0;
    pub const DECK_SHADOW: f32 = 3.0;
    pub const VAULT: f32 = 4.0;
    pub const BUILDING: f32 = 16.0;
}

/// The water below the streets with all that is drawn with it, a triangle list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SunkenWaterMesh {
    /// `VERTEX_FLOATS` a vertex: x and y in tile units, render space, the
    /// height over the streets in metres, the surface, and the surface's
    /// outward normal.
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
}

impl SunkenWaterMesh {
    pub const VERTEX_FLOATS: usize = 6;
}

/// The tile's ground vertices by their indices, render space.
pub(super) type Places<'a> = &'a [[f64; 2]];

pub(super) type Triangle = [u32; 3];

/// A place as the edges are told by: the flattening may hold one place twice.
pub(super) fn place_key(p: [f64; 2]) -> (i64, i64) {
    ((p[0] * 16.0).round() as i64, (p[1] * 16.0).round() as i64)
}

/// An edge of an outline by its ends' vertices, with its normal away from what it bounds.
#[derive(Debug, Clone, Copy)]
pub(super) struct BoundingEdge {
    pub a: u32,
    pub b: u32,
    pub normal: [f64; 2],
    pub length: f64,
    /// Lies on the tile's border, where the next tile goes on.
    pub is_border: bool,
}

struct Edge {
    a: u32,
    b: u32,
    opposite: u32,
    count: u32,
}

/// The edges that bound a set of triangles, told by the corners' places: an edge two triangles share is inside.
pub(super) struct BoundaryEdges<'a> {
    places: Places<'a>,
    edges: Vec<Edge>,
    by_ends: HashMap<[(i64, i64); 2], usize>,
}

impl<'a> BoundaryEdges<'a> {
    pub fn new(places: Places<'a>) -> Self {
        BoundaryEdges { places, edges: Vec::new(), by_ends: HashMap::new() }
    }

    fn key(&self, v: u32) -> (i64, i64) {
        place_key(self.places[v as usize])
    }

    pub fn add(&mut self, triangle: Triangle) {
        let keys = triangle.map(|v| self.key(v));
        for i in 0..3 {
            let j = (i + 1) % 3;
            let mut ends = [keys[i], keys[j]];
            if ends[0] == ends[1] {
                continue;
            }
            ends.sort_unstable();
            let next = self.edges.len();
            let index = *self.by_ends.entry(ends).or_insert(next);
            if index == next {
                self.edges.push(Edge { a: triangle[i], b: triangle[j], opposite: triangle[(i + 2) % 3], count: 0 });
            }
            self.edges[index].count += 1;
        }
    }

    /// Each bounding edge with its normal away from the triangle it bounds.
    pub fn bounding(&self) -> Vec<BoundingEdge> {
        let mut found = Vec::new();
        for &Edge { a, b, opposite, count } in &self.edges {
            if count % 2 == 0 {
                continue;
            }
            let (p, q, o) = (self.places[a as usize], self.places[b as usize], self.places[opposite as usize]);
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let length = dx.hypot(dy);
            if length < 1e-3 {
                continue;
            }
            let side = if (o[0] - p[0]) * dy - (o[1] - p[1]) * dx > 0.0 { -1.0 } else { 1.0 };
            let on_border = |axis: usize| (p[axis] <= 0.01 && q[axis] <= 0.01) || (p[axis] >= EXTENT - 0.01 && q[axis] >= EXTENT - 0.01);
            found.push(BoundingEdge { a, b, normal: [side * dy / length, -side * dx / length], length, is_border: on_border(0) || on_border(1) });
        }
        found
    }

    /// The bounding edges joined end to end into closed outlines, the border's among them, the triangles on the left of each.
    pub fn outlines(&self) -> Vec<Vec<BoundingEdge>> {
        let edges: Vec<BoundingEdge> = self
            .bounding()
            .into_iter()
            .map(|edge| {
                // The outward normal is on the right of an edge that has the triangles on its left.
                let (p, q) = (self.places[edge.a as usize], self.places[edge.b as usize]);
                let is_forward = (q[0] - p[0]) * edge.normal[1] - (q[1] - p[1]) * edge.normal[0] < 0.0;
                if is_forward { edge } else { BoundingEdge { a: edge.b, b: edge.a, ..edge } }
            })
            .collect();
        let mut starts: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, edge) in edges.iter().enumerate() {
            starts.entry(self.key(edge.a)).or_default().push(i);
        }
        let mut used = vec![false; edges.len()];
        let mut outlines = Vec::new();
        for first in 0..edges.len() {
            if used[first] {
                continue;
            }
            let mut outline = Vec::new();
            let mut next = Some(first);
            while let Some(i) = next {
                used[i] = true;
                outline.push(edges[i]);
                next = starts.get(&self.key(edges[i].b)).and_then(|from| from.iter().copied().find(|&i| !used[i]));
            }
            outlines.push(outline);
        }
        outlines
    }
}

/// Whether a point lies on a set of triangles: they are kept by the cells of a grid.
pub(super) struct Lookup<'a> {
    places: Places<'a>,
    triangles: &'a [Triangle],
    buckets: Vec<Vec<u32>>,
}

const LOOKUP_CELLS: usize = 64;

fn lookup_cell(value: f64) -> usize {
    ((value / EXTENT * LOOKUP_CELLS as f64).floor().max(0.0) as usize).min(LOOKUP_CELLS - 1)
}

impl<'a> Lookup<'a> {
    pub fn new(places: Places<'a>, triangles: &'a [Triangle]) -> Self {
        let mut buckets = vec![Vec::new(); LOOKUP_CELLS * LOOKUP_CELLS];
        for (index, triangle) in triangles.iter().enumerate() {
            let [a, b, c] = triangle.map(|v| places[v as usize]);
            let range = |axis: usize| lookup_cell(a[axis].min(b[axis]).min(c[axis]))..=lookup_cell(a[axis].max(b[axis]).max(c[axis]));
            for y in range(1) {
                for x in range(0) {
                    buckets[y * LOOKUP_CELLS + x].push(index as u32);
                }
            }
        }
        Lookup { places, triangles, buckets }
    }

    pub fn has(&self, x: f64, y: f64) -> bool {
        self.buckets[lookup_cell(y) * LOOKUP_CELLS + lookup_cell(x)].iter().any(|&index| {
            let [a, b, c] = self.triangles[index as usize].map(|v| self.places[v as usize]);
            let side = |p: [f64; 2], q: [f64; 2]| (q[0] - p[0]) * (y - p[1]) - (q[1] - p[1]) * (x - p[0]);
            let sides = [side(a, b), side(b, c), side(c, a)];
            sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0)
        })
    }
}

/// An edge over the water: its ends, the heights its face goes down to, and the water's depth under them.
#[derive(Debug, Clone, Copy)]
pub(super) struct Face {
    pub ends: [[f64; 2]; 2],
    pub bottoms: [f64; 2],
    pub depths: [f64; 2],
    pub normal: [f64; 2],
}

#[derive(Default)]
pub(super) struct MeshWriter {
    mesh: SunkenWaterMesh,
}

impl MeshWriter {
    pub fn vertex(&mut self, at: [f64; 3], surface: f32, normal: [f64; 2]) -> u32 {
        self.mesh.vertices.extend([at[0] as f32, at[1] as f32, at[2] as f32, surface, normal[0] as f32, normal[1] as f32]);
        (self.mesh.vertices.len() / SunkenWaterMesh::VERTEX_FLOATS) as u32 - 1
    }

    pub fn triangle(&mut self, corners: [u32; 3]) {
        self.mesh.indices.extend(corners);
    }

    pub fn quad(&mut self, corners: [[f64; 3]; 4], surface: f32, normal: [f64; 2]) {
        let [a, b, c, d] = corners.map(|corner| self.vertex(corner, surface, normal));
        self.mesh.indices.extend([a, b, c, a, c, d]);
    }

    /// An upright face under an edge.
    pub fn face(&mut self, face: &Face, surface: f32) {
        let [[ax, ay], [bx, by]] = face.ends;
        self.quad([[ax, ay, 0.0], [bx, by, 0.0], [bx, by, face.bottoms[1]], [ax, ay, face.bottoms[0]]], surface, face.normal);
    }

    /// The shadow of a face on the water. A point casts as far as it stands
    /// over the water: the share of the depth goes in the normal's place.
    pub fn face_shadow(&mut self, face: &Face) {
        let share = |i: usize| (1.0 + face.bottoms[i] / face.depths[i].max(1e-6)).max(0.0);
        let mut corner = |i: usize, share: f64| self.vertex([face.ends[i][0], face.ends[i][1], -face.depths[i]], surface::DECK_SHADOW, [share, 0.0]);
        let [a, b, c, d] = [corner(0, 1.0), corner(1, 1.0), corner(1, share(1)), corner(0, share(0))];
        self.mesh.indices.extend([a, b, c, a, c, d]);
    }

    pub fn finish(self) -> SunkenWaterMesh {
        self.mesh
    }
}
