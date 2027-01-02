// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The models of a place inside the tile of its buildings: one tile and one
//! request for the buildings and the models that stand in for them.
//!
//! That tile is a building tile, or a tile of the map, whose layer of
//! buildings and models are a building tile whole (`building_part`). Either is
//! a Mapbox Vector Tile, a protobuf message of repeated
//! layers. The models ride in it as one more field of that message,
//! `MODELS_FIELD`, of the numbers the vector tile's specification leaves to
//! extensions (16 to 8191): its bytes are a model tile of version 7 whole,
//! header and pieces (`crate::compact`), of the same zoom, x and y. A reader
//! of vector tiles that knows nothing of the field passes over it, and a
//! tile with no models is the building tile as it was, byte for byte.
//!
//! So a tile is put together by copying bytes (`with_models`), and an engine
//! reads the buildings out of the whole tile and the models out of the field
//! (`models_of`). A building that names a model the same tile carries is not
//! drawn as a box: its model is there to draw. One that names a model the
//! tile does not carry, a zoom the model has no piece for, is a box like any
//! other.

use crate::ModelTileFormatError;
use crate::error::malformed;

/// The field of the vector tile's message the models are in, length-delimited.
pub const MODELS_FIELD: u32 = 16;

/// Optional IMSI geometry for some of the models in field 16. Old engines
/// use their compact pieces, which are also the shapes for the shadow pass.
pub const INSTANCES_FIELD: u32 = 17;

/// The models of field 16 that are shown larger than they are from afar, a
/// field for each: a message of the model's id (1, a string), how many times
/// its size this tile's piece of it is (2, a float), and the camera's zoom it
/// has its own size from (3, a float). An engine that reads the field draws
/// the model `EnlargedModel::times` its size at every zoom, and one that
/// does not draws each tile's piece as it is.
pub const ENLARGED_FIELD: u32 = 18;

/// A model shown larger than it is from afar (`ENLARGED_FIELD`).
#[derive(Debug, Clone, PartialEq)]
pub struct EnlargedModel {
    pub id: String,
    /// How many times its size the tile's piece of it is, 1 for its own.
    pub baked: f32,
    /// The camera's zoom the model has its own size from. At every zoom
    /// under it the model is twice as large again, so it keeps its size on
    /// the screen.
    pub life_size_zoom: f32,
}

impl EnlargedModel {
    fn read(message: &[u8]) -> Option<EnlargedModel> {
        let (mut id, mut baked, mut life_size_zoom) = (None, None, None);
        for field in (Fields { data: message }) {
            let field = field.ok()?;
            let float = || field.payload.try_into().ok().map(f32::from_le_bytes);
            match (field.number, field.wire_type) {
                (1, LENGTH_DELIMITED) => id = std::str::from_utf8(field.payload).ok().map(str::to_owned),
                (2, FIXED32) => baked = float(),
                (3, FIXED32) => life_size_zoom = float(),
                _ => {}
            }
        }
        let model = EnlargedModel { id: id?, baked: baked?, life_size_zoom: life_size_zoom? };
        (model.baked.is_finite() && model.baked > 0.0 && model.life_size_zoom.is_finite()).then_some(model)
    }

    fn append_to(&self, out: &mut Vec<u8>) {
        let mut message = Vec::with_capacity(self.id.len() + 16);
        write_bytes(&mut message, 1, self.id.as_bytes());
        for (number, value) in [(2, self.baked), (3, self.life_size_zoom)] {
            write_varint(&mut message, number << 3 | u64::from(FIXED32));
            message.extend_from_slice(&value.to_le_bytes());
        }
        write_bytes(out, ENLARGED_FIELD, &message);
    }
}

/// The tile's models that are shown larger than they are from afar. One that
/// cannot be read is passed over: its model draws as its piece is.
pub fn enlarged_of(tile: &[u8]) -> Result<Vec<EnlargedModel>, ModelTileFormatError> {
    let mut models = Vec::new();
    for field in (Fields { data: tile }) {
        let field = field?;
        if field.number == ENLARGED_FIELD && field.wire_type == LENGTH_DELIMITED {
            models.extend(EnlargedModel::read(field.payload));
        }
    }
    Ok(models)
}

/// `tile` with `models` said to be larger than they are from afar.
pub fn with_enlarged(mut tile: Vec<u8>, models: &[EnlargedModel]) -> Vec<u8> {
    for model in models {
        model.append_to(&mut tile);
    }
    tile
}

/// The optional instancing stream. An unknown version can be ignored
/// independently of the compact tile.
pub fn instances_of(tile: &[u8]) -> Result<Option<&[u8]>, ModelTileFormatError> {
    let mut instances = None;
    for field in (Fields { data: tile }) {
        let field = field?;
        if field.number == INSTANCES_FIELD && field.wire_type == LENGTH_DELIMITED {
            instances = Some(field.payload).filter(|bytes| bytes.starts_with(b"IMSI\x01\0\0\0"));
        }
    }
    Ok(instances)
}

/// What of a tile is the buildings': its layers named `layer` and the fields
/// of the models, byte for byte and in their order. A map tile that carries
/// its buildings among its other layers holds a building tile whole, and this
/// is that tile, empty for one with none.
pub fn building_part(tile: &[u8], layer: &str) -> Result<Vec<u8>, ModelTileFormatError> {
    let mut part = Vec::new();
    for field in (Fields { data: tile }) {
        let field = field?;
        let is_kept = field.wire_type == LENGTH_DELIMITED
            && match field.number {
                MODELS_FIELD | INSTANCES_FIELD | ENLARGED_FIELD => !field.payload.is_empty(),
                LAYER_FIELD => layer_name(field.payload)? == Some(layer.as_bytes()),
                _ => false,
            };
        if is_kept {
            part.extend_from_slice(field.whole);
        }
    }
    Ok(part)
}

