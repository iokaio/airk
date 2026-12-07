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

/// The fixture-start wait for the scorer has nothing to wait for when no
/// model is staged, or when the service was built without local inference
/// and so never loads the staged one. Neither case may contact a service or
/// spend the wait's deadline; the control directory here has no service.
#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn scorer_wait_returns_at_once_when_no_warm_up_can_run() -> anyhow::Result<()> {
    use airk_core::workbench_scoring::GTE_INSTALL_DIR;
    use std::time::Duration;

    let owner = tempfile::tempdir()?;
    let control = owner.path().join("no-service");
    let bare = owner.path().join("bare");
    std::fs::create_dir_all(bare.join("program"))?;
    let staged = owner.path().join("staged");
    std::fs::create_dir_all(staged.join("program").join(GTE_INSTALL_DIR))?;
    let settle = |root: std::path::PathBuf, bound: Duration| {
        let control = control.clone();
        common::block_on(async move {
            Ok(
                tokio::time::timeout(bound, common::i4_fixture::scorer_settled(&control, &root))
                    .await,
            )
        })
    };
    let prompt = Duration::from_secs(5);
    assert!(matches!(settle(bare, prompt)?, Ok(Ok(()))));
    if cfg!(feature = "local-inference") {
        // With inference compiled the staged model is awaited, so the wait
        // is still polling the absent service when this short bound ends.
        let outcome = settle(staged, Duration::from_millis(300))?;
        assert!(outcome.is_err(), "{outcome:?}");
    } else {
        let outcome = settle(staged, prompt)?;
        assert!(matches!(outcome, Ok(Ok(()))), "{outcome:?}");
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

#[cfg(all(
    debug_assertions,
    feature = "test-i4-fixture",
    feature = "gte-model-tests"
))]
#[test]
fn isolated_i4_scores_screen_context_from_the_built_in_cpu_model() -> anyhow::Result<()> {
    scoring_through_private_installation()
}

