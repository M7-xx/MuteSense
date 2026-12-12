//! Embeds the icon, the manifest (modern look, sharp on high-DPI screens) and the
//! version info. The version always comes from Cargo.toml.

use std::{env, fs, path::PathBuf};

fn main() {
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let mut nums: Vec<&str> = version.split(['.', '-']).take(3).collect();
    nums.resize(3, "0");
    let comma = format!("{},{},{},0", nums[0], nums[1], nums[2]);

    let assets = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets");
    let template = fs::read_to_string(assets.join("mutesense.rc")).unwrap();
    let rc = template
        .replace("@VERSION_COMMA@", &comma)
        .replace("@VERSION@", &version)
        .replace("@ASSETS@", &assets.display().to_string().replace('\\', "\\\\"));

    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("mutesense.rc");
    fs::write(&out, rc).unwrap();
    println!("cargo:rerun-if-changed=assets");
    embed_resource::compile(&out, embed_resource::NONE).manifest_optional().unwrap();
}
