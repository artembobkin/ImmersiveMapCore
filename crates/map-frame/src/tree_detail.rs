// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Which of a tile's trees a frame draws as their models and which as
//! sprites (the Swift `TreeDetailSplit`). A tree is drawn as its model while
//! it stands high enough on the screen, which is its height over its
//! distance from the eye: `ratio` times the distance or more.
//!
//! A tile whose trees all fall on one side is drawn from its own instances.
//! Any other gets a copy of the trees it draws, the near ones first and the
//! far ones after, made again only when the eye has moved a step
//! ([`stepped_eye`]) or the trees it draws have changed: the test runs on
//! the CPU, a tree at a time, and no vertex of a far tree's model is
//! processed.
//!
//! Everything here is in the tile's own space: the eye and the trees' points
//! in tile units, a height in tile units as an instance carries it.

/// The arena's tree instance (`tile_parse::trees::TreeInstance`): the point,
/// the height, the packed turn and tint.
pub const INSTANCE_STRIDE: usize = 16;
/// The steps of a tile's side the eye is rounded to before the split: a
/// tree's detail does not turn on a movement finer than this.
pub const EYE_STEPS_PER_TILE: f32 = 128.0;
const TILE_EXTENT: f32 = 4096.0;

/// Which side of the split a whole tile falls on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeSide {
    /// Every tree draws as its model.
    Near,
    /// Every tree draws as a sprite.
    Far,
    Both,
}

/// How many times its distance from the eye a tree's height must be for the
/// tree to stand `sprite_screen_height` of the view's height on screen.
/// `vertical_scale` is the projection's, the cotangent of half the vertical
/// field of view. Zero, which keeps every tree a model, when either is not
/// a positive number.
pub fn detail_ratio(sprite_screen_height: f64, vertical_scale: f64) -> f32 {
    if vertical_scale.is_finite() && vertical_scale > 0.0 && sprite_screen_height.is_finite() && sprite_screen_height > 0.0 {
        (sprite_screen_height * 2.0 / vertical_scale) as f32
    } else {
        0.0
    }
}

/// The eye on the grid the split is made at.
pub fn stepped_eye(eye: [f32; 3]) -> [f32; 3] {
    let step = TILE_EXTENT / EYE_STEPS_PER_TILE;
    eye.map(|part| (part / step).round() * step)
}

