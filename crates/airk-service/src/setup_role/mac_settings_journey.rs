// SPDX-License-Identifier: Apache-2.0
//! A disposable Mac installation exercises the native new-settings journey.
//! Its child setup roles use the existing private macOS signature fixture.
use super::*;
use airk_core::install_record::{
    IndexDeletion, OperationKind,
    payload_inventory::INVENTORY_SCHEMA,
    setup_recovery::{InstallationImage, active::Stage},
};
use airk_store::service::{ServiceLease, data_scope, registry::ServiceRegistry};
use std::{
    ffi::OsStr,
    fs,
    os::unix::fs::PermissionsExt,
    process::{Command, Output},
};
use transaction::tests::{fixture, write};

const ROOT: &str = "AIRK_TEST_MAC_SETTINGS_ROOT";
const CHILD: &str = "setup_role::mac_settings_journey::run_private_setup";
const DAMAGED: &[u8] = b"damaged fixture settings";

thread_local! {
    static NATIVE_WRAPPER_IMAGE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn own_image() -> Option<PathBuf> {
    NATIVE_WRAPPER_IMAGE.with_borrow(Clone::clone)
}

pub(super) fn interrupt_at(step: &str) {
    let Some(pointer) = unix_removal_journey::pointer() else {
        return;
    };
    let Some(root) = pointer.parent().and_then(Path::parent) else {
        return;
    };
    let marker = root.join("stop-at");
    if fs::read_to_string(&marker).is_ok_and(|value| value == step) {
        fs::remove_file(marker).expect("consume the private interruption");
        std::process::exit(91);
    }
}

fn run_wrapper_role(root: &Path) -> Result<()> {
    let args = std::env::var("AIRK_TEST_MAC_SETUP_ARGV")?;
    let args: Vec<_> = args
        .split_terminator('\u{1}')
        .map(std::ffi::OsString::from)
        .collect();
    let (request, fixture) = parse_arguments(&args)?;
    let image = PathBuf::from(
        std::env::var_os("AIRK_TEST_MAC_SETUP_IMAGE").context("missing wrapper image")?,
    )
    .canonicalize()?;
    ensure!(
        fixture.is_none()
            && image.starts_with(root)
            && request.operation.canonicalize()?.starts_with(root),
        "wrapper request escaped its disposable installation"
    );
    NATIVE_WRAPPER_IMAGE.with_borrow_mut(|value| *value = Some(image));
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(run(request))
}

fn wrapper_launcher(root: &Path, test_executable: &Path) -> Result<String> {
    let quote = |path: &Path| Setup::posix_quote(path.to_str().expect("fixture path is UTF-8"));
    Ok(format!(
        r#"#!/bin/bash
set -o pipefail
[ "$1" = __airk_role ] && [ "$2" = setup ] || exit 64
shift 2
export AIRK_TEST_MAC_SETTINGS_ROOT={}
export AIRK_TEST_MAC_SETTINGS_MODE=wrapper
export AIRK_TEST_MAC_SETUP_IMAGE="$0"
AIRK_TEST_MAC_SETUP_ARGV=$(printf '%s\001' "$@")
export AIRK_TEST_MAC_SETUP_ARGV
{} --exact {} --ignored --nocapture | /usr/bin/sed '/^running 1 test$/d; /^$/d'
"#,
        quote(root),
        quote(test_executable),
        CHILD
    ))
}

fn run_mac_bridge(
    root: &Path,
    package: &Path,
    inventory: Sha256Digest,
    swift: &Path,
    stop: &str,
) -> Result<()> {
    let source = root.join("disk");
    let home = root.join("fixture-home");
    for folder in [&source, &home] {
        airk_ipc::endpoint::prepare_root(folder)?;
    }
    let payload = source.join("payload");
    fs::rename(package, &payload)?;
    let service = "AIRK.app/Contents/MacOS/airksvc";
    let (image, _) = files::digest_file(&payload.join(service))?;
    let mut roster = String::new();
    for path in [service, "AIRK.app/Contents/MacOS/airk", INVENTORY_FILE] {
        let (digest, _) = files::digest_file(&payload.join(path))?;
        roster.push_str(&format!("{digest}  payload/{path}\n"));
    }
    write(&source.join("payload.sha256"), roster.as_bytes())?;
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let template = fs::read_to_string(repository.join("installers/macos/Install AIRK.command.in"))?;
    let helpers = fs::read_to_string(repository.join("installers/unix-finish.sh.in"))?;
    // The payload is a checked test adapter, not a release-signed bundle.
    // The user's home, symlink and login records are outside this fixture.
    let script = template
        .replace("@@VERSION@@", VERSION)
        .replace(
            "@@ARCH@@",
            if cfg!(target_arch = "aarch64") {
                "arm64"
            } else {
                "x86_64"
            },
        )
        .replace("@@INVENTORY_SHA256@@", &inventory.to_string())
        .replace(
            "@@PAYLOAD_SUMS_SHA256@@",
            &files::digest_bytes(roster.as_bytes()).to_string(),
        )
        .replace("@@AIRK_SHA256@@", &image.to_string())
        .replace("@@PAYLOAD_FILE_COUNT@@", "3")
        .replace("@@TEAM_ID@@", "TESTFIXTURE")
        .replace("@@UNIX_FINISH@@", &helpers)
        .replace("/usr/bin/codesign --verify", "/usr/bin/true --verify")
        .replace(
            "home=${HOME:-}",
            &format!("home={}", Setup::posix_quote(&display_path(&home))),
        )
        .replace(
            "unattended=false start=true",
            "unattended=false start=false",
        );
    write(&source.join("Install AIRK.command"), script.as_bytes())?;
    write(&root.join("version"), VERSION.as_bytes())?;
    write(&root.join("first-stop"), stop.as_bytes())?;

    let disk = root.join("fixture.dmg");
    let mount = root.join("mount");
    fs::create_dir(&mount)?;
    let disk_command = |arguments: &[&OsStr]| -> Result<()> {
        let result = Command::new("/usr/bin/hdiutil").args(arguments).output()?;
        ensure!(
            result.status.success(),
            "fixture disk command failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        Ok(())
    };
    disk_command(&[
        OsStr::new("create"),
        OsStr::new("-quiet"),
        OsStr::new("-format"),
        OsStr::new("UDZO"),
        OsStr::new("-srcfolder"),
        source.as_os_str(),
        disk.as_os_str(),
    ])?;
    disk_command(&[
        OsStr::new("attach"),
        OsStr::new("-readonly"),
        OsStr::new("-nobrowse"),
        OsStr::new("-mountpoint"),
        mount.as_os_str(),
        disk.as_os_str(),
    ])?;
    let result = Command::new(swift)
        .arg(&mount)
        .arg("settings-journey")
        .arg(root)
        .output();
    let detach = disk_command(&[OsStr::new("detach"), mount.as_os_str()]);
    let result = result?;
    detach?;
    ensure!(
        result.status.success(),
        "Mac installer recovery journey stopped: {}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    println!("{}", String::from_utf8_lossy(&result.stdout).trim());
    Ok(())
}

#[test]
#[ignore = "runs from the private Mac package or its staged image"]
fn run_private_setup() -> Result<()> {
    let root = PathBuf::from(std::env::var_os(ROOT).context("missing fixture root")?);
    ensure!(
        root.canonicalize()? == root
            && root.starts_with(std::env::temp_dir().canonicalize()?)
            && root
                .file_name()
                .is_some_and(|name| name == "private-installation"),
        "fixture root invalid"
    );
    airk_ipc::endpoint::require_existing_root(&root)?;
    let mode = std::env::var("AIRK_TEST_MAC_SETTINGS_MODE")?;
    let pointer = root.join("install-pointer/current.json");
    unix_removal_journey::with_pointer(&pointer, || {
        if mode == "wrapper" {
            let result = run_wrapper_role(&root);
            if let Err(error) = &result {
                eprintln!("{error:#}");
            }
            std::process::exit(if result.is_ok() { 0 } else { 96 });
        }
        let approve = mode == "approve";
        let mode = match mode.as_str() {
            "review" => SetupMode::Plan,
            "refuse" | "approve" => SetupMode::Prepare,
            "finish" => SetupMode::Complete,
            _ => bail!("unexpected fixture mode"),
        };
        let operation = if mode == SetupMode::Complete {
            PathBuf::from(
                std::env::var_os("AIRK_TEST_MAC_SETTINGS_REQUEST")
                    .context("missing staged request")?,
            )
        } else {
            root.join("request/operation.json")
        };
        ensure!(
            operation
                .parent()
                .is_some_and(|parent| parent.starts_with(&root)),
            "fixture request outside its root"
        );
        let placement = (mode == SetupMode::Plan).then_some(ManagedPlacement::Review {
            bases: [None, None, None, None],
            unchosen: [true; 4],
            program_explicit: false,
        });
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(run_with_placement(
                SetupRequest {
                    operation,
                    mode,
                    wrapper_script: None,
                    wrapper_silent: true,
                    confirm_settings_reset: approve,
                    cli_alias: None,
                    cli_alias_search_path: None,
                    managed_placement: None,
                    wait_until: None,
                },
                system_clock,
                placement,
                false,
            ))
    })
}

#[test]
fn mac_native_settings_refuse_approve_finish_and_add_folder() -> Result<()> {
    settings_journey(None, false, false)
}

#[test]
fn mac_native_settings_with_damaged_pages_offers_and_completes_recovery() -> Result<()> {
    settings_journey(None, true, false)
}

#[test]
#[ignore = "requires an AppKit process check executable and disposable read-only disk image"]
fn mac_app_restores_interruptions_through_the_wrapper() -> Result<()> {
    let swift = PathBuf::from(
        std::env::var_os("AIRK_TEST_MAC_SETTINGS_SWIFT")
            .context("missing Swift test executable")?,
    );
    for stop in ["first-rename", "second-rename"] {
        settings_journey(Some((&swift, stop)), stop == "second-rename", false)?;
    }
    Ok(())
}

#[test]
fn mac_native_settings_reset_allows_purge_and_keeps_the_earlier_folders() -> Result<()> {
    settings_journey(None, false, true)
}

fn settings_journey(
    through_wrapper: Option<(&Path, &str)>,
    damaged_pages: bool,
    remove_after_reset: bool,
) -> Result<()> {
    let fixture = fixture(true)?;
    let root = fixture.pointer.parent().unwrap().parent().unwrap();
    let mut record = fixture.original.record.clone();
    record.version = VERSION.into();
    record.installed_by.installer = Installer::Dmg;
    record.installed_by.operation_id = Incarnation::from_bytes([0x9b; 16]);
    record.install_id = plan::fresh_install_id(record.installed_by.operation_id);
    record.contracts.state = state_contract_for(Installer::Dmg).into();
    record.contracts.i1_protocol = setup_protocol();
    record.target = format!("{}-apple-darwin", std::env::consts::ARCH);
    record.signing = Signing::Macos {
        team_id: airk_process::signature::identity()
            .map_err(|error| anyhow::anyhow!("{error}"))?
            .macos_team_id
            .clone(),
    };
    let roots = &record.locations;
    for (_, path) in plan::roles(roots) {
        airk_ipc::endpoint::prepare_root(&path)?;
    }
    let program = PathBuf::from(&roots.program);
    let state = PathBuf::from(&roots.state);
    let data = PathBuf::from(&roots.data);
    let package = root.join("package");
    airk_ipc::endpoint::prepare_root(&package)?;
    let native_paths = airk_core::install_record::standalone_executables("macos")
        .context("native Mac executable paths")?;
    let image = std::env::current_exe()?.canonicalize()?;
    let mut listed = serde_json::Map::new();
    for (entry, relative) in [
        (&mut record.executables.airk, native_paths.0),
        (&mut record.executables.airkctl, native_paths.1),
    ] {
        for location in [&program, &package] {
            let destination = location.join(relative);
            airk_ipc::endpoint::prepare_root(
                destination.parent().context("fixture program parent")?,
            )?;
            if relative == native_paths.0 {
                if through_wrapper.is_some() {
                    write(&destination, wrapper_launcher(root, &image)?.as_bytes())?;
                } else {
                    fs::copy(&image, &destination)?;
                }
            } else if remove_after_reset {
                if location == &program {
                    unix_removal_journey::compile_client(&destination)?;
                } else {
                    fs::copy(program.join(relative), &destination)?;
                }
            } else {
                let script = format!(
                    "#!/bin/sh\n[ \"$#\" -eq 1 ] && [ \"$1\" = --version ] || exit 64\nprintf '%s\\n' 'airk {VERSION}'\n"
                );
                write(&destination, script.as_bytes())?;
            }
            fs::set_permissions(&destination, fs::Permissions::from_mode(0o755))?;
        }
        let (digest, size) = files::digest_file(&package.join(relative))?;
        entry.path = relative.into();
        entry.sha256 = digest;
        entry.bytes = size;
        listed.insert(relative.into(), json!({"sha256":digest, "bytes":size}));
    }
    let (inventory_sha256, bundle_sha256) = airk_https::admin_plane::embedded_asset_digests();
    record.admin_assets = serde_json::from_value(json!({
        "inventory_sha256": inventory_sha256, "bundle_sha256": bundle_sha256
    }))?;
    let inventory_bytes = serde_json::to_vec(&json!({
        "schema": INVENTORY_SCHEMA,
        "version": VERSION, "channel": record.channel, "target": record.target,
        "executables": {"airk": native_paths.0, "airkctl": native_paths.1}, "files": listed,
        "admin_assets": record.admin_assets, "signing": record.signing,
    }))?;
    let digest = files::digest_bytes(&inventory_bytes);
    let request_folder = root.join("request");
    airk_ipc::endpoint::prepare_root(&request_folder)?;
    for location in [&program, &package, &request_folder] {
        write(&location.join(INVENTORY_FILE), &inventory_bytes)?;
    }
    let mut original = fixture.operation.clone();
    original.kind = OperationKind::Install;
    original.requested_by = "dmg".into();
    original.operation_id = record.installed_by.operation_id;
    original.created_unix_ms = system_clock();
    original.expires_unix_ms = original.created_unix_ms + 120_000;
    original.locations = record.locations.clone();
    original.payload_inventory_sha256 = digest;
    original.options.start = false;
    original.options.login_startup = false;
    original.options.trust = None;
    original.options.delete_indexes = IndexDeletion::Keep;
    let mut pointer = fixture.original.pointer.clone();
    pointer.version.clone_from(&record.version);
    pointer.install_id = record.install_id;
    pointer.record_sha256 = files::digest_bytes(&canonical(&record));
    let mut owner = transaction::Owner::admit(
        &fixture.pointer,
        &original,
        original.created_unix_ms,
        None,
        Some(InstallationImage {
            pointer: pointer.clone(),
            record,
        }),
        None,
        None,
    )?;
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    files::write_record(
        &owner
            .pinned_root("program")?
            .context("fixture program root")?,
        &owner.candidate()?.record,
    )?;
    files::write_pointer(owner.authority(), &pointer)?;
    owner.advance(Stage::PairPublished)?;
    let receipt = SetupReceipt {
        schema: SETUP_RECEIPT_SCHEMA.into(),
        operation_id: original.operation_id,
        operation_sha256: owner.active.operation_sha256,
        kind: original.kind,
        expires_unix_ms: original.expires_unix_ms,
        retired: Vec::new(),
        leftovers: Vec::new(),
        closed: true,
        failure: None,
        steps: [
            (SetupPhase::RecordWritten, "written"),
            (SetupPhase::PointerWritten, "written"),
            (SetupPhase::Complete, "closed"),
        ]
        .map(|(phase, outcome)| SetupStep {
            phase,
            outcome: outcome.into(),
            at_unix_ms: original.created_unix_ms,
            detail: String::new(),
        })
        .into(),
    };
    files::write_receipt(
        &owner.pinned_root("state")?.context("fixture state root")?,
        &receipt,
    )?;
    owner.advance(Stage::Settled)?;
    drop(owner);

    let old_namespace = {
        let lease = ServiceLease::acquire(&state)?;
        ServiceRegistry::open_for_service(&lease, Incarnation::from_bytes([7; 16]))?
            .incarnation()?
    };
    let _ = data_scope::bind(&data, &state, old_namespace)?;
    let database = state.join("service-1.4.sqlite3");
    let damage = if damaged_pages {
        {
            let db = rusqlite::Connection::open(&database)?;
            let busy = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                row.get::<_, i64>(0)
            })?;
            assert_eq!(busy, 0);
        }
        let mut bytes = fs::read(&database)?;
        assert_eq!(&bytes[..16], b"SQLite format 3\0");
        assert_eq!(
            &bytes[18..20],
            &[2, 2],
            "exercise SQLite's private WAL copy"
        );
        // Corrupt the page-one b-tree without touching the SQLite header.
        assert_ne!(bytes[100], 0);
        bytes[100] = 0;
        bytes
    } else {
        DAMAGED.to_vec()
    };
    fs::write(&database, &damage)?;
    for companion in ["service-1.4.sqlite3-wal", "service-1.4.sqlite3-shm"] {
        let companion = state.join(companion);
        if companion.is_file() {
            fs::remove_file(companion)?;
        }
    }
    let removal = if remove_after_reset {
        write(&data.join("earlier-data"), b"earlier index bytes")?;
        write(&fixture.pointer.with_file_name("fixture-login"), b"absent")?;
        let mut removal = original.clone();
        removal.kind = OperationKind::Uninstall;
        removal.requested_by = "airkctl".into();
        removal.options.delete_indexes = IndexDeletion::Purge;
        removal.acknowledgements.index_reset = true;
        removal.operation_id = Incarnation::from_bytes([0x98; 16]);
        let client = program.join(native_paths.1);
        let original_pointer = fs::read(&fixture.pointer)?;
        let refused = purge_with_installed_client(&fixture.pointer, &client, &image, &removal)?;
        assert!(
            !refused.success && refused.text.contains("file is not a database"),
            "{}",
            refused.text
        );
        assert_eq!(fs::read(&fixture.pointer)?, original_pointer);
        assert_eq!(fs::read(&database)?, damage);
        assert_eq!(fs::read(data.join("earlier-data"))?, b"earlier index bytes");
        println!("Removal refused the damaged settings database before the reset.");
        Some((removal, client))
    } else {
        None
    };
    if let Some((swift, stop)) = through_wrapper {
        run_mac_bridge(root, &package, digest, swift, stop)?;
    } else {
        let mut repair = original;
        repair.kind = OperationKind::Repair;
        repair.operation_id = Incarnation::from_bytes([0x9c; 16]);
        let request = request_folder.join("operation.json");
        write(&request, &canonical(&repair))?;
        let run = |mode: &str, staged: Option<&Path>| -> Result<Output> {
            let source = staged.map_or_else(
                || package.join(native_paths.0),
                |request| {
                    request
                        .parent()
                        .unwrap()
                        .join("payload")
                        .join(native_paths.0)
                },
            );
            let mut command = Command::new(source);
            command
                .env(ROOT, root)
                .env("AIRK_TEST_MAC_SETTINGS_MODE", mode);
            if let Some(request) = staged {
                command.env("AIRK_TEST_MAC_SETTINGS_REQUEST", request);
            }
            Ok(command
                .args(["--exact", CHILD, "--ignored", "--nocapture"])
                .output()?)
        };
        let check = |result: Output| -> Result<()> {
            ensure!(
                result.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
            Ok(())
        };
        check(run("review", None)?)?;
        let plan: Value =
            serde_json::from_slice(&fs::read(request_folder.join("installer-result.json"))?)?;
        assert_eq!(plan["action"], "new-settings", "{plan}");
        assert_eq!(plan["blockers"], json!([]));
        let refused = run("refuse", None)?;
        assert!(!refused.status.success());
        assert!(String::from_utf8_lossy(&refused.stderr).contains("state_database_damaged"));
        assert_eq!(fs::read(&database)?, damage);
        check(run("approve", None)?)?;
        let staged = program
            .join(unix_replacement::stage_name(&repair))
            .join("operation-request.json");
        check(run("finish", Some(&staged))?)?;
        let actual = files::read_installation_at_pointer(&fixture.pointer, false)?
            .context("fixture installation missing")?;
        assert_eq!(actual.record.installed_by.operation_id, repair.operation_id);
    }
    let actual = files::read_installation_at_pointer(&fixture.pointer, false)?
        .context("fixture installation missing")?;
    assert_ne!(
        actual.record.installed_by.operation_id,
        Incarnation::from_bytes([0x9b; 16])
    );
    let saved =
        settings_reset::previous_settings_folders(&fixture.pointer, actual.record.install_id)?;
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().any(|path| {
        fs::read(path.join("service-1.4.sqlite3")).is_ok_and(|bytes| bytes == damage)
    }));
    assert!(
        saved
            .iter()
            .any(|path| path.join("service-data-1.4.owner.json").is_file())
    );

    let source = root.join("source");
    airk_ipc::endpoint::prepare_root(&source)?;
    write(&source.join("note.txt"), b"index after settings repair")?;
    let lease = ServiceLease::acquire(&state)?;
    let namespace = Incarnation::from_bytes([8; 16]);
    let mut registry = ServiceRegistry::open_for_service(&lease, namespace)?;
    let new_namespace = registry.incarnation()?;
    assert_ne!(new_namespace, old_namespace);
    let _ = data_scope::bind(&data, &state, new_namespace)?;
    if removal.is_none() {
        let registration = airk_core::service::ProjectRegistration::new(
            display_path(&source),
            display_path(&data),
            "new-folder".into(),
        )?;
        registry.register_with_setup(&registration, Some(false))?;
        assert!(registry.is_registered(registration.binding)?);
    }
    drop(registry);
    drop(lease);

    if let Some((mut removal, client)) = removal {
        removal.operation_id = Incarnation::from_bytes([0x99; 16]);
        let removed = purge_with_installed_client(&fixture.pointer, &client, &image, &removal)?;
        assert!(removed.success, "{}", removed.text);
        let receipt = files::read_receipt(&state, &removal.operation_id)?
            .context("missing receipt for removal after the reset")?;
        assert!(
            receipt.closed && receipt.failure.is_none() && receipt.reached(SetupPhase::DataPurged)
        );
        assert!(!fixture.pointer.exists());
        assert!(!client.exists());
        assert!(!database.exists());
        assert!(!data.join("service-data-1.4.owner.json").exists());
        let summary = fs::read_to_string(fixture.pointer.with_file_name("leftovers-summary.txt"))?;
        assert!(
            saved
                .iter()
                .all(|path| summary.contains(&display_path(path)))
        );
        assert!(saved.iter().all(|path| {
            path.is_dir()
                && receipt
                    .leftovers
                    .iter()
                    .any(|item| item.item == display_path(path))
        }));
        assert!(saved.iter().any(|path| {
            fs::read(path.join("service-1.4.sqlite3")).is_ok_and(|bytes| bytes == damage)
        }));
        assert!(saved.iter().any(|path| {
            fs::read(path.join("earlier-data")).is_ok_and(|bytes| bytes == b"earlier index bytes")
        }));
        assert_eq!(
            fs::read(source.join("note.txt"))?,
            b"index after settings repair"
        );
        println!(
            "After Setup started with new settings, removal finished and named both untouched earlier folders."
        );
    }
    Ok(())
}

fn purge_with_installed_client(
    pointer: &Path,
    client: &Path,
    setup_image: &Path,
    operation: &SetupOperation,
) -> Result<airk_process::bounded_command::Output> {
    let mut operation = operation.clone();
    operation.created_unix_ms = system_clock();
    operation.expires_unix_ms = operation.created_unix_ms + 60_000;
    write(
        &pointer.with_file_name("operation.json"),
        &canonical(&operation),
    )?;
    let invocation =
        unix_removal_journey::installed_client_invocation(client, setup_image, pointer);
    airk_process::bounded_command::execute_with_timeout(
        &invocation,
        std::time::Duration::from_secs(50),
    )
}
