// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Decides which of a tile's building candidates are extruded, once every
//! footprint is known: duplicates go, a part nested inside a taller part of
//! the same building goes, an outline that ground-standing parts already
//! cover goes, a ground outline that engulfs the articulated parts of other
//! buildings is clamped to a pedestal, and a volume hidden inside the volumes
//! kept around it goes. Last, a wall that stands in the place of another
//! volume's wall over its whole height is left out (`mark_covered_walls`):
//! two walls in one plane flicker. A port of the Swift
//! `BuildingExtrusionResolver`.
//!
//! The passes name the candidates by their place in the list: a candidate
//! holds a dozen vectors, and a copy of each neighbour for every volume costs
//! more than the geometry does.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use super::candidate::BuildingExtrusionCandidate;
use crate::geom::V2;

#[derive(Debug, Clone, Copy)]
struct Bounds {
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

impl Bounds {
    fn of(ring: &[V2]) -> Bounds {
        let Some(first) = ring.first() else { return Bounds { min_x: 0.0, min_y: 0.0, max_x: 0.0, max_y: 0.0 } };
        let mut b = Bounds { min_x: first.x, min_y: first.y, max_x: first.x, max_y: first.y };
        for p in &ring[1..] {
            b.min_x = b.min_x.min(p.x);
            b.min_y = b.min_y.min(p.y);
            b.max_x = b.max_x.max(p.x);
            b.max_y = b.max_y.max(p.y);
        }
        b
    }

    fn union(self, o: Bounds) -> Bounds {
        Bounds { min_x: self.min_x.min(o.min_x), min_y: self.min_y.min(o.min_y), max_x: self.max_x.max(o.max_x), max_y: self.max_y.max(o.max_y) }
    }

    fn intersects(self, o: Bounds) -> bool {
        self.min_x <= o.max_x && self.max_x >= o.min_x && self.min_y <= o.max_y && self.max_y >= o.min_y
    }

    fn contains(self, p: V2, margin: f32) -> bool {
        p.x >= self.min_x - margin && p.x <= self.max_x + margin && p.y >= self.min_y - margin && p.y <= self.max_y + margin
    }

    fn is_inside_or_equal(self, o: Bounds) -> bool {
        let e = 0.001;
        self.min_x >= o.min_x - e && self.min_y >= o.min_y - e && self.max_x <= o.max_x + e && self.max_y <= o.max_y + e
    }
}

#[derive(Debug, Clone)]
struct Measured {
    candidate: BuildingExtrusionCandidate,
    bounds: Bounds,
    area: f32,
}

/// A uniform grid over tile space that finds the candidates whose boxes meet
/// a given box, so a footprint is compared with its neighbourhood and not
/// with every building of the tile.
#[derive(Default)]
struct BoundsGrid {
    cells: HashMap<i64, Vec<(usize, Bounds)>>,
}

impl BoundsGrid {
    const CELL: f32 = 256.0;

    fn cells_of(b: Bounds) -> impl Iterator<Item = i64> {
        let (c0, c1) = ((b.min_x / Self::CELL).floor() as i64, (b.max_x / Self::CELL).floor() as i64);
        let (r0, r1) = ((b.min_y / Self::CELL).floor() as i64, (b.max_y / Self::CELL).floor() as i64);
        (r0..=r1).flat_map(move |r| (c0..=c1).map(move |c| r.wrapping_mul(1_000_003).wrapping_add(c)))
    }

    fn insert(&mut self, index: usize, b: Bounds) {
        for key in Self::cells_of(b) {
            self.cells.entry(key).or_default().push((index, b));
        }
    }

