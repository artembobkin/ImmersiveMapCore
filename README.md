# ImmersiveMap Core

[![License](https://img.shields.io/github/license/artembobkin/ImmersiveMapCore?style=flat-square)](LICENSE)

The code and assets the [ImmersiveMap](https://github.com/artembobkin/ImmersiveMap) engines share. [ImmersiveMap Web](https://github.com/artembobkin/ImmersiveMapWeb) and [ImmersiveMap Android](https://github.com/artembobkin/ImmersiveMapAndroid) are built on it, and all the engines read their map style from here.

## What Is Where

Everything is in `crates/`:

- **Map style and settings**: `map-style`, `map-style-file`
- **Shaders**: `map-shaders`
- **Icons, fonts, trees and other assets**: `map-assets`
- **Tiles**: `pmtiles`, `mvt`, `tile-loading`, `tile-parse`, `tile-prep`, `tile-flattening`, `map-worker`
- **3D models and roads**: `model-tile`, `road-tile`
- **Terrain**: `ground-relief`
- **Your own data as layers**: `layer-mesh`
- **Text**: `text-layout`, `system-glyphs`
- **Camera and frame**: `map-camera`, `map-geo`, `map-visibility`, `map-frame`

## License

MIT, see [LICENSE](LICENSE).
