// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::install_record::{InstallPointer, InstallRecord};

const CASES: &str = include_str!("../../../../fixtures/split/i4/i4_records_2.json");

#[cfg(unix)]
#[test]
fn unix_uninstall_reports_the_native_process_failure() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let request = root.join("saved removal's operation.json");
    let receipt = root.join("receipt.json");
    let operation = operation(
        &verified(),
        Incarnation::from_bytes([0x21; 16]),
        Sha256Digest::from_bytes([0x22; 32]),
        1_800_000_000_000,
        IndexDeletion::Purge,
    );
    use std::os::unix::fs::PermissionsExt;
    let interrupted = root.join("interrupted-removal");
    std::fs::write(&interrupted, b"#!/bin/sh\nkill -KILL $$\n").unwrap();
    std::fs::set_permissions(&interrupted, std::fs::Permissions::from_mode(0o700)).unwrap();
    let wrapper = if cfg!(target_os = "macos") {
        "'./Install AIRK.command'"
    } else {
        "./install.sh"
    };
    let command = format!(
        "{wrapper} --resume '{}/saved removal'\\''s operation.json'",
        root.display()
    );
    for (image, status) in [
        (Path::new("/usr/bin/false"), "exit status: 1"),
        (interrupted.as_path(), "signal: 9"),
    ] {
        let started = spawn_setup(image, &request).unwrap();
        let result = started.finish(&operation, &request, &receipt).unwrap_err();
        assert!(result.message.contains(status), "{result:?}");
        assert!(
            result.message.contains("matching AIRK installer"),
            "{result:?}"
        );
        assert!(result.message.contains(&command), "{result:?}");
    }
}

#[cfg(unix)]
#[test]
fn unix_removal_confirms_the_receipt_without_running_cleanup() {
    use airk_core::install_record::{SETUP_RECEIPT_SCHEMA, SetupPhase, SetupReceipt, SetupStep};
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap().join("operation");
    airk_ipc::endpoint::prepare_root(&root).unwrap();
    let request = root.join("operation-request.json");
    let receipt = root.join("receipt.json");
    let trace = root.join("cleanup");
    let image = root.join("airk-setup");
    std::fs::write(
        &image,
        b"#!/bin/sh\ncase \"$5\" in\n --retire-finished-setup) test -r \"${4%/*}/receipt.json\" || exit 91; printf called > \"${4%/*}/cleanup\"; rm -- \"${4%/*}/receipt.json\" \"$0\"; exit 19;;\nesac\nexit 0\n",
    ).unwrap();
    std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o700)).unwrap();
    let operation = operation(
        &verified(),
        Incarnation::from_bytes([0x21; 16]),
        Sha256Digest::from_bytes([0x22; 32]),
        1_800_000_000_000,
        IndexDeletion::Purge,
    );

    let started = spawn_setup(&image, &request).unwrap();
    let error = started.finish(&operation, &request, &receipt).unwrap_err();
    assert!(
        error.message.contains("native uninstall receipt missing"),
        "{error:?}"
    );
    assert!(!trace.exists());
    let complete = SetupReceipt {
        schema: SETUP_RECEIPT_SCHEMA.into(),
        operation_id: operation.operation_id,
        operation_sha256: Sha256Digest::from_bytes(Sha256::digest(canonical(&operation)).into()),
        kind: operation.kind,
        expires_unix_ms: operation.expires_unix_ms,
        steps: vec![SetupStep {
            phase: SetupPhase::Complete,
            outcome: "closed".into(),
            detail: String::new(),
            at_unix_ms: operation.created_unix_ms,
        }],
        retired: vec![],
        leftovers: vec![],
        failure: None,
        closed: true,
    };
    airk_ipc::private_record::write_private(
        &root,
        "receipt.json",
        &canonical(&complete),
        16384,
        false,
    )
    .unwrap();
    let started = spawn_setup(&image, &request).unwrap();
    assert!(started.finish(&operation, &request, &receipt).is_ok());
    assert!(!trace.exists());
    assert!(receipt.exists());
    assert!(image.exists());
}