    /// Every index whose box meets `b`, each once, ascending. A cell of a
    /// city holds dozens of buildings and a box meets a few of them, so the
    /// boxes are compared here, before anything is sorted.
    fn near(&self, b: Bounds) -> Vec<usize> {
        let mut found: Vec<usize> = Vec::new();
        for key in Self::cells_of(b) {
            if let Some(stored) = self.cells.get(&key) {
                found.extend(stored.iter().filter(|(_, bounds)| bounds.intersects(b)).map(|&(index, _)| index));
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
}

const HIDDEN_VOLUME_COVERAGE: f32 = 0.95;
const PART_COVERAGE_TO_DROP_OUTLINE: f32 = 0.9;
const COVERAGE_SAMPLES: usize = 256;
const DENSE_COVERAGE_SAMPLES: usize = 1024;
const MINIMUM_COVERAGE_SAMPLES: usize = 64;
// The R2 sequence steps (the plastic number), kept as the Swift source states them.
#[allow(clippy::excessive_precision)]
const R2_STEP_X: f32 = 0.754_877_67;
#[allow(clippy::excessive_precision)]
const R2_STEP_Y: f32 = 0.569_840_29;
const COVERAGE_BOUNDS_MARGIN: f32 = 0.03;
/// How far outside a cover's box a sample is still tested against its ring:
/// `point_in_ring` takes a point on an edge as inside, within a tolerance
/// that grows as the edge gets shorter.
const COVER_BOX_MARGIN: f32 = 1.0;
const ENVELOPE_CLAMP_SIGNIFICANCE_RATIO: f32 = 0.02;
const ENVELOPE_CLAMP_CHAIN_GAP_RATIO: f32 = 0.05;

fn area_magnitude(ring: &[V2]) -> f32 {
    if ring.len() < 3 {
        return 0.0;
    }
    let mut sum = 0f32;
    for i in 0..ring.len() {
        let n = (i + 1) % ring.len();
        sum += ring[i].x * ring[n].y - ring[n].x * ring[i].y;
    }
    sum.abs() * 0.5
}

pub fn resolve_exterior(candidates: Vec<BuildingExtrusionCandidate>) -> Vec<BuildingExtrusionCandidate> {
    if candidates.len() <= 1 {
        return candidates;
    }
    let measured: Vec<Measured> = candidates
        .into_iter()
        .map(|c| {
            let bounds = Bounds::of(&c.clipped_exterior);
            let area = area_magnitude(&c.clipped_exterior);
            Measured { candidate: c, bounds, area }
        })
        .collect();
    let mut order: Vec<u64> = Vec::new();
    let mut groups: HashMap<u64, Vec<Measured>> = HashMap::new();
    for m in measured {
        let id = m.candidate.building_id;
        groups
            .entry(id)
            .or_insert_with(|| {
                order.push(id);
                Vec::new()
            })
            .push(m);
    }
    let mut filtered: Vec<Measured> = Vec::new();
    for id in order {
        let group = groups.remove(&id).unwrap_or_default();
        filtered.extend(suppress_nested(deduplicate(group)));
    }
    let clamped = clamp_envelopes(drop_outlines_covered_by_parts(filtered));
    mark_covered_walls(drop_volumes_hidden_inside_others(clamped)).into_iter().map(|m| m.candidate).collect()
}

fn drop_volumes_hidden_inside_others(candidates: Vec<Measured>) -> Vec<Measured> {
    if candidates.len() <= 1 {
        return candidates;
    }
    let e = 0.01f32;
    let mut ordered: Vec<usize> = (0..candidates.len()).collect();
    ordered.sort_by(|&ia, &ib| {
        let (a, b) = (&candidates[ia], &candidates[ib]);
        b.area
            .total_cmp(&a.area)
            .then(b.candidate.top_height.total_cmp(&a.candidate.top_height))
            .then(a.candidate.base_height.total_cmp(&b.candidate.base_height))
            .then(a.candidate.building_id.cmp(&b.candidate.building_id))
            .then(ia.cmp(&ib))
    });
    let mut is_kept = vec![false; candidates.len()];
    let mut grid = BoundsGrid::default();
    for i in ordered {
        let m = &candidates[i];
        let mut enclosing = grid.near(m.bounds);
        enclosing.retain(|&o| {
            let other = &candidates[o].candidate;
            other.base_height <= m.candidate.base_height + e && other.top_height >= m.candidate.top_height - e
        });
        // Only a lid in the plane of another lid flickers.
        let shares_lid = enclosing.iter().any(|&o| (candidates[o].candidate.top_height - m.candidate.top_height).abs() <= e);
        if !shares_lid || !is_covered(m, &enclosing, &candidates, HIDDEN_VOLUME_COVERAGE) {
            grid.insert(i, m.bounds);
            is_kept[i] = true;
        }
    }
    // The tile's order stays, so the mesh's does not depend on which volumes went.
    candidates.into_iter().zip(is_kept).filter(|(_, kept)| *kept).map(|(m, _)| m).collect()
}

/// How far a point may lie off a wall's line and still stand in it, in tile
/// units: a few centimetres of the ground at the zooms the buildings have.
const SHARED_WALL_DISTANCE: f32 = 0.05;

/// Where `point` stands along the edge from `a` to `b`, 0 to 1, `None` for a
/// point off the edge's line or past its ends.
fn along_edge(point: V2, a: V2, b: V2) -> Option<f32> {
    let ab = b - a;
    let length_squared = ab.dot(ab);
    if length_squared <= 0.0 {
        return None;
    }
    let ap = point - a;
    let length = length_squared.sqrt();
    if (ab.x * ap.y - ab.y * ap.x).abs() > SHARED_WALL_DISTANCE * length {
        return None;
    }
    let t = ap.dot(ab) / length_squared;
    let slack = SHARED_WALL_DISTANCE / length;
    (t >= -slack && t <= 1.0 + slack).then_some(t)
}

/// The box a point on the edge from `a` to `b` lies in (`along_edge`): one
/// outside is told so without the line test.
fn edge_box(a: V2, b: V2) -> Bounds {
    const REACH: f32 = 4.0 * SHARED_WALL_DISTANCE;
    Bounds { min_x: a.x.min(b.x) - REACH, min_y: a.y.min(b.y) - REACH, max_x: a.x.max(b.x) + REACH, max_y: a.y.max(b.y) + REACH }
}

/// A ring of a footprint with the side its building's material lies on.
struct WallRing<'a> {
    points: &'a [V2],
    /// Whether the material is to the left of an edge walked in the ring's order.
    material_on_left: bool,
}

fn wall_ring(points: &[V2], is_hole: bool) -> WallRing<'_> {
    let mut signed = 0f32;
    for i in 0..points.len() {
        let n = (i + 1) % points.len();
        signed += points[i].x * points[n].y - points[n].x * points[i].y;
    }
    WallRing { points, material_on_left: (signed > 0.0) != is_hole }
}

fn wall_rings(c: &BuildingExtrusionCandidate) -> Vec<WallRing<'_>> {
    let mut rings = vec![wall_ring(&c.clipped_exterior, false)];
    rings.extend(c.clipped_interiors.iter().map(|interior| wall_ring(interior, true)));
    rings
}

/// A volume with walls left out: its rings, the exterior first, with the
/// corners that cut their edges, and the edges with no wall.
struct MarkedWalls {
    volume: usize,
    split_rings: Vec<Vec<V2>>,
    covered_edges: Vec<[V2; 2]>,
}

/// Leaves out the walls that stand in the place of another volume's wall.
/// A building that comes as an outline and its parts keeps the outline where
/// the parts do not cover enough of it (`PART_COVERAGE_TO_DROP_OUTLINE`), and
/// a wall of the outline then lies in the plane of a part's wall: two faces
/// of one depth and two colours, which flicker as the camera moves.
///
/// A wall goes where a volume that starts no higher and ends no lower has an
/// edge along it. Facing the same way, the other volume's wall is drawn there
/// (of two volumes of one height the earlier keeps its wall). Facing the
/// other way, the wall looks into the other volume. A ring takes the other
/// volume's corners that stand on its edges as points of its own, so an edge
/// is covered whole or not at all, and the covered ones are named in
/// `covered_edges` for the mesh builder.
fn mark_covered_walls(mut candidates: Vec<Measured>) -> Vec<Measured> {
    if candidates.len() <= 1 {
        return candidates;
    }
    let e = 0.01f32;
    let mut grid = BoundsGrid::default();
    for (i, m) in candidates.iter().enumerate() {
        grid.insert(i, m.bounds);
    }
    // A volume's rings are made once, for itself and for every neighbour that
    // asks for them, all of them of the rings as they came.
    let rings: Vec<OnceCell<Vec<WallRing<'_>>>> = candidates.iter().map(|_| OnceCell::new()).collect();
    let rings_of = |i: usize| rings[i].get_or_init(|| wall_rings(&candidates[i].candidate)).as_slice();
    let mut marked: Vec<MarkedWalls> = Vec::new();
    for (i, m) in candidates.iter().enumerate() {
        let (base, top) = (m.candidate.base_height, m.candidate.top_height);
        // The volumes whose walls span this one's, their boxes, and whether each is the one to keep a wall both have.
        let covers: Vec<(&[WallRing<'_>], bool, Bounds)> = grid
            .near(m.bounds)
            .into_iter()
            .filter(|&j| j != i)
            .map(|j| (j, &candidates[j]))
            .filter(|(_, o)| o.candidate.base_height <= base + e && o.candidate.top_height >= top - e)
            .map(|(j, o)| {
                let is_same_span = o.candidate.base_height >= base - e && o.candidate.top_height <= top + e;
                (rings_of(j), !is_same_span || j < i, o.bounds)
            })
            .collect();
        if covers.is_empty() {
            continue;
        }
        let mut covered_edges: Vec<[V2; 2]> = Vec::new();
        let mut split_rings: Vec<Vec<V2>> = Vec::new();
        for ring in rings_of(i) {
            let points = ring.points;
            let mut split: Vec<V2> = Vec::with_capacity(points.len());
            for k in 0..points.len() {
                let (a, b) = (points[k], points[(k + 1) % points.len()]);
                split.push(a);
                // The other volumes' corners inside the edge, in its order.
                let mut inside: Vec<(f32, V2)> = Vec::new();
                let near = edge_box(a, b);
                for (cover, _, _) in covers.iter().filter(|(_, _, bounds)| bounds.intersects(near)) {
                    for other in *cover {
                        for &corner in other.points {
                            if near.contains(corner, 0.0) && corner != a && corner != b && let Some(t) = along_edge(corner, a, b).filter(|t| *t > 0.0 && *t < 1.0) {
                                inside.push((t, corner));
                            }
                        }
                    }
                }
                inside.sort_by(|x, y| x.0.total_cmp(&y.0));
                inside.dedup_by(|x, y| x.1 == y.1);
                split.extend(inside.into_iter().map(|(_, corner)| corner));
            }
            for k in 0..split.len() {
                let (a, b) = (split[k], split[(k + 1) % split.len()]);
                if a == b {
                    continue;
                }
                let near = edge_box(a, b);
                let is_covered = covers.iter().filter(|(_, _, bounds)| bounds.intersects(near)).any(|(cover, keeps_shared, _)| {
                    cover.iter().any(|other| {
                        (0..other.points.len()).any(|n| {
                            let (p, q) = (other.points[n], other.points[(n + 1) % other.points.len()]);
                            if !edge_box(p, q).contains(a, 0.0) || along_edge(a, p, q).is_none() || along_edge(b, p, q).is_none() {
                                return false;
                            }
                            let runs_along = (b - a).dot(q - p) > 0.0;
                            let faces_the_same_way = runs_along == (ring.material_on_left == other.material_on_left);
                            !faces_the_same_way || *keeps_shared
                        })
                    })
                });
                if is_covered {
                    covered_edges.push([a, b]);
                }
            }
            split_rings.push(split);
        }
        if !covered_edges.is_empty() {
            marked.push(MarkedWalls { volume: i, split_rings, covered_edges });
        }
    }
    drop(rings);
    for MarkedWalls { volume, split_rings, covered_edges } in marked {
        let mut split_rings = split_rings.into_iter();
        let candidate = &mut candidates[volume].candidate;
        candidate.clipped_exterior = split_rings.next().unwrap_or_default();
        candidate.clipped_interiors = split_rings.collect();
        candidate.covered_edges = covered_edges;
    }
    candidates
}

fn drop_outlines_covered_by_parts(candidates: Vec<Measured>) -> Vec<Measured> {
    let base_epsilon = 0.5f32;
    let mut parts = BoundsGrid::default();
    for (i, m) in candidates.iter().enumerate() {
        if m.candidate.is_part && m.candidate.base_height <= base_epsilon {
            parts.insert(i, m.bounds);
        }
    }
    if parts.is_empty() {
        return candidates;
    }
    let keep: Vec<bool> = candidates
        .iter()
        .map(|m| {
            if m.candidate.is_part {
                return true;
            }
            let overlapping = parts.near(m.bounds);
            overlapping.is_empty() || !is_covered(m, &overlapping, &candidates, PART_COVERAGE_TO_DROP_OUTLINE)
        })
        .collect();
    candidates.into_iter().zip(keep).filter(|(_, k)| *k).map(|(m, _)| m).collect()
}

fn in_footprint(point: V2, c: &BuildingExtrusionCandidate) -> bool {
    point_in_ring(point, &c.clipped_exterior) && !c.clipped_interiors.iter().any(|r| point_in_ring(point, r))
}

fn is_wholly_inside(m: &Measured, cover: &Measured) -> bool {
    if !m.bounds.is_inside_or_equal(cover.bounds) {
        return false;
    }
    let exterior = &m.candidate.clipped_exterior;
    if !exterior.iter().all(|&p| in_footprint(p, &cover.candidate)) {
        return false;
    }
    cover.candidate.clipped_interiors.iter().all(|courtyard| !courtyard.iter().any(|&p| point_in_ring(p, exterior)))
}

/// Whether at least `share` of the footprint lies inside the covers, measured
/// on R2 low-discrepancy samples over its bounds. The covers are named by
/// their places in `pool`.
fn is_covered(m: &Measured, covers: &[usize], pool: &[Measured], share: f32) -> bool {
    let b = m.bounds;
    let width = b.max_x - b.min_x;
    let height = b.max_y - b.min_y;
    if width <= 0.0 || height <= 0.0 || m.area <= 0.0 || covers.is_empty() {
        return false;
    }
    if covers.iter().any(|&c| is_wholly_inside(m, &pool[c])) {
        return true;
    }
    let margin = COVERAGE_BOUNDS_MARGIN * width.max(height);
    let cover_bounds = covers[1..].iter().fold(pool[covers[0]].bounds, |acc, &c| acc.union(pool[c].bounds));
    if b.min_x < cover_bounds.min_x - margin || b.max_x > cover_bounds.max_x + margin || b.min_y < cover_bounds.min_y - margin || b.max_y > cover_bounds.max_y + margin {
        return false;
    }
    let fill = (m.area / (width * height)).min(1.0);
    let mut total = COVERAGE_SAMPLES;
    if fill * (total as f32) < MINIMUM_COVERAGE_SAMPLES as f32 {
        total = DENSE_COVERAGE_SAMPLES;
    }
    let allowed_misses = ((1.0 - share) * fill * total as f32).ceil() as usize;
    let (mut ux, mut uy) = (0.5f32, 0.5f32);
    let (mut inside, mut misses) = (0usize, 0usize);
    for _ in 0..total {
        ux += R2_STEP_X;
        uy += R2_STEP_Y;
        ux -= ux.floor();
        uy -= uy.floor();
        let point = V2::new(b.min_x + ux * width, b.min_y + uy * height);
        if !in_footprint(point, &m.candidate) {
            continue;
        }
        inside += 1;
        // A cover's box first: most samples lie outside most covers.
        if !covers.iter().any(|&c| pool[c].bounds.contains(point, COVER_BOX_MARGIN) && in_footprint(point, &pool[c].candidate)) {
            misses += 1;
            if misses > allowed_misses {
                return false;
            }
        }
    }
    inside > 0 && (inside - misses) as f32 >= share * inside as f32
}

fn clamp_envelopes(candidates: Vec<Measured>) -> Vec<Measured> {
    let min_enclosed = 4usize;
    if candidates.len() <= min_enclosed {
        return candidates;
    }
    let base_epsilon = 0.5f32;
    let stacked: Vec<usize> = (0..candidates.len()).filter(|&i| candidates[i].candidate.base_height > base_epsilon).collect();
    if stacked.len() < min_enclosed {
        return candidates;
    }
    candidates
        .iter()
        .map(|m| {
            let c = &m.candidate;
            if c.base_height > base_epsilon {
                return m.clone();
            }
            let tolerance = (ENVELOPE_CLAMP_CHAIN_GAP_RATIO * c.top_height).max(1.0);
            let mut spans: Vec<(f32, f32)> = Vec::new();
            let mut above_top = false;
            for &other in &stacked {
                let part = &candidates[other];
                if part.candidate.building_id == c.building_id
                    || part.area < ENVELOPE_CLAMP_SIGNIFICANCE_RATIO * m.area
                    || !part.bounds.is_inside_or_equal(m.bounds)
                    || !is_ring_contained(&part.candidate.clipped_exterior, &c.clipped_exterior)
                {
                    continue;
                }
                if part.candidate.base_height >= c.top_height - tolerance {
                    above_top = true;
                    break;
                }
                spans.push((part.candidate.base_height, part.candidate.top_height));
            }
            if above_top || spans.len() < min_enclosed {
                return m.clone();
            }
            let Some(mut level) = spans.iter().map(|s| s.1).reduce(f32::max) else { return m.clone() };
            let mut descended = true;
            while descended {
                descended = false;
                for &(base, top) in &spans {
                    if base < level && top + tolerance >= level {
                        level = base;
                        descended = true;
                    }
                }
            }
            let clamped_top = c.base_height.max(level);
            if clamped_top >= c.top_height {
                return m.clone();
            }
            let mut clamped = m.clone();
            clamped.candidate.top_height = clamped_top;
            clamped
        })
        .collect()
}

fn deduplicate(candidates: Vec<Measured>) -> Vec<Measured> {
    let mut seen: HashSet<(u64, Option<super::candidate::FootprintSignature>, u32, u32)> = HashSet::new();
    candidates
        .into_iter()
        .filter(|m| seen.insert((m.candidate.building_id, m.candidate.footprint_signature.clone(), m.candidate.base_height.to_bits(), m.candidate.top_height.to_bits())))
        .collect()
}

fn suppress_nested(candidates: Vec<Measured>) -> Vec<Measured> {
    if candidates.len() <= 1 {
        return candidates;
    }
    let mut sorted = candidates;
    sorted.sort_by(|a, b| {
        b.area
            .total_cmp(&a.area)
            .then(a.candidate.base_height.total_cmp(&b.candidate.base_height))
            .then(b.candidate.top_height.total_cmp(&a.candidate.top_height))
    });
    let mut kept: Vec<Measured> = Vec::with_capacity(sorted.len());
    for m in sorted {
        let nested = kept.iter().any(|container| {
            m.candidate.base_height >= container.candidate.base_height
                && m.candidate.top_height <= container.candidate.top_height
                && m.bounds.is_inside_or_equal(container.bounds)
                && is_ring_contained(&m.candidate.clipped_exterior, &container.candidate.clipped_exterior)
        });
        if !nested {
            kept.push(m);
        }
    }
    kept
}

fn is_ring_contained(ring: &[V2], container: &[V2]) -> bool {
    !ring.is_empty() && container.len() >= 3 && ring.iter().all(|&p| point_in_ring(p, container))
}

/// Even-odd point in ring, with points on an edge counted inside.
pub fn point_in_ring(point: V2, ring: &[V2]) -> bool {
    if ring.len() < 3 {
        return false;
    }
    let e = 0.001;
    let mut inside = false;
    let mut previous = ring[ring.len() - 1];
    for &current in ring {
        if point_on_segment(point, previous, current, e) {
            return true;
        }
        let intersects = ((current.y > point.y) != (previous.y > point.y))
            && (point.x < (previous.x - current.x) * (point.y - current.y) / (previous.y - current.y) + current.x);
        if intersects {
            inside = !inside;
        }
        previous = current;
    }
    inside
}

fn point_on_segment(p: V2, a: V2, b: V2, e: f32) -> bool {
    let ab = b - a;
    let ap = p - a;
    if (ab.x * ap.y - ab.y * ap.x).abs() > e {
        return false;
    }
    let dot = ap.dot(ab);
    dot >= -e && dot - ab.dot(ab) <= e
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsed_polygon::ParsedPolygon;

    fn volume(building_id: u64, is_part: bool, exterior: Vec<V2>, top_height: f32) -> BuildingExtrusionCandidate {
        BuildingExtrusionCandidate {
            style_key: 1,
            tone: 0,
            building_id,
            is_part,
            footprint_signature: None,
            roof: ParsedPolygon::counter_clockwise_convex_fan(exterior.clone()),
            clipped_exterior: exterior,
            clipped_interiors: Vec::new(),
            base_height: 0.0,
            top_height,
            edge_radius: 0.0,
            edge_detail: Default::default(),
            quarter: None,
            model_id: None,
            covered_edges: Vec::new(),
        }
    }

    fn rectangle(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<V2> {
        vec![V2::new(x0, y0), V2::new(x1, y0), V2::new(x1, y1), V2::new(x0, y1)]
    }

    /// A low outline whose tall part covers three quarters of it: the outline
    /// stays, without the walls the part's walls stand over, and its long
    /// walls are cut where the part ends.
    #[test]
    fn an_outlines_walls_under_a_taller_parts_walls_are_left_out() {
        let outline = volume(1, false, rectangle(100.0, 100.0, 500.0, 200.0), 8.0);
        let part = volume(1, true, rectangle(100.0, 100.0, 400.0, 200.0), 60.0);
        let resolved = resolve_exterior(vec![outline, part]);
        assert_eq!(resolved.len(), 2);
        let (outline, part) = (&resolved[0], &resolved[1]);
        assert!(part.covered_edges.is_empty(), "the taller wall stands");
        assert_eq!(outline.clipped_exterior.len(), 6, "the part's two corners on the long walls");
        let covered = |a: (f32, f32), b: (f32, f32)| crate::buildings::mesh_builder::is_covered_edge(V2::new(a.0, a.1), V2::new(b.0, b.1), &outline.covered_edges);
        assert!(covered((100.0, 100.0), (400.0, 100.0)) && covered((100.0, 200.0), (400.0, 200.0)) && covered((100.0, 100.0), (100.0, 200.0)));
        assert_eq!(outline.covered_edges.len(), 3, "the walls past the part stand");
    }

    /// Two houses wall to wall: the lower one's wall looks into the taller
    /// one, whose own wall stands. Of two of one height neither is seen.
    #[test]
    fn a_wall_that_looks_into_a_neighbour_no_lower_is_left_out() {
        let resolve = |left: f32, right: f32| resolve_exterior(vec![volume(1, false, rectangle(100.0, 100.0, 200.0, 200.0), left), volume(2, false, rectangle(200.0, 100.0, 300.0, 200.0), right)]);
        let stepped = resolve(10.0, 30.0);
        assert_eq!((stepped[0].covered_edges.len(), stepped[1].covered_edges.len()), (1, 0));
        let level = resolve(20.0, 20.0);
        assert_eq!((level[0].covered_edges.len(), level[1].covered_edges.len()), (1, 1));
    }

    /// Two volumes of one height with a wall in one place, facing one way: one of the two walls stands.
    #[test]
    fn of_two_walls_of_one_height_in_one_place_one_stands() {
        let resolved = resolve_exterior(vec![volume(1, false, rectangle(100.0, 100.0, 300.0, 200.0), 20.0), volume(2, false, rectangle(100.0, 100.0, 200.0, 300.0), 20.0)]);
        let corner = |c: &BuildingExtrusionCandidate| c.covered_edges.iter().filter(|edge| edge.contains(&V2::new(100.0, 100.0))).count();
        assert_eq!((corner(&resolved[0]), corner(&resolved[1])), (0, 2));
    }

    /// Volumes that share no wall are left as they came.
    #[test]
    fn volumes_apart_keep_every_wall() {
        let resolved = resolve_exterior(vec![volume(1, false, rectangle(100.0, 100.0, 200.0, 200.0), 10.0), volume(2, false, rectangle(250.0, 100.0, 300.0, 200.0), 30.0)]);
        assert!(resolved.iter().all(|c| c.covered_edges.is_empty() && c.clipped_exterior.len() == 4));
    }
}
