// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The cells of a tile's buildings (the Swift `BuildingTileCells`): the
//! squares of the tiles up to three zooms finer, by which a tile with finer
//! ones in it draws the ground they leave it, buildings and models alike
//! (`map_frame::buildings::coverage`).
//!
//! What a tile draws is a mask of the finest cells, eight by eight, a bit
//! each, whatever the tile's zoom. Its buildings are cut into cells of its
//! own [`depth`], which may be coarser: such a cell draws when every bit of
//! it is set, and ground it has only part of stays bare.
//!
//! A cell is numbered along the Z-order curve from the north-west, x east and
//! y south: the order of the quarters (`tile::quarters`) at every depth, so
//! the cells of a quarter follow one another, and its bits do.

use std::ops::Range;

use super::{CLOSER_ZOOM, DEEPEST_LAYERED_ZOOM};
use crate::coordinate_space::TILE_EXTENT;
use crate::geom::V2;
use crate::parse_polygon::ClipSquare;
use crate::tile::{Tile, quarters};

/// The zooms between a tile and its finest cells.
pub const DEEPEST: i32 = 3;
/// Every cell, the mask a whole tile draws with.
pub const ALL: u64 = u64::MAX;

/// How many zooms finer than the tile the cells its buildings are cut into
/// are. The far tiles, which may have a near one three zooms finer in them,
/// are cut eight by eight, the nearer ones four by four, and none finer than
/// the closer tiles' zoom: a cut adds triangles to every building it crosses.
/// A tile of that zoom has nothing finer in it and is kept whole.
pub fn depth(tile_zoom: i32) -> i32 {
    let depth = if tile_zoom <= DEEPEST_LAYERED_ZOOM { DEEPEST } else { 2 };
    depth.min(CLOSER_ZOOM - tile_zoom).max(0)
}

/// How many cells of `depth` a tile has.
pub const fn count(depth: i32) -> usize {
    1 << (2 * depth)
}

/// The bits of the cell `index` of `depth`.
pub const fn mask_of(index: usize, depth: i32) -> u64 {
    let bits = count(DEEPEST - depth);
    if bits == 64 { ALL } else { ((1 << bits) - 1) << (index * bits) }
}

/// The bits of `square` in `tile`: every one when it is the tile or lies over
/// it, none when it is elsewhere or finer than the finest cell.
pub fn mask_in(square: &Tile, tile: &Tile) -> u64 {
    let depth = square.z - tile.z;
    if depth <= 0 {
        return if tile.parent_at(square.z) == Some(*square) { ALL } else { 0 };
    }
    if depth > DEEPEST || square.parent_at(tile.z) != Some(*tile) {
        return 0;
    }
    let last = (1 << depth) - 1;
    mask_of(index((square.x & last) as usize, (square.y & last) as usize), depth)
}

/// The cell in `column` from the west and `row` from the north.
pub fn index(column: usize, row: usize) -> usize {
    (0..DEEPEST).fold(0, |index, bit| index | ((column >> bit) & 1) << (2 * bit) | ((row >> bit) & 1) << (2 * bit + 1))
}

/// The finest cell at `place` in the tile, x east and y south, 0 to 1. A
/// place outside the tile is in the cell nearest to it.
pub fn cell_at(place: [f64; 2]) -> usize {
    let side = 1usize << DEEPEST;
    // The cast saturates, so a place west or north of the tile is at 0.
    let at = |v: f64| ((v * side as f64) as usize).min(side - 1);
    index(at(place[0]), at(place[1]))
}

/// The finest cell of `tile` a point of the globe is in, in degrees: a model's,
/// by its origin.
pub fn cell_of(tile: &Tile, latitude: f64, longitude: f64) -> usize {
    let tiles = 2f64.powi(tile.z);
    let east = (longitude + 180.0) / 360.0 * tiles - f64::from(tile.x);
    let south = (1.0 - latitude.to_radians().tan().asinh() / std::f64::consts::PI) / 2.0 * tiles - f64::from(tile.y);
    cell_at([east, south])
}

