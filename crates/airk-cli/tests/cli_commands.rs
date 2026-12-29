// SPDX-License-Identifier: Apache-2.0
//! Functional tests of the command workflows (through `airk`) and of the
//! pre-split operations kept behind `airksvc __airk_role setup-interim` (U93).
//! Parser coverage moved with the user CLI to `airk`'s help-catalog and
//! CLI-reference drift tests (split Phase 4).
use anyhow::{Context, Result, ensure};
mod common;
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

fn airk() -> Command {
    // Only Windows adjusts the process (no console window).
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new(env!("CARGO_BIN_EXE_airksvc"));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

/// An in-process `airk` run (split Phase 4) for a command `airk` serves.
fn ctl_run(args: &[&str]) -> Result<Output> {
    common::ctl::Ctl::new()
        .args(args)
        .output()
        .with_context(|| format!("airk {}", args.join(" ")))
}

fn ctl_json_ok(args: &[&str]) -> Result<Value> {
    decode_cli_json(args, ctl_run(args)?)
}

fn decode_cli_json(args: &[&str], output: Output) -> Result<Value> {
    ensure!(
        output.status.success(),
        "airk {} failed: {}{}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    serde_json::from_slice(&output.stdout)
        .with_context(|| format!("airk {} printed no JSON", args.join(" ")))
}

fn replacement_output(owner: &Path, args: &[&str]) -> Result<Output> {
    let output = common::fixture_command(owner, args)
        .with_context(|| format!("replacement fixture command {args:?}"))?;
    ensure!(
        output.status.success(),
        "replacement fixture command {args:?} failed ({}): {}{}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    Ok(output)
}

fn replacement_json(owner: &Path, args: &[&str]) -> Result<Value> {
    serde_json::from_slice(&replacement_output(owner, args)?.stdout)
        .context("replacement fixture did not return complete native JSON")
}

#[test]
fn replacement_installation_flags_are_enforced_and_fresh_admission_replays_without_state()
-> Result<()> {
    let owner = tempfile::tempdir()?;
    let fixture_owner = owner.path().canonicalize()?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let fixture_owner = common::replacement_runtime_fixture_root(&fixture_owner)?;
    let install = fixture_owner.join("install");
    let install = install.to_str().context("UTF8 install path")?;
    let candidate = "a".repeat(64);
    let operation = "b".repeat(64);
    let base = [
        "runtime",
        "replace-installation",
        "--install-dir",
        install,
        "--candidate-sha256",
        &candidate,
    ];
    for flags in [
        vec!["--reinstall"],
        vec!["--operation-id", &operation],
        vec!["--generation-id", &operation],
    ] {
        let args = base.iter().copied().chain(flags).collect::<Vec<_>>();
        let output = common::fixture_command(&fixture_owner, &args)?;
        ensure!(
            !output.status.success(),
            "incomplete installer authorization accepted: {args:?}"
        );
        ensure!(
            String::from_utf8_lossy(&output.stderr).contains("required"),
            "unexpected parser failure: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let mut args = base.to_vec();
    args.extend([
        "--reinstall",
        "--operation-id",
        &operation,
        "--generation-id",
        &operation,
        "--apply",
    ]);
    let admitted = replacement_json(&fixture_owner, &args)?;
    ensure!(
        admitted["replaced"] == false && admitted["plan"]["reason"] == "no_installation",
        "{admitted}"
    );
    ensure!(
        !Path::new(install).exists(),
        "admission must not create a service namespace or an index"
    );
    fs::create_dir(install)?;
    fs::write(
        Path::new(install).join("successor.txt"),
        b"do not reset this successor",
    )?;
    let replay = replacement_json(&fixture_owner, &args)?;
    ensure!(
        replay["replaced"] == false && replay["plan"]["reason"] == "installation_already_replaced",
        "{replay}"
    );
    ensure!(fs::read(Path::new(install).join("successor.txt"))? == b"do not reset this successor");
    Ok(())
}

#[cfg(any(not(windows), all(debug_assertions, feature = "test-i4-fixture")))]
#[test]
fn same_build_cli_replacement_removes_saved_indexes_and_reactivation_starts_empty() -> Result<()> {
    same_build_cli_replacement(false)
}

#[cfg(any(not(windows), all(debug_assertions, feature = "test-i4-fixture")))]
#[test]
fn same_build_cli_replacement_retires_torn_legacy_quota_reservation() -> Result<()> {
    same_build_cli_replacement(true)
}

#[cfg(any(not(windows), all(debug_assertions, feature = "test-i4-fixture")))]
fn same_build_cli_replacement(torn_legacy_reservation: bool) -> Result<()> {
    use airk_store::service::registry::ServiceRegistry;
    let mut owner = tempfile::tempdir()?;
    let mut source_owner = tempfile::tempdir()?;
    owner.disable_cleanup(true);
    source_owner.disable_cleanup(true);
    let owner_path = owner.path().canonicalize()?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let owner_path = common::replacement_runtime_fixture_root(&owner_path)?;
    let source = source_owner.path().canonicalize()?;
    struct StopOnDrop<'a> {
        install: std::path::PathBuf,
        fixture_owner: &'a Path,
        owner: &'a mut tempfile::TempDir,
        source: &'a mut tempfile::TempDir,
        predecessor: Option<common::FixtureForeground>,
        passed: bool,
    }
    impl Drop for StopOnDrop<'_> {
        fn drop(&mut self) {
            let stopped = common::shutdown_installed_fixture(&self.install, self.fixture_owner);
            let child = self
                .predecessor
                .as_mut()
                .map(|child| child.require_exited().or_else(|_| child.shutdown_raw()))
                .transpose();
            let complete = match (stopped, child) {
                (Ok(()), Ok(_)) => Ok(()),
                (Err(stop), Err(child)) => Err(anyhow::anyhow!(
                    "canonical Stop: {stop:#}; owned predecessor: {child:#}"
                )),
                (Err(error), _) | (_, Err(error)) => Err(error),
            };
            match complete {
                Ok(()) if self.passed => {
                    self.owner.disable_cleanup(false);
                    self.source.disable_cleanup(false);
                }
                Ok(()) => eprintln!(
                    "failed replacement fixture retained after verified Stop: owner={}, source={}",
                    self.owner.path().display(),
                    self.source.path().display()
                ),
                Err(error) => {
                    let receipt = json!({"cleanup_complete":false,"install":self.install,"owner":self.owner.path(),"source":self.source.path(),"reason":format!("{error:#}")});
                    let recorded = serde_json::to_vec(&receipt)
                        .map_err(std::io::Error::other)
                        .and_then(|bytes| {
                            fs::write(self.owner.path().join("cleanup-incomplete.json"), bytes)
                        });
                    if let Err(record_error) = recorded {
                        eprintln!("could not retain fixture cleanup receipt: {record_error}");
                    }
                    eprintln!(
                        "replacement fixture cleanup incomplete; owner={}, source={} retained: {error:#}",
                        self.owner.path().display(),
                        self.source.path().display()
                    );
                }
            }
        }
    }
    let mut cleanup = StopOnDrop {
        install: owner_path.join("install"),
        fixture_owner: &owner_path,
        owner: &mut owner,
        source: &mut source_owner,
        predecessor: None,
        passed: false,
    };
    let (install, control, _) = common::installed_runtime_fixture(&owner_path)?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    common::assert_runtime_fixture_pointer(&owner_path, &control)?;
    let old_namespace = ServiceRegistry::open_saved(&control)?.incarnation()?;
    let selection: Value = serde_json::from_slice(&fs::read(install.join("selected.json"))?)?;
    let digest = selection["active"].as_str().context("selected digest")?;
    let data = owner_path.join("custom-indexes");
    fs::write(source.join("original.txt"), b"keep original source")?;
    let install_path = install.to_str().context("UTF8 install")?;
    cleanup.predecessor = Some(common::FixtureForeground::spawn(&install, &owner_path)?);
    cleanup.predecessor.as_mut().unwrap().wait_ready()?;
    let (cold_namespace, cold_resources) =
        common::observe_empty_installed_fixture(&install, &owner_path, "cold-before-setup")?;
    ensure!(
        cold_namespace == old_namespace,
        "cold baseline crossed predecessor namespace"
    );
    common::setup_fixture_project(&control, &source, &data, "before-reinstall")?;
    cleanup.predecessor.as_mut().unwrap().shutdown_raw()?;
    ensure!(
        !ServiceRegistry::open_saved(&control)?
            .bindings()?
            .is_empty()
    );
    let reservations = data.join(".quota-1.4/reservations");
    if torn_legacy_reservation {
        fs::write(reservations.join("r-torn-old"), b"{\"collection\":")?;
        fs::write(reservations.join("r-torn-old.lease"), [])?;
        fs::write(
            reservations.join("r-interrupted.pending"),
            b"{\"collection\":",
        )?;
        fs::write(reservations.join("r-interrupted.lease"), [])?;
        fs::write(reservations.join("r-lease-only.lease"), [])?;
    }
    let previous_selection = fs::read(install.join("selected.json"))?;
    let previous_registry = fs::read(control.join("service-1.4.sqlite3"))?;
    let different = if digest == "0".repeat(64) {
        "1".repeat(64)
    } else {
        "0".repeat(64)
    };
    let unidentified = common::fixture_command(
        &owner_path,
        &[
            "runtime",
            "replace-installation",
            "--install-dir",
            install_path,
            "--candidate-sha256",
            &different,
            "--apply",
        ],
    )?;
    ensure!(
        !unidentified.status.success()
            && String::from_utf8_lossy(&unidentified.stderr)
                .contains("replacement_operation_required"),
        "unidentified replacement was not refused: {}{}",
        String::from_utf8_lossy(&unidentified.stdout),
        String::from_utf8_lossy(&unidentified.stderr)
    );
    ensure!(
        fs::read(install.join("selected.json"))? == previous_selection
            && fs::read(control.join("service-1.4.sqlite3"))? == previous_registry
            && data.exists(),
        "refused replacement changed owned state"
    );
    if !torn_legacy_reservation {
        // Keep the live shutdown coverage separate from the crash leftovers.
        // Startup quota recovery can remove those files while planning reads them.
        cleanup.predecessor = Some(common::FixtureForeground::spawn(&install, &owner_path)?);
        cleanup.predecessor.as_mut().unwrap().wait_ready()?;
    }
    let token = "c".repeat(64);
    let output = replacement_output(
        &owner_path,
        &[
            "runtime",
            "replace-installation",
            "--install-dir",
            install_path,
            "--candidate-sha256",
            digest,
            "--reinstall",
            "--operation-id",
            &token,
            "--generation-id",
            &token,
            "--apply",
        ],
    )?;
    let receipt: Value = serde_json::from_slice(&output.stdout)?;
    ensure!(receipt["replaced"] == true, "{receipt}");
    if torn_legacy_reservation {
        let stderr = String::from_utf8_lossy(&output.stderr);
        ensure!(
            stderr.lines().any(|line| {
                line.starts_with("clean_break_reservation_invalid_json:")
                    && line.contains("r-torn-old")
            }),
            "replacement did not report the torn legacy reservation: {stderr}"
        );
    }
    cleanup.predecessor.as_mut().unwrap().require_exited()?;
    ensure!(
        !install.exists() && !data.exists(),
        "the old installation and external registered indexes survived"
    );
    let payload = owner_path.join("payload");
    let state = owner_path.join("state");
    replacement_json(
        &owner_path,
        &[
            "runtime",
            "stage",
            "--source",
            payload.to_str().unwrap(),
            "--install-dir",
            install_path,
            "--state-dir",
            state.to_str().unwrap(),
            "--approved-sha256",
            digest,
            "--verification-basis",
            "organization-digest",
        ],
    )?;
    replacement_json(
        &owner_path,
        &[
            "runtime",
            "activate",
            "--install-dir",
            install_path,
            "--runtime-sha256",
            digest,
        ],
    )?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    {
        common::assert_runtime_fixture_pointer(&owner_path, &state.join("control"))?;
        let captures = fs::read_dir(&owner_path)?
            .collect::<std::io::Result<Vec<_>>>()?
            .into_iter()
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.starts_with("service-foreground-") && name.ends_with(".stderr")
            })
            .count();
        ensure!(
            captures >= if torn_legacy_reservation { 1 } else { 2 },
            "replacement fixture did not retain detached stderr"
        );
    }
    let (new_namespace, fresh_resources) =
        common::observe_empty_installed_fixture(&install, &owner_path, "fresh-after-reinstall")?;
    let mut cold = serde_json::to_value(cold_resources)?;
    let mut fresh = serde_json::to_value(fresh_resources)?;
    // Preserve complete samples above. These host telemetry fields may change
    // with time; all configuration, policy headroom and work charges must match
    // the independently observed empty predecessor exactly.
    for field in [
        "observed_rss_bytes",
        "available_memory_bytes",
        "telemetry_complete",
        "pressure",
    ] {
        cold.as_object_mut()
            .context("cold resources object")?
            .remove(field)
            .context("cold resource telemetry field missing")?;
        fresh
            .as_object_mut()
            .context("fresh resources object")?
            .remove(field)
            .context("fresh resource telemetry field missing")?;
    }
    ensure!(
        cold == fresh,
        "fresh resource configuration/reservations differ from independently captured cold baseline: before={cold}, after={fresh}"
    );
    ensure!(
        new_namespace != old_namespace,
        "live reinstallation reused old namespace"
    );
    common::shutdown_installed_fixture(&install, &owner_path)?;
    common::observe_empty_stopped_fixture(&state.join("control"), &owner_path, new_namespace)?;
    let registry = ServiceRegistry::open_saved(&state.join("control"))?;
    ensure!(
        registry.incarnation()? != old_namespace,
        "reinstall reused the old namespace"
    );
    ensure!(
        registry.bindings()?.is_empty() && registry.pending_projects(32)?.is_empty(),
        "reinstallation created projects or indexing jobs"
    );
    ensure!(fs::read(source.join("original.txt"))? == b"keep original source");
    cleanup.passed = true;
    Ok(())
}

#[test]
fn standalone_uninstall_without_confirmation_preserves_the_explicit_installation() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let install = owner.path().join("install");
    fs::create_dir(&install)?;
    let original = b"Unreviewed installation bytes must survive a declined uninstall.";
    fs::write(install.join("unknown.bin"), original)?;
    let output = airk()
        .args(["__airk_role", "setup-interim"])
        .arg("--service-install-dir")
        .arg(&install)
        .arg("uninstall")
        .stdin(Stdio::null())
        .output()?;
    ensure!(
        !output.status.success(),
        "noninteractive uninstall ran without confirmation"
    );
    ensure!(
        String::from_utf8_lossy(&output.stderr).contains("interactive setup needs a terminal"),
        "uninstall failed for an unrelated reason: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    ensure!(fs::read(install.join("unknown.bin"))? == original);
    ensure!(
        fs::read_dir(&install)?.count() == 1,
        "unconfirmed uninstall changed installation metadata"
    );
    Ok(())
}

#[test]
fn agent_scope_requires_a_configured_location_and_retires_query_scope() -> Result<()> {
    use airk_core::service::{ControlMethod, ControlResponse};
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(source.path().join("original.md"), b"# Reviewed scope\n")?;
    let service = common::Service::reviewed(source.path(), data.path(), "scope-cli");
    service.index()?;
    let configured = service.agent_result("search", json!({"query":"Reviewed scope"}))?;
    let members = configured["status"]["members"]
        .as_array()
        .context("scope members")?;
    assert_eq!(members.len(), 1);
    assert_eq!(members[0]["index_id"], service.folder());
    assert_eq!(
        configured["result"]["output"]["results"][0]["path"],
        "original.md"
    );
    assert!(configured.get("context").is_none());

    for (name, arguments, reason) in [
        (
            "search",
            json!({"query":"Reviewed scope"}),
            "scoped_read_unavailable",
        ),
        ("query_scope", json!({"view":"projects"}), "unknown_tool"),
        (
            "airk_query_scope",
            json!({"view":"projects"}),
            "unknown_tool",
        ),
    ] {
        let response = service.request(ControlMethod::AgentTool {
            name: name.into(),
            arguments: serde_json::from_value(arguments)?,
            scope: None,
            workspace: None,
            usage_client: airk_core::usage::ClientFamily::Cli,
            read_attempt: common::registry::read_attempt(Instant::now() + Duration::from_secs(60))?,
        });
        let ControlResponse::ToolResult { result } = response else {
            anyhow::bail!(
                "agent admission returned {}",
                serde_json::to_value(response)?
            );
        };
        assert_eq!(result["isError"], true, "{result}");
        assert_eq!(
            result["structuredContent"]["error"]["code"], reason,
            "{result}"
        );
        assert_eq!(result["structuredContent"]["error"]["retryable"], false);
        assert!(result["structuredContent"].get("status").is_none());
    }
    service.shutdown_reviewed()?;
    Ok(())
}

/// Public migration commands must not bootstrap an installation from untrusted
/// paths. Standalone adoption is refused (standalone_adoption_unsupported); the
/// remaining legacy cache maintenance is covered by the runtime_install tests.
/// Local trust plan B: the native endpoint read stays; enrollment, credential,
/// connection-info, revocation and legacy-connection commands are gone, and
/// the ownership lookup serves predecessor cleanup only.
#[test]
fn native_http_endpoint_remains_and_connection_commands_are_removed() -> Result<()> {
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(
        source.path().join("original.md"),
        b"# Native HTTP command fixture\n",
    )?;
    let service = common::Service::reviewed(source.path(), data.path(), "http-commands");
    let runtime = |role: &str| {
        let mut command = service.installed_command(source.path(), data.path(), "http-commands");
        command
            .args(["runtime", role, "--install-dir"])
            .arg(service.install_dir());
        command
    };
    use airk_core::service::{ControlMethod, ControlResponse};
    let ControlResponse::AgentEndpoint { endpoint, manual } =
        service.request(ControlMethod::AgentEndpoint {})
    else {
        anyhow::bail!("fixture did not publish its agent endpoint");
    };
    endpoint.validate()?;
    let actual = service.ask(&["mcp", "status"])?["endpoint"].take();
    let mut expected = serde_json::to_value(endpoint)?;
    expected["manual"] = serde_json::to_value(manual)?;
    assert_eq!(actual["state"], "ready");
    assert_eq!(actual, expected);
    let id = "01".repeat(16);
    for removed in [
        "http-connection",
        "http-connection-info",
        "http-credential",
        "http-revoke",
        "http-legacy-connection",
        "http-legacy-union-connection",
    ] {
        let output = runtime(removed).args(["--connection-id", &id]).output()?;
        assert!(!output.status.success(), "{removed} still runs");
    }
    let output = runtime("lookup-http-connection")
        .args(["--expected-active", "current", "--connection-id", &id])
        .output()?;
    assert!(
        !output.status.success(),
        "the lookup needs the predecessor-cleanup purpose"
    );
    Ok(())
}

#[test]
fn legacy_runtime_commands_require_an_existing_owned_installation() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let root = owner.path().canonicalize()?;
    let install = root.join("not-installed");
    let global = root.join("editor-global-storage");
    let private = root.join("private-inputs");
    airk_cli::local_ipc::prepare_root(&private)?;
    let config = root.join("config.toml");
    let original = b"[mcp_servers.original]\ncommand = 'retained-original'\n";
    fs::write(&config, original)?;
    let locator = json!({"path":config,"format":"codex_toml","server":"original"});
    let single = private.join("locator.json");
    let plural = private.join("locators.json");
    let single_bytes = serde_json::to_vec(&locator)?;
    let plural_bytes = serde_json::to_vec(&vec![locator])?;
    for (path, bytes) in [(&single, &single_bytes), (&plural, &plural_bytes)] {
        fs::write(path, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        }
    }
    let expected = "a".repeat(64);
    let operation = "b".repeat(32);
    for role in [
        "inspect-legacy-launchers",
        "retire-legacy-launchers",
        "inspect-legacy-caches",
        "prepare-legacy-caches",
        "reprepare-legacy-caches",
        "retire-legacy-caches",
        "adopt-legacy-index",
        "adopt-legacy-indexes",
    ] {
        let mut command = airk();
        command
            .args([
                "__airk_role",
                "setup-interim",
                "runtime",
                role,
                "--install-dir",
            ])
            .arg(&install)
            .args(["--expected-active", &expected]);
        if matches!(
            role,
            "inspect-legacy-caches" | "prepare-legacy-caches" | "reprepare-legacy-caches"
        ) {
            command
                .arg("--global-storage")
                .arg(&global)
                .arg("--origin-locators-file")
                .arg(&plural);
        }
        if matches!(role, "reprepare-legacy-caches" | "retire-legacy-caches") {
            command.args(["--expected-inspection-sha256", &expected]);
        }
        if matches!(role, "adopt-legacy-index" | "adopt-legacy-indexes") {
            command.args([
                "--operation-id",
                &operation,
                "--expected-cache-inspection-sha256",
                &expected,
            ]);
            if role == "adopt-legacy-index" {
                command.arg("--locator-file").arg(&single);
            } else {
                command.arg("--locators-file").arg(&plural);
            }
        }
        let output = command.stdin(Stdio::null()).output()?;
        ensure!(
            output.status.code() == Some(1),
            "{role} must reach native ownership refusal, not argument parsing: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        ensure!(
            !String::from_utf8_lossy(&output.stderr).contains("Usage:"),
            "{role} rejected the test arguments instead of native ownership"
        );
        assert!(!install.exists(), "{role} created a missing installation");
        assert!(!global.exists(), "{role} created an unowned editor cache");
        assert_eq!(fs::read(&config)?, original);
        assert_eq!(fs::read(&single)?, single_bytes);
        assert_eq!(fs::read(&plural)?, plural_bytes);
    }
    Ok(())
}

