// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The model tile as bytes, read (`ModelTileContents`) and written
//! (`ModelTile`, `ModelTileVertex`): one place for the layout, its version
//! and its reference, ported from the Swift engine's `ModelTileFormat`
//! module. The format is a contract with the published archives and the
//! external baker, and the reference is the comment on `ModelTileContents`.
//! It knows nothing of the engine, of WebGPU or of where a model comes
//! from.
//!
//! `astc` decodes a tile's texture array to RGBA8, the fallback for a GPU
//! without ASTC.
//!
//! `compact` is version 7 of the format, for models of plain colours: no
//! textures, each model a piece of its own that a tile is put together from
//! without touching its geometry, decoded into one mesh for the tile. Both versions are read, told apart by
//! `format_version`.
//!
//! `building_tile` is the models of a place carried in the building tile of
//! the place, one tile for both.

pub mod astc;
pub mod building_tile;
mod byte_writer;
pub mod compact;
pub mod contents;
mod element;
mod error;
pub mod instances;

/// The shared material layers for compact and instanced models. IMSF v1:
/// magic, version byte, layer count byte, then raw DEFLATE of RGBA8 UNORM,
/// one 256x256 to 1x1 mip pyramid per layer, largest first. Never in a tile.
pub static SURFACES: &[u8] = include_bytes!("../surfaces-v1.bin");
mod vertex;
pub mod writer;

pub use byte_writer::ByteWriter;
pub use compact::{CompactModel, CompactShadow, CompactTile, CompactVertex, TileCell};
pub use contents::{ModelTileContents, ReplacedBuilding};
pub use element::ModelTileElement;
pub use error::ModelTileFormatError;
pub use vertex::ModelTileVertex;
pub use writer::ModelTile;

/// The version a tile's bytes say they are of, `None` for bytes that are no
/// model tile.
pub fn format_version(data: &[u8]) -> Option<u32> {
    let version = data.strip_prefix(&ModelTileContents::MAGIC)?.first_chunk::<4>()?;
    Some(u32::from_le_bytes(*version))
}
