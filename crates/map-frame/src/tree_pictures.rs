// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The flat pictures of a tree model (the Swift `TreeImpostor`, which draws
//! them on the GPU): what a tree far from the camera draws as, a quad of
//! four vertices for the model's hundreds, and the shadow every tree of the
//! kind lays on the ground. They are drawn here, by a small rasterizer over
//! the model's near level, so every port holds the same pictures and only
//! uploads them.
//!
//! The sprite's pictures are [`ELEVATION_COUNT`] heights of the camera, from
//! the horizon to straight above, times [`AZIMUTH_COUNT`] sides of the tree,
//! a layer each, the heights outermost. They hold no colour: where each
//! point faces (the normals, in the picture's own axes: right, up, towards
//! the camera, the alpha the tree's cover) and where in the tree it lies
//! (the shading: how far up its part, and whether it is of the trunk), so a
//! frame colours and lights a sprite as it does the model. The shadow's
//! picture is the model laid on the ground along the sun's rays, drawn again
//! when the sun moves.
//!
//! A vertex of the model is one of five kinds (`map-assets`'
//! `trees/README.md`), and three of them are no surface as they stand: a cap
//! of the crown turns to whoever looks, a palm's frond lies in the viewer's
//! plane and a thin branch keeps a least width. Each view stands them as the
//! trees' shader does for a camera there (trees.wgsl `treeCapPoint`,
//! `treeFrondPoint`), and the shadow as it does for the sun. The crown's
//! strokes are painted into the sprite's shading from the kind's brush
//! (`tree_brush`), so a sprite has them as the model does.
//!
//! A picture's first row is its top. Every texture comes with its whole
//! chain of mip levels: the levels one after another, the widest first, and
//! in a level the layers one after another.

use crate::tree_brush::TreeBrush;

/// How many heights of the camera a sprite has pictures from.
pub const ELEVATION_COUNT: u32 = 7;
/// How many sides of the tree each height has a picture of.
pub const AZIMUTH_COUNT: u32 = 4;
/// The layers of a sprite's textures.
pub const LAYER_COUNT: u32 = ELEVATION_COUNT * AZIMUTH_COUNT;
/// The side of a sprite's picture, in texels: a tree draws as a sprite while
/// it is lower on the screen than a few dozen pixels.
pub const SIDE: u32 = 64;
pub const SHADOW_WIDTH: u32 = 64;
pub const SHADOW_HEIGHT: u32 = 128;
/// The bytes of a texel of the normals (RGBA), of the shading (RG) and of the shadow (R).
pub const NORMALS_CHANNELS: usize = 4;
pub const SHADING_CHANNELS: usize = 2;
pub const SHADOW_CHANNELS: usize = 1;

/// The share of the model's radius the pictures leave empty about it, so a
/// picture's edge texels are empty and a quad's edge shows nothing.
const RADIUS_MARGIN: f32 = 1.06;
/// How far up the tree the middle of its crown is taken to be: the sprite's
/// plane passes through it.
const CENTRE_HEIGHT_SHARE: f32 = 0.6;
/// The model's vertex: the position, the normal and the shading (`TreeModelContents`).
const VERTEX_STRIDE: usize = 20;
const INDEX_STRIDE: usize = 2;
/// The radius a cap's third shading byte counts in, in the model's metres
/// (trees.wgsl `treeCapRadiusUnit`).
const CAP_RADIUS_UNIT: f32 = 4.0;
/// How far a cap's middle stands out towards the viewer, in its radii.
const CAP_BULGE: f32 = 0.5;
/// What a frond's outlines count in, in the model's metres: the one seen
/// from the side across and up, the one seen from above both ways.
const FROND_SIDE_UNIT: [f32; 2] = [3.35, 2.40];
const FROND_TOP_UNIT: f32 = 3.35;
/// How far a brush's lightest and darkest strokes move a point along its
/// part's gradient (trees.wgsl `treeBrushStrength`).
const BRUSH_STRENGTH: f32 = 1.09;

