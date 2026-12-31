// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The flat map's building coverage, a port of the Swift
//! `BuildingCoveragePlanner`: which tiles' buildings a frame draws, and over
//! which of their ground.
//!
//! The buildings stand on the ground of their own tile. A map tile carries
//! both, so where the frame draws a tile's ground it draws its buildings and
//! its models, and where a tile of another zoom stands in for one still on
//! its way (`crate::planner`), its buildings stand in with it (`on_ground`).
//! Nothing is planned for the buildings that the ground has not decided.
//!
//! The ground may be placed with a coarse tile partly under finer ones, where
//! the stencil keeps the finer. Buildings have no such order, so a tile draws
//! the cells of it (`tile_parse::buildings::cells`) that its ground is seen in
//! (`crate::ground_squares`). A tile is cut at its edges, and a coarse one at
//! its cells' edges, as the finer ones are at theirs, so each building draws
//! once and tiles of two zooms meet without a seam.
//!
//! Two additions: the closer tiles where the view falls (`super::closer`),
//! each in place of the map tile's buildings on its ground (`with_closer`),
//! and the tiles beside the view, for the models that reach into it
//! (`beside`).
//!
//! The functions take native values. The `_flat` ones take the same as flat
//! `i32` arrays, for a host that calls across a binding:
//! - ground: the source's z, x, y and the z, x, y, wrap it is placed in.
//! - pieces: `crate::pyramid`'s records.
//! - tiles: z, x, y.
//! - placements: z, x, y, wrap and the cells, their low word and their high.

use std::collections::{HashMap, HashSet};

use tile_parse::buildings::{CLOSER_ZOOM, COARSEST_ZOOM, cells};

use crate::ground_squares;
use crate::planner::{Slot, T};
use crate::pyramid::{Piece, read_pieces};

/// Ints per record of the flat arrays.
pub const GROUND_STRIDE: usize = 7;
pub const TILE_STRIDE: usize = 3;
pub const PLACEMENT_STRIDE: usize = 6;

/// One draw: the buildings and the models of the tile `place_in.tile`, on its
/// own ground.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BuildingPlacement {
    pub place_in: Slot,
    /// The cells that draw, a bit each (`tile_parse::buildings::cells`).
    pub cells: u64,
}

/// The coarsest tile zoom whose buildings rise for a camera that raises them
/// from `minimum_zoom` on: the zoom of the map tiles that camera looks at. The
/// far ground of a tilted view is in coarser tiles, and its buildings lie
/// flat.
pub fn coarsest_raised_zoom(minimum_zoom: f64) -> i32 {
    let deepest = CLOSER_ZOOM - 1;
    if !minimum_zoom.is_finite() {
        return deepest;
    }
    (minimum_zoom.floor() as i32).clamp(COARSEST_ZOOM, deepest)
}

/// The buildings of the frame's ground, each tile once in its copy of the
/// world, in the order of `ground`: the frame's placements, each the tile
/// drawn and the square it is placed in, less the horizon's backdrop. No two
/// draws share ground. Ground of a tile that is finer than its finest cell
/// stays bare. `carries` says whether a tile holds buildings or models.
pub fn on_ground(ground: &[(T, Slot)], carries: &dyn Fn(T) -> bool) -> Vec<BuildingPlacement> {
    let mut cells_of: HashMap<Slot, u64> = HashMap::new();
    let placed_in: Vec<Slot> = ground.iter().map(|&(_, place_in)| place_in).collect();
    for square in ground_squares::squares(&placed_in) {
        let source = ground_squares::source(ground, &square);
        if source.tile.z >= COARSEST_ZOOM {
            *cells_of.entry(source).or_default() |= cells::mask_in(&square.square.tile.into(), &source.tile.into());
        }
    }
    let tiles = ground.iter().map(|&(tile, place_in)| Slot { tile, wrap: place_in.wrap });
    drawn(tiles, cells_of, carries)
}

