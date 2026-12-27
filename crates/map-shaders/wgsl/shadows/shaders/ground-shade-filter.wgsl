// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

// GroundShadeFilter. A pyramid of roof coverage, built only when the
// overhead depth map changes. Each texel holds the fraction of its area
// that blocks the sky nearby (red) and farther away (green). Resolve the
// height response before filtering so a tiny tower stays a tiny caster.
@group(0) @binding(0) var roofs: texture_depth_2d;
@group(0) @binding(1) var roofSampler: sampler;
@group(0) @binding(2) var previousLevel: texture_2d<f32>;
@group(0) @binding(3) var linearSampler: sampler;

override topMeters: f32;
override spanMeters: f32;

struct ShadeVertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn shadeVertex(@builtin(vertex_index) index: u32) -> ShadeVertex {
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return ShadeVertex(vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), uv);
}

// The sine of the elevation to each of the four roofs, averaged over
// their footprints. A shed shades its doorstep, a tower the whole street.
fn coverage(height: vec4f, distance: f32) -> f32 {
    let sine = height * inverseSqrt(height * height + vec4f(distance * distance));
    return dot(sine, vec4f(0.25));
}

@fragment
fn shadeFootprints(in: ShadeVertex) -> @location(0) vec2f {
    let depths = textureGather(roofs, roofSampler, in.uv);
    let height = max(topMeters - depths * spanMeters, vec4f(0.0));
    return vec2f(coverage(height, 5.0), coverage(height, 32.0));
}

// The same 2x2 mean at every level keeps an area at one zoom aligned
// with the corresponding area when the overhead window halves.
@fragment
fn shadeDownsample(in: ShadeVertex) -> @location(0) vec2f {
    return textureSampleLevel(previousLevel, linearSampler, in.uv, 0.0).rg;
}
