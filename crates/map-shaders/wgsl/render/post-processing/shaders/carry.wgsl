// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

// The draw that carries a picture across as it is, a port of the Swift
// engine's PostProcessing.metal: for a frame in which no effect rewrites
// the picture, so the finished world still has to reach the frame's target,
// and for the picture a moving effect is drawn over while the scene rests
// (the cached world, and the cached overlay over the effect).

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var sourceSampler: sampler;

struct CarryVertexOut {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn carryVertex(@builtin(vertex_index) vertexIndex: u32) -> CarryVertexOut {
    let positions = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    let clip = positions[vertexIndex];
    var out: CarryVertexOut;
    out.position = vec4f(clip, 0.0, 1.0);
    out.uv = vec2f(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5);
    return out;
}

// The picture as it is, texel for pixel: the source and the target are of
// one size, and the sampler reads the nearest texel. The alpha goes with
// it: with transparent space it is the map's coverage.
@fragment
fn carryFragment(in: CarryVertexOut) -> @location(0) vec4f {
    return textureSampleLevel(source, sourceSampler, in.uv, 0.0);
}
