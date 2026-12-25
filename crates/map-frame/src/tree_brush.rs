// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! A tree's brush: the strokes its crown is painted with, one channel with
//! every mip level, read from the KTX 1 file `map-assets` ships
//! (`trees/README.md`). A renderer uploads [`TreeBrush::texels`] as it is and
//! samples it in the trees' shader. The pictures of the far trees are
//! painted here (`tree_pictures`), by [`TreeBrush::sample`], which reads the
//! texture as the GPU's sampler does: repeated, and linear across texels and
//! levels.

/// The file's magic.
const KTX_MAGIC: [u8; 12] = [0xAB, b'K', b'T', b'X', b' ', b'1', b'1', 0xBB, b'\r', b'\n', 0x1A, b'\n'];
/// The header after the magic: 13 words.
const HEADER_BYTES: usize = 12 + 13 * 4;
/// The words that say one channel of bytes: the byte order, `GL_UNSIGNED_BYTE`,
/// a byte a channel, `GL_RED`, `GL_R8`, `GL_RED`.
const ONE_CHANNEL: [u32; 6] = [0x0403_0201, 0x1401, 1, 0x1903, 0x8229, 0x1903];

/// A brush: its levels, the widest first, a byte a texel, the rows tight.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeBrush {
    width: u32,
    height: u32,
    levels: Vec<Vec<u8>>,
}

