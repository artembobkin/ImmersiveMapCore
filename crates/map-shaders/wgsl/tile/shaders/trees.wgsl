// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT
// requires: ../../shadows/shaders/shadow.wgsl ../../ground-fog/shaders/ground-fog.wgsl standing-frame.wgsl

// The trees of the flat map, a port of the Swift engine's Trees.metal: the
// tree model (TreeModelContents) drawn once per tree of a tile. A tree is
// turned about its trunk, scaled so the model's height spans the tree's
// height in tile units and stood at its point, all in the tile's space,
// then taken into the world by the tile's matrix as the buildings are.
//
// A tree far from the camera draws as a quad with a picture of its model
// (treeSpriteVertex): the pictures are drawn once a kind, from several
// heights of the camera and several sides of the tree
// (map_frame::tree_pictures), and hold no colour, only where each point
// faces and where in the tree it lies, so a sprite is coloured and lit as
// the model is.
//
// A tree's shadow is a quad with the silhouette of its kind laid on the
// ground along the sun's rays, written into the ground shadow mask's pass
// (ground-shadow-mask.wgsl) after its fullscreen triangle, with a minimum
// blend: the darker of two shadows stands where they cross, so nothing darkens
// twice. No caster pass of the shadow map.

// The tile the instances of a draw stand in and the kind of tree they are (a
// dynamic offset a draw): the tile's matrix, what a unit of a tree's height is
// in the model's metres, times the tile's rise, which of the tile's trees the
// draw takes (0 all, else 1 plus the treeSide it takes), and the palette the
// model is coloured in. 128 bytes.
struct TreeTile {
    modelMatrix: mat4x4f,
    heightScale: f32,
    share: u32,
    padding0: f32,
    padding1: f32,
    crownColor: vec4f,
    crownShadeColor: vec4f,
    trunkColor: vec4f,
}

@group(1) @binding(0) var<uniform> treeTile: TreeTile;

// The model's 20-byte vertex: the position in metres, the normal, and the
// shading (x how far up its part the point lies, y 1 on the trunk).
// The tree's 16-byte instance of the tile's arena: the point, the height in
// tile units, the turn in the low 16 bits and the tint in the next 8.
struct TreeVertexIn {
    @location(0) position: vec3f,
    @location(1) normal: vec4f,
    @location(2) shading: vec4f,
    @location(3) instancePosition: vec2f,
    @location(4) instanceHeight: f32,
    @location(5) instancePacked: u32,
}

struct TreeVertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPosition: vec3f,
    @location(1) worldNormal: vec3f,
    @location(2) color: vec3f,
}

fn treeTurned(point: vec2f, sinTurn: f32, cosTurn: f32) -> vec2f {
    return vec2f(point.x * cosTurn - point.y * sinTurn, point.x * sinTurn + point.y * cosTurn);
}

// Whether the draw leaves a tree to the other kind its tile stands. Which
// half a tree is of is the top bit of its packed word times 0x9E3779B1
// (map_frame::trees::tree_side).
fn treeIsOfOtherKind(packed: u32) -> bool {
    return treeTile.share != 0u && ((packed * 0x9E3779B1u) >> 31u) != treeTile.share - 1u;
}

@vertex
fn treeVertex(in: TreeVertexIn) -> TreeVertexOut {
    let turn = f32(in.instancePacked & 0xFFFFu) / 65535.0 * 6.283185307;
    let tint = f32((in.instancePacked >> 16u) & 0xFFu) / 255.0;
    let sinTurn = sin(turn);
    let cosTurn = cos(turn);
    let scale = in.instanceHeight * treeTile.heightScale;
    let local = in.position * scale;
    let placed = vec3f(treeTurned(local.xy, sinTurn, cosTurn) + in.instancePosition, local.z);
    let worldPosition = treeTile.modelMatrix * vec4f(placed, 1.0);
    let turnedNormal = vec3f(treeTurned(in.normal.xy, sinTurn, cosTurn), in.normal.z);
    let m = treeTile.modelMatrix;
    let normalMatrix = mat3x3f(m[0].xyz, m[1].xyz, m[2].xyz);

    var out: TreeVertexOut;
    // Every vertex at one point: nothing is rasterised.
    out.position = select(camera.matrix * worldPosition, vec4f(0.0, 0.0, 0.0, 1.0), treeIsOfOtherKind(in.instancePacked));
    out.worldPosition = worldPosition.xyz;
    out.worldNormal = normalize(normalMatrix * turnedNormal);
    // The palette's colours by the point's part and depth in the crown, the
    // tint a shade darker to a shade lighter, so a wood is not one green.
    let crown = mix(treeTile.crownShadeColor.rgb, treeTile.crownColor.rgb, in.shading.x);
    let trunk = treeTile.trunkColor.rgb * (0.85 + 0.2 * in.shading.x);
    let color = select(crown, trunk, in.shading.y > 0.5);
    out.color = color * (0.86 + 0.28 * tint);
    return out;
}

