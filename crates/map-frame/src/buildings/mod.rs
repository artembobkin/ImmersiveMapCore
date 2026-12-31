// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! What a frame does with the buildings and the models of its tiles
//! (`tile_parse::buildings`), free of any host:
//!
//! - `coverage`: which tiles' buildings a frame draws, and over which cells
//!   of their ground.
//! - `closer`: which of the closer tiles a view takes.
//! - `hidden`: a tile's indices without the buildings a model stands in for.
//! - `models`: which of a tile's models stand in the cells it draws.
//!
//! The host loads the tiles, keeps them on the GPU and says what it holds.

pub mod closer;
pub mod coverage;
pub mod hidden;
pub mod models;