/// The square of the cell `index` of `depth` in tile space.
pub fn square(index: usize, depth: i32) -> ClipSquare {
    let side = TILE_EXTENT / (1 << depth) as f32;
    let (mut column, mut row) = (0, 0);
    for bit in 0..depth {
        column |= ((index >> (2 * bit)) & 1) << bit;
        row |= ((index >> (2 * bit + 1)) & 1) << bit;
    }
    let corner = V2::new(column as f32 * side, row as f32 * side);
    ClipSquare { minimum: corner, maximum: corner + V2::new(side, side) }
}

/// The cells of `depth` that the box from `minimum` to `maximum` of tile
/// space reaches, in their order: the only ones a footprint in it has a piece
/// in.
pub fn reached(depth: i32, minimum: V2, maximum: V2) -> Vec<usize> {
    let side = 1usize << depth;
    let at = |v: f32| ((v * side as f32 / TILE_EXTENT) as usize).min(side - 1);
    let mut cells: Vec<usize> = (at(minimum.y)..=at(maximum.y)).flat_map(|row| (at(minimum.x)..=at(maximum.x)).map(move |column| index(column, row))).collect();
    cells.sort_unstable();
    cells
}

/// Of `mask`, what a tile cut to `depth` can draw: the cells of that depth
/// with every bit set.
pub fn whole(mask: u64, depth: i32) -> u64 {
    if mask == ALL {
        return ALL;
    }
    (0..count(depth)).map(|index| mask_of(index, depth)).filter(|cell| mask & cell == *cell).fold(0, |kept, cell| kept | cell)
}

/// The cells of `depth` with any bit of `mask`.
pub fn covering(mask: u64, depth: i32) -> u64 {
    if mask == ALL {
        return ALL;
    }
    (0..count(depth)).map(|index| mask_of(index, depth)).filter(|cell| mask & cell != 0).fold(0, |kept, cell| kept | cell)
}

/// The quarters with any bit of `mask`: a coarser cut than the cells', for a
/// pass that leaves out what its camera does not see and wants few draws.
pub fn quarters_of(mask: u64) -> u8 {
    (0..quarters::COUNT).filter(|&quarter| mask & mask_of(quarter, 1) != 0).fold(0, |kept, quarter| kept | 1 << quarter)
}

/// The bits of the quarters in `quarters`.
pub fn mask_of_quarters(quarters: u8) -> u64 {
    (0..quarters::COUNT).filter(|&quarter| quarters & (1 << quarter) != 0).fold(0, |kept, quarter| kept | mask_of(quarter, 1))
}

/// The mask as two words, the low one first, for a host with no 64-bit
/// integers at hand.
pub const fn to_words(mask: u64) -> [u32; 2] {
    [mask as u32, (mask >> 32) as u32]
}

/// The mask of `to_words`.
pub const fn from_words([low, high]: [u32; 2]) -> u64 {
    low as u64 | (high as u64) << 32
}

