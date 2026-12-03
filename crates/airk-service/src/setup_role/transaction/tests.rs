// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::framed_digest,
    install_record::{InstallRecord, Installer, SETUP_RECEIPT_SCHEMA, SetupPhase, SetupStep},
};
use serde_json::{Value, json};

struct Fixture {
    _owner: tempfile::TempDir,
    pointer: PathBuf,
    operation: SetupOperation,
    original: InstallationImage,
    candidate: InstallationImage,
}

fn fixture(fresh: bool) -> Result<Fixture> {
    let owner = tempfile::tempdir()?;
    let root = owner.path().canonicalize()?.join("private-installation");
    #[cfg(windows)]
    let root = PathBuf::from(root.to_str().unwrap().trim_start_matches(r"\\?\"));
    airk_ipc::endpoint::prepare_root(&root)?;
    let authority = root.join("install-pointer");
    airk_ipc::endpoint::prepare_root(&authority)?;
    let literal: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/split/i4/i4_records_2.json"
    ))?;
    let mut record: Value = serde_json::from_str(literal["records"][0]["text"].as_str().unwrap())?;
    for role in ["program", "data", "state", "cache", "logs"] {
        record["locations"][role] = json!(root.join(role).to_string_lossy());
        if !fresh {
            airk_ipc::endpoint::prepare_root(&root.join(role))?;
        }
    }
    if cfg!(unix) {
        record["signing"] = json!({"platform":"linux","signed":false,"integrity":"record-sha256"});
        record["executables"]["airk"]["path"] = json!("service/airksvc");
        record["executables"]["airkctl"]["path"] = json!("bin/airk");
    }
    let original_record: InstallRecord = serde_json::from_value(record)?;
    let mut pointer: Value =
        serde_json::from_str(literal["records"][0]["pointer"].as_str().unwrap())?;
    pointer["program"] = json!(original_record.locations.program);
    pointer["record_sha256"] = json!(files::digest_bytes(&canonical(&original_record)));
    let original = InstallationImage {
        pointer: serde_json::from_value(pointer)?,
        record: original_record,
    };
    original.validate().map_err(refusal)?;
    let mut operation: SetupOperation = serde_json::from_str(
        literal["operations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["expect"] == "ok")
            .unwrap()["text"]
            .as_str()
            .unwrap(),
    )?;
    operation.locations = original.record.locations.clone();
    operation.kind = OperationKind::Install;
    operation.requested_by = "inno".into();
    operation.operation_id = Incarnation::from_bytes([0x0e; 16]);
    let mut candidate = original.clone();
    candidate.record.installed_by.operation_id = operation.operation_id;
    candidate.record.installed_by.installed_unix_ms += 1;
    if fresh {
        let hash = framed_digest(b"airk/install-id/1", &[operation.operation_id.as_bytes()]);
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&hash.as_bytes()[..16]);
        candidate.record.install_id = Incarnation::from_bytes(bytes);
        candidate.pointer.install_id = candidate.record.install_id;
    }
    candidate.pointer.record_sha256 = files::digest_bytes(&canonical(&candidate.record));
    candidate.pointer.written_unix_ms += 1;
    candidate.validate().map_err(refusal)?;
    let pointer = authority.join("current.json");
    if !fresh {
        write(&pointer, &canonical(&original.pointer))?;
        write(
            &root.join("program").join(RECORD_FILE),
            &canonical(&original.record),
        )?;
    }
    Ok(Fixture {
        _owner: owner,
        pointer,
        operation,
        original,
        candidate,
    })
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    airk_ipc::private_record::write_private(
        path.parent().unwrap(),
        path.file_name().unwrap().to_str().unwrap(),
        bytes,
        MAX_RECOVERY_BYTES,
        true,
    )
}

fn admit(f: &Fixture, fresh: bool) -> Result<Owner> {
    let installed = Installed {
        pointer: f.original.pointer.clone(),
        record: f.original.record.clone(),
    };
    Owner::admit(
        &f.pointer,
        &f.operation,
        f.operation.created_unix_ms,
        if fresh { None } else { Some(&installed) },
        Some(f.candidate.clone()),
        None,
    )
}

// The phase sequence from the installed HTTPS-era upgrade refusal, with
// synthetic operation identity, timestamps and outcomes.
fn https_predecessor_receipt(operation: &SetupOperation) -> Vec<u8> {
    let phases = [
        ("locked", "locked"),
        ("predecessors_retired", "retired"),
        ("service_drained", "stopped"),
        ("service_drained", "absent"),
        ("placed", "verified"),
        ("record_written", "written"),
        ("pointer_written", "written"),
        ("login_registered", "registered"),
        ("started", "started"),
        ("healthy", "healthy"),
        ("trust_applied", "applied"),
        ("complete", "closed"),
    ];
    let steps = phases
        .map(|(phase, outcome)| {
            format!(
                r#"{{"phase":"{phase}","at_unix_ms":{},"outcome":"{outcome}","detail":""}}"#,
                operation.created_unix_ms
            )
        })
        .join(",");
    format!(
        concat!(
            r#"{{"schema":"airk-setup-receipt/1","operation_id":"{}","operation_sha256":"{}","#,
            r#""kind":"install","expires_unix_ms":{},"steps":[{}],"retired":[],"leftovers":[],"failure":null,"closed":true}}"#,
            "\n"
        ),
        operation.operation_id,
        files::digest_bytes(&canonical(operation)),
        operation.expires_unix_ms,
        steps
    )
    .into_bytes()
}

