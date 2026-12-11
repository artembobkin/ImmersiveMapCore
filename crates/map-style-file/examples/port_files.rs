//! Writes what a port of the .imstyle file takes from this crate into a
//! directory: the schema's table (`schema.json`, `schema_json`), the example
//! file (`example.imstyle`), its settings as the engine's patch
//! (`example.json`), the default of every setting (`defaults.json`) and the night preset (`night.imstyle`). The Swift engine's `Tools/StyleFile` script runs it:
//!
//! ```sh
//! cargo run -p map-style-file --example port_files -- <directory>
//! ```

use std::path::PathBuf;

fn main() {
    let Some(directory) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: port_files <directory>");
        std::process::exit(2);
    };
    std::fs::create_dir_all(&directory).expect("the directory");
    let write = |name: &str, bytes: &[u8]| {
        std::fs::write(directory.join(name), bytes)
            .unwrap_or_else(|error| panic!("{name} not written: {error}"));
    };
    write("schema.json", map_style_file::schema_json().as_bytes());
    write("example.imstyle", map_style_file::example::FILE);
    write("example.json", map_style_file::example::PATCH.as_bytes());
    write("defaults.json", map_style_file::DEFAULTS.as_bytes());
    write("night.imstyle", map_style_file::presets::NIGHT_FILE);
}
