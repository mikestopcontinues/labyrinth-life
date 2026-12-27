#![forbid(unsafe_code)]

use lablife_core::ModelManifest;
use std::env;
use std::error::Error;
use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=../../data/models/manifest.toml");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let manifest_toml_path = manifest_dir.join("../../data/models/manifest.toml");
    let raw_toml = fs::read_to_string(&manifest_toml_path)?;
    let manifest = ModelManifest::from_toml_str(&raw_toml)?;
    let serialized_json = serde_json::to_string(&manifest)?;

    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    fs::write(out_dir.join("manifest.json"), serialized_json)?;
    Ok(())
}