/// The runs of `starts` (where each cell's indices start, the last one their
/// count, `BuildingTileMeta::cell_index_starts`) that `mask` draws, cells one
/// after another joined into one run. Empty `starts` is a tile kept whole:
/// `whole` is drawn when the mask holds every cell, and nothing otherwise.
pub fn runs(starts: &[u32], whole: Range<u32>, mask: u64) -> Vec<Range<u32>> {
    if mask == ALL {
        return vec![whole];
    }
    if starts.len() < 2 {
        return Vec::new();
    }
    let bits = 64 / (starts.len() - 1);
    let first = if bits == 64 { ALL } else { (1u64 << bits) - 1 };
    let mut runs: Vec<Range<u32>> = Vec::new();
    for (index, pair) in starts.windows(2).enumerate() {
        let (cell, run) = (first << (index * bits), pair[0]..pair[1]);
        if mask & cell != cell || run.is_empty() {
            continue;
        }
        match runs.last_mut() {
            Some(last) if last.end == run.start => last.end = run.end,
            _ => runs.push(run),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::super::COARSEST_ZOOM;
    use super::*;

    const TILE: Tile = Tile::new(12, 1205, 1539);

    #[test]
    fn the_far_tiles_are_cut_finest() {
        assert_eq!((COARSEST_ZOOM..=CLOSER_ZOOM).map(depth).collect::<Vec<_>>(), [3, 3, 2, 2, 1, 0]);
    }

    /// The squares of a depth share the tile's bits between them, and each
    /// square's bits are the ones of the squares in it.
    #[test]
    fn the_masks_of_a_depth_cut_the_tile() {
        for depth in 1..=3 {
            let mut all = 0u64;
            for y in 0..1 << depth {
                for x in 0..1 << depth {
                    let square = Tile::new(TILE.z + depth, (TILE.x << depth) + x, (TILE.y << depth) + y);
                    let mask = mask_in(&square, &TILE);
                    assert_eq!(mask.count_ones(), 64 >> (2 * depth));
                    assert_eq!(all & mask, 0);
                    assert_eq!(mask & !mask_in(&square.parent_at(13).unwrap(), &TILE), 0);
                    all |= mask;
                }
            }
            assert_eq!(all, ALL);
        }
        assert_eq!(mask_in(&TILE, &TILE), ALL);
        assert_eq!(mask_in(&TILE.parent_at(9).unwrap(), &TILE), ALL, "a square over the tile");
        assert_eq!(mask_in(&Tile::new(13, TILE.x * 2 + 2, TILE.y * 2), &TILE), 0, "another tile's");
        assert_eq!(mask_in(&Tile::new(16, TILE.x * 16, TILE.y * 16), &TILE), 0, "finer than a cell");
    }

    /// The number of a cell, its square and the cell of a point agree.
    #[test]
    fn the_square_of_a_cell_holds_its_points() {
        for index in 0..64 {
            let square = square(index, 3);
            let middle = (square.minimum + square.maximum) / 2.0;
            assert_eq!(cell_at([f64::from(middle.x / TILE_EXTENT), f64::from(middle.y / TILE_EXTENT)]), index);
            assert_eq!(reached(3, middle, middle), [index]);
        }
        assert_eq!(cell_at([-1.0, 2.0]), cell_at([0.0, 0.99]));
        assert_eq!(reached(1, V2::new(-80.0, 100.0), V2::new(4200.0, 200.0)), [0, 1], "a footprint past the tile's edges");
    }

    /// The Bolshoi Theatre is in the cell of its tile of zoom 13 that is its tile of zoom 16.
    #[test]
    fn a_model_is_in_the_cell_of_the_finer_tile_over_its_origin() {
        let near = Tile::new(16, 39616, 20485);
        let far = near.parent_at(13).unwrap();
        assert_eq!(1 << cell_of(&far, 55.7602, 37.6186), mask_in(&near, &far));
    }

    #[test]
    fn a_tile_draws_the_cells_it_has_whole() {
        let one = mask_of(0, 3);
        assert_eq!(whole(one, 3), one);
        assert_eq!(whole(one, 2), 0);
        assert_eq!(covering(one, 2), mask_of(0, 2));
        assert_eq!(quarters_of(one | 1 << 63), 0b1001);
        assert_eq!(whole(ALL ^ 1, 0), 0, "a tile kept whole");
        assert_eq!(from_words(to_words(1 << 63 | 5)), 1 << 63 | 5);
    }

    #[test]
    fn the_runs_of_a_mask() {
        let starts = [0, 6, 6, 18, 30];
        let of = |quarters: u8| runs(&starts, 0..30, mask_of_quarters(quarters));
        assert_eq!(of(0b1111), vec![0..30]);
        assert_eq!(of(0b1001), [0..6, 18..30]);
        assert_eq!(of(0b0010), [], "an empty cell");
        assert_eq!(of(0b0111), vec![0..18], "joined over an empty one");
        assert_eq!(runs(&[], 0..30, ALL), vec![0..30]);
        assert_eq!(runs(&[], 0..30, 1), [], "a whole tile draws whole or not at all");
    }
}
