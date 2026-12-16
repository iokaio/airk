// SPDX-License-Identifier: Apache-2.0
use super::*;
#[cfg(windows)]
use airk_core::install_record::setup_recovery::MAX_RECOVERY_BYTES;

#[test]
fn portable_operation_has_explicit_ownership_and_no_os_integration() {
    #[cfg(windows)]
    let base = "C:\\portable";
    #[cfg(unix)]
    let base = "/portable";
    let locations = Locations {
        program: format!("{base}/program"),
        data: format!("{base}/data"),
        state: format!("{base}/state"),
        cache: format!("{base}/cache"),
        logs: format!("{base}/logs"),
    };
    let request = operation(
        locations,
        Incarnation::from_bytes([8; 16]),
        Sha256Digest::from_bytes([9; 32]),
        1000,
        false,
    );
    assert_eq!(request.requested_by, "airkctl-portable");
    assert!(!request.options.login_startup);
    assert!(!request.options.start);
    assert_eq!(request.options.delete_indexes, IndexDeletion::Keep);
    assert!(!request.acknowledgements.index_reset);
    assert!(!request.acknowledgements.predecessor_removal);
    let ordinary = canonical(&request);
    assert!(!String::from_utf8_lossy(&ordinary).contains("skip_path_alias_check"));
    SetupOperation::decode(&ordinary, 1000).unwrap();

    let mut opted_out = operation(
        request.locations.clone(),
        request.operation_id,
        request.payload_inventory_sha256,
        request.created_unix_ms,
        true,
    );
    let raw = canonical(&opted_out);
    let decoded = SetupOperation::decode(&raw, 1000).unwrap();
    assert!(decoded.options.skip_path_alias_check);
    assert_ne!(digest(&ordinary), digest(&raw));
    opted_out.options.skip_path_alias_check = false;
    assert_eq!(canonical(&opted_out), ordinary);

    let mut invalid = decoded.clone();
    invalid.requested_by = "install-sh".into();
    assert!(SetupOperation::decode(&canonical(&invalid), 1000).is_err());
    let mut invalid = decoded;
    invalid.options.delete_indexes = IndexDeletion::Purge;
    assert!(SetupOperation::decode(&canonical(&invalid), 1000).is_err());
}

#[test]
fn portable_location_changes_select_a_fresh_setup() {
    #[cfg(windows)]
    let base = r"C:\portable";
    #[cfg(unix)]
    let base = "/portable";
    let kept = Locations {
        program: format!("{base}/old-program"),
        data: format!("{base}/old-data"),
        state: format!("{base}/old-state"),
        cache: format!("{base}/old-cache"),
        logs: format!("{base}/old-logs"),
    };
    let mut options = Options {
        program: Some(PathBuf::from(format!("{base}/new-program"))),
        resume: None,
        data: None,
        state: None,
        cache: None,
        logs: None,
        skip_path_alias_check: false,
    };
    let adopted = selected_locations(&options, None, Some(&kept)).unwrap();
    assert_eq!(adopted.data, kept.data);
    assert_eq!(adopted.state, kept.state);
    assert_eq!(adopted.cache, kept.cache);
    assert_eq!(adopted.logs, kept.logs);
    assert_ne!(adopted.program, kept.program);

    options.data = Some(PathBuf::from(&kept.data));
    assert_eq!(
        selected_locations(&options, None, Some(&kept)).unwrap(),
        adopted
    );

    options.data = Some(PathBuf::from(format!("{base}/new-data")));
    let fresh = selected_locations(&options, None, Some(&kept)).unwrap();
    assert_eq!(fresh.data, format!("{base}/new-data"));
    assert_ne!(fresh.state, kept.state);
    assert_ne!(fresh.cache, kept.cache);
    assert_ne!(fresh.logs, kept.logs);
}

