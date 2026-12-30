// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! A tile of a coarser zoom made of pieces: the roads of one square built by
//! more than one maker, each of whom covers some of the square's cells of
//! `tile::DEEPEST_ZOOM` and writes a whole tile of the square that holds its
//! own cells' roads alone. The pieces travel as one answer, laid end to end
//! with no geometry merged.
//!
//! All integers are little-endian:
//!
//! ```text
//!     0   4 bytes  magic "IMRS"
//!     4   u8       version, 1
//!     5   u8       piece count, 1 to 16
//!     6   u16      0
//!     then for each piece:
//!         u16      the cells its roads cover
//!         u16      0
//!         u32      byte count of the piece
//!     then the pieces, each a tile (`RoadTile`) of the square
//! ```
//!
//! # The cells
//!
//! The cells are the square's tiles of `DEEPEST_ZOOM`, `x` from the west and
//! `y` from the north: in a tile two zooms coarser the cell is the bit
//! `y * 4 + x`, in one a zoom coarser the bit `y * 2 + x`, and a tile of
//! `DEEPEST_ZOOM` is its one cell, the bit 0. The other bits are not read.
//!
//! The flat map draws no road of its own in the cells some piece covers and
//! draws them in the others. A tile under `EVERY_ROAD_ZOOM` holds bridges
//! alone and covers no cell, whatever its pieces say.
//!
//! A tile coarser than `DEEPEST_ZOOM` always travels in pieces, were it one
//! piece by one maker, and a tile of `DEEPEST_ZOOM` always bare, as one
//! piece that is its one cell. The other way round an answer is refused.
//!
//! The pieces of a square are apart: an id in one names nothing in another,
//! and each has its base height, its styles and its shadows.

use crate::RoadTile;
use crate::error::{RoadTileError, malformed};
use crate::tile::{DEEPEST_ZOOM, EVERY_ROAD_ZOOM};

pub const MAGIC: [u8; 4] = *b"IMRS";
pub const VERSION: u8 = 1;
pub const MOST_PIECES: usize = 16;
const HEADER_BYTE_COUNT: usize = 8;
const ENTRY_BYTE_COUNT: usize = 8;

/// A piece of a square: the cells its roads cover and its tile's bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece<'a> {
    pub cells: u16,
    pub tile: &'a [u8],
}

/// Every cell of a tile of `zoom`: none under `EVERY_ROAD_ZOOM`, and the one
/// of a tile of `DEEPEST_ZOOM` or deeper.
pub fn every_cell(zoom: u32) -> u16 {
    if zoom < EVERY_ROAD_ZOOM {
        return 0;
    }
    let side = 1u32 << DEEPEST_ZOOM.saturating_sub(zoom).min(2);
    ((1u32 << (side * side)) - 1) as u16
}

/// The cells of a tile of `zoom` its `pieces` cover between them.
pub fn covered_cells(zoom: u32, pieces: &[Piece<'_>]) -> u16 {
    pieces.iter().fold(0, |cells, piece| cells | piece.cells) & every_cell(zoom)
}

/// The pieces of an answer for a tile of `zoom`: the ones it lists under
/// `DEEPEST_ZOOM`, and the one a bare tile is from it on.
pub fn split(data: &[u8], zoom: u32) -> Result<Vec<Piece<'_>>, RoadTileError> {
    if zoom >= DEEPEST_ZOOM {
        if !data.starts_with(&RoadTile::MAGIC) {
            return Err(RoadTileError::BadMagic);
        }
        return Ok(vec![Piece { cells: every_cell(zoom), tile: data }]);
    }
    let Some(header) = data.first_chunk::<HEADER_BYTE_COUNT>() else {
        return Err(RoadTileError::Truncated);
    };
    if header[..4] != MAGIC {
        return Err(RoadTileError::BadMagic);
    }
    if header[4] != VERSION {
        return Err(RoadTileError::UnsupportedVersion(u32::from(header[4])));
    }
    let count = usize::from(header[5]);
    if count == 0 || count > MOST_PIECES {
        return Err(malformed(format!("{count} pieces, of 1 to {MOST_PIECES}")));
    }
    let Some(entries) = data.get(HEADER_BYTE_COUNT..HEADER_BYTE_COUNT + count * ENTRY_BYTE_COUNT) else {
        return Err(RoadTileError::Truncated);
    };
    let mut rest = &data[HEADER_BYTE_COUNT + count * ENTRY_BYTE_COUNT..];
    let mut pieces = Vec::with_capacity(count);
    for entry in entries.as_chunks::<ENTRY_BYTE_COUNT>().0 {
        let cells = u16::from_le_bytes([entry[0], entry[1]]);
        let length = u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]) as usize;
        let Some((tile, after)) = rest.split_at_checked(length) else {
            return Err(RoadTileError::Truncated);
        };
        pieces.push(Piece { cells, tile });
        rest = after;
    }
    if !rest.is_empty() {
        return Err(malformed("bytes after the last piece"));
    }
    Ok(pieces)
}

