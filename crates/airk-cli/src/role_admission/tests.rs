// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::ffi::OsString;

const NOW: u64 = 1_800_000_000_000;

fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

fn nonce() -> Incarnation {
    Incarnation::from_bytes([0x1a; 16])
}

fn private_root() -> Result<(tempfile::TempDir, PathBuf)> {
    let owner = tempfile::tempdir()?;
    let root = owner.path().join("control");
    crate::local_ipc::prepare_root(&root)?;
    crate::local_ipc::prepare_root(&root.join("start"))?;
    Ok((owner, root))
}

fn write_request(root: &Path, body: &str) -> Result<PathBuf> {
    let path = start_request_path(root, nonce());
    std::fs::write(&path, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(path)
}

fn request(mode: &str, created: u64, expires: u64) -> String {
    format!(
        "{{\"schema\":\"airk-start-request/1\",\"nonce\":\"{}\",\"mode\":\"{mode}\",\"created_unix_ms\":{created},\"expires_unix_ms\":{expires}}}\n",
        nonce()
    )
}

fn refusal(result: Result<RoleRequest>) -> String {
    result.unwrap_err().to_string()
}

#[test]
fn ordinary_arguments_select_no_role() {
    assert!(parse(&args(&["airk"])).is_none());
    assert!(parse(&args(&["airk", "serve", "--runtime-dir", "x"])).is_none());
    assert!(parse(&args(&["airk", "__airk_role_x"])).is_none());
}

#[test]
fn bare_unknown_and_pending_roles_are_refused() {
    assert!(
        refusal(parse(&args(&["airk", SELECTOR])).unwrap()).starts_with("role_admission_refused")
    );
    assert!(
        refusal(parse(&args(&["airk", SELECTOR, "shell"])).unwrap())
            .starts_with("role_admission_refused")
    );
    assert_eq!(
        refusal(parse(&args(&["airk", SELECTOR, "pdf-child"])).unwrap()),
        "role_not_available: pdf-child"
    );
}

#[test]
fn runtime_build_observation_accepts_only_the_fixed_selector() {
    assert_eq!(
        parse(&args(&["airksvc", SELECTOR, "observe-runtime-build"]))
            .unwrap()
            .unwrap(),
        RoleRequest::ObserveRuntimeBuild
    );
    assert!(
        parse(&args(&[
            "airksvc",
            SELECTOR,
            "observe-runtime-build",
            "extra"
        ]))
        .unwrap()
        .is_err()
    );
}

#[test]
fn service_detached_requires_its_authority_arguments() {
    let root = std::env::temp_dir().join("airk-role-fixture");
    let root = root.to_str().unwrap();
    let nonce = nonce().to_string();
    for invalid in [
        vec!["airk", SELECTOR, "service-detached"],
        vec!["airk", SELECTOR, "service-detached", "--runtime-dir", root],
        vec![
            "airk",
            SELECTOR,
            "service-detached",
            "--start-request",
            &nonce,
        ],
        vec![
            "airk",
            SELECTOR,
            "service-detached",
            "--runtime-dir",
            "relative",
            "--start-request",
            &nonce,
        ],
        vec![
            "airk",
            SELECTOR,
            "service-detached",
            "--runtime-dir",
            root,
            "--start-request",
            "ABC",
        ],
        vec![
            "airk",
            SELECTOR,
            "service-detached",
            "--runtime-dir",
            root,
            "--runtime-dir",
            root,
        ],
        vec![
            "airk",
            SELECTOR,
            "service-detached",
            "--runtime-dir",
            root,
            "--start-request",
            &nonce,
            "--extra",
            "1",
        ],
        vec!["airk", SELECTOR, "service-detached", "--runtime-dir"],
    ] {
        let message = refusal(parse(&args(&invalid)).unwrap());
        assert!(
            message.starts_with("role_admission_refused"),
            "{invalid:?}: {message}"
        );
    }
    assert_eq!(
        parse(&args(&[
            "airk",
            SELECTOR,
            "service-detached",
            "--runtime-dir",
            root,
            "--start-request",
            &nonce
        ]))
        .unwrap()
        .unwrap(),
        RoleRequest::ServiceDetached {
            runtime_dir: PathBuf::from(root),
            nonce: nonce.parse().unwrap()
        }
    );
}

#[test]
fn extracted_service_preserves_detached_authority_without_setup_arguments() {
    let root = std::env::temp_dir().join("ordinary-control");
    let root = root.to_str().unwrap();
    let nonce_text = nonce().to_string();
    let line = [
        "airksvc",
        SELECTOR,
        "service-detached",
        "--runtime-dir",
        root,
        "--start-request",
        &nonce_text,
        "--portable",
    ];
    assert_eq!(
        parse(&args(&line)).unwrap().unwrap(),
        RoleRequest::ExtractedService {
            runtime_dir: PathBuf::from(root),
            nonce: nonce(),
        }
    );
    for tail in [
        ["--portable", "--portable"],
        ["--program", root],
        ["--fixture-i4-root", root],
    ] {
        let mut extra = line.to_vec();
        extra.extend(tail);
        assert!(parse(&args(&extra)).unwrap().is_err());
    }
}

#[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
#[test]
fn production_private_roles_refuse_portable_fixture_selector() {
    let root = if cfg!(windows) {
        "C:/private-i4"
    } else {
        "/private-i4"
    };
    let nonce = nonce().to_string();
    for arguments in [
        vec![
            "airksvc",
            SELECTOR,
            "setup",
            "--operation",
            root,
            "--fixture-i4-root",
            root,
        ],
        vec![
            "airksvc",
            SELECTOR,
            "service-detached",
            "--runtime-dir",
            root,
            "--start-request",
            &nonce,
            "--fixture-i4-root",
            root,
        ],
    ] {
        assert!(refusal(parse(&args(&arguments)).unwrap()).contains("unexpected role argument"));
    }
}

#[test]
fn a_valid_request_is_consumed_once_with_its_mode() -> Result<()> {
    let (_owner, root) = private_root()?;
    let path = write_request(&root, &request("explicit", NOW, NOW + 30_000))?;
    assert_eq!(
        consume_start_request(&root, nonce(), NOW + 1)?,
        StartMode::Explicit
    );
    assert!(!path.exists());
    let replay = consume_start_request(&root, nonce(), NOW + 2)
        .unwrap_err()
        .to_string();
    assert!(replay.contains("already consumed"), "{replay}");
    write_request(&root, &request("automatic", NOW, NOW + 30_000))?;
    assert_eq!(
        consume_start_request(&root, nonce(), NOW)?,
        StartMode::Automatic
    );
    Ok(())
}

#[test]
fn an_invalid_request_is_refused_and_still_consumed() -> Result<()> {
    let (_owner, root) = private_root()?;
    for (body, now, code) in [
        (
            request("explicit", NOW, NOW + 30_000),
            NOW + 30_000,
            "start_request_expired",
        ),
        (
            request("explicit", NOW, NOW + 30_001),
            NOW + 1,
            "start_request_lifetime_too_long",
        ),
        (
            request("forced", NOW, NOW + 30_000),
            NOW + 1,
            "install_file_malformed",
        ),
        (
            "x".repeat(MAX_START_REQUEST_BYTES + 1),
            NOW + 1,
            "install_file_oversize",
        ),
    ] {
        let path = write_request(&root, &body)?;
        let message = consume_start_request(&root, nonce(), now)
            .unwrap_err()
            .to_string();
        assert_eq!(message, format!("role_admission_refused: {code}"));
        assert!(!path.exists());
        assert!(!path.with_extension("json.consumed").exists());
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_request_readable_by_others_is_refused() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let (_owner, root) = private_root()?;
    let path = write_request(&root, &request("explicit", NOW, NOW + 30_000))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    let message = consume_start_request(&root, nonce(), NOW + 1)
        .unwrap_err()
        .to_string();
    assert!(message.contains("not owner-private"), "{message}");
    assert!(!path.exists());
    Ok(())
}

#[test]
fn listed_roles_match_the_reviewed_table() {
    let table: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/split/i4/role_admission.json"
    ))
    .unwrap();
    let names: Vec<&str> = table["roles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|role| role["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ROLES);
    for role in table["roles"].as_array().unwrap() {
        let name = role["name"].as_str().unwrap();
        let outcome = parse(&args(&["airk", SELECTOR, name])).unwrap();
        match role["status"].as_str().unwrap() {
            "served" if name == "observe-runtime-build" => assert_eq!(
                parse(&args(&["airk", SELECTOR, name])).unwrap().unwrap(),
                RoleRequest::ObserveRuntimeBuild
            ),
            "served" if name == "service-login-current" => assert_eq!(
                outcome.expect("the reviewed fixed Mac login role has no syntax arguments"),
                RoleRequest::ServiceLoginCurrent,
                "host/I4/C10 authority is checked by the role executor, not invented syntax arguments"
            ),
            "served" => assert!(
                refusal(outcome).starts_with("role_admission_refused"),
                "{name}"
            ),
            "pending" => assert_eq!(refusal(outcome), format!("role_not_available: {name}")),
            other => panic!("unknown status {other}"),
        }
    }
}