/// The vector tile's field of its layers, and the layer's of its name.
const LAYER_FIELD: u32 = 3;
const LAYER_NAME_FIELD: u32 = 1;

fn layer_name(layer: &[u8]) -> Result<Option<&[u8]>, ModelTileFormatError> {
    for field in (Fields { data: layer }) {
        let field = field?;
        if field.number == LAYER_NAME_FIELD && field.wire_type == LENGTH_DELIMITED {
            return Ok(Some(field.payload));
        }
    }
    Ok(None)
}

/// Retain only the model fields in the worker cache, without copying the
/// building layers. A tile without instances and without enlarged models
/// keeps the original IMMT cache representation.
pub fn model_fields(tile: &[u8]) -> Result<Option<Vec<u8>>, ModelTileFormatError> {
    let Some(models) = models_of(tile)? else { return Ok(None) };
    let (instances, enlarged) = (instances_of(tile)?, enlarged_of(tile)?);
    if instances.is_none() && enlarged.is_empty() {
        return Ok(Some(models.to_vec()));
    }
    let fields = with_models_and_instances(&[], models, instances.unwrap_or_default())?;
    Ok(Some(with_enlarged(fields, &enlarged)))
}

const VARINT: u8 = 0;
const FIXED64: u8 = 1;
const LENGTH_DELIMITED: u8 = 2;
const FIXED32: u8 = 5;

/// The building tile `buildings` with `models`, a model tile of version 7,
/// in it. Empty `models` add nothing, and empty `buildings` give a tile of
/// models alone. Replacing models also clears their old placements and
/// what was said of their sizes.
pub fn with_models(buildings: &[u8], models: &[u8]) -> Result<Vec<u8>, ModelTileFormatError> {
    with_models_and_instances(buildings, models, &[])
}

/// Attach the compact owners and their optional placements together.
/// Stale placements must not survive a new version of the same model id.
pub fn with_models_and_instances(buildings: &[u8], models: &[u8], instances: &[u8]) -> Result<Vec<u8>, ModelTileFormatError> {
    if models.is_empty() && !instances.is_empty() {
        return Err(malformed("instances without compact models"));
    }
    let mut out = Vec::with_capacity(buildings.len() + models.len() + instances.len() + 16);
    for field in (Fields { data: buildings }) {
        let field = field?;
        let placements = field.number == INSTANCES_FIELD && field.wire_type == LENGTH_DELIMITED && field.payload.starts_with(b"IMSI");
        if field.number != MODELS_FIELD && field.number != ENLARGED_FIELD && !placements {
            out.extend_from_slice(field.whole);
        }
    }
    for (number, payload) in [(MODELS_FIELD, models), (INSTANCES_FIELD, instances)] {
        if !payload.is_empty() {
            write_bytes(&mut out, number, payload);
        }
    }
    Ok(out)
}

/// The model tile a building tile carries, `None` for a tile with none. The
/// last one, if the tile has the field more than once, as protobuf reads a
/// field said twice.
pub fn models_of(tile: &[u8]) -> Result<Option<&[u8]>, ModelTileFormatError> {
    let mut models = None;
    for field in (Fields { data: tile }) {
        let field = field?;
        if field.number == MODELS_FIELD {
            if field.wire_type != LENGTH_DELIMITED {
                return Err(malformed("the building tile's models are not bytes"));
            }
            models = Some(field.payload).filter(|bytes| !bytes.is_empty());
        }
    }
    Ok(models)
}

/// A field of the tile's message: all of its bytes, and what it holds after
/// its key and its length.
struct Field<'a> {
    number: u32,
    wire_type: u8,
    whole: &'a [u8],
    payload: &'a [u8],
}

/// The fields of a message one after another, each checked to be there.
struct Fields<'a> {
    data: &'a [u8],
}

impl<'a> Iterator for Fields<'a> {
    type Item = Result<Field<'a>, ModelTileFormatError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.data.is_empty() {
            return None;
        }
        let field = self.field();
        if field.is_err() {
            self.data = &[];
        }
        Some(field)
    }
}

impl<'a> Fields<'a> {
    fn field(&mut self) -> Result<Field<'a>, ModelTileFormatError> {
        let start = self.data;
        let mut rest = self.data;
        let key = read_varint(&mut rest)?;
        let wire_type = (key & 7) as u8;
        let number = u32::try_from(key >> 3).map_err(|_| malformed("the building tile has a field of no number"))?;
        let length = match wire_type {
            VARINT => {
                let mut after = rest;
                read_varint(&mut after)?;
                rest.len() - after.len()
            }
            FIXED64 => 8,
            FIXED32 => 4,
            LENGTH_DELIMITED => usize::try_from(read_varint(&mut rest)?).map_err(|_| ModelTileFormatError::Truncated)?,
            _ => return Err(malformed("the building tile has a field of an unknown wire type")),
        };
        let (payload, after) = rest.split_at_checked(length).ok_or(ModelTileFormatError::Truncated)?;
        self.data = after;
        Ok(Field { number, wire_type, whole: &start[..start.len() - after.len()], payload })
    }
}

fn read_varint(data: &mut &[u8]) -> Result<u64, ModelTileFormatError> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let (byte, rest) = data.split_first().ok_or(ModelTileFormatError::Truncated)?;
        *data = rest;
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(malformed("the building tile has a number longer than ten bytes"))
}

fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn write_bytes(out: &mut Vec<u8>, number: u32, payload: &[u8]) {
    write_varint(out, u64::from(number) << 3 | u64::from(LENGTH_DELIMITED));
    write_varint(out, payload.len() as u64);
    out.extend_from_slice(payload);
}
