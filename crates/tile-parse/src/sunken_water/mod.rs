// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Sinks the water of a prepared tile below the streets, in the zones of a
//! list kept by hand (`zones`). Runs on the parser's arena each time a tile
//! loads, after a cache took its copy. The water's triangles inside a zone
//! stay in the arena, moved into runs of their own (`RUN_SUNKEN`) that the
//! flat ground leaves out. In their place come the water at its depth, the
//! walls of its banks, the bridges' arches over it (`decks`), and the sides of
//! what floats on it, drawn down to it (`decks`, `hulls`): one mesh beside the
//! arena, drawn by sunken-water.wgsl.

mod decks;
mod hulls;
mod mesh;
pub mod zones;

pub use mesh::{SunkenWaterMesh, surface};
pub use zones::{COARSEST_ZOOM, SunkenWaterZone, ZONES};

use std::collections::HashMap;

use map_style::style::{Palette, TilePolygonStyle};

use crate::buildings::packing::BuildingTileMeta;
use crate::tile::Tile;
use crate::unification::{ArenaSpan, GEOMETRY_LAYERS, GROUND_VERTEX_STRIDE, GroundStyleRun, RUN_FLATTENED, RUN_LINES_CLASS, RUN_SUNKEN, SPANS_PER_LAYER, read_indices, write_indices};
use mesh::{BoundaryEdges, EXTENT, Face, Lookup, MeshWriter, Triangle, place_key};

/// The flattening grid of the tiles in a zone that the map's settings leave
/// layered: fine enough for the water's rise at a zone's end.
pub const FLATTENING_GRID: i32 = 32;

/// The places of the land and the water in the built-in style's palette (`BasemapColor`).
const LAND: u32 = Palette::ENGINE_COLOR_COUNT as u32;
const WATER: u32 = LAND + 1;

/// A water smaller than this that ends inside its tile is a pool on the streets, not the river, in square metres.
const POOL_AREA: f64 = 5000.0;
/// A water shallower than this is left on the plane, in metres.
const MINIMUM_DEPTH: f64 = 0.01;

/// A zone in a tile's units.
struct TileZone {
    points: Vec<[f64; 2]>,
    ends: &'static [usize],
    depth: f64,
    fade: f64,
}

impl TileZone {
    fn of(tile: Tile, units_per_metre: f64, zone: &SunkenWaterZone) -> Option<TileZone> {
        let count = 2f64.powi(tile.z);
        let points: Vec<[f64; 2]> = zone
            .area
            .iter()
            .map(|&[longitude, latitude]| {
                let y = 0.5 - latitude.to_radians().tan().asinh() / (2.0 * std::f64::consts::PI);
                // Render space: y runs up, the world's down.
                [((longitude / 360.0 + 0.5) * count - tile.x as f64) * EXTENT, (tile.y as f64 + 1.0 - y * count) * EXTENT]
            })
            .collect();
        let reaches = |axis: usize| points.iter().any(|p| p[axis] >= 0.0) && points.iter().any(|p| p[axis] <= EXTENT);
        (reaches(0) && reaches(1)).then(|| TileZone { points, ends: zone.ends, depth: zone.depth, fade: (zone.fade * units_per_metre).max(1e-6) })
    }

    /// How deep the water lies at a point, in metres, 0 outside the zone.
    fn depth_at(&self, x: f64, y: f64) -> f64 {
        let count = self.points.len();
        let mut inside = false;
        for i in 0..count {
            let (a, b) = (self.points[i], self.points[(i + count - 1) % count]);
            if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                inside = !inside;
            }
        }
        if !inside {
            return 0.0;
        }
        let rise = self.ends.iter().fold(1.0f64, |rise, &end| rise.min(segment_distance([x, y], self.points[end], self.points[(end + 1) % count]) / self.fade));
        self.depth * rise * rise * (3.0 - 2.0 * rise)
    }
}

fn segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
    (p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dy * t)
}

fn zones_of(tile: Tile, units_per_metre: f64) -> Vec<TileZone> {
    if tile.z < COARSEST_ZOOM {
        return Vec::new();
    }
    ZONES.iter().filter_map(|zone| TileZone::of(tile, units_per_metre, zone)).collect()
}

/// Whether a zone reaches the tile, so that its ground has to come flattened.
pub fn reaches(tile: Tile) -> bool {
    !zones_of(tile, 1.0).is_empty()
}

