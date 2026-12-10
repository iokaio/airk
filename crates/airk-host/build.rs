// SPDX-License-Identifier: Apache-2.0
//! Snapshot the authenticated offline service inputs.
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

fn json(path: &Path) -> Value {
    println!("cargo:rerun-if-changed={}", path.display());
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// Pin the exact bytes seen by the compiler even when an external cache is updated.
fn snapshot(source: &Path, destination: &Path, row: &Value) {
    println!("cargo:rerun-if-changed={}", source.display());
    let metadata =
        fs::symlink_metadata(source).unwrap_or_else(|e| panic!("{}: {e}", source.display()));
    assert!(metadata.is_file() && !metadata.file_type().is_symlink());
    assert_eq!(Some(metadata.len()), row["bytes"].as_u64());
    let bytes = fs::read(source).unwrap();
    assert_eq!(Some(bytes.len() as u64), row["bytes"].as_u64());
    assert_eq!(format!("{:x}", Sha256::digest(&bytes)), row["sha256"]);
    fs::write(destination, bytes).unwrap();
}

fn verified_files(
    rows: &[Value],
    key: &str,
    names: &[&str],
    source: &Path,
    destination: &Path,
) -> Vec<String> {
    let mut remaining: BTreeSet<_> = names.iter().copied().collect();
    let mut includes = Vec::new();
    fs::create_dir_all(destination).unwrap();
    for row in rows {
        let name = row[key].as_str().unwrap();
        assert!(
            remaining.remove(name),
            "unexpected or repeated model asset {name}"
        );
        let path = destination.join(name);
        snapshot(&source.join(name), &path, row);
        includes.push(format!("({name:?}, include_bytes!({path:?}))"));
    }
    assert!(remaining.is_empty(), "missing model assets");
    includes
}

fn main() {
    println!("cargo:rerun-if-env-changed=AIRK_BUNDLED_MODEL_DIR");
    let workspace = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let catalog = json(&workspace.join("crates/airk-retrieval/src/model_catalog.json"));
    assert_eq!(catalog["schema"], 3);
    let profile = &catalog["profiles"]
        .as_array()
        .filter(|p| p.len() == 1)
        .unwrap()[0];
    let id = profile["id"].as_str().unwrap();
    assert_eq!(id, "minilm-l6-v2-candle-fp16-v1");
    assert_eq!(id, catalog["default_profile"]);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let model_dir = out.join(id);
    fs::create_dir_all(&model_dir).unwrap();
    let manifest = model_dir.join("model.json");
    fs::write(&manifest, serde_json::to_vec(&profile["manifest"]).unwrap()).unwrap();
    if env::var_os("CARGO_FEATURE_BUNDLED_MODEL").is_none() {
        return;
    }
    let policy = json(&workspace.join("fixtures/models/model-policy.json"));
    assert_eq!(policy["schema"], "airk.minilm.native-policy/3");
    assert_eq!(policy["catalog"], catalog);
    let cache = env::var_os("AIRK_BUNDLED_MODEL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace.join("target/local-vector-model"));
    let mut encoder = verified_files(
        profile["assets"].as_array().unwrap(),
        "name",
        &[
            "model.fp16.safetensors",
            "config.json",
            "tokenizer.json",
            "LICENSE",
        ],
        &cache.join(id),
        &model_dir,
    );
    encoder.push(format!("(\"model.json\", include_bytes!({manifest:?}))"));
    let gte = json(&workspace.join("scripts/workbench-scoring/gte-catalog.json"));
    assert_eq!(gte["schema"], "airk.workbench.gte-catalog/2");
    let scorer = verified_files(
        gte["files"].as_array().unwrap(),
        "path",
        &[
            "model.fp16.safetensors",
            "config.json",
            "tokenizer.json",
            "LICENSE-Apache-2.0.txt",
            "NOTICE.md",
        ],
        &cache.join("gte-reranker-modernbert-base"),
        &out.join("gte"),
    );
    let generated = format!(
        "pub type EmbeddedProfileFiles = &'static [(&'static str, &'static [u8])];\n\
         pub static PROFILES: &[(&str, EmbeddedProfileFiles)] = &[({id:?}, &[{}])];\n\
         static GTE: EmbeddedProfileFiles = &[{}];\n",
        encoder.join(",\n"),
        scorer.join(",\n"),
    );
    fs::write(out.join("bundled_model.rs"), generated).unwrap();
}
