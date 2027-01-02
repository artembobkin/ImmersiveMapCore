// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! What the parser is told about the map it parses for: the settings it
//! reads, and nothing else. Every field is part of the prepared-tile
//! identity: a tile parsed under one value must never be served to a map
//! that wants another. The label policy is not here: it comes in as the
//! label decisions.

use std::collections::BTreeMap;

use crate::coordinate_space::TILE_EXTENT_F64;
use crate::tile::Tile;
use crate::{buildings, sunken_water, trees};

#[derive(Debug, Clone, PartialEq)]
pub struct TileParseOptions {
    /// Whether point and road labels are resolved and baked.
    pub labels_enabled: bool,
    /// Debug: a one-unit frame around every tile.
    pub add_test_borders: bool,
    /// The deepest source zoom with tree quarters (`keeps_quarters`).
    /// `None` when every tile is kept whole.
    pub deepest_source_zoom: Option<i32>,
    /// The tile zoom the ground fills are flattened from, `None` for never,
    /// and the grid they keep to.
    pub ground_flattening_from_tile_zoom: Option<i32>,
    pub ground_flattening_grid: i32,
    /// The grid of a tile zoom, over `ground_flattening_grid` for the zooms
    /// it names.
    pub ground_flattening_grid_by_tile_zoom: BTreeMap<i32, i32>,
    /// Whether the flattened ground rises by a heightmap: the roads and the
    /// lines of a flattened tile then take a vertex at every crossing of the
    /// flattening's grid.
    pub ground_relief_enabled: bool,
    /// The coarsest tile zoom that stands trees, `None` with trees off.
    /// Never under `trees::COARSEST_ZOOM`, whatever is asked for.
    pub tree_minimum_source_zoom: Option<i32>,
    /// The most trees a tile keeps.
    pub tree_maximum_per_tile: i32,
    /// Whether the map draws buildings from `buildings::COARSEST_ZOOM` on: the
    /// tile then keeps them (`carries_buildings`), and its trees keep off
    /// them.
    pub buildings_enabled: bool,
}

impl TileParseOptions {
    /// The cells a side a flattened tile's grid may have. The ceiling is the
    /// heights a terrain tile has a side, 512: a tile raised by the terrain
    /// of its own zoom then has a vertex per height, and more cells would
    /// show nothing new.
    pub const GROUND_FLATTENING_GRID_RANGE: std::ops::RangeInclusive<i32> = 1..=512;

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        labels_enabled: bool,
        add_test_borders: bool,
        deepest_source_zoom: Option<i32>,
        ground_flattening_from_tile_zoom: Option<i32>,
        ground_flattening_grid: i32,
        ground_flattening_grid_by_tile_zoom: BTreeMap<i32, i32>,
        ground_relief_enabled: bool,
        tree_minimum_source_zoom: Option<i32>,
        tree_maximum_per_tile: i32,
        buildings_enabled: bool,
    ) -> TileParseOptions {
        let clamp = |g: i32| g.clamp(*Self::GROUND_FLATTENING_GRID_RANGE.start(), *Self::GROUND_FLATTENING_GRID_RANGE.end());
        TileParseOptions {
            labels_enabled,
            add_test_borders,
            deepest_source_zoom,
            ground_flattening_from_tile_zoom,
            ground_flattening_grid: clamp(ground_flattening_grid),
            ground_flattening_grid_by_tile_zoom: ground_flattening_grid_by_tile_zoom.into_iter().map(|(k, v)| (k, clamp(v))).collect(),
            ground_relief_enabled,
            tree_minimum_source_zoom: tree_minimum_source_zoom.map(|zoom| zoom.max(trees::COARSEST_ZOOM)),
            tree_maximum_per_tile: tree_maximum_per_tile.max(0),
            buildings_enabled,
        }
    }

    /// The Swift initializer's defaults for everything after the labels.
    pub fn basic(labels_enabled: bool) -> TileParseOptions {
        TileParseOptions::new(labels_enabled, false, None, None, 16, BTreeMap::new(), false, None, 0, true)
    }

    /// The grid a flattened tile of `tile_zoom` keeps to.
    pub fn ground_flattening_grid_for(&self, tile_zoom: i32) -> i32 {
        *self.ground_flattening_grid_by_tile_zoom.get(&tile_zoom).unwrap_or(&self.ground_flattening_grid)
    }

    /// Whether the tile's ground is flattened: from the settings' zoom on, and
    /// where its water lies below the streets (`sunken_water`), which no
    /// ground that rises by a heightmap has.
    pub fn flattens(&self, tile: Tile) -> bool {
        self.flattens_ground(tile.z) || (!self.ground_relief_enabled && sunken_water::reaches(tile))
    }

    /// The grid the tile keeps to once it is flattened (`flattens`).
    pub fn flattening_grid(&self, tile: Tile) -> i32 {
        if self.flattens_ground(tile.z) { self.ground_flattening_grid_for(tile.z) } else { sunken_water::FLATTENING_GRID }
    }

    /// The grids by zoom as one string for the prepared-tile identity, empty
    /// without overrides.
    pub fn ground_flattening_grid_by_tile_zoom_key(&self) -> String {
        self.ground_flattening_grid_by_tile_zoom.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",")
    }

    /// The grid step, in tile units, the roads and the lines of a tile take
    /// a vertex at, `None` where they keep their own vertices.
    pub fn relief_subdivision_step(&self, tile_zoom: i32) -> Option<f32> {
        if !self.ground_relief_enabled || !self.flattens_ground(tile_zoom) {
            return None;
        }
        Some(TILE_EXTENT_F64 as f32 / self.ground_flattening_grid_for(tile_zoom) as f32)
    }

    /// Coarse tiles give up quarters to their children. At the deepest
    /// zoom the camera can still cull whole quarters of a dense stand.
    pub fn keeps_quarters(&self, tile_zoom: i32) -> bool {
        match (self.tree_minimum_source_zoom, self.deepest_source_zoom) {
            (Some(minimum), Some(deepest)) => tile_zoom >= minimum && tile_zoom <= deepest,
            _ => false,
        }
    }

    /// Whether a tile keeps its buildings to stand them: the part of its
    /// bytes a `buildings::tile_parser::BuildingTileParser` takes
    /// (`model_tile::building_tile::building_part`).
    pub fn carries_buildings(&self, tile_zoom: i32) -> bool {
        self.buildings_enabled && tile_zoom >= buildings::COARSEST_ZOOM
    }

    pub fn flattens_ground(&self, tile_zoom: i32) -> bool {
        self.ground_flattening_from_tile_zoom.is_some_and(|from| tile_zoom >= from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_is_clamped_to_a_vertex_per_height_of_a_terrain_tile() {
        let options = TileParseOptions::new(true, false, None, Some(10), 0, BTreeMap::from([(14, 512), (15, 1000)]), true, None, 0, true);
        assert_eq!(options.ground_flattening_grid_for(12), 1);
        assert_eq!(options.ground_flattening_grid_for(14), 512);
        assert_eq!(options.ground_flattening_grid_for(15), 512);
        assert_eq!(options.relief_subdivision_step(15), Some(8.0));
    }
}
