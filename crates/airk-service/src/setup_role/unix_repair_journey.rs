// SPDX-License-Identifier: Apache-2.0
//! Linux `airk service repair`: the installed client keeps running while the
//! installer's two shells run setup. Setup runs as a real child process below
//! a fixture image at the installed client path, which starts the real system
//! shells. No real pointer, registration or service takes part.
use super::*;
use airk_core::install_record::{
    IndexDeletion, OperationKind,
    payload_inventory::INVENTORY_SCHEMA,
    setup_recovery::{InstallationImage, active::Stage},
};
use airk_process::bounded_command::{self, Invocation};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    process::{Command, Stdio},
    time::Duration,
};
use transaction::tests::{fixture, write};

const ROOT: &str = "AIRK_TEST_UNIX_REPAIR_ROOT";
const COMPLETE_OP: &str = "AIRK_TEST_UNIX_COMPLETE_OP";
const CHILD: &str = "setup_role::unix_repair_journey::prepare_from_exact_fixture_request";
const COMPLETE_CHILD: &str = "setup_role::unix_repair_journey::complete_from_exact_fixture_request";
/// `sh install.sh` runs `bash install.sh`, which runs setup. The trailing
/// `exit` keeps each shell as the parent of the next process.
const INSTALLER: &str = r#"/bin/bash -c '"$@"; exit $?' install.sh "$@"; exit $?"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    /// `airk service repair` and no other AIRK program.
    Repair,
    /// A second installed client is open, started like the waiting one.
    AnotherClient,
    /// Below the client stands another program that is only named like a
    /// system shell, in place of one of the installer's two.
    OtherProgramNamed(&'static str),
    /// The same process tree asks for an upgrade, which no `airk` command does.
    Upgrade,
}

#[test]
#[ignore = "launched beneath the disposable installed client image"]
fn prepare_from_exact_fixture_request() -> Result<()> {
    let root = PathBuf::from(std::env::var_os(ROOT).context("missing fixture root")?);
    airk_ipc::endpoint::require_existing_root(&root)?;
    let pointer = root.join("install-pointer/current.json");
    let result = unix_removal_journey::with_pointer(&pointer, || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(run_with_placement(
                SetupRequest {
                    operation: root.join("request/operation.json"),
                    mode: SetupMode::Prepare,
                    wrapper_script: None,
                    wrapper_silent: true,
                    confirm_settings_reset: false,
                    cli_alias: None,
                    cli_alias_search_path: None,
                    managed_placement: None,
                    wait_until: None,
                },
                system_clock,
                None,
                false,
            ))
    });
    if let Err(error) = &result {
        write(&root.join("result.txt"), format!("{error:#}").as_bytes())?;
    }
    result
}

#[test]
#[ignore = "launched from the staged image to resume a Unix repair after Drain"]
fn complete_from_exact_fixture_request() -> Result<()> {
    let root = PathBuf::from(std::env::var_os(ROOT).context("missing fixture root")?);
    let op = PathBuf::from(std::env::var_os(COMPLETE_OP).context("missing complete operation")?);
    airk_ipc::endpoint::require_existing_root(&root)?;
    let pointer = root.join("install-pointer/current.json");
    let result = unix_removal_journey::with_pointer(&pointer, || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(run_with_placement(
                SetupRequest {
                    operation: op,
                    mode: SetupMode::Complete,
                    wrapper_script: None,
                    wrapper_silent: true,
                    confirm_settings_reset: false,
                    cli_alias: None,
                    cli_alias_search_path: None,
                    managed_placement: None,
                    wait_until: None,
                },
                system_clock,
                None,
                false,
            ))
    });
    if let Err(error) = &result {
        write(
            &root.join("complete-result.txt"),
            format!("{error:#}").as_bytes(),
        )?;
    }
    result
}

#[test]
fn a_repair_lets_the_command_that_waits_for_it_keep_running() -> Result<()> {
    repair_below_the_installed_client(Case::Repair)
}

#[test]
fn a_repair_still_waits_for_every_other_airk_program() -> Result<()> {
    repair_below_the_installed_client(Case::AnotherClient)
}

#[test]
fn a_program_named_like_a_shell_does_not_make_its_parent_the_waiting_command() -> Result<()> {
    repair_below_the_installed_client(Case::OtherProgramNamed("sh"))?;
    repair_below_the_installed_client(Case::OtherProgramNamed("bash"))
}

