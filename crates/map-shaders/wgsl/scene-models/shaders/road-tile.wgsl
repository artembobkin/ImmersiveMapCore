// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT
// requires: ../../globe/shaders/clip-distances.wgsl ../../shadows/shaders/shadow.wgsl ../../ground-fog/shaders/ground-fog.wgsl ../../tile/shaders/standing-frame.wgsl

// The roads of a road tile (the road-tile crate, its `gpu` layout): the
// decks, their undersides and sides and what holds them up, one vertex
// buffer and one index buffer a tile, drawn in one call under the tile's
// matrix. They draw on the flat map only, as the buildings and the models do.
//
// A vertex stands on the tile's own grid: x east and y north in steps, its
// height in centimetres over the tile's base. The draw's matrix takes the
// three from there into the flat world.
//
// A vertex names its object, and the fragment reads the object's records
// from the tile's paint table: its material, whose colour the frame's style
// has, and, for a deck, what is painted on it. Paint is decided by the
// fragment from the deck's own u and v, metres across and along the road,
// so a line stays where it is on the road however the deck is cut into
// triangles and tiles: v never starts over at a tile's edge.

struct RoadTileDraw {
    model: mat4x4f,
    depthBias: f32,
    padding0: f32,
    padding1: f32,
    padding2: f32,
}

const kRoadMaterialCount: u32 = 16u;
const kRoadPaintCount: u32 = 4u;

// The frame's colours: a material's by its code and a paint's by its code,
// and in `light` what a surface's colour is multiplied by, 1 by day.
struct RoadStyle {
    materials: array<vec4f, 16>,
    paints: array<vec4f, 4>,
    light: vec4f,
}

@group(1) @binding(0) var<storage, read> roadTileDraws: array<RoadTileDraw>;
// The fragment's alone: the casters have no groups 2 and 3.
@group(2) @binding(0) var<storage, read> roadPaint: array<vec4f>;
@group(3) @binding(0) var<uniform> roadStyle: RoadStyle;

const kRoadObjectRecords: u32 = 3u;
const kRoadLineRecords: u32 = 3u;
const kRoadMarkRecords: u32 = 2u;
const kRoadHatchRecords: u32 = 10u;
const kRoadMostLines: u32 = 8u;
const kRoadMostMarks: u32 = 8u;
const kRoadMostHatches: u32 = 4u;
const kRoadMostHatchPoints: u32 = 16u;
const kRoadKindDeck: f32 = 0.0;
const kRoadTakesShadows: u32 = 2u;
const kRoadMarkStopLine: u32 = 0u;
const kRoadMarkCrossing: u32 = 1u;
const kRoadMarkArrow: u32 = 3u;
const kRoadMarkText: u32 = 4u;

struct RoadTileVertexIn {
    // The place, the height and the object, four unsigned shorts.
    @location(0) placeAndObject: vec4u,
    @location(1) normal: vec2f,
    @location(2) uv: vec2f,
}

struct RoadTileVertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPosition: vec3f,
    @location(1) worldNormal: vec3f,
    @location(2) uv: vec2f,
    @location(3) @interpolate(flat) object: u32,
}

struct RoadTileFragmentIn {
    @location(0) worldPosition: vec3f,
    @location(1) worldNormal: vec3f,
    @location(2) uv: vec2f,
    @location(3) @interpolate(flat) object: u32,
}

// A direction out of its place on the octahedron (model-tile.wgsl has the
// same under its own name: the two are modules apart).
fn roadOctahedralNormal(stored: vec2f) -> vec3f {
    let z = 1.0 - abs(stored.x) - abs(stored.y);
    let fold = max(-z, 0.0);
    return vec3f(stored + select(vec2f(fold), vec2f(-fold), stored >= vec2f(0.0)), z);
}

@vertex
fn roadTileVertex(in: RoadTileVertexIn, @builtin(instance_index) drawIndex: u32) -> RoadTileVertexOut {
    let draw = roadTileDraws[drawIndex];
    let worldPosition = draw.model * vec4f(vec3f(in.placeAndObject.xyz), 1.0);
    let drawnPosition = worldPosition.xyz + (camera.eye - worldPosition.xyz) * draw.depthBias;
    var out: RoadTileVertexOut;
    out.position = camera.matrix * vec4f(drawnPosition, 1.0);
    out.worldPosition = worldPosition.xyz;
    out.worldNormal = normalize(roadOctahedralNormal(in.normal));
    out.uv = in.uv;
    out.object = in.placeAndObject.w;
    return out;
}

