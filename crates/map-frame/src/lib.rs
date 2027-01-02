// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The per-frame logic of the map, free of any host: the frame's view (its
//! camera, presentation and tile coverage, `view`), the tile placement
//! planner and the ground each placement draws (`ground_squares`), the tiles a
//! pyramid of its own shows (`pyramid`), the placement of road names along
//! their roads, the label collision solve, the pin collision layout, the tile
//! grid's frame and what the frame does with the buildings and the models of
//! its tiles (`buildings`). A host
//! (the browser's Wasm module, the Android engine) calls these with its own
//! values, or through the flat arrays each module documents, which cross a
//! binding without a copy per object.

/// The day's settings, which the tests resolve a view by.
#[cfg(test)]
#[path = "../../map-camera/tests/support/mod.rs"]
mod test_support;

pub mod buildings;
pub mod collisions;
pub mod ground_squares;
pub mod pins;
pub mod planner;
pub mod pyramid;
pub mod road_labels;
pub mod street_lamps;
pub mod tile_grid;
pub mod tree_brush;
pub mod tree_detail;
pub mod tree_pictures;
pub mod trees;
pub mod view;
