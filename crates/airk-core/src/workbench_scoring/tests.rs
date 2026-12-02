// SPDX-License-Identifier: Apache-2.0

use super::*;

fn pin(value: u8) -> Sha256Digest {
    Sha256Digest::from_bytes([value; 32])
}

fn profile(target: Target, vendor: Vendor) -> Profile {
    let provider = backend(target, vendor);
    let source: Vec<_> = SOURCE_FILES
        .iter()
        .map(|(name, bytes, expected)| NamedPin {
            name: (*name).into(),
            pin: FilePin {
                bytes: *bytes,
                sha256: expected
                    .map(|sha| sha.parse().expect("fixture publisher pin"))
                    .unwrap_or_else(|| pin(2)),
            },
        })
        .collect();
    let tokenizer = source
        .iter()
        .find(|source| source.name == "tokenizer.json")
        .expect("fixture tokenizer")
        .pin
        .sha256;
    let files = [
        ("compiler.json", AssetRole::Compiler),
        ("license.txt", AssetRole::Notice),
        ("model.onnx", AssetRole::Model),
        ("tokenizer.json", AssetRole::Tokenizer),
        ("weights.bin", AssetRole::ExternalWeights),
    ];
    let doc = NamedPin {
        name: "pin.json".into(),
        pin: FilePin {
            bytes: 50,
            sha256: pin(2),
        },
    };
    Profile {
        profile_id: Profile::id(target, provider, "fixture"),
        publisher: PUBLISHER.into(),
        source_revision: SOURCE_REVISION.into(),
        source,
        exporter_sha256: pin(1),
        tokenizer_sha256: tokenizer,
        compiler_sha256: pin(1),
        target,
        fit: AdapterFit {
            class: "fixture".into(),
            vendor,
            device_id: "fixture-device".into(),
            driver: "fixture-driver".into(),
            unified: false,
        },
        runtime: Runtime {
            backend: provider,
            runtime_build_sha256: pin(2),
            provider_build_sha256: pin(3),
            abi_sha256: pin(4),
        },
        task: TASK.into(),
        readout: READOUT.into(),
        policy_sha256: pin(5),
        limits: Limits {
            max_candidates: 8,
            max_pair_tokens: 1024,
            max_total_tokens: 8192,
            warm_ms: 2000,
            cold_ms: 10_000,
            min_free_device_bytes: 16 << 30,
            min_free_host_bytes: 8 << 30,
            max_peak_device_bytes: 12 << 30,
            max_peak_host_bytes: 6 << 30,
            peak_disk_bytes: 32 << 30,
        },
        assets: files
            .into_iter()
            .map(|(name, role)| {
                let (bytes, sha256) = if role == AssetRole::Tokenizer {
                    (11_422_654, tokenizer)
                } else {
                    (1, pin(1))
                };
                ScoringAsset {
                    asset: Asset {
                        name: name.into(),
                        role,
                        bytes,
                        sha256,
                    },
                    parts: vec![AssetPart {
                        url: format!(
                            "https://github.com/iokaio/airk/releases/download/v1.9.0/{name}"
                        ),
                        backup_urls: vec![],
                        bytes,
                        sha256,
                    }],
                }
            })
            .collect(),
        notices: vec![doc],
    }
}

#[test]
fn target_profile_names_and_routes_are_distinct() -> Result<()> {
    let win = profile(Target::WindowsX64, Vendor::Nvidia);
    let linux = profile(Target::LinuxX64, Vendor::Nvidia);
    let web = profile(Target::WindowsX64, Vendor::Intel);
    assert_eq!(
        win.profile_id,
        "workbench-qwen3-reranker-4b-cuda-w8-fp16-x86_64-pc-windows-msvc-v1"
    );
    assert_eq!(linux.runtime.backend, Backend::Cuda);
    assert_eq!(
        web.profile_id,
        "workbench-qwen3-reranker-4b-webgpu-w4-fp16-x86_64-pc-windows-msvc-d3d12-fixture-v1"
    );
    assert_ne!(win.digest()?, linux.digest()?);
    assert_ne!(win.digest()?, web.digest()?);
    assert_eq!(backend(Target::LinuxX64, Vendor::Radeon), Backend::Vulkan);
    assert_eq!(backend(Target::MacArm64, Vendor::Apple), Backend::Metal);
    let mut crossed = web;
    crossed.fit.vendor = Vendor::Nvidia;
    assert!(crossed.digest().is_err());
    Ok(())
}

