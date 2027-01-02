// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT
// requires: ../../globe/shaders/clip-distances.wgsl ../../shadows/shaders/shadow.wgsl ../../ground-fog/shaders/ground-fog.wgsl ../../tile/shaders/standing-frame.wgsl

// The models of a model tile (ModelTileContents), a port of the Swift
// engine's ModelTile.metal: every model of the tile is merged into one
// vertex buffer and one index buffer, in the tile's own space, with one
// texture array. A vertex says which layer of the array its texture is, so
// the whole tile draws in one call under one matrix, the tile's, with no
// bind between its models.
//
// Tile space is the flat map's: X east, Y north, Z up from the ground. A
// vertex keeps its position as a place in the tile's bounding box, and the
// draw's matrix takes it from there: the box's size and minimum into tile
// space, then a translation and a uniform scale, the ones the map's own
// buildings of the same tile take, so the models lie on the flat map as the
// buildings do. They draw on the flat map only, as the buildings do.
//
// A model is drawn a little nearer in depth than it stands (depthBias, a
// share of its distance from the eye): every vertex moves toward the eye
// along its own ray, which leaves it where it was on the screen and takes
// only its depth forward. The map's own building a model stands in for,
// where a tile did not leave it out, reaches a little out of the model, and
// this is what puts the model over it. The shadow takes a vertex where it
// stands.
//
// A tile of version 7 (CompactTile) has no texture: a vertex carries its
// colour, already shaded, and the light it burns by. It draws by the compact
// entry points, everything else the same.
//
// A wall of such a tile may have its windows drawn here, not modelled: its
// vertices say where on the wall they stand, counted in windows, and the
// fragment draws the window of its cell (drawnWindowCoverage).

// The clipped variant: what is below the ground, the plane Z = 0, is not
// drawn. A tile coming up out of the ground (ExtrusionRise) is drawn
// lowered, and the flat ground writes no real depth, so what is still below
// the surface would show through it. Its own pipeline. Where the device has
// `clip-distances` the plane is a clip distance (the height is linear in the
// position, so the rasterizer cuts exactly there) and the draw keeps early
// depth, which a million-triangle tile rising needs. Elsewhere the fragment
// is discarded by the interpolated height, as in Swift.
override kModelTileClipsBelowGround: bool = false;

// The daytime windows filtered by how many of them a pixel holds
// (adaptivePaneArea). Every engine's compact fragment opts in. Off, the
// coverage is the plain one, which the tests compare it with.
override kAdaptiveWindowDetail: bool = false;

// One draw, read at the draw's instance index (its firstInstance): the
// tile's stored positions into the flat world (the world pass) or into the
// light's clip space (the casters), and the depth bias.
struct ModelTileDraw {
    model: mat4x4f,
    depthBias: f32,
    padding0: f32,
    padding1: f32,
    padding2: f32,
}

@group(1) @binding(0) var<storage, read> modelTileDraws: array<ModelTileDraw>;
@group(2) @binding(0) var baseColorTextures: texture_2d_array<f32>;
@group(2) @binding(1) var baseColorSampler: sampler;

// How dark it is and which lights burn. The host works the lights out once a
// frame, so the shader only looks its texel's code up. A texel names its
// light by the alpha of the texture, `10 * code + 5` of 255, and 240 and up
// never lights, which every tile baked before the lights is.
const kModelTileLightCount: u32 = 24u;

struct ModelTileLighting {
    // xyz: what a wall's colour is multiplied by, 1 by day. w: above zero
    // when any light burns, so by day no texel's code is read.
    wall: vec4f,
    // Per code, w: 0 for a light that does not burn, 1 for one in the colour
    // of xyz, 2 for one in the texture's own colour multiplied by xyz.
    lights: array<vec4f, 24>,
    // xyz: the unit direction towards the style's sun, the shadows on or
    // off. w: how much of the day there is, 1 by day and 0 at night.
    sunAndDaylight: vec4f,
    // rgb: the sky's colour. w: metres in a world unit, what a wall's
    // height over the plane is told by.
    skyAndMetersPerUnit: vec4f,
    // rgb: the horizon's colour. w: how much of the sky a curtain wall's
    // glass reflects (`ModelLightingSettings.glassReflection`), 0 for none.
    horizonAndReflection: vec4f,
    // Per code, four to a vector: how much of the light the selective glow
    // takes, 0 to 1 (bloom.wgsl), and after the codes the wash of light on a
    // floodlit wall. All zero without it.
    glow: array<vec4f, 7>,
}

// The fragment's alone: the casters have no group 3.
@group(3) @binding(0) var<uniform> modelTileLighting: ModelTileLighting;
@group(3) @binding(1) var sharedSurfaces: texture_2d_array<f32>;
@group(3) @binding(2) var sharedSurfaceSampler: sampler;

// A draw of a prototype across all visible owners. The first two bindings
// of group 2 belong to version 6, unused by this pipeline.
struct ModelPart {
    origin: vec3f, meters: f32,
    scale: vec3f, colorLight: u32,
    turn: vec2f, material: u32, tint: u32,
    uv: vec4f,
}

struct ModelParts {
    minimum: vec4f,
    inverseSize: vec4f,
    parts: array<ModelPart>,
}

@group(2) @binding(2) var<storage, read> modelParts: ModelParts;

