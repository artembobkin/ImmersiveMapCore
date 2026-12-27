// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The road tile as bytes: the meshes of the roads and the bridges of one map
//! tile, with what their markings are painted by. One place for the layout, its version and its
//! reference: the format is a contract with the published archives and the
//! external builder. It knows nothing of the engine or of where a road comes
//! from.
//!
//! `tile` is the format, read and written. `builder` makes a tile of meshes
//! whose places are numbers, not grid steps. `clip` cuts a mesh by the tile
//! grid so that both sides of a cut come to the same vertices. `control_scene`
//! is two tiles side by side that the engines are held to. `gpu` is a tile
//! laid out as a GPU draws it. `pieces` is a tile of a coarser zoom made by
//! more than one maker, its pieces end to end.
//!
//! A tile is the content of an archive of PMTiles, of the tile type 0
//! (unknown): the magic and the version are read from every tile.

pub mod builder;
pub mod clip;
pub mod control_scene;
mod error;
pub mod gpu;
pub mod pieces;
pub mod tile;

pub use builder::{DeckVertex, ObjectMesh, PlainVertex, RoadTileBuilder, ShadowMesh, Surface};
pub use error::RoadTileError;
pub use tile::{LineStyle, MarkKind, ObjectKind, RoadHatch, RoadLine, RoadMark, RoadObject, RoadTile};

/// The version a tile's bytes say they are of, `None` for bytes that are no
/// road tile.
pub fn format_version(data: &[u8]) -> Option<u32> {
    let version = data.strip_prefix(&RoadTile::MAGIC)?.first_chunk::<4>()?;
    Some(u32::from_le_bytes(*version))
}
