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
//! The rings are round the point the camera looks at and bound the detail.
//! Inside them it falls with the distance from the eye (`Distance`): the
//! same ground twice as far takes half the screen, and a tile a zoom coarser
//! shows it as finely.
//!
//! The map may place a far ring's coarse tile partly under a nearer ring's
//! finer ones, and its stencil keeps the finer. Buildings and models have no
//! such order, so here each piece of ground is in one tile: a coarse tile
//! with a finer one in it gives its ground to its children.
//!
//! `squares_flat`, `without_past_coarsest_flat` and `neighbours_flat` take the same as flat `i32` arrays of
//! z, x, y, wrap, for a host that calls across a binding.

use std::collections::HashSet;
use std::ops::RangeInclusive;

use map_geo::FlatRenderState;

use crate::planner::{Slot, T};

/// Ints per square of the flat arrays.
pub const SQUARE_STRIDE: usize = 4;

/// How far past the change a tile's children stay, in zooms, when they were
/// there the last frame: a camera that trembles at the distance of a change
/// does not swap them back and forth.
const KEEP_MARGIN: f64 = 0.05;

/// How the detail falls with the distance from the eye.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Distance {
    /// The eye in the flat render world, whose origin is the point the camera looks at.
    pub eye: [f64; 3],
    pub flat: FlatRenderState,
    /// How many zooms coarser the ground is shown for each doubling of its
    /// distance, from the camera's zoom at the point looked at. 1 keeps the
    /// detail the same size on the screen, 0 leaves the rings' zooms.
    pub zoom_drop: f64,
    /// The zoom the distance takes no tile under.
    pub coarsest: i32,
}

impl Distance {
    /// Whether the distance takes any detail at all.
    fn falls(&self) -> bool {
        self.zoom_drop > 0.0 && self.eye.iter().any(|&value| value != 0.0)
    }

    /// The zoom wanted at the point of `square` nearest to the eye.
    fn wanted_zoom(&self, square: Slot, camera_zoom: f64) -> f64 {
        let [x, y, size] = self.flat.tile_origin_and_size(square.tile.x, square.tile.y, square.tile.z, square.wrap);
        let [eye_x, eye_y, eye_z] = self.eye;
        let (dx, dy) = (eye_x - eye_x.clamp(x, x + size), eye_y - eye_y.clamp(y, y + size));
        let squared = |x: f64, y: f64| x * x + y * y + eye_z * eye_z;
        // Half the logarithm of the squares is the logarithm of the distances.
        camera_zoom - self.zoom_drop * 0.5 * (squared(dx, dy) / squared(eye_x, eye_y)).log2()
    }

    /// `squares` with each given to the coarsest tile over it that is as
    /// fine as its distance wants. The nearest point of a tile is no farther
    /// than that of any tile in it, so the squares under a tile taken all
    /// take it, and no two share ground after it if none did before.
    /// `last` are the squares of the last frame.
    fn coarsened(&self, squares: Vec<Slot>, camera_zoom: f64, last: &[Slot]) -> Vec<Slot> {
        if !self.falls() {
            return squares;
        }
        let split = holders(last);
        let mut seen = HashSet::new();
        let coarse = |square: Slot| {
            (self.coarsest..square.tile.z)
                .filter_map(|zoom| square.tile.parent_at(zoom).map(|tile| Slot { tile, wrap: square.wrap }))
                .find(|tile| {
                    let margin = if split.contains(tile) { KEEP_MARGIN } else { 0.0 };
                    self.wanted_zoom(*tile, camera_zoom) < f64::from(tile.tile.z + 1) - margin
                })
                .unwrap_or(square)
        };
        squares.into_iter().map(coarse).filter(|&square| seen.insert(square)).collect()
    }
}

/// The tiles over the frame's targets, in the targets' order, each once and
/// no two on the same ground. `base_zoom` is the zoom of the frame's finest
/// targets, `last` what this gave for the last frame, empty for the first.
pub fn squares(targets: &[Slot], base_zoom: i32, camera_zoom: f64, zooms: &RangeInclusive<i32>, distance: &Distance, last: &[Slot]) -> Vec<Slot> {
    let deepest = (camera_zoom.max(0.0) as i32).min(*zooms.end());
    let mut own = Vec::new();
    for &target in targets.iter().filter(|target| target.tile.z >= *zooms.start()) {
        if target.tile.z == base_zoom && target.tile.z < deepest {
            add_descendants(target, deepest, &mut own);
        } else if let Some(tile) = target.tile.parent_at(target.tile.z.min(*zooms.end())) {
            own.push(Slot { tile, wrap: target.wrap });
        }
    }
    let distance = Distance { coarsest: distance.coarsest.max(*zooms.start()), ..*distance };
    distance.coarsened(disjoint(&own), camera_zoom, last)
}