#[test]
fn https_predecessor_receipt_decodes_exact_phase_history() -> Result<()> {
    use SetupPhase::*;

    let f = fixture(false)?;
    let bytes = https_predecessor_receipt(&f.operation);
    let mut receipt = SetupReceipt::decode(&bytes).map_err(refusal)?;
    let phases = [
        Locked,
        PredecessorsRetired,
        ServiceDrained,
        ServiceDrained,
        Placed,
        RecordWritten,
        PointerWritten,
        LoginRegistered,
        Started,
        Healthy,
        TrustApplied,
        Complete,
    ];
    assert!(receipt.closed);
    assert_eq!(
        receipt
            .steps
            .iter()
            .map(|step| step.phase)
            .collect::<Vec<_>>(),
        phases
    );
    assert_eq!(canonical(&receipt), bytes);

    let digest = files::digest_bytes(&canonical(&f.operation));
    assert_eq!(
        plan::admit_resume(&receipt, &f.operation, digest),
        Err("setup_operation_consumed")
    );
    receipt.closed = false;
    receipt.steps.pop();
    assert_eq!(plan::admit_resume(&receipt, &f.operation, digest), Ok(()));
    assert_eq!(
        plan::remaining(
            f.operation.kind,
            &f.operation.options,
            plan::Mode::Complete,
            &phases[..phases.len() - 1],
        ),
        Ok(vec![
            plan::Action::Lock,
            plan::Action::RetireLegacyTrust,
            plan::Action::Close
        ])
    );
    Ok(())
}

#[test]
fn upgrade_admits_after_completed_https_predecessor() -> Result<()> {
    let mut f = fixture(false)?;
    f.operation.options.trust = Some(airk_core::install_record::LegacyTrustChoice::Ask);
    let mut owner = admit(&f, false)?;
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    write(
        &Path::new(&f.operation.locations.program).join(RECORD_FILE),
        &canonical(&f.candidate.record),
    )?;
    write(&f.pointer, &canonical(&f.candidate.pointer))?;
    owner.advance(Stage::PairPublished)?;

    let state = Path::new(&f.operation.locations.state).join("setup");
    airk_ipc::endpoint::prepare_root(&state)?;
    let prior_receipt = state.join(format!("{}.json", f.operation.operation_id));
    let bytes = https_predecessor_receipt(&f.operation);
    write(&prior_receipt, &bytes)?;
    owner.settle(&SetupReceipt::decode(&bytes).map_err(refusal)?)?;
    drop(owner);

    let mut upgrade = f.operation.clone();
    upgrade.kind = OperationKind::Upgrade;
    upgrade.operation_id = Incarnation::from_bytes([0x0f; 16]);
    upgrade.options.trust = None;
    assert!(Owner::load(&f.pointer, &upgrade)?.is_none());
    assert_eq!(std::fs::read(prior_receipt)?, bytes);
    assert_eq!(std::fs::read(&f.pointer)?, canonical(&f.candidate.pointer));

    let installed = Installed {
        pointer: f.candidate.pointer.clone(),
        record: f.candidate.record.clone(),
    };
    let mut candidate = f.candidate;
    candidate.record.installed_by.operation_id = upgrade.operation_id;
    candidate.record.installed_by.installed_unix_ms += 1;
    candidate.pointer.record_sha256 = files::digest_bytes(&canonical(&candidate.record));
    candidate.pointer.written_unix_ms += 1;
    Owner::admit(
        &f.pointer,
        &upgrade,
        upgrade.created_unix_ms,
        Some(&installed),
        Some(candidate),
        None,
    )?;
    assert_eq!(
        Owner::load(&f.pointer, &upgrade)?.unwrap().active.operation,
        upgrade
    );
    Ok(())
}

#[test]
fn headless_portable_upgrade_records_alias_opt_out_with_the_original_roots() -> Result<()> {
    headless_upgrade_alias_opt_out(
        Installer::Portable,
        "airkctl-portable",
        "--skip-path-alias-check",
    )
}

#[test]
fn silent_inno_upgrade_records_alias_opt_out_and_preserves_an_existing_shortcut() -> Result<()> {
    headless_upgrade_alias_opt_out(Installer::Inno, "inno", "/SKIPPATHALIASCHECK")
}

