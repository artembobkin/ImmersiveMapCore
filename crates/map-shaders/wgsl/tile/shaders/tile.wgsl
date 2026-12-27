// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

// requires: tile-shading.wgsl tile-water.wgsl ../../ground-fog/shaders/ground-fog.wgsl ../../shadows/shaders/shadow.wgsl ../../shadows/shaders/ground-shadow-receiver.wgsl ../relief/shaders/ground-relief.wgsl
// The flat map's tile geometry: the ground fills, the ground's line ribbons,
// the road buckets and the bridge overlay. A port of the Swift engine's
// Tile.metal. Prepended with tile-shading.wgsl.
//
// The Metal function constants are override constants here, so each pipeline
// variant compiles only what it draws. Every ground fragment is darkened
// by the ground shadow mask (ground-shadow-receiver.wgsl), or on the relief
// by the shadow map's windows at its raised point, and fogged.

/// The fills of a frame whose water takes the sky (tile-water.wgsl), on the
/// plane alone. The plain fills carry nothing of it.
override kTileWater: bool = false;
/// The pass carries the analytic line fields (the ribbons class, the road
/// buckets and the bridge overlay). The fills classes carry a resolved colour.
override kTileLineFields: bool = false;
/// The road ribbons: deferred (the centreline and a direction, extruded here),
/// hard-edged, ordered by their rank depth.
override kTileRoadRibbons: bool = false;
/// The road ribbons that are not opaque this frame: blended, the gaps of a
/// dashed style discarded.
override kTileRoadBlended: bool = false;
/// The roads of a frame that draws road tiles (road-tile.wgsl): a road is
/// not drawn inside the squares the draw names (TileDraw.hiddenRoadCells),
/// where a road tile draws every road as a mesh.
override kTileRoadsHidden: bool = false;
/// The flattened ground raised by a heightmap (GroundReliefStore): the
/// vertex rises by the terrain's height under it, read from the relief's
/// texture (ground-relief.wgsl). The fills on the relief shade their slopes
/// (groundReliefHillshade) and darken where the terrain hides the sky.
override kTileGroundRelief: bool = false;

struct Camera {
    matrix: mat4x4f,
    eye: vec3f,
}

/// One draw, read at the draw's instance index (its firstInstance): the tile's model matrix and its place in the rank-depth band
/// (the group's offset, and the step from one style rank to the next, 0 for a
/// flattened ground whose fills overlap nowhere).
struct TileDraw {
    model: mat4x4f,
    depthOffset: f32,
    depthRankStep: f32,
    // The slot the other tile shaders' draws keep their alpha scale in. For
    // the roads (kTileRoadsHidden) the cells of the tile no road is drawn in,
    // a whole number: the tile is four cells by four, and the cell `x` from
    // the west and `y` from the north is the bit `y * 4 + x`.
    hiddenRoadCells: f32,
    // Tile units per layout point at the source tile's nominal display scale:
    // the dash pattern stays anchored to the geometry (the Swift LineDashUniform).
    dashUnitsPerPoint: f32,
}

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var<uniform> overviewFade: OverviewFade;
@group(0) @binding(2) var<uniform> groundFog: GroundFog;
@group(1) @binding(0) var<storage, read> draws: array<TileDraw>;
// The frame's palette (tile-shading.wgsl, `kTilePaletteBinding`): the colour
// every style names, resolved for the frame.
@group(0) @binding(9) var<storage, read> palette: array<vec4f>;
@group(2) @binding(0) var<storage, read> styles: array<Style>;
@group(2) @binding(1) var<storage, read> styleZoomFades: array<vec2f>;
@group(2) @binding(2) var<storage, read> lineStyles: array<LineStyle>;

