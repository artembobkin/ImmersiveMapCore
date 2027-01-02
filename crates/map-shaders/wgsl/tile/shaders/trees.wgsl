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
// A model's vertex is one of five kinds (map-assets' trees/README.md, the
// model's format): a plain or a painted surface, a cap of the crown that
// turns to the viewer, a palm's frond laid in the viewer's plane and a thin
// branch that keeps a least width. The crown and the bark are painted with
// the kind's brush, which moves a point along its part's gradient and never
// cuts the shape. A tree is a little wider or taller than its model by its
// own chance (treeStretch), its sprite and its shadow with it.
//
// A tree's shadow is a quad with the silhouette of its kind laid on the
// ground along the sun's rays, written into the ground shadow mask's pass
// (ground-shadow-mask.wgsl) after its fullscreen triangle, with a minimum
// blend: the darker of two shadows stands where they cross, so nothing darkens
// twice. No caster pass of the shadow map.

// The tile the instances of a draw stand in and the kind of tree they are (a
// dynamic offset a draw): the tile's matrix, what a unit of a tree's height is
// in the model's metres, times the tile's rise, which of the tile's trees the
// draw takes (0 all, else 1 plus the treeSide it takes), how far the camera
// looks straight down (treeOverheadPosition), the reduction for new
// trees at the zoom boundary, and the palette. 128 bytes.
struct TreeTile {
    modelMatrix: mat4x4f,
    heightScale: f32,
    share: u32,
    overhead: f32,
    infillReduction: f32,
    crownColor: vec4f,
    crownShadeColor: vec4f,
    trunkColor: vec4f,
}

@group(1) @binding(0) var<uniform> treeTile: TreeTile;

// The model's 20-byte vertex: the position in metres, the normal's four
// signed bytes and the shading's four unsigned ones. Except on a frond or a
// branch, shading.xy is how far up its part the point lies and whether it
// is wood. What the rest means is the vertex's kind (treeIsCap,
// treeIsFrond, treeIsBranch), a painted surface's shading.zw its place on
// the brush.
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
    // How far up its part the point lies, and whether it is of the trunk.
    @location(2) part: vec2f,
    // The point's place on the brush.
    @location(3) leaf: vec2f,
    @location(4) @interpolate(flat) tint: f32,
}

// The kind's brush, bound for the models alone, which take none of the
// kind's pictures: an entry point reads this group as the brush or as the
// pictures below, never both. One channel with its mip levels
// (map_frame::tree_brush), sampled repeated.
@group(2) @binding(0) var treeBrush: texture_2d<f32>;
@group(2) @binding(1) var treeBrushSampler: sampler;

// The radius a cap's shading.z counts in, in the model's metres.
const treeCapRadiusUnit = 4.0;
// How far a cap's middle stands out towards the viewer, in its radii, so
// two caps that cross trade places along a curve and not at once.
const treeCapBulge = 0.5;
// What a frond's outlines count in, in the model's metres: the one seen
// from the side across and up, the one seen from above both ways.
const treeFrondSideUnit = vec2f(3.35, 2.40);
const treeFrondTopUnit = 3.35;
// How far a brush's lightest and darkest strokes move a point along its
// part's gradient, in gradients.
const treeBrushStrength = 1.09;

fn treeTurned(point: vec2f, sinTurn: f32, cosTurn: f32) -> vec2f {
    return vec2f(point.x * cosTurn - point.y * sinTurn, point.x * sinTurn + point.y * cosTurn);
}

// Only turn and tint decide the kind and sprite view. The top byte
// carries detail flags (map_frame::trees::tree_side).
fn treeChance(packed: u32) -> u32 {
    return (packed & 0x00FFFFFFu) * 0x9E3779B1u;
}

fn treeIsOfOtherKind(packed: u32) -> bool {
    return treeTile.share != 0u && (treeChance(packed) >> 31u) != treeTile.share - 1u;
}

// New trees share one scale at a given zoom. Scale the whole tree
// about its foot, including the sprite and the ground shadow.
fn treeScale(height: f32, packed: u32) -> f32 {
    let reduction = treeTile.infillReduction * f32(packed >> 31u);
    return height * treeTile.heightScale * (1.0 - reduction);
}