fn headless_upgrade_alias_opt_out(
    installer: Installer,
    requested_by: &str,
    switch: &str,
) -> Result<()> {
    use crate::setup_role::{CliAliasSelection, Host, Setup, SetupMode, SetupRequest, VERSION};
    use airk_core::install_record::{Leftover, payload_inventory::PayloadInventory};

    let mut f = fixture(false)?;
    f.original.record.version = "1.8.211".into();
    f.original.record.installed_by.installer = installer;
    if installer == Installer::Portable {
        for executable in [
            &mut f.original.record.executables.airk,
            &mut f.original.record.executables.airkctl,
        ] {
            executable.path = executable.path.rsplit_once('/').unwrap().1.to_owned();
        }
    }
    f.original.pointer.version = f.original.record.version.clone();
    let predecessor = canonical(&f.original.record);
    f.original.pointer.record_sha256 = files::digest_bytes(&predecessor);
    let program_record = Path::new(&f.original.record.locations.program).join(RECORD_FILE);
    write(&program_record, &predecessor)?;
    write(&f.pointer, &canonical(&f.original.pointer))?;
    let state = PathBuf::from(&f.operation.locations.state);
    let index = Path::new(&f.operation.locations.data).join("existing.index");
    let settings = state.join("agent-settings.json");
    write(&index, b"index fixture")?;
    write(&settings, b"settings fixture")?;

    let shortcut = if installer == Installer::Inno {
        let bin = Path::new(&f.operation.locations.program).join("bin");
        airk_ipc::endpoint::prepare_root(&bin)?;
        let shortcut = bin.join("rk.cmd");
        write(&shortcut, b"existing shortcut")?;
        Some(shortcut)
    } else {
        None
    };

    // Both front doors use Install. Native setup checks the installed predecessor.
    f.operation.requested_by = requested_by.into();
    f.operation.options.login_startup = installer == Installer::Inno;
    f.operation.options.start = installer == Installer::Inno;
    f.operation.options.skip_path_alias_check = true;
    let record = &f.original.record;
    let service = &record.executables.airk;
    let client = &record.executables.airkctl;
    let bytes = serde_json::to_vec(&json!({
        "schema": "airk-service-payload/1",
        "version": VERSION,
        "channel": record.channel,
        "target": record.target,
        "executables": { "airk": service.path, "airkctl": client.path },
        "files": {
            (&service.path): { "bytes": service.bytes, "sha256": service.sha256 },
            (&client.path): { "bytes": client.bytes, "sha256": client.sha256 }
        },
        "admin_assets": record.admin_assets,
        "signing": record.signing,
    }))?;
    f.operation.payload_inventory_sha256 = files::digest_bytes(&bytes);
    let inventory = PayloadInventory::decode(&bytes, f.operation.payload_inventory_sha256)?;
    let mut request = SetupRequest {
        operation: f.pointer.with_file_name("operation.json"),
        mode: SetupMode::Complete,
        wrapper_script: None,
        wrapper_silent: false,
        cli_alias: None,
        cli_alias_search_path: None,
    };
    let original = canonical(&f.operation);
    write(&request.operation, &original)?;
    let operation =
        SetupOperation::decode(&original, f.operation.created_unix_ms).map_err(refusal)?;
    let digest = files::digest_bytes(&original);
    let existing = airk_ipc::install_reader::read_metadata(&f.pointer)
        .map_err(|(code, message)| anyhow::anyhow!("{code}: {message}"))?
        .context("predecessor metadata must be present")?;
    let mut setup = Setup {
        receipt: SetupReceipt {
            schema: SETUP_RECEIPT_SCHEMA.into(),
            operation_id: operation.operation_id,
            operation_sha256: digest,
            kind: operation.kind,
            expires_unix_ms: operation.expires_unix_ms,
            steps: vec![],
            retired: vec![],
            leftovers: vec![],
            failure: None,
            closed: false,
        },
        operation,
        operation_path: request.operation.clone(),
        mode: plan::Mode::Complete,
        inventory,
        existing: Some(Installed {
            pointer: existing.pointer,
            record: existing.record,
        }),
        clock: || 1_800_000_000_001,
        host: Host::current(),
        readiness: None,
        owner: None,
        takeover: None,
        retained: None,
    };
    let blocker = setup
        .clean_break_blocker()
        .context("a live predecessor must block fresh setup")?;
    assert!(blocker.starts_with("clean_break_uninstall_required:"));
    setup.bind_alias_intent(&request)?;
    request.cli_alias = Some(CliAliasSelection::Auto);
    request.cli_alias_search_path = Some(String::new());
    let refusal = setup.bind_alias_intent(&request).unwrap_err();
    assert!(refusal.to_string().contains("original PATH check opt-out"));
    let candidate = setup.candidate_image()?;
    assert_eq!(candidate.record.locations, f.original.record.locations);
    assert_eq!(candidate.record.install_id, f.original.record.install_id);
    assert_eq!(candidate.record.installed_by.installer, installer);
    let prior_state = std::mem::replace(
        &mut setup.existing.as_mut().unwrap().record.contracts.state,
        "airk-state/2".into(),
    );
    let refusal = setup.compatibility_preflight().unwrap_err();
    assert!(refusal.to_string().starts_with("state_reset_required:"));
    setup.existing.as_mut().unwrap().record.contracts.state = prior_state;
    setup.compatibility_preflight()?;
    setup.owner = Some(Owner::admit(
        &f.pointer,
        &setup.operation,
        setup.operation.created_unix_ms,
        setup.existing.as_ref(),
        Some(candidate),
        None,
    )?);
    setup.lock()?;
    setup.complete_alias()?;

    let receipt = files::read_receipt(&state, &setup.operation.operation_id)?
        .context("native setup must persist the lock receipt")?;
    assert_eq!(receipt.operation_sha256, digest);
    assert!(receipt.reached(SetupPhase::Locked));
    assert_eq!(
        receipt.leftovers,
        [Leftover {
            item: "CLI alias PATH check".into(),
            reason: format!("cli_alias_path_check_skipped: requested by {switch}"),
            restarts_old_service: false,
        }]
    );
    assert_eq!(std::fs::read(index)?, b"index fixture");
    assert_eq!(std::fs::read(settings)?, b"settings fixture");
    assert_eq!(std::fs::read(program_record)?, predecessor);
    assert_eq!(std::fs::read(&request.operation)?, original);
    if let Some(shortcut) = shortcut {
        assert_eq!(std::fs::read(shortcut)?, b"existing shortcut");
    }
    Ok(())
}

#[test]
fn current_receipt_writer_excludes_all_four_historical_trust_phases() -> Result<()> {
    let f = fixture(false)?;
    let bytes = https_predecessor_receipt(&f.operation);
    let wire = std::str::from_utf8(&bytes)?;
    let state = Path::new(&f.operation.locations.state);
    let state_pin = OpenedDirectory::open(state)?;
    for (name, phase) in [
        ("trust_applied", SetupPhase::TrustApplied),
        ("trust_declined", SetupPhase::TrustDeclined),
        ("trust_unsupported", SetupPhase::TrustUnsupported),
        ("trust_removed", SetupPhase::TrustRemoved),
    ] {
        let source = wire.replace("trust_applied", name);
        let mut decoded = SetupReceipt::decode(source.as_bytes()).map_err(refusal)?;
        assert_eq!(decoded.steps[10].phase, phase);
        assert_eq!(canonical(&decoded), source.as_bytes());
        files::write_receipt(&state_pin, &decoded)?;
        decoded.steps.remove(10);
        assert_eq!(
            files::read_receipt(state, &f.operation.operation_id)?,
            Some(decoded)
        );
    }
    Ok(())
}