// The flat rank-depth step, one value with the sphere's.
const kFlatTileLayerDepthStep: f32 = 3.2e-6;
// The camera's near plane in view units (RenderCamera.nearPlane).
const kFlatCameraNearPlane: f32 = 0.01;
// The scale the camera's projection applies to the z of everything real: the
// ground divides it out and applies its own layer's scale.
const kFlatRealDepthScale: f32 = 1.0 - 1536.0 * kFlatTileLayerDepthStep;
// The farthest a deferred ribbon's vertex moves, in tile units.
const kTileDeferredRibbonMaximumUnits: f32 = 1024.0;
// The narrowest a road ribbon is extruded, in pixels from the centreline.
const kTileRoadMinimumHalfWidthPx: f32 = 0.5;
// The style ranks of one road band: a style past the last shares it.
const kTileRoadBandRanks: f32 = 12.0;
// The side of a tile's square in its own units (tile-parse, TILE_EXTENT).
const kTileExtent: f32 = 4096.0;
// How far past its tile's square a blended road is still drawn
// (tileRoadFragment), in tile units and in pixels, added: enough that no
// pixel on the seam of two tiles is left to neither, each finding the seam
// through its own matrix a thousandth of a unit apart, and little enough
// that a pixel's centre seldom falls where both draw.
const kTileRoadSeamOverlapUnits: f32 = 1.0 / 256.0;
const kTileRoadSeamOverlapPx: f32 = 1.0 / 1024.0;
// The ground relief's depth (kTileGroundRelief): a hill has to hide the
// buildings behind it, so a flattened tile raised by its terrain keeps the
// real geometry's depth scale, which the camera applied (kFlatRealDepthScale
// is not divided out), and its band shrinks to a quarter and sits two steps
// behind the real geometry: the ground loses to a wall's base at its own
// depth as before, the roads and the lines over it keep their order among
// themselves. The pipelines give the roads and the lines over such a ground
// a slope-scaled depth bias, which keeps them over it where their triangles
// sample the terrain apart from the ground's.
const kReliefBandScale: f32 = 0.25;
const kReliefGroundBehind: f32 = 2.0 * kFlatTileLayerDepthStep;

struct VertexIn {
    @location(0) position: vec2f,
    @location(1) styleIndex: u32,
    @location(2) lineDistance: i32,
    @location(3) lineParameter: i32,
    @location(4) normal: vec2f,
}

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPos: vec3f,
    @location(1) color: vec4f,
    @location(2) @interpolate(flat) styleIndex: u32,
    @location(3) lineDistance: f32,
    @location(4) lineParameterRaw: f32,
    // The fills of a frame with the water's sky say here whether they are
    // water, 1 or 0 (kTileWater): a fill has no deferred edge.
    @location(5) @interpolate(flat) deferredEdgePx: f32,
    @location(6) widthAxis: vec2f,
    @location(7) @interpolate(flat) drawIndex: u32,
    // Where the point lies in the terrain its slopes are shaded by (the relief's fills).
    @location(8) reliefUV: vec2f,
    // Where the point lies in its tile, in tile units: a blended road is cut
    // at its tile's square by it (tileRoadFragment).
    @location(9) tilePosition: vec2f,
    // The depth of a blended road on the plane, as a function of the pixel
    // (tileRoadPlaneDepth): the same for every vertex of its rank.
    @location(10) @interpolate(flat) planeDepth: vec3f,
}

/// The depth of the ground's plane at a pixel, scaled by a layer's rank: the
/// three numbers `depth = dot(planeDepth, vec3f(ndc, 1.0))` reads it by.
///
/// The depth of a plane is linear across the screen, so it can be told from
/// the pixel alone. A blended road writes this in place of the depth its
/// triangle interpolates (tileRoadBlendedFragment): two triangles of one
/// rank over one pixel then carry the same depth to the last bit, whatever
/// tile and whatever road each belongs to, and the test that fails an equal
/// depth lets one of them through. The interpolated depths of two such
/// triangles differ by a rounding, now one way and now the other.
///
/// The plane's points map to the clip space by the camera's columns of the
/// two ground axes and of the origin: `(x, y, w) = A * (X, Y, 1)` and
/// `z = dot(zRow, (X, Y, 1))`, so `z / w = dot(transpose(inverse(A)) * zRow, (x / w, y / w, 1))`.
fn tileRoadPlaneDepth(planeZ: f32, depthScale: f32) -> vec3f {
    let c0 = camera.matrix[0];
    let c1 = camera.matrix[1];
    let c3 = camera.matrix[3] + camera.matrix[2] * planeZ;
    let a0 = vec3f(c0.x, c0.y, c0.w);
    let a1 = vec3f(c1.x, c1.y, c1.w);
    let a2 = vec3f(c3.x, c3.y, c3.w);
    let zRow = vec3f(c0.z, c1.z, c3.z);
    let b0 = cross(a1, a2);
    let b1 = cross(a2, a0);
    let b2 = cross(a0, a1);
    let determinant = dot(a0, b0);
    return (b0 * zRow.x + b1 * zRow.y + b2 * zRow.z) * (depthScale / determinant);
}

