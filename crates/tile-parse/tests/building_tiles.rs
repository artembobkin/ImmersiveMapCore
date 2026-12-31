// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The reading of a tile's buildings: their tags, the volumes they raise, the
//! cells these are cut into, which of them a model stands in for, and what the
//! parser of the map's own tiles does with them. On small synthetic tiles encoded here
//! by a minimal MVT writer independent of the decoder. Ported from the Swift
//! `BuildingTileParserTests`, `BuildingTileCellsTests`, `BuildingRoofLabelTests`
//! and `GroundReliefBuildingParseTests`.

use std::collections::{BTreeMap, BTreeSet};

use map_style::adaptation::{GlyphCoverage, TileLabelDecisions};
use map_style::style::default::{ProtomapsBasemapMapStyle, ProtomapsBasemapTheme};
use map_style::style::{AnyMapStyle, MapStyleRuntime};
use map_style::support::{LabelFallbackPolicy, LabelLanguage};
use tile_parse::buildings::{COARSEST_ZOOM, cells};
use tile_parse::buildings::packing::BUILDING_TILE_FORMAT_VERSION;
use tile_parse::buildings::tile_parser::{BuildingTileParser, PreparedBuildingTile, read_building};
use tile_parse::coordinate_space::render_point;
use tile_parse::geom::V2;
use tile_parse::options::TileParseOptions;
use tile_parse::parser::{PreparedTile, TileMvtParser};
use tile_parse::tile::Tile;
use tile_parse::trees;

// MARK: A minimal MVT writer

fn varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn key(out: &mut Vec<u8>, field: u32, wire: u32) {
    varint(out, ((field << 3) | wire) as u64);
}

