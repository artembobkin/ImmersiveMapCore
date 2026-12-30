// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

// Rain and snow, a port of the Swift engine's Weather.metal: one instanced
// strip draw over the finished world, under the labels and the pins.
// Instance zero covers the whole frame with the sky's tint, and every other
// instance is the footprint of one drop or flake. The draw is planned only
// while it rains or snows and the frame shows it, so the shader carries no
// switch.
//
// The output is premultiplied, blended over the map and masked by its
// coverage: the colour by the target's alpha and one minus the source's,
// the target's alpha kept, so transparent space stays transparent.

/// Mirror of the engines' weather uniform. Gravity, the wind and the
/// camera's offset are in the same coordinates: x and y in points before
/// the perspective division, z in clip w.
struct Weather {
    /// The way down, and how far the view is tilted from straight down, 0 to 1.
    downAndTilt: vec4f,
    /// The way east, xyz.
    east: vec4f,
    /// How far the camera has carried the field, and the field's near face in clip w.
    offsetAndNear: vec4f,
    /// One over the field's size, xyz.
    inverseField: vec4f,
    /// The frame's size in points, y down, the pixels a point, and the
    /// phase of the loop, 0 to 1.
    sizeScaleAndPhase: vec4f,
    /// The intensity, the wind, the visibility, and 1 for snow or 0 for rain.
    intensityWindVisibilityAndSnow: vec4f,
    /// The margin round the frame in points, and the loop's length in seconds.
    marginAndLoop: vec4f,
}

@group(0) @binding(0) var<uniform> weather: Weather;

const kWeatherRainSky: u32 = 0u;
const kWeatherSnowSky: u32 = 1u;
const kWeatherDrop: u32 = 2u;
const kWeatherFlake: u32 = 3u;

struct WeatherVertexOut {
    @builtin(position) position: vec4f,
    @location(0) local: vec2f,
    @location(1) @interpolate(flat) opacity: f32,
    @location(2) @interpolate(flat) focus: f32,
    @location(3) @interpolate(flat) streak: f32,
    @location(4) @interpolate(flat) kind: u32,
}

// Positions, speeds and starting phases are stable across camera changes.
fn weatherRandom(seed: u32) -> f32 {
    let state = seed * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return f32((word >> 22u) ^ word) * (1.0 / 4294967296.0);
}

