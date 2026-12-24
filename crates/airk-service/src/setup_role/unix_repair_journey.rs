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
const CHILD: &str = "setup_role::unix_repair_journey::prepare_from_exact_fixture_request";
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
            pointer: installed_pointer,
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
