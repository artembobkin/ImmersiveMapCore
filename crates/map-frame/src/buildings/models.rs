// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Which of a tile's models a tile with finer ones in it draws (the Swift
//! `ModelTileCells.runs`). A model lies in the cell of
//! its origin (`tile_parse::buildings::cells`), and the finer tile over that
//! cell holds it too: a tile leaves out the models of the finer tiles in it
//! as it leaves out their buildings, by the same mask.

use std::ops::Range;

use tile_parse::buildings::cells;

/// The runs of a tile's indices that hold the models standing in the cells of
/// `mask`, or `None` for a tile drawn whole. `models` are the tile's, each its
/// run of the indices and its cell (`cells::cell_of`), in the order of the indices.
/// Models one after another are one run.
pub fn runs(models: impl IntoIterator<Item = (Range<u32>, usize)>, mask: u64) -> Option<Vec<Range<u32>>> {
    if mask == cells::ALL {
        return None;
    }
    let mut runs: Vec<Range<u32>> = Vec::new();
    for (indices, cell) in models {
        if indices.is_empty() || mask & (1 << cell) == 0 {
            continue;
        }
        match runs.last_mut() {
            Some(last) if last.end == indices.start => last.end = indices.end,
            _ => runs.push(indices),
        }
    }
    Some(runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tile with finer ones in it draws the models that stand in the cells still its own.
    #[test]
    fn a_tile_draws_the_models_of_its_cells() {
        let of = |mask: u64| runs([(0..30, 0), (30..60, 1), (60..90, 63), (90..120, 5)], mask);
        assert_eq!(of(cells::ALL), None);
        assert_eq!(of(0b100011), Some(vec![0..60, 90..120]));
        assert_eq!(of(1 | 1 << 63), Some(vec![0..30, 60..90]));
        assert_eq!(of(0b100), Some(vec![]));
    }
}
