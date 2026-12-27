// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT
// requires: shadow.wgsl

// The ground shadow mask, a port of the Swift engine's GroundShadowMask.metal:
// the shadow factor of the flat ground plane (z = 0), one value per mask
// pixel in its red, written once a frame by one fullscreen triangle, and in
// its green what the ground keeps of its light next to what stands on it
// (the ground shade below). Every ground layer
// of the flat map lies on that plane, so its shadow is a function of the
// pixel alone, and the ground fragments read it with one bilinear tap
// instead of each sampling the cascades again (tile.wgsl, tile-raster.wgsl).
// The buildings and the trees keep sampling the cascades: their surfaces are
// not the plane.

// Mirrored by GroundShadowMaskUniformLayout (shadows/ground-shadow-mask.ts).
struct GroundShadowMaskUniform {
    // The camera's projection-view inverted: NDC back to world space.
    inverseProjectionView: mat4x4f,
    // The mask's size in pixels.
    viewportSize: vec2f,
    // World units per metre on the ground at the frame's centre.
    unitsPerMeter: f32,
    // The share of the soft shadow in the mask (`ShadowSettings.groundSoftness`):
    // 0 is the windows' plain compare.
    softness: f32,
    // The ground shade's window: the world place of its middle, 1 over its
    // side in world units, and the shade's strength
    // (`ShadowSettings.groundShadeStrength`), 0 for no shade.
    shadeWindow: vec4f,
    // Three fractional mip levels of roof coverage, then the inverse fade radius.
    shadeFilter: vec4f,
    // How much the band at the wall, the close one and the wide one each
    // weigh (`ShadowSettings.groundShadeContact`, `groundShadeClose`,
    // `groundShadeWide`).
    shadeWeights: vec4f,
}

@group(0) @binding(0) var<uniform> mask: GroundShadowMaskUniform;
@group(0) @binding(1) var<uniform> shadow: Shadow;
@group(0) @binding(2) var shadowMap: texture_depth_2d_array;
@group(0) @binding(3) var shadowSampler: sampler_comparison;
// Reads the map's depths themselves, nearest: the soft shadow weighs them.
@group(0) @binding(4) var shadowDepthSampler: sampler;
// GroundShadeFilter integrates the roofs once per change of the heights.
@group(0) @binding(5) var shadeCoverage: texture_2d<f32>;
@group(0) @binding(6) var shadeSampler: sampler;

// The soft shadow of the ground near the eye. A caster far above the ground
// leaves a paler shadow than one standing on it, a distant one of any height
// a share of the full one, and the lit ground at a wall's foot takes a soft
// contact shade.
//
// How far over the ground a caster weighs half, in metres.
const kGroundCasterHalfMeters: f32 = 116.0;
// What a shadow keeps under a caster far overhead, and in the far window.
const kGroundHighCasterShade: f32 = 0.22;
const kGroundDistantShade: f32 = 0.60;
// The contact shade at a wall's foot: a close band and a wide one, each
// looked for at a height over the ground and within a range of depth, in
// metres, and its share of a full shadow.
const kGroundCloseHeightMeters: f32 = 5.0;
const kGroundCloseRangeMeters: f32 = 6.0;
const kGroundCloseShade: f32 = 0.40;
const kGroundWideHeightMeters: f32 = 13.0;
const kGroundWideRangeMeters: f32 = 15.0;
const kGroundWideShade: f32 = 0.44;

// The four depths around a place of the near window, in rows, left to
// right. Gathered at the centre of the footprint, so the gather and the
// fract choose the same cell.
fn groundDepths(texel: vec2f) -> vec4f {
    let center = (floor(texel) + 1.0) * shadow.near.texelSizeUV;
    return textureGather(shadowMap, shadowDepthSampler, center, kShadowNearSlice).wzxy;
}

fn groundBilinear(values: vec4f, texel: vec2f) -> f32 {
    let w = fract(texel);
    return mix(mix(values.x, values.y, w.x), mix(values.z, values.w, w.x), w.y);
}

// How much of a shadow the casters over a place leave: the far ones weigh
// less, each before the interpolation, so a texel of sky never turns a wall
// nearby into a distant one.
fn groundLocalShade(uvz: vec3f, depthPerMeter: f32) -> f32 {
    let texel = uvz.xy / shadow.near.texelSizeUV - 0.5;
    let gap = uvz.z - shadow.near.depthBias - groundDepths(texel);
    let d = gap / (kGroundCasterHalfMeters * depthPerMeter);
    let weight = select(vec4f(0.0), 1.0 / (1.0 + d * d), gap > vec4f(0.0));
    return groundBilinear(weight, texel);
}

// At a point a little over lit pavement the map often holds the wall right
// behind it: the foot of the wall takes a soft contact shade.
fn groundWallProximity(uvz: vec3f, range: f32) -> f32 {
    if (!shadowWindowContains(shadow.near, uvz)) { return 0.0; }
    let texel = uvz.xy / shadow.near.texelSizeUV - 0.5;
    let depth = groundDepths(texel);
    let gap = (depth - uvz.z) / range;
    let falloff = 1.0 - saturate(gap);
    let shade = select(falloff * falloff * smoothstep(vec4f(-0.6), vec4f(-0.08), gap), vec4f(0.0), depth >= vec4f(1.0));
    return groundBilinear(shade, texel);
}

