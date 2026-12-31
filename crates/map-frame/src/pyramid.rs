// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Which tiles of a pyramid of its own, the roads', a frame shows over the
//! map's ground, and which tiles stand next to the ones in view, a port of the
//! Swift `PyramidCoverage`.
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
//! finer ones, and its stencil keeps the finer. Roads and models have no such
//! order, so here each piece of ground is in one tile. A tile of the map with
//! a finer one in it stays the tile of its ground, and draws the cells of its
//! models that hold nothing finer (`pieces`,
//! `tile_parse::buildings::cells`). A pyramid whose tiles are not kept by
//! cells (the roads') has the squares themselves for its tiles (`squares`):
//! there a coarse tile gives its ground to its children.
//!
//! The `_flat` functions take the same as flat `i32` arrays, for a host that
//! calls across a binding: a square is z, x, y, wrap, and a piece its square
//! and then its tile.

use std::collections::HashSet;
use std::ops::RangeInclusive;

use tile_parse::buildings::cells;

use crate::ground_squares::holders;
use crate::planner::{Slot, T};

/// Ints per square and per piece of the flat arrays.
pub const SQUARE_STRIDE: usize = 4;
pub const PIECE_STRIDE: usize = 8;

/// A square of the ground and the tile that shows it: the square's own tile,
/// or one over it, which shows the square by its cells.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Piece {
    pub square: Slot,
    pub tile: Slot,
}

impl Piece {
    /// The cells of the tile the piece is.
    pub fn cells(&self) -> u64 {
        cells::mask_in(&self.square.tile.into(), &self.tile.tile.into())
    }
}

/// The ground of the frame's targets and the tiles of the map that show it:
/// the tile of each target, whole, or by its cells where finer ones lie in it.
/// No two pieces share ground. Ground next to a finer tile that is less than a
/// cell of the coarse one stays bare.
pub fn pieces(targets: &[Slot]) -> Vec<Piece> {
    pieces_of(disjoint(targets), targets)
}

/// The pieces next to `pieces`, in tiles of the zoom of the tile each is next
/// to, by the bounds of `neighbours`. The map's tiles beside the view, asked
/// for after the ones in it for the models that reach over their edges, are
/// these of `tile_parse::buildings::ZOOMS_BESIDE_THE_VIEW`.
pub fn piece_neighbours(pieces: &[Piece], base_zoom: i32, center: (i32, i32), reach: Option<i32>) -> Vec<Piece> {
    let tiles: Vec<Slot> = pieces.iter().map(|piece| piece.tile).collect();
    let mut squares: Vec<Slot> = pieces.iter().map(|piece| piece.square).collect();
    let taken: HashSet<Slot> = squares.iter().copied().collect();
    let ring = ring(&tiles, &taken, base_zoom, center, reach);
    squares.extend_from_slice(&ring);
    let mut next_to = disjoint(&squares);
    next_to.retain(|square| !taken.contains(square));
    pieces_of(next_to, &ring)
}

/// Squares cut from `tiles` (`disjoint`), each with its tile: a square that is
/// none of them is of the nearest tile over it, which was cut. One finer than
/// that tile's cells is left out.
fn pieces_of(squares: Vec<Slot>, tiles: &[Slot]) -> Vec<Piece> {
    let whole: HashSet<Slot> = tiles.iter().copied().collect();
    squares
        .into_iter()
        .filter_map(|square| {
            let tile = (0..=cells::DEEPEST).find_map(|depth| {
                let tile = Slot { tile: square.tile.parent_at(square.tile.z - depth)?, wrap: square.wrap };
                whole.contains(&tile).then_some(tile)
            })?;
            (square.tile.z - tile.tile.z <= cells::depth(tile.tile.z)).then_some(Piece { square, tile })
        })
        .collect()
}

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
    let all = [squares, &ring(squares, &taken, base_zoom, center, reach)].concat();
    // A coarse neighbour may hold finer squares: its other children are the
    // neighbours there.
    let mut out = disjoint(&all);
    out.retain(|square| !taken.contains(square));
    out
}

/// The squares next to `tiles`, each of its tile's zoom, off the ground of the
/// `taken` squares. One may hold some of them.
fn ring(tiles: &[Slot], taken: &HashSet<Slot>, base_zoom: i32, center: (i32, i32), reach: Option<i32>) -> Vec<Slot> {
    let is_on_taken_ground = |square: Slot| (0..=square.tile.z).any(|zoom| square.tile.parent_at(zoom).is_some_and(|tile| taken.contains(&Slot { tile, wrap: square.wrap })));
    let mut seen = taken.clone();
    let mut ring = Vec::new();
    for &tile in tiles {
        for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))).filter(|&step| step != (0, 0)) {
            let Some(neighbour) = offset(tile, dx, dy) else { continue };
            if seen.insert(neighbour) && reach.is_none_or(|reach| is_within(reach, center, base_zoom, neighbour)) && !is_on_taken_ground(neighbour) {
                ring.push(neighbour);
            }
        }
    }
    ring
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