#[test]
fn record_error_requires_an_absolute_root_and_an_operation() {
    let root = std::env::temp_dir().join("airk-role-fixture");
    let root = root.to_str().unwrap();
    for invalid in [
        vec!["airk", SELECTOR, "record-error"],
        vec!["airk", SELECTOR, "record-error", "--runtime-dir", root],
        vec!["airk", SELECTOR, "record-error", "--operation", "setup"],
        vec![
            "airk",
            SELECTOR,
            "record-error",
            "--runtime-dir",
            "relative",
            "--operation",
            "x",
        ],
        vec![
            "airk",
            SELECTOR,
            "record-error",
            "--runtime-dir",
            root,
            "--operation",
            "x",
            "--extra",
            "1",
        ],
    ] {
        let message = refusal(parse(&args(&invalid)).unwrap());
        assert!(
            message.starts_with("role_admission_refused"),
            "{invalid:?}: {message}"
        );
    }
    assert_eq!(
        parse(&args(&[
            "airk",
            SELECTOR,
            "record-error",
            "--runtime-dir",
            root,
            "--operation",
            "service_setup"
        ]))
        .unwrap()
        .unwrap(),
        RoleRequest::RecordError {
            runtime_dir: PathBuf::from(root),
            operation: "service_setup".into(),
        }
    );
}

