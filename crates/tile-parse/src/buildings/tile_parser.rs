// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Turns the buildings of one tile into their arena and its metadata (the
//! Swift `BuildingTileParser`): a closer building tile's bytes, or the
//! building part of a map tile's.
//!
//! The format is the engine's own, so its tags are read here and by no
//! schema. How a building draws is the map style's, asked for each feature
//! as for any feature of the map's tiles (`FeatureStyle::Extrusion`). A
//! style that answers a fill has its buildings laid flat, every footprint at
//! one height, and any other answer leaves the building out.
//!
//! A tile coarser than the closer ones (`CLOSER_ZOOM`) keeps its buildings
//! cell by cell, each cut at the cells' edges as the finer tiles of those
//! squares cut theirs (`cells`).

use std::collections::BTreeMap;
use std::sync::Arc;

use map_style::schema::{BuildingExtrusion, Feature as SchemaFeature, FeatureFacts, FeatureProperties};
use map_style::style::{ExtrusionStyle, FeatureStyle, MapStyleRuntime, TilePolygonStyle};
use mvt::geometry::Polygon;
use mvt::{GeometryType, Value};

use super::candidate::BuildingExtrusionCandidate;
use super::packing::{BuildingTileMeta, pack, write_building_arena};
use super::reader::{self, PartInfo};
use super::{DEEPEST_LAYERED_ZOOM, DEEPEST_MERGED_ZOOM, LAYER_NAME, cells};
use crate::coordinate_space::TILE_EXTENT;
use crate::geom::V2;
use crate::layer_geometry::LayerGeometry;
use crate::parse_polygon::ParsePolygon;
use crate::reading::to_style_tile;
use crate::tile::Tile;

/// The height of the buildings a style lays flat, in tile units: one for
/// all, so a volume inside another is found hidden and left out.
const FLAT_HEIGHT: f32 = 64.0;

/// One tone per source identity, before the feature is clipped into
/// cells. The same high bits of the product for every copy and zoom.
/// The hosted tiles carry a feature id. A source that also names the
/// parent of a part shares its tone.
fn building_tone(id: u64, props: FeatureProperties<'_, '_>) -> u8 {
    if props.keys().any(|k| matches!(k, "color" | "colour" | "building:colour" | "building:color")) {
        return 0;
    }
    let identity = props
        .unsigned_integer("parent_id")
        .filter(|&n| n > 0)
        .or_else(|| props.unsigned_integer("building_id").filter(|&n| n > 0))
        .unwrap_or(id);
    if identity == 0 { 0 } else { 1 + (identity.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 61) as u8 }
}

/// The parsed buildings of a tile: the arena the GPU takes as it is and its
/// metadata.
#[derive(Debug)]
pub struct PreparedBuildingTile {
    pub arena: Vec<u8>,
    pub meta: BuildingTileMeta,
}

/// One parser serves every parse of a map, from any thread: it holds nothing
/// per tile.
#[derive(Clone)]
pub struct BuildingTileParser {
    style: MapStyleRuntime,
}

/// What a feature's tags say of it: the building's facts and the id of what
/// stands in for it, a model of the tile's own (`model`) or an object of the
/// road tiles (`bridge`). The building is left out while either is drawn. A
/// tag of another name is passed over, and so is one of these that is no
/// string or an empty one.
pub fn read_building<'t>(attributes: &[(&'t str, Value<'t>)]) -> (BuildingExtrusion, Option<&'t str>) {
    let properties = FeatureProperties::new(attributes);
    let facts = BuildingExtrusion {
        height_metres: properties.metres("height"),
        base_height_metres: properties.metres("min_height"),
        is_part: properties.str("kind") == Some("building_part"),
        ..BuildingExtrusion::default()
    };
    let named = |key| properties.str(key).filter(|id| !id.is_empty());
    (facts, named("model").or_else(|| named("bridge")))
}

/// The cells of `depth` the polygon may have a piece in.
fn cells_of(polygon: &Polygon, depth: i32) -> Vec<usize> {
    let mut points = polygon.exterior.iter().map(|p| V2::new(p.x as f32, p.y as f32));
    let Some(first) = points.next() else { return Vec::new() };
    let (minimum, maximum) = points.fold((first, first), |(min, max), p| (V2::new(min.x.min(p.x), min.y.min(p.y)), V2::new(max.x.max(p.x), max.y.max(p.y))));
    cells::reached(depth, minimum, maximum)
}