// The 16-byte vertex of a model tile, read through the formats WebGPU has:
// the position as three of four unsigned normalized shorts (the fourth the
// texture's u), the texture coordinate as the middle two of the four from
// byte 4, the normal as two signed normalized bytes and one, the layer.
struct ModelTileVertexIn {
    @location(0) position: vec4f,
    @location(1) shortsFromFour: vec4f,
    @location(2) normalXY: vec2f,
    @location(3) normalZ: f32,
    @location(4) layer: u32,
}

struct ModelTileVertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPosition: vec3f,
    @location(1) worldNormal: vec3f,
    @location(2) uv: vec2f,
    @location(3) @interpolate(flat) layer: u32,
    // The same coordinate inside the triangle, for the light's code: at an
    // edge of a triangle `uv` is taken at the pixel's centre, past the edge,
    // where another code may lie, and a code has no blend to soften it.
    @location(4) @interpolate(perspective, centroid) lightUV: vec2f,
    @builtin(clip_distances) groundClip: array<f32, 1>, // clip-distances
}

struct ModelTileFragmentIn {
    @location(0) worldPosition: vec3f,
    @location(1) worldNormal: vec3f,
    @location(2) uv: vec2f,
    @location(3) @interpolate(flat) layer: u32,
    @location(4) @interpolate(perspective, centroid) lightUV: vec2f,
}

@vertex
fn modelTileVertex(in: ModelTileVertexIn, @builtin(instance_index) drawIndex: u32) -> ModelTileVertexOut {
    let draw = modelTileDraws[drawIndex];
    let worldPosition = draw.model * vec4f(in.position.xyz, 1.0);
    let drawnPosition = worldPosition.xyz + (camera.eye - worldPosition.xyz) * draw.depthBias;
    var out: ModelTileVertexOut;
    out.position = camera.matrix * vec4f(drawnPosition, 1.0);
    out.worldPosition = worldPosition.xyz;
    // The normal is in tile space already, apart from the position's box,
    // and a translation and a uniform scale leave a direction as it is.
    out.worldNormal = vec3f(in.normalXY, in.normalZ);
    // V down: the origin is the top left of the image, as WebGPU samples.
    out.uv = in.shortsFromFour.yz;
    out.lightUV = out.uv;
    out.layer = in.layer;
    out.groundClip[0] = select(1.0, worldPosition.z, kModelTileClipsBelowGround); // clip-distances
    return out;
}

// The 24-byte vertex of a tile of version 7: the position as the first
// three of four unsigned normalized shorts, the normal as two signed
// normalized bytes on the octahedron, the colour and the light as four
// unsigned normalized bytes, and the drawn windows: the bay and the storey
// the vertex stands at as two shorts, in 256ths of a window's cell, then the
// window and its glass as four bytes. The last two shorts are the height of
// the vertex's model, its top over the ground in whole metres, 0 for a
// height not known, which shades as a tower's, and zero.
struct CompactModelTileVertexIn {
    @location(0) position: vec4f,
    @location(1) normal: vec2f,
    @location(2) colorAndLight: vec4f,
    @location(3) cell: vec2u,
    @location(4) windowAndGlass: vec4u,
    @location(5) modelMeters: vec2u,
}

struct CompactModelTileVertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPosition: vec3f,
    @location(1) worldNormal: vec3f,
    @location(2) color: vec3f,
    // The corners of a triangle are of one light.
    @location(3) @interpolate(flat) light: u32,
    // Where on a wall with drawn windows the fragment is: x in bays, y in
    // storeys.
    @location(4) cell: vec2f,
    // The window in the low byte and its glass's RGB in the next three.
    // 0 is ordinary paint. A zero-width special case carries wall lighting.
    @location(5) @interpolate(flat) window: u32,
    // The height of the model's top over the ground, metres: what its walls
    // shade toward the ground by (`wallBaseShade`).
    @location(6) @interpolate(flat) modelMeters: f32,
    @builtin(clip_distances) groundClip: array<f32, 1>, // clip-distances
}

struct CompactModelTileFragmentIn {
    @location(0) worldPosition: vec3f,
    @location(1) worldNormal: vec3f,
    @location(2) color: vec3f,
    @location(3) @interpolate(flat) light: u32,
    @location(4) cell: vec2f,
    @location(5) @interpolate(flat) window: u32,
    @location(6) @interpolate(flat) modelMeters: f32,
}

// A direction out of its place on the octahedron |x| + |y| + |z| = 1 seen
// from above, whose lower half is folded out over the corners. Not of unit
// length: the fragment normalizes it.
fn octahedralNormal(stored: vec2f) -> vec3f {
    let z = 1.0 - abs(stored.x) - abs(stored.y);
    let fold = max(-z, 0.0);
    return vec3f(stored + select(vec2f(fold), vec2f(-fold), stored >= vec2f(0.0)), z);
}

@vertex
fn compactModelTileVertex(in: CompactModelTileVertexIn, @builtin(instance_index) drawIndex: u32) -> CompactModelTileVertexOut {
    // A tile's models are one mesh and one draw: each vertex says how tall
    // its own model is.
    let draw = modelTileDraws[drawIndex];
    let modelMeters = in.modelMeters.x;
    let worldPosition = draw.model * vec4f(in.position.xyz, 1.0);
    let drawnPosition = worldPosition.xyz + (camera.eye - worldPosition.xyz) * draw.depthBias;
    var out: CompactModelTileVertexOut;
    out.position = camera.matrix * vec4f(drawnPosition, 1.0);
    out.worldPosition = worldPosition.xyz;
    out.worldNormal = normalize(octahedralNormal(in.normal));
    out.color = in.colorAndLight.rgb;
    out.light = u32(round(in.colorAndLight.a * 255.0));
    out.cell = vec2f(in.cell) / 256.0;
    out.window = in.windowAndGlass.x | (in.windowAndGlass.y << 8u) | (in.windowAndGlass.z << 16u) | (in.windowAndGlass.w << 24u);
    out.modelMeters = select(f32(modelMeters), kWallUnknownMeters, modelMeters == 0u);
    out.groundClip[0] = select(1.0, worldPosition.z, kModelTileClipsBelowGround); // clip-distances
    return out;
}