#[test]
fn qualification_refuses_mismatched_and_edited_rosters() -> Result<()> {
    let target = Target::WindowsX64;
    let catalog = Catalog {
        schema: CATALOG_SCHEMA.into(),
        release_tag: "v1.9.0".into(),
        target,
        profiles: vec![
            profile(target, Vendor::Nvidia),
            profile(target, Vendor::Intel),
        ],
        unverified_radeon: true,
    };
    let bytes = serde_json::to_vec(&catalog)?;
    let mut conflicting_radeon = catalog.clone();
    conflicting_radeon.profiles = vec![profile(target, Vendor::Radeon)];
    let error = Catalog::decode(&serde_json::to_vec(&conflicting_radeon)?).unwrap_err();
    assert!(error.to_string().contains("unverified Radeon"));
    let expected = PackageBinding {
        release_tag: "v1.9.0".into(),
        source_commit: "a".repeat(40),
        source_tree: "b".repeat(40),
        run_id: 6,
        run_attempt: 1,
        target,
        service: FilePin {
            bytes: 11,
            sha256: pin(5),
        },
        client: FilePin {
            bytes: 12,
            sha256: pin(6),
        },
        build_sha256: pin(7),
        catalog_sha256: raw_digest(&bytes),
    };
    let proof = Qualification {
        schema: QUALIFICATION_SCHEMA.into(),
        binding: expected.clone(),
        rows: catalog
            .profiles
            .iter()
            .map(|profile| {
                Ok(QualificationRow {
                    profile_id: profile.profile_id.clone(),
                    profile_sha256: profile.digest()?,
                    target,
                    backend: profile.runtime.backend,
                    evidence: vec![NamedPin {
                        name: "reviewed.json".into(),
                        pin: FilePin {
                            bytes: 12,
                            sha256: pin(8),
                        },
                    }],
                })
            })
            .collect::<Result<_>>()?,
    };
    validate_qualification(&bytes, &expected, Some(&proof))?;
    let refusal = |changed: Option<&Qualification>, marker: &str| {
        let error = validate_qualification(&bytes, &expected, changed).unwrap_err();
        assert!(error.to_string().contains(marker), "{error}");
    };
    refusal(None, "missing scoring qualification");
    let mut bad = proof.clone();
    bad.rows.pop();
    refusal(Some(&bad), "missing scoring qualification row");
    let mut bad = proof.clone();
    bad.rows[1].profile_id = "extra".into();
    refusal(Some(&bad), "extra");
    let mut bad = proof.clone();
    bad.rows[1] = bad.rows[0].clone();
    refusal(Some(&bad), "duplicate");
    let mut bad = proof.clone();
    bad.rows[1].target = Target::LinuxX64;
    refusal(Some(&bad), "cross-target");
    let mut bad = proof.clone();
    bad.rows[1].backend = Backend::Cuda;
    refusal(Some(&bad), "cross-provider");
    let mut bad = proof.clone();
    bad.binding.service.sha256 = pin(9);
    refusal(Some(&bad), "stale");
    let mut bad = proof.clone();
    bad.binding.release_tag = "v1.8.0".into();
    refusal(Some(&bad), "stale");
    let mut edited = serde_json::to_value(&proof)?;
    edited["count"] = 2.into();
    assert!(Qualification::decode(&serde_json::to_vec(&edited)?).is_err());
    let legacy = serde_json::json!({"schema":"airk.arbiter.publication/1","profiles":[],"count":1});
    assert!(Qualification::decode(&serde_json::to_vec(&legacy)?).is_err());
    Ok(())
}

#[test]
fn scoring_settings_default_off_and_global_reset_is_owner_sensitive() {
    use crate::agent_assist::settings::{AssistSettings, SettingsApply};
    let settings = AssistSettings::default();
    for key in [SEARCH_KEY, CONTEXT_KEY] {
        assert_eq!(settings.get(key), Some(serde_json::Value::Bool(false)));
    }
    let request = |value: serde_json::Value| {
        serde_json::from_value::<SettingsApply>(value).expect("fixture settings request")
    };
    assert!(
        request(serde_json::json!({"expected_revision":"absent","restore_all":true}))
            .changes_workbench_scoring()
    );
    assert!(request(serde_json::json!({"expected_revision":"absent","changes":[{"key":CONTEXT_KEY,"value":true}]})).changes_workbench_scoring());
    assert!(!request(serde_json::json!({"expected_revision":"absent","changes":[{"key":"trace.level","value":"off"}]})).changes_workbench_scoring());
}