#[test]
fn publication_filesystem_interruptions_recover_only_the_original_exact_operation() -> Result<()> {
    let f = fixture(false)?;
    let mut owner = admit(&f, false)?;
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    drop(owner);
    let owner = Owner::load(&f.pointer, &f.operation)?.unwrap();
    assert_eq!(
        owner.existing(&f.pointer)?.unwrap().record,
        f.original.record
    );
    let program_record = Path::new(&f.operation.locations.program).join(RECORD_FILE);
    write(&program_record, &canonical(&f.candidate.record))?;
    assert!(
        InstallRecord::decode(&std::fs::read(&program_record)?, &f.original.pointer).is_err(),
        "ordinary I4 stays strict between writes"
    );
    drop(owner);
    let owner = Owner::load(&f.pointer, &f.operation)?.unwrap();
    assert_eq!(
        owner.existing(&f.pointer)?.unwrap().record,
        f.original.record
    );
    write(&f.pointer, &canonical(&f.candidate.pointer))?;
    drop(owner);
    let owner = Owner::load(&f.pointer, &f.operation)?.unwrap();
    assert_eq!(
        owner.existing(&f.pointer)?.unwrap().record,
        f.candidate.record
    );
    let mut competing = f.operation.clone();
    competing.operation_id = Incarnation::from_bytes([0x42; 16]);
    assert!(Owner::load(&f.pointer, &competing).is_err());
    assert_eq!(std::fs::read(&f.pointer)?, canonical(&f.candidate.pointer));
    Ok(())
}

#[test]
fn publication_filesystem_recovery_refuses_a_third_record_without_overwriting_it() -> Result<()> {
    let f = fixture(false)?;
    let mut owner = admit(&f, false)?;
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    let path = Path::new(&f.operation.locations.program).join(RECORD_FILE);
    write(&path, b"foreign record\n")?;
    assert!(owner.existing(&f.pointer).is_err());
    assert_eq!(std::fs::read(&path)?, b"foreign record\n");
    Ok(())
}

#[test]
fn newly_created_root_ids_survive_resume_and_unknown_appearing_roots_refuse() -> Result<()> {
    let f = fixture(true)?;
    let mut owner = admit(&f, true)?;
    assert_eq!(
        admission_time(
            &f.pointer,
            &f.operation,
            files::digest_bytes(&canonical(&f.operation))
        )?,
        Some(f.operation.created_unix_ms),
        "admission survives interruption before the first main receipt"
    );
    owner.ensure_roots()?;
    let before = snapshot(&f.operation.locations, &mut Vec::new())?;
    drop(owner);
    let mut resumed = Owner::load(&f.pointer, &f.operation)?.unwrap();
    resumed.ensure_roots()?;
    assert_eq!(snapshot(&f.operation.locations, &mut Vec::new())?, before);
    drop(resumed);
    let g = fixture(true)?;
    let owner = admit(&g, true)?;
    airk_ipc::endpoint::prepare_root(Path::new(&g.operation.locations.data))?;
    drop(owner);
    assert!(Owner::load(&g.pointer, &g.operation).is_err());
    Ok(())
}

#[test]
fn replacing_a_retained_root_at_the_same_path_refuses_recovery() -> Result<()> {
    let f = fixture(false)?;
    let mut owner = admit(&f, false)?;
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    drop(owner);
    let data = Path::new(&f.operation.locations.data);
    std::fs::rename(data, data.with_file_name("displaced-data"))?;
    airk_ipc::endpoint::prepare_root(data)?;
    assert!(Owner::load(&f.pointer, &f.operation).is_err());
    Ok(())
}

#[test]
fn keep_data_receipt_and_real_root_continuity_admit_reinstall_after_metadata_removal() -> Result<()>
{
    let mut f = fixture(false)?;
    f.operation.kind = OperationKind::Uninstall;
    f.operation.options.delete_indexes = IndexDeletion::Keep;
    f.operation.options.start = false;
    let installed = Installed {
        pointer: f.original.pointer.clone(),
        record: f.original.record.clone(),
    };
    for path in [
        &f.operation.locations.data,
        &f.operation.locations.state,
        &f.operation.locations.cache,
        &f.operation.locations.logs,
    ] {
        std::fs::write(
            Path::new(path).join("preserved"),
            b"retained private contents",
        )?;
    }
    let mut owner = Owner::admit(
        &f.pointer,
        &f.operation,
        f.operation.created_unix_ms,
        Some(&installed),
        None,
        None,
    )?;
    owner.advance(Stage::Prepared)?;
    owner.retain_before_removal()?;
    std::fs::remove_file(&f.pointer)?;
    std::fs::remove_file(Path::new(&f.operation.locations.program).join(RECORD_FILE))?;
    owner.advance(Stage::RemovalApplied)?;
    let receipt = SetupReceipt {
        schema: SETUP_RECEIPT_SCHEMA.into(),
        operation_id: f.operation.operation_id,
        operation_sha256: files::digest_bytes(&canonical(&f.operation)),
        kind: OperationKind::Uninstall,
        expires_unix_ms: f.operation.expires_unix_ms,
        steps: vec![
            SetupStep {
                phase: SetupPhase::PointerRemoved,
                at_unix_ms: f.operation.created_unix_ms,
                outcome: "removed".into(),
                detail: String::new(),
            },
            SetupStep {
                phase: SetupPhase::RecordRemoved,
                at_unix_ms: f.operation.created_unix_ms + 1,
                outcome: "removed".into(),
                detail: String::new(),
            },
            SetupStep {
                phase: SetupPhase::Complete,
                at_unix_ms: f.operation.created_unix_ms + 2,
                outcome: "closed".into(),
                detail: String::new(),
            },
        ],
        retired: vec![],
        leftovers: vec![],
        failure: None,
        closed: true,
    };
    files::write_receipt(
        &OpenedDirectory::open(Path::new(&f.operation.locations.state))?,
        &receipt,
    )?;
    owner.settle(&receipt)?;
    drop(owner);
    assert!(retained_for(&f.pointer, &f.operation.locations)?.is_some());
    let cache = Path::new(&f.operation.locations.cache);
    std::fs::rename(cache, cache.with_file_name("displaced-cache"))?;
    airk_ipc::endpoint::prepare_root(cache)?;
    assert!(retained_for(&f.pointer, &f.operation.locations).is_err());
    assert_eq!(
        std::fs::read(cache.with_file_name("displaced-cache").join("preserved"))?,
        b"retained private contents"
    );
    Ok(())
}

