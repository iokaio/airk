// SPDX-License-Identifier: Apache-2.0
//! A disposable Mac installation exercises the native new-settings journey.
//! Its child setup roles use the existing private macOS signature fixture.
use super::*;
use airk_core::install_record::{
    IndexDeletion, OperationKind,
    payload_inventory::INVENTORY_SCHEMA,
    setup_recovery::{InstallationImage, active::Stage},
};
use airk_store::service::{
    ServiceLease, data_scope,
    registry::{ServiceRegistry, catalog::genesis::CatalogGenesis},
};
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

pub(super) fn with_own_image<T>(image: &Path, check: impl FnOnce() -> T) -> T {
    NATIVE_WRAPPER_IMAGE.with_borrow_mut(|value| *value = Some(image.to_owned()));
    let checked = check();
    NATIVE_WRAPPER_IMAGE.with_borrow_mut(|value| *value = None);
    checked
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

/// The base folders of a new installation's data, state, cache and logs.
fn fresh_bases(root: &Path) -> [PathBuf; 4] {
    ["data", "state", "cache", "logs"].map(|role| root.join(format!("new-{role}")))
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
        // Like the wrapper's adapter, a direct continuation ends the process
        // itself, so that its output has no last line from the test runner.
        let direct = mode == "continue";
        let approve = mode == "approve";
        let fresh = mode == "review-fresh";
        let mode = match mode.as_str() {
            "review" | "review-fresh" => SetupMode::Plan,
            "prepare" | "refuse" | "approve" => SetupMode::Prepare,
            "finish" | "continue" => SetupMode::Complete,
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
        // An installation supplies its own folders. Without one, Setup would
        // review this account's real default folders, so a fresh review names
        // the private ones.
        let placement = (mode == SetupMode::Plan).then(|| ManagedPlacement::Review {
            bases: if fresh {
                fresh_bases(&root).map(Some)
            } else {
                [None, None, None, None]
            },
            unchosen: [!fresh; 4],
            program_explicit: fresh,
        });
        let result = mac_terminal::with_login_home(&root, || {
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
        });
        if direct {
            if let Err(error) = &result {
                eprintln!("{error:#}");
            }
            std::process::exit(if result.is_ok() { 0 } else { 96 });
        }
        result
    })
}

#[test]
fn mac_native_settings_refuse_approve_finish_and_add_folder() -> Result<()> {
    settings_journey(None, false, false, VERSION)
}

/// macOS keeps a checksum of the sign-in entry's file. The update from a
/// version with another entry registers it again.
#[test]
fn mac_update_registers_a_changed_sign_in_entry_again() -> Result<()> {
    settings_journey(None, false, false, OLDER)
}

#[test]
fn mac_native_settings_with_damaged_pages_offers_and_completes_recovery() -> Result<()> {
    settings_journey(None, true, false, VERSION)
}

#[test]
#[ignore = "requires an AppKit process check executable and disposable read-only disk image"]
fn mac_app_restores_interruptions_through_the_wrapper() -> Result<()> {
    let swift = PathBuf::from(
        std::env::var_os("AIRK_TEST_MAC_SETTINGS_SWIFT")
            .context("missing Swift test executable")?,
    );
    for stop in ["first-rename", "second-rename"] {
        settings_journey(
            Some((&swift, stop)),
            stop == "second-rename",
            false,
            VERSION,
        )?;
    }
    Ok(())
}

#[test]
fn mac_native_settings_reset_allows_purge_and_keeps_the_earlier_folders() -> Result<()> {
    settings_journey(None, false, true, VERSION)
}

/// A settled installation in private folders, with a package beside it.
struct Prepared {
    fixture: transaction::tests::Fixture,
    root: PathBuf,
    program: PathBuf,
    state: PathBuf,
    data: PathBuf,
    package: PathBuf,
    request_folder: PathBuf,
    native_paths: (&'static str, &'static str),
    image: PathBuf,
    /// The inventory of the package.
    digest: Sha256Digest,
    /// The operation that placed the installation.
    original: SetupOperation,
    namespace: Incarnation,
}

/// The files that each folder gets in place of a signed package.
#[derive(Clone, Copy)]
struct Stand {
    wrapper: bool,
    compiled_client: bool,
    /// Healthy settings, which Setup accepts only with an activated catalog.
    /// The other journeys damage theirs before Setup reads them.
    settled_catalog: bool,
}

