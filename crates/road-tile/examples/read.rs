// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Reads road tiles and says what each holds, or why it is none.
//!
//!     cargo run -p road-tile --example read -- <tile.imrd>...
//!
//! Ends with an error when a tile is refused or is not written back the same.

use road_tile::RoadTile;

fn main() {
    let mut failed = false;
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).expect("the file");
        match RoadTile::decode(&bytes) {
            Ok(tile) => {
                let same = tile.encode().is_ok_and(|written| written == bytes);
                failed |= !same;
                println!(
                    "{path}: {}/{}/{}, {} bytes, {} objects, {} deck and {} plain vertices, {} triangles, {} shadow triangles, {} lines, {} marks, {} hatches, {} styles, base {} cm, written back {}",
                    tile.zoom,
                    tile.x,
                    tile.y,
                    bytes.len(),
                    tile.objects.len(),
                    tile.deck_vertex_count(),
                    tile.plain_vertex_count(),
                    tile.indices.len() / 3,
                    tile.shadow_indices.len() / 3,
                    tile.lines.len(),
                    tile.marks.len(),
                    tile.hatches.len(),
                    tile.styles.len(),
                    tile.base_height_cm,
                    if same { "the same" } else { "DIFFERENT" }
                );
            }
            Err(error) => {
                failed = true;
                println!("{path}: refused: {error}");
            }
        }
    }
    if failed {
        std::process::exit(1);
    }
}