#[test]
fn owned_failed_resume_retains_exact_failure_bytes_before_reopening_the_same_operation()
-> Result<()> {
    let f = fixture(false)?;
    let mut owner = admit(&f, false)?;
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    let mut receipt = SetupReceipt {
        schema: SETUP_RECEIPT_SCHEMA.into(),
        operation_id: f.operation.operation_id,
        operation_sha256: files::digest_bytes(&canonical(&f.operation)),
        kind: f.operation.kind,
        expires_unix_ms: f.operation.expires_unix_ms,
        steps: vec![SetupStep {
            phase: SetupPhase::Complete,
            at_unix_ms: f.operation.created_unix_ms,
            outcome: "closed".into(),
            detail: String::new(),
        }],
        retired: vec![],
        leftovers: vec![],
        failure: Some(airk_core::install_record::SetupFailure {
            code: "service_not_healthy".into(),
            message: "original failure detail".into(),
            at_unix_ms: f.operation.created_unix_ms,
        }),
        closed: true,
    };
    files::write_receipt(
        &OpenedDirectory::open(Path::new(&f.operation.locations.state))?,
        &receipt,
    )?;
    let original_bytes = canonical(&receipt);
    owner.reopen_failed(&mut receipt)?;
    assert!(!receipt.closed);
    assert!(receipt.failure.is_none());
    assert!(receipt.steps.is_empty());
    let archive = Path::new(&f.operation.locations.state)
        .join("setup/failures")
        .join(format!(
            "{}-{}.json",
            f.operation.operation_id,
            files::digest_bytes(&original_bytes)
        ));
    assert_eq!(std::fs::read(archive)?, original_bytes);
    let live = files::read_receipt(
        Path::new(&f.operation.locations.state),
        &f.operation.operation_id,
    )?
    .unwrap();
    assert_eq!(canonical(&live), canonical(&receipt));
    Ok(())
}

#[test]
fn prepared_ownership_refuses_start_even_after_the_original_operation_lifetime() -> Result<()> {
    let f = fixture(false)?;
    let mut owner = admit(&f, false)?;
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    assert_eq!(
        owns_control(&f.pointer, Path::new(&f.operation.locations.state))?,
        Some(true)
    );
    assert_eq!(
        owns_control(&f.pointer, &f._owner.path().join("unrelated-control"))?,
        Some(false)
    );
    assert!(startup_allowed(&f.pointer, Path::new(&f.operation.locations.state)).is_err());
    assert_eq!(
        admission_time(
            &f.pointer,
            &f.operation,
            files::digest_bytes(&canonical(&f.operation))
        )?,
        Some(f.operation.created_unix_ms)
    );
    assert!(
        airk_core::install_record::SetupOperation::decode(
            &canonical(&f.operation),
            f.operation.expires_unix_ms + 1
        )
        .is_err()
    );
    assert!(
        Owner::load(&f.pointer, &f.operation)?.is_some(),
        "the original owner remains recoverable using its bound admission time"
    );
    Ok(())
}