/// The buildings of the tiles beside the view, by the pieces of ground they
/// stand on (`crate::pyramid::piece_neighbours`).
pub fn beside(pieces: &[Piece], carries: &dyn Fn(T) -> bool) -> Vec<BuildingPlacement> {
    let mut cells_of: HashMap<Slot, u64> = HashMap::new();
    for piece in pieces {
        *cells_of.entry(piece.tile).or_default() |= piece.cells();
    }
    drawn(pieces.iter().map(|piece| piece.tile), cells_of, carries)
}

/// The draws of `tiles`, each once, by its first place, over what a tile of
/// its zoom can draw of its cells.
fn drawn(tiles: impl Iterator<Item = Slot>, mut cells_of: HashMap<Slot, u64>, carries: &dyn Fn(T) -> bool) -> Vec<BuildingPlacement> {
    tiles
        .filter_map(|place_in| {
            let cells = cells::whole(cells_of.remove(&place_in)?, cells::depth(place_in.tile.z));
            (cells != 0 && carries(place_in.tile)).then_some(BuildingPlacement { place_in, cells })
        })
        .collect()
}

/// `placements` with the ground of each of the `closer` tiles given to it, in
/// every place it stands: the tile there draws the cells left to it, and comes
/// before the closer ones. One too coarse to leave out the ground of a closer
/// tile keeps it. `closer` are the tiles on the GPU
/// (`super::closer::CloserBuildingTiles`). One the source knows nothing of is
/// not among them, and the map tile's own buildings stand there.
pub fn with_closer(placements: &[BuildingPlacement], closer: &[T]) -> Vec<BuildingPlacement> {
    let mut out = Vec::with_capacity(placements.len() + closer.len());
    let mut finer = Vec::new();
    for placement in placements {
        let Slot { tile, wrap } = placement.place_in;
        let depth = cells::depth(tile.z);
        let mut left = placement.cells;
        for &closer in closer.iter().filter(|closer| (1..=depth).contains(&(closer.z - tile.z))) {
            let mask = cells::mask_in(&closer.into(), &tile.into());
            if mask != 0 && left & mask == mask {
                left &= !mask;
                finer.push(BuildingPlacement { place_in: Slot { tile: closer, wrap }, cells: cells::ALL });
            }
        }
        if left != 0 {
            out.push(BuildingPlacement { cells: left, ..*placement });
        }
        out.append(&mut finer);
    }
    out
}

/// How far the buildings over a map tile's ground have risen, whichever tiles
/// draw them: a label on a roof (`TextLabelPlacementInput::roof_metres`) rises
/// with them. `rises` are the frame's drawn tiles, each with how far its
/// buildings are out of the ground, 0 to 1, 0 for ones lying flat. 0 where
/// none stand.
pub fn rise_over(rises: impl IntoIterator<Item = (T, f32)>, tile: T) -> f32 {
    let shares_ground = |other: T| {
        let zoom = other.z.min(tile.z);
        other.parent_at(zoom) == tile.parent_at(zoom)
    };
    rises.into_iter().filter(|(other, _)| shares_ground(*other)).map(|(_, rise)| rise).fold(0.0, f32::max)
}

fn read_tiles(flat: &[i32]) -> impl Iterator<Item = T> + '_ {
    flat.as_chunks::<TILE_STRIDE>().0.iter().map(|&[z, x, y]| T { z, x, y })
}

fn write_placements(placements: &[BuildingPlacement]) -> Vec<i32> {
    placements
        .iter()
        .flat_map(|p| {
            let [low, high] = cells::to_words(p.cells);
            [p.place_in.tile.z, p.place_in.tile.x, p.place_in.tile.y, p.place_in.wrap, low as i32, high as i32]
        })
        .collect()
}

