// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The model of a street lamp, made here: a stout post on a widening foot,
//! with a glazed lantern under a lid. It looks the same from every side,
//! since the map says where a lamp stands and not which way it turns. Two
//! meshes: what is seen in a street, and a plainer one from afar. Drawn by
//! street-lamps.wgsl.

use std::f32::consts::TAU;

/// The height the model is made at, in metres: a lamp is scaled from it.
pub const MODEL_HEIGHT: f32 = 6.0;
/// A vertex: the position in metres, the normal, and 1 on the lantern's glass, a half on a bar across it.
pub const VERTEX_FLOATS: usize = 7;

/// A ring of an outline: its radius and its height.
type Ring = [f32; 2];

struct Part {
    outline: &'static [Ring],
    sides: usize,
    /// Rounded by its normals, or of flat faces.
    is_round: bool,
    /// Panes of glass, each between two bars this share of a face wide, `None` for metal.
    glass_bar: Option<f32>,
}

const fn metal(outline: &'static [Ring], sides: usize) -> Part {
    Part { outline, sides, is_round: false, glass_bar: None }
}

// Stouter than a real lamp, as the map's trees are rounder than real trees:
// with a lamp's own proportions it is a stick with a flame on it.
const NEAR: &[Part] = &[
    // A foot that widens to the ground, a stout post and a collar under the lantern.
    Part {
        outline: &[[0.62, 0.0], [0.62, 0.16], [0.54, 0.26], [0.4, 0.5], [0.31, 0.85], [0.28, 1.05], [0.35, 1.12], [0.35, 1.26], [0.22, 1.36], [0.18, 3.75], [0.3, 3.9], [0.3, 4.0]],
        sides: 12,
        is_round: true,
        glass_bar: None,
    },
    metal(&[[0.3, 3.98], [0.58, 4.1], [0.58, 4.2]], 8),
    // Widest at its middle, a barrel: glass that narrows to the post is a torch.
    Part { outline: &[[0.52, 4.2], [0.66, 4.55], [0.68, 4.85], [0.62, 5.2]], sides: 8, is_round: false, glass_bar: Some(0.09) },
    // A lid that stands out over the glass, domed, with a knob.
    metal(&[[0.6, 5.18], [0.9, 5.18], [0.9, 5.34], [0.78, 5.58], [0.52, 5.8], [0.2, 5.93], [0.13, 5.97], [0.16, 6.08], [0.0, 6.2]], 8),
];

/// Without bars and mouldings, which are thinner than a pixel from there.
const FAR: &[Part] = &[
    metal(&[[0.6, 0.0], [0.3, 1.0], [0.2, 4.0]], 5),
    metal(&[[0.25, 4.0], [0.55, 4.12]], 5),
    Part { outline: &[[0.55, 4.12], [0.68, 4.7], [0.62, 5.2]], sides: 5, is_round: false, glass_bar: Some(0.0) },
    metal(&[[0.6, 5.16], [0.92, 5.18], [0.86, 5.5], [0.0, 6.1]], 5),
];

/// The two meshes as triangle lists, the near one's vertices and then the far one's.
#[derive(Debug, Clone, PartialEq)]
pub struct StreetLampMeshes {
    pub vertices: Vec<f32>,
    pub near_count: u32,
    pub far_count: u32,
}

pub fn meshes() -> StreetLampMeshes {
    let mut vertices = turned(NEAR);
    let near_count = (vertices.len() / VERTEX_FLOATS) as u32;
    let far = turned(FAR);
    let far_count = (far.len() / VERTEX_FLOATS) as u32;
    vertices.extend(far);
    StreetLampMeshes { vertices, near_count, far_count }
}

fn between(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// The outlines turned about the lamp's axis, counter-clockwise from outside.
fn turned(parts: &[Part]) -> Vec<f32> {
    let mut vertices = Vec::new();
    for part in parts {
        let around = |side: f32| (side / part.sides as f32 * TAU).sin_cos();
        let corner = |[radius, height]: Ring, side: usize| {
            let (sin, cos) = around(side as f32);
            [cos * radius, sin * radius, height]
        };
        for rings in part.outline.windows(2) {
            let (low, high) = (rings[0], rings[1]);
            let slope = (high[1] - low[1]).hypot(low[0] - high[0]);
            let (out, up) = ((high[1] - low[1]) / slope, (low[0] - high[0]) / slope);
            let facing = |side: f32| {
                let (sin, cos) = around(side);
                [cos * out, sin * out, up]
            };
            for side in 0..part.sides {
                let at = side as f32;
                let [left, right] = if part.is_round { [facing(at), facing(at + 1.0)] } else { [facing(at + 0.5); 2] };
                let [a, b, c, d] = [corner(low, side), corner(low, side + 1), corner(high, side + 1), corner(high, side)];
                let mut face = |from: f32, to: f32, material: f32| {
                    let [fl, fr] = [(between(a, b, from), left), (between(a, b, to), right)];
                    let [tl, tr] = [(between(d, c, from), left), (between(d, c, to), right)];
                    // A ring of no radius takes one triangle.
                    let lower = (low[0] > 0.0).then_some([fl, fr, tr]);
                    let upper = (high[0] > 0.0).then_some([fl, tr, tl]);
                    for (position, normal) in [lower, upper].into_iter().flatten().flatten() {
                        vertices.extend(position);
                        vertices.extend(normal);
                        vertices.push(material);
                    }
                };
                let bar = part.glass_bar.unwrap_or(0.0);
                face(bar, 1.0 - bar, if part.glass_bar.is_some() { 1.0 } else { 0.0 });
                if bar > 0.0 {
                    face(0.0, bar, 0.5);
                    face(1.0 - bar, 1.0, 0.5);
                }
            }
        }
    }
    vertices
}
