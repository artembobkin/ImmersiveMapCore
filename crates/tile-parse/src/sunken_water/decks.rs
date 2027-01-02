// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! What stands under the decks over the sunken water. The data names a
//! bridge's deck, a square, a pier and a barge alike, so a deck is told by its
//! outline: a bridge's leaves the water on both banks, and its two sides face
//! each other. It stands on arches, as many as its length takes. A deck that
//! floats or juts out of a bank is solid down to the water.

use std::collections::HashMap;
use std::f64::consts::PI;

use super::mesh::{BoundaryEdges, BoundingEdge, EXTENT, Face, Lookup, MeshWriter, Places, Triangle, surface};

/// In metres: how far to each side of an edge the water is looked for, and how often along it.
const PROBE: f64 = 1.0;
const PROBE_STEP: f64 = 1.5;
/// Land no longer than this under a deck's edge is a pier's foot, not a bank, in metres.
const PIER_FOOT: f64 = 8.0;
/// The height of a deck too short over the water to stand on an arch, in metres, and the length it is too short at.
const SLAB: f64 = 2.0;
const MINIMUM_ARCHED: f64 = 6.0;
/// The length of an arch with its pier, which a bridge's own rounds to, and the pier's, in metres.
const ARCH: f64 = 32.0;
const PIER: f64 = 3.5;
/// Where an arch starts and where it is the highest, in shares of the water's depth under the deck.
const SPRING: f64 = 0.8;
const CROWN: f64 = 0.22;
const ARCH_STEPS: usize = 14;
/// A side whose ends are nearer than this share of its length turns back: a jetty's or a barge's. The round bastions of an old bridge take a third of it.
const MINIMUM_STRAIGHTNESS: f64 = 0.55;
/// Below this straightness a side is looked at for bastions, which stand out of its line by at least so many metres.
const BASTIONED: f64 = 0.95;
const BASTION: f64 = 0.7;
/// The widest bridge, in metres.
const WIDEST: f64 = 70.0;
/// How far in a vault goes when the bridge's other side is in another tile, in metres.
const LONE_VAULT: f64 = 6.0;

/// What the decks are laid over.
pub(super) struct Ground<'a> {
    pub places: Places<'a>,
    pub decks: &'a [Triangle],
    pub water: &'a Lookup<'a>,
    /// How deep the water lies at a place, in metres.
    pub depth_at: &'a dyn Fn(f64, f64) -> f64,
    pub units_per_metre: f64,
}

/// A stretch of an outline over the water.
#[derive(Clone, Copy)]
struct Side<'a> {
    outline: &'a Outline<'a>,
    /// Along the outline, in tile units. The end may lie past the outline's length: it is closed.
    start: f64,
    length: f64,
    /// The share of its length its ends are apart.
    straightness: f64,
    /// Cut by the tile's border at an end.
    is_cut: bool,
}

/// An outline walked by its length.
struct Outline<'a> {
    edges: Vec<BoundingEdge>,
    starts: Vec<f64>,
    length: f64,
    places: Places<'a>,
}

/// A place on an outline with the normal of its edge.
#[derive(Clone, Copy)]
struct Spot {
    at: [f64; 2],
    normal: [f64; 2],
}

#[derive(Clone, Copy)]
struct Run {
    is_over: bool,
    is_border: bool,
    start: f64,
    length: f64,
}

impl<'a> Outline<'a> {
    fn new(edges: Vec<BoundingEdge>, places: Places<'a>) -> Self {
        let mut length = 0.0;
        let starts = edges
            .iter()
            .map(|edge| {
                let start = length;
                length += edge.length;
                start
            })
            .collect();
        Outline { edges, starts, length, places }
    }

    fn at(&self, distance: f64) -> Spot {
        let s = distance.rem_euclid(self.length);
        let i = self.starts.partition_point(|start| *start <= s).saturating_sub(1);
        let edge = &self.edges[i];
        let t = ((s - self.starts[i]) / edge.length).min(1.0);
        let (a, b) = (self.places[edge.a as usize], self.places[edge.b as usize]);
        Spot { at: [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], normal: edge.normal }
    }