#[test]
fn saved_service_state_takes_one_absolute_root_and_nothing_else() {
    let root = std::env::temp_dir().join("airk-role-fixture");
    let root = root.to_str().unwrap();
    let role = "saved-service-state";
    for invalid in [
        &["--runtime-dir"][..],
        &["--runtime-dir", "relative"],
        &["--operation", root],
        &["--runtime-dir", root, "--start"],
    ] {
        let message =
            refusal(parse(&args(&[&["airk", SELECTOR, role], invalid].concat())).unwrap());
        assert!(message.starts_with("role_admission_refused"), "{message}");
    }
    assert_eq!(
        parse(&args(&["airk", SELECTOR, role, "--runtime-dir", root]))
            .unwrap()
            .unwrap(),
        RoleRequest::SavedServiceState {
            runtime_dir: PathBuf::from(root),
        }
    );
}

#[test]
fn service_foreground_takes_an_absolute_root_and_a_bounded_idle_grace() {
    let root = if cfg!(windows) {
        r"C:\airk\control"
    } else {
        "/airk/control"
    };
    assert_eq!(
        parse(&args(&[
            "airk",
            SELECTOR,
            "service-foreground",
            "--runtime-dir",
            root
        ]))
        .unwrap()
        .unwrap(),
        RoleRequest::ServiceForeground {
            runtime_dir: PathBuf::from(root),
            idle_exit_seconds: None,
        }
    );
    assert_eq!(
        parse(&args(&[
            "airk",
            SELECTOR,
            "service-foreground",
            "--runtime-dir",
            root,
            "--idle-exit-seconds",
            "30"
        ]))
        .unwrap()
        .unwrap(),
        RoleRequest::ServiceForeground {
            runtime_dir: PathBuf::from(root),
            idle_exit_seconds: Some(30),
        }
    );
    for refused in [
        &["airk", SELECTOR, "service-foreground"][..],
        &[
            "airk",
            SELECTOR,
            "service-foreground",
            "--runtime-dir",
            "relative",
        ],
        &[
            "airk",
            SELECTOR,
            "service-foreground",
            "--runtime-dir",
            root,
            "--idle-exit-seconds",
            "0",
        ],
        &[
            "airk",
            SELECTOR,
            "service-foreground",
            "--runtime-dir",
            root,
            "--bogus",
            "x",
        ],
    ] {
        let error = parse(&args(refused)).unwrap().unwrap_err().to_string();
        assert!(
            error.starts_with("role_admission_refused"),
            "{refused:?}: {error}"
        );
    }
}