fn install(version: &str, stand: Stand) -> Result<Prepared> {
    let fixture = fixture(true)?;
    let root = fixture.pointer.parent().unwrap().parent().unwrap();
    let mut record = fixture.original.record.clone();
    record.version = version.into();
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
    let (inventory_sha256, bundle_sha256) = airk_https::admin_plane::embedded_asset_digests();
    record.admin_assets = serde_json::from_value(json!({
        "inventory_sha256": inventory_sha256, "bundle_sha256": bundle_sha256
    }))?;
    let fill = |location: &Path, version: &str| -> Result<(Executables, Vec<u8>)> {
        let mut executables = record.executables.clone();
        let mut listed = serde_json::Map::new();
        for (entry, relative) in [
            (&mut executables.airk, native_paths.0),
            (&mut executables.airkctl, native_paths.1),
        ] {
            let destination = location.join(relative);
            airk_ipc::endpoint::prepare_root(
                destination.parent().context("fixture program parent")?,
            )?;
            if relative == native_paths.0 {
                if stand.wrapper {
                    write(&destination, wrapper_launcher(root, &image)?.as_bytes())?;
                } else {
                    fs::copy(&image, &destination)?;
                }
            } else if stand.compiled_client {
                if location == program {
                    unix_removal_journey::compile_client(&destination)?;
                } else {
                    fs::copy(program.join(relative), &destination)?;
                }
            } else {
                let script = format!(
                    "#!/bin/sh\n[ \"$#\" -eq 1 ] && [ \"$1\" = --version ] || exit 64\nprintf '%s\\n' 'airk {version}'\n"
                );
                write(&destination, script.as_bytes())?;
            }
            fs::set_permissions(&destination, fs::Permissions::from_mode(0o755))?;
            let (digest, size) = files::digest_file(&destination)?;
            entry.path = relative.into();
            entry.sha256 = digest;
            entry.bytes = size;
            listed.insert(relative.into(), json!({"sha256":digest, "bytes":size}));
        }
        let inventory = serde_json::to_vec(&json!({
            "schema": INVENTORY_SCHEMA,
            "version": version, "channel": record.channel, "target": record.target,
            "executables": {"airk": native_paths.0, "airkctl": native_paths.1}, "files": listed,
            "admin_assets": record.admin_assets, "signing": record.signing,
        }))?;
        write(&location.join(INVENTORY_FILE), &inventory)?;
        Ok((executables, inventory))
    };
    // The package copies a compiled client from the installation.
    let (executables, installed) = fill(&program, version)?;
    let (_, packaged) = fill(&package, VERSION)?;
    record.executables = executables;
    let digest = files::digest_bytes(&packaged);
    let request_folder = root.join("request");
    airk_ipc::endpoint::prepare_root(&request_folder)?;
    write(&request_folder.join(INVENTORY_FILE), &packaged)?;
    let mut original = fixture.operation.clone();
    original.kind = OperationKind::Install;
    original.requested_by = "dmg".into();
    original.operation_id = record.installed_by.operation_id;
    original.created_unix_ms = system_clock();
    original.expires_unix_ms = original.created_unix_ms + 120_000;
    original.locations = record.locations.clone();
    original.payload_inventory_sha256 = files::digest_bytes(&installed);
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

    let namespace = if stand.settled_catalog {
        let mut genesis = CatalogGenesis::begin(
            ServiceLease::acquire(&state)?,
            Sha256Digest::from_bytes([0x63; 32]),
            Incarnation::from_bytes([7; 16]),
        )?;
        genesis.initialize()?;
        genesis.record_authority_v1_readiness(
            Incarnation::from_bytes([0x65; 16]),
            &transaction::tests::MetadataReadiness,
        )?;
        genesis.settle_authority_v1()?;
        drop(genesis);
        ServiceRegistry::open_saved(&state)?.incarnation()?
    } else {
        let lease = ServiceLease::acquire(&state)?;
        ServiceRegistry::open_for_service(&lease, Incarnation::from_bytes([7; 16]))?
            .incarnation()?
    };
    let _ = data_scope::bind(&data, &state, namespace)?;
    Ok(Prepared {
        root: root.to_owned(),
        fixture,
        program,
        state,
        data,
        package,
        request_folder,
        native_paths,
        image,
        digest,
        original,
        namespace,
    })
}