// A soft directional light over the palette's colours: the sun side a
// little brighter, so the crown reads as a volume and its underside keeps
// its green. No shadow map: the trees are not in it.
@fragment
fn treeFragment(in: TreeVertexOut) -> @location(0) vec4f {
    let normal = normalize(in.worldNormal);
    let diffuse = max(dot(normal, treeFrame.lightDirection.xyz), 0.0);
    let shade = 0.68 + 0.26 * diffuse + 0.06 * saturate(normal.z);
    return vec4f(applyGroundFog(in.color * shade, in.worldPosition, buildingFog), 1.0);
}

// The pictures of a draw's kind of tree, in the model's metres
// (map_frame::tree_pictures::TreeKindPictures::uniform_floats). 64 bytes.
struct TreeKind {
    // The pictures' radius about the trunk, the model's height, and the
    // height of the crown's middle, which a sprite's plane passes through.
    spriteShape: vec4f,
    // How many heights of the camera the sprite has pictures from, and how
    // many sides of the tree at each.
    views: vec4f,
    // The unit direction the shadow falls in, then how far a point slides
    // towards the sun for each metre of its height.
    shadowAxis: vec4f,
    // The pictures' radius, and how far the top's shadow falls from the foot.
    shadowExtent: vec4f,
}

@group(2) @binding(0) var<uniform> treeKind: TreeKind;
// Where each point of the tree faces, in the picture's own axes (right, up,
// towards the camera), the alpha the tree's cover. A layer a view.
@group(2) @binding(1) var treeNormals: texture_2d_array<f32>;
// How far up its part a point lies, and whether it is of the trunk.
@group(2) @binding(2) var treeShading: texture_2d_array<f32>;
// The kind's shadow on the ground under this frame's sun.
@group(2) @binding(3) var treeShadowPicture: texture_2d<f32>;
@group(2) @binding(4) var treePictureSampler: sampler;

// A quad's draw: no model, the tile's tree instances alone.
struct TreeQuadIn {
    @builtin(vertex_index) vertexIndex: u32,
    @location(3) instancePosition: vec2f,
    @location(4) instanceHeight: f32,
    @location(5) instancePacked: u32,
}

// The corner of a quad drawn as a strip of four: x across, y along.
fn treeQuadCorner(vertexIndex: u32) -> vec2f {
    return vec2f(f32(vertexIndex & 1u), f32(vertexIndex >> 1u));
}

struct TreeSpriteVertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPosition: vec3f,
    @location(1) uv: vec2f,
    @location(2) @interpolate(flat) right: vec3f,
    @location(3) @interpolate(flat) up: vec3f,
    @location(4) @interpolate(flat) tint: f32,
    @location(5) @interpolate(flat) layer: u32,
}

