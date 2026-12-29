// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! IMSI v1, optional field 17 of a building MVT. Field 16 stays an ordinary
//! IMMT v7 tile. Its pieces supply identity, culling, picking, shadows and a
//! painted fallback. Replace the covered pieces in each pass independently.
//!
//! Little endian. Header: "IMSI", version u32, counts of ids, runs, vertices,
//! indices and instances (u32 each), flags u32. Bit 0 permits shadow runs:
//! their id index has bit 31 set and names a compact shadow range instead
//! of a colour range. All other flag bits are zero. Next each model id:
//! u32 byte length, UTF-8, padded to 4 bytes. Then runs of four u32: id index,
//! first prototype index, index count, instance count. Runs partition the
//! instances in order. Adjacent visible runs of one prototype draw together.
//! Each prototype occupies one consecutive index and vertex span, in order.
//!
//! Vertex block (24 bytes each): float3 local position, snorm8x4 normal
//! and tint blend, float2 UV. Next u32 triangle indices. Last, one 64-byte
//! placement per instance, laid out as four 16-byte rows:
//!
//! * tile-space origin xyz, model height in metres
//! * local xyz scale in tile units, RGB + light code as four bytes
//! * cosine and sine of the turn, window or surface and its three arguments,
//!   second RGB tint + local gloss byte
//! * UV offset xy and UV scale xy
//!
//! Local axes are right, up, forward (+Z south before the clockwise turn).
//! A prototype's normals are of the shape unscaled: the vertex stage takes
//! them through the inverse transpose of the placement's scale.
//! Material codes are the same as compact vertices. No images ride here.

use crate::error::malformed;
use crate::{CompactTile, ModelTileFormatError};
use std::collections::HashMap;
use std::ops::Range;

