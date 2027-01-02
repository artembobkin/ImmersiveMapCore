// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Keeps a tile's trees out of its buildings and models, each time a tile
//! loads: a cache keeps the trees as they were planted, since the models
//! beside them may be others the next time. What stands is laid on a grid
//! seen from above by its own triangles, cut to the heights of a crown. A
//! tree inside goes, and one whose crown would reach in shrinks and steps
//! aside, or goes too.
//!
//! A model lies whole in the tile of its origin, so where it reaches into the
//! next one that tile has its building's outline alone.

use super::INSTANCE_STRIDE;
use crate::coordinate_space::TILE_EXTENT;
use crate::unification::{ArenaSpan, TREES_SPAN};

/// The side of a grid's cell in metres, and the most cells along a tile: a coarse tile's are larger.
const CELL_METRES: f32 = 0.75;
const MOST_CELLS: f32 = 1100.0;
/// How far past the tile's edge the grid goes on, in metres.
const MARGIN_METRES: f32 = 8.0;
/// The heights a crown is at, in metres: what is only under or over them is no wall to it.
const CROWN_METRES: [f32; 2] = [1.5, 11.0];
/// A crown's radius over the tree's height, the broadleaf model's (the widest of the common ones).
const CROWN_RADIUS_OF_HEIGHT: f32 = 0.45;
/// The least a tree shrinks to, and how far it steps aside, in metres.
const LEAST_SIZE: f32 = 0.6;
const MOST_STEP_METRES: f32 = 2.5;

const OPEN: u8 = 0;
/// Under something over the crowns: a roof, a deck.
const COVERED: u8 = 1;
const WALL: u8 = 2;
/// Covered, and open to the street: under an arch.
const REACHED: u8 = 3;

type Point = [f32; 3];

/// What stands on a tile, seen from above.
pub struct SolidGrid {
    cells: Vec<u8>,
    side: i32,
    /// Cells a tile unit, and the cells of the margin.
    scale: f32,
    margin: f32,
    low: f32,
    high: f32,
}

/// The nearest solid to a place: how far it is and the way from it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Near {
    pub distance: f32,
    pub away: [f32; 2],
}

impl SolidGrid {
    pub fn new(units_per_metre: f32) -> SolidGrid {
        let cell = (CELL_METRES * units_per_metre).max(TILE_EXTENT / MOST_CELLS);
        let margin = (MARGIN_METRES * units_per_metre / cell).ceil();
        let side = ((TILE_EXTENT / cell).ceil() + 2.0 * margin) as i32;
        SolidGrid {
            cells: vec![OPEN; (side * side) as usize],
            side,
            scale: 1.0 / cell,
            margin,
            low: CROWN_METRES[0] * units_per_metre,
            high: CROWN_METRES[1] * units_per_metre,
        }
    }

    /// The triangles of a mesh: its vertices in render space, tile units, and
    /// its corners' vertices. A corner of no vertex is passed over.
    pub fn add(&mut self, positions: &[Point], corners: impl IntoIterator<Item = u32>) {
        let (low, high) = (self.low, self.high);
        let mut corners = corners.into_iter();
        while let (Some(a), Some(b), Some(c)) = (corners.next(), corners.next(), corners.next()) {
            let (Some(&a), Some(&b), Some(&c)) = (positions.get(a as usize), positions.get(b as usize), positions.get(c as usize)) else { continue };
            let top = a[2].max(b[2]).max(c[2]);
            if top <= low || top.is_nan() {
                continue;
            }
            let bottom = a[2].min(b[2]).min(c[2]);
            let cell = |p: Point| ((p[0] * self.scale + self.margin).floor(), (p[1] * self.scale + self.margin).floor());
            // Most of a detailed model's triangles are in one cell.
            let own = cell(a);
            if own == cell(b) && own == cell(c) {
                self.mark(own.0, own.1, if bottom < high { WALL } else { COVERED });
            } else if bottom >= high {
                self.fill([a, b, c], COVERED);
            } else if bottom >= low && top <= high {
                self.fill([a, b, c], WALL);
            } else {
                self.fill([a, b, c], COVERED);
                let cut = cut_at(&cut_at(&[a, b, c], low, 1.0), high, -1.0);
                for i in 2..cut.len() {
                    self.fill([cut[0], cut[i - 1], cut[i]], WALL);
                }
            }
        }
    }

    /// Once every triangle is in: what lies under a roof and cannot be reached
    /// from the open is a building's inside. An arch is reached, a hollow
    /// house is not.
    pub fn close(&mut self) {
        let side = self.side as usize;
        let neighbours = |i: usize| {
            let x = i % side;
            [(x > 0).then(|| i - 1), (x + 1 < side).then_some(i + 1), (i >= side).then(|| i - side), (i < side * (side - 1)).then_some(i + side)]
        };
        let mut queue: Vec<usize> = (0..self.cells.len()).filter(|&i| self.cells[i] == COVERED && neighbours(i).into_iter().flatten().any(|n| self.cells[n] == OPEN)).collect();
        while let Some(i) = queue.pop() {
            if self.cells[i] == COVERED {
                self.cells[i] = REACHED;
                queue.extend(neighbours(i).into_iter().flatten());
            }
        }
    }

