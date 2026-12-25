# The tree models

Five trees the woods and the parks stand, one model a kind, instanced over every tile's trees, which the parser places (`tile-parse`, the tile's tree instances). Each has a brush, the strokes its crown is painted with. This is their source: `bake/` makes them, and every port reads this copy. The web and Android take the files from their pin of this repository. The Swift repository, [artembobkin/ImmersiveMap](https://github.com/artembobkin/ImmersiveMap), keeps a copy in `Sources/ImmersiveMap/Tile/Trees/Resources/`, since SwiftPM takes a package's resources from the package alone, and checks it against the sizes and the digests below.

`bake/make_trees.sh` writes all ten files and needs nothing but Python. A near level is 100 triangles at most and a far one 51, which the scripts refuse to pass.

| File | Size | SHA-256 | What it holds |
| --- | --- | --- | --- |
| `tree_broadleaf.immtree` | 4,914 bytes | `880400138f79cb1b0a756595b524275487acf5fce90f5dee3da672f0d6c67d7d` | 100 triangles near, 51 far. 8.10 m tall, 3.65 m round its trunk |
| `tree_palm.immtree` | 4,860 bytes | `9bbf5d3e49d6bf01edb6049318affd86df3c328ffacef12c1630626c5e93438f` | 100 and 42. 8.84 m, 4.34 m |
| `tree_conifer.immtree` | 4,288 bytes | `562876ef985a031b492069eb40ec3a9153601d66c293011dee585f56847f3763` | 100 and 32. 9.00 m, 2.00 m |
| `tree_umbrella_pine.immtree` | 4,568 bytes | `be99aac9caf93d65a44c3b9e11782d54e903e2f1b8af014c23d6bebb8bd485b5` | 100 and 36. 8.95 m, 3.65 m |
| `tree_acacia.immtree` | 4,390 bytes | `cb2d6872b9820c8ea57d53908aac6ce749958a3c822337b81c35df8241b767f1` | 100 and 49. 6.26 m, 4.18 m |
| `tree_broadleaf_brush.ktx` | 21,948 bytes | `9f2519e7da3f237f53e02fc794d4bb2b646498c601d9c93246c0714ae719a9b6` | 128×128 |
| `tree_palm_brush.ktx` | 11,036 bytes | `af3cb9f1cf15fb966f61ca5c9abfc429e92d3485e4d8aa596a790685878cab28` | 64×128: the bark in the first 8 columns, a frond's veins in the rest |
| `tree_conifer_brush.ktx` | 21,948 bytes | `4aebbbcaf352858a5981803dc17eee1826fc86f75694a87584f7d02091d8441e` | 128×128 |
| `tree_umbrella_pine_brush.ktx` | 21,948 bytes | `e3790939a3864e200a526cea1dab29d0be1828b290472de18e832e7faea65cc4` | 128×128 |
| `tree_acacia_brush.ktx` | 21,948 bytes | `a40027714a508f761bf402dc28ea950f557a6f74aa38118028e4490c93c4d7ff` | 128×128 |
| `tree_zones.imtz` | 156,808 bytes | `37fdd2863523d42dc3d2dc1f61a70adaaffb4100fad87fde29280bc8fe2cb3f8` | Where each tree stands |

The crate's tests check the files against these digests and the formats below.

## Where each tree stands

`tree_zones.imtz` gives every tile of zoom 11 a zone, from the biomes of the globe's overview (`overview/`, RESOLVE Ecoregions 2017, CC BY 4.0). `bake/bake_tree_zones.py` writes it. A deeper tile takes the zone of the zoom 11 tile over it.

| Zone | Biomes | Trees |
| --- | --- | --- |
| 0 | The temperate forests and grasslands, and the sea | Broadleaf |
| 1 | The deserts and the flooded grasslands nearer the equator than 37°, the mangroves. Past 37° they are zone 0 | Palm |
| 2 | The tropical forests | Palm and broadleaf, half and half |
| 3 | The boreal and the temperate conifer forests, the tundra, the mountain grasslands | Conifer |
| 4 | The Mediterranean forests | Umbrella pine |
| 5 | The tropical grasslands and savannas | Acacia |

The file is little-endian: the magic `IMTZ`, the format version (1), the zoom (11) and the count of runs, four bytes each. Then one `u32` per row of tiles and one more: the first run of the row, the count last. Then the runs, 4 bytes each: the column the run ends before and its zone, two `u16`. Every row's runs cover it from column 0.

## The model's format

The file is in the form the GPU reads it, so a renderer loads it into one buffer as it is and draws from there. Every engine reads version 2 and refuses any other: Swift's `TreeModelContents` (`Tile/Trees/TreeModel.swift`), the web's `tree-model.ts` and Android's `TreeModelContents` (`renderer/src/tiles/trees.rs`).

- **Little-endian** throughout.
- **A 24-byte header:** the magic `IMTR`, the format version (2, a `u32`), the count of levels of detail (`u32`), the model's height and its radius about the trunk in metres (two `f32`), and a reserved word.
- **One 16-byte entry per level**, the near level first: the byte offset and count of its vertices, then the byte offset and count of its indices, four `u32`. Every offset is from the file's start and a multiple of 256, the alignment a buffer offset needs on every GPU.
- **A vertex is 20 bytes:** the position in metres, z up, the trunk's foot at the origin (three `f32`), four signed bytes (the normal) and four unsigned bytes (the shading), each read as a fraction of 127 or of 255. What they mean is the vertex's kind, which the normal's fourth byte says.
- **The indices** are `u16`, three a triangle, wound counter-clockwise seen from outside. A palm's fronds are drawn from both sides.
- **No colour:** the frame colours the model from the style's tree palette, the night's its own.

Version 1 had the first kind of vertex alone, with the normal's fourth byte and the shading's last two reserved.

| The normal's fourth byte | Kind | The normal's first three | The shading |
| --- | --- | --- | --- |
| 0, and the shading's third 0 | Plain | The unit normal | How far up its part the point lies (0 at the crown's underside or the trunk's foot, 1 at the top), whether it is wood (1) or crown (0), two unused |
| 0, and the shading's third above 0 | A cap of the crown: a disc the shader turns to the viewer, and to the sun for the shadow | The point on the unit disc (x, y: the middle vertex at 0, 0, the rim near 1), and how much of the cap's height is flattened away (z) | How far up the crown the cap's centre lies, 0, the cap's radius in units of 4 m, its vertical radius in crown heights. The position is the cap's centre, the same for all its vertices |
| 127 | Painted | The unit normal | As plain, then the brush's u and v |
| 1 to 126 | A branch that keeps a least width on the screen | The unit normal | The wood's gradient, the least radius of its sprite in thousandths of the tree's height (the byte), the most the branch widens in centimetres (the byte), its own radius in metres. The fourth normal byte is the least angular radius in hundredths of a milliradian |
| Below 0 | A palm's frond, drawn in the viewer's plane. The magnitude orders the fronds from back to front | The frond's outline seen from the side (x in units of 3.35 m, y of 2.40 m), and its place in the crown's gradient (z) | Its outline seen from above (x, y: 0.5 the middle, a unit 6.70 m), then the brush's u and v. The position is the head of the trunk |

## The brush's format

KTX 1, little-endian, one face of unsigned bytes in one channel (`GL_RED`, `GL_R8`), not sRGB, with every mip down to a single texel and each row padded to four bytes. A value of 128 leaves the crown's gradient as it is, a lighter one lifts the point towards the crown's colour and a darker one towards its shade. It never cuts the shape. The mips are authored: the broadleaf's finest level alone holds single leaves.

## Licence

The models and the brushes are part of this repository, under its MIT licence.