#[test]
fn only_a_repair_lets_an_airk_program_above_the_installer_keep_running() -> Result<()> {
    repair_below_the_installed_client(Case::Upgrade)
}

/// The package and the program folder hold this test binary as `airksvc` and a
/// compiled stand-in as `airk`.
fn payload(folder: &Path, client: &Path, record: &mut InstallRecord) -> Result<Vec<u8>> {
    let service = std::env::current_exe()?.canonicalize()?;
    let mut listed = serde_json::Map::new();
    for (executable, relative, source) in [
        (
            &mut record.executables.airk,
            "service/airksvc",
            service.as_path(),
        ),
        (&mut record.executables.airkctl, "bin/airk", client),
    ] {
        let destination = folder.join(relative);
        airk_ipc::endpoint::prepare_root(destination.parent().context("image parent")?)?;
        if source != destination {
            fs::copy(source, &destination)?;
        }
        fs::set_permissions(&destination, fs::Permissions::from_mode(0o755))?;
        let (digest, bytes) = files::digest_file(&destination)?;
        executable.path = relative.into();
        executable.sha256 = digest;
        executable.bytes = bytes;
        listed.insert(relative.into(), json!({"sha256": digest, "bytes": bytes}));
    }
    let (inventory_sha256, bundle_sha256) = airk_https::admin_plane::embedded_asset_digests();
    record.admin_assets = serde_json::from_value(json!({
        "inventory_sha256": inventory_sha256, "bundle_sha256": bundle_sha256
    }))?;
    let inventory = serde_json::to_vec(&json!({
        "schema": INVENTORY_SCHEMA,
        "version": record.version,
        "channel": record.channel,
        "target": record.target,
        "executables": {"airk": "service/airksvc", "airkctl": "bin/airk"},
        "files": listed,
        "admin_assets": record.admin_assets,
        "signing": record.signing,
    }))?;
    write(&folder.join(INVENTORY_FILE), &inventory)?;
    Ok(inventory)
}

/// The settled setup that proves the installed payload.
fn settle(pointer: &Path, operation: &SetupOperation, image: InstallationImage) -> Result<()> {
    let mut owner = transaction::Owner::admit(
        pointer,
        operation,
        operation.created_unix_ms,
        None,
        Some(image),
        None,
        None,
    )?
    .active
    .clone();
    owner.stage = Stage::Settled;
    owner.sequence = 4;
    let state =
        airk_process::directory::OpenedDirectory::open(Path::new(&operation.locations.state))?;
    files::write_receipt(
        &state,
        &SetupReceipt {
            schema: SETUP_RECEIPT_SCHEMA.into(),
            operation_id: operation.operation_id,
            operation_sha256: owner.operation_sha256,
            kind: operation.kind,
            expires_unix_ms: operation.expires_unix_ms,
            steps: [
                (SetupPhase::RecordWritten, "written"),
                (SetupPhase::PointerWritten, "written"),
                (SetupPhase::Complete, "closed"),
            ]
            .map(|(phase, outcome)| SetupStep {
                phase,
                outcome: outcome.into(),
                at_unix_ms: operation.created_unix_ms,
                detail: String::new(),
            })
            .into(),
            retired: vec![],
            leftovers: vec![],
            failure: None,
            closed: true,
        },
    )?;
    write(
        &pointer.with_file_name("active-setup.json"),
        &canonical(&owner),
    )
}

