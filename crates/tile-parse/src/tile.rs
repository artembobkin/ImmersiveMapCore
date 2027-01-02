// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Tile identity and the four quarters of a tile.

use crate::coordinate_space::{TILE_EXTENT, TILE_EXTENT_F64, render_point};
use crate::geom::V2;

/// The length of the equator, in metres.
pub(crate) const EARTH_CIRCUMFERENCE_METERS: f64 = 40_075_016.686;

/// Content identity of a vector tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tile {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Tile {
    pub const fn new(z: i32, x: i32, y: i32) -> Tile {
        Tile { x, y, z }
    }

    /// Whether this tile, of a lower zoom, contains `other`.
    pub fn covers(&self, other: &Tile) -> bool {
        if self.z >= other.z {
            return false;
        }
        let scale = 1 << (other.z - self.z);
        let (min_x, max_x) = (self.x * scale, (self.x + 1) * scale - 1);
        let (min_y, max_y) = (self.y * scale, (self.y + 1) * scale - 1);
        other.x >= min_x && other.x <= max_x && other.y >= min_y && other.y <= max_y
    }

    pub fn parent_at(&self, zoom: i32) -> Option<Tile> {
        if self.z < zoom || zoom < 0 {
            return None;
        }
        let d = self.z - zoom;
        Some(Tile { x: self.x >> d, y: self.y >> d, z: zoom })
    }
}

/// The tile units of a metre of the ground at the tile's centre.
pub fn units_per_metre(tile: Tile) -> f64 {
    let count = 2f64.powi(tile.z);
    let latitude = (std::f64::consts::PI * (1.0 - 2.0 * (tile.y as f64 + 0.5) / count)).sinh().atan();
    TILE_EXTENT_F64 * count / (EARTH_CIRCUMFERENCE_METERS * latitude.cos())
}

/// The four quarters of a tile, the squares of its four children, by which a
/// tile keeps its trees. A quarter is numbered by where it lies in tile space,
/// x east and y south: 0 the north-west, 1 the north-east, 2 the south-west,
/// 3 the south-east.
pub mod quarters {
    use super::*;

    pub const COUNT: usize = 4;

    /// The quarter a point in tile space lies in. A point on a quarter's
    /// edge goes east and south.
    pub fn of_tile_point(point: V2) -> usize {
        let half = TILE_EXTENT / 2.0;
        (if point.y >= half { 2 } else { 0 }) + (if point.x >= half { 1 } else { 0 })
    }

    pub fn of_render_point(point: V2) -> usize {
        of_tile_point(render_point(point))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_on_a_quarters_edge_goes_east_and_south() {
        assert_eq!(quarters::of_tile_point(V2::new(2048.0, 100.0)), 1);
        assert_eq!(quarters::of_tile_point(V2::new(100.0, 2048.0)), 2);
    }

    #[test]
    fn covers_and_parent() {
        let t = Tile::new(2, 1, 1);
        assert!(t.covers(&Tile::new(4, 7, 4)));
        assert!(!t.covers(&Tile::new(4, 8, 4)));
        assert_eq!(Tile::new(5, 13, 9).parent_at(3), Some(Tile::new(3, 3, 2)));
    }
}
