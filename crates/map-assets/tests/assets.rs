// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The assets are the files their READMEs describe.

use sha2::{Digest, Sha256};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The README records the asset's SHA-256 and its size in bytes.
fn assert_recorded(readme: &str, asset: &map_assets::Asset) {
    let digest = hex(&Sha256::digest(asset.bytes));
    assert!(readme.contains(&format!("`{digest}`")), "{} changed without its README: its SHA-256 is now {digest}", asset.name);
    let size = asset.bytes.len().to_string();
    let grouped: String = size.chars().rev().collect::<Vec<_>>().chunks(3).map(|group| group.iter().collect::<String>()).collect::<Vec<_>>().join(",").chars().rev().collect();
    assert!(readme.contains(&format!("{grouped} bytes")), "the README's size of {} is not {grouped} bytes", asset.name);
}

#[test]
fn the_overview_is_the_archive_its_readme_records() {
    assert_recorded(include_str!("../overview/README.md"), &map_assets::OVERVIEW);
}

/// The cloud mask is the cube its README describes: KTX 1, one channel, six
/// faces of 512 with every mip, each level's rows padded to four bytes.
#[test]
fn the_cloud_mask_is_the_cube_its_readme_records() {
    let asset = &map_assets::CLOUD_MASK;
    assert_recorded(include_str!("../clouds/README.md"), asset);
    let bytes = asset.bytes;
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    assert_eq!(&bytes[..12], b"\xABKTX 11\xBB\r\n\x1A\n");
    assert_eq!([word(12), word(28), word(36), word(40), word(52), word(56), word(60)], [0x0403_0201, 0x8229, 512, 512, 6, 10, 0]);
    let mut at = 64;
    for level in 0..10 {
        let side = 512usize >> level;
        assert_eq!(word(at) as usize, side * side.next_multiple_of(4), "level {level}");
        at += 4 + 6 * word(at) as usize;
    }
    assert_eq!(at, bytes.len());
}

#[test]
fn the_label_images_are_the_files_their_readme_records() {
    let readme = include_str!("../labels/README.md");
    for asset in [&map_assets::TEXT_ATLAS, &map_assets::TEXT_ATLAS_METRICS, &map_assets::THIN_TEXT_ATLAS, &map_assets::THIN_TEXT_ATLAS_METRICS, &map_assets::POI_SPRITES, &map_assets::POI_SPRITES_LAYOUT] {
        assert_recorded(readme, asset);
    }
}

/// An image's pixels as a renderer uploads them: RGBA with straight alpha,
/// the top row first, 4 bytes a pixel.
fn rgba_pixels(asset: &map_assets::Asset) -> (u32, u32, Vec<u8>) {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(asset.bytes)).unwrap_or_else(|why| panic!("{}: {why}", asset.name));
    assert!(decoder.has_alpha(), "{} has alpha", asset.name);
    let (width, height) = decoder.dimensions();
    let mut pixels = vec![0u8; decoder.output_buffer_size().expect("a size")];
    decoder.read_image(&mut pixels).unwrap_or_else(|why| panic!("{}: {why}", asset.name));
    (width, height, pixels)
}

/// The digest a port that keeps the pixels themselves checks its copy
/// against (Swift's `.bgra`, in its own byte order): an encoder that changes
/// the file but not the pixels leaves it as it is.
#[test]
fn the_label_images_decode_to_the_pixels_their_readme_records() {
    let readme = include_str!("../labels/README.md");
    for (asset, side) in [(&map_assets::TEXT_ATLAS, 2048), (&map_assets::THIN_TEXT_ATLAS, 2048), (&map_assets::POI_SPRITES, 640)] {
        let (width, height, pixels) = rgba_pixels(asset);
        assert_eq!((width, height), (side, side), "{}", asset.name);
        let digest = hex(&Sha256::digest(&pixels));
        assert!(readme.contains(&format!("`{digest}`")), "{}'s pixels changed without its README: their SHA-256 is now {digest}", asset.name);
    }
}

#[test]
fn the_metrics_describe_their_images() {
    for (metrics, image) in [(&map_assets::TEXT_ATLAS_METRICS, &map_assets::TEXT_ATLAS), (&map_assets::THIN_TEXT_ATLAS_METRICS, &map_assets::THIN_TEXT_ATLAS)] {
        let text = std::str::from_utf8(metrics.bytes).expect("UTF-8");
        let (width, height, _) = rgba_pixels(image);
        // msdf-atlas-gen's header: the atlas's kind and size, its origin at the bottom.
        for field in ["\"type\":\"mtsdf\"".to_owned(), format!("\"width\":{width}"), format!("\"height\":{height}"), "\"yOrigin\":\"bottom\"".to_owned()] {
            assert!(text.contains(&field), "{} has {field}", metrics.name);
        }
    }
}

#[test]
fn the_label_images_are_lossless_webp() {
    for asset in [&map_assets::TEXT_ATLAS, &map_assets::THIN_TEXT_ATLAS, &map_assets::POI_SPRITES] {
        let bytes = asset.bytes;
        assert_eq!((&bytes[..4], &bytes[8..12]), (&b"RIFF"[..], &b"WEBP"[..]), "{} is a WebP file", asset.name);
        // The first chunk of a simple lossless file is VP8L.
        assert_eq!(&bytes[12..16], b"VP8L", "{} is lossless", asset.name);
    }
}

#[test]
fn the_overview_is_a_pmtiles_archive_of_zooms_0_to_7() {
    let bytes = map_assets::OVERVIEW.bytes;
    assert_eq!(&bytes[..7], b"PMTiles");
    assert_eq!(bytes[7], 3, "version 3");
    // The v3 header: min_zoom at byte 100, max_zoom at 101.
    assert_eq!((bytes[100], bytes[101]), (0, 7));
}

