// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Version 1 of the road tile: what is written comes back, the two tiles of
//! the control scene meet at their edge to the bit, a dash does not start
//! over there, and bytes that are not a tile are refused, never drawn.

use std::collections::BTreeSet;

use road_tile::control_scene::{DASH_METRES, DASHED_WHITE, DOUBLE_YELLOW, GAP_METRES, STREET_EDGE_V, control_scene};
use road_tile::{ObjectKind, RoadTile, RoadTileError, format_version};

const WEST: &[u8] = include_bytes!("format/16-19296-24633.imrd");
const EAST: &[u8] = include_bytes!("format/16-19297-24633.imrd");

fn scene() -> [RoadTile; 2] {
    control_scene(16, 19296, 24633).expect("the scene").tiles
}

fn refused(bytes: &[u8], reason: &str) {
    match RoadTile::decode(bytes) {
        Err(RoadTileError::Malformed(message)) => assert!(message.contains(reason), "{message} does not say {reason}"),
        other => panic!("expected a malformed tile, got {other:?}"),
    }
}

/// The deck vertices of the object `id` on the tile's east or west edge: how
/// far north each is, its height in centimetres, and the bits of its u and v.
fn edge_vertices(tile: &RoadTile, id: &str, edge_step: u16) -> BTreeSet<(u16, u16, u32, u32)> {
    let object = tile.objects.iter().find(|object| object.id == id && object.kind == ObjectKind::Deck).expect("the deck");
    (object.first_vertex..object.first_vertex + object.vertex_count)
        .filter_map(|vertex| {
            let at = vertex * RoadTile::DECK_VERTEX_STRIDE;
            let stored = |offset: usize| u16::from_le_bytes([tile.deck_vertices[at + offset], tile.deck_vertices[at + offset + 1]]);
            let [u, v] = tile.deck_uv(vertex);
            (stored(0) == edge_step).then(|| (stored(2), stored(4) + tile.base_height_cm as u16, u.to_bits(), v.to_bits()))
        })
        .collect()
}

#[test]
fn the_reference_files_are_read_and_written_back_the_same() {
    for bytes in [WEST, EAST] {
        assert_eq!(format_version(bytes), Some(RoadTile::VERSION));
        let tile = RoadTile::decode(bytes).expect("a reference tile");
        assert_eq!(tile.encode().expect("the tile written"), bytes);
    }
    assert_eq!(format_version(b"IMMT\x07\0\0\0"), None);
}

#[test]
fn the_scene_is_what_the_reference_files_hold() {
    for (tile, bytes) in scene().iter().zip([WEST, EAST]) {
        let reference = RoadTile::decode(bytes).expect("a reference tile");
        assert_eq!((tile.zoom, tile.x, tile.y), (reference.zoom, reference.x, reference.y));
        assert_eq!(tile.objects, reference.objects);
        assert_eq!((tile.styles.clone(), tile.lines.clone(), tile.marks.clone()), (reference.styles, reference.lines, reference.marks));
        assert_eq!(tile.hatches, reference.hatches);
        assert_eq!(tile.indices, reference.indices);
    }
}

#[test]
fn the_two_tiles_meet_at_their_edge_to_the_bit() {
    let [west, east] = scene();
    let (west_edge, east_edge) = (RoadTile::GRID_ORIGIN + RoadTile::GRID_TILE, RoadTile::GRID_ORIGIN);
    for id in ["street", "flyover"] {
        let (from_west, from_east) = (edge_vertices(&west, id, west_edge), edge_vertices(&east, id, east_edge));
        assert!(from_west.len() >= 2, "the {id} reaches the edge: {from_west:?}");
        assert_eq!(from_west, from_east, "the {id} is one road across the edge");
    }
    // The same place of both grids is the same place of the map.
    assert_eq!(RoadTile::grid_share(west_edge), 1.0);
    assert_eq!(RoadTile::grid_share(east_edge), 0.0);
    // The flyover crosses the edge off the ground, the street on it.
    let heights: Vec<u16> = edge_vertices(&west, "flyover", west_edge).into_iter().map(|vertex| vertex.1).collect();
    assert!(heights.iter().all(|height| *height == 750), "{heights:?}");
}

