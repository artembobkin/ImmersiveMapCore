// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT
// requires: ../../shadows/shaders/shadow.wgsl ../../ground-fog/shaders/ground-fog.wgsl standing-frame.wgsl tile-extruded.wgsl

// The extruded buildings with a look of their own, drawn in place of
// tile-extruded.wgsl's plain entries by a frame that asks for one: the
// colours by the height of the roof (ExtrusionSettings.buildingHeightColors)
// and the city's daylight (CityLightingSettings), which is a tone a
// building, lighter roofs and walls tinted by their side. A frame with
// neither draws the plain entries, which know nothing of this file's
// binding.

const kHeightColorCount = 256u;

// The frame's look. The strengths are the building variation, the roof
// light and the wall tint at the camera's zoom, all zero on the relief.
// The height colours are a ramp from the ground to the highest stop, each
// a colour and its share in the alpha.
struct BuildingLook {
    strengths: vec4f,
    variationTint: vec4f,
    wallTintAxis: vec4f,
    heightColors: array<vec4f, kHeightColorCount>,
}

@group(0) @binding(6) var<uniform> buildingLook: BuildingLook;

struct ExtrudedLookVertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPosition: vec3f,
    @location(1) worldNormal: vec3f,
    @location(2) @interpolate(flat) color: vec3f,
    @location(3) @interpolate(flat) metersToWorldZ: f32,
    @location(4) @interpolate(flat) groundZ: f32,
    @location(5) rise: f32,
    @location(6) @interpolate(flat) heightColorScale: f32,
    // The building's tone, 1 to 8, or 0 for the style's own colour
    // (TilePolygonStyle::BUILDING_TONE_SHIFT).
    @location(7) @interpolate(flat) tone: u32,
}

@vertex
fn tileExtrudedLookVertex(in: ExtrudedVertexIn, @builtin(instance_index) drawIndex: u32) -> ExtrudedLookVertexOut {
    let plain = extrudedVertexOut(in, drawIndex);
    var out: ExtrudedLookVertexOut;
    out.position = plain.position;
    out.worldPosition = plain.worldPosition;
    out.worldNormal = plain.worldNormal;
    out.color = plain.color;
    out.metersToWorldZ = plain.metersToWorldZ;
    out.groundZ = plain.groundZ;
    out.rise = plain.rise;
    out.heightColorScale = draws[drawIndex].heightColorScale;
    out.tone = (styles[in.styleIndex].flags >> 8u) & 255u;
    return out;
}

// The style's fill with the colour of the building's height mixed in: the
// height of the wall's top for the whole wall.
fn buildingHeightFill(base: vec3f, buildingMeters: f32, scale: f32) -> vec3f {
    if (scale <= 0.0) {
        return base;
    }
    let last = kHeightColorCount - 1u;
    let index = min(buildingMeters * scale, f32(last));
    let lo = u32(index);
    let tint = mix(buildingLook.heightColors[lo], buildingLook.heightColors[min(lo + 1u, last)], fract(index));
    return mix(base, tint.rgb, tint.a);
}

@fragment
fn tileExtrudedLookFragment(in: ExtrudedLookVertexOut) -> @location(0) vec4f {
    let normal = normalize(in.worldNormal);
    let shadowFactor = sampleShadowFactor(shadow, shadowMap, shadowSampler, in.worldPosition, normal);
    let heightMeters = (in.worldPosition.z - in.groundZ) / max(in.metersToWorldZ, 1e-9);
    let buildingMeters = min(max(heightMeters, 0.0) / max(in.rise, 1.0e-4), 1.0e4);
    let lightDirection = shadow.lightDirection.xyz;
    let strengths = buildingLook.strengths;

    var fill = buildingHeightFill(in.color, buildingMeters, in.heightColorScale);
    if (in.tone != 0u) {
        // The eight tones from the darkest to the lightest, -1 to 1.
        let variation = (f32(in.tone) - 4.5) / 3.5;
        fill *= vec3f(1.0) + buildingLook.variationTint.rgb * (variation * strengths.x);
    }

    // The plain depth cue with the roof lifted and the wall tinted by its
    // side. The cues fade out with the shadow, as the plain ones do.
    let upness = saturate(normal.z);
    let sunSide = extrudedSunSide(normal, lightDirection);
    let cue = extrudedDepthCueShade(normal, min(heightMeters, 1.0e4), buildingMeters, lightDirection);
    let roof = upness * upness * strengths.y * wallBaseShade(normal, min(heightMeters, 1.0e4), buildingMeters);
    let tint = vec3f(1.0) + buildingLook.wallTintAxis.rgb * (strengths.z * sunSide * (1.0 - upness));
    let appliedCue = mix(vec3f(1.0), tint * (cue + roof), shadowFactor);
    let color = fill * appliedCue * shadowColorMultiplier(shadow, shadowFactor) + lampLightOn(fill, in.worldPosition, normal);
    return vec4f(applyGroundFog(color, in.worldPosition, buildingFog), 1.0);
}
