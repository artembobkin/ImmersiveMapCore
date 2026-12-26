// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The control scene: two tiles side by side that a reader, a shader and a
//! frame are held to before any real road is modelled. Nothing of it is
//! measured from a place: it is made of numbers chosen for what they test.
//!
//! In metres, x to the east and y to the north of the middle of the edge the
//! two tiles share:
//!
//! - a street on the ground, straight from 100 m west to 100 m east, 30 m
//!   south of the middle. Its centre line is dashes of 3 m and gaps of 6 m,
//!   so the tiles' edge, 100 m along it, falls 1 m into a dash: the east
//!   tile starts with the 2 m of it that are left. Farther east a stop line
//!   and a crossing are painted on it, and a hatched wedge lies over the
//!   tiles' edge, in both;
//! - a flyover, a level above: it starts on the ground in the west tile,
//!   climbs to 7.5 m, turns left through a quarter of a circle, crossing the
//!   tiles' edge on the bend and the street above it, and comes down in the
//!   east tile. It has an underside, sides, rails and piers, a double yellow
//!   line down its middle, and it casts a shadow by a coarser deck.
//!
//! The two tiles hold every road of the scene: while they are drawn the
//! flat map draws none of its own in their squares.

use crate::builder::{DeckVertex, ObjectMesh, PlainVertex, RoadTileBuilder, ShadowMesh, Surface};
use crate::clip::{Mesh, clip_to_tile};
use crate::error::RoadTileError;
use crate::tile::{LineStyle, MarkKind, ObjectKind, RoadHatch, RoadLine, RoadMark, RoadTile};

/// The street's dashes, the numbers of the check: 3 m of paint and 6 m clear.
pub const DASH_METRES: f64 = 3.0;
pub const GAP_METRES: f64 = 6.0;
/// How far along the street the two tiles' edge is.
pub const STREET_EDGE_V: f64 = 100.0;
pub const STREET_WIDTH: f64 = 7.0;
pub const FLYOVER_WIDTH: f64 = 8.0;
pub const FLYOVER_HEIGHT: f64 = 7.5;
/// The styles of the scene's lines, by their place in a tile's table.
pub const SOLID_WHITE: u16 = 0;
pub const DASHED_WHITE: u16 = 1;
pub const DOUBLE_YELLOW: u16 = 2;

const DECK_THICKNESS: f64 = 0.8;
const RAIL_HEIGHT: f64 = 0.9;
const RAIL_THICKNESS: f64 = 0.2;
/// The materials of the scene, by their codes.
pub const ASPHALT: u8 = 0;
pub const BODY: u8 = 4;
pub const RAIL: u8 = 5;
pub const PIER: u8 = 6;

/// The scene's two tiles, the west one and the east one, and how many metres
/// across a tile is where they lie.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlScene {
    pub tiles: [RoadTile; 2],
    pub tile_metres: f64,
}

/// A point of a road's reference line: where it is, which way the road runs
/// there, and how far along it is.
#[derive(Debug, Clone, Copy)]
struct Sample {
    at: [f64; 2],
    heading: [f64; 2],
    v: f64,
}

impl Sample {
    /// The point `u` metres to the right of the line.
    fn across(&self, u: f64) -> [f64; 2] {
        [self.at[0] + self.heading[1] * u, self.at[1] - self.heading[0] * u]
    }
}