pub const VERTEX_STRIDE: usize = 24;
pub const INSTANCE_STRIDE: usize = 64;
pub const STORAGE_HEADER: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceRun {
    /// A depth-only placement of a coarse caster.
    pub shadow: bool,
    /// The original compact model's indices, for visibility and suppression.
    pub model: Range<u32>,
    pub indices: Range<u32>,
    pub instances: Range<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instances {
    pub runs: Vec<InstanceRun>,
    pub vertices: Vec<u8>,
    pub indices: Vec<u8>,
    /// Two padded float3s (box minimum and reciprocal size) before the
    /// instance table put the placements in the compact draw's unit box.
    pub storage: Vec<u8>,
}

type Result<T> = std::result::Result<T, ModelTileFormatError>;

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (block, rest) = self.0.split_at_checked(n).ok_or(ModelTileFormatError::Truncated)?;
        self.0 = rest;
        Ok(block)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

fn float(row: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(row[offset..offset + 4].try_into().unwrap())
}

impl Instances {
    pub fn decode(bytes: &[u8], tile: &CompactTile) -> Result<Self> {
        let mut data = Cursor(bytes);
        if data.take(4)? != b"IMSI" {
            return Err(ModelTileFormatError::BadMagic);
        }
        let version = data.u32()?;
        if version != 1 {
            return Err(ModelTileFormatError::UnsupportedVersion(version));
        }
        let ids = data.u32()? as usize;
        let run_count = data.u32()? as usize;
        let vertices = data.u32()?;
        let indices = data.u32()?;
        let count = data.u32()?;
        let flags = data.u32()?;
        if flags > 1 || ids == 0 || ids > tile.models.len() || run_count == 0
            || run_count > count as usize || run_count > data.0.len() / 16
            || vertices == 0 || indices == 0 || indices % 3 != 0 || count == 0 || count > 1_000_000
        {
            return Err(malformed("invalid model instance counts"));
        }
        let mut by_id: HashMap<_, _> = tile.models.iter().map(|m| (m.id.as_str(), m)).collect();
        if by_id.len() != tile.models.len() {
            return Err(malformed("ambiguous model id"));
        }
        let mut owners = Vec::with_capacity(ids);
        for _ in 0..ids {
            let len = data.u32()? as usize;
            let id = std::str::from_utf8(data.take(len)?).map_err(|_| malformed("invalid instance owner"))?;
            data.take((4 - len % 4) % 4)?;
            let owner = by_id.remove(id).ok_or_else(|| malformed("missing or repeated instance owner"))?;
            if owner.index_count == 0 {
                return Err(malformed("instance owner without a mesh"));
            }
            owners.push(owner);
        }
        let mut runs = Vec::with_capacity(run_count);
        let mut first_instance = 0;
        for _ in 0..run_count {
            let id = data.u32()?;
            let shadow = id >> 31 != 0;
            let owner = owners.get((id & 0x7fff_ffff) as usize).ok_or_else(|| malformed("invalid instance owner index"))?;
            let (first, size) = if shadow {
                if flags != 1 { return Err(malformed("shadow run without shadow flag")); }
                (owner.first_shadow_index, owner.shadow_index_count)
            } else {
                (owner.first_index, owner.index_count)
            };
            let model = first as u32..(first + size) as u32;
            let start = data.u32()?;
            let length = data.u32()?;
            let n = data.u32()?;
            if model.is_empty() || length == 0 || start % 3 != 0 || length % 3 != 0 || start > indices || length > indices - start || n == 0 || n > count - first_instance {
                return Err(malformed("invalid instance run"));
            }
            runs.push(InstanceRun { shadow, model, indices: start..start + length, instances: first_instance..first_instance + n });
            first_instance += n;
        }
        let vertex_bytes = data.take((vertices as usize).checked_mul(VERTEX_STRIDE).ok_or(ModelTileFormatError::Truncated)?)?;
        let index_bytes = data.take((indices as usize).checked_mul(4).ok_or(ModelTileFormatError::Truncated)?)?;
        let placements = data.take(count as usize * INSTANCE_STRIDE)?;
        if !data.0.is_empty() || first_instance != count {
            return Err(malformed("the instance runs do not fill the table"));
        }
        for v in vertex_bytes.chunks_exact(VERTEX_STRIDE) {
            if [0, 4, 8, 16, 20].iter().any(|&i| !float(v, i).is_finite()) || v[12..15] == [0, 0, 0] {
                return Err(malformed("invalid prototype vertex"));
            }
        }
        // Shared geometry can be rebased for the cross-tile cache without
        // copying overlapping index or vertex ranges.
        let mut previous = 0..0;
        let mut end = 0;
        for run in &runs {
            if run.indices == previous {
                continue;
            }
            if run.indices.start != previous.end {
                return Err(malformed("unordered prototype indices"));
            }
            previous = run.indices.clone();
            let base = end;
            let span = &index_bytes[previous.start as usize * 4..previous.end as usize * 4];
            for bytes in span.chunks_exact(4) {
                let index = u32::from_le_bytes(bytes.try_into().unwrap());
                if index < base || index >= vertices {
                    return Err(malformed("invalid prototype vertex index"));
                }
                end = end.max(index + 1);
            }
        }
        if previous.end != indices || end != vertices {
            return Err(malformed("incomplete prototype table"));
        }
        for p in placements.chunks_exact(INSTANCE_STRIDE) {
            if [0, 4, 8, 12, 16, 20, 24, 32, 36, 48, 52, 56, 60].iter().any(|&i| !float(p, i).is_finite())
                || (float(p, 32).powi(2) + float(p, 36).powi(2) - 1.0).abs() >= 0.001
                || (p[31] != CompactTile::UNLIT && p[31] >= CompactTile::LIGHT_COUNT)
            {
                return Err(malformed("invalid model placement"));
            }
        }
        let mut storage = Vec::with_capacity(STORAGE_HEADER + placements.len());
        for min in tile.bounds_minimum {
            storage.extend_from_slice(&min.to_le_bytes());
        }
        storage.extend_from_slice(&[0; 4]);
        for (min, max) in tile.bounds_minimum.into_iter().zip(tile.bounds_maximum) {
            let inverse = if max > min { 1.0 / (max - min) } else { 0.0 };
            storage.extend_from_slice(&inverse.to_le_bytes());
        }
        storage.extend_from_slice(&[0; 4]);
        storage.extend_from_slice(placements);
        Ok(Self { runs, vertices: vertex_bytes.to_vec(), indices: index_bytes.to_vec(), storage })
    }
}