    /// The corners strictly inside a stretch, by their distance from its start.
    fn corners_in(&self, start: f64, length: f64) -> impl Iterator<Item = f64> + '_ {
        self.starts.iter().flat_map(move |corner| [corner - start, corner - start + self.length]).filter(move |s| *s > 1e-3 && *s < length - 1e-3)
    }

    /// The stretches over the water: under the deck and beside it.
    fn sides(&'a self, water: &Lookup<'_>, units_per_metre: f64) -> Vec<Side<'a>> {
        let probe = PROBE * units_per_metre;
        let has = |x: f64, y: f64| water.has(x.clamp(0.5, EXTENT - 0.5), y.clamp(0.5, EXTENT - 0.5));
        let mut steps: Vec<Run> = Vec::new();
        for (edge, start) in self.edges.iter().zip(&self.starts) {
            let count = (edge.length / (PROBE_STEP * units_per_metre)).ceil().clamp(1.0, 512.0) as usize;
            let length = edge.length / count as f64;
            for i in 0..count {
                let start = start + edge.length * i as f64 / count as f64;
                let Spot { at: [x, y], normal: [nx, ny] } = self.at(start + length / 2.0);
                let is_over = !edge.is_border && has(x + nx * probe, y + ny * probe) && has(x - nx * probe, y - ny * probe);
                steps.push(Run { is_over, is_border: edge.is_border, start, length });
            }
        }
        // From a step that is not over the water the runs never wrap.
        let Some(from) = steps.iter().position(|step| !step.is_over) else {
            return vec![Side { outline: self, start: 0.0, length: self.length, straightness: 0.0, is_cut: false }];
        };
        steps.rotate_left(from);
        let mut runs: Vec<Run> = Vec::new();
        for step in steps {
            match runs.last_mut() {
                Some(last) if last.is_over == step.is_over && last.is_border == step.is_border => last.length += step.length,
                _ => runs.push(step),
            }
        }
        let mut joined: Vec<Run> = Vec::new();
        for (i, run) in runs.iter().enumerate() {
            let is_foot = !run.is_over && !run.is_border && run.length <= PIER_FOOT * units_per_metre && runs.get(i + 1).is_some_and(|next| next.is_over);
            match joined.last_mut() {
                Some(last) if last.is_over && (is_foot || run.is_over) => last.length += run.length,
                _ => joined.push(*run),
            }
        }
        let count = joined.len();
        (0..count)
            .filter(|&i| joined[i].is_over)
            .map(|i| {
                let Run { start, length, .. } = joined[i];
                let (a, b) = (self.at(start).at, self.at(start + length).at);
                let is_cut = joined[(i + count - 1) % count].is_border || joined[(i + 1) % count].is_border;
                Side { outline: self, start, length, straightness: (a[0] - b[0]).hypot(a[1] - b[1]) / length, is_cut }
            })
            .collect()
    }
}

pub(super) fn add(writer: &mut MeshWriter, ground: &Ground<'_>) {
    let units_per_metre = ground.units_per_metre;
    let mut edges = BoundaryEdges::new(ground.places);
    for &triangle in ground.decks {
        edges.add(triangle);
    }
    let outlines: Vec<Outline<'_>> = edges.outlines().into_iter().map(|edges| Outline::new(edges, ground.places)).collect();
    let mut casting = Vec::new();
    let mut sides = Vec::new();
    for outline in &outlines {
        let found = outline.sides(ground.water, units_per_metre);
        if !found.is_empty() {
            casting.extend(outline.edges.iter().map(|edge| edge.a));
            sides.extend(found);
        }
    }
    if sides.is_empty() {
        return;
    }
    let deck = Lookup::new(ground.places, ground.decks);
    let opposite = pairs(&sides, &deck, units_per_metre);
    for (i, side) in sides.iter().enumerate() {
        let other = opposite[i];
        if side.length < MINIMUM_ARCHED * units_per_metre {
            add_side(writer, side, Vec::new(), &|_, depth| SLAB.min(depth * 0.5), ground);
        } else if side.straightness > MINIMUM_STRAIGHTNESS && (other.is_some() || side.is_cut || is_across(side, &deck, ground)) {
            let length = other.map_or(side.length, |j| (side.length + sides[j].length) / 2.0);
            let openings = openings_along(side, length, units_per_metre);
            add_arches(writer, side, &openings, ground);
            let across = other.map(|j| (j, openings_along(&sides[j], length, units_per_metre))).filter(|(_, across)| across.len() == openings.len());
            match across {
                None => add_vaults(writer, side, &openings, None, ground),
                // The pair's vaults are drawn once.
                Some((j, across)) if j > i => add_vaults(writer, side, &openings, Some((&sides[j], &across)), ground),
                Some(_) => {}
            }
        } else {
            add_side(writer, side, Vec::new(), &|_, depth| depth, ground);
        }
    }
    add_deck_shadows(writer, &casting, ground);
}

/// Whether a side with none across from it is a bridge's all the same, the
/// other one broken up in the data: a straight line with water again past the
/// deck. Past a landing stage's there is the bank it lies along.
fn is_across(side: &Side<'_>, deck: &Lookup<'_>, ground: &Ground<'_>) -> bool {
    if side.straightness < BASTIONED {
        return false;
    }
    let Spot { at: [x, y], normal: [nx, ny] } = side.outline.at(side.start + side.length / 2.0);
    let mut inward = PROBE;
    while inward < WIDEST {
        let (px, py) = (x - nx * inward * ground.units_per_metre, y - ny * inward * ground.units_per_metre);
        if !deck.has(px, py) {
            return ground.water.has(px, py);
        }
        inward += PROBE;
    }
    false
}