/// Decision 86 through a real private service: eight long candidates are
/// scored on shortened passages in rank order, and a request that reaches the
/// time limit returns its scored prefix instead of a timeout.
///
/// `AIRK_TEST_SCORING_CORPUS` may name a source folder; its first eight
/// text files of 4 KiB or more then supply the passages, read-only.
#[cfg(all(
    debug_assertions,
    feature = "test-i4-fixture",
    feature = "gte-model-tests"
))]
#[test]
fn isolated_i4_scores_long_passages_and_keeps_the_prefix_at_the_time_limit() -> anyhow::Result<()> {
    use airk_core::{
        identity::Incarnation,
        service::{ControlMethod, ControlResponse},
        workbench_scoring::{ContextCandidate, ContextScoring, Request},
    };
    use anyhow::{Context, ensure};
    use std::{
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };

    fn text_files(root: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
        let mut entries: Vec<_> = std::fs::read_dir(root)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let (path, kind) = (entry.path(), entry.file_type()?);
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if kind.is_dir() && !name.starts_with('.') && name != "target" && name != "node_modules"
            {
                text_files(&path, found)?;
            } else if kind.is_file()
                && entry.metadata()?.len() >= 4096
                && matches!(
                    path.extension().and_then(|value| value.to_str()),
                    Some("rs" | "md" | "py" | "ts" | "cs" | "toml")
                )
            {
                found.push(path);
            }
            if found.len() >= 8 {
                break;
            }
        }
        Ok(())
    }

    let passages: Vec<(String, String)> = match std::env::var_os("AIRK_TEST_SCORING_CORPUS") {
        Some(root) => {
            let mut files = Vec::new();
            text_files(Path::new(&root), &mut files)?;
            ensure!(files.len() == 8, "the corpus needs eight text files");
            files
                .into_iter()
                .map(|path| {
                    // A Screen context item is bounded evidence, not a whole
                    // file: keep the first 8,000 bytes.
                    let mut text = String::from_utf8_lossy(&std::fs::read(&path)?).into_owned();
                    let mut end = text.len().min(8000);
                    while !text.is_char_boundary(end) {
                        end -= 1;
                    }
                    text.truncate(end);
                    Ok((path.display().to_string(), text))
                })
                .collect::<anyhow::Result<_>>()?
        }
        None => (0..8)
            .map(|index| {
                let line = format!(
                    "Section {index} explains how the service schedules indexing work and reports each finished job to its owner.\n"
                );
                (format!("synthetic-{index}"), line.repeat(60))
            })
            .collect(),
    };
    for (name, text) in &passages {
        ensure!(text.len() >= 4000, "{name} is too short to need shortening");
    }

    let parent = std::env::temp_dir().canonicalize()?;
    let fixture = common::i4_fixture::I4Fixture::prepare(&parent, &std::env::current_exe()?)?;
    if std::env::var_os("AIRK_TEST_I4_GTE_PAYLOAD").is_none_or(|value| value.is_empty()) {
        let cache = std::env::var_os("AIRK_TEST_GTE_PAYLOAD")
            .context("set AIRK_TEST_GTE_PAYLOAD to the verified model directory")?;
        fixture.stage_gte_model(Path::new(&cache))?;
    }
    let service = fixture.start()?;
    let outcome = (|| {
        // Wait for the startup warm-up, so the request below is a warm one.
        let ready = Instant::now() + Duration::from_secs(15);
        loop {
            let status = service.request(ControlMethod::WorkbenchScoring {
                request: Request::Status,
            })?;
            if matches!(&status, ControlResponse::WorkbenchScoring { scoring }
                if scoring.active_route.is_some())
            {
                break;
            }
            ensure!(Instant::now() < ready, "the scorer did not warm up");
            std::thread::yield_now();
        }
        let ids: Vec<_> = (0..8)
            .map(|index| Incarnation::from_bytes([0x90 + index; 16]))
            .collect();
        let mut reports = Vec::new();
        for query in [
            "How does the service schedule indexing work?",
            "Where are finished jobs reported?",
        ] {
            let started = Instant::now();
            let response = service.request(ControlMethod::WorkbenchScoring {
                request: Request::ScoreScreenContext {
                    query: query.into(),
                    ordinary_count: 8,
                    candidates: ids
                        .iter()
                        .zip(&passages)
                        .map(|(item_id, (_, text))| ContextCandidate {
                            item_id: *item_id,
                            text: text.clone(),
                        })
                        .collect(),
                },
            })?;
            let elapsed = started.elapsed();
            let ControlResponse::WorkbenchContextScoring {
                scoring:
                    ContextScoring::Scored {
                        ranked_item_ids,
                        ordinary_count,
                        eligible_count,
                        truncated,
                        scored_query_tokens,
                        ..
                    },
            } = response
            else {
                anyhow::bail!(
                    "the long request was not scored: {}",
                    serde_json::to_string(&response)?
                );
            };
            // Independent expectations. Eight candidates were offered; the
            // scored ones are the leading ones, each once.
            assert_eq!((ordinary_count, eligible_count), (8, 8));
            assert!((1..=8).contains(&ranked_item_ids.len()));
            let mut scored = ranked_item_ids.clone();
            scored.sort();
            assert_eq!(scored, ids[..ranked_item_ids.len()]);
            // Every passage is far over the model input, so every scored
            // item says it was shortened, to at most 512 - 3 - 1 tokens.
            assert_eq!(truncated.len(), ranked_item_ids.len());
            for row in &truncated {
                assert!(ranked_item_ids.contains(&row.item_id));
                assert!((253..=508).contains(&row.scored_passage_tokens));
            }
            assert_eq!(scored_query_tokens, None);
            // The warm limit is 2 s; the reply follows it within the 250 ms
            // handback and the local round trip.
            assert!(elapsed < Duration::from_secs(4), "{elapsed:?}");
            reports.push(serde_json::json!({
                "query": query,
                "elapsed_ms": elapsed.as_secs_f64() * 1000.0,
                "eligible": eligible_count,
                "scored": ranked_item_ids.len(),
                "scored_passage_tokens": truncated
                    .iter()
                    .map(|row| row.scored_passage_tokens)
                    .collect::<Vec<_>>(),
            }));
        }
        Ok(reports)
    })();
    service.shutdown()?;
    let reports = outcome?;
    eprintln!(
        "gte long-passage run: {}",
        serde_json::json!({
            "passages": passages.iter().map(|(name, text)| serde_json::json!({"name": name, "bytes": text.len()})).collect::<Vec<_>>(),
            "requests": reports,
        })
    );
    Ok(())
}

