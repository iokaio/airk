// SPDX-License-Identifier: Apache-2.0
//! Native policy capture: original publisher bytes under the current provider.
use super::*;
#[test]
fn emitted_model_policy_retains_approved_trained_catalog_and_refusals() -> Result<()> {
    // Retained test identity; the capture carries no platform or task qualification.
    let catalog = inspect_catalog()?.catalog;
    catalog.validate_fp16()?;
    assert_eq!(catalog.default_profile, "minilm-l6-v2-candle-fp16-v1");
    let [profile] = catalog.profiles.as_slice() else {
        anyhow::bail!("expected exactly one shared FP16 profile");
    };
    assert_eq!(profile.id, "minilm-l6-v2-candle-fp16-v1");
    assert_eq!(profile.precision, "float16");
    assert_eq!(profile.runtime, "candle-cpu/0.11.1");
    assert_eq!(
        profile
            .assets
            .iter()
            .map(|asset| (asset.name.as_str(), asset.bytes, asset.sha256.as_str()))
            .collect::<Vec<_>>(),
        [
            (
                "model.fp16.safetensors",
                45_441_912,
                "e0d20df3bf952fe167a1d822e435f1d8d7a63f13e1f8c33cc3881ae1d707dfb0",
            ),
            (
                "tokenizer.json",
                466_247,
                "be50c3628f2bf5bb5e3a7f17b1f74611b2561a3a27eeab05e5aa30f411572037",
            ),
            (
                "config.json",
                612,
                "953f9c0d463486b10a6871cc2fd59f223b2c70184f49815e7efbcab5d8908b41"
            ),
            (
                "LICENSE",
                11_358,
                "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30",
            ),
        ]
    );
    let value = serde_json::to_value(&catalog)?;
    for (pointer, replacement) in [
        (
            "/profiles/0/manifest/model_sha256",
            serde_json::json!("00".repeat(32)),
        ),
        (
            "/profiles/0/manifest/tokenizer_sha256",
            serde_json::json!("01".repeat(32)),
        ),
        ("/profiles/0/id", serde_json::json!("minilm-l6-v2-u8-v2")),
        (
            "/profiles/0/manifest/license_sha256",
            serde_json::json!("02".repeat(32)),
        ),
        ("/profiles/0/precision", serde_json::json!("mixed-u8")),
    ] {
        let mut changed = value.clone();
        *changed
            .pointer_mut(pointer)
            .context("independent policy mutation missing")? = replacement;
        assert!(
            serde_json::from_value::<ModelCatalog>(changed)?
                .validate_fp16()
                .is_err()
        );
    }
    let mut fake_url = value.clone();
    fake_url["profiles"][0]["assets"][0]["url"] = "https://example.invalid/model".into();
    assert!(
        serde_json::from_value::<ModelCatalog>(fake_url)?
            .validate_fp16()
            .is_err()
    );
    approved_manifest(&profile.manifest)?;
    let capture = serde_json::json!({"schema":"airk.minilm.native-policy/3","catalog":catalog,"scope":"candidate build policy; human quality and installed platform qualification are not inferred"});
    let path = std::env::var_os("AIRK_EMIT_MODEL_POLICY")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("airk-minilm-policy-observed.json"));
    std::fs::write(&path, serde_json::to_vec_pretty(&capture)?)?;
    let retained = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/models/model-policy.json");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&retained).unwrap_or_default())
            .ok(),
        Some(capture),
        "native policy capture differs: {}",
        path.display()
    );
    Ok(())
}
