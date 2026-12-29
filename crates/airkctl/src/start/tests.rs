// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::install_record::{OperationKind, setup_recovery::active::ActiveSetup};
use sha2::{Digest, Sha256};

const CASES: &str = include_str!("../../../../fixtures/split/i4/setup_active_2.json");

#[test]
fn successful_start_names_only_missing_folders_that_it_recreated() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let path = |name| root.join(name).to_str().unwrap().to_owned();
    let locations = airk_core::install_record::Locations {
        program: path("program"),
        state: path("state"),
        data: path("data"),
        cache: path("cache"),
        logs: path("logs"),
    };
    let state = Path::new(&locations.state);
    let cache = Path::new(&locations.cache);
    let logs = Path::new(&locations.logs);
    airk_ipc::endpoint::prepare_root(state).unwrap();
    airk_ipc::endpoint::prepare_root(logs).unwrap();
    let before = StartFolders::observe(&locations, state);
    let unrelated = StartFolders::observe(&locations, &root);
    airk_ipc::endpoint::prepare_root(cache).unwrap();

    let mut text = Vec::new();
    unrelated.report(true, &mut text);
    assert!(text.is_empty());
    before.report(true, &mut text);
    assert_eq!(
        String::from_utf8(text).unwrap(),
        format!(
            "AIRK recreated the missing cache folder: {}\n",
            cache.display()
        )
    );
}