fn repair_below_the_installed_client(case: Case) -> Result<()> {
    let fixture = fixture(false)?;
    let pointer = fixture.pointer.clone();
    let root = pointer
        .parent()
        .and_then(Path::parent)
        .context("fixture root")?;
    let mut record = fixture.original.record.clone();
    record.version = if case == Case::Upgrade {
        "1.9.0"
    } else {
        VERSION
    }
    .into();
    record.installed_by.installer = Installer::InstallSh;
    record.installed_by.operation_id = Incarnation::from_bytes([0x71; 16]);
    record.install_id = plan::fresh_install_id(record.installed_by.operation_id);
    record.contracts.state = state_contract_for(Installer::InstallSh).into();
    record.contracts.i1_protocol = setup_protocol();
    record.target = if cfg!(target_arch = "aarch64") {
        "aarch64-unknown-linux-gnu"
    } else {
        "x86_64-unknown-linux-gnu"
    }
    .into();

    let program = PathBuf::from(&record.locations.program);
    let client = program.join("bin/airk");
    airk_ipc::endpoint::prepare_root(client.parent().context("client folder")?)?;
    unix_removal_journey::compile_client(&client)?;
    let installed_inventory = payload(&program, &client, &mut record)?;
    write(&program.join(RECORD_FILE), &canonical(&record))?;
    let mut installed_pointer = fixture.original.pointer.clone();
    installed_pointer.install_id = record.install_id;
    installed_pointer.version = record.version.clone();
    installed_pointer.record_sha256 = files::digest_bytes(&canonical(&record));
    write(&pointer, &canonical(&installed_pointer))?;

    let mut placement = fixture.operation.clone();
    placement.locations = record.locations.clone();
    placement.requested_by = "install-sh".into();
    placement.operation_id = record.installed_by.operation_id;
    placement.payload_inventory_sha256 = files::digest_bytes(&installed_inventory);
    placement.options.start = false;
    placement.options.login_startup = false;
    placement.options.trust = None;
    settle(
        &pointer,
        &placement,
        InstallationImage {
            pointer: installed_pointer.clone(),
            record: record.clone(),
        },
    )?;

    let package = root.join("package");
    let mut candidate = record.clone();
    candidate.version = VERSION.into();
    let package_inventory = payload(&package, &client, &mut candidate)?;
    let mut operation = placement;
    operation.kind = if case == Case::Upgrade {
        OperationKind::Upgrade
    } else {
        OperationKind::Repair
    };
    operation.operation_id = Incarnation::from_bytes([0x94; 16]);
    operation.payload_inventory_sha256 = files::digest_bytes(&package_inventory);
    operation.created_unix_ms = system_clock();
    operation.expires_unix_ms = operation.created_unix_ms + 120_000;
    operation.acknowledgements.index_reset = false;
    operation.acknowledgements.predecessor_removal = false;
    operation.options.delete_indexes = IndexDeletion::Keep;
    airk_ipc::endpoint::prepare_root(&root.join("request"))?;
    write(
        &root.join("request").join(INVENTORY_FILE),
        &package_inventory,
    )?;
    write(&root.join("request/operation.json"), &canonical(&operation))?;

    // It waits on its input. Its arguments and environment are those of a
    // repair, and they earn it nothing.
    let mut other = (case == Case::AnotherClient)
        .then(|| {
            Command::new(&client)
                .args(["--hold", "service", "repair", "--installer", "airk.tar.gz"])
                .env(ROOT, root)
                .stdin(Stdio::piped())
                .spawn()
        })
        .transpose()?;
    let mut invocation = Invocation::new(&client, &[]);
    // Below both installer shells, the two-shell limit would refuse before the
    // name of the other program was compared.
    let mut installer = ["/bin/sh", "-c", INSTALLER, "install.sh"];
    if let Case::OtherProgramNamed(name) = case {
        let named = root.join("other").join(name);
        airk_ipc::endpoint::prepare_root(named.parent().context("other folder")?)?;
        fs::copy(&client, &named)?;
        invocation.args.push(display_path(&named));
        installer = ["/bin/bash", "-c", r#""$@"; exit $?"#, "install.sh"];
    }
    invocation.args.extend(installer.map(str::to_owned));
    invocation
        .args
        .push(display_path(&package.join("service/airksvc")));
    invocation
        .args
        .extend(["--exact", CHILD, "--ignored", "--nocapture"].map(str::to_owned));
    let home = root.join("home");
    airk_ipc::endpoint::prepare_root(&home)?;
    invocation.env.insert(ROOT.into(), display_path(root));
    invocation.env.insert("HOME".into(), display_path(&home));
    let result = bounded_command::execute_with_timeout(&invocation, Duration::from_secs(120));
    let other_id = match &mut other {
        Some(other) => {
            drop(other.stdin.take());
            other.wait()?;
            Some(other.id())
        }
        None => None,
    };
    let result = result?;

    let refusal = fs::read_to_string(root.join("result.txt")).unwrap_or_default();
    let waiting = result
        .text
        .lines()
        .find_map(|line| line.strip_prefix("waiting client process "))
        .context("the waiting client did not report its process")?;
    let names = |id: &str| refusal.contains(&format!("(process {id})"));
    let state = Path::new(&record.locations.state);
    let receipt = files::read_receipt(state, &operation.operation_id)?;
    match other_id {
        None if case == Case::Repair => {
            assert!(result.success, "{refusal}\n{}", result.text);
            let receipt = receipt.context("repair receipt")?;
            assert!(receipt.failure.is_none() && receipt.reached(SetupPhase::ServiceDrained));
        }
        other => {
            assert!(!result.success, "{}", result.text);
            assert!(refusal.contains("installation_files_in_use"), "{refusal}");
            match other {
                // Only the other client blocks: the waiting one does not.
                Some(other) => assert!(
                    names(&other.to_string()) && !names(waiting),
                    "waiting {waiting}, other {other}: {refusal}"
                ),
                None => assert!(names(waiting), "waiting {waiting}: {refusal}"),
            }
        }
    }
    Ok(())
}

#[test]
fn unix_deleted_program_and_stray_file_and_recreated_program_repair_rules() -> Result<()> {
    let fixture = fixture(false)?;
    let pointer = fixture.pointer.clone();
    let root = pointer
        .parent()
        .and_then(Path::parent)
        .context("fixture root")?;
    let mut record = fixture.original.record.clone();
    record.version = VERSION.into();
    record.installed_by.installer = Installer::InstallSh;
    record.installed_by.operation_id = Incarnation::from_bytes([0x71; 16]);
    record.install_id = plan::fresh_install_id(record.installed_by.operation_id);
    record.contracts.state = state_contract_for(Installer::InstallSh).into();
    record.contracts.i1_protocol = setup_protocol();
    record.target = if cfg!(target_arch = "aarch64") {
        "aarch64-unknown-linux-gnu"
    } else {
        "x86_64-unknown-linux-gnu"
    }
    .into();

    let program = PathBuf::from(&record.locations.program);
    let client = program.join("bin/airk");
    airk_ipc::endpoint::prepare_root(client.parent().context("client folder")?)?;
    unix_removal_journey::compile_client(&client)?;
    let installed_inventory = payload(&program, &client, &mut record)?;
    write(&program.join(RECORD_FILE), &canonical(&record))?;
    let mut installed_pointer = fixture.original.pointer.clone();
    installed_pointer.install_id = record.install_id;
    installed_pointer.version = record.version.clone();
    installed_pointer.record_sha256 = files::digest_bytes(&canonical(&record));
    write(&pointer, &canonical(&installed_pointer))?;

    let mut placement = fixture.operation.clone();
    placement.locations = record.locations.clone();
    placement.requested_by = "install-sh".into();
    placement.operation_id = record.installed_by.operation_id;
    placement.payload_inventory_sha256 = files::digest_bytes(&installed_inventory);
    placement.options.start = false;
    placement.options.login_startup = false;
    placement.options.trust = None;
    settle(
        &pointer,
        &placement,
        InstallationImage {
            pointer: installed_pointer.clone(),
            record: record.clone(),
        },
    )?;

    let package = root.join("package");
    let mut candidate = record.clone();
    candidate.version = VERSION.into();
    let package_inventory = payload(&package, &client, &mut candidate)?;
    let mut operation = placement;
    operation.kind = OperationKind::Repair;
    operation.operation_id = Incarnation::from_bytes([0x95; 16]);
    operation.payload_inventory_sha256 = files::digest_bytes(&package_inventory);
    operation.created_unix_ms = system_clock();
    operation.expires_unix_ms = operation.created_unix_ms + 120_000;
    operation.acknowledgements.index_reset = false;
    operation.acknowledgements.predecessor_removal = false;
    operation.options.delete_indexes = IndexDeletion::Keep;
    let req_dir = root.join("request-part2a");
    airk_ipc::endpoint::prepare_root(&req_dir)?;
    write(&req_dir.join(INVENTORY_FILE), &package_inventory)?;
    let req_path = req_dir.join("operation.json");
    write(&req_path, &canonical(&operation))?;

    // 1. Delete entire <program> folder: Plan must succeed with zero blockers.
    fs::remove_dir_all(&program)?;
    assert!(!program.exists());
    unix_removal_journey::with_pointer(&pointer, || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(run_with_placement(
                SetupRequest {
                    operation: req_path.clone(),
                    mode: SetupMode::Plan,
                    wrapper_script: None,
                    wrapper_silent: true,
                    confirm_settings_reset: false,
                    cli_alias: None,
                    cli_alias_search_path: None,
                    managed_placement: None,
                    wait_until: None,
                },
                system_clock,
                None,
                false,
            ))
    })?;
    let plan_json: Value = serde_json::from_slice(&fs::read(req_dir.join("plan.json"))?)?;
    assert_eq!(
        plan_json["blockers"],
        json!([]),
        "deleted program on Linux must plan cleanly: {plan_json}"
    );

    // 2. Recreate <program> with an unknown file (no payload-inventory.json): must be treated
    //    as present and refused with in_place_payload_unverified.
    airk_ipc::endpoint::prepare_root(&program)?;
    write(&program.join("stranger.txt"), b"recreated on linux")?;
    unix_removal_journey::with_pointer(&pointer, || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(run_with_placement(
                SetupRequest {
                    operation: req_path.clone(),
                    mode: SetupMode::Plan,
                    wrapper_script: None,
                    wrapper_silent: true,
                    confirm_settings_reset: false,
                    cli_alias: None,
                    cli_alias_search_path: None,
                    managed_placement: None,
                    wait_until: None,
                },
                system_clock,
                None,
                false,
            ))
    })?;
    let plan_json: Value = serde_json::from_slice(&fs::read(req_dir.join("plan.json"))?)?;
    assert!(
        plan_json["blockers"].as_array().unwrap().iter().any(|b| b
            .as_str()
            .unwrap_or("")
            .contains("in_place_payload_unverified")),
        "recreated Linux program folder without inventory must refuse: {plan_json}"
    );

    // 3. Restore verified inventory + add stray user file: Plan succeeds and names stray file.
    write(&program.join(INVENTORY_FILE), &installed_inventory)?;
    fs::remove_file(program.join("stranger.txt"))?;
    write(&program.join("my-linux-notes.txt"), b"keep this stray file")?;
    unix_removal_journey::with_pointer(&pointer, || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(run_with_placement(
                SetupRequest {
                    operation: req_path.clone(),
                    mode: SetupMode::Plan,
                    wrapper_script: None,
                    wrapper_silent: true,
                    confirm_settings_reset: false,
                    cli_alias: None,
                    cli_alias_search_path: None,
                    managed_placement: None,
                    wait_until: None,
                },
                system_clock,
                None,
                false,
            ))
    })?;
    let plan_json: Value = serde_json::from_slice(&fs::read(req_dir.join("plan.json"))?)?;
    assert_eq!(
        plan_json["blockers"],
        json!([]),
        "stray file on Linux must not block repair: {plan_json}"
    );
    let plan_txt = fs::read_to_string(req_dir.join("plan.txt"))?;
    assert!(
        plan_txt.contains("my-linux-notes.txt"),
        "stray file must be named: {plan_txt}"
    );
    assert!(
        plan_txt.contains("was created again after AIRK was installed")
            && plan_txt.contains("Setup installs AIRK's files into it."),
        "recreated Linux program folder must be disclosed in plan.txt: {plan_txt}"
    );
    assert_eq!(
        fs::read(program.join("my-linux-notes.txt"))?,
        b"keep this stray file"
    );
    Ok(())
}