#[test]
fn setup_takes_an_absolute_operation_and_one_mode() {
    let operation = std::env::temp_dir()
        .join("airk-setup-fixture")
        .join("operation.json");
    let operation_text = operation.to_str().unwrap();
    for (extra, mode) in [
        (None, crate::setup_role::SetupMode::Complete),
        (Some("--plan"), crate::setup_role::SetupMode::Plan),
        (Some("--prepare"), crate::setup_role::SetupMode::Prepare),
    ] {
        let mut line = vec!["airk", SELECTOR, "setup", "--operation", operation_text];
        line.extend(extra);
        assert_eq!(
            parse(&args(&line)).unwrap().unwrap(),
            RoleRequest::Setup(crate::setup_role::SetupRequest {
                operation: operation.clone(),
                mode,
                wrapper_script: None,
                wrapper_silent: false,
                confirm_settings_reset: false,
                cli_alias: None,
                cli_alias_search_path: None,
                managed_placement: None,
                wait_until: None,
            })
        );
    }
    for line in [
        vec!["airk", SELECTOR, "setup"],
        vec!["airk", SELECTOR, "setup", "--operation", "operation.json"],
        vec!["airk", SELECTOR, "setup", "--operation"],
        vec![
            "airk",
            SELECTOR,
            "setup",
            "--operation",
            operation_text,
            "--plan",
            "--prepare",
        ],
        vec![
            "airk",
            SELECTOR,
            "setup",
            "--operation",
            operation_text,
            "--operation",
            operation_text,
        ],
        vec![
            "airk",
            SELECTOR,
            "setup",
            "--operation",
            operation_text,
            "--yes",
        ],
    ] {
        assert!(
            refusal(parse(&args(&line)).unwrap()).starts_with("role_admission_refused"),
            "{line:?}"
        );
    }
}

#[test]
fn removal_admission_and_inno_sealing_are_exclusive_private_setup_modes() {
    let operation = std::env::temp_dir()
        .join("fixture-Ã©-æ—¥æœ¬èªž-ðŸ™‚")
        .join("original-operation-request.json");
    let path = operation.to_str().unwrap();
    for (flag, expected) in [
        ("--seal-inno", crate::setup_role::SetupMode::SealInno),
        (
            "--retire-finished-setup",
            crate::setup_role::SetupMode::RetireFinishedSetup,
        ),
        (
            "--report-complete",
            crate::setup_role::SetupMode::Report { failed: false },
        ),
        (
            "--report-failure",
            crate::setup_role::SetupMode::Report { failed: true },
        ),
        (
            "--finish-inno-removal",
            crate::setup_role::SetupMode::FinishInnoRemoval,
        ),
        (
            "--retire-predecessor",
            crate::setup_role::SetupMode::RetirePredecessor,
        ),
        (
            "--admit-removal",
            crate::setup_role::SetupMode::AdmitRemoval,
        ),
    ] {
        let line = ["airk", SELECTOR, "setup", "--operation", path, flag];
        assert_eq!(
            parse(&args(&line)).unwrap().unwrap(),
            RoleRequest::Setup(crate::setup_role::SetupRequest {
                operation: operation.clone(),
                mode: expected,
                wrapper_script: None,
                wrapper_silent: false,
                confirm_settings_reset: false,
                cli_alias: None,
                cli_alias_search_path: None,
                managed_placement: None,
                wait_until: None,
            })
        );
        for second in [
            "--plan",
            "--prepare",
            "--seal-inno",
            "--admit-removal",
            "--finish-inno-removal",
        ] {
            let line = ["airk", SELECTOR, "setup", "--operation", path, flag, second];
            assert!(refusal(parse(&args(&line)).unwrap()).starts_with("role_admission_refused"));
        }
        assert!(
            refusal(
                parse(&args(&[
                    "airk",
                    SELECTOR,
                    "setup",
                    "--operation",
                    "relative.json",
                    flag
                ]))
                .unwrap()
            )
            .starts_with("role_admission_refused")
        );
    }
}

