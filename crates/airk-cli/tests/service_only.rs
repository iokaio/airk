// SPDX-License-Identifier: Apache-2.0
//! `airk` is service-only (split plan §5.1, Phase 4). Every case runs a copy
//! of `airk` alone in an empty folder, so no sibling `airk` exists and no
//! installation, service or user state is touched.
use std::process::Command;

fn lone_airk() -> (tempfile::TempDir, std::path::PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let name = if cfg!(windows) {
        "airksvc.exe"
    } else {
        "airksvc"
    };
    let copy = folder.path().join(name);
    std::fs::copy(env!("CARGO_BIN_EXE_airksvc"), &copy).unwrap();
    (folder, copy)
}

#[test]
fn user_style_arguments_are_refused_and_name_airkctl() {
    let (_folder, airk) = lone_airk();
    for arguments in [
        &["status"][..],
        &["--help"],
        &["tools", "list"],
        &["serve", "--runtime-dir", "x"],
        &["mcp"],
        &["bridge", "--runtime-dir", "x"],
    ] {
        let output = Command::new(&airk).args(arguments).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("airksvc runs the AIRK service"),
            "{arguments:?}: {stderr}"
        );
        assert!(stderr.contains("airk --help"), "{arguments:?}: {stderr}");
        assert!(stderr.contains("unknown"), "{arguments:?}: {stderr}");
    }
}

#[test]
fn no_arguments_without_airkctl_reports_it_and_starts_nothing() {
    let (folder, airk) = lone_airk();
    let output = Command::new(&airk).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    // Historical selector: a lone temporary copy is neither the verified I4
    // image nor the explicit `debug` development layout. Native discovery may
    // observe this human's installed product; it must never borrow that CLI.
    let refusal = stderr.trim();
    assert!(output.stdout.is_empty());
    assert!(
        refusal
            == "This airk image is not the verified installed service. Run the airk executable named by the AIRK Service installation."
            || refusal
                == "AIRK Service is not installed for this image. Use the AIRK Service installer or start an extracted portable ZIP with rk."
            || refusal.starts_with("AIRK Service installation could not be verified ("),
        "{stderr}"
    );
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[test]
fn a_bare_private_role_selector_is_refused() {
    let (_folder, airk) = lone_airk();
    for arguments in [
        &["__airk_role"][..],
        &["__airk_role", "unknown"],
        &["__airk_role", "service-foreground"],
    ] {
        let output = Command::new(&airk).args(arguments).output().unwrap();
        assert!(!output.status.success(), "{arguments:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("role_admission_refused"),
            "{arguments:?}"
        );
    }
}

#[test]
fn service_long_help_names_the_actual_foreground_role() {
    let (_folder, service) = lone_airk();
    let help = Command::new(service)
        .args(["__airk_role", "setup-interim", "--help"])
        .output()
        .unwrap();
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(
        text.contains("airksvc __airk_role service-foreground --runtime-dir"),
        "{text}"
    );
    assert!(!text.contains("airk serve --runtime-dir"), "{text}");
}

#[test]
fn the_interim_selector_reaches_only_the_pre_split_operations() {
    let (_folder, airk) = lone_airk();
    // U93: runtime/setup/uninstall/host/service legacy remain behind it;
    // a command airk owns is not among them.
    let help = Command::new(&airk)
        .args(["__airk_role", "setup-interim", "--help"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&help.stdout);
    for kept in ["runtime", "setup", "uninstall", "host", "service"] {
        assert!(text.contains(kept), "{kept}: {text}");
    }
    let refused = Command::new(&airk)
        .args(["__airk_role", "setup-interim", "status"])
        .output()
        .unwrap();
    assert!(!refused.status.success());
}