fn turnedPart(v: vec3f, turn: vec2f) -> vec3f {
    return vec3f(v.x * turn.x - v.z * turn.y, -v.x * turn.y - v.z * turn.x, v.y);
}

@vertex
fn instancedModelTileVertex(@location(0) position: vec3f, @location(1) normalAndBlend: vec4f,
                            @location(2) uv: vec2f, @builtin(instance_index) index: u32) -> CompactModelTileVertexOut {
    // firstInstance = draw record * table length + first placement.
    let count = arrayLength(&modelParts.parts);
    let draw = modelTileDraws[index / count];
    let part = modelParts.parts[index % count];
    let tile = part.origin + turnedPart(position * part.scale, part.turn);
    let unit = (tile - modelParts.minimum.xyz) * modelParts.inverseSize.xyz;
    let worldPosition = draw.model * vec4f(unit, 1.0);
    let drawnPosition = worldPosition.xyz + (camera.eye - worldPosition.xyz) * draw.depthBias;
    var out: CompactModelTileVertexOut;
    out.position = camera.matrix * vec4f(drawnPosition, 1.0);
    out.worldPosition = worldPosition.xyz;
    // A form is stretched to its place, unevenly. For positive scales the
    // cofactor is the inverse transpose up to a common factor, which
    // normalize removes.
    let normal = normalAndBlend.xyz * part.scale.yzx * part.scale.zxy;
    out.worldNormal = normalize(turnedPart(normal, part.turn));
    out.color = mix(unpack4x8unorm(part.colorLight).rgb, unpack4x8unorm(part.tint).rgb, normalAndBlend.w);
    out.light = part.colorLight >> 24u;
    out.cell = part.uv.xy + uv * part.uv.zw;
    out.window = part.material;
    out.modelMeters = select(part.meters, kWallUnknownMeters, part.meters == 0.0);
    out.groundClip[0] = select(1.0, worldPosition.z, kModelTileClipsBelowGround); // clip-distances
    return out;
}

// The casters: the record's matrix is the light's projection-view times the
// tile's, and a caster nearer than the fitted near plane is pancaked onto
// it (the Metal depth clamp).
@vertex
fn instancedModelTileShadowVertex(@location(0) position: vec3f, @builtin(instance_index) index: u32) -> @builtin(position) vec4f {
    let count = arrayLength(&modelParts.parts);
    let part = modelParts.parts[index % count];
    let tile = part.origin + turnedPart(position * part.scale, part.turn);
    let unit = (tile - modelParts.minimum.xyz) * modelParts.inverseSize.xyz;
    let clip = modelTileDraws[index / count].model * vec4f(unit, 1.0);
    return vec4f(clip.xy, clamp(clip.z, 0.0, clip.w), clip.w);
}

@vertex
fn modelTileShadowVertex(@location(0) position: vec4f, @builtin(instance_index) drawIndex: u32) -> @builtin(position) vec4f {
    let clip = modelTileDraws[drawIndex].model * vec4f(position.xyz, 1.0);
    return vec4f(clip.xy, clamp(clip.z, 0.0, clip.w), clip.w);
}

// The light of a code, unlit for one past the lights.
fn lightOfCode(code: u32) -> vec4f {
    if (code >= kModelTileLightCount) { return vec4f(0.0); }
    return modelTileLighting.lights[code];
}

// How much a code's light glows, none for one past the lights.
fn glowOfCode(code: u32) -> f32 {
    if (code >= kModelTileLightCount) { return 0.0; }
    return modelTileLighting.glow[code / 4u][code % 4u];
}

// The light a texel names, unlit for none. The code is read from the finest
// mip level with no filter: a blend of two codes is a third one, so a
// filtered read would light the windows of a far model in strange colours.
fn modelTileLightCode(uv: vec2f, layer: u32) -> u32 {
    let size = vec2f(textureDimensions(baseColorTextures));
    let texel = vec2u(clamp(uv * size, vec2f(0.0), size - 1.0));
    let alpha = textureLoad(baseColorTextures, texel, layer, 0).a;
    return u32(floor(alpha * 255.0 / 10.0));
}

// How bright a face is by how it is turned, before any shadow: an even light
// from all around, more on what faces the sun and a little more on what
// faces up, so a roof, a wall in the sun and a wall beside it are three
// tones and a round form reads as round. The numbers are the ones the
// models are made under, the light of the landmarks editor's own viewer,
// whose palettes are tuned to it. A roof under the default sun comes out
// at about 1, as the roof of the map's own building beside it does.
// The lamps' light on a model, whose colours stay the day's at night, where the map's own buildings have the night's.
const kModelLampLight: f32 = 0.35;
const kModelLightAmbient: f32 = 0.74;
const kModelLightSun: f32 = 0.26;
const kModelLightUp: f32 = 0.05;

