// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

// library
// The frame group of what stands on the flat map (the buildings and the
// trees, StandingFrameResources): the camera, the fog they draw with, the
// shadows and their map, and the trees' frame. Prepended after shadow.wgsl
// and ground-fog.wgsl.

struct Camera {
    matrix: mat4x4f,
    eye: vec3f,
}

// Mirror of TreeFrameUniformLayout (tile/pipelines/standing-pipelines.ts):
// the unit direction towards the light. The palette is a
// draw's, since the trees of a frame are of more than one kind (TreeTile in
// trees.wgsl).
struct TreeFrame {
    lightDirection: vec4f,
}

@group(0) @binding(0) var<uniform> camera: Camera;
// The fog the buildings and the models draw with (GroundFogUniform.resolveFrame forBuildings).
@group(0) @binding(1) var<uniform> buildingFog: GroundFog;
@group(0) @binding(2) var<uniform> shadow: Shadow;
@group(0) @binding(3) var shadowMap: texture_depth_2d_array;
@group(0) @binding(4) var shadowSampler: sampler_comparison;
@group(0) @binding(5) var<uniform> treeFrame: TreeFrame;

// The street lamps' light on what stands beside them
// (StreetLampRenderSubsystem): the square of the ground its map covers.
struct LampLight {
    // The square's corner in the world, one over its side, and how strong the light is, 0 for none.
    window: vec4f,
    // How high the lanterns hang and how far their light reaches, in world units.
    heightAndReach: vec4f,
}

// How much light falls at a place of the ground (z), and the way to its lamps times that, in reaches (xy).
@group(0) @binding(8) var lampLightMap: texture_2d<f32>;
@group(0) @binding(9) var lampLightSampler: sampler;
@group(0) @binding(10) var<uniform> lampLight: LampLight;

const kLampLight = vec3f(1.0, 0.80, 0.48);

// What the lamps add to a surface of `base`, before the fog.
fn lampLightOn(base: vec3f, worldPosition: vec3f, normal: vec3f) -> vec3f {
    let strength = lampLight.window.w;
    if (strength <= 0.0) {
        return vec3f(0.0);
    }
    let uv = (worldPosition.xy - lampLight.window.xy) * lampLight.window.z;
    let inside = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
    if (inside <= 0.0) {
        return vec3f(0.0);
    }
    let light = textureSampleLevel(lampLightMap, lampLightSampler, uv, 0.0).xyz;
    if (light.z < 0.002) {
        return vec3f(0.0);
    }
    let reach = lampLight.heightAndReach.y;
    let toLamp = vec3f(light.xy / light.z * reach, lampLight.heightAndReach.x - worldPosition.z);
    // Under the lid: little of the light goes up.
    let above = max(-toLamp.z, 0.0) / (0.5 * reach);
    let facing = saturate(0.3 + 0.7 * dot(normal, normalize(toLamp + vec3f(0.0, 0.0, 1e-9))));
    let amount = min(light.z, 1.2) * facing * exp(-above * above) * saturate(inside * 12.0);
    // Part of it in the lamp's own colour: a green crown times a warm light is only a brighter green.
    let brightness = dot(base, vec3f(0.3, 0.59, 0.11));
    return mix(base, vec3f(brightness), 0.55) * kLampLight * (amount * strength);
}