#[test]
fn service_login_takes_one_install_id() {
    let id = "0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d";
    assert_eq!(
        parse(&args(&[
            "airk",
            SELECTOR,
            "service-login",
            "--install-id",
            id
        ]))
        .unwrap()
        .unwrap(),
        RoleRequest::ServiceLogin {
            install_id: id.parse().unwrap()
        }
    );
    for line in [
        vec!["airk", SELECTOR, "service-login"],
        vec!["airk", SELECTOR, "service-login", "--install-id"],
        vec!["airk", SELECTOR, "service-login", "--install-id", "0D0D"],
        vec![
            "airk",
            SELECTOR,
            "service-login",
            "--install-id",
            id,
            "--install-id",
            id,
        ],
        vec!["airk", SELECTOR, "service-login", "--runtime-dir", "/x"],
    ] {
        assert!(
            refusal(parse(&args(&line)).unwrap()).starts_with("role_admission_refused"),
            "{line:?}"
        );
    }
}

#[test]
fn static_mac_login_has_no_embedded_per_install_identity() {
    assert_eq!(
        parse(&args(&["airk", SELECTOR, "service-login-current"]))
            .unwrap()
            .unwrap(),
        RoleRequest::ServiceLoginCurrent
    );
    assert!(
        parse(&args(&[
            "airk",
            SELECTOR,
            "service-login-current",
            "--install-id",
            "0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d"
        ]))
        .unwrap()
        .is_err()
    );
    assert!(
        parse(&args(&[
            "airk",
            SELECTOR,
            "service-login-control",
            "--action",
            "register"
        ]))
        .unwrap()
        .is_err()
    );
}

#[test]
fn recovery_fields_and_wrapper_lease_are_closed_exclusive_private_modes() {
    let operation = std::env::temp_dir().join("original-operation-request.json");
    let path = operation.to_str().unwrap();
    for (name, field) in [
        (
            "requested-by",
            crate::setup_role::RecoveryField::RequestedBy,
        ),
        (
            "placement-required",
            crate::setup_role::RecoveryField::PlacementRequired,
        ),
        (
            "completion-required",
            crate::setup_role::RecoveryField::CompletionRequired,
        ),
        (
            "wrapper-lock-handle",
            crate::setup_role::RecoveryField::WrapperLockHandle,
        ),
    ] {
        assert_eq!(
            parse(&args(&[
                "airk",
                SELECTOR,
                "setup",
                "--operation",
                path,
                "--recovery-field",
                name
            ]))
            .unwrap()
            .unwrap(),
            RoleRequest::Setup(crate::setup_role::SetupRequest {
                operation: operation.clone(),
                mode: crate::setup_role::SetupMode::RecoveryField(field),
                wrapper_script: None,
                wrapper_silent: false,
                confirm_settings_reset: false,
                cli_alias: None,
                cli_alias_search_path: None,
                managed_placement: None,
                wait_until: None,
            })
        );
    }
    for extra in [
        vec!["--recovery-field", "../../arbitrary"],
        vec!["--recovery-field", "program", "--prepare"],
        vec!["--wrapper-silent"],
        vec!["--wrapper-lease-script", "relative/script"],
    ] {
        let mut line = vec!["airk", SELECTOR, "setup", "--operation", path];
        line.extend(extra);
        assert!(parse(&args(&line)).unwrap().is_err());
    }
}