// The ground's visibility at a place: the windows' compare, and by the
// mask's softness the soft shadow in its place.
fn groundVisibility(world: vec3f, blend: vec3f) -> f32 {
    let visible = shadowMapVisibility(shadow, shadowMap, shadowSampler, world, vec3f(0.0), blend, false);
    if (mask.softness <= 0.0 || mask.unitsPerMeter <= 0.0) { return visible; }
    let shade = 1.0 - visible;
    let distant = kGroundDistantShade * shade;
    let m = shadow.near.worldToShadowTexture;
    let start = (m * vec4f(world, 1.0)).xyz;
    var soft = 1.0 - distant;
    if (blend.x > 0.0 && shadowWindowContains(shadow.near, start)) {
        // The depth row of the orthographic window is its depth per world
        // unit, whatever its angle to the sun the materials are lit by.
        let depthPerMeter = length(vec3f(m[0].z, m[1].z, m[2].z)) * mask.unitsPerMeter;
        var nearShade = 0.0;
        if (shade > 0.0) {
            nearShade = shade * mix(kGroundHighCasterShade, 1.0, groundLocalShade(start, depthPerMeter));
        }
        if (visible > 0.0) {
            let up = m[2].xyz * mask.unitsPerMeter;
            let close = groundWallProximity(start + kGroundCloseHeightMeters * up, kGroundCloseRangeMeters * depthPerMeter);
            let wide = groundWallProximity(start + kGroundWideHeightMeters * up, kGroundWideRangeMeters * depthPerMeter);
            nearShade += visible * (kGroundCloseShade * close + kGroundWideShade * wide);
        }
        soft = 1.0 - mix(distant, nearShade, blend.x);
    }
    return mix(visible, soft, saturate(mask.softness));
}

// Read the area covered by nearby and distant roofs at the same ground
// point. A small building then casts one continuous shade, even when the
// reach is much larger than its footprint.
fn groundShade(world: vec2f) -> f32 {
    let strength = mask.shadeWindow.w;
    if (strength <= 0.0) { return 0.0; }
    let place = (world - mask.shadeWindow.xy) * mask.shadeWindow.z;
    // Keep the fade centred on the view when the window snaps or halves.
    let edge = length(world) * mask.shadeFilter.w;
    if (edge >= 1.0) { return 0.0; }
    let uv = vec2f(0.5 + place.x, 0.5 - place.y);
    let contact = textureSampleLevel(shadeCoverage, shadeSampler, uv, mask.shadeFilter.x).r;
    let close = textureSampleLevel(shadeCoverage, shadeSampler, uv, mask.shadeFilter.y).r;
    let wide = textureSampleLevel(shadeCoverage, shadeSampler, uv, mask.shadeFilter.z).g;
    // Leave some sky visible even in a street enclosed on all sides.
    let shade = 1.0 - exp2(-dot(mask.shadeWeights.xyz, vec3f(contact, close, wide)));
    return strength * shade * (1.0 - smoothstep(0.75, 1.0, edge));
}

// The shadow factor of the ground at a place: 1 - (1 - mapVisibility) *
// strength * fade.
fn groundShadowFactor(worldPosition: vec3f) -> f32 {
    let strength = shadow.eyeAndStrength.w;
    if (strength <= 0.0) {
        return 1.0;
    }
    let blend = shadowCascadeBlend(shadow, worldPosition.xy);
    if (blend.y <= 0.0) {
        return 1.0;
    }
    let mapVisibility = groundVisibility(worldPosition, blend);
    return 1.0 - (1.0 - mapVisibility) * strength * blend.y;
}

@vertex
fn groundShadowMaskVertex(@builtin(vertex_index) vertexIndex: u32) -> @builtin(position) vec4f {
    let positions = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    return vec4f(positions[vertexIndex], 0.0, 1.0);
}

// The pixel's view ray meets the ground plane and the windows are sampled
// there. The plane faces up, so there is no normal handling, and nothing
// takes a derivative, so the early returns are free.
@fragment
fn groundShadowMaskFragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let ndc = vec2f(2.0 * position.x / mask.viewportSize.x - 1.0, 1.0 - 2.0 * position.y / mask.viewportSize.y);
    let nearPoint = mask.inverseProjectionView * vec4f(ndc, 0.0, 1.0);
    let farPoint = mask.inverseProjectionView * vec4f(ndc, 1.0, 1.0);
    let rayStart = nearPoint.xyz / nearPoint.w;
    let rayDirection = farPoint.xyz / farPoint.w - rayStart;
    if (abs(rayDirection.z) <= 1e-12) {
        return vec4f(1.0);
    }
    let t = -rayStart.z / rayDirection.z;
    if (t < 0.0 || t > 1.0) {
        return vec4f(1.0);
    }
    let worldPosition = vec3f((rayStart + rayDirection * t).xy, 0.0);
    return vec4f(groundShadowFactor(worldPosition), 1.0 - groundShade(worldPosition.xy), 1.0, 1.0);
}
