// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! What is done to a prepared tile each time it loads, once its buildings and
//! models are read: its trees are taken off what stands there
//! (`trees::beside_solids`) and its water is sunk where a zone says
//! (`sunken_water`). A cache keeps the tile as it was parsed, since the
//! buildings and the models beside it may be others the next time.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::buildings::packing::{BuildingTileMeta, EXTRUDED_POSITION_SCALE, EXTRUDED_VERTEX_STRIDE};
use crate::sunken_water::{self, SunkenWaterMesh};
use crate::tile::{Tile, units_per_metre};
use crate::trees::beside_solids::{SolidGrid, has_trees, keep_trees_off};
use crate::unification::{ArenaSpan, GroundStyleRun, TileArenaMeta, read_indices};

/// The part of a tile's metadata (`TileArenaMeta`) that placing it changes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TilePlaces {
    pub spans: Vec<ArenaSpan>,
    pub ground_style_runs: Vec<GroundStyleRun>,
    pub tree_quarter_starts: Vec<u32>,
}

/// A tile's prepared buildings: their arena and its metadata.
pub type Buildings<'a> = (&'a [u8], &'a BuildingTileMeta);

/// A model of a tile by its runs of the tile's indices.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SolidModel {
    pub id: String,
    pub first_index: u32,
    pub index_count: u32,
    #[serde(default)]
    pub first_shadow_index: u32,
    /// 0 for a model with no shadow mesh of its own.
    #[serde(default)]
    pub shadow_index_count: u32,
}

/// The models of a tile as the GPU takes them (`model_tile::CompactTile`).
pub struct SolidModels<'a> {
    /// The position of a vertex in render space, of shares of the tile's box: column-major.
    pub position_matrix: [f32; 16],
    /// Each vertex begins with its position, u16 x 3.
    pub vertices: &'a [u8],
    pub vertex_stride: usize,
    pub indices: &'a [u32],
    pub shadow_vertices: &'a [u8],
    pub shadow_vertex_stride: usize,
    pub shadow_indices: &'a [u32],
    pub models: &'a [SolidModel],
}

/// Places a tile just loaded: its arena and its metadata are changed in
/// place, and the water that was sunk comes back. `sinks_water` is false for a
/// ground that rises by a relief.
pub fn place(tile: Tile, sinks_water: bool, arena: &mut [u8], places: &mut TilePlaces, buildings: Option<Buildings<'_>>, models: Option<&SolidModels<'_>>) -> Option<SunkenWaterMesh> {
    let units = units_per_metre(tile);
    if has_trees(&places.spans) && (buildings.is_some() || models.is_some()) {
        let grid = solids(tile, units as f32, buildings, models);
        keep_trees_off(&grid, units as f32, arena, &mut places.spans, &mut places.tree_quarter_starts);
    }
    if sinks_water { sunken_water::sink(tile, units, arena, &places.spans, &mut places.ground_style_runs, buildings) } else { None }
}

/// `place` of a tile whose metadata is at hand.
pub fn place_meta(tile: Tile, sinks_water: bool, arena: &mut [u8], meta: &mut TileArenaMeta, buildings: Option<Buildings<'_>>, models: Option<&SolidModels<'_>>) -> Option<SunkenWaterMesh> {
    let mut places = TilePlaces {
        spans: std::mem::take(&mut meta.spans),
        ground_style_runs: std::mem::take(&mut meta.ground_style_runs),
        tree_quarter_starts: std::mem::take(&mut meta.tree_quarter_starts),
    };
    let sunken = place(tile, sinks_water, arena, &mut places, buildings, models);
    (meta.spans, meta.ground_style_runs, meta.tree_quarter_starts) = (places.spans, places.ground_style_runs, places.tree_quarter_starts);
    sunken
}

/// The buildings and the models of a tile on a grid. A building whose model is in the tile is that model.
fn solids(tile: Tile, units_per_metre: f32, buildings: Option<Buildings<'_>>, models: Option<&SolidModels<'_>>) -> SolidGrid {
    let mut grid = SolidGrid::new(units_per_metre);
    let mut drawn: HashSet<&str> = HashSet::new();
    if let Some(tile) = models {
        let positions = |bytes: &[u8], stride: usize| -> Vec<[f32; 3]> {
            let m = &tile.position_matrix;
            let axis = |vertex: &[u8], axis: usize| u16::from_le_bytes([vertex[axis * 2], vertex[axis * 2 + 1]]) as f32 / 65535.0 * m[axis * 5] + m[12 + axis];
            bytes.chunks_exact(stride.max(6)).map(|vertex| [axis(vertex, 0), axis(vertex, 1), axis(vertex, 2)]).collect()
        };
        // The shadow's mesh is the same form with fewer triangles.
        let (by_shadow, whole): (Vec<&SolidModel>, Vec<&SolidModel>) = tile.models.iter().partition(|model| model.shadow_index_count > 0);
        let mut add = |models: &[&SolidModel], vertices: &[u8], stride: usize, indices: &[u32], run: fn(&SolidModel) -> (u32, u32)| {
            if models.is_empty() {
                return;
            }
            let positions = positions(vertices, stride);
            for model in models {
                let (first, count) = run(model);
                grid.add(&positions, indices.iter().copied().skip(first as usize).take(count as usize));
            }
        };
        add(&by_shadow, tile.shadow_vertices, tile.shadow_vertex_stride, tile.shadow_indices, |model| (model.first_shadow_index, model.shadow_index_count));
        add(&whole, tile.vertices, tile.vertex_stride, tile.indices, |model| (model.first_index, model.index_count));
        drawn.extend(tile.models.iter().map(|model| model.id.as_str()));
    }
    if let Some((arena, meta)) = buildings.filter(|(_, meta)| !meta.is_flat) {
        let [vertices, indices, _] = meta.spans;
        // The heights are packed at 8 units a metre of a tile of zoom 16.
        let height = units_per_metre / (8.0 * 2f32.powi(tile.z - 16));
        let bytes = arena.get(vertices.byte_offset..vertices.byte_offset + vertices.byte_count).unwrap_or_default();
        let positions: Vec<[f32; 3]> = bytes
            .as_chunks::<EXTRUDED_VERTEX_STRIDE>()
            .0
            .iter()
            .map(|v| {
                let axis = |at: usize| i16::from_le_bytes([v[at], v[at + 1]]) as f32 / EXTRUDED_POSITION_SCALE;
                [axis(0), axis(2), axis(4) * height]
            })
            .collect();
        let corners = read_indices(arena, &indices);
        let mut replaced: Vec<(u32, u32)> = meta.model_ranges.iter().filter(|(id, _)| drawn.contains(id.as_str())).flat_map(|(_, runs)| runs.iter().copied()).collect();
        replaced.sort_unstable();
        replaced.push((corners.len() as u32, corners.len() as u32));
        let mut from = 0;
        for (start, end) in replaced {
            if let Some(standing) = corners.get(from as usize..start as usize).filter(|standing| !standing.is_empty()) {
                grid.add(&positions, standing.iter().copied());
            }
            from = from.max(end);
        }
    }
    grid.close();
    grid
}
