// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::{Sha256Digest, framed_digest},
    install_record::{
        IndexDeletion, InstallRecord, Installer, OperationKind, SETUP_RECEIPT_SCHEMA, SetupPhase,
        SetupStep,
    },
};
use serde_json::{Value, json};
use std::fs;

enum FixtureOwner {
    Temporary(tempfile::TempDir),
    #[cfg(windows)]
    Private(airk_ipc::test_support::PrivateTempDir),
}

impl FixtureOwner {
    fn path(&self) -> &Path {
        match self {
            Self::Temporary(temp) => temp.path(),
            #[cfg(windows)]
            Self::Private(temp) => temp.path(),
        }
    }
}

pub(in crate::setup_role) struct Fixture {
    _owner: FixtureOwner,
    pub(in crate::setup_role) pointer: PathBuf,
    pub(in crate::setup_role) operation: SetupOperation,
    pub(in crate::setup_role) original: InstallationImage,
    candidate: InstallationImage,
}

pub(in crate::setup_role) fn fixture(fresh: bool) -> Result<Fixture> {
    fixture_in(fresh, airk_host::test_support::tempdir()?)
}

#[cfg(windows)]
pub(in crate::setup_role) fn private_fixture(fresh: bool) -> Result<Fixture> {
    use airk_process::user_folders::{KnownFolder, known_folder};

    // The removal kit adds several long components to the fixture path.
    let local = known_folder(KnownFolder::LocalAppData)?;
    let owner = airk_ipc::test_support::PrivateTempDir::new_in(&local)?;
    fixture_with_owner(fresh, FixtureOwner::Private(owner), "i")
}

pub(in crate::setup_role) fn fixture_in(fresh: bool, owner: tempfile::TempDir) -> Result<Fixture> {
    fixture_with_owner(
        fresh,
        FixtureOwner::Temporary(owner),
        "private-installation",
    )
}

fn fixture_with_owner(fresh: bool, owner: FixtureOwner, directory: &str) -> Result<Fixture> {
    let root = owner.path().canonicalize()?.join(directory);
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

pub(in crate::setup_role) fn write(path: &Path, bytes: &[u8]) -> Result<()> {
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
        None,
    )
}

fn legacy_portable(f: &Fixture) -> Installed {
    let mut record = f.original.record.clone();
    record.installed_by.installer = Installer::Portable;
    record.contracts.state = "airk-state/1".into();
    let (service, client) = record.signing.portable_executables();
    record.executables.airk.path = service.into();
    record.executables.airkctl.path = client.into();
    let mut pointer = f.original.pointer.clone();
    pointer.record_sha256 = files::digest_bytes(&canonical(&record));
    Installed { pointer, record }
}

fn write_portable_pair(f: &Fixture, installed: &Installed) -> Result<()> {
    let program = Path::new(&installed.record.locations.program);
    airk_ipc::endpoint::prepare_root(program)?;
    write(&program.join(RECORD_FILE), &canonical(&installed.record))?;
    write(&f.pointer, &canonical(&installed.pointer))
}

fn admit_portable_removal(f: &Fixture, installed: &Installed) -> Result<Owner> {
    for (_, path) in plan::roles(&installed.record.locations) {
        airk_ipc::endpoint::prepare_root(&path)?;
    }
    let mut removal = f.operation.clone();
    removal.kind = OperationKind::Uninstall;
    removal.requested_by = "airkctl".into();
    removal.operation_id = Incarnation::from_bytes([0x63; 16]);
    removal.options.login_startup = false;
    removal.options.start = false;
    removal.options.delete_indexes = IndexDeletion::Keep;
    Owner::admit(
        &f.pointer,
        &removal,
        removal.created_unix_ms,
        Some(installed),
        None,
        None,
        None,
    )
}

fn with_setup_pointer<T>(f: &Fixture, check: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    {
        let _scope = crate::setup_role::in_place_journey::scoped_platform(
            f,
            std::env::current_exe().unwrap(),
        );
        check()
    }
    #[cfg(unix)]
    {
        crate::setup_role::unix_removal_journey::with_pointer(&f.pointer, check)
    }
}

fn legacy_setup_request(f: &Fixture) -> crate::setup_role::SetupRequest {
    crate::setup_role::SetupRequest {
        operation: f.pointer.with_file_name("operation.json"),
        mode: crate::setup_role::SetupMode::Plan,
        wrapper_script: None,
        wrapper_silent: false,
        confirm_settings_reset: false,
        cli_alias: None,
        cli_alias_search_path: None,
        managed_placement: None,
        wait_until: None,
    }
}

fn assert_retired(error: anyhow::Error, file: &Path) {
    let message = format!("{error:#}");
    assert!(
        message.contains("portable_registration_retired"),
        "{message}"
    );
    assert!(message.contains(&file.display().to_string()), "{message}");
}

#[test]
fn portable_start_gate_refuses_without_creating_cache_logs_or_a_lock() -> Result<()> {
    let f = fixture(true)?;
    let installed = legacy_portable(&f);
    write_portable_pair(&f, &installed)?;
    let locations = &installed.record.locations;
    let control = Path::new(&locations.state);
    airk_ipc::endpoint::prepare_root(control)?;
    let error = with_setup_pointer(&f, || crate::setup_role::start_gate(control))
        .err()
        .context("portable startup should refuse")?;
    assert_retired(error, &f.pointer);
    for path in [&locations.cache, &locations.logs] {
        assert!(!Path::new(path).try_exists()?);
    }
    assert!(!f.pointer.with_file_name("install.lock").try_exists()?);
    assert_eq!(fs::read(&f.pointer)?, canonical(&installed.pointer));
    Ok(())
}

#[test]
fn malformed_active_owner_precedes_a_valid_portable_pointer() -> Result<()> {
    let f = fixture(true)?;
    let installed = legacy_portable(&f);
    write_portable_pair(&f, &installed)?;
    let journal = f.pointer.with_file_name(ACTIVE_FILE);
    let malformed = b"{";
    write(&journal, malformed)?;
    let error = crate::setup_role::refuse_retired_portable(&f.pointer).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("setup_owner_refused"), "{message}");
    assert!(
        message.contains(&journal.display().to_string()),
        "{message}"
    );
    assert!(!message.contains("Move only"), "{message}");
    assert_eq!(fs::read(journal)?, malformed);
    assert_eq!(fs::read(f.pointer)?, canonical(&installed.pointer));
    Ok(())
}

#[test]
fn recovery_field_refuses_portable_removal_applied_before_creating_a_lock() -> Result<()> {
    let f = fixture(true)?;
    let installed = legacy_portable(&f);
    let mut owner = admit_portable_removal(&f, &installed)?;
    owner.advance(Stage::Prepared)?;
    owner.advance(Stage::RemovalApplied)?;
    drop(owner);

    let journal = f.pointer.with_file_name(ACTIVE_FILE);
    let before = fs::read(&journal)?;
    let request = legacy_setup_request(&f);
    let error = with_setup_pointer(&f, || {
        crate::setup_role::recovery::emit(
            &request,
            crate::setup_role::RecoveryField::MatchingInnoRemoval,
            crate::setup_role::system_clock,
        )
    })
    .unwrap_err();
    assert_retired(error, &journal);
    assert!(!f.pointer.with_file_name("install.lock").try_exists()?);
    assert!(!f.pointer.try_exists()?);
    assert_eq!(fs::read(journal)?, before);
    Ok(())
}

#[test]
fn removal_lease_query_refuses_portable_journal_before_creating_a_lock() -> Result<()> {
    let f = fixture(true)?;
    let owner = admit_portable_removal(&f, &legacy_portable(&f))?;
    let request = legacy_setup_request(&f);
    write(&request.operation, &canonical(&owner.active.operation))?;
    drop(owner);

    let journal = f.pointer.with_file_name(ACTIVE_FILE);
    let before = fs::read(&journal)?;
    for field in [
        crate::setup_role::RecoveryField::WrapperLockHandle,
        crate::setup_role::RecoveryField::WrapperLeaseHeld,
    ] {
        let error = with_setup_pointer(&f, || {
            crate::setup_role::recovery::emit(&request, field, crate::setup_role::system_clock)
        })
        .unwrap_err();
        assert_retired(error, &journal);
        assert!(!f.pointer.with_file_name("install.lock").try_exists()?);
        assert!(!f.pointer.with_file_name("wrapper.lock").try_exists()?);
    }
    assert_eq!(fs::read(journal)?, before);
    Ok(())
}

