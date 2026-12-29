// Copyright (c) 2025-2026 Artem Bobkin.
// SPDX-License-Identifier: MIT

//! Rebuild the distributable presets from their editable settings.
use map_style_file::{StyleFile, from_engine_json, write};
use std::path::Path;

fn main() {
    let presets = Path::new(env!("CARGO_MANIFEST_DIR")).join("presets");
    for name in ["day", "night"] {
        let json = std::fs::read(presets.join(format!("{name}.json"))).unwrap();
        let settings = serde_json::from_slice(&json).unwrap();
        let mut file = StyleFile::new("0.5.0");
        file.settings = from_engine_json(&settings).expect("preset settings");
        std::fs::write(presets.join(format!("{name}.imstyle")), write(&file)).unwrap();
    }
}