#[test]
fn setup_alias_selection_and_probe_preserve_explicit_inputs() {
    use crate::setup_role::{CliAliasSelection, SetupMode};
    let operation = std::env::temp_dir().join("alias-operation.json");
    let path = operation.to_str().unwrap();
    for (extra, mode, selection, search) in [
        (
            vec![
                "--prepare",
                "--cli-alias",
                "My_rk-2",
                "--cli-alias-search-path",
                "A;B",
            ],
            SetupMode::Prepare,
            CliAliasSelection::Named("My_rk-2".into()),
            Some("A;B"),
        ),
        (
            vec![
                "--prepare",
                "--auto-cli-alias",
                "--cli-alias-search-path",
                "",
            ],
            SetupMode::Prepare,
            CliAliasSelection::Auto,
            Some(""),
        ),
        (
            vec!["--prepare", "--no-cli-alias"],
            SetupMode::Prepare,
            CliAliasSelection::None,
            None,
        ),
        (
            vec![
                "--probe-cli-alias",
                "--cli-alias",
                "rk",
                "--cli-alias-search-path",
                "A:B",
            ],
            SetupMode::AliasProbe,
            CliAliasSelection::Named("rk".into()),
            Some("A:B"),
        ),
        (
            vec![
                "--auto-cli-alias",
                "--cli-alias-search-path",
                "A:B",
                "--probe-cli-alias",
            ],
            SetupMode::AliasProbe,
            CliAliasSelection::Auto,
            Some("A:B"),
        ),
    ] {
        let mut line = vec!["airk", SELECTOR, "setup", "--operation", path];
        line.extend(extra);
        assert_eq!(
            parse(&args(&line)).unwrap().unwrap(),
            RoleRequest::Setup(crate::setup_role::SetupRequest {
                operation: operation.clone(),
                mode,
                wrapper_script: None,
                wrapper_silent: false,
                confirm_settings_reset: false,
                cli_alias: Some(selection),
                cli_alias_search_path: search.map(str::to_owned),
                managed_placement: None,
                wait_until: None,
            })
        );
    }
}

#[test]
fn setup_alias_flags_refuse_ambiguous_missing_and_recovery_overrides() {
    let operation = std::env::temp_dir().join("alias-operation.json");
    let path = operation.to_str().unwrap();
    let long_path = "x".repeat(32769);
    let long_name = "a".repeat(33);
    for extra in [
        vec!["--prepare", "--cli-alias"],
        vec!["--prepare", "--cli-alias", "rk"],
        vec!["--prepare", "--auto-cli-alias"],
        vec!["--prepare", "--cli-alias-search-path", "A"],
        vec![
            "--prepare",
            "--no-cli-alias",
            "--cli-alias-search-path",
            "A",
        ],
        vec!["--prepare", "--no-cli-alias", "--auto-cli-alias"],
        vec!["--prepare", "--no-cli-alias", "--no-cli-alias"],
        vec!["--prepare", "--auto-cli-alias", "--auto-cli-alias"],
        vec!["--prepare", "--cli-alias", "rk", "--cli-alias", "other"],
        vec![
            "--prepare",
            "--auto-cli-alias",
            "--cli-alias-search-path",
            "A",
            "--cli-alias-search-path",
            "B",
        ],
        vec!["--prepare", "--auto-cli-alias", "--cli-alias-search-path"],
        vec![
            "--prepare",
            "--auto-cli-alias",
            "--cli-alias-search-path",
            &long_path,
        ],
        vec![
            "--prepare",
            "--auto-cli-alias",
            "--cli-alias-search-path",
            "A\0B",
        ],
        vec!["--probe-cli-alias"],
        vec!["--probe-cli-alias", "--no-cli-alias"],
        vec!["--probe-cli-alias", "--prepare"],
        vec!["--probe-cli-alias", "--probe-cli-alias"],
        vec!["--no-cli-alias"],
        vec!["--plan", "--no-cli-alias"],
        vec!["--seal-inno", "--no-cli-alias"],
        vec!["--admit-removal", "--no-cli-alias"],
        vec!["--recovery-field", "requested-by", "--no-cli-alias"],
        vec![
            "--prepare",
            "--cli-alias",
            "",
            "--cli-alias-search-path",
            "",
        ],
        vec![
            "--prepare",
            "--cli-alias",
            "2rk",
            "--cli-alias-search-path",
            "",
        ],
        vec![
            "--prepare",
            "--cli-alias",
            "rk/name",
            "--cli-alias-search-path",
            "",
        ],
        vec![
            "--prepare",
            "--cli-alias",
            "Ã©",
            "--cli-alias-search-path",
            "",
        ],
        vec![
            "--prepare",
            "--cli-alias",
            &long_name,
            "--cli-alias-search-path",
            "",
        ],
    ] {
        let mut line = vec!["airk", SELECTOR, "setup", "--operation", path];
        line.extend(extra);
        assert!(
            refusal(parse(&args(&line)).unwrap()).starts_with("role_admission_refused"),
            "{line:?}"
        );
    }
}