/// The pieces as one answer.
pub fn join(pieces: &[Piece<'_>]) -> Result<Vec<u8>, RoadTileError> {
    if pieces.is_empty() || pieces.len() > MOST_PIECES {
        return Err(malformed(format!("{} pieces, of 1 to {MOST_PIECES}", pieces.len())));
    }
    let mut out = Vec::with_capacity(HEADER_BYTE_COUNT + pieces.iter().map(|piece| ENTRY_BYTE_COUNT + piece.tile.len()).sum::<usize>());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&[VERSION, pieces.len() as u8, 0, 0]);
    for piece in pieces {
        let Ok(length) = u32::try_from(piece.tile.len()) else {
            return Err(malformed("a piece is too long"));
        };
        out.extend_from_slice(&piece.cells.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&length.to_le_bytes());
    }
    for piece in pieces {
        out.extend_from_slice(piece.tile);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cells_of_a_tile_are_its_squares_of_the_deepest_zoom() {
        assert_eq!([12, 13, 14, 15, 16, 17].map(every_cell), [0, 0, 0xffff, 0b1111, 1, 1]);
    }

    #[test]
    fn an_answer_is_its_pieces_end_to_end() {
        let (west, east) = ([RoadTile::MAGIC.as_slice(), &[1, 2, 3, 4, 5]].concat(), [RoadTile::MAGIC.as_slice(), &[4]].concat());
        let pieces = [Piece { cells: 0b0011, tile: &west }, Piece { cells: 0b1000_0000, tile: &east }];
        let joined = join(&pieces).unwrap();
        assert_eq!(joined.len(), 8 + 16 + west.len() + east.len());
        assert_eq!(split(&joined, 14).unwrap(), pieces);
        assert_eq!(covered_cells(14, &pieces), 0b1000_0011);
        // A tile a zoom coarser than the deepest has four cells, and one of the bridges none.
        assert_eq!(covered_cells(15, &pieces), 0b0011);
        assert_eq!(covered_cells(13, &pieces), 0);
        // A tile of the deepest zoom is bare, its one cell, and a coarser one never is.
        assert_eq!(split(&west, 16).unwrap(), [Piece { cells: 1, tile: &west }]);
        assert_eq!(split(&west, 14), Err(RoadTileError::BadMagic));
        assert_eq!(split(&joined, 16), Err(RoadTileError::BadMagic));
    }

    #[test]
    fn an_answer_that_does_not_add_up_is_refused() {
        let tile = RoadTile::MAGIC.to_vec();
        let joined = join(&[Piece { cells: 1, tile: &tile }]).unwrap();
        assert_eq!(split(&joined[..joined.len() - 1], 14), Err(RoadTileError::Truncated));
        assert!(matches!(split(&[joined.as_slice(), &[0]].concat(), 14), Err(RoadTileError::Malformed(_))));
        let mut other = joined.clone();
        other[4] = 2;
        assert_eq!(split(&other, 14), Err(RoadTileError::UnsupportedVersion(2)));
        other[4] = 1;
        other[5] = 0;
        assert!(matches!(split(&other, 14), Err(RoadTileError::Malformed(_))));
        assert_eq!(split(b"IMRX\x01\x01\x00\x00", 14), Err(RoadTileError::BadMagic));
        assert!(join(&[]).is_err());
    }
}