/// The scene in the tiles `x`, `y` and `x + 1`, `y` of `zoom`.
pub fn control_scene(zoom: u32, x: u32, y: u32) -> Result<ControlScene, RoadTileError> {
    let side = f64::from(1u32 << zoom);
    let latitude = (std::f64::consts::PI * (1.0 - 2.0 * (f64::from(y) + 0.5) / side)).sinh().atan();
    let tile_metres = 40_075_016.686 * latitude.cos() / side;
    // Metres from the middle of the shared edge into tiles from the west tile's south west corner.
    let place = |[east, north]: [f64; 2]| [1.0 + east / tile_metres, 0.5 + north / tile_metres];

    let street: Vec<Sample> = (0..=20).map(|step| Sample { at: [-STREET_EDGE_V + f64::from(step) * 10.0, -30.0], heading: [1.0, 0.0], v: f64::from(step) * 10.0 }).collect();
    let flyover = flyover_line();
    let flyover_length = flyover.last().expect("a line").v;
    let flyover_height = |v: f64| {
        let ease = |share: f64| share * share * (3.0 - 2.0 * share);
        let down = flyover_length - 55.0;
        if v < 70.0 {
            FLYOVER_HEIGHT * ease(v / 70.0)
        } else if v > down {
            FLYOVER_HEIGHT * (1.0 - ease((v - down) / 55.0))
        } else {
            FLYOVER_HEIGHT
        }
    };

    let street_deck = deck(&street, STREET_WIDTH, &|_| 0.0, &place);
    let flyover_deck = deck(&flyover, FLYOVER_WIDTH, &flyover_height, &place);
    // The shadow is cast by every fourth section of the deck.
    let coarse: Vec<Sample> = flyover.iter().enumerate().filter(|(at, _)| at % 4 == 0 || *at == flyover.len() - 1).map(|(_, sample)| *sample).collect();
    let coarse_deck = deck(&coarse, FLYOVER_WIDTH, &flyover_height, &place);
    let flyover_shadow = Mesh { vertices: coarse_deck.vertices.iter().map(|vertex| [vertex[0], vertex[1], vertex[2]]).collect(), indices: coarse_deck.indices };
    let (underside, sides, rails) = flyover_body(&flyover, &flyover_height, &place);
    let piers = flyover_piers(&flyover, &flyover_height, &place);

    let styles = vec![
        LineStyle { colour: 0, width_mm: 150, dash_cm: 0, gap_cm: 0, pair_mm: 0 },
        LineStyle { colour: 0, width_mm: 150, dash_cm: (DASH_METRES * 100.0) as u16, gap_cm: (GAP_METRES * 100.0) as u16, pair_mm: 0 },
        LineStyle { colour: 1, width_mm: 100, dash_cm: 0, gap_cm: 0, pair_mm: 100 },
    ];
    let run = |style: u16, u: f64, length: f64| RoadLine { style, v0: 0.0, v1: length as f32, u0: u as f32, u1: u as f32, phase: 0.0 };
    let street_edge = STREET_WIDTH / 2.0 - 0.2;
    let street_lines = vec![run(SOLID_WHITE, -street_edge, 200.0), run(DASHED_WHITE, 0.0, 200.0), run(SOLID_WHITE, street_edge, 200.0)];
    let street_marks = vec![
        RoadMark { kind: MarkKind::StopLine, detail: 0, colour: 0, u: 1.75, v: 150.0, turn: 0.0, width: 3.3, length: 0.5, step: 0.0 },
        RoadMark { kind: MarkKind::Crossing, detail: 0, colour: 0, u: 0.0, v: 155.0, turn: 0.0, width: 6.6, length: 3.0, step: 1.0 },
        // Before the stop line, an arrow ahead and to the right and one ahead and to the left.
        RoadMark { kind: MarkKind::Arrow, detail: 1 | 4, colour: 0, u: 1.75, v: 142.0, turn: 0.0, width: 2.4, length: 6.0, step: 0.0 },
        RoadMark { kind: MarkKind::Arrow, detail: 1 | 2, colour: 0, u: 1.75, v: 130.0, turn: 0.0, width: 2.4, length: 6.0, step: 0.0 },
        // In the lane that comes the other way, BUS ONLY read from that way.
        RoadMark { kind: MarkKind::Text, detail: 0, colour: 0, u: -1.75, v: 136.0, turn: std::f32::consts::PI, width: 2.4, length: 8.0, step: 0.0 },
    ];
    // A wedge between the lanes, from 5 m before the edge to 5 m past it.
    let street_hatches = vec![RoadHatch { colour: 0, stripe: 0.3, gap: 0.6, turn: std::f32::consts::FRAC_PI_4, ring: vec![[95.0, 0.0], [105.0, -1.0], [105.0, 1.0]] }];
    let flyover_edge = FLYOVER_WIDTH / 2.0 - RAIL_THICKNESS - 0.2;
    let flyover_lines = vec![run(SOLID_WHITE, -flyover_edge, flyover_length), run(DOUBLE_YELLOW, 0.0, flyover_length), run(SOLID_WHITE, flyover_edge, flyover_length)];

    let mut tiles = Vec::new();
    for tile in 0..2u32 {
        let east = f64::from(tile);
        let mut builder = RoadTileBuilder::new(zoom, x + tile, y);
        builder.styles = styles.clone();
        let deck_object = |id: &str, level: i8, mesh: &Mesh<8>, lines: &[RoadLine], marks: &[RoadMark], hatches: &[RoadHatch], shadow: Option<&Mesh<3>>| {
            let cut = clip_to_tile(mesh, east, 0.0);
            let vertices = cut.vertices.iter().map(|v| DeckVertex { position: [v[0], v[1], v[2]], normal: [v[3] as f32, v[4] as f32, v[5] as f32], u: v[6] as f32, v: v[7] as f32 }).collect();
            let shadow = shadow.map(|shadow| clip_to_tile(shadow, east, 0.0)).map(|shadow| ShadowMesh { positions: shadow.vertices, indices: shadow.indices });
            ObjectMesh { id: id.to_owned(), fragment: tile, kind: ObjectKind::Deck, level, takes_shadows: true, material: ASPHALT, surface: Surface::Deck(vertices), indices: cut.indices, lines: lines.to_vec(), marks: marks.to_vec(), hatches: hatches.to_vec(), shadow }
        };
        let plain_object = |kind: ObjectKind, material: u8, mesh: &Mesh<6>, casts: bool| {
            let cut = clip_to_tile(mesh, east, 0.0);
            let vertices: Vec<PlainVertex> = cut.vertices.iter().map(|v| PlainVertex { position: [v[0], v[1], v[2]], normal: [v[3] as f32, v[4] as f32, v[5] as f32] }).collect();
            // What casts, casts by itself: a pier is a box already.
            let shadow = casts.then(|| ShadowMesh { positions: vertices.iter().map(|vertex| vertex.position).collect(), indices: cut.indices.clone() });
            ObjectMesh { id: "flyover".to_owned(), fragment: tile, kind, level: 1, takes_shadows: true, material, surface: Surface::Plain(vertices), indices: cut.indices, lines: Vec::new(), marks: Vec::new(), hatches: Vec::new(), shadow }
        };
        let objects = [
            deck_object("street", 0, &street_deck, &street_lines, &street_marks, &street_hatches, None),
            deck_object("flyover", 1, &flyover_deck, &flyover_lines, &[], &[], Some(&flyover_shadow)),
            plain_object(ObjectKind::Underside, BODY, &underside, false),
            plain_object(ObjectKind::Side, BODY, &sides, false),
            plain_object(ObjectKind::Rail, RAIL, &rails, false),
            plain_object(ObjectKind::Pier, PIER, &piers, true),
        ];
        builder.objects = objects.into_iter().filter(|object| !object.indices.is_empty()).collect();
        tiles.push(builder.build()?);
    }
    let [west, east] = <[RoadTile; 2]>::try_from(tiles).expect("two tiles");
    Ok(ControlScene { tiles: [west, east], tile_metres })
}

