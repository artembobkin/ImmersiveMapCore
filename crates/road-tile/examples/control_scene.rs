// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Writes the control scene: `roads.pmtiles` of its two tiles, and each tile
//! beside it as `<zoom>-<x>-<y>.imrd`.
//!
//!     cargo run -p road-tile --example control_scene -- <folder> [zoom x y]
//!
//! `x` and `y` are the west tile's. Without them the scene is written where
//! the format's reference files are of: 16/19296/24633.

use road_tile::RoadTile;
use road_tile::control_scene::control_scene;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let Some(folder) = arguments.first().map(std::path::PathBuf::from) else {
        eprintln!("usage: control_scene <folder> [zoom x y]");
        std::process::exit(2);
    };
    let number = |at: usize, otherwise: u32| arguments.get(at).map_or(otherwise, |text| text.parse().expect("a whole number"));
    let (zoom, x, y) = (number(1, 16), number(2, 19296), number(3, 24633));
    let scene = control_scene(zoom, x, y).expect("the scene");
    std::fs::create_dir_all(&folder).expect("the folder");
    let mut tiles = Vec::new();
    for tile in &scene.tiles {
        let bytes = tile.encode().expect("a tile");
        assert_eq!(&RoadTile::decode(&bytes).expect("the tile read back"), tile);
        println!(
            "{}/{}/{}: {} bytes, {} objects, {} deck and {} plain vertices, {} triangles, {} shadow triangles",
            tile.zoom,
            tile.x,
            tile.y,
            bytes.len(),
            tile.objects.len(),
            tile.deck_vertex_count(),
            tile.plain_vertex_count(),
            tile.indices.len() / 3,
            tile.shadow_indices.len() / 3
        );
        std::fs::write(folder.join(format!("{}-{}-{}.imrd", tile.zoom, tile.x, tile.y)), &bytes).expect("the tile written");
        tiles.push(pmtiles::WriterTile { z: tile.zoom as u8, x: tile.x, y: tile.y, data: bytes });
    }
    let archive = pmtiles::write_archive(tiles, pmtiles::Compression::None, pmtiles::TileType::Unknown).expect("an archive");
    std::fs::write(folder.join("roads.pmtiles"), archive).expect("the archive written");
    println!("a tile is {:.2} m across; written to {}", scene.tile_metres, folder.display());
}