#[test]
fn start_state_itself_rejects_retired_portable_records() -> Result<()> {
    let f = fixture(true)?;
    let error = in_place::require_start_state(&legacy_portable(&f).record).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("portable_registration_retired:")
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn unfinished_portable_removal_guidance_omits_unix_resume_instructions() -> Result<()> {
    let f = fixture(true)?;
    let owner = admit_portable_removal(&f, &legacy_portable(&f))?;
    let guidance = owner.unfinished_guidance();
    assert!(guidance.starts_with("This portable registration is retired."));
    assert!(!guidance.contains("airk-setup-"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn wrapper_lease_refuses_portable_registration_before_creating_either_lock() -> Result<()> {
    let f = fixture(true)?;
    write_portable_pair(&f, &legacy_portable(&f))?;
    let request = legacy_setup_request(&f);
    let error = with_setup_pointer(&f, || {
        crate::setup_role::wrapper_lease::exec_script(
            &request,
            crate::setup_role::system_clock,
            None,
        )
    })
    .unwrap_err();
    assert_retired(error, &f.pointer);
    for lock in ["wrapper.lock", "install.lock"] {
        assert!(!f.pointer.with_file_name(lock).try_exists()?);
    }
    Ok(())
}

#[test]
fn placement_journal_with_a_portable_prior_refuses_on_the_journal_first() -> Result<()> {
    let f = fixture(false)?;
    let prior = legacy_portable(&f);
    write_portable_pair(&f, &prior)?;
    let owner = Owner::admit(
        &f.pointer,
        &f.operation,
        f.operation.created_unix_ms,
        Some(&prior),
        Some(f.candidate.clone()),
        None,
        None,
    )?;
    drop(owner);
    let journal = f.pointer.with_file_name(ACTIVE_FILE);
    let before = fs::read(&journal)?;
    let error = crate::setup_role::refuse_retired_portable(&f.pointer).unwrap_err();
    assert_retired(error, &journal);
    assert_eq!(fs::read(journal)?, before);
    assert_eq!(fs::read(f.pointer)?, canonical(&prior.pointer));
    Ok(())
}

#[test]
fn inno_cannot_adopt_a_settled_portable_keep_from_active_or_archived_history() -> Result<()> {
    let f = fixture(true)?;
    let installed = legacy_portable(&f);
    let owner = admit_portable_removal(&f, &installed)?;
    let mut settled = owner.active.clone();
    drop(owner);
    settled.stage = Stage::Settled;
    settled.sequence = 4;
    let journal = f.pointer.with_file_name(ACTIVE_FILE);
    let bytes = canonical(&settled);
    write(&journal, &bytes)?;
    let sample = Path::new(&installed.record.locations.data).join("kept");
    write(&sample, b"original indexes")?;

    let mut install = f.operation.clone();
    install.options.delete_indexes = IndexDeletion::Keep;
    assert!(Owner::kept_removal(&f.pointer, &install, 0, true)?.is_none());
    let detached = DetachedRemoval::find(&f.pointer, &install)?.context("portable custody")?;
    let error = detached.protect_kept_roots(&install.locations).unwrap_err();
    assert!(
        error.to_string().contains("overlaps the kept folder"),
        "{error:#}"
    );
    assert_eq!(fs::read(&journal)?, bytes);
    drop(detached);

    let history = journal.with_file_name("setup-history");
    airk_ipc::endpoint::prepare_root(&history)?;
    let archive = history.join(format!("{}.json", settled.operation.operation_id));
    fs::rename(&journal, &archive)?;
    let error = Owner::kept_removal(&f.pointer, &install, 0, true)
        .err()
        .context("an archived portable Keep must refuse adoption")?;
    assert!(
        error.to_string().contains("archived portable Keep"),
        "{error:#}"
    );
    assert_eq!(fs::read(archive)?, bytes);
    assert_eq!(fs::read(sample)?, b"original indexes");
    Ok(())
}

#[test]
fn keep_settlement_with_deleted_data_and_state_allows_fresh_setup() -> Result<()> {
    let f = fixture(false)?;
    let mut removal = f.operation.clone();
    removal.kind = OperationKind::Uninstall;
    removal.operation_id = Incarnation::from_bytes([0x63; 16]);
    removal.options.delete_indexes = IndexDeletion::Keep;
    let installed = Installed {
        pointer: f.original.pointer.clone(),
        record: f.original.record.clone(),
    };
    let mut active = Owner::admit(
        &f.pointer,
        &removal,
        removal.created_unix_ms,
        Some(&installed),
        None,
        None,
        None,
    )?
    .active
    .clone();
    active.stage = Stage::Settled;
    active.sequence = 4;
    write(&f.pointer.with_file_name(ACTIVE_FILE), &canonical(&active))?;
    fs::remove_file(&f.pointer)?;
    fs::remove_file(Path::new(&removal.locations.program).join(RECORD_FILE))?;
    for path in removal.locations.retained_paths() {
        fs::remove_dir(path)?;
    }

    let mut install = f.operation.clone();
    install.options.delete_indexes = IndexDeletion::Keep;
    assert!(Owner::kept_removal(&f.pointer, &install, 0, true)?.is_none());
    Owner::observe(&f.pointer)?
        .context("missing settled removal")?
        .verify_settled_for_setup(&f.pointer)?;
    Ok(())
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
        None,
    )?;
    assert_eq!(
        Owner::load(&f.pointer, &upgrade)?.unwrap().active.operation,
        upgrade
    );
    Ok(())
}

#[test]
fn fresh_silent_inno_setup_records_alias_opt_out() -> Result<()> {
    use crate::setup_role::{CliAliasSelection, Host, Setup, SetupMode, SetupRequest, VERSION};
    use airk_core::install_record::{Leftover, payload_inventory::PayloadInventory};

    let mut f = fixture(true)?;
    #[cfg(windows)]
    let _platform =
        crate::setup_role::in_place_journey::scoped_platform(&f, std::env::current_exe()?);
    for path in [
        &f.operation.locations.program,
        &f.operation.locations.data,
        &f.operation.locations.state,
        &f.operation.locations.cache,
        &f.operation.locations.logs,
    ] {
        airk_ipc::endpoint::prepare_root(Path::new(path))?;
    }
    let state = PathBuf::from(&f.operation.locations.state);
    f.operation.options.login_startup = true;
    f.operation.options.start = true;
    f.operation.options.skip_path_alias_check = true;
    let record = f.candidate.record.clone();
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
        confirm_settings_reset: false,
        cli_alias: None,
        cli_alias_search_path: None,
        managed_placement: None,
        wait_until: None,
    };
    let original = canonical(&f.operation);
    write(&request.operation, &original)?;
    let operation =
        SetupOperation::decode(&original, f.operation.created_unix_ms).map_err(refusal)?;
    let digest = files::digest_bytes(&original);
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
            pointer: f.original.pointer.clone(),
            record: f.original.record.clone(),
        }),
        clock: || 1_800_000_000_001,
        host: Host::current(),
        readiness: None,
        owner: None,
        purge_control: None,
        purged_data_root: None,
        takeover: None,
    };
    let blocker = setup
        .clean_break_blocker()
        .context("a live predecessor must block fresh setup")?;
    assert!(blocker.starts_with("clean_break_uninstall_required:"));
    setup.existing = None;
    assert!(setup.clean_break_blocker().is_none());
    setup.bind_alias_intent(&request)?;
    request.cli_alias = Some(CliAliasSelection::Auto);
    request.cli_alias_search_path = Some(String::new());
    let refusal = setup.bind_alias_intent(&request).unwrap_err();
    assert!(refusal.to_string().contains("original PATH check opt-out"));
    let candidate = setup.candidate_image()?;
    assert_eq!(candidate.record.locations, f.original.record.locations);
    assert_ne!(candidate.record.install_id, f.original.record.install_id);
    assert_eq!(candidate.record.installed_by.installer, Installer::Inno);
    setup.operation_preflight()?;
    setup.owner = Some(Owner::admit(
        &f.pointer,
        &setup.operation,
        setup.operation.created_unix_ms,
        setup.existing.as_ref(),
        Some(candidate),
        None,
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
            reason: "cli_alias_path_check_skipped: requested by /SKIPPATHALIASCHECK".into(),
            restarts_old_service: false,
        }]
    );
    assert_eq!(std::fs::read(&request.operation)?, original);
    assert!(
        !Path::new(&f.operation.locations.program)
            .join(RECORD_FILE)
            .exists()
    );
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
fn trim_replacement_binds_both_root_sets_and_only_resumes_the_original_request() -> Result<()> {
    let mut fixture = fixture(false)?;
    set_versions(&mut fixture, "1.9.15", "1.9.202")?;
    fixture.original.record.contracts.state = "airk-state/1".into();
    fixture.original.pointer.record_sha256 =
        files::digest_bytes(&canonical(&fixture.original.record));
    let program = PathBuf::from(&fixture.original.record.locations.program);
    let record_path = program.join(RECORD_FILE);
    write(&fixture.pointer, &canonical(&fixture.original.pointer))?;
    write(&record_path, &canonical(&fixture.original.record))?;

    let prior = &fixture.original.record.locations;
    let lost_state = Path::new(&prior.state);
    fs::remove_dir(lost_state)?;
    let retained_data = Path::new(&prior.data).join("predecessor-data");
    write(&retained_data, b"retain original indexes in place")?;

    let namespace = program
        .parent()
        .context("fixture program parent")?
        .join("trim")
        .join(fixture.original.record.install_id.to_string())
        .join("state-3");
    let location = |role, leaf| super::super::display_path(&namespace.join(role).join(leaf));
    fixture.operation.kind = OperationKind::Upgrade;
    fixture.operation.options.delete_indexes = IndexDeletion::Keep;
    fixture.operation.locations = Locations {
        program: prior.program.clone(),
        data: location("data", "indexes"),
        state: location("state", "service"),
        cache: location("cache", "service"),
        logs: location("logs", "service"),
    };
    fixture.candidate.record.locations = fixture.operation.locations.clone();
    fixture.candidate.pointer.record_sha256 =
        files::digest_bytes(&canonical(&fixture.candidate.record));

    let mut owner = admit(&fixture, false)?;
    let admitted = owner.active.clone();
    let prior_roots = admitted
        .prior_roots
        .as_ref()
        .context("previous roots were not bound")?;
    assert_eq!(prior_roots.retained.state, RootObservation::Absent);
    assert_eq!(admitted.selected_roots.program.initial, prior_roots.program);
    assert_eq!(
        admitted.selected_roots.state.initial,
        RootObservation::Absent
    );
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    let prepared = owner.active.clone();
    assert_eq!(prepared.prior_roots, admitted.prior_roots);
    assert!(prepared.selected_roots.state.created.is_some());
    let chosen_state = Path::new(&fixture.operation.locations.state);
    for control in [lost_state, chosen_state] {
        let refusal = startup_allowed(&fixture.pointer, control).unwrap_err();
        assert!(format!("{refusal:#}").contains("installation_in_progress"));
    }
    drop(owner);

    let request = &fixture.operation;
    let mut stale = request.clone();
    stale.options.start = !stale.options.start;
    assert!(
        admission_time(
            &fixture.pointer,
            &stale,
            files::digest_bytes(&canonical(&stale))
        )?
        .is_none()
    );
    assert!(Owner::load(&fixture.pointer, &stale).is_err());
    assert_eq!(
        read_active(&fixture.pointer)?
            .context("prepared owner missing")?
            .0,
        prepared
    );
    let owner =
        Owner::load(&fixture.pointer, request)?.context("original request did not resume")?;
    assert_eq!(
        owner
            .existing(&fixture.pointer)?
            .context("prior program missing")?
            .record,
        fixture.original.record
    );
    write(&record_path, &canonical(&fixture.candidate.record))?;
    assert_eq!(
        owner
            .existing(&fixture.pointer)?
            .context("record-only publication lost prior custody")?
            .record,
        fixture.original.record
    );
    drop(owner);

    write(&fixture.pointer, &canonical(&fixture.candidate.pointer))?;
    let mut resumed =
        Owner::load(&fixture.pointer, request)?.context("published request did not resume")?;
    assert_eq!(
        resumed
            .existing(&fixture.pointer)?
            .context("candidate missing")?
            .record,
        fixture.candidate.record
    );
    resumed.advance(Stage::PairPublished)?;
    assert_eq!(resumed.active.prior_roots, prepared.prior_roots);
    assert_eq!(resumed.active.selected_roots, prepared.selected_roots);
    assert_eq!(
        fs::read(&retained_data)?,
        b"retain original indexes in place"
    );
    assert!(!lost_state.exists());

    // A same-named directory cannot take over the bound candidate namespace.
    drop(resumed);
    let displaced = chosen_state.with_file_name("displaced service");
    fs::rename(chosen_state, &displaced)?;
    airk_ipc::endpoint::prepare_root(chosen_state)?;
    assert!(Owner::load(&fixture.pointer, request).is_err());
    assert_eq!(
        fs::read(&fixture.pointer)?,
        canonical(&fixture.candidate.pointer)
    );
    assert!(displaced.is_dir());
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
            Some(&before),
            None,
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

#[cfg(unix)]
#[test]
fn unix_settled_purge_removes_empty_owned_roots_and_keeps_a_replacement() -> Result<()> {
    let f = fixture(false)?;
    let mut operation = f.operation.clone();
    operation.kind = OperationKind::Uninstall;
    operation.options.delete_indexes = IndexDeletion::Purge;
    operation.acknowledgements.index_reset = true;
    let installed = Installed {
        pointer: f.original.pointer,
        record: f.original.record,
    };
    let mut owner = Owner::admit(
        &f.pointer,
        &operation,
        operation.created_unix_ms,
        Some(&installed),
        None,
        None,
        None,
    )?;
    owner.advance(Stage::Prepared)?;
    fs::remove_file(&f.pointer)?;
    let roots = &operation.locations;
    fs::remove_file(Path::new(&roots.program).join(RECORD_FILE))?;
    owner.advance(Stage::RemovalApplied)?;
    owner.remove_program_root(Path::new(&roots.program))?;
    assert!(!Path::new(&roots.program).exists());

    owner.active.stage = Stage::Settled;
    let log = Path::new(&roots.logs);
    fs::rename(log, log.with_file_name("original-logs"))?;
    airk_ipc::endpoint::prepare_root(log)?;
    assert!(owner.remove_empty_purged_root("logs", log).is_err());
    assert!(log.is_dir());
    for (role, path) in [("data", &roots.data), ("cache", &roots.cache)] {
        owner.remove_empty_purged_root(role, Path::new(path))?;
        assert!(!Path::new(path).exists(), "{path}");
    }
    assert!(Path::new(&roots.state).is_dir());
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

/// An update may register the sign-in entry again only across the version that
/// changed the entry, only for the published installation, and never remove it.
#[test]
fn an_update_may_renew_only_a_changed_sign_in_entry() -> Result<()> {
    for (prior, candidate, renews) in [
        ("1.10.3", "1.10.4", true),
        ("1.10.4", "1.10.4", false),
        ("1.10.4", "1.10.5", false),
    ] {
        let mut f = fixture(false)?;
        f.operation.options.login_startup = false;
        for (image, version) in [(&mut f.original, prior), (&mut f.candidate, candidate)] {
            image.record.version = version.into();
            image.pointer.version = version.into();
            image.pointer.record_sha256 = files::digest_bytes(&canonical(&image.record));
        }
        let record = Path::new(&f.operation.locations.program).join(RECORD_FILE);
        write(&record, &canonical(&f.original.record))?;
        write(&f.pointer, &canonical(&f.original.pointer))?;
        let mut owner = admit(&f, false)?;
        assert_eq!(owner.renews_login(), renews, "{prior} to {candidate}");
        let id = f.candidate.record.install_id;
        owner.ensure_roots()?;
        assert!(owner.authorize_login(id, "register").is_err());
        owner.advance(Stage::Prepared)?;
        assert!(owner.authorize_login(id, "register").is_err());
        write(&record, &canonical(&f.candidate.record))?;
        write(&f.pointer, &canonical(&f.candidate.pointer))?;
        owner.advance(Stage::PairPublished)?;
        for action in ["status", "register"] {
            assert_eq!(
                owner.authorize_login(id, action).is_ok(),
                renews,
                "{prior} to {candidate}: {action}"
            );
        }
        assert!(owner.authorize_login(id, "unregister").is_err());
        let other = Incarnation::from_bytes([0x99; 16]);
        assert!(owner.authorize_login(other, "register").is_err());
    }
    Ok(())
}

/// The setup that installed what a [`published_mac_update`] replaces.
const EARLIER_SETUP: Incarnation = Incarnation::from_bytes([0x0d; 16]);

/// A published Mac update from `prior` to `candidate`, just before it closes.
fn published_mac_update(
    f: &mut Fixture,
    prior: &str,
    candidate: &str,
) -> Result<super::super::Setup> {
    f.operation.options.login_startup = false;
    f.original.record.installed_by.operation_id = EARLIER_SETUP;
    for (image, version) in [(&mut f.original, prior), (&mut f.candidate, candidate)] {
        image.record.version = version.into();
        image.record.contracts.state = super::super::STATE_CONTRACT.into();
        image.pointer.version = version.into();
        image.pointer.record_sha256 = files::digest_bytes(&canonical(&image.record));
    }
    let record = Path::new(&f.operation.locations.program).join(RECORD_FILE);
    write(&record, &canonical(&f.original.record))?;
    write(&f.pointer, &canonical(&f.original.pointer))?;
    let mut owner = admit(f, false)?;
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    write(&record, &canonical(&f.candidate.record))?;
    write(&f.pointer, &canonical(&f.candidate.pointer))?;
    owner.advance(Stage::PairPublished)?;
    let (images, record) = (&f.candidate.record.executables, &f.candidate.record);
    let image = |image: &airk_core::install_record::Executable| json!({"bytes": image.bytes, "sha256": image.sha256});
    let inventory = serde_json::to_vec(&json!({
        "schema": "airk-service-payload/1", "version": candidate, "channel": "stable",
        "target": record.target,
        "executables": {"airk": images.airk.path, "airkctl": images.airkctl.path},
        "files": {&images.airk.path: image(&images.airk), &images.airkctl.path: image(&images.airkctl)},
        "admin_assets": record.admin_assets, "signing": record.signing,
    }))?;
    let mut receipt = failed_receipt(&f.operation);
    receipt.steps.clear();
    receipt.failure = None;
    receipt.closed = false;
    Ok(super::super::Setup {
        receipt,
        operation: f.operation.clone(),
        operation_path: f.pointer.with_file_name("operation.json"),
        mode: plan::Mode::Complete,
        inventory: files::PayloadInventory::decode(&inventory, files::digest_bytes(&inventory))?,
        existing: Some(Installed {
            pointer: f.candidate.pointer.clone(),
            record: f.candidate.record.clone(),
        }),
        clock: || 1_800_000_000_001,
        host: plan::Host::Macos,
        readiness: None,
        owner: Some(owner),
        purge_control: None,
        purged_data_root: None,
        takeover: None,
    })
}

/// What the renewal did: the calls to the entry, then the outcome of each
/// sign-in step in the receipt on disk and the reported lines.
fn renew(
    setup: &mut super::super::Setup,
    answer: Result<bool>,
) -> Result<(usize, Vec<String>, Vec<String>)> {
    let mut calls = 0;
    setup.renew_mac_login(|_, _, _| {
        calls += 1;
        answer
    })?;
    setup.save_receipt()?;
    // Setup starts again from the receipt on disk.
    setup.receipt = files::read_receipt(&setup.state(), &setup.operation.operation_id)?
        .context("receipt missing")?;
    let steps = &setup.receipt.steps;
    Ok((
        calls,
        steps
            .iter()
            .filter(|step| {
                matches!(
                    step.phase,
                    SetupPhase::LoginRegistered | SetupPhase::LoginFailed
                )
            })
            .map(|step| step.outcome.clone())
            .collect(),
        setup
            .receipt
            .leftovers
            .iter()
            .map(|left| format!("{}: {}", left.item, left.reason))
            .collect(),
    ))
}

const LOGIN_NOT_RENEWED: &str = "AIRK sign-in startup: AIRK may not start when you sign in. To update the sign-in setting, run `airk service settings --login off` and then `airk service settings --login on`.";

/// The earlier entry keeps working with the earlier app until the new service
/// has started, so a failed start leaves it alone.
#[test]
fn a_sign_in_entry_is_not_renewed_after_a_failed_start() -> Result<()> {
    let mut f = fixture(false)?;
    let mut setup = published_mac_update(&mut f, "1.10.3", "1.10.4")?;
    setup.readiness = Some(("service_not_healthy".into(), "no answer".into()));
    assert_eq!(renew(&mut setup, Ok(true))?, (0, vec![], vec![]));
    setup.readiness = None;
    setup.receipt.failure = failed_receipt(&f.operation).failure;
    setup.receipt.closed = true;
    assert_eq!(renew(&mut setup, Ok(true))?.0, 0);
    Ok(())
}

#[test]
fn an_interrupted_update_renews_the_sign_in_entry_only_once() -> Result<()> {
    let mut f = fixture(false)?;
    let mut setup = published_mac_update(&mut f, "1.10.3", "1.10.4")?;
    let renewed = vec!["renewed".to_owned()];
    assert_eq!(
        renew(&mut setup, Ok(true))?,
        (1, renewed.clone(), vec![]),
        "first attempt"
    );
    assert_eq!(
        renew(&mut setup, Err(anyhow::anyhow!("already registered")))?,
        (0, renewed, vec![]),
        "after an interruption"
    );
    // An entry that is off leaves nothing to report.
    let mut f = fixture(false)?;
    let mut setup = published_mac_update(&mut f, "1.10.3", "1.10.4")?;
    assert_eq!(renew(&mut setup, Ok(false))?, (1, vec![], vec![]));
    Ok(())
}

/// Only an entry that is on is registered again.
#[test]
fn a_sign_in_entry_that_is_off_stays_off() -> Result<()> {
    use airk_installer::service_manager::MacLoginState::{
        Enabled, NotFound, NotRegistered, RequiresApproval,
    };
    use std::cell::RefCell;
    for (status, registered, renewed, asked) in [
        (Enabled, Enabled, Some(true), &["status", "register"][..]),
        (Enabled, RequiresApproval, None, &["status", "register"]),
        (NotRegistered, Enabled, Some(false), &["status"]),
        (NotFound, Enabled, Some(false), &["status"]),
        (RequiresApproval, Enabled, Some(false), &["status"]),
    ] {
        let calls = RefCell::new(Vec::new());
        let result = super::super::effects::renew_enabled(|action| {
            calls.borrow_mut().push(action.to_owned());
            Ok(if action == "status" {
                status
            } else {
                registered
            })
        });
        assert_eq!(result.ok(), renewed, "{status:?} then {registered:?}");
        assert_eq!(calls.into_inner(), asked, "{status:?} then {registered:?}");
    }
    Ok(())
}

#[test]
fn a_refused_sign_in_renewal_is_told_in_plain_words_until_a_retry_succeeds() -> Result<()> {
    let mut f = fixture(false)?;
    let mut setup = published_mac_update(&mut f, "1.10.3", "1.10.4")?;
    let refused = || {
        Err(anyhow::anyhow!(
            "login_startup_failed: SMAppService registration is NotFound"
        ))
    };
    for _ in 0..2 {
        let (calls, steps, told) = renew(&mut setup, refused())?;
        assert_eq!((calls, told), (1, vec![LOGIN_NOT_RENEWED.to_owned()]));
        assert_eq!(steps, ["login_failed"]);
    }
    let detail = &setup.receipt.steps.last().unwrap().detail;
    assert!(detail.contains("SMAppService registration is NotFound"));
    let (calls, steps, told) = renew(&mut setup, Ok(true))?;
    assert_eq!((calls, told), (1, vec![]));
    assert_eq!(steps, ["login_failed", "renewed"]);
    Ok(())
}

/// A second setup finds the new version in place when the first one failed
/// after publishing it. Only the first one's receipt then says that the entry
/// may still be the earlier one.
#[test]
fn a_setup_after_a_failed_one_renews_the_entry_that_the_failed_one_left() -> Result<()> {
    let step = |phase, outcome: &str| SetupStep {
        phase,
        outcome: outcome.into(),
        at_unix_ms: 1_800_000_000_000,
        detail: String::new(),
    };
    for (name, failed, steps, renews) in [
        (
            "failed start",
            Some(true),
            vec![step(SetupPhase::Started, "failed")],
            true,
        ),
        (
            "interrupted",
            None,
            vec![step(SetupPhase::Started, "started")],
            true,
        ),
        (
            "finished",
            Some(false),
            vec![step(SetupPhase::Complete, "closed")],
            false,
        ),
        (
            "failed after the renewal",
            Some(true),
            vec![step(SetupPhase::LoginRegistered, "renewed")],
            false,
        ),
    ] {
        let mut f = fixture(false)?;
        let mut first = f.operation.clone();
        first.operation_id = EARLIER_SETUP;
        let mut receipt = failed_receipt(&first);
        receipt.closed = failed.is_some();
        if failed != Some(true) {
            receipt.failure = None;
        }
        receipt.steps = steps;
        let state = OpenedDirectory::open(Path::new(&f.operation.locations.state))?;
        files::write_receipt(&state, &receipt)?;
        let mut setup = published_mac_update(&mut f, "1.10.4", "1.10.4")?;
        assert_eq!(
            renew(&mut setup, Ok(true))?.0,
            usize::from(renews),
            "{name}"
        );
        let owner = setup.owner.as_mut().unwrap();
        let id = f.candidate.record.install_id;
        assert_eq!(
            owner.authorize_login(id, "register").is_ok(),
            renews,
            "{name}"
        );
        assert!(owner.authorize_login(id, "unregister").is_err(), "{name}");
    }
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

/// Both Unix wrappers ask for this result after their last step. Only the
/// settled setup of this exact request has one.
#[cfg(unix)]
#[test]
fn unix_setup_reports_completion_only_after_its_own_request_settled() -> Result<()> {
    use super::super::{reuse, unix_removal_journey::with_pointer};
    for (kind, action) in [
        (OperationKind::Install, "install"),
        (OperationKind::Repair, "repair"),
    ] {
        let mut f = fixture(kind == OperationKind::Install)?;
        f.operation.kind = kind;
        f.operation.options.login_startup = false;
        f.operation.options.start = false;
        let mut owner = admit(&f, kind == OperationKind::Install)?;
        owner.ensure_roots()?;
        owner.advance(Stage::Prepared)?;
        files::write_record(
            &owner.pinned_root("program")?.context("program root")?,
            &f.candidate.record,
        )?;
        files::write_pointer(owner.authority(), &f.candidate.pointer)?;
        owner.advance(Stage::PairPublished)?;
        let folder = f.pointer.with_file_name("wrapper");
        airk_ipc::endpoint::prepare_root(&folder)?;
        let request = folder.join("operation-request.json");
        write(&request, &canonical(&f.operation))?;
        let report = || with_pointer(&f.pointer, || reuse::report(&request, false));
        report().expect_err("an unsettled setup was reported complete");
        assert!(!folder.join(reuse::RESULT_FILE).exists());

        let mut receipt = failed_receipt(&f.operation);
        receipt.failure = None;
        receipt.closed = true;
        receipt.steps = [
            (SetupPhase::Placed, "verified"),
            (SetupPhase::RecordWritten, "written"),
            (SetupPhase::PointerWritten, "written"),
            (SetupPhase::Complete, "closed"),
        ]
        .map(|(phase, outcome)| SetupStep {
            phase,
            outcome: outcome.into(),
            at_unix_ms: f.operation.created_unix_ms,
            detail: String::new(),
        })
        .to_vec();
        files::write_receipt(
            &owner.pinned_root("state")?.context("state root")?,
            &receipt,
        )?;
        owner.settle(&receipt)?;
        drop(owner);
        // A resumed wrapper that has only this step left asks again.
        for _ in 0..2 {
            report()?;
            let result: Value =
                serde_json::from_slice(&fs::read(folder.join(reuse::RESULT_FILE))?)?;
            assert_eq!(
                (&result["state"], &result["action"]),
                (&json!("complete"), &json!(action))
            );
            assert_eq!(result["installed"]["version"], f.candidate.record.version);
        }
        let mut other = f.operation.clone();
        other.operation_id = Incarnation::from_bytes([0x57; 16]);
        write(&request, &canonical(&other))?;
        report().expect_err("another request was reported complete");
    }
    Ok(())
}

#[test]
fn terminal_login_completion_allows_native_takeover() -> Result<()> {
    for (complete, failure) in [
        (true, "login_startup_failed"),
        (true, "service_not_healthy"),
        (false, "login_startup_failed"),
    ] {
        let mut f = fixture(false)?;
        f.operation.options.login_startup = true;
        f.operation.options.start = true;
        let mut owner = admit(&f, false)?;
        owner.ensure_roots()?;
        owner.advance(Stage::Prepared)?;
        files::write_record(
            &owner.pinned_root("program")?.context("program root")?,
            &f.candidate.record,
        )?;
        files::write_pointer(owner.authority(), &f.candidate.pointer)?;
        owner.advance(Stage::PairPublished)?;
        let mut receipt = failed_receipt(&f.operation);
        receipt.failure.as_mut().unwrap().code = failure.into();
        receipt.closed = complete;
        let at = f.operation.created_unix_ms;
        receipt.steps = [
            (SetupPhase::Placed, "verified"),
            (SetupPhase::RecordWritten, "written"),
            (SetupPhase::PointerWritten, "written"),
            (SetupPhase::LoginFailed, "login_failed"),
            (SetupPhase::Started, "started"),
            (SetupPhase::Healthy, "healthy"),
        ]
        .map(|(phase, outcome)| SetupStep {
            phase,
            outcome: outcome.into(),
            at_unix_ms: at,
            detail: String::new(),
        })
        .to_vec();
        if complete {
            receipt.steps.push(SetupStep {
                phase: SetupPhase::Complete,
                outcome: "closed".into(),
                at_unix_ms: at,
                detail: String::new(),
            });
        } else {
            receipt.failure = None;
        }
        files::write_receipt(
            &owner.pinned_root("state")?.context("state root")?,
            &receipt,
        )?;
        let active = canonical(&owner.active);
        let active_path = f.pointer.with_file_name(ACTIVE_FILE);
        drop(owner);
        let mut next = f.operation.clone();
        next.operation_id = Incarnation::from_bytes([0x57; 16]);
        if complete && failure == "login_startup_failed" {
            assert!(abandoned_owner(&f.pointer, &next, u64::MAX)?.is_none());
            ordinary_management_allowed(&f.pointer)?;
            assert!(!startup_allowed(
                &f.pointer,
                Path::new(&f.operation.locations.state)
            )?);
            assert_eq!(
                airk_ipc::install_reader::completed_inventory(&f.pointer, &f.candidate)?,
                Some(f.operation.payload_inventory_sha256),
            );
            assert!(Owner::observe_replacement(&f.pointer, &next)?.is_none());
            assert_eq!(fs::read(&active_path)?, active);
            assert!(Owner::load(&f.pointer, &next)?.is_none());
            assert!(!active_path.exists());
            assert_eq!(
                airk_ipc::install_reader::completed_inventory(&f.pointer, &f.candidate)?,
                Some(f.operation.payload_inventory_sha256),
            );
        } else {
            assert!(ordinary_management_allowed(&f.pointer).is_err());
            assert!(Owner::load(&f.pointer, &next).is_err());
            assert_eq!(fs::read(&active_path)?, active);
            let takeover = supersede_abandoned(&f.pointer, &next, u64::MAX)?
                .context("failed or expired published setup can be superseded")?;
            assert_eq!(takeover.stage, Stage::PairPublished);
            assert_eq!(takeover.failed, complete);
            assert!(!active_path.exists());
            let name = format!(
                "{}-{}.json",
                takeover.operation_id,
                files::digest_bytes(&active)
            );
            assert_eq!(
                fs::read(
                    f.pointer
                        .with_file_name("setup-history")
                        .join("superseded")
                        .join(name)
                )?,
                active
            );
            assert_eq!(
                files::read_installation_at_pointer(&f.pointer, false)?
                    .context("preserved pair")?
                    .record,
                f.candidate.record
            );
        }
    }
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
fn failed_prepared_unix_replacement_refuses_foreign_operation_takeover() -> Result<()> {
    for (requester, installer) in [
        ("install-sh", Installer::InstallSh),
        ("dmg", Installer::Dmg),
    ] {
        let mut f = fixture(false)?;
        f.operation.kind = OperationKind::Upgrade;
        f.operation.requested_by = requester.into();
        for image in [&mut f.original, &mut f.candidate] {
            image.record.installed_by.installer = installer;
            image.pointer.record_sha256 = files::digest_bytes(&canonical(&image.record));
            image.validate().map_err(refusal)?;
        }
        write(&f.pointer, &canonical(&f.original.pointer))?;
        write(
            &Path::new(&f.original.record.locations.program).join(RECORD_FILE),
            &canonical(&f.original.record),
        )?;
        let mut owner = admit(&f, false)?;
        owner.ensure_roots()?;
        owner.advance(Stage::Prepared)?;
        drop(owner);
        files::write_receipt(
            &OpenedDirectory::open(Path::new(&f.operation.locations.state))?,
            &failed_receipt(&f.operation),
        )?;
        let mut next = f.operation.clone();
        next.operation_id = Incarnation::from_bytes([0x0f; 16]);
        assert!(
            abandoned_owner(&f.pointer, &next, f.operation.created_unix_ms)?.is_none(),
            "{requester} replacement failure must resume the exact operation"
        );
        assert!(supersede_abandoned(&f.pointer, &next, f.operation.created_unix_ms)?.is_none());
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn unfinished_legacy_unix_removal_names_the_exact_saved_image_and_request() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let mut f = fixture(false)?;
    let record = &mut f.original.record;
    record.version = "1.9.0".into();
    record.executables.airk.sha256 = files::digest_bytes(b"old setup image");
    record.executables.airk.bytes = b"old setup image".len() as u64;
    f.original.pointer.record_sha256 = files::digest_bytes(&canonical(record));
    write(&f.pointer, &canonical(&f.original.pointer))?;
    write(
        &Path::new(&record.locations.program).join(RECORD_FILE),
        &canonical(record),
    )?;

    let mut removal = f.operation.clone();
    removal.kind = OperationKind::Uninstall;
    removal.requested_by = "airkctl".into();
    removal.options.delete_indexes = IndexDeletion::Purge;
    removal.acknowledgements.index_reset = true;
    let recovery = f
        .pointer
        .parent()
        .unwrap()
        .join("removal-operations")
        .join(format!("airk-setup-{}", removal.operation_id));
    let executable = recovery
        .join("recovery-program")
        .join(&record.executables.airk.path);
    airk_ipc::endpoint::prepare_root(executable.parent().unwrap())?;
    write(&executable, b"old setup image")?;
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755))?;
    let inventory = serde_json::to_vec(&json!({
        "schema": "airk-service-payload/1",
        "version": "1.9.0",
        "channel": record.channel,
        "target": record.target,
        "executables": {"airk": record.executables.airk.path, "airkctl": record.executables.airkctl.path},
        "files": {
            &record.executables.airk.path: {"sha256": record.executables.airk.sha256, "bytes": record.executables.airk.bytes},
            &record.executables.airkctl.path: {"sha256": record.executables.airkctl.sha256, "bytes": record.executables.airkctl.bytes},
        },
        "admin_assets": record.admin_assets,
        "signing": record.signing,
    }))?;
    removal.payload_inventory_sha256 = files::digest_bytes(&inventory);
    write(&recovery.join("payload-inventory.json"), &inventory)?;
    let original = recovery.join("operation.json");
    write(&original, &canonical(&removal))?;
    let installed = Installed {
        pointer: f.original.pointer,
        record: f.original.record,
    };
    let owner = Owner::admit(
        &f.pointer,
        &removal,
        removal.created_unix_ms,
        Some(&installed),
        None,
        None,
        None,
    )?;
    let command = format!(
        "'{}' __airk_role setup --operation '{}'",
        executable.display(),
        original.display()
    );
    assert!(owner.unfinished_guidance().contains(&command));
    fs::write(&executable, b"changed image")?;
    let guidance = owner.unfinished_guidance();
    assert!(!guidance.contains(&command));
    assert!(guidance.contains(&executable.display().to_string()));
    assert!(guidance.contains("bytes differ from the original installation"));
    Ok(())
}

#[test]
fn closed_legacy_removal_is_superseded_only_if_its_receipt_proves_no_drain() -> Result<()> {
    for locked in [false, true] {
        let f = fixture(false)?;
        let mut removal = f.operation.clone();
        removal.kind = OperationKind::Uninstall;
        removal.options.start = false;
        let installed = Installed {
            pointer: f.original.pointer,
            record: f.original.record,
        };
        let owner = Owner::admit(
            &f.pointer,
            &removal,
            removal.created_unix_ms,
            Some(&installed),
            None,
            None,
            None,
        )?;
        assert_eq!(owner.active.stage, Stage::Admitted);
        drop(owner);
        let active_path = f.pointer.parent().unwrap().join(ACTIVE_FILE);
        let original = fs::read(&active_path)?;
        let mut receipt = failed_receipt(&removal);
        receipt.steps.clear();
        if locked {
            receipt.steps.push(SetupStep {
                phase: SetupPhase::Locked,
                at_unix_ms: removal.created_unix_ms,
                outcome: "locked".into(),
                detail: String::new(),
            });
        }
        files::write_receipt(
            &OpenedDirectory::open(Path::new(&removal.locations.state))?,
            &receipt,
        )?;
        let mut next = f.operation;
        next.operation_id = Incarnation::from_bytes([0x0f; 16]);
        let takeover = supersede_abandoned(&f.pointer, &next, removal.created_unix_ms);
        if locked {
            let error = format!("{:#}", takeover.unwrap_err());
            assert!(error.contains(
                "cannot verify that the earlier removal left the installation unchanged"
            ));
            assert_eq!(fs::read(active_path)?, original);
        } else {
            let found = takeover?.context("unstarted removal was not superseded")?;
            assert!(found.removal && found.failed);
            assert!(!active_path.exists());
        }
    }
    Ok(())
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
            removal: false,
            replacement: true,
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

#[cfg(windows)]
#[test]
fn windows_purge_admits_a_record_with_noncanonical_control_path() -> Result<()> {
    use super::super::{Setup, plan};
    use airk_core::install_record::payload_inventory::PayloadInventory;
    use airk_store::service::{
        ProjectLease, ServiceLease, collection::Collection, data_scope, registry::ServiceRegistry,
    };

    let mut f = fixture(false)?;
    let control = Path::new(&f.operation.locations.state).join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let raw_state = format!("{}/control", f.operation.locations.state);
    let control = control.canonicalize()?;
    assert_ne!(Path::new(&raw_state), control);

    let data = Path::new(&f.operation.locations.data).canonicalize()?;
    let source = f._owner.path().canonicalize()?.join("source");
    std::fs::create_dir(&source)?;
    std::fs::write(source.join("original.txt"), b"retained source bytes")?;

    let namespace = Incarnation::from_bytes([91; 16]);
    let service = ServiceLease::acquire(&control)?;
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    data_scope::bind(&data, &control, namespace)?;
    let registration = airk_core::service::ProjectRegistration::new(
        source.to_str().context("fixture source path")?.into(),
        data.to_str().context("fixture data path")?.into(),
        "fixture-index".into(),
    )?;
    registry.register(&registration)?;
    let mut project = ProjectLease::acquire(&control, registration.binding)?;
    registry.admit_worker(&mut project)?;
    registry.record_watch_roots(&project, &[])?;
    let collection = Collection::initialize(
        &data,
        &registration.root,
        &registration.collection,
        Incarnation::from_bytes([92; 16]),
    )?;
    drop(collection.selected_store()?.lock()?);
    drop(project);
    drop(registry);
    drop(service);

    let refused = data_scope::validate_clean_break_storage(
        &data,
        Path::new(&raw_state),
        namespace,
        std::slice::from_ref(&registration),
    )
    .unwrap_err();
    assert!(refused.to_string().contains("native setup path changed"));

    f.original.record.locations.state = raw_state;
    f.original.record.installed_by.installer = Installer::Portable;
    f.original.record.executables.airk.path = "runtime/airksvc.exe".into();
    f.original.record.executables.airkctl.path = "runtime/airk.exe".into();
    f.original.pointer.record_sha256 = files::digest_bytes(&canonical(&f.original.record));
    f.original.validate().map_err(refusal)?;
    write(&f.pointer, &canonical(&f.original.pointer))?;
    write(
        &Path::new(&f.original.record.locations.program).join(RECORD_FILE),
        &canonical(&f.original.record),
    )?;

    let record = &f.original.record;
    let inventory_bytes = serde_json::to_vec(&json!({
        "schema": "airk-service-payload/1",
        "version": record.version,
        "channel": "stable",
        "target": record.target,
        "executables": {"airk":"runtime/airksvc.exe", "airkctl":"runtime/airk.exe"},
        "files": {
            "runtime/airksvc.exe": { "bytes": record.executables.airk.bytes, "sha256": record.executables.airk.sha256 },
            "runtime/airk.exe": { "bytes": record.executables.airkctl.bytes, "sha256": record.executables.airkctl.sha256 }
        },
        "admin_assets": record.admin_assets,
        "signing": record.signing,
    }))?;
    let mut operation = f.operation;
    operation.kind = OperationKind::Uninstall;
    operation.requested_by = "airkctl".into();
    operation.locations = record.locations.clone();
    operation.options.login_startup = false;
    operation.options.start = false;
    operation.options.delete_indexes = IndexDeletion::Purge;
    operation.acknowledgements.index_reset = true;
    operation.payload_inventory_sha256 = files::digest_bytes(&inventory_bytes);
    let inventory = PayloadInventory::decode(&inventory_bytes, operation.payload_inventory_sha256)?;
    let installed = Installed {
        pointer: f.original.pointer,
        record: f.original.record,
    };
    let owner = Owner::admit(
        &f.pointer,
        &operation,
        operation.created_unix_ms,
        Some(&installed),
        None,
        None,
        None,
    )?;
    let mut setup = Setup {
        receipt: SetupReceipt {
            schema: SETUP_RECEIPT_SCHEMA.into(),
            operation_id: operation.operation_id,
            operation_sha256: files::digest_bytes(&canonical(&operation)),
            kind: operation.kind,
            expires_unix_ms: operation.expires_unix_ms,
            steps: vec![],
            retired: vec![],
            leftovers: vec![],
            failure: None,
            closed: false,
        },
        operation,
        operation_path: f.pointer.with_file_name("operation.json"),
        mode: plan::Mode::Complete,
        inventory,
        existing: Some(installed),
        clock: || 1_800_000_000_001,
        host: plan::Host::Windows,
        readiness: None,
        owner: Some(owner),
        purge_control: None,
        purged_data_root: None,
        takeover: None,
    };
    setup.bind_purge_control()?;
    assert_eq!(setup.purge_control.as_deref(), Some(control.as_path()));
    setup.lock()?;
    assert!(setup.receipt.reached(SetupPhase::Locked));
    let data_pin = setup
        .owner
        .as_ref()
        .unwrap()
        .pinned_root("data")?
        .context("admitted data root")?;
    assert!(super::super::effects::purge_held(&data_pin, &data, &[], &[])? > 0);
    assert!(std::fs::read_dir(&data)?.next().is_none());
    assert_eq!(
        std::fs::read(source.join("original.txt"))?,
        b"retained source bytes"
    );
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
        None,
    )?;
    removal.advance(Stage::Prepared)?;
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

#[cfg(windows)]
fn predecessor_record_fixture(schema: &str) -> Result<Fixture> {
    let mut f = fixture(false)?;
    let base = f._owner.path().canonicalize()?;
    let base = PathBuf::from(base.to_str().unwrap().trim_start_matches(r"\\?\"));
    let service = base.join("AIRK Service");
    let arm = |name: &str| -> Result<String> {
        let path = service.join(name);
        airk_ipc::endpoint::prepare_root(&path)?;
        Ok(path.to_string_lossy().into_owned())
    };
    let locations = Locations {
        program: arm("program")?,
        data: arm("data/indexes")?,
        state: arm("state/service")?,
        cache: arm("cache/service")?,
        logs: arm("logs/service")?,
    };
    let pointer_parent = base.join("AIRK").join("install-pointer");
    airk_ipc::endpoint::prepare_root(&pointer_parent)?;
    f.pointer = pointer_parent.join("current.json");
    f.operation.locations = locations.clone();
    f.original.pointer.program = locations.program.clone();
    f.original.record.locations = locations;
    f.original.record.schema = schema.into();
    f.original.record.version = "1.8.213".into();
    f.original.record.executables.airk.path = "service/airk.exe".into();
    f.original.record.executables.airkctl.path = "bin/airkctl.exe".into();
    f.original.pointer.version = f.original.record.version.clone();
    f.original.pointer.record_sha256 = files::digest_bytes(&canonical(&f.original.record));
    write(&f.pointer, &canonical(&f.original.pointer))?;
    write(
        &Path::new(&f.original.record.locations.program).join(RECORD_FILE),
        &canonical(&f.original.record),
    )?;
    Ok(f)
}

#[cfg(windows)]
#[test]
fn a_live_schema_one_predecessor_must_be_uninstalled_first() -> Result<()> {
    use super::super::settled_predecessor;

    let f = predecessor_record_fixture("airk-install-record/1")?;
    let program = Path::new(&f.original.record.locations.program);
    let executable = program.join("unins000.exe");
    let data = program.join("unins000.dat");
    let state = Path::new(&f.original.record.locations.state).join("existing-index");
    write(&executable, b"fixture uninstaller")?;
    write(&data, b"fixture uninstaller data")?;
    write(&state, b"fixture index")?;

    // Discovery gates both the review and the retirement.
    let Err(error) = settled_predecessor::inspect(&f.pointer) else {
        panic!("a live schema-1 predecessor must require its original uninstall");
    };
    let message = error.to_string();
    assert!(message.starts_with("predecessor_uninstall_required: AIRK Service 1.8.213"));
    assert!(message.contains("Windows Settings or with its original uninstaller"));
    assert!(message.contains("then run AIRK Setup again"));
    assert_eq!(std::fs::read(&f.pointer)?, canonical(&f.original.pointer));
    assert_eq!(
        std::fs::read(program.join(RECORD_FILE))?,
        canonical(&f.original.record)
    );
    assert_eq!(std::fs::read(executable)?, b"fixture uninstaller");
    assert_eq!(std::fs::read(data)?, b"fixture uninstaller data");
    assert_eq!(std::fs::read(state)?, b"fixture index");
    Ok(())
}

#[cfg(windows)]
#[test]
fn a_settled_predecessor_uninstall_is_archived_and_its_files_stay() -> Result<()> {
    use super::super::settled_predecessor;
    use airk_core::install_record::inno_handoff::{
        HANDOFF_FILE, HANDOFF_SCHEMA, InnoHandoff, ORIGINAL_OPERATION,
    };

    let f = predecessor_record_fixture("airk-install-record/1")?;
    let mut removal = f.operation.clone();
    removal.kind = OperationKind::Uninstall;
    removal.operation_id = Incarnation::from_bytes([0x52; 16]);
    removal.options.delete_indexes = IndexDeletion::Keep;
    // Capture the fixture directory IDs through the native owner. The old
    // record and its digest then replace the current-format setup authority.
    let mut installed_at_fixture = Installed {
        pointer: f.original.pointer.clone(),
        record: f.original.record.clone(),
    };
    installed_at_fixture.record.schema = airk_core::install_record::RECORD_SCHEMA.into();
    installed_at_fixture.record.executables.airk.path = "service/airksvc.exe".into();
    installed_at_fixture.record.executables.airkctl.path = "bin/airk.exe".into();
    installed_at_fixture.pointer.record_sha256 =
        files::digest_bytes(&canonical(&installed_at_fixture.record));
    let owner = Owner::admit(
        &f.pointer,
        &removal,
        removal.created_unix_ms,
        Some(&installed_at_fixture),
        None,
        None,
        None,
    )?;
    let mut active = owner.active.clone();
    drop(owner);
    active.stage = Stage::Settled;
    active.sequence = 4;
    active.target = Target::Remove {
        installation: Box::new(f.original.clone()),
    };
    let active_bytes = canonical(&active);
    let authority = f.pointer.parent().unwrap();
    write(&authority.join(ACTIVE_FILE), &active_bytes)?;
    std::fs::remove_file(&f.pointer)?;
    crate::setup_role::refuse_retired_portable(&f.pointer)?;
    let program = Path::new(&f.original.record.locations.program);
    std::fs::remove_file(program.join(RECORD_FILE))?;
    let receipt = SetupReceipt {
        schema: SETUP_RECEIPT_SCHEMA.into(),
        operation_id: removal.operation_id,
        operation_sha256: files::digest_bytes(&canonical(&removal)),
        kind: removal.kind,
        expires_unix_ms: removal.expires_unix_ms,
        steps: [
            SetupPhase::PointerRemoved,
            SetupPhase::RecordRemoved,
            SetupPhase::Complete,
        ]
        .into_iter()
        .enumerate()
        .map(|(index, phase)| SetupStep {
            phase,
            at_unix_ms: removal.created_unix_ms + index as u64,
            outcome: if phase == SetupPhase::Complete {
                "closed"
            } else {
                "removed"
            }
            .into(),
            detail: String::new(),
        })
        .collect(),
        retired: vec![],
        leftovers: vec![],
        failure: None,
        closed: true,
    };
    let state = Path::new(&removal.locations.state);
    files::write_receipt(&OpenedDirectory::open(state)?, &receipt)?;
    let handoff = InnoHandoff {
        schema: HANDOFF_SCHEMA.into(),
        install_id: f.original.record.install_id,
        operation_id: f.original.record.installed_by.operation_id,
        version: f.original.record.version.clone(),
        capability: ORIGINAL_OPERATION.into(),
        uninstaller: airk_core::install_record::Executable {
            path: "unins000.exe".into(),
            sha256: files::digest_bytes(b"original signed uninstaller"),
            bytes: 27,
        },
        data: airk_core::install_record::Executable {
            path: "unins000.dat".into(),
            sha256: files::digest_bytes(b"original tracked file list"),
            bytes: 26,
        },
    };
    write(&program.join(HANDOFF_FILE), &canonical(&handoff))?;
    let log = Path::new(&removal.locations.logs).join("old.log");
    let state_file = state.join("old-owned-state.json");
    let source = f._owner.path().join("original-source.txt");
    std::fs::write(&log, b"old log")?;
    std::fs::write(&state_file, b"old private state")?;
    std::fs::write(&source, b"original source")?;
    for folder in ["retained", "setup-history"] {
        airk_ipc::endpoint::prepare_root(&authority.join(folder))?;
        write(
            &authority.join(folder).join("earlier.json"),
            b"original history",
        )?;
    }
    let strict = admission_time(
        &f.pointer,
        &f.operation,
        files::digest_bytes(&canonical(&f.operation)),
    )
    .unwrap_err();
    assert!(strict.to_string().contains("install_file_unknown_schema"));
    let predecessor =
        settled_predecessor::inspect(&f.pointer)?.context("settled schema-1 removal")?;
    assert!(predecessor.disclosure().contains("1.8.213 was uninstalled"));
    assert!(predecessor.require_token(&"0".repeat(64)).is_err());
    predecessor.require_token(&f.original.pointer.record_sha256.to_string())?;

    // An uninstall that has not settled keeps its slot.
    active.stage = Stage::RemovalApplied;
    write(&authority.join(ACTIVE_FILE), &canonical(&active))?;
    let Err(error) = settled_predecessor::inspect(&f.pointer) else {
        panic!("an unsettled uninstall must refuse");
    };
    assert!(
        error.to_string().starts_with("setup_owner_refused: "),
        "{error}"
    );
    write(&authority.join(ACTIVE_FILE), &active_bytes)?;

    // A program file that the original uninstaller left behind stops Setup.
    let foreign = program.join("notes.txt");
    write(&foreign, b"left by the original uninstaller")?;
    let error = predecessor.archive().unwrap_err().to_string();
    assert!(error.contains("unrecognized program files"), "{error}");
    assert_eq!(std::fs::read(authority.join(ACTIVE_FILE))?, active_bytes);
    std::fs::remove_file(foreign)?;

    settled_predecessor::inspect(&f.pointer)?
        .context("settled schema-1 removal")?
        .archive()?;
    assert_eq!(std::fs::read(&state_file)?, b"old private state");
    assert_eq!(std::fs::read(&log)?, b"old log");
    assert!(!program.join(HANDOFF_FILE).exists());
    assert_eq!(std::fs::read(&source)?, b"original source");
    assert_eq!(
        files::read_receipt(state, &removal.operation_id)?,
        Some(receipt)
    );
    assert!(!authority.join(ACTIVE_FILE).exists());
    assert_eq!(
        std::fs::read(
            authority
                .join("setup-history")
                .join(format!("{}.json", removal.operation_id))
        )?,
        active_bytes,
    );
    for folder in ["retained", "setup-history"] {
        assert_eq!(
            std::fs::read(authority.join(folder).join("earlier.json"))?,
            b"original history"
        );
    }
    assert!(settled_predecessor::inspect(&f.pointer)?.is_none());
    assert!(pending_removal(&f.pointer)?.is_none());
    Ok(())
}

#[cfg(windows)]
#[test]
fn a_predecessor_with_an_unknown_record_is_refused() -> Result<()> {
    use super::super::settled_predecessor;
    let f = predecessor_record_fixture("airk-install-record/unknown")?;
    let Err(error) = settled_predecessor::inspect(&f.pointer) else {
        panic!("unknown record must refuse");
    };
    assert!(error.to_string().contains("install_file_unknown_schema"));
    assert!(error.to_string().contains("original AIRK uninstaller"));
    assert_eq!(std::fs::read(&f.pointer)?, canonical(&f.original.pointer));
    Ok(())
}

#[cfg(windows)]
#[test]
fn a_schema_two_installation_is_no_settled_predecessor() -> Result<()> {
    use super::super::settled_predecessor;

    let f = fixture(false)?;
    let owner = admit(&f, false)?;
    let mut active = owner.active.clone();
    drop(owner);
    active.stage = Stage::Settled;
    active.sequence = 4;
    let active_bytes = canonical(&active);
    let active_path = f.pointer.with_file_name(ACTIVE_FILE);
    let record_path = Path::new(&f.candidate.record.locations.program).join(RECORD_FILE);
    let pointer_bytes = canonical(&f.candidate.pointer);
    let record_bytes = canonical(&f.candidate.record);
    write(&active_path, &active_bytes)?;
    write(&f.pointer, &pointer_bytes)?;
    write(&record_path, &record_bytes)?;
    let index = Path::new(&f.candidate.record.locations.data).join("index-canary");
    write(&index, b"current-format index")?;

    assert!(settled_predecessor::inspect(&f.pointer)?.is_none());

    assert_eq!(std::fs::read(active_path)?, active_bytes);
    assert_eq!(std::fs::read(&f.pointer)?, pointer_bytes);
    assert_eq!(std::fs::read(record_path)?, record_bytes);
    assert_eq!(std::fs::read(index)?, b"current-format index");
    Ok(())
}

pub(in crate::setup_role) struct MetadataReadiness;
impl airk_store::service::registry::catalog::genesis::activation::AuthorityV1ReadinessProducer
    for MetadataReadiness
{
    fn required_predecessor_identities(&self) -> Result<Vec<Sha256Digest>> {
        Ok(Vec::new())
    }

    fn qualify(
        &self,
        expected: &airk_store::service::registry::catalog::genesis::activation::AuthorityV1CandidateObservation,
    ) -> Result<
        airk_store::service::registry::catalog::genesis::activation::AuthorityV1NativeQualification,
    > {
        Ok(airk_store::service::registry::catalog::genesis::activation::AuthorityV1NativeQualification {
            candidate: expected.clone(),
            predecessor_refusals: Vec::new(),
        })
    }
}

#[test]
fn purge_accepts_a_retired_catalog_index_with_a_retained_exclusion() -> Result<()> {
    use airk_core::{
        catalog_fences::{FencePlan, FencePreparation, WorkerDrainObligation},
        catalog_management::{CatalogOperation, CatalogRequest, catalog_operation_id},
        catalog_source_change::IndexRetirementReason,
        index_catalog::{DenyId, IndexId, PathScope, ScopeAtom, SourceRootId},
        service::{ProjectRegistration, RequestKey},
        service_configuration::{ConfigurationRequest, ProjectConfiguration},
        source_policy::{PolicyChange, SourcePolicy, SourceRoot},
    };
    use airk_store::service::{
        ServiceLease,
        collection::Collection,
        data_scope,
        registry::{ServiceRegistry, catalog::genesis::CatalogGenesis},
    };

    let f = fixture(false)?;
    let locations = &f.original.record.locations;
    let control = Path::new(&locations.state).canonicalize()?;
    let root = f.pointer.parent().unwrap().parent().unwrap();
    let source = root.join("excluded-index-source");
    let external = root.join("separately-selected-index");
    let owned_source = root.join("owned-index-source");
    for path in [&source, &owned_source] {
        airk_ipc::endpoint::prepare_root(path)?;
    }
    write(&source.join("private.txt"), b"preserve excluded source")?;
    let registration = ProjectRegistration::new(
        source.canonicalize()?.to_string_lossy().into_owned(),
        airk_host::user_paths::canonical_location(&external)?
            .to_string_lossy()
            .into_owned(),
        "external-fixture".into(),
    )?;
    let internal = ProjectRegistration::new(
        owned_source.canonicalize()?.to_string_lossy().into_owned(),
        Path::new(&locations.data)
            .canonicalize()?
            .to_string_lossy()
            .into_owned(),
        "internal-fixture".into(),
    )?;
    let mut genesis = CatalogGenesis::begin(
        ServiceLease::acquire(&control)?,
        Sha256Digest::from_bytes([0x71; 32]),
        Incarnation::from_bytes([0x72; 16]),
    )?;
    genesis.initialize()?;
    genesis
        .record_authority_v1_readiness(Incarnation::from_bytes([0x73; 16]), &MetadataReadiness)?;
    let namespace = genesis.settle_authority_v1()?.namespace;
    drop(genesis);

    let index = IndexId::from_identity(Incarnation::from_bytes([0x74; 16]));
    let source_id = SourceRootId::from_identity(Incarnation::from_bytes([0x75; 16]));
    {
        // Seed legacy-backed indexes into the activated catalog. The policy
        // change and retirement below go through their real fenced APIs.
        let mut db = rusqlite::Connection::open(control.join("service-1.4.sqlite3"))?;
        let tx = db.transaction()?;
        for (row, id, source, name) in [
            (&registration, index, source_id, "External review fixture"),
            (
                &internal,
                IndexId::from_identity(Incarnation::from_bytes([0x7c; 16])),
                SourceRootId::from_identity(Incarnation::from_bytes([0x7d; 16])),
                "Internal review fixture",
            ),
        ] {
            tx.execute(
                "INSERT INTO projects(binding,payload,epoch,paused,registered) VALUES(?1,?2,1,0,1)",
                rusqlite::params![row.binding.to_string(), serde_json::to_vec(row)?],
            )?;
            tx.execute(
                "INSERT INTO index_definitions(id,legacy_binding,active_registration,backing_root,data_root,namespace,collection,name,definition_revision,source_revision,tombstone,policy_epoch,source_import_state) VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,?6,1,1,0,0,'complete')",
                rusqlite::params![id.to_string(), row.binding.to_string(), row.root, row.data_root, row.collection, name],
            )?;
            tx.execute(
                "INSERT INTO index_sources(id,index_id,canonical_path,owner,enabled) VALUES(?1,?2,?3,1,1)",
                rusqlite::params![source.to_string(), id.to_string(), row.root],
            )?;
        }
        tx.commit()?;
    }
    let owned_data = Path::new(&internal.data_root);
    data_scope::bind(owned_data, &control, namespace)?;
    drop(Collection::initialize(
        owned_data,
        &internal.root,
        &internal.collection,
        Incarnation::from_bytes([0x76; 16]),
    )?);
    let lease = ServiceLease::acquire(&control)?;
    let mut registry = ServiceRegistry::open_for_service(&lease, namespace)?;
    let definition = registry
        .catalog_index_for_binding(registration.binding)?
        .context("external catalog index")?;
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let key = RequestKey {
        namespace,
        epoch,
        nonce: Incarnation::from_bytes([0x77; 16]),
    };
    let caller = Incarnation::from_bytes([0x78; 16]);
    let selector = ScopeAtom {
        source_root_id: source_id,
        kind: PathScope::Exact,
        path: "private.txt".into(),
    };
    let rule_id = DenyId::from_identity(Incarnation::from_bytes([0x79; 16]));
    let policy = SourcePolicy::initial_trim(
        &definition,
        vec![SourceRoot {
            id: source_id,
            canonical_path: registration.root.clone(),
            aliases: vec![],
            owner: true,
        }],
        rule_id,
        selector.clone(),
    )?;
    let operation_id = catalog_operation_id(caller, &key)?;
    let mut request = CatalogRequest {
        caller,
        key,
        expected_catalog_revision: registry
            .catalog_state()?
            .context("fixture catalog")?
            .revision,
        operation: CatalogOperation::ChangeIndexPolicy {
            id: index,
            expected_source_revision: definition.source_revision,
            expected_policy_epoch: 0,
            expected_policy_digest: None,
            change: PolicyChange::Trim { rule_id, selector },
            engine_identity: Sha256Digest::from_bytes([0x7a; 32]),
            configuration: Box::new(ConfigurationRequest {
                prepare: false,
                incarnation: namespace,
                settings: registration.binding,
                configuration: ProjectConfiguration::ApplySourcePolicy {
                    policy: Box::new(policy),
                    operation_id,
                },
            }),
        },
    };
    let apply = |registry: &mut ServiceRegistry, request: &CatalogRequest| -> Result<()> {
        let preview = registry.catalog_preview(request)?.identity()?;
        let plan = FencePlan::new(request.key.nonce, 1, vec![])?.with_worker_obligation(
            WorkerDrainObligation {
                index_id: index,
                backing: registration.binding,
                workers: vec![],
                providers: vec![],
            },
        )?;
        let FencePreparation::Prepared(intent) =
            registry.catalog_prepare_fence(request, preview, &plan)?
        else {
            bail!("fresh retirement fixture fence required");
        };
        registry.catalog_record_fence_confirmations(
            request.caller,
            &request.key,
            intent.prepared_digest,
            &[],
        )?;
        registry.catalog_apply_fenced(request, preview, intent.prepared_digest)?;
        Ok(())
    };
    apply(&mut registry, &request)?;
    let initial =
        super::super::Setup::validate_purge_locations(locations, Some(&control)).unwrap_err();
    let initial = format!("{initial:#}");
    assert!(initial.contains("excluded-index-source"), "{initial}");
    assert!(initial.contains("separately-selected-index"), "{initial}");
    assert!(!initial.contains(r"\\?\"), "{initial}");
    assert!(
        initial.contains("Remove the folder from AIRK, then delete its stored index. Your source files stay in place."),
        "{initial}"
    );
    assert!(
        initial.contains("Choose Review removal, then Review and delete."),
        "{initial}"
    );
    assert!(
        initial.contains(&format!(
            "\nairk folder remove {index} --preview --json\nairk folder remove {index} --apply <request_id> --confirm='External review fixture'\nairk index purge --in {index}\n",
        )),
        "{initial}"
    );

    let definition = registry
        .catalog_index_for_binding(registration.binding)?
        .context("excluded index")?;
    request.key.nonce = Incarnation::from_bytes([0x7b; 16]);
    request.expected_catalog_revision = registry
        .catalog_state()?
        .context("fixture catalog")?
        .revision;
    request.operation = CatalogOperation::RetireIndex {
        id: index,
        expected_definition_revision: definition.definition_revision,
        expected_source_revision: definition.source_revision,
        reason: IndexRetirementReason::Explicit,
    };
    apply(&mut registry, &request)?;
    assert!(!registry.is_registered(registration.binding)?);
    assert!(!registry.project_was_removed(registration.binding)?);
    // The user removed the folder, so its index waits for a purge.
    let retained =
        super::super::Setup::validate_purge_locations(locations, Some(&control)).unwrap_err();
    let retained = format!("{retained:#}");
    for expected in [
        "its index is still stored in".to_owned(),
        "separately-selected-index".to_owned(),
        format!("airk index purge --in {index}\n"),
    ] {
        assert!(retained.contains(&expected), "{retained}");
    }
    (request.key.namespace, request.key.epoch) = registry.saved_request_epoch()?;
    request.key.nonce = Incarnation::from_bytes([0x7c; 16]);
    request.expected_catalog_revision = registry
        .catalog_state()?
        .context("fixture catalog")?
        .revision;
    request.operation = CatalogOperation::PurgeIndex {
        id: index,
        expected_definition_revision: definition.definition_revision.next()?,
    };
    let preview = registry.catalog_preview(&request)?.identity()?;
    registry.catalog_apply(&request, preview)?;
    let unfinished =
        super::super::Setup::validate_purge_locations(locations, Some(&control)).unwrap_err();
    let unfinished = format!("{unfinished:#}");
    assert!(
        unfinished.contains("AIRK is still cleaning up"),
        "{unfinished}"
    );
    assert!(
        unfinished.contains("separately-selected-index"),
        "{unfinished}"
    );

    assert!(registry.purge_removed_project_turn(registration.binding)?);
    assert!(registry.project_was_removed(registration.binding)?);
    assert!(registry.catalog_source_policy(index)?.is_some());
    assert_eq!(
        registry
            .retained_project(registration.binding)?
            .registration,
        registration
    );
    data_scope::validate_clean_break_storage(
        owned_data,
        &control,
        namespace,
        &[registration.clone(), internal.clone()],
    )?;
    super::super::Setup::validate_purge_locations(locations, Some(&control))
        .context("fully retired external index still refused the purge")?;
    let mut overlaps_source = locations.clone();
    overlaps_source.logs = registration.root.clone();
    let refused = super::super::Setup::validate_purge_locations(&overlaps_source, Some(&control))
        .unwrap_err();
    assert!(format!("{refused:#}").contains("source overlaps an installation location"));
    assert_eq!(
        fs::read(source.join("private.txt"))?,
        b"preserve excluded source"
    );
    Ok(())
}

pub(in crate::setup_role) struct MixedIndexHistory {
    pub control: PathBuf,
    pub data: PathBuf,
    pub advisory: PathBuf,
    pub management: PathBuf,
    pub foreign: PathBuf,
}

#[cfg(windows)]
pub(in crate::setup_role) fn seed_mixed_index_history_with_catalog(
    f: &Fixture,
) -> Result<MixedIndexHistory> {
    use airk_store::service::{ServiceLease, registry::catalog::genesis::CatalogGenesis};

    let control = Path::new(&f.original.record.locations.state).canonicalize()?;
    let mut genesis = CatalogGenesis::begin(
        ServiceLease::acquire(&control)?,
        Sha256Digest::from_bytes([0x73; 32]),
        Incarnation::from_bytes([0x75; 16]),
    )?;
    genesis.initialize()?;
    genesis
        .record_authority_v1_readiness(Incarnation::from_bytes([0x74; 16]), &MetadataReadiness)?;
    genesis.settle_authority_v1()?;
    drop(genesis);
    seed_mixed_index_history(f)
}

fn seed_mixed_index_history(f: &Fixture) -> Result<MixedIndexHistory> {
    use airk_core::service::ProjectRegistration;
    use airk_store::service::{collection::Collection, data_scope, registry::ServiceRegistry};

    let locations = &f.original.record.locations;
    let control = data_scope::canonical_location(Path::new(&locations.state))?;
    let data = data_scope::canonical_location(Path::new(&locations.data))?;
    let namespace = Incarnation::from_bytes([0x75; 16]);
    let mut registry = ServiceRegistry::open(&control, namespace)?;
    let catalog_activated = registry
        .catalog_state()?
        .is_some_and(|catalog| catalog.activated);
    let install = |registry: &mut ServiceRegistry, storage: &Path, name: &str, slot| {
        let source = data_scope::canonical_location(&f.pointer.with_file_name(name))?;
        fs::create_dir(&source)?;
        fs::write(source.join("original.txt"), b"keep source")?;
        let registration = ProjectRegistration::new(
            source.to_str().unwrap().into(),
            storage.to_str().unwrap().into(),
            name.into(),
        )?;
        if catalog_activated {
            // Seed legacy-backed rows into the activated registry, just as the
            // retained-publication fixture does. Setup still verifies their
            // formats through the public read-only checkpoint owner.
            use airk_core::index_catalog::{IndexId, SourceRootId};
            let mut db = rusqlite::Connection::open(control.join("service-1.4.sqlite3"))?;
            let tx = db.transaction()?;
            let index = IndexId::from_identity(Incarnation::from_bytes([slot; 16]));
            let source = SourceRootId::from_identity(Incarnation::from_bytes([slot + 1; 16]));
            tx.execute(
                "INSERT INTO projects(binding,payload,epoch,paused,registered) VALUES(?1,?2,1,0,1)",
                rusqlite::params![
                    registration.binding.to_string(),
                    serde_json::to_vec(&registration)?
                ],
            )?;
            tx.execute(
                "INSERT INTO index_definitions(id,legacy_binding,active_registration,backing_root,data_root,namespace,collection,name,definition_revision,source_revision,tombstone,policy_epoch,source_import_state) VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,?6,1,1,0,0,'complete')",
                rusqlite::params![index.to_string(), registration.binding.to_string(), registration.root, registration.data_root, registration.collection, name],
            )?;
            tx.execute(
                "INSERT INTO index_sources(id,index_id,canonical_path,owner,enabled) VALUES(?1,?2,?3,1,1)",
                rusqlite::params![source.to_string(), index.to_string(), registration.root],
            )?;
            tx.commit()?;
        } else {
            registry.register(&registration)?;
            let mut lease =
                airk_store::service::ProjectLease::acquire(&control, registration.binding)?;
            registry.admit_worker(&mut lease)?;
            registry.record_watch_roots(&lease, &[])?;
        }
        data_scope::bind(storage, &control, namespace)?;
        let collection = Collection::initialize(storage, &registration.root, name, namespace)?;
        let store = collection.selected_store()?;
        drop(store.lock()?);
        Ok::<_, anyhow::Error>(())
    };
    install(&mut registry, &data, "cli", 0x76)?;
    let advisory = data.join("collections-1.4/.writer-locks/retired");
    fs::write(&advisory, b"")?;
    let management = data.join("management");
    install(&mut registry, &management, "management", 0x78)?;
    let foreign = data.join("from-somewhere-else.txt");
    fs::write(&foreign, b"keep foreign file")?;
    Ok(MixedIndexHistory {
        control,
        data,
        advisory,
        management,
        foreign,
    })
}

#[test]
fn purge_admits_a_cli_store_with_retired_advisories_and_management_storage() -> Result<()> {
    use airk_store::service::data_scope;
    let f = fixture(false)?;
    let MixedIndexHistory {
        control,
        data,
        advisory,
        management,
        foreign,
    } = seed_mixed_index_history(&f)?;
    super::super::Setup::validate_purge_locations(&f.original.record.locations, Some(&control))?;
    assert!(advisory.is_file(), "preflight removed the advisory");
    assert_eq!(fs::read(&foreign)?, b"keep foreign file");
    let pin = OpenedDirectory::open(&data)?;
    let report = data_scope::purge_installation_storage(pin.as_file(), &data, Some(&control))?;
    assert!(report.removed > 0);
    assert_eq!(report.preserved.as_slice(), std::slice::from_ref(&foreign));
    assert!(!advisory.exists());
    assert!(!management.exists());
    assert!(!data.join("collections-1.4").exists());
    assert_eq!(fs::read(foreign)?, b"keep foreign file");
    for name in ["cli", "management"] {
        assert_eq!(
            fs::read(f.pointer.with_file_name(name).join("original.txt"))?,
            b"keep source"
        );
    }
    Ok(())
}

#[test]
fn partial_installation_purge_can_retry_after_the_held_advisory_is_released() -> Result<()> {
    use airk_store::service::data_scope;
    let f = fixture(false)?;
    let MixedIndexHistory {
        control,
        data,
        advisory,
        management,
        foreign,
    } = seed_mixed_index_history(&f)?;
    let inside = data.join("source-folder");
    fs::create_dir(&inside)?;
    let inside = inside.join("source.txt");
    fs::write(&inside, b"inside source")?;
    let inside_source = airk_core::service::ProjectRegistration::new(
        inside.parent().unwrap().to_str().unwrap().into(),
        data.join("unused-storage").to_str().unwrap().into(),
        "inside-source".into(),
    )?;
    let mut registry = airk_store::service::registry::ServiceRegistry::open(
        &control,
        Incarnation::from_bytes([0x75; 16]),
    )?;
    let overlap = registry.register(&inside_source).unwrap_err();
    assert!(format!("{overlap:#}").contains("source roots must be disjoint"));
    drop(registry);
    let beside = f.pointer.with_file_name("management").join("original.txt");

    let mut options = fs::OpenOptions::new();
    options.read(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
        options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    }
    let held = options.open(&advisory)?;
    #[cfg(unix)]
    held.try_lock()?;

    let pin = OpenedDirectory::open(&data)?;
    let first = data_scope::purge_installation_storage(pin.as_file(), &data, Some(&control));
    assert!(first.is_err(), "the held owned advisory must stop disposal");
    assert!(
        !management.exists(),
        "some verified storage was already removed"
    );
    assert!(advisory.exists());
    assert_eq!(fs::read(&inside)?, b"inside source");
    assert_eq!(fs::read(&beside)?, b"keep source");
    drop(held);

    let report = data_scope::purge_installation_storage(pin.as_file(), &data, Some(&control))?;
    assert!(report.preserved.contains(&foreign));
    assert!(
        report
            .preserved
            .contains(&inside.parent().unwrap().to_path_buf())
    );
    assert!(!advisory.exists());
    assert!(!data.join("collections-1.4").exists());
    assert_eq!(fs::read(inside)?, b"inside source");
    assert_eq!(fs::read(beside)?, b"keep source");
    Ok(())
}

fn set_versions(f: &mut Fixture, old: &str, new: &str) -> Result<()> {
    for (image, version) in [(&mut f.original, old), (&mut f.candidate, new)] {
        image.record.version = version.into();
        image.record.contracts.state = "airk-state/3".into();
        image.pointer.version = version.into();
        image.pointer.record_sha256 = files::digest_bytes(&canonical(&image.record));
        image.validate().map_err(refusal)?;
    }
    write(&f.pointer, &canonical(&f.original.pointer))?;
    write(
        &Path::new(&f.original.record.locations.program).join(RECORD_FILE),
        &canonical(&f.original.record),
    )
}

type LexicalSnapshot = (u64, (Vec<airk_store::index::LexicalHit>, bool));

pub(in crate::setup_role) struct RetainedFixture {
    store: airk_store::FileStore,
    catalog: airk_store::service::registry::catalog::CatalogState,
    registry_path: PathBuf,
    index_path: PathBuf,
    files: [(PathBuf, &'static [u8]); 5],
    saved_catalog: Vec<u8>,
    saved_index: Vec<u8>,
    baseline: LexicalSnapshot,
}

fn search_retained(store: &airk_store::FileStore) -> Result<LexicalSnapshot> {
    use airk_store::index::LexicalQuery;
    let read = store.plain_read()?;
    Ok((
        read.sequence(),
        read.reader().lexical(&LexicalQuery {
            terms: vec!["upgradefixture".into()],
            path_prefix: None,
            paths: None,
            limit: 8,
            ranked: true,
        })?,
    ))
}

pub(in crate::setup_role) fn seed_retained(fixture: &Fixture) -> Result<RetainedFixture> {
    use airk_core::{extraction::IndexDetail, service::ProjectRegistration};
    use airk_store::{
        current::{CurrentScope, collection::CollectionConfiguration, plain},
        index::{Batch, ChunkEntry, EncodedPayload, FileChange, FileEntry, IndexWriter},
        service::{
            ServiceLease,
            collection::Collection,
            registry::{ServiceRegistry, catalog::genesis::CatalogGenesis},
        },
    };

    let locations = &fixture.original.record.locations;
    let control = Path::new(&locations.state);
    let source = fixture._owner.path().join("source");
    airk_ipc::endpoint::prepare_root(&source)?;
    let slot = Incarnation::from_bytes([0x62; 16]);
    let mut genesis = CatalogGenesis::begin(
        ServiceLease::acquire(control)?,
        Sha256Digest::from_bytes([0x63; 32]),
        Incarnation::from_bytes([0x64; 16]),
    )?;
    genesis.initialize()?;
    genesis
        .record_authority_v1_readiness(Incarnation::from_bytes([0x65; 16]), &MetadataReadiness)?;
    genesis.settle_authority_v1()?;
    drop(genesis);

    let project = ProjectRegistration::new(
        source.canonicalize()?.to_string_lossy().into_owned(),
        Path::new(&locations.data)
            .canonicalize()?
            .to_string_lossy()
            .into_owned(),
        "munarium".into(),
    )?;
    let registry_path = control.join("service-1.4.sqlite3");
    let catalog = ServiceRegistry::open_saved(control)?
        .catalog_state()?
        .context("fixture catalog")?;
    {
        // Seed one legacy-backed registration into the real activated schema.
        // The fixture bypasses catalog setup jobs and model provisioning.
        let db = rusqlite::Connection::open(&registry_path)?;
        db.execute(
            "INSERT INTO projects(binding,payload,epoch,paused,registered) VALUES(?1,?2,1,0,1)",
            rusqlite::params![project.binding.to_string(), serde_json::to_vec(&project)?],
        )?;
    }
    let collection = Collection::initialize(
        Path::new(&project.data_root),
        &project.root,
        &project.collection,
        slot,
    )?;
    let store = collection.selected_store()?;
    let scope = CurrentScope {
        root: project.root,
        collection: project.collection,
        incarnation: slot,
    };
    let entry = "replace_me_only_in_program";
    let configuration = CollectionConfiguration {
        retained_profile: None,
        source_policy_digest: None,
        generated_files_digest: None,
        roots: Default::default(),
        extractor_version: "fixture/1".into(),
        extraction_policy_digest: files::digest_bytes(b"policy"),
        index_detail: IndexDetail::Balanced,
        vector_selection: Default::default(),
        model: None,
    };
    {
        let lock = store.lock()?;
        store.plain_create(&lock, &scope, &configuration)?;
        IndexWriter::open(store.directory())?.apply(Batch {
            files: vec![FileChange::Upsert(Box::new(FileEntry {
                path: "test.txt".into(),
                source_hash: files::digest_bytes(entry.as_bytes()),
                language: "text".into(),
                record: b"fixture record".to_vec(),
                metadata: b"fixture metadata".to_vec(),
                stat: None,
                payload: EncodedPayload::encode(entry.as_bytes())?,
                chunks: vec![ChunkEntry {
                    stable_id: files::digest_bytes(b"fixture chunk"),
                    citation: b"test.txt:1".to_vec(),
                    terms: "upgradefixture".into(),
                }],
                selectors: vec![],
                handles: vec![],
            }))],
            meta: vec![(
                plain::LEXICAL_COMMIT_KEY.into(),
                plain::lexical_commit(&scope, 1).as_bytes().to_vec(),
            )],
            ..Batch::default()
        })?;
    }

    let files = [
        (
            Path::new(&locations.data).join("retained-data"),
            b"index data".as_slice(),
        ),
        (control.join("retained-settings"), b"settings"),
        (control.join("retained-workbench"), b"Workbench record"),
        (Path::new(&locations.cache).join("retained-cache"), b"cache"),
        (Path::new(&locations.logs).join("retained-logs"), b"logs"),
    ];
    for (path, contents) in &files {
        write(path, contents)?;
    }
    let baseline = search_retained(&store)?;
    assert_eq!(baseline.1.0[0].path, "test.txt");
    let index_path = store.directory().join(airk_store::index::DATABASE_FILE);
    let saved_index = fs::read(&index_path)?;
    let saved_catalog = fs::read(&registry_path)?;
    Ok(RetainedFixture {
        store,
        catalog,
        registry_path,
        index_path,
        files,
        saved_catalog,
        saved_index,
        baseline,
    })
}

impl RetainedFixture {
    pub(in crate::setup_role) fn assert_preserved(&self) -> Result<()> {
        use airk_store::service::registry::ServiceRegistry;
        let control = self
            .registry_path
            .parent()
            .context("fixture registry parent")?;
        super::super::in_place::verify_state(control, None, true)?;
        let after = ServiceRegistry::open_saved(control)?
            .catalog_state()?
            .context("retained catalog")?;
        assert_eq!(
            (after.namespace, after.revision),
            (self.catalog.namespace, self.catalog.revision)
        );
        assert_eq!(search_retained(&self.store)?, self.baseline);
        assert_eq!(fs::read(&self.index_path)?, self.saved_index);
        assert_eq!(fs::read(&self.registry_path)?, self.saved_catalog);
        for (path, contents) in &self.files {
            assert_eq!(fs::read(path)?, *contents);
        }
        Ok(())
    }
}

#[test]
fn in_place_upgrade_preserves_catalog_revision_and_searchable_index() -> Result<()> {
    let mut fixture = fixture(false)?;
    set_versions(&mut fixture, "1.9.201", "1.9.202")?;
    let retained = seed_retained(&fixture)?;
    let locations = &fixture.original.record.locations;
    let control = Path::new(&locations.state);

    fixture.operation.options.delete_indexes = IndexDeletion::Keep;
    fixture.operation.kind = super::super::in_place::replacement_kind(
        plan::Host::Windows,
        &fixture.original.record,
        &fixture.operation,
        &fixture.candidate.record.version,
    )?;
    assert_eq!(fixture.operation.kind, OperationKind::Upgrade);
    super::super::in_place::verify_state(control, None, true)?;
    let mut owner = admit(&fixture, false)?;
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    // Simulate the signed wrapper's completed placement. Native owner,
    // canonical publication and persisted-format readers are real here.
    let program = Path::new(&locations.program);
    let program_file = program.join("fixture-program");
    write(&program_file, b"version 1.9.201")?;
    write(&program_file, b"version 1.9.202")?;
    owner.revalidate()?;
    let program_root = owner.pinned_root("program")?.context("program root")?;
    files::write_record(&program_root, &fixture.candidate.record)?;
    files::write_pointer(owner.authority(), &fixture.candidate.pointer)?;
    owner.advance(Stage::PairPublished)?;
    let installed = owner
        .existing(&fixture.pointer)?
        .context("published candidate")?;
    assert_eq!(installed.record.version, "1.9.202");
    assert_eq!(
        installed.record.install_id,
        fixture.original.record.install_id
    );
    assert_eq!(fs::read(program_file)?, b"version 1.9.202");

    retained.assert_preserved()?;
    let invalid_format = rusqlite::Connection::open(&retained.index_path)?;
    invalid_format.pragma_update(None, "user_version", 32767)?;
    drop(invalid_format);
    let error = super::super::in_place::verify_state(control, None, true).unwrap_err();
    assert!(format!("{error:#}").contains("in_place_state_incompatible"));
    Ok(())
}

#[test]
fn unix_proof_failures_direct_exact_package_restoration() -> Result<()> {
    let f = fixture(false)?;
    let installed = Installed {
        pointer: f.original.pointer.clone(),
        record: f.original.record.clone(),
    };
    let recovery = super::super::Setup::unix_proof_recovery(
        &installed,
        "in_place_payload_unverified",
        "notices/unrecognized.txt belongs to no verified payload",
    )
    .context("unknown payload file should have an exact recovery instruction")?;
    assert!(recovery.contains("AIRK will not replace notices/unrecognized.txt"));
    assert!(
        recovery.contains("Otherwise move the unrecognized file out of the AIRK program folder")
    );
    let detail = super::super::Setup::unix_error_detail(
        "in_place_payload_unverified: notices/license.txt changed since installation",
        "in_place_payload_unverified",
    );
    assert_eq!(detail, "notices/license.txt changed since installation");
    let changed =
        super::super::Setup::unix_proof_recovery(&installed, "in_place_payload_unverified", detail)
            .context("changed payload file should have an exact recovery instruction")?;
    assert!(changed.contains("AIRK will not replace notices/license.txt"));
    assert!(changed.contains(&format!(
        "Restore it from the AIRK {} package",
        installed.record.version
    )));
    assert!(!changed.contains("in_place_payload_unverified"));
    assert!(!recovery.contains(" open"));
    assert!(!recovery.contains("--purge-indexes"));
    assert!(
        super::super::Setup::unix_proof_recovery(
            &installed,
            "unrelated_refusal",
            "unrelated_refusal: changed",
        )
        .is_none()
    );
    Ok(())
}

#[test]
fn unix_package_payload_modes_match_published_packages() {
    let owner = 1000;
    assert!(super::super::in_place::unix_package_metadata_allowed(
        true, owner, owner, 0o755, 1
    ));
    assert!(super::super::in_place::unix_package_metadata_allowed(
        true, owner, owner, 0o644, 1
    ));
    assert!(!super::super::in_place::unix_package_metadata_allowed(
        true, owner, owner, 0o664, 1
    ));
    assert!(!super::super::in_place::unix_package_metadata_allowed(
        true,
        owner + 1,
        owner,
        0o644,
        1
    ));
    assert!(!super::super::in_place::unix_package_metadata_allowed(
        true, owner, owner, 0o644, 2
    ));
}

#[test]
fn replacement_request_refuses_missing_predecessor_on_any_host() -> Result<()> {
    let mut f = fixture(false)?;
    for (host, requester, installer) in [
        (plan::Host::Linux, "dmg", Installer::Dmg),
        (plan::Host::Macos, "install-sh", Installer::InstallSh),
        (plan::Host::Windows, "install-sh", Installer::InstallSh),
    ] {
        f.operation.kind = OperationKind::Upgrade;
        f.operation.requested_by = requester.into();
        f.original.record.installed_by.installer = installer;
        assert!(super::super::in_place::is_replacement_request(&f.operation));
        assert!(!super::super::in_place::same_package(
            host,
            &f.operation,
            &f.original.record,
        ));
    }
    f.operation.requested_by = "airkctl-portable".into();
    assert!(!super::super::in_place::is_replacement_request(
        &f.operation
    ));
    Ok(())
}

#[test]
fn unix_setup_classifies_same_installer_repair_and_upgrade() -> Result<()> {
    let mut f = fixture(false)?;
    set_versions(&mut f, "1.9.201", "1.9.202")?;
    f.operation.options.delete_indexes = IndexDeletion::Keep;
    for (host, requester, installer) in [
        (plan::Host::Linux, "install-sh", Installer::InstallSh),
        (plan::Host::Macos, "dmg", Installer::Dmg),
    ] {
        f.operation.requested_by = requester.into();
        f.original.record.installed_by.installer = installer;
        assert_eq!(
            super::super::in_place::replacement_kind(
                host,
                &f.original.record,
                &f.operation,
                "1.9.202",
            )
            .with_context(|| requester.to_owned())?,
            OperationKind::Upgrade
        );
        assert_eq!(
            super::super::in_place::replacement_kind(
                host,
                &f.original.record,
                &f.operation,
                "1.9.201",
            )
            .with_context(|| requester.to_owned())?,
            OperationKind::Repair
        );
    }
    Ok(())
}

#[test]
fn in_place_repair_and_downgrade_follow_the_installed_release() -> Result<()> {
    let mut f = fixture(false)?;
    set_versions(&mut f, "1.9.201", "1.9.201")?;
    f.operation.options.delete_indexes = IndexDeletion::Keep;
    let kind = |candidate| {
        super::super::in_place::replacement_kind(
            plan::Host::Windows,
            &f.original.record,
            &f.operation,
            candidate,
        )
    };
    assert_eq!(kind("1.9.201")?, OperationKind::Repair);
    assert_eq!(kind("1.9.202")?, OperationKind::Upgrade);
    assert!(
        kind("1.9.200")
            .unwrap_err()
            .to_string()
            .starts_with("in_place_downgrade_refused:")
    );
    Ok(())
}

/// Every verified managed record with another state identity is a replacement
/// source. Only a newer package with this build's fresh folders replaces it.
#[test]
fn every_other_state_identity_is_replaced_by_a_newer_package_only() -> Result<()> {
    let mut f = fixture(false)?;
    set_versions(&mut f, "1.9.201", "1.9.202")?;
    f.operation.options.delete_indexes = IndexDeletion::Keep;
    let mut fresh = f.operation.clone();
    let namespace = PathBuf::from(&f.operation.locations.program)
        .with_file_name("trim")
        .join(f.original.record.install_id.to_string())
        .join("state-3");
    let location = |role, leaf| super::super::display_path(&namespace.join(role).join(leaf));
    fresh.locations.data = location("data", "indexes");
    fresh.locations.state = location("state", "service");
    fresh.locations.cache = location("cache", "service");
    fresh.locations.logs = location("logs", "service");
    for state in ["airk-state/1", "airk-state/2", "airk-state/99"] {
        let mut record = f.original.record.clone();
        record.contracts.state = state.into();
        let kind = |operation: &SetupOperation, candidate| {
            super::super::in_place::replacement_kind(
                plan::Host::Windows,
                &record,
                operation,
                candidate,
            )
        };
        assert_eq!(kind(&fresh, "1.9.202")?, OperationKind::Upgrade, "{state}");
        for (operation, candidate, refusal) in [
            (&f.operation, "1.9.202", "in_place_location_unreviewed: "),
            (&fresh, "1.9.201", "in_place_downgrade_refused: "),
            (&fresh, "1.9.200", "in_place_downgrade_refused: "),
        ] {
            let error = kind(operation, candidate).unwrap_err().to_string();
            assert!(error.starts_with(refusal), "{state} {candidate}: {error}");
        }
    }
    // The current generation keeps its folders, so fresh ones are refused.
    let error = super::super::in_place::replacement_kind(
        plan::Host::Windows,
        &f.original.record,
        &fresh,
        "1.9.202",
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.starts_with("in_place_locations_mismatch: "),
        "{error}"
    );
    Ok(())
}