#[cfg(windows)]
#[test]
fn portable_explicit_locations_can_select_an_archived_keep() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/split/i4/setup_active_2.json"
    ))
    .unwrap();
    let row = fixture["decode_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "remove_settled")
        .unwrap();
    let mut archived: ActiveSetup = serde_json::from_str(row["text"].as_str().unwrap()).unwrap();
    let root = airk_ipc::test_support::PrivateTempDir::new().unwrap();
    let pointer = root.path().join("current.json");
    let authority = OpenedDirectory::open(root.path()).unwrap();
    archived.authority_root = native_identity(&authority).unwrap();
    let history =
        airk_ipc::endpoint::create_root_at(&authority, std::ffi::OsStr::new("setup-history"))
            .unwrap();
    airk_ipc::private_record::write_private_at(
        &history,
        &format!("{}.json", archived.operation.operation_id),
        &canonical(&archived),
        MAX_RECOVERY_BYTES,
        false,
    )
    .unwrap();
    let original = archived.operation.locations.clone();
    let mut options = Options {
        program: Some(root.path().join("new-program")),
        data: Some(PathBuf::from(original.data.to_uppercase())),
        state: Some(PathBuf::from(&original.state)),
        cache: Some(PathBuf::from(&original.cache)),
        logs: Some(PathBuf::from(&original.logs)),
        resume: None,
        skip_path_alias_check: false,
    };
    let (selected, adopting) = setup_locations(&options, None, None, &pointer).unwrap();
    assert!(adopting);
    assert_ne!(selected.data, original.data);
    assert_eq!(selected.data, original.data.to_uppercase());

    let mut delete = archived;
    delete.operation.operation_id = Incarnation::from_bytes([120; 16]);
    delete.operation.acknowledgements.index_reset = true;
    delete.operation.options.delete_indexes = IndexDeletion::Purge;
    delete.operation_sha256 = digest(&canonical(&delete.operation));
    delete.admitted_unix_ms += 1;
    assert!(
        !setup_locations(&options, None, Some(&delete), &pointer)
            .unwrap()
            .1
    );
    airk_ipc::private_record::write_private_at(
        &history,
        &format!("{}.json", delete.operation.operation_id),
        &canonical(&delete),
        MAX_RECOVERY_BYTES,
        false,
    )
    .unwrap();
    assert!(!setup_locations(&options, None, None, &pointer).unwrap().1);

    options.logs = Some(PathBuf::from(format!("{}-different", original.logs)));
    let (selected, adopting) = setup_locations(&options, None, None, &pointer).unwrap();
    assert!(!adopting);
    assert_ne!(selected.retained_paths(), original.retained_paths());
}

#[test]
fn portable_rebuilds_the_exact_owned_request_for_the_same_command() -> Result<()> {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/split/i4/setup_active_2.json"
    ))?;
    let row = fixture["decode_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "admitted")
        .unwrap();
    let mut active: ActiveSetup = serde_json::from_str(row["text"].as_str().unwrap())?;
    let root = airk_ipc::test_support::PrivateTempDir::new()?;
    let pointer = root.path().join("current.json");
    active.authority_root = native_identity(&OpenedDirectory::open(root.path())?)?;
    active.operation.requested_by = "airkctl-portable".into();
    active.operation.options.skip_path_alias_check = false;
    let program = PathBuf::from(&active.operation.locations.program);
    let mut options = Options {
        program: Some(program.clone()),
        resume: None,
        data: None,
        state: None,
        cache: None,
        logs: None,
        skip_path_alias_check: false,
    };
    assert!(matching_portable_operation(&active, &program, &options));
    let request = portable_operation_request(&pointer, &active)?;
    assert_eq!(std::fs::read(&request)?, canonical(&active.operation));
    std::fs::remove_file(&request)?;
    assert_eq!(portable_operation_request(&pointer, &active)?, request);
    assert_eq!(std::fs::read(request)?, canonical(&active.operation));
    options.state = Some(root.path().join("another-state"));
    assert!(!matching_portable_operation(&active, &program, &options));
    Ok(())
}