impl BuildingTileParser {
    pub fn new(style: MapStyleRuntime) -> BuildingTileParser {
        BuildingTileParser { style }
    }

    /// The tile's buildings, `None` for a tile with none to draw. Bytes the
    /// decoder cannot read are an error.
    pub fn parse(&self, tile: Tile, mvt_bytes: &[u8]) -> Result<Option<PreparedBuildingTile>, mvt::DecodeError> {
        let decoded = mvt::Tile::decode(mvt_bytes)?;
        let mut parse_polygon = ParsePolygon::new();
        let cell_depth = cells::depth(tile.z);
        let mut candidates: Vec<BuildingExtrusionCandidate> = Vec::new();
        let mut styles: BTreeMap<u8, TilePolygonStyle> = BTreeMap::new();
        let mut is_flat = false;

        for layer in decoded.layers.iter().filter(|layer| layer.name == LAYER_NAME) {
            let geometry = LayerGeometry::new(layer.extent);
            let features: Vec<_> = layer
                .features()
                .flatten()
                .filter(|feature| feature.geometry_type == GeometryType::Polygon)
                .map(|feature| {
                    let attributes = layer.attributes(&feature);
                    let (facts, model_id) = read_building(&attributes);
                    (feature, attributes, facts, model_id)
                })
                .collect();
            // Part identities are ignored on merged tiles.
            let no_parts = PartInfo::default();
            let part_info = if tile.z <= DEEPEST_MERGED_ZOOM {
                PartInfo::default()
            } else {
                PartInfo::new(geometry, features.iter().map(|(feature, _, facts, _)| (feature, facts)))
            };
            for (feature, attributes, facts, model_id) in &features {
                let schema = SchemaFeature::new(layer.name, to_style_tile(tile), feature.geometry_type, attributes);
                let (extrusion, facts, parts) = match self.style.make_style(&schema, &FeatureFacts::Building(*facts)) {
                    FeatureStyle::Extrusion(extrusion) => (extrusion, *facts, &part_info),
                    // Flat, an outline and its parts are so many footprints of one height.
                    FeatureStyle::Fill(fill) => {
                        is_flat = true;
                        let flat = ExtrusionStyle { anchor_zoom: tile.z, fallback_height: FLAT_HEIGHT, ..ExtrusionStyle::new(fill.key, fill.color) };
                        (flat, BuildingExtrusion::default(), &no_parts)
                    }
                    _ => continue,
                };
                let id = feature.id.unwrap_or(0);
                let polygons = geometry.polygons(feature);
                let Some(mut volume) = reader::extrusion(id, &facts, model_id.map(Arc::from), &extrusion, &polygons, parts, tile) else { continue };
                // One table and one batched draw. The choice precedes
                // every cut of this feature, including its cells.
                if extrusion.varies_by_building && model_id.is_none() {
                    volume.tone = building_tone(volume.building_id, schema.properties);
                }
                let key = extrusion.key;
                styles.entry(key).or_insert_with(|| TilePolygonStyle::new(extrusion.color, &self.style.palette));
                for polygon in &polygons {
                    if cell_depth == 0 {
                        if let Some(geometry) = parse_polygon.parse_geometry(polygon, TILE_EXTENT) {
                            candidates.extend(reader::candidate(polygon, &geometry, key, &volume, None));
                        }
                        continue;
                    }
                    for cell in cells_of(polygon, cell_depth) {
                        if let Some(piece) = parse_polygon.parse_geometry_within(polygon, cells::square(cell, cell_depth)) {
                            candidates.extend(reader::candidate(polygon, &piece, key, &volume, Some(cell)));
                        }
                    }
                }
            }
        }

        // Only once every feature is read: an outline can come after its parts.
        let meshes_by_style = reader::extruded_meshes(candidates, cell_depth, tile.z <= DEEPEST_LAYERED_ZOOM && !is_flat);
        let mesh = pack(&meshes_by_style, &styles, cell_depth);
        if mesh.indices.is_empty() {
            return Ok(None);
        }
        let (arena, meta) = write_building_arena(mesh, is_flat);
        Ok(Some(PreparedBuildingTile { arena, meta }))
    }
}