// How a tree differs from its model: how much wider and how much taller it
// stands, by its own chance, so a wood is not one tree many times. The
// model, the sprite and the shadow are all stretched by the same two numbers.
fn treeStretch(packed: u32) -> vec2f {
    let chance = (packed & 0x00FFFFFFu) * 0x85EBCA6Bu;
    let slender = f32((chance >> 8u) & 0xFFu) / 255.0;
    let size = mix(0.85, 1.15, f32((chance >> 20u) & 0xFFu) / 255.0);
    return size * vec2f(mix(1.2, 0.85, slender), mix(0.85, 1.2, slender));
}

// A cap of the crown: the normal's fourth byte 0 and a radius.
fn treeIsCap(normal: vec4f, shading: vec4f) -> bool {
    return normal.w == 0.0 && shading.z > 0.0;
}

// A palm's frond: the normal's fourth byte below 0.
fn treeIsFrond(normal: vec4f) -> bool {
    return normal.w < 0.0;
}

// A branch that carries its outline: the least angular radius in hundredths
// of a milliradian (the normal's fourth byte, 1 to 126), the most it widens
// in centimetres (shading.z's byte) and its own radius in metres (shading.w).
fn treeIsBranch(normal: vec4f) -> bool {
    return normal.w > 0.0 && normal.w < 1.0;
}

// A vertex of a cap, stood about the cap's centre for a viewer: where it
// lies from the centre in the cap's radii, where it faces, how far up the
// crown it is and its place on the brush.
struct TreeCapPoint {
    offset: vec3f,
    normal: vec3f,
    crownHeight: f32,
    leaf: vec2f,
}

// A cap's centre from the middle of the crown, in the cap's radii and the
// model's space. The crown height follows from the vertical radius.
fn treeCapFromCrownMiddle(position: vec3f, normal: vec4f, shading: vec4f) -> vec3f {
    let radius = shading.z * treeCapRadiusUnit;
    let height = (shading.x - 0.5) / max(shading.w, 1e-3);
    return vec3f(position.xy / radius, height * (1.0 - normal.z));
}

// The cap's vertex for a viewer in the direction `towardViewer`. It faces
// away from the crown's middle (`fromCrownMiddle`, the cap's centre from
// there in the cap's radii and the viewer's space), so the light falls on
// the crown as on one body and the caps do not read as balls apart.
fn treeCapPoint(normal: vec4f, shading: vec4f, towardViewer: vec3f, fromCrownMiddle: vec3f) -> TreeCapPoint {
    // Face the eye in the space where the cap is round. Compress the
    // result along the trunk, so a flat crown still looks full from above.
    let aspect = 1.0 - normal.z;
    let toward = normalize(vec3f(towardViewer.xy * aspect, towardViewer.z));
    let fromMiddle = vec3f(fromCrownMiddle.xy, fromCrownMiddle.z / aspect);

    // Rotate the horizontal plane from +Z to the view along the shortest
    // arc. A horizontal bearing would spin the brush at the overhead view.
    let bisector = toward + vec3f(0.0, 0.0, 1.0);
    var right = vec3f(1.0, 0.0, 0.0);
    if (bisector.z > 1e-4) {
        right = vec3f(1.0, 0.0, 0.0) - bisector * (toward.x / bisector.z);
    }
    let up = cross(toward, right);
    let rim = normal.xy;
    let isMiddle = dot(rim, rim) < 0.25;
    let across = right * rim.x + up * rim.y;

    var point: TreeCapPoint;
    point.offset = select(across, toward * treeCapBulge, isMiddle);
    point.offset.z *= aspect;
    let onBall = select(across, toward, isMiddle);
    point.normal = normalize(fromMiddle + onBall);
    point.crownHeight = saturate(shading.x + onBall.z * shading.w);
    // Project all caps onto the same plane so a stroke continues across a seam.
    let centre = vec2f(dot(fromMiddle, right), dot(fromMiddle, up));
    point.leaf = (centre + rim) * shading.w * vec2f(1.15, -1.15);
    return point;
}

struct TreeFrondPoint {
    offset: vec3f,
    normal: vec3f,
}