// The casters: the tile's shadow mesh under the light's projection-view
// times the tile's matrix, pancaked onto the fitted near plane.
@vertex
fn roadTileShadowVertex(@location(0) place: vec4u, @builtin(instance_index) drawIndex: u32) -> @builtin(position) vec4f {
    let clip = roadTileDraws[drawIndex].model * vec4f(vec3f(place.xyz), 1.0);
    return vec4f(clip.xy, clamp(clip.z, 0.0, clip.w), clip.w);
}

// The light of a face by how it is turned, the models' own numbers
// (modelTileFaceLight): a deck under the default sun comes out at about 1.
fn roadFaceLight(normal: vec3f, lightDirection: vec3f) -> f32 {
    return 0.74 + 0.26 * max(dot(normal, lightDirection), 0.0) + 0.05 * normal.z;
}

// How much of a pixel `width` wide at `x` lies in the stretch from `start` to
// `end`: a box filter, so a stripe narrower than a pixel is its share of it.
fn roadSpanCover(x: f32, width: f32, start: f32, end: f32) -> f32 {
    let w = max(width, 1.0e-6);
    return saturate((min(x + 0.5 * w, end) - max(x - 0.5 * w, start)) / w);
}

// The length of paint from 0 to x of a pattern that paints the first `on`
// of every `period`.
fn roadDashArea(x: f32, on: f32, period: f32) -> f32 {
    let whole = floor(x / period);
    return whole * on + min(x - whole * period, on);
}

// How much of a pixel `width` wide at `x` such a pattern paints. A pixel
// that holds whole periods takes the pattern's share.
fn roadDashCover(x: f32, width: f32, on: f32, period: f32) -> f32 {
    let w = max(width, 1.0e-6);
    return saturate((roadDashArea(x + 0.5 * w, on, period) - roadDashArea(x - 0.5 * w, on, period)) / w);
}

// The paint of one line at a place of the deck: its colour code and how
// much of the pixel it covers.
fn roadLineCover(first: u32, uv: vec2f, pixel: vec2f) -> vec2f {
    let run = roadPaint[first];
    let style = roadPaint[first + 1u];
    let more = roadPaint[first + 2u];
    let along = roadSpanCover(uv.y, pixel.y, run.x, run.y);
    if (along <= 0.0) { return vec2f(0.0); }
    let share = saturate((uv.y - run.x) / (run.y - run.x));
    let off = abs(uv.x - mix(run.z, run.w, share));
    var across: f32;
    if (more.x > 0.0) {
        across = roadSpanCover(off, pixel.x, 0.5 * more.x, 0.5 * more.x + style.y);
    } else {
        across = roadSpanCover(uv.x - mix(run.z, run.w, share), pixel.x, -0.5 * style.y, 0.5 * style.y);
    }
    var dash = 1.0;
    if (style.w > 0.0) {
        dash = roadDashCover(uv.y + style.x, pixel.y, style.z, style.w);
    }
    return vec2f(more.y, along * across * dash);
}

// Whether a place of an arrow's box is paint: `along` from its tail to its
// tip and `across` to the right of its middle, in metres from the middle.
// A shaft 16 cm wide, a head at the tip for the way ahead, and a stub with
// a head of its own to each side the arrow turns to.
fn roadArrowPaint(along: f32, across: f32, size: vec2f, ways: u32) -> bool {
    let quarterLength = 0.25 * size.y;
    let quarterWidth = 0.25 * size.x;
    let ahead = (ways & 1u) != 0u;
    // With no way ahead the shaft ends at the turn.
    if (abs(across) < 0.08 && (along < 0.08 || ahead)) { return true; }
    if (ahead) {
        let t = (along - quarterLength) / quarterLength;
        if (t >= 0.0 && t <= 1.0 && abs(across) <= 0.25 * (1.0 - t)) { return true; }
    }
    for (var side = 0u; side < 2u; side++) {
        // Left is the second bit and right the third.
        if ((ways & (2u << side)) == 0u) { continue; }
        let out = across * select(-1.0, 1.0, side == 1u);
        if (abs(along) < 0.08 && out > 0.0 && out < quarterWidth) { return true; }
        let t = (out - quarterWidth) / quarterWidth;
        if (t >= 0.0 && t <= 1.0 && abs(along) <= 0.25 * (1.0 - t)) { return true; }
    }
    return false;
}