#[test]
fn a_root_appearing_during_admission_cannot_be_bound_as_original_ownership() -> Result<()> {
    let f = fixture(true)?;
    let before = admission_roots(&f.operation.locations)?;
    airk_ipc::endpoint::prepare_root(Path::new(&f.operation.locations.data))?;
    assert!(
        Owner::admit(
            &f.pointer,
            &f.operation,
            f.operation.created_unix_ms,
            None,
            Some(f.candidate.clone()),
            Some(&before)
        )
        .is_err()
    );
    assert!(!f.pointer.parent().unwrap().join(ACTIVE_FILE).exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn live_authority_rebinding_refuses_before_any_metadata_write_to_the_replacement() -> Result<()> {
    let f = fixture(false)?;
    let mut owner = admit(&f, false)?;
    owner.ensure_roots()?;
    let folder = f.pointer.parent().unwrap();
    let displaced = folder.with_file_name("displaced-authority");
    let original = std::fs::read(folder.join(ACTIVE_FILE))?;
    std::fs::rename(folder, &displaced)?;
    airk_ipc::endpoint::prepare_root(folder)?;
    assert!(owner.save(true).is_err());
    assert!(owner.revalidate().is_err());
    assert!(std::fs::read_dir(folder)?.next().is_none());
    assert_eq!(std::fs::read(displaced.join(ACTIVE_FILE))?, original);
    Ok(())
}

#[test]
fn removal_keeps_other_root_ids_and_uses_only_a_qualified_program_root_disposition() -> Result<()> {
    let mut f = fixture(false)?;
    f.operation.kind = OperationKind::Uninstall;
    f.operation.options.delete_indexes = IndexDeletion::Keep;
    let installed = Installed {
        pointer: f.original.pointer.clone(),
        record: f.original.record.clone(),
    };
    let mut owner = Owner::admit(
        &f.pointer,
        &f.operation,
        f.operation.created_unix_ms,
        Some(&installed),
        None,
        None,
    )?;
    owner.advance(Stage::Prepared)?;
    let before = snapshot(&f.operation.locations, &mut Vec::new())?.retained;
    std::fs::remove_file(&f.pointer)?;
    std::fs::remove_file(Path::new(&f.operation.locations.program).join(RECORD_FILE))?;
    owner.advance(Stage::RemovalApplied)?;
    let outcome = owner.remove_program_root(Path::new(&f.operation.locations.program));
    #[cfg(windows)]
    {
        outcome?;
        assert!(!Path::new(&f.operation.locations.program).exists());
    }
    #[cfg(unix)]
    {
        assert!(outcome.is_err());
        assert!(Path::new(&f.operation.locations.program).is_dir());
    }
    owner.revalidate()?;
    assert_eq!(
        snapshot(&f.operation.locations, &mut Vec::new())?.retained,
        before
    );
    Ok(())
}

#[test]
fn os_management_refuses_unsettled_and_wrong_operation_or_stage() -> Result<()> {
    let mut f = fixture(false)?;
    f.operation.options.login_startup = true;
    let mut owner = admit(&f, false)?;
    owner.ensure_roots()?;
    assert!(ordinary_management_allowed(&f.pointer).is_err());
    assert!(
        owner
            .authorize_login(f.candidate.record.install_id, "register")
            .is_err()
    );
    owner.advance(Stage::Prepared)?;
    write(
        &Path::new(&f.operation.locations.program).join(RECORD_FILE),
        &canonical(&f.candidate.record),
    )?;
    write(&f.pointer, &canonical(&f.candidate.pointer))?;
    owner.advance(Stage::PairPublished)?;
    owner.authorize_login(f.candidate.record.install_id, "register")?;
    assert!(
        owner
            .authorize_login(Incarnation::from_bytes([0x99; 16]), "register")
            .is_err()
    );
    assert!(
        owner
            .authorize_login(f.candidate.record.install_id, "unregister")
            .is_err()
    );
    Ok(())
}

#[test]
fn moved_program_retains_original_inventory_before_any_cleanup_and_resumes_without_it() -> Result<()>
{
    let mut f = fixture(false)?;
    let moved = Path::new(&f.operation.locations.program).with_file_name("new-program");
    airk_ipc::endpoint::prepare_root(&moved)?;
    f.operation.locations.program = moved.to_string_lossy().into_owned();
    f.candidate.record.locations = f.operation.locations.clone();
    f.candidate.pointer.program = f.operation.locations.program.clone();
    let hash = framed_digest(b"airk/install-id/1", &[f.operation.operation_id.as_bytes()]);
    let mut id = [0; 16];
    id.copy_from_slice(&hash.as_bytes()[..16]);
    f.candidate.record.install_id = Incarnation::from_bytes(id);
    f.candidate.pointer.install_id = f.candidate.record.install_id;
    f.candidate.pointer.record_sha256 = files::digest_bytes(&canonical(&f.candidate.record));
    let mut owner = admit(&f, false)?;
    owner.ensure_roots()?;
    let (prior, root) = owner.moved_prior()?.unwrap();
    assert_eq!(prior.record, f.original.record);
    let bytes = serde_json::to_vec(&json!({
        "schema":"airk-service-payload/1","version":"1.9.0","channel":"stable","target":"x86_64-pc-windows-msvc",
        "executables":{"airk":"airk.exe","airkctl":"airk.exe"},
        "files":{"airk.exe":{"sha256":"11".repeat(32),"bytes":7},"airk.exe":{"sha256":"22".repeat(32),"bytes":3}},
        "admin_assets":f.original.record.admin_assets,"signing":f.original.record.signing,
    }))?;
    let inventory = Path::new(&prior.record.locations.program).join("payload-inventory.json");
    write(&inventory, &bytes)?;
    let expected = files::digest_bytes(&bytes);
    let first = owner.prior_inventory(&root, expected)?;
    assert_eq!(first.executables.airk, "airk.exe");
    std::fs::remove_file(&inventory)?;
    let resumed = owner.prior_inventory(&root, expected)?;
    assert_eq!(resumed.executables.airkctl, "airk.exe");
    assert!(
        owner
            .prior_inventory(
                &root,
                airk_core::identity::Sha256Digest::from_bytes([0x99; 32])
            )
            .is_err()
    );
    assert_eq!(
        std::fs::read(
            Path::new(&f.operation.locations.state)
                .join("setup/prior-inventories")
                .join(format!("{}.json", f.operation.operation_id))
        )?,
        bytes
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn pointer_saved_resume_reseals_same_original_missing_custody_and_refuses_foreign_pair()
-> Result<()> {
    use crate::setup_role::{inno, plan::Action};
    use airk_core::install_record::inno_handoff::{
        HANDOFF_FILE, HANDOFF_SCHEMA, InnoHandoff, MAX_HANDOFF_BYTES, ORIGINAL_OPERATION,
    };
    let f = fixture(false)?;
    let mut owner = admit(&f, false)?;
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    write(
        &Path::new(&f.operation.locations.program).join(RECORD_FILE),
        &canonical(&f.candidate.record),
    )?;
    write(&f.pointer, &canonical(&f.candidate.pointer))?;
    owner.advance(Stage::PairPublished)?;
    let program = OpenedDirectory::open(Path::new(&f.operation.locations.program))?;
    assert!(
        airk_ipc::private_record::read_private_at(&program, HANDOFF_FILE, MAX_HANDOFF_BYTES)?
            .is_none()
    );
    assert!(inno::resume_seal_required(true, Action::RegisterLogin));
    assert!(inno::resume_seal_required(true, Action::Start));
    assert!(!inno::resume_seal_required(false, Action::RegisterLogin));
    assert!(!inno::resume_seal_required(true, Action::Close));
    // This seam supplies the previously verified writer. Actual C10/file checks
    // stay in the production writer and the startup custody regression.
    let writer = |operation: &SetupOperation, image: &InstallationImage| -> Result<()> {
        assert_eq!(operation, &f.operation);
        assert_eq!(image, &f.candidate);
        let handoff = InnoHandoff {
            schema: HANDOFF_SCHEMA.into(),
            install_id: image.record.install_id,
            operation_id: operation.operation_id,
            version: image.record.version.clone(),
            capability: ORIGINAL_OPERATION.into(),
            uninstaller: airk_core::install_record::Executable {
                path: "unins000.exe".into(),
                sha256: files::digest_bytes(b"verified exe"),
                bytes: 12,
            },
            data: airk_core::install_record::Executable {
                path: "unins000.dat".into(),
                sha256: files::digest_bytes(b"verified dat"),
                bytes: 12,
            },
        };
        airk_ipc::private_record::write_private_at(
            &program,
            HANDOFF_FILE,
            &canonical(&handoff),
            MAX_HANDOFF_BYTES,
            false,
        )
    };
    inno::seal_owner_with(&mut owner, &f.operation, &f.pointer, writer)?;
    let saved =
        airk_ipc::private_record::read_private_at(&program, HANDOFF_FILE, MAX_HANDOFF_BYTES)?
            .unwrap();
    InnoHandoff::decode(&saved, &f.candidate).map_err(refusal)?;
    let mut sibling = f.operation.clone();
    sibling.operation_id = Incarnation::from_bytes([0x88; 16]);
    assert!(
        inno::seal_owner_with(&mut owner, &sibling, &f.pointer, |_, _| panic!(
            "sibling must never reach writer"
        ))
        .is_err()
    );
    write(
        &Path::new(&f.operation.locations.program).join(RECORD_FILE),
        &canonical(&f.original.record),
    )?;
    write(&f.pointer, &canonical(&f.original.pointer))?;
    assert!(
        inno::seal_owner_with(&mut owner, &f.operation, &f.pointer, |_, _| panic!(
            "foreign pair must never reach writer"
        ))
        .is_err()
    );
    assert_eq!(
        airk_ipc::private_record::read_private_at(&program, HANDOFF_FILE, MAX_HANDOFF_BYTES)?
            .unwrap(),
        saved
    );
    Ok(())
}

fn failed_receipt(operation: &SetupOperation) -> SetupReceipt {
    SetupReceipt {
        schema: SETUP_RECEIPT_SCHEMA.into(),
        operation_id: operation.operation_id,
        operation_sha256: files::digest_bytes(&canonical(operation)),
        kind: operation.kind,
        expires_unix_ms: operation.expires_unix_ms,
        steps: vec![SetupStep {
            phase: SetupPhase::Complete,
            at_unix_ms: operation.created_unix_ms,
            outcome: "closed".into(),
            detail: String::new(),
        }],
        retired: vec![],
        leftovers: vec![],
        failure: Some(airk_core::install_record::SetupFailure {
            code: "setup_failed".into(),
            message: "verified runtime pair manifest is missing".into(),
            at_unix_ms: operation.created_unix_ms,
        }),
        closed: true,
    }
}

#[test]
fn a_failed_owner_of_another_operation_is_archived_and_released_under_takeover() -> Result<()> {
    // 1.8.202: a failed setup left its owner unsettled; only its own broken
    // image could resume it. Decision 15 Nov 2026: another verified operation
    // archives it and takes over.
    let f = fixture(false)?;
    let mut owner = admit(&f, false)?;
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    drop(owner);
    let active_path = f.pointer.parent().unwrap().join(ACTIVE_FILE);
    let active_bytes = std::fs::read(&active_path)?;
    let mut next = f.operation.clone();
    next.operation_id = Incarnation::from_bytes([0x0f; 16]);
    let live = f.operation.created_unix_ms;
    // A live owner (not failed, not expired) still blocks; the same operation is not a takeover.
    assert!(abandoned_owner(&f.pointer, &next, live)?.is_none());
    assert!(supersede_abandoned(&f.pointer, &next, live)?.is_none());
    assert!(abandoned_owner(&f.pointer, &f.operation, u64::MAX)?.is_none());
    assert!(active_path.exists());
    files::write_receipt(
        &OpenedDirectory::open(Path::new(&f.operation.locations.state))?,
        &failed_receipt(&f.operation),
    )?;
    let taken = supersede_abandoned(&f.pointer, &next, live)?.expect("failed owner taken over");
    assert_eq!(
        taken,
        Abandoned {
            operation_id: f.operation.operation_id,
            stage: Stage::Prepared,
            failed: true,
        }
    );
    assert!(!active_path.exists());
    let archive = f
        .pointer
        .parent()
        .unwrap()
        .join("setup-history/superseded")
        .join(format!(
            "{}-{}.json",
            f.operation.operation_id,
            files::digest_bytes(&active_bytes)
        ));
    assert_eq!(std::fs::read(archive)?, active_bytes);
    assert!(Owner::observe(&f.pointer)?.is_none());
    assert!(supersede_abandoned(&f.pointer, &next, live)?.is_none());
    Ok(())
}

#[test]
fn an_expired_owner_without_a_readable_receipt_is_taken_over_only_after_expiry() -> Result<()> {
    // A crash or a moved state folder leaves no failure receipt; expiry proves it.
    let f = fixture(false)?;
    let mut owner = admit(&f, false)?;
    owner.ensure_roots()?;
    drop(owner);
    let mut next = f.operation.clone();
    next.operation_id = Incarnation::from_bytes([0x0f; 16]);
    let expiry = f.operation.expires_unix_ms;
    assert!(supersede_abandoned(&f.pointer, &next, expiry - 1)?.is_none());
    let taken = supersede_abandoned(&f.pointer, &next, expiry)?.expect("expired owner");
    assert!(!taken.failed);
    assert_eq!(taken.stage, Stage::Admitted);
    assert!(Owner::observe(&f.pointer)?.is_none());
    Ok(())
}

#[test]
fn clean_break_same_build_purge_allows_fresh_install_custody() -> Result<()> {
    let mut f = fixture(false)?;
    let source = f._owner.path().join("source-canary.txt");
    std::fs::write(&source, b"original source")?;
    let data = Path::new(&f.operation.locations.data);
    let persisted = data.join("predecessor-state");
    std::fs::write(&persisted, b"old private index data")?;
    let mut removing = f.operation.clone();
    removing.operation_id = Incarnation::from_bytes([0x0f; 16]);
    removing.kind = OperationKind::Uninstall;
    removing.acknowledgements.index_reset = true;
    removing.options.delete_indexes = IndexDeletion::Purge;
    let installed = Installed {
        pointer: f.original.pointer.clone(),
        record: f.original.record.clone(),
    };
    let mut removal = Owner::admit(
        &f.pointer,
        &removing,
        removing.created_unix_ms,
        Some(&installed),
        None,
        None,
    )?;
    removal.advance(Stage::Prepared)?;
    removal.retain_before_removal()?;
    std::fs::remove_file(&f.pointer)?;
    std::fs::remove_file(Path::new(&removing.locations.program).join(RECORD_FILE))?;
    assert_eq!(pending_removal(&f.pointer)?, Some(removing.operation_id));
    assert!(abandoned_owner(&f.pointer, &f.operation, removing.expires_unix_ms + 1)?.is_none());
    removal.advance(Stage::RemovalApplied)?;
    let held = removal.pinned_root("data")?.context("fixture data root")?;
    super::super::effects::purge_held(&held, data, &[], &[])?;
    assert!(!persisted.exists());
    let receipt = SetupReceipt {
        schema: SETUP_RECEIPT_SCHEMA.into(),
        operation_id: removing.operation_id,
        operation_sha256: files::digest_bytes(&canonical(&removing)),
        kind: removing.kind,
        expires_unix_ms: removing.expires_unix_ms,
        steps: [
            (SetupPhase::PointerRemoved, "removed"),
            (SetupPhase::RecordRemoved, "removed"),
            (SetupPhase::DataPurged, "purged"),
            (SetupPhase::Complete, "closed"),
        ]
        .into_iter()
        .enumerate()
        .map(|(step, (phase, outcome))| SetupStep {
            phase,
            at_unix_ms: removing.created_unix_ms + step as u64,
            outcome: outcome.into(),
            detail: String::new(),
        })
        .collect(),
        retired: vec![],
        leftovers: vec![],
        failure: None,
        closed: true,
    };
    files::write_receipt(
        &OpenedDirectory::open(Path::new(&removing.locations.state))?,
        &receipt,
    )?;
    removal.settle(&receipt)?;
    drop(removal);
    assert!(pending_removal(&f.pointer)?.is_none());
    assert!(files::setup_receipts_only(Path::new(
        &removing.locations.state
    ))?);
    let unrelated = Path::new(&removing.locations.state).join("unrelated.txt");
    write(&unrelated, b"preserve")?;
    assert!(!files::setup_receipts_only(Path::new(
        &removing.locations.state
    ))?);
    assert_eq!(std::fs::read(unrelated)?, b"preserve");
    assert!(retained_for(&f.pointer, &f.operation.locations)?.is_none());

    let fresh = fixture(true)?;
    f.candidate.record.install_id = fresh.candidate.record.install_id;
    f.candidate.pointer.install_id = fresh.candidate.pointer.install_id;
    f.candidate.pointer.record_sha256 = files::digest_bytes(&canonical(&f.candidate.record));
    assert_eq!(f.candidate.record.version, f.original.record.version);
    assert_eq!(
        canonical(&f.candidate.record.executables),
        canonical(&f.original.record.executables)
    );
    assert_ne!(f.candidate.record.install_id, f.original.record.install_id);
    let authority = f.pointer.parent().context("fixture authority")?;
    let settled_bytes = std::fs::read(authority.join(ACTIVE_FILE))?;
    assert!(Owner::load(&f.pointer, &f.operation)?.is_none());
    assert_eq!(
        std::fs::read(
            authority
                .join("setup-history")
                .join(format!("{}.json", removing.operation_id))
        )?,
        settled_bytes
    );
    let mut successor = admit(&f, true)?;
    successor.ensure_roots()?;
    drop(successor);
    let resumed = Owner::load(&f.pointer, &f.operation)?.context("successor custody")?;
    assert_eq!(
        resumed.active.operation_sha256,
        files::digest_bytes(&canonical(&f.operation))
    );
    assert_eq!(std::fs::read(source)?, b"original source");
    Ok(())
}
