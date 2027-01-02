// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT
// requires: ../../../shadows/shaders/shadow.wgsl ../../../ground-fog/shaders/ground-fog.wgsl ../../shaders/standing-frame.wgsl

// The street lamps and the light each throws on the ground.

// A tile's lamps (`StreetLampRenderSubsystem`), a dynamic offset a draw.
struct LampTile {
    // The tile's corner in the world, the world units of a tile unit and of a model's metre.
    origin: vec2f,
    unit: f32,
    metre: f32,
    // The way to the sun, and how lit the lamps are, 0 to 1.
    sunAndLit: vec4f,
    // The pixels a world unit takes at a distance of one, how much of the
    // lantern the glow takes, the radius of the light on the ground in
    // world units and how strong it is.
    focal: f32,
    glow: f32,
    poolRadius: f32,
    poolStrength: f32,
    // How dark it is, 0 to 1.
    darkness: f32,
    // How far the light reaches on what stands, in world units.
    reach: f32,
    // Where the shadow of a point a metre up falls, in metres.
    fall: vec2f,
}

@group(1) @binding(0) var<uniform> lamps: LampTile;

// The narrowest half of a post on the screen, in pixels, and the most it is widened by.
const kLeastHalfWidth: f32 = 0.6;
const kMostWidening: f32 = 5.0;
/// Across two bars side by side, in the model's metres.
const kBarWidth: f32 = 0.09;

struct LampVertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPosition: vec3f,
    @location(1) normal: vec3f,
    // The height in the model's metres.
    @location(2) height: f32,
    @location(3) @interpolate(flat) glass: f32,
}

@vertex
fn streetLampVertex(@location(0) position: vec3f, @location(1) normal: vec3f, @location(2) glass: f32, @location(3) place: vec2u) -> LampVertexOut {
    let foot = vec3f(lamps.origin + vec2f(place) * lamps.unit, 0.0);
    let depth = (camera.matrix * vec4f(foot, 1.0)).w;
    // A post is thinner than a pixel from most places: it keeps a pixel.
    let halfWidth = length(position.xy) * lamps.metre * lamps.focal / max(depth, 1e-9);
    let widening = clamp(kLeastHalfWidth / max(halfWidth, 1e-4), 1.0, kMostWidening);
    let world = foot + vec3f(position.xy * widening, position.z) * lamps.metre;
    var out: LampVertexOut;
    out.position = camera.matrix * vec4f(world, 1.0);
    out.worldPosition = world;
    out.normal = normal;
    out.height = position.z;
    // A bar thinner than a pixel is glass, or the lantern is in tatters.
    let isBarSeen = kBarWidth * lamps.metre * lamps.focal / max(depth, 1e-9) > 1.0;
    out.glass = select(glass, select(1.0, 0.0, isBarSeen), glass == 0.5);
    return out;
}

@fragment
fn streetLampFragment(in: LampVertexOut) -> @location(0) vec4f {
    let normal = normalize(in.normal);
    let sun = max(dot(normal, lamps.sunAndLit.xyz), 0.0);
    let shade = 0.66 + 0.34 * sun + 0.08 * max(normal.z, 0.0);
    let lit = lamps.sunAndLit.w;
    let day = select(vec3f(0.29, 0.30, 0.33), vec3f(0.84, 0.86, 0.85), in.glass > 0.5);
    var color = day * shade * mix(1.0, 0.6, lamps.darkness);
    var glow = 0.0;
    if (in.glass > 0.5) {
        // Brightest at the middle of the lantern.
        let middle = 1.0 - saturate(abs(in.height - 4.7) / 0.85);
        color = mix(color, mix(kLampLight, vec3f(1.0, 0.95, 0.80), middle), lit);
        glow = lamps.glow * lit;
    } else {
        // The lantern's own light down the post.
        let near = saturate(1.0 - (4.2 - in.height) / 2.4) * f32(in.height < 4.2);
        color += kLampLight * (0.22 * near * near * lit);
    }
    return vec4f(applyGroundFog(color, in.worldPosition, buildingFog), 1.0 - glow);
}

struct LampPoolVertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPosition: vec3f,
    @location(1) place: vec2f,
}