// The letters of the texts a road carries, five dots wide and seven tall,
// a row a number with its left dot the highest bit: B U S O N L Y.
const kRoadLetterRows = array<u32, 49>(
    30u, 17u, 17u, 30u, 17u, 17u, 30u,
    17u, 17u, 17u, 17u, 17u, 17u, 14u,
    15u, 16u, 16u, 14u, 1u, 1u, 30u,
    14u, 17u, 17u, 17u, 17u, 17u, 14u,
    17u, 25u, 25u, 21u, 19u, 19u, 17u,
    16u, 16u, 16u, 16u, 16u, 16u, 31u,
    17u, 17u, 10u, 4u, 4u, 4u, 4u,
);

// Whether a place of a text's box is paint. The text is BUS ONLY: two
// words one after the other along the road, the first met the first read,
// their letters standing with their tops ahead.
fn roadTextPaint(along: f32, across: f32, size: vec2f) -> bool {
    var rows = kRoadLetterRows;
    let second = along > 0.0;
    // A word takes 45 hundredths of the box's length, a tenth left between the two.
    let up = (select(along + 0.5 * size.y, along - 0.05 * size.y, second)) / (0.45 * size.y);
    if (up < 0.0 || up >= 1.0) { return false; }
    let letters = select(3u, 4u, second);
    // A letter is five dots and a dot after it: the longer word fills the width.
    let dot = size.x / 23.0;
    let columns = letters * 6u - 1u;
    let right = across + 0.5 * f32(columns) * dot;
    if (right < 0.0) { return false; }
    let column = u32(right / dot);
    if (column >= columns || column % 6u == 5u) { return false; }
    let letter = select(0u, 3u, second) + column / 6u;
    let row = 6u - min(u32(up * 7.0), 6u);
    return ((rows[letter * 7u + row] >> (4u - column % 6u)) & 1u) != 0u;
}

// A figure painted once: a stop line fills its rectangle, a crossing
// paints half of every step across it, and an arrow and a text are drawn
// dot by dot.
fn roadMarkCover(first: u32, uv: vec2f, pixel: vec2f) -> vec2f {
    let place = roadPaint[first];
    let size = roadPaint[first + 1u];
    let code = u32(size.w);
    let kind = code & 15u;
    let d = uv - place.xy;
    // Along the figure and across it: the turn is from v to the right.
    let along = d.y * place.w + d.x * place.z;
    let across = d.x * place.w - d.y * place.z;
    let alongPixel = abs(pixel.y * place.w) + abs(pixel.x * place.z);
    let acrossPixel = abs(pixel.x * place.w) + abs(pixel.y * place.z);
    var cover = roadSpanCover(along, alongPixel, -0.5 * size.y, 0.5 * size.y) * roadSpanCover(across, acrossPixel, -0.5 * size.x, 0.5 * size.x);
    if (cover <= 0.0) { return vec2f(0.0); }
    if (kind == kRoadMarkCrossing && size.z > 0.0) {
        cover *= roadDashCover(across + 0.5 * size.x, acrossPixel, 0.5 * size.z, size.z);
    } else if (kind == kRoadMarkArrow || kind == kRoadMarkText) {
        // A figure with no span to measure: four places of the pixel, the share of them that are paint.
        let detail = (code >> 4u) & 255u;
        var painted = 0.0;
        for (var tap = 0u; tap < 4u; tap++) {
            let a = along + alongPixel * select(-0.25, 0.25, (tap & 1u) == 1u);
            let b = across + acrossPixel * select(-0.25, 0.25, (tap & 2u) == 2u);
            if (abs(a) > 0.5 * size.y || abs(b) > 0.5 * size.x) { continue; }
            if (kind == kRoadMarkArrow) {
                if (roadArrowPaint(a, b, size.xy, detail)) { painted += 0.25; }
            } else if (detail == 0u && roadTextPaint(a, b, size.xy)) {
                painted += 0.25;
            }
        }
        cover = painted;
    } else if (kind != kRoadMarkStopLine && kind != kRoadMarkCrossing) {
        return vec2f(0.0);
    }
    return vec2f(f32(code >> 12u), cover);
}