/// Which triangles of a run are of the waters smaller than an area in tile units that do not go on in the next tile.
fn pools(triangles: &[u32], places: &[[f64; 2]], maximum_area: f64) -> Vec<bool> {
    // The corners joined by their places.
    let mut by_place: HashMap<(i64, i64), usize> = HashMap::new();
    let mut parent: Vec<usize> = Vec::new();
    fn root(parent: &mut [usize], mut at: usize) -> usize {
        while parent[at] != at {
            parent[at] = parent[parent[at]];
            at = parent[at];
        }
        at
    }
    let first: Vec<usize> = triangles
        .as_chunks::<3>()
        .0
        .iter()
        .map(|triangle| {
            let [a, b, c] = [0, 1, 2].map(|k| {
                let next = parent.len();
                let place = *by_place.entry(place_key(places[triangle[k] as usize])).or_insert(next);
                if place == next {
                    parent.push(next);
                }
                place
            });
            for other in [b, c] {
                let (from, to) = (root(&mut parent, other), root(&mut parent, a));
                parent[from] = to;
            }
            a
        })
        .collect();
    let mut areas = vec![0.0; parent.len()];
    for (triangle, &place) in triangles.as_chunks::<3>().0.iter().zip(&first) {
        let [a, b, c] = [0, 1, 2].map(|k| places[triangle[k] as usize]);
        let goes_on = [a, b, c].iter().flatten().any(|v| *v <= 0.01 || *v >= EXTENT - 0.01);
        let area = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0;
        areas[root(&mut parent, place)] += if goes_on { f64::INFINITY } else { area };
    }
    first.iter().map(|&place| areas[root(&mut parent, place)] < maximum_area).collect()
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..at + 4).map_or(u32::MAX, |bytes| u32::from_le_bytes(bytes.try_into().expect("4 bytes")))
}

fn f32_at(bytes: &[u8], at: usize) -> f64 {
    bytes.get(at..at + 4).map_or(0.0, |bytes| f32::from_le_bytes(bytes.try_into().expect("4 bytes")) as f64)
}

/// The place in the palette of the colour a vertex is drawn in.
fn color_of(arena: &[u8], vertices: &ArenaSpan, styles: &ArenaSpan, vertex: u32) -> u32 {
    let style = arena.get(vertices.byte_offset + vertex as usize * GROUND_VERTEX_STRIDE + 8).copied().unwrap_or(0);
    u32_at(arena, styles.byte_offset + style as usize * TilePolygonStyle::BYTES)
}

