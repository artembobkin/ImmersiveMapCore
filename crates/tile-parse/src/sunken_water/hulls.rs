// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The buildings that stand on the sunken water, the landing stages and the
//! ships among them: their walls go on from the streets' level down to it.
//! They are drawn with the water and not with the buildings, whose depth has
//! everything below the streets show through the banks.

use super::mesh::{Face, Lookup, MeshWriter, surface};
use crate::buildings::packing::{BuildingTileMeta, EXTRUDED_POSITION_SCALE, EXTRUDED_VERTEX_STRIDE};
use crate::unification::read_indices;
use map_style::style::TilePolygonStyle;

/// How far inside a wall the water is looked for, in metres, and how many times along it.
const PROBE: f64 = 1.0;
const PROBES: usize = 8;

pub(super) fn add(writer: &mut MeshWriter, arena: &[u8], meta: &BuildingTileMeta, depth_at: &dyn Fn(f64, f64) -> f64, water: &Lookup<'_>, units_per_metre: f64) {
    if meta.is_flat {
        return;
    }
    let [vertices, indices, styles] = meta.spans;
    let bytes = |span: &crate::unification::ArenaSpan| arena.get(span.byte_offset..span.byte_offset + span.byte_count).unwrap_or_default();
    let (vertices, styles) = (bytes(&vertices), bytes(&styles));
    let probe = PROBE * units_per_metre;
    for triangle in read_indices(arena, &indices).as_chunks::<3>().0 {
        // A wall stands on the ground by one edge of one of its two triangles.
        let mut foot = triangle.iter().filter_map(|&i| vertices.get(i as usize * EXTRUDED_VERTEX_STRIDE..(i as usize + 1) * EXTRUDED_VERTEX_STRIDE)).filter(|v| v[4] == 0 && v[5] == 0);
        let (Some(a), Some(b), None) = (foot.next(), foot.next(), foot.next()) else { continue };
        let normal = [a[6], a[7]].map(|n| n as i8 as f64 / 127.0);
        if normal[0].hypot(normal[1]) < 0.5 {
            continue;
        }
        let place = |v: &[u8]| [0, 2].map(|at| i16::from_le_bytes([v[at], v[at + 1]]) as f64 / EXTRUDED_POSITION_SCALE as f64);
        let ends = [place(a), place(b)];
        let is_over = (0..PROBES).any(|k| {
            let t = (k as f64 + 0.5) / PROBES as f64;
            let at = |axis: usize| ends[0][axis] + (ends[1][axis] - ends[0][axis]) * t - normal[axis] * probe;
            water.has(at(0), at(1))
        });
        if !is_over {
            continue;
        }
        let depths = ends.map(|[x, y]| depth_at(x, y));
        let style = a[9] as usize * TilePolygonStyle::BYTES;
        let color = styles.get(style..style + 4).map_or(0, |bytes| u32::from_le_bytes(bytes.try_into().expect("4 bytes")));
        let face = Face { ends, bottoms: depths.map(|depth| -depth), depths, normal };
        writer.face(&face, surface::BUILDING + color as f32);
        writer.face_shadow(&face);
    }
}