/// The side across the bridge from each: the nearest that faces the other way with the deck between them, each the other's.
fn pairs(sides: &[Side<'_>], deck: &Lookup<'_>, units_per_metre: f64) -> Vec<Option<usize>> {
    let chords: Vec<([f64; 2], [f64; 2])> = sides
        .iter()
        .map(|side| {
            let (a, b) = (side.outline.at(side.start).at, side.outline.at(side.start + side.length).at);
            let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
            let chord = if chord > 0.0 { chord } else { 1.0 };
            ([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], [(b[0] - a[0]) / chord, (b[1] - a[1]) / chord])
        })
        .collect();
    let nearest: Vec<Option<usize>> = (0..sides.len())
        .map(|i| {
            let mut best = None;
            let mut best_distance = WIDEST * units_per_metre;
            for j in 0..sides.len() {
                let (side, other) = (&sides[i], &sides[j]);
                let ((p, pd), (q, qd)) = (chords[i], chords[j]);
                if i == j || side.straightness.min(other.straightness) <= MINIMUM_STRAIGHTNESS || pd[0] * qd[0] + pd[1] * qd[1] > -0.8 {
                    continue;
                }
                if side.length > other.length * 2.0 || other.length > side.length * 2.0 || !deck.has((p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0) {
                    continue;
                }
                let distance = (p[0] - q[0]).hypot(p[1] - q[1]);
                if distance < best_distance {
                    (best, best_distance) = (Some(j), distance);
                }
            }
            best
        })
        .collect();
    nearest.iter().enumerate().map(|(i, &j)| j.filter(|&j| nearest[j] == Some(i))).collect()
}

/// The face under a side with its shadow, down by `drop` metres (of the distance from the side's start and the water's depth there), cut at `distances` and at the outline's corners.
fn add_side(writer: &mut MeshWriter, side: &Side<'_>, mut distances: Vec<f64>, drop: &dyn Fn(f64, f64) -> f64, ground: &Ground<'_>) {
    let Side { outline, start, length, .. } = *side;
    distances.extend([0.0, length]);
    distances.extend(outline.corners_in(start, length));
    distances.sort_by(f64::total_cmp);
    for pair in distances.windows(2) {
        let [s, t] = [pair[0], pair[1]];
        if t - s < 1e-4 {
            continue;
        }
        let ends = [outline.at(start + s).at, outline.at(start + t).at];
        let depths = ends.map(|[x, y]| (ground.depth_at)(x, y));
        // A hair inside the stretch, so a pier's edge is told from the arch beside it.
        let inset = (t - s) * 1e-3;
        let bottoms = [-drop(s + inset, depths[0]), -drop(t - inset, depths[1])];
        let face = Face { ends, bottoms, depths, normal: outline.at(start + (s + t) / 2.0).normal };
        writer.face(&face, surface::DECK_SIDE);
        writer.face_shadow(&face);
    }
}

/// The share of the depth an arched side goes down by at a place across an opening, `u` from -1 at a pier to 1 at the next.
fn arch_share(u: f64) -> f64 {
    if u.abs() >= 1.0 { 1.0 } else { SPRING - (SPRING - CROWN) * (1.0 - u * u).sqrt() }
}

/// The places across an arch's opening, closer together by the piers, where it is steep.
fn opening_steps() -> impl Iterator<Item = f64> + Clone {
    (0..=ARCH_STEPS).map(|i| match i {
        0 => -1.0,
        ARCH_STEPS => 1.0,
        i => -(PI * i as f64 / ARCH_STEPS as f64).cos(),
    })
}

/// An arch's opening, by the distance of its middle from the side's start.
#[derive(Clone, Copy)]
struct Opening {
    middle: f64,
    half: f64,
}

/// The openings along a side. Bastions stand on the piers, so the arches go
/// between them. A side without any takes as many as fit its bridge's length,
/// with half a pier at each end, so two tiles make a whole one at their border.
fn openings_along(side: &Side<'_>, bridge_length: f64, units_per_metre: f64) -> Vec<Opening> {
    if side.straightness < BASTIONED {
        let between = gaps_between_bastions(side, units_per_metre);
        if between.len() > 1 {
            return between;
        }
    }
    let count = (bridge_length / (ARCH * units_per_metre)).round().max(1.0);
    let pitch = side.length / count;
    let half = (pitch - (PIER * units_per_metre).min(pitch * 0.3)) / 2.0;
    (0..count as usize).map(|i| Opening { middle: (i as f64 + 0.5) * pitch, half }).collect()
}

/// The stretches of a side that keep to its line, the bastions standing out of it left out.
fn gaps_between_bastions(side: &Side<'_>, units_per_metre: f64) -> Vec<Opening> {
    let Side { outline, start, length, .. } = *side;
    let (a, b) = (outline.at(start).at, outline.at(start + length).at);
    let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
    // Outward is on the right of the outline's way.
    let (ox, oy) = ((b[1] - a[1]) / chord, -(b[0] - a[0]) / chord);
    let count = (length / (0.5 * units_per_metre)).ceil() as usize;
    let step = length / count as f64;
    let out: Vec<f64> = (0..count)
        .map(|i| {
            let [x, y] = outline.at(start + (i as f64 + 0.5) * step).at;
            (x - a[0]) * ox + (y - a[1]) * oy
        })
        .collect();
    let mut sorted = out.clone();
    sorted.sort_by(f64::total_cmp);
    let line = sorted[(count as f64 * 0.3) as usize];
    let mut gaps = Vec::new();
    let mut from = None;
    // The last stretch ends past the side.
    for (i, out) in out.iter().copied().chain([f64::INFINITY]).enumerate() {
        let is_on_line = out < line + BASTION * units_per_metre;
        match from {
            None if is_on_line => from = Some(i),
            Some(first) if !is_on_line => {
                let half = (i - first) as f64 * step / 2.0;
                if half * 2.0 > MINIMUM_ARCHED * units_per_metre {
                    gaps.push(Opening { middle: first as f64 * step + half, half });
                }
                from = None;
            }
            _ => {}
        }
    }
    gaps
}

fn add_arches(writer: &mut MeshWriter, side: &Side<'_>, openings: &[Opening], ground: &Ground<'_>) {
    let distances = openings.iter().flat_map(|opening| opening_steps().map(|u| opening.middle + u * opening.half)).collect();
    let share = |s: f64| openings.iter().find(|opening| (s - opening.middle).abs() < opening.half).map_or(1.0, |opening| arch_share((s - opening.middle) / opening.half));
    add_side(writer, side, distances, &|s, depth| depth * share(s), ground);
}

/// The inside of the arches: the piers' flanks and the vaults, from a side to the one across.
fn add_vaults(writer: &mut MeshWriter, side: &Side<'_>, openings: &[Opening], across: Option<(&Side<'_>, &[Opening])>, ground: &Ground<'_>) {
    for (arch, opening) in openings.iter().enumerate() {
        let ends = |u: f64, share: f64| -> [[f64; 3]; 2] {
            let near = side.outline.at(side.start + opening.middle + u * opening.half);
            let far = match across {
                None => [0, 1].map(|axis| near.at[axis] - near.normal[axis] * LONE_VAULT * ground.units_per_metre),
                Some((other, across)) => {
                    // The side across runs the other way.
                    let facing = across[openings.len() - 1 - arch];
                    other.outline.at(other.start + facing.middle - u * facing.half).at
                }
            };
            [near.at, far].map(|[x, y]| [x, y, -(ground.depth_at)(x, y) * share])
        };
        let mut previous = ends(-1.0, 1.0);
        let profile = opening_steps().map(|u| (u, if u.abs() >= 1.0 { SPRING } else { arch_share(u) })).chain([(1.0, 1.0)]);
        for (u, share) in profile {
            let next = ends(u, share);
            writer.quad([previous[0], next[0], next[1], previous[1]], surface::VAULT, [0.0, 0.0]);
            previous = next;
        }
    }
}

/// The shadows of the decks themselves: every triangle joined to an outline over the water.
fn add_deck_shadows(writer: &mut MeshWriter, casting: &[u32], ground: &Ground<'_>) {
    let mut parent: HashMap<u32, u32> = HashMap::new();
    fn root(parent: &mut HashMap<u32, u32>, v: u32) -> u32 {
        let mut at = v;
        while let Some(&up) = parent.get(&at).filter(|&&up| up != at) {
            at = up;
        }
        parent.insert(v, at);
        at
    }
    for &[a, b, c] in ground.decks {
        for v in [b, c] {
            let (from, to) = (root(&mut parent, v), root(&mut parent, a));
            parent.insert(from, to);
        }
    }
    let roots: std::collections::HashSet<u32> = casting.iter().map(|&v| root(&mut parent, v)).collect();
    for triangle in ground.decks {
        if !roots.contains(&root(&mut parent, triangle[0])) {
            continue;
        }
        let corners = triangle.map(|v| {
            let [x, y] = ground.places[v as usize];
            writer.vertex([x, y, -(ground.depth_at)(x, y)], surface::DECK_SHADOW, [1.0, 0.0])
        });
        writer.triangle(corners);
    }
}