#[cfg(unix)]
#[test]
fn resume_accepts_the_retained_executable_mode_inside_private_custody() {
    use std::os::unix::fs::PermissionsExt;
    let mut fixture = tempfile::Builder::new();
    fixture.permissions(std::fs::Permissions::from_mode(0o700));
    let temp = if let Some(home) = std::env::var_os("AIRK_TEST_PRIVATE_HOME") {
        fixture.tempdir_in(home).unwrap()
    } else {
        fixture.tempdir().unwrap()
    };
    // The Mac test run places this private fixture beneath the console user's
    // home directory, with its default everyone-deny-delete ancestor ACL.
    let recovery = temp.path().canonicalize().unwrap();
    let image = recovery.join("airksvc");
    std::fs::write(&image, b"retained executable").unwrap();
    std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o755)).unwrap();
    custody::verify_retained_executable(&recovery, "airksvc").unwrap();
    std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o775)).unwrap();
    assert!(custody::verify_retained_executable(&recovery, "airksvc").is_err());
    std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::hard_link(&image, recovery.join("another-link")).unwrap();
    assert!(custody::verify_retained_executable(&recovery, "airksvc").is_err());
}

pub(super) fn verified() -> Verified {
    let cases: Value = serde_json::from_str(CASES).unwrap();
    let valid = &cases["records"][0];
    assert_eq!(valid["expect"], "ok");
    let pointer = InstallPointer::decode(valid["pointer"].as_str().unwrap().as_bytes()).unwrap();
    let record =
        InstallRecord::decode(valid["text"].as_str().unwrap().as_bytes(), &pointer).unwrap();
    Verified {
        pointer,
        record,
        airk: PathBuf::from("airk"),
        airkctl: PathBuf::from("airk"),
    }
}

#[test]
fn the_handed_over_operation_is_a_valid_uninstall_of_the_installation() {
    let verified = verified();
    let now = 1_800_000_000_000;
    let id = Incarnation::from_bytes([0x0e; 16]);
    let inventory = Sha256Digest::from_bytes([5; 32]);
    let built = operation(&verified, id, inventory, now, IndexDeletion::Purge);
    let decoded = SetupOperation::decode(&canonical(&built), now + 1).unwrap();
    assert_eq!(decoded, built);
    assert_eq!(decoded.kind, OperationKind::Uninstall);
    assert_eq!(decoded.locations, verified.record.locations);
    assert_eq!(decoded.payload_inventory_sha256, inventory);
    assert!(decoded.acknowledgements.index_reset);
    assert_eq!(decoded.options.delete_indexes, IndexDeletion::Purge);
    assert!(!decoded.options.start && !decoded.options.login_startup);
    assert_eq!(decoded.expires_unix_ms - decoded.created_unix_ms, 600_000);
    let keep = operation(&verified, id, inventory, now, IndexDeletion::Keep);
    let decoded = SetupOperation::decode(&canonical(&keep), now + 1).unwrap();
    assert_eq!(decoded.options.delete_indexes, IndexDeletion::Keep);
    assert!(!decoded.acknowledgements.index_reset);
}

#[test]
fn portable_removal_never_uses_inno_and_pending_output_keeps_original_recovery_paths() {
    use airk_core::install_record::Installer;
    assert!(uses_inno(Installer::Inno, true));
    assert!(!uses_inno(Installer::Inno, false));
    assert!(!uses_inno(Installer::Portable, true));
    assert!(!uses_inno(Installer::Portable, false));
    let request = operation(
        &verified(),
        Incarnation::from_bytes([0x0e; 16]),
        Sha256Digest::from_bytes([5; 32]),
        1_800_000_000_000,
        IndexDeletion::Purge,
    );
    assert_eq!(
        pending(
            &request,
            Path::new("/private/é-日本語-🙂/operation.json"),
            Path::new("/private/recovery-program"),
            4242,
            Path::new("/private/state/setup/receipt.json")
        ),
        json!({
            "started":true,"operation_id":"0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e","kind":"uninstall","delete_indexes":"purge",
            "process_id":4242,"receipt":"/private/state/setup/receipt.json","operation":"/private/é-日本語-🙂/operation.json",
            "recovery_program":"/private/recovery-program"
        })
    );
}

#[test]
fn uncertain_admission_keeps_original_error_and_recovery_authority() {
    let original = failed("native deadline");
    let result = recovery_unknown(original, Path::new("/private/original-operation.json"));
    assert_eq!(result.class, ExitClass::OutcomeUnknown);
    assert!(!result.retryable);
    assert!(
        result
            .message
            .starts_with("retained original operation /private/original-operation.json;")
    );
    assert_eq!(result.native.unwrap()["code"], "uninstall_not_started");
    let original = ErrorLine::new(
        ExitClass::InstallationUnverified,
        "signature_refused",
        false,
        "wrong signer",
    );
    let retained = recovery_error(original, Path::new("/private/original.json"));
    assert_eq!(retained.class, ExitClass::InstallationUnverified);
    assert_eq!(retained.code, "signature_refused");
}