#[test]
fn setup_wrapper_lease_carries_first_admission_alias_selection() {
    use crate::setup_role::{CliAliasSelection, SetupMode};
    let operation = std::env::temp_dir().join("alias-operation.json");
    let wrapper = std::env::temp_dir().join("install-wrapper.sh");
    for (extra, selection, search) in [
        (
            vec!["--cli-alias", "rk", "--cli-alias-search-path", "A:B"],
            CliAliasSelection::Named("rk".into()),
            Some("A:B"),
        ),
        (
            vec!["--auto-cli-alias", "--cli-alias-search-path", ""],
            CliAliasSelection::Auto,
            Some(""),
        ),
        (vec!["--no-cli-alias"], CliAliasSelection::None, None),
    ] {
        let mut line = vec![
            "airk",
            SELECTOR,
            "setup",
            "--operation",
            operation.to_str().unwrap(),
            "--wrapper-lease-script",
            wrapper.to_str().unwrap(),
            "--wrapper-silent",
        ];
        line.extend(extra);
        assert_eq!(
            parse(&args(&line)).unwrap().unwrap(),
            RoleRequest::Setup(crate::setup_role::SetupRequest {
                operation: operation.clone(),
                mode: SetupMode::WrapperLease,
                wrapper_script: Some(wrapper.clone()),
                wrapper_silent: true,
                confirm_settings_reset: false,
                cli_alias: Some(selection),
                cli_alias_search_path: search.map(str::to_owned),
                managed_placement: None,
                wait_until: None,
            })
        );
    }
}

