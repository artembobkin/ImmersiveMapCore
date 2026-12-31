// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Which of the closer tiles (`tile_parse::buildings::CLOSER_ZOOM`) a frame
//! takes, a port of the Swift `CloserBuildingTiles`: the ones the view falls
//! on, each by itself, and the ones just outside it, loaded ahead so that they
//! are in before the view reaches them. A tile then changes for its closer one
//! off the screen, not under the point the camera looks at.
//!
//! A tilted view reaches far, where the closer buildings look as the map
//! tile's own, so it takes the nearest to the eye (`LIMIT_IN_VIEW`). What the
//! frame before took is favoured, so a camera that rests on an edge does not
//! swap a tile back and forth.
//!
//! All distances are in tiles of that zoom.

use map_geo::FlatRenderState;
use map_visibility::polygon;
use tile_parse::buildings::CLOSER_ZOOM;

use crate::planner::T;

/// The most tiles a view takes.
pub const LIMIT_IN_VIEW: usize = 8;
/// The most tiles outside it loaded ahead, the nearest to it.
pub const LIMIT_AHEAD: usize = 6;
/// How far outside the view a tile is asked for, and how far one that is taken
/// already stays.
const REACH: f64 = 0.5;
const KEPT_REACH: f64 = 1.0;
/// How much nearer to the eye a tile not taken yet has to be to take the place
/// of one that is.
const FAVOUR: f64 = 0.5;
/// How far below their zoom the camera already has them loaded, and keeps them
/// drawn once they are.
const ZOOM_AHEAD: f64 = 0.25;
/// The tiles looked at to each side of the view's point nearest to the eye.
const SPAN: i32 = 4;

type Point = [f64; 2];

/// The choice, kept from frame to frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CloserBuildingTiles {
    taken: Vec<T>,
    are_shown: bool,
}

struct Candidate {
    tile: T,
    rank: f64,
}

impl CloserBuildingTiles {
    pub fn new() -> CloserBuildingTiles {
        CloserBuildingTiles::default()
    }

    /// The tiles taken, the ones in view first, nearest first: what the host
    /// asks its store for, every frame.
    pub fn taken(&self) -> &[T] {
        &self.taken
    }

    /// Whether the camera is close enough for them to be drawn: the ones on
    /// the GPU then go to `super::coverage::with_closer`.
    pub fn are_shown(&self) -> bool {
        self.are_shown
    }

    /// The camera's next frame on the flat map. `camera_matrix` is the frame's
    /// projection-view matrix, column-major, and `eye` the camera's place over
    /// the ground, in render world units. `camera_zoom` is the planning zoom
    /// and `base_zoom` the zoom of the map's finest tiles in the frame. For a
    /// frame that has no use for them, off the flat map or without a source,
    /// the host starts anew (`CloserBuildingTiles::new`).
    pub fn update(&mut self, camera_matrix: &[f64; 16], flat: &FlatRenderState, eye: Point, camera_zoom: f64, base_zoom: i32) {
        let footprint: Vec<Point> = polygon::footprint(camera_matrix, None).map_or_else(Vec::new, |view| view.vertices().iter().map(|&point| flat.normalized_mercator(point)).collect());
        self.update_over(&footprint, flat.normalized_mercator(eye), camera_zoom, base_zoom);
    }