pub(crate) fn read_pieces(flat: &[i32]) -> Vec<Piece> {
    let slots = read_squares(flat);
    slots.as_chunks::<2>().0.iter().map(|&[square, tile]| Piece { square, tile }).collect()
}

pub(crate) fn write_pieces(pieces: &[Piece]) -> Vec<i32> {
    write_squares(&pieces.iter().flat_map(|piece| [piece.square, piece.tile]).collect::<Vec<Slot>>())
}

/// `pieces` over flat arrays.
pub fn pieces_flat(targets: &[i32]) -> Vec<i32> {
    write_pieces(&pieces(&read_squares(targets)))
}

/// `piece_neighbours` over flat arrays, the ones in tiles of the zooms
/// `coarsest` to `deepest`. A negative `reach` is no bound.
pub fn piece_neighbours_flat(pieces: &[i32], base_zoom: i32, center_x: i32, center_y: i32, reach: i32, coarsest: i32, deepest: i32) -> Vec<i32> {
    let mut beside = piece_neighbours(&read_pieces(pieces), base_zoom, (center_x, center_y), (reach >= 0).then_some(reach));
    beside.retain(|piece| (coarsest..=deepest).contains(&piece.tile.tile.z));
    write_pieces(&beside)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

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

    fn assert_no_shared_ground(squares: &[Slot]) {
        assert_eq!(disjoint(squares), squares, "no two on the same ground");
    }

    fn cells_by_tile(tiles: &[T]) -> BTreeMap<T, u64> {
        let pieces = pieces(&slots(tiles));
        assert_no_shared_ground(&pieces.iter().map(|piece| piece.square).collect::<Vec<_>>());
        let mut out = BTreeMap::new();
        for piece in pieces {
            *out.entry(piece.tile.tile).or_default() |= piece.cells();
        }
        out
    }

    /// The far tile stays, and draws the cells the near one leaves it. No tile
    /// of a zoom between is wanted.
    #[test]
    fn a_coarse_tile_is_shown_by_the_cells_a_finer_one_leaves_it() {
        for near in [CELL.children()[1], CELL] {
            for depth in 1..=3 {
                let far = near.parent_at(near.z - depth).unwrap();
                if far.z < 11 || cells::depth(far.z) < depth {
                    continue;
                }
                let expected = BTreeMap::from([(near, cells::ALL), (far, !cells::mask_in(&near.into(), &far.into()))]);
                assert_eq!(cells_by_tile(&[near, far]), expected, "{near:?} in {far:?}");
            }
        }

        // Finer than the coarse tile's cells: the rest of the cell is bare.
        let near = CELL.children()[0].children()[0];
        let far = near.parent_at(13).unwrap();
        let bare = near.parent_at(15).unwrap();
        assert_eq!(cells_by_tile(&[near, far]), BTreeMap::from([(near, cells::ALL), (far, !cells::mask_in(&bare.into(), &far.into()))]));
    }

    /// The tiles of a view over Lower Manhattan: the buildings' are the map's,
    /// tile for tile, and the ones next to the view are no finer than the tile
    /// they are next to.
    #[test]
    fn the_tiles_of_the_pieces_are_the_maps_own() {
        let targets = slots(&[
            T { z: 14, x: 4823, y: 6159 }, T { z: 14, x: 4823, y: 6160 }, T { z: 14, x: 4823, y: 6161 },
            T { z: 14, x: 4824, y: 6159 }, T { z: 14, x: 4824, y: 6160 },
            T { z: 13, x: 2411, y: 3079 }, T { z: 13, x: 2412, y: 3079 }, T { z: 13, x: 2412, y: 3080 },
            T { z: 12, x: 1205, y: 1539 }, T { z: 12, x: 1206, y: 1539 }, T { z: 12, x: 1206, y: 1540 },
            T { z: 10, x: 301, y: 384 },
        ]);
        let pieces = pieces(&targets);
        assert_eq!(pieces.iter().map(|piece| piece.tile).collect::<HashSet<_>>(), targets.iter().copied().collect::<HashSet<_>>());
        let beside = piece_neighbours(&pieces, 14, (4823, 6160), None);
        assert!(!beside.is_empty());
        assert_no_shared_ground(&pieces.iter().chain(&beside).map(|piece| piece.square).collect::<Vec<_>>());

        let flat = pieces_flat(&write_squares(&targets));
        assert_eq!(read_pieces(&flat), pieces);
        let expected: Vec<Piece> = beside.into_iter().filter(|piece| (13..=15).contains(&piece.tile.tile.z)).collect();
        assert_eq!(read_pieces(&piece_neighbours_flat(&flat, 14, 4823, 6160, -1, 13, 15)), expected);
    }

    #[test]
    fn the_flat_arrays_say_the_same() {
        assert_eq!(squares_flat(&[14, CELL.x, CELL.y, -1], 14, 14.0, 13, 16), [14, CELL.x, CELL.y, -1]);
        assert_eq!(neighbours_flat(&[14, CELL.x, CELL.y, 0], 14, CELL.x, CELL.y, -1).len(), 8 * SQUARE_STRIDE);
    }
}
