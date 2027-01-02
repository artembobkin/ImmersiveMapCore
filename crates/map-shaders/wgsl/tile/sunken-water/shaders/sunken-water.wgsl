// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

// requires: ../../shaders/tile-shading.wgsl ../../../ground-fog/shaders/ground-fog.wgsl ../../../shadows/shaders/shadow.wgsl ../../../shadows/shaders/ground-shadow-receiver.wgsl
// The water below the streets, the walls of its banks, the bridges over it,
// the sides of what floats on it, and their shadows (tile-parse, `sunken_water`). Opaque, in the ground's
// own depth scale (tile.wgsl), so the streets hide what lies under them.

struct Camera {
    matrix: mat4x4f,
    eye: vec3f,
}

// The tile draws' record (tile.wgsl `TileDraw`).
struct TileDraw {
    model: mat4x4f,
    depthOffset: f32,
    depthRankStep: f32,
    // World units a metre down is drawn at.
    unitsPerMetre: f32,
    dashUnitsPerPoint: f32,
}

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(2) var<uniform> groundFog: GroundFog;
@group(0) @binding(9) var<storage, read> palette: array<vec4f>;
@group(1) @binding(0) var<storage, read> draws: array<TileDraw>;

const kDepthStep: f32 = 3.2e-6;
const kRealDepthScale: f32 = 1.0 - 1536.0 * kDepthStep;
// The places of the land and the water in the palette (tile-parse, `sunken_water`).
const kLandColor: u32 = 2u;
const kWaterColor: u32 = 3u;

const kSurfaceWall: u32 = 1u;
const kSurfaceDeckSide: u32 = 2u;
const kSurfaceDeckShadow: u32 = 3u;
const kSurfaceVault: u32 = 4u;
// From here on a building's wall, the rest its colour's place in the palette.
const kSurfaceBuilding: u32 = 16u;

// The stone against the land's colour.
const kStone: vec3f = vec3f(0.80, 0.77, 0.71);
// The coping along a wall's top, in metres, and its stone.
const kCopingMeters: f32 = 0.6;
const kCoping: vec3f = vec3f(0.93, 0.91, 0.87);
// The inside of an arch, which the sky does not reach.
const kVaultShade: f32 = 0.62;
// The wet foot of a wall at full depth, and the metres it takes to dry.
const kFootShade: f32 = 0.3;
const kFootFalloffMeters: f32 = 7.0;

struct VertexIn {
    @location(0) position: vec3f,
    @location(1) surface: f32,
    @location(2) normal: vec2f,
}

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPos: vec3f,
    @location(1) @interpolate(flat) surface: u32,
    @location(2) @interpolate(flat) normal: vec2f,
    @location(3) heightMeters: f32,
}

@vertex
fn sunkenWaterVertex(in: VertexIn, @builtin(instance_index) drawIndex: u32) -> VertexOut {
    let draw = draws[drawIndex];
    let surface = u32(in.surface + 0.5);
    var world = draw.model * vec4f(in.position.xy, 0.0, 1.0);
    world.z += in.position.z * draw.unitsPerMetre;
    var depthRank = 1.0;
    if (surface == kSurfaceDeckShadow) {
        // Cast down onto the water, away from the sun, as far as the caster stands over it (the share in the normal's place). A low sun throws it no farther than three depths.
        let sun = shadow.lightDirection.xyz;
        let drop = -in.position.z * draw.unitsPerMetre;
        world = vec4f(world.xy - sun.xy / max(sun.z, length(sun.xy) / 3.0) * drop * in.normal.x, world.z, 1.0);
        depthRank = 9.0;
    }
    var out: VertexOut;
    out.position = camera.matrix * world;
    out.position.z *= (1.0 - depthRank * kDepthStep) / kRealDepthScale;
    out.worldPos = world.xyz;
    out.surface = surface;
    out.normal = in.normal;
    out.heightMeters = in.position.z;
    return out;
}

@fragment
fn sunkenWaterFragment(in: VertexOut) -> @location(0) vec4f {
    var color: vec3f;
    var light = vec3f(1.0);
    if (in.surface >= kSurfaceBuilding) {
        // The wall above goes on: its shade at the ground (tile-extruded.wgsl), in the same shadow.
        let normal = vec3f(in.normal, 0.0);
        let sun = shadow.lightDirection.xy;
        // At the streets' level, so the wall above goes on with no seam.
        let factor = sampleShadowFactor(shadow, groundShadowMap, groundShadowMapSampler, vec3f(in.worldPos.xy, 0.0), normal);
        let shade = (0.90 + 0.07 * dot(in.normal, sun / max(length(sun), 1e-3))) * (1.0 - kWallShadeLow);
        color = palette[in.surface - kSurfaceBuilding].rgb * mix(1.0, shade, factor);
        light = shadowColorMultiplier(shadow, factor);
    } else if (in.surface == kSurfaceVault) {
        color = palette[kLandColor].rgb * kStone * kVaultShade;
    } else if (in.surface == kSurfaceWall || in.surface == kSurfaceDeckSide) {
        let isCoping = in.surface == kSurfaceWall && in.heightMeters > -kCopingMeters;
        color = palette[kLandColor].rgb * select(kStone, kCoping, isCoping || in.surface == kSurfaceDeckSide);
        // A face turned to the sun is lighter than one turned away.
        color *= 0.9 + 0.1 * dot(in.normal, shadow.lightDirection.xy);
        if (in.surface == kSurfaceWall) {
            color *= 1.0 - kFootShade * saturate(-in.heightMeters / kFootFalloffMeters);
        }
    } else {
        color = palette[kWaterColor].rgb;
        light = tileReliefShadowMultiplier(in.worldPos);
        if (in.surface == kSurfaceDeckShadow) {
            light = shadowColorMultiplier(shadow, 1.0 - shadow.eyeAndStrength.w);
        }
    }
    return vec4f(applyGroundFog(color * light, in.worldPos, groundFog), 1.0);
}
