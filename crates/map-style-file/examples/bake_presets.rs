// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Rebuild the distributable presets and the tests' example from their
//! editable settings.
use map_style_file::{StyleFile, from_engine_json, write};
use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for name in ["presets/day", "presets/night", "tests/data/example"] {
        let json = std::fs::read(root.join(format!("{name}.json"))).unwrap();
        let settings = serde_json::from_slice(&json).unwrap();
        let mut file = StyleFile::new("0.5.0");
        file.settings = from_engine_json(&settings).expect("the settings");
        std::fs::write(root.join(format!("{name}.imstyle")), write(&file)).unwrap();
    }
}
