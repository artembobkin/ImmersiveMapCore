// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Version 7 of the model tile: what is written comes back, a tile is its
//! models' pieces, and bytes that are not a tile are refused, never drawn.

use model_tile::compact::{assemble, from_octahedral, octahedral, pieces};
use model_tile::{CompactModel, CompactShadow, CompactTile, CompactVertex, ModelTileElement, ModelTileFormatError, ReplacedBuilding, format_version};

/// A box's corner cut into triangles that share corners, two colours, one light.
fn model(id: &str, at: f32) -> CompactModel {
    let vertex = |x: f32, y: f32, z: f32, colour, shade, light| CompactVertex { position: [at + x, y, z], normal: [0.0, -1.0, 0.0], colour, shade, light, wall: [0, 0], window: 0, glass: [0; 3] };
    CompactModel {
        id: id.to_owned(),
        latitude: 55.75,
        longitude: 37.62,
        altitude_meters: 1.5,
        replaced_buildings: vec![ReplacedBuilding { element: ModelTileElement::Way(77), map_tile_zoom: 15 }],
        colours: vec![[200, 100, 50], [10, 20, 30]],
        vertices: vec![
            vertex(0.0, 0.0, 0.0, 0, 255, 255),
            vertex(10.0, 0.0, 0.0, 0, 255, 255),
            vertex(10.0, 0.0, 20.0, 0, 128, 255),
            vertex(0.0, 0.0, 20.0, 0, 255, 255),
            // The first corner again: it becomes one vertex with it.
            vertex(0.0, 0.0, 0.0, 0, 255, 255),
            vertex(0.0, 5.0, 0.0, 1, 255, 3),
            vertex(10.0, 5.0, 0.0, 1, 255, 3),
            vertex(10.0, 5.0, 20.0, 1, 255, 3),
        ],
        indices: vec![0, 1, 2, 4, 2, 3, 7, 6, 5],
        shadow: None,
    }
}

/// A place of the tile's shadow vertices, in tile space.
fn shadow_position(tile: &CompactTile, vertex: usize) -> [f32; 3] {
    let at = vertex * CompactTile::SHADOW_VERTEX_STRIDE;
    std::array::from_fn(|axis| {
        let stored = u16::from_le_bytes([tile.shadow_vertices[at + axis * 2], tile.shadow_vertices[at + axis * 2 + 1]]);
        tile.bounds_minimum[axis] + f32::from(stored) / 65_535.0 * (tile.bounds_maximum[axis] - tile.bounds_minimum[axis])
    })
}

/// A model that stands in for no building, with `shadow` to cast by.
fn object(id: &str, at: f32, shadow: CompactShadow) -> CompactModel {
    CompactModel { replaced_buildings: Vec::new(), shadow: Some(shadow), ..model(id, at) }
}

#[test]
fn a_model_with_no_shadow_of_its_own_casts_none() {
    let read = CompactTile::decode(&tile(&[model("west", 0.0)])).unwrap();
    assert_eq!((read.models[0].first_shadow_index, read.models[0].shadow_index_count), (0, 0));
    assert!(read.shadow_vertices.is_empty() && read.shadow_indices.is_empty());
}

#[test]
fn a_model_casts_by_the_shadow_mesh_it_carries() {
    // A triangle reaching out of the drawn mesh: the model's box holds it.
    let shadow = CompactShadow { positions: vec![[200.0, 0.0, 0.0], [230.0, 0.0, 0.0], [230.0, 0.0, 40.0], [200.0, 0.0, 0.0]], indices: vec![0, 1, 2, 3, 2, 1] };
    let bytes = tile(&[model("house", 0.0), object("bridge", 200.0, shadow.clone()), object("pier", 400.0, shadow.clone())]);
    let read = CompactTile::decode(&bytes).unwrap();
    assert_eq!(read.bounds_maximum, [410.0, 5.0, 40.0]);
    assert_eq!(read.models[1].bounds_maximum, [230.0, 5.0, 40.0]);
    assert!(read.models[1].replaced_buildings.is_empty());
    // The house casts nothing itself, and the two objects their three corners each.
    assert_eq!(read.models.iter().map(|m| (m.first_shadow_index, m.shadow_index_count)).collect::<Vec<_>>(), [(0, 0), (0, 6), (6, 6)]);
    assert_eq!(read.shadow_vertices.len(), 6 * CompactTile::SHADOW_VERTEX_STRIDE);
    assert_eq!(read.shadow_indices, [0, 1, 2, 0, 2, 1, 3, 4, 5, 3, 5, 4]);
    for (i, index) in shadow.indices.iter().enumerate() {
        let vertex = read.shadow_indices[read.models[1].first_shadow_index + i] as usize;
        for (a, b) in shadow_position(&read, vertex).into_iter().zip(shadow.positions[*index as usize]) {
            assert!((a - b).abs() < 0.01, "{a} and {b}");
        }
    }
    // What is drawn is as it was.
    assert_eq!(read.models.iter().map(|m| (m.first_vertex, m.vertex_count, m.first_index, m.index_count)).collect::<Vec<_>>(), [(0, 7, 0, 9), (7, 7, 9, 9), (14, 7, 18, 9)]);
}