fn modelTileFaceLight(normal: vec3f, lightDirection: vec3f) -> f32 {
    return kModelLightAmbient + kModelLightSun * max(dot(normal, lightDirection), 0.0) + kModelLightUp * normal.z;
}

// A model's wall toward the ground, as a building's of `modelMeters`
// (`wallBaseShade`), by the day's share: the night's lights are not hidden
// by the street.
fn modelWallShade(normal: vec3f, worldZ: f32, modelMeters: f32) -> f32 {
    let height = worldZ * modelTileLighting.skyAndMetersPerUnit.w;
    return mix(1.0, wallBaseShade(normal, height, modelMeters), modelTileLighting.sunAndDaylight.w);
}

// The colour takes the face's light, and darkens where the shadow map says
// the sun is occluded. The channel values are sampled raw, with no sRGB
// decode, as every model texture is.
//
// Toward the night the walls darken by the frame's factor, and a texel whose
// light burns shows the light in its place, darkened by neither the shadow
// nor the night. The fog veils both.
@fragment
fn modelTileFragment(in: ModelTileFragmentIn) -> @location(0) vec4f {
    // Sampled before the discard, in uniform control flow.
    let base = textureSample(baseColorTextures, baseColorSampler, in.uv, in.layer);
    if (kModelTileClipsBelowGround && in.worldPosition.z < 0.0) { discard; } // no-clip-distances
    let normal = normalize(in.worldNormal);
    let shadowFactor = sampleShadowFactor(shadow, shadowMap, shadowSampler, in.worldPosition, normal);
    let faceLight = modelTileFaceLight(normal, shadow.lightDirection.xyz);
    var color = base.rgb * faceLight * shadowColorMultiplier(shadow, shadowFactor) * modelTileLighting.wall.xyz * modelWallShade(normal, in.worldPosition.z, kWallUnknownMeters) + lampLightOn(base.rgb, in.worldPosition, normal) * kModelLampLight;
    var glow = 0.0;
    if (modelTileLighting.wall.w > 0.0) {
        let code = modelTileLightCode(in.lightUV, in.layer);
        let light = lightOfCode(code);
        if (light.w > 0.0) {
            glow = glowOfCode(code);
            color = select(light.xyz, base.rgb * light.xyz, light.w > 1.5);
        }
    }
    return vec4f(applyGroundFog(color, in.worldPosition, buildingFog), 1.0 - glow);
}

// The windows drawn on a wall. A window's byte: in its low four bits how
// wide it is in sixteenths of a bay, in the next three how tall, (2 + n) / 10
// of a storey, in the top bit whether its head is an arch.

// A wall's light is the first of its building's lights, and each room
// takes one of the building's own, or none: not every room has its light on.
// The lights' rows are the landmarks editor's lamps: a home's are the twelve
// from row 0, which light 385 rooms of 1000 between them, an office's the
// four from row 12, half of its rooms. Any other row is that one light on
// every window.
const kDrawnWindowHomeFirst: u32 = 0u;
const kDrawnWindowHomeCount: u32 = 12u;
const kDrawnWindowHomeShare: f32 = 0.385;
const kDrawnWindowOfficeFirst: u32 = 12u;
const kDrawnWindowOfficeCount: u32 = 4u;
const kDrawnWindowOfficeShare: f32 = 0.5;
// Four possible office widths, from two to five windows on a floor.
const kDrawnWindowOfficeWidths: f32 = 4.0;
// Flush glass and measured curtain frames: 14 or 15 sixteenths wide, 9/10 high.
fn isCurtainWindow(window: u32) -> bool {
    return (window & 254u) == 126u;
}

// The generator's b.uplight. The window encoder always gives real panes
// a positive width. On this solid face RGB is the strength-scaled tint and
// the vertical coordinate is in 64ths of the wash height (cells use 256).
const kUplight: u32 = 16u;
// The other zero-width codes of a face (`CompactTile::SHARED_SURFACE`,
// `MODELLED_PANE`): a surface of the shared library, and a modelled pane
// lit as the painted window of its room.
const kSharedSurface: u32 = 0x20u;
const kModelledPane: u32 = 0x30u;

// The light of the wash at a height of the wall.
fn uplightAt(tint: vec3f, height: f32, dark: f32) -> vec3f {
    let fade = saturate(1.0 - height * 4.0);
    return tint * smoothstep(0.025, 0.7, dark) * fade * fade;
}

fn wallUplight(base: vec3f, light: vec3f) -> vec3f {
    return base + (vec3f(1.0) - base) * light;
}

// By day one pane of a curtain wall is a little lighter or darker than the
// next, by this much either way: a wall of glass is no flat paint. The window
// of a house is one plain colour, the same as its neighbours.
const kDrawnWindowTone: f32 = 0.09;
// At night a window with no light on still has the sky in it: this much of
// its own colour, and a little of the night's blue.
const kDrawnWindowNightGlass: f32 = 0.22;
const kDrawnWindowNightSky: vec3f = vec3f(0.004, 0.012, 0.035);
// A cell this many pixels across, and narrower, shows no single window: the
// wall takes the windows' share of the glass evenly. Wider than the second,
// every window is drawn.
const kDrawnWindowFadeStartPixels: f32 = 1.2;
const kDrawnWindowFadeEndPixels: f32 = 3.5;

fn drawnWindowGlass(window: u32) -> vec3f {
    return vec3f(f32((window >> 8u) & 255u), f32((window >> 16u) & 255u), f32(window >> 24u)) / 255.0;
}