// Each frond has two outlines with the same brush coordinates. Interpolate
// them in the viewer's plane so even a leaf seen edge-on keeps its width.
fn treeFrondPoint(normal: vec4f, shading: vec4f, toward: vec3f, right: vec3f, sinTurn: f32) -> TreeFrondPoint {
    let up = cross(toward, right);
    let overhead = smoothstep(0.15, 0.96, toward.z);
    // Decode the two offsets from the head of the trunk in model metres.
    let side = normal.xy * treeFrondSideUnit;
    let top = (shading.xy * 2.0 - 1.0) * treeFrondTopUnit;
    var point = mix(side, top, overhead);

    // All vertices of one frond share a depth and tilt. Vary its reach
    // with the tree's turn, keeping the base anchored at the trunk.
    let layer = -normal.w;
    let lean = sin(layer * 14.7 + sinTurn * 4.0);
    point.x += lean * 0.10 * point.y;
    point.y += lean * 0.116 * point.x;
    point *= 1.0 + 0.083 * lean;
    let angle = mix(0.155, 0.67, overhead) * sinTurn;
    point = treeTurned(point, sin(angle), cos(angle));

    var frond: TreeFrondPoint;
    frond.offset = right * point.x + up * point.y + toward * (0.15 + 0.26 * layer);
    frond.normal = normalize(toward * 0.78 + right * point.x * 0.26 + up * (0.54 + point.y * 0.34));
    return frond;
}

// Perspective separates the crown and the foot at the edges of the map
// even at zero pitch. Move each point along the horizontal towards the eye
// in proportion to its height. At full correction a vertical line projects
// to its foot, while ground contact and the depth of the tree are preserved.
fn treeOverheadPosition(point: vec3f, eye: vec3f, overhead: f32) -> vec3f {
    return vec3f(point.xy + (eye.xy - point.xy) * (overhead * point.z / max(eye.z, 1e-6)), point.z);
}

@vertex
fn treeVertex(in: TreeVertexIn) -> TreeVertexOut {
    let turn = f32(in.instancePacked & 0xFFFFu) / 65535.0 * 6.283185307;
    let tint = f32((in.instancePacked >> 16u) & 0xFFu) / 255.0;
    let sinTurn = sin(turn);
    let cosTurn = cos(turn);
    let scale = treeScale(in.instanceHeight, in.instancePacked);
    let stretch = treeStretch(in.instancePacked);
    let stretched = vec3f(stretch.x, stretch.x, stretch.y);
    let local = in.position * scale * stretched;
    let placed = vec3f(treeTurned(local.xy, sinTurn, cosTurn) + in.instancePosition, local.z);
    var worldPosition = (treeTile.modelMatrix * vec4f(placed, 1.0)).xyz;
    let turnedNormal = vec3f(treeTurned(in.normal.xy, sinTurn, cosTurn), in.normal.z);
    let m = treeTile.modelMatrix;
    let normalMatrix = mat3x3f(m[0].xyz, m[1].xyz, m[2].xyz);
    let tileScale = length(m[0].xyz);
    var worldNormal = normalize(normalMatrix * turnedNormal);
    var part = in.shading.xy;
    var leaf = in.shading.zw;
    // The way the camera looks, from the matrix's last row.
    let lookedAlong = -vec3f(camera.matrix[0].w, camera.matrix[1].w, camera.matrix[2].w);
    if (treeIsBranch(in.normal)) {
        // Keep the fork continuous as it recedes. Expand along the ring's
        // normal only once the projected radius drops below its outline.
        let depth = dot(camera.eye - worldPosition, lookedAlong);
        let worldScale = scale * tileScale;
        let radius = in.shading.w * worldScale * stretch.x;
        let angularRadius = in.normal.w * (127.0 * 1e-5);
        let limit = in.shading.z * (255.0 * 0.01) * worldScale;
        worldPosition += worldNormal * max(0.0, min(depth * angularRadius, limit) - radius);
        part.y = 1.0;
        leaf = vec2f(0.0);
    } else if (treeIsFrond(in.normal)) {
        // Use the camera axes even at zero pitch, where the bearing to
        // a tree directly below the eye is undefined.
        let right = normalize(vec3f(camera.matrix[0].x, camera.matrix[1].x, 0.0));
        let frond = treeFrondPoint(in.normal, in.shading, normalize(lookedAlong), right, sinTurn);
        worldPosition += frond.offset * stretched * (scale * tileScale);
        worldNormal = frond.normal;
        part = vec2f(in.normal.z, 0.0);
    } else if (treeIsCap(in.normal, in.shading)) {
        // Use one view direction for the whole crown, including trees directly
        // under the camera. Express the stretched centres in the caps' radii.
        let capScale = sqrt(stretch.x * stretch.y);
        let radius = in.shading.z * treeCapRadiusUnit * scale * tileScale * capScale;
        var fromMiddle = treeCapFromCrownMiddle(in.position, in.normal, in.shading) * stretched / capScale;
        fromMiddle = normalMatrix * vec3f(treeTurned(fromMiddle.xy, sinTurn, cosTurn), fromMiddle.z) / tileScale;
        var toEye = camera.eye - worldPosition + fromMiddle * radius;
        toEye = vec3f(toEye.xy * (1.0 - treeTile.overhead), toEye.z);
        let cap = treeCapPoint(in.normal, in.shading, toEye, fromMiddle);
        worldPosition += cap.offset * radius;
        worldNormal = cap.normal;
        part.x = cap.crownHeight;
        leaf = cap.leaf + (f32(in.instancePacked & 0xFFu) / 32.0) * vec2f(0.73, 0.37);
    }
    worldPosition = treeOverheadPosition(worldPosition, camera.eye, treeTile.overhead);

    var out: TreeVertexOut;
    // Every vertex at one point: nothing is rasterised.
    out.position = select(camera.matrix * vec4f(worldPosition, 1.0), vec4f(0.0, 0.0, 0.0, 1.0), treeIsOfOtherKind(in.instancePacked));
    out.worldPosition = worldPosition;
    out.worldNormal = worldNormal;
    out.part = part;
    out.leaf = leaf;
    out.tint = tint;
    return out;
}