#[test]
fn unix_rebuild_sentence_truthful_on_refusal_and_resume_after_drain() -> Result<()> {
    use airk_core::service::{JobKind, ProjectRegistration};
    use airk_kernel::Kernel;
    use airk_store::service::{
        ServiceLease, data_scope,
        registry::{ServiceRegistry, catalog::genesis::CatalogGenesis},
    };

    let fixture = fixture(false)?;
    let pointer = fixture.pointer.clone();
    let root = pointer
        .parent()
        .and_then(Path::parent)
        .context("fixture root")?;
    let mut record = fixture.original.record.clone();
    record.version = VERSION.into();
    record.installed_by.installer = Installer::InstallSh;
    record.installed_by.operation_id = Incarnation::from_bytes([0x72; 16]);
    record.install_id = plan::fresh_install_id(record.installed_by.operation_id);
    record.contracts.state = state_contract_for(Installer::InstallSh).into();
    record.contracts.i1_protocol = setup_protocol();
    record.target = if cfg!(target_arch = "aarch64") {
        "aarch64-unknown-linux-gnu"
    } else {
        "x86_64-unknown-linux-gnu"
    }
    .into();

    let program = PathBuf::from(&record.locations.program);
    let state = PathBuf::from(&record.locations.state);
    let data = PathBuf::from(&record.locations.data);
    let client = program.join("bin/airk");
    airk_ipc::endpoint::prepare_root(client.parent().context("client folder")?)?;
    write(
        &client,
        format!("#!/bin/sh\nprintf 'airk %s\\n' '{}'\n", setup_version()).as_bytes(),
    )?;
    fs::set_permissions(&client, fs::Permissions::from_mode(0o755))?;
    let installed_inventory = payload(&program, &client, &mut record)?;
    write(&program.join(RECORD_FILE), &canonical(&record))?;
    let mut installed_pointer = fixture.original.pointer.clone();
    installed_pointer.install_id = record.install_id;
    installed_pointer.version = record.version.clone();
    installed_pointer.record_sha256 = files::digest_bytes(&canonical(&record));
    write(&pointer, &canonical(&installed_pointer))?;

    let mut placement = fixture.operation.clone();
    placement.locations = record.locations.clone();
    placement.requested_by = "install-sh".into();
    placement.operation_id = record.installed_by.operation_id;
    placement.payload_inventory_sha256 = files::digest_bytes(&installed_inventory);
    placement.options.start = false;
    placement.options.login_startup = false;
    placement.options.trust = None;
    settle(
        &pointer,
        &placement,
        InstallationImage {
            pointer: installed_pointer.clone(),
            record: record.clone(),
        },
    )?;

    // Ensure state has an activated catalog registry, then register:
    // 1. "unix-ok" with a valid canonical source (corrupted index.sqlite3 -> queue succeeds),
    // 2. "unix-refused" without canonical source authority (missing collection -> queue refuses).
    if !state.join("service-1.4.sqlite3").exists() {
        let mut genesis = CatalogGenesis::begin(
            ServiceLease::acquire(&state)?,
            Sha256Digest::from_bytes([0x63; 32]),
            Incarnation::from_bytes([0x64; 16]),
        )?;
        genesis.initialize()?;
        genesis.record_authority_v1_readiness(
            Incarnation::from_bytes([0x65; 16]),
            &transaction::tests::MetadataReadiness,
        )?;
        genesis.settle_authority_v1()?;
        drop(genesis);
    }
    let namespace = ServiceRegistry::open_saved(&state)?.incarnation()?;
    let _ = data_scope::bind(&data, &state, namespace)?;
    let src_ok = root.join("src-unix-ok");
    let src_refused = root.join("src-unix-refused");
    airk_ipc::endpoint::prepare_root(&src_ok)?;
    airk_ipc::endpoint::prepare_root(&src_refused)?;
    write(&src_ok.join("a.txt"), b"unix rebuild content\n")?;
    let canonical_source = src_ok.canonicalize()?;
    let canonical_refused = src_refused.canonicalize()?;
    let canonical_data = data.canonicalize()?;
    let reg_ok = ProjectRegistration::new(
        canonical_source.to_string_lossy().into_owned(),
        canonical_data.to_string_lossy().into_owned(),
        "unix-ok".into(),
    )?;
    let reg_refused = ProjectRegistration::new(
        canonical_refused.to_string_lossy().into_owned(),
        canonical_data.to_string_lossy().into_owned(),
        "unix-refused".into(),
    )?;
    let db = rusqlite::Connection::open(state.join("service-1.4.sqlite3"))?;
    for (col, reg, ready_definition) in [
        ("unix-ok", &reg_ok, true),
        ("unix-refused", &reg_refused, false),
    ] {
        let binding_str = reg.binding.to_string();
        db.execute(
            "INSERT INTO projects(binding,payload,epoch,paused,registered) VALUES(?1,?2,1,0,1)",
            rusqlite::params![&binding_str, serde_json::to_vec(reg)?],
        )?;
        if ready_definition {
            let idx_digest = files::digest_bytes(format!("idx:{col}").as_bytes());
            let index_id = format!("idx_{}", &idx_digest.to_string()[..32]);
            db.execute(
                "INSERT INTO index_definitions(id,legacy_binding,active_registration,backing_root,data_root,namespace,collection,name,definition_revision,source_revision,tombstone,policy_epoch,source_import_state) VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,?6,1,1,0,0,'complete')",
                rusqlite::params![
                    &index_id,
                    &binding_str,
                    &reg.root,
                    &reg.data_root,
                    &reg.collection,
                    col,
                ],
            )?;
            let src_digest = files::digest_bytes(format!("src:{col}").as_bytes());
            let source_id = format!("src_{}", &src_digest.to_string()[..32]);
            db.execute(
                "INSERT INTO index_sources(id,index_id,canonical_path,owner,enabled) VALUES(?1,?2,?3,1,1)",
                rusqlite::params![&source_id, &index_id, &reg.root],
            )?;
        }
    }
    drop(db);
    let kernel = Kernel::open_service_collection(
        &canonical_source,
        Some(canonical_data.clone()),
        "unix-ok",
    )?;
    kernel.index_service_sources()?;
    drop(kernel);
    let mut db_ok = None;
    for entry in fs::read_dir(
        canonical_data
            .join("collections-1.4")
            .join("unix-ok")
            .join("incarnations"),
    )? {
        let candidate = entry?.path().join(airk_store::index::DATABASE_FILE);
        if candidate.is_file() {
            db_ok = Some(candidate);
            break;
        }
    }
    let db_ok = db_ok.context("unix-ok index database missing")?;
    effects::checkpoint_stopped_registry(&state)?;
    fs::write(&db_ok, b"corrupt unix sqlite bytes")?;

    let package = root.join("package-p5");
    let mut candidate = record.clone();
    candidate.version = VERSION.into();
    let package_inventory = payload(&package, &client, &mut candidate)?;
    let mut operation = placement;
    operation.kind = OperationKind::Repair;
    operation.operation_id = Incarnation::from_bytes([0x96; 16]);
    operation.payload_inventory_sha256 = files::digest_bytes(&package_inventory);
    operation.created_unix_ms = system_clock();
    operation.expires_unix_ms = operation.created_unix_ms + 120_000;
    operation.acknowledgements.index_reset = false;
    operation.acknowledgements.predecessor_removal = false;
    operation.options.delete_indexes = IndexDeletion::Keep;
    let req_dir = root.join("request");
    airk_ipc::endpoint::prepare_root(&req_dir)?;
    write(&req_dir.join(INVENTORY_FILE), &package_inventory)?;
    let req_path = req_dir.join("operation.json");
    write(&req_path, &canonical(&operation))?;

    // 1. Plan on Unix.
    unix_removal_journey::with_pointer(&pointer, || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(run_with_placement(
                SetupRequest {
                    operation: req_path.clone(),
                    mode: SetupMode::Plan,
                    wrapper_script: None,
                    wrapper_silent: true,
                    confirm_settings_reset: false,
                    cli_alias: None,
                    cli_alias_search_path: None,
                    managed_placement: None,
                    wait_until: None,
                },
                system_clock,
                None,
                false,
            ))
    })?;

    // 2. Prepare (stops at Drain) via the package setup image -> NO rebuild claims saved!
    let home = root.join("home");
    airk_ipc::endpoint::prepare_root(&home)?;
    let prepare_output = Command::new(package.join("service/airksvc"))
        .env(ROOT, root)
        .env("HOME", &home)
        .args(["--exact", CHILD, "--ignored", "--nocapture"])
        .output()?;
    ensure!(
        prepare_output.status.success(),
        "unix prepare fixture failed: {}\nstdout:\n{}\nstderr:\n{}\nresult:\n{}",
        prepare_output.status,
        String::from_utf8_lossy(&prepare_output.stdout),
        String::from_utf8_lossy(&prepare_output.stderr),
        fs::read_to_string(root.join("result.txt")).unwrap_or_default()
    );
    let after_drain = files::read_receipt(&state, &operation.operation_id)?
        .context("receipt after drain missing")?;
    assert!(after_drain.reached(SetupPhase::ServiceDrained));
    assert!(!after_drain.reached(SetupPhase::Placed));
    assert!(
        after_drain
            .leftovers
            .iter()
            .any(|item| item.item == "unix-ok")
            && after_drain
                .leftovers
                .iter()
                .any(|item| item.item == "unix-refused"),
        "post-drain receipt must record provisional notices for both indexes: {:?}",
        after_drain.leftovers
    );
    for item in &after_drain.leftovers {
        assert!(
            !item.reason.contains("AIRK queued it for rebuilding")
                && !item.reason.contains("will be rebuilt"),
            "unix receipt before queue acceptance must not claim a rebuild: {item:?}"
        );
    }

    // 3. Resume after Drain through the real staged Unix Complete command
    //    (places files, runs VerifyPlacement -> kept::index_again, and prints show_completion).
    let stage_dir = program.join(unix_replacement::stage_name(&operation));
    let staged_service = stage_dir.join("payload/service/airksvc");
    let staged_request = stage_dir.join("operation-request.json");
    let complete_output = Command::new(&staged_service)
        .env(ROOT, root)
        .env(COMPLETE_OP, &staged_request)
        .env("HOME", &home)
        .args(["--exact", COMPLETE_CHILD, "--ignored", "--nocapture"])
        .output()?;
    ensure!(
        complete_output.status.success(),
        "unix complete resume fixture failed: {}\nstdout:\n{}\nstderr:\n{}\nresult:\n{}",
        complete_output.status,
        String::from_utf8_lossy(&complete_output.stdout),
        String::from_utf8_lossy(&complete_output.stderr),
        fs::read_to_string(root.join("complete-result.txt")).unwrap_or_default()
    );
    let final_receipt = files::read_receipt(&state, &operation.operation_id)?
        .context("final unix receipt missing")?;
    assert!(final_receipt.closed && final_receipt.failure.is_none());

    let ok_items: Vec<_> = final_receipt
        .leftovers
        .iter()
        .filter(|item| item.item == "unix-ok")
        .collect();
    assert!(
        ok_items
            .iter()
            .any(|item| item.reason.contains("AIRK queued it for rebuilding")),
        "unix queued index must record rebuild acceptance: {ok_items:?}"
    );
    let refused_items: Vec<_> = final_receipt
        .leftovers
        .iter()
        .filter(|item| item.item == "unix-refused")
        .collect();
    assert!(
        matches!(
            refused_items.as_slice(),
            [item] if item.reason == super::kept::INDEX_STORAGE_CANNOT_REBUILD
        ),
        "unix refused index must record that the stored folder is missing: {refused_items:?}"
    );
    for item in &refused_items {
        assert!(
            !item.reason.contains("AIRK queued it for rebuilding")
                && !item.reason.contains("will be rebuilt"),
            "unix refused index must not keep any rebuild claim: {refused_items:?}"
        );
    }
    let stdout = String::from_utf8_lossy(&complete_output.stdout);
    let missing_advice = "AIRK cannot rebuild the index of \"unix-refused\" because its stored index folder is missing. After Setup, open AIRK Management, remove the folder, then add it again with a new name.";
    assert!(
        stdout.contains("Your saved service settings and any healthy indexes were kept.")
            && !stdout.contains("Your indexes and saved service settings were kept.")
            && stdout.contains("AIRK queued these indexes for rebuilding")
            && stdout.matches(missing_advice).count() == 1
            && !stdout.contains("could not queue a rebuild"),
        "Unix completion must give the missing-storage advice once without claiming a refused queue:\n{stdout}"
    );
    assert!(
        stdout
            .lines()
            .filter(|line| line.starts_with("Indexes: "))
            .eq(["Indexes: \"unix-ok\"."]),
        "Unix completion must name only the queued index:\n{stdout}"
    );
    // Verify the actual JobKind::Rebuild exists in service_jobs for unix-ok and not for unix-refused.
    let saved = ServiceRegistry::open_saved(&state)?;
    let ok_count = saved
        .queued_jobs_observation(reg_ok.binding, 32)?
        .into_iter()
        .filter(|job| job.kind == JobKind::Rebuild)
        .count();
    let refused_count = saved
        .queued_jobs_observation(reg_refused.binding, 32)?
        .into_iter()
        .filter(|job| job.kind == JobKind::Rebuild)
        .count();
    assert_eq!(ok_count, 1);
    assert_eq!(refused_count, 0);
    Ok(())
}