// Resolve the style's own-colour flag before averaging adjacent lights.
fn windowLamp(code: u32, window: u32) -> vec4f {
    let lamp = lightOfCode(code);
    if (lamp.w > 1.5) { return vec4f(drawnWindowGlass(window) * lamp.rgb, 1.0); }
    return lamp;
}

// Two numbers from 0 to 1 a window, the same at every zoom and from every side.
fn drawnWindowHash(cell: vec2f, window: u32) -> vec2f {
    let at = bitcast<vec2u>(vec2i(floor(cell)));
    var h = (window & 255u) ^ (at.x * 0x9e3779b9u) ^ (at.y * 0x85ebca6bu);
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    h = h ^ (h >> 16u);
    return vec2f(f32(h & 0xffffu), f32(h >> 16u)) / 65535.0;
}

// The light of a window of a wall whose light is the row `first`, unlit for
// a room with its light off.
fn drawnWindowLight(first: u32, cell: vec2f, window: u32) -> vec4f {
    var count = 1u;
    var share = 1.0;
    if (first == kDrawnWindowHomeFirst) {
        count = kDrawnWindowHomeCount;
        share = kDrawnWindowHomeShare;
    } else if (first == kDrawnWindowOfficeFirst) {
        count = kDrawnWindowOfficeCount;
        share = kDrawnWindowOfficeShare;
    }
    var room = floor(cell);
    let curtain = first == kDrawnWindowOfficeFirst && isCurtainWindow(window);
    if (first == kDrawnWindowHomeFirst) {
        // Twelve bays fit whole groups of two, three or four windows.
        // Stagger the sections across floors and vary occupancy by section.
        // Only the lamp address changes. The physical panes stay in place.
        let offset = 5.0 * room.y;
        let bay = room.x + offset + 0.5;
        let section = drawnWindowHash(vec2f(-1.0 - floor(bay / 12.0), room.y), window);
        let run = 2.0 + min(floor(section.x * 3.0), 2.0);
        room.x = floor(bay / run) * run - offset;
        share *= 0.55 + 0.9 * section.y;
    } else if (first == kDrawnWindowOfficeFirst) {
        // The storey's rooms: each as many windows wide as the storey's own
        // number says, begun where it says.
        let storey = drawnWindowHash(vec2f(-7.0, room.y), window);
        let run = 2.0 + floor(storey.x * kDrawnWindowOfficeWidths * 0.999);
        share *= 0.45 + 1.1 * storey.y;
        room.x = floor((room.x + floor(storey.y * run)) / run);
    }
    let hash = drawnWindowHash(room, window);
    if (hash.x >= share) { return vec4f(0.0); }
    if (first == kDrawnWindowOfficeFirst) {
        // Busy and quiet floors. Two of five offices use the overnight
        // lamp, the others follow the style's three evening switches.
        let code = first + min(u32(hash.y * 5.0), count - 1u);
        let lamp = windowLamp(code, window);
        if (lamp.w == 0.0) { return lamp; }
        let tint = drawnWindowHash(room + vec2f(41.0, 11.0), window);
        let cool = mix(vec3f(0.47, 0.85, 1.26), vec3f(0.99, 1.07, 1.2), smoothstep(0.12, 0.78, tint.x));
        let tone = select(cool, vec3f(1.10, 1.0, 0.82), tint.x > 0.85);
        // Framed windows show less blue than a continuous curtain wall.
        let officeTone = select(mix(vec3f(1.0), tone, 0.5), tone, curtain);
        return vec4f(lamp.rgb * officeTone * (0.92 + 0.82 * tint.y), 1.0);
    }
    let code = first + min(u32(hash.y * f32(count)), count - 1u);
    if (first == kDrawnWindowHomeFirst) { return windowLamp(code, window); }
    return lightOfCode(code);
}

// Area of a periodic row of panes from zero to x, independently per axis.
// A narrow bay may be subpixel while the next storey is still many pixels away.
fn paneArea(x: vec2f, size: vec2f) -> vec2f {
    return floor(x) * size + clamp(fract(x) - 0.5 * (1.0 - size), vec2f(0.0), size);
}

fn boxPaneArea(local: vec2f, size: vec2f, width: vec2f) -> vec2f {
    let p = local + 0.5;
    return saturate((paneArea(p + 0.5 * width, size) - paneArea(p - 0.5 * width, size)) / width);
}

// Integral of a smooth kernel over a repeating pane. A radius of at most
// half a cell reaches only this pane and the nearer of its two neighbours.
// The two axes resolve independently: an oblique wall can still show storeys
// after its mullions have disappeared.
fn adaptivePaneArea(cell: vec2f, size: vec2f, frequency: vec2f, box: vec2f) -> vec2f {
    if (all(frequency >= vec2f(1.0))) { return size; }
    let radius = clamp(1.3 * frequency, vec2f(1.0e-5), vec2f(0.5));
    let d = abs(fract(cell) - 0.5);
    let edge = 0.5 * size + d;
    let here = smoothstep(-radius, radius, 0.5 * size - d) - smoothstep(-radius, radius, -edge);
    let neighbour = smoothstep(-radius, radius, edge - 1.0);

    // Ten pixels per cell keep the sharp box. At five use just the smooth kernel.
    let softened = mix(box, here + neighbour, smoothstep(vec2f(0.1), vec2f(0.2), frequency));

    // At two pixels per cell only groups of two still read. Keep the
    // storeys stronger than the mullions. The band over a pair has zero
    // mean and fades to uniform glass by one pixel per cell.
    let phase = abs(fract(cell * 0.5) - 0.5) * 2.0;
    let band = 1.0 - 2.0 * smoothstep(vec2f(0.0), vec2f(1.0), phase);
    let contrast = vec2f(0.32, 0.48) * min(size, 1.0 - size);
    let distant = size + band * contrast * (1.0 - smoothstep(vec2f(2.0 / 3.0), vec2f(1.0), frequency));
    return mix(softened, distant, smoothstep(vec2f(0.22), vec2f(0.5), frequency));
}

