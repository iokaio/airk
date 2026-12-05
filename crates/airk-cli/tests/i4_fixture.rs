// SPDX-License-Identifier: Apache-2.0
//! Exercise the Windows I4 fixture through the actual foreground role and control pipe.
#![cfg(windows)]

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
mod common;

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn lifecycle_children_refuse_without_the_private_runtime_root() -> anyhow::Result<()> {
    use airk_process::user_folders::RUNTIME_FIXTURE_ROOT_ENV;
    use std::{process::Command, process::Stdio};

    let owner = tempfile::tempdir()?;
    let control = common::runtime_control(owner.path(), "lifecycle")?;
    for (role, flag, value) in [
        (
            "service-detached",
            "--start-request",
            "01010101010101010101010101010101",
        ),
        ("record-error", "--operation", "service_setup"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_airksvc"))
            .env_remove(RUNTIME_FIXTURE_ROOT_ENV)
            .args(["__airk_role", role, "--runtime-dir"])
            .arg(&control)
            .args([flag, value])
            .stdin(Stdio::null())
            .output()?;
        assert!(!output.status.success(), "{role} accepted an unbound child");
        let stderr = String::from_utf8(output.stderr)?;
        assert!(
            stderr.contains("role_admission_refused: private runtime fixture root is required"),
            "{role}: {stderr}"
        );
        assert!(std::fs::read_dir(&control)?.next().is_none());
    }
    Ok(())
}

// This test intentionally downloads one catalog profile twice through real
// publisher origins. Run only in an admitted disposable Windows I4 fixture.
#[cfg(all(
    debug_assertions,
    feature = "test-i4-fixture",
    feature = "workbench-scoring-windows"
))]
#[test]
#[ignore = "requires the published catalog and budget for two real downloads"]
fn first_install_scoring_downloads_only_after_owner_opt_in_with_verified_fallback()
-> anyhow::Result<()> {
    use airk_core::{
        agent_assist::settings::{SettingChange, SettingsApply},
        service::{ControlMethod, ControlResponse},
        workbench_scoring::{
            AcquisitionPhase, AcquisitionSource, Availability, Catalog, Request, SEARCH_KEY,
            ScoringUse, Status,
        },
    };
    use anyhow::{Context, ensure};
    use std::{
        fs,
        path::Path,
        time::{Duration, Instant},
    };

    let catalog_path = std::env::var_os("AIRK_SCORING_CATALOG_FILE")
        .context("published catalog input required")?;
    let catalog = Catalog::decode(&fs::read(catalog_path)?)?;
    let parent = std::env::temp_dir().canonicalize()?;
    let paired = std::env::current_exe()?;
    for (block_primary, source) in [
        (false, AcquisitionSource::HuggingFace),
        (true, AcquisitionSource::GithubRelease),
    ] {
        let fixture = common::i4_fixture::I4Fixture::prepare(&parent, &paired)?;
        let owned = fixture.root.parent().unwrap().to_path_buf();
        let attempt_file = fixture.root.join("tmp/scoring-model-attempts.txt");
        if block_primary {
            fs::write(fixture.root.join("tmp/block-scoring-primary"), b"")?;
        }
        let service = fixture.start()?;
        let end_to_end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || -> anyhow::Result<()> {
                let request = |request| -> anyhow::Result<Status> {
                    match service.request(ControlMethod::WorkbenchScoring { request })? {
                        ControlResponse::WorkbenchScoring { scoring } => Ok(scoring),
                        ControlResponse::Failure { code } => {
                            anyhow::bail!("scoring control refused: {code}")
                        }
                        _ => anyhow::bail!("unexpected scoring control reply"),
                    }
                };
                let fresh = request(Request::Status)?;
                let digest = fresh.offer.context("published model offer missing")?;
                let profile = catalog
                    .profiles
                    .iter()
                    .find(|p| p.digest().ok() == Some(digest))
                    .context("offer is not in the published catalog")?;
                let download = fresh
                    .download
                    .as_ref()
                    .context("model confirmation metadata missing")?;
                let expected_bytes = profile
                    .assets
                    .iter()
                    .map(|row| row.asset.bytes)
                    .sum::<u64>();
                let expected_parts = profile
                    .assets
                    .iter()
                    .map(|row| row.parts.len())
                    .sum::<usize>();
                assert_eq!(download.profile_id, profile.profile_id);
                assert_eq!(download.bytes, expected_bytes);
                assert!(!fresh.search_enabled && !fresh.screen_context_enabled);
                assert_eq!(fresh.acquisition.unwrap().phase, AcquisitionPhase::Absent);
                assert!(
                    fresh
                        .routes
                        .iter()
                        .all(|route| route.availability != Availability::Verified)
                );
                assert!(
                    !attempt_file.try_exists()?,
                    "fresh install made a model request"
                );
                assert!(
                    !service
                        .installation()
                        .control
                        .join("workbench-scoring-v1")
                        .try_exists()?
                );
                let unconfirmed = service.request(ControlMethod::WorkbenchScoring {
                    request: Request::Provision {
                        expected_revision: fresh.configuration_revision.clone(),
                        profile_sha256: digest,
                    },
                })?;
                assert!(matches!(unconfirmed, ControlResponse::Failure { code }
                    if code == "scoring_download_confirmation_required"));
                assert_eq!(request(Request::Status)?, fresh);
                assert!(
                    !attempt_file.try_exists()?,
                    "unconfirmed provision made a model request"
                );
                let started = Instant::now();
                let opt_in = request(Request::Enable {
                    expected_revision: fresh.configuration_revision,
                    profile_sha256: digest,
                    purpose: ScoringUse::Search,
                })?;
                assert!(opt_in.search_enabled && !opt_in.screen_context_enabled);
                let deadline = Instant::now() + Duration::from_secs(900);
                loop {
                    let status = request(Request::Status)?;
                    let observed = status.acquisition.context("missing acquisition state")?;
                    if observed.phase == AcquisitionPhase::Ready {
                        assert_eq!(observed.source, Some(source));
                        assert!(
                            status
                                .routes
                                .iter()
                                .any(|route| route.backend == profile.runtime.backend
                                    && route.vendor == profile.fit.vendor
                                    && route.availability == Availability::Verified)
                        );
                        break;
                    }
                    ensure!(
                        observed.phase != AcquisitionPhase::Failed,
                        "acquisition failed: {source:?} {observed:?}"
                    );
                    ensure!(
                        Instant::now() < deadline,
                        "acquisition exceeded fixture deadline"
                    );
                    // Control remains the readiness authority. The interval only paces polling.
                    std::thread::park_timeout(Duration::from_millis(500));
                }
                let attempts = fs::read_to_string(&attempt_file)?;
                let ordinals: Vec<_> = attempts.lines().collect();
                if block_primary {
                    assert_eq!(ordinals, ["0", "1"].repeat(expected_parts));
                } else {
                    assert_eq!(ordinals, vec!["0"; expected_parts]);
                }
                let cache = service
                    .installation()
                    .control
                    .join("workbench-scoring-v1")
                    .join(digest.to_string());
                for item in &profile.assets {
                    let path = cache.join(Path::new(&item.asset.name));
                    assert_eq!(fs::metadata(&path)?.len(), item.asset.bytes);
                    assert_eq!(
                        airk_cli::runtime_pair::digest_file(&path)?,
                        item.asset.sha256.to_string()
                    );
                }
                let ready = request(Request::Status)?;
                let settings = service.request(ControlMethod::AgentSettingsApplyOwner {
                    request: SettingsApply {
                        expected_revision: ready.configuration_revision.clone(),
                        section: String::new(),
                        changes: vec![SettingChange {
                            key: SEARCH_KEY.into(),
                            value: Some(serde_json::json!(false)),
                        }],
                        restore_all: false,
                        remove_section: false,
                    },
                })?;
                assert!(matches!(settings, ControlResponse::AgentSettings { .. }));
                let disabled = request(Request::Status)?;
                assert!(!disabled.search_enabled && !disabled.screen_context_enabled);
                assert_ne!(
                    disabled.configuration_revision,
                    ready.configuration_revision
                );
                assert_eq!(fs::read_to_string(&attempt_file)?, attempts);
                println!(
                    "verified {source:?} profile {digest}, {expected_bytes} bytes, zero fresh requests, {} origin attempts, elapsed {:?}",
                    ordinals.len(),
                    started.elapsed()
                );
                Ok(())
            },
        ));
        service.shutdown()?;
        assert!(!owned.try_exists()?, "download fixture was not removed");
        match end_to_end {
            Ok(result) => result?,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }
    Ok(())
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn isolated_i4_guard_refuses_native_overlap_redirection_and_fallback() -> anyhow::Result<()> {
    use airk_process::user_folders::{self, KnownFolder};
    use std::{fs, os::windows::process::CommandExt, process::Command};

    let app_data = user_folders::known_folder(KnownFolder::LocalAppData)?;
    for root in [
        app_data.clone(),
        app_data.join("AIRK"),
        app_data.join("AIRK/fixture-overlap-child"),
    ] {
        let error = user_folders::select_i4_fixture_root(&root, |_| -> anyhow::Result<()> {
            panic!("overlap reached fixture validation");
        })
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "I4 fixture overlaps the fixed installation root"
        );
    }

    let owner = tempfile::tempdir()?;
    let root = owner.path().join("private-root");
    fs::create_dir(&root)?;
    let junction = owner.path().join("junction");
    let create = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(&junction)
        .arg(&root)
        .creation_flags(0x0800_0000)
        .output()?;
    assert!(create.status.success(), "{create:?}");
    let error = user_folders::select_i4_fixture_root(&junction, |_| -> anyhow::Result<()> {
        panic!("junction reached fixture validation");
    })
    .unwrap_err();
    assert!(format!("{error:#}").contains("redirected directory refused"));
    fs::remove_dir(&junction)?;
    let traversal = owner.path().join("private-root/../private-root");
    let error = user_folders::select_i4_fixture_root(&traversal, |_| -> anyhow::Result<()> {
        panic!("parent traversal reached fixture validation");
    })
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "parent traversal is not a native location"
    );

    let error = user_folders::select_i4_fixture_root(&root, |_| -> anyhow::Result<()> {
        anyhow::bail!("invalid fixture metadata")
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "invalid fixture metadata");
    assert!(user_folders::i4_fixture_root().is_none());

    user_folders::select_i4_fixture_root(&root, |admitted| {
        assert_eq!(admitted.canonicalize()?, root.canonicalize()?);
        Ok(())
    })?;
    let error = user_folders::known_folder(KnownFolder::LocalAppData).unwrap_err();
    assert_eq!(
        error.to_string(),
        "native LocalAppData discovery refused in an I4 fixture"
    );
    assert!(user_folders::known_folder(KnownFolder::Profile).is_ok());
    assert_eq!(
        user_folders::install_pointer()?,
        user_folders::i4_fixture_root()
            .unwrap()
            .join("install-pointer/current.json")
    );
    let error = user_folders::select_i4_fixture_root(&root, |_| -> anyhow::Result<()> {
        panic!("second selection reached fixture validation");
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "I4 fixture already selected");
    owner.close()?;
    Ok(())
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn isolated_i4_uses_the_private_pointer_for_start_recording_and_inventory() -> anyhow::Result<()> {
    use airk_core::{
        service::{ControlMethod, ControlResponse},
        storage_admin::StorageLocationKind,
    };
    use std::{path::Path, time::Duration};

    let parent = std::env::temp_dir().canonicalize()?;
    // The inert test image supplies a file identity only. This test starts just airk.
    let mut fixture = common::i4_fixture::I4Fixture::prepare(&parent, &std::env::current_exe()?)?;
    let owned = fixture.root.parent().unwrap().to_path_buf();
    assert_escaped_installation_refused(&mut fixture)?;
    std::fs::write(
        fixture.root.join("cache/fixture.bin"),
        b"private cache sample",
    )?;
    let service = fixture.start()?;
    let fixture = service.installation();
    let ControlResponse::StorageInventory { inventory } =
        service.request(ControlMethod::StorageInventory {})?
    else {
        anyhow::bail!("storage did not discover the fixture installation");
    };
    let expected = ["program", "data", "state", "cache", "logs"];
    assert_eq!(inventory.locations.len(), expected.len());
    for (observed, name) in inventory.locations.iter().zip(expected) {
        assert_eq!(Path::new(&observed.path), fixture.root.join(name));
    }
    let ControlResponse::StoragePurgePlan { plan, plan_digest } =
        service.request(ControlMethod::StoragePurgePlan {
            kind: StorageLocationKind::Cache,
        })?
    else {
        anyhow::bail!("purge planning did not discover the fixture cache");
    };
    assert_eq!(Path::new(&plan.path), fixture.root.join("cache"));
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].relative, "fixture.bin");
    assert_eq!(plan.digest()?, plan_digest);
    assert!(fixture.pointer.with_file_name("install.lock").is_file());
    let address =
        airk_ipc::endpoint::endpoint(&fixture.control, airk_ipc::workbench_recording::ROLE)?;
    common::block_on(async {
        tokio::time::timeout(
            Duration::from_secs(5),
            airk_ipc::endpoint::connect(&address),
        )
        .await??;
        Ok(())
    })?;
    let current = fixture.root.join("logs/logs-1.4/current.jsonl");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if current.is_file() && std::fs::metadata(&current)?.len() > 0 {
            break;
        }
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "fixture log was not written"
        );
        std::thread::yield_now();
    }
    assert!(!fixture.control.join("logs-1.4").try_exists()?);
    service.shutdown()?;
    assert!(!owned.try_exists()?);
    Ok(())
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
fn assert_escaped_installation_refused(
    fixture: &mut common::i4_fixture::I4Fixture,
) -> anyhow::Result<()> {
    use airk_core::{
        identity::Sha256Digest,
        install_record::{
            InstallPointer, InstallRecord, MAX_POINTER_BYTES, MAX_RECORD_BYTES, RECORD_FILE,
            Signing, canonical,
        },
    };
    use airk_ipc::{endpoint, private_record::write_private};
    use sha2::{Digest, Sha256};
    use std::fs;

    // Exercise adoption with private stand-ins for another installation's roots.
    let outside = fixture.root.parent().unwrap().join("other-installation");
    endpoint::create_root(&outside)?;
    let outside_state = outside.join("state");
    let outside_logs = outside.join("logs");
    endpoint::create_root(&outside_state)?;
    endpoint::create_root(&outside_logs)?;
    let program = fixture.root.join("program");
    let pointer_folder = fixture.pointer.parent().unwrap();
    let original_pointer = fs::read(&fixture.pointer)?;
    let original_record = fs::read(program.join(RECORD_FILE))?;
    let pointer = InstallPointer::decode(&original_pointer).unwrap();
    let original = InstallRecord::decode(&original_record, &pointer).unwrap();

    let real_control = std::mem::replace(&mut fixture.control, outside_state.clone());
    assert_foreground_refused(fixture, "I4 fixture control is outside the installation")?;
    fixture.control = real_control;

    let mut escaped_state = original.clone();
    escaped_state.locations.state = outside_state.to_str().unwrap().into();
    let mut escaped_logs = original.clone();
    escaped_logs.locations.logs = outside_logs.to_str().unwrap().into();
    let mut escaped_image = original.clone();
    escaped_image.executables.airkctl.path = "other/airk.exe".into();
    let mut wrong_signer = original.clone();
    wrong_signer.signing = Signing::Windows {
        publisher: "another publisher".into(),
        identity_eku: "0.0".into(),
    };
    for (record, expected) in [
        (
            escaped_state,
            "I4 fixture record escapes its disposable layout",
        ),
        (
            escaped_logs,
            "I4 fixture record escapes its disposable layout",
        ),
        (escaped_image, "I4 fixture record: install_file_malformed"),
        (
            wrong_signer,
            "I4 fixture recording refuses images outside the admitted test layout",
        ),
    ] {
        let bytes = canonical(&record);
        let mut updated = pointer.clone();
        updated.record_sha256 = Sha256Digest::from_bytes(Sha256::digest(&bytes).into());
        write_private(&program, RECORD_FILE, &bytes, MAX_RECORD_BYTES, true)?;
        write_private(
            pointer_folder,
            "current.json",
            &canonical(&updated),
            MAX_POINTER_BYTES,
            true,
        )?;
        assert_foreground_refused(fixture, expected)?;
        assert!(fs::read_dir(&outside_state)?.next().is_none());
        assert!(fs::read_dir(&outside_logs)?.next().is_none());
        assert!(fs::read_dir(&fixture.control)?.next().is_none());
        assert!(fs::read_dir(fixture.root.join("logs"))?.next().is_none());
        assert!(
            !fixture
                .pointer
                .with_file_name("install.lock")
                .try_exists()?
        );
    }
    write_private(
        &program,
        RECORD_FILE,
        &original_record,
        MAX_RECORD_BYTES,
        true,
    )?;
    write_private(
        pointer_folder,
        "current.json",
        &original_pointer,
        MAX_POINTER_BYTES,
        true,
    )?;
    Ok(())
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
fn assert_foreground_refused(
    fixture: &common::i4_fixture::I4Fixture,
    expected: &str,
) -> anyhow::Result<()> {
    use std::{
        io::Read,
        time::{Duration, Instant},
    };

    let (job, mut child) = fixture.spawn()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "fixture did not refuse admission: {expected}"
        );
        std::thread::yield_now();
    };
    job.terminate_and_wait(Duration::from_secs(5))?;
    assert!(job.member_pids()?.is_empty());
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .take(4096)
        .read_to_string(&mut stderr)?;
    assert!(
        !status.success() && stderr.contains(expected),
        "{status}: {stderr}"
    );
    Ok(())
}

#[cfg(not(all(debug_assertions, feature = "test-i4-fixture")))]
#[test]
fn normal_airk_rejects_the_fixture_option_before_opening_state() -> anyhow::Result<()> {
    use std::os::windows::process::CommandExt;
    let parent = tempfile::tempdir()?;
    let control = parent.path().join("unopened-control");
    let root = parent.path().join("unopened-i4");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_airksvc"))
        .creation_flags(0x08000000)
        .args(["__airk_role", "service-foreground", "--runtime-dir"])
        .arg(&control)
        .arg("--fixture-i4-root")
        .arg(&root)
        .output()?;
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("role_admission_refused: unexpected role argument"),
        "{output:?}"
    );
    assert!(!control.try_exists()? && !root.try_exists()?);
    Ok(())
}