fn float(bytes: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Whether a tree at `position` of `height` is drawn as its model.
pub fn is_near(position: [f32; 2], height: f32, eye: [f32; 3], ratio: f32) -> bool {
    let offset = [position[0] - eye[0], position[1] - eye[1], height * 0.5 - eye[2]];
    height * height >= ratio * ratio * (offset[0] * offset[0] + offset[1] * offset[1] + offset[2] * offset[2])
}

/// The least and the greatest height among `instances`, zeros for none.
pub fn heights(instances: &[u8]) -> (f32, f32) {
    let mut heights = instances.as_chunks::<INSTANCE_STRIDE>().0.iter().map(|tree| float(tree, 8));
    let Some(first) = heights.next() else { return (0.0, 0.0) };
    heights.fold((first, first), |(least, greatest), height| (least.min(height), greatest.max(height)))
}

/// Which side a tile's trees fall on by their heights alone: a tile far
/// enough for its tallest tree to be a sprite at its nearest point, or near
/// enough for its lowest to be a model at its farthest.
pub fn side(heights: (f32, f32), eye: [f32; 3], ratio: f32) -> TreeSide {
    let (lowest, tallest) = heights;
    let nearest = [eye[0].clamp(0.0, TILE_EXTENT), eye[1].clamp(0.0, TILE_EXTENT)];
    let farthest = [if eye[0] < TILE_EXTENT * 0.5 { TILE_EXTENT } else { 0.0 }, if eye[1] < TILE_EXTENT * 0.5 { TILE_EXTENT } else { 0.0 }];
    let length = |x: f32, y: f32, z: f32| (x * x + y * y + z * z).sqrt();
    let least = length(nearest[0] - eye[0], nearest[1] - eye[1], (eye[2].abs() - tallest).max(0.0));
    let greatest = length(farthest[0] - eye[0], farthest[1] - eye[1], eye[2].abs() + tallest);
    if tallest < ratio * least {
        TreeSide::Far
    } else if lowest >= ratio * greatest {
        TreeSide::Near
    } else {
        TreeSide::Both
    }
}

/// The trees of `ranges` (half-open, in trees) of `instances`, the near
/// ones first and the far ones after, each side in the order it had, and
/// how many are near.
pub fn split(instances: &[u8], ranges: &[(u32, u32)], eye: [f32; 3], ratio: f32) -> (Vec<u8>, u32) {
    let count = instances.len() / INSTANCE_STRIDE;
    let mut near = Vec::new();
    let mut far = Vec::new();
    for &(start, end) in ranges {
        for index in (start as usize).min(count)..(end as usize).min(count) {
            let tree = &instances[index * INSTANCE_STRIDE..][..INSTANCE_STRIDE];
            if is_near([float(tree, 0), float(tree, 4)], float(tree, 8), eye, ratio) {
                near.extend_from_slice(tree);
            } else {
                far.extend_from_slice(tree);
            }
        }
    }
    let near_count = (near.len() / INSTANCE_STRIDE) as u32;
    near.extend_from_slice(&far);
    (near, near_count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(x: f32, y: f32, height: f32) -> [u8; INSTANCE_STRIDE] {
        let mut bytes = [0u8; INSTANCE_STRIDE];
        for (at, value) in [x, y, height].into_iter().enumerate() {
            bytes[at * 4..at * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn a_tree_is_near_while_it_is_tall_enough_for_its_distance() {
        // The middle of a tree 100 tall is 50 up: level with the eye.
        let eye = [0.0, 0.0, 50.0];
        assert!(is_near([990.0, 0.0], 100.0, eye, 0.1));
        assert!(!is_near([1010.0, 0.0], 100.0, eye, 0.1));
        assert!(is_near([1010.0, 0.0], 102.0, eye, 0.1), "a taller tree from further");
    }

    #[test]
    fn the_near_trees_come_first_and_both_keep_their_order() {
        let trees: Vec<u8> = [5000.0, 10.0, 6000.0, 20.0, 30.0, 7000.0].into_iter().flat_map(|x| tree(x, 0.0, 100.0)).collect();
        let (copy, near) = split(&trees, &[(0, 2), (3, 6)], [0.0, 0.0, 50.0], 0.1);
        let xs: Vec<f32> = copy.as_chunks::<INSTANCE_STRIDE>().0.iter().map(|tree| float(tree, 0)).collect();
        assert_eq!(near, 3);
        assert_eq!(xs, [10.0, 20.0, 30.0, 5000.0, 7000.0]);
    }

    #[test]
    fn a_tile_far_or_near_enough_is_of_one_side() {
        let heights = heights(&[tree(0.0, 0.0, 80.0), tree(0.0, 0.0, 120.0)].concat());
        assert_eq!(heights, (80.0, 120.0));
        assert_eq!(side(heights, [-20_000.0, 0.0, 100.0], 0.1), TreeSide::Far);
        assert_eq!(side(heights, [2048.0, 2048.0, 100.0], 0.01), TreeSide::Near);
        assert_eq!(side(heights, [2048.0, 2048.0, 100.0], 0.1), TreeSide::Both);
    }

    #[test]
    fn the_ratio_is_the_share_of_the_view_a_tree_stands() {
        assert_eq!(detail_ratio(0.02, 2.0), 0.02);
        assert_eq!(detail_ratio(0.0, 2.0), 0.0);
        assert_eq!(detail_ratio(0.02, f64::NAN), 0.0);
        assert_eq!(stepped_eye([33.0, -15.0, 48.1]), [32.0, 0.0, 64.0]);
    }
}
