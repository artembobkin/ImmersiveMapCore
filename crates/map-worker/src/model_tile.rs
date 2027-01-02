// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The decode of a model tile for the worker: the checks, the texture as
//! the GPU takes it, and the meta JSON. The map buildings a tile lists as
//! replaced are read over: a building tile names the model that stands in
//! for a building itself (`tile_parse::buildings`).

use std::fmt::{self, Write};
use std::ops::Range;

use model_tile::astc::{decode_rgba8, rgba8_layer_byte_count};
use model_tile::building_tile::{enlarged_of, instances_of, models_of};
use model_tile::instances::Instances;
use model_tile::{CompactTile, ModelTileContents, ModelTileFormatError};
use tile_parse::buildings::cells;
use tile_parse::tile::Tile;

/// What the worker asks of the texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureMode {
    /// The ASTC blocks as stored, for a device with `texture-compression-astc`.
    Astc,
    /// Decoded to RGBA8, the fallback.
    Rgba8,
}

impl TextureMode {
    pub fn from_byte(mode: u8) -> Result<TextureMode, String> {
        match mode {
            0 => Ok(TextureMode::Astc),
            1 => Ok(TextureMode::Rgba8),
            _ => Err(format!("texture mode {mode} is neither 0 (ASTC) nor 1 (RGBA8)")),
        }
    }
}

/// The texture's bytes: a range of the tile's own, or a decoded array.
pub enum TextureBytes {
    Stored(Range<usize>),
    Decoded(Vec<u8>),
}

pub struct PreparedTile {
    pub meta: String,
    pub vertices: Range<usize>,
    pub indices: Range<usize>,
    pub texture: TextureBytes,
}

/// Decodes and checks a tile fetched for z/x/y and prepares its texture.
pub fn prepare(bytes: &[u8], z: u32, x: u32, y: u32, mode: TextureMode) -> Result<PreparedTile, ModelTileFormatError> {
    let contents = ModelTileContents::decode(bytes)?;
    if (contents.zoom, contents.x, contents.y) != (z, x, y) {
        return Err(ModelTileFormatError::Malformed(format!("the tile says it is {}/{}/{}", contents.zoom, contents.x, contents.y)));
    }
    contents.check_geometry(&bytes[contents.vertex_range.clone()], &bytes[contents.index_range.clone()])?;
    let texture = match mode {
        TextureMode::Astc => TextureBytes::Stored(contents.texture_range.clone()),
        TextureMode::Rgba8 => TextureBytes::Decoded(decode_rgba8(&contents.texture, &bytes[contents.texture_range.clone()])?),
    };
    Ok(PreparedTile {
        meta: meta(&contents, mode),
        vertices: contents.vertex_range.clone(),
        indices: contents.index_range.clone(),
        texture,
    })
}

/// A tile of version 7 decoded: the vertices and indices as the GPU draws
/// them (`CompactTile`), and no texture.
pub struct PreparedCompactTile {
    pub meta: String,
    pub vertices: Vec<u8>,
    pub indices: Vec<u32>,
    /// The meshes the tile's models cast their own shadows by
    /// (`CompactTile::shadow_vertices`, `shadow_indices`), empty in a tile
    /// none of whose models casts one.
    pub shadow_vertices: Vec<u8>,
    pub shadow_indices: Vec<u32>,
    /// Prototype vertices, indices and placement storage in that order.
    pub instances: Vec<u8>,
}

