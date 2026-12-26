// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

use std::fmt;

/// What can be wrong with the bytes of a road tile, or with what a tile was
/// asked to be made of. Every case names the place it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoadTileError {
    Truncated,
    BadMagic,
    UnsupportedVersion(u32),
    Malformed(String),
}

impl fmt::Display for RoadTileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RoadTileError::Truncated => f.write_str("the road tile is truncated"),
            RoadTileError::BadMagic => f.write_str("the bytes are not a road tile (bad magic)"),
            RoadTileError::UnsupportedVersion(version) => write!(f, "road tile version {version} is not supported"),
            RoadTileError::Malformed(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for RoadTileError {}

pub(crate) fn malformed(reason: impl Into<String>) -> RoadTileError {
    RoadTileError::Malformed(reason.into())
}