@vertex
fn weatherVertex(@builtin(vertex_index) vertexIndex: u32, @builtin(instance_index) instance: u32) -> WeatherVertexOut {
    let corner = vec2f(f32(vertexIndex & 1u), f32(vertexIndex >> 1u)) * 2.0 - 1.0;
    var out: WeatherVertexOut;
    out.local = corner;
    out.opacity = 0.0;
    out.focus = 0.0;
    out.streak = 0.0;
    out.kind = kWeatherRainSky;
    let tilt = weather.downAndTilt.w;
    let snow = weather.intensityWindVisibilityAndSnow.w != 0.0;
    let size = weather.sizeScaleAndPhase.xy;
    let pixelsPerPoint = weather.sizeScaleAndPhase.z;
    let intensity = weather.intensityWindVisibilityAndSnow.x;
    let visibility = weather.intensityWindVisibilityAndSnow.z;
    let margin = weather.marginAndLoop.x;
    let loopSeconds = weather.marginAndLoop.y;
    let east = weather.east.xyz;
    if (instance == 0u) {
        out.position = vec4f(corner.x, -corner.y, 0.0, 1.0);
        out.local.y *= tilt;
        out.kind = select(kWeatherRainSky, kWeatherSnowSky, snow);
        out.opacity = intensity * visibility;
        return out;
    }

    let seed = instance * 8u;
    let speed = select(mix(345.0, 610.0, weatherRandom(seed)), mix(22.0, 54.0, weatherRandom(seed)), snow);
    let trips = max(1.0, round(loopSeconds * speed / size.y));
    let travel = weather.sizeScaleAndPhase.w * trips + weatherRandom(seed + 2u);
    let trip = floor(travel);
    let age = fract(travel);
    let distance = (age - 0.5) * size.y;
    let birth = seed + 0x9e3779b9u * u32(select(trip, 0.0, trip >= trips));
    let start = vec3f(weatherRandom(birth + 1u), weatherRandom(birth + 3u), weatherRandom(birth + 6u));
    let wind = weather.intensityWindVisibilityAndSnow.y * select(mix(0.21, 0.32, weatherRandom(seed + 5u)), 0.78, snow);
    let velocity = weather.downAndTilt.xyz + wind * east;
    // Translate before dividing by depth so nearby particles pass faster.
    var displacement = velocity * distance + weather.offsetAndNear.xyz;
    var angle = 0.0;
    if (snow) {
        angle = distance * mix(0.022, 0.055, weatherRandom(seed + 5u)) + f32(seed % 59u);
        displacement += east * (sin(angle) * mix(4.0, 12.0, weatherRandom(seed + 7u)));
    }

    // A box around the view frustum, in homogeneous coordinates. Movement
    // along the line of sight changes depth before the perspective divide.
    // Wrap outside the image and fade through the near and far faces.
    let field = size + 2.0 * margin;
    let cell = fract(start + displacement * weather.inverseField.xyz);
    let xy = (cell.xy - 0.5) * field;
    let nearPlane = weather.offsetAndNear.w;
    let w = mix(nearPlane, 1.0, cell.z);
    if (any(abs(xy) > 0.5 * field * w)) {
        out.position = vec4f(2.0, 2.0, 0.0, 1.0);
        return out;
    }
    let center = xy / w;
    let fade = smoothstep(0.0, 0.09, min(age, 1.0 - age)) * smoothstep(0.0, 0.075, min(w - nearPlane, 1.0 - w));
    // The volume of a frustum up to depth w grows as w cubed.
    let depth = 1.0 - w * w * w;
    let near = depth * depth;
    let brightness = mix(0.55, 1.0, weatherRandom(seed + 4u));
    var offset: vec2f;
    if (snow) {
        // The nearest flakes are out of focus and turn in the light.
        let blur = smoothstep(0.78, 1.0, near);
        let radius = max(0.9 / pixelsPerPoint, 0.85 + near * 2.2 + blur * 2.9);
        offset = corner * radius * vec2f(0.93 + 0.07 * cos(angle), 1.0);
        out.kind = kWeatherFlake;
        out.focus = 1.0 - blur;
        out.opacity = brightness * (0.64 + 0.36 * depth) * (0.92 + 0.08 * cos(angle * 2.0));
    } else {
        // Differentiate xy / w. From above, drops recede towards the
        // vanishing point. As the view tilts, streaks follow the walls.
        let motion = (velocity.xy - center * velocity.z) * (trips * size.y / (loopSeconds * w));
        let rate = length(motion);
        var along = vec2f(0.0, 1.0);
        if (rate > 0.001) {
            along = motion / rate;
        }
        let across = vec2f(along.y, -along.x);
        // Shorten exposure overhead to keep drops compact at the edges.
        let stretch = smoothstep(0.06, 0.88, tilt);
        let halfWidth = max(0.88 / pixelsPerPoint, 0.55 + 0.68 * near + 0.09 * (1.0 - stretch));
        let exposure = mix(0.0038, 0.0115, stretch) * mix(0.65, 1.0, intensity);
        let halfLength = min(mix(4.5, margin, stretch), halfWidth + rate * exposure);
        offset = across * (corner.x * halfWidth) + along * (corner.y * halfLength);
        out.kind = kWeatherDrop;
        out.focus = depth;
        out.streak = smoothstep(1.0, 2.65, halfLength / halfWidth);
        out.opacity = brightness * (0.39 + 0.43 * depth);
    }
    out.opacity *= visibility * fade;
    let clip = (center + offset) / size * 2.0;
    out.position = vec4f(clip.x, -clip.y, 0.0, 1.0);
    return out;
}

@fragment
fn weatherFragment(in: WeatherVertexOut) -> @location(0) vec4f {
    let p = in.local;
    var colour: vec3f;
    var alpha = in.opacity;
    if (in.kind == kWeatherRainSky || in.kind == kWeatherSnowSky) {
        let height = 0.5 - 0.5 * p.y;
        if (in.kind == kWeatherSnowSky) {
            colour = mix(vec3f(0.20, 0.32, 0.48), vec3f(0.56, 0.67, 0.81), height);
            alpha *= 0.21 + 0.20 * height * height;
        } else {
            colour = mix(vec3f(0.065, 0.13, 0.22), vec3f(0.31, 0.42, 0.54), height);
            alpha *= 0.39 + 0.11 * height;
        }
    } else if (in.kind == kWeatherDrop) {
        let width = 1.0 - smoothstep(0.03, 1.0, abs(p.x));
        let trail = smoothstep(-1.0, 0.6, p.y) * (1.0 - smoothstep(0.65, 1.0, p.y));
        colour = mix(vec3f(0.75, 0.85, 0.96), vec3f(0.98, 0.99, 1.0), in.focus);
        let head = 1.0 - smoothstep(0.0, 1.0, dot(p, p));
        alpha *= mix(head, width * trail, in.streak);
    } else {
        let r2 = dot(p, p);
        let soft = saturate(1.0 - r2);
        let core = 1.0 - smoothstep(0.06, 0.95, r2);
        alpha *= mix(0.62 * soft * soft, core, in.focus);
        colour = vec3f(0.97, 0.99, 1.0);
    }
    return vec4f(colour * alpha, alpha);
}