    /// The nearest solid within `radius` of a place, in tile units, `None` for none.
    pub fn nearest(&self, x: f32, y: f32, radius: f32) -> Option<Near> {
        let (px, py) = (x * self.scale + self.margin, y * self.scale + self.margin);
        let reach = radius * self.scale;
        let range = |p: f32| ((p - reach).floor() as i32).max(0)..=((p + reach).floor() as i32).min(self.side - 1);
        let (mut best, mut way) = (f32::INFINITY, [0.0, 0.0]);
        for cy in range(py) {
            for cx in range(px) {
                if !matches!(self.cells[(cy * self.side + cx) as usize], WALL | COVERED) {
                    continue;
                }
                // To the cell's nearest point.
                let (dx, dy) = (px - px.clamp(cx as f32, cx as f32 + 1.0), py - py.clamp(cy as f32, cy as f32 + 1.0));
                let squared = dx * dx + dy * dy;
                if squared < best {
                    (best, way) = (squared, [dx, dy]);
                }
            }
        }
        let distance = best.sqrt();
        if distance >= reach {
            return None;
        }
        Some(Near { distance: distance / self.scale, away: if distance == 0.0 { [0.0, 0.0] } else { [way[0] / distance, way[1] / distance] } })
    }

    fn fill(&mut self, points: [Point; 3], value: u8) {
        let points = points.map(|p| [p[0] * self.scale + self.margin, p[1] * self.scale + self.margin]);
        let edges = [(points[0], points[1]), (points[1], points[2]), (points[2], points[0])];
        let least = |axis: usize| points.iter().fold(f32::INFINITY, |m, p| m.min(p[axis]));
        let most = |axis: usize| points.iter().fold(f32::NEG_INFINITY, |m, p| m.max(p[axis]));
        let (min_x, max_x, min_y, max_y) = (least(0), most(0), least(1), most(1));
        let side = self.side as f32;
        if max_x < 0.0 || max_y < 0.0 || min_x >= side || min_y >= side {
            return;
        }
        for (p, q) in edges {
            let steps = (((q[0] - p[0]).abs().max((q[1] - p[1]).abs()) * 2.0).ceil()).max(1.0) as u32;
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                self.mark((p[0] + (q[0] - p[0]) * t).floor(), (p[1] + (q[1] - p[1]) * t).floor(), value);
            }
        }
        // The cells whose middle is inside, row by row.
        for row in (min_y.floor() as i32).max(0)..=(max_y.floor() as i32).min(self.side - 1) {
            let y = row as f32 + 0.5;
            let (mut from, mut to) = (f32::INFINITY, f32::NEG_INFINITY);
            for (p, q) in edges {
                if (p[1] > y) != (q[1] > y) {
                    let x = p[0] + (y - p[1]) / (q[1] - p[1]) * (q[0] - p[0]);
                    (from, to) = (from.min(x), to.max(x));
                }
            }
            if from > to {
                continue;
            }
            for x in ((from - 0.5).ceil() as i32).max(0)..=((to - 0.5).floor() as i32).min(self.side - 1) {
                self.mark(x as f32, row as f32, value);
            }
        }
    }

    /// A cell takes the value where it is the greater, by its column and row.
    fn mark(&mut self, x: f32, y: f32, value: u8) {
        let side = self.side as f32;
        if x >= 0.0 && y >= 0.0 && x < side && y < side {
            let cell = &mut self.cells[y as usize * self.side as usize + x as usize];
            *cell = (*cell).max(value);
        }
    }
}

/// The part of a polygon over a height (`side` 1) or under it (-1).
fn cut_at(points: &[Point], height: f32, side: f32) -> Vec<Point> {
    let mut result = Vec::with_capacity(points.len() + 1);
    for (i, &p) in points.iter().enumerate() {
        let q = points[(i + 1) % points.len()];
        let (p_in, q_in) = ((p[2] - height) * side >= 0.0, (q[2] - height) * side >= 0.0);
        if p_in {
            result.push(p);
        }
        if p_in != q_in {
            let t = (height - p[2]) / (q[2] - p[2]);
            result.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, height]);
        }
    }
    result
}

/// How much wider a tree stands than its model: `treeStretch` of trees.wgsl.
fn crown_stretch(packed: u32) -> f32 {
    let chance = (packed & 0x00FF_FFFF).wrapping_mul(0x85EB_CA6B);
    let slender = ((chance >> 8) & 0xFF) as f32 / 255.0;
    (0.85 + 0.3 * (((chance >> 20) & 0xFF) as f32 / 255.0)) * (1.2 - 0.35 * slender)
}

