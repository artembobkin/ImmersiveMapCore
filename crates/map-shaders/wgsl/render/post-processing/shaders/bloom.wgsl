// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

// The glow around the bright parts of the world (`postProcessing.bloomEnabled`).
//
// The finished world is read once, into a picture a quarter of its size
// that keeps only what is brighter than the threshold (`bloomPrefilterFragment`).
// That picture is halved twice (`bloomDownFragment`), and the three are
// mixed back from the smallest up (`bloomUpFragment`), each wider blur with
// the narrower one under it. The result is added over the world as it is
// carried onto the screen's picture (`bloomCompositeFragment`, or
// `bloomAddFragment` after FXAA), before the overlay, so the labels stay sharp.
//
// Everything but the first read and the last add runs on pictures of a
// sixteenth of the frame's pixels and less, about a sixth of the frame in
// all: the frame pays one read of itself at a quarter of its size and four
// reads of a small picture a pixel.
// The passes run only when the glow is on, so the shader carries no switch.

struct BloomUniform {
    // The brightness a pixel glows from, by its brightest channel.
    threshold: f32,
    // The share of a wider blur in the mix with the narrower one.
    scatter: f32,
    // How much of the glow is added to the frame.
    intensity: f32,
    padding: f32,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var sourceSampler: sampler;
@group(0) @binding(2) var<uniform> bloom: BloomUniform;
// The blur one step wider than `source`: half its size on the way up, and the finished glow over the world.
@group(0) @binding(3) var wider: texture_2d<f32>;

struct BloomVertexOut {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn bloomVertex(@builtin(vertex_index) vertexIndex: u32) -> BloomVertexOut {
    let positions = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    let clip = positions[vertexIndex];
    var out: BloomVertexOut;
    out.position = vec4f(clip, 0.0, 1.0);
    out.uv = vec2f(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5);
    return out;
}

// What of a colour glows: nothing at the threshold, all of it at full
// brightness, eased in between so a light does not flicker as it crosses.
fn glowing(color: vec3f) -> vec3f {
    let level = max(color.r, max(color.g, color.b));
    let over = clamp((level - bloom.threshold) / max(1.0 - bloom.threshold, 0.0001), 0.0, 1.0);
    return color * (over * over);
}

// The world into a quarter of its size. Four reads, each between four
// pixels, cover the sixteen pixels under a texel with none left out, so a
// lit window one pixel wide is never missed as the camera moves. The
// threshold is taken a read, not of their mean: a window among dark walls
// would average below it.
@fragment
fn bloomPrefilterFragment(in: BloomVertexOut) -> @location(0) vec4f {
    let texel = 1.0 / vec2f(textureDimensions(source));
    let sum = glowing(textureSampleLevel(source, sourceSampler, in.uv + texel * vec2f(-1.0, -1.0), 0.0).rgb) +
              glowing(textureSampleLevel(source, sourceSampler, in.uv + texel * vec2f(1.0, -1.0), 0.0).rgb) +
              glowing(textureSampleLevel(source, sourceSampler, in.uv + texel * vec2f(-1.0, 1.0), 0.0).rgb) +
              glowing(textureSampleLevel(source, sourceSampler, in.uv + texel * vec2f(1.0, 1.0), 0.0).rgb);
    return vec4f(sum * 0.25, 1.0);
}

// A picture into half its size: the middle and the four corners around it
// (the dual filter's way down).
@fragment
fn bloomDownFragment(in: BloomVertexOut) -> @location(0) vec4f {
    let texel = 1.0 / vec2f(textureDimensions(source));
    let sum = textureSampleLevel(source, sourceSampler, in.uv, 0.0).rgb * 4.0 +
              textureSampleLevel(source, sourceSampler, in.uv + texel * vec2f(-1.0, -1.0), 0.0).rgb +
              textureSampleLevel(source, sourceSampler, in.uv + texel * vec2f(1.0, -1.0), 0.0).rgb +
              textureSampleLevel(source, sourceSampler, in.uv + texel * vec2f(-1.0, 1.0), 0.0).rgb +
              textureSampleLevel(source, sourceSampler, in.uv + texel * vec2f(1.0, 1.0), 0.0).rgb;
    return vec4f(sum * 0.125, 1.0);
}

// A picture mixed with the blur one step wider, which is half its size.
// Four reads half a texel apart, each between four texels, weigh the nine
// texels around the point as a smooth bell, so the wider blur comes up
// without the squares of its texels.
fn widerBlur(uv: vec2f) -> vec3f {
    let reach = 0.5 / vec2f(textureDimensions(wider));
    return (textureSampleLevel(wider, sourceSampler, uv + vec2f(-reach.x, -reach.y), 0.0).rgb +
            textureSampleLevel(wider, sourceSampler, uv + vec2f(reach.x, -reach.y), 0.0).rgb +
            textureSampleLevel(wider, sourceSampler, uv + vec2f(-reach.x, reach.y), 0.0).rgb +
            textureSampleLevel(wider, sourceSampler, uv + vec2f(reach.x, reach.y), 0.0).rgb) * 0.25;
}

@fragment
fn bloomUpFragment(in: BloomVertexOut) -> @location(0) vec4f {
    let narrow = textureSampleLevel(source, sourceSampler, in.uv, 0.0).rgb;
    return vec4f(mix(narrow, widerBlur(in.uv), bloom.scatter), 1.0);
}

// The world with the glow over it, onto the screen's picture, in a frame
// without FXAA: `source` is the world as it was drawn and `wider` the
// finished glow, a quarter of its size. One draw with no blending, five
// reads a pixel. The alpha is the world's: with transparent space it is the
// map's coverage, which a glow does not change.
@fragment
fn bloomCompositeFragment(in: BloomVertexOut) -> @location(0) vec4f {
    let world = textureSampleLevel(source, sourceSampler, in.uv, 0.0);
    return vec4f(world.rgb + widerBlur(in.uv) * bloom.intensity, world.a);
}

// The glow over a frame FXAA has carried across, drawn with the blend that
// adds a colour and keeps the alpha. `source` is the finished glow.
@fragment
fn bloomAddFragment(in: BloomVertexOut) -> @location(0) vec4f {
    let reach = 0.5 / vec2f(textureDimensions(source));
    let sum = textureSampleLevel(source, sourceSampler, in.uv + vec2f(-reach.x, -reach.y), 0.0).rgb +
              textureSampleLevel(source, sourceSampler, in.uv + vec2f(reach.x, -reach.y), 0.0).rgb +
              textureSampleLevel(source, sourceSampler, in.uv + vec2f(-reach.x, reach.y), 0.0).rgb +
              textureSampleLevel(source, sourceSampler, in.uv + vec2f(reach.x, reach.y), 0.0).rgb;
    return vec4f(sum * (0.25 * bloom.intensity), 0.0);
}