#[test]
fn portable_resume_can_start_behind_a_settled_removal() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/split/i4/setup_active_2.json"
    ))
    .unwrap();
    let case = |name| {
        fixture["decode_cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap()
    };
    let temporary = tempfile::tempdir().unwrap();
    let pointer = temporary.path().join("current.json");
    let mut request: SetupOperation =
        serde_json::from_str(case("fresh_absent")["operation"].as_str().unwrap()).unwrap();
    let settled = case("remove_settled")["text"].as_str().unwrap().as_bytes();
    assert!(resume_owner(settled, &request, &pointer).is_err());
    request.operation_id = Incarnation::from_bytes([42; 16]);
    assert!(resume_owner(settled, &request, &pointer).unwrap().is_none());

    let pending = case("remove_prepared")["text"].as_str().unwrap().as_bytes();
    assert!(resume_owner(pending, &request, &pointer).is_err());
    std::fs::write(&pointer, b"present").unwrap();
    assert!(resume_owner(settled, &request, &pointer).is_err());
}

#[test]
fn runtime_tree_observation_retains_foreign_files_for_refusal() {
    let root = airk_ipc::test_support::PrivateTempDir::new().unwrap();
    std::fs::create_dir(root.path().join("nested")).unwrap();
    std::fs::write(root.path().join("nested/approved"), b"payload").unwrap();
    std::fs::write(root.path().join("foreign"), b"preserve").unwrap();
    let mut found = BTreeSet::new();
    let mut budget = 8;
    names(root.path(), "", &mut found, &mut budget).unwrap();
    assert_eq!(
        found,
        BTreeSet::from(["foreign".to_owned(), "nested/approved".to_owned()])
    );
    assert_eq!(
        std::fs::read(root.path().join("foreign")).unwrap(),
        b"preserve"
    );
    assert!(names(root.path(), "", &mut BTreeSet::new(), &mut 0).is_err());
}

#[test]
fn expired_original_portable_request_requires_the_exact_admitted_key() {
    #[cfg(windows)]
    let base = "C:\\portable";
    #[cfg(unix)]
    let base = "/portable";
    let request = operation(
        Locations {
            program: format!("{base}/program"),
            data: format!("{base}/data"),
            state: format!("{base}/state"),
            cache: format!("{base}/cache"),
            logs: format!("{base}/logs"),
        },
        Incarnation::from_bytes([8; 16]),
        Sha256Digest::from_bytes([9; 32]),
        1000,
        true,
    );
    let raw = canonical(&request);
    let after = request.expires_unix_ms + 1;
    assert!(decode_original(&raw, after, None).is_err());
    assert_eq!(
        decode_original(
            &raw,
            after,
            Some((request.operation_id, digest(&raw), 1000))
        )
        .unwrap(),
        request
    );
    assert!(
        decode_original(
            &raw,
            after,
            Some((Incarnation::from_bytes([7; 16]), digest(&raw), 1000))
        )
        .is_err()
    );
    let mut changed = request.clone();
    changed.locations.logs.push_str("-changed");
    assert!(
        decode_original(
            &canonical(&changed),
            after,
            Some((request.operation_id, digest(&raw), 1000))
        )
        .is_err()
    );
}