/// Decodes and checks a tile of version 7 fetched for z/x/y. Its meta is
/// `prepare`'s with no `texture`, and with each model's `firstVertex`, its
/// first of the tile's vertices, and its part of the tile's shadow indices
/// (`firstShadowIndex`, `shadowIndexCount`, 0 for a model that casts no
/// shadow of its own), and with the grid over the tile: `cellsPerSide` and
/// `cells`, each cell's run of the tile's indices and the box of its models,
/// along the Z-order curve (`CompactTile::cells`). `buildingCell` is the cell
/// of the tile's buildings the model stands in, 0 to 63
/// (`tile_parse::buildings::cells`): a tile with finer ones in it draws the
/// models whose bit its mask holds. A model shown larger than it is from afar
/// has `enlarged`: `baked`, how many times its size it is in this tile, and
/// `lifeSizeZoom`, the camera's zoom it has its own size from
/// (`model_tile::building_tile::EnlargedModel`).
pub fn prepare_compact(bytes: &[u8], z: u32, x: u32, y: u32) -> Result<PreparedCompactTile, ModelTileFormatError> {
    // The worker cache holds either a plain v7 tile or the two model
    // fields together. A damaged optional stream leaves the fallback intact.
    let (models, parts, enlarged) = if bytes.starts_with(b"IMMT") {
        (bytes, None, Vec::new())
    } else {
        (models_of(bytes)?.ok_or(ModelTileFormatError::BadMagic)?, instances_of(bytes)?, enlarged_of(bytes)?)
    };
    let tile = CompactTile::decode(models)?;
    if (tile.zoom, tile.x, tile.y) != (z, x, y) {
        return Err(ModelTileFormatError::Malformed(format!("the tile says it is {}/{}/{}", tile.zoom, tile.x, tile.y)));
    }
    let place = Tile::new(z as i32, x as i32, y as i32);
    let models: Vec<String> = tile
        .models
        .iter()
        .map(|model| {
            let size = enlarged.iter().find(|e| e.id == model.id).map_or_else(String::new, |e| format!(r#","enlarged":{{"baked":{},"lifeSizeZoom":{}}}"#, number(e.baked), number(e.life_size_zoom)));
            format!(
                r#"{{"id":{},"firstVertex":{},"firstIndex":{},"indexCount":{},"firstShadowIndex":{},"shadowIndexCount":{},"boundsMinimum":{},"boundsMaximum":{},"latitude":{},"longitude":{},"altitudeMeters":{},"buildingCell":{}{size}}}"#,
                string(&model.id),
                model.first_vertex,
                model.first_index,
                model.index_count,
                model.first_shadow_index,
                model.shadow_index_count,
                vector(&model.bounds_minimum),
                vector(&model.bounds_maximum),
                Number(model.latitude),
                Number(model.longitude),
                number(model.altitude_meters),
                cells::cell_of(&place, model.latitude, model.longitude),
            )
        })
        .collect();
    let cells: Vec<String> = tile
        .cells
        .iter()
        .map(|cell| format!(r#"{{"firstIndex":{},"indexCount":{},"boundsMinimum":{},"boundsMaximum":{}}}"#, cell.first_index, cell.index_count, vector(&cell.bounds_minimum), vector(&cell.bounds_maximum)))
        .collect();
    let mut instances = Vec::new();
    let mut instance_meta = String::new();
    if let Some(parts) = parts.and_then(|data| Instances::decode(data, &tile).ok()) {
        let ranges = |shadow| parts.runs.iter().filter(|r| r.shadow == shadow).map(|r| {
            format!("[{},{},{},{},{},{}]", r.model.start, r.model.end, r.indices.start, r.indices.end, r.instances.start, r.instances.end)
        }).collect::<Vec<_>>().join(",");
        instance_meta = format!(r#","instances":{{"vertexBytes":{},"indexBytes":{},"runs":[{}],"shadowRuns":[{}]}}"#, parts.vertices.len(), parts.indices.len(), ranges(false), ranges(true));
        instances.reserve(parts.vertices.len() + parts.indices.len() + parts.storage.len());
        instances.extend_from_slice(&parts.vertices);
        instances.extend_from_slice(&parts.indices);
        instances.extend_from_slice(&parts.storage);
    }
    let meta = format!(
        r#"{{"zoom":{},"x":{},"y":{},"vertexCount":{},"indexCount":{},"shadowVertexCount":{},"shadowIndexCount":{},"boundsMinimum":{},"boundsMaximum":{},"positionMatrix":{},"cellsPerSide":{},"cells":[{}],"models":[{}]{instance_meta}}}"#,
        tile.zoom,
        tile.x,
        tile.y,
        tile.vertices.len() / CompactTile::VERTEX_STRIDE,
        tile.indices.len(),
        tile.shadow_vertices.len() / CompactTile::SHADOW_VERTEX_STRIDE,
        tile.shadow_indices.len(),
        vector(&tile.bounds_minimum),
        vector(&tile.bounds_maximum),
        vector(&tile.position_matrix()),
        tile.cells_per_side,
        cells.join(","),
        models.join(","),
    );
    Ok(PreparedCompactTile { meta, instances, vertices: tile.vertices, indices: tile.indices, shadow_vertices: tile.shadow_vertices, shadow_indices: tile.shadow_indices })
}

/// A float as JSON: its shortest exact decimal, `null` for what JSON has
/// no number for.
struct Number(f64);

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_finite() { write!(f, "{}", self.0) } else { f.write_str("null") }
    }
}

fn number(value: f32) -> Number {
    // Through the f32's own shortest decimal, so 0.1 stays 0.1 rather than
    // the f64 nearest to the f32.
    Number(value.to_string().parse().unwrap_or(f64::NAN))
}

fn vector(values: &[f32]) -> String {
    let parts: Vec<String> = values.iter().map(|v| number(*v).to_string()).collect();
    format!("[{}]", parts.join(","))
}

/// A string as JSON, quoted and escaped.
fn string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn meta(contents: &ModelTileContents, mode: TextureMode) -> String {
    let texture = &contents.texture;
    let mut levels = Vec::with_capacity(texture.mip_level_count);
    let mut offset = 0;
    for level in 0..texture.mip_level_count {
        let (width, height) = texture.level_size(level);
        let (bytes_per_row, rows_per_image, layer_byte_count) = match mode {
            TextureMode::Astc => (texture.bytes_per_row(level), texture.level_blocks(level).1, texture.layer_byte_count(level)),
            TextureMode::Rgba8 => (width * 4, height, rgba8_layer_byte_count(texture, level)),
        };
        levels.push(format!(
            r#"{{"width":{width},"height":{height},"bytesPerRow":{bytes_per_row},"rowsPerImage":{rows_per_image},"layerByteCount":{layer_byte_count},"byteOffset":{offset}}}"#
        ));
        offset += layer_byte_count * texture.layer_count;
    }
    let format = match mode {
        TextureMode::Astc => "astc",
        TextureMode::Rgba8 => "rgba8",
    };

    let models: Vec<String> = contents
        .models
        .iter()
        .map(|model| {
            format!(
                r#"{{"id":{},"firstIndex":{},"indexCount":{},"boundsMinimum":{},"boundsMaximum":{},"latitude":{},"longitude":{},"altitudeMeters":{}}}"#,
                string(&model.id),
                model.first_index,
                model.index_count,
                vector(&model.bounds_minimum),
                vector(&model.bounds_maximum),
                Number(model.latitude),
                Number(model.longitude),
                number(model.altitude_meters),
            )
        })
        .collect();

    format!(
        r#"{{"zoom":{},"x":{},"y":{},"vertexCount":{},"indexCount":{},"boundsMinimum":{},"boundsMaximum":{},"positionMatrix":{},"texture":{{"format":"{format}","width":{},"height":{},"mipLevelCount":{},"layerCount":{},"blockEdge":{},"levels":[{}]}},"models":[{}]}}"#,
        contents.zoom,
        contents.x,
        contents.y,
        contents.vertex_count,
        contents.index_count,
        vector(&contents.bounds_minimum),
        vector(&contents.bounds_maximum),
        vector(&contents.position_matrix()),
        texture.width,
        texture.height,
        texture.mip_level_count,
        texture.layer_count,
        texture.block_edge,
        levels.join(","),
        models.join(","),
    )
}

#[cfg(test)]
mod tests {
    use model_tile::building_tile::{EnlargedModel, with_enlarged, with_models};
    use model_tile::compact::assemble;
    use model_tile::writer::{Model, Texture};
    use model_tile::{CompactModel, CompactVertex, ModelTile, ModelTileElement, ModelTileVertex, ReplacedBuilding};

    use super::*;

    const SOLID_BLOCK: [u8; 16] = [0xFC, 0xFD, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x80, 0x00, 0x60, 0x00, 0x40, 0xFF, 0xFF];

    /// A tile of one triangle with a 16 pixel texture of two layers, its
    /// model listing buildings it replaces, as the baked tiles do.
    fn tile_bytes() -> Vec<u8> {
        let minimum = [10.0, 20.0, 0.0];
        let maximum = [110.0, 220.0, 50.0];
        let mut vertices = Vec::new();
        for position in [minimum, [110.0, 20.0, 0.0], maximum] {
            let mut vertex = ModelTileVertex::new([0.0, 0.0, 1.0], 1, [0.5, 1.0]);
            vertex.place(position, minimum, maximum);
            vertex.append_to(&mut vertices);
        }
        let levels = [4, 1, 1, 1, 1].map(|blocks| vec![SOLID_BLOCK.repeat(blocks); 2]).to_vec();
        let building = |element, map_tile_zoom| ReplacedBuilding { element, map_tile_zoom };
        let model = Model {
            id: "bolshoi \"theatre\"".to_owned(),
            latitude: 55.7602,
            longitude: 37.6186,
            altitude_meters: 1.5,
            replaced_buildings: vec![
                building(ModelTileElement::Relation(3_334_755), 15),
                building(ModelTileElement::Way(84_653_688), 14),
            ],
            first_index: 0,
            index_count: 3,
            first_vertex: 0,
            vertex_count: 3,
            bounds_minimum: minimum,
            bounds_maximum: maximum,
        };
        ModelTile {
            zoom: 14,
            x: 9904,
            y: 5121,
            models: vec![model],
            bounds_minimum: minimum,
            bounds_maximum: maximum,
            vertices,
            indices: vec![0, 1, 2],
            texture: Texture { width: 16, height: 16, block_edge: 8, layer_count: 2, levels },
        }
        .serialized()
    }

    #[test]
    fn the_stored_texture_is_described_in_whole_blocks() {
        let bytes = tile_bytes();
        let prepared = prepare(&bytes, 14, 9904, 5121, TextureMode::Astc).unwrap();
        let TextureBytes::Stored(range) = &prepared.texture else { panic!("the ASTC blocks pass through") };
        assert_eq!(range.len(), 2 * 16 * (4 + 1 + 1 + 1 + 1));
        assert!(prepared.meta.contains(r#""format":"astc","width":16,"height":16,"mipLevelCount":5,"layerCount":2,"blockEdge":8"#));
        assert!(prepared.meta.contains(r#"{"width":16,"height":16,"bytesPerRow":32,"rowsPerImage":2,"layerByteCount":64,"byteOffset":0}"#));
        assert!(prepared.meta.contains(r#"{"width":8,"height":8,"bytesPerRow":16,"rowsPerImage":1,"layerByteCount":16,"byteOffset":128}"#));
        assert!(prepared.meta.contains(r#"{"width":1,"height":1,"bytesPerRow":16,"rowsPerImage":1,"layerByteCount":16,"byteOffset":224}"#));
    }

    #[test]
    fn the_decoded_texture_is_described_in_pixels() {
        let bytes = tile_bytes();
        let prepared = prepare(&bytes, 14, 9904, 5121, TextureMode::Rgba8).unwrap();
        let TextureBytes::Decoded(pixels) = &prepared.texture else { panic!("the texture is decoded") };
        assert_eq!(pixels.len(), 2 * 4 * (256 + 64 + 16 + 4 + 1));
        assert!(prepared.meta.contains(r#""format":"rgba8""#));
        assert!(prepared.meta.contains(r#"{"width":16,"height":16,"bytesPerRow":64,"rowsPerImage":16,"layerByteCount":1024,"byteOffset":0}"#));
        assert!(prepared.meta.contains(r#"{"width":8,"height":8,"bytesPerRow":32,"rowsPerImage":8,"layerByteCount":256,"byteOffset":2048}"#));
    }

    #[test]
    fn the_meta_describes_the_tile_and_its_models() {
        let prepared = prepare(&tile_bytes(), 14, 9904, 5121, TextureMode::Astc).unwrap();
        let meta = &prepared.meta;
        assert!(meta.starts_with(r#"{"zoom":14,"x":9904,"y":5121,"vertexCount":3,"indexCount":3,"boundsMinimum":[10,20,0],"boundsMaximum":[110,220,50],"positionMatrix":[100,0,0,0,0,200,0,0,0,0,50,0,10,20,0,1],"#), "{meta}");
        assert!(meta.contains(r#""models":[{"id":"bolshoi \"theatre\"","firstIndex":0,"indexCount":3,"boundsMinimum":[10,20,0],"boundsMaximum":[110,220,50],"latitude":55.7602,"longitude":37.6186,"altitudeMeters":1.5}]"#), "{meta}");
        assert!(meta.ends_with(r#""altitudeMeters":1.5}]}"#), "the replaced buildings are read over: {meta}");
    }

    #[test]
    fn a_compact_tile_is_described_with_no_texture() {
        let vertex = |x: f32, y: f32| CompactVertex { position: [x, y, 5.0], normal: [0.0, 0.0, 1.0], colour: 0, shade: 255, light: 255, wall: [0, 0], window: 0, glass: [0; 3] };
        let model = |id: &str| CompactModel {
            id: id.to_owned(),
            latitude: 55.7602,
            longitude: 37.6186,
            altitude_meters: 1.5,
            replaced_buildings: Vec::new(),
            colours: vec![[1, 2, 3]],
            vertices: vec![vertex(10.0, 20.0), vertex(110.0, 20.0), vertex(110.0, 220.0)],
            indices: vec![0, 1, 2],
            // The second stands in for no building, and casts by the mesh it is drawn by.
            shadow: (id == "b").then(Default::default),
        };
        let pieces = ["a", "b"].map(|id| model(id).piece().unwrap());
        let bytes = assemble(14, 9904, 5121, pieces.iter().map(Vec::as_slice));
        let prepared = prepare_compact(&bytes, 14, 9904, 5121).unwrap();
        assert_eq!((prepared.vertices.len(), prepared.indices.as_slice()), (6 * CompactTile::VERTEX_STRIDE, [0, 1, 2, 3, 4, 5].as_slice()));
        assert_eq!((prepared.shadow_vertices.len(), prepared.shadow_indices.as_slice()), (3 * CompactTile::SHADOW_VERTEX_STRIDE, [0, 1, 2].as_slice()));
        let meta = &prepared.meta;
        assert!(meta.starts_with(r#"{"zoom":14,"x":9904,"y":5121,"vertexCount":6,"indexCount":6,"shadowVertexCount":3,"shadowIndexCount":3,"boundsMinimum":[10,20,5],"boundsMaximum":[110,220,5],"positionMatrix":[100,0,0,0,0,200,0,0,0,0,0,0,10,20,5,1],"cellsPerSide":4,"cells":[{"firstIndex":0,"indexCount":0,"boundsMinimum":[0,0,0],"boundsMaximum":[0,0,0]},"#), "{meta}");
        // The models' origin is in the first column of the tile and the row above its middle, the ninth cell of the curve.
        assert_eq!(meta.matches(r#""indexCount":0,"boundsMinimum":[0,0,0]"#).count(), 15, "{meta}");
        assert!(meta.contains(r#"{"firstIndex":0,"indexCount":6,"boundsMinimum":[10,20,5],"boundsMaximum":[110,220,5]},{"firstIndex":6,"indexCount":0,"#), "{meta}");
        assert!(meta.contains(r#""models":[{"id":"a","firstVertex":0,"firstIndex":0,"indexCount":3,"firstShadowIndex":0,"shadowIndexCount":0,"#), "{meta}");
        assert!(meta.contains(r#"{"id":"b","firstVertex":3,"firstIndex":3,"indexCount":3,"firstShadowIndex":0,"shadowIndexCount":3,"boundsMinimum":[10,20,5],"boundsMaximum":[110,220,5],"latitude":55.7602,"longitude":37.6186,"altitudeMeters":1.5,"buildingCell":8}"#), "{meta}");
        // One of them is larger from afar, which its building tile says beside the models.
        let large = EnlargedModel { id: "b".to_owned(), baked: 2.5, life_size_zoom: 13.25 };
        let prepared = prepare_compact(&with_enlarged(with_models(&[], &bytes).unwrap(), &[large]), 14, 9904, 5121).unwrap();
        assert!(prepared.meta.contains(r#""buildingCell":8,"enlarged":{"baked":2.5,"lifeSizeZoom":13.25}}"#), "{}", prepared.meta);
        assert_eq!(prepared.meta.matches("enlarged").count(), 1);
        assert_eq!(prepare_compact(&bytes, 14, 9904, 5122).err().unwrap().to_string(), "the tile says it is 14/9904/5121");
    }

    #[test]
    fn a_tile_of_another_place_is_turned_away() {
        let error = prepare(&tile_bytes(), 14, 9904, 5122, TextureMode::Astc).err().unwrap();
        assert_eq!(error.to_string(), "the tile says it is 14/9904/5121");
    }

    #[test]
    fn a_format_error_keeps_its_message() {
        let mut bytes = tile_bytes();
        bytes[4] = 5;
        let error = prepare(&bytes, 14, 9904, 5121, TextureMode::Astc).err().unwrap();
        assert_eq!(error, ModelTileFormatError::UnsupportedVersion(5));
        assert_eq!(TextureMode::from_byte(2), Err("texture mode 2 is neither 0 (ASTC) nor 1 (RGBA8)".to_owned()));
    }
}