#[test]
fn the_trees_are_the_files_their_readme_records() {
    for (asset, ..) in tree_models() {
        assert_recorded(include_str!("../trees/README.md"), asset);
    }
    for brush in tree_brushes() {
        assert_recorded(include_str!("../trees/README.md"), brush);
    }
    assert_recorded(include_str!("../trees/README.md"), &map_assets::TREE_ZONES);
}

type LevelCounts = [(usize, usize); 2];

/// Each tree model with its height and radius in metres and its levels'
/// vertices and indices.
fn tree_models() -> [(&'static map_assets::Asset, &'static str, &'static str, LevelCounts); 5] {
    [
        (&map_assets::TREE_MODEL, "8.10", "3.65", [(103, 300), (56, 153)]),
        (&map_assets::PALM_TREE_MODEL, "8.84", "4.34", [(112, 300), (60, 126)]),
        (&map_assets::CONIFER_TREE_MODEL, "9.00", "2.00", [(105, 300), (36, 96)]),
        (&map_assets::UMBRELLA_PINE_TREE_MODEL, "8.95", "3.65", [(103, 300), (41, 108)]),
        (&map_assets::ACACIA_TREE_MODEL, "6.26", "4.18", [(94, 300), (50, 147)]),
    ]
}

fn tree_brushes() -> [&'static map_assets::Asset; 5] {
    [&map_assets::TREE_BRUSH, &map_assets::PALM_TREE_BRUSH, &map_assets::CONIFER_TREE_BRUSH, &map_assets::UMBRELLA_PINE_TREE_BRUSH, &map_assets::ACACIA_TREE_BRUSH]
}

/// A brush is KTX 1: one channel of bytes (`GL_R8`), every mip down to a
/// single texel, each row padded to four bytes.
#[test]
fn the_tree_brushes_have_the_format_their_readme_describes() {
    for brush in tree_brushes() {
        let bytes = brush.bytes;
        assert_eq!(&bytes[..12], b"\xabKTX 11\xbb\r\n\x1a\n", "{}", brush.name);
        let word = |index: usize| u32_at(bytes, 12 + 4 * index);
        // The byte order, bytes, one of a texel, red, R8, red.
        assert_eq!((word(0), word(1), word(2), word(3), word(4), word(5)), (0x0403_0201, 0x1401, 1, 0x1903, 0x8229, 0x1903), "{}", brush.name);
        let (width, height, mips) = (word(6), word(7), word(11));
        assert!(width.is_power_of_two() && height.is_power_of_two(), "{}", brush.name);
        assert_eq!(mips, width.max(height).ilog2() as usize + 1, "{} holds every mip", brush.name);
        let mut offset = 64 + word(12);
        for mip in 0..mips {
            let (mip_width, mip_height) = ((width >> mip).max(1), (height >> mip).max(1));
            assert_eq!(u32_at(bytes, offset), mip_width.next_multiple_of(4) * mip_height, "{} mip {mip}", brush.name);
            offset += 4 + u32_at(bytes, offset);
        }
        assert_eq!(offset, bytes.len(), "{}", brush.name);
    }
}

fn u32_at(bytes: &[u8], offset: usize) -> usize {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("four bytes")) as usize
}

/// The tables the README describes: the header, one entry a level, each
/// level's geometry 256-aligned within the file, every index a vertex of
/// its level, whole triangles.
#[test]
fn the_tree_models_have_the_format_their_readme_describes() {
    for (asset, height, radius, counts) in tree_models() {
        assert_tree_model(asset, (height, radius), &counts);
    }
}

fn assert_tree_model(asset: &map_assets::Asset, size: (&str, &str), expected_counts: &[(usize, usize)]) {
    let bytes = asset.bytes;
    assert_eq!(&bytes[..4], b"IMTR");
    assert_eq!(u32_at(bytes, 4), 2, "format version");
    let levels = u32_at(bytes, 8);
    let height = f32::from_le_bytes(bytes[12..16].try_into().expect("four bytes"));
    let radius = f32::from_le_bytes(bytes[16..20].try_into().expect("four bytes"));
    assert_eq!((format!("{height:.2}"), format!("{radius:.2}")), (size.0.to_owned(), size.1.to_owned()), "{}", asset.name);
    let mut counts = Vec::new();
    for level in 0..levels {
        let entry = 24 + 16 * level;
        let (vertex_offset, vertex_count, index_offset, index_count) = (u32_at(bytes, entry), u32_at(bytes, entry + 4), u32_at(bytes, entry + 8), u32_at(bytes, entry + 12));
        assert_eq!((vertex_offset % 256, index_offset % 256), (0, 0), "level {level} is 256-aligned");
        assert!(vertex_offset >= 24 + 16 * levels && vertex_offset + 20 * vertex_count <= bytes.len(), "level {level}'s vertices lie within the file");
        assert!(index_offset + 2 * index_count <= bytes.len(), "level {level}'s indices lie within the file");
        assert_eq!(index_count % 3, 0, "level {level} is whole triangles");
        let (indices, []) = bytes[index_offset..index_offset + 2 * index_count].as_chunks::<2>() else { unreachable!("an even count of bytes") };
        for index in indices {
            assert!((u16::from_le_bytes(*index) as usize) < vertex_count, "level {level}'s indices name its vertices");
        }
        counts.push((vertex_count, index_count));
    }
    assert_eq!(counts, expected_counts, "{}", asset.name);
}

#[test]
fn every_asset_has_its_own_name() {
    let mut names: Vec<_> = map_assets::ASSETS.iter().map(|asset| asset.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), map_assets::ASSETS.len());
}
