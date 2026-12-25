// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT
// requires: ../../globe/shaders/clip-distances.wgsl ../../shadows/shaders/shadow.wgsl ../../ground-fog/shaders/ground-fog.wgsl ../../tile/shaders/standing-frame.wgsl

// The models of a model tile (ModelTileContents), a port of the Swift
// engine's ModelTile.metal: every model of the tile is merged into one
// vertex buffer and one index buffer, in the tile's own space, with one
// texture array. A vertex says which layer of the array its texture is, so
// the whole tile draws in one call under one matrix, the tile's, with no
// bind between its models.
//
// Tile space is the flat map's: X east, Y north, Z up from the ground. A
// vertex keeps its position as a place in the tile's bounding box, and the
// draw's matrix takes it from there: the box's size and minimum into tile
// space, then a translation and a uniform scale, the ones the map's own
// buildings of the same tile take, so the models lie on the flat map as the
// buildings do. They draw on the flat map only, as the buildings do.
//
// A model is drawn a little nearer in depth than it stands (depthBias, a
// share of its distance from the eye): every vertex moves toward the eye
// along its own ray, which leaves it where it was on the screen and takes
// only its depth forward. The map's own building a model stands in for,
// where a tile did not leave it out, reaches a little out of the model, and
// this is what puts the model over it. The shadow takes a vertex where it
// stands.
//
// A tile of version 7 (CompactTile) has no texture: a vertex carries its
// colour, already shaded, and the light it burns by. It draws by the compact
// entry points, everything else the same.

// The clipped variant: what is below the ground, the plane Z = 0, is not
// drawn. A tile coming up out of the ground (ExtrusionRise) is drawn
// lowered, and the flat ground writes no real depth, so what is still below
// the surface would show through it. Its own pipeline. Where the device has
// `clip-distances` the plane is a clip distance (the height is linear in the
// position, so the rasterizer cuts exactly there) and the draw keeps early
// depth, which a million-triangle tile rising needs. Elsewhere the fragment
// is discarded by the interpolated height, as in Swift.
override kModelTileClipsBelowGround: bool = false;

// One draw, read at the draw's instance index (its firstInstance): the
// tile's stored positions into the flat world (the world pass) or into the
// light's clip space (the casters), and the depth bias.
struct ModelTileDraw {
    model: mat4x4f,
    depthBias: f32,
    padding0: f32,
    padding1: f32,
    padding2: f32,
}

@group(1) @binding(0) var<storage, read> modelTileDraws: array<ModelTileDraw>;
@group(2) @binding(0) var baseColorTextures: texture_2d_array<f32>;
@group(2) @binding(1) var baseColorSampler: sampler;

// How dark it is and which lights burn. The host works the lights out once a
// frame, so the shader only looks its texel's code up. A texel names its
// light by the alpha of the texture, `10 * code + 5` of 255, and 240 and up
// never lights, which every tile baked before the lights is.
const kModelTileLightCount: u32 = 24u;

struct ModelTileLighting {
    // xyz: what a wall's colour is multiplied by, 1 by day. w: above zero
    // when any light burns, so by day no texel's code is read.
    wall: vec4f,
    // Per code, w: 0 for a light that does not burn, 1 for one in the colour
    // of xyz, 2 for one in the texture's own colour multiplied by xyz.
    lights: array<vec4f, 24>,
}

// The fragment's alone: the casters have no group 3.
@group(3) @binding(0) var<uniform> modelTileLighting: ModelTileLighting;

// The 16-byte vertex of a model tile, read through the formats WebGPU has:
// the position as three of four unsigned normalized shorts (the fourth the
// texture's u), the texture coordinate as the middle two of the four from
// byte 4, the normal as two signed normalized bytes and one, the layer.
struct ModelTileVertexIn {
    @location(0) position: vec4f,
    @location(1) shortsFromFour: vec4f,
    @location(2) normalXY: vec2f,
    @location(3) normalZ: f32,
    @location(4) layer: u32,
}

