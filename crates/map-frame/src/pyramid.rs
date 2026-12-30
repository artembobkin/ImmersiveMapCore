// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Which tiles of a pyramid of its own, the buildings' or the models', a
//! frame shows over the map's ground, a port of the Swift `PyramidCoverage`.
//!
//! The pyramid follows the map's rings (`view::coverage`): the ground of a
//! target is shown by the pyramid's tiles of the target's own zoom, so a far
//! ring, coarser on the map, is coarser here too. A tile shows its own zoom's
//! data and no other's: ground in a zoom the pyramid does not have is bare.
//! One thing the pyramid has that the map may not: zooms deeper than the
//! map's tileset. The targets of the frame's finest zoom then stand for the
//! camera's zoom, which the map draws stretched, and the pyramid shows its
//! tiles of that zoom.
//!
//! The rings alone decide a tile's zoom: nothing gets coarser with the
//! distance from the camera's eye.
//!
//! The map may place a far ring's coarse tile partly under a nearer ring's
//! finer ones, and its stencil keeps the finer. Buildings and models have no
//! such order, so here each piece of ground is in one tile: a coarse tile
//! with a finer one in it gives its ground to its children.
//!
//! `squares_flat` and `neighbours_flat` take the same as flat `i32` arrays
//! of z, x, y, wrap, for a host that calls across a binding.

use std::collections::HashSet;
use std::ops::RangeInclusive;

use crate::planner::{Slot, T};

/// Ints per square of the flat arrays.
pub const SQUARE_STRIDE: usize = 4;

/// The tiles over the frame's targets, in the targets' order, each once and
/// no two on the same ground. `base_zoom` is the zoom of the frame's finest
/// targets.
pub fn squares(targets: &[Slot], base_zoom: i32, camera_zoom: f64, zooms: &RangeInclusive<i32>) -> Vec<Slot> {
    let deepest = (camera_zoom.max(0.0) as i32).min(*zooms.end());
    let mut own = Vec::new();
    for &target in targets.iter().filter(|target| target.tile.z >= *zooms.start()) {
        if target.tile.z == base_zoom && target.tile.z < deepest {
            add_descendants(target, deepest, &mut own);
        } else if let Some(tile) = target.tile.parent_at(target.tile.z.min(*zooms.end())) {
            own.push(Slot { tile, wrap: target.wrap });
        }
    }
    disjoint(&own)
}

/// The squares that a tile standing next to `squares` lies in, for what
/// reaches over its tile's edge into the view: one ring round each, of its
/// zoom, off the ground the squares have. They stay inside the rings the
/// pyramid shows tiles in (`reach` tiles of `base_zoom` round the tile
/// `center`, `None` for no bound), so nothing stands past them.
pub fn neighbours(squares: &[Slot], base_zoom: i32, center: (i32, i32), reach: Option<i32>) -> Vec<Slot> {
    let taken: HashSet<Slot> = squares.iter().copied().collect();
    let is_on_taken_ground = |square: Slot| (0..=square.tile.z).any(|zoom| square.tile.parent_at(zoom).is_some_and(|tile| taken.contains(&Slot { tile, wrap: square.wrap })));
    let mut seen = taken.clone();
    let mut all = squares.to_vec();
    for &square in squares {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let Some(neighbour) = offset(square, dx, dy) else { continue };
                if seen.insert(neighbour) && reach.is_none_or(|reach| is_within(reach, center, base_zoom, neighbour)) && !is_on_taken_ground(neighbour) {
                    all.push(neighbour);
                }
            }
        }
    }
    // A coarse neighbour may hold finer squares: its other children are the
    // neighbours there.
    let mut out = disjoint(&all);
    out.retain(|square| !taken.contains(square));
    out
}

/// The squares with every one that holds another given to its children, down
/// to where no two share ground, each once, in their order.
pub fn disjoint(squares: &[Slot]) -> Vec<Slot> {
    fn add(square: Slot, holders: &HashSet<Slot>, seen: &mut HashSet<Slot>, out: &mut Vec<Slot>) {
        if holders.contains(&square) {
            for tile in square.tile.children() {
                add(Slot { tile, wrap: square.wrap }, holders, seen, out);
            }
        } else if seen.insert(square) {
            out.push(square);
        }
    }
    let holders = holders(squares);
    let (mut seen, mut out) = (HashSet::new(), Vec::new());
    for &square in squares {
        add(square, &holders, &mut seen, &mut out);
    }
    out
}