// A box filter over the adjacent rooms. Interpolate their emitted light,
// never their lamp codes. A full-size pane usually needs just one lookup.
fn filteredWindowLight(first: u32, cell: vec2f, window: u32, footprint: vec2f) -> vec4f {
    let local = fract(cell) - 0.5;
    let pixel = clamp(footprint, vec2f(0.0001), vec2f(1.0));
    let next = sign(local);
    var overlap = saturate(0.5 - (0.5 - abs(local)) / pixel);
    if (first == kDrawnWindowHomeFirst || !isCurtainWindow(window)) {
        // A pixel crossing a thick frame only carries the neighbour's
        // light once it reaches its glass. Coverage is applied separately.
        let size = vec2f(f32(window & 15u) / 16.0, (2.0 + f32((window >> 4u) & 7u)) / 10.0);
        let reach = 0.5 * (size + pixel);
        let here = min(min(size, pixel), reach - abs(local));
        let other = max(reach + abs(local) - 1.0, vec2f(0.0));
        overlap = other / max(here + other, vec2f(1.0e-5));
    }
    var light = drawnWindowLight(first, cell, window);
    if (overlap.x > 0.0) {
        light = mix(light, drawnWindowLight(first, cell + vec2f(next.x, 0.0), window), overlap.x);
    }
    if (overlap.y > 0.0) {
        var other = drawnWindowLight(first, cell + vec2f(0.0, next.y), window);
        if (overlap.x > 0.0) {
            other = mix(other, drawnWindowLight(first, cell + next, window), overlap.x);
        }
        light = mix(light, other, overlap.y);
    }
    // Once whole floors fall within one pixel, converge to the mean of
    // the active lamps. A disabled lamp contributes neither light nor alpha.
    let far = smoothstep(0.7, 2.5, max(footprint.x * 0.32, footprint.y));
    if (far > 0.0 && first == kDrawnWindowHomeFirst) {
        var sum = vec4f(0.0);
        for (var i = 0u; i < kDrawnWindowHomeCount; i++) {
            sum += windowLamp(first + i, window);
        }
        light = mix(light, sum * (kDrawnWindowHomeShare / f32(kDrawnWindowHomeCount)), far);
    } else if (far > 0.0) {
        let others = windowLamp(first, window) + windowLamp(first + 1u, window) + windowLamp(first + 2u, window);
        let overnight = windowLamp(first + 3u, window);
        // A framed office is halfway between neutral power (1.33) and curtain glass.
        let tint = select(vec3f(1.165, 1.295, 1.405), vec3f(1.0, 1.26, 1.48), isCurtainWindow(window));
        let mean = (others + 2.0 * overnight) * (kDrawnWindowOfficeShare / 5.0) * vec4f(tint, 1.0);
        light = mix(light, mean, far);
    }
    return light;
}

// How much of the pixel is glass, 0 to 1, and in y how far the panes are told
// apart, 0 from afar and 1 near by. `cellWidth` is how much of a
// cell a pixel covers on each axis, and `aspect` how many storeys wide a bay
// is on the wall, both taken by the caller before any discard.
// Frequency is the number of cells per screen pixel along each gradient.
fn drawnWindowCoverage(cell: vec2f, window: u32, cellWidth: vec2f, aspect: f32,
                       frequency: vec2f, daylight: f32) -> vec2f {
    let wide = f32(window & 15u) / 16.0;
    let tall = (2.0 + f32((window >> 4u) & 7u)) / 10.0;
    let local = fract(cell) - 0.5;
    let width = max(cellWidth, vec2f(1.0e-5));
    let arched = (window & 128u) != 0u;
    let size = vec2f(wide, tall);
    var box = vec2f(0.0);
    var area: f32;
    var detail: f32;
    let halfWide = 0.5 * wide * aspect;
    if (!arched) {
        box = boxPaneArea(local, size, width);
        area = box.x * box.y;
        detail = 1.0 - smoothstep(0.25, 1.0, max(width.x, width.y));
    } else {
        // The signed distance in pixels to the jamb, sill or semicircular head.
        let inside = (0.5 * size - abs(local)) / width;
        var edge = min(inside.x, inside.y);
        let headFrom = tall * 0.5 - halfWide;
        if (headFrom > -tall * 0.5 && local.y > headFrom) {
            let fromCentre = length(vec2f(local.x * aspect, local.y - headFrom));
            edge = min(edge, (halfWide - fromCentre) / max(width.y, width.x * aspect));
        }
        detail = smoothstep(kDrawnWindowFadeStartPixels, kDrawnWindowFadeEndPixels, 1.0 / max(width.x, width.y));
        area = mix(wide * tall, saturate(edge + 0.5), detail);
    }

    let rate = max(frequency.x, frequency.y);
    if (kAdaptiveWindowDetail && daylight > 0.0 && rate > 0.1) {
        var weight = smoothstep(0.0, 1.0, daylight);
        var pane = size;
        var at = cell;
        if (arched) {
            // Below five pixels replace the arch by a pane with the same
            // sill and area. Its half-circle occupies pi/4 of its rectangle.
            let loss = select(0.0, (1.0 - 0.78539816) * halfWide, halfWide < tall);
            pane.y -= loss;
            at.y += 0.5 * loss;
            box = boxPaneArea(fract(at) - 0.5, pane, width);
            weight *= smoothstep(0.1, 0.2, rate);
        }
        let filtered = adaptivePaneArea(at, pane, frequency, box);
        area = mix(area, filtered.x * filtered.y, weight);
        // Suppress the discontinuous per-room tint first.
        let resolved = 1.0 - smoothstep(0.125, 1.0 / 3.0, rate);
        detail = mix(detail, min(detail, resolved), weight);
    }
    return vec2f(area, detail);
}