#[test]
fn managed_wrapper_review_arguments_are_private_and_mode_bound() -> Result<()> {
    use crate::setup_role::{ManagedPlacement, SetupMode, Transition};
    let request = if cfg!(windows) {
        "C:/installer/operation.json"
    } else {
        "/installer/operation.json"
    };
    let base = if cfg!(windows) {
        "C:/selected base/翌日"
    } else {
        "/selected base/翌日"
    };
    let parse_setup = |extra: &[&str]| -> Result<_> {
        let mut invocation = vec!["airk", SELECTOR, "setup", "--operation", request];
        invocation.extend_from_slice(extra);
        parse(&args(&invocation)).context("setup role missing")?
    };
    let RoleRequest::Setup(request) = parse_setup(&[
        "--plan",
        "--managed-placement-review",
        "--review-program-explicit",
        "--review-data-base",
        base,
    ])?
    else {
        panic!("expected setup");
    };
    assert_eq!(request.mode, SetupMode::Plan);
    assert_eq!(
        request.managed_placement,
        Some(ManagedPlacement::Review {
            bases: [Some(PathBuf::from(base)), None, None, None],
            unchosen: [false; 4],
            program_explicit: true,
        })
    );

    let shown = |unchosen| {
        parse_setup(&[
            "--plan",
            "--managed-placement-review",
            "--review-data-base",
            base,
            "--review-state-base",
            base,
            "--review-cache-base",
            base,
            "--review-logs-base",
            base,
            "--review-unchosen-bases",
            unchosen,
        ])
    };
    let RoleRequest::Setup(request) = shown("cache,logs")? else {
        panic!("expected setup");
    };
    assert_eq!(
        request.managed_placement,
        Some(ManagedPlacement::Review {
            bases: std::array::from_fn(|_| Some(PathBuf::from(base))),
            unchosen: [false, false, true, true],
            program_explicit: false,
        })
    );
    for invalid in ["", "program", "data,data", "data,"] {
        assert!(shown(invalid).is_err(), "{invalid:?}");
    }

    let digest = "3c".repeat(32);
    let reviewed = [
        "--review-transition",
        "retain_trim",
        "--review-prior-record-sha256",
        &digest,
    ];
    let RoleRequest::Setup(confirmed) =
        parse_setup(&[&["--confirm-review"], &reviewed[..]].concat())?
    else {
        panic!("expected setup");
    };
    assert_eq!(confirmed.mode, SetupMode::ConfirmReview);
    assert!(matches!(
        confirmed.managed_placement,
        Some(ManagedPlacement::Initial(_))
    ));
    for mode in [
        "--report-complete",
        "--report-failure",
        "--seal-inno",
        "--retire-finished-setup",
    ] {
        assert!(parse_setup(&[&[mode], &reviewed[..]].concat()).is_err());
    }

    for invalid in [
        vec!["--confirm-review"],
        vec!["--managed-placement-review"],
        vec!["--plan", "--review-data-base", base],
        vec![
            "--plan",
            "--managed-placement-review",
            "--review-data-base",
            base,
            "--review-unchosen-bases",
            "state",
        ],
        vec![
            "--plan",
            "--managed-placement-review",
            "--review-data-base",
            "relative",
        ],
        vec![
            "--plan",
            "--managed-placement-review",
            "--review-data-base",
            base,
            "--review-data-base",
            base,
        ],
        vec![
            "--prepare",
            "--review-transition",
            "fresh",
            "--review-prior-record-sha256",
            "none",
        ],
        vec!["--prepare", "--initial-lease-handoff"],
        vec!["--prepare", "--wait-until"],
        vec!["--prepare", "--wait-until", "-1"],
        vec!["--plan", "--wait-until", "9000"],
        vec!["--recovery-field", "program", "--wait-until", "9000"],
        vec![
            "--initial-lease-handoff",
            "--recovery-field",
            "placement-required",
        ],
        vec!["--project-installed-locations", "--projection-dir", base],
    ] {
        assert!(
            parse_setup(&invalid).is_err(),
            "unexpected admission: {invalid:?}"
        );
    }

    let RoleRequest::Setup(request) = parse_setup(&[
        "--prepare",
        "--review-transition",
        "fresh",
        "--review-prior-record-sha256",
        "none",
        "--review-data-base",
        base,
        "--review-state-base",
        base,
        "--review-cache-base",
        base,
        "--review-logs-base",
        base,
        "--review-unchosen-bases",
        "data,state,cache,logs",
        "--wait-until",
        "9000",
    ])?
    else {
        panic!("expected setup");
    };
    assert_eq!(request.wait_until, Some(9000));
    let Some(ManagedPlacement::Initial(reviewed)) = request.managed_placement else {
        panic!("expected initial placement");
    };
    assert_eq!(reviewed.transition, Transition::Fresh);
    assert!(reviewed.prior_digest.is_none() && reviewed.operation_digest.is_none());
    assert_eq!(reviewed.unchosen, [true; 4]);
    assert_eq!(
        reviewed.bases,
        std::array::from_fn(|_| Some(PathBuf::from(base)))
    );
    Ok(())
}