/// Every tile that holds one of `squares` and is not it.
fn holders(squares: &[Slot]) -> HashSet<Slot> {
    let mut holders = HashSet::new();
    for square in squares {
        for zoom in (0..square.tile.z).rev() {
            let Some(tile) = square.tile.parent_at(zoom) else { break };
            if !holders.insert(Slot { tile, wrap: square.wrap }) {
                break;
            }
        }
    }
    holders
}

fn add_descendants(square: Slot, zoom: i32, out: &mut Vec<Slot>) {
    if square.tile.z >= zoom {
        out.push(square);
        return;
    }
    for tile in square.tile.children() {
        add_descendants(Slot { tile, wrap: square.wrap }, zoom, out);
    }
}

/// The square `dx` columns and `dy` rows away, `None` past the world's top
/// and bottom. The world wraps in x: past its edge the neighbour is the first
/// column of the next copy.
fn offset(square: Slot, dx: i32, dy: i32) -> Option<Slot> {
    let side = 1 << square.tile.z;
    let (x, y) = (square.tile.x + dx, square.tile.y + dy);
    (0..side).contains(&y).then(|| Slot { tile: T { z: square.tile.z, x: x.rem_euclid(side), y }, wrap: square.wrap + x.div_euclid(side) })
}

/// Whether a square has ground within `reach` tiles of `base_zoom` of the
/// tile `center`, which is in the world's own copy.
fn is_within(reach: i32, center: (i32, i32), base_zoom: i32, square: Slot) -> bool {
    let shift = base_zoom - square.tile.z;
    let touches = |value: i32, center: i32| {
        let value = i64::from(value);
        let (first, last) = if shift >= 0 { (value << shift, ((value + 1) << shift) - 1) } else { (value >> -shift, value >> -shift) };
        first <= i64::from(center) + i64::from(reach) && last >= i64::from(center) - i64::from(reach)
    };
    touches(square.tile.x + square.wrap * (1 << square.tile.z), center.0) && touches(square.tile.y, center.1)
}

fn read_squares(flat: &[i32]) -> Vec<Slot> {
    flat.as_chunks::<SQUARE_STRIDE>().0.iter().map(|&[z, x, y, wrap]| Slot { tile: T { z, x, y }, wrap }).collect()
}

fn write_squares(squares: &[Slot]) -> Vec<i32> {
    squares.iter().flat_map(|s| [s.tile.z, s.tile.x, s.tile.y, s.wrap]).collect()
}

/// `squares` over flat arrays, for a pyramid of the zooms `coarsest` to
/// `deepest`.
pub fn squares_flat(targets: &[i32], base_zoom: i32, camera_zoom: f64, coarsest: i32, deepest: i32) -> Vec<i32> {
    write_squares(&squares(&read_squares(targets), base_zoom, camera_zoom, &(coarsest..=deepest)))
}

/// `neighbours` over flat arrays. A negative `reach` is no bound.
pub fn neighbours_flat(squares: &[i32], base_zoom: i32, center_x: i32, center_y: i32, reach: i32) -> Vec<i32> {
    write_squares(&neighbours(&read_squares(squares), base_zoom, (center_x, center_y), (reach >= 0).then_some(reach)))
}

#[cfg(test)]
mod tests {
    use map_geo::FlatRenderState;

    use super::*;

    const ZOOMS: RangeInclusive<i32> = 13..=16;
    const CELL: T = T { z: 14, x: 10707, y: 7004 };

    fn slot(tile: T) -> Slot {
        Slot { tile, wrap: 0 }
    }

    fn slots(tiles: &[T]) -> Vec<Slot> {
        tiles.iter().copied().map(slot).collect()
    }