// How many storeys wide a bay is on the wall, from how the wall's place and
// its cells change across the screen: the cells run evenly over a flat face,
// so each has one size in the world.
fn drawnWindowAspect(dPdx: vec3f, dPdy: vec3f, dCdx: vec2f, dCdy: vec2f) -> f32 {
    let aa = dot(dPdx, dPdx);
    let ab = dot(dPdx, dPdy);
    let bb = dot(dPdy, dPdy);
    let determinant = aa * bb - ab * ab;
    if (determinant <= 1.0e-20) { return 1.0; }
    // The squared length of a cell coordinate's gradient over the wall.
    let bay = (bb * dCdx.x * dCdx.x - 2.0 * ab * dCdx.x * dCdy.x + aa * dCdy.x * dCdy.x) / determinant;
    let storey = (bb * dCdx.y * dCdx.y - 2.0 * ab * dCdx.y * dCdy.y + aa * dCdy.y * dCdy.y) / determinant;
    if (bay <= 1.0e-20 || storey <= 1.0e-20) { return 1.0; }
    return clamp(sqrt(storey / bay), 0.05, 20.0);
}

// A curtain wall's pane by day. A flush curtain wall has little of the shade
// of a recessed window head: the pane reflects a broad gradient of the sky,
// most at grazing angles, and below the horizon the reflection fades toward
// the pane's own colour. The sun's glint is gone in a shadow, the reflection
// is not: it is no diffuse light. The values are divided by the face's light
// the caller multiplies the wall by.
const kGlassFresnelBase: f32 = 0.34;
const kGlassFresnelGrazing: f32 = 0.52;
const kGlassPaneOwnColour: f32 = 0.75;
const kGlassGlintPower: f32 = 128.0;
const kGlassGlintColour: vec3f = vec3f(1.08, 1.06, 1.03);

fn daylightGlass(in: CompactModelTileFragmentIn, normal: vec3f, glass: vec3f, faceLight: f32, shadowFactor: f32) -> vec3f {
    let sun = modelTileLighting.sunAndDaylight;
    let share = sun.w * sun.w * saturate(modelTileLighting.horizonAndReflection.w);
    if (share <= 0.0 || !isCurtainWindow(in.window)) { return glass; }
    let view = normalize(camera.eye - in.worldPosition);
    let ray = reflect(-view, normal);
    let grazing = 1.0 - saturate(abs(dot(normal, view)));
    let fresnel = kGlassFresnelBase + kGlassFresnelGrazing * pow(grazing, 5.0);
    let sky = mix(modelTileLighting.horizonAndReflection.rgb, modelTileLighting.skyAndMetersPerUnit.rgb, 0.32 + 0.68 * smoothstep(0.0, 0.55, ray.z));
    let reflection = fresnel * (0.54 + 0.46 * smoothstep(-0.7, 0.0, ray.z));
    let pane = mix(glass, drawnWindowGlass(in.window), kGlassPaneOwnColour);
    let visible = 1.0 - saturate((1.0 - shadowFactor) / max(shadow.eyeAndStrength.w, 0.0001));
    let lobe = pow(saturate(dot(ray, sun.xyz)), kGlassGlintPower);
    let specular = mix(lobe, lobe * lobe * lobe * lobe, 0.82);
    let glint = visible * smoothstep(0.0, 0.12, dot(normal, sun.xyz)) * specular;
    let reflected = mix(pane, sky / faceLight, reflection);
    let sunlit = mix(reflected, kGlassGlintColour / faceLight, glint);
    return mix(glass, sunlit, share);
}