fn roadHatchPoint(first: u32, point: u32) -> vec2f {
    let pair = roadPaint[first + 2u + point / 2u];
    return select(pair.xy, pair.zw, (point & 1u) == 1u);
}

// Stripes inside a ring of the deck, whose points are v and then u.
fn roadHatchCover(first: u32, uv: vec2f, pixel: vec2f) -> vec2f {
    let stripes = roadPaint[first];
    let ring = roadPaint[first + 1u];
    let count = min(u32(ring.y), kRoadMostHatchPoints);
    let at = vec2f(uv.y, uv.x);
    var inside = false;
    var last = roadHatchPoint(first, count - 1u);
    for (var point = 0u; point < count; point++) {
        let next = roadHatchPoint(first, point);
        if ((next.y > at.y) != (last.y > at.y)) {
            if (at.x < (last.x - next.x) * (at.y - next.y) / (last.y - next.y) + next.x) { inside = !inside; }
        }
        last = next;
    }
    if (!inside) { return vec2f(0.0); }
    let along = uv.y * stripes.z - uv.x * stripes.w;
    let alongPixel = abs(pixel.y * stripes.z) + abs(pixel.x * stripes.w);
    return vec2f(ring.x, roadDashCover(along, alongPixel, stripes.x, stripes.y));
}

// A surface is its material's colour, and a deck is painted over it: the
// lines, then the hatches, then the marks, each over what is under it. The
// colour takes the face's light and darkens where the shadow map says the
// sun is occluded, the fog over both.
@fragment
fn roadTileFragment(in: RoadTileFragmentIn) -> @location(0) vec4f {
    let pixel = fwidth(in.uv);
    let object = roadPaint[in.object * kRoadObjectRecords];
    let ranges = roadPaint[in.object * kRoadObjectRecords + 1u];
    let more = roadPaint[in.object * kRoadObjectRecords + 2u];
    var color = roadStyle.materials[min(u32(object.x), kRoadMaterialCount - 1u)].rgb;
    if (object.y == kRoadKindDeck) {
        let lineCount = min(u32(object.w), kRoadMostLines);
        for (var line = 0u; line < lineCount; line++) {
            let paint = roadLineCover(u32(ranges.x) + line * kRoadLineRecords, in.uv, pixel);
            color = mix(color, roadStyle.paints[min(u32(paint.x), kRoadPaintCount - 1u)].rgb, paint.y);
        }
        let hatchCount = min(u32(ranges.w), kRoadMostHatches);
        for (var hatch = 0u; hatch < hatchCount; hatch++) {
            let paint = roadHatchCover(u32(more.x) + hatch * kRoadHatchRecords, in.uv, pixel);
            color = mix(color, roadStyle.paints[min(u32(paint.x), kRoadPaintCount - 1u)].rgb, paint.y);
        }
        let markCount = min(u32(ranges.y), kRoadMostMarks);
        for (var mark = 0u; mark < markCount; mark++) {
            let paint = roadMarkCover(u32(ranges.z) + mark * kRoadMarkRecords, in.uv, pixel);
            color = mix(color, roadStyle.paints[min(u32(paint.x), kRoadPaintCount - 1u)].rgb, paint.y);
        }
    }
    let normal = normalize(in.worldNormal);
    // 1 is fully lit.
    var shadowFactor = 1.0;
    if ((u32(object.z) & kRoadTakesShadows) != 0u) {
        shadowFactor = sampleShadowFactor(shadow, shadowMap, shadowSampler, in.worldPosition, normal);
    }
    color *= roadFaceLight(normal, shadow.lightDirection.xyz) * shadowColorMultiplier(shadow, shadowFactor) * roadStyle.light.xyz;
    return vec4f(applyGroundFog(color, in.worldPosition, buildingFog), 1.0);
}