#[test]
fn a_model_with_an_empty_shadow_mesh_casts_by_the_mesh_it_is_drawn_by() {
    let bytes = tile(&[model("house", 0.0), object("statue", 100.0, CompactShadow::default())]);
    let read = CompactTile::decode(&bytes).unwrap();
    let statue = &read.models[1];
    assert_eq!((statue.first_shadow_index, statue.shadow_index_count), (0, 9));
    assert_eq!(read.shadow_vertices.len(), 7 * CompactTile::SHADOW_VERTEX_STRIDE);
    for i in 0..9 {
        let drawn = position(&read, read.indices[statue.first_index + i] as usize);
        assert_eq!(shadow_position(&read, read.shadow_indices[i] as usize), drawn);
    }
}

#[test]
fn a_shadow_mesh_that_is_not_one_is_refused() {
    let refused = |shadow: CompactShadow| object("bad", 0.0, shadow).piece().is_err();
    assert!(refused(CompactShadow { positions: vec![[0.0; 3]; 3], indices: vec![0, 1] }));
    assert!(refused(CompactShadow { positions: vec![[0.0; 3]; 3], indices: vec![0, 1, 3] }));
    assert!(refused(CompactShadow { positions: vec![[f32::NAN, 0.0, 0.0]; 3], indices: vec![0, 1, 2] }));
    // A piece cut short inside its shadow mesh, and one with bytes after it.
    let piece = object("cut", 0.0, CompactShadow { positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], indices: vec![0, 1, 2] }).piece().unwrap();
    for change in [-1i32, 1] {
        let mut bytes = piece.clone();
        bytes.resize((piece.len() as i32 + change) as usize, 0);
        let length = bytes.len() as u32;
        bytes[..4].copy_from_slice(&length.to_le_bytes());
        assert!(CompactTile::decode(&assemble(14, 0, 0, [bytes.as_slice()])).is_err());
    }
}

fn tile(models: &[CompactModel]) -> Vec<u8> {
    let made: Vec<Vec<u8>> = models.iter().map(|m| m.piece().unwrap()).collect();
    assemble(14, 9904, 5121, made.iter().map(Vec::as_slice))
}

fn position(tile: &CompactTile, vertex: usize) -> [f32; 3] {
    let at = vertex * CompactTile::VERTEX_STRIDE;
    std::array::from_fn(|axis| {
        let stored = u16::from_le_bytes([tile.vertices[at + axis * 2], tile.vertices[at + axis * 2 + 1]]);
        tile.bounds_minimum[axis] + f32::from(stored) / 65_535.0 * (tile.bounds_maximum[axis] - tile.bounds_minimum[axis])
    })
}

