//! With the feature `dlss` the library of NVIDIA has to lie beside the program.

use std::path::Path;

const LIBRARY: &str = "sdk/dlss/lib/Windows_x86_64/rel/nvngx_dlss.dll";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    if std::env::var_os("CARGO_FEATURE_DLSS").is_none() || !windows {
        return;
    }
    println!("cargo:rerun-if-changed={LIBRARY}");
    // target/release/build/lso_bevy-1234/out
    let out = std::env::var_os("OUT_DIR").expect("cargo sets it");
    let beside = Path::new(&out).ancestors().nth(3).expect("a target folder");
    let name = Path::new(LIBRARY).file_name().expect("a file");
    if let Err(error) = std::fs::copy(LIBRARY, beside.join(name)) {
        println!("cargo:warning={LIBRARY}: {error}. See tools/get_dlss.py.");
    }
}
