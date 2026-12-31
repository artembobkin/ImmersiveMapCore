// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The frame's ground, each point once, a port of the Swift
//! `PlacementGroundSquare`: every placement's square less the finer squares
//! inside it, the rest split into the largest descendants that hold none of
//! them. Placements overlap on the ground (a finer one inside a coarser one, a
//! child target under its parent), and whatever has to draw the ground once
//! per point draws these squares. Placements sharing a square take it once,
//! from the last one, as the last mark of a square is the one the stencil
//! keeps.

use std::collections::{HashMap, HashSet};

use crate::planner::{Slot, T};

/// A piece of the ground: the placement that draws it, by its place in the
/// list, and the placement's square or one inside it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GroundSquare {
    pub placement: usize,
    pub square: Slot,
}

/// The squares of a frame's placements, given by the square each is placed in
/// (`planner::Placement::place_in`), in the order the squares first come.
pub fn squares(placed_in: &[Slot]) -> Vec<GroundSquare> {
    let mut order: Vec<Slot> = Vec::with_capacity(placed_in.len());
    let mut owners: HashMap<Slot, usize> = HashMap::with_capacity(placed_in.len());
    for (placement, &square) in placed_in.iter().enumerate() {
        if owners.insert(square, placement).is_none() {
            order.push(square);
        }
    }
    let holds_finer = holders(&order);
    let mut squares = Vec::with_capacity(order.len());
    for &placed in &order {
        let placement = owners[&placed];
        let mut pending = vec![placed];
        while let Some(square) = pending.pop() {
            if !holds_finer.contains(&square) {
                squares.push(GroundSquare { placement, square });
                continue;
            }
            // A finer placement's own square is its to take.
            pending.extend(square.tile.children().map(|tile| Slot { tile, wrap: square.wrap }).into_iter().filter(|part| !owners.contains_key(part)));
        }
    }
    squares
}

/// Every tile that holds one of `squares` and is not it.
pub(crate) fn holders(squares: &[Slot]) -> HashSet<Slot> {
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

/// The tiles drawn, each in its copy of the world, by the squares they draw.
pub(crate) fn source(ground: &[(T, Slot)], square: &GroundSquare) -> Slot {
    Slot { tile: ground[square.placement].0, wrap: square.square.wrap }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(z: i32, x: i32, y: i32) -> Slot {
        Slot { tile: T { z, x, y }, wrap: 0 }
    }

    #[test]
    fn a_coarse_square_gives_up_the_ground_of_the_finer_ones_inside_it() {
        let out = squares(&[slot(10, 4, 4), slot(11, 8, 8)]);
        let mut of_coarse: Vec<Slot> = out.iter().filter(|s| s.placement == 0).map(|s| s.square).collect();
        of_coarse.sort();
        assert_eq!(of_coarse, [slot(11, 8, 9), slot(11, 9, 8), slot(11, 9, 9)]);
        assert_eq!(out.iter().filter(|s| s.placement == 1).map(|s| s.square).collect::<Vec<_>>(), [slot(11, 8, 8)]);
    }

    #[test]
    fn the_last_placement_of_a_square_takes_it() {
        assert_eq!(squares(&[slot(10, 4, 4), slot(10, 4, 4)]), [GroundSquare { placement: 1, square: slot(10, 4, 4) }]);
        assert!(squares(&[]).is_empty());
    }
}
