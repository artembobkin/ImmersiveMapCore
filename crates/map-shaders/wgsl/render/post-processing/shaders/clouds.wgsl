// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

// The clouds of the globe, a port of the Swift engine's Clouds.metal: one
// fullscreen draw over the finished world, under the labels and the pins.
// The pass runs only while the clouds are on and seen (the style file's
// `postProcessing.cloudsEnabled` and `cloudCoverage`), so the shader carries
// no switch. The camera and the sun are in the earth-fixed directions of the
// globe's tiles (globe.wgsl): y the pole axis, z toward longitude 0.
//
// The output is premultiplied, blended over the map and masked by its
// coverage: the colour by the target's alpha and one minus the source's,
// the target's alpha kept.

/// Mirror of the engines' cloud uniform.
struct Clouds {
    /// Clip space to a direction from the eye, earth-fixed: the globe's
    /// rotation times the inverse of the camera's matrix, the eye taken off.
    rays: mat4x4f,
    /// The eye in planet radii, earth-fixed, and how much of the clouds
    /// the frame shows, 0 to 1: they fade as the camera nears the surface
    /// and before the globe unrolls.
    eyeAndVisibility: vec4f,
    /// The globe's light, as in GlobeFrame: the unit direction toward the
    /// sun with the strength, and the night colour with the terminator's
    /// softness.
    lightAndStrength: vec4f,
    nightColorAndSoftness: vec4f,
    /// The cosine and the sine of the drift's angle round the pole axis,
    /// and the coverage, 0 to 1.
    rotationAndCoverage: vec4f,
}

@group(0) @binding(0) var<uniform> clouds: Clouds;
// The cloud cover, a cube of one channel with its mips (map-assets, CLOUD_MASK).
@group(0) @binding(1) var cloudMask: texture_cube<f32>;
@group(0) @binding(2) var cloudSampler: sampler;

/// How high the cloud shell stands over the surface, in planet radii.
const kCloudHeight: f32 = 0.004;

struct CloudVertexOut {
    @builtin(position) position: vec4f,
    @location(0) ray: vec3f,
}

// Unproject the fullscreen triangle once and interpolate its directions.
@vertex
fn cloudVertex(@builtin(vertex_index) vertexIndex: u32) -> CloudVertexOut {
    let corners = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    let clip = corners[vertexIndex];
    var out: CloudVertexOut;
    out.position = vec4f(clip, 0.0, 1.0);
    out.ray = (clouds.rays * vec4f(clip, 1.0, 1.0)).xyz;
    return out;
}

/// The globe's light on a colour, as globeLitColor (globe.wgsl).
fn cloudLitColor(color: vec3f, normal: vec3f) -> vec3f {
    let strength = clouds.lightAndStrength.w;
    if (strength <= 0.0) {
        return color;
    }
    let softness = max(clouds.nightColorAndSoftness.w, 1e-3);
    let day = smoothstep(-softness, softness, dot(normalize(normal), clouds.lightAndStrength.xyz));
    return mix(color, clouds.nightColorAndSoftness.rgb, strength * (1.0 - day));
}

@fragment
fn cloudFragment(in: CloudVertexOut) -> @location(0) vec4f {
    let ray = normalize(in.ray);
    let eye = clouds.eyeAndVisibility.xyz;
    let along = -dot(eye, ray);
    let closest = eye + ray * along;
    // What is left of the planet's radius where the ray passes nearest its
    // centre: nothing past the limb, and behind the eye there is no globe.
    let ground = 1.0 - dot(closest, closest);
    let seen = along > 0.0 && ground > 0.0;
    let depth = max(ground, 0.0);

    // Sample the cloud shell and its faint shadow at different heights.
    let surface = closest - ray * sqrt(depth);
    let top = (closest - ray * sqrt(depth + kCloudHeight * (2.0 + kCloudHeight))) / (1.0 + kCloudHeight);
    let sun = mix(vec3f(-0.25 * top.z, 0.8, 0.25 * top.x), clouds.lightAndStrength.xyz, clouds.lightAndStrength.w);
    var shadowPoint = surface + sun * (kCloudHeight / max(0.45, dot(surface, sun)));

    // Drift east around the polar axis. The cube faces longitude zero at
    // -Z, while the globe's earth-fixed coordinates use +Z.
    let cs = clouds.rotationAndCoverage.xy;
    let rotation = mat2x2f(cs.x, -cs.y, -cs.y, -cs.x);
    var direction = top;
    let turned = rotation * direction.xz;
    direction = vec3f(turned.x, direction.y, turned.y);
    let turnedShadow = rotation * shadowPoint.xz;
    shadowPoint = vec3f(turnedShadow.x, shadowPoint.y, turnedShadow.y);

    // Soften fine streaks slightly and cast a more diffuse shadow. Both are
    // read before the pixel is known to be of the globe: a sample by the
    // screen's derivatives may not stand behind a branch.
    let amount = textureSampleBias(cloudMask, cloudSampler, direction, 0.42).r;
    let shadow = textureSampleBias(cloudMask, cloudSampler, shadowPoint, 1.5).r;
    if (!seen) {
        return vec4f(0.0);
    }
    let coverage = clouds.rotationAndCoverage.z;
    let low = 0.22 * (1.0 - coverage) * (1.0 - coverage);
    let high = mix(1.0, 0.78, coverage);
    let density = smoothstep(low, high, amount);
    let visibility = clouds.eyeAndVisibility.w * smoothstep(0.0, 0.14, ground) * smoothstep(0.015, 0.23, length(top.xz));
    let strength = visibility * coverage * (1.26 - 0.5 * coverage);
    let color = cloudLitColor(vec3f(0.98, 0.995, 1.0), top);
    let shadowColor = cloudLitColor(vec3f(0.20, 0.36, 0.55), top);
    let alpha = strength * density;
    let shade = strength * smoothstep(low, high, shadow) * 0.14 * (1.0 - alpha);
    return vec4f(color * alpha + shadowColor * shade, alpha + shade);
}