fn bytes_field(out: &mut Vec<u8>, field: u32, bytes: &[u8]) {
    key(out, field, 2);
    varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

fn packed(out: &mut Vec<u8>, field: u32, values: &[u32]) {
    let mut body = Vec::new();
    for &v in values {
        varint(&mut body, v as u64);
    }
    bytes_field(out, field, &body);
}

fn zigzag(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

/// A tag's value, in every number type a tile may spell it.
#[derive(Clone, Copy)]
enum Tag {
    Text(&'static str),
    Float(f32),
    Double(f64),
    Int(i64),
    UInt(u64),
    SInt(i64),
}

impl Tag {
    fn encode(self) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            Tag::Text(text) => bytes_field(&mut out, 1, text.as_bytes()),
            Tag::Float(v) => {
                key(&mut out, 2, 5);
                out.extend_from_slice(&v.to_le_bytes());
            }
            Tag::Double(v) => {
                key(&mut out, 3, 1);
                out.extend_from_slice(&v.to_le_bytes());
            }
            Tag::Int(v) => {
                key(&mut out, 4, 0);
                varint(&mut out, v as u64);
            }
            Tag::UInt(v) => {
                key(&mut out, 5, 0);
                varint(&mut out, v);
            }
            Tag::SInt(v) => {
                key(&mut out, 6, 0);
                varint(&mut out, ((v << 1) ^ (v >> 63)) as u64);
            }
        }
        out
    }
}

#[derive(Clone)]
struct Spec {
    id: u64,
    /// One point, or a ring with its last point not repeated.
    points: Vec<(i32, i32)>,
    tags: Vec<(&'static str, Tag)>,
}

impl Spec {
    /// A square building of `size` from a corner in tile units (y down).
    fn building(id: u64, x: i32, y: i32, size: i32, height: i64) -> Spec {
        Spec { id, points: square(x, y, size), tags: vec![("kind", Tag::Text("building")), ("height", Tag::UInt(height as u64))] }
    }

    fn tag(mut self, name: &'static str, value: Tag) -> Spec {
        self.tags.retain(|(other, _)| *other != name);
        self.tags.push((name, value));
        self
    }
}

fn square(x: i32, y: i32, size: i32) -> Vec<(i32, i32)> {
    vec![(x, y), (x + size, y), (x + size, y + size), (x, y + size)]
}

fn encode_layer(name: &str, features: &[Spec]) -> Vec<u8> {
    let mut keys: Vec<&str> = Vec::new();
    let mut values: Vec<Vec<u8>> = Vec::new();
    let mut layer = Vec::new();
    key(&mut layer, 15, 0);
    varint(&mut layer, 2);
    bytes_field(&mut layer, 1, name.as_bytes());
    for spec in features {
        let mut feature = Vec::new();
        key(&mut feature, 1, 0);
        varint(&mut feature, spec.id);
        let mut tags = Vec::new();
        for (name, value) in &spec.tags {
            let key_index = keys.iter().position(|k| k == name).unwrap_or_else(|| {
                keys.push(name);
                keys.len() - 1
            });
            values.push(value.encode());
            tags.extend([key_index as u32, values.len() as u32 - 1]);
        }
        packed(&mut feature, 2, &tags);
        let mut commands = vec![(1 << 3) | 1, zigzag(spec.points[0].0), zigzag(spec.points[0].1)];
        let is_polygon = spec.points.len() > 1;
        if is_polygon {
            commands.push(((spec.points.len() as u32 - 1) << 3) | 2);
            for pair in spec.points.windows(2) {
                commands.extend([zigzag(pair[1].0 - pair[0].0), zigzag(pair[1].1 - pair[0].1)]);
            }
            // ClosePath.
            commands.push((1 << 3) | 7);
        }
        key(&mut feature, 3, 0);
        varint(&mut feature, if is_polygon { 3 } else { 1 });
        packed(&mut feature, 4, &commands);
        bytes_field(&mut layer, 2, &feature);
    }
    for k in &keys {
        bytes_field(&mut layer, 3, k.as_bytes());
    }
    for v in &values {
        bytes_field(&mut layer, 4, v);
    }
    key(&mut layer, 5, 0);
    varint(&mut layer, 4096);
    layer
}

fn encode_tile(layers: &[(&str, &[Spec])]) -> Vec<u8> {
    let mut tile = Vec::new();
    for (name, features) in layers {
        bytes_field(&mut tile, 3, &encode_layer(name, features));
    }
    tile
}

// MARK: The parsers

const COARSEST: Tile = Tile { z: 11, x: 1238, y: 642 };
const LAYERED: Tile = Tile { z: 12, x: 2477, y: 1285 };
const BLOCK: Tile = Tile { z: 13, x: 4954, y: 2570 };
const MERGED: Tile = Tile { z: 14, x: 9908, y: 5140 };
const APART: Tile = Tile { z: 15, x: 19816, y: 10280 };
const NEAR: Tile = Tile { z: 16, x: 39632, y: 20560 };

fn runtime(theme: ProtomapsBasemapTheme) -> MapStyleRuntime {
    MapStyleRuntime::new(&AnyMapStyle::new(&ProtomapsBasemapMapStyle::new(theme)))
}

fn parse(features: &[Spec], tile: Tile) -> Option<PreparedBuildingTile> {
    BuildingTileParser::new(runtime(day_theme())).parse(tile, &encode_tile(&[("buildings", features)])).expect("the writer writes a valid tile")
}

/// The map's own tile, its trees on from `trees_from`.
fn parse_map(layers: &[(&str, &[Spec])], tile: Tile, trees_from: i32) -> PreparedTile {
    parse_map_with(layers, tile, trees_from, true)
}

fn parse_map_with(layers: &[(&str, &[Spec])], tile: Tile, trees_from: i32, buildings_enabled: bool) -> PreparedTile {
    let style = runtime(day_theme());
    let decisions = TileLabelDecisions::new(style.style.as_ref(), GlyphCoverage::legacy_atlas_for_tests(), &LabelLanguage::english(), LabelFallbackPolicy::International);
    let options = TileParseOptions::new(true, false, Some(15), None, 16, BTreeMap::new(), false, Some(trees_from), 4096, buildings_enabled);
    TileMvtParser::new(style, decisions, options).parse(tile, &encode_tile(layers)).expect("the writer writes a valid tile")
}

/// The tile's indices, widened.
fn indices(tile: &PreparedBuildingTile) -> Vec<u32> {
    let span = tile.meta.spans[1];
    let bytes = &tile.arena[span.byte_offset..span.byte_offset + span.byte_count];
    match span.index_width {
        Some(2) => bytes.as_chunks::<2>().0.iter().map(|b| u32::from(u16::from_le_bytes(*b))).collect(),
        _ => bytes.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect(),
    }
}

const VERTEX_STRIDE: usize = 12;
/// 14.2 fixed point, the extruded vertex's position (`ExtrudedVertexIn.positionScale`).
const POSITION_SCALE: f32 = 4.0;

fn vertices(tile: &PreparedBuildingTile) -> &[[u8; VERTEX_STRIDE]] {
    let span = tile.meta.spans[0];
    assert_eq!(span.byte_count, span.element_count * VERTEX_STRIDE, "every vertex keeps its twelve bytes");
    tile.arena[span.byte_offset..span.byte_offset + span.byte_count].as_chunks().0
}

/// A vertex's place in render space and its height over the ground.
fn position(vertex: &[u8; VERTEX_STRIDE]) -> [f32; 3] {
    [0, 2, 4].map(|at| f32::from(i16::from_le_bytes([vertex[at], vertex[at + 1]])) / POSITION_SCALE)
}

fn highest(tile: &PreparedBuildingTile) -> f32 {
    vertices(tile).iter().map(|vertex| position(vertex)[2]).fold(0.0, f32::max)
}

fn ordinal(vertex: &[u8; VERTEX_STRIDE]) -> usize {
    usize::from(u16::from_le_bytes([vertex[10], vertex[11]]))
}

// MARK: The building tile

#[test]
fn the_tags_of_a_building() {
    use mvt::Value;
    let (facts, model) = read_building(&[("kind", Value::String("building")), ("height", Value::Int(355)), ("min_height", Value::Double(3.5)), ("model", Value::String("jumeirah")), ("later", Value::String("unknown"))]);
    assert_eq!((facts.height_metres, facts.base_height_metres, facts.is_part), (Some(355.0), Some(3.5), false));
    assert_eq!(model, Some("jumeirah"));
    let (facts, model) = read_building(&[("kind", Value::String("building_part")), ("height", Value::Double(12.5))]);
    assert_eq!((facts.height_metres, facts.is_part, model), (Some(12.5), true, None));
    assert_eq!(read_building(&[]).0.height_metres, None);
    assert_eq!(read_building(&[("model", Value::String(""))]).1, None, "an empty name is no model");
    assert_eq!(read_building(&[("model", Value::UInt(7))]).1, None, "a model is named by a string alone");
    assert_eq!(read_building(&[("bridge", Value::String("pier"))]).1, Some("pier"), "an object of the road tiles");
    assert_eq!(read_building(&[("model", Value::String("")), ("bridge", Value::String("pier"))]).1, Some("pier"));
    assert_eq!(read_building(&[("bridge", Value::String("pier")), ("model", Value::String("tower"))]).1, Some("tower"));
}

#[test]
fn a_height_is_read_in_every_number_type() {
    for height in [Tag::Float(30.0), Tag::Double(30.0), Tag::Int(30), Tag::UInt(30), Tag::SInt(30), Tag::Text("30")] {
        let tile = parse(&[Spec::building(1, 1024, 1024, 512, 0).tag("height", height)], APART).unwrap();
        assert_eq!(highest(&tile), 120.0, "8 units a metre at zoom 16, half at 15");
    }
}

/// An outline and its parts name one model, and leave the tile together, at
/// every zoom of the building tiles. Their neighbour stays.
#[test]
fn a_model_takes_its_outline_and_its_parts_at_every_zoom() {
    let features = [
        Spec::building(1, 400, 400, 800, 20).tag("model", Tag::Text("tower")),
        Spec::building(2, 600, 600, 200, 300).tag("kind", Tag::Text("building_part")).tag("min_height", Tag::UInt(10)).tag("model", Tag::Text("tower")),
        Spec::building(3, 1400, 400, 200, 30),
    ];
    for tile in [COARSEST, LAYERED, BLOCK, MERGED, APART, NEAR] {
        let parsed = parse(&features, tile).unwrap();
        assert_eq!(parsed.meta.model_ranges.keys().collect::<Vec<_>>(), ["tower"], "zoom {}", tile.z);
        let hidden = &parsed.meta.model_ranges["tower"];
        // The outline, 400 to 1200 each way, has a piece in every cell it reaches, and the part lies in one.
        let depth = cells::depth(tile.z);
        let cells_across = 1200 * (1 << depth) / 4096 + 1;
        assert_eq!(hidden.len(), cells_across * cells_across + 1, "the outline's pieces and the part, zoom {}", tile.z);
        assert_eq!(parsed.meta.cell_index_starts.len(), if depth > 0 { cells::count(depth) + 1 } else { 0 });
        let (indices, vertices) = (indices(&parsed), vertices(&parsed));
        // The anchors of the triangles in and out of the model's runs, less
        // the degenerate one a cell may start behind.
        let (mut inside, mut outside) = (BTreeSet::new(), BTreeSet::new());
        for (at, triangle) in indices.as_chunks::<3>().0.iter().enumerate() {
            if triangle[0] == triangle[1] {
                continue;
            }
            let at = at as u32 * 3;
            let anchor = parsed.meta.building_anchors[ordinal(&vertices[triangle[0] as usize])][0].round() as i32;
            let is_hidden = hidden.iter().any(|&(start, end)| at >= start && at < end);
            if is_hidden { inside.insert(anchor) } else { outside.insert(anchor) };
        }
        assert!(!outside.is_empty() && outside.iter().all(|anchor| (1400..=1600).contains(anchor)), "the neighbour alone stays, zoom {}: {outside:?}", tile.z);
        assert!(!inside.is_empty() && inside.iter().all(|anchor| (400..=1200).contains(anchor)), "zoom {}: {inside:?}", tile.z);
    }
}

/// A volume that crosses a cell's edge has a piece in each cell, every piece
/// the model's, and every vertex of a cell's volumes lies in that cell.
#[test]
fn a_tile_cuts_its_volumes_at_the_cells_edges() {
    let across = [Spec { points: vec![(1536, 512), (2560, 512), (2560, 1000), (1536, 1000)], ..Spec::building(1, 0, 0, 1, 30) }.tag("model", Tag::Text("across"))];
    for (tile, pieces) in [(LAYERED, 2), (MERGED, 2), (APART, 2), (NEAR, 1)] {
        let parsed = parse(&across, tile).unwrap();
        let ranges = &parsed.meta.model_ranges["across"];
        assert_eq!((ranges.len(), parsed.meta.building_anchors.len()), (pieces, pieces), "zoom {}", tile.z);
        let (starts, depth) = (&parsed.meta.cell_index_starts, cells::depth(tile.z));
        if depth == 0 {
            assert!(starts.is_empty());
            continue;
        }
        let (indices, vertices) = (indices(&parsed), vertices(&parsed));
        assert_eq!(starts.len(), cells::count(depth) + 1);
        assert_eq!(starts[starts.len() - 1] as usize, indices.len());
        assert!(starts.iter().all(|start| start % 2 == 0), "each cell starts at an even index");
        for (cell, bounds) in starts.windows(2).enumerate() {
            let square = cells::square(cell, depth);
            for &index in &indices[bounds[0] as usize..bounds[1] as usize] {
                let [x, y, _] = position(&vertices[index as usize]);
                let point = render_point(V2::new(x, y));
                let is_inside = |at: f32, min: f32, max: f32| (min - 1.0..=max + 1.0).contains(&at);
                assert!(is_inside(point.x, square.minimum.x, square.maximum.x) && is_inside(point.y, square.minimum.y, square.maximum.y), "a vertex of cell {cell} at {point:?}");
            }
        }
        for &(start, end) in ranges {
            assert!(starts.windows(2).any(|bounds| start >= bounds[0] && end <= bounds[1]), "a piece in one cell");
        }
    }
}

#[test]
fn a_tile_with_nothing_to_draw_is_none() {
    assert!(parse(&[], APART).is_none());
    let parser = BuildingTileParser::new(runtime(day_theme()));
    let building = [Spec::building(1, 1024, 1024, 512, 30)];
    assert!(parser.parse(APART, &encode_tile(&[("roads", &building)])).unwrap().is_none(), "another layer is not read");
    let point = [Spec { id: 2, points: vec![(1200, 1200)], tags: vec![("kind", Tag::Text("building"))] }];
    assert!(parse(&point, APART).is_none(), "polygons alone");
    assert!(parser.parse(APART, &[0xFF; 5]).is_err());
}

#[test]
fn a_style_without_extrusion_lays_the_buildings_flat() {
    let mut theme = day_theme();
    theme.features.building_extrusion = false;
    let features = [Spec::building(1, 400, 400, 800, 20), Spec::building(2, 1400, 400, 200, 300)];
    let tile = BuildingTileParser::new(runtime(theme)).parse(APART, &encode_tile(&[("buildings", &features)])).unwrap().unwrap();
    assert!(tile.meta.is_flat);
    let tops: BTreeSet<i32> = vertices(&tile).iter().map(|vertex| position(vertex)[2] as i32).filter(|z| *z > 0).collect();
    assert_eq!(tops.len(), 1, "one height for all");
    assert!(!parse(&features, APART).unwrap().meta.is_flat);
}

#[test]
fn every_volume_has_an_ordinal_and_an_anchor_at_its_footprints_centre() {
    // Tile space (y down): the first at 512...1024 in x and 1024...1536 in y, the second lower right.
    let tile = parse(&[Spec::building(1, 512, 1024, 512, 30), Spec::building(2, 2048, 2560, 1024, 12)], APART).unwrap();
    assert_eq!(tile.meta.format_version, BUILDING_TILE_FORMAT_VERSION);
    // Render space is y up: the anchors' y is the extent less the tile y.
    let anchors: BTreeSet<(i32, i32)> = tile.meta.building_anchors.iter().map(|a| (a[0].round() as i32, a[1].round() as i32)).collect();
    assert_eq!(anchors, BTreeSet::from([(768, 4096 - 1280), (2560, 4096 - 3072)]));
    let mut ordinals = BTreeSet::new();
    for vertex in vertices(&tile) {
        let [x, y, _] = position(vertex);
        let ordinal = ordinal(vertex);
        ordinals.insert(ordinal);
        // The ordinal names the volume the vertex belongs to: its position lies within that anchor's footprint.
        let anchor = tile.meta.building_anchors[ordinal];
        assert!((x - anchor[0]).abs() <= 520.0 && (y - anchor[1]).abs() <= 520.0, "a vertex of volume {ordinal}");
    }
    assert_eq!(ordinals, BTreeSet::from([0, 1]), "every vertex names one of the two volumes");
}

// MARK: The map's own tiles

/// No building of the map's from the building tiles' coarsest zoom on,
/// raised or flat, and the house numbers of the same layer as before. Under
/// it the footprints stay a fill.
#[test]
fn the_maps_own_tiles_keep_the_numbers_and_drop_the_buildings() {
    let number = Spec { id: 2, points: vec![(1200, 1200)], tags: vec![("kind", Tag::Text("address")), ("addr_housenumber", Tag::Text("7/2"))] };
    let building = Spec::building(1, 1024, 1024, 512, 30);
    for tile in [COARSEST, LAYERED, BLOCK, MERGED, APART] {
        let with = parse_map(&[("buildings", &[building.clone(), number.clone()])], tile, 14);
        let without = parse_map(&[("buildings", std::slice::from_ref(&number))], tile, 14);
        assert_eq!(with.arena, without.arena, "no footprint at zoom {}", tile.z);
    }
    let labels = parse_map(&[("buildings", &[building.clone(), number])], APART, 14);
    assert_eq!(labels.result.text_labels.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["7/2"]);

    let coarse = Tile::new(COARSEST_ZOOM - 1, 619, 321);
    let triangles = |features: &[Spec]| parse_map(&[("buildings", features)], coarse, 14).result.polygon_by_style.values().flatten().map(|p| p.indices.len()).sum::<usize>();
    assert!(triangles(&[building]) > triangles(&[]), "a flat fill under zoom {COARSEST_ZOOM}");
}

/// A house number with a roof on it stands that high, and one without stands on the ground.
#[test]
fn a_house_number_takes_the_roof_its_source_wrote() {
    let number = |id: u64, text: &'static str| Spec { id, points: vec![(id as i32 * 800, 1200)], tags: vec![("kind", Tag::Text("address")), ("addr_housenumber", Tag::Text(text))] };
    let numbers = [number(1, "7/2").tag("roof_height", Tag::Text("24")), number(2, "9/1"), number(3, "11").tag("roof_height", Tag::Double(-3.0))];
    let parsed = parse_map(&[("buildings", &numbers)], APART, 14);
    let roofs: BTreeMap<&str, f32> = parsed.result.text_labels.iter().map(|label| (label.text.as_str(), label.roof_metres)).collect();
    assert_eq!(roofs, BTreeMap::from([("7/2", 24.0), ("9/1", 0.0), ("11", 0.0)]));
    let mut baked: Vec<f32> = parsed.meta.labels.text.placement_inputs.iter().map(|input| input.roof_metres).collect();
    baked.sort_by(f32::total_cmp);
    assert_eq!(baked, [0.0, 0.0, 24.0]);
}

/// The map's tile keeps its trees off its own buildings where the map draws them, and stands none under zoom 14.
#[test]
fn the_trees_stand_from_zoom_14_and_off_the_buildings() {
    let wood = [Spec { id: 1, points: square(0, 0, 4096), tags: vec![("kind", Tag::Text("forest"))] }];
    let building = [Spec::building(2, 1024, 1024, 2048, 30)];
    // Render space is y up, and the building lies about the tile's middle.
    let is_inside = |tree: &trees::TreeInstance| (1024.0..3072.0).contains(&tree.position.x) && (1024.0..3072.0).contains(&tree.position.y);
    for tile in [MERGED, APART] {
        let layers: [(&str, &[Spec]); 2] = [("landuse", &wood), ("buildings", &building)];
        let without = parse_map(&[("landuse", &wood)], tile, 13).result.trees;
        assert!(without.iter().any(is_inside), "trees at zoom {}", tile.z);
        let with = parse_map(&layers, tile, 13).result.trees;
        assert!(!with.is_empty() && !with.iter().any(is_inside), "none in the building at zoom {}", tile.z);
        assert_eq!(parse_map_with(&layers, tile, 13, false).result.trees, without, "a map without buildings");
    }
    assert!(parse_map(&[("landuse", &wood)], BLOCK, 13).result.trees.is_empty(), "asked for from zoom 13, none under {}", trees::COARSEST_ZOOM);
}

/// The theme of the day the engines ship, a style file (`map_style_file::presets`).
fn day_theme() -> map_style::style::default::ProtomapsBasemapTheme {
    let settings: serde_json::Value = serde_json::from_str(include_str!("../../map-style-file/presets/day.json")).expect("the day's settings");
    serde_json::from_value(settings["mapStyle"]["theme"].clone()).expect("the day's theme")
}
