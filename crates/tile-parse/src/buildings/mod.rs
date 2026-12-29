// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The buildings the map stands from zoom 11 on. They come in tiles of
//! their own, apart from the map's tiles and from the models', and none of
//! the three waits for another.
//!
//! [`tile_parser::BuildingTileParser`] turns the bytes of one building tile
//! into a [`tile_parser::PreparedBuildingTile`]: the arena the GPU takes,
//! where the buildings a model stands in for lie in it, and the roofs a
//! frame asks (`roofs::BuildingRoofs`). What a frame does with them (which
//! tiles draw, which roof is over a point, which indices are left) is
//! `map_frame::buildings`.
//!
//! The buildings the map's own tiles carry are not this module's business:
//! the map's parser lays them flat under `COARSEST_ZOOM` and drops them from
//! there on (`parser::TileMvtParser`).
//!
//! The tile: one MVT layer `LAYER_NAME`, polygons alone, the feature ids of
//! the map's tiles, and the tags `kind` (`building` or `building_part`),
//! `height` and `min_height` in metres, and `model`, the id of the model
//! that stands in for the building. A tag of another name is passed over.

pub mod candidate;
pub mod mesh_builder;
pub mod packing;
pub mod reader;
pub mod resolver;
pub mod roofs;
pub mod tile_parser;

/// The coarsest zoom of the building tiles, the one the map's own buildings
/// end at.
pub const COARSEST_ZOOM: i32 = 11;
/// The coarsest tiles are already resolved into storeys of whole blocks.
/// Individual marked buildings can occur beside them at zoom 12.
pub const DEEPEST_LAYERED_ZOOM: i32 = 12;
/// The last zoom whose tiles merge the buildings of a block, except the ones
/// with a model. In the finer ones each building is a shape of its own.
pub const DEEPEST_MERGED_ZOOM: i32 = 14;
/// The deepest zoom. A closer camera draws the tiles of this one.
pub const DEEPEST_ZOOM: i32 = 16;
/// The one layer of a building tile.
pub const LAYER_NAME: &str = "buildings";