// A tree as a picture: a quad in the plane through the crown's middle that
// faces the camera, as wide as the pictures and as tall as the model seen
// from the camera's height. Which height's pictures a tree takes is its own
// throw between the two nearest, so a wood changes pictures tree by tree
// as the camera tilts, and which side is the tree's turn seen from where
// the camera stands.
@vertex
fn treeSpriteVertex(in: TreeQuadIn) -> TreeSpriteVertexOut {
    let radius = treeKind.spriteShape.x;
    let height = treeKind.spriteShape.y;
    let centreHeight = treeKind.spriteShape.z;
    let scale = in.instanceHeight * treeTile.heightScale * length(treeTile.modelMatrix[0].xyz);
    let foot = (treeTile.modelMatrix * vec4f(in.instancePosition, 0.0, 1.0)).xyz;

    let toTree = foot + vec3f(0.0, 0.0, centreHeight * scale) - camera.eye;
    let span = length(toTree.xy);
    var ahead = vec2f(0.0, 1.0);
    if (span > 1e-6) {
        ahead = toTree.xy / span;
    }
    let chance = f32((in.instancePacked * 0x9E3779B1u) >> 24u) / 256.0;
    let lastElevation = treeKind.views.x - 1.0;
    let tilt = clamp(atan2(-toTree.z, span) / 1.570796327, 0.0, 1.0) * lastElevation;
    let elevationIndex = min(floor(tilt + chance), lastElevation);
    let elevation = elevationIndex / max(lastElevation, 1.0) * 1.570796327;
    let sinElevation = sin(elevation);
    let cosElevation = cos(elevation);

    let turn = f32(in.instancePacked & 0xFFFFu) / 65535.0;
    let side = turn + 0.25 - atan2(ahead.y, ahead.x) / 6.283185307;
    let azimuthIndex = floor(fract(side + 0.5 / treeKind.views.y) * treeKind.views.y);

    let right = vec3f(ahead.y, -ahead.x, 0.0);
    let up = vec3f(ahead * sinElevation, cosElevation);
    let away = vec3f(ahead * cosElevation, -sinElevation);
    let corner = treeQuadCorner(in.vertexIndex);
    let across = (corner.x * 2.0 - 1.0) * radius;
    let along = mix(-radius * sinElevation, radius * sinElevation + height * cosElevation, corner.y);
    let worldPosition = foot + scale * (right * across + up * along - away * (centreHeight * sinElevation));

    var out: TreeSpriteVertexOut;
    out.position = select(camera.matrix * vec4f(worldPosition, 1.0), vec4f(0.0, 0.0, 0.0, 1.0), treeIsOfOtherKind(in.instancePacked));
    out.worldPosition = worldPosition;
    out.uv = vec2f(corner.x, 1.0 - corner.y);
    out.right = right;
    out.up = up;
    out.tint = f32((in.instancePacked >> 16u) & 0xFFu) / 255.0;
    out.layer = u32(elevationIndex * treeKind.views.y + azimuthIndex);
    return out;
}

// The model's colours and light over the picture: nothing where the picture
// has no tree.
@fragment
fn treeSpriteFragment(in: TreeSpriteVertexOut) -> @location(0) vec4f {
    let facing = textureSample(treeNormals, treePictureSampler, in.uv, in.layer);
    let part = textureSample(treeShading, treePictureSampler, in.uv, in.layer).rg;
    if (facing.a < 0.5) {
        discard;
    }
    let local = facing.rgb * 2.0 - 1.0;
    let normal = normalize(in.right * local.x + in.up * local.y + cross(in.right, in.up) * local.z);

    let crown = mix(treeTile.crownShadeColor.rgb, treeTile.crownColor.rgb, part.x);
    let trunk = treeTile.trunkColor.rgb * (0.85 + 0.2 * part.x);
    let base = select(crown, trunk, part.y > 0.5) * (0.86 + 0.28 * in.tint);

    let diffuse = max(dot(normal, treeFrame.lightDirection.xyz), 0.0);
    let shade = 0.68 + 0.26 * diffuse + 0.06 * saturate(normal.z);
    return vec4f(applyGroundFog(base * shade, in.worldPosition, buildingFog), 1.0);
}

// A tree's shadow on the ground: a quad along the direction the shadow
// falls in, from a radius behind the foot to a radius past where the top's
// shadow lands, with the kind's silhouette on it.
struct TreeShadowVertexOut {
    @builtin(position) position: vec4f,
    @location(0) worldPoint: vec2f,
    @location(1) uv: vec2f,
}

@vertex
fn treeShadowVertex(in: TreeQuadIn) -> TreeShadowVertexOut {
    let fall = treeKind.shadowAxis.xy;
    let radius = treeKind.shadowExtent.x;
    let corner = treeQuadCorner(in.vertexIndex);
    let local = fall * mix(-radius, radius + treeKind.shadowExtent.y, corner.y)
        + vec2f(-fall.y, fall.x) * ((corner.x * 2.0 - 1.0) * radius);
    let point = in.instancePosition + local * (in.instanceHeight * treeTile.heightScale);
    let worldPosition = treeTile.modelMatrix * vec4f(point, 0.0, 1.0);
    var out: TreeShadowVertexOut;
    out.position = select(camera.matrix * worldPosition, vec4f(0.0, 0.0, 0.0, 1.0), treeIsOfOtherKind(in.instancePacked));
    out.worldPoint = worldPosition.xy;
    out.uv = vec2f(corner.x, 1.0 - corner.y);
    return out;
}

// The factor the mask holds in shadow, faded with the distance as the shadow
// map's shadows are. The pipeline keeps the smaller of it and what the mask
// has.
@fragment
fn treeShadowFragment(in: TreeShadowVertexOut) -> @location(0) vec4f {
    let cover = textureSample(treeShadowPicture, treePictureSampler, in.uv).r;
    return vec4f(1.0 - cover * shadow.eyeAndStrength.w * shadowCascadeBlend(shadow, in.worldPoint).y, 0.0, 0.0, 1.0);
}