/// How many mip levels a texture of this size has, down to one texel.
pub fn mip_level_count(width: u32, height: u32) -> u32 {
    32 - width.max(height).max(1).leading_zeros()
}

/// A kind's shadow on the ground, in the model's metres about the trunk's
/// foot (trees.wgsl `TreeKind::shadowAxis` and `shadowExtent`). The quad a
/// tree's shadow draws as and the picture on it are both laid out by this,
/// so the two agree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeShadowShape {
    /// The unit direction the shadow falls in, then how far a point slides
    /// towards the sun for each metre of its height.
    pub axis: [f32; 4],
    /// The pictures' radius, and how far the top's shadow falls from the foot.
    pub extent: [f32; 4],
}

impl TreeShadowShape {
    /// `light` points towards the light. The sun never below a fifth of the
    /// sky, so a shadow stays in bounds whatever the settings say.
    pub fn new(light: [f32; 3], radius_metres: f32, height_metres: f32) -> TreeShadowShape {
        let length = (light[0] * light[0] + light[1] * light[1] + light[2] * light[2]).sqrt();
        let light = if length > 1e-6 { light.map(|part| part / length) } else { [0.0, 0.0, 1.0] };
        let low = light[2].max(0.2);
        let slide = [light[0] / low, light[1] / low];
        let reach = (slide[0] * slide[0] + slide[1] * slide[1]).sqrt();
        let fall = if reach > 1e-5 { [-slide[0] / reach, -slide[1] / reach] } else { [1.0, 0.0] };
        TreeShadowShape { axis: [fall[0], fall[1], slide[0], slide[1]], extent: [radius_metres, reach * height_metres, 0.0, 0.0] }
    }
}

/// A sprite's two textures, each with its mip levels.
#[derive(Debug, Clone, PartialEq)]
pub struct SpritePictures {
    /// RGBA: where the point faces, and the tree's cover.
    pub normals: Vec<u8>,
    /// RG: how far up its part the point lies, and whether it is of the trunk.
    pub shading: Vec<u8>,
}

/// One vertex of the model, read from its file: the position, the four
/// signed bytes of the normal and the four unsigned ones of the shading, as
/// fractions.
#[derive(Clone, Copy)]
struct ModelVertex {
    position: [f32; 3],
    normal: [f32; 4],
    shading: [f32; 4],
}

impl ModelVertex {
    /// A branch that keeps a least width: the fourth normal byte from 1 to 126.
    fn is_branch(&self) -> bool {
        self.normal[3] > 0.0 && self.normal[3] < 1.0
    }

    /// A palm's frond: the fourth normal byte below 0.
    fn is_frond(&self) -> bool {
        self.normal[3] < 0.0
    }

    /// A cap of the crown: the fourth normal byte 0 and a radius.
    fn is_cap(&self) -> bool {
        self.normal[3] == 0.0 && self.shading[2] > 0.0
    }

    /// A cap's centre from the middle of the crown, in the cap's radii.
    fn cap_from_crown_middle(&self) -> [f32; 3] {
        let radius = self.shading[2] * CAP_RADIUS_UNIT;
        let height = (self.shading[0] - 0.5) / self.shading[3].max(1e-3);
        [self.position[0] / radius, self.position[1] / radius, height * (1.0 - self.normal[2])]
    }