    /// `update` over the ground in view, a convex polygon in normalized
    /// Mercator (x east and y south, the world 0 to 1), and the ground under
    /// the camera. Over tiles coarser than the last before theirs nothing is
    /// taken.
    pub fn update_over(&mut self, footprint: &[Point], eye: Point, camera_zoom: f64, base_zoom: i32) {
        let zoom = f64::from(CLOSER_ZOOM);
        if footprint.len() < 3 || base_zoom != CLOSER_ZOOM - 1 || camera_zoom.is_nan() || camera_zoom < zoom - ZOOM_AHEAD {
            *self = CloserBuildingTiles::default();
            return;
        }
        self.are_shown = self.are_shown || camera_zoom >= zoom;

        let side = 1i32 << CLOSER_ZOOM;
        let in_tiles = |point: Point| point.map(|v| v * f64::from(side));
        let view: Vec<Point> = footprint.iter().copied().map(in_tiles).collect();
        let eye = in_tiles(eye);
        let nearest = nearest_point(&view, eye);
        let (column, row) = (nearest[0].floor() as i32, nearest[1].floor() as i32);
        let (mut in_view, mut ahead) = (Vec::new(), Vec::new());
        for y in (row - SPAN).max(0)..=(row + SPAN).min(side - 1) {
            for x in column - SPAN..=column + SPAN {
                let corner = [f64::from(x), f64::from(y)];
                // The world wraps in x: a square past its edge is the tile of the next copy.
                let tile = T { z: CLOSER_ZOOM, x: x.rem_euclid(side), y };
                let is_kept = self.taken.contains(&tile);
                let gap = gap(corner, &view);
                if gap <= 0.0 {
                    let to_square = [0, 1].map(|axis| eye[axis] - eye[axis].max(corner[axis]).min(corner[axis] + 1.0));
                    in_view.push(Candidate { tile, rank: dot(to_square, to_square).sqrt() - if is_kept { FAVOUR } else { 0.0 } });
                } else if gap <= if is_kept { KEPT_REACH } else { REACH } {
                    ahead.push(Candidate { tile, rank: gap });
                }
            }
        }
        self.taken = first(LIMIT_IN_VIEW, in_view).chain(first(LIMIT_AHEAD, ahead)).collect();
    }
}

/// The candidates of the lowest rank, ties by address, so equal ones come in
/// one order in every frame.
fn first(count: usize, mut candidates: Vec<Candidate>) -> impl Iterator<Item = T> {
    candidates.sort_by(|a, b| a.rank.total_cmp(&b.rank).then((a.tile.y, a.tile.x).cmp(&(b.tile.y, b.tile.x))));
    candidates.into_iter().take(count).map(|candidate| candidate.tile)
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn edges(polygon: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    polygon.iter().enumerate().map(|(index, &start)| {
        let end = polygon[(index + 1) % polygon.len()];
        (start, [end[0] - start[0], end[1] - start[1]])
    })
}

/// How far a unit square is from a convex polygon, 0 or less where they meet:
/// the widest gap along the square's axes and the normals of the polygon's
/// edges.
fn gap(corner: Point, polygon: &[Point]) -> f64 {
    let normals = edges(polygon).filter_map(|(_, edge)| {
        let length = dot(edge, edge).sqrt();
        (length > 1e-9).then(|| [edge[1] / length, -edge[0] / length])
    });
    [[1.0, 0.0], [0.0, 1.0]]
        .into_iter()
        .chain(normals)
        .map(|axis: Point| {
            let (low, high) = polygon.iter().map(|&vertex| dot(vertex, axis)).fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), place| (low.min(place), high.max(place)));
            let start = dot(corner, axis) + axis[0].min(0.0) + axis[1].min(0.0);
            let end = dot(corner, axis) + axis[0].max(0.0) + axis[1].max(0.0);
            (low - end).max(start - high)
        })
        .fold(f64::NEG_INFINITY, f64::max)
}