struct ModelTileVertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPosition: vec3f,
    @location(1) worldNormal: vec3f,
    @location(2) uv: vec2f,
    @location(3) @interpolate(flat) layer: u32,
    // The same coordinate inside the triangle, for the light's code: at an
    // edge of a triangle `uv` is taken at the pixel's centre, past the edge,
    // where another code may lie, and a code has no blend to soften it.
    @location(4) @interpolate(perspective, centroid) lightUV: vec2f,
    @builtin(clip_distances) groundClip: array<f32, 1>, // clip-distances
}

struct ModelTileFragmentIn {
    @location(0) worldPosition: vec3f,
    @location(1) worldNormal: vec3f,
    @location(2) uv: vec2f,
    @location(3) @interpolate(flat) layer: u32,
    @location(4) @interpolate(perspective, centroid) lightUV: vec2f,
}

@vertex
fn modelTileVertex(in: ModelTileVertexIn, @builtin(instance_index) drawIndex: u32) -> ModelTileVertexOut {
    let draw = modelTileDraws[drawIndex];
    let worldPosition = draw.model * vec4f(in.position.xyz, 1.0);
    let drawnPosition = worldPosition.xyz + (camera.eye - worldPosition.xyz) * draw.depthBias;
    var out: ModelTileVertexOut;
    out.position = camera.matrix * vec4f(drawnPosition, 1.0);
    out.worldPosition = worldPosition.xyz;
    // The normal is in tile space already, apart from the position's box,
    // and a translation and a uniform scale leave a direction as it is.
    out.worldNormal = vec3f(in.normalXY, in.normalZ);
    // V down: the origin is the top left of the image, as WebGPU samples.
    out.uv = in.shortsFromFour.yz;
    out.lightUV = out.uv;
    out.layer = in.layer;
    out.groundClip[0] = select(1.0, worldPosition.z, kModelTileClipsBelowGround); // clip-distances
    return out;
}

// The 12-byte vertex of a tile of version 7: the position as the first
// three of four unsigned normalized shorts, the normal as two signed
// normalized bytes on the octahedron, the colour and the light as four
// unsigned normalized bytes.
struct CompactModelTileVertexIn {
    @location(0) position: vec4f,
    @location(1) normal: vec2f,
    @location(2) colorAndLight: vec4f,
}

struct CompactModelTileVertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPosition: vec3f,
    @location(1) worldNormal: vec3f,
    @location(2) color: vec3f,
    // The corners of a triangle are of one light.
    @location(3) @interpolate(flat) light: u32,
    @builtin(clip_distances) groundClip: array<f32, 1>, // clip-distances
}

struct CompactModelTileFragmentIn {
    @location(0) worldPosition: vec3f,
    @location(1) worldNormal: vec3f,
    @location(2) color: vec3f,
    @location(3) @interpolate(flat) light: u32,
}

// A direction out of its place on the octahedron |x| + |y| + |z| = 1 seen
// from above, whose lower half is folded out over the corners. Not of unit
// length: the fragment normalizes it.
fn octahedralNormal(stored: vec2f) -> vec3f {
    let z = 1.0 - abs(stored.x) - abs(stored.y);
    let fold = max(-z, 0.0);
    return vec3f(stored + select(vec2f(fold), vec2f(-fold), stored >= vec2f(0.0)), z);
}

@vertex
fn compactModelTileVertex(in: CompactModelTileVertexIn, @builtin(instance_index) drawIndex: u32) -> CompactModelTileVertexOut {
    let draw = modelTileDraws[drawIndex];
    let worldPosition = draw.model * vec4f(in.position.xyz, 1.0);
    let drawnPosition = worldPosition.xyz + (camera.eye - worldPosition.xyz) * draw.depthBias;
    var out: CompactModelTileVertexOut;
    out.position = camera.matrix * vec4f(drawnPosition, 1.0);
    out.worldPosition = worldPosition.xyz;
    out.worldNormal = normalize(octahedralNormal(in.normal));
    out.color = in.colorAndLight.rgb;
    out.light = u32(round(in.colorAndLight.a * 255.0));
    out.groundClip[0] = select(1.0, worldPosition.z, kModelTileClipsBelowGround); // clip-distances
    return out;
}

// The casters: the record's matrix is the light's projection-view times the
// tile's, and a caster nearer than the fitted near plane is pancaked onto
// it (the Metal depth clamp).
@vertex
fn modelTileShadowVertex(@location(0) position: vec4f, @builtin(instance_index) drawIndex: u32) -> @builtin(position) vec4f {
    let clip = modelTileDraws[drawIndex].model * vec4f(position.xyz, 1.0);
    return vec4f(clip.xy, clamp(clip.z, 0.0, clip.w), clip.w);
}