/// The place and the size a tree keeps beside the solids, `None` for a tree that goes.
pub fn beside(grid: &SolidGrid, x: f32, y: f32, radius: f32, most_step: f32) -> Option<(f32, f32, f32)> {
    let Some(near) = grid.nearest(x, y, radius) else { return Some((x, y, 1.0)) };
    if near.distance == 0.0 {
        return None;
    }
    if near.distance >= radius * LEAST_SIZE {
        return Some((x, y, near.distance / radius));
    }
    // Beside a wall: away from it as far as the smallest crown needs.
    let step = radius * LEAST_SIZE - near.distance;
    if step > most_step {
        return None;
    }
    let (sx, sy) = (x + near.away[0] * step, y + near.away[1] * step);
    grid.nearest(sx, sy, radius * LEAST_SIZE * 0.95).is_none().then_some((sx, sy, LEAST_SIZE))
}

/// Whether a tile's arena has any tree.
pub fn has_trees(spans: &[ArenaSpan]) -> bool {
    spans.get(TREES_SPAN).is_some_and(|span| span.element_count > 0)
}

/// Takes a tile's trees off what stands on `grid`, in its arena: the ones
/// that stay close up, their span and the quarters' starts with them.
pub fn keep_trees_off(grid: &SolidGrid, units_per_metre: f32, arena: &mut [u8], spans: &mut [ArenaSpan], quarter_starts: &mut [u32]) {
    let Some(span) = spans.get_mut(TREES_SPAN) else { return };
    let Some(bytes) = arena.get_mut(span.byte_offset..span.byte_offset + span.byte_count) else { return };
    let count = span.element_count.min(bytes.len() / INSTANCE_STRIDE);
    let float = |bytes: &[u8], at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"));
    let mut kept = 0;
    let starts = quarter_starts.to_vec();
    for i in 0..=count {
        for (start, own) in quarter_starts.iter_mut().zip(&starts) {
            if *own as usize == i {
                *start = kept as u32;
            }
        }
        if i == count {
            break;
        }
        let at = i * INSTANCE_STRIDE;
        let height = float(bytes, at + 8);
        let packed = u32::from_le_bytes(bytes[at + 12..at + 16].try_into().expect("4 bytes"));
        let radius = height * CROWN_RADIUS_OF_HEIGHT * crown_stretch(packed);
        let Some((x, y, size)) = beside(grid, float(bytes, at), float(bytes, at + 4), radius, MOST_STEP_METRES * units_per_metre) else { continue };
        let to = kept * INSTANCE_STRIDE;
        for (part, value) in [x, y, height * size].into_iter().enumerate() {
            bytes[to + part * 4..to + part * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[to + 12..to + 16].copy_from_slice(&packed.to_le_bytes());
        kept += 1;
    }
    span.element_count = kept;
    span.byte_count = kept * INSTANCE_STRIDE;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box of walls and a roof, 100 to 200 units on each axis, a unit a metre.
    fn house() -> SolidGrid {
        let mut grid = SolidGrid::new(8.0);
        let corners = [[100.0, 100.0], [200.0, 100.0], [200.0, 200.0], [100.0, 200.0]];
        let mut positions: Vec<Point> = Vec::new();
        for z in [0.0, 160.0] {
            positions.extend(corners.map(|[x, y]| [x, y, z]));
        }
        let mut triangles = vec![4, 5, 6, 4, 6, 7];
        for i in 0..4u32 {
            let j = (i + 1) % 4;
            triangles.extend([i, j, j + 4, i, j + 4, i + 4]);
        }
        grid.add(&positions, triangles);
        grid.close();
        grid
    }

    #[test]
    fn a_tree_inside_goes_one_beside_a_wall_moves_and_one_far_off_stays() {
        let grid = house();
        assert_eq!(beside(&grid, 150.0, 150.0, 20.0, 20.0), None);
        assert_eq!(beside(&grid, 300.0, 150.0, 20.0, 20.0), Some((300.0, 150.0, 1.0)));
        let (x, _, size) = beside(&grid, 210.0, 150.0, 30.0, 20.0).expect("it steps aside");
        assert!(x > 210.0 && size == LEAST_SIZE, "{x} {size}");
    }

    #[test]
    fn the_kept_trees_close_up_and_the_quarters_follow() {
        let mut arena = Vec::new();
        for x in [150.0f32, 300.0, 160.0, 400.0] {
            crate::trees::TreeInstance::new(crate::geom::V2::new(x, 150.0), 10.0, 0.0, 0.0).write(&mut arena);
        }
        let none = ArenaSpan { byte_offset: 0, byte_count: 0, element_count: 0, index_width: None };
        let mut spans = vec![none; TREES_SPAN + 1];
        spans[TREES_SPAN] = ArenaSpan { byte_count: 64, element_count: 4, ..none };
        let mut starts = [0, 1, 2, 3, 4];
        keep_trees_off(&house(), 8.0, &mut arena, &mut spans, &mut starts);
        assert_eq!(spans[TREES_SPAN].element_count, 2);
        assert_eq!(starts, [0, 0, 1, 1, 2]);
        assert_eq!(f32::from_le_bytes(arena[16..20].try_into().unwrap()), 400.0);
    }
}