/// Hold the lock of this storage folder's space accounting. A job that writes
/// there waits for the lock and does not fail while the wait is short.
fn hold_storage(storage: &Path) -> Result<fs::File> {
    let ledger = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(storage.join(".quota-1.4/ledger.lock"))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match ledger.try_lock() {
            Ok(()) => return Ok(ledger),
            Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

/// The status of an unwatched folder once nothing runs for it. A new index has no
/// sample of the service yet, and a check of the folder may still run. Its status
/// says so until both are done.
fn settled_folder(
    service: &common::Service,
    folder: &str,
    binding: airk_core::service::ProjectBinding,
) -> Result<Value> {
    let until =
        std::time::Instant::now() + airk_host::test_support::scaled_wait(Duration::from_secs(60));
    loop {
        let shown = service.ask(&["index", "status", "--in", folder])?;
        let freshness = &shown["folders"][0]["index_status"]["freshness"];
        let settled = freshness["state"] == "unknown" && freshness["reason"] == "unwatched";
        let settled = settled && {
            use airk_store::service::registry::{ServiceRegistry, is_read_contention};
            // Freshness can settle before the registry's verification job.
            // Source-policy review requires the exact backing's queue to settle too.
            let idle = || -> Result<bool> {
                let registry = ServiceRegistry::open_saved_before(&service.control, Some(until))?;
                Ok(registry.pending_job_observation(binding)?.is_none()
                    && !service.background_pending_until(binding, until)?)
            };
            match idle() {
                Ok(idle) => idle,
                Err(error) if is_read_contention(&error) => false,
                Err(error) => return Err(error),
            }
        };
        if settled {
            return Ok(shown);
        }
        ensure!(
            std::time::Instant::now() < until,
            "the reviewed folder did not settle before its next change: {shown}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The preview of `folder edit`. A busy catalog draft reports a retry for the
/// unchanged read. Applying the reviewed change is a separate, single submission.
fn previewed_edit(service: &common::Service, change: &[&str]) -> Result<Value> {
    let mut draft = service.cli();
    draft.args(change).args(["--preview", "--json"]);
    // Budget the whole CLI read and its retries, as for other public reads.
    let deadline = Instant::now() + airk_host::test_support::scaled_wait(Duration::from_secs(60));
    loop {
        let output = common::read_retry::once_until(&draft, deadline)?;
        if let Some((code, delay)) = common::read_retry::public_retry(&output)
            && code == "registry_busy"
            && delay < deadline.saturating_duration_since(Instant::now())
        {
            std::thread::sleep(delay);
            continue;
        }
        return common::ctl::data(&output).context("folder edit preview");
    }
}

/// The rule for generated files from the review of a new folder to its index, and
/// what the user keeps of them, with the real service and command line.
#[test]
fn generated_files_are_left_out_until_the_user_keeps_them() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let place = |name: &str| -> Result<std::path::PathBuf> {
        let path = owner.path().join(name);
        fs::create_dir_all(&path)?;
        Ok(path)
    };
    let (first, first_data) = (place("first")?, place("first-data")?);
    fs::write(first.join("a.md"), "# First\n")?;
    let service = common::Service::reviewed(&first, &first_data, "first");
    let source = place("source")?;
    fs::write(source.join("notes.md"), "payout notes\n")?;
    for name in ["runs/a/logs", "exports"] {
        let folder = source.join(name);
        fs::create_dir_all(&folder)?;
        for at in 0..60 {
            fs::write(
                folder.join(format!("call-20260303T1015{at:02}.{at:03}.json")),
                "{\"payout\":1}\n",
            )?;
        }
    }
    // Without these, all of `runs/a` is one folder with generated files.
    for part in 0..5 {
        fs::write(source.join(format!("runs/a/part{part}.md")), "text\n")?;
    }
    let storage = place("storage")?.join("docs");
    let (preview, added) = service.review(
        &[
            "folder",
            "add",
            source.to_str().context("source path")?,
            "--name",
            "Docs",
            "--storage",
            storage.to_str().context("storage path")?,
            "--watch",
            "off",
        ],
        None,
    )?;
    let found = |state: &Value, files: u64, places: &[&str]| {
        assert_eq!(state["state"], "on", "{state}");
        assert_eq!(state["left_out"]["files"], files, "{state}");
        let named = state["left_out"]["places"].as_array().unwrap().iter();
        let named = named.map(|row| row["place"]["path"].as_str().unwrap());
        assert_eq!(named.collect::<Vec<_>>(), places, "{state}");
    };
    found(
        &preview["generated_files"],
        120,
        &["exports", "runs/a/logs"],
    );
    assert_eq!(preview["size_check"]["measured"]["files"], 6, "{preview}");
    let folder = added["receipt"]["index_id"]
        .as_str()
        .context("the setup receipt names its folder")?
        .to_owned();
    let binding: airk_core::service::ProjectBinding =
        serde_json::from_value(added["receipt"]["request"]["registration"]["binding"].clone())?;
    service.run(&["index", "refresh", "--in", &folder, "--wait"])?;
    let shown = settled_folder(&service, &folder, binding)?;
    let status = &shown["folders"][0]["index_status"];
    assert_eq!(status["files"], 6, "{shown}");
    found(&status["generated_files"], 120, &["exports", "runs/a/logs"]);
    let search = service.ask(&["search", "payout", "--in", &folder])?;
    assert_eq!(
        search["results"].as_array().map(Vec::len),
        Some(1),
        "{search}"
    );
    assert_eq!(search["results"][0]["path"], "notes.md", "{search}");

    // The class covers this folder and every later one of this name.
    let keep = [
        "folder",
        "edit",
        &folder,
        "--keep-generated",
        "runs/*/logs/",
    ];
    let preview = previewed_edit(&service, &keep)?;
    found(&preview["generated_files"], 60, &["exports"]);
    assert_eq!(preview["size_check"]["measured"]["files"], 66, "{preview}");
    let request = preview["request_id"]
        .as_str()
        .context("the preview has no request_id")?;
    let apply = ["--apply", request, "--confirm", "Docs"];
    // The review holds only for the folder that it named.
    let other = ["folder", "edit", &folder, "--keep-generated", "exports/"];
    let other = [&other[..], &apply].concat();
    let (_, refused, _) = common::ctl::error(&service.cli().args(other).arg("--json").output()?)?;
    assert_eq!(refused["code"], "request_mismatch", "{refused}");
    service.run(&[&keep[..], &apply].concat())?;
    let shown = settled_folder(&service, &folder, binding)?;
    let status = &shown["folders"][0]["index_status"];
    assert_eq!(status["files"], 66, "{shown}");
    found(&status["generated_files"], 60, &["exports"]);
    let kept = &status["generated_files"]["kept"];
    assert_eq!(kept.as_array().map(Vec::len), Some(1), "{shown}");
    assert_eq!(kept[0]["place"], json!({"parent": "runs", "name": "logs"}));
    service.shutdown_reviewed()
}

/// The owner of a folder that agents may not read still sees its status, and an
/// agent's selection of it stays refused. While an exclusion is still being
/// applied, a search tells the owner when to try again and tells an agent
/// nothing. Afterwards it answers without the excluded file.
#[test]
fn a_folder_kept_from_agents_answers_its_owner_during_an_exclusion() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let place = |name: &str| -> Result<std::path::PathBuf> {
        let path = owner.path().join(name);
        fs::create_dir_all(&path)?;
        Ok(path)
    };
    let (first, first_data) = (place("first")?, place("first-data")?);
    fs::write(first.join("a.md"), "# First\n")?;
    let service = common::Service::reviewed(&first, &first_data, "first");
    let source = place("source")?;
    fs::create_dir_all(source.join("src/deep"))?;
    fs::write(source.join("src/csv.rs"), "fn write_payout_row() {}\n")?;
    fs::write(source.join("src/deep/more.rs"), "fn payout_date() {}\n")?;
    let storage = place("storage")?.join("docs");
    let (source, storage) = (
        source.to_str().context("source path")?,
        storage.to_str().context("storage path")?,
    );
    let (_, added) = service.review(
        &[
            "folder",
            "add",
            source,
            "--name",
            "Docs",
            "--storage",
            storage,
            "--watch",
            "off",
        ],
        None,
    )?;
    let folder = added["receipt"]["index_id"]
        .as_str()
        .context("the setup receipt names its folder")?
        .to_owned();
    let binding: airk_core::service::ProjectBinding =
        serde_json::from_value(added["receipt"]["request"]["registration"]["binding"].clone())?;
    service.run(&["index", "refresh", "--in", &folder, "--wait"])?;
    let search = ["search", "payout", "--in", &folder];
    let paths = |found: &Value| -> Result<std::collections::BTreeSet<String>> {
        Ok(found["results"]
            .as_array()
            .context("search results")?
            .iter()
            .filter_map(|row| row["path"].as_str().map(str::to_owned))
            .collect())
    };
    let both = ["src/csv.rs", "src/deep/more.rs"].map(str::to_owned).into();
    assert_eq!(paths(&service.ask(&search)?)?, both);

    let shown = settled_folder(&service, &folder, binding)?;
    let status = &shown["folders"][0]["index_status"];
    assert_eq!(status["index_state"], "available", "{shown}");
    assert_eq!(status["files"], 2, "{shown}");
    assert_eq!(status["discovery_readiness"]["state"], "ready", "{shown}");
    // Nothing watches the folder, so a status names the last check and claims
    // nothing newer.
    assert_eq!(status["freshness"]["state"], "unknown", "{shown}");
    assert_eq!(status["freshness"]["reason"], "unwatched", "{shown}");
    assert!(
        status["freshness"]["last_reconciled_unix_ms"].is_u64(),
        "{shown}"
    );
    let agent = || -> Result<Value> {
        let reply = service.request(airk_core::service::ControlMethod::AgentTool {
            name: "search".into(),
            arguments: serde_json::from_value(json!({"query":"copper harbor"}))?,
            scope: Some(folder.clone()),
            workspace: None,
            usage_client: airk_core::usage::ClientFamily::Unknown,
            read_attempt: common::registry::read_attempt(
                std::time::Instant::now() + airk_core::read_attempt::MAX_READ_BUDGET,
            )?,
        });
        let airk_core::service::ControlResponse::ToolResult { result } = reply else {
            anyhow::bail!("an agent's status has no tool result");
        };
        let refused = &result["structuredContent"]["error"];
        assert_eq!(refused["code"], "scoped_read_unavailable", "{result}");
        assert_eq!(refused["retryable"], false, "{result}");
        assert!(refused.get("retry_after_ms").is_none(), "{result}");
        assert!(
            result["structuredContent"].get("result").is_none(),
            "{result}"
        );
        Ok(refused.clone())
    };
    let kept_from_agents = agent()?;

    // The job that applies the exclusion cannot write until the owner and an
    // agent have both been answered.
    let exclude = ["folder", "edit", &folder, "--exclude", "src/deep/"];
    let preview = previewed_edit(&service, &exclude)?;
    let request = preview["request_id"]
        .as_str()
        .context("the preview has no request_id")?;
    let held = hold_storage(Path::new(storage))?;
    let apply = ["--apply", request, "--confirm", "Docs"];
    let applied = service.run(&[&exclude[..], &apply].concat())?;
    assert_eq!(applied["request_id"], request, "{applied}");
    let applying = service.cli().args(search).arg("--json").output()?;
    let (exit, error, _) = common::ctl::error(&applying)?;
    assert_eq!(exit, 1, "{error}");
    assert_eq!(error["code"], "policy_applying", "{error}");
    assert_eq!(error["retryable"], true, "{error}");
    assert!(
        error["retry_after_ms"]
            .as_u64()
            .is_some_and(|delay| delay > 0),
        "{error}"
    );
    // An agent is refused as before the exclusion, word for word, so it learns
    // neither of the folder nor of its policy.
    assert_eq!(agent()?, kept_from_agents);
    drop(held);
    let left: std::collections::BTreeSet<_> = [String::from("src/csv.rs")].into();
    assert_eq!(paths(&service.ask(&search)?)?, left);
    assert!(Path::new(source).join("src/deep/more.rs").is_file());
    service.shutdown_reviewed()
}

/// Run each kind of real save alongside owner search, tree and status.
#[test]
fn an_allowed_folder_keeps_its_read_reason_during_real_saves() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let other_root = tempfile::tempdir()?;
    let other_data = tempfile::tempdir()?;
    fs::write(root.path().join("harbor.md"), "# Harbor tide table\n")?;
    for base in [root.path(), other_root.path()] {
        for step in 0..40 {
            let path = base.join(format!("fixture-{step}"));
            fs::create_dir(&path)?;
            fs::write(path.join("note.md"), "# Small fixture\n")?;
        }
    }
    let service = common::Service::reviewed(root.path(), data.path(), "harbor");
    service.additional_project(other_root.path(), other_data.path(), "tides")?;
    let folder = service.folder();
    let mut other_name = "Owned additional tides".to_owned();
    let own_name = "Owned native fixture Index";
    service.run(&["index", "refresh", "--in", &folder, "--wait"])?;
    service.run(&["index", "refresh", "--in", &other_name, "--wait"])?;
    let other_folder =
        service.ask(&["index", "status", "--in", &other_name])?["folders"][0]["index_id"]
            .as_str()
            .context("other index ID")?
            .parse()?;
    let own_folder = service.reviewed_scope().index_id;

    for mode in ["mcp", "rename", "other-exclude", "own-exclude"] {
        let mut counts = std::collections::BTreeMap::new();
        for step in 0..40 {
            let rename = format!("Reviewed tides {step}");
            let exclusion = format!("fixture-{step}/");
            let (selector, flag, value, confirm) = match mode {
                "mcp" => (
                    other_name.as_str(),
                    "--mcp",
                    if step % 2 == 0 { "off" } else { "on" },
                    Some(other_name.as_str()),
                ),
                "rename" => (other_name.as_str(), "--rename", rename.as_str(), None),
                "other-exclude" => (
                    other_name.as_str(),
                    "--exclude",
                    exclusion.as_str(),
                    Some(other_name.as_str()),
                ),
                _ => (
                    folder.as_str(),
                    "--exclude",
                    exclusion.as_str(),
                    Some(own_name),
                ),
            };
            let change = ["folder", "edit", selector, flag, value];
            let preview = previewed_edit(&service, &change)
                .with_context(|| format!("{mode} {step} preview"))?;
            let request = preview["request_id"].as_str().context("save preview key")?;
            let mut edit = service.cli();
            edit.args(change).args(["--apply", request, "--json"]);
            if let Some(name) = confirm {
                edit.args(["--confirm", name]);
            }
            let verb = match step % 3 {
                0 => ["search", "harbor"],
                1 => ["folder", "tree"],
                _ => ["index", "status"],
            };
            let mut read = service.cli();
            read.args(verb).args(["--in", &folder, "--json"]);
            let barrier = std::sync::Barrier::new(2);
            let (edit, read) = std::thread::scope(|scope| {
                let changing = scope.spawn(|| {
                    barrier.wait();
                    edit.output()
                });
                barrier.wait();
                let answer = read.output();
                (changing.join().expect("folder edit thread"), answer)
            });
            let applied =
                common::ctl::data(&edit?).with_context(|| format!("{mode} {step} apply"))?;
            let read = read?;
            let result = if read.status.success() {
                common::ctl::data(&read)?;
                "ok".to_owned()
            } else {
                let (_, error, _) = common::ctl::error(&read)?;
                let code = error["code"].as_str().context("read failure code")?;
                let guidance = match code {
                    "catalog_admission_pending" => Some(
                        "AIRK is saving a change to your folders or access. Try again in a few seconds.",
                    ),
                    "catalog_revision_changed" => Some("The folder list changed. Try again."),
                    "read_interrupted" => Some("The read was interrupted. Run a new read."),
                    _ => None,
                };
                if let Some(message) = guidance {
                    assert_eq!(error["retryable"], true, "{mode} {step} {verb:?}: {error}");
                    assert_eq!(error["message"], message, "{mode} {step} {verb:?}: {error}");
                }
                if matches!(
                    code,
                    "scoped_read_unavailable" | "scoped_connection_unavailable"
                ) {
                    let reasons =
                        airk_host::service_logs::recent(&service.control, 32).map(|page| {
                            page.records
                                .into_iter()
                                .filter_map(|record| record.code)
                                .filter(|code| code.starts_with("scoped_connect_"))
                                .collect::<Vec<_>>()
                        });
                    eprintln!("{mode} {step} {verb:?}: {error}; setup codes: {reasons:?}");
                }
                code.to_owned()
            };
            *counts.entry((verb[0], result)).or_insert(0) += 1;
            if mode == "rename" {
                other_name = rename;
            } else if flag == "--exclude" {
                use airk_core::service::{ControlMethod, ControlResponse, JobOutcome};
                let index_id = if mode == "own-exclude" {
                    own_folder
                } else {
                    other_folder
                };
                let response = service.request(ControlMethod::CatalogPolicyStatus { index_id });
                let ControlResponse::CatalogPolicyStatus {
                    snapshot: Some(snapshot),
                    ..
                } = response
                else {
                    anyhow::bail!("{mode} {step} has no saved exclusion job");
                };
                assert_eq!(
                    snapshot.operation_id.to_string(),
                    applied["receipt"]["operation_id"]
                );
                let job = service
                    .wait_outcome_until(snapshot.job, Instant::now() + Duration::from_secs(60));
                assert!(
                    matches!(job.outcome, Some(JobOutcome::Succeeded { .. })),
                    "{mode} {step}: {job:?}"
                );
            }
        }
        eprintln!("{mode}: 40 saves and 40 owner reads: {counts:?}");
        assert!(
            counts.keys().all(|(_, code)| !matches!(
                code.as_str(),
                "scoped_read_unavailable" | "scoped_connection_unavailable"
            )),
            "{mode} changed the read reason: {counts:?}"
        );
    }
    service.shutdown_reviewed()
}

/// What the service can still say about a refused first group search by the
/// owner or an agent, in closed words and codes only. It sends one bounded
/// request, repeats nothing and never fails, so the refusal stays the result of
/// the test. The job may have moved on since then, and a missing log record does
/// not show that nothing happened.
fn refused_search_evidence(
    service: &common::Service,
    since_unix_ms: u128,
    preview: &Value,
) -> String {
    use airk_core::{
        service::{ControlMethod, ControlResponse, JobOutcome},
        service_logs::LogKind,
    };

    // The rule for a log record's code, which allows the numbers of system
    // errors. It would also allow an ID, so a long hexadecimal part is not shown.
    fn log_code(code: Option<&str>) -> &str {
        let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
        let id = |part: &str| part.len() >= 16 && part.bytes().all(|b| b.is_ascii_hexdigit());
        match code {
            None => "no_code",
            Some(code)
                if (1..=128).contains(&code.len())
                    && code.bytes().all(allowed)
                    && !code.split('_').any(id) =>
            {
                code
            }
            Some(_) => "other_code",
        }
    }

    // The page is never proof that a record is absent. Its newest line may be
    // unfinished, and the service may not have written a record or a drop yet.
    let (log, log_state) = match airk_host::service_logs::recent(&service.control, 32) {
        Ok(mut page) => {
            page.records
                .retain(|record| u128::from(record.observed_unix_ms) >= since_unix_ms);
            let dropped = page
                .records
                .iter()
                .filter(|record| record.kind == LogKind::RecordsDropped)
                .fold(0_u64, |sum, record| sum.saturating_add(record.count));
            let state = format!(
                "may miss records (truncated {}, malformed {}, reported dropped {dropped})",
                page.tail_truncated, page.malformed_records
            );
            (page.records, state)
        }
        Err(_) => (Vec::new(), "log_unavailable".into()),
    };
    let setup: Vec<&str> = log
        .iter()
        .filter_map(|record| record.code.as_deref())
        .filter(|code| code.starts_with("scoped_connect_"))
        .map(|code| log_code(Some(code)))
        .collect();
    let ask = || -> Result<ControlResponse> {
        // The preview has already named the folder that changes.
        let index_id = serde_json::from_value(preview["preview"]["operation"]["id"].clone())?;
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(airk_ipc::control::request_once_before(
                &service.control,
                ControlMethod::CatalogPolicyStatus { index_id },
                env!("CARGO_PKG_VERSION"),
                None,
                tokio::time::Instant::now() + Duration::from_secs(2),
            ))
    };
    let closed =
        |code: &str| code.len() <= 64 && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    let mut changing = None;
    let policy = match ask() {
        Ok(ControlResponse::CatalogPolicyStatus {
            snapshot: Some(snapshot),
            job: Some(job),
            ..
        }) => {
            changing = Some(snapshot.policy.owner_binding);
            let outcome = match &job.outcome {
                None => "none",
                Some(JobOutcome::Succeeded { .. }) => "succeeded",
                Some(JobOutcome::Canceled) => "canceled",
                Some(JobOutcome::Failed { code }) if closed(code) => code.as_str(),
                Some(JobOutcome::Failed { .. }) => "failed_other",
            };
            let applied = snapshot.application.is_some();
            format!("job {:?}, outcome {outcome}, applied {applied}", job.state)
        }
        Ok(ControlResponse::CatalogPolicyStatus { .. }) => "no saved policy".into(),
        Ok(_) => "status refused".into(),
        Err(_) => "no answer".into(),
    };
    let workers: Vec<String> = log
        .iter()
        .filter(|record| {
            matches!(
                record.kind,
                LogKind::WorkerFailed
                    | LogKind::WorkerStopped
                    | LogKind::JobFailed
                    | LogKind::MetadataUnavailable
            )
        })
        .map(|record| {
            let folder = match (record.project, changing) {
                (None, _) => "no",
                (Some(_), None) => "unknown",
                (Some(project), Some(changing)) if project == changing => "changing",
                (Some(_), Some(_)) => "other",
            };
            let code = log_code(record.code.as_deref());
            let after = u128::from(record.observed_unix_ms) - since_unix_ms;
            format!("{:?} {code}, {folder} folder, {after} ms", record.kind)
        })
        .collect();
    format!("setup codes {setup:?}; policy: {policy}; log {log_state}; worker events {workers:?}")
}

#[test]
fn a_policy_being_applied_is_a_named_owner_gap_and_a_plain_agent_gap() -> Result<()> {
    use airk_core::{
        service::{ControlMethod, ControlResponse},
        usage::ClientFamily,
    };

    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let changing = tempfile::tempdir()?;
    let changing_data = tempfile::tempdir()?;
    fs::create_dir(root.path().join("open"))?;
    fs::write(root.path().join("open/harbor.md"), "# Harbor tide table\n")?;
    fs::create_dir(changing.path().join("blocked"))?;
    fs::write(
        changing.path().join("blocked/tides.md"),
        "# Harbor details\n",
    )?;
    let service = common::Service::reviewed(root.path(), data.path(), "harbor");
    service.additional_project(changing.path(), changing_data.path(), "tides")?;
    let allowed = service.folder();
    let other = "Owned additional tides";
    let group = "Reading fixture";
    service.review(&["folder", "edit", other, "--mcp", "on"], Some(other))?;
    service.review(
        &[
            "group", "create", group, "--member", &allowed, "--member", other,
        ],
        None,
    )?;
    service.run(&["index", "refresh", "--in", group, "--wait"])?;

    let edit = ["folder", "edit", other, "--exclude", "blocked/"];
    let preview = previewed_edit(&service, &edit)?;
    let request = preview["request_id"]
        .as_str()
        .context("exclusion preview key")?;
    let held = hold_storage(changing_data.path())?;
    let locked = Instant::now();
    let locked_unix_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    service.run(&[&edit[..], &["--apply", request, "--confirm", other]].concat())?;
    let applied = locked.elapsed();

    let search = service
        .cli()
        .args(["search", "harbor", "--in", group])
        .output()?;
    let answered = locked.elapsed();
    eprintln!("first group search: applied {applied:?}, answered {answered:?} after the lock");
    if !search.status.success() {
        let evidence = refused_search_evidence(&service, locked_unix_ms, &preview);
        eprintln!("first group search refused: {evidence}");
    }
    assert!(search.status.success(), "{search:?}");
    let text = String::from_utf8(search.stdout)?;
    assert!(
        text.contains(other)
            && text.contains("AIRK is applying a change")
            && text.contains("harbor.md"),
        "{text}"
    );
    let status = service
        .cli()
        .args(["index", "status", "--in", group])
        .output()?;
    let answered = locked.elapsed();
    eprintln!("owner group status: answered {answered:?} after the lock");
    assert!(status.status.success(), "{status:?}");
    let text = String::from_utf8(status.stdout)?;
    assert!(
        text.contains(other) && text.contains("AIRK is applying a change"),
        "{text}"
    );
    let tree = service
        .cli()
        .args(["folder", "tree", "--in", group])
        .output()?;
    let answered = locked.elapsed();
    eprintln!("owner group tree: answered {answered:?} after the lock");
    assert!(tree.status.success(), "{tree:?}");
    let text = String::from_utf8(tree.stdout)?;
    assert!(
        text.contains(other) && text.contains("AIRK is applying a change") && text.contains("open"),
        "{text}"
    );

    let agent_search = |scope: &str| -> Result<Value> {
        let reply = service.request(ControlMethod::AgentTool {
            name: "search".into(),
            arguments: serde_json::from_value(json!({"query":"harbor"}))?,
            scope: Some(scope.into()),
            workspace: None,
            usage_client: ClientFamily::Unknown,
            read_attempt: common::registry::read_attempt(
                Instant::now() + airk_core::read_attempt::MAX_READ_BUDGET,
            )?,
        });
        match reply {
            ControlResponse::ToolResult { result } => Ok(result),
            _ => anyhow::bail!("agent did not receive a tool result"),
        }
    };
    // The start is printed first, so it survives a request that never answers.
    let started = locked.elapsed();
    eprintln!("first agent group search: started {started:?} after the lock");
    let result = agent_search(group);
    let finished = locked.elapsed();
    eprintln!("first agent group search: finished {finished:?} after the lock");
    if !matches!(&result, Ok(reply) if reply["isError"] == false) {
        let evidence = refused_search_evidence(&service, locked_unix_ms, &preview);
        eprintln!("first agent group search refused: {evidence}");
    }
    let result = result?;
    assert_eq!(result["isError"], false, "{result}");
    let answer = &result["structuredContent"];
    assert_eq!(
        answer["status"]["members"][0]["index_id"], allowed,
        "{answer}"
    );
    let gaps = answer["status"]["coverage_gaps"]
        .as_array()
        .context("agent coverage gaps")?;
    let gaps: Vec<_> = gaps
        .iter()
        .filter(|gap| gap["reason"] == "member_unavailable")
        .collect();
    assert_eq!(gaps.len(), 1, "{answer}");
    assert_eq!(
        gaps[0].as_object().unwrap().len(),
        2,
        "agent gap carried a reason: {gaps:?}"
    );
    let only_applying = agent_search(other)?;
    let missing = agent_search("Absent fixture folder")?;
    assert_eq!(only_applying, missing);
    assert_eq!(
        only_applying["structuredContent"]["error"]["code"],
        "scoped_read_unavailable"
    );
    drop(held);
    service.shutdown_reviewed()
}

/// A folder above the largest source limit that was never indexed, next to two
/// folders that are indexed at the same time. All are watched. The service stops
/// after the first scan has failed, and starts again. AIRK leaves out the subfolder
/// that is too much, nobody asks for it, and the status of every folder stays readable.
#[test]
#[ignore = "writes 4.3 GiB below the temporary folder and takes minutes"]
fn a_folder_above_four_gibibytes_is_adjusted_while_others_are_indexed() -> Result<()> {
    use airk_core::{
        index_freshness::FailureCode,
        service::{ControlMethod, ControlResponse},
    };
    use airk_store::service::registry::ServiceRegistry;
    use std::io::Write;
    let owner = tempfile::tempdir()?;
    let folder = |name: &str| -> Result<(std::path::PathBuf, std::path::PathBuf)> {
        let places = (
            owner.path().join(name),
            owner.path().join(format!("{name}-data")),
        );
        fs::create_dir_all(places.0.join("current"))?;
        fs::create_dir_all(&places.1)?;
        Ok(places)
    };
    let small = |place: &Path, files: usize| -> Result<()> {
        for number in 0..files {
            let line = format!("The harbor ledger number {number} records tides and copper.\n");
            fs::write(
                place.join(format!("current/ledger-{number}.txt")),
                line.repeat(100),
            )?;
        }
        Ok(())
    };
    let (large, large_data) = folder("large")?;
    let (second, second_data) = folder("second")?;
    let (third, third_data) = folder("third")?;
    small(&large, 40)?;
    small(&second, 3000)?;
    small(&third, 3000)?;
    fs::create_dir(large.join("archive"))?;
    let line = "An old tide table that nobody needs any more, kept for the archive.\n";
    let part = line.repeat(16 * 1024 * 1024 / line.len());
    for number in 0..275 {
        let mut file = fs::File::create(large.join(format!("archive/table-{number}.txt")))?;
        writeln!(file, "Tide table {number}.")?;
        file.write_all(part.as_bytes())?;
    }

    let service = common::Service::reviewed(&second, &second_data, "second");
    let registered = service.additional_project(&large, &large_data, "large")?;
    let third = service.additional_project(&third, &third_data, "third")?;
    let listed = service.ask(&["folder", "list"])?;
    let folders = (listed["folders"].as_array().context("folders")?.iter())
        .map(|folder| {
            let id = folder["index"]["id"].as_str().context("index ID")?;
            Ok((id.to_owned(), folder["index"]["backing"]["binding"].clone()))
        })
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(folders.len(), 3, "{listed}");
    let (large, _) = (folders.iter())
        .find(|(_, binding)| *binding == json!(registered.binding))
        .context("large folder")?;
    for registration in [&service.project, &registered, &third] {
        let method = ControlMethod::ConfigureWatch {
            project: registration.binding,
            enabled: true,
        };
        ensure!(matches!(
            service.request(method),
            ControlResponse::Watch { .. }
        ));
    }
    let scanning = Instant::now();
    loop {
        let until = Instant::now() + Duration::from_secs(5);
        let failed = ServiceRegistry::open_saved_before(&service.control, Some(until))
            .and_then(|registry| registry.source_freshness(registered.binding, 0, None))
            .ok()
            .and_then(|observed| observed.attempt?.failure);
        if failed == Some(FailureCode::SourceLimitExceeded) {
            break;
        }
        ensure!(
            scanning.elapsed() < Duration::from_secs(1200),
            "the first scan did not fail"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    eprintln!("first scan failed after {:?}", scanning.elapsed());
    service.with_stopped_owner(|_| {
        let registry = ServiceRegistry::open_saved(&service.control)?;
        let index = registry.catalog_index_for_binding(registered.binding)?;
        ensure!(
            index.context("large index")?.policy.is_none(),
            "the exclusion was made before the stop, so this run proves nothing"
        );
        Ok(())
    })?;

    // Ask for every folder all the time, once each, and keep the longest time
    // without an answer. A change of the folders may close reads for a moment.
    let started = Instant::now();
    let mut answered = vec![started; folders.len()];
    let mut longest = Duration::ZERO;
    let mut last = Value::Null;
    loop {
        let mut complete = 0;
        for (at, (id, _)) in folders.iter().enumerate() {
            match service.run(&["index", "status", "--in", id]) {
                Ok(shown) => {
                    longest = longest.max(answered[at].elapsed());
                    answered[at] = Instant::now();
                    let status = &shown["folders"][0]["index_status"];
                    let left_out = status["left_out_for_size"]["total"] == 1;
                    let files = if id == large { 40 } else { 3000 };
                    if status["files"] == files && (id != large || left_out) {
                        complete += 1;
                    }
                    if id == large {
                        last = shown;
                    }
                }
                Err(error) => eprintln!("{:?} {id}: {error:#}", started.elapsed()),
            }
            ensure!(
                answered[at].elapsed() < Duration::from_secs(15),
                "the status of {id} cannot be read"
            );
        }
        if complete == folders.len() {
            break;
        }
        ensure!(
            started.elapsed() < Duration::from_secs(1200),
            "not adjusted: {last}"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    eprintln!(
        "complete after {:?}, longest gap {longest:?}",
        started.elapsed()
    );
    let out = &last["folders"][0]["index_status"]["left_out_for_size"];
    assert_eq!(out["folders"][0]["path"], "archive", "{last}");
    let found = service.ask(&["search", "harbor ledger", "--in", large])?;
    ensure!(found.to_string().contains("current/ledger-"), "{found}");
    service.shutdown_reviewed()
}

/// Functional coverage of the headless workflow the CLI guide documents.
#[test]
fn headless_workflow_exercises_query_and_management_commands() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let source = owner.path().join("source");
    let data = owner.path().join("data");
    fs::create_dir_all(&source)?;
    fs::create_dir_all(&data)?;
    fs::write(
        source.join("notes.md"),
        "# Copper harbor\n\nThe copper harbor ledger records tides.\n\n## Requirements\n\nThe ledger must be retained.\n",
    )?;
    fs::write(
        source.join("lib.rs"),
        "use std::fmt;\n/// Copper ledger.\npub struct Ledger;\npub fn record_tide() -> usize { 1 }\nfn caller() { record_tide(); }\n",
    )?;
    let original_sources = ["notes.md", "lib.rs"]
        .into_iter()
        .map(|name| Ok((name, fs::read(source.join(name))?)))
        .collect::<Result<Vec<_>>>()?;
    let service = common::Service::reviewed(&source, &data, "demo");
    let folder = service.folder();
    let control_text = service.control.to_string_lossy().into_owned();
    let binding = service.project.binding.to_string();
    // Compatibility registration acknowledges the existing exact mapping; the
    // fixture already created its Index through the actual reviewed setup path.
    let registration = |arguments: &[&str]| -> Result<Value> {
        decode_cli_json(arguments, service.private_cli().args(arguments).output()?)
    };
    let prepared = registration(&["service", "prepare-registration"])?;
    assert_eq!(prepared["binding"], binding);
    registration(&["service", "register", "--runtime-dir", &control_text])?;
    let listed = service.ask(&["folder", "list"])?;
    ensure!(
        listed["folders"].as_array().map(Vec::len) == Some(1)
            && listed["folders"][0]["index"]["id"] == folder.as_str()
            && listed["folders"][0]["index"]["backing"]["binding"] == binding
            && listed["folders"][0]["index"]["backing"]["collection"] == "demo",
        "folder list printed {listed}"
    );
    // Submit one real CLI index request and observe its exact accepted job;
    // a read failure never authorizes replaying the mutation.
    let accepted = service.run(&["index", "refresh", "--in", &folder])?;
    let job = &accepted["folders"][0]["job"]["id"];
    let job_id = serde_json::from_value(job.clone())
        .with_context(|| format!("airk index refresh did not report its job ID: {accepted}"))?;
    assert_eq!(
        service.wait(job_id).state,
        airk_core::service::JobState::Succeeded
    );
    let shown = service.ask(&["job", "show", job.as_str().context("job ID text")?])?;
    assert_eq!(shown["job"]["id"], *job);
    assert_eq!(shown["job"]["state"], "succeeded", "{shown}");
    service.settle_reviewed_index(Instant::now() + Duration::from_secs(90))?;
    let search = || service.ask(&["search", "copper harbor", "--in", &folder]);
    let found = search()?;
    ensure!(
        found.to_string().contains("notes.md"),
        "indexed citation missing: {found}"
    );
    // Lines select code. A document is read by its own locations.
    let read = service.ask(&["read", "lib.rs", "--lines", "3:4", "--in", &folder])?;
    assert_eq!(read["lines"], json!({"start":3,"end":4}), "{read}");
    ensure!(
        read["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("pub struct Ledger;\npub fn record_tide")),
        "indexed lines missing: {read}"
    );
    let read = service.ask(&[
        "read",
        "notes.md",
        "--phrase",
        "copper harbor",
        "--in",
        &folder,
    ])?;
    ensure!(
        read.to_string().contains("copper harbor ledger"),
        "indexed passage missing: {read}"
    );
    let outline = service.ask(&["read", "lib.rs", "--outline", "--in", &folder])?;
    let entries = outline["entries"].as_array().context("outline entries")?;
    assert!(
        entries.iter().any(|entry| entry["name"] == "Ledger"),
        "{outline}"
    );
    assert!(
        entries.iter().any(|entry| entry["name"] == "record_tide"),
        "{outline}"
    );
    let found = service.ask(&["search", "Ledger", "--kind", "definition", "--in", &folder])?;
    assert_eq!(found["results"][0]["path"], "lib.rs", "{found}");
    let overview = service.ask(&["overview", "--in", &folder])?;
    assert_eq!(overview["members"][0]["index_id"], folder, "{overview}");
    let status = service.ask(&["index", "status", "--in", &folder])?;
    assert_eq!(status["folders"][0]["index_id"], folder.as_str());
    ensure!(
        status["folders"][0]["index_status"]["schema"] == "airk.index.status/3",
        "{status}"
    );
    for action in ["pause", "resume"] {
        let changed = service.run(&["index", action, "--in", &folder])?;
        assert_eq!(changed["folders"][0]["index_id"], folder.as_str());
        let airk_core::service::ControlResponse::Progress { project_paused, .. } =
            service.request(airk_core::service::ControlMethod::Progress {
                project: service.project.binding,
            })
        else {
            anyhow::bail!("progress unavailable after index {action}");
        };
        assert_eq!(project_paused, Some(action == "pause"));
    }
    for (mode, enabled) in [("on", true), ("off", false)] {
        let mut watch = service.cli();
        watch.args(["index", "watch", mode, "--in", &folder, "--json"]);
        let output =
            common::read_retry::once_until(&watch, Instant::now() + Duration::from_secs(60))
                .with_context(|| format!("airk index watch {mode}"))?;
        // Exit 6 is an unknown outcome, which the native observation below
        // settles. Any other refusal is a failure.
        ensure!(
            output.status.success() || output.status.code() == Some(6),
            "airk index watch {mode}: {output:?}"
        );
        // Read the original project's state after an uncertain write. Wait
        // for enabled watch reconciliation before sending the disable.
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            let airk_core::service::ControlResponse::Watch {
                project,
                observation,
            } = service.metadata(
                airk_core::service::ControlMethod::Watch {
                    project: service.project.binding,
                },
                until,
            )
            else {
                anyhow::bail!(
                    "airk index watch status: observation unavailable after setting {mode}"
                );
            };
            assert_eq!(project, service.project.binding);
            if observation.enabled == enabled
                && (!enabled || observation.completed_revision == observation.requested_revision)
            {
                break;
            }
            ensure!(
                Instant::now() + Duration::from_millis(50) < until,
                "watch {mode} did not settle: {observation:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    service.ask(&["service", "logs", "--limit", "4"])?;
    // Durable client requests: prepare saves without submitting; list, forget and retry act on it.
    let requests = ["service", "requests", "--runtime-dir", &control_text];
    let request = |args: &[&str]| ctl_json_ok(&[&requests[..], args].concat());
    let list = || request(&["list"]);
    let prepare = || {
        request(&[
            "prepare",
            "--service-project",
            &binding,
            "--kind",
            "inspect",
        ])
    };
    let saved = prepare()?;
    let nonce = saved["prepared"]
        .as_str()
        .context("airk service requests prepare omitted its nonce")?
        .to_owned();
    ensure!(saved["submitted"] == false, "{saved}");
    ensure!(list()?.to_string().contains(&nonce));
    request(&["forget", &nonce])?;
    ensure!(!list()?.to_string().contains(&nonce));
    let again = prepare()?;
    request(&[
        "retry",
        again["prepared"]
            .as_str()
            .context("airk service requests prepare omitted the nonce for retry")?,
    ])?;
    service
        .settle_reviewed_index(Instant::now() + Duration::from_secs(90))
        .context("observing indexing after airk service requests retry")?;
    // An unregister configuration cannot bypass the current catalog's source
    // review and fence.
    let refused = service
        .try_configure(&json!({"operation":"unregister"}))
        .expect_err("an unregister configuration bypassed the catalog review");
    ensure!(
        format!("{refused:#}").contains("source_change_review_required"),
        "unregister did not preserve catalog review: {refused:#}"
    );
    let retained = search()?;
    ensure!(
        retained.to_string().contains("notes.md"),
        "refused unregister lost publication: {retained}"
    );
    // Native IPC uses the exact SourceMutationDraft and validated fenced
    // receipt, with one CatalogApply. CLI stream qualification is separate.
    service
        .retire_index()
        .context("reviewed native Index retirement")?;
    // The old scope no longer admits a reader, and the refusal carries no
    // evidence.
    let output = service
        .cli()
        .args(["search", "copper harbor", "--in", &folder, "--json"])
        .output()?;
    let (exit, error, partial) = common::ctl::error(&output)?;
    assert_eq!(exit, 1, "{error}");
    assert_eq!(error["code"], "scope_name_unknown", "{error}");
    assert_eq!(error["retryable"], false, "{error}");
    ensure!(
        partial.is_null(),
        "a retired folder still returned evidence: {partial}"
    );
    for (name, bytes) in original_sources {
        assert_eq!(
            fs::read(source.join(name))?,
            bytes,
            "retirement changed source {name}"
        );
    }
    service.shutdown_reviewed()?;
    Ok(())
}

const EXPORTER: &str = r#"use serde::Serialize;

#[derive(Serialize)]
pub struct Row {
    /// Defined at Payments.xlsx cell Payouts!D18.
    pub settlement_date: String,
}

pub fn export(out: &mut csv::Writer<Vec<u8>>, day: &str) {
    let row = Row { settlement_date: day.to_string() };
    out.serialize(row);
}
"#;
const EXPORTER_TEST: &str = r#"import pathlib

SOURCE = (pathlib.Path(__file__).resolve().parents[1] / "src" / "lib.rs").read_text()


def test_the_field_is_exported():
    assert "pub settlement_date: String" in SOURCE
"#;
const IMPORTER: &str = r#"import csv


def load(path):
    for row in csv.DictReader(open(path)):
        yield row["settlement_date"]
"#;

/// The Payments journey as a person runs it: map a field, read what a row
/// cites, verify it after the file changed, moved and vanished, look at an
/// outline, and ask the same in a batch and after a refresh.
#[test]
fn a_change_is_mapped_read_and_verified_from_the_command_line() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let source = owner.path().join("source");
    let data = owner.path().join("data");
    fs::create_dir_all(&data)?;
    for (path, text) in [
        (
            "exporter/Cargo.toml",
            "[package]\nname = \"exporter\"\nversion = \"1.0.0\"\n",
        ),
        ("exporter/src/lib.rs", EXPORTER),
        ("exporter/tests/test_export.py", EXPORTER_TEST),
        (
            "importer/pyproject.toml",
            "[project]\nname = \"importer\"\nversion = \"1.0.0\"\n",
        ),
        ("importer/load.py", IMPORTER),
        ("notes.md", "# Payouts\n\ntext\n\n## Dates\n\ntext\n"),
        ("empty.py", "# nothing is defined here\n"),
    ] {
        let path = source.join(path);
        fs::create_dir_all(path.parent().context("a parent")?)?;
        fs::write(path, text)?;
    }
    fs::write(
        source.join("Payments.xlsx"),
        include_bytes!("../../../fixtures/workbench-v2/workspace/payments/Payments.xlsx"),
    )?;
    let service = common::Service::reviewed(&source, &data, "payments");
    let folder = service.folder();
    service.run(&["index", "refresh", "--in", &folder, "--wait"])?;
    let map = ["map", "Row.settlement_date", "--in", &folder];
    let whole = service.ask(&[&map[..], &["--limit", "32"]].concat())?;
    // The writer's cell, its line, the assertion and the possible reader.
    let line = |path: &str, line: u32| json!([path, {"Lines": {"start": line, "end": line}}]);
    let rows: Vec<Value> = (whole["relationships"].as_array().context("rows")?.iter())
        .map(|row| {
            let cited = &row["citations"][0];
            json!([
                row["role"],
                row["support"],
                row["basis"],
                [cited["at"]["path"], cited["location"]]
            ])
        })
        .collect();
    let cell = json!(["Payments.xlsx", {"WorksheetRow": {"sheet": "Payouts", "row": 18}}]);
    assert_eq!(
        rows,
        [
            json!([
                "edit_site",
                "definition",
                "observed",
                line("exporter/src/lib.rs", 6)
            ]),
            json!(["requirement", "documented_definition", "documented", cell]),
            json!([
                "test",
                "source_check",
                "observed",
                line("exporter/tests/test_export.py", 7)
            ]),
            json!([
                "possible_consumer",
                "shared_field",
                "inferred",
                line("importer/load.py", 6)
            ]),
            json!([
                "edit_site",
                "assignment",
                "observed",
                line("exporter/src/lib.rs", 10)
            ]),
            json!([
                "compatibility",
                "missing",
                "unknown",
                line("exporter/src/lib.rs", 10)
            ]),
        ],
        "{whole}"
    );
    assert_eq!(whole["total"], json!({"kind": "exact", "count": 6}));
    assert_eq!(whole["relationships"][1]["citations"][0]["cells"], "D18");
    assert_eq!(
        whole["verification"].as_array().map(Vec::len),
        Some(4),
        "each cited file once: {whole}"
    );
    ensure!(
        (whole["verification"].as_array().into_iter().flatten())
            .all(|file| file["check"] == "matched"),
        "{whole}"
    );

    // A reference reopens the cited cell, and a verification finds it as it was.
    let reference = |row: usize| -> Result<String> {
        Ok(whole["relationships"][row]["ref"]
            .as_str()
            .context("a reference")?
            .to_owned())
    };
    let (cell, reader) = (reference(1)?, reference(3)?);
    let passage = service.ask(&["read", "--ref", &cell, "--in", &folder])?;
    assert_eq!(passage["locations"][0]["cell"], "D18", "{passage}");
    let judge = |token: &str| -> Result<Value> {
        service.ask(&["verify", token, "--strict", "--in", &folder])
    };
    assert_eq!(judge(&cell)?["outcome"], "matched");
    assert_eq!(judge(&reader)?["outcome"], "matched");

    // The same question in a batch has the same answer.
    let requests = format!(
        "{}\n{}\n{}\n",
        json!({"id": "map", "command": "map",
            "args": {"target": "Row.settlement_date", "limit": 32}}),
        json!({"id": "cell", "command": "read", "args": {"ref": cell}}),
        json!({"id": "judge", "command": "verify", "args": {"citation": reader}}),
    );
    let batch = service
        .cli()
        .args(["batch", "--input", "-", "--in", &folder])
        .input(requests)
        .output()?;
    ensure!(batch.status.success(), "{batch:?}");
    let answers: Vec<Value> = String::from_utf8(batch.stdout)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    // Each delivery can observe a different freshness state for the same evidence.
    let evidence = |mut data: Value| {
        if let Some(fields) = data.as_object_mut() {
            fields.remove("folders");
            fields.remove("index_freshness");
        }
        data
    };
    for (answer, single) in answers
        .iter()
        .zip([whole.clone(), passage.clone(), judge(&reader)?])
    {
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(evidence(answer["data"].clone()), evidence(single));
    }
    assert_eq!(answers.len(), 3);

    // Outlines of a document with nested headings and of a file with none.
    let outline = |path: &str| service.ask(&["read", path, "--outline", "--in", &folder]);
    let notes = outline("notes.md")?;
    let headings: Vec<_> = (notes["entries"].as_array().context("entries")?.iter())
        .map(|entry| (entry["level"].clone(), entry["name"].clone()))
        .collect();
    assert_eq!(
        headings,
        [(json!(0), json!("Payouts")), (json!(1), json!("Dates"))],
        "{notes}"
    );
    assert_eq!(outline("empty.py")?["entries"], json!([]));

    // Page two of a map ends when the folder is indexed again.
    let first = service.ask(&[&map[..], &["--limit", "2"]].concat())?;
    let token = first["continuation"].as_str().context("a second page")?;
    let next = [&map[..], &["--limit", "2", "--continue", token]].concat();
    let second = service.ask(&next)?;
    assert_eq!(second["relationships"][0], whole["relationships"][2]);
    // The reader moves, and the refresh that the map asks for finds it.
    fs::create_dir_all(source.join("legacy"))?;
    fs::rename(
        source.join("importer/load.py"),
        source.join("legacy/load.py"),
    )?;
    // A read that refreshes is no plain read, so it runs once.
    let refreshed = service.run(&[&map[..], &["--limit", "32", "--refresh"]].concat())?;
    ensure!(
        refreshed.to_string().contains("legacy/load.py")
            && !refreshed.to_string().contains("importer/load.py"),
        "{refreshed}"
    );
    let stale = service.cli().args(&next).arg("--json").output()?;
    let (exit, error, _) = common::ctl::error(&stale)?;
    assert_eq!((exit, &error["code"]), (1, &json!("stale_continuation")));

    // Moved, changed, missing: each is an answer, and `--strict` fails it.
    let outcome =
        |token: &str| -> Result<Value> { service.ask(&["verify", token, "--in", &folder]) };
    let moved = outcome(&reader)?;
    assert_eq!(moved["outcome"], "moved", "{moved}");
    assert_eq!(moved["moved_to"]["path"], "legacy/load.py");
    fs::write(
        source.join("importer/load.py"),
        "def load(path):\n    pass\n",
    )?;
    // Another file now has the old place. Until it is indexed, nobody has
    // decided that it may be read, so its content is not judged.
    assert_eq!(outcome(&reader)?["outcome"], "unchecked");
    service.run(&["index", "refresh", "--in", &folder, "--wait"])?;
    assert_eq!(outcome(&reader)?["outcome"], "changed");
    fs::remove_file(source.join("importer/load.py"))?;
    fs::remove_file(source.join("legacy/load.py"))?;
    service.run(&["index", "refresh", "--in", &folder, "--wait"])?;
    let gone = service
        .cli()
        .args(["verify", &reader, "--strict", "--in", &folder, "--json"])
        .output()?;
    let (exit, error, data) = common::ctl::error(&gone)?;
    assert_eq!((exit, &error["code"]), (1, &json!("strict_unmet")));
    assert_eq!(data["outcome"], "missing", "{data}");
    service.shutdown_reviewed()
}