    /// The vertex of a cap for a viewer in the direction `toward`, the
    /// cap's centre `from_crown_middle` from the middle of the crown
    /// (trees.wgsl `treeCapPoint`).
    fn cap_point(&self, toward: [f32; 3], mut from_crown_middle: [f32; 3]) -> CapPoint {
        // Face the viewer in the space where the cap is round, then press
        // the result along the trunk.
        let aspect = 1.0 - self.normal[2];
        let toward = normalized([toward[0] * aspect, toward[1] * aspect, toward[2]]);
        from_crown_middle[2] /= aspect;
        // The horizontal plane turned from +z to the view along the shortest arc.
        let bisector = [toward[0], toward[1], toward[2] + 1.0];
        let right = if bisector[2] > 1e-4 {
            let share = toward[0] / bisector[2];
            [1.0 - bisector[0] * share, -bisector[1] * share, -bisector[2] * share]
        } else {
            [1.0, 0.0, 0.0]
        };
        let up = cross(toward, right);
        let rim = [self.normal[0], self.normal[1]];
        let is_middle = rim[0] * rim[0] + rim[1] * rim[1] < 0.25;
        let across = [0, 1, 2].map(|axis| right[axis] * rim[0] + up[axis] * rim[1]);
        let mut offset = if is_middle { toward.map(|part| part * CAP_BULGE) } else { across };
        offset[2] *= aspect;
        let on_ball = if is_middle { toward } else { across };
        let centre = [dot(from_crown_middle, right), dot(from_crown_middle, up)];
        CapPoint {
            offset,
            normal: normalized([0, 1, 2].map(|axis| from_crown_middle[axis] + on_ball[axis])),
            crown_height: (self.shading[0] + on_ball[2] * self.shading[3]).clamp(0.0, 1.0),
            leaf: [(centre[0] + rim[0]) * self.shading[3] * 1.15, (centre[1] + rim[1]) * self.shading[3] * -1.15],
        }
    }

    /// The vertex of a frond from the head of the trunk, for a viewer in the
    /// direction `toward` whose right is `right`, and where it faces
    /// (trees.wgsl `treeFrondPoint`).
    fn frond_point(&self, toward: [f32; 3], right: [f32; 3], sin_turn: f32) -> ([f32; 3], [f32; 3]) {
        let up = cross(toward, right);
        let overhead = smoothstep(0.15, 0.96, toward[2]);
        let side = [self.normal[0] * FROND_SIDE_UNIT[0], self.normal[1] * FROND_SIDE_UNIT[1]];
        let top = [(self.shading[0] * 2.0 - 1.0) * FROND_TOP_UNIT, (self.shading[1] * 2.0 - 1.0) * FROND_TOP_UNIT];
        let mut point = [side[0] + (top[0] - side[0]) * overhead, side[1] + (top[1] - side[1]) * overhead];
        let layer = -self.normal[3];
        let lean = (layer * 14.7 + sin_turn * 4.0).sin();
        point[0] += lean * 0.10 * point[1];
        point[1] += lean * 0.116 * point[0];
        point = point.map(|part| part * (1.0 + 0.083 * lean));
        let (sin_angle, cos_angle) = ((0.155 + (0.67 - 0.155) * overhead) * sin_turn).sin_cos();
        point = [point[0] * cos_angle - point[1] * sin_angle, point[0] * sin_angle + point[1] * cos_angle];
        let ahead = 0.15 + 0.26 * layer;
        let offset = [0, 1, 2].map(|axis| right[axis] * point[0] + up[axis] * point[1] + toward[axis] * ahead);
        let normal = normalized([0, 1, 2].map(|axis| toward[axis] * 0.78 + right[axis] * point[0] * 0.26 + up[axis] * (0.54 + point[1] * 0.34)));
        (offset, normal)
    }
}