@vertex
fn tileVertex(in: VertexIn, @builtin(instance_index) drawIndex: u32) -> VertexOut {
    let draw = draws[drawIndex];
    var localPosition = in.position;
    var deferredEdgePx = 0.0;
    var widthAxis = vec2f(0.0);
    let model = draw.model;
    if (kTileLineFields) {
        // A deferred ribbon: the vertex is a point of the centreline and
        // carries the direction to extrude along, by the style's width
        // resolved in pixels right here.
        var normal = in.normal;
        if (dot(normal, normal) > 0.25) {
            normal = normalize(normal);
            widthAxis = normal;
            let lineStyle = lineStyles[in.styleIndex];
            let clipCentre = camera.matrix * (model * vec4f(localPosition, 0.0, 1.0));
            let clipAlong = camera.matrix * (model * vec4f(normal, 0.0, 0.0));
            let w0 = max(clipCentre.w, kFlatCameraNearPlane);
            let w1 = max(clipCentre.w + clipAlong.w, kFlatCameraNearPlane);
            let screenSpan = ((clipCentre.xy + clipAlong.xy) / w1 - clipCentre.xy / w0) * overviewFade.viewportSizePx * 0.5;
            let pixelsPerUnit = max(length(screenSpan), 1e-4);
            deferredEdgePx = tileLineEdgePixels(lineStyle, pixelsPerUnit, overviewFade.pixelsPerPoint, overviewFade.cameraZoom);
            var isotropicPixelsPerUnit = pixelsPerUnit;
            let modelScale = max(length(model[0].xyz), 1e-9);
            let groundWidths = overviewFade.pointWidthReferenceDepth > 0.0 && overviewFade.pointWidthCentrePixelsPerWorldUnit > 0.0;
            if (groundWidths) {
                isotropicPixelsPerUnit = max(overviewFade.pointWidthCentrePixelsPerWorldUnit * overviewFade.pointWidthReferenceDepth / w0 * modelScale, 1e-4);
            }
            var units: f32;
            if (lineStyle.widthPoints > 0.0 && groundWidths) {
                // A point-locked width lies on the ground: one ground half-width
                // per style, stated directly in tile units.
                units = deferredEdgePx / overviewFade.pointWidthCentrePixelsPerWorldUnit / modelScale;
            } else {
                var rimEdgePx = deferredEdgePx;
                if (lineStyle.widthPoints > 0.0) {
                    rimEdgePx *= tilePointWidthPerspectiveScale(overviewFade, w0, normal, clipCentre.xy / w0);
                }
                units = rimEdgePx / pixelsPerUnit;
            }
            if (kTileRoadRibbons) {
                units = max(units, kTileRoadMinimumHalfWidthPx / isotropicPixelsPerUnit);
            } else {
                units += kTileDeferredRibbonFeatherPx / isotropicPixelsPerUnit;
            }
            units = min(units, kTileDeferredRibbonMaximumUnits);
            localPosition += normal * units;
        }
    }
    var worldPosition = model * vec4f(localPosition, 0.0, 1.0);
    if (kTileGroundRelief) {
        worldPosition.z += groundReliefLift(localPosition);
    }
    var out: VertexOut;
    out.position = camera.matrix * worldPosition;
    // The flat surface lies on one plane: its depth is the projection's z of
    // that plane scaled by the layer's rank, under the real geometry's scale.
    var styleRank = f32(in.styleIndex);
    if (kTileRoadRibbons) {
        styleRank = min(styleRank, kTileRoadBandRanks - 1.0);
    }
    let layerDepthScale = 1.0 - draw.depthOffset - styleRank * draw.depthRankStep - kFlatTileLayerDepthStep;
    if (kTileGroundRelief) {
        out.position.z *= 1.0 + kReliefGroundBehind - (1.0 - layerDepthScale) * kReliefBandScale;
        out.reliefUV = groundReliefShadingUV(localPosition);
    } else {
        out.position.z *= layerDepthScale / kFlatRealDepthScale;
        out.reliefUV = vec2f(0.0);
    }
    out.worldPos = worldPosition.xyz;
    out.tilePosition = localPosition;
    out.planeDepth = vec3f(0.0);
    if (kTileRoadBlended && !kTileGroundRelief) {
        out.planeDepth = tileRoadPlaneDepth(worldPosition.z, layerDepthScale / kFlatRealDepthScale);
    }
    out.styleIndex = in.styleIndex;
    out.lineParameterRaw = f32(in.lineParameter);
    out.lineDistance = f32(in.lineDistance) / 127.0;
    out.deferredEdgePx = deferredEdgePx;
    out.widthAxis = widthAxis;
    out.drawIndex = drawIndex;
    out.color = vec4f(0.0);
    if (kTileRoadRibbons) {
        // The road's colour is final here: the palette's, with its fade and ramp alpha.
        var color = palette[styles[in.styleIndex].paletteIndex];
        color.a *= tileStyleFade(styleZoomFades[in.styleIndex], overviewFade.cameraZoom);
        color.a *= tilePointWidthRampAlpha(lineStyles[in.styleIndex], overviewFade.cameraZoom);
        out.color = color;
        // A road invisible this frame is cut whole: every vertex of its
        // polygons shares its style, so pushing them out of the clip volume
        // drops its triangles (the Swift clip distance).
        if (color.a <= 0.0) {
            out.position = vec4f(0.0, 0.0, -2.0, 1.0);
        }
    } else if (!kTileLineFields) {
        // The fills fold the zoom fade into the colour here.
        let style = styles[in.styleIndex];
        var color = palette[style.paletteIndex];
        color.a *= tileStyleFade(styleZoomFades[in.styleIndex], overviewFade.cameraZoom);
        out.color = color;
        if (kTileWater) {
            out.deferredEdgePx = tileStyleIsWater(style);
        }
    }
    return out;
}