#[test]
fn portable_full_candidate_proof_refuses_foreign_files_and_changed_images_before_signature() {
    use airk_core::install_record::{InstallRecord, Signing};
    let temporary = tempfile::tempdir().unwrap();
    let program = temporary.path().canonicalize().unwrap().join("portable");
    airk_ipc::endpoint::prepare_root(&program).unwrap();
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("../../../../fixtures/split/i4/i4_cases.json")).unwrap();
    let record: InstallRecord =
        serde_json::from_str(cases["records"][0]["text"].as_str().unwrap()).unwrap();
    let metadata = SplitRuntimeMetadata {
        schema: airk_core::runtime_metadata::SPLIT_RUNTIME_SCHEMA,
        version: env!("CARGO_PKG_VERSION").into(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        airk_sha256: digest(b"service"),
        airkctl_sha256: digest(b"client"),
        i1_protocol: airk_core::service::PROTOCOL_VERSION,
        i2_contract: crate::contract::I2_CONTRACT,
        admin_inventory_sha256: record.admin_assets.inventory_sha256,
    };
    let (service, cli) = match std::env::consts::OS {
        "windows" => ("runtime/airksvc.exe", "runtime/airk.exe"),
        "linux" => ("runtime/airksvc", "runtime/airk"),
        _ => (
            "runtime/AIRK.app/Contents/MacOS/airksvc",
            "runtime/AIRK.app/Contents/MacOS/airk",
        ),
    };
    for (relative, bytes) in [
        (service, b"service".as_slice()),
        (cli, b"client".as_slice()),
    ] {
        std::fs::create_dir_all(program.join(relative).parent().unwrap()).unwrap();
        std::fs::write(program.join(relative), bytes).unwrap();
    }
    let metadata_bytes = metadata.encode().unwrap();
    std::fs::write(program.join("runtime/airk-runtime.json"), &metadata_bytes).unwrap();
    let target = match std::env::consts::OS {
        "windows" => "x86_64-pc-windows-msvc",
        "linux" => "x86_64-unknown-linux-gnu",
        _ => {
            if std::env::consts::ARCH == "aarch64" {
                "aarch64-apple-darwin"
            } else {
                "x86_64-apple-darwin"
            }
        }
    };
    let signing = match std::env::consts::OS {
        "windows" => record.signing,
        "linux" => Signing::Linux {
            signed: false,
            integrity: "record-sha256".into(),
        },
        _ => Signing::Macos {
            team_id: "5PX7D99PXA".into(),
        },
    };
    let model = "runtime/notices/gte-reranker-modernbert-base/NOTICE.md";
    let notice_path = program.join(model);
    std::fs::create_dir_all(notice_path.parent().unwrap()).unwrap();
    std::fs::write(&notice_path, b"model license").unwrap();
    let inventory = serde_json::json!({"schema":"airk-service-payload/1","version":env!("CARGO_PKG_VERSION"),"channel":"stable","target":target,
        "executables":{"airk":service,"airkctl":cli},"admin_assets":record.admin_assets,"signing":signing,
        "files":{(service):{"sha256":digest(b"service"),"bytes":7},(cli):{"sha256":digest(b"client"),"bytes":6},
            (model):{"sha256":digest(b"model license"),"bytes":13},
            "runtime/airk-runtime.json":{"sha256":digest(&metadata_bytes),"bytes":metadata_bytes.len()}}});
    let inventory_path = program.join(INVENTORY_FILE);
    std::fs::write(&inventory_path, serde_json::to_vec(&inventory).unwrap()).unwrap();
    let calls = std::cell::Cell::new(0);
    let verify = |_: &airk_core::install_record::Signing, images: &[&Path]| {
        assert_eq!(images.len(), 2);
        calls.set(calls.get() + 1);
        Ok(())
    };
    preflight_with(&program, &program.join(cli), &[], &inventory_path, verify).unwrap();
    assert_eq!(calls.get(), 1);
    std::fs::write(&notice_path, b"edited notice").unwrap();
    let mismatch =
        preflight_with(&program, &program.join(cli), &[], &inventory_path, verify).unwrap_err();
    assert!(mismatch.to_string().contains(model));
    assert_eq!(calls.get(), 1);
    std::fs::write(&notice_path, b"model license").unwrap();
    std::fs::write(program.join("foreign"), b"preserve").unwrap();
    assert!(preflight_with(&program, &program.join(cli), &[], &inventory_path, verify).is_err());
    assert_eq!(calls.get(), 1);
    assert_eq!(std::fs::read(program.join("foreign")).unwrap(), b"preserve");
    std::fs::remove_file(program.join("foreign")).unwrap();
    std::fs::write(program.join(service), b"changed").unwrap();
    assert!(preflight_with(&program, &program.join(cli), &[], &inventory_path, verify).is_err());
    assert_eq!(calls.get(), 1);
}