/// A cap's vertex stood for a viewer: where it lies from the cap's centre
/// in the cap's radii, where it faces, how far up the crown it is and where
/// on the brush.
struct CapPoint {
    offset: [f32; 3],
    normal: [f32; 3],
    crown_height: f32,
    leaf: [f32; 2],
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalized(vector: [f32; 3]) -> [f32; 3] {
    let length = dot(vector, vector).sqrt().max(1e-12);
    vector.map(|part| part / length)
}

fn smoothstep(low: f32, high: f32, value: f32) -> f32 {
    let share = ((value - low) / (high - low)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// A tree model's near level, as the pictures are drawn from it.
#[derive(Clone)]
pub struct TreeModelPictures {
    vertices: Vec<ModelVertex>,
    indices: Vec<u16>,
    /// The pictures' radius about the trunk: the model's with the margin.
    pub radius_metres: f32,
    pub height_metres: f32,
}

impl TreeModelPictures {
    /// Reads a level of the model file `bytes` by its tables' numbers, `None`
    /// when the level lies outside the file or names a vertex it has not.
    pub fn new(bytes: &[u8], vertex_offset: u32, vertex_count: u32, index_offset: u32, index_count: u32, radius_metres: f32, height_metres: f32) -> Option<TreeModelPictures> {
        let vertex_bytes = bytes.get(vertex_offset as usize..)?.get(..vertex_count as usize * VERTEX_STRIDE)?;
        let index_bytes = bytes.get(index_offset as usize..)?.get(..index_count as usize * INDEX_STRIDE)?;
        let float = |at: &[u8]| f32::from_le_bytes([at[0], at[1], at[2], at[3]]);
        let vertices: Vec<ModelVertex> = vertex_bytes
            .as_chunks::<VERTEX_STRIDE>()
            .0
            .iter()
            .map(|vertex| ModelVertex {
                position: [float(&vertex[0..4]), float(&vertex[4..8]), float(&vertex[8..12])],
                normal: [12, 13, 14, 15].map(|at| (f32::from(vertex[at] as i8) / 127.0).max(-1.0)),
                shading: [16, 17, 18, 19].map(|at| f32::from(vertex[at]) / 255.0),
            })
            .collect();
        let indices: Vec<u16> = index_bytes.as_chunks::<INDEX_STRIDE>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        if !indices.len().is_multiple_of(3) || indices.iter().any(|&index| usize::from(index) >= vertices.len()) {
            return None;
        }
        if !(height_metres > 0.0 && height_metres.is_finite() && radius_metres.is_finite()) {
            return None;
        }
        Some(TreeModelPictures { vertices, indices, radius_metres: radius_metres.max(0.01) * RADIUS_MARGIN, height_metres })
    }

    /// The height of the crown's middle.
    pub fn centre_height_metres(&self) -> f32 {
        self.height_metres * CENTRE_HEIGHT_SHARE
    }

    pub fn shadow_shape(&self, light: [f32; 3]) -> TreeShadowShape {
        TreeShadowShape::new(light, self.radius_metres, self.height_metres)
    }

    /// The kind's uniform (trees.wgsl `TreeKind`) under a shadow.
    pub fn uniform_floats(&self, shadow: &TreeShadowShape) -> [f32; 16] {
        let mut floats = [0.0; 16];
        floats[..3].copy_from_slice(&[self.radius_metres, self.height_metres, self.centre_height_metres()]);
        floats[4..6].copy_from_slice(&[ELEVATION_COUNT as f32, AZIMUTH_COUNT as f32]);
        floats[8..12].copy_from_slice(&shadow.axis);
        floats[12..16].copy_from_slice(&shadow.extent);
        floats
    }

    /// The sprite's pictures: every view of the model, the nearer of two
    /// points of it kept at each texel, the crown painted with `brush`
    /// (none paints nothing).
    pub fn sprite_pictures(&self, brush: Option<&TreeBrush>) -> SpritePictures {
        let side = SIDE as usize;
        let texels = side * side;
        let mut normals = vec![0u8; texels * LAYER_COUNT as usize * NORMALS_CHANNELS];
        let mut shading = vec![0u8; texels * LAYER_COUNT as usize * SHADING_CHANNELS];
        // Facing the camera and no cover, the middle of its part and no trunk.
        for texel in normals.as_chunks_mut::<NORMALS_CHANNELS>().0 {
            *texel = [128, 128, 255, 0];
        }
        for texel in shading.as_chunks_mut::<SHADING_CHANNELS>().0 {
            *texel = [128, 0];
        }
        let (radius, height) = (self.radius_metres, self.height_metres);
        let mut depths = vec![f32::INFINITY; texels];
        let mut corners: Vec<Corner<8>> = Vec::with_capacity(self.vertices.len());
        for elevation_index in 0..ELEVATION_COUNT {
            let elevation = elevation_index as f32 / (ELEVATION_COUNT - 1) as f32 * std::f32::consts::FRAC_PI_2;
            let (sin_elevation, cos_elevation) = elevation.sin_cos();
            let lowest = -radius * sin_elevation;
            let highest = radius * sin_elevation + height * cos_elevation;
            // Towards the picture's camera, which looks along y of the turned
            // model, down by its height over the horizon.
            let toward = [0.0, -cos_elevation, sin_elevation];
            for azimuth_index in 0..AZIMUTH_COUNT {
                let (sin_turn, cos_turn) = (azimuth_index as f32 / AZIMUTH_COUNT as f32 * std::f32::consts::TAU).sin_cos();
                let turned = |x: f32, y: f32| [x * cos_turn - y * sin_turn, x * sin_turn + y * cos_turn];
                corners.clear();
                corners.extend(self.vertices.iter().map(|vertex| {
                    let [x, y] = turned(vertex.position[0], vertex.position[1]);
                    let mut point = [x, y, vertex.position[2]];
                    let [normal_x, normal_y] = turned(vertex.normal[0], vertex.normal[1]);
                    let mut normal = [normal_x, normal_y, vertex.normal[2]];
                    let mut part = [vertex.shading[0], vertex.shading[1]];
                    let mut leaf = [vertex.shading[2], vertex.shading[3]];
                    if vertex.is_branch() {
                        // A picture has no distance to its camera: the branch
                        // takes the least radius its sprite is to show.
                        let widening = (vertex.shading[1] * (255.0 * 0.001) * height - vertex.shading[3]).max(0.0);
                        point = [0, 1, 2].map(|axis| point[axis] + normal[axis] * widening);
                        part[1] = 1.0;
                        leaf = [0.0, 0.0];
                    } else if vertex.is_frond() {
                        let (offset, facing) = vertex.frond_point(toward, [1.0, 0.0, 0.0], sin_turn);
                        point = [0, 1, 2].map(|axis| point[axis] + offset[axis]);
                        normal = facing;
                        part = [vertex.normal[2], 0.0];
                    } else if vertex.is_cap() {
                        let from_middle = vertex.cap_from_crown_middle();
                        let [middle_x, middle_y] = turned(from_middle[0], from_middle[1]);
                        let cap = vertex.cap_point(toward, [middle_x, middle_y, from_middle[2]]);
                        let cap_radius = vertex.shading[2] * CAP_RADIUS_UNIT;
                        point = [0, 1, 2].map(|axis| point[axis] + cap.offset[axis] * cap_radius);
                        normal = cap.normal;
                        part[0] = cap.crown_height;
                        leaf = cap.leaf;
                    }
                    let along = point[1] * sin_elevation + point[2] * cos_elevation;
                    Corner {
                        x: (point[0] / radius + 1.0) * 0.5 * side as f32,
                        y: (1.0 - (along - lowest) / (highest - lowest)) * side as f32,
                        values: [
                            // How far from the camera the point lies.
                            point[1] * cos_elevation - point[2] * sin_elevation,
                            normal[0],
                            normal[1] * sin_elevation + normal[2] * cos_elevation,
                            -(normal[1] * cos_elevation - normal[2] * sin_elevation),
                            part[0],
                            part[1],
                            leaf[0],
                            leaf[1],
                        ],
                    }
                }));
                depths.fill(f32::INFINITY);
                let layer = (elevation_index * AZIMUTH_COUNT + azimuth_index) as usize;
                let layer_normals = &mut normals[layer * texels * NORMALS_CHANNELS..][..texels * NORMALS_CHANNELS];
                let layer_shading = &mut shading[layer * texels * SHADING_CHANNELS..][..texels * SHADING_CHANNELS];
                for triangle in self.indices.as_chunks::<3>().0 {
                    let triangle = [corners[usize::from(triangle[0])], corners[usize::from(triangle[1])], corners[usize::from(triangle[2])]];
                    let level = brush.map_or(0.0, |brush| brush_level(brush, &triangle));
                    rasterize(side, side, &triangle, |texel, [depth, x, y, z, up, trunk, u, v]| {
                        if depth >= depths[texel] {
                            return;
                        }
                        depths[texel] = depth;
                        let length = (x * x + y * y + z * z).sqrt().max(1e-6);
                        let facing = [x, y, z].map(|part| unorm(part / length * 0.5 + 0.5));
                        layer_normals[texel * NORMALS_CHANNELS..][..NORMALS_CHANNELS].copy_from_slice(&[facing[0], facing[1], facing[2], 255]);
                        // Wood with no place on the brush is not painted.
                        let painted = match brush {
                            Some(brush) if !(trunk > 0.5 && u == 0.0) => (up + BRUSH_STRENGTH * (brush.sample([u, v], level) - 0.5)).clamp(0.0, 1.0),
                            _ => up,
                        };
                        layer_shading[texel * SHADING_CHANNELS..][..SHADING_CHANNELS].copy_from_slice(&[unorm(painted), unorm(trunk)]);
                    });
                }
            }
        }
        SpritePictures { normals: with_mips(normals, SIDE, SIDE, LAYER_COUNT, NORMALS_CHANNELS), shading: with_mips(shading, SIDE, SIDE, LAYER_COUNT, SHADING_CHANNELS) }
    }

    /// The shadow's picture under `shape`: one byte a texel, full where the
    /// model's shadow covers the ground.
    pub fn shadow_picture(&self, shape: &TreeShadowShape) -> Vec<u8> {
        let (width, height) = (SHADOW_WIDTH as usize, SHADOW_HEIGHT as usize);
        let mut picture = vec![0u8; width * height];
        let [fall_x, fall_y, slide_x, slide_y] = shape.axis;
        let radius = shape.extent[0];
        let length = 2.0 * radius + shape.extent[1];
        let corners: Vec<Corner<0>> = self
            .vertices
            .iter()
            .map(|vertex| {
                // A cap and a frond turn to the sun, as they do to a camera.
                let mut point = vertex.position;
                if vertex.is_frond() {
                    let (offset, _) = vertex.frond_point(normalized([slide_x, slide_y, 1.0]), [fall_y, -fall_x, 0.0], 0.0);
                    point = [0, 1, 2].map(|axis| point[axis] + offset[axis]);
                } else if vertex.is_cap() {
                    // The rim alone: the middle stays at the cap's centre.
                    let is_rim = vertex.normal[0] * vertex.normal[0] + vertex.normal[1] * vertex.normal[1] >= 0.25;
                    if is_rim {
                        let cap = vertex.cap_point([slide_x, slide_y, 1.0], [0.0; 3]);
                        let cap_radius = vertex.shading[2] * CAP_RADIUS_UNIT;
                        point = [0, 1, 2].map(|axis| point[axis] + cap.offset[axis] * cap_radius);
                    }
                }
                let ground = [point[0] - slide_x * point[2], point[1] - slide_y * point[2]];
                let along = ground[0] * fall_x + ground[1] * fall_y;
                let across = ground[0] * -fall_y + ground[1] * fall_x;
                Corner { x: (across / radius + 1.0) * 0.5 * width as f32, y: (1.0 - (along + radius) / length) * height as f32, values: [] }
            })
            .collect();
        for triangle in self.indices.as_chunks::<3>().0 {
            let triangle = [corners[usize::from(triangle[0])], corners[usize::from(triangle[1])], corners[usize::from(triangle[2])]];
            rasterize(width, height, &triangle, |texel, []| picture[texel] = 255);
        }
        with_mips(picture, SHADOW_WIDTH, SHADOW_HEIGHT, 1, SHADOW_CHANNELS)
    }
}

/// The brush's level a triangle of a picture is painted from: the one whose
/// texels are as wide as the picture's, as a GPU's sampler takes it. The
/// brush's place is the corners' last two values.
fn brush_level(brush: &TreeBrush, triangle: &[Corner<8>; 3]) -> f32 {
    let [a, b, c] = triangle;
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if !area.is_finite() || area.abs() < 1e-12 {
        return 0.0;
    }
    // How far the brush's place moves a texel of the picture across and down, in the brush's texels.
    let step = |value: usize, size: u32| {
        let (ab, ac) = (b.values[value] - a.values[value], c.values[value] - a.values[value]);
        [(ab * (c.y - a.y) - ac * (b.y - a.y)) / area * size as f32, (ac * (b.x - a.x) - ab * (c.x - a.x)) / area * size as f32]
    };
    let (u, v) = (step(6, brush.width()), step(7, brush.height()));
    let widest = (u[0] * u[0] + v[0] * v[0]).max(u[1] * u[1] + v[1] * v[1]).sqrt();
    if widest > 1.0 { widest.log2() } else { 0.0 }
}

fn unorm(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// A triangle's corner in a picture: where it lies, in texels, and what it carries.
#[derive(Clone, Copy)]
struct Corner<const COUNT: usize> {
    x: f32,
    y: f32,
    values: [f32; COUNT],
}

/// Calls `shade` for every texel of a `width` by `height` picture whose
/// centre the triangle covers, with the corners' values blended there. Both
/// windings draw.
fn rasterize<const COUNT: usize>(width: usize, height: usize, triangle: &[Corner<COUNT>; 3], mut shade: impl FnMut(usize, [f32; COUNT])) {
    let [a, b, c] = triangle;
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if !area.is_finite() || area.abs() < 1e-12 {
        return;
    }
    let least = |values: [f32; 3], limit: usize| (values[0].min(values[1]).min(values[2]) - 0.5).floor().clamp(0.0, limit as f32) as usize;
    let most = |values: [f32; 3], limit: usize| ((values[0].max(values[1]).max(values[2]) - 0.5).ceil() + 1.0).clamp(0.0, limit as f32) as usize;
    let (columns, rows) = (least([a.x, b.x, c.x], width)..most([a.x, b.x, c.x], width), least([a.y, b.y, c.y], height)..most([a.y, b.y, c.y], height));
    for row in rows {
        let y = row as f32 + 0.5;
        for column in columns.clone() {
            let x = column as f32 + 0.5;
            // Each corner's share of the point: the area of the triangle the
            // point makes with the other two, over the whole.
            let share_a = ((b.x - x) * (c.y - y) - (b.y - y) * (c.x - x)) / area;
            let share_b = ((c.x - x) * (a.y - y) - (c.y - y) * (a.x - x)) / area;
            let share_c = 1.0 - share_a - share_b;
            if share_a < 0.0 || share_b < 0.0 || share_c < 0.0 {
                continue;
            }
            let mut values = [0.0; COUNT];
            for (index, value) in values.iter_mut().enumerate() {
                *value = a.values[index] * share_a + b.values[index] * share_b + c.values[index] * share_c;
            }
            shade(row * width + column, values);
        }
    }
}

/// `level` followed by its mip levels, each the mean of the two by two
/// texels over it, down to one texel.
fn with_mips(level: Vec<u8>, width: u32, height: u32, layers: u32, channels: usize) -> Vec<u8> {
    let mut all = level;
    let (mut width, mut height) = (width as usize, height as usize);
    let mut start = 0;
    while width > 1 || height > 1 {
        let (next_width, next_height) = ((width / 2).max(1), (height / 2).max(1));
        let level_bytes = width * height * channels * layers as usize;
        let mut next = Vec::with_capacity(next_width * next_height * channels * layers as usize);
        {
            let level = &all[start..start + level_bytes];
            for layer in 0..layers as usize {
                let picture = &level[layer * width * height * channels..][..width * height * channels];
                for row in 0..next_height {
                    let rows = [(row * 2).min(height - 1), (row * 2 + 1).min(height - 1)];
                    for column in 0..next_width {
                        let columns = [(column * 2).min(width - 1), (column * 2 + 1).min(width - 1)];
                        for channel in 0..channels {
                            let sum: u32 = rows.iter().flat_map(|&row| columns.iter().map(move |&column| (row, column))).map(|(row, column)| u32::from(picture[(row * width + column) * channels + channel])).sum();
                            next.push(((sum + 2) / 4) as u8);
                        }
                    }
                }
            }
        }
        start += level_bytes;
        all.extend_from_slice(&next);
        (width, height) = (next_width, next_height);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model of one triangle: a blade standing on the trunk's foot, facing -y.
    fn blade() -> TreeModelPictures {
        let mut bytes = Vec::new();
        for position in [[-1.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 4.0]] {
            for part in position {
                bytes.extend_from_slice(&part.to_le_bytes());
            }
            bytes.extend_from_slice(&[0, (-127i8) as u8, 0, 0]);
            bytes.extend_from_slice(&[255, 0, 0, 0]);
        }
        let indices_at = bytes.len() as u32;
        for index in [0u16, 1, 2] {
            bytes.extend_from_slice(&index.to_le_bytes());
        }
        TreeModelPictures::new(&bytes, 0, 3, indices_at, 3, 1.0, 4.0).expect("a model")
    }

    #[test]
    fn a_level_outside_the_file_is_no_model() {
        assert!(TreeModelPictures::new(&[0; 59], 0, 3, 0, 3, 1.0, 4.0).is_none());
        // An index past the vertices.
        let mut bytes = vec![0u8; 66];
        bytes[60] = 9;
        assert!(TreeModelPictures::new(&bytes, 0, 3, 60, 3, 1.0, 4.0).is_none());
    }

    #[test]
    fn the_textures_carry_every_mip_level() {
        assert_eq!(mip_level_count(64, 64), 7);
        assert_eq!(mip_level_count(64, 128), 8);
        let model = blade();
        let pictures = model.sprite_pictures(None);
        let texels: usize = (0..7).map(|level| (64usize >> level).pow(2)).sum();
        assert_eq!(pictures.normals.len(), texels * LAYER_COUNT as usize * NORMALS_CHANNELS);
        assert_eq!(pictures.shading.len(), texels * LAYER_COUNT as usize * SHADING_CHANNELS);
        let shadow = model.shadow_picture(&model.shadow_shape([0.0, 0.5, 1.0]));
        assert_eq!(shadow.len(), (0..8).map(|level| (64usize >> level).max(1) * (128usize >> level).max(1)).sum::<usize>());
    }

    /// Seen from the horizon and from its front, the blade covers the middle
    /// of the picture from the bottom up, and faces the camera.
    #[test]
    fn the_first_view_is_the_model_from_its_front() {
        let pictures = blade().sprite_pictures(None);
        let texel = |column: usize, row: usize| &pictures.normals[(row * 64 + column) * 4..][..4];
        assert_eq!(texel(32, 60), &[128, 128, 255, 255], "the foot's middle, facing the camera");
        assert_eq!(texel(2, 60)[3], 0, "nothing beside the blade");
        assert_eq!(texel(32, 2)[3], 255, "the tip reaches the top");
        assert_eq!(texel(10, 10)[3], 0, "and is narrow there");
    }

    #[test]
    fn the_shadow_lies_along_the_way_it_falls() {
        let shape = TreeShadowShape::new([0.0, 1.0, 1.0], 1.0, 4.0);
        // The sun in +y: the shadow falls towards -y, as long as the tree is tall.
        assert_eq!(shape.axis, [-0.0, -1.0, 0.0, 1.0]);
        assert_eq!(shape.extent, [1.0, 4.0, 0.0, 0.0]);
        // A sun at the horizon is taken a fifth of the way up.
        assert_eq!(TreeShadowShape::new([0.0, 1.0, 0.0], 1.0, 4.0).extent[1], 20.0);
        // Straight overhead the shadow has no direction of its own.
        assert_eq!(TreeShadowShape::new([0.0, 0.0, 1.0], 1.0, 4.0).axis, [1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn the_uniform_is_the_shape_and_the_shadow() {
        let model = blade();
        let shadow = model.shadow_shape([0.0, 1.0, 1.0]);
        let floats = model.uniform_floats(&shadow);
        assert_eq!(floats[..6], [1.06, 4.0, 2.4, 0.0, 7.0, 4.0]);
        assert_eq!(floats[8..12], shadow.axis);
        assert_eq!(floats[12..16], shadow.extent);
    }
}