#[test]
fn a_dash_does_not_start_over_at_the_edge() {
    let [west, east] = scene();
    for tile in [&west, &east] {
        let street = tile.objects.iter().find(|object| object.id == "street").expect("the street");
        let line = tile.lines[street.first_line..street.first_line + street.line_count].iter().find(|line| line.style == DASHED_WHITE).expect("the dashes");
        let style = tile.styles[usize::from(line.style)];
        assert_eq!((f64::from(style.dash_cm) / 100.0, f64::from(style.gap_cm) / 100.0), (DASH_METRES, GAP_METRES));
        // The edge is 1 m into the dash from 99 m to 102 m: 2 m of it are left for the east tile.
        let painted = |v: f64| style.is_painted_at(v, f64::from(line.phase));
        assert!(painted(STREET_EDGE_V) && painted(STREET_EDGE_V + 1.99) && !painted(STREET_EDGE_V + 2.01));
        assert!(painted(STREET_EDGE_V - 0.99) && !painted(STREET_EDGE_V - 1.01));
    }
    // The street's v at the edge is the same number in both tiles: 100 m.
    let edge = edge_vertices(&east, "street", RoadTile::GRID_ORIGIN);
    assert!(edge.iter().all(|vertex| (f64::from(f32::from_bits(vertex.3)) - STREET_EDGE_V).abs() < 0.01), "{edge:?}");
}

#[test]
fn a_road_is_objects_of_one_id_in_every_tile_it_lies_in() {
    for tile in scene() {
        let kinds: BTreeSet<u8> = tile.objects.iter().filter(|object| object.id == "flyover").map(|object| object.kind as u8).collect();
        assert_eq!(kinds, BTreeSet::from([0, 1, 2, 3, 4]), "the deck, the underside, the sides, the rails and the piers");
        assert!(tile.objects.iter().all(|object| object.fragment == tile.x - 19296));
        let flyover = tile.objects.iter().find(|object| object.id == "flyover" && object.kind == ObjectKind::Deck).expect("the deck");
        assert!(flyover.casts_shadow && flyover.shadow_index_count > 0 && flyover.shadow_index_count < flyover.index_count);
        assert!(tile.lines[flyover.first_line..flyover.first_line + flyover.line_count].iter().any(|line| line.style == DOUBLE_YELLOW));
        let street = tile.objects.iter().find(|object| object.id == "street").expect("the street");
        // The marks and the hatch that lie over the edge are in both tiles.
        assert!(!street.casts_shadow && street.level == 0 && street.mark_count == 5 && street.hatch_count == 1);
    }
}

#[test]
fn bytes_that_are_not_a_tile_are_refused() {
    assert_eq!(RoadTile::decode(&WEST[..WEST.len() - 1]), Err(RoadTileError::Truncated));
    assert_eq!(RoadTile::decode(b"IMMT"), Err(RoadTileError::BadMagic));
    let mut other = WEST.to_vec();
    other[4] = 2;
    assert_eq!(RoadTile::decode(&other), Err(RoadTileError::UnsupportedVersion(2)));
    let mut longer = WEST.to_vec();
    longer.push(0);
    refused(&longer, "bytes follow");

    let tile = RoadTile::decode(WEST).expect("a reference tile");
    // An index past its object's vertices.
    let mut damaged = tile.clone();
    damaged.indices[0] = u16::MAX;
    assert!(damaged.encode().is_err());
    let index_offset = WEST.len() - tile.shadow_indices.len() * 4 - tile.shadow_vertices.len() - tile.indices.len() * 2;
    let mut bytes = WEST.to_vec();
    bytes[index_offset..index_offset + 2].copy_from_slice(&u16::MAX.to_le_bytes());
    refused(&bytes, "an index names a vertex there is not");
    // A shadow index past the shadow vertices.
    let mut bytes = WEST.to_vec();
    let last = bytes.len() - 4;
    bytes[last..].copy_from_slice(&u32::MAX.to_le_bytes());
    refused(&bytes, "a shadow index names a vertex there is not");
    // A line of a style there is not, more lines than an object may have, and a tile outside its zoom.
    let mut damaged = tile.clone();
    damaged.lines[0].style = 9;
    assert!(damaged.encode().is_err());
    let mut damaged = tile.clone();
    damaged.objects[0].line_count = RoadTile::MOST_LINES + 1;
    assert!(damaged.encode().is_err());
    let mut damaged = tile;
    damaged.x = 1 << 16;
    assert!(damaged.encode().is_err());
}