/// The point-locked width of a deferred ribbon at this pixel's depth.
/// `position.w` is one over the view depth.
fn tileFragmentDeferredEdgePx(in: VertexOut) -> f32 {
    var deferredEdgePx = in.deferredEdgePx;
    if (deferredEdgePx > 0.0 && lineStyles[in.styleIndex].widthPoints > 0.0) {
        let ndc = in.position.xy / max(overviewFade.viewportSizePx, vec2f(1.0)) * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
        deferredEdgePx *= tilePointWidthPerspectiveScale(overviewFade, 1.0 / max(in.position.w, 1e-6), in.widthAxis, ndc);
    }
    return deferredEdgePx;
}

/// The fills and the ribbons. Nothing discards: a retained substitute is kept
/// out of covered slots by the tile-priority stencil test.
fn tileFragmentColor(in: VertexOut) -> vec4f {
    let draw = draws[in.drawIndex];
    if (kTileLineFields) {
        let edgePx = tileFragmentDeferredEdgePx(in);
        return tileLineFragmentColor(palette[styles[in.styleIndex].paletteIndex], styleZoomFades[in.styleIndex], lineStyles[in.styleIndex],
                                     in.lineDistance, in.lineParameterRaw, overviewFade, draw.dashUnitsPerPoint, edgePx);
    }
    return in.color;
}

/// The shadow over a ground fragment: the plane's mask at its pixel, or on
/// the relief the shadow map's windows at the raised point itself (the mask
/// is the plane's shadow).
fn tileShadowMultiplier(in: VertexOut) -> vec3f {
    if (kTileGroundRelief) {
        return tileReliefShadowMultiplier(in.worldPos);
    }
    return tileGroundShadowMultiplier(in.position);
}