#[test]
fn a_tile_comes_back_as_it_was_written() {
    let bytes = tile(&[model("west", 0.0), model("east", 100.0)]);
    assert_eq!(format_version(&bytes), Some(7));
    let read = CompactTile::decode(&bytes).unwrap();
    assert_eq!((read.zoom, read.x, read.y), (14, 9904, 5121));
    assert_eq!((read.bounds_minimum, read.bounds_maximum), ([0.0, 0.0, 0.0], [110.0, 5.0, 20.0]));
    assert_eq!(read.models.iter().map(|m| (m.id.as_str(), m.first_vertex, m.vertex_count, m.first_index, m.index_count)).collect::<Vec<_>>(), [("west", 0, 7, 0, 9), ("east", 7, 7, 9, 9)]);
    assert_eq!(read.models[0].replaced_buildings, model("west", 0.0).replaced_buildings);
    assert_eq!((read.models[1].latitude, read.models[1].longitude, read.models[1].altitude_meters), (55.75, 37.62, 1.5));
    // Every corner of every triangle, in the order they were given.
    for (m, at) in [0.0, 100.0].into_iter().enumerate() {
        let source = model("", at);
        for (i, index) in source.indices.iter().enumerate() {
            let vertex = read.indices[read.models[m].first_index + i] as usize;
            let given = source.vertices[*index as usize];
            for (a, b) in position(&read, vertex).into_iter().zip(given.position) {
                assert!((a - b).abs() < 0.002, "{a} and {b}");
            }
            let stored = &read.vertices[vertex * CompactTile::VERTEX_STRIDE..][..CompactTile::VERTEX_STRIDE];
            assert_eq!(from_octahedral([stored[6] as i8, stored[7] as i8]), [0.0, -1.0, 0.0]);
            let shaded = source.colours[usize::from(given.colour)].map(|c| (f32::from(c) * f32::from(given.shade) / 255.0).round() as u8);
            assert_eq!(&stored[8..11], &shaded);
            assert_eq!(stored[11], given.light);
            // How tall its model is, and nothing after it.
            let height = CompactTile::model_height(20.0, 55.75, 14) as u16;
            assert_eq!(&stored[CompactTile::HEIGHT_OFFSET..], &[height.to_le_bytes(), [0, 0]].concat());
        }
    }
}

/// A model of one triangle about `x` and `y` of tile space, its origin in
/// the middle of the cell in `column` and `row` of the grid of the tile
/// 14/9904/5121, four cells a side, counted from the tile's south-west.
fn model_at(id: &str, column: f64, row: f64, x: f32, y: f32) -> CompactModel {
    let vertex = |dx: f32, dy: f32| CompactVertex { position: [x + dx, y + dy, 10.0], normal: [0.0, 0.0, 1.0], colour: 0, shade: 255, light: 255, wall: [0, 0], window: 0, glass: [0; 3] };
    let tiles = 16384.0;
    let longitude = (9904.0 + (column + 0.5) / 4.0) / tiles * 360.0 - 180.0;
    let south = 5121.0 + 1.0 - (row + 0.5) / 4.0;
    let latitude = (std::f64::consts::PI * (1.0 - 2.0 * south / tiles)).sinh().atan().to_degrees();
    CompactModel { latitude, longitude, vertices: vec![vertex(-5.0, -5.0), vertex(5.0, -5.0), vertex(5.0, 5.0)], indices: vec![0, 1, 2], colours: vec![[1, 2, 3]], ..model(id, 0.0) }
}

