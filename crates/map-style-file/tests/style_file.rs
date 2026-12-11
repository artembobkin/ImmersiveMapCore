//! The .imstyle file read, written and checked. `tests/data/example.imstyle`
//! is the file of `example.json` as this crate writes it: the web engine's
//! tests read and write the same bytes. `UPDATE_EXAMPLE=1` writes it again.

use map_style_file::{
    FORMAT_VERSION, MAGIC, ReadError, StyleFile, from_engine_json, read, schema_json,
    to_engine_json, write,
};
use serde_json::{Value, json};

fn example() -> Value {
    serde_json::from_str(include_str!("data/example.json")).expect("example.json")
}

fn file_of(patch: &Value) -> StyleFile {
    let mut file = StyleFile::new("0.5.0");
    file.settings = from_engine_json(patch).expect("a patch of the schema");
    file
}

fn problems_of(patch: Value) -> Vec<String> {
    match read(&write(&file_of(&patch))) {
        Err(ReadError::Invalid(problems)) => problems.iter().map(ToString::to_string).collect(),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn the_example_survives_a_round_trip() {
    let bytes = write(&file_of(&example()));
    assert_eq!(&bytes[..4], &MAGIC);
    let back = read(&bytes).expect("the file reads");
    assert_eq!(back.engine_version, "0.5.0");
    assert_eq!(to_engine_json(&back.settings), example());
}

#[test]
fn the_example_file_is_what_this_crate_writes() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/example.imstyle");
    let bytes = write(&file_of(&example()));
    if std::env::var_os("UPDATE_EXAMPLE").is_some() {
        std::fs::write(path, &bytes).expect("example.imstyle written");
        // The file built in below is the one before this run.
        return;
    }
    // Built in, so the test runs where the source tree is not (on a device).
    assert_eq!(
        include_bytes!("data/example.imstyle").as_slice(),
        bytes,
        "UPDATE_EXAMPLE=1 writes it again"
    );
}

#[test]
fn an_empty_file_is_every_default() {
    let back = read(&write(&StyleFile::new("0.5.0"))).expect("the file reads");
    assert_eq!(to_engine_json(&back.settings), json!({}));
}

#[test]
fn a_value_out_of_its_range_is_refused_with_its_path() {
    let problems = problems_of(
        json!({ "scene": { "groundFog": { "maximumOpacity": { "8": 0, "10": 1.5 } } } }),
    );
    assert_eq!(
        problems,
        ["scene.groundFog.maximumOpacity[zoom 10]: 1.5 is out of its range 0…1"]
    );
    let problems = problems_of(json!({ "scene": { "fog": { "skyColor": [0.2, -0.1, 3] } } }));
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(
        problems[0].starts_with("scene.fog.skyColor.g: -0.1"),
        "{problems:?}"
    );
    let problems = problems_of(json!({ "tiles": { "groundRelief": { "exaggeration": -2 } } }));
    assert_eq!(
        problems,
        ["tiles.groundRelief.exaggeration: -2 is out of its range: at least 0"]
    );
}

#[test]
fn a_number_that_is_not_finite_is_refused() {
    let mut file = file_of(&json!({ "tiles": { "groundRelief": { "exaggeration": 1 } } }));
    let relief = file
        .settings
        .get_field_by_name("tiles")
        .unwrap()
        .as_message()
        .unwrap()
        .get_field_by_name("ground_relief")
        .unwrap()
        .as_message()
        .unwrap()
        .clone();
    let mut relief = relief;
    relief.set_field_by_name("exaggeration", prost_reflect::Value::F64(f64::NAN));
    let mut tiles = file
        .settings
        .get_field_by_name("tiles")
        .unwrap()
        .as_message()
        .unwrap()
        .clone();
    tiles.set_field_by_name("ground_relief", prost_reflect::Value::Message(relief));
    file.settings
        .set_field_by_name("tiles", prost_reflect::Value::Message(tiles));
    match read(&write(&file)) {
        Err(ReadError::Invalid(p)) => assert_eq!(p[0].path, "tiles.groundRelief.exaggeration"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_curve_needs_a_stop_and_a_list_item_is_whole() {
    let problems = problems_of(json!({ "scene": { "shadows": { "strength": {} } } }));
    assert_eq!(
        problems,
        ["scene.shadows.strength: a curve needs at least one stop"]
    );
    let problems = problems_of(
        json!({ "mapStyle": { "theme": { "routeShields": { "rules": [{ "network": "US:I" }] } } } }),
    );
    assert!(
        problems
            .iter()
            .all(|p| p.starts_with("mapStyle.theme.routeShields.rules[0].")
                && p.ends_with("missing: it is written whole")),
        "{problems:?}"
    );
}

#[test]
fn what_is_not_a_style_file_is_refused() {
    assert_eq!(read(b"{\"scene\":{}}"), Err(ReadError::NotAStyleFile));
    let mut later = write(&StyleFile::new("9.0.0"));
    // format_version is field 1, a varint: 08 01 → 08 02.
    assert_eq!(&later[4..6], &[0x08, FORMAT_VERSION as u8]);
    later[5] = 2;
    assert_eq!(read(&later), Err(ReadError::UnsupportedFormatVersion(2)));
}

#[test]
fn a_patch_names_settings_the_schema_has() {
    let error = from_engine_json(&json!({ "scene": { "fogg": {} } })).unwrap_err();
    assert_eq!(error.to_string(), "scene.fogg: no such setting");
    let error = from_engine_json(&json!({ "attribution": { "position": "middle" } })).unwrap_err();
    assert_eq!(
        error.to_string(),
        "attribution.position: \"middle\" is not one of the values"
    );
}

#[test]
fn the_schema_table_has_every_group_with_keys_and_ranges() {
    let table: Value = serde_json::from_str(&schema_json()).expect("the table");
    let keys: Vec<&str> = table["messages"]["Settings"]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        keys,
        [
            "renderLoop",
            "camera",
            "presentation",
            "mapStyle",
            "tiles",
            "labels",
            "scene",
            "pins",
            "attribution",
            "postProcessing",
            "viewReuse",
            "debug",
            "controls",
            "modelArchive",
            "tileGrid"
        ]
    );
    let network = table["messages"]["NetworkSettings"]["fields"]
        .as_array()
        .unwrap();
    let archive = network
        .iter()
        .find(|f| f["key"] == "tileArchiveURL")
        .unwrap();
    assert_eq!(archive["nullNumber"], json!(5));
    let opacity = table["messages"]["GroundFogSettings"]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["key"] == "maximumOpacity")
        .unwrap()
        .clone();
    assert_eq!(opacity["range"], json!([0.0, 1.0]));
    let docs: Value = serde_json::from_str(&map_style_file::schema_docs_json()).expect("the docs");
    assert!(
        docs["messages"]["GroundFogSettings"]["fields"]["maximumOpacity"]
            .as_str()
            .unwrap()
            .contains("veils")
    );
}

/// The standard's defaults name every setting of the schema, each with a
/// value it may hold, and survive the file.
#[test]
fn the_defaults_are_every_setting() {
    let defaults: Value = serde_json::from_str(map_style_file::DEFAULTS).expect("defaults.json");
    let settings = map_style_file::from_engine_json(&defaults).expect("the defaults are settings");
    let problems = map_style_file::check_whole(&settings);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(to_engine_json(&settings), defaults);
}

/// The schema says how soon a changed setting shows on an open map: a
/// field's class is in the table, where a port and an editor read it.
#[test]
fn the_table_carries_how_soon_a_setting_applies() {
    let table: serde_json::Value = serde_json::from_str(&map_style_file::schema_json()).unwrap();
    let field = |message: &str, key: &str| {
        table["messages"][message]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["key"] == key)
            .unwrap_or_else(|| panic!("{message}.{key}"))
            .clone()
    };
    assert_eq!(field("Settings", "mapStyle")["apply"], "tiles");
    assert_eq!(field("LabelAppearance", "fillColor")["apply"], "frame");
    assert_eq!(field("ProtomapsBasemapTheme", "globeLayers")["apply"], "frame");
    assert_eq!(field("PostProcessingSettings", "multisampleCount")["apply"], "renderer");
    assert!(field("LabelAppearance", "sizePoints").get("apply").is_none());
}

/// The night is a style file: `presets/night.imstyle` is `night.json` as
/// this crate writes it, every value of it in its range, and it changes
/// only how the map looks. `UPDATE_EXAMPLE=1` writes it again.
#[test]
fn the_night_is_a_style_file() {
    let patch: Value = serde_json::from_str(map_style_file::presets::NIGHT_PATCH).expect("night.json");
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/presets/night.imstyle");
    let bytes = write(&file_of(&patch));
    if std::env::var_os("UPDATE_EXAMPLE").is_some() {
        std::fs::write(path, &bytes).expect("night.imstyle written");
        // The file built in below is the one before this run.
        return;
    }
    // Built in, so the test runs where the source tree is not (on a device).
    assert_eq!(map_style_file::presets::NIGHT_FILE, bytes, "UPDATE_EXAMPLE=1 writes it again");
    let back = read(&bytes).expect("the night reads");
    assert_eq!(to_engine_json(&back.settings), patch);
    assert_eq!(map_style_file::check(&back), vec![]);
    let groups: Vec<&String> = patch.as_object().unwrap().keys().collect();
    assert_eq!(groups, ["mapStyle", "scene"]);
}

/// A look and the data it draws are one file: the overview's archive is
/// carried as an asset the settings name, and a file that names an asset
/// it does not carry is refused.
#[test]
fn the_settings_name_the_assets_the_file_carries() {
    let patch = json!({ "tiles": { "overview": { "source": { "kind": "asset", "name": "overview" } } } });
    let mut file = file_of(&patch);
    let problems = map_style_file::check(&file);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].path, "tiles.overview.source.asset.name");

    file.assets.push(map_style_file::Asset {
        name: "overview".into(),
        media_type: "application/vnd.pmtiles".into(),
        data: vec![1, 2, 3],
    });
    assert_eq!(map_style_file::check(&file), vec![]);
    let back = read(&write(&file)).expect("the file reads");
    assert_eq!(back.assets, file.assets);
    assert_eq!(to_engine_json(&back.settings), patch);
}
