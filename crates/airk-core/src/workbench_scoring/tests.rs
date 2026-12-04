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
        "workbench-qwen3-reranker-0.6b-cuda-w8-fp16-x86_64-pc-windows-msvc-v1"
    );
    assert_eq!(linux.runtime.backend, Backend::Cuda);
    assert_eq!(
        web.profile_id,
        "workbench-qwen3-reranker-0.6b-webgpu-w4-fp16-x86_64-pc-windows-msvc-d3d12-fixture-v1"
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
fn scoring_manifest_requires_the_exact_build_fingerprint_and_known_files() -> Result<()> {
    let catalog = Catalog {
        schema: CATALOG_SCHEMA.into(),
        release_tag: "v1.9.0".into(),
        target: Target::WindowsX64,
        profiles: vec![profile(Target::WindowsX64, Vendor::Nvidia)],
        unverified_radeon: true,
        unverified_shared_memory: true,
    };
    let bytes = serde_json::to_vec(&catalog)?;
    let manifest = FilePin {
        bytes: bytes.len() as u64,
        sha256: raw_digest(&bytes),
    };
    let pinned = Catalog::decode_pinned(&bytes, &manifest)?;
    let model = pinned.profiles[0].asset("model.onnx")?;
    assert_eq!(model.asset.bytes, 1);
    assert_eq!(model.asset.sha256, Sha256Digest::from_bytes([1; 32]));
    assert!(pinned.profiles[0].asset("extra.onnx").is_err());

    let mut wrong_length = manifest.clone();
    wrong_length.bytes += 1;
    assert!(Catalog::decode_pinned(&bytes, &wrong_length).is_err());
    let mut wrong_hash = manifest;
    wrong_hash.sha256 = Sha256Digest::from_bytes([2; 32]);
    assert!(Catalog::decode_pinned(&bytes, &wrong_hash).is_err());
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
        unverified_shared_memory: true,
    };
    let bytes = serde_json::to_vec(&catalog)?;
    let mut conflicting_radeon = catalog.clone();
    conflicting_radeon.profiles = vec![profile(target, Vendor::Radeon)];
    Catalog::decode(&serde_json::to_vec(&conflicting_radeon)?)?;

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
                    memory_class: profile.fit.memory_class(),
                    disposition: Disposition::Qualified,
                    measured_comparison: if profile.runtime.backend == Backend::Cuda {
                        None
                    } else {
                        Some(measured_comparison(catalog.profiles[0].digest()?))
                    },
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
    let mut bad = proof.clone();
    bad.rows[0].memory_class = MemoryClass::Shared;
    refusal(Some(&bad), "memory class");
    let mut bad = proof.clone();
    bad.rows[1].measured_comparison.as_mut().unwrap().references[0].ndcg_at_8_delta_ppm = -20_000;
    refusal(Some(&bad), "disposition");
    bad.rows[1].disposition = Disposition::QualifiedWithNotedGap;
    validate_qualification(&bytes, &expected, Some(&bad))?;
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

fn measured_comparison(cuda: Sha256Digest) -> MeasuredComparison {
    let evidence = FilePin {
        bytes: 12,
        sha256: pin(8),
    };
    let compare = |reference| Comparison {
        reference_sha256: reference,
        case_results: evidence.clone(),
        ndcg_at_8_delta_ppm: 0,
        first_useful_rank_delta_milli: 0,
        top_8_agreement_ppm: 999_000,
        screen_context_agreement_ppm: 999_000,
        critical_passages_lost_delta: 0,
    };
    MeasuredComparison {
        policy: ComparisonPolicy {
            frozen_definition: evidence.clone(),
            max_ndcg_loss_ppm: 10_000,
            max_first_useful_rank_increase_milli: 1000,
            min_top_8_agreement_ppm: 900_000,
            min_screen_context_agreement_ppm: 900_000,
            max_additional_critical_passages_lost: 0,
        },
        references: [compare(cuda), compare(pin(9))],
    }
}

#[test]
fn windows_shared_memory_routes_to_webgpu_and_preserves_system_headroom() -> Result<()> {
    let target = Target::WindowsX64;
    let mut shared = profile(target, Vendor::Nvidia);
    assert_eq!(shared.fit.backend(target), Backend::Cuda);
    shared.fit.unified = true;
    assert_eq!(shared.fit.backend(target), Backend::D3d12);
    shared.runtime.backend = Backend::D3d12;
    shared.profile_id = Profile::id(target, Backend::D3d12, &shared.fit.class);
    shared.limits.min_free_device_bytes = 0;
    shared.limits.max_peak_device_bytes = 0;
    shared.limits.min_free_host_bytes = 6 << 30;
    shared.limits.max_peak_host_bytes = 4 << 30;
    let gib = 1 << 30;
    let fit = |available, budget| {
        shared
            .limits
            .memory_fit(MemoryClass::Shared, 0, available, budget)
    };
    assert_eq!(fit(8 * gib, Some(6 * gib)), Ok(()));
    assert_eq!(
        fit(8 * gib, Some(6 * gib - 1)),
        Err(MemoryFitRefusal::InsufficientSharedMemory),
    );
    assert_eq!(
        fit(6 * gib - 1, Some(8 * gib)),
        Err(MemoryFitRefusal::InsufficientSharedMemory),
    );
    assert_eq!(
        fit(8 * gib, None),
        Err(MemoryFitRefusal::SharedBudgetUnavailable)
    );

    let mut catalog = Catalog {
        schema: CATALOG_SCHEMA.into(),
        release_tag: "v1.9.0".into(),
        target,
        profiles: vec![shared],
        unverified_radeon: true,
        unverified_shared_memory: true,
    };
    assert!(Catalog::decode(&serde_json::to_vec(&catalog)?).is_ok());
    catalog.unverified_shared_memory = false;
    assert!(Catalog::decode(&serde_json::to_vec(&catalog)?).is_ok());
    Ok(())
}

#[test]
fn cpu_scoring_has_an_independent_host_only_budget() -> Result<()> {
    let target = Target::WindowsX64;
    let mut cpu = profile(target, Vendor::Other);
    cpu.fit = AdapterFit::cpu();
    cpu.runtime.backend = Backend::Cpu;
    cpu.profile_id =
        "workbench-qwen3-reranker-0.6b-cpu-w4-fp32-x86_64-pc-windows-msvc-cpu-x86-64-v1".into();
    cpu.limits.min_free_device_bytes = 0;
    cpu.limits.max_peak_device_bytes = 0;
    cpu.limits.min_free_host_bytes = 4 << 30;
    cpu.limits.max_peak_host_bytes = 2 << 30;
    cpu.validate()?;
    assert_eq!(cpu.fit.memory_class(), MemoryClass::Host);
    assert_eq!(
        cpu.limits.memory_fit(MemoryClass::Host, 0, 4 << 30, None),
        Ok(())
    );
    assert_eq!(
        cpu.limits
            .memory_fit(MemoryClass::Host, u64::MAX, (4 << 30) - 1, None),
        Err(MemoryFitRefusal::InsufficientHostMemory)
    );
    Ok(())
}

#[test]
fn pinned_a6000_d3d12_comparison_row_keeps_cuda_selection() -> Result<()> {
    let target = Target::WindowsX64;
    let mut row = profile(target, Vendor::Intel);
    row.fit.vendor = Vendor::Nvidia;
    row.fit.class = "rtx-a6000-d3d12".into();
    row.profile_id = "workbench-qwen3-reranker-0.6b-webgpu-w4-fp16-x86_64-pc-windows-msvc-d3d12-rtx-a6000-d3d12-v1".into();
    row.validate()?;
    assert_eq!(row.fit.backend(target), Backend::Cuda);
    row.fit.class = "unreviewed".into();
    row.profile_id = Profile::id(target, Backend::D3d12, "unreviewed");
    assert!(row.validate().is_err());
    Ok(())
}