    const FLAT: FlatRenderState = FlatRenderState { pan: [0.0, 0.0], render_map_size: 65536.0 };
    /// The square of `out` over the point, which is in view.
    fn zoom_at(out: &[Slot], x: f64, y: f64) -> i32 {
        let over: Vec<&Slot> = out
            .iter()
            .filter(|square| {
                let [left, bottom, size] = FLAT.tile_origin_and_size(square.tile.x, square.tile.y, square.tile.z, square.wrap);
                (left..left + size).contains(&x) && (bottom..bottom + size).contains(&y)
            })
            .collect();
        assert_eq!(over.len(), 1, "one tile over {x}, {y}");
        over[0].tile.z
    }

    #[test]
    fn the_point_looked_at_is_in_the_cameras_zoom() {
        for zoom in [14.0, 15.0, 16.0, 16.9] {
            let base = (zoom as i32).min(15);
            let target = T { z: base, x: 1 << (base - 1), y: (1 << (base - 1)) - 1 };
            let out = squares(&slots(&[target]), base, zoom, &ZOOMS);
            assert_eq!(zoom_at(&out, 0.0, 0.0), zoom as i32);
        }
    }

    #[test]
    fn a_target_is_shown_in_its_own_zoom() {
        let far = T { z: 13, x: 4000, y: 2000 };
        let farther = T { z: 12, x: 1000, y: 1000 };
        assert_eq!(squares(&slots(&[CELL, far, farther]), 14, 14.9, &ZOOMS), slots(&[CELL, far]), "nothing under the coarsest zoom");
        assert_eq!(squares(&[slot(CELL), Slot { tile: CELL, wrap: 1 }], 14, 14.0, &ZOOMS).len(), 2, "each copy of the world");
    }

    /// The map's tileset ends at zoom 15 and is stretched past it.
    #[test]
    fn the_finest_targets_stand_for_the_cameras_zoom() {
        let base = CELL.children()[0];
        let far = T { z: 14, x: 4000, y: 2000 };
        let mut expected = base.children().to_vec();
        expected.push(far);
        assert_eq!(squares(&slots(&[base, far]), 15, 16.2, &ZOOMS), slots(&expected));
        assert_eq!(squares(&slots(&[base, far]), 15, 18.0, &ZOOMS), slots(&expected), "the deepest zoom is stretched");
        assert_eq!(squares(&slots(&[base, far]), 15, 15.9, &ZOOMS), slots(&[base, far]));
    }

    #[test]
    fn a_coarse_tile_over_a_finer_one_gives_its_ground_to_its_children() {
        let children = CELL.children();
        assert_eq!(squares(&slots(&[children[2], CELL]), 15, 15.0, &ZOOMS), slots(&[children[2], children[0], children[1], children[3]]));
        assert_eq!(disjoint(&slots(&[CELL, CELL])), slots(&[CELL]));
    }

    #[test]
    fn neighbours_stand_off_the_taken_ground_and_within_reach() {
        let around = neighbours(&slots(&[CELL]), 14, (CELL.x, CELL.y), None);
        assert_eq!(around.len(), 8);
        assert!(neighbours(&slots(&[CELL]), 14, (CELL.x, CELL.y), Some(0)).is_empty());
        let mixed = slots(&[CELL.children()[0], CELL.children()[1], CELL.children()[2], CELL.children()[3], T { x: CELL.x + 1, ..CELL }]);
        let all = [mixed.clone(), neighbours(&mixed, 15, (CELL.x * 2, CELL.y * 2), None)].concat();
        assert_eq!(disjoint(&all), all, "no two on the same ground");
    }

    #[test]
    fn a_neighbour_past_the_worlds_edge_is_in_the_next_copy() {
        let around = neighbours(&slots(&[T { z: 13, x: 0, y: 0 }]), 13, (0, 0), None);
        assert_eq!(around.len(), 5, "none past the top");
        assert!(around.contains(&Slot { tile: T { z: 13, x: 8191, y: 0 }, wrap: -1 }));
    }

    #[test]
    fn the_flat_arrays_say_the_same() {
        assert_eq!(squares_flat(&[14, CELL.x, CELL.y, -1], 14, 14.0, 13, 16), [14, CELL.x, CELL.y, -1]);
        assert_eq!(neighbours_flat(&[14, CELL.x, CELL.y, 0], 14, CELL.x, CELL.y, -1).len(), 8 * SQUARE_STRIDE);
    }
}
