// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

// library
// The water of the flat map under the city's daylight
// (CityLightingSettings.waterSkyMix): it takes the sky's colour where the
// eye looks along it. Read by the vector fills (tile.wgsl, kTileWater) and
// by the raster tiles (tile-raster.wgsl), which know a fill is water by
// its style's flag and never by its colour. Only a frame with a sky mix
// draws these entries.

// `water` is how much of the pixel is water, 0 to 1. The sky is the ground
// fog's, so there is none with the fog off.
fn tileWaterColor(world: vec3f, rgb: vec3f, water: f32) -> vec3f {
    if (water <= 0.0 || overviewFade.waterSkyMix <= 0.0 || groundFog.parameters.w <= 0.0) {
        return rgb;
    }
    // The flat world's z is up. The angle is the pixel's own: one triangle
    // of the sea can run from the shore to the horizon.
    let view = groundFog.eyeAndMetersPerUnit.xyz - world;
    let grazing = 1.0 - saturate(view.z * inverseSqrt(max(dot(view, view), 1e-12)));
    let amount = pow(grazing, overviewFade.waterSkyFalloff) * overviewFade.waterSkyMix * water;
    return mix(rgb, groundFog.skyColorAndGradient.rgb, amount);
}

// A pixel of the plane: the water's sky, the plane's shadow and the fog.
fn tileWaterPlane(world: vec3f, rgb: vec3f, water: f32, position: vec4f) -> vec3f {
    let lit = tileWaterColor(world, rgb, water);
    return applyGroundFog(lit * tileGroundShadowMultiplier(position), world, groundFog);
}
