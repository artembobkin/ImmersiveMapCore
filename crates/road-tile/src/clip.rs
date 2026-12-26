// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! A mesh cut by the tile grid. A vertex is `N` numbers: the first two its
//! place in tiles, to the east and to the north of a corner the whole mesh
//! shares, and the rest whatever rides along with it (a height, a normal, u
//! and v). Where an edge crosses a tile's edge every number is worked out
//! once, along the uncut edge taken in one order whichever tile asks, so the
//! two tiles get the same vertex to the bit, and neither gets an end wall.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Mesh<const N: usize> {
    pub vertices: Vec<[f64; N]>,
    /// A triangle list.
    pub indices: Vec<u32>,
}

impl<const N: usize> Default for Mesh<N> {
    fn default() -> Mesh<N> {
        Mesh { vertices: Vec::new(), indices: Vec::new() }
    }
}

/// The part of `mesh` in the tile whose south west corner is `east` and
/// `north` tiles from the mesh's corner, its places counted from the tile's
/// own: 0 to 1 across it. Vertices that are the same are one.
pub fn clip_to_tile<const N: usize>(mesh: &Mesh<N>, east: f64, north: f64) -> Mesh<N> {
    let mut out = Mesh::default();
    let mut seen: HashMap<[u64; N], u32> = HashMap::new();
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let corners: Vec<[f64; N]> = triangle.iter().map(|index| mesh.vertices[*index as usize]).collect();
        let polygon = clip_ring(corners, east, north);
        if polygon.len() < 3 {
            continue;
        }
        let indices: Vec<u32> = polygon
            .iter()
            .map(|vertex| {
                let mut local = *vertex;
                local[0] -= east;
                local[1] -= north;
                *seen.entry(local.map(f64::to_bits)).or_insert_with(|| {
                    out.vertices.push(local);
                    out.vertices.len() as u32 - 1
                })
            })
            .collect();
        for corner in 1..indices.len() - 1 {
            let fan = [indices[0], indices[corner], indices[corner + 1]];
            if fan[0] != fan[1] && fan[1] != fan[2] && fan[0] != fan[2] {
                out.indices.extend_from_slice(&fan);
            }
        }
    }
    out
}

/// A ring cut to the same tile, its places still counted from the mesh's
/// corner. Empty when nothing of it is in the tile.
pub fn clip_ring<const N: usize>(ring: Vec<[f64; N]>, east: f64, north: f64) -> Vec<[f64; N]> {
    let mut ring = ring;
    for (axis, bound, keeps_greater) in [(0, east, true), (0, east + 1.0, false), (1, north, true), (1, north + 1.0, false)] {
        let inside = |vertex: &[f64; N]| if keeps_greater { vertex[axis] >= bound } else { vertex[axis] <= bound };
        let mut cut = Vec::with_capacity(ring.len() + 1);
        for (at, current) in ring.iter().enumerate() {
            let previous = &ring[(at + ring.len() - 1) % ring.len()];
            match (inside(previous), inside(current)) {
                (true, true) => cut.push(*current),
                (false, true) => {
                    cut.push(crossing(previous, current, axis, bound));
                    cut.push(*current);
                }
                (true, false) => cut.push(crossing(previous, current, axis, bound)),
                (false, false) => {}
            }
        }
        ring = cut;
        if ring.is_empty() {
            break;
        }
    }
    ring
}

/// Where the edge between two vertices crosses `bound` on `axis`: worked out
/// from the same end whichever way the edge is given.
fn crossing<const N: usize>(a: &[f64; N], b: &[f64; N], axis: usize, bound: f64) -> [f64; N] {
    let (from, to) = if a.partial_cmp(b) == Some(std::cmp::Ordering::Greater) { (b, a) } else { (a, b) };
    let share = (bound - from[axis]) / (to[axis] - from[axis]);
    let mut at = [0.0; N];
    for (number, (from, to)) in at.iter_mut().zip(from.iter().zip(to)) {
        *number = from + (to - from) * share;
    }
    at[axis] = bound;
    at
}