/// The flyover's reference line: 70 m east, a quarter of a circle of 80 m
/// to the left, 60 m north, a point every 2 m or closer.
fn flyover_line() -> Vec<Sample> {
    let mut line = Vec::new();
    let straight = |line: &mut Vec<Sample>, from: [f64; 2], heading: [f64; 2], v: f64, length: f64, skip_first: bool| {
        let steps = (length / 2.0).ceil() as u32;
        for step in u32::from(skip_first)..=steps {
            let along = length * f64::from(step) / f64::from(steps);
            line.push(Sample { at: [from[0] + heading[0] * along, from[1] + heading[1] * along], heading, v: v + along });
        }
    };
    straight(&mut line, [-110.0, -80.0], [1.0, 0.0], 0.0, 70.0, false);
    let (centre, radius) = ([-40.0, 0.0], 80.0);
    let quarter = std::f64::consts::FRAC_PI_2;
    let steps = 64;
    for step in 1..=steps {
        let angle = quarter * f64::from(step) / f64::from(steps);
        line.push(Sample { at: [centre[0] + radius * angle.sin(), centre[1] - radius * angle.cos()], heading: [angle.cos(), angle.sin()], v: 70.0 + radius * angle });
    }
    straight(&mut line, [40.0, 0.0], [0.0, 1.0], 70.0 + radius * quarter, 60.0, true);
    line
}

/// A deck swept along `line`: a vertex at each edge of each point, with its
/// u and v, and its normal leaning as the road climbs.
fn deck(line: &[Sample], width: f64, height: &dyn Fn(f64) -> f64, place: &dyn Fn([f64; 2]) -> [f64; 2]) -> Mesh<8> {
    let mut mesh = Mesh::default();
    for sample in line {
        let slope = (height(sample.v + 0.01) - height(sample.v - 0.01)) / 0.02;
        // Up, leaned back against the climb.
        let length = (1.0 + slope * slope).sqrt();
        let normal = [-sample.heading[0] * slope / length, -sample.heading[1] * slope / length, 1.0 / length];
        for u in [-width / 2.0, width / 2.0] {
            let [east, north] = place(sample.across(u));
            mesh.vertices.push([east, north, height(sample.v), normal[0], normal[1], normal[2], u, sample.v]);
        }
    }
    for section in 0..line.len() as u32 - 1 {
        let (left, right, next_left, next_right) = (section * 2, section * 2 + 1, section * 2 + 2, section * 2 + 3);
        mesh.indices.extend_from_slice(&[left, right, next_right, left, next_right, next_left]);
    }
    mesh
}