// The same for a tile of version 7, its colour and light the vertices'. A
// wall with drawn windows is the wall's colour and the glass by the window's
// coverage, and at night its light is its windows', a share of them.
@fragment
fn compactModelTileFragment(in: CompactModelTileFragmentIn) -> @location(0) vec4f {
    // Taken before the discard, in uniform control flow.
    let cellDx = dpdx(in.cell);
    let cellDy = dpdy(in.cell);
    let placeDx = dpdx(in.worldPosition);
    let placeDy = dpdy(in.worldPosition);
    if (kModelTileClipsBelowGround && in.worldPosition.z < 0.0) { discard; } // no-clip-distances
    let geometric = normalize(in.worldNormal);
    let shadowFactor = sampleShadowFactor(shadow, shadowMap, shadowSampler, in.worldPosition, geometric);
    let shape = in.window & 255u;
    let drawsWindows = (shape & 15u) != 0u;
    var normal = geometric;
    var base = in.color;
    if (shape == kSharedSurface) {
        let albedo = (in.window >> 8u) & 255u;
        let relief = (in.window >> 16u) & 255u;
        let strength = f32(in.window >> 24u) / 255.0;
        let layers = textureNumLayers(sharedSurfaces);
        if (albedo < layers) {
            let texel = textureSampleGrad(sharedSurfaces, sharedSurfaceSampler, in.cell, i32(albedo), cellDx, cellDy);
            base *= select(texel.rgb, texel.aaa, albedo == relief);
            if (relief < layers && strength > 0.0) {
                var map = texel.rgb;
                if (albedo != relief) {
                    map = textureSampleGrad(sharedSurfaces, sharedSurfaceSampler, in.cell, i32(relief), cellDx, cellDy).rgb;
                }
                // Recover the tangent frame from UVs, including mirrored
                // faces and pitched roofs. Skip collapsed UVs.
                let side = sign(cellDx.x * cellDy.y - cellDx.y * cellDy.x);
                let du = (placeDx * cellDy.y - placeDy * cellDx.y) * side;
                let dv = (placeDy * cellDx.x - placeDx * cellDy.x) * side;
                let t = du - geometric * dot(geometric, du);
                let b = dv - geometric * dot(geometric, dv);
                let delta = map * 2.0 - 1.0;
                if (min(dot(t,t), dot(b,b)) > 1e-30) {
                    normal = normalize(geometric * max(0.001, delta.z) +
                        (normalize(t) * delta.x + normalize(b) * delta.y) * strength);
                }
            }
        }
    }
    let faceLight = modelTileFaceLight(normal, shadow.lightDirection.xyz);
    let lit = faceLight * shadowColorMultiplier(shadow, shadowFactor) * modelTileLighting.wall.xyz * modelWallShade(geometric, in.worldPosition.z, in.modelMeters);
    var glassShare = 0.0;
    if (drawsWindows) {
        // Gradient lengths are independent of screen rotation. The box and
        // the night lights still need the full pixel footprint on the wall.
        let frequency = sqrt(cellDx * cellDx + cellDy * cellDy);
        let aspect = drawnWindowAspect(placeDx, placeDy, cellDx, cellDy);
        let cover = drawnWindowCoverage(in.cell, in.window, abs(cellDx) + abs(cellDy), aspect, frequency, modelTileLighting.sunAndDaylight.w);
        glassShare = cover.x;
        var glass = drawnWindowGlass(in.window);
        if (isCurtainWindow(in.window)) {
            // Its own tone, told only where the panes are told apart.
            glass *= 1.0 + kDrawnWindowTone * (drawnWindowHash(in.cell, in.window).y * 2.0 - 1.0) * cover.y;
        }
        base = mix(in.color, daylightGlass(in, normal, glass, faceLight, shadowFactor), glassShare);
    }
    var color = base * lit + lampLightOn(base, in.worldPosition, normal) * kModelLampLight;
    // What the selective glow takes of the pixel, in the alpha left over from one.
    var glow = 0.0;
    if (modelTileLighting.wall.w > 0.0) {
        let dark = saturate(1.0 - max(modelTileLighting.wall.x, max(modelTileLighting.wall.y, modelTileLighting.wall.z)));
        if (shape == kUplight) {
            let wash = uplightAt(drawnWindowGlass(in.window), in.cell.y, dark);
            color = wallUplight(color, wash);
            glow = modelTileLighting.glow[kModelTileLightCount / 4u].x * max(wash.r, max(wash.g, wash.b));
        } else if (shape == kModelledPane) {
            // Match the cell and glass of the same room on the painted wall.
            let pane = ((in.window >> 8u) & 255u) | (pack4x8unorm(vec4f(0.0, in.color)) & 0xffffff00u);
            color += (in.color * kDrawnWindowNightGlass + kDrawnWindowNightSky) * dark;
            let light = drawnWindowLight(in.light, in.cell, pane);
            if (light.w > 0.0) {
                color = select(light.xyz, in.color * light.xyz, light.w > 1.5);
                glow = glowOfCode(in.light);
            }
        } else if (drawsWindows) {
            // The wall does not burn: its windows do, each by its own light,
            // and the others keep a little of the night sky.
            color += (drawnWindowGlass(in.window) * kDrawnWindowNightGlass + kDrawnWindowNightSky) * glassShare * dark;
            if (in.light == kDrawnWindowHomeFirst || in.light == kDrawnWindowOfficeFirst) {
                let windows = filteredWindowLight(in.light, in.cell, in.window, abs(cellDx) + abs(cellDy));
                color += (windows.rgb - color * windows.a) * glassShare;
                glow = glowOfCode(in.light) * windows.a * glassShare;
            } else {
                let light = drawnWindowLight(in.light, in.cell, in.window);
                if (light.w > 0.0) {
                    let burning = select(light.xyz, drawnWindowGlass(in.window) * light.xyz, light.w > 1.5);
                    color = mix(color, burning, glassShare);
                    glow = glowOfCode(in.light) * glassShare;
                }
            }
        } else {
            let light = lightOfCode(in.light);
            if (light.w > 0.0) {
                color = select(light.xyz, in.color * light.xyz, light.w > 1.5);
                glow = glowOfCode(in.light);
            }
        }
    }
    return vec4f(applyGroundFog(color, in.worldPosition, buildingFog), 1.0 - glow);
}