#[test]
fn the_models_come_out_in_the_order_of_their_cells() {
    // A tile of zoom 14 has four cells a side. The models are given against
    // the curve. A model lies in the cell of its origin wherever its mesh is:
    // one's origin is past the tile's edge, in the cell nearest to it, and
    // its mesh past the edge too.
    let given = [model_at("east", 2.0, 0.0, 3000.0, 100.0), model_at("north", 0.0, 1.0, 100.0, 1100.0), model_at("first", 0.0, 0.0, 100.0, 100.0), model_at("beside", 1.0, 0.0, 1100.0, 100.0), model_at("out", 5.0, -1.0, 5000.0, -50.0), model_at("second", 0.0, 0.0, 200.0, 200.0)];
    let read = CompactTile::decode(&tile(&given)).unwrap();
    assert_eq!((read.cells_per_side, read.cells.len()), (4, 16));
    assert_eq!(read.models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["first", "second", "beside", "north", "east", "out"]);
    // The curve: the column's bit first, then the row's.
    assert_eq!([(0, 0), (1, 0), (0, 1), (1, 1), (2, 0), (3, 0), (3, 3)].map(|(column, row)| CompactTile::cell_order(column, row)), [0, 1, 2, 3, 4, 5, 15]);
    // The cells' runs follow one another over every index, an empty cell's of none.
    let mut next = 0;
    for cell in &read.cells {
        assert_eq!(cell.first_index, next);
        next += cell.index_count;
    }
    assert_eq!(next, read.indices.len());
    assert_eq!(read.cells.iter().map(|cell| cell.index_count).collect::<Vec<_>>(), [6, 3, 3, 0, 3, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(CompactTile::cell_of_origin(given[1].latitude, given[1].longitude, 14, 9904, 5121), 2);
    // A cell's box is its models', past the tile's edge too.
    assert_eq!((read.cells[0].bounds_minimum, read.cells[0].bounds_maximum), ([95.0, 95.0, 10.0], [205.0, 205.0, 10.0]));
    assert_eq!((read.cells[5].bounds_minimum, read.cells[5].bounds_maximum), ([4995.0, -55.0, 10.0], [5005.0, -45.0, 10.0]));
    // The indices count from the tile's first vertex.
    assert_eq!(read.indices, (0..18).collect::<Vec<u32>>());
    assert_eq!([13, 14, 15, 16, 20].map(CompactTile::cells_per_side), [8, 4, 2, 2, 2]);
}

#[test]
fn a_tile_is_its_pieces_copied() {
    let (west, east) = (model("west", 0.0).piece().unwrap(), model("east", 100.0).piece().unwrap());
    let bytes = tile(&[model("west", 0.0), model("east", 100.0)]);
    assert_eq!(pieces(&bytes).unwrap().models, [west.as_slice(), east.as_slice()]);
    assert_eq!(CompactTile::decode(&assemble(14, 9904, 5121, [])).unwrap().models, []);
}

#[test]
fn a_normal_keeps_its_direction() {
    for x in -4i8..=4 {
        for y in -4i8..=4 {
            for z in -4i8..=4 {
                let v = [f32::from(x), f32::from(y), f32::from(z)];
                let length = v.iter().map(|c| c * c).sum::<f32>().sqrt();
                if length == 0.0 {
                    continue;
                }
                let unit = v.map(|c| c / length);
                let back = from_octahedral(octahedral(unit));
                let cosine: f32 = unit.iter().zip(back).map(|(a, b)| a * b).sum();
                assert!(cosine > 0.9995, "{unit:?} came back as {back:?}");
            }
        }
    }
}

#[test]
fn what_no_tile_can_hold_is_refused_when_written() {
    let refused = |change: fn(&mut CompactModel)| {
        let mut wrong = model("wrong", 0.0);
        change(&mut wrong);
        wrong.piece().unwrap_err().to_string()
    };
    assert!(refused(|m| m.vertices[0].colour = 2).contains("a colour there is not"));
    assert!(refused(|m| m.vertices[0].light = 24).contains("a light there is not"));
    assert!(refused(|m| m.indices[0] = 8).contains("a vertex there is not"));
    assert!(refused(|m| m.indices.push(0)).contains("whole triangles"));
    assert!(refused(|m| m.vertices[0].position[0] = f32::NAN).contains("not a number"));
    let large = |count: u32| {
        let vertices = (0..count).map(|i| CompactVertex { position: [(i % 256) as f32, (i / 256) as f32, 0.0], normal: [0.0, 0.0, 1.0], colour: 0, shade: 255, light: 255, wall: [0, 0], window: 0, glass: [0; 3] }).collect();
        CompactModel { vertices, indices: (0..count).collect(), ..model("large", 0.0) }
    };
    assert!(large(65_538).piece().unwrap_err().to_string().contains("65538 vertices, and 65535 is the most"));
    let whole = assemble(14, 0, 0, [large(65_535).piece().unwrap().as_slice()]);
    assert_eq!(CompactTile::decode(&whole).unwrap().indices.last(), Some(&65_534));
    // Two such models in a tile: the second's indices count on past 65535.
    let two = assemble(14, 0, 0, [large(65_535).piece().unwrap().as_slice(), large(65_535).piece().unwrap().as_slice()]);
    assert_eq!(CompactTile::decode(&two).unwrap().indices.last(), Some(&131_069));
}

#[test]
fn a_wall_with_drawn_windows_comes_back_and_a_piece_without_them_is_as_before() {
    let plain = model("plain", 0.0).piece().unwrap();
    // One face over five windows and three storeys, starting a quarter of a
    // cell in, its light the windows'.
    let mut walled = model("walled", 100.0);
    let window = CompactTile::window(0.5, 0.6, true);
    let glass = [90, 122, 148];
    for (vertex, wall) in walled.vertices.iter_mut().zip([[64, 0], [1344, 0], [1344, 768], [64, 768], [64, 0]]) {
        (vertex.wall, vertex.window, vertex.glass, vertex.light) = (wall, window, glass, 2);
    }
    let piece = walled.piece().unwrap();
    // Eight more bytes a vertex, and the mark in the colour count.
    assert_eq!(piece.len(), plain.len() - "plain".len() + "walled".len() + 7 * 8);
    assert_eq!(u16::from_le_bytes([piece[58], piece[59]]), 2 | CompactTile::WINDOWS_FLAG);
    assert_eq!(u16::from_le_bytes([plain[58], plain[59]]), 2);

    // Both in one tile: the plain model's vertices have no windows.
    let read = CompactTile::decode(&assemble(14, 9904, 5121, [plain.as_slice(), piece.as_slice()])).unwrap();
    let windows = |vertex: usize| {
        let at = vertex * CompactTile::VERTEX_STRIDE;
        let short = |offset: usize| u16::from_le_bytes([read.vertices[at + offset], read.vertices[at + offset + 1]]);
        let glass = <[u8; 3]>::try_from(&read.vertices[at + CompactTile::GLASS_OFFSET..at + CompactTile::GLASS_OFFSET + 3]).unwrap();
        (read.vertices[at + CompactTile::LIGHT_OFFSET], [short(CompactTile::WALL_OFFSET), short(CompactTile::WALL_OFFSET + 2)], read.vertices[at + CompactTile::WINDOW_OFFSET], glass)
    };
    assert!((0..7).all(|vertex| windows(vertex) == (windows(vertex).0, [0, 0], 0, [0; 3])));
    let corners: Vec<_> = read.indices[9..15].iter().map(|index| windows(*index as usize)).collect();
    let corner = |bay, storey| (2, [bay, storey], window, glass);
    assert_eq!(corners, [corner(64, 0), corner(1344, 0), corner(1344, 768), corner(64, 0), corner(1344, 768), corner(64, 768)]);
    // The other face of the model has none.
    assert!(read.indices[15..18].iter().all(|index| windows(*index as usize) == (3, [0, 0], 0, [0; 3])));

    // The window's byte: half a bay wide, six tenths of a storey tall, arched.
    assert_eq!(window, 8 | 4 << 4 | 1 << 7);
    assert_eq!(CompactTile::window(0.0, 0.0, false), 1, "never the 0 of a face with none");
    assert_eq!(CompactTile::window(1.0, 1.0, false), 15 | 7 << 4);
}

#[test]
fn no_bytes_make_it_read_past_them() {
    let bytes = tile(&[model("west", 0.0), model("east", 100.0)]);
    for length in 0..bytes.len() {
        assert!(CompactTile::decode(&bytes[..length]).is_err(), "cut to {length}");
    }
    let mut longer = bytes.clone();
    longer.push(0);
    assert!(CompactTile::decode(&longer).is_err());
    // Any byte changed is another tile or an error, and an index never names a vertex outside its model's.
    for at in 0..bytes.len() {
        for value in [0, 1, 127, 128, 255] {
            let mut changed = bytes.clone();
            changed[at] = value;
            if let Ok(tile) = CompactTile::decode(&changed) {
                for m in &tile.models {
                    assert!(tile.indices[m.first_index..m.first_index + m.index_count].iter().all(|i| (m.first_vertex..m.first_vertex + m.vertex_count).contains(&(*i as usize))));
                }
            }
        }
    }
    let mut old = bytes;
    old[4] = 6;
    assert_eq!(CompactTile::decode(&old).unwrap_err(), ModelTileFormatError::UnsupportedVersion(6));
}

/// A map tile holds a building tile whole: the layer of its buildings and its
/// models, byte for byte, and nothing else.
#[test]
fn the_building_part_of_a_map_tile_is_its_layer_and_its_models() {
    use model_tile::building_tile::{building_part, instances_of, models_of, with_models_and_instances};
    let models = tile(&[model("west", 0.0)]);
    let instances = b"IMSI\x01\0\0\0rest";
    // A layer's version, and then its name.
    let roads = [0x1A, 0x09, 0x78, 0x02, 0x0A, 0x05, b'r', b'o', b'a', b'd', b's'];
    let buildings = [0x1A, 0x0D, 0x0A, 0x09, b'b', b'u', b'i', b'l', b'd', b'i', b'n', b'g', b's', 0x78, 0x02];
    let nameless = [0x1A, 0x02, 0x78, 0x02];
    let number = [0x28, 0xAC, 0x02];
    let map = with_models_and_instances(&[&roads[..], &buildings, &nameless, &number].concat(), &models, instances).unwrap();
    let part = building_part(&map, "buildings").unwrap();
    assert_eq!(part, with_models_and_instances(&buildings, &models, instances).unwrap());
    assert_eq!(models_of(&part).unwrap(), Some(models.as_slice()));
    assert_eq!(instances_of(&part).unwrap(), Some(instances.as_slice()));
    assert_eq!(building_part(&part, "buildings").unwrap(), part, "a building tile is its own part");

    assert!(building_part(&[&roads[..], &number].concat(), "buildings").unwrap().is_empty());
    assert!(building_part(&[], "buildings").unwrap().is_empty());
    assert!(building_part(&map[..map.len() - 1], "buildings").is_err());
}

#[test]
fn a_building_tile_carries_its_models() {
    use model_tile::building_tile::{MODELS_FIELD, models_of, with_models};
    // A vector tile of one layer, the field 3, and a field no reader knows.
    let buildings = [0x1A, 0x03, b'a', b'b', b'c', 0x28, 0xAC, 0x02];
    let models = tile(&[model("west", 0.0)]);
    assert_eq!(MODELS_FIELD, 16);
    assert_eq!(models_of(&buildings).unwrap(), None);
    assert_eq!(with_models(&buildings, &[]).unwrap(), buildings, "a tile with no models is as it was");

    let whole = with_models(&buildings, &models).unwrap();
    assert_eq!(&whole[..buildings.len()], &buildings, "the buildings are copied");
    assert_eq!(&whole[buildings.len()..buildings.len() + 2], &[0x82, 0x01], "the field 16 of bytes");
    assert_eq!(models_of(&whole).unwrap(), Some(models.as_slice()));
    assert_eq!(CompactTile::decode(models_of(&whole).unwrap().unwrap()).unwrap().models[0].id, "west");

    // Other models take the place of the ones there, and none take them out.
    let other = tile(&[model("east", 100.0)]);
    assert_eq!(models_of(&with_models(&whole, &other).unwrap()).unwrap(), Some(other.as_slice()));
    assert_eq!(with_models(&whole, &[]).unwrap(), buildings);
    // Models alone are a tile too.
    assert_eq!(models_of(&with_models(&[], &models).unwrap()).unwrap(), Some(models.as_slice()));

    // No bytes make it read past them.
    for length in 0..whole.len() {
        let cut = models_of(&whole[..length]);
        assert!(cut.is_err() || cut == Ok(None), "cut to {length}");
    }
    assert!(models_of(&[0x83, 0x01]).is_err(), "a group is no field of a vector tile");
    assert!(models_of(&[0x80, 0x01, 0x05]).is_err(), "the models are bytes, not a number");
}

/// What the tile says of its models' sizes goes with them: into the part an
/// engine keeps, out with the models, and past what cannot be read.
#[test]
fn a_building_tile_says_which_of_its_models_are_larger_from_afar() {
    use model_tile::building_tile::{EnlargedModel, building_part, enlarged_of, model_fields, models_of, with_enlarged, with_models};
    let models = tile(&[model("west", 0.0)]);
    let plain = with_models(&[], &models).unwrap();
    assert_eq!(enlarged_of(&plain).unwrap(), []);
    assert_eq!(model_fields(&plain).unwrap(), Some(models.clone()), "a tile that says nothing is kept as it was");

    let large = [EnlargedModel { id: "west".into(), baked: 5.0, life_size_zoom: 13.322 }];
    let whole = with_enlarged(plain.clone(), &large);
    assert_eq!(&whole[plain.len()..plain.len() + 2], &[0x92, 0x01], "the field 18 of bytes");
    assert_eq!(models_of(&whole).unwrap(), Some(models.as_slice()));
    for kept in [whole.clone(), building_part(&whole, "buildings").unwrap(), model_fields(&whole).unwrap().unwrap()] {
        assert_eq!(enlarged_of(&kept).unwrap(), large);
    }
    assert!(with_models(&whole, &[]).unwrap().is_empty());

    // An entry of no id, and one of a size that is none.
    let none = with_enlarged(plain.clone(), &[EnlargedModel { baked: 0.0, ..large[0].clone() }]);
    assert_eq!(enlarged_of(&[&none[..], &[0x92, 0x01, 0x00]].concat()).unwrap(), []);
}
