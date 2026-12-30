# The clouds of the globe

The cloud cover the globe's cloud layer drifts over the planet (the style file's `postProcessing.cloudsEnabled`), sampled as a density, one file for every port.

| File | Size | SHA-256 | What it holds |
| --- | --- | --- | --- |
| `blue_marble_clouds.ktx` | 2,097,296 bytes | `2717c3563e14ca58c6fee0394f08bb90c9eca82445f71c2b0d687a4643a81705` | A cube of 512×512 faces, one channel, every mip |

The crate's tests check the file against this digest and the format below.

## The source

The [Blue Marble cloud composite](https://science.nasa.gov/earth/earth-observatory/the-blue-marble-true-color-global-imagery-at-1km-resolution/) by Reto Stöckli, NASA Goddard Space Flight Center, in the public domain: `cloud_combined_2048.jpg`, an equirectangular picture of the clouds of the whole planet. The engines animate the archived picture. It is not the weather of today.

The cube is made of it on a Mac:

```sh
xcrun TextureConverter --mode=Convert --equirect_to_cubemap --format=R8 \
    --disable_annotation --output=blue_marble_clouds.ktx cloud_combined_2048.jpg
```

## The format

KTX 1, little-endian: the 64 bytes of the header, with `glInternalFormat` `GL_R8` (0x8229), a width and a height of 512, 6 faces and 10 mip levels, and no key and value data. Then each level, the largest first: its `imageSize`, four bytes, the size of one face, and the six faces in the order +X, -X, +Y, -Y, +Z, -Z, each `imageSize` bytes padded to four. A face is its rows from the top, a byte a texel, each row padded to four bytes, which only the two smallest levels have to be (a row of 2 and a row of 1): 0 is clear sky, 255 the densest cloud.

The cube faces longitude zero at -Z, while the globe's earth-fixed directions have it at +Z (`clouds.wgsl` turns the direction it samples by).