@fragment
fn tileFragment(in: VertexOut) -> @location(0) vec4f {
    let color = tileFragmentColor(in);
    var rgb = color.rgb;
    if (kTileWater) {
        return vec4f(tileWaterPlane(in.worldPos, rgb, in.deferredEdgePx, in.position), color.a);
    }
    if (kTileGroundRelief && !kTileLineFields) {
        rgb = groundReliefHillshade(rgb, in.reliefUV, in.worldPos);
        rgb = groundReliefOcclude(rgb, in.reliefUV);
    }
    let shaded = rgb * tileShadowMultiplier(in);
    return vec4f(applyGroundFog(shaded, in.worldPos, groundFog), color.a);
}

/// The road ribbons: the geometry is the road, so there is no coverage. Which
/// road owns a pixel is the depth test's work, over the rank the vertex wrote.
///
/// A road runs past its tile's square, so that two tiles overlap and show no
/// seam (tile-parse, the separate-road path), and the neighbour draws the
/// same road there at the same rank. The depth test cannot tell the two
/// apart: each tile's depth comes through its own matrix, so the second is
/// now a hair nearer and now a hair farther, and a blended road was painted
/// twice in patches that moved with the camera. So a blended road is drawn
/// inside its tile's square alone, where the neighbour's copy is cut the
/// same way. An opaque road keeps its overlap: painted twice, it is the
/// same colour.
fn tileRoadFragmentColor(in: VertexOut) -> vec4f {
    let draw = draws[in.drawIndex];
    var color = in.color;
    if (kTileRoadBlended) {
        // The derivative before the discard: fwidth needs the whole quad.
        let parameterSpan = fwidth(in.lineParameterRaw);
        let seamReach = fwidth(in.tilePosition) * kTileRoadSeamOverlapPx + kTileRoadSeamOverlapUnits;
        if (any(in.tilePosition < -seamReach) || any(in.tilePosition > vec2f(kTileExtent) + seamReach)) {
            discard;
        }
        let lineStyle = lineStyles[in.styleIndex];
        if (lineStyle.dashLengthPoints > 0.0 && parameterSpan > 2e-5) {
            let unitScale = select(draw.dashUnitsPerPoint, 1.0, lineStyle.dashInTileUnits > 0.0);
            let dashUnits = lineStyle.dashLengthPoints * unitScale;
            let gapUnits = lineStyle.dashGapPoints * unitScale;
            if (dashUnits > 0.0 && gapUnits > 0.0 && tileDashEdgeDistance(in.lineParameterRaw * 0.5, dashUnits, dashUnits + gapUnits) < 0.0) {
                discard;
            }
        }
    } else {
        color.a = 1.0;
    }
    if (kTileRoadsHidden) {
        // After every derivative above. A road past its tile's square is of
        // the cell at the edge. The tile's own y runs north from its south
        // edge, and the cells are counted from the north.
        let cell = vec2u(clamp(in.tilePosition / kTileExtent * 4.0, vec2f(0.0), vec2f(3.0)));
        if (((u32(draw.hiddenRoadCells) >> ((3u - cell.y) * 4u + cell.x)) & 1u) != 0u) {
            discard;
        }
    }
    let shaded = color.rgb * tileShadowMultiplier(in);
    return vec4f(applyGroundFog(shaded, in.worldPos, groundFog), color.a);
}

@fragment
fn tileRoadFragment(in: VertexOut) -> @location(0) vec4f {
    return tileRoadFragmentColor(in);
}

struct RoadBlendedOut {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
}

/// The blended road ribbons on the plane: the colour, and the depth of the
/// plane at the pixel in place of the triangle's (tileRoadPlaneDepth), so
/// that a pixel takes one fragment of a rank. On the relief the ground is
/// no plane, and the blended roads draw by tileRoadFragment.
@fragment
fn tileRoadBlendedFragment(in: VertexOut) -> RoadBlendedOut {
    let ndc = in.position.xy / max(overviewFade.viewportSizePx, vec2f(1.0)) * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    var out: RoadBlendedOut;
    out.color = tileRoadFragmentColor(in);
    out.depth = clamp(dot(in.planeDepth, vec3f(ndc, 1.0)), 0.0, 1.0);
    return out;
}
