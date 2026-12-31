// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The buildings the map stands from zoom 11 on. Up to zoom 15 they are a
//! part of the map's own tile, the layer `LAYER_NAME` beside its models, and
//! come with it. The closer tiles of `CLOSER_ZOOM` hold the buildings and the
//! models alone and are asked for apart from the map's.
//!
//! [`tile_parser::BuildingTileParser`] turns the bytes of either into a
//! [`tile_parser::PreparedBuildingTile`]: the arena the GPU takes, and where
//! each cell of the tile and the buildings a model stands in for lie in it.
//! What a frame does with them (which tiles draw which of their cells, which
//! indices are left) is `map_frame::buildings`.
//!
//! The parser of the map's own tile does not raise them: it lays the
//! buildings flat under `COARSEST_ZOOM`, and from there on keeps its trees
//! off their footprints and no more (`parser::TileMvtParser`). The bytes this
//! module's parser takes are cut out of the tile by
//! `model_tile::building_tile::building_part`.
//!
//! The layer: polygons alone are read here, with the tags `kind` (`building`
//! or `building_part`), `height` and `min_height` in metres, and `model`, the
//! id of the model that stands in for the building. A tag of another name is
//! passed over.

pub mod candidate;
pub mod cells;
pub mod mesh_builder;
pub mod packing;
pub mod reader;
pub mod resolver;
pub mod tile_parser;

/// The coarsest zoom that raises its buildings. Under it they are a flat fill.
pub const COARSEST_ZOOM: i32 = 11;
/// The coarsest tiles are already resolved into storeys of whole blocks.
/// Individual marked buildings can occur beside them at zoom 12.
pub const DEEPEST_LAYERED_ZOOM: i32 = 12;
/// The last zoom whose tiles merge the buildings of a block, except the ones
/// with a model. In the finer ones each building is a shape of its own.
pub const DEEPEST_MERGED_ZOOM: i32 = 14;
/// The zoom of the closer tiles, the deepest there is: buildings and models
/// alone, drawn near the eye in place of their cells of the map's deepest
/// tile (`map_frame::buildings::closer`).
pub const CLOSER_ZOOM: i32 = 16;
/// The zooms of the map's tiles that are asked for beside the view too, for
/// their models: a tall one in a tile out of view reaches into it. A coarser
/// tile is wider than any model is tall.
pub const ZOOMS_BESIDE_THE_VIEW: std::ops::RangeInclusive<i32> = 13..=15;
/// The layer of the buildings, in the map's tile and in a closer one.
pub const LAYER_NAME: &str = "buildings";