/// Sinks the water of a tile, `None` for one no zone reaches: the ground's
/// indices are ordered anew in the arena and its runs in `runs`. `buildings`
/// is the tile's own (`buildings::tile_parser`). A tile whose ground is not
/// flattened has land under its water and is left alone. Not for a ground
/// that rises by a relief, which the water stays on.
pub fn sink(tile: Tile, units_per_metre: f64, arena: &mut [u8], spans: &[ArenaSpan], runs: &mut Vec<GroundStyleRun>, buildings: Option<(&[u8], &BuildingTileMeta)>) -> Option<SunkenWaterMesh> {
    if spans.len() < GEOMETRY_LAYERS * SPANS_PER_LAYER || !runs.iter().any(|run| run.flags & RUN_FLATTENED != 0) {
        return None;
    }
    let zones = zones_of(tile, units_per_metre);
    if zones.is_empty() {
        return None;
    }
    // The ground is the arena's first layer.
    let [vertex_span, index_span, style_span] = [spans[0], spans[1], spans[2]];
    let places: Vec<[f64; 2]> = (0..vertex_span.element_count).map(|v| [0, 4].map(|at| f32_at(arena, vertex_span.byte_offset + v * GROUND_VERTEX_STRIDE + at))).collect();
    let mut indices = read_indices(arena, &index_span);
    if indices.iter().any(|&i| i as usize >= places.len()) {
        return None;
    }
    let depth_at = |x: f64, y: f64| zones.iter().fold(0.0f64, |depth, zone| depth.max(zone.depth_at(x, y)));
    // Asked of the water's vertices alone, and of each several times.
    let mut depths: Vec<Option<f64>> = vec![None; places.len()];
    let mut depth = |v: u32| *depths[v as usize].get_or_insert_with(|| depth_at(places[v as usize][0], places[v as usize][1]));

    let mut water: Vec<Triangle> = Vec::new();
    let mut decks: Vec<Triangle> = Vec::new();
    let mut ordered = Vec::with_capacity(runs.len() + 2);
    for run in runs.iter() {
        let range = run.index_start as usize..(run.index_start + run.index_count) as usize;
        let own = indices.get(range.clone()).unwrap_or_default().to_vec();
        let is_line = run.flags & RUN_LINES_CLASS != 0;
        let color = own.first().map(|&v| color_of(arena, &vertex_span, &style_span, v));
        let triangles = own.as_chunks::<3>().0.iter().copied();
        if is_line && color == Some(LAND) {
            decks.extend(triangles.clone());
        }
        if color != Some(WATER) {
            ordered.push(*run);
            continue;
        }
        // The river's own line, which the water's polygon already shows, leaves the plane with it.
        let pools = if is_line { Vec::new() } else { pools(&own, &places, POOL_AREA * units_per_metre * units_per_metre) };
        let (mut level, mut sunken): (Vec<u32>, Vec<u32>) = (Vec::with_capacity(own.len()), Vec::new());
        for (i, triangle) in triangles.enumerate() {
            let sinks = triangle.iter().any(|&v| depth(v) > MINIMUM_DEPTH) && (is_line || !pools[i]);
            (if sinks { &mut sunken } else { &mut level }).extend(triangle);
            if sinks && !is_line {
                water.push(triangle);
            }
        }
        let boundary = run.index_start + level.len() as u32;
        let of = |index_start: u32, count: usize, flags: u32| GroundStyleRun { index_start, index_count: count as u32, flags, ..*run };
        ordered.extend([of(run.index_start, level.len(), run.flags), of(boundary, sunken.len(), run.flags | RUN_SUNKEN)].into_iter().filter(|run| run.index_count > 0));
        level.append(&mut sunken);
        indices[range.start..range.start + level.len()].copy_from_slice(&level);
    }
    *runs = ordered;
    write_indices(arena, &index_span, &indices);
    if water.is_empty() {
        return None;
    }
    drop_ferry_lines(arena, spans, &depth_at);

    let mut writer = MeshWriter::default();
    let mut placed: HashMap<u32, u32> = HashMap::new();
    let mut banks = BoundaryEdges::new(&places);
    for &triangle in &water {
        let corners = triangle.map(|v| {
            let [x, y] = places[v as usize];
            *placed.entry(v).or_insert_with(|| writer.vertex([x, y, -depth(v)], surface::WATER, [0.0, 0.0]))
        });
        writer.triangle(corners);
        banks.add(triangle);
    }
    // The tile's own border bounds nothing: the next tile goes on there.
    for edge in banks.bounding().into_iter().filter(|edge| !edge.is_border) {
        let depths = [depth(edge.a), depth(edge.b)];
        if depths.iter().any(|depth| *depth > MINIMUM_DEPTH) {
            // A wall faces the water, against the water's own outward normal.
            let normal = edge.normal.map(|n| -n);
            writer.face(&Face { ends: [edge.a, edge.b].map(|v| places[v as usize]), bottoms: depths.map(|depth| -depth), depths, normal }, surface::WALL);
        }
    }
    let lookup = Lookup::new(&places, &water);
    decks::add(&mut writer, &decks::Ground { places: &places, decks: &decks, water: &lookup, depth_at: &depth_at, units_per_metre });
    if let Some((arena, meta)) = buildings {
        hulls::add(&mut writer, arena, meta, &depth_at, &lookup, units_per_metre);
    }
    Some(writer.finish())
}

/// Takes the ferry routes over the sunken water out of the road layers, in
/// place. They are drawn in the water's colour on the streets' plane, so they
/// would hang over the water and show against a bridge's shadow.
fn drop_ferry_lines(arena: &mut [u8], spans: &[ArenaSpan], depth_at: &dyn Fn(f64, f64) -> f64) {
    // Between the ground and the bridge overlay.
    for layer in 1..GEOMETRY_LAYERS - 1 {
        let at = layer * SPANS_PER_LAYER;
        let [vertices, indices, styles] = [spans[at], spans[at + 1], spans[at + 2]];
        if !(0..styles.element_count).any(|style| u32_at(arena, styles.byte_offset + style * TilePolygonStyle::BYTES) == WATER) {
            continue;
        }
        let mut own = read_indices(arena, &indices);
        for triangle in own.as_chunks_mut::<3>().0 {
            let vertex = vertices.byte_offset + triangle[0] as usize * GROUND_VERTEX_STRIDE;
            if color_of(arena, &vertices, &styles, triangle[0]) == WATER && depth_at(f32_at(arena, vertex), f32_at(arena, vertex + 4)) > MINIMUM_DEPTH {
                // A triangle of one corner draws nothing.
                *triangle = [triangle[0]; 3];
            }
        }
        write_indices(arena, &indices, &own);
    }
}