/// An unsettled setup beside the install pointer of a private fixture folder.
fn unfinished(folder: &Path, case: &str, kind: OperationKind, requester: &str) -> ActiveSetup {
    let cases: serde_json::Value = serde_json::from_str(CASES).unwrap();
    let text = cases["decode_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == case)
        .unwrap()["text"]
        .as_str()
        .unwrap();
    let mut active: ActiveSetup = serde_json::from_str(text).unwrap();
    active.operation.kind = kind;
    active.operation.requested_by = requester.into();
    let digest = Sha256::digest(canonical(&active.operation));
    active.operation_sha256 = airk_core::identity::Sha256Digest::from_bytes(digest.into());
    let pin = airk_process::directory::OpenedDirectory::open(folder).unwrap();
    let bytes = canonical(&active);
    airk_ipc::private_record::write_private_at(
        &pin,
        "active-setup.json",
        &bytes,
        bytes.len(),
        true,
    )
    .unwrap();
    active
}

#[test]
fn a_start_that_an_unfinished_upgrade_refuses_says_what_to_do() {
    let root = tempfile::tempdir().unwrap();
    #[cfg(windows)]
    let base = root.path().to_owned();
    #[cfg(unix)]
    let base = root.path().canonicalize().unwrap();
    let folder = base.join("install-pointer");
    airk_ipc::endpoint::prepare_root(&folder).unwrap();
    let pointer = folder.join("current.json");
    let ended = "the AIRK service exited (exit code: 1) before it was ready";
    let elsewhere = base.join("another-state");
    let line = |mode, control: &Path| exited("exit code: 1", mode, Some(&pointer), control);

    assert_eq!(line(StartMode::Explicit, &elsewhere).message, ended);

    let active = unfinished(&folder, "prepared", OperationKind::Install, "inno");
    let control = PathBuf::from(&active.operation.locations.state);
    for mode in [StartMode::Explicit, StartMode::Automatic] {
        let refused = line(mode, &control);
        assert_eq!(refused.code, "service_start_failed");
        assert!(refused.message.starts_with(&format!(
            "{ended}. installation_in_progress: setup {} owns placement. An AIRK installation is not finished. If the installer is still running, wait for it to finish. Otherwise run the Windows installer you started with and use the saved AIRK folders.",
            active.operation.operation_id
        )));
        assert!(
            refused
                .message
                .contains(&active.operation.locations.program)
        );
    }
    // Files of two versions are refused before any start.
    assert_eq!(
        with_unfinished_setup("service/airksvc changed content", Some(&pointer), None).unwrap(),
        format!(
            "service/airksvc changed content. {}",
            active.start_refusal().unwrap()
        )
    );
    // Another service, a settled setup and a published candidate are not refused by it.
    assert_eq!(line(StartMode::Explicit, &elsewhere).message, ended);
    for case in ["settled", "pair_published"] {
        unfinished(&folder, case, OperationKind::Install, "inno");
        assert_eq!(line(StartMode::Explicit, &control).message, ended, "{case}");
    }
}

#[test]
fn health_preflight_timeout_and_other_fatal_responses_keep_their_refusals() {
    let timeout = || anyhow::Error::new(airk_ipc::endpoint::FrameReadTimeout);
    let Err(line) = health_reply(Err(timeout()), false) else {
        panic!("a preflight read timeout was accepted");
    };
    assert_eq!(line.code, "service_transport");
    assert!(line.message.contains("native frame read deadline exceeded"));
    assert!(matches!(health_reply(Err(timeout()), true), Ok(None)));
    for (error, code) in [
        (
            anyhow::anyhow!("incompatible native service identity"),
            "service_rebind_required",
        ),
        (anyhow::anyhow!("invalid native JSON"), "service_transport"),
        (
            anyhow::anyhow!("Original native read connect deadline exceeded"),
            "service_transport",
        ),
        (
            anyhow::anyhow!("Original native read write deadline exceeded"),
            "service_transport",
        ),
    ] {
        let Err(line) = health_reply(Err(error), true) else {
            panic!("a fatal transport failure was accepted");
        };
        assert_eq!(line.code, code);
    }
    let refusal = ControlResponse::Failure {
        code: "installation_in_progress".into(),
    };
    let Err(line) = health_reply(Ok(refusal), true) else {
        panic!("a native refusal was accepted");
    };
    assert_eq!(line.code, "installation_in_progress");
}

#[cfg(windows)]
mod readiness {
    use super::*;
    use airk_core::{
        service::{BrokerStatus, PROTOCOL_VERSION, QueryAllowance, ServiceHealth},
        service_logs::LogTelemetry,
    };
    use std::cell::Cell;

    fn ready() -> ControlResponse {
        let instance = Incarnation::from_bytes([1; 16]);
        ControlResponse::Health {
            observation: Box::new(ServiceHealth {
                catalog_clock: None,
                storage_formats: None,
                build: None,
                build_error: None,
                logs: LogTelemetry {
                    available: false,
                    dropped_records: 0,
                    write_failures: 0,
                },
                previous_exit: None,
                version: "test".into(),
                protocol: PROTOCOL_VERSION,
                instance,
                process_id: 1,
                executable_sha256: "0".repeat(64),
                runtime_sha256: None,
                user: "test".into(),
                uptime_ms: 0,
                policy: BrokerStatus {
                    service: instance,
                    accepting: true,
                    projects: 0,
                    draining_projects: 0,
                    pending_connections: 0,
                    allocated: QueryAllowance {
                        concurrent_queries: 0,
                        response_bytes: 0,
                    },
                    active_queries: 0,
                    reserved_response_bytes: 0,
                },
            }),
        }
    }

    #[test]
    fn portable_start_refuses_live_managed_health_and_ignores_the_path_alias() -> anyhow::Result<()>
    {
        use crate::install::{
            self, Discovery,
            tests::{accept, managed_windows_fixture},
        };
        use airk_core::service::{ControlMethod, ControlRequest};
        use airk_ipc::{control, endpoint, test_support::PrivateTempDir};
        use std::{env, fs, process::Command};

        const PATH_FIXTURE: &str = "AIRK_TEST_PORTABLE_CONFLICT_PATH";
        const ALIAS: &[u8] = b"@echo off\r\n> \"%~dp0alias-ran\" echo foreign rk\r\nexit /b 87\r\n";
        let Some(alias_dir) = env::var_os(PATH_FIXTURE) else {
            let aliases = PrivateTempDir::new()?;
            let alias_dir = aliases.path();
            fs::write(alias_dir.join("rk.cmd"), ALIAS)?;
            let old_path = env::var_os("PATH").unwrap_or_default();
            let search = env::join_paths(
                std::iter::once(alias_dir.to_owned()).chain(env::split_paths(&old_path)),
            )?;
            let thread = std::thread::current();
            let case = thread.name().expect("named libtest case");
            let child = Command::new(env::current_exe()?)
                .args(["--exact", case, "--nocapture"])
                .env(PATH_FIXTURE, alias_dir)
                .env("PATH", search)
                .output()?;
            let stdout = String::from_utf8_lossy(&child.stdout);
            assert!(
                child.status.success() && stdout.contains("test result: ok. 1 passed;"),
                "isolated PATH case: {stdout}\n{}",
                String::from_utf8_lossy(&child.stderr)
            );
            assert_eq!(fs::read(alias_dir.join("rk.cmd"))?, ALIAS);
            assert!(!alias_dir.join("alias-ran").exists());
            return Ok(());
        };

        let aliases = PathBuf::from(alias_dir);
        assert_eq!(
            env::split_paths(&env::var_os("PATH").unwrap())
                .next()
                .as_deref(),
            Some(aliases.as_path())
        );
        assert_eq!(fs::read(aliases.join("rk.cmd"))?, ALIAS);
        let managed = managed_windows_fixture("1.9.15", b"managed client fixture");
        let Discovery::Verified(verified) = install::read(&managed.pointer, accept) else {
            panic!("expected a verified managed record");
        };
        let version = verified.record.version.clone();
        let control_root = PathBuf::from(&verified.record.locations.state);
        let data = PathBuf::from(&verified.record.locations.data);
        let record = Path::new(&verified.record.locations.program).join("install-record.json");
        endpoint::prepare_root(&control_root)?;
        endpoint::prepare_root(&data)?;
        let source = data.join("previous-publication");
        fs::write(&source, b"managed publication")?;
        let protected = [
            &managed.pointer,
            &record,
            &verified.airk,
            &verified.airkctl,
            &source,
        ]
        .map(|path| (path, fs::read(path).unwrap()));

        let resident = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?;
        let listener = {
            let _runtime = resident.enter();
            endpoint::Listener::bind(&endpoint::endpoint(&control_root, "control")?)?
        };
        let ControlResponse::Health { mut observation } = ready() else {
            unreachable!()
        };
        observation.version = version.clone();
        observation.user = endpoint::current_user()?;
        observation.process_id = std::process::id();
        observation.executable_sha256 = verified.record.executables.airk.sha256.to_string();
        let instance = observation.instance;
        let server = resident.spawn(async move {
            let mut listener = listener;
            let response = ControlResponse::Health { observation };
            for _ in 0..2 {
                let mut stream =
                    tokio::time::timeout(Duration::from_secs(5), listener.accept()).await??;
                let request: ControlRequest =
                    endpoint::read_message(&mut stream, Duration::from_secs(5))
                        .await?
                        .expect("Health request frame");
                assert_eq!(request.protocol, PROTOCOL_VERSION);
                assert!(request.expected_instance.is_none());
                assert!(matches!(request.method, ControlMethod::Health));
                endpoint::write_message(&mut stream, &response, Duration::from_secs(5)).await?;
            }
            Ok::<_, anyhow::Error>(())
        });

        let pointer = managed.pointer.clone();
        let result = install::with_fixture_discovery(
            move || install::read(&pointer, accept),
            check_managed_for_portable,
        );
        let error = result.expect_err("the live managed endpoint must cause a conflict");
        assert_eq!(error.class.code(), 4);
        assert_eq!(error.code, "portable_service_conflict");
        assert!(!error.retryable);
        assert_eq!(
            error.message,
            format!(
                "Managed AIRK 1.9.15 at {} is running (PID {}). Stop it in Diagnostics or run airk service stop using the managed client at {}. Then run the extracted launcher again.",
                verified.record.locations.program,
                std::process::id(),
                verified.airkctl.display()
            )
        );
        let after = resident.block_on(control::observe_health(&control_root, &version, None))?;
        assert!(
            matches!(after, ControlResponse::Health { observation } if observation.instance == instance)
        );
        resident.block_on(server)??;
        assert!(control_root.read_dir()?.next().is_none());
        assert!(!Path::new(&verified.record.locations.cache).exists());
        assert!(!Path::new(&verified.record.locations.logs).exists());
        for (path, before) in protected {
            assert_eq!(fs::read(path)?, before, "changed {}", path.display());
        }
        assert!(!aliases.join("alias-ran").exists());
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn slow_start_recovers_by_probing_again_with_the_same_deadline() {
        let began = Instant::now();
        let deadline = began + READINESS;
        let probes = Cell::new(0);
        let outcome = wait_for_health(
            deadline,
            |until| {
                assert_eq!(until, deadline);
                let attempt = probes.get();
                probes.set(attempt + 1);
                async move {
                    if attempt == 0 {
                        tokio::time::advance(Duration::from_secs(60)).await;
                        health_reply(Err(airk_ipc::endpoint::FrameReadTimeout.into()), true)
                    } else {
                        tokio::time::advance(Duration::from_secs(20)).await;
                        health_reply(Ok(ready()), true)
                    }
                }
            },
            || Ok(()),
        )
        .await
        .unwrap();
        assert!(matches!(outcome, Some(ControlResponse::Health { .. })));
        assert_eq!(probes.get(), 2);
        assert!(Instant::now() >= began + Duration::from_secs(80));
        assert!(Instant::now() < deadline);
    }

    #[tokio::test(start_paused = true)]
    async fn readiness_cannot_admit_another_probe_at_the_ninety_second_limit() {
        assert_eq!(READINESS, Duration::from_secs(90));
        let deadline = Instant::now() + READINESS;
        let attempts = Cell::new(0);
        let outcome = wait_for_health(
            deadline,
            |until| {
                assert_eq!(until, deadline);
                attempts.set(attempts.get() + 1);
                async move {
                    let elapsed = (until - Instant::now()).min(Duration::from_secs(60));
                    tokio::time::advance(elapsed).await;
                    health_reply(Err(airk_ipc::endpoint::FrameReadTimeout.into()), true)
                }
            },
            || Ok(()),
        )
        .await
        .unwrap();
        assert!(outcome.is_none());
        assert_eq!(attempts.get(), 2);
        assert_eq!(Instant::now(), deadline);
    }

    #[tokio::test(start_paused = true)]
    async fn readiness_stops_after_child_exit_or_fatal_health_error() {
        for child_exited in [true, false] {
            let deadline = Instant::now() + READINESS;
            let probes = Cell::new(0);
            let Err(line) = wait_for_health(
                deadline,
                |_| {
                    probes.set(probes.get() + 1);
                    async {
                        if child_exited {
                            health_reply(Err(airk_ipc::endpoint::FrameReadTimeout.into()), true)
                        } else {
                            health_reply(Ok(ControlResponse::Incompatible { protocol: 0 }), true)
                        }
                    }
                },
                || {
                    if child_exited && probes.get() == 1 {
                        Err(failed("child exited"))
                    } else {
                        Ok(())
                    }
                },
            )
            .await
            else {
                panic!("readiness accepted a fatal error");
            };
            assert_eq!(probes.get(), 1);
            assert_eq!(
                line.code,
                if child_exited {
                    "service_start_failed"
                } else {
                    "service_protocol_incompatible"
                }
            );
        }
    }
}

/// macOS asks for a folder in the name of the program that is responsible for
/// the service. The installed service is its own; a portable copy still
/// belongs to its starter.
#[cfg(target_os = "macos")]
#[test]
fn an_installed_service_starts_with_its_own_identity_and_a_portable_copy_does_not() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    for (name, portable, expected) in [
        ("installed", false, "mac_identity_own\n"),
        ("portable", true, "none\n"),
    ] {
        let program = root.join(name);
        std::fs::write(
            &program,
            "#!/bin/sh\necho \"${AIRK_START_IDENTITY:-none}\" > \"$0.identity\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let nonce = Incarnation::from_bytes([7; 16]);
        let mut started = launch(&program, &root, nonce, portable)
            .unwrap_or_else(|line| panic!("{name}: {}", line.message));
        assert!(started.child.wait().unwrap().success(), "{name}");
        let identity = std::fs::read_to_string(root.join(format!("{name}.identity"))).unwrap();
        assert_eq!(identity, expected, "{name}");
    }
}
