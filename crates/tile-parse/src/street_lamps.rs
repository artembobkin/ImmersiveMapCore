// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! The street lamps of a map tile: the points of the `pois` layer whose
//! kind is `street_lamp`, which the tiles carry from zoom 15. They are no
//! label, so the style is not asked about them, and the tile keeps them
//! beside its arena whether the map draws them or not.

use mvt::{GeometryType, Value};
use serde::{Deserialize, Serialize};

use crate::coordinate_space::{TILE_EXTENT_I32, tile_y};
use crate::geom::V2;
use crate::layer_geometry::LayerGeometry;
use crate::tile::{Tile, quarters};

/// The coarsest tile with lamps.
pub const COARSEST_ZOOM: i32 = 15;
const LAYER: &str = "pois";
const KIND: &str = "street_lamp";

/// The lamps of a tile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreetLampPoints {
    /// x and y of each in turn, in render space, whole tile units of 0 to
    /// 4096. A quarter's together.
    pub points: Vec<u16>,
    /// Where each quarter's lamps start, the count last.
    pub quarter_starts: Vec<u32>,
}

/// The lamps of a decoded tile, `None` for one too coarse to have any.
pub fn read(decoded: &mvt::Tile<'_>, tile: Tile) -> Option<StreetLampPoints> {
    if tile.z < COARSEST_ZOOM {
        return None;
    }
    let mut by_quarter: [Vec<u16>; quarters::COUNT] = Default::default();
    for layer in decoded.layers.iter().filter(|layer| layer.name == LAYER && layer.values.contains(&Value::String(KIND))) {
        let geometry = LayerGeometry::new(layer.extent);
        for feature in layer.features().flatten() {
            if feature.geometry_type != GeometryType::Point || layer.property(&feature, "kind") != Some(Value::String(KIND)) {
                continue;
            }
            for point in geometry.points(&feature) {
                // A point outside the tile is its neighbour's.
                if !(0..TILE_EXTENT_I32).contains(&point.x) || !(0..TILE_EXTENT_I32).contains(&point.y) {
                    continue;
                }
                let quarter = quarters::of_tile_point(V2::new(point.x as f32, point.y as f32));
                by_quarter[quarter].extend([point.x as u16, tile_y(point.y as f32) as u16]);
            }
        }
    }
    let mut lamps = StreetLampPoints { points: Vec::new(), quarter_starts: vec![0] };
    for quarter in by_quarter {
        lamps.points.extend(quarter);
        lamps.quarter_starts.push(lamps.points.len() as u32 / 2);
    }
    Some(lamps)
}