/// Setup as a real child process, from the package or from its staged copy.
fn setup_child(installation: &Prepared, mode: &str, staged: Option<&Path>) -> Result<Command> {
    let payload = match staged {
        Some(request) => request
            .parent()
            .context("staged request folder")?
            .join("payload"),
        None => installation.package.clone(),
    };
    let mut command = Command::new(payload.join(installation.native_paths.0));
    command
        .env(ROOT, &installation.root)
        .env("AIRK_TEST_MAC_SETTINGS_MODE", mode);
    if let Some(request) = staged {
        command.env("AIRK_TEST_MAC_SETTINGS_REQUEST", request);
    }
    command.args(["--exact", CHILD, "--ignored", "--nocapture"]);
    Ok(command)
}

fn check(result: Output) -> Result<Output> {
    ensure!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(result)
}

fn settings_journey(
    through_wrapper: Option<(&Path, &str)>,
    damaged_pages: bool,
    remove_after_reset: bool,
    earlier: &str,
) -> Result<()> {
    let installation = install(
        earlier,
        Stand {
            wrapper: through_wrapper.is_some(),
            compiled_client: remove_after_reset,
            settled_catalog: false,
        },
    )?;
    let Prepared {
        fixture,
        root,
        program,
        state,
        data,
        package,
        request_folder,
        native_paths,
        image,
        digest,
        original,
        namespace: old_namespace,
    } = &installation;
    let (digest, old_namespace) = (*digest, *old_namespace);
    // The entry is on, and the service that it started has been stopped.
    let sign_in = fixture.pointer.with_file_name("fixture-login");
    if !remove_after_reset {
        write(&sign_in, b"idle")?;
    }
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
        let refused = purge_with_installed_client(&fixture.pointer, &client, image, &removal)?;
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
        run_mac_bridge(root, package, digest, swift, stop)?;
    } else {
        let mut repair = original.clone();
        repair.payload_inventory_sha256 = digest;
        repair.kind = if earlier == VERSION {
            OperationKind::Repair
        } else {
            OperationKind::Upgrade
        };
        repair.operation_id = Incarnation::from_bytes([0x9c; 16]);
        let request = request_folder.join("operation.json");
        write(&request, &canonical(&repair))?;
        let run = |mode: &str, staged: Option<&Path>| -> Result<Output> {
            Ok(setup_child(&installation, mode, staged)?.output()?)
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
        assert_eq!(actual.record.version, VERSION);
        if !remove_after_reset {
            let renewed = earlier != VERSION;
            assert_eq!(
                fs::read_to_string(&sign_in)?,
                if renewed { "renewed" } else { "idle" }
            );
        }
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
    let lease = ServiceLease::acquire(state)?;
    let namespace = Incarnation::from_bytes([8; 16]);
    let mut registry = ServiceRegistry::open_for_service(&lease, namespace)?;
    let new_namespace = registry.incarnation()?;
    assert_ne!(new_namespace, old_namespace);
    let _ = data_scope::bind(data, state, new_namespace)?;
    if removal.is_none() {
        let registration = airk_core::service::ProjectRegistration::new(
            display_path(&source),
            display_path(data),
            "new-folder".into(),
        )?;
        registry.register_with_setup(&registration, Some(false))?;
        assert!(registry.is_registered(registration.binding)?);
    }
    drop(registry);
    drop(lease);

    if let Some((mut removal, client)) = removal {
        removal.operation_id = Incarnation::from_bytes([0x99; 16]);
        let removed = purge_with_installed_client(&fixture.pointer, &client, image, &removal)?;
        assert!(removed.success, "{}", removed.text);
        let receipt = files::read_receipt(state, &removal.operation_id)?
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

const OLDER: &str = "1.10.3";
const READY: &str =
    "New Terminal windows know the airk command. If Terminal is open, open a new window.";
/// What each login check found: the installed client, and Setup's lines in the
/// startup file. A marker file makes the second check save a line of its own.
const LOGIN_SHELL: &str = r#"#!/bin/sh
client=$("$HOME/../program/AIRK.app/Contents/MacOS/airk" --version)
lines=$(grep -c '^# AIRK CLI PATH (managed macOS:' "$HOME/.zprofile" 2>/dev/null)
printf '%s|%s\n' "$client" "${lines:-0}" >>"$HOME/checks"
if [ -f "$HOME/save-at-second-check" ] && [ "$(grep -c '' "$HOME/checks")" -eq 2 ]; then
    printf '%s\n' '# saved meanwhile' >>"$HOME/.zprofile"
fi
[ ! -f "$HOME/.zprofile" ] || . "$HOME/.zprofile"
printf 'AIRK\0%s\0%s\0' "$PATH" "$HOME"
"#;

/// A prepared upgrade from the release before Setup edited startup files. A
/// person ends it with the printed command, without the wrapper.
struct Upgrade {
    installation: Prepared,
    operation: SetupOperation,
    login: PathBuf,
    staged: PathBuf,
}

fn prepared_upgrade() -> Result<Upgrade> {
    let installation = install(
        OLDER,
        Stand {
            wrapper: false,
            compiled_client: false,
            settled_catalog: true,
        },
    )?;
    let login = installation.root.join("login-home");
    airk_ipc::endpoint::prepare_root(&login)?;
    write(&login.join("zsh"), LOGIN_SHELL.as_bytes())?;
    fs::set_permissions(login.join("zsh"), fs::Permissions::from_mode(0o700))?;
    write(&login.join(".zprofile"), b"# mine\n")?;
    // This update renews an enabled sign-in entry. The marker keeps that private.
    let sign_in = installation.fixture.pointer.with_file_name("fixture-login");
    write(&sign_in, b"idle")?;
    let mut operation = installation.original.clone();
    operation.kind = OperationKind::Upgrade;
    operation.operation_id = Incarnation::from_bytes([0x9d; 16]);
    operation.payload_inventory_sha256 = installation.digest;
    operation.created_unix_ms = system_clock();
    operation.expires_unix_ms = operation.created_unix_ms + 120_000;
    write(
        &installation.request_folder.join("operation.json"),
        &canonical(&operation),
    )?;
    let staged = installation
        .program
        .join(unix_replacement::stage_name(&operation))
        .join("operation-request.json");
    let upgrade = Upgrade {
        installation,
        operation,
        login,
        staged,
    };
    check(upgrade.child("prepare", None)?.output()?)?;
    ensure!(
        !upgrade.login.join("checks").exists(),
        "preparation looked at the login shell"
    );
    Ok(upgrade)
}

impl Upgrade {
    fn child(&self, mode: &str, staged: Option<&Path>) -> Result<Command> {
        let mut command = setup_child(&self.installation, mode, staged)?;
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("AIRK_MAC_") {
                command.env_remove(name);
            }
        }
        command.env_remove("ZDOTDIR").env("HOME", &self.login);
        Ok(command)
    }

    fn finish(&self) -> Result<Command> {
        self.child("continue", Some(&self.staged))
    }

    fn profile(&self) -> Result<String> {
        Ok(fs::read_to_string(self.login.join(".zprofile"))?)
    }

    fn receipt(&self) -> PathBuf {
        PathBuf::from(files_receipt_path(
            &self.installation.state,
            self.operation.operation_id,
        ))
    }

    fn stage(&self) -> Result<Stage> {
        let (active, _) = transaction::read_active(&self.installation.fixture.pointer)?
            .context("setup owner missing")?;
        ensure!(
            active.operation.operation_id == self.operation.operation_id,
            "another setup owns the fixture"
        );
        Ok(active.stage)
    }
}

/// The output without the first lines of the test runner.
fn own_output(output: &[u8]) -> Result<String> {
    Ok(std::str::from_utf8(output)?
        .lines()
        .filter(|line| !line.is_empty() && *line != "running 1 test")
        .collect::<Vec<_>>()
        .join("\n"))
}

#[test]
fn mac_direct_continuation_checks_the_startup_file_before_and_after_placement() -> Result<()> {
    let upgrade = prepared_upgrade()?;
    let output = check(upgrade.finish()?.output()?)?;
    let shown = own_output(&output.stdout)?;
    assert_eq!(
        fs::read_to_string(upgrade.login.join("checks"))?,
        format!("airk {OLDER}|0\nairk {VERSION}|0\nairk {VERSION}|1\n")
    );
    let profile = upgrade.profile()?;
    assert!(profile.starts_with("# mine\n# AIRK CLI PATH (managed macOS: existing)\n"));
    assert_eq!(profile.matches("# AIRK CLI PATH").count(), 1);
    assert_eq!(
        fs::read_link(upgrade.login.join(".local/bin/airk"))?,
        upgrade
            .installation
            .program
            .join(upgrade.installation.native_paths.1)
    );
    // This path prints text for a person, and the notice ends it.
    assert_eq!(shown.lines().last(), Some(READY), "{shown}");
    assert_eq!(shown.matches(READY).count(), 1);
    assert!(!shown.contains("airk-setup-result/1"), "{shown}");
    assert!(!String::from_utf8(output.stderr)?.contains(READY));
    assert_eq!(upgrade.stage()?, Stage::Settled);

    // A save after the first check is newer than what Setup looked at.
    let upgrade = prepared_upgrade()?;
    write(&upgrade.login.join("save-at-second-check"), b"")?;
    let output = check(upgrade.finish()?.output()?)?;
    let shown = own_output(&output.stdout)?;
    assert!(
        shown.contains("unchanged because it changed during Setup."),
        "{shown}"
    );
    assert_eq!(upgrade.profile()?, "# mine\n# saved meanwhile\n");
    assert_eq!(
        fs::read_to_string(upgrade.login.join("checks"))?,
        format!("airk {OLDER}|0\nairk {VERSION}|0\n")
    );
    Ok(())
}

/// A setup that does not start the service keeps its stage. A removal retires
/// each finished stage, so that a new installation finds an empty folder.
#[test]
fn mac_removal_retires_stopped_stages_and_admits_a_new_installation() -> Result<()> {
    let upgrade = prepared_upgrade()?;
    let installation = &upgrade.installation;
    let pointer = &installation.fixture.pointer;
    write(&pointer.with_file_name("fixture-login"), b"absent")?;
    let finish = |mode: &str, staged: Option<&Path>| -> Result<Output> {
        let mut command = upgrade.child(mode, staged)?;
        command.env("AIRK_MAC_SKIP_TERMINAL_PATH", "1");
        check(command.output()?)
    };
    finish("continue", Some(&upgrade.staged))?;
    let older = upgrade.staged.parent().context("staged request folder")?;
    let request = installation.request_folder.join("operation.json");
    let repair = |id: u8| -> Result<PathBuf> {
        let mut operation = upgrade.operation.clone();
        operation.kind = OperationKind::Repair;
        operation.operation_id = Incarnation::from_bytes([id; 16]);
        operation.created_unix_ms = system_clock();
        operation.expires_unix_ms = operation.created_unix_ms + 120_000;
        write(&request, &canonical(&operation))?;
        finish("prepare", None)?;
        let stage = installation
            .program
            .join(unix_replacement::stage_name(&operation));
        finish("continue", Some(&stage.join("operation-request.json")))?;
        Ok(stage)
    };
    let copied = repair(0x9e)?;
    let moved = repair(0x9f)?;
    for stage in [older, copied.as_path(), moved.as_path()] {
        assert!(stage.join("payload").is_dir(), "{stage:?}");
        assert!(stage.join("placement/AIRK.app").is_dir(), "{stage:?}");
        // These setups ran directly, so Setup itself wrote its reports here.
        assert!(stage.join("leftovers.txt").is_file(), "{stage:?}");
        assert!(stage.join("leftovers-summary.txt").is_file(), "{stage:?}");
    }
    let kept = installation.root.join("moved-app");
    fs::rename(moved.join("placement/AIRK.app"), &kept)?;

    let mut removal = installation.original.clone();
    removal.kind = OperationKind::Uninstall;
    removal.requested_by = "airkctl".into();
    removal.operation_id = Incarnation::from_bytes([0x98; 16]);
    removal.payload_inventory_sha256 = installation.digest;
    removal.options.delete_indexes = IndexDeletion::Purge;
    removal.acknowledgements.index_reset = true;
    // The installed client is a script here, so nothing needs to run beneath it.
    let removed = purge_with_installed_client(
        pointer,
        Path::new("/usr/bin/env"),
        &installation.image,
        &removal,
    )?;
    assert!(removed.success, "{}", removed.text);
    let receipt = files::read_receipt(&installation.state, &removal.operation_id)?
        .context("missing removal receipt")?;
    assert!(receipt.closed && receipt.failure.is_none());
    assert!(
        receipt
            .leftovers
            .iter()
            .all(|left| !left.item.contains(".airk-replacement-")),
        "{:?}",
        receipt.leftovers
    );
    assert!(!installation.program.exists(), "{:?}", receipt.leftovers);
    assert!(kept.is_dir());

    let mut fresh = upgrade.operation.clone();
    fresh.kind = OperationKind::Install;
    fresh.operation_id = Incarnation::from_bytes([0xa0; 16]);
    fresh.created_unix_ms = system_clock();
    fresh.expires_unix_ms = fresh.created_unix_ms + 120_000;
    write(&request, &canonical(&fresh))?;
    finish("review-fresh", None)?;
    let plan: Value = serde_json::from_slice(&fs::read(
        installation.request_folder.join("installer-result.json"),
    )?)?;
    assert_eq!(plan["action"], "install", "{plan}");
    // An empty blocker list counts only for the folders of this fixture.
    let id = plan::fresh_install_id(fresh.operation_id).to_string();
    let generation = airk_installer::runtime_install::state_contract::managed_generation_folder();
    let mut expected = vec![("program", installation.program.clone())];
    for ((role, leaf), base) in [
        ("data", "indexes"),
        ("state", "service"),
        ("cache", "service"),
        ("logs", "service"),
    ]
    .into_iter()
    .zip(fresh_bases(&installation.root))
    {
        let folder = base.join("trim").join(&id).join(&generation);
        expected.push((role, folder.join(role).join(leaf)));
    }
    for (role, path) in expected {
        assert!(path.starts_with(&installation.root), "{role}: {plan}");
        assert_eq!(plan["locations"][role], display_path(&path), "{plan}");
    }
    assert_eq!(plan["blockers"], json!([]), "{plan}");
    Ok(())
}

#[test]
fn mac_continued_settlement_keeps_the_result_and_the_terminal_notice_apart() -> Result<()> {
    for opted_out in [false, true] {
        let upgrade = prepared_upgrade()?;
        write(&upgrade.installation.root.join("stop-at"), b"before-settle")?;
        let stopped = upgrade.finish()?.output()?;
        assert_eq!(
            stopped.status.code(),
            Some(91),
            "{}",
            String::from_utf8_lossy(&stopped.stderr)
        );
        assert_eq!(upgrade.stage()?, Stage::PairPublished);
        assert_eq!(upgrade.profile()?, "# mine\n");
        let receipt = fs::read(upgrade.receipt())?;
        let closed: SetupReceipt = serde_json::from_slice(&receipt)?;
        assert!(closed.closed && closed.failure.is_none());
        assert!(closed.reached(SetupPhase::LoginRegistered));

        let mut finish = upgrade.finish()?;
        if opted_out {
            finish.env("AIRK_MAC_SKIP_TERMINAL_PATH", "1");
        }
        let output = check(finish.output()?)?;
        // All of standard output is the one result that a program reads.
        let result: Value = serde_json::from_str(&own_output(&output.stdout)?)?;
        assert_eq!(result["schema"], "airk-setup-result/1");
        assert_eq!(result["status"], "complete");
        assert_eq!(
            result["operation_id"],
            json!(upgrade.operation.operation_id)
        );
        let notice = if opted_out {
            format!(
                "Setup left {}/.zprofile unchanged because you used --no-terminal-path.\n",
                display_path(&upgrade.login)
            )
        } else {
            format!("{READY}\n")
        };
        let errors = String::from_utf8(output.stderr)?;
        assert_eq!(errors.matches(&notice).count(), 1, "{errors}");
        let profile = upgrade.profile()?;
        if opted_out {
            assert_eq!(profile, "# mine\n");
        } else {
            assert_eq!(profile.matches("# AIRK CLI PATH").count(), 1);
        }
        assert_eq!(upgrade.stage()?, Stage::Settled);
        assert_eq!(fs::read(upgrade.receipt())?, receipt);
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