/// The point of a convex polygon nearest to `point`: itself inside it.
fn nearest_point(polygon: &[Point], point: Point) -> Point {
    let (mut nearest, mut distance) = (point, f64::INFINITY);
    let (mut is_left, mut is_right) = (false, false);
    for (start, edge) in edges(polygon) {
        let offset = [point[0] - start[0], point[1] - start[1]];
        let turn = edge[0] * offset[1] - edge[1] * offset[0];
        is_left |= turn > 0.0;
        is_right |= turn < 0.0;
        let length = dot(edge, edge);
        let along = if length > 0.0 { (dot(offset, edge) / length).clamp(0.0, 1.0) } else { 0.0 };
        let on_edge = [start[0] + edge[0] * along, start[1] + edge[1] * along];
        let away = [on_edge[0] - point[0], on_edge[1] - point[1]];
        if dot(away, away) < distance {
            (nearest, distance) = (on_edge, dot(away, away));
        }
    }
    if is_left && is_right { nearest } else { point }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const SIDE: f64 = (1 << CLOSER_ZOOM) as f64;
    const PLACE: Point = [19300.5, 24630.5];

    /// A square view of `size` tiles round a place in tiles, seen from over its middle.
    fn look(tiles: &mut CloserBuildingTiles, at: Point, size: f64, zoom: f64, base_zoom: i32) {
        let half = size / 2.0;
        let view = [[-half, -half], [half, -half], [half, half], [-half, half]].map(|corner| [(at[0] + corner[0]) / SIDE, (at[1] + corner[1]) / SIDE]);
        tiles.update_over(&view, at.map(|v| v / SIDE), zoom, base_zoom);
    }

    fn near(tiles: &mut CloserBuildingTiles, at: Point) {
        look(tiles, at, 0.4, 16.5, 15);
    }

    fn tile(x: i32, y: i32) -> T {
        T { z: CLOSER_ZOOM, x, y }
    }

    fn set(tiles: &[T]) -> BTreeSet<T> {
        tiles.iter().copied().collect()
    }

    #[test]
    fn the_tile_under_the_view_comes_first_and_the_next_one_ahead_of_it() {
        let mut tiles = CloserBuildingTiles::new();
        near(&mut tiles, PLACE);
        assert_eq!(tiles.taken()[0], tile(19300, 24630));
        assert_eq!(tiles.taken().len(), 1 + LIMIT_AHEAD);

        // Near the east edge and not over it: the next tile is asked for.
        let mut tiles = CloserBuildingTiles::new();
        near(&mut tiles, [19300.75, 24630.5]);
        assert_eq!(tiles.taken()[..2], [tile(19300, 24630), tile(19301, 24630)]);
        near(&mut tiles, [19300.95, 24630.5]);
        assert_eq!(set(&tiles.taken()[..2]), set(&[tile(19300, 24630), tile(19301, 24630)]));
    }

    /// Crossing the edge of a map tile, 19300 being even, drops nothing of what is in view.
    #[test]
    fn what_is_in_view_stays_across_the_edge_of_a_map_tile() {
        let mut tiles = CloserBuildingTiles::new();
        for step in 0..=20 {
            let x = 19299.5 + f64::from(step) * 0.05;
            look(&mut tiles, [x, 24630.5], 1.2, 16.5, 15);
            assert!(set(tiles.taken()).is_superset(&set(&[tile(19299, 24630), tile(19300, 24630)])), "at {x}");
        }
    }

    #[test]
    fn a_wide_view_takes_the_nearest_to_the_eye() {
        let mut tiles = CloserBuildingTiles::new();
        look(&mut tiles, PLACE, 20.0, 16.5, 15);
        assert_eq!(tiles.taken().len(), LIMIT_IN_VIEW);
        let taken = set(tiles.taken());
        look(&mut tiles, [19300.55, 24630.45], 20.0, 16.5, 15);
        assert_eq!(set(tiles.taken()), taken, "a camera that trembles changes nothing");
    }

    /// Loaded a little before their zoom, drawn from it on, and kept drawn as far back out.
    #[test]
    fn they_are_loaded_before_they_are_shown() {
        let mut tiles = CloserBuildingTiles::new();
        let mut at_zoom = |zoom: f64, base_zoom: i32| {
            look(&mut tiles, PLACE, 0.4, zoom, base_zoom);
            (!tiles.taken().is_empty(), tiles.are_shown())
        };
        assert_eq!(at_zoom(15.7, 15), (false, false));
        assert_eq!(at_zoom(15.8, 15), (true, false));
        assert_eq!(at_zoom(16.0, 15), (true, true));
        assert_eq!(at_zoom(15.8, 15), (true, true));
        assert_eq!(at_zoom(15.7, 15), (false, false));
        assert_eq!(at_zoom(16.5, 14), (false, false), "the ground there is not in yet");
    }

    /// Past the world's edge the tiles are the next copy's.
    #[test]
    fn a_view_over_the_edge_of_the_world_takes_the_tiles_of_both_copies() {
        let mut tiles = CloserBuildingTiles::new();
        look(&mut tiles, [0.0, 24630.5], 0.4, 16.5, 15);
        assert_eq!(set(&tiles.taken()[..2]), set(&[tile(0, 24630), tile((1 << CLOSER_ZOOM) - 1, 24630)]));
    }

    #[test]
    fn the_gap_to_the_view() {
        let view = [[0.0, 0.0], [2.0, 0.0], [0.0, 2.0]];
        assert!(gap([0.5, 0.5], &view) <= 0.0);
        assert!((gap([3.0, 0.0], &view) - 1.0).abs() < 1e-9);
        assert!((gap([2.0, 2.0], &view) - 2f64.sqrt()).abs() < 1e-9);
        assert_eq!(nearest_point(&view, [0.5, 0.5]), [0.5, 0.5]);
        assert_eq!(nearest_point(&view, [1.0, -3.0]), [1.0, 0.0]);
    }
}