/// A quad of four corners in metres and a height each, facing `outward`.
fn quad(mesh: &mut Mesh<6>, corners: [[f64; 3]; 4], outward: [f64; 3], place: &dyn Fn([f64; 2]) -> [f64; 2]) {
    let edge = |a: [f64; 3], b: [f64; 3]| [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let (ab, ad) = (edge(corners[0], corners[1]), edge(corners[0], corners[3]));
    let facing = [ab[1] * ad[2] - ab[2] * ad[1], ab[2] * ad[0] - ab[0] * ad[2], ab[0] * ad[1] - ab[1] * ad[0]];
    let agrees = facing[0] * outward[0] + facing[1] * outward[1] + facing[2] * outward[2] >= 0.0;
    let length = (outward[0] * outward[0] + outward[1] * outward[1] + outward[2] * outward[2]).sqrt();
    let first = mesh.vertices.len() as u32;
    for corner in corners {
        let [east, north] = place([corner[0], corner[1]]);
        mesh.vertices.push([east, north, corner[2], outward[0] / length, outward[1] / length, outward[2] / length]);
    }
    let order = if agrees { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
    mesh.indices.extend(order.map(|corner| first + corner));
}

/// What is under and beside the flyover's deck where it is off the ground:
/// the underside, the two sides, and a rail along each edge.
fn flyover_body(line: &[Sample], height: &dyn Fn(f64) -> f64, place: &dyn Fn([f64; 2]) -> [f64; 2]) -> (Mesh<6>, Mesh<6>, Mesh<6>) {
    let (mut underside, mut sides, mut rails) = (Mesh::default(), Mesh::default(), Mesh::default());
    let half = FLYOVER_WIDTH / 2.0;
    let at = |sample: &Sample, u: f64, z: f64| {
        let [x, y] = sample.across(u);
        [x, y, z]
    };
    for pair in line.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let (top_a, top_b) = (height(a.v), height(b.v));
        if top_a.max(top_b) < 0.05 {
            continue;
        }
        let (under_a, under_b) = ((top_a - DECK_THICKNESS).max(0.0), (top_b - DECK_THICKNESS).max(0.0));
        let right = [a.heading[1], -a.heading[0], 0.0];
        let left = [-right[0], -right[1], 0.0];
        if under_a.max(under_b) > 0.0 {
            quad(&mut underside, [at(a, -half, under_a), at(a, half, under_a), at(b, half, under_b), at(b, -half, under_b)], [0.0, 0.0, -1.0], place);
        }
        for (u, outward) in [(-half, left), (half, right)] {
            quad(&mut sides, [at(a, u, under_a), at(b, u, under_b), at(b, u, top_b), at(a, u, top_a)], outward, place);
        }
        if top_a.min(top_b) < 0.5 {
            continue;
        }
        for (outer, outward) in [(-half, left), (half, right)] {
            let inner = outer - RAIL_THICKNESS * outer.signum();
            let inward = [-outward[0], -outward[1], 0.0];
            let (rail_a, rail_b) = (top_a + RAIL_HEIGHT, top_b + RAIL_HEIGHT);
            quad(&mut rails, [at(a, outer, top_a), at(b, outer, top_b), at(b, outer, rail_b), at(a, outer, rail_a)], outward, place);
            quad(&mut rails, [at(a, inner, top_a), at(b, inner, top_b), at(b, inner, rail_b), at(a, inner, rail_a)], inward, place);
            quad(&mut rails, [at(a, outer, rail_a), at(b, outer, rail_b), at(b, inner, rail_b), at(a, inner, rail_a)], [0.0, 0.0, 1.0], place);
        }
    }
    (underside, sides, rails)
}

/// The piers: a square column every 24 m where the deck is high enough, and
/// none where the street passes under.
fn flyover_piers(line: &[Sample], height: &dyn Fn(f64) -> f64, place: &dyn Fn([f64; 2]) -> [f64; 2]) -> Mesh<6> {
    let mut piers = Mesh::default();
    let half = 0.6;
    for sample in line.iter().step_by(12) {
        let top = height(sample.v) - DECK_THICKNESS;
        // The street lies 30 m south of the middle.
        if top < 3.0 || (sample.at[1] + 30.0).abs() < STREET_WIDTH {
            continue;
        }
        let [x, y] = sample.at;
        let corner = |east: f64, north: f64, z: f64| [x + east * half, y + north * half, z];
        for (east, north) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            // The face on the side `east`, `north`: its two corners, down and up.
            let (along_east, along_north) = (-north, east);
            let (from, to) = ((east + along_east, north + along_north), (east - along_east, north - along_north));
            quad(&mut piers, [corner(from.0, from.1, 0.0), corner(to.0, to.1, 0.0), corner(to.0, to.1, top), corner(from.0, from.1, top)], [east, north, 0.0], place);
        }
    }
    piers
}