@vertex
fn streetLampPoolVertex(@builtin(vertex_index) vertex: u32, @location(3) place: vec2u) -> LampPoolVertexOut {
    let corner = vec2f(f32(vertex & 1u), f32(vertex >> 1u)) * 2.0 - 1.0;
    let world = vec3f(lamps.origin + vec2f(place) * lamps.unit + corner * lamps.poolRadius, 0.0);
    var out: LampPoolVertexOut;
    out.position = camera.matrix * vec4f(world, 1.0);
    out.worldPosition = world;
    out.place = corner;
    return out;
}

// Screened over the ground, so a row of lamps never burns it out.
@fragment
fn streetLampPoolFragment(in: LampPoolVertexOut) -> @location(0) vec4f {
    let edge = saturate(1.0 - dot(in.place, in.place));
    let clear = 1.0 - groundFogAmount(in.worldPosition, buildingFog);
    return vec4f(kLampLight * vec3f(1.0, 0.92, 0.80) * (lamps.poolStrength * lamps.sunAndLit.w * edge * edge * clear), 0.0);
}

// The map of the light on what stands beside the lamps (`lampLightOn`), seen from above.
struct LampReachVertexOut {
    @builtin(position) position: vec4f,
    @location(0) place: vec2f,
}

@vertex
fn streetLampReachVertex(@builtin(vertex_index) vertex: u32, @location(3) place: vec2u) -> LampReachVertexOut {
    let corner = vec2f(f32(vertex & 1u), f32(vertex >> 1u)) * 2.0 - 1.0;
    let uv = (lamps.origin + vec2f(place) * lamps.unit + corner * lamps.reach - lampLight.window.xy) * lampLight.window.z;
    var out: LampReachVertexOut;
    out.position = vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    out.place = corner;
    return out;
}

@fragment
fn streetLampReachFragment(in: LampReachVertexOut) -> @location(0) vec4f {
    let edge = saturate(1.0 - dot(in.place, in.place));
    return vec4f(-in.place, 1.0, 0.0) * (edge * edge);
}

// A lamp's shadow on the ground, in the ground shadow mask: the model's
// outline laid along the sun's rays, by the shapes it is made of.
const kShadowHalfWidth: f32 = 1.1;

struct LampShadowVertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPoint: vec2f,
    // Across the shadow and along it from the foot, in the model's metres.
    @location(1) place: vec2f,
}

@vertex
fn streetLampShadowVertex(@builtin(vertex_index) vertex: u32, @location(3) place: vec2u) -> LampShadowVertexOut {
    let slope = length(lamps.fall);
    let along = select(vec2f(0.0, 1.0), lamps.fall / max(slope, 1e-4), slope > 1e-4);
    let local = vec2f(mix(-kShadowHalfWidth, kShadowHalfWidth, f32(vertex & 1u)), mix(-kShadowHalfWidth, 6.2 * slope + kShadowHalfWidth, f32(vertex >> 1u)));
    let point = lamps.origin + vec2f(place) * lamps.unit + (along * local.y + vec2f(-along.y, along.x) * local.x) * lamps.metre;
    var out: LampShadowVertexOut;
    out.position = camera.matrix * vec4f(point, 0.0, 1.0);
    out.worldPoint = point;
    out.place = local;
    return out;
}

// The pipeline keeps the darker of it and what the mask has.
@fragment
fn streetLampShadowFragment(in: LampShadowVertexOut) -> @location(0) vec4f {
    let slope = length(lamps.fall);
    let pixel = max(fwidth(in.place.x), 1e-5);
    let foot = length(in.place) - 0.6;
    let lantern = length(in.place - vec2f(0.0, 4.65 * slope)) - 0.68;
    let lid = length(in.place - vec2f(0.0, 5.3 * slope)) - 0.9;
    let round = min(foot, min(lantern, lid));
    let roundCover = saturate(0.5 - round / max(fwidth(round), 1e-5));
    // The post, no darker than the share of a pixel it covers.
    let half = 0.2;
    let isAlong = f32(in.place.y > 0.0 && in.place.y < 5.3 * slope);
    let postCover = saturate(0.5 + (half - abs(in.place.x)) / pixel) * min(1.0, 2.0 * half / pixel) * isAlong;
    let seen = 1.0 - smoothstep(0.8, 2.0, pixel);
    let cover = max(roundCover, postCover) * seen * (1.0 - lamps.sunAndLit.w);
    return vec4f(1.0 - cover * shadow.eyeAndStrength.w * shadowCascadeBlend(shadow, in.worldPoint).y, 0.0, 0.0, 1.0);
}