/// `on_ground` over flat arrays. `carrying` lists the tiles that hold
/// buildings or models.
pub fn on_ground_flat(ground: &[i32], carrying: &[i32]) -> Vec<i32> {
    let ground: Vec<(T, Slot)> = ground
        .as_chunks::<GROUND_STRIDE>()
        .0
        .iter()
        .map(|&[source_z, source_x, source_y, z, x, y, wrap]| (T { z: source_z, x: source_x, y: source_y }, Slot { tile: T { z, x, y }, wrap }))
        .collect();
    let carrying: HashSet<T> = read_tiles(carrying).collect();
    write_placements(&on_ground(&ground, &|tile| carrying.contains(&tile)))
}

/// `beside` over flat arrays. `carrying` lists the tiles on the GPU that hold
/// buildings or models.
pub fn beside_flat(pieces: &[i32], carrying: &[i32]) -> Vec<i32> {
    let carrying: HashSet<T> = read_tiles(carrying).collect();
    write_placements(&beside(&read_pieces(pieces), &|tile| carrying.contains(&tile)))
}

/// `with_closer` over flat arrays.
pub fn with_closer_flat(placements: &[i32], closer: &[i32]) -> Vec<i32> {
    let placements: Vec<BuildingPlacement> = placements
        .as_chunks::<PLACEMENT_STRIDE>()
        .0
        .iter()
        .map(|&[z, x, y, wrap, low, high]| BuildingPlacement { place_in: Slot { tile: T { z, x, y }, wrap }, cells: cells::from_words([low as u32, high as u32]) })
        .collect();
    write_placements(&with_closer(&placements, &read_tiles(closer).collect::<Vec<T>>()))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const CELL: T = T { z: 14, x: 9908, y: 5140 };

    fn slot(tile: T) -> Slot {
        Slot { tile, wrap: 0 }
    }

    fn cells_by_place(placements: &[BuildingPlacement]) -> BTreeMap<Slot, u64> {
        let out: BTreeMap<Slot, u64> = placements.iter().map(|p| (p.place_in, p.cells)).collect();
        assert_eq!(out.len(), placements.len(), "each place once");
        out
    }

    /// The draws of `ground`, the flat arrays' the same.
    fn drawn_on(ground: &[(T, Slot)], carrying: &[T]) -> BTreeMap<Slot, u64> {
        let placed = on_ground(ground, &|tile| carrying.contains(&tile));
        let flat: Vec<i32> = ground.iter().flat_map(|(source, place)| [source.z, source.x, source.y, place.tile.z, place.tile.x, place.tile.y, place.wrap]).collect();
        let carrying: Vec<i32> = carrying.iter().flat_map(|t| [t.z, t.x, t.y]).collect();
        assert_eq!(on_ground_flat(&flat, &carrying), write_placements(&placed));
        cells_by_place(&placed)
    }

    #[test]
    fn a_tile_draws_its_buildings_with_its_ground() {
        let copy = Slot { tile: CELL, wrap: 1 };
        let bare = T { x: CELL.x + 1, ..CELL };
        let coarse = T { z: COARSEST_ZOOM - 1, x: 619, y: 321 };
        let ground = [(CELL, slot(CELL)), (CELL, copy), (bare, slot(bare)), (coarse, slot(coarse))];
        assert_eq!(drawn_on(&ground, &[CELL, coarse]), BTreeMap::from([(slot(CELL), cells::ALL), (copy, cells::ALL)]));
    }

    /// Zooming in: the coarser tile stands in on the ground of the three tiles
    /// on their way, once, and its buildings with it.
    #[test]
    fn a_stand_in_draws_the_buildings_of_its_ground_alone() {
        let children = CELL.children();
        let ground = [(children[0], slot(children[0])), (CELL, slot(children[1])), (CELL, slot(children[2])), (CELL, slot(children[3]))];
        let expected = BTreeMap::from([(slot(children[0]), cells::ALL), (slot(CELL), cells::mask_of_quarters(0b1110))]);
        assert_eq!(drawn_on(&ground, &[CELL, children[0]]), expected);
    }

    /// A far tile placed whole under a nearer, finer one draws the rest of its ground.
    #[test]
    fn a_coarse_tile_leaves_the_ground_of_a_finer_one_over_it() {
        let far = CELL.parent_at(11).unwrap();
        let drawn = drawn_on(&[(CELL, slot(CELL)), (far, slot(far))], &[CELL, far]);
        assert_eq!(drawn, BTreeMap::from([(slot(CELL), cells::ALL), (slot(far), !cells::mask_in(&CELL.into(), &far.into()))]));
    }

    /// The tiles beside the view, as far as they are in.
    #[test]
    fn the_tiles_beside_the_view_are_the_resident_ones() {
        let [east, west] = [1, -1].map(|dx| slot(T { x: CELL.x + dx, ..CELL }));
        let pieces = [east, west].map(|square| Piece { square, tile: square });
        assert_eq!(cells_by_place(&beside(&pieces, &|tile| tile == east.tile)), BTreeMap::from([(east, cells::ALL)]));
        let flat = crate::pyramid::write_pieces(&pieces);
        assert_eq!(beside_flat(&flat, &[east.tile.z, east.tile.x, east.tile.y]), [14, east.tile.x, east.tile.y, 0, -1, -1]);
    }

    /// A closer tile takes its own ground from the map tile there, wherever
    /// that stands, and the map tile keeps the rest until it has none left.
    #[test]
    fn a_closer_tile_takes_its_own_ground_alone() {
        let [map, other, ..] = CELL.children();
        let closer = map.children();
        let copy = |tile: T| Slot { tile, wrap: 1 };
        let placed = [slot(map), slot(other), copy(map)].map(|place_in| BuildingPlacement { place_in, cells: cells::ALL });

        let one = with_closer(&placed, &[closer[2]]);
        let left = cells::mask_of_quarters(0b1011);
        let expected = BTreeMap::from([(slot(map), left), (copy(map), left), (slot(other), cells::ALL), (slot(closer[2]), cells::ALL), (copy(closer[2]), cells::ALL)]);
        assert_eq!(cells_by_place(&one), expected);
        assert_eq!(with_closer_flat(&write_placements(&placed), &[16, closer[2].x, closer[2].y]), write_placements(&one));

        let all = cells_by_place(&with_closer(&placed, &closer));
        let expected: BTreeMap<Slot, u64> = closer.iter().flat_map(|&tile| [slot(tile), copy(tile)]).chain([slot(other)]).map(|place| (place, cells::ALL)).collect();
        assert_eq!(all, expected);
    }

    /// Ground the map tile does not draw is not the closer tile's either.
    #[test]
    fn a_closer_tile_draws_only_where_the_map_tile_did() {
        let map = CELL.children()[0];
        let placed = [BuildingPlacement { place_in: slot(map), cells: cells::mask_of_quarters(0b0001) }];
        assert_eq!(with_closer(&placed, &[map.children()[1]]), placed);
    }

    /// The tiles the buildings rise in, by the camera zoom they rise from: the
    /// far ground's coarser tiles lie flat.
    #[test]
    fn the_coarsest_zoom_that_rises() {
        assert_eq!([12.0, 14.9, 15.0, 17.0, f64::INFINITY].map(coarsest_raised_zoom), [12, 14, 15, 15, 15]);
    }

    /// A coarser or a finer tile standing in lifts the roofs as the tile itself does.
    #[test]
    fn the_rise_over_a_tile_is_that_of_the_buildings_drawn_there() {
        assert_eq!(rise_over([], CELL), 0.0);
        let rises = [(CELL, 0.5), (T { x: CELL.x + 1, ..CELL }, 1.0)];
        assert_eq!(rise_over(rises, CELL), 0.5);
        assert_eq!(rise_over(rises, CELL.children()[2]), 0.5);
        assert_eq!(rise_over(rises, T { x: CELL.x - 1, ..CELL }), 0.0);
    }
}