/// `squares` without the ones so far that their distance wants a tile more
/// than `zooms` coarser than the coarsest the pyramid has: detail that far
/// is finer than the screen shows it. The ones among `last`, the squares of
/// the last frame, stay a little longer, so a camera that trembles at the
/// distance does not flick them on and off.
pub fn without_past_coarsest(squares: &[Slot], zooms: f64, camera_zoom: f64, distance: &Distance, last: &[Slot]) -> Vec<Slot> {
    if !distance.falls() {
        return squares.to_vec();
    }
    let last: HashSet<Slot> = last.iter().copied().collect();
    let is_past = |square: Slot| {
        let margin = if last.contains(&square) { KEEP_MARGIN } else { 0.0 };
        distance.wanted_zoom(square, camera_zoom) < f64::from(distance.coarsest) - zooms - margin
    };
    squares.iter().copied().filter(|&square| !is_past(square)).collect()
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
#[allow(clippy::too_many_arguments)]
pub fn squares_flat(targets: &[i32], base_zoom: i32, camera_zoom: f64, coarsest: i32, deepest: i32, distance: &Distance, last: &[i32]) -> Vec<i32> {
    write_squares(&squares(&read_squares(targets), base_zoom, camera_zoom, &(coarsest..=deepest), distance, &read_squares(last)))
}

/// `without_past_coarsest` over flat arrays.
pub fn without_past_coarsest_flat(squares: &[i32], zooms: f64, camera_zoom: f64, distance: &Distance, last: &[i32]) -> Vec<i32> {
    write_squares(&without_past_coarsest(&read_squares(squares), zooms, camera_zoom, distance, &read_squares(last)))
}

/// `neighbours` over flat arrays. A negative `reach` is no bound.
pub fn neighbours_flat(squares: &[i32], base_zoom: i32, center_x: i32, center_y: i32, reach: i32) -> Vec<i32> {
    write_squares(&neighbours(&read_squares(squares), base_zoom, (center_x, center_y), (reach >= 0).then_some(reach)))
}

#[cfg(test)]
mod tests {
    use super::{squares as squares_by_distance, *};

    const ZOOMS: RangeInclusive<i32> = 13..=16;
    const CELL: T = T { z: 14, x: 10707, y: 7004 };

    fn slot(tile: T) -> Slot {
        Slot { tile, wrap: 0 }
    }

    fn slots(tiles: &[T]) -> Vec<Slot> {
        tiles.iter().copied().map(slot).collect()
    }

    const FLAT: FlatRenderState = FlatRenderState { pan: [0.0, 0.0], render_map_size: 65536.0 };
    const RINGS_ALONE: Distance = Distance { eye: [0.0, 0.0, 1.0], flat: FLAT, zoom_drop: 0.0, coarsest: 13 };

    /// The rings' own zooms, the distance taking nothing.
    fn squares(targets: &[Slot], base_zoom: i32, camera_zoom: f64, zooms: &RangeInclusive<i32>) -> Vec<Slot> {
        squares_by_distance(targets, base_zoom, camera_zoom, zooms, &RINGS_ALONE, &[])
    }

    /// The zoom 15 tiles round the origin, `rings` each way, the tiles 2 units wide.
    fn ground(rings: i32) -> Vec<Slot> {
        (-rings..rings).flat_map(|y| (-rings..rings).map(move |x| slot(T { z: 15, x: 16384 + x, y: 16384 + y }))).collect()
    }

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

    /// A camera tilted toward the north, its eye 2 units from the point it looks at.
    const TILTED: Distance = Distance { eye: [0.0, -1.6, 1.2], flat: FLAT, zoom_drop: 1.0, coarsest: 13 };

    #[test]
    fn the_detail_falls_with_the_distance_from_the_eye() {
        let out = squares_by_distance(&ground(16), 15, 16.5, &ZOOMS, &TILTED, &[]);
        assert_eq!(disjoint(&out), out, "no two on the same ground");
        let along: Vec<i32> = [0.1, 3.0, 9.0, 30.0].iter().map(|&y| zoom_at(&out, 0.1, y)).collect();
        assert_eq!(along, [16, 15, 14, 13]);
        assert!(out.len() < 4 * ground(16).len() / 10, "far fewer tiles than the rings' own");
        let soft = squares_by_distance(&ground(16), 15, 16.5, &ZOOMS, &Distance { zoom_drop: 0.5, ..TILTED }, &[]);
        assert!(zoom_at(&soft, 0.1, 9.0) > zoom_at(&out, 0.1, 9.0), "a smaller drop keeps the detail farther");
    }

    #[test]
    fn the_distance_takes_no_tile_past_the_rings_or_the_coarsest() {
        let targets = slots(&[T { z: 14, x: 8192, y: 8191 }]);
        let near = Distance { eye: [1.0, 1.0, 0.1], ..TILTED };
        assert_eq!(squares_by_distance(&targets, 15, 16.9, &ZOOMS, &near, &[]), targets, "near the eye the ring's zoom stays");
        let out = squares_by_distance(&ground(16), 15, 16.5, &ZOOMS, &Distance { coarsest: 15, ..TILTED }, &[]);
        assert!(out.iter().all(|square| square.tile.z >= 15));
        let below = squares_by_distance(&ground(16), 15, 16.5, &ZOOMS, &Distance { coarsest: 3, zoom_drop: 8.0, ..TILTED }, &[]);
        assert!(below.iter().all(|square| square.tile.z >= 13), "none under the pyramid's zooms");
    }

    #[test]
    fn the_point_looked_at_is_in_the_cameras_zoom() {
        for zoom in [14.0, 15.0, 16.0, 16.9] {
            let base = (zoom as i32).min(15);
            let target = T { z: base, x: 1 << (base - 1), y: (1 << (base - 1)) - 1 };
            let out = squares_by_distance(&slots(&[target]), base, zoom, &ZOOMS, &TILTED, &[]);
            assert_eq!(zoom_at(&out, 0.0, 0.0), zoom as i32);
        }
    }

    #[test]
    fn a_trembling_camera_keeps_the_tiles_it_has() {
        // Straight above its point, where the tile under the eye is wanted in the camera's own zoom.
        let above = Distance { eye: [0.5, 0.5, 2.0], ..TILTED };
        let cell = T { z: 14, x: 8192, y: 8191 };
        let children = slots(&cell.children());
        let edge = 15.0 - 0.5 * (4.5f64 / 4.0).log2();
        let split = |offset: f64, last: &[Slot]| squares_by_distance(&children, 15, edge + offset, &ZOOMS, &above, last).len() > 1;
        assert!(split(0.02, &[slot(cell)]), "finer as soon as it is wanted");
        assert!(!split(-0.02, &[slot(cell)]));
        assert!(split(-0.02, &children), "and the finer stay a little past it");
        assert!(!split(-0.06, &children));
    }

    #[test]
    fn the_ground_past_the_coarsest_detail_has_no_tile() {
        // Straight above its point, a tile of zoom 13 whose near side is `x` units away.
        let above = Distance { eye: [0.0, 0.0, 1.0], ..TILTED };
        let far = slots(&[T { z: 13, x: 4096, y: 4095 }, T { z: 13, x: 4099, y: 4095 }]);
        let wanted = |camera_zoom: f64, last: &[Slot]| without_past_coarsest(&far, 1.0, camera_zoom, &above, last);
        // The second is 24 units off, which takes log2 of the root of 577 from the camera's zoom.
        let edge = 12.0 + 0.5 * 577f64.log2();
        assert_eq!(wanted(edge + 0.01, &[]), far);
        assert_eq!(wanted(edge - 0.01, &[]), far[..1]);
        assert_eq!(wanted(edge - 0.01, &far), far, "one that was there stays a little past it");
        assert_eq!(wanted(edge - 0.06, &far), far[..1]);
        let rings = Distance { zoom_drop: 0.0, ..above };
        assert_eq!(without_past_coarsest(&far, 1.0, 0.0, &rings, &[]), far, "the rings alone take nothing");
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
        assert_eq!(squares_flat(&[14, CELL.x, CELL.y, -1], 14, 14.0, 13, 16, &RINGS_ALONE, &[]), [14, CELL.x, CELL.y, -1]);
        assert_eq!(neighbours_flat(&[14, CELL.x, CELL.y, 0], 14, CELL.x, CELL.y, -1).len(), 8 * SQUARE_STRIDE);
    }
}