#[cfg(all(
    debug_assertions,
    feature = "test-i4-fixture",
    feature = "gte-model-tests"
))]
fn scoring_through_private_installation() -> anyhow::Result<()> {
    use airk_core::{
        identity::Incarnation,
        service::{ControlMethod, ControlResponse},
        workbench_scoring::{
            Availability, Backend, ContextCandidate, ContextScoring, Request, Verification,
        },
    };
    use anyhow::{Context, ensure};
    use std::{
        path::Path,
        time::{Duration, Instant},
    };

    let parent = std::env::temp_dir().canonicalize()?;
    let fixture = common::i4_fixture::I4Fixture::prepare(&parent, &std::env::current_exe()?)?;
    if std::env::var_os("AIRK_TEST_I4_GTE_PAYLOAD").is_none_or(|value| value.is_empty()) {
        let cache = std::env::var_os("AIRK_TEST_GTE_PAYLOAD")
            .context("set AIRK_TEST_GTE_PAYLOAD to the verified model directory")?;
        fixture.stage_gte_model(Path::new(&cache))?;
    }
    let owned = fixture.root.parent().unwrap().to_path_buf();
    assert_eq!(
        fixture.airk,
        fixture.root.join("program/runtime/airksvc.exe")
    );
    assert_eq!(
        fixture.airkctl,
        fixture.root.join("program/runtime/airk.exe")
    );
    let service = fixture.start()?;
    // The worker publishes this observation once the startup attempt settles.
    let startup = (|| {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let status = service.request(ControlMethod::WorkbenchScoring {
                request: Request::Status,
            })?;
            if matches!(&status, ControlResponse::WorkbenchScoring { scoring }
                if scoring.active_route.is_some())
            {
                return Ok::<_, anyhow::Error>(status);
            }
            ensure!(
                Instant::now() < deadline,
                "startup scorer did not select a route: {}",
                serde_json::to_string(&status)?
            );
            std::thread::yield_now();
        }
    })();
    let ids = [
        Incarnation::from_bytes([81; 16]),
        Incarnation::from_bytes([82; 16]),
    ];
    let result = service.request(ControlMethod::WorkbenchScoring {
        request: Request::ScoreScreenContext {
            query: "Which document describes pairwise ranking?".into(),
            ordinary_count: 2,
            candidates: ids
                .into_iter()
                .zip([
                    "The cross-encoder ranks passages against a query.",
                    "The depot stores fleet inspection receipts.",
                ])
                .map(|(item_id, text)| ContextCandidate {
                    item_id,
                    text: text.into(),
                })
                .collect(),
        },
    });
    let status = service.request(ControlMethod::WorkbenchScoring {
        request: Request::Status,
    });
    service.shutdown()?;
    assert!(!owned.try_exists()?);
    startup?;

    let ControlResponse::WorkbenchContextScoring {
        scoring:
            ContextScoring::Scored {
                ranked_item_ids,
                ordinary_count,
                ..
            },
    } = result?
    else {
        anyhow::bail!("fixture did not score its screen context");
    };
    assert_eq!(ordinary_count, 2);
    assert_eq!(ranked_item_ids, ids);
    let ControlResponse::WorkbenchScoring { scoring } = status? else {
        anyhow::bail!("fixture did not return the owner scoring status");
    };
    assert!(scoring.search_enabled && scoring.screen_context_enabled && scoring.ordinary_retrieval);
    assert_eq!(scoring.verification, Verification::Verified);
    let route = scoring
        .active_route
        .context("fixture did not select a scorer route")?;
    assert_eq!(route.backend, Backend::Cpu);
    assert_eq!(route.availability, Availability::Verified);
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