// A soft directional light over the palette's colours: the sun side a
// little brighter, so the crown reads as a volume and its underside keeps
// its green. No shadow map: the trees are not in it. The brush changes the
// crown's gradient or the brightness of the trunk, never the cover. Wood
// with no place on the brush is not painted.
@fragment
fn treeFragment(in: TreeVertexOut) -> @location(0) vec4f {
    let normal = normalize(in.worldNormal);
    let diffuse = max(dot(normal, treeFrame.lightDirection.xyz), 0.0);
    let shade = 0.68 + 0.26 * diffuse + 0.06 * saturate(normal.z);
    let paint = textureSample(treeBrush, treeBrushSampler, in.leaf).r - 0.5;
    let height = select(saturate(in.part.x + treeBrushStrength * paint), in.part.x, in.part.y > 0.5 && in.leaf.x == 0.0);
    // The palette's colours by the point's part and depth in the crown, the
    // tint a shade darker to a shade lighter, so a wood is not one green.
    let crown = mix(treeTile.crownShadeColor.rgb, treeTile.crownColor.rgb, height);
    let trunk = treeTile.trunkColor.rgb * (0.85 + 0.2 * height);
    let color = select(crown, trunk, in.part.y > 0.5) * (0.86 + 0.28 * in.tint);
    return vec4f(applyGroundFog(color * shade + lampLightOn(color, in.worldPosition, normal), in.worldPosition, buildingFog), 1.0);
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

// Bound for the sprites and the shadows, which take no brush: the sprite's
// pictures are painted as they are drawn.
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
    let scale = treeScale(in.instanceHeight, in.instancePacked) * length(treeTile.modelMatrix[0].xyz);
    let foot = (treeTile.modelMatrix * vec4f(in.instancePosition, 0.0, 1.0)).xyz;

    let stretch = treeStretch(in.instancePacked);
    let toTree = foot + vec3f(0.0, 0.0, centreHeight * scale * stretch.y) - camera.eye;
    let span = length(toTree.xy);
    var ahead = vec2f(0.0, 1.0);
    if (span > 1e-6) {
        ahead = toTree.xy / span;
    }
    let chance = f32(treeChance(in.instancePacked) >> 24u) / 256.0;
    let lastElevation = treeKind.views.x - 1.0;
    let tilt = clamp(atan2(-toTree.z, span * (1.0 - treeTile.overhead)) / 1.570796327, 0.0, 1.0) * lastElevation;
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
    let across = (corner.x * 2.0 - 1.0) * radius * stretch.x;
    let along = mix(-radius * stretch.x * sinElevation, radius * stretch.x * sinElevation + height * stretch.y * cosElevation, corner.y);
    let standing = foot + scale * (right * across + up * along - away * (centreHeight * stretch.y * sinElevation));
    let worldPosition = treeOverheadPosition(standing, camera.eye, treeTile.overhead);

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
    return vec4f(applyGroundFog(base * shade + lampLightOn(base, in.worldPosition, normal), in.worldPosition, buildingFog), 1.0);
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
    let stretch = treeStretch(in.instancePacked);
    let local = fall * mix(-radius * stretch.x, radius * stretch.x + treeKind.shadowExtent.y * stretch.y, corner.y)
        + vec2f(-fall.y, fall.x) * ((corner.x * 2.0 - 1.0) * radius * stretch.x);
    let point = in.instancePosition + local * treeScale(in.instanceHeight, in.instancePacked);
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