impl TreeBrush {
    /// Reads a KTX 1 file of one channel of bytes, one face and no array,
    /// with every level down to a single texel. `None` for anything else.
    pub fn read(bytes: &[u8]) -> Option<TreeBrush> {
        if bytes.get(..12)? != KTX_MAGIC {
            return None;
        }
        let word = |index: usize| -> Option<u32> { Some(u32::from_le_bytes(bytes.get(12 + index * 4..)?.get(..4)?.try_into().ok()?)) };
        for (index, expected) in ONE_CHANNEL.into_iter().enumerate() {
            if word(index)? != expected {
                return None;
            }
        }
        let (width, height, depth, elements, faces, level_count, key_values) = (word(6)?, word(7)?, word(8)?, word(9)?, word(10)?, word(11)?, word(12)?);
        if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) || depth != 0 || elements != 0 || faces != 1 {
            return None;
        }
        if level_count != 32 - width.max(height).leading_zeros() {
            return None;
        }
        let mut at = HEADER_BYTES.checked_add(key_values as usize)?;
        let mut levels = Vec::with_capacity(level_count as usize);
        for level in 0..level_count {
            let (level_width, level_height) = (((width >> level).max(1)) as usize, ((height >> level).max(1)) as usize);
            // A row is padded to four bytes, and so is a level.
            let row_bytes = level_width.next_multiple_of(4);
            let size = u32::from_le_bytes(bytes.get(at..)?.get(..4)?.try_into().ok()?) as usize;
            if size != row_bytes * level_height {
                return None;
            }
            let rows = bytes.get(at + 4..)?.get(..size)?;
            levels.push(rows.chunks_exact(row_bytes).flat_map(|row| &row[..level_width]).copied().collect());
            at += 4 + size.next_multiple_of(4);
        }
        Some(TreeBrush { width, height, levels })
    }

    /// A brush of one texel that paints nothing: what a renderer binds for a
    /// kind whose brush is missing.
    pub fn plain() -> TreeBrush {
        TreeBrush { width: 1, height: 1, levels: vec![vec![128]] }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn level_count(&self) -> u32 {
        self.levels.len() as u32
    }

    /// Every level one after another, the widest first, a byte a texel.
    pub fn texels(&self) -> Vec<u8> {
        self.levels.concat()
    }

    /// The brush at `uv`, repeated, from 0 to 1: linear in its texels and
    /// between the two levels about `level`.
    pub fn sample(&self, uv: [f32; 2], level: f32) -> f32 {
        let last = (self.levels.len() - 1) as f32;
        let level = if level.is_finite() { level.clamp(0.0, last) } else { 0.0 };
        let below = level.floor();
        let low = self.sample_level(uv, below as usize);
        let share = level - below;
        if share <= 0.0 {
            return low;
        }
        low + (self.sample_level(uv, below as usize + 1) - low) * share
    }

    fn sample_level(&self, uv: [f32; 2], level: usize) -> f32 {
        let (width, height) = (((self.width >> level).max(1)) as i64, ((self.height >> level).max(1)) as i64);
        let texels = &self.levels[level];
        // A texel's centre is half a texel in.
        let (x, y) = (uv[0] * width as f32 - 0.5, uv[1] * height as f32 - 0.5);
        if !(x.is_finite() && y.is_finite()) {
            return 0.5;
        }
        let (left, top) = (x.floor(), y.floor());
        let (share_x, share_y) = (x - left, y - top);
        let at = |column: i64, row: i64| f32::from(texels[(row.rem_euclid(height) * width + column.rem_euclid(width)) as usize]);
        let (left, top) = (left as i64, top as i64);
        let upper = at(left, top) + (at(left + 1, top) - at(left, top)) * share_x;
        let lower = at(left, top + 1) + (at(left + 1, top + 1) - at(left, top + 1)) * share_x;
        (upper + (lower - upper) * share_y) / 255.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A KTX 1 file of one channel, `width` by `height`, the texel at
    /// (column, row) of a level `value(level, column, row)`.
    fn ktx(width: u32, height: u32, value: impl Fn(u32, u32, u32) -> u8) -> Vec<u8> {
        let mut bytes = KTX_MAGIC.to_vec();
        let level_count = 32 - width.max(height).leading_zeros();
        for word in ONE_CHANNEL.into_iter().chain([width, height, 0, 0, 1, level_count, 0]) {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        for level in 0..level_count {
            let (level_width, level_height) = ((width >> level).max(1), (height >> level).max(1));
            let row_bytes = level_width.next_multiple_of(4);
            bytes.extend_from_slice(&(row_bytes * level_height).to_le_bytes());
            for row in 0..level_height {
                for column in 0..row_bytes {
                    bytes.push(if column < level_width { value(level, column, row) } else { 0 });
                }
            }
        }
        bytes
    }

    #[test]
    fn a_file_reads_to_its_levels_without_the_padding() {
        let brush = TreeBrush::read(&ktx(4, 2, |level, column, row| (level * 100 + row * 10 + column) as u8)).expect("a brush");
        assert_eq!((brush.width(), brush.height(), brush.level_count()), (4, 2, 3));
        assert_eq!(brush.texels(), [0, 1, 2, 3, 10, 11, 12, 13, 100, 101, 200]);
    }

    #[test]
    fn what_is_no_brush_is_refused() {
        let good = ktx(4, 4, |_, _, _| 7);
        assert!(TreeBrush::read(&good).is_some());
        assert!(TreeBrush::read(&good[..good.len() - 1]).is_none(), "cut short");
        let mut magic = good.clone();
        magic[1] = b'X';
        assert!(TreeBrush::read(&magic).is_none());
        // Four channels.
        let mut format = good.clone();
        format[12 + 3 * 4..12 + 4 * 4].copy_from_slice(&0x1908u32.to_le_bytes());
        assert!(TreeBrush::read(&format).is_none());
        // A level short of the whole chain.
        let mut levels = good;
        levels[12 + 11 * 4] = 2;
        assert!(TreeBrush::read(&levels).is_none());
    }

    #[test]
    fn a_sample_is_linear_and_repeats() {
        // Two columns, 0 and 255: the level below is their mean.
        let brush = TreeBrush::read(&ktx(2, 1, |level, column, _| if level == 1 { 128 } else { (column * 255) as u8 })).expect("a brush");
        assert_eq!(brush.sample([0.25, 0.5], 0.0), 0.0);
        assert_eq!(brush.sample([0.75, 0.5], 0.0), 1.0);
        assert_eq!(brush.sample([0.5, 0.5], 0.0), 0.5);
        // Past the edge the first column comes round again.
        assert_eq!(brush.sample([1.0, 0.5], 0.0), 0.5);
        assert_eq!(brush.sample([1.25, 0.5], 0.0), 0.0);
        // Half way to the next level, and no further than the last.
        assert!((brush.sample([0.25, 0.5], 0.5) - 64.0 / 255.0).abs() < 1e-6);
        assert!((brush.sample([0.25, 0.5], 9.0) - 128.0 / 255.0).abs() < 1e-6);
        assert!((TreeBrush::plain().sample([0.3, 0.8], 2.0) - 128.0 / 255.0).abs() < 1e-6);
    }
}
