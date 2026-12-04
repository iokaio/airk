// SPDX-License-Identifier: Apache-2.0
//! Freeze the approved Workbench model manifest and its fingerprint together.

use sha2::{Digest, Sha256};
use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    const INPUT: &str = "AIRK_SCORING_CATALOG_FILE";
    println!("cargo:rerun-if-env-changed={INPUT}");
    if env::var_os("CARGO_FEATURE_WORKBENCH_SCORING_WINDOWS").is_none()
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64")
    {
        return Ok(());
    }
    let input = env::var_os(INPUT).map(PathBuf::from).ok_or_else(|| {
        io::Error::other("Set AIRK_SCORING_CATALOG_FILE to the approved scoring manifest")
    })?;
    println!("cargo:rerun-if-changed={}", input.display());
    let manifest = fs::read(input)?;
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo build output directory"));
    fs::write(output.join("scoring-manifest.json"), &manifest)?;
    println!(
        "cargo:rustc-env=AIRK_SCORING_MANIFEST_BYTES={}",
        manifest.len()
    );
    println!(
        "cargo:rustc-env=AIRK_SCORING_MANIFEST_SHA256={:x}",
        Sha256::digest(manifest)
    );
    Ok(())
}