// The light of a code, unlit for one past the lights.
fn lightOfCode(code: u32) -> vec4f {
    if (code >= kModelTileLightCount) { return vec4f(0.0); }
    return modelTileLighting.lights[code];
}

// The light a texel names, unlit for none. The code is read from the finest
// mip level with no filter: a blend of two codes is a third one, so a
// filtered read would light the windows of a far model in strange colours.
fn modelTileLight(uv: vec2f, layer: u32) -> vec4f {
    let size = vec2f(textureDimensions(baseColorTextures));
    let texel = vec2u(clamp(uv * size, vec2f(0.0), size - 1.0));
    let alpha = textureLoad(baseColorTextures, texel, layer, 0).a;
    return lightOfCode(u32(floor(alpha * 255.0 / 10.0)));
}

// How bright a face is by how it is turned, before any shadow: an even light
// from all around, more on what faces the sun and a little more on what
// faces up, so a roof, a wall in the sun and a wall beside it are three
// tones and a round form reads as round. The numbers are the ones the
// models are made under, the light of the landmarks editor's own viewer,
// whose palettes are tuned to it. A roof under the default sun comes out
// at about 1, as the roof of the map's own building beside it does.
const kModelLightAmbient: f32 = 0.74;
const kModelLightSun: f32 = 0.26;
const kModelLightUp: f32 = 0.05;

fn modelTileFaceLight(normal: vec3f, lightDirection: vec3f) -> f32 {
    return kModelLightAmbient + kModelLightSun * max(dot(normal, lightDirection), 0.0) + kModelLightUp * normal.z;
}

// The colour takes the face's light, and darkens where the shadow map says
// the sun is occluded. The channel values are sampled raw, with no sRGB
// decode, as every model texture is.
//
// Toward the night the walls darken by the frame's factor, and a texel whose
// light burns shows the light in its place, darkened by neither the shadow
// nor the night. The fog veils both.
@fragment
fn modelTileFragment(in: ModelTileFragmentIn) -> @location(0) vec4f {
    // Sampled before the discard, in uniform control flow.
    let base = textureSample(baseColorTextures, baseColorSampler, in.uv, in.layer);
    if (kModelTileClipsBelowGround && in.worldPosition.z < 0.0) { discard; } // no-clip-distances
    let normal = normalize(in.worldNormal);
    let shadowFactor = sampleShadowFactor(shadow, shadowMap, shadowSampler, in.worldPosition, normal);
    let faceLight = modelTileFaceLight(normal, shadow.lightDirection.xyz);
    var color = base.rgb * faceLight * shadowColorMultiplier(shadow, shadowFactor) * modelTileLighting.wall.xyz;
    if (modelTileLighting.wall.w > 0.0) {
        let light = modelTileLight(in.lightUV, in.layer);
        if (light.w > 0.0) {
            color = select(light.xyz, base.rgb * light.xyz, light.w > 1.5);
        }
    }
    return vec4f(applyGroundFog(color, in.worldPosition, buildingFog), 1.0);
}

// The same for a tile of version 7, its colour and light the vertices'.
@fragment
fn compactModelTileFragment(in: CompactModelTileFragmentIn) -> @location(0) vec4f {
    if (kModelTileClipsBelowGround && in.worldPosition.z < 0.0) { discard; } // no-clip-distances
    let normal = normalize(in.worldNormal);
    let shadowFactor = sampleShadowFactor(shadow, shadowMap, shadowSampler, in.worldPosition, normal);
    let faceLight = modelTileFaceLight(normal, shadow.lightDirection.xyz);
    var color = in.color * faceLight * shadowColorMultiplier(shadow, shadowFactor) * modelTileLighting.wall.xyz;
    if (modelTileLighting.wall.w > 0.0) {
        let light = lightOfCode(in.light);
        if (light.w > 0.0) {
            color = select(light.xyz, in.color * light.xyz, light.w > 1.5);
        }
    }
    return vec4f(applyGroundFog(color, in.worldPosition, buildingFog), 1.0);
}
