// SPDX-License-Identifier: Apache-2.0
//! Windows setup journeys against a private I4 authority. Inert package files
//! model Authenticode and the CLI process adapter. Setup, sealing, startup
//! admission and the retained store run through their native owners.
use super::*;
use airk_core::install_record::{
    IndexDeletion, OperationKind, REPLACEMENT_NOTICE_FILE,
    inno_handoff::{HANDOFF_FILE, HANDOFF_SCHEMA, InnoHandoff, ORIGINAL_OPERATION},
    payload_inventory::INVENTORY_SCHEMA,
    setup_recovery::{
        InstallationImage,
        active::{ActiveSetup, Stage, Target},
    },
};
use airk_process::directory::OpenedDirectory;
use airk_process::signature::{Refusal, Verdict};
use std::{
    cell::{Cell, RefCell},
    fs,
    process::Command,
};
use transaction::tests::{Fixture, RetainedFixture, fixture, seed_retained, write};

mod kept;
mod setup_temporaries;

mod compiled_settings;
mod settings_review;

const CHILD_ROOT: &str = "AIRK_TEST_IN_PLACE_INTERRUPTED_ROOT";
const INTERRUPTED: i32 = 91;

struct FixturePlatform {
    pointer: PathBuf,
    root: PathBuf,
    image: RefCell<PathBuf>,
    version: Cell<&'static str>,
    protocol: Cell<u32>,
    host: Cell<Host>,
    signing: Signing,
    starts: Cell<usize>,
    refuse_start: Cell<bool>,
    login_registration: RefCell<Option<(String, bool)>>,
    mac_login: Cell<Option<airk_installer::service_manager::MacLoginState>>,
    reinstall_time: Cell<u64>,
    session_wait: RefCell<Option<SessionWaitProbe>>,
    interrupt_after: Cell<Option<&'static str>>,
    exit_after_interruption: Cell<bool>,
    settings_hook: RefCell<Option<(&'static str, SettingsHook)>>,
    settings_capacity: Cell<Option<u64>>,
    /// The folder that stands in for Local AppData in a default placement.
    account: RefCell<Option<PathBuf>>,
    /// Simulated HKCU Windows uninstall entry and optional path probe override.
    uninstall_registration: RefCell<(
        Option<inno::registration::RawRegistration>,
        Option<inno::registration::PathProbe>,
    )>,
}

type SettingsHook = Box<dyn FnOnce() -> Result<()>>;

struct SessionWaitProbe {
    needs_notice: bool,
    stuck: bool,
    calls: Vec<(bool, Stage, usize)>,
}

thread_local! {
    static PLATFORM: RefCell<Option<FixturePlatform>> = const { RefCell::new(None) };
}

/// Also keeps the thread's sign-in commands away from the real Task Scheduler.
pub(super) struct FixtureScope {
    tasks: airk_installer::service_manager::task_fixture::Scheduler,
}
impl Drop for FixtureScope {
    fn drop(&mut self) {
        PLATFORM.set(None);
    }
}

pub(super) fn scoped_platform(fixture: &Fixture, image: PathBuf) -> FixtureScope {
    scoped_pointer(
        &fixture.pointer,
        fixture.original.record.signing.clone(),
        image,
    )
}

fn scoped_pointer(pointer: &Path, signing: Signing, image: PathBuf) -> FixtureScope {
    PLATFORM.with_borrow_mut(|selected| {
        assert!(selected.is_none());
        *selected = Some(FixturePlatform {
            pointer: pointer.to_path_buf(),
            root: pointer.parent().unwrap().parent().unwrap().to_path_buf(),
            image: RefCell::new(image),
            version: Cell::new(VERSION),
            protocol: Cell::new(airk_core::service::PROTOCOL_VERSION),
            host: Cell::new(Host::Windows),
            signing,
            starts: Cell::new(0),
            refuse_start: Cell::new(false),
            login_registration: RefCell::new(None),
            mac_login: Cell::new(None),
            reinstall_time: Cell::new(clock()),
            session_wait: RefCell::new(None),
            interrupt_after: Cell::new(None),
            exit_after_interruption: Cell::new(false),
            settings_hook: RefCell::new(None),
            settings_capacity: Cell::new(None),
            account: RefCell::new(None),
            uninstall_registration: RefCell::new((None, None)),
        });
    });
    FixtureScope {
        tasks: airk_installer::service_manager::task_fixture::Scheduler::new(),
    }
}

pub(super) fn uninstall_registration() -> Option<(
    Option<inno::registration::RawRegistration>,
    Option<inno::registration::PathProbe>,
)> {
    PLATFORM.with_borrow(|platform| {
        platform
            .as_ref()
            .map(|fixture| fixture.uninstall_registration.borrow().clone())
    })
}

pub(super) fn mac_login() -> Option<airk_installer::service_manager::MacLoginState> {
    PLATFORM.with_borrow(|platform| {
        platform
            .as_ref()
            .and_then(|fixture| fixture.mac_login.get())
    })
}

pub(super) fn pointer() -> Option<PathBuf> {
    PLATFORM.with_borrow(|platform| platform.as_ref().map(|fixture| fixture.pointer.clone()))
}

pub(super) fn home() -> Option<PathBuf> {
    PLATFORM.with_borrow(|platform| platform.as_ref().map(|fixture| fixture.root.join("home")))
}

pub(super) fn account_base() -> Option<PathBuf> {
    PLATFORM.with_borrow(|platform| {
        platform
            .as_ref()
            .and_then(|fixture| fixture.account.borrow().clone())
    })
}

pub(super) fn build_version() -> Option<&'static str> {
    PLATFORM.with_borrow(|platform| platform.as_ref().map(|fixture| fixture.version.get()))
}

pub(super) fn build_protocol() -> Option<u32> {
    PLATFORM.with_borrow(|platform| platform.as_ref().map(|fixture| fixture.protocol.get()))
}

pub(super) fn host() -> Option<Host> {
    PLATFORM.with_borrow(|platform| platform.as_ref().map(|fixture| fixture.host.get()))
}

pub(super) fn session_wait(images: &[PathBuf]) -> Option<Result<String>> {
    PLATFORM.with_borrow(|platform| {
        let fixture = platform.as_ref()?;
        let mut probe = fixture.session_wait.borrow_mut();
        let probe = probe.as_mut()?;
        let notice = fixture
            .pointer
            .with_file_name(REPLACEMENT_NOTICE_FILE)
            .exists();
        let result = (|| -> Result<String> {
            let (owner, _) =
                transaction::read_active(&fixture.pointer)?.context("wait has no setup owner")?;
            probe.calls.push((notice, owner.stage, images.len()));
            ensure!(
                !probe.stuck && (!probe.needs_notice || notice),
                "installation_files_in_use: simulated editor session is still open"
            );
            Ok("fixture session closed".into())
        })();
        Some(result)
    })
}

fn arm_interruption(boundary: &'static str) {
    PLATFORM.with_borrow(|platform| {
        platform
            .as_ref()
            .unwrap()
            .interrupt_after
            .set(Some(boundary))
    });
}

pub(super) fn interrupt_after(boundary: &str) -> Result<()> {
    let interrupted = PLATFORM.with_borrow(|platform| {
        platform.as_ref().is_some_and(|fixture| {
            if fixture.interrupt_after.get() == Some(boundary) {
                fixture.interrupt_after.set(None);
                if fixture.exit_after_interruption.get() {
                    std::process::exit(INTERRUPTED);
                }
                true
            } else {
                false
            }
        })
    });
    ensure!(!interrupted, "fixture interrupted after {boundary}");
    Ok(())
}

pub(super) fn settings_checkpoint(point: &str) -> Result<()> {
    let hook = PLATFORM.with_borrow(|platform| {
        let fixture = platform.as_ref()?;
        let mut hook = fixture.settings_hook.borrow_mut();
        if hook
            .as_ref()
            .is_some_and(|(selected, _)| *selected == point)
        {
            hook.take().map(|(_, action)| action)
        } else {
            None
        }
    });
    hook.map_or(Ok(()), |action| action())
}

pub(super) fn settings_capacity() -> Option<u64> {
    PLATFORM.with_borrow(|platform| platform.as_ref()?.settings_capacity.get())
}

pub(super) fn own_image() -> Option<PathBuf> {
    PLATFORM.with_borrow(|platform| {
        platform
            .as_ref()
            .map(|fixture| fixture.image.borrow().clone())
    })
}

fn fixture_file(fixture: &FixturePlatform, path: &Path) -> Result<PathBuf> {
    let actual = path.canonicalize()?;
    ensure!(
        actual.starts_with(fixture.root.canonicalize()?),
        "test platform refuses nonfixture images"
    );
    Ok(actual)
}

pub(super) fn verify_signed_fixture(
    signing: &Signing,
    images: &[&Path],
) -> Option<std::result::Result<Verdict, Refusal>> {
    PLATFORM.with_borrow(|platform| {
        platform.as_ref().map(|fixture| {
            let verify = || -> Result<Verdict> {
                ensure!(signing == &fixture.signing, "fixture signer differs");
                for image in images {
                    let mut image = fixture_file(fixture, image)?;
                    if matches!(signing, Signing::Macos { .. }) && image.is_dir() {
                        ensure!(image.file_name().is_some_and(|name| name == "AIRK.app"));
                        image = image.join("Contents/MacOS/airksvc");
                    }
                    files::digest_file(&image)?;
                }
                Ok(Verdict::Signed)
            };
            verify().map_err(|error| Refusal {
                code: "in_place_fixture_image_refused",
                message: format!("{error:#}"),
            })
        })
    })
}

pub(super) fn check_cli(path: &Path, expected: &str) -> Result<()> {
    PLATFORM.with_borrow(|platform| {
        let Some(fixture) = platform else {
            return airk_installer::service_manager::check_executable_identity(path, expected);
        };
        let bytes = files::read_bounded(&fixture_file(fixture, path)?, 128, true)?;
        ensure!(
            String::from_utf8(bytes)?.trim() == expected,
            "fixture CLI version differs"
        );
        Ok(())
    })
}

pub(super) fn start(airkctl: &Path) -> Option<Result<String>> {
    PLATFORM.with_borrow(|platform| {
        platform.as_ref().map(|fixture| {
            check_cli(airkctl, &format!("airk {}", fixture.version.get()))?;
            let installed = files::read_installation()?.context("fixture service is missing")?;
            let program = Path::new(&installed.record.locations.program);
            let launched = program.join(&installed.record.executables.airk.path);
            let previous = fixture.image.replace(fixture_file(fixture, &launched)?);
            let gate = start_gate(Path::new(&installed.record.locations.state));
            let _ = fixture.image.replace(previous);
            ensure!(
                gate?.is_none(),
                "published candidate must start under the completing owner"
            );
            fixture.starts.set(fixture.starts.get() + 1);
            ensure!(
                !fixture.refuse_start.get(),
                "fixture candidate failed to start"
            );
            Ok("fixture startup admitted".into())
        })
    })
}

pub(super) fn registered_fixture(target: &LoginTarget) -> Option<bool> {
    PLATFORM.with_borrow(|platform| {
        let platform = platform.as_ref()?;
        let registration = platform.login_registration.borrow();
        let (command, registered) = registration.as_ref()?;
        Some(*registered && command == &target.command())
    })
}

const fn clock() -> u64 {
    1_800_000_100_000
}

fn package(
    folder: &Path,
    record: &InstallRecord,
    version: &str,
    image_contents: &[u8],
    extra_files: &[(&str, &[u8])],
) -> Result<Vec<u8>> {
    let ctl = format!("airk {version}\n");
    let mut listed = serde_json::Map::new();
    let executables = [
        (record.executables.airk.path.as_str(), image_contents),
        (record.executables.airkctl.path.as_str(), ctl.as_bytes()),
    ];
    for (relative, bytes) in executables.into_iter().chain(extra_files.iter().copied()) {
        let destination = folder.join(relative);
        airk_ipc::endpoint::prepare_root(destination.parent().context("payload parent")?)?;
        write(&destination, bytes)?;
        listed.insert(
            relative.to_owned(),
            json!({"sha256": files::digest_bytes(bytes), "bytes": bytes.len()}),
        );
    }
    let (inventory_sha256, bundle_sha256) = airk_https::admin_plane::embedded_asset_digests();
    let inventory = serde_json::to_vec(&json!({
        "schema": INVENTORY_SCHEMA,
        "version": version,
        "channel": record.channel,
        "target": record.target,
        "executables": {
            "airk": record.executables.airk.path,
            "airkctl": record.executables.airkctl.path,
        },
        "files": listed,
        "admin_assets": { "inventory_sha256": inventory_sha256, "bundle_sha256": bundle_sha256 },
        "signing": record.signing,
    }))?;
    write(&folder.join(INVENTORY_FILE), &inventory)?;
    Ok(inventory)
}

fn operation_for(image: &Fixture, kind: OperationKind, bytes: &[u8]) -> SetupOperation {
    let mut operation = image.operation.clone();
    operation.kind = kind;
    operation.payload_inventory_sha256 = files::digest_bytes(bytes);
    operation.created_unix_ms = clock() - 1;
    operation.expires_unix_ms = clock() + 60_000;
    operation.acknowledgements.predecessor_removal = false;
    operation.acknowledgements.index_reset = false;
    operation.options.delete_indexes = IndexDeletion::Keep;
    operation.options.login_startup = false;
    operation.options.trust = None;
    operation.options.start = true;
    operation
}

fn new_receipt(operation: &SetupOperation) -> SetupReceipt {
    SetupReceipt {
        schema: SETUP_RECEIPT_SCHEMA.into(),
        operation_id: operation.operation_id,
        operation_sha256: files::digest_bytes(&canonical(operation)),
        kind: operation.kind,
        expires_unix_ms: operation.expires_unix_ms,
        steps: Vec::new(),
        retired: Vec::new(),
        leftovers: Vec::new(),
        failure: None,
        closed: false,
    }
}

fn seed_installed(
    fixture: &Fixture,
    version: &str,
    extra_files: &[(&str, &[u8])],
) -> Result<InstallationImage> {
    seed_installed_state(fixture, version, extra_files, None)
}

fn seed_installed_state(
    fixture: &Fixture,
    version: &str,
    extra_files: &[(&str, &[u8])],
    contract: Option<(&str, u32)>,
) -> Result<InstallationImage> {
    let program = Path::new(&fixture.original.record.locations.program);
    let inventory_bytes = package(
        program,
        &fixture.original.record,
        version,
        b"original service",
        extra_files,
    )?;
    let original_wrapper = program.with_file_name("original-wrapper");
    let mut operation = operation_for(fixture, OperationKind::Install, &inventory_bytes);
    operation.operation_id = Incarnation::from_bytes([0x71; 16]);
    operation.options.start = false;
    airk_ipc::endpoint::prepare_root(&original_wrapper)?;
    let mut seeded = Setup {
        inventory: PayloadInventory::decode(&inventory_bytes, operation.payload_inventory_sha256)?,
        receipt: new_receipt(&operation),
        operation,
        operation_path: original_wrapper.join("operation.json"),
        mode: Mode::Complete,
        existing: None,
        clock,
        host: Host::current(),
        readiness: None,
        owner: None,
        purge_control: None,
        purged_data_root: None,
        takeover: None,
    };
    let mut original = seeded.candidate_image()?;
    if let Some((state, protocol)) = contract {
        original.record.contracts.state = state.into();
        original.record.contracts.i1_protocol = protocol;
        original.pointer.record_sha256 = files::digest_bytes(&canonical(&original.record));
    }
    let mut owner = transaction::Owner::admit(
        &fixture.pointer,
        &seeded.operation,
        clock(),
        None,
        Some(original.clone()),
        None,
        None,
    )?;
    owner.ensure_roots()?;
    owner.advance(Stage::Prepared)?;
    files::write_record(
        &owner.pinned_root("program")?.context("program root")?,
        &original.record,
    )?;
    files::write_pointer(owner.authority(), &original.pointer)?;
    owner.advance(Stage::PairPublished)?;

    if original.record.installed_by.installer == Installer::Inno {
        let executable = |name: &str, contents: &[u8]| -> Result<Executable> {
            write(&program.join(name), contents)?;
            Ok(Executable {
                path: name.into(),
                sha256: files::digest_bytes(contents),
                bytes: contents.len() as u64,
            })
        };
        let handoff = InnoHandoff {
            schema: HANDOFF_SCHEMA.into(),
            install_id: original.record.install_id,
            operation_id: seeded.operation.operation_id,
            version: original.record.version.clone(),
            capability: ORIGINAL_OPERATION.into(),
            uninstaller: executable("unins000.exe", b"fixture uninstaller")?,
            data: executable("unins000.dat", b"fixture uninstall log")?,
        };
        write(&program.join(HANDOFF_FILE), &canonical(&handoff))?;
    }

    seeded.owner = Some(owner);
    for (phase, outcome) in [
        (SetupPhase::RecordWritten, "written"),
        (SetupPhase::PointerWritten, "written"),
    ] {
        seeded.record(phase, outcome, "")?;
    }
    let _scope = scoped_platform(
        fixture,
        program.join(&original.record.executables.airk.path),
    );
    seeded.close()?;
    Ok(original)
}

fn old_install_with_failed_login(fixture: &Fixture, version: &str) -> Result<InstallationImage> {
    let original = seed_installed(fixture, version, &[])?;
    let mut owner = transaction::Owner::observe(&fixture.pointer)?.context("original owner")?;
    owner.active.operation.options.start = true;
    owner.active.operation.options.login_startup = true;
    owner.active.stage = Stage::PairPublished;
    owner.active.operation_sha256 = files::digest_bytes(&canonical(&owner.active.operation));
    let Target::Place { publication } = &mut owner.active.target else {
        bail!("placing fixture");
    };
    publication.operation_sha256 = owner.active.operation_sha256;
    owner
        .active
        .validate()
        .map_err(|error| anyhow::anyhow!("{}", error.code()))?;
    write(
        &fixture.pointer.with_file_name("active-setup.json"),
        &canonical(&owner.active),
    )?;
    let mut receipt = new_receipt(&owner.active.operation);
    receipt.closed = true;
    receipt.failure = Some(airk_core::install_record::SetupFailure {
        code: "login_startup_failed".into(),
        message: "systemd user startup unavailable".into(),
        at_unix_ms: clock(),
    });
    for (phase, outcome) in [
        (SetupPhase::Locked, "locked"),
        (SetupPhase::PredecessorsRetired, "retired"),
        (SetupPhase::ServiceDrained, "absent"),
        (SetupPhase::ServiceDrained, "absent"),
        (SetupPhase::Placed, "verified"),
        (SetupPhase::RecordWritten, "written"),
        (SetupPhase::PointerWritten, "written"),
        (SetupPhase::LoginFailed, "login_failed"),
        (SetupPhase::LegacyTrustRetired, "absent"),
        (SetupPhase::Started, "started"),
        (SetupPhase::Healthy, "healthy"),
        (SetupPhase::Complete, "closed"),
    ] {
        receipt.steps.push(airk_core::install_record::SetupStep {
            phase,
            at_unix_ms: clock(),
            outcome: outcome.into(),
            detail: String::new(),
        });
    }
    files::write_receipt(
        &owner.pinned_root("state")?.context("original state root")?,
        &receipt,
    )?;
    Ok(original)
}

#[tokio::test(flavor = "current_thread")]
async fn login_startup_failure_does_not_block_same_package_upgrade() -> Result<()> {
    replace_after_legacy_login_failure(OperationKind::Upgrade, "1.9.0").await
}

#[tokio::test(flavor = "current_thread")]
async fn login_startup_failure_does_not_block_same_package_repair() -> Result<()> {
    replace_after_legacy_login_failure(OperationKind::Repair, VERSION).await
}

async fn replace_after_legacy_login_failure(kind: OperationKind, version: &str) -> Result<()> {
    let mut fixture = fixture(false)?;
    fixture.operation.requested_by = "install-sh".into();
    let original = old_install_with_failed_login(&fixture, version)?;
    let package_dir = fixture.pointer.with_file_name("replacement");
    let (operation, request) = stage_candidate(
        &fixture,
        &original.record,
        &package_dir,
        VERSION,
        fixture.operation.operation_id,
        kind,
        &[],
    )?;
    let service = &original.record.executables.airk.path;
    let _scope = scoped_platform(&fixture, package_dir.join(service));
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().host.set(Host::Linux));
    run_unix_request(request, SetupMode::Prepare).await?;
    let app = Path::new(&original.record.locations.program);
    let stage = app.join(format!(".airk-replacement-{}", operation.operation_id));
    let retained = stage.join("payload").join(service);
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().image.replace(retained));
    run_unix_request(stage.join("operation-request.json"), SetupMode::Complete).await?;
    let current = files::read_installation()?.context("replacement missing")?;
    let state = Path::new(&current.record.locations.state);
    let receipt =
        files::read_receipt(state, &operation.operation_id)?.context("receipt missing")?;
    assert!(receipt.closed && receipt.failure.is_none());
    assert!(!receipt.reached(SetupPhase::LoginRegistered));
    assert!(
        !registered_fixture(&login_target(state)?.context("installed login target")?)
            .unwrap_or(false)
    );
    assert_eq!(current.record.version, VERSION);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn login_startup_failure_does_not_block_shell_removal() -> Result<()> {
    let mut fixture = fixture(false)?;
    fixture.operation.requested_by = "install-sh".into();
    let original = old_install_with_failed_login(&fixture, VERSION)?;
    let program = Path::new(&original.record.locations.program);
    let inventory = fs::read(program.join(INVENTORY_FILE))?;
    let mut operation = operation_for(&fixture, OperationKind::Uninstall, &inventory);
    operation.requested_by = "airkctl".into();
    operation.options.start = false;
    operation.options.delete_indexes = IndexDeletion::Purge;
    operation.acknowledgements.index_reset = true;
    let folder = fixture.pointer.with_file_name("removal");
    airk_ipc::endpoint::prepare_root(&folder)?;
    let request = folder.join("operation.json");
    write(&request, &canonical(&operation))?;
    let _scope = scoped_platform(
        &fixture,
        program.join(&original.record.executables.airk.path),
    );
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().host.set(Host::Linux));
    run_unix_request(request, SetupMode::Complete).await?;
    assert!(files::read_installation()?.is_none());
    let receipt = files::read_receipt(
        Path::new(&operation.locations.state),
        &operation.operation_id,
    )?
    .context("removal receipt missing")?;
    assert!(receipt.closed && receipt.failure.is_none() && receipt.reached(SetupPhase::DataPurged));
    Ok(())
}

struct Journey {
    _scope: FixtureScope,
    fixture: Fixture,
    original: InstallationImage,
    retained: RetainedFixture,
    operation: SetupOperation,
    request: PathBuf,
}

fn stage_candidate(
    fixture: &Fixture,
    original: &InstallRecord,
    payload: &Path,
    version: &str,
    operation_id: Incarnation,
    kind: OperationKind,
    replacement_files: &[(&str, &[u8])],
) -> Result<(SetupOperation, PathBuf)> {
    airk_ipc::endpoint::prepare_root(payload)?;
    let inventory = package(
        payload,
        original,
        version,
        format!("replacement service {version}").as_bytes(),
        replacement_files,
    )?;
    let mut operation = operation_for(fixture, kind, &inventory);
    operation.operation_id = operation_id;
    let request = payload.join("operation-request.json");
    write(&request, &canonical(&operation))?;
    Ok((operation, request))
}

impl Journey {
    fn new(
        old_version: &str,
        kind: OperationKind,
        original_files: &[(&str, &[u8])],
        replacement_files: &[(&str, &[u8])],
    ) -> Result<Self> {
        Self::new_with_version(
            old_version,
            VERSION,
            kind,
            original_files,
            replacement_files,
        )
    }

    fn new_with_version(
        old_version: &str,
        version: &'static str,
        kind: OperationKind,
        original_files: &[(&str, &[u8])],
        replacement_files: &[(&str, &[u8])],
    ) -> Result<Self> {
        let fixture = fixture(false)?;
        let retained = seed_retained(&fixture)?;
        let original = seed_installed(&fixture, old_version, original_files)
            .context("seed settled Inno fixture")?;
        let root = fixture.pointer.parent().unwrap().parent().unwrap();
        let payload = root.join("wrapper");
        let (operation, request) = stage_candidate(
            &fixture,
            &original.record,
            &payload,
            version,
            fixture.operation.operation_id,
            kind,
            replacement_files,
        )?;
        let scope = scoped_platform(
            &fixture,
            payload.join(&original.record.executables.airk.path),
        );
        PLATFORM.with_borrow(|p| p.as_ref().unwrap().version.set(version));
        Ok(Self {
            _scope: scope,
            fixture,
            original,
            retained,
            operation,
            request,
        })
    }

    fn next_upgrade(
        &mut self,
        version: &'static str,
        replacement_files: &[(&str, &[u8])],
    ) -> Result<()> {
        let installed = files::read_installation()?.context("fixture installation missing")?;
        self.original = InstallationImage {
            pointer: installed.pointer,
            record: installed.record,
        };
        let root = self.fixture.pointer.parent().unwrap().parent().unwrap();
        let payload = root.join("wrapper-next");
        (self.operation, self.request) = stage_candidate(
            &self.fixture,
            &self.original.record,
            &payload,
            version,
            Incarnation::from_bytes([0x72; 16]),
            OperationKind::Upgrade,
            replacement_files,
        )?;
        PLATFORM.with_borrow(|p| {
            let platform = p.as_ref().unwrap();
            platform.version.set(version);
            platform.starts.set(0);
            platform
                .image
                .replace(payload.join(&self.original.record.executables.airk.path));
        });
        Ok(())
    }

    async fn run(&self, mode: SetupMode) -> Result<()> {
        run_with(
            SetupRequest {
                operation: self.request.clone(),
                mode,
                wrapper_script: None,
                wrapper_silent: true,
                confirm_settings_reset: false,
                cli_alias: None,
                cli_alias_search_path: None,
                managed_placement: None,
                wait_until: None,
            },
            || PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().reinstall_time.get()),
        )
        .await
        .with_context(|| format!("fixture setup mode {mode:?}"))
    }

    fn receipt(&self) -> Result<SetupReceipt> {
        files::read_receipt(
            Path::new(&self.operation.locations.state),
            &self.operation.operation_id,
        )?
        .context("fixture setup receipt missing")
    }

    async fn prepare(&self, expected: &str) -> Result<()> {
        self.run(SetupMode::Plan).await?;
        let report: Value =
            serde_json::from_slice(&fs::read(self.request.with_file_name("plan.json"))?)?;
        assert_eq!(report["kind"], expected);
        assert_eq!(report["location_problems"], json!([]));
        assert_eq!(report["blockers"], json!([]));
        assert_eq!(report["predecessors"], json!([]));
        self.run(SetupMode::Prepare).await?;
        let receipt = self.receipt()?;
        assert!(
            receipt.reached(SetupPhase::ServiceDrained) && !receipt.reached(SetupPhase::Placed)
        );
        assert!(!receipt.closed);
        assert!(
            self.fixture
                .pointer
                .with_file_name("replacing.json")
                .is_file()
        );
        Ok(())
    }

    fn place(&self) -> Result<()> {
        place_fixture_payload(&self.operation, &self.request)
    }

    async fn finish(&self) -> Result<()> {
        self.place()?;
        self.run(SetupMode::Complete).await?;
        self.run(SetupMode::SealInno).await?;
        let receipt = self.receipt()?;
        assert!(receipt.closed && receipt.failure.is_none());
        assert!(receipt.reached(SetupPhase::Placed) && receipt.reached(SetupPhase::Healthy));
        assert!(!receipt.reached(SetupPhase::DataPurged));
        assert!(
            !self
                .fixture
                .pointer
                .with_file_name("replacing.json")
                .exists()
        );
        assert_eq!(
            PLATFORM.with_borrow(|p| p.as_ref().unwrap().starts.get()),
            1
        );
        let installed = files::read_installation()?.context("replacement installation missing")?;
        assert_eq!(installed.record.version, setup_version());
        assert_eq!(installed.record.install_id, self.original.record.install_id);
        assert_eq!(
            installed.record.installed_by.operation_id,
            self.operation.operation_id
        );
        assert_eq!(installed.record.locations, self.original.record.locations);
        let folder = self.request.parent().context("wrapper folder")?;
        assert!(
            installer_result(folder).map_or(true, |result| result["state"] != "complete"),
            "native setup does not claim the wrapper's last step"
        );
        self.run(SetupMode::Report { failed: false }).await?;
        let result = installer_result(folder)?;
        assert_eq!(result["state"], "complete");
        assert_eq!(result["installed"]["version"], setup_version());
        assert_ne!(
            installed.record.executables.airk.sha256,
            self.original.record.executables.airk.sha256
        );
        verify_existing(&self.fixture.pointer)?;
        self.retained.assert_preserved()
    }
}

fn place_fixture_payload(operation: &SetupOperation, request: &Path) -> Result<()> {
    let program = Path::new(&operation.locations.program);
    let payload = request.parent().context("fixture payload root missing")?;
    let inventory = files::read_inventory(
        &payload.join(INVENTORY_FILE),
        operation.payload_inventory_sha256,
    )?;
    for relative in inventory
        .files
        .keys()
        .map(String::as_str)
        .chain([INVENTORY_FILE])
    {
        let placed = fs::read(payload.join(relative))?;
        let destination = program.join(relative);
        airk_ipc::endpoint::prepare_root(destination.parent().context("payload parent")?)?;
        write(&destination, &placed)?;
    }
    Ok(())
}

/// An installed build whose storage is from an earlier generation.
#[derive(Clone, Copy)]
struct Source {
    version: &'static str,
    state: &'static str,
    protocol: u32,
    /// Whether its folders lie below `trim/<install-id>/`, beside the new ones.
    trim: bool,
}

const SOURCE_1915: Source = Source {
    version: "1.9.15",
    state: "airk-state/1",
    protocol: 1,
    trim: false,
};
const SOURCE_201: Source = Source {
    version: "1.9.201",
    state: "airk-state/2",
    protocol: 2,
    trim: true,
};

/// The four storage locations below `namespace`.
fn storage(program: &str, namespace: &Path) -> airk_core::install_record::Locations {
    airk_core::install_record::Locations {
        program: program.to_owned(),
        data: display_path(&namespace.join("data").join("indexes")),
        state: display_path(&namespace.join("state").join("service")),
        cache: display_path(&namespace.join("cache").join("service")),
        logs: display_path(&namespace.join("logs").join("service")),
    }
}

/// Install `source` below `base` and return its settled image.
fn seed_source(fixture: &mut Fixture, source: Source, base: &Path) -> Result<InstallationImage> {
    if source.trim {
        // The seeding operation is [0x71; 16]; its installation ID follows.
        let id = plan::fresh_install_id(Incarnation::from_bytes([0x71; 16]));
        fixture.operation.locations = storage(
            &fixture.operation.locations.program,
            &base.join("trim").join(id.to_string()),
        );
    }
    let original = seed_installed_state(
        fixture,
        source.version,
        &[],
        Some((source.state, source.protocol)),
    )?;
    assert_eq!(original.record.locations, fixture.operation.locations);
    Ok(original)
}

#[tokio::test]
async fn replacing_1915_resumes_at_every_stage_and_admits_only_fresh_storage() -> Result<()> {
    replace_running_source(SOURCE_1915).await
}

#[tokio::test]
async fn replacing_201_resumes_at_every_stage_and_admits_only_fresh_storage() -> Result<()> {
    replace_running_source(SOURCE_201).await
}

/// A candidate speaking protocol 3 replaces a running `source`.
async fn replace_running_source(source: Source) -> Result<()> {
    use effects::lifecycle::tests::{Running, Service};

    let mut fixture = fixture(false)?;
    let root = fixture
        .pointer
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    let base = root.join("fresh roots");
    let original = seed_source(&mut fixture, source, &base)?;
    let wrapper = root.join("trim-wrapper");
    let (mut operation, request) = stage_candidate(
        &fixture,
        &original.record,
        &wrapper,
        "1.9.202",
        Incarnation::from_bytes([0xa7; 16]),
        OperationKind::Upgrade,
        &[],
    )?;
    let _scope = scoped_platform(
        &fixture,
        wrapper.join(&original.record.executables.airk.path),
    );
    PLATFORM.with_borrow(|p| {
        let platform = p.as_ref().unwrap();
        platform.version.set("1.9.202");
        platform.protocol.set(3);
    });

    let old_control = Path::new(&original.record.locations.state);
    let provider = old_control.join("provider-completions");
    airk_ipc::endpoint::prepare_root(&provider)?;
    let prior_artifacts = [
        (
            old_control.join("service-1.4.sqlite3"),
            b"corrupt predecessor database fixture".as_slice(),
        ),
        (
            old_control.join("service-1.4.sqlite3-wal"),
            b"corrupt predecessor WAL fixture".as_slice(),
        ),
        (
            provider.join("completion.json"),
            b"corrupt predecessor completion fixture".as_slice(),
        ),
        (
            old_control.join("native-checkpoint-11111111111111111111111111111111.json"),
            br#"{"schema":1,"provider":{"fixture":"prior packet bytes"}}"#.as_slice(),
        ),
    ];
    for (path, contents) in &prior_artifacts {
        write(path, contents)?;
    }
    let error = start_gate(old_control)
        .err()
        .context("old state admitted")?;
    assert!(format!("{error:#}").contains("in_place_state_incompatible"));
    let error = serve_login(original.record.install_id).await.unwrap_err();
    assert!(format!("{error:#}").contains("in_place_state_incompatible"));

    let namespace = base
        .join("trim")
        .join(original.record.install_id.to_string())
        .join("state-3");
    operation.locations = storage(&original.record.locations.program, &namespace);
    write(&request, &canonical(&operation))?;
    let running = Running::start(
        old_control,
        Service::new(
            source.version,
            source.protocol,
            &original.record.executables.airk.sha256,
        )?,
    )?;
    let competing_request = wrapper.join("competing-operation.json");
    let mut competing_operation = operation.clone();
    competing_operation.operation_id = Incarnation::from_bytes([0xb8; 16]);
    write(&competing_request, &canonical(&competing_operation))?;

    let invoke = |request: &Path, mode, review: Option<ReviewedPlacement>| {
        run_with_placement(
            SetupRequest {
                operation: request.to_path_buf(),
                mode,
                wrapper_script: None,
                wrapper_silent: true,
                confirm_settings_reset: false,
                cli_alias: None,
                cli_alias_search_path: None,
                managed_placement: None,
                wait_until: None,
            },
            clock,
            review.map(ManagedPlacement::Initial),
            true,
        )
    };
    let reviewed = |digest| ReviewedPlacement {
        transition: Transition::Replace,
        prior_digest: Some(digest),
        bases: std::array::from_fn(|_| Some(base.clone())),
        unchosen: [false; 4],
        operation_digest: None,
    };

    let missing_review = invoke(&request, SetupMode::Prepare, None)
        .await
        .unwrap_err();
    assert!(missing_review.to_string().contains("setup_review_refused"));
    assert!(!namespace.exists());

    // Both managed producers submit the native Inno operation. A producer
    // already preparing under the shared setup lock fences another attempt.
    let first_producer = files::lock()?;
    let locked = invoke(
        &competing_request,
        SetupMode::Prepare,
        Some(reviewed(original.pointer.record_sha256)),
    )
    .await
    .unwrap_err();
    assert!(format!("{locked:#}").contains("installation_in_progress"));
    assert!(!namespace.exists());
    assert_eq!(
        files::read_installation()?
            .context("predecessor pointer missing")?
            .pointer,
        original.pointer
    );
    drop(first_producer);

    let refusal = invoke(
        &request,
        SetupMode::Prepare,
        Some(reviewed(Sha256Digest::from_bytes([0x51; 32]))),
    )
    .await
    .unwrap_err();
    assert!(refusal.to_string().contains("setup_review_changed"));
    assert!(!namespace.exists());

    let occupied_cache = Path::new(&operation.locations.cache);
    airk_ipc::endpoint::prepare_root(occupied_cache)?;
    let refusal = invoke(
        &request,
        SetupMode::Prepare,
        Some(reviewed(original.pointer.record_sha256)),
    )
    .await
    .unwrap_err();
    assert!(format!("{refusal:#}").contains("fresh_location_occupied: cache location"));
    assert!(
        transaction::read_active(&fixture.pointer)?.is_none_or(|(active, _)| {
            active.operation.operation_id == original.record.installed_by.operation_id
        })
    );
    fs::remove_dir(occupied_cache)?;

    arm_interruption("data");
    let error = invoke(
        &request,
        SetupMode::Prepare,
        Some(reviewed(original.pointer.record_sha256)),
    )
    .await
    .unwrap_err();
    assert!(format!("{error:#}").contains("fixture interrupted after data"));
    let (partial, _) =
        transaction::read_active(&fixture.pointer)?.context("no partial-root owner")?;
    assert_eq!(partial.stage, Stage::Admitted);
    assert!(Path::new(&operation.locations.data).is_dir());
    assert!(!Path::new(&operation.locations.state).exists());

    // The remaining boundaries of Prepare: every created folder, the stopped
    // service and the Prepared stage. Each resumes the same operation.
    for (boundary, stage) in [
        ("state", Stage::Admitted),
        ("cache", Stage::Admitted),
        ("logs", Stage::Admitted),
        ("drain", Stage::Admitted),
        ("prepared", Stage::Prepared),
    ] {
        arm_interruption(boundary);
        let error = invoke(&request, SetupMode::Prepare, None)
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains(&format!("fixture interrupted after {boundary}")),
            "{error:#}"
        );
        let (interrupted, _) =
            transaction::read_active(&fixture.pointer)?.context("no interrupted owner")?;
        assert_eq!(interrupted.stage, stage, "{boundary}");
        assert_eq!(fs::read(&fixture.pointer)?, canonical(&original.pointer));
        assert_eq!(
            files::record_bytes(Path::new(&original.record.locations.program))?,
            canonical(&original.record)
        );
    }
    let (requests, stopped) = running.finish()?;
    assert!(stopped, "the predecessor was not stopped");
    assert_eq!(
        requests,
        [
            json!({"protocol": source.protocol, "method": "health"}),
            json!({
                "protocol": source.protocol,
                "expected_instance": "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a",
                "method": "shutdown",
            }),
        ]
    );
    invoke(&request, SetupMode::Prepare, None).await?;

    let (active, _) = transaction::read_active(&fixture.pointer)?.context("no Trim setup owner")?;
    assert_eq!(active.selected_roots.data, partial.selected_roots.data);
    let Target::Place { publication } = &active.target else {
        panic!("expected placement owner");
    };
    let record = &publication.candidate.record;
    recovery::emit(
        &managed_fixture_request(request.clone(), SetupMode::Prepare),
        RecoveryField::KeepsIndexes,
        clock,
    )?;
    assert_eq!(
        fs::read(wrapper.join("recovery-keeps-indexes.txt"))?,
        b"false"
    );
    assert_eq!(publication.prior.as_ref(), Some(&original));
    assert_eq!(record.locations, operation.locations);
    assert_eq!(record.locations.program, original.record.locations.program);
    assert_eq!(record.install_id, original.record.install_id);
    assert_eq!(record.contracts.state, "airk-state/3");
    assert_eq!(record.contracts.i1_protocol, 3);
    for (path, contents) in &prior_artifacts {
        assert_eq!(fs::read(path)?, *contents);
    }
    assert!(
        !Path::new(&record.locations.state)
            .join("service-1.4.sqlite3")
            .exists()
    );

    let competing = invoke(
        &competing_request,
        SetupMode::Prepare,
        Some(reviewed(original.pointer.record_sha256)),
    )
    .await
    .unwrap_err();
    assert!(format!("{competing:#}").contains("installation_in_progress"));

    write(&wrapper.join("plan.json"), b"deliberately invalid plan")?;
    assert!(
        invoke(
            &request,
            SetupMode::Prepare,
            Some(reviewed(original.pointer.record_sha256))
        )
        .await
        .is_err()
    );
    let executable = &original.record.executables.airkctl.path;
    let partial_image = fs::read(wrapper.join(executable))?;
    write(
        &Path::new(&operation.locations.program).join(executable),
        &partial_image,
    )?;
    invoke(&request, SetupMode::Prepare, None).await?;
    let (resume, _) =
        transaction::read_active(&fixture.pointer)?.context("no resumed setup owner")?;
    assert_eq!(resume, active);

    place_fixture_payload(&operation, &request)?;
    arm_interruption("placed");
    let error = invoke(&request, SetupMode::Complete, None)
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("fixture interrupted after placed"));
    assert_eq!(fs::read(&fixture.pointer)?, canonical(&original.pointer));
    assert_eq!(
        files::record_bytes(Path::new(&record.locations.program))?,
        canonical(&original.record)
    );

    arm_interruption("record");
    let error = invoke(&request, SetupMode::Complete, None)
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("fixture interrupted after record"));
    assert_eq!(fs::read(&fixture.pointer)?, canonical(&original.pointer));
    assert_eq!(
        files::record_bytes(Path::new(&record.locations.program))?,
        canonical(record)
    );

    arm_interruption("pointer");
    let error = invoke(&request, SetupMode::Complete, None)
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("fixture interrupted after pointer"));
    assert_eq!(
        fs::read(&fixture.pointer)?,
        canonical(&publication.candidate.pointer)
    );
    let (published, _) =
        transaction::read_active(&fixture.pointer)?.context("no published owner")?;
    assert_eq!(published.stage, Stage::PairPublished);

    arm_interruption("started");
    let error = invoke(&request, SetupMode::Complete, None)
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("fixture interrupted after started"));
    let (started, _) = transaction::read_active(&fixture.pointer)?.context("no started owner")?;
    assert_eq!(started.stage, Stage::PairPublished);
    invoke(&request, SetupMode::Complete, None).await?;
    invoke(&request, SetupMode::SealInno, None).await?;
    let current = files::read_installation()?.context("installed Trim pair missing")?;
    assert_eq!(current.pointer, publication.candidate.pointer);
    assert_eq!(current.record, *record);
    let (settled, _) =
        transaction::read_active(&fixture.pointer)?.context("settled owner missing")?;
    assert_eq!(settled.stage, Stage::Settled);
    assert_eq!(
        PLATFORM.with_borrow(|p| p.as_ref().unwrap().starts.get()),
        1
    );
    assert!(start_gate(Path::new(&record.locations.state))?.is_some());
    assert!(start_gate(old_control).is_err());
    for (path, contents) in &prior_artifacts {
        assert_eq!(fs::read(path)?, *contents);
    }
    Ok(())
}

/// What the replaced installation had at sign-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SignIn {
    On,
    Off,
    /// The user deleted the task; AIRK's receipt for it is still there.
    Deleted,
    /// The user turned one of the task's settings off.
    Edited,
    /// A task of its name that AIRK has no receipt for.
    Foreign,
    /// On, and a task with AIRK's own command already has the new name.
    Taken,
}

/// A stopped AIRK 1.9.201 with sign-in startup, and the package replacing it.
struct Replacement {
    scope: FixtureScope,
    fixture: Fixture,
    original: InstallationImage,
    base: PathBuf,
    operation: SetupOperation,
    request: PathBuf,
    old_task: String,
    runtime: tokio::runtime::Runtime,
}

impl Replacement {
    fn new() -> Result<Self> {
        let mut fixture = fixture(false)?;
        let root = fixture
            .pointer
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();
        let base = root.join("storage base");
        let original = seed_source(&mut fixture, SOURCE_201, &base)?;
        let install_id = original.record.install_id.to_string();
        let wrapper = root.join("wrapper");
        let (mut operation, request) = stage_candidate(
            &fixture,
            &original.record,
            &wrapper,
            "1.9.202",
            Incarnation::from_bytes([0xaa; 16]),
            OperationKind::Upgrade,
            &[],
        )?;
        assert!(
            !operation.options.login_startup,
            "a wrapper never asks for sign-in startup in an upgrade"
        );
        operation.locations = storage(
            &original.record.locations.program,
            &base.join("trim").join(&install_id).join("state-3"),
        );
        write(&request, &canonical(&operation))?;
        let scope = scoped_platform(
            &fixture,
            wrapper.join(&original.record.executables.airk.path),
        );
        PLATFORM.with_borrow(|p| p.as_ref().unwrap().version.set("1.9.202"));
        let airk = plan::program_file(
            Path::new(&original.record.locations.program),
            &original.record.executables.airk.path,
        );
        let old_task = scope.tasks.register_earlier(
            Path::new(&original.record.locations.state),
            &airk,
            &install_id,
        )?;
        Ok(Self {
            scope,
            fixture,
            original,
            base,
            operation,
            request,
            old_task,
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?,
        })
    }

    fn old_state(&self) -> &Path {
        Path::new(&self.original.record.locations.state)
    }

    fn set_sign_in(&self, sign_in: SignIn) -> Result<()> {
        let tasks = &self.scope.tasks;
        let login = self.old_state().join("login");
        match sign_in {
            SignIn::On => {}
            SignIn::Off => {
                tasks.remove(&self.old_task);
                fs::remove_dir_all(login)?;
            }
            SignIn::Deleted => tasks.remove(&self.old_task),
            SignIn::Edited => tasks.edit(
                &self.old_task,
                "<LogonTrigger><Enabled>true<",
                "<LogonTrigger><Enabled>false<",
            ),
            SignIn::Foreign => fs::remove_dir_all(login)?,
            SignIn::Taken => {
                let airk = plan::program_file(
                    Path::new(&self.original.record.locations.program),
                    &self.original.record.executables.airk.path,
                );
                tasks.set(
                    &self.new_task(),
                    airk.to_str().unwrap().trim_start_matches(r"\\?\"),
                    &format!(
                        "__airk_role service-login --install-id {}",
                        self.original.record.install_id
                    ),
                );
            }
        }
        Ok(())
    }

    /// A wrapper that asks for sign-in startup whatever the user chose.
    fn ask_for_startup(&mut self) -> Result<()> {
        self.operation.options.login_startup = true;
        write(&self.request, &canonical(&self.operation))
    }

    fn new_login(&self) -> PathBuf {
        Path::new(&self.operation.locations.state).join("login")
    }

    /// Every file of the new installation's sign-in folder.
    fn login_files(&self) -> Result<std::collections::BTreeMap<PathBuf, Vec<u8>>> {
        fs::read_dir(self.new_login())?
            .map(|entry| {
                let path = entry?.path();
                Ok((path.clone(), fs::read(path)?))
            })
            .collect()
    }

    /// The recorded choice, or `None` when it has been cleared.
    fn recorded_choice(&self) -> Result<Option<String>> {
        let record = self.new_login().join("login-carry.json");
        if !record.exists() {
            return Ok(None);
        }
        let record: serde_json::Value = serde_json::from_slice(&fs::read(record)?)?;
        Ok(record["startup"]["choice"].as_str().map(str::to_owned))
    }

    fn new_task(&self) -> String {
        format!("airk-service-{}", self.original.record.install_id)
    }

    /// The one task a finished switch leaves: the earlier one, renamed.
    fn moved(
        &self,
        before: &std::collections::BTreeMap<String, String>,
    ) -> std::collections::BTreeMap<String, String> {
        let name = self.new_task();
        let definition = before[&self.old_task].replace(&self.old_task, &name);
        std::collections::BTreeMap::from([(name, definition)])
    }

    fn run(&self, mode: SetupMode, review: Option<ReviewedPlacement>) -> Result<()> {
        let reviewed = review.is_some();
        self.runtime.block_on(run_with_placement(
            managed_fixture_request(self.request.clone(), mode),
            || PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().reinstall_time.get()),
            review.map(ManagedPlacement::Initial),
            reviewed,
        ))
    }

    /// Prepare the reviewed replacement of the original 1.9.201.
    fn prepare(&self) -> Result<()> {
        self.run(
            SetupMode::Prepare,
            Some(ReviewedPlacement {
                transition: Transition::Replace,
                prior_digest: Some(self.original.pointer.record_sha256),
                bases: std::array::from_fn(|_| Some(self.base.clone())),
                unchosen: [false; 4],
                operation_digest: None,
            }),
        )
    }

    /// Go on with a newer package and the same folders, once the first
    /// operation has `expired` or while its failure is enough.
    fn next_package(&mut self, version: &'static str, id: u8, expired: bool) -> Result<()> {
        let locations = self.operation.locations.clone();
        let ended = self.operation.expires_unix_ms + 1;
        let wrapper = self.request.parent().unwrap().to_owned();
        let wrapper = wrapper.with_file_name(format!("wrapper-{version}"));
        (self.operation, self.request) = stage_candidate(
            &self.fixture,
            &self.original.record,
            &wrapper,
            version,
            Incarnation::from_bytes([id; 16]),
            OperationKind::Upgrade,
            &[],
        )?;
        self.operation.locations = locations;
        if expired {
            self.operation.created_unix_ms = ended;
            self.operation.expires_unix_ms =
                ended + airk_core::install_record::MAX_SETUP_OPERATION_LIFETIME_MS;
        }
        write(&self.request, &canonical(&self.operation))?;
        PLATFORM.with_borrow(|p| {
            let platform = p.as_ref().unwrap();
            platform.version.set(version);
            platform
                .image
                .replace(wrapper.join(&self.original.record.executables.airk.path));
            if expired {
                platform.reinstall_time.set(ended);
            }
        });
        Ok(())
    }

    /// Run Complete until `stop`: a boundary of setup, or a Task Scheduler
    /// command before which the process ends.
    fn complete_until(&self, stop: &'static str) {
        let before = self.scope.tasks.definitions().len();
        if stop.starts_with('/') {
            self.scope.tasks.crash_before(stop);
            let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.run(SetupMode::Complete, None)
            }));
            assert!(stopped.is_err(), "setup did not stop before {stop}");
        } else {
            arm_interruption(stop);
            let error = self.run(SetupMode::Complete, None).unwrap_err();
            assert!(
                format!("{error:#}").contains(&format!("fixture interrupted after {stop}")),
                "{error:#}"
            );
        }
        assert!(self.scope.tasks.definitions().len() <= before);
    }

    fn finish(&self) -> Result<SetupReceipt> {
        let receipt = self.finish_with_any_record()?;
        assert!(!self.new_login().join("login-carry.json").exists());
        Ok(receipt)
    }

    /// Finish, whatever is left in the startup record's place.
    fn finish_with_any_record(&self) -> Result<SetupReceipt> {
        self.run(SetupMode::Complete, None)?;
        self.run(SetupMode::SealInno, None)?;
        let installed = files::read_installation()?.context("new installation missing")?;
        assert_eq!(installed.record.version, setup_version());
        assert_eq!(installed.record.locations, self.operation.locations);
        assert_eq!(installed.record.contracts.state, "airk-state/3");
        assert_eq!(installed.record.install_id, self.original.record.install_id);
        let state = Path::new(&self.operation.locations.state);
        let receipt = files::read_receipt(state, &self.operation.operation_id)?
            .context("setup receipt missing")?;
        assert!(receipt.closed && receipt.failure.is_none());
        Ok(receipt)
    }

    /// Uninstall the published version and keep its data, once the setup that
    /// was interrupted has expired.
    fn uninstall(&mut self, id: u8) -> Result<SetupReceipt> {
        let ended = self.operation.expires_unix_ms + 1;
        self.operation.kind = OperationKind::Uninstall;
        self.operation.operation_id = Incarnation::from_bytes([id; 16]);
        self.operation.created_unix_ms = ended;
        self.operation.expires_unix_ms =
            ended + airk_core::install_record::MAX_SETUP_OPERATION_LIFETIME_MS;
        PLATFORM.with_borrow(|p| p.as_ref().unwrap().reinstall_time.set(ended));
        write(&self.request, &canonical(&self.operation))?;
        self.run(SetupMode::Complete, None)?;
        let receipt = files::read_receipt(
            Path::new(&self.operation.locations.state),
            &self.operation.operation_id,
        )?
        .context("uninstall receipt missing")?;
        assert!(receipt.closed && receipt.failure.is_none());
        assert!(files::read_installation()?.is_none());
        Ok(receipt)
    }

    /// Two files that are not this installation's record: the user's own, and
    /// the record setup wrote with another installation's ID.
    fn other_records(&self) -> Result<[Vec<u8>; 2]> {
        let own = fs::read_to_string(self.new_login().join("login-carry.json"))?;
        let id = self.original.record.install_id.to_string();
        let other = own.replacen(
            &format!(r#""install_id":"{id}""#),
            r#""install_id":"0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e""#,
            1,
        );
        assert_ne!(own, other);
        Ok([b"the user's notes".to_vec(), other.into_bytes()])
    }

    /// The receipt names the file in the record's place, once.
    fn assert_record_reported(&self, receipt: &SetupReceipt, label: &str) {
        let file = display_path(&self.new_login().join("login-carry.json"));
        let reported: Vec<_> = receipt
            .leftovers
            .iter()
            .filter(|left| left.item == file)
            .map(|left| left.reason.as_str())
            .collect();
        assert_eq!(reported.len(), 1, "{label}: {:?}", receipt.leftovers);
        assert!(
            reported[0].starts_with("left as it was found, because ")
                && reported[0].contains("Move this file to another folder"),
            "{label}: {}",
            reported[0]
        );
    }

    fn login_target(&self) -> Result<LoginTarget> {
        login_target(Path::new(&self.operation.locations.state))?
            .context("the new installation is missing")
    }
}

fn outcomes(receipt: &SetupReceipt, phase: SetupPhase) -> Vec<&str> {
    receipt
        .steps
        .iter()
        .filter(|step| step.phase == phase)
        .map(|step| step.outcome.as_str())
        .collect()
}

/// Replace a stopped 1.9.201 and return the finished receipt. `stop` ends the
/// first completion there.
fn replace_with_sign_in(sign_in: SignIn, stop: Option<&'static str>) -> Result<SetupReceipt> {
    let mut replacement = Replacement::new()?;
    replacement.ask_for_startup()?;
    replacement.set_sign_in(sign_in)?;
    let tasks = &replacement.scope.tasks;
    let before = tasks.definitions();
    let old_database = replacement.old_state().join("service-1.4.sqlite3");
    write(&old_database, b"old registry must stay unopened")?;

    replacement.prepare()?;
    assert_eq!(tasks.definitions(), before, "Prepare changed a task");
    place_fixture_payload(&replacement.operation, &replacement.request)?;
    if let Some(stop) = stop {
        replacement.complete_until(stop);
    }
    let receipt = replacement.finish()?;

    let drained = outcomes(&receipt, SetupPhase::ServiceDrained);
    assert!(!drained.is_empty() && drained.iter().all(|outcome| *outcome == "not_running"));
    assert_eq!(fs::read(old_database)?, b"old registry must stay unopened");
    for (role, path) in plan::roles(&replacement.original.record.locations) {
        assert!(path.is_dir(), "the earlier {role} folder is gone");
    }
    let target = replacement.login_target()?;
    assert_eq!(login_registered(&target)?, sign_in == SignIn::On);
    let expected = if sign_in == SignIn::On {
        replacement.moved(&before)
    } else {
        before
    };
    assert_eq!(tasks.definitions(), expected, "{sign_in:?} {stop:?}");
    Ok(receipt)
}

#[test]
fn a_replacement_keeps_sign_in_startup_through_interruption() -> Result<()> {
    for stop in [
        None,
        Some("pointer"),
        Some("/Delete"),
        Some("/Create"),
        Some("login"),
    ] {
        let receipt = replace_with_sign_in(SignIn::On, stop)?;
        assert_eq!(
            outcomes(&receipt, SetupPhase::LoginRegistered),
            ["carried_over"],
            "{stop:?}"
        );
        assert!(
            !receipt
                .leftovers
                .iter()
                .any(|left| left.item.starts_with("sign-in entry"))
        );
    }
    Ok(())
}

#[test]
fn a_stopped_201_is_replaced_and_its_sign_in_choice_is_never_guessed() -> Result<()> {
    // Also interrupted once the outcome is saved: the resume keeps it.
    let cases = [
        (SignIn::Off, None),
        (SignIn::Deleted, None),
        (SignIn::Edited, Some("different or could not be verified")),
        (SignIn::Foreign, Some("it has no AIRK ownership receipt")),
        (
            SignIn::Taken,
            Some("another entry already uses the name this installation needs"),
        ),
    ];
    for ((sign_in, reason), stop) in cases
        .into_iter()
        .flat_map(|case| [(case, None), (case, Some("login"))])
    {
        let receipt = replace_with_sign_in(sign_in, stop)?;
        assert_eq!(
            outcomes(&receipt, SetupPhase::LoginRegistered),
            ["not_registered"],
            "{sign_in:?} {stop:?}"
        );
        let reported: Vec<_> = receipt
            .leftovers
            .iter()
            .filter(|left| left.item.starts_with("sign-in entry airk-service-"))
            .map(|left| left.reason.as_str())
            .collect();
        match reason {
            None => assert!(reported.is_empty(), "{sign_in:?}: {reported:?}"),
            Some(reason) => {
                assert_eq!(reported.len(), 1, "{sign_in:?}");
                assert!(reported[0].starts_with("left as it was found: "));
                assert!(reported[0].contains(reason), "{}", reported[0]);
            }
        }
    }
    Ok(())
}

/// The package that published the new pair never finished. The next one finds
/// the recorded choice, although the pair it replaces is already current.
#[test]
fn a_later_package_finishes_the_sign_in_switch_it_takes_over() -> Result<()> {
    for stop in ["pointer", "/Delete", "/Create", "failed"] {
        let mut replacement = Replacement::new()?;
        let before = replacement.scope.tasks.definitions();
        replacement.prepare()?;
        place_fixture_payload(&replacement.operation, &replacement.request)?;
        if stop == "failed" {
            replacement.scope.tasks.refuse("/Create");
            let error = replacement.run(SetupMode::Complete, None).unwrap_err();
            assert!(
                format!("{error:#}").contains("login_startup_failed"),
                "{error:#}"
            );
            assert!(replacement.scope.tasks.definitions().is_empty());
        } else {
            replacement.complete_until(stop);
        }
        if stop == "pointer" {
            // Folders of a published installation are never taken over.
            for (role, path) in plan::roles(&replacement.operation.locations) {
                assert!(
                    !transaction::unpublished_root(&replacement.fixture.pointer, role, &path)?,
                    "{role}"
                );
            }
        }

        replacement.next_package("1.9.203", 0xab, stop != "failed")?;
        replacement.run(SetupMode::Prepare, None)?;
        place_fixture_payload(&replacement.operation, &replacement.request)?;
        let receipt = replacement.finish()?;

        assert_eq!(
            outcomes(&receipt, SetupPhase::LoginRegistered),
            ["carried_over"],
            "{stop}"
        );
        assert_eq!(
            replacement.scope.tasks.definitions(),
            replacement.moved(&before),
            "{stop}"
        );
        login_uninstall(&replacement.login_target()?, &|| Ok(()))?;
        assert!(replacement.scope.tasks.definitions().is_empty(), "{stop}");
    }
    Ok(())
}

/// The same, when the recorded choice is off or an entry has to be left. The
/// later package's own startup request registers nothing and clears nothing.
#[test]
fn a_later_package_keeps_startup_off_when_the_record_says_so() -> Result<()> {
    for sign_in in [
        SignIn::Deleted,
        SignIn::Edited,
        SignIn::Foreign,
        SignIn::Taken,
    ] {
        // Before the first package settled the record, and after.
        for stop in ["pointer", "login"] {
            let label = format!("{sign_in:?} {stop}");
            let mut replacement = Replacement::new()?;
            replacement.set_sign_in(sign_in)?;
            let before = replacement.scope.tasks.definitions();
            replacement.prepare()?;
            place_fixture_payload(&replacement.operation, &replacement.request)?;
            arm_interruption(stop);
            assert!(replacement.run(SetupMode::Complete, None).is_err());

            replacement.next_package("1.9.203", 0xab, true)?;
            replacement.ask_for_startup()?;
            replacement.run(SetupMode::Prepare, None)?;
            place_fixture_payload(&replacement.operation, &replacement.request)?;
            let receipt = replacement.finish()?;

            assert_eq!(
                outcomes(&receipt, SetupPhase::LoginRegistered),
                ["not_registered"],
                "{label}"
            );
            assert_eq!(replacement.scope.tasks.definitions(), before, "{label}");
            assert!(replacement.scope.tasks.changes().is_empty(), "{label}");
            let target = replacement.login_target()?;
            assert!(!login_registered(&target)?, "{label}");

            // The user's own later request still turns it on.
            if sign_in == SignIn::Deleted {
                assert_eq!(login_install(&target, &|| Ok(()))?, "registered");
                assert!(login_registered(&target)?);
                assert_eq!(replacement.scope.tasks.definitions().len(), 1);
            }
        }
    }
    Ok(())
}

/// Prepare recorded the choice, and then something else took the record's
/// place. Setup and both login commands leave that file and report it, and no
/// entry is changed because of it.
#[test]
fn setup_and_login_commands_leave_a_file_that_is_not_their_record() -> Result<()> {
    for sign_in in [SignIn::On, SignIn::Deleted] {
        // Before Complete; after the outcome was saved; and after the receipt
        // was closed, with the setup still to settle.
        for stop in ["prepared", "login", "closed"] {
            for kind in 0..2 {
                let label = format!("{sign_in:?} {stop} {kind}");
                let replacement = Replacement::new()?;
                replacement.set_sign_in(sign_in)?;
                let tasks = &replacement.scope.tasks;
                let before = tasks.definitions();
                replacement.prepare()?;
                let bytes = replacement.other_records()?[kind].clone();
                place_fixture_payload(&replacement.operation, &replacement.request)?;
                match stop {
                    "login" => replacement.complete_until("login"),
                    "closed" => {
                        replacement.run(SetupMode::Complete, None)?;
                        let active = replacement
                            .fixture
                            .pointer
                            .with_file_name(transaction::ACTIVE_FILE);
                        let mut owner: ActiveSetup = serde_json::from_slice(&fs::read(&active)?)?;
                        assert_eq!(owner.stage, Stage::Settled);
                        owner.stage = Stage::PairPublished;
                        owner.sequence -= 1;
                        write(&active, &canonical(&owner))?;
                    }
                    _ => {}
                }
                let record = replacement.new_login().join("login-carry.json");
                write(&record, &bytes)?;

                let receipt = replacement.finish_with_any_record()?;
                let carried = sign_in == SignIn::On && stop != "prepared";
                assert_eq!(
                    outcomes(&receipt, SetupPhase::LoginRegistered),
                    [if carried {
                        "carried_over"
                    } else {
                        "not_registered"
                    }],
                    "{label}"
                );
                replacement.assert_record_reported(&receipt, &label);
                assert_eq!(fs::read(&record)?, bytes, "{label}");
                let expected = if carried {
                    replacement.moved(&before)
                } else {
                    before
                };
                assert_eq!(tasks.definitions(), expected, "{label}");

                let target = replacement.login_target()?;
                let found = (replacement.login_files()?, tasks.changes());
                for command in [login_install, login_uninstall] {
                    // Retrying without moving the file is refused again.
                    for _ in 0..2 {
                        let error = format!("{:#}", command(&target, &|| Ok(())).unwrap_err());
                        assert!(error.starts_with("login_startup_failed: "), "{error}");
                        assert!(
                            error.contains(&display_path(&record))
                                && error.contains(
                                    "Move that file to another folder and run this command again"
                                ),
                            "{error}"
                        );
                        assert_eq!(tasks.definitions(), expected, "{label}");
                        assert_eq!(
                            (replacement.login_files()?, tasks.changes()),
                            found,
                            "{label}"
                        );
                    }
                }

                fs::rename(
                    &record,
                    replacement
                        .new_login()
                        .with_file_name("moved-login-carry.json"),
                )?;
                assert_eq!(
                    login_install(&target, &|| Ok(()))?,
                    if carried {
                        "already_registered"
                    } else {
                        "registered"
                    },
                    "{label}"
                );
                assert!(login_registered(&target)?, "{label}");
            }
        }
    }
    Ok(())
}

/// The same for an uninstall. Without the record it cannot know the earlier
/// entry, so it leaves it and says where to look.
#[test]
fn an_uninstall_leaves_a_file_that_is_not_its_record() -> Result<()> {
    for kind in 0..2 {
        let mut replacement = Replacement::new()?;
        let before = replacement.scope.tasks.definitions();
        replacement.prepare()?;
        let bytes = replacement.other_records()?[kind].clone();
        place_fixture_payload(&replacement.operation, &replacement.request)?;
        replacement.complete_until("/Delete");
        let record = replacement.new_login().join("login-carry.json");
        write(&record, &bytes)?;
        let files = replacement.login_files()?;

        let receipt = replacement.uninstall(0xad)?;
        assert_eq!(
            outcomes(&receipt, SetupPhase::LoginUnregistered),
            ["absent"]
        );
        replacement.assert_record_reported(&receipt, &kind.to_string());
        assert_eq!(fs::read(&record)?, bytes);
        assert_eq!(replacement.login_files()?, files);
        assert_eq!(replacement.scope.tasks.definitions(), before);
        assert!(replacement.scope.tasks.changes().is_empty());
    }
    Ok(())
}

/// Setup stopped after the new receipt, before the task or even its definition
/// existed. The earlier task is already gone. An uninstall takes that back; one
/// that cannot prove it is refused before the service stops.
#[test]
fn an_uninstall_finishes_a_switch_that_only_wrote_its_receipt() -> Result<()> {
    for definition in [true, false] {
        for damage in [None, Some("receipt"), Some("task")] {
            let label = format!("{definition} {damage:?}");
            let mut replacement = Replacement::new()?;
            replacement.prepare()?;
            place_fixture_payload(&replacement.operation, &replacement.request)?;
            replacement.complete_until("/Create");
            assert!(replacement.scope.tasks.definitions().is_empty(), "{label}");
            assert_eq!(replacement.recorded_choice()?.as_deref(), Some("on"));
            let login = replacement.new_login();
            let receipt = login.join("login-owner.json");
            let task = login.join(format!("{}.xml", replacement.new_task()));
            assert!(receipt.is_file() && task.is_file(), "{label}");
            if !definition {
                fs::remove_file(&task)?;
            }
            match damage {
                Some("receipt") => {
                    let mut edited: Value = serde_json::from_slice(&fs::read(&receipt)?)?;
                    edited["definition_sha256"] = "ab".repeat(32).into();
                    write(&receipt, &serde_json::to_vec(&edited)?)?;
                }
                Some(_) => replacement.scope.tasks.set(
                    &replacement.new_task(),
                    "C:\\Windows\\notepad.exe",
                    "",
                ),
                None => {}
            }

            let found = (
                replacement.login_files()?,
                replacement.scope.tasks.definitions(),
                replacement.scope.tasks.changes(),
            );
            if damage.is_some() {
                let error = format!("{:#}", replacement.uninstall(0xad).unwrap_err());
                assert!(
                    error.contains("removal_not_started")
                        && error.contains("login_startup_removal_failed"),
                    "{label}: {error}"
                );
                assert_eq!(
                    (
                        replacement.login_files()?,
                        replacement.scope.tasks.definitions(),
                        replacement.scope.tasks.changes(),
                    ),
                    found,
                    "{label}"
                );
                let installed = files::read_installation()?.context("installation removed")?;
                assert_eq!(installed.record.locations, replacement.operation.locations);
                continue;
            }

            let removed = replacement.uninstall(0xad)?;
            assert_eq!(
                outcomes(&removed, SetupPhase::LoginUnregistered),
                ["absent"],
                "{label}"
            );
            assert!(
                !removed
                    .leftovers
                    .iter()
                    .any(|left| left.item.contains("sign-in") || left.item.contains("login-carry")),
                "{label}: {:?}",
                removed.leftovers
            );
            assert!(replacement.login_files()?.is_empty(), "{label}");
            assert!(replacement.scope.tasks.definitions().is_empty(), "{label}");
            assert_eq!(replacement.scope.tasks.changes(), ["/Delete"], "{label}");
        }
    }
    Ok(())
}

/// Until Prepared, a repeated Prepare looks at the earlier installation again.
/// From then on the recorded choice stands.
#[test]
fn a_repeated_prepare_refreshes_the_choice_until_prepared() -> Result<()> {
    let replacement = Replacement::new()?;
    arm_interruption("drain");
    let error = replacement.prepare().unwrap_err();
    assert!(format!("{error:#}").contains("fixture interrupted after drain"));
    assert_eq!(replacement.recorded_choice()?.as_deref(), Some("on"));

    let definition = replacement.scope.tasks.definitions()[&replacement.old_task].clone();
    replacement.set_sign_in(SignIn::Deleted)?;
    replacement.run(SetupMode::Prepare, None)?;
    assert_eq!(replacement.recorded_choice()?.as_deref(), Some("off"));

    let airk = plan::program_file(
        Path::new(&replacement.original.record.locations.program),
        &replacement.original.record.executables.airk.path,
    );
    replacement.scope.tasks.register_earlier(
        replacement.old_state(),
        &airk,
        &replacement.original.record.install_id.to_string(),
    )?;
    replacement.run(SetupMode::Prepare, None)?;
    assert_eq!(replacement.recorded_choice()?.as_deref(), Some("off"));

    place_fixture_payload(&replacement.operation, &replacement.request)?;
    let receipt = replacement.finish()?;
    assert_eq!(
        outcomes(&receipt, SetupPhase::LoginRegistered),
        ["not_registered"]
    );
    assert_eq!(
        replacement.scope.tasks.definitions(),
        std::collections::BTreeMap::from([(replacement.old_task.clone(), definition)])
    );
    Ok(())
}

/// Prepare failed after it created the new folders. They hold nothing, and the
/// next package may use them; anything else there is refused, and the earlier
/// setup stays the owner until a package passes.
#[test]
fn a_newer_package_takes_over_folders_a_failed_prepare_created() -> Result<()> {
    use effects::lifecycle::tests::{Running, Service};

    for expired in [false, true] {
        let mut replacement = Replacement::new()?;
        let before = replacement.scope.tasks.definitions();
        let pointer = replacement.fixture.pointer.clone();
        let active = pointer.with_file_name("active-setup.json");
        if expired {
            arm_interruption("prepared");
            let error = replacement.prepare().unwrap_err();
            assert!(format!("{error:#}").contains("fixture interrupted after prepared"));
        } else {
            let mut service = Service::new(
                SOURCE_201.version,
                SOURCE_201.protocol,
                &replacement.original.record.executables.airk.sha256,
            )?;
            service.shutdown = json!({"status": "failure", "code": "instance_changed"});
            let running = Running::start(replacement.old_state(), service)?;
            let error = replacement.prepare().unwrap_err();
            assert!(
                format!("{error:#}").starts_with("service_drain_refused: "),
                "{error:#}"
            );
            assert!(!running.finish()?.1);
        }
        let failed = fs::read(&active)?;
        let failed_id = replacement.operation.operation_id;
        let folders = transaction::admission_roots(&replacement.operation.locations)?;

        replacement.next_package("1.9.203", 0xab, expired)?;
        let refused = |role: &str| -> Result<()> {
            let refusal = format!("{:#}", replacement.prepare().unwrap_err());
            assert!(
                refusal.contains(&format!("fresh_location_occupied: {role} location")),
                "{refusal}"
            );
            assert!(refusal.contains("run setup again"), "{refusal}");
            assert_eq!(fs::read(&active)?, failed, "the earlier owner changed");
            Ok(())
        };
        let cache = Path::new(&replacement.operation.locations.cache);
        let state = Path::new(&replacement.operation.locations.state);
        let unrelated = b"the user's own file";
        airk_ipc::endpoint::prepare_root(&state.join("setup").join("failures"))?;
        for (role, file) in [
            ("cache", cache.join("notes.txt")),
            ("state", state.join("notes.txt")),
            ("state", state.join("login").join("notes.txt")),
            ("state", state.join("setup").join("notes.txt")),
            (
                "state",
                state.join("setup").join("failures").join("notes.txt"),
            ),
            // The names setup uses, with contents that are not its own.
            ("state", state.join("login").join("login-carry.json")),
            (
                "state",
                state.join("setup").join(format!("{failed_id}.json")),
            ),
        ] {
            if file.ends_with(format!("{failed_id}.json")) && !expired {
                // Without its receipt only expiry proves this setup ended.
                continue;
            }
            let own = fs::read(&file).ok();
            write(&file, unrelated)?;
            refused(role)?;
            assert_eq!(fs::read(&file)?, unrelated, "{}", file.display());
            match own {
                Some(own) => write(&file, &own)?,
                None => fs::remove_file(&file)?,
            }
        }
        fs::remove_dir(state.join("setup").join("failures"))?;

        // Another folder at the same path is not the one that setup created.
        let moved = cache.with_file_name("moved-cache");
        fs::rename(cache, &moved)?;
        airk_ipc::endpoint::prepare_root(cache)?;
        refused("cache")?;
        fs::remove_dir(cache)?;
        fs::rename(&moved, cache)?;

        // Stopped between the archive and the owner that replaces it.
        let archive = pointer
            .with_file_name("setup-history")
            .join("superseded")
            .join(format!("{failed_id}-{}.json", files::digest_bytes(&failed)));
        assert!(!archive.exists());
        arm_interruption("archived");
        let error = replacement.prepare().unwrap_err();
        assert!(format!("{error:#}").contains("fixture interrupted after archived"));
        assert_eq!(fs::read(&archive)?, failed);
        assert_eq!(fs::read(&active)?, failed);

        replacement.prepare()?;
        if expired {
            // A package that took folders over can itself be taken over from.
            replacement.next_package("1.9.204", 0xac, true)?;
            replacement.prepare()?;
        }
        assert_eq!(
            transaction::admission_roots(&replacement.operation.locations)?,
            folders,
            "the folders were not reused"
        );
        let (owner, _) = transaction::read_active(&pointer)?.context("new owner missing")?;
        assert_eq!(owner.operation, replacement.operation);
        assert_eq!(fs::read(archive)?, failed);
        assert_eq!(
            fs::read(&pointer)?,
            canonical(&replacement.original.pointer)
        );

        place_fixture_payload(&replacement.operation, &replacement.request)?;
        let receipt = replacement.finish()?;
        assert_eq!(
            outcomes(&receipt, SetupPhase::LoginRegistered),
            ["carried_over"]
        );
        assert_eq!(
            replacement.scope.tasks.definitions(),
            replacement.moved(&before)
        );
    }
    Ok(())
}

/// The overlap rule against real folders: another case, a missing folder below
/// an earlier one, an 8.3 alias where the volume has them, and a junction.
#[test]
fn new_locations_never_alias_an_earlier_folder() -> Result<()> {
    use std::os::windows::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    };
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;

    let owner = airk_ipc::test_support::PrivateTempDir::new()?;
    let root = owner.path();
    let program = display_path(&root.join("program"));
    let earlier = root.join("Earlier AIRK Storage");
    let prior = storage(&program, &earlier);
    for (_, path) in plan::roles(&prior) {
        fs::create_dir_all(path)?;
    }
    let problems =
        |base: &Path| in_place::managed_location_problems(&storage(&program, base), Some(&prior));
    assert!(problems(&root.join("fresh storage"))?.is_empty());
    let mut aliases = vec![root.join("EARLIER AIRK STORAGE")];

    let wide: Vec<u16> = earlier.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut short = [0_u16; 1024];
    // SAFETY: a terminated path and a writable buffer of the stated length.
    let length = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), 1024) };
    let short = PathBuf::from(std::ffi::OsString::from_wide(
        &short[..usize::try_from(length)?],
    ));
    if short.file_name() != earlier.file_name() && !short.as_os_str().is_empty() {
        aliases.push(short);
    } else {
        eprintln!("this volume has no 8.3 names; the short-name alias was not checked");
    }
    for alias in aliases {
        for base in [
            alias.clone(),
            alias.join("data").join("indexes").join("new"),
        ] {
            assert!(
                problems(&base)?
                    .iter()
                    .any(|problem| problem.starts_with("predecessor_location_overlap: data")),
                "{}",
                base.display()
            );
        }
    }

    let junction = root.join("junction");
    let result = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(&junction)
        .arg(&earlier)
        .creation_flags(0x0800_0000)
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let refused = problems(&junction);
    fs::remove_dir(&junction)?;
    let refused = refused.err().context("a redirected folder was accepted")?;
    assert!(format!("{refused:#}").contains("link or reparse point"));
    Ok(())
}

/// A predecessor whose record names no protocol, or one this build does not
/// know, is neither contacted nor changed, and the plan says so first.
#[tokio::test]
async fn an_unsupported_recorded_protocol_leaves_the_predecessor_running() -> Result<()> {
    use effects::lifecycle::tests::{Running, Service};

    for (recorded, reason) in [
        (0, "names no control protocol"),
        (
            4,
            "uses control protocol 4; this setup can stop protocols 1 to 3",
        ),
    ] {
        let mut fixture = fixture(false)?;
        let root = fixture
            .pointer
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();
        let base = root.join("storage base");
        let source = Source {
            protocol: recorded,
            ..SOURCE_201
        };
        let original = seed_source(&mut fixture, source, &base)?;
        let wrapper = root.join("wrapper");
        let (mut operation, request) = stage_candidate(
            &fixture,
            &original.record,
            &wrapper,
            "1.9.202",
            Incarnation::from_bytes([0xa9; 16]),
            OperationKind::Upgrade,
            &[],
        )?;
        let _scope = scoped_platform(
            &fixture,
            wrapper.join(&original.record.executables.airk.path),
        );
        PLATFORM.with_borrow(|p| {
            let platform = p.as_ref().unwrap();
            platform.version.set("1.9.202");
            platform.protocol.set(3);
        });
        let namespace = base
            .join("trim")
            .join(original.record.install_id.to_string())
            .join("state-3");
        operation.locations = storage(&original.record.locations.program, &namespace);
        write(&request, &canonical(&operation))?;
        let running = Running::start(
            Path::new(&original.record.locations.state),
            Service::new(
                source.version,
                source.protocol,
                &original.record.executables.airk.sha256,
            )?,
        )?;
        let owner = fs::read(fixture.pointer.with_file_name("active-setup.json"))?;

        run_with_placement(
            managed_fixture_request(request.clone(), SetupMode::Plan),
            clock,
            Some(ManagedPlacement::Review {
                bases: std::array::from_fn(|_| Some(base.clone())),
                unchosen: [false; 4],
                program_explicit: true,
            }),
            true,
        )
        .await?;
        assert_eq!(
            fs::read_to_string(wrapper.join("plan-has-blockers.txt"))?,
            "true\n"
        );
        let report: Value = serde_json::from_slice(&fs::read(wrapper.join("plan.json"))?)?;
        assert!(
            report["blockers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|blocker| blocker.as_str().unwrap().contains(reason)),
            "{report}"
        );

        let error = run_with_placement(
            managed_fixture_request(request, SetupMode::Prepare),
            clock,
            Some(ManagedPlacement::Initial(ReviewedPlacement {
                transition: Transition::Replace,
                prior_digest: Some(original.pointer.record_sha256),
                bases: std::array::from_fn(|_| Some(base.clone())),
                unchosen: [false; 4],
                operation_digest: None,
            })),
            true,
        )
        .await
        .unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.starts_with("service_drain_unsupported: "),
            "{message}"
        );
        assert!(message.contains(reason), "{message}");

        let (requests, stopped) = running.finish()?;
        assert!(!stopped && requests.is_empty(), "{requests:?}");
        assert!(!namespace.exists());
        assert_eq!(fs::read(&fixture.pointer)?, canonical(&original.pointer));
        assert_eq!(
            files::record_bytes(Path::new(&original.record.locations.program))?,
            canonical(&original.record)
        );
        // Prepare moves the proof of the settled setup to the history unchanged.
        let settled: Value = serde_json::from_slice(&owner)?;
        let id = settled["operation"]["operation_id"].as_str().unwrap();
        let history = fixture.pointer.with_file_name("setup-history");
        assert_eq!(fs::read(history.join(format!("{id}.json")))?, owner);
        let installed = transaction::read_installation_for_placement()?.context("installation")?;
        assert_eq!(
            transaction::approved_inventory(&fixture.pointer, &installed)?,
            Some(serde_json::from_value(
                settled["operation"]["payload_inventory_sha256"].clone()
            )?)
        );
        assert!(
            !fixture
                .pointer
                .with_file_name(REPLACEMENT_NOTICE_FILE)
                .exists()
        );
    }
    Ok(())
}

fn managed_fixture_request(operation: PathBuf, mode: SetupMode) -> SetupRequest {
    SetupRequest {
        operation,
        mode,
        wrapper_script: None,
        wrapper_silent: true,
        confirm_settings_reset: false,
        cli_alias: None,
        cli_alias_search_path: None,
        managed_placement: None,
        wait_until: None,
    }
}

pub(super) fn installed_location_projection_refuses_readable_output(
    directory: &Path,
) -> Result<()> {
    let fixture = fixture(false)?;
    let original = seed_installed(&fixture, "1.9.201", &[])?;
    let program = Path::new(&original.record.locations.program);
    let _scope = scoped_platform(
        &fixture,
        program.join(&original.record.executables.airk.path),
    );
    let error = inno::project_installed_locations_with(program, directory, |_, _| {
        panic!("the unsafe output directory must be refused before launcher verification");
    })
    .unwrap_err();
    assert!(
        format!("{error:#}").contains("installed location projection requires a private directory"),
        "{error:#}"
    );
    assert!(!directory.join("installed-location-program.txt").exists());
    Ok(())
}

#[test]
fn installed_location_projection_uses_current_record_and_bound_inno_handoff() -> Result<()> {
    let fixture = fixture(false)?;
    let original = seed_installed(&fixture, "1.9.201", &[])?;
    let program = Path::new(&original.record.locations.program);
    let setup_image = program.join(&original.record.executables.airk.path);
    let _scope = scoped_platform(&fixture, setup_image.clone());
    let output = fixture
        .pointer
        .parent()
        .unwrap()
        .with_file_name("private projection");
    airk_ipc::endpoint::prepare_root(&output)?;
    let handoff_path = program.join(HANDOFF_FILE);
    let original_handoff = fs::read(&handoff_path)?;
    let verify = |_: &OpenedDirectory, handoff: &InnoHandoff| {
        inno::verify_original_launcher(&program.join("unins000.exe"), handoff)
    };
    let error = inno::project_installed_locations_with(&output, &output, verify).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("the requested program is not the current Inno installation")
    );

    fs::remove_file(&handoff_path)?;
    let error = inno::project_installed_locations_with(program, &output, verify).unwrap_err();
    assert!(format!("{error:#}").contains("handoff is required"));
    let mut handoff: InnoHandoff = serde_json::from_slice(&original_handoff)?;
    handoff.operation_id = Incarnation::from_bytes([0x12; 16]);
    write(&handoff_path, &canonical(&handoff))?;
    let error = inno::project_installed_locations_with(program, &output, verify).unwrap_err();
    assert!(format!("{error:#}").contains("inno_custody_unverified"));
    write(&handoff_path, &original_handoff)?;

    let invalid_launcher = |_: &OpenedDirectory, handoff: &InnoHandoff| {
        inno::verify_original_launcher(&setup_image, handoff)
    };
    let error =
        inno::project_installed_locations_with(program, &output, invalid_launcher).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("the direct launcher is not the original uninstaller")
    );
    let not_a_directory = output.join("existing file");
    write(&not_a_directory, b"untouched")?;
    assert!(inno::project_installed_locations_with(program, &not_a_directory, verify).is_err());
    assert_eq!(fs::read(&not_a_directory)?, b"untouched");
    assert!(!output.join("installed-location-program.txt").exists());

    inno::project_installed_locations_with(program, &output, verify)?;
    for (role, location) in plan::roles(&original.record.locations) {
        assert_eq!(
            fs::read_to_string(output.join(format!("installed-location-{role}.txt")))?,
            format!("{}\n", display_path(&location)),
        );
    }
    Ok(())
}

#[tokio::test]
async fn managed_plan_projects_fresh_replacement_and_retained_trim_locations() -> Result<()> {
    for (transition, source) in [
        ("fresh", None),
        ("predecessor_replacement", Some(SOURCE_1915)),
        ("predecessor_replacement", Some(SOURCE_201)),
        ("retain_trim", None),
    ] {
        let mut fixture = fixture(transition == "fresh")?;
        let base = fixture
            .pointer
            .parent()
            .unwrap()
            .with_file_name("selected roots");
        let prior = match source {
            Some(source) => Some(seed_source(&mut fixture, source, &base)?),
            None if transition == "fresh" => None,
            None => Some(seed_installed(&fixture, "1.9.202", &[])?),
        };
        let package = base.with_file_name("review wrapper");
        let version = if transition == "retain_trim" {
            "1.9.203"
        } else {
            "1.9.202"
        };
        let (operation, request) = stage_candidate(
            &fixture,
            &fixture.original.record,
            &package,
            version,
            Incarnation::from_bytes([0x0e; 16]),
            OperationKind::Install,
            &[],
        )?;
        let _scope = scoped_platform(
            &fixture,
            package.join(&fixture.original.record.executables.airk.path),
        );
        PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().version.set(version));
        let retain = transition == "retain_trim";
        let overrides = std::array::from_fn(|_| (!retain).then(|| base.clone()));
        run_with_placement(
            managed_fixture_request(request.clone(), SetupMode::Plan),
            clock,
            Some(ManagedPlacement::Review {
                bases: overrides,
                unchosen: [false; 4],
                program_explicit: true,
            }),
            true,
        )
        .await?;

        let disclosure: Value = serde_json::from_slice(&fs::read(package.join("plan.json"))?)?;
        assert_eq!(disclosure["schema"], "airk-setup-plan/1");
        let read = |field: &str| fs::read_to_string(package.join(format!("plan-{field}.txt")));
        let kind = if prior.is_some() {
            "upgrade"
        } else {
            "install"
        };
        assert_eq!(read("kind")?, format!("{kind}\n"));
        assert_eq!(read("transition")?, format!("{transition}\n"));
        let action = match transition {
            "fresh" => "install",
            "retain_trim" => "upgrade",
            _ => "replace",
        };
        assert_eq!(read("action")?, format!("{action}\n"));
        let result = installer_result(&package)?;
        assert_eq!(result["state"], "reviewed");
        assert_eq!(result["action"], action);
        assert_eq!(result["package_version"], version);
        assert_eq!(result["needs_acknowledgement"], false);
        assert_eq!(
            result["summary"],
            fs::read_to_string(package.join("plan.txt"))?
        );
        assert_eq!(
            result["installed"]["version"].as_str(),
            prior.as_ref().map(|image| image.record.version.as_str())
        );
        assert_eq!(
            read("operation-id")?,
            format!("{}\n", operation.operation_id)
        );
        for field in [
            "has-location-problems",
            "has-blockers",
            "needs-predecessor-acknowledgement",
        ] {
            assert_eq!(read(field)?, "false\n", "{transition}: {field}");
        }
        let install_id = prior
            .as_ref()
            .map_or("50f73cff9b207cfe2e80e6c17013d9ad".to_owned(), |image| {
                image.record.install_id.to_string()
            });
        assert_eq!(read("install-id")?, format!("{install_id}\n"));
        let digest = prior.as_ref().map_or("none".into(), |image| {
            image.pointer.record_sha256.to_string()
        });
        assert_eq!(read("prior-record-sha256")?, format!("{digest}\n"));
        assert_eq!(
            read("location-program")?,
            format!("{}\n", operation.locations.program)
        );
        let namespace = base.join("trim").join(&install_id).join("state-3");
        if source.is_some() {
            let text = fs::read_to_string(package.join("plan.txt"))?;
            assert!(text.contains("creates fresh storage"), "{text}");
            assert!(
                text.contains("review your source folders and agent availability again"),
                "{text}"
            );
        }
        let retained = plan::roles(&operation.locations);
        for (index, (role, leaf)) in [
            ("data", "indexes"),
            ("state", "service"),
            ("cache", "service"),
            ("logs", "service"),
        ]
        .into_iter()
        .enumerate()
        {
            let expected = if retain {
                assert!(!package.join(format!("plan-base-{role}.txt")).exists());
                retained[index + 1].1.clone()
            } else {
                assert_eq!(
                    read(&format!("base-{role}"))?,
                    format!("{}\n", display_path(&base))
                );
                namespace.join(role).join(leaf)
            };
            assert_eq!(
                read(&format!("location-{role}"))?,
                format!("{}\n", display_path(&expected))
            );
        }
        assert_eq!(fs::read(&request)?, canonical(&operation));

        if retain {
            let installed = files::read_installation()?.context("retained fixture missing")?;
            let mut inventory = files::read_inventory(
                &package.join(INVENTORY_FILE),
                operation.payload_inventory_sha256,
            )?;
            let mut operation = operation.clone();
            operation.kind = OperationKind::Upgrade;
            let reviewed = ReviewedPlacement {
                transition: Transition::Retain,
                prior_digest: Some(installed.pointer.record_sha256),
                bases: [None, None, None, None],
                unchosen: [false; 4],
                operation_digest: None,
            };
            in_place::validate_review(
                Host::Windows,
                &package,
                &operation,
                &inventory,
                Some(&installed),
                None,
                &reviewed,
                clock(),
            )?;
            write(&request, &canonical(&operation))?;
            run_with_placement(
                managed_fixture_request(request.clone(), SetupMode::Prepare),
                clock,
                Some(ManagedPlacement::Initial(ReviewedPlacement {
                    bases: [None, None, None, None],
                    ..reviewed
                })),
                true,
            )
            .await?;
            recovery::emit(
                &managed_fixture_request(request.clone(), SetupMode::Prepare),
                RecoveryField::KeepsIndexes,
                clock,
            )?;
            assert_eq!(
                fs::read(package.join("recovery-keeps-indexes.txt"))?,
                b"true"
            );

            let mut changed = ReviewedPlacement {
                transition: Transition::Retain,
                prior_digest: Some(installed.pointer.record_sha256),
                bases: [None, None, None, None],
                unchosen: [false; 4],
                operation_digest: None,
            };
            changed.bases[0] = Some(base.clone());
            let error = in_place::validate_review(
                Host::Windows,
                &package,
                &operation,
                &inventory,
                Some(&installed),
                None,
                &changed,
                clock(),
            )
            .unwrap_err();
            assert!(error.to_string().contains("in_place_locations_mismatch"));
            inventory.version = "1.9.201".into();
            let error = in_place::validate_review(
                Host::Windows,
                &package,
                &operation,
                &inventory,
                Some(&installed),
                None,
                &changed,
                clock(),
            )
            .unwrap_err();
            assert!(error.to_string().contains("in_place_downgrade_refused"));
        }
    }
    Ok(())
}

fn installer_result(folder: &Path) -> Result<Value> {
    let result: Value = serde_json::from_slice(&fs::read(folder.join("installer-result.json"))?)?;
    assert_eq!(result["schema"], "airk-installer-result/1");
    Ok(result)
}

/// The package of the installed release, unpacked again beside it.
struct SamePackage {
    _scope: FixtureScope,
    fixture: Fixture,
    original: InstallationImage,
    folder: PathBuf,
    operation: SetupOperation,
}

impl SamePackage {
    const GUIDE: &str = "share/guide.txt";

    fn new() -> Result<Self> {
        let files: &[(&str, &[u8])] = &[(Self::GUIDE, b"guide")];
        let fixture = fixture(false)?;
        let original = seed_installed(&fixture, "1.9.202", files)?;
        let folder = fixture
            .pointer
            .parent()
            .unwrap()
            .with_file_name("same package");
        airk_ipc::endpoint::prepare_root(&folder)?;
        let inventory = package(
            &folder,
            &original.record,
            "1.9.202",
            b"original service",
            files,
        )?;
        let mut operation = operation_for(&fixture, OperationKind::Install, &inventory);
        operation.operation_id = Incarnation::from_bytes([0x0e; 16]);
        let scope = scoped_platform(
            &fixture,
            folder.join(&original.record.executables.airk.path),
        );
        PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().version.set("1.9.202"));
        Ok(Self {
            _scope: scope,
            fixture,
            original,
            folder,
            operation,
        })
    }

    fn installed_guide(&self) -> PathBuf {
        Path::new(&self.original.record.locations.program).join(Self::GUIDE)
    }

    async fn run(&self, mode: SetupMode, placement: ManagedPlacement) -> Result<()> {
        let request = self.folder.join("operation-request.json");
        write(&request, &canonical(&self.operation))?;
        run_with_placement(
            managed_fixture_request(request, mode),
            clock,
            Some(placement),
            true,
        )
        .await
    }

    async fn review(&self) -> Result<Value> {
        self.run(
            SetupMode::Plan,
            ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [false; 4],
                program_explicit: false,
            },
        )
        .await?;
        installer_result(&self.folder)
    }

    /// Go on with the approval of another earlier installation record.
    async fn go_on_after_another_installer(&mut self, mode: SetupMode) -> anyhow::Error {
        self.operation.kind = OperationKind::Upgrade;
        self.run(
            mode,
            ManagedPlacement::Initial(ReviewedPlacement {
                transition: Transition::Retain,
                prior_digest: Some(files::digest_bytes(b"the record that was reviewed")),
                bases: [None, None, None, None],
                unchosen: [false; 4],
                operation_digest: None,
            }),
        )
        .await
        .expect_err("a changed installation must stop the approved action")
    }
}

#[tokio::test]
async fn a_healthy_copy_of_this_release_is_reused_and_damage_is_named() -> Result<()> {
    let same = SamePackage::new()?;
    let record = fs::read(&same.fixture.pointer)?;

    let healthy = same.review().await?;
    assert_eq!(healthy["action"], "reuse");
    assert_eq!(healthy["damage"], Value::Null);
    assert_eq!(healthy["installed"]["version"], "1.9.202");
    assert_eq!(
        healthy["installed"]["program"],
        same.original.record.locations.program.as_str()
    );

    write(&same.installed_guide(), b"edited")?;
    let changed = same.review().await?;
    assert_eq!(changed["action"], "repair");
    assert_eq!(
        changed["damage"],
        "share/guide.txt changed since installation"
    );

    fs::remove_file(same.installed_guide())?;
    let missing = same.review().await?;
    assert_eq!(missing["action"], "repair");
    let damage = missing["damage"].as_str().unwrap();
    assert!(damage.starts_with("share/guide.txt is missing"), "{damage}");

    assert_eq!(
        fs::read(&same.fixture.pointer)?,
        record,
        "a review changes nothing"
    );
    Ok(())
}

/// Every step that may be the first to see the other installer's work.
const FIRST_LOOKS: [SetupMode; 2] = [SetupMode::ConfirmReview, SetupMode::Prepare];

#[tokio::test]
async fn setup_that_waited_for_another_installer_uses_its_healthy_result() -> Result<()> {
    for mode in FIRST_LOOKS {
        let mut same = SamePackage::new()?;
        let record = fs::read(&same.fixture.pointer)?;
        // This run was approved for other folders than the winner's.
        let proposed = same.folder.with_file_name("proposed").join("indexes");
        same.operation.locations.data = display_path(&proposed);
        let error = format!("{:#}", same.go_on_after_another_installer(mode).await);
        assert!(error.starts_with("setup_already_current: "), "{error}");
        let result = installer_result(&same.folder)?;
        assert_eq!(
            (&result["state"], &result["action"]),
            (&json!("reviewed"), &json!("reuse"))
        );
        let winner = serde_json::to_value(&same.original.record.locations)?;
        assert_eq!(result["locations"], winner, "{mode:?}");
        assert_eq!(
            result["installed"]["program"],
            same.original.record.locations.program.as_str()
        );
        assert_eq!(fs::read(&same.fixture.pointer)?, record);
        assert!(!proposed.parent().unwrap().exists());
    }
    Ok(())
}

#[tokio::test]
async fn setup_that_waited_for_another_installer_never_reuses_a_damaged_result() -> Result<()> {
    for mode in FIRST_LOOKS {
        let mut same = SamePackage::new()?;
        write(&same.installed_guide(), b"edited")?;
        let error = format!("{:#}", same.go_on_after_another_installer(mode).await);
        assert!(!error.contains("setup_already_current"), "{error}");
        assert!(!same.folder.join("installer-result.json").exists());
        assert_eq!(fs::read(same.installed_guide())?, b"edited");
    }
    Ok(())
}

#[tokio::test]
async fn an_older_release_reports_a_typed_downgrade_and_changes_nothing() -> Result<()> {
    // 1.9.202 is installed. The package is the release before it.
    let mut same = SamePackage::new()?;
    let record = fs::read(&same.fixture.pointer)?;
    let guide = fs::read(same.installed_guide())?;
    let older = same.folder.with_file_name("older package");
    airk_ipc::endpoint::prepare_root(&older)?;
    let inventory = package(
        &older,
        &same.original.record,
        "1.9.201",
        b"older service",
        &[(SamePackage::GUIDE, b"older guide")],
    )?;
    same.operation.payload_inventory_sha256 = files::digest_bytes(&inventory);
    same.operation.created_unix_ms = system_clock();
    same.operation.expires_unix_ms = system_clock() + 60_000;
    PLATFORM.with_borrow(|platform| {
        let platform = platform.as_ref().unwrap();
        platform.version.set("1.9.201");
        platform
            .image
            .replace(older.join(&same.original.record.executables.airk.path));
    });
    let request = older.join("operation-request.json");
    write(&request, &canonical(&same.operation))?;
    let mut review = managed_fixture_request(request, SetupMode::Plan);
    review.managed_placement = Some(ManagedPlacement::Review {
        bases: [None, None, None, None],
        unchosen: [false; 4],
        program_explicit: false,
    });
    let error = format!(
        "{:#}",
        run(review)
            .await
            .expect_err("an older release was offered over a newer one")
    );
    assert!(error.starts_with("in_place_downgrade_refused: "), "{error}");
    let result = installer_result(&older)?;
    assert_eq!(result["state"], "failed");
    assert_eq!(result["code"], "in_place_downgrade_refused");
    assert_eq!(result["package_version"], "1.9.201");
    assert_eq!(fs::read(&same.fixture.pointer)?, record);
    assert_eq!(fs::read(same.installed_guide())?, guide);
    Ok(())
}

/// The result of an earlier review belongs to one exact request. A request that
/// setup cannot accept, or that owns nothing, never removes or replaces it.
#[tokio::test]
async fn an_invalid_operation_leaves_the_result_beside_it() -> Result<()> {
    let same = SamePackage::new()?;
    let request = same.folder.join("operation-request.json");
    let result = same.folder.join("installer-result.json");
    let sentinel = b"the result of another run";
    let mut unknown = serde_json::to_value(&same.operation)?;
    unknown["schema"] = "airk-setup-operation/99".into();
    unknown["requested_by"] = "nobody".into();
    for bytes in [b"{".to_vec(), serde_json::to_vec(&unknown)?] {
        for mode in [SetupMode::Prepare, SetupMode::Complete] {
            write(&request, &bytes)?;
            write(&result, sentinel)?;
            run(managed_fixture_request(request.clone(), mode))
                .await
                .expect_err("an invalid operation was accepted");
            assert_eq!(fs::read(&result)?, sentinel, "{mode:?}");
        }
    }
    Ok(())
}

/// The native side of `rollback_after_takeover` in
/// `scripts/check-package-installs.py`: a hung session keeps the programs in use
/// after the upgrade took over. Nothing was placed, and the same request finishes.
#[tokio::test]
async fn an_upgrade_that_finds_programs_in_use_places_nothing_and_can_be_finished() -> Result<()> {
    let journey =
        Journey::new_with_version("1.9.201", "1.9.202", OperationKind::Upgrade, &[], &[])?;
    let program = Path::new(&journey.original.record.locations.program);
    let programs = [
        &journey.original.record.executables.airk.path,
        &journey.original.record.executables.airkctl.path,
    ]
    .map(|path| program.join(path));
    let before = programs.each_ref().map(|path| fs::read(path).unwrap());
    let stuck = |stuck| {
        PLATFORM.with_borrow(|platform| {
            let probe = SessionWaitProbe {
                needs_notice: false,
                stuck,
                calls: Vec::new(),
            };
            let platform = platform.as_ref().unwrap();
            platform.session_wait.replace(Some(probe));
        });
    };
    stuck(true);
    let error = format!("{:#}", journey.run(SetupMode::Prepare).await.unwrap_err());
    assert!(error.contains("installation_files_in_use: "), "{error}");
    let (active, _) = transaction::read_active(&journey.fixture.pointer)?.context("owner")?;
    assert_eq!(
        active.operation.operation_id,
        journey.operation.operation_id
    );
    assert_ne!(active.stage, Stage::Settled);
    assert_eq!(
        programs.each_ref().map(|path| fs::read(path).unwrap()),
        before
    );
    assert_eq!(
        fs::read(&journey.fixture.pointer)?,
        canonical(&journey.original.pointer)
    );
    let installed = files::read_installation()?.context("installation")?;
    assert_eq!(installed.record, journey.original.record);

    stuck(false);
    journey.run(SetupMode::Prepare).await?;
    journey.finish().await
}

/// Setup withdraws the review when the same request owns the installation.
#[tokio::test]
async fn an_admitted_setup_withdraws_its_own_review() -> Result<()> {
    let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
    let result = journey.request.with_file_name("installer-result.json");
    write(&result, b"the review of this request")?;
    journey.prepare("repair").await?;
    assert!(!result.exists());
    let (active, _) = transaction::read_active(&journey.fixture.pointer)?.context("owner")?;
    let request: SetupOperation = serde_json::from_slice(&fs::read(&journey.request)?)?;
    assert_eq!(active.operation, request);
    Ok(())
}

#[tokio::test]
async fn a_review_is_confirmed_only_while_it_still_applies() -> Result<()> {
    let same = SamePackage::new()?;
    let record = fs::read(&same.fixture.pointer)?;
    let mut operation = same.operation.clone();
    operation.kind = OperationKind::Repair;
    let same = SamePackage { operation, ..same };
    same.run(
        SetupMode::ConfirmReview,
        ManagedPlacement::Initial(ReviewedPlacement {
            transition: Transition::Retain,
            prior_digest: Some(same.original.pointer.record_sha256),
            bases: [None, None, None, None],
            unchosen: [false; 4],
            operation_digest: None,
        }),
    )
    .await?;
    assert_eq!(fs::read(&same.fixture.pointer)?, record);
    assert!(!same.folder.join("installer-result.json").exists());
    assert!(
        transaction::read_active(&same.fixture.pointer)?
            .is_none_or(|(active, _)| active.stage == Stage::Settled),
        "confirming a review admits nothing"
    );
    Ok(())
}

#[tokio::test]
async fn an_unfinished_setup_is_never_reused_or_reported_complete() -> Result<()> {
    let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
    journey.prepare("repair").await?;
    let installed = files::read_installation()?.context("installation missing")?;
    let raw = files::read_operation(&journey.request)?;
    let operation: SetupOperation = serde_json::from_slice(&raw)?;
    let folder = journey.request.parent().unwrap();
    let inventory = files::read_inventory(
        &folder.join(INVENTORY_FILE),
        operation.payload_inventory_sha256,
    )?;
    let error = reuse::settle_review(
        Host::current(),
        &journey.request,
        &operation,
        &inventory,
        Some(&installed),
        None,
        &ReviewedPlacement {
            transition: Transition::Retain,
            prior_digest: Some(files::digest_bytes(b"the record that was reviewed")),
            bases: [None, None, None, None],
            unchosen: [false; 4],
            operation_digest: None,
        },
        clock(),
    )
    .expect_err("an unfinished setup was reused");
    let error = format!("{error:#}");
    assert!(error.starts_with("installation_in_progress: "), "{error}");
    journey
        .run(SetupMode::Report { failed: false })
        .await
        .expect_err("an unfinished setup was reported complete");

    write(&folder.join("failure.txt"), b"the wrapper stopped\n")?;
    journey.run(SetupMode::Report { failed: true }).await?;
    let result = installer_result(folder)?;
    assert_eq!(result["state"], "failed");
    assert_eq!(result["code"], "setup_failed");
    assert_eq!(result["message"], "the wrapper stopped");
    Ok(())
}

/// The Windows installer creates its default root only after approval, so a
/// review accepts that one missing folder and leaves it missing.
#[cfg(windows)]
#[test]
fn a_review_accepts_only_the_missing_default_root() -> Result<()> {
    let base = airk_process::user_folders::known_folder(
        airk_process::user_folders::KnownFolder::LocalAppData,
    )?;
    let named = |root: &str| base.join(root).join("program");
    let missing = "AIRK Service that no review created";
    let other = in_place::require_parent(&base, &named(missing)).map_err(|error| error.to_string());
    let safe = files::safe_parent(&base).map_err(|error| error.to_string());
    assert_eq!(other, safe, "another folder keeps the ordinary parent rule");
    in_place::require_parent(&base, &named("airk service"))?;
    assert!(!base.join(missing).exists());
    Ok(())
}

#[tokio::test]
async fn stopped_predecessor_with_missing_storage_keeps_its_verified_program() -> Result<()> {
    let fixture = fixture(false)?;
    let original = seed_installed_state(&fixture, "1.9.15", &[], Some(("airk-state/1", 1)))?;
    let state = Path::new(&original.record.locations.state);
    let data = Path::new(&original.record.locations.data);
    let receipt = state.join("setup").join(format!(
        "{}.json",
        original.record.installed_by.operation_id
    ));
    fs::remove_file(receipt)?;
    fs::remove_dir(state.join("setup"))?;
    fs::remove_dir(state)?;
    fs::remove_dir(data)?;

    let folder = fixture
        .pointer
        .parent()
        .unwrap()
        .with_file_name("replacement package");
    let base = folder.with_file_name("replacement storage");
    let (mut operation, request) = stage_candidate(
        &fixture,
        &original.record,
        &folder,
        "1.9.202",
        Incarnation::from_bytes([0xb4; 16]),
        OperationKind::Upgrade,
        &[],
    )?;
    let _scope = scoped_platform(
        &fixture,
        folder.join(&original.record.executables.airk.path),
    );
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().version.set("1.9.202"));
    let namespace = base
        .join("trim")
        .join(original.record.install_id.to_string())
        .join("state-3");
    operation.locations = storage(&original.record.locations.program, &namespace);
    write(&request, &canonical(&operation))?;
    run_with_placement(
        managed_fixture_request(request, SetupMode::Prepare),
        clock,
        Some(ManagedPlacement::Initial(ReviewedPlacement {
            transition: Transition::Replace,
            prior_digest: Some(original.pointer.record_sha256),
            bases: std::array::from_fn(|_| Some(base.clone())),
            unchosen: [false; 4],
            operation_digest: None,
        })),
        true,
    )
    .await?;
    let (active, _) =
        transaction::read_active(&fixture.pointer)?.context("missing admitted replacement")?;
    let Target::Place { publication } = active.target else {
        panic!("expected placement");
    };
    assert_eq!(publication.prior.as_ref(), Some(&original));
    assert_eq!(
        publication.candidate.record.locations.program,
        original.record.locations.program
    );
    assert_eq!(publication.candidate.record.locations, operation.locations);
    assert!(!state.exists());
    assert!(!data.exists());
    Ok(())
}

#[tokio::test]
async fn same_version_repair_prepares_places_and_keeps_the_index() -> Result<()> {
    let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
    journey.prepare("repair").await?;
    journey.finish().await
}

/// A repair and an update within one generation stop the running service and
/// keep its folders, whatever protocol the new build speaks.
#[tokio::test]
async fn same_generation_placement_drains_the_running_service_and_keeps_its_roots() -> Result<()> {
    use effects::lifecycle::tests::{Running, Service};

    for (version, kind, label) in [
        ("1.9.202", OperationKind::Repair, "repair"),
        ("1.9.203", OperationKind::Upgrade, "upgrade"),
    ] {
        let journey = Journey::new_with_version("1.9.202", version, kind, &[], &[])?;
        assert_eq!(journey.original.record.contracts.state, "airk-state/3");
        let recorded = journey.original.record.contracts.i1_protocol;
        PLATFORM.with_borrow(|p| p.as_ref().unwrap().protocol.set(recorded + 1));
        let running = Running::start(
            Path::new(&journey.original.record.locations.state),
            Service::new(
                "1.9.202",
                recorded,
                &journey.original.record.executables.airk.sha256,
            )?,
        )?;
        journey.prepare(label).await?;
        let (requests, stopped) = running.finish()?;
        assert!(stopped, "{label}");
        assert_eq!(requests.len(), 2, "{label}");
        journey.finish().await?;
    }
    Ok(())
}

struct ReinstallJourney {
    _scope: Option<FixtureScope>,
    fixture: Fixture,
    request: PathBuf,
    payload: Vec<u8>,
}

impl ReinstallJourney {
    fn new() -> Result<Self> {
        Self::with_fixture(fixture(true)?)
    }

    fn with_private_fixture() -> Result<Self> {
        Self::with_fixture(transaction::tests::private_fixture(true)?)
    }

    fn with_fixture(fixture: Fixture) -> Result<Self> {
        let payload_dir = fixture
            .pointer
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("wrapper");
        airk_ipc::endpoint::prepare_root(&payload_dir)?;
        let payload = package(
            &payload_dir,
            &fixture.original.record,
            VERSION,
            b"fixture service",
            &[],
        )?;
        let scope = scoped_platform(
            &fixture,
            payload_dir.join(&fixture.original.record.executables.airk.path),
        );
        Ok(Self {
            _scope: Some(scope),
            fixture,
            request: payload_dir.join("operation-request.json"),
            payload,
        })
    }

    fn operation(&self, id: u8, kind: OperationKind) -> SetupOperation {
        let mut operation = operation_for(&self.fixture, kind, &self.payload);
        operation.operation_id = Incarnation::from_bytes([id; 16]);
        operation
    }

    async fn run(&self, operation: &SetupOperation, mode: SetupMode) -> Result<()> {
        // Keep archive ordering deterministic even when a fixture runs quickly.
        PLATFORM.with_borrow(|platform| {
            let time = &platform.as_ref().unwrap().reinstall_time;
            time.set(time.get() + 10);
        });
        write(&self.request, &canonical(operation))?;
        run_with(
            SetupRequest {
                operation: self.request.clone(),
                mode,
                wrapper_script: None,
                wrapper_silent: true,
                confirm_settings_reset: false,
                cli_alias: None,
                cli_alias_search_path: None,
                managed_placement: None,
                wait_until: None,
            },
            || PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().reinstall_time.get()),
        )
        .await
        .with_context(|| format!("fixture setup mode {mode:?}"))
    }

    fn program(&self) -> &Path {
        Path::new(&self.fixture.operation.locations.program)
    }

    fn use_wrapper(&mut self, label: &str) -> Result<()> {
        let wrapper = self.program().with_file_name(format!("{label}-wrapper"));
        airk_ipc::endpoint::prepare_root(&wrapper)?;
        write(&wrapper.join(INVENTORY_FILE), &self.payload)?;
        self.request = wrapper.join("operation-request.json");
        Ok(())
    }

    fn elsewhere(&self, id: u8, label: &str) -> SetupOperation {
        let mut operation = self.operation(id, OperationKind::Install);
        for (role, path) in [
            ("program", &mut operation.locations.program),
            ("data", &mut operation.locations.data),
            ("state", &mut operation.locations.state),
            ("cache", &mut operation.locations.cache),
            ("logs", &mut operation.locations.logs),
        ] {
            *path = Path::new(path)
                .with_file_name(format!("{label}-{role}"))
                .into_os_string()
                .into_string()
                .unwrap();
        }
        operation
    }

    async fn finish_removal(&self, operation: &SetupOperation) -> Result<()> {
        self.run(operation, SetupMode::FinishInnoRemoval).await?;
        for name in ["unins000.exe", "unins000.dat"] {
            fs::remove_file(Path::new(&operation.locations.program).join(name))?;
        }
        Ok(())
    }

    async fn install(&self, operation: &SetupOperation) -> Result<Installed> {
        self.run(operation, SetupMode::Prepare).await?;
        let program = Path::new(&operation.locations.program);
        package(
            program,
            &self.fixture.original.record,
            VERSION,
            b"fixture service",
            &[],
        )?;
        write(&program.join("unins000.exe"), b"fixture uninstaller")?;
        write(&program.join("unins000.dat"), b"fixture uninstall log")?;
        self.run(operation, SetupMode::Complete).await?;
        self.run(operation, SetupMode::SealInno).await?;
        files::read_installation()?.context("installed fixture")
    }

    fn remove_tracked_files(&self) -> Result<()> {
        for file in files::list_files(self.program())? {
            if file != HANDOFF_FILE {
                fs::remove_file(self.program().join(file))?;
            }
        }
        Ok(())
    }

    fn legacy_removal_folder(&self, operation: &SetupOperation) -> Result<PathBuf> {
        let local = self
            .fixture
            .pointer
            .ancestors()
            .nth(3)
            .context("fixture local root")?;
        let recovery = local.join(format!(
            "airk-setup-recovery-{}",
            Incarnation::from_bytes([101; 16])
        ));
        let folder = recovery.join(format!("airk-setup-{}", operation.operation_id));
        airk_ipc::endpoint::prepare_root(&recovery)?;
        airk_ipc::endpoint::prepare_root(&folder)?;
        write(
            &folder.join("operation-request.json"),
            &canonical(operation),
        )?;
        write(&folder.join(INVENTORY_FILE), &self.payload)?;
        Ok(folder)
    }

    async fn purge(&self, id: u8) -> Result<SetupOperation> {
        let mut remove = self.operation(id, OperationKind::Uninstall);
        remove.acknowledgements.index_reset = true;
        remove.options.delete_indexes = IndexDeletion::Purge;
        self.run(&remove, SetupMode::Complete).await?;
        Ok(remove)
    }

    async fn assert_foreign_refused(&self, install: &SetupOperation) -> Result<()> {
        self.run(install, SetupMode::Plan).await?;
        let text = fs::read_to_string(self.request.with_file_name("plan.txt"))?;
        assert!(text.lines().next().unwrap().contains("program location"));
        assert!(!text.contains("No earlier AIRK installation was found."));
        let err = self.run(install, SetupMode::Prepare).await.unwrap_err();
        assert!(format!("{err:#}").contains("location_refused: program location"));
        Ok(())
    }
}

fn write_fixture_wal(control: &Path, instance: Incarnation) -> Result<Incarnation> {
    use airk_store::service::{ServiceLease, registry::ServiceRegistry};

    let lease = ServiceLease::acquire(control)?;
    let mut registry = ServiceRegistry::open_for_service(&lease, instance)?;
    registry.record_service_instance(&lease, instance)?;
    let namespace = registry.incarnation()?;
    assert!(fs::metadata(control.join("service-1.4.sqlite3-wal"))?.len() > 0);
    Ok(namespace)
}

#[tokio::test]
async fn upgrade_prepare_checkpoints_committed_wal_before_placement() -> Result<()> {
    use airk_store::service::registry::{ServiceRegistry, validate_stopped_registry_files};

    let journey = Journey::new("1.8.218", OperationKind::Upgrade, &[], &[])?;
    let control = Path::new(&journey.operation.locations.state);
    let database = control.join("service-1.4.sqlite3");
    let instance = Incarnation::from_bytes([70; 16]);
    let namespace = write_fixture_wal(control, instance)?;
    let before = fs::read(&database)?;
    journey.prepare("upgrade").await?;
    validate_stopped_registry_files(&database)?;
    assert_ne!(fs::read(&database)?, before);
    let saved = ServiceRegistry::open_saved(control)?;
    assert_eq!(saved.incarnation()?, namespace);
    assert_eq!(saved.recorded_service_instance()?, Some(instance));
    Ok(())
}

#[tokio::test]
async fn refused_purge_leaves_normal_start_and_keep_data_available() -> Result<()> {
    refused_purge_journey(false, false).await
}

#[tokio::test]
async fn refused_purge_can_be_retried_after_retiring_the_external_index() -> Result<()> {
    refused_purge_journey(true, false).await
}

#[tokio::test]
async fn refused_purge_releases_an_already_admitted_owner() -> Result<()> {
    refused_purge_journey(false, true).await
}

async fn refused_purge_journey(retire: bool, already_admitted: bool) -> Result<()> {
    use airk_core::service::ProjectRegistration;
    use airk_store::service::{ServiceLease, registry::ServiceRegistry};

    let journey = ReinstallJourney::new()?;
    let installed = journey
        .install(&journey.operation(91, OperationKind::Install))
        .await?;
    let state = Path::new(&installed.record.locations.state);
    let area = journey.fixture.pointer.parent().unwrap().parent().unwrap();
    let source = area.join("uninstall-source");
    let external = area.join("separately-selected-index");
    for path in [&source, &external] {
        airk_ipc::endpoint::prepare_root(path)?;
    }
    write(&source.join("source.txt"), b"keep my source")?;
    let registration = ProjectRegistration::new(
        source.canonicalize()?.to_string_lossy().into_owned(),
        external.canonicalize()?.to_string_lossy().into_owned(),
        "external-project".into(),
    )?;
    let control = Incarnation::from_bytes([92; 16]);
    {
        let lease = ServiceLease::acquire(state)?;
        let mut registry = ServiceRegistry::open_for_service(&lease, control)?;
        registry.register(&registration)?;
    }
    let mut purge = journey.operation(93, OperationKind::Uninstall);
    purge.options.start = false;
    purge.options.delete_indexes = IndexDeletion::Purge;
    purge.acknowledgements.index_reset = true;
    if already_admitted {
        let pointer = &journey.fixture.pointer;
        assert!(transaction::Owner::load(pointer, &purge)?.is_none());
        transaction::Owner::admit(
            pointer,
            &purge,
            purge.created_unix_ms,
            Some(&installed),
            None,
            None,
            None,
        )?;
    }
    let refusal = journey.run(&purge, SetupMode::Complete).await.unwrap_err();
    let detail = format!("{refusal:#}");
    assert!(
        refusal
            .chain()
            .any(|cause| cause.to_string() == "removal_not_started")
            && refusal
                .root_cause()
                .to_string()
                .starts_with("purge_refused:"),
        "{detail}"
    );

    // This is the same start gate used by ordinary service startup. The old
    // path admitted the purge before refusing it, so this start was fenced.
    drop(start_gate(state)?);
    assert_eq!(
        airk_ipc::install_reader::start_refusal(&journey.fixture.pointer, Some(state)),
        None
    );
    assert_eq!(
        files::read_installation()?.unwrap().record,
        installed.record
    );
    let message = format!("{refusal:#}");
    assert!(message.contains("uninstall-source"));
    assert!(message.contains("separately-selected-index"));
    assert!(message.contains("open Storage and removal"));
    assert_eq!(fs::read(source.join("source.txt"))?, b"keep my source");

    if retire {
        // Exercise the native retirement tail with a confirmed missing-source
        // observation, preserving the source outside AIRK while it settles.
        let moved = source.with_extension("offline");
        fs::rename(&source, &moved)?;
        {
            let lease = ServiceLease::acquire(state)?;
            let mut registry = ServiceRegistry::open_for_service(&lease, control)?;
            let epoch = registry.get(registration.binding)?.fencing_generation;
            assert!(registry.retire_missing_source(registration.binding, epoch, 0)?);
            assert!(registry.purge_removed_project_turn(registration.binding)?);
        }
        fs::rename(moved, &source)?;
        purge.operation_id = Incarnation::from_bytes([94; 16]);
    } else {
        purge.operation_id = Incarnation::from_bytes([95; 16]);
        purge.options.delete_indexes = IndexDeletion::Keep;
        purge.acknowledgements.index_reset = false;
    }
    journey.run(&purge, SetupMode::Complete).await?;
    let receipt = files::read_receipt(state, &purge.operation_id)?.context("removal receipt")?;
    assert!(receipt.closed && receipt.failure.is_none());
    assert_eq!(receipt.reached(SetupPhase::DataPurged), retire);
    assert_eq!(fs::read(source.join("source.txt"))?, b"keep my source");
    assert!(external.is_dir());
    Ok(())
}

#[tokio::test]
async fn expired_unstarted_removal_is_archived_but_prepared_removal_keeps_custody() -> Result<()> {
    for interrupted_after_effects in [false, true] {
        let journey = ReinstallJourney::new()?;
        let installed = journey
            .install(&journey.operation(96, OperationKind::Install))
            .await?;
        let mut original = journey.operation(97, OperationKind::Uninstall);
        original.options.start = false;
        original.expires_unix_ms = original.created_unix_ms + 1;
        let pointer = &journey.fixture.pointer;
        assert!(transaction::Owner::load(pointer, &original)?.is_none());
        let mut owner = transaction::Owner::admit(
            pointer,
            &original,
            original.created_unix_ms,
            Some(&installed),
            None,
            None,
            None,
        )?;
        let state = Path::new(&original.locations.state);
        let previous_start = start_gate(state)
            .err()
            .context("admitted removal fences ordinary startup")?;
        assert!(format!("{previous_start:#}").contains("installation_in_progress"));
        if interrupted_after_effects {
            owner.advance(Stage::Prepared)?;
            fs::remove_file(pointer)?;
        }
        drop(owner);
        let mut next = journey.operation(98, OperationKind::Uninstall);
        next.options.start = false;
        let result = journey.run(&next, SetupMode::Complete).await;
        if interrupted_after_effects {
            assert!(format!("{:#}", result.unwrap_err()).contains("installation_in_progress"));
            let blocked = journey
                .run(
                    &next,
                    SetupMode::RecoveryField(super::recovery::RecoveryField::WrapperLockHandle),
                )
                .await
                .unwrap_err();
            let guidance = format!("{blocked:#}");
            assert!(guidance.contains("An AIRK uninstall is not finished"));
            assert!(guidance.contains(&original.operation_id.to_string()));
            assert!(guidance.contains("open Windows Setup for the verified recovery command"));
            journey.run(&original, SetupMode::Complete).await?;
        } else {
            result?;
            let superseded = pointer.parent().unwrap().join("setup-history/superseded");
            let saved = fs::read_dir(superseded)?
                .next()
                .context("missing takeover archive")??;
            let archived: ActiveSetup = serde_json::from_slice(&fs::read(saved.path())?)?;
            assert_eq!(archived.operation, original);
            assert_eq!(archived.stage, Stage::Admitted);
        }
    }
    Ok(())
}

#[tokio::test]
async fn windows_setup_names_the_verified_command_for_an_unfinished_legacy_removal() -> Result<()> {
    for (stage, expired) in [
        (Stage::Admitted, false),
        (Stage::Admitted, true),
        (Stage::Prepared, true),
        (Stage::RemovalApplied, true),
    ] {
        let mut journey = ReinstallJourney::new()?;
        let installed = journey
            .install(&journey.operation(201, OperationKind::Install))
            .await?;
        let mut removal = journey.operation(202, OperationKind::Uninstall);
        if expired {
            removal.expires_unix_ms = removal.created_unix_ms + 1;
        }
        let folder = journey.legacy_removal_folder(&removal)?;
        let request = folder.join("operation-request.json");
        let image = folder
            .parent()
            .context("recovery root")?
            .join("airk-setup.exe");
        let service = journey
            .program()
            .join(&installed.record.executables.airk.path);
        write(&image, &fs::read(&service)?)?;
        let pointer = &journey.fixture.pointer;
        assert!(transaction::Owner::load(pointer, &removal)?.is_none());
        let mut owner = transaction::Owner::admit(
            pointer,
            &removal,
            removal.created_unix_ms,
            Some(&installed),
            None,
            None,
            None,
        )?;
        if stage == Stage::Admitted {
            let mut receipt = new_receipt(&removal);
            receipt.steps.push(airk_core::install_record::SetupStep {
                phase: SetupPhase::Locked,
                outcome: "locked".into(),
                at_unix_ms: removal.created_unix_ms,
                detail: String::new(),
            });
            if !expired {
                receipt.closed = true;
                receipt.failure = Some(airk_core::install_record::SetupFailure {
                    code: "sessions_open".into(),
                    message: "an AIRK session is open".into(),
                    at_unix_ms: removal.created_unix_ms,
                });
            }
            files::write_receipt(
                &owner.pinned_root("state")?.context("state root")?,
                &receipt,
            )?;
        } else {
            owner.advance(Stage::Prepared)?;
            if stage == Stage::RemovalApplied {
                owner.advance(Stage::RemovalApplied)?;
                fs::remove_file(pointer)?;
                fs::remove_file(journey.program().join(RECORD_FILE))?;
            }
        }
        drop(owner);

        let uninstaller = journey.program().join("unins000.exe");
        let command = format!(
            "& '{}' /VERYSILENT /SUPPRESSMSGBOXES /NORESTART '/AIRKOPERATION={}' '/AIRKRECOVERYIMAGE={}'",
            uninstaller.display(),
            request.display(),
            image.display(),
        );
        let incoming = journey.operation(203, OperationKind::Install);
        journey.use_wrapper("legacy-removal-plan")?;
        let result = journey.run(&incoming, SetupMode::Plan).await;
        let text = match result {
            Ok(()) => fs::read_to_string(journey.request.with_file_name("plan.txt"))?,
            Err(error) => format!("{error:#}"),
        };
        let refusal = if stage == Stage::Admitted {
            "removal_ownership_unproven"
        } else {
            "clean_break_removal_incomplete"
        };
        assert!(
            text.contains(refusal),
            "{stage:?}, expired={expired}: {text}"
        );
        assert!(
            text.lines().any(|line| line == command),
            "{stage:?}, expired={expired}: expected {command} in {text}"
        );
        assert!(service.is_file());
    }
    Ok(())
}

#[tokio::test]
async fn inno_purge_resumes_without_parameters_after_the_service_image_is_absent() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    let scratch = airk_host::test_support::tempdir()?;
    let quoted = tempfile::Builder::new()
        .prefix("literal-'‘’‚‛-")
        .tempdir_in(scratch.path())?;
    let mut journey =
        ReinstallJourney::with_fixture(transaction::tests::fixture_in(true, quoted)?)?;
    let installed = journey
        .install(&journey.operation(127, OperationKind::Install))
        .await?;
    let mut remove = journey.operation(128, OperationKind::Uninstall);
    remove.options.delete_indexes = IndexDeletion::Purge;
    remove.acknowledgements.index_reset = true;
    let original = journey.legacy_removal_folder(&remove)?;
    let recovery_image = original
        .parent()
        .context("recovery root")?
        .join("airk-setup.exe");
    let service = journey
        .program()
        .join(&installed.record.executables.airk.path);
    write(&recovery_image, &fs::read(&service)?)?;
    let obstruction = Path::new(&remove.locations.logs).join("held");
    write(&obstruction, b"locked during purge")?;
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(&obstruction)?;
    let error = journey
        .run(&remove, SetupMode::Complete)
        .await
        .err()
        .context("purge should fail with a file denying deletion")?;
    assert_eq!(
        transaction::read_active(&journey.fixture.pointer)?
            .context("removal owner")?
            .0
            .stage,
        Stage::RemovalApplied,
        "{error:#}"
    );
    fs::remove_file(&service)?;
    let incoming = journey.operation(129, OperationKind::Install);
    journey.use_wrapper("reinstall-plan")?;
    let valid_image = fs::read(&recovery_image)?;
    write(&recovery_image, b"changed image")?;
    journey.run(&incoming, SetupMode::Plan).await?;
    let refused = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
    assert!(!refused.contains("/AIRKRECOVERYIMAGE="));
    assert_eq!(fs::read(&recovery_image)?, b"changed image");
    write(&recovery_image, &valid_image)?;
    journey.run(&incoming, SetupMode::Plan).await?;
    let plan = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
    let escaped = |path: &Path| {
        path.to_str()
            .unwrap()
            .replace("literal-'‘’‚‛-", "literal-''‘‘’’‚‚‛‛-")
    };
    let command = format!(
        "& '{}' /VERYSILENT /SUPPRESSMSGBOXES /NORESTART '/AIRKOPERATION={}' '/AIRKRECOVERYIMAGE={}'",
        escaped(&journey.program().join("unins000.exe")),
        escaped(&original.join("operation-request.json")),
        escaped(&recovery_image),
    );
    assert!(plan.lines().any(|line| line == command), "{plan}");
    assert!(
        plan.contains("Wait until the uninstaller has finished, then run Setup again."),
        "{plan}"
    );

    let mut second = journey.operation(130, OperationKind::Uninstall);
    second.options.delete_indexes = IndexDeletion::Keep;
    journey.use_wrapper("second-uninstall")?;
    let field = "inno-removal-request".parse::<RecoveryField>()?;
    journey
        .run(&second, SetupMode::RecoveryField(field))
        .await?;
    let request = fs::read_to_string(
        journey
            .request
            .with_file_name("recovery-inno-removal-request.txt"),
    )?;
    assert_eq!(Path::new(&request), original.join("operation-request.json"));
    assert_eq!(fs::read(&request)?, canonical(&remove));
    drop(held);
    journey.run(&remove, SetupMode::Complete).await?;
    assert!(!obstruction.exists());
    assert_eq!(
        transaction::read_active(&journey.fixture.pointer)?
            .context("removal owner")?
            .0
            .stage,
        Stage::Settled
    );
    Ok(())
}

#[tokio::test]
async fn busy_index_review_allows_uninstall_with_a_held_manifest() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    let installed = journey
        .install(&journey.operation(71, OperationKind::Install))
        .await?;
    let retained = seed_retained(&journey.fixture)?;
    let data = Path::new(&installed.record.locations.data);
    let state = Path::new(&installed.record.locations.state);
    let manifest = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(data.join("collections-1.4/munarium/manifest.lock"))?;
    manifest.try_lock()?;

    let busy = in_place::recoverable_publications(state, Some(data), true)
        .unwrap_err()
        .to_string();
    assert!(
        busy.starts_with("setup_index_busy:") && busy.contains("index \"munarium\""),
        "{busy}"
    );

    for deletion in [IndexDeletion::Keep, IndexDeletion::Purge] {
        let mut removal = journey.operation(73, OperationKind::Uninstall);
        removal.options.start = false;
        removal.options.delete_indexes = deletion;
        removal.acknowledgements.index_reset = deletion == IndexDeletion::Purge;
        // Removal uses one-step admission. Exercise the report boundary
        // directly so that its review-only storage reads are observable.
        let setup = Setup {
            receipt: new_receipt(&removal),
            inventory: PayloadInventory::decode(
                &journey.payload,
                removal.payload_inventory_sha256,
            )?,
            operation: removal,
            operation_path: journey.request.clone(),
            mode: Mode::Prepare,
            existing: files::read_installation()?,
            clock,
            host: Host::Windows,
            readiness: None,
            owner: None,
            purge_control: None,
            purged_data_root: None,
            takeover: None,
        };
        setup.plan_report(
            None,
            None,
            None,
            false,
            super::kept::Review {
                reused: None,
                left: &[],
            },
            false,
            Vec::new(),
            None,
            false,
        )?;
        let report: Value =
            serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
        assert_eq!(report["kind"], "uninstall", "{report}");
        assert_eq!(report["blockers"], json!([]), "{report}");
        assert_eq!(
            files::read_installation()?
                .context("the installation should remain present")?
                .pointer,
            installed.pointer
        );
    }

    drop(manifest);
    retained.assert_preserved()?;
    Ok(())
}

#[tokio::test]
async fn inno_keep_uninstall_checkpoints_and_preserves_the_wal_registry() -> Result<()> {
    uninstall_registry_wal(false).await
}

#[tokio::test]
async fn inno_purge_uninstall_retires_the_wal_registry_and_keeps_sources() -> Result<()> {
    uninstall_registry_wal(true).await
}

async fn uninstall_registry_wal(purge: bool) -> Result<()> {
    use airk_store::service::registry::{ServiceRegistry, validate_stopped_registry_files};

    let journey = ReinstallJourney::new()?;
    let installed = journey
        .install(&journey.operation(71, OperationKind::Install))
        .await?;
    use airk_core::service::ProjectRegistration;
    use airk_store::service::{ProjectLease, ServiceLease};

    let state = Path::new(&installed.record.locations.state);
    let instance = Incarnation::from_bytes([72; 16]);
    let source = state
        .parent()
        .and_then(Path::parent)
        .context("fixture source parent")?
        .join("source");
    airk_ipc::endpoint::prepare_root(&source).context("prepare the isolated source fixture")?;
    let source_canary = source.join("source-canary.txt");
    write(&source_canary, b"original source").context("write the isolated source canary")?;
    write(&state.join("retained-workbench"), b"Workbench record")?;
    let project = ProjectRegistration::new(
        source.canonicalize()?.to_string_lossy().into_owned(),
        Path::new(&installed.record.locations.data)
            .canonicalize()?
            .to_string_lossy()
            .into_owned(),
        "wal-fixture".into(),
    )?;
    let namespace = {
        let lease = ServiceLease::acquire(state)?;
        let mut registry = ServiceRegistry::open_for_service(&lease, instance)?;
        registry.register_with_setup(&project, Some(false))?;
        let mut project_lease = ProjectLease::acquire(state, project.binding)?;
        registry.admit_worker(&mut project_lease)?;
        registry.record_watch_roots(&project_lease, &[])?;
        registry.record_service_instance(&lease, instance)?;
        registry.incarnation()?
    };
    assert!(fs::metadata(state.join("service-1.4.sqlite3-wal"))?.len() > 0);

    let messages = journey.program().join("unins000.msg");
    write(&messages, b"Inno uninstaller messages")?;
    let remove = if purge {
        journey.purge(73).await?
    } else {
        let mut remove = journey.operation(73, OperationKind::Uninstall);
        remove.options.start = false;
        journey.run(&remove, SetupMode::Complete).await?;
        remove
    };
    journey.run(&remove, SetupMode::FinishInnoRemoval).await?;
    assert_eq!(fs::read(messages)?, b"Inno uninstaller messages");
    assert!(!journey.program().join(HANDOFF_FILE).try_exists()?);
    let receipt =
        files::read_receipt(state, &remove.operation_id)?.context("removal receipt missing")?;
    assert!(receipt.closed && receipt.failure.is_none());
    assert_eq!(receipt.reached(SetupPhase::DataPurged), purge);
    assert_eq!(fs::read(&source_canary)?, b"original source");
    for name in [
        "service-1.4.sqlite3",
        "service-1.4.sqlite3-wal",
        "service-1.4.sqlite3-shm",
    ] {
        assert_eq!(state.join(name).try_exists()?, !purge, "{name}");
    }
    if !purge {
        validate_stopped_registry_files(&state.join("service-1.4.sqlite3"))?;
        let registry = ServiceRegistry::open_saved(state)?;
        assert_eq!(registry.incarnation()?, namespace);
        assert_eq!(registry.recorded_service_instance()?, Some(instance));
        assert_eq!(
            registry.retained_project(project.binding)?.registration,
            project
        );
        assert_eq!(
            fs::read(state.join("retained-workbench"))?,
            b"Workbench record"
        );
    }
    Ok(())
}

#[tokio::test]
async fn inno_removal_finishes_while_the_uninstaller_owns_the_exclusive_dat() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(84, OperationKind::Install))
        .await?;
    let operation = journey.purge(85).await?;
    let program = journey.program();
    let data_path = program.join("unins000.dat");
    let mut data = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&data_path)?;
    let original_cursor = std::io::Seek::seek(&mut data, std::io::SeekFrom::Start(4))?;
    assert_eq!(
        fs::File::open(&data_path).unwrap_err().raw_os_error(),
        Some(windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION as i32)
    );

    finish_with_fixture_inno(&journey)?;
    assert_eq!(std::io::Seek::stream_position(&mut data)?, original_cursor);
    assert!(!program.join(HANDOFF_FILE).try_exists()?);
    assert!(program.join("unins000.exe").try_exists()?);
    assert_eq!(
        data.metadata()?.len(),
        b"fixture uninstall log".len() as u64
    );
    drop(data);

    journey.remove_tracked_files()?;
    journey
        .run(&operation, SetupMode::FinishInnoRemoval)
        .await?;
    assert!(!program.try_exists()?);
    journey
        .install(&journey.operation(86, OperationKind::Install))
        .await?;
    Ok(())
}

fn finish_with_fixture_inno(journey: &ReinstallJourney) -> Result<()> {
    inno::finish_removal_with(
        &SetupRequest {
            operation: journey.request.clone(),
            mode: SetupMode::FinishInnoRemoval,
            wrapper_script: None,
            wrapper_silent: true,
            confirm_settings_reset: false,
            cli_alias: None,
            cli_alias_search_path: None,
            managed_placement: None,
            wait_until: None,
        },
        |metadata, handoff| {
            use windows_sys::Win32::System::Threading::GetCurrentProcess;
            // The test models the authenticated wrapper with its own real
            // exclusive handle. Production additionally authenticates the
            // process image and ancestry before inspecting any handles.
            inno::locked_data::verify_from_process(
                unsafe { GetCurrentProcess() },
                metadata,
                &handoff.data,
            )
        },
    )
}

#[tokio::test]
async fn interactive_uninstall_review_projects_the_saved_purge_from_a_keep_probe() -> Result<()> {
    let mut journey = ReinstallJourney::new()?;
    let installed = journey
        .install(&journey.operation(207, OperationKind::Install))
        .await?;
    let mut purge = journey.operation(208, OperationKind::Uninstall);
    purge.acknowledgements.index_reset = true;
    purge.options.delete_indexes = IndexDeletion::Purge;
    assert!(transaction::Owner::load(&journey.fixture.pointer, &purge)?.is_none());
    let mut owner = transaction::Owner::admit(
        &journey.fixture.pointer,
        &purge,
        purge.created_unix_ms,
        Some(&installed),
        None,
        None,
        None,
    )?;
    owner.advance(Stage::Prepared)?;
    drop(owner);

    journey.use_wrapper("saved-choice")?;
    let backup = journey.request.clone();
    journey.request = backup.with_file_name("operation.json");
    let probe = journey.operation(209, OperationKind::Uninstall);
    assert_eq!(probe.options.delete_indexes, IndexDeletion::Keep);
    journey
        .run(
            &probe,
            SetupMode::RecoveryField(RecoveryField::MatchingInnoRemoval),
        )
        .await?;
    assert_eq!(fs::read(&backup)?, canonical(&purge));
    journey.request = backup;
    journey
        .run(
            &purge,
            SetupMode::RecoveryField(RecoveryField::DeleteIndexes),
        )
        .await?;
    assert_eq!(
        fs::read_to_string(
            journey
                .request
                .with_file_name("recovery-delete-indexes.txt")
        )?,
        "purge"
    );
    assert!(
        files::read_installation()?.is_some(),
        "review must not remove AIRK"
    );

    journey.use_wrapper("saved-choice-wrong-package")?;
    journey.request = journey.request.with_file_name("operation.json");
    let mut mismatch = probe;
    mismatch.payload_inventory_sha256 = files::digest_bytes(b"other package");
    let error = journey
        .run(
            &mismatch,
            SetupMode::RecoveryField(RecoveryField::MatchingInnoRemoval),
        )
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("still owns setup"));
    Ok(())
}

#[tokio::test]
async fn windows_wrapper_lifecycle_with_alias_and_mixed_index_history() -> Result<()> {
    let fixture = fixture(false)?;
    seed_installed(&fixture, "1.9.0", &[])?;
    let history = transaction::tests::seed_mixed_index_history_with_catalog(&fixture)?;
    let mut journey = ReinstallJourney::with_fixture(fixture)?;

    for (id, kind, wrapper) in [
        (201, OperationKind::Upgrade, "legacy-upgrade"),
        (202, OperationKind::Repair, "same-version-repair"),
    ] {
        journey.use_wrapper(wrapper)?;
        let operation = journey.operation(id, kind);
        journey
            .run(
                &operation,
                SetupMode::RecoveryField(RecoveryField::WrapperLeaseHeld),
            )
            .await?;
        journey.run(&operation, SetupMode::Plan).await?;
        journey.install(&operation).await?;
        assert!(history.advisory.is_file() && history.management.is_dir());
    }

    journey.use_wrapper("keep-mixed-history")?;
    let keep = journey.operation(203, OperationKind::Uninstall);
    journey
        .run(
            &keep,
            SetupMode::RecoveryField(RecoveryField::MatchingInnoRequest),
        )
        .await?;
    journey.run(&keep, SetupMode::Complete).await?;
    journey.finish_removal(&keep).await?;

    journey.use_wrapper("reuse-kept-history")?;
    let install = journey.operation(204, OperationKind::Install);
    journey
        .run(
            &install,
            SetupMode::RecoveryField(RecoveryField::WrapperLeaseHeld),
        )
        .await?;
    journey.run(&install, SetupMode::Plan).await?;
    let installed = journey.install(&install).await?;
    assert!(history.advisory.is_file() && history.management.is_dir());
    let root = airk_process::directory::OpenedDirectory::open(journey.program())?;
    let home = home().context("fixture home")?;
    let cli = plan::program_file(
        journey.program(),
        &installed.record.executables.airkctl.path,
    );
    let id = installed.record.install_id;
    shortcuts::install(&root, &home, &cli, id, "rk", |_| Ok(()))?;
    shortcuts::write_note(&root, &home, &cli, id, Some("rk"))?;
    drop(root);

    journey.use_wrapper("purge-mixed-history")?;
    let mut purge = journey.operation(205, OperationKind::Uninstall);
    purge.acknowledgements.index_reset = true;
    purge.options.delete_indexes = IndexDeletion::Purge;
    journey
        .run(
            &purge,
            SetupMode::RecoveryField(RecoveryField::MatchingInnoRequest),
        )
        .await?;
    journey.run(&purge, SetupMode::Complete).await?;
    journey.finish_removal(&purge).await?;
    let receipt =
        files::read_receipt(&history.control, &purge.operation_id)?.context("purge receipt")?;
    assert!(receipt.closed && receipt.failure.is_none());
    assert!(
        receipt
            .leftovers
            .iter()
            .any(|item| item.item == display_path(&history.foreign))
    );
    assert!(!history.management.exists() && !history.advisory.exists());
    assert!(!history.data.join("collections-1.4").exists());
    assert_eq!(fs::read(&history.foreign)?, b"keep foreign file");

    journey.use_wrapper("reuse-after-purge")?;
    let install = journey.operation(206, OperationKind::Install);
    journey
        .run(
            &install,
            SetupMode::RecoveryField(RecoveryField::WrapperLeaseHeld),
        )
        .await?;
    journey.run(&install, SetupMode::Plan).await?;
    journey.install(&install).await?;
    assert_eq!(fs::read(history.foreign)?, b"keep foreign file");
    Ok(())
}

#[tokio::test]
async fn inno_purge_retry_after_pointer_removal_keeps_the_catalog_until_storage_is_gone()
-> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

    let mut journey = ReinstallJourney::new()?;
    let installed = journey
        .install(&journey.operation(207, OperationKind::Install))
        .await?;
    let history = transaction::tests::seed_mixed_index_history_with_catalog(&journey.fixture)?;
    let catalog = history.control.join("service-1.4.sqlite3");
    let sources = ["cli", "management"].map(|name| {
        journey
            .fixture
            .pointer
            .with_file_name(name)
            .join("original.txt")
    });
    let held = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&history.advisory)?;
    journey.use_wrapper("retry-purge-after-pointer-removal")?;
    let mut purge = journey.operation(208, OperationKind::Uninstall);
    purge.options.delete_indexes = IndexDeletion::Purge;
    purge.acknowledgements.index_reset = true;
    let failure = journey.run(&purge, SetupMode::Complete).await.unwrap_err();
    let interrupted = files::read_receipt(&history.control, &purge.operation_id)?
        .with_context(|| format!("missing interrupted purge receipt after {failure:#}"))?;
    assert!(interrupted.failure.is_some(), "{interrupted:?}");
    assert!(
        interrupted.reached(SetupPhase::PointerRemoved),
        "{failure:#}"
    );
    assert!(!interrupted.reached(SetupPhase::DataPurged));
    assert!(!journey.fixture.pointer.try_exists()?);
    assert!(catalog.is_file());
    assert!(!history.management.exists());
    assert!(history.advisory.is_file());
    assert!(
        !Path::new(&installed.record.locations.program)
            .join(RECORD_FILE)
            .exists()
    );

    drop(held);
    journey.run(&purge, SetupMode::Complete).await?;
    let completed = files::read_receipt(&history.control, &purge.operation_id)?
        .context("missing completed purge receipt")?;
    assert!(completed.closed && completed.failure.is_none());
    assert!(!history.data.join("collections-1.4").exists());
    assert!(!history.advisory.exists());
    assert!(!catalog.exists());
    assert_eq!(fs::read(&history.foreign)?, b"keep foreign file");
    for source in sources {
        assert_eq!(fs::read(source)?, b"keep source");
    }
    journey.finish_removal(&purge).await?;
    Ok(())
}

#[tokio::test]
async fn inno_uninstall_accepts_the_receipted_alias_and_note() -> Result<()> {
    for alias in ["rk", "reader_7"] {
        let mut journey = ReinstallJourney::new()?;
        let installed = journey
            .install(&journey.operation(210, OperationKind::Install))
            .await?;
        let target = plan::program_file(
            journey.program(),
            &installed.record.executables.airkctl.path,
        );
        let program = airk_process::directory::OpenedDirectory::open(journey.program())?;
        let home = home().context("fixture home")?;
        let id = installed.record.install_id;
        shortcuts::install(&program, &home, &target, id, alias, |_| Ok(()))?;
        shortcuts::write_note(&program, &home, &target, id, Some(alias))?;
        drop(program);

        journey.use_wrapper("owned-alias-uninstall")?;
        let removal = journey.operation(211, OperationKind::Uninstall);
        journey
            .run(
                &removal,
                SetupMode::RecoveryField(RecoveryField::MatchingInnoRequest),
            )
            .await?;
        journey.run(&removal, SetupMode::Complete).await?;
        for name in [
            format!("bin/{alias}.cmd"),
            "cli-alias-owner.json".into(),
            "cli-alias-note-owner.json".into(),
            "airkctl-aliases.txt".into(),
        ] {
            assert!(!journey.program().join(name).try_exists()?);
        }
        journey.finish_removal(&removal).await?;
    }
    Ok(())
}

#[tokio::test]
async fn inno_uninstall_reports_all_unowned_program_entries_together() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(212, OperationKind::Install))
        .await?;
    let foreign_file = journey.program().join("unrelated.txt");
    let foreign_dir = journey.program().join("unrelated-folder");
    write(&foreign_file, b"keep")?;
    airk_ipc::endpoint::prepare_root(&foreign_dir)?;
    let removal = journey.operation(213, OperationKind::Uninstall);
    let error = journey
        .run(&removal, SetupMode::Complete)
        .await
        .unwrap_err();
    let text = format!("{error:#}");
    assert!(text.contains(&foreign_file.display().to_string()), "{text}");
    assert!(text.contains(&foreign_dir.display().to_string()), "{text}");
    assert_eq!(fs::read(&foreign_file)?, b"keep");
    assert!(foreign_dir.is_dir());
    Ok(())
}

#[tokio::test]
async fn inno_removal_refuses_modified_pair_and_does_not_adopt_a_foreign_lock() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(87, OperationKind::Install))
        .await?;
    let operation = journey.purge(88).await?;
    let program = journey.program();
    let handoff = program.join(HANDOFF_FILE);
    let sealed = fs::read(&handoff)?;
    let exe = program.join("unins000.exe");
    let data = program.join("unins000.dat");

    let original = fs::read(&exe)?;
    write(&exe, b"fixture uninstalles")?;
    let error = journey
        .run(&operation, SetupMode::FinishInnoRemoval)
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("finalized uninstaller files changed"));
    assert_eq!(fs::read(&handoff)?, sealed);
    write(&exe, &original)?;

    let original = fs::read(&data)?;
    write(&data, b"fixture uninstall fog")?;
    let lock_data = || {
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&data)
    };
    let lock = lock_data()?;
    let error = finish_with_fixture_inno(&journey).unwrap_err();
    assert!(format!("{error:#}").contains("finalized uninstaller files changed"));
    assert_eq!(fs::read(&handoff)?, sealed);
    drop(lock);
    write(&data, &original)?;

    let lock = lock_data()?;
    let error = journey
        .run(&operation, SetupMode::FinishInnoRemoval)
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("inno_program_cleanup_incomplete"));
    assert_eq!(fs::read(&handoff)?, sealed);
    assert_eq!(fs::read(&journey.request)?, canonical(&operation));
    drop(lock);
    journey
        .run(&operation, SetupMode::FinishInnoRemoval)
        .await?;
    assert!(!handoff.try_exists()?);
    Ok(())
}

#[tokio::test]
async fn inno_removal_refuses_a_link_an_alternate_stream_and_a_public_dat() -> Result<()> {
    use std::{ffi::OsString, os::windows::fs::OpenOptionsExt};

    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(89, OperationKind::Install))
        .await?;
    let operation = journey.purge(90).await?;
    let program = journey.program();
    let handoff = program.join(HANDOFF_FILE);
    let sealed = fs::read(&handoff)?;
    let data = program.join("unins000.dat");
    let alias = journey.request.with_file_name("uninstaller-link");
    let lock_data = || {
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&data)
    };

    fs::hard_link(&data, &alias)?;
    let lock = lock_data()?;
    let error = finish_with_fixture_inno(&journey).unwrap_err();
    assert!(format!("{error:#}").contains("aliased private metadata"));
    assert_eq!(fs::read(&handoff)?, sealed);
    drop(lock);
    fs::remove_file(alias)?;

    let mut stream = OsString::from(data.as_os_str());
    stream.push(":foreign");
    let stream = PathBuf::from(stream);
    fs::write(&stream, b"foreign stream")?;
    let lock = lock_data()?;
    let error = finish_with_fixture_inno(&journey).unwrap_err();
    assert!(format!("{error:#}").contains("alternate streams"));
    assert_eq!(fs::read(&handoff)?, sealed);
    drop(lock);
    fs::remove_file(stream)?;

    let tool =
        PathBuf::from(std::env::var_os("SystemRoot").context("missing Windows system root")?)
            .join("System32/icacls.exe");
    let change_access = |args: &[&str]| -> Result<()> {
        let output = Command::new(&tool).arg(&data).args(args).output()?;
        ensure!(
            output.status.success(),
            "fixture ACL change failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    };
    change_access(&["/grant", "*S-1-1-0:(R)"])?;
    let lock = lock_data()?;
    let error = finish_with_fixture_inno(&journey).unwrap_err();
    assert!(format!("{error:#}").contains("foreign"));
    assert_eq!(fs::read(&handoff)?, sealed);
    drop(lock);
    change_access(&["/remove:g", "*S-1-1-0"])?;

    journey
        .run(&operation, SetupMode::FinishInnoRemoval)
        .await?;
    assert!(!handoff.try_exists()?);
    Ok(())
}

#[tokio::test]
async fn inno_removal_refuses_unknown_files_and_wrong_base_messages() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(74, OperationKind::Install))
        .await?;
    let remove = journey.operation(75, OperationKind::Uninstall);
    journey.run(&remove, SetupMode::Complete).await?;
    let handoff = journey.program().join(HANDOFF_FILE);
    let sealed = fs::read(&handoff)?;

    for name in ["foreign.txt", "unins001.msg"] {
        let unexpected = journey.program().join(name);
        write(&unexpected, b"preserve unrecognized file")?;
        let failure = journey
            .run(&remove, SetupMode::FinishInnoRemoval)
            .await
            .unwrap_err();
        assert!(
            format!("{failure:#}").contains("do not belong to the original Inno uninstaller"),
            "{name}: {failure:#}"
        );
        assert_eq!(fs::read(&unexpected)?, b"preserve unrecognized file");
        assert_eq!(fs::read(&handoff)?, sealed);
        fs::remove_file(unexpected)?;
    }

    journey.run(&remove, SetupMode::FinishInnoRemoval).await?;
    assert!(!handoff.try_exists()?);
    Ok(())
}

#[tokio::test]
async fn inno_purge_reinstall_clears_settled_leftovers_and_refuses_unverified_files() -> Result<()>
{
    let journey = ReinstallJourney::new()?;
    let first = journey
        .install(&journey.operation(31, OperationKind::Install))
        .await?;
    let source = journey.request.parent().unwrap().join("source-canary.txt");
    write(&source, b"original source")?;
    let remove = journey.purge(32).await?;
    journey.remove_tracked_files()?;
    let recovery = journey.legacy_removal_folder(&remove)?;
    let handoff = journey.program().join(HANDOFF_FILE);
    let sealed = fs::read(&handoff)?;
    let install = journey.operation(33, OperationKind::Install);
    let unknown = journey.program().join("foreign.txt");
    write(&unknown, b"preserve this")?;
    journey.assert_foreign_refused(&install).await?;
    assert_eq!(fs::read(&unknown)?, b"preserve this");
    fs::remove_file(unknown)?;

    let mut changed: InnoHandoff = serde_json::from_slice(&sealed)?;
    changed.operation_id = Incarnation::from_bytes([34; 16]);
    write(&handoff, &canonical(&changed))?;
    journey.assert_foreign_refused(&install).await?;
    assert_eq!(fs::read(&handoff)?, canonical(&changed));
    write(&handoff, &sealed)?;

    let legacy_inventory = recovery.join(INVENTORY_FILE);
    fs::remove_file(&legacy_inventory)?;
    for mode in [SetupMode::Plan, SetupMode::Prepare] {
        let error = journey.run(&install, mode).await.unwrap_err();
        assert!(format!("{error:#}").contains("retired payload inventory is missing"));
        assert_eq!(fs::read(&handoff)?, sealed);
    }
    write(&legacy_inventory, b"changed inventory")?;
    for mode in [SetupMode::Plan, SetupMode::Prepare] {
        let error = journey.run(&install, mode).await.unwrap_err();
        assert!(format!("{error:#}").contains("retired payload inventory"));
        assert_eq!(fs::read(&handoff)?, sealed);
    }
    write(&legacy_inventory, &journey.payload)?;

    let foreign_directory = journey.program().join("incoming-only");
    airk_ipc::endpoint::prepare_root(&foreign_directory)?;
    let mut incoming: Value = serde_json::from_slice(&journey.payload)?;
    incoming["files"]["incoming-only/extra.txt"] =
        json!({"sha256":files::digest_bytes(b"extra"),"bytes":5});
    let incoming = serde_json::to_vec(&incoming)?;
    let wrapper_inventory = journey.request.with_file_name(INVENTORY_FILE);
    write(&wrapper_inventory, &incoming)?;
    let mut changed_install = install.clone();
    changed_install.payload_inventory_sha256 = files::digest_bytes(&incoming);
    journey.assert_foreign_refused(&changed_install).await?;
    assert!(foreign_directory.is_dir());
    assert_eq!(fs::read(&handoff)?, sealed);
    fs::remove_dir(foreign_directory)?;
    write(&wrapper_inventory, &journey.payload)?;

    let owner = transaction::Owner::settled_inno_removal(
        &journey.fixture.pointer,
        &remove.locations.program,
    )?
    .context("fixture settled removal")?;
    owner.settled_receipt(&journey.fixture.pointer)?;
    let approved = inno::reusable_program(&journey.fixture.pointer, &owner)?
        .context("fixture reusable program")?;
    let bin = journey.program().join("bin");
    let displaced = journey.program().join("displaced-bin");
    fs::rename(&bin, &displaced)?;
    airk_ipc::endpoint::prepare_root(&bin)?;
    let error = approved.clear().unwrap_err();
    assert!(format!("{error:#}").contains("directory removal identity mismatch"));
    assert!(bin.is_dir() && displaced.is_dir());
    assert_eq!(fs::read(&handoff)?, sealed);
    fs::remove_dir(&bin)?;
    fs::rename(&displaced, &bin)?;
    drop(owner);

    // Plan leaves the retired handoff in place and Prepare clears it.
    journey.run(&install, SetupMode::Plan).await?;
    let report: Value =
        serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
    assert_eq!(report["location_problems"], json!([]));
    assert_eq!(report["blockers"], json!([]));
    assert_eq!(report["predecessors"], json!([]));
    assert!(handoff.try_exists()?);
    let second = journey.install(&install).await?;
    assert_ne!(first.record.install_id, second.record.install_id);
    let handoff = InnoHandoff::decode(
        &fs::read(&handoff)?,
        &InstallationImage {
            record: second.record,
            pointer: second.pointer,
        },
    )
    .map_err(|error| anyhow::anyhow!("reinstalled handoff: {}", error.code()))?;
    assert_eq!(handoff.operation_id, install.operation_id);
    assert_eq!(fs::read(source)?, b"original source");
    assert!(
        files::read_receipt(Path::new(&remove.locations.state), &remove.operation_id)?
            .is_some_and(|receipt| receipt.reached(SetupPhase::DataPurged))
    );
    Ok(())
}

#[tokio::test]
async fn g9_matching_inno_request_carries_the_shortcut_through_completion() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    let mut install = journey.operation(0xb7, OperationKind::Install);
    install.options.skip_path_alias_check = false;
    let original = journey
        .legacy_removal_folder(&install)?
        .join("operation-request.json");
    let mut prepare = managed_fixture_request(original.clone(), SetupMode::Prepare);
    prepare.cli_alias = Some(CliAliasSelection::Named("rkprobe".into()));
    prepare.cli_alias_search_path = Some(String::new());
    run_with(prepare, clock).await?;
    let hash = files::digest_bytes(&canonical(&install));
    assert_eq!(
        shortcuts::load_intent(&original, hash)?
            .unwrap()
            .alias
            .as_deref(),
        Some("rkprobe")
    );

    let mut preview = install.clone();
    preview.operation_id = Incarnation::from_bytes([0xb8; 16]);
    let request = journey.request.with_file_name("operation-preview.json");
    write(&request, &canonical(&preview))?;
    run_with(
        managed_fixture_request(
            request.clone(),
            SetupMode::RecoveryField(RecoveryField::MatchingInnoRequest),
        ),
        clock,
    )
    .await?;
    let continued = PathBuf::from(fs::read_to_string(
        request.with_file_name("recovery-matching-inno-request.txt"),
    )?);
    assert_ne!(original, continued);
    assert_eq!(fs::read(&continued)?, fs::read(&original)?);
    place_fixture_payload(&install, &continued)?;
    let program = Path::new(&install.locations.program);
    write(&program.join("unins000.exe"), b"fixture uninstaller")?;
    write(&program.join("unins000.dat"), b"fixture uninstall log")?;
    run_with(
        managed_fixture_request(continued, SetupMode::Complete),
        clock,
    )
    .await?;
    let target = program.join("bin/airk.exe");
    assert_eq!(
        fs::read(program.join("bin/rkprobe.cmd"))?,
        shortcuts::launcher(&target)?
    );
    Ok(())
}

#[tokio::test]
async fn inno_back_and_install_accepts_same_or_changed_shortcut_after_refused_prepare() -> Result<()>
{
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };

    for choice_changes in [false, true] {
        let journey = ReinstallJourney::new()?;
        journey
            .install(&journey.operation(35, OperationKind::Install))
            .await?;
        let removal = journey.purge(36).await?;
        journey.remove_tracked_files()?;
        journey.legacy_removal_folder(&removal)?;
        let mut incoming = journey.operation(37, OperationKind::Install);
        incoming.options.skip_path_alias_check = false;
        let bytes = canonical(&incoming);
        write(&journey.request, &bytes)?;
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(journey.program().join("bin"))?;

        let prepare = |choice: CliAliasSelection| {
            let path = matches!(choice, CliAliasSelection::Named(_)).then(String::new);
            run_with(
                SetupRequest {
                    operation: journey.request.clone(),
                    mode: SetupMode::Prepare,
                    wrapper_script: None,
                    wrapper_silent: false,
                    confirm_settings_reset: false,
                    cli_alias: Some(choice),
                    cli_alias_search_path: path,
                    managed_placement: None,
                    wait_until: None,
                },
                || PLATFORM.with_borrow(|p| p.as_ref().unwrap().reinstall_time.get()),
            )
        };
        let name = CliAliasSelection::Named("rkprobe".into());
        let error = prepare(name.clone()).await.unwrap_err();
        assert!(
            format!("{error:#}").contains("the retired program folder could not be cleared"),
            "{error:#}"
        );
        let digest = files::digest_bytes(&bytes);
        assert_eq!(
            shortcuts::load_intent(&journey.request, digest)?
                .unwrap()
                .alias
                .as_deref(),
            Some("rkprobe")
        );
        assert_eq!(fs::read(&journey.request)?, bytes);
        drop(locked);

        // The same operation reaches admission after the blocking handle closes.
        let choice = if choice_changes {
            CliAliasSelection::None
        } else {
            name.clone()
        };
        prepare(choice).await?;
        let intent = shortcuts::load_intent(&journey.request, digest)?.unwrap();
        assert_eq!(
            intent.alias.as_deref(),
            (!choice_changes).then_some("rkprobe")
        );
        assert_eq!(fs::read(&journey.request)?, bytes);
        assert!(
            prepare(name)
                .await
                .unwrap_err()
                .to_string()
                .contains("original admitted setup intent")
        );
    }
    Ok(())
}

#[tokio::test]
async fn inno_program_cleanup_returns_failure_and_preserves_recovery_for_retry() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(35, OperationKind::Install))
        .await?;
    let remove = journey.purge(36).await?;
    let handoff = journey.program().join(HANDOFF_FILE);
    let sealed = fs::read(&handoff)?;
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&handoff)?;
    let error = journey
        .run(&remove, SetupMode::FinishInnoRemoval)
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("inno_program_cleanup_incomplete"));
    assert_eq!(fs::read(&handoff)?, sealed);
    assert!(journey.program().join("unins000.exe").is_file());
    assert!(journey.program().join("unins000.dat").is_file());
    assert_eq!(fs::read(&journey.request)?, canonical(&remove));
    let receipt = files::read_receipt(Path::new(&remove.locations.state), &remove.operation_id)?
        .context("settled native removal receipt")?;
    assert!(receipt.closed && receipt.failure.is_none());
    assert!(
        receipt
            .leftovers
            .iter()
            .any(|row| row.reason.contains("original wrapper handoff"))
    );
    drop(locked);

    // Even a reader that allows other readers can block Inno's eventual
    // deletion of its original EXE. Abort while the original pair is intact.
    let locked_exe = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(journey.program().join("unins000.exe"))?;
    let error = journey
        .run(&remove, SetupMode::FinishInnoRemoval)
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("could not open original wrapper file unins000.exe"));
    assert_eq!(fs::read(&handoff)?, sealed);
    assert_eq!(fs::read(&journey.request)?, canonical(&remove));
    drop(locked_exe);

    journey.run(&remove, SetupMode::FinishInnoRemoval).await?;
    assert!(!handoff.try_exists()?);
    assert!(!journey.program().join("service").try_exists()?);
    assert!(!journey.program().join("bin").try_exists()?);
    // If the wrapper has not yet run, retry verifies the pair using the
    // retained handoff. Once Inno removes it, absence is idempotent.
    journey.run(&remove, SetupMode::FinishInnoRemoval).await?;
    journey.remove_tracked_files()?;
    journey.run(&remove, SetupMode::FinishInnoRemoval).await?;
    journey.run(&remove, SetupMode::FinishInnoRemoval).await?;
    assert!(!journey.program().try_exists()?);
    Ok(())
}

#[tokio::test]
async fn inno_reinstall_accepts_an_absent_receipt_and_refuses_forged_receipts() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(51, OperationKind::Install))
        .await?;
    let remove = journey.purge(52).await?;
    journey.remove_tracked_files()?;
    journey.legacy_removal_folder(&remove)?;
    let install = journey.operation(53, OperationKind::Install);
    let receipt = Path::new(&remove.locations.state)
        .join("setup")
        .join(format!("{}.json", remove.operation_id));
    let original = fs::read(&receipt)?;
    let handoff = journey.program().join(HANDOFF_FILE);
    let sealed = fs::read(&handoff)?;
    let active = journey
        .fixture
        .pointer
        .with_file_name(transaction::ACTIVE_FILE);
    let settled = fs::read(&active)?;
    let archived = active
        .with_file_name("setup-history")
        .join(format!("{}.json", remove.operation_id));
    let original_receipt =
        SetupReceipt::decode(&original).map_err(|error| anyhow::anyhow!("{}", error.code()))?;
    let mut rekeyed = original_receipt.clone();
    rekeyed.operation_id = Incarnation::from_bytes([54; 16]);
    rekeyed.operation_sha256 = files::digest_bytes(b"other uninstall");
    let mut forged = original_receipt;
    forged
        .steps
        .retain(|step| step.phase != SetupPhase::DataPurged);

    for (bytes, reason) in [
        (
            b"{\"schema\"".to_vec(),
            "settled setup receipt is unreadable or malformed",
        ),
        (canonical(&rekeyed), "settled setup receipt does not match"),
        (canonical(&forged), "settled setup receipt does not match"),
    ] {
        write(&receipt, &bytes)?;
        for mode in [SetupMode::Plan, SetupMode::Prepare] {
            let error = journey.run(&install, mode).await.unwrap_err();
            let native = error.chain().nth(1).unwrap().to_string();
            assert!(
                native.contains(reason),
                "{mode:?} did not lead with receipt refusal: {native}"
            );
            assert!(!native.contains("No earlier AIRK installation was found"));
            assert_eq!(fs::read(&active)?, settled);
            assert!(!archived.try_exists()?);
            assert_eq!(fs::read(&handoff)?, sealed);
            assert!(journey.program().join("service").is_dir());
            assert!(journey.program().join("bin").is_dir());
        }
    }
    fs::remove_file(&receipt)?;
    journey.run(&install, SetupMode::Plan).await?;
    check_starting_state_plan(&journey.request, "continue", "")?;
    assert_eq!(fs::read(&active)?, settled);
    journey.run(&install, SetupMode::Prepare).await?;
    assert!(archived.is_file());
    Ok(())
}

#[tokio::test]
async fn login_consent_keeps_the_failure_diagnostic_and_published_owner() -> Result<()> {
    use airk_installer::service_manager::MacLoginState;

    let journey = ReinstallJourney::new()?;
    let mut operation = journey.operation(41, OperationKind::Install);
    operation.options.login_startup = true;
    PLATFORM.with_borrow(|platform| {
        platform
            .as_ref()
            .unwrap()
            .mac_login
            .set(Some(MacLoginState::RequiresApproval));
    });
    let Err(error) = journey.install(&operation).await else {
        panic!("the installer must fail while consent is missing");
    };
    assert_eq!(
        error.root_cause().to_string(),
        "login_startup_failed: Approve AIRK in System Settings Login Items, then resume the original setup"
    );
    let owner = transaction::Owner::observe(&journey.fixture.pointer)?.context("active owner")?;
    assert_eq!(owner.active.stage, Stage::PairPublished);
    let receipt = files::read_receipt(
        Path::new(&operation.locations.state),
        &operation.operation_id,
    )?
    .context("failed receipt missing")?;
    assert!(receipt.closed && receipt.reached(SetupPhase::Healthy));
    assert_eq!(
        receipt.failure.context("expected login failure")?.code,
        "login_startup_failed"
    );
    Ok(())
}

#[tokio::test]
async fn login_consent_resume_requires_completion_and_retries_registration() -> Result<()> {
    use airk_installer::service_manager::MacLoginState;

    let mut journey = ReinstallJourney::new()?;
    // The earlier installation below brings its own stand-ins.
    journey._scope = None;
    let fixture = &journey.fixture;
    let program = journey.program().to_owned();
    let original = old_install_with_failed_login(fixture, VERSION)?;
    let _scope = scoped_platform(
        fixture,
        program.join(&original.record.executables.airk.path),
    );
    let inventory = fs::read(program.join(INVENTORY_FILE))?;
    write(&journey.request.with_file_name(INVENTORY_FILE), &inventory)?;
    let owner = transaction::Owner::observe(&fixture.pointer)?.context("published owner")?;
    let operation = owner.active.operation;
    journey
        .run(
            &operation,
            SetupMode::RecoveryField(RecoveryField::CompletionRequired),
        )
        .await?;
    assert_eq!(
        fs::read_to_string(
            journey
                .request
                .with_file_name("recovery-completion-required.txt")
        )?
        .trim(),
        "true"
    );
    PLATFORM.with_borrow(|platform| {
        platform
            .as_ref()
            .unwrap()
            .mac_login
            .set(Some(MacLoginState::Enabled));
    });
    journey.run(&operation, SetupMode::Complete).await?;
    let state = Path::new(&operation.locations.state);
    let receipt = files::read_receipt(state, &operation.operation_id)?.context("resume receipt")?;
    assert!(receipt.closed && receipt.failure.is_none());
    assert!(receipt.reached(SetupPhase::LoginRegistered));
    let owner = transaction::Owner::observe(&journey.fixture.pointer)?.context("settled owner")?;
    assert_eq!(owner.active.stage, Stage::Settled);
    Ok(())
}

#[tokio::test]
async fn legacy_portable_setup_and_its_removal_journal_leave_the_extracted_copy_alone() -> Result<()>
{
    let journey = ReinstallJourney::new()?;
    let pointer = &journey.fixture.pointer;
    let legacy = journey.elsewhere(44, "old-portable");
    let program = &PathBuf::from(&legacy.locations.program);
    let mut record = journey.fixture.original.record.clone();
    record.version = "1.9.201".into();
    record.contracts.state = "airk-state/2".into();
    record.installed_by.installer = Installer::Portable;
    record.locations.clone_from(&legacy.locations);
    let (service, client) = record.signing.portable_executables();
    record.executables.airk.path = service.into();
    record.executables.airkctl.path = client.into();
    let inventory = package(
        program,
        &record,
        &record.version,
        b"old portable service",
        &[],
    )?;
    for executable in [
        &mut record.executables.airk,
        &mut record.executables.airkctl,
    ] {
        let (digest, size) = files::digest_file(&program.join(&executable.path))?;
        executable.sha256 = digest;
        executable.bytes = size;
    }
    for path in record.locations.retained_paths() {
        airk_ipc::endpoint::prepare_root(Path::new(path))?;
    }
    write(&program.join(RECORD_FILE), &canonical(&record))?;
    let mut original_pointer = journey.fixture.original.pointer.clone();
    original_pointer
        .program
        .clone_from(&record.locations.program);
    original_pointer.version.clone_from(&record.version);
    original_pointer.record_sha256 = files::digest_bytes(&canonical(&record));
    let pointer_bytes = canonical(&original_pointer);
    write(pointer, &pointer_bytes)?;
    let before = files::list_files(program)?
        .into_iter()
        .map(|file| Ok((program.join(&file), fs::read(program.join(file))?)))
        .collect::<Result<Vec<_>>>()?;

    let managed = journey.operation(45, OperationKind::Install);
    let mut removal = journey.operation(46, OperationKind::Uninstall);
    removal.requested_by = "airkctl".into();
    removal.options.login_startup = false;
    removal.options.start = false;
    removal.locations.clone_from(&record.locations);
    removal.payload_inventory_sha256 = files::digest_bytes(&inventory);
    for (operation, mode) in [
        (&managed, SetupMode::Plan),
        (&managed, SetupMode::Prepare),
        (&removal, SetupMode::Complete),
    ] {
        let error = journey.run(operation, mode).await.unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains("portable_registration_retired"),
            "{message}"
        );
        assert!(
            message.contains(&pointer.display().to_string()),
            "{message}"
        );
    }
    assert_eq!(fs::read(pointer)?, pointer_bytes);

    let installed = Installed {
        pointer: original_pointer,
        record,
    };
    let mut owner = transaction::Owner::admit(
        pointer,
        &removal,
        removal.created_unix_ms,
        Some(&installed),
        None,
        None,
        None,
    )?;
    owner.advance(Stage::Prepared)?;
    drop(owner);
    let active = pointer.with_file_name(transaction::ACTIVE_FILE);
    let active_bytes = fs::read(&active)?;
    for (operation, mode) in [
        (&removal, SetupMode::Complete),
        (
            &removal,
            SetupMode::RecoveryField(recovery::RecoveryField::CompletionRequired),
        ),
        (&managed, SetupMode::Prepare),
    ] {
        let error = journey.run(operation, mode).await.unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains("portable_registration_retired"),
            "{message}"
        );
        assert!(message.contains(&active.display().to_string()), "{message}");
    }
    assert_eq!(fs::read(&active)?, active_bytes);
    assert_eq!(fs::read(pointer)?, pointer_bytes);
    for (file, bytes) in &before {
        assert_eq!(&fs::read(file)?, bytes);
    }

    // Follow the two refusals' instructions with a private backup outside the
    // active authority. The legacy program and its original receipt stay put.
    let backup = program.with_file_name("registration-backup");
    airk_ipc::endpoint::prepare_root(&backup)?;
    fs::rename(&active, backup.join(transaction::ACTIVE_FILE))?;
    let refusal = journey.run(&managed, SetupMode::Prepare).await.unwrap_err();
    assert!(format!("{refusal:#}").contains(&pointer.display().to_string()));
    fs::rename(pointer, backup.join("current.json"))?;

    let mut retired = legacy;
    retired.requested_by = "airkctl-portable".into();
    retired.options.login_startup = false;
    retired.options.start = false;
    let refusal = journey
        .run(&retired, SetupMode::Complete)
        .await
        .unwrap_err();
    assert!(format!("{refusal:#}").contains("portable_registration_retired"));

    assert_eq!(
        journey
            .install(&managed)
            .await?
            .record
            .installed_by
            .installer,
        Installer::Inno
    );
    let managed_removal = journey.operation(47, OperationKind::Uninstall);
    journey.run(&managed_removal, SetupMode::Complete).await?;
    journey
        .run(&managed_removal, SetupMode::FinishInnoRemoval)
        .await?;
    assert!(!pointer.try_exists()?);
    for (file, bytes) in before {
        assert_eq!(fs::read(file)?, bytes);
    }
    assert_eq!(fs::read(backup.join("current.json"))?, pointer_bytes);
    assert_eq!(
        fs::read(backup.join(transaction::ACTIVE_FILE))?,
        active_bytes
    );
    Ok(())
}

#[tokio::test]
async fn installer_keep_then_installer_adopts() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    let installed = journey
        .install(&journey.operation(41, OperationKind::Install))
        .await?;
    let retained = seed_retained(&journey.fixture)?;
    let active_path = journey
        .fixture
        .pointer
        .with_file_name(transaction::ACTIVE_FILE);
    let keep = journey.operation(42, OperationKind::Uninstall);
    journey.run(&keep, SetupMode::Complete).await?;
    journey.run(&keep, SetupMode::FinishInnoRemoval).await?;
    journey.remove_tracked_files()?;
    assert!(
        !Path::new(&keep.locations.program)
            .join(RECORD_FILE)
            .try_exists()?
    );
    assert!(!journey.fixture.pointer.try_exists()?);
    retained.assert_preserved()?;
    let settled = fs::read(&active_path)?;

    let adopted = journey
        .install(&journey.operation(43, OperationKind::Install))
        .await?;
    assert_eq!(adopted.record.installed_by.installer, Installer::Inno);
    let active = transaction::read_active(&journey.fixture.pointer)?
        .context("adopted owner")?
        .0;
    assert_eq!(
        active.operation.operation_id,
        adopted.record.installed_by.operation_id
    );
    assert_eq!(active.stage, Stage::Settled);
    let archived = active_path
        .with_file_name("setup-history")
        .join(format!("{}.json", keep.operation_id));
    assert_eq!(fs::read(archived)?, settled);
    assert_ne!(adopted.record.install_id, installed.record.install_id);
    let receipt = files::read_receipt(
        Path::new(&adopted.record.locations.state),
        &adopted.record.installed_by.operation_id,
    )?
    .context("adopted setup receipt missing")?;
    assert!(receipt.closed && receipt.failure.is_none() && receipt.reached(SetupPhase::Healthy));
    assert!(!receipt.reached(SetupPhase::DataPurged));
    retained.assert_preserved()
}

async fn fresh_install_after_removal(keep_data: bool) -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(71, OperationKind::Install))
        .await?;
    let remove = if keep_data {
        drop(seed_retained(&journey.fixture)?);
        let remove = journey.operation(72, OperationKind::Uninstall);
        journey.run(&remove, SetupMode::Complete).await?;
        remove
    } else {
        journey.purge(72).await?
    };
    journey.run(&remove, SetupMode::FinishInnoRemoval).await?;
    journey.remove_tracked_files()?;

    let pointer = &journey.fixture.pointer;
    let active_path = pointer.with_file_name(transaction::ACTIVE_FILE);
    let settled = fs::read(&active_path)?;
    let archived = active_path
        .with_file_name("setup-history")
        .join(format!("{}.json", remove.operation_id));
    assert!(!pointer.try_exists()?);
    assert!(!archived.try_exists()?);

    // A retired record may outlive its disk or original receipt. A fresh
    // installation does not depend on the old receipt or reinterpret its data.
    if !keep_data {
        fs::remove_file(files_receipt_path(
            Path::new(&remove.locations.state),
            remove.operation_id,
        ))?;
    }
    let saved = [
        &remove.locations.data,
        &remove.locations.state,
        &remove.locations.cache,
        &remove.locations.logs,
    ]
    .map(PathBuf::from);
    let snapshot = |root: &Path| -> Result<_> {
        if !keep_data && root != saved[1].as_path() {
            ensure!(
                !root.try_exists()?,
                "purged folder remains: {}",
                root.display()
            );
            return Ok(None);
        }
        let (names, directories) = files::list_program(root)?;
        let mut contents = names
            .into_iter()
            .map(|name| Ok((name.clone(), fs::read(root.join(name))?)))
            .collect::<Result<Vec<_>>>()?;
        contents.sort();
        let identity = airk_process::directory::OpenedDirectory::open(root)?.identity()?;
        Ok(Some((identity, directories, contents)))
    };
    let before = saved
        .iter()
        .map(|root| snapshot(root))
        .collect::<Result<Vec<_>>>()?;

    let mut fresh = journey.operation(73, OperationKind::Install);
    let new_location = |path: &str, name: &str| {
        Path::new(path)
            .with_file_name(name)
            .to_str()
            .unwrap()
            .to_owned()
    };
    fresh.locations.program = new_location(&remove.locations.program, "fresh-program");
    fresh.locations.data = new_location(&remove.locations.data, "fresh-data");
    fresh.locations.state = new_location(&remove.locations.state, "fresh-state");
    fresh.locations.cache = new_location(&remove.locations.cache, "fresh-cache");
    fresh.locations.logs = new_location(&remove.locations.logs, "fresh-logs");

    journey.run(&fresh, SetupMode::Plan).await?;
    let plan: Value =
        serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
    assert_eq!(plan["location_problems"], json!([]));
    assert_eq!(plan["blockers"], json!([]));
    assert_eq!(fs::read(&active_path)?, settled);
    assert!(!archived.try_exists()?);

    if keep_data {
        // Stop after archiving, before admitting a placing owner. The retry
        // enters setup again after the previous lock and handles have dropped.
        let _lock = files::lock()?;
        let original = transaction::DetachedRemoval::find(pointer, &fresh)?
            .context("settled removal missing before the interruption")?;
        original.retain_for_admission(pointer)?;
        assert_eq!(fs::read(&archived)?, settled);
    }
    if keep_data {
        let mode = SetupMode::Prepare;
        let data = &remove.locations.data;
        let case_variant = data.to_ascii_uppercase();
        assert_ne!(&case_variant, data);
        let ancestor = Path::new(data)
            .parent()
            .context("kept data has no parent")?
            .display()
            .to_string();
        for path in [format!("{data}/child"), case_variant, ancestor] {
            let mut overlapping = fresh.clone();
            overlapping.locations.data = path.clone();
            let error = journey.run(&overlapping, mode).await.unwrap_err();
            assert!(
                format!("{error:#}").contains("overlaps the kept folder"),
                "{mode:?} allowed or misclassified {path}: {error:#}"
            );
            assert_eq!(fs::read(&active_path)?, settled);
            assert!(!pointer.try_exists()?);
        }
    }

    journey
        .run(
            &fresh,
            SetupMode::RecoveryField(recovery::RecoveryField::PlacementRequired),
        )
        .await?;
    let placement = fs::read_to_string(
        journey
            .request
            .with_file_name("recovery-placement-required.txt"),
    )?;
    assert_eq!(placement.trim(), "true");
    let installed = journey.install(&fresh).await?;
    assert_eq!(installed.record.locations, fresh.locations);
    assert_eq!(
        installed.record.installed_by.operation_id,
        fresh.operation_id
    );
    let receipt = files::read_receipt(Path::new(&fresh.locations.state), &fresh.operation_id)?
        .context("fresh setup receipt missing")?;
    assert!(receipt.closed && receipt.failure.is_none());
    if keep_data {
        for path in &saved {
            assert!(
                receipt
                    .leftovers
                    .iter()
                    .any(|item| item.item == path.to_str().unwrap() && !item.restarts_old_service)
            );
        }
    }
    assert_eq!(fs::read(archived)?, settled);
    let active: Value = serde_json::from_slice(&fs::read(active_path)?)?;
    assert_eq!(
        active["operation"]["operation_id"],
        json!(fresh.operation_id)
    );
    assert_eq!(active["stage"], "settled");
    for (root, expected) in saved.iter().zip(before) {
        assert_eq!(snapshot(root)?, expected, "changed {}", root.display());
    }
    Ok(())
}

#[tokio::test]
async fn inno_keep_archive_interruption_preserves_kept_roots_and_overlap_guards() -> Result<()> {
    fresh_install_after_removal(true).await
}

#[tokio::test]
async fn inno_reinstall_adopts_archived_keep_after_disposable_uninstall() -> Result<()> {
    let mut journey = ReinstallJourney::new()?;
    let original = journey
        .install(&journey.operation(80, OperationKind::Install))
        .await?;
    let retained = seed_retained(&journey.fixture)?;
    let keep = journey.operation(81, OperationKind::Uninstall);
    journey.run(&keep, SetupMode::Complete).await?;
    journey.run(&keep, SetupMode::FinishInnoRemoval).await?;
    journey.remove_tracked_files()?;

    let pointer = journey.fixture.pointer.clone();
    let active = pointer.with_file_name(transaction::ACTIVE_FILE);
    let history = pointer.with_file_name("setup-history");
    let original_removal = fs::read(&active)?;

    let mut case_variant = journey.operation(84, OperationKind::Install);
    for path in [
        &mut case_variant.locations.data,
        &mut case_variant.locations.state,
        &mut case_variant.locations.cache,
        &mut case_variant.locations.logs,
    ] {
        *path = path.to_uppercase();
    }
    assert_ne!(
        case_variant.locations.retained_paths(),
        keep.locations.retained_paths()
    );
    journey.run(&case_variant, SetupMode::Plan).await?;
    assert!(
        fs::read_to_string(journey.request.with_file_name("plan.txt"))?
            .contains("Setup will use the kept indexes")
    );

    let original_request = journey.request.clone();
    journey.use_wrapper("disposable")?;
    let disposable = journey.elsewhere(82, "disposable");
    journey.install(&disposable).await?;
    let archive = history.join(format!("{}.json", keep.operation_id));
    assert_eq!(fs::read(&archive)?, original_removal);
    retained.assert_preserved()?;

    let mut removal = journey.operation(83, OperationKind::Uninstall);
    removal.locations = disposable.locations;
    journey.run(&removal, SetupMode::Complete).await?;
    journey.finish_removal(&removal).await?;
    assert!(!pointer.try_exists()?);
    let disposable_removal = fs::read(&active)?;
    assert_ne!(disposable_removal, original_removal);

    journey.request = original_request;
    journey.run(&case_variant, SetupMode::Plan).await?;
    assert!(
        fs::read_to_string(journey.request.with_file_name("plan.txt"))?
            .contains("Setup will use the kept indexes")
    );

    let reinstall = journey.operation(84, OperationKind::Install);
    journey.run(&reinstall, SetupMode::Plan).await?;
    let plan: Value =
        serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
    assert_eq!(plan["location_problems"], json!([]));
    assert_eq!(plan["blockers"], json!([]));

    let mut older: ActiveSetup = serde_json::from_slice(&original_removal)?;
    older.operation.operation_id = Incarnation::from_bytes([79; 16]);
    older.operation_sha256 = files::digest_bytes(&canonical(&older.operation));
    let other_archive = history.join(format!("{}.json", older.operation.operation_id));
    write(&other_archive, &canonical(&older))?;
    let error = journey.run(&reinstall, SetupMode::Plan).await.unwrap_err();
    assert!(format!("{error:#}").contains("kept_data_ambiguous"));
    assert_eq!(fs::read(&active)?, disposable_removal);
    assert!(!pointer.try_exists()?);

    // An older matching archive needs no receipt when the newest proves custody.
    older.admitted_unix_ms -= 1;
    write(&other_archive, &canonical(&older))?;
    let recovery = SetupMode::RecoveryField(recovery::RecoveryField::PlacementRequired);
    let receipt = PathBuf::from(files_receipt_path(
        Path::new(&keep.locations.state),
        keep.operation_id,
    ));
    let receipt_bytes = fs::read(&receipt)?;
    fs::remove_file(&receipt)?;
    let error = journey.run(&reinstall, recovery).await.unwrap_err();
    assert!(format!("{error:#}").contains("settled setup receipt is missing"));
    write(&receipt, &receipt_bytes)?;
    journey.run(&reinstall, recovery).await?;
    assert_eq!(
        fs::read_to_string(
            journey
                .request
                .with_file_name("recovery-placement-required.txt")
        )?,
        "true"
    );

    let adopted = journey.install(&reinstall).await?;
    assert_eq!(adopted.record.locations, original.record.locations);
    assert_ne!(adopted.record.install_id, original.record.install_id);
    assert_eq!(fs::read(&archive)?, original_removal);
    assert_eq!(
        fs::read(history.join(format!("{}.json", removal.operation_id)))?,
        disposable_removal
    );
    retained.assert_preserved()
}

#[tokio::test]
async fn inno_delete_supersedes_an_archived_keep_after_adoption() -> Result<()> {
    let mut journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(90, OperationKind::Install))
        .await?;
    let keep = journey.operation(91, OperationKind::Uninstall);
    let canary = Path::new(&keep.locations.state).join("retained-workbench");
    write(&canary, b"data kept through adoption")?;
    journey.run(&keep, SetupMode::Complete).await?;
    journey.finish_removal(&keep).await?;

    let history = journey.fixture.pointer.with_file_name("setup-history");
    let active = journey
        .fixture
        .pointer
        .with_file_name(transaction::ACTIVE_FILE);
    let original_removal = fs::read(&active)?;
    let archived_keep = history.join(format!("{}.json", keep.operation_id));

    journey.use_wrapper("disposable-b")?;
    let disposable_b = journey.elsewhere(92, "disposable-b");
    journey.install(&disposable_b).await?;
    let mut remove_b = journey.operation(93, OperationKind::Uninstall);
    remove_b.locations = disposable_b.locations;
    journey.run(&remove_b, SetupMode::Complete).await?;
    journey.finish_removal(&remove_b).await?;
    assert_eq!(fs::read(&archived_keep)?, original_removal);

    journey.use_wrapper("adopted-a")?;
    journey
        .install(&journey.operation(94, OperationKind::Install))
        .await?;
    assert_eq!(fs::read(&canary)?, b"data kept through adoption");
    let delete_a = journey.purge(95).await?;
    journey.finish_removal(&delete_a).await?;
    assert!(!canary.try_exists()?);
    let deleted = fs::read(&active)?;

    let reinstall = journey.operation(98, OperationKind::Install);
    let plan = journey.run(&reinstall, SetupMode::Plan).await;
    let active_purge_plan = plan.and_then(|()| {
        fs::read_to_string(journey.request.with_file_name("plan.txt")).map_err(Into::into)
    });

    journey.use_wrapper("disposable-c")?;
    let disposable_c = journey.elsewhere(96, "disposable-c");
    journey.install(&disposable_c).await?;
    let mut remove_c = journey.operation(97, OperationKind::Uninstall);
    remove_c.locations = disposable_c.locations;
    journey.run(&remove_c, SetupMode::Complete).await?;
    journey.finish_removal(&remove_c).await?;
    assert_eq!(
        fs::read(history.join(format!("{}.json", delete_a.operation_id)))?,
        deleted
    );

    journey.use_wrapper("fresh-a")?;
    journey.run(&reinstall, SetupMode::Plan).await?;
    let plan: Value =
        serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
    assert_eq!(plan["location_problems"], json!([]));
    assert_eq!(plan["blockers"], json!([]));
    const ADOPTION: &str = "Setup will use the kept indexes";
    assert!(!fs::read_to_string(journey.request.with_file_name("plan.txt"))?.contains(ADOPTION));
    assert!(!active_purge_plan?.contains(ADOPTION));
    journey.install(&reinstall).await?;
    assert_eq!(fs::read(&archived_keep)?, original_removal);
    Ok(())
}

#[tokio::test]
async fn fresh_inno_install_does_not_require_a_retired_purge_receipt() -> Result<()> {
    fresh_install_after_removal(false).await
}

#[tokio::test]
async fn kept_unreadable_service_format_refuses_both_setup_paths_without_effects() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(41, OperationKind::Install))
        .await?;
    let _retained = seed_retained(&journey.fixture)?;
    let keep = journey.operation(42, OperationKind::Uninstall);
    journey.run(&keep, SetupMode::Complete).await?;
    journey.run(&keep, SetupMode::FinishInnoRemoval).await?;
    journey.remove_tracked_files()?;
    let active = journey
        .fixture
        .pointer
        .with_file_name(transaction::ACTIVE_FILE);
    let settled = fs::read(&active)?;
    let registry = Path::new(&keep.locations.state).join("service-1.4.sqlite3");
    let corrupt = b"unknown service registry format";
    write(&registry, corrupt)?;
    for mode in [SetupMode::Plan, SetupMode::Prepare] {
        let install = journey.operation(43, OperationKind::Install);
        let error = journey.run(&install, mode).await.unwrap_err();
        let text = format!("{error:#}");
        assert!(
            text.contains(
                "kept_data_format_unsupported: cannot read the retained AIRK settings database"
            ) && text.contains(&display_path(&registry))
                && text.contains(&display_path(Path::new(&keep.locations.state)))
                && text.contains("Cause: "),
            "{mode:?}: {text}"
        );
        if mode == SetupMode::Plan {
            assert!(
                text.contains("Nothing was changed."),
                "Plan review must keep 'Nothing was changed.': {text}"
            );
        } else {
            assert!(
                !text.contains("Nothing was changed."),
                "Prepare refusal must omit 'Nothing was changed.': {text}"
            );
        }
    }
    assert_eq!(fs::read(active)?, settled);
    assert_eq!(fs::read(registry)?, corrupt);
    assert!(!journey.fixture.pointer.try_exists()?);
    Ok(())
}

async fn assert_adoption_refused(journey: &ReinstallJourney, reason: &str) -> Result<()> {
    let inventory = journey.request.with_file_name(INVENTORY_FILE);
    write(&inventory, &journey.payload)?;
    let inno_image = journey
        .request
        .parent()
        .unwrap()
        .join(&journey.fixture.original.record.executables.airk.path);
    PLATFORM.with_borrow(|p| p.as_ref().unwrap().image.replace(inno_image));
    let install = journey.operation(67, OperationKind::Install);
    let error = journey.run(&install, SetupMode::Prepare).await.unwrap_err();
    assert!(format!("{error:#}").contains(reason), "{error:#}");
    assert!(!journey.fixture.pointer.try_exists()?);
    Ok(())
}

#[tokio::test]
async fn copied_index_folders_require_matching_settled_receipts_and_root_identity() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(61, OperationKind::Install))
        .await?;
    drop(seed_retained(&journey.fixture)?);
    let keep = journey.operation(62, OperationKind::Uninstall);
    journey.run(&keep, SetupMode::Complete).await?;
    journey.run(&keep, SetupMode::FinishInnoRemoval).await?;
    journey.remove_tracked_files()?;

    let data = Path::new(&keep.locations.data);
    let original = data.with_file_name("original-data");
    fs::rename(data, &original)?;
    airk_ipc::endpoint::prepare_root(data)?;
    let mut copied = Vec::new();
    for relative in files::list_files(&original)? {
        let bytes = fs::read(original.join(&relative))?;
        let file = data.join(relative);
        airk_ipc::endpoint::prepare_root(file.parent().context("copied index parent")?)?;
        write(&file, &bytes)?;
        copied.push((file, bytes));
    }
    assert!(
        copied
            .iter()
            .any(|(file, _)| file.ends_with(airk_store::index::DATABASE_FILE))
    );

    let active = journey
        .fixture
        .pointer
        .with_file_name(transaction::ACTIVE_FILE);
    let receipt = PathBuf::from(files_receipt_path(
        Path::new(&keep.locations.state),
        keep.operation_id,
    ));
    let active_bytes = fs::read(&active)?;
    let receipt_bytes = fs::read(&receipt)?;
    fs::remove_file(&active)?;
    fs::remove_file(&receipt)?;
    assert_adoption_refused(&journey, "location_refused: data location").await?;
    assert!(!active.try_exists()? && !receipt.try_exists()?);

    write(&active, &active_bytes)?;
    write(&receipt, &receipt_bytes)?;
    assert_adoption_refused(
        &journey,
        "retired_installation_unverified: the original uninstall locations or custody",
    )
    .await?;
    assert_eq!(fs::read(&active)?, active_bytes);
    assert_eq!(fs::read(&receipt)?, receipt_bytes);
    for (file, bytes) in copied {
        assert_eq!(fs::read(file)?, bytes);
    }
    Ok(())
}

#[tokio::test]
async fn a_settled_inno_receipt_with_payload_left_over_refuses_adoption() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(61, OperationKind::Install))
        .await?;
    let retained = seed_retained(&journey.fixture)?;
    let keep = journey.operation(62, OperationKind::Uninstall);
    journey.run(&keep, SetupMode::Complete).await?;
    // The native receipt closes before the Inno program cleanup. An absent
    // EXE/DAT pair alone cannot prove that cleanup completed.
    fs::remove_file(journey.program().join("unins000.exe"))?;
    fs::remove_file(journey.program().join("unins000.dat"))?;
    let image = journey
        .program()
        .join(&journey.fixture.original.record.executables.airk.path);
    let bytes = fs::read(&image)?;
    assert_adoption_refused(&journey, "kept_program_cleanup_incomplete").await?;
    assert_eq!(fs::read(image)?, bytes);
    retained.assert_preserved()
}

// Run the wrapper's first file replacement in a child and exit before it can
// place the second file or call native completion. Its only input is the
// already-admitted fixture journal and the original retained package.
fn interrupted_wrapper(root: &Path) -> Result<()> {
    let root = root.canonicalize()?;
    let scratch = std::env::temp_dir().canonicalize()?;
    ensure!(
        root.file_name()
            .is_some_and(|name| name == "private-installation")
            && root.parent().and_then(Path::parent) == Some(scratch.as_path()),
        "interrupted wrapper must use an isolated temporary installation"
    );
    let pointer = root.join("install-pointer/current.json");
    let owner = transaction::Owner::observe(&pointer)?.context("prepared owner missing")?;
    assert_eq!(owner.active.stage, Stage::Prepared);
    let published = owner.candidate()?;
    let program = Path::new(&published.record.locations.program);
    ensure!(
        program.canonicalize()? == root.join("program"),
        "fixture program differs"
    );
    let image = &published.record.executables.airk;
    let bytes = files::read_bounded(&root.join("wrapper").join(&image.path), 128, true)?;
    assert_eq!(files::digest_bytes(&bytes), image.sha256);
    write(&program.join(&image.path), &bytes)?;
    std::process::exit(INTERRUPTED);
}

#[tokio::test]
async fn partial_same_location_upgrade_resumes_original_operation() -> Result<()> {
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        return interrupted_wrapper(Path::new(&root));
    }
    let old_notice = "notices/dependencies/previous-runtime/support/LICENSE-old.txt";
    let shared_notice = "notices/dependencies/previous-runtime/core/LICENSE.txt";
    let journey = Journey::new(
        "1.8.216",
        OperationKind::Upgrade,
        &[
            (old_notice, b"original notice"),
            (shared_notice, b"shared notice"),
        ],
        &[(shared_notice, b"shared notice")],
    )?;
    journey.prepare("upgrade").await?;
    let test = module_path!()
        .split_once("::")
        .context("test module path")?
        .1;
    let status = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            &format!("{test}::partial_same_location_upgrade_resumes_original_operation"),
        ])
        .env(
            CHILD_ROOT,
            journey.fixture.pointer.parent().unwrap().parent().unwrap(),
        )
        .status()?;
    assert_eq!(status.code(), Some(INTERRUPTED));
    let program = Path::new(&journey.operation.locations.program);
    assert_eq!(
        fs::read(program.join(&journey.original.record.executables.airk.path))?,
        format!("replacement service {VERSION}").as_bytes()
    );
    assert_eq!(
        fs::read(program.join(&journey.original.record.executables.airkctl.path))?,
        b"airk 1.8.216\n"
    );
    assert_eq!(
        files::read_installation()?.unwrap().pointer,
        journey.original.pointer
    );
    assert!(start_gate(Path::new(&journey.operation.locations.state)).is_err());
    journey.retained.assert_preserved()?;

    for field in [
        RecoveryField::PlacementRequired,
        RecoveryField::CompletionRequired,
    ] {
        journey.run(SetupMode::RecoveryField(field)).await?;
        let projection = journey
            .request
            .with_file_name(format!("recovery-{}.txt", field.name()));
        assert_eq!(fs::read(projection)?, b"true");
    }
    assert_eq!(fs::read(program.join(old_notice))?, b"original notice");
    journey.run(SetupMode::Prepare).await?;
    journey.finish().await?;
    assert!(!program.join(old_notice).try_exists()?);
    assert_eq!(fs::read(program.join(shared_notice))?, b"shared notice");
    Ok(())
}

#[tokio::test]
async fn unix_plan_points_to_the_expired_prepared_package_without_its_download() -> Result<()> {
    check_retained_unix_plan(true).await
}

#[tokio::test(flavor = "current_thread")]
async fn unix_prepare_retains_exact_verified_stage_before_drain() -> Result<()> {
    let mut fixture = fixture(false)?;
    fixture.operation.requested_by = "install-sh".into();
    let original = seed_installed(&fixture, VERSION, &[])?;
    let package_dir = fixture.pointer.with_file_name("candidate-stage");
    let (operation, request) = stage_candidate(
        &fixture,
        &original.record,
        &package_dir,
        VERSION,
        fixture.operation.operation_id,
        OperationKind::Repair,
        &[],
    )?;
    let _scope = scoped_platform(
        &fixture,
        package_dir.join(&original.record.executables.airk.path),
    );
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().host.set(Host::Linux));
    let stage = Path::new(&original.record.locations.program)
        .join(format!(".airk-replacement-{}", operation.operation_id));
    // Simulate an interrupted attempt with a different operation ID and an
    // incomplete copy of a documented private payload file.
    let mut interrupted = operation.clone();
    interrupted.operation_id = Incarnation::from_bytes([0x72; 16]);
    let partial = stage.with_file_name(format!(
        ".airk-replacement-{}.partial",
        interrupted.operation_id
    ));
    airk_ipc::endpoint::prepare_root(&partial.join("payload/service"))
        .context("prepare the interrupted operation's private payload directory")?;
    write(
        &partial.join("operation-request.json"),
        &canonical(&interrupted),
    )
    .context("write the interrupted operation's request")?;
    write(
        &partial.join(INVENTORY_FILE),
        &fs::read(package_dir.join(INVENTORY_FILE))?,
    )?;
    write(&partial.join("payload/service/airksvc.exe"), b"replac")?;
    let unverified = stage.with_file_name(".airk-replacement-foreign.partial");
    airk_ipc::endpoint::prepare_root(&unverified)?;
    write(&unverified.join("keep.txt"), b"keep this file")?;

    let active = fixture.pointer.with_file_name("active-setup.json");
    let original_active = fs::read(&active)?;
    let original_pointer = fs::read(&fixture.pointer)?;
    let program = Path::new(&original.record.locations.program);
    let original_record = fs::read(program.join(RECORD_FILE))?;
    let extra = package_dir.join("unlisted-package-file");
    write(&extra, b"invalid source roster")?;
    let error = run_unix_request(request.clone(), SetupMode::Prepare)
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("verified installer payload is unavailable")
    );
    assert!(!partial.exists());
    assert!(!stage.exists());
    assert_eq!(fs::read(unverified.join("keep.txt"))?, b"keep this file");
    assert_eq!(fs::read(&active)?, original_active);
    assert_eq!(fs::read(&fixture.pointer)?, original_pointer);
    assert_eq!(fs::read(program.join(RECORD_FILE))?, original_record);
    assert_eq!(
        fs::read(program.join("service/airksvc.exe"))?,
        b"original service"
    );
    // The published 1.9.0 gate's settled-owner branch checks this same record,
    // receipt and pair and permits normal startup once the installer lock exits.
    let old: serde_json::Value = serde_json::from_slice(&original_active)?;
    assert_eq!(old["stage"], "settled");
    assert!(start_gate(Path::new(&original.record.locations.state))?.is_some());

    fs::remove_file(extra)?;
    run_unix_request(request, SetupMode::Prepare).await?;

    let retained = files::read_bounded(
        &stage.join("operation-request.json"),
        airk_core::install_record::MAX_SETUP_OPERATION_BYTES,
        true,
    )?;
    assert_eq!(retained, canonical(&operation));
    let raw = fs::read(stage.join("payload-inventory.json"))?;
    assert_eq!(
        files::digest_bytes(&raw),
        operation.payload_inventory_sha256
    );
    for relative in ["service/airksvc.exe", "bin/airk.exe"] {
        assert!(stage.join("payload").join(relative).is_file());
    }
    let candidate = stage.join("payload/service/airksvc.exe");
    fs::remove_file(package_dir.join("service/airksvc.exe"))?;
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().image.replace(candidate));
    run_unix_request(stage.join("operation-request.json"), SetupMode::Prepare).await?;
    assert_eq!(fs::read(stage.join("operation-request.json"))?, retained);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn unix_complete_publishes_the_exact_prepared_stage() -> Result<()> {
    let mut fixture = fixture(false)?;
    fixture.operation.requested_by = "install-sh".into();
    let original = seed_installed(&fixture, VERSION, &[])?;
    let package_dir = fixture.pointer.with_file_name("candidate-complete");
    let (operation, request) = stage_candidate(
        &fixture,
        &original.record,
        &package_dir,
        VERSION,
        fixture.operation.operation_id,
        OperationKind::Repair,
        &[],
    )?;
    let executable = &original.record.executables.airk.path;
    let original_image = package_dir.join(executable);
    let _scope = scoped_platform(&fixture, original_image.clone());
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().host.set(Host::Linux));
    run_unix_request(request, SetupMode::Prepare).await?;

    let program = Path::new(&original.record.locations.program);
    let stage = program.join(format!(".airk-replacement-{}", operation.operation_id));
    let stage_image = stage.join("payload").join(executable);
    fs::remove_file(original_image)?;
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().image.replace(stage_image));
    run_unix_request(stage.join("operation-request.json"), SetupMode::Complete).await?;

    assert_eq!(
        fs::read(program.join(executable))?,
        format!("replacement service {VERSION}").as_bytes()
    );
    let installed = files::read_installation()?.context("replacement installation missing")?;
    assert_eq!(installed.record.install_id, original.record.install_id);
    assert_eq!(installed.record.version, VERSION);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn fresh_unix_prepare_requires_the_inherited_wrapper_lease() -> Result<()> {
    let mut fixture = fixture(true)?;
    fixture.operation.requested_by = "install-sh".into();
    let wrapper = fixture.pointer.with_file_name("trim-unix-fresh");
    let (operation, request) = stage_candidate(
        &fixture,
        &fixture.original.record,
        &wrapper,
        "1.9.202",
        fixture.operation.operation_id,
        OperationKind::Install,
        &[],
    )?;
    let image = wrapper.join(&fixture.original.record.executables.airk.path);
    let _scope = scoped_platform(&fixture, image);
    PLATFORM.with_borrow(|p| p.as_ref().unwrap().host.set(Host::Linux));
    let base = wrapper.with_file_name("unused-storage-base");
    let failure = run_with_placement(
        SetupRequest {
            operation: request,
            mode: SetupMode::Prepare,
            wrapper_script: None,
            wrapper_silent: true,
            confirm_settings_reset: false,
            cli_alias: None,
            cli_alias_search_path: None,
            managed_placement: None,
            wait_until: None,
        },
        clock,
        Some(ManagedPlacement::Initial(ReviewedPlacement {
            transition: Transition::Fresh,
            prior_digest: None,
            bases: std::array::from_fn(|_| Some(base.clone())),
            unchosen: [false; 4],
            operation_digest: Some(files::digest_bytes(&canonical(&operation))),
        })),
        true,
    )
    .await
    .expect_err("a review tuple does not replace the inherited wrapper lease");
    assert!(
        failure
            .to_string()
            .contains("fresh Unix placement requires the original installer wrapper lease")
    );
    assert!(!fixture.pointer.exists());
    assert!(!base.exists());
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn unix_replacement_stages_and_resumes_without_reading_the_old_store() -> Result<()> {
    for source in [SOURCE_1915, SOURCE_201] {
        replace_unix_source(source).await?;
    }
    Ok(())
}

async fn replace_unix_source(source: Source) -> Result<()> {
    let mut fixture = fixture(false)?;
    fixture.operation.requested_by = "install-sh".into();
    let base = Path::new(&fixture.operation.locations.program).with_file_name("trim-linux-base");
    let original = seed_source(&mut fixture, source, &base)?;
    let program = Path::new(&original.record.locations.program);
    let executable = &original.record.executables.airk.path;
    let wrapper = fixture.pointer.with_file_name("trim-unix");
    let (mut operation, request) = stage_candidate(
        &fixture,
        &original.record,
        &wrapper,
        "1.9.202",
        Incarnation::from_bytes([0x6f; 16]),
        OperationKind::Upgrade,
        &[],
    )?;
    let _scope = scoped_platform(&fixture, wrapper.join(executable));
    PLATFORM.with_borrow(|p| {
        let platform = p.as_ref().unwrap();
        platform.host.set(Host::Linux);
        platform.version.set("1.9.202");
    });

    let old_database = Path::new(&original.record.locations.state).join("service-1.4.sqlite3");
    write(&old_database, b"old database must stay unopened")?;
    let namespace = base
        .join("trim")
        .join(original.record.install_id.to_string())
        .join("state-3");
    let expected = storage(&original.record.locations.program, &namespace);
    let inventory = files::read_inventory(
        &wrapper.join(INVENTORY_FILE),
        operation.payload_inventory_sha256,
    )?;
    let installed = files::read_installation()?.context("original Linux install missing")?;
    operation.locations.program = display_path(&program.with_file_name("default-program-probe"));
    let choices = || std::array::from_fn(|_| Some(base.clone()));
    let projected = in_place::placement(
        Host::Linux,
        &operation,
        &inventory,
        Some(&installed),
        None,
        in_place::ReviewBases {
            given: choices(),
            unchosen: [false; 4],
        },
        false,
        clock(),
    )?;
    assert_eq!(projected.locations, expected);
    assert_eq!(projected.kind, OperationKind::Upgrade);
    let competing = in_place::placement(
        Host::Linux,
        &operation,
        &inventory,
        Some(&installed),
        None,
        in_place::ReviewBases {
            given: choices(),
            unchosen: [false; 4],
        },
        true,
        clock(),
    );
    assert_eq!(
        competing
            .err()
            .context("explicit program path should refuse")?
            .to_string()
            .split(':')
            .next(),
        Some("in_place_program_mismatch")
    );

    operation.locations = expected.clone();
    write(&request, &canonical(&operation))?;
    run_unix_request(request, SetupMode::Prepare).await?;
    let stage = program.join(format!(".airk-replacement-{}", operation.operation_id));
    let staged_image = stage.join("payload").join(executable);
    assert_eq!(fs::read(program.join(executable))?, b"original service");
    assert_eq!(
        fs::read(stage.join("operation-request.json"))?,
        canonical(&operation)
    );
    PLATFORM.with_borrow(|p| p.as_ref().unwrap().image.replace(staged_image));
    run_unix_request(stage.join("operation-request.json"), SetupMode::Complete).await?;

    let result = files::read_installation()?.context("Trim installation missing")?;
    assert_eq!(result.record.install_id, original.record.install_id);
    assert_eq!(result.record.locations, expected);
    assert_eq!(result.record.contracts.state, "airk-state/3");
    assert_eq!(fs::read(old_database)?, b"old database must stay unopened");
    Ok(())
}

async fn run_unix_request(operation: PathBuf, mode: SetupMode) -> Result<()> {
    run_with(
        SetupRequest {
            operation,
            mode,
            wrapper_script: None,
            wrapper_silent: true,
            confirm_settings_reset: false,
            cli_alias: None,
            cli_alias_search_path: None,
            managed_placement: None,
            wait_until: None,
        },
        clock,
    )
    .await
}

#[tokio::test(flavor = "current_thread")]
async fn unix_replacement_preserves_enabled_and_disabled_login_registrations() -> Result<()> {
    for registered in [false, true] {
        let mut fixture = fixture(false)?;
        fixture.operation.requested_by = "install-sh".into();
        let original = seed_installed(&fixture, VERSION, &[])?;
        let package_dir = fixture.pointer.with_file_name("candidate-login");
        let (operation, request) = stage_candidate(
            &fixture,
            &original.record,
            &package_dir,
            VERSION,
            fixture.operation.operation_id,
            OperationKind::Repair,
            &[],
        )?;
        assert!(!operation.options.login_startup);
        let executable = &original.record.executables.airk.path;
        let _scope = scoped_platform(&fixture, package_dir.join(executable));
        PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().host.set(Host::Linux));
        let control = Path::new(&original.record.locations.state);
        let before = login_target(control)?.context("original login target missing")?;
        PLATFORM.with_borrow(|platform| {
            platform
                .as_ref()
                .unwrap()
                .login_registration
                .replace(Some((before.command(), registered)));
        });
        assert_eq!(login_registered(&before)?, registered);

        run_unix_request(request, SetupMode::Prepare).await?;
        let stage = Path::new(&original.record.locations.program)
            .join(unix_replacement::stage_name(&operation));
        PLATFORM.with_borrow(|platform| {
            platform
                .as_ref()
                .unwrap()
                .image
                .replace(stage.join("payload").join(executable))
        });
        run_unix_request(stage.join("operation-request.json"), SetupMode::Complete).await?;

        let after = login_target(control)?.context("replacement login target missing")?;
        assert_eq!(after.install_id, original.record.install_id);
        assert_eq!(after.airk, before.airk);
        assert_eq!(after.state, before.state);
        assert_eq!(after.command(), before.command());
        assert_eq!(login_registered(&after)?, registered);
        let receipt = files::read_receipt(control, &operation.operation_id)?
            .context("replacement receipt missing")?;
        assert!(
            receipt
                .steps
                .iter()
                .all(|step| step.phase != SetupPhase::LoginRegistered)
        );
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn unix_direct_complete_refuses_wrapper_lock_contention() -> Result<()> {
    let mut fixture = fixture(false)?;
    fixture.operation.requested_by = "install-sh".into();
    let original = seed_installed(&fixture, VERSION, &[])?;
    let package_dir = fixture.pointer.with_file_name("locked-complete-package");
    let (operation, request) = stage_candidate(
        &fixture,
        &original.record,
        &package_dir,
        VERSION,
        fixture.operation.operation_id,
        OperationKind::Repair,
        &[],
    )?;
    let executable = &original.record.executables.airk.path;
    let image = package_dir.join(executable);
    let _scope = scoped_platform(&fixture, image);
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().host.set(Host::Linux));
    run_unix_request(request, SetupMode::Prepare).await?;

    let held = super::wrapper_lease::acquire(files::contention_deadline())?;
    let program = Path::new(&original.record.locations.program);
    let stage = program.join(format!(".airk-replacement-{}", operation.operation_id));
    let refusal = run_unix_request(stage.join("operation-request.json"), SetupMode::Complete)
        .await
        .expect_err("direct Complete must wait behind the outer wrapper lock")
        .to_string();
    drop(held);
    assert!(
        refusal.contains("another outer installer owns placement/finalization"),
        "{refusal}"
    );
    assert_eq!(fs::read(program.join(executable))?, b"original service");
    let installed = files::read_installation()?.context("original installation missing")?;
    assert_eq!(installed.record, original.record);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn unix_direct_complete_refuses_an_unbound_image() -> Result<()> {
    let mut fixture = fixture(false)?;
    fixture.operation.requested_by = "install-sh".into();
    let original = seed_installed(&fixture, VERSION, &[])?;
    let package_dir = fixture.pointer.with_file_name("wrong-image-package");
    let (operation, request) = stage_candidate(
        &fixture,
        &original.record,
        &package_dir,
        VERSION,
        fixture.operation.operation_id,
        OperationKind::Repair,
        &[],
    )?;
    let executable = &original.record.executables.airk.path;
    let source = package_dir.join(executable);
    let _scope = scoped_platform(&fixture, source);
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().host.set(Host::Linux));
    run_unix_request(request, SetupMode::Prepare).await?;

    let program = Path::new(&original.record.locations.program);
    let stage = program.join(format!(".airk-replacement-{}", operation.operation_id));
    let wrong = package_dir.join("unbound-service.exe");
    write(&wrong, b"replacement service 1.9.0")?;
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().image.replace(wrong));
    let refusal = run_unix_request(stage.join("operation-request.json"), SetupMode::Complete)
        .await
        .expect_err("the exact request cannot authorize an unbound executable");
    assert!(format!("{refusal:#}").contains("role_admission_refused"));
    assert_eq!(fs::read(program.join(executable))?, b"original service");
    let installed = files::read_installation()?.context("original installation missing")?;
    assert_eq!(installed.record, original.record);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn unix_failed_start_keeps_the_new_installation_and_retries_the_exact_stage() -> Result<()> {
    let mut fixture = fixture(false)?;
    fixture.operation.requested_by = "install-sh".into();
    let retained = seed_retained(&fixture)?;
    let original = seed_installed(&fixture, "1.9.0", &[])?;
    let package_dir = fixture.pointer.with_file_name("failed-start-package");
    let (operation, request) = stage_candidate(
        &fixture,
        &original.record,
        &package_dir,
        "1.9.1",
        fixture.operation.operation_id,
        OperationKind::Upgrade,
        &[],
    )?;
    let executable = &original.record.executables.airk.path;
    let _scope = scoped_platform(&fixture, package_dir.join(executable));
    PLATFORM.with_borrow(|selected| {
        let selected = selected.as_ref().unwrap();
        selected.host.set(Host::Linux);
        selected.version.set("1.9.1");
        selected.refuse_start.set(true);
    });
    let unfinished =
        |request: &Path| super::unix_replacement::unfinished_notice(request, Host::Linux);
    assert_eq!(
        unfinished(&request),
        None,
        "nothing is admitted before Prepare"
    );
    run_unix_request(request.clone(), SetupMode::Prepare).await?;
    let state = Path::new(&original.record.locations.state);
    let refusal = start_gate(state)
        .err()
        .context("an unfinished upgrade owns the installation")?
        .to_string();
    assert_eq!(
        refusal,
        format!(
            "installation_in_progress: setup {} owns placement. An AIRK upgrade is not finished. If the installer is still running, wait for it to finish. Otherwise run the same installer again and follow the command it prints.",
            operation.operation_id
        )
    );
    let notice = unfinished(&request).context("a failed request names its recovery command")?;
    assert!(
        notice.starts_with("AIRK cannot start again until setup is finished. To finish it, run:\n")
            && notice.contains("__airk_role setup --operation"),
        "{notice}"
    );
    // The detached service has no terminal, so the client reads the same words.
    let explained = airk_ipc::install_reader::start_refusal(&fixture.pointer, Some(state));
    assert_eq!(explained.as_deref(), Some(refusal.as_str()));
    let elsewhere = fixture.pointer.with_file_name("another-state");
    assert_eq!(
        airk_ipc::install_reader::start_refusal(&fixture.pointer, Some(&elsewhere)),
        None
    );
    let program = Path::new(&original.record.locations.program);
    let stage = program.join(format!(".airk-replacement-{}", operation.operation_id));
    let stage_image = stage.join("payload").join(executable);
    PLATFORM.with_borrow(|selected| selected.as_ref().unwrap().image.replace(stage_image));
    let stage_request = stage.join("operation-request.json");
    let failure = run_unix_request(stage_request.clone(), SetupMode::Complete)
        .await
        .expect_err("the first start was refused by the fixture");
    assert!(format!("{failure:#}").contains("fixture candidate failed to start"));
    let installed = files::read_installation()?.context("candidate was rolled back")?;
    assert_eq!(installed.record.install_id, original.record.install_id);
    assert_eq!(installed.record.version, "1.9.1");
    assert_eq!(
        fs::read(program.join(executable))?,
        b"replacement service 1.9.1"
    );
    assert!(stage_request.is_file());
    retained.assert_preserved()?;

    PLATFORM.with_borrow(|selected| selected.as_ref().unwrap().refuse_start.set(false));
    run_unix_request(stage_request, SetupMode::Complete).await?;
    assert_eq!(
        airk_ipc::install_reader::start_refusal(&fixture.pointer, Some(state)),
        None
    );
    let receipt = files::read_receipt(
        Path::new(&operation.locations.state),
        &operation.operation_id,
    )?
    .context("the exact retry's receipt is missing")?;
    assert!(receipt.closed && receipt.failure.is_none());
    assert!(receipt.reached(SetupPhase::Healthy));
    assert!(!stage.exists());
    retained.assert_preserved()?;
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn unix_mixed_placement_refuses_a_foreign_destination_and_keeps_unlisted_files() -> Result<()>
{
    let mut fixture = fixture(false)?;
    fixture.operation.requested_by = "install-sh".into();
    let original = seed_installed(
        &fixture,
        "1.9.0",
        &[
            ("notices/edited.txt", b"old notice"),
            ("notices/obsolete/once.txt", b"retired notice"),
        ],
    )?;
    let package_dir = fixture.pointer.with_file_name("mixed-placement");
    let (operation, request) = stage_candidate(
        &fixture,
        &original.record,
        &package_dir,
        "1.9.1",
        fixture.operation.operation_id,
        OperationKind::Upgrade,
        &[("notices/new.txt", b"replacement notice")],
    )?;
    let service = &original.record.executables.airk.path;
    let client = &original.record.executables.airkctl.path;
    let _scope = scoped_platform(&fixture, package_dir.join(service));
    PLATFORM.with_borrow(|selected| {
        let selected = selected.as_ref().unwrap();
        selected.host.set(Host::Linux);
        selected.version.set("1.9.1");
    });
    run_unix_request(request, SetupMode::Prepare).await?;
    let program = Path::new(&original.record.locations.program);
    let stage = program.join(format!(".airk-replacement-{}", operation.operation_id));
    let image = stage.join("payload").join(service);
    PLATFORM.with_borrow(|selected| selected.as_ref().unwrap().image.replace(image));
    let stage_request = stage.join("operation-request.json");

    write(
        &program.join(client),
        b"airk 1.9.1
",
    )?;
    write(&program.join("notices/edited.txt"), b"local edits")?;
    write(&program.join("notices/new.txt"), b"foreign destination")?;
    write(&program.join("local-file.txt"), b"other local content")?;
    let refused = run_unix_request(stage_request.clone(), SetupMode::Complete)
        .await
        .expect_err("the upgrade cannot replace the foreign notice");
    assert!(format!("{refused:#}").contains("notices/new.txt"));
    assert_eq!(fs::read(program.join(service))?, b"original service");
    assert_eq!(
        fs::read(program.join("notices/new.txt"))?,
        b"foreign destination"
    );
    fs::rename(
        program.join("notices/new.txt"),
        fixture.pointer.with_file_name("saved-notice"),
    )?;

    run_unix_request(stage_request, SetupMode::Complete).await?;
    assert_eq!(
        fs::read(program.join(service))?,
        b"replacement service 1.9.1"
    );
    assert_eq!(
        fs::read(program.join(client))?,
        b"airk 1.9.1
"
    );
    assert_eq!(
        fs::read(program.join("notices/edited.txt"))?,
        b"local edits"
    );
    assert_eq!(
        fs::read(program.join("local-file.txt"))?,
        b"other local content"
    );
    assert_eq!(
        fs::read(program.join("notices/new.txt"))?,
        b"replacement notice"
    );
    assert!(!program.join("notices/obsolete/once.txt").exists());
    assert!(program.join("notices/obsolete").is_dir());
    let receipt = files::read_receipt(
        Path::new(&operation.locations.state),
        &operation.operation_id,
    )?
    .context("completed replacement receipt missing")?;
    assert!(
        receipt
            .leftovers
            .iter()
            .any(|item| Path::new(&item.item) == program.join("local-file.txt"))
    );
    assert!(
        receipt
            .leftovers
            .iter()
            .any(|item| Path::new(&item.item) == program.join("notices/edited.txt"))
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn unix_same_package_plan_can_recover_a_missing_stage() -> Result<()> {
    let mut fixture = fixture(false)?;
    fixture.operation.requested_by = "install-sh".into();
    let original = seed_installed(&fixture, "1.9.0", &[])?;
    let source = fixture.pointer.with_file_name("matching-package");
    let (operation, request) = stage_candidate(
        &fixture,
        &original.record,
        &source,
        "1.9.1",
        fixture.operation.operation_id,
        OperationKind::Upgrade,
        &[],
    )?;
    let executable = &original.record.executables.airk.path;
    let image = source.join(executable);
    let _scope = scoped_platform(&fixture, image.clone());
    PLATFORM.with_borrow(|selected| {
        let selected = selected.as_ref().unwrap();
        selected.host.set(Host::Linux);
        selected.version.set("1.9.1");
    });
    run_unix_request(request, SetupMode::Prepare).await?;
    let program = Path::new(&original.record.locations.program);
    let stage = program.join(format!(".airk-replacement-{}", operation.operation_id));
    fs::rename(
        &stage,
        fixture.pointer.with_file_name("missing-stage-fixture"),
    )?;

    let preview_work = fixture.pointer.with_file_name("later-plan");
    airk_ipc::endpoint::prepare_root(&preview_work)?;
    let raw = fs::read(source.join(INVENTORY_FILE))?;
    write(&preview_work.join(INVENTORY_FILE), &raw)?;
    let mut preview = operation_for(&fixture, OperationKind::Install, &raw);
    preview.operation_id = Incarnation::from_bytes([0x98; 16]);
    let preview_request = preview_work.join("operation.json");
    write(&preview_request, &canonical(&preview))?;

    let recovery = preview_work
        .join("retained-replacement")
        .join("operation-request.json");
    let error = run_unix_request(preview_request, SetupMode::Plan)
        .await
        .expect_err("the later invocation must finish the retained operation");
    let response = format!("{error:#}");
    let expected_image = image.canonicalize()?;
    let display = expected_image.to_string_lossy();
    let expected_image = display.strip_prefix(r"\\?\").unwrap_or(&display);
    let command = format!(
        "'{}' __airk_role setup --operation '{}'",
        expected_image,
        recovery.display()
    );
    assert!(
        response.lines().any(|line| line == command),
        "a matching package must give a complete recovery command: {response}",
    );
    assert_eq!(fs::read(&recovery)?, canonical(&operation));
    assert_eq!(fs::read(program.join(executable))?, b"original service");

    let partial = stage.with_extension("partial");
    airk_ipc::endpoint::prepare_root(&partial)?;
    write(&partial.join("foreign.txt"), b"keep the unverified file")?;
    let refusal = run_unix_request(recovery.clone(), SetupMode::Complete)
        .await
        .unwrap_err();
    let refusal = format!("{refusal:#}");
    assert!(refusal.contains(&partial.display().to_string()));
    assert!(refusal.contains("Move it outside the AIRK program folder and keep it"));
    assert_eq!(
        fs::read(partial.join("foreign.txt"))?,
        b"keep the unverified file"
    );
    fs::rename(&partial, preview_work.join("preserved-partial-fixture"))?;

    run_unix_request(recovery, SetupMode::Complete).await?;
    assert_eq!(
        fs::read(program.join(executable))?,
        b"replacement service 1.9.1"
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn unix_plan_recovers_a_verified_stage_before_service_drain() -> Result<()> {
    check_retained_unix_plan(false).await
}

async fn check_retained_unix_plan(prepared: bool) -> Result<()> {
    let mut fixture = fixture(false)?;
    fixture.operation.requested_by = "install-sh".into();
    let original = seed_installed(&fixture, "1.9.0", &[])?;
    let installed = Installed {
        record: original.record.clone(),
        pointer: original.pointer.clone(),
    };

    let id = fixture.operation.operation_id;
    let program = Path::new(&original.record.locations.program);
    let stage = program.join(format!(".airk-replacement-{id}"));
    let payload = stage.join("payload");
    let ready_image = payload.join(&original.record.executables.airk.path);
    airk_ipc::endpoint::prepare_root(&stage)?;
    airk_ipc::endpoint::prepare_root(&payload)?;
    let raw = package(
        &payload,
        &original.record,
        "1.9.1",
        b"replacement service 1.9.1",
        &[],
    )?;
    fs::remove_file(payload.join(INVENTORY_FILE))?;
    write(&stage.join(INVENTORY_FILE), &raw)?;
    let mut operation = operation_for(&fixture, OperationKind::Upgrade, &raw);
    operation.created_unix_ms = clock() - 60_000;
    operation.expires_unix_ms = clock() - 1;
    let operation_path = stage.join("operation-request.json");
    write(&operation_path, &canonical(&operation))?;
    let preparation = Setup {
        receipt: new_receipt(&operation),
        inventory: PayloadInventory::decode(&raw, operation.payload_inventory_sha256)?,
        operation,
        operation_path: operation_path.clone(),
        mode: Mode::Prepare,
        existing: Some(installed),
        clock,
        host: Host::Linux,
        readiness: None,
        owner: None,
        purge_control: None,
        purged_data_root: None,
        takeover: None,
    };
    assert!(transaction::Owner::load(&fixture.pointer, &preparation.operation)?.is_none());
    let mut owner = transaction::Owner::admit(
        &fixture.pointer,
        &preparation.operation,
        preparation.operation.created_unix_ms,
        preparation.existing.as_ref(),
        Some(preparation.candidate_image()?),
        None,
        None,
    )?;
    owner.ensure_roots()?;
    if prepared {
        owner.advance(Stage::Prepared)?;
    }
    drop(owner);

    let _scope = scoped_platform(&fixture, ready_image.clone());
    for (incoming, byte) in [("1.9.1", 0xb1), ("1.9.2", 0xb2)] {
        let package_dir = fixture.pointer.with_file_name(incoming);
        let (_, preview) = stage_candidate(
            &fixture,
            &original.record,
            &package_dir,
            incoming,
            Incarnation::from_bytes([byte; 16]),
            OperationKind::Install,
            &[],
        )?;
        PLATFORM.with_borrow(|platform| {
            let profile = platform.as_ref().unwrap();
            profile.host.set(Host::Linux);
            profile.version.set(incoming);
            profile
                .image
                .replace(package_dir.join(&original.record.executables.airk.path));
        });
        let refusal = run_with(
            SetupRequest {
                operation: preview,
                mode: SetupMode::Plan,
                wrapper_script: None,
                wrapper_silent: false,
                confirm_settings_reset: false,
                cli_alias: None,
                cli_alias_search_path: None,
                managed_placement: None,
                wait_until: None,
            },
            clock,
        )
        .await
        .expect_err("the prepared upgrade must control a later installer run")
        .to_string();
        let command = format!(
            "'{}' __airk_role setup --operation '{}'",
            ready_image.display(),
            operation_path.display(),
        );
        assert!(
            refusal.lines().any(|line| line == command),
            "Expected only the retained image and operation to finish the upgrade: {refusal}",
        );
        assert!(refusal.contains("1.9.1"), "{refusal}");
    }

    if !prepared {
        return Ok(());
    }

    let unlisted = "notices/unlisted-package-note.txt";
    let extra = payload.join(unlisted);
    fs::create_dir_all(extra.parent().unwrap())?;
    fs::write(&extra, b"foreign staged file")?;
    let package_dir = fixture.pointer.with_file_name("1.9.3");
    let (_, preview) = stage_candidate(
        &fixture,
        &original.record,
        &package_dir,
        "1.9.3",
        Incarnation::from_bytes([0xb3; 16]),
        OperationKind::Install,
        &[],
    )?;
    PLATFORM.with_borrow(|platform| {
        let profile = platform.as_ref().unwrap();
        profile.version.set("1.9.3");
        profile
            .image
            .replace(package_dir.join(&original.record.executables.airk.path));
    });
    let refusal = run_with(
        SetupRequest {
            operation: preview,
            mode: SetupMode::Plan,
            wrapper_script: None,
            wrapper_silent: false,
            confirm_settings_reset: false,
            cli_alias: None,
            cli_alias_search_path: None,
            managed_placement: None,
            wait_until: None,
        },
        clock,
    )
    .await
    .expect_err("unlisted staged content must not enter the verified package")
    .to_string();
    assert!(refusal.contains(unlisted), "{refusal}");
    assert!(
        !refusal
            .lines()
            .any(|line| line.contains("__airk_role setup")),
        "A damaged stage must not print a direct resume command: {refusal}",
    );
    Ok(())
}

#[test]
fn unix_install_plan_explains_how_to_keep_existing_installation() -> Result<()> {
    let fixture = fixture(false)?;
    let _scope = scoped_platform(&fixture, std::env::current_exe()?);
    let payload = fixture.pointer.with_file_name("candidate-wrapper");
    let old = &fixture.original.record;
    let (operation, operation_path) = stage_candidate(
        &fixture,
        old,
        &payload,
        "1.9.0",
        fixture.operation.operation_id,
        OperationKind::Install,
        &[],
    )?;
    let inventory = files::read_inventory(
        &payload.join(INVENTORY_FILE),
        operation.payload_inventory_sha256,
    )?;
    let mut setup = Setup {
        receipt: new_receipt(&operation),
        operation,
        operation_path,
        mode: Mode::Prepare,
        inventory,
        existing: Some(Installed {
            pointer: fixture.original.pointer.clone(),
            record: old.clone(),
        }),
        clock,
        host: Host::Linux,
        readiness: None,
        owner: None,
        purge_control: None,
        purged_data_root: None,
        takeover: None,
    };
    for (host, requester, installer, program, executable, reason, code) in [
        (
            Host::Macos,
            "dmg",
            Installer::AppFirstLaunch,
            "/Users/arya/Applications/AIRK Service",
            "AIRK.app/Contents/MacOS/airk",
            "This disk image can only replace AIRK installed from an AIRK disk image.",
            "clean_break_uninstall_required",
        ),
        (
            Host::Linux,
            "install-sh",
            Installer::InstallSh,
            "/home/arya/.local/lib/airk-service",
            "bin/airk",
            "This package contains 1.9.0, which is older than the installed version.",
            "in_place_downgrade_refused",
        ),
    ] {
        setup.host = host;
        setup.operation.requested_by = requester.into();
        setup.operation.options.delete_indexes = IndexDeletion::Keep;
        setup.operation.locations.program = program.into();
        let installed = &mut setup.existing.as_mut().unwrap().record;
        installed.version = "1.9.1".into();
        installed.locations.program = program.into();
        installed.executables.airkctl.path = executable.into();
        installed.installed_by.installer = installer;
        let refusal = setup
            .placement_kind(&mut Vec::new(), true, false)
            .unwrap_err()
            .to_string();
        assert!(refusal.contains("AIRK Service 1.9.1"));

        assert!(refusal.contains(program));
        assert!(refusal.contains(reason), "{refusal}");
        assert!(refusal.contains("Your indexes and settings are unchanged."));
        assert!(
            refusal.contains(&format!(
                "To keep using the installed version, run:\n'{program}/{executable}' open"
            )),
            "{refusal}",
        );
        assert!(refusal.ends_with(code), "{refusal}");
    }

    setup.inventory.version = "1.9.202".into();
    let current = &mut setup.existing.as_mut().unwrap().record;
    current.version = "1.9.202".into();
    current.contracts.state = "airk-state/3".into();

    let original_cache = std::mem::replace(
        &mut setup.operation.locations.cache,
        "/home/arya/another-cache".into(),
    );
    let refusal = setup
        .placement_kind(&mut Vec::new(), true, false)
        .unwrap_err()
        .to_string();
    assert!(
        refusal.contains("To use the installed folders, run:\n./install.sh --program-dir "),
        "{refusal}",
    );
    assert_eq!(refusal.matches("in_place_locations_mismatch").count(), 1);
    setup.operation.locations.cache = original_cache;

    let installed = &mut setup.existing.as_mut().unwrap().record;
    installed.schema = "airk-install-record/1".into();
    let refusal = setup
        .placement_kind(&mut Vec::new(), true, false)
        .unwrap_err()
        .to_string();
    assert!(
        refusal.contains("This version cannot update this installation."),
        "{refusal}",
    );
    assert!(refusal.contains("Your indexes and settings are unchanged."));
    assert!(
        refusal.ends_with("clean_break_uninstall_required"),
        "{refusal}"
    );
    setup.operation.locations = old.locations.clone();
    setup.existing.as_mut().unwrap().record.locations = old.locations.clone();
    setup.plan_report(
        None,
        None,
        None,
        false,
        super::kept::Review::default(),
        false,
        Vec::new(),
        None,
        false,
    )?;
    let report: Value = serde_json::from_slice(&fs::read(payload.join("plan.json"))?)?;
    for field in [
        "location_problems",
        "predecessors",
        "leftovers",
        "set_aside",
    ] {
        assert_eq!(report[field], json!([]), "{field}");
    }
    assert!(
        report["blockers"][0]
            .as_str()
            .unwrap()
            .ends_with("clean_break_uninstall_required"),
        "{report}",
    );
    let text = fs::read_to_string(payload.join("plan.txt"))?;
    assert!(
        !text.contains("requires its owned uninstall"),
        "The native plan must not tell the user to remove the retained install: {text}",
    );
    assert!(!text.contains("ls -la"), "{text}");
    assert!(
        !text
            .lines()
            .any(|line| line.contains("from the AIRK") && line.ends_with('.')),
        "{text}"
    );
    assert!(!text.contains("--purge-indexes"), "{text}");
    Ok(())
}

#[tokio::test]
async fn in_place_upgrade_refuses_unlisted_notice_at_candidate_destination() -> Result<()> {
    let relative = "notices/dependencies/previous-runtime/support/LICENSE-new.txt";
    let notice = b"candidate notice";
    let journey = Journey::new(
        "1.8.216",
        OperationKind::Upgrade,
        &[],
        &[(relative, notice)],
    )?;
    let collision = Path::new(&journey.operation.locations.program).join(relative);
    airk_ipc::endpoint::prepare_root(collision.parent().context("notice parent missing")?)?;
    write(&collision, notice)?;

    journey.run(SetupMode::Plan).await?;
    let plan: Value =
        serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
    let refusal = format!("in_place_payload_unverified: {relative} belongs to no verified payload");
    assert_eq!(plan["blockers"], json!([refusal]));
    let error = journey.run(SetupMode::Prepare).await.unwrap_err();
    assert!(format!("{error:#}").contains(&refusal));
    assert_eq!(fs::read(collision)?, notice);
    assert_eq!(
        files::read_installation()?.unwrap().pointer,
        journey.original.pointer
    );
    journey.retained.assert_preserved()
}

#[tokio::test]
async fn upgrade_chain_reuses_the_predecessors_retired_notice_path() -> Result<()> {
    const CPU_NOTICE: &str = "notices/dependencies/previous-runtime/support/LICENSE.txt";
    const INTERMEDIATE_NOTICE: &str = "notices/dependencies/intermediate/LICENSE.txt";
    let mut journey = Journey::new_with_version(
        "1.8.220",
        "1.8.221",
        OperationKind::Upgrade,
        &[(CPU_NOTICE, b"1.8.220 CPU notice")],
        &[(INTERMEDIATE_NOTICE, b"1.8.221 intermediate notice")],
    )?;
    let program = PathBuf::from(&journey.operation.locations.program);
    let install_id = journey.original.record.install_id;
    journey.prepare("upgrade").await?;
    journey.finish().await?;
    assert!(!program.join(CPU_NOTICE).try_exists()?);
    assert_eq!(
        fs::read(program.join(INTERMEDIATE_NOTICE))?,
        b"1.8.221 intermediate notice"
    );

    journey.next_upgrade("1.8.223", &[(CPU_NOTICE, b"1.8.223 CPU notice")])?;
    assert_eq!(journey.original.record.version, "1.8.221");
    assert_eq!(journey.original.record.install_id, install_id);
    journey.prepare("upgrade").await?;
    journey.finish().await?;
    assert_eq!(fs::read(program.join(CPU_NOTICE))?, b"1.8.223 CPU notice");
    assert!(!program.join(INTERMEDIATE_NOTICE).try_exists()?);
    Ok(())
}

#[tokio::test]
async fn modified_obsolete_notice_is_refused_before_and_after_placement() -> Result<()> {
    let relative = "notices/dependencies/retired/LICENSE.txt";
    let journey = Journey::new(
        "1.8.216",
        OperationKind::Upgrade,
        &[(relative, b"original")],
        &[],
    )?;
    let path = Path::new(&journey.operation.locations.program).join(relative);
    let refusal = format!("in_place_payload_unverified: {relative} changed since installation");

    write(&path, b"modified")?;
    journey.run(SetupMode::Plan).await?;
    let report: Value =
        serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
    assert_eq!(report["blockers"], json!([refusal]));
    let error = journey.run(SetupMode::Prepare).await.unwrap_err();
    assert!(format!("{error:#}").contains(&refusal));
    assert_eq!(fs::read(&path)?, b"modified");

    write(&path, b"original")?;
    journey.prepare("upgrade").await?;
    journey.place()?;
    write(&path, b"modified")?;
    let error = journey.run(SetupMode::Complete).await.unwrap_err();
    assert!(format!("{error:#}").contains(&refusal));
    assert_eq!(fs::read(&path)?, b"modified");
    assert!(!journey.receipt()?.reached(SetupPhase::Placed));
    journey.retained.assert_preserved()
}

#[tokio::test]
async fn in_place_upgrade_retires_only_empty_directories_unused_by_the_incoming_payload()
-> Result<()> {
    let journey = Journey::new(
        "1.8.216",
        OperationKind::Upgrade,
        &[
            ("notices/obsolete/vendor/LICENSE.txt", b"obsolete"),
            ("notices/shared/old.txt", b"replaced"),
            ("notices/occupied/old.txt", b"obsolete"),
        ],
        &[("notices/SHARED/new.txt", b"candidate")],
    )?;
    let program = Path::new(&journey.operation.locations.program);
    airk_ipc::endpoint::prepare_root(&program.join("unlisted"))?;
    write(&program.join("notices/occupied/foreign.txt"), b"keep me")?;
    journey.prepare("upgrade").await?;
    journey.finish().await?;

    assert!(!program.join("notices/obsolete").try_exists()?);
    assert!(!program.join("notices/shared/old.txt").try_exists()?);
    assert_eq!(
        fs::read(program.join("notices/shared/new.txt"))?,
        b"candidate"
    );
    assert!(!program.join("notices/occupied/old.txt").try_exists()?);
    assert_eq!(
        fs::read(program.join("notices/occupied/foreign.txt"))?,
        b"keep me"
    );
    assert!(program.join("unlisted").is_dir());
    Ok(())
}

#[tokio::test]
async fn in_place_directory_retirement_refuses_a_reparse_point() -> Result<()> {
    use std::os::windows::{fs::MetadataExt, process::CommandExt};
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

    let journey = Journey::new(
        "1.8.216",
        OperationKind::Upgrade,
        &[("notices/retired/LICENSE.txt", b"original notice")],
        &[],
    )?;
    journey.prepare("upgrade").await?;
    journey.place()?;
    let program = Path::new(&journey.operation.locations.program);
    let directory = program.join("notices").join("retired");
    let retained = program.with_file_name("retained-notice");
    let target = program.with_file_name("unrelated-empty-target");
    fs::rename(&directory, &retained)?;
    airk_ipc::endpoint::prepare_root(&target)?;
    let result = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(&directory)
        .arg(&target)
        .creation_flags(0x0800_0000)
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );

    let error = journey.run(SetupMode::Complete).await.unwrap_err();
    assert!(format!("{error:#}").contains("redirected directory refused"));
    assert_ne!(
        fs::symlink_metadata(&directory)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT,
        0
    );
    assert!(target.is_dir());
    assert_eq!(fs::read(retained.join("LICENSE.txt"))?, b"original notice");
    fs::remove_dir(&directory)?;
    journey.retained.assert_preserved()
}
#[tokio::test]
async fn setup_starting_state_table() -> Result<()> {
    for (relative, changed, next) in [
        (
            "service/airksvc.exe",
            false,
            "place the verified service image",
        ),
        ("bin/airk.exe", false, "place the verified CLI image"),
        ("unins000.exe", false, "place the verified uninstaller"),
        ("unins000.dat", false, "regenerate the uninstall log"),
        (
            "service/airksvc.exe",
            true,
            "restore the original service image",
        ),
        ("unins000.dat", true, "restore the original uninstall log"),
    ] {
        let request = "repair";
        let result = check_repair_starting_state(relative, changed).await;
        result.with_context(|| format!("{relative}, changed={changed}, {request}: {next}"))?;
    }
    for (role, remake, expected) in [
        ("cache", false, "recreate"),
        ("logs", true, "new private"),
        ("data", true, "Restore the original folder"),
        ("state", false, "Restore the original folder"),
    ] {
        check_folder_starting_state(role, remake, expected)
            .await
            .with_context(|| format!("{role}, remake={remake}, upgrade: {expected}"))?;
    }
    for purge in [false, true] {
        check_setup_after_removed_roots(purge).await?;
    }
    check_foreign_file_before_removal().await?;
    check_interrupted_inno_starting_state().await?;
    check_closed_setup_before_settlement().await?;
    check_closed_removal_before_settlement().await?;
    check_newer_installer_after_failed_start().await?;
    for purge in [false, true] {
        check_retired_uninstaller_starting_state(purge).await?;
    }
    for (starting_state, disposition, next) in [
        (
            "storage absent",
            "continue",
            "prepare and report the missing index",
        ),
        (
            "storage damaged",
            "continue",
            "prepare and report the unreadable index",
        ),
    ] {
        check_index_starting_state(starting_state, disposition)
            .await
            .with_context(|| format!("{starting_state}, upgrade, {disposition}: {next}"))?;
    }
    Ok(())
}

async fn check_repair_starting_state(relative: &str, changed: bool) -> Result<()> {
    let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
    let file = Path::new(&journey.operation.locations.program).join(relative);
    let original = fs::read(&file)?;
    if changed {
        write(&file, b"foreign bytes")?;
    } else {
        fs::remove_file(&file)?;
    }
    journey.run(SetupMode::Plan).await?;
    if changed {
        check_starting_state_plan(&journey.request, "refuse", relative)?;
        let error = journey
            .run(SetupMode::Prepare)
            .await
            .err()
            .context("repair was admitted")?;
        ensure!(format!("{error:#}").contains(relative), "{error:#}");
        assert_eq!(fs::read(&file)?, b"foreign bytes");
        return Ok(());
    }
    check_starting_state_plan(&journey.request, "continue", "")?;
    journey.run(SetupMode::Prepare).await?;
    if relative.starts_with("unins") {
        // Inno places these two files outside native package placement. This
        // models that boundary before handing the finalized files to SealInno.
        write(&file, &original)?;
    }
    journey.finish().await?;
    assert!(file.is_file());
    Ok(())
}

async fn check_folder_starting_state(role: &str, remake: bool, expected: &str) -> Result<()> {
    let journey = Journey::new("1.8.216", OperationKind::Upgrade, &[], &[])?;
    let path = plan::roles(&journey.operation.locations)
        .into_iter()
        .find_map(|(name, path)| (name == role).then_some(path))
        .context("fixture folder missing")?;
    fs::rename(&path, path.with_extension("original"))?;
    if remake {
        airk_ipc::endpoint::prepare_root(&path)?;
    }
    let plan = journey.run(SetupMode::Plan).await;
    if matches!(role, "data" | "state") {
        let error = plan.err().context("changed required folder was admitted")?;
        let error = format!("{error:#}");
        assert!(
            error.contains(expected) && error.contains(&path.display().to_string()),
            "{error}"
        );
        assert!(start_gate(Path::new(&journey.operation.locations.state)).is_err());
    } else {
        plan?;
        check_starting_state_plan(&journey.request, "continue", expected)?;
        journey.run(SetupMode::Prepare).await?;
        assert!(path.is_dir());
        assert!(path.with_extension("original").is_dir());
        assert!(
            journey
                .receipt()?
                .leftovers
                .iter()
                .any(|item| item.item == path.display().to_string())
        );
    }
    Ok(())
}

#[tokio::test]
async fn settled_windows_purge_retires_empty_roots_and_names_setup_custody() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(231, OperationKind::Install))
        .await?;
    let purge = journey.purge(232).await?;
    journey.finish_removal(&purge).await?;
    for location in [
        &purge.locations.data,
        &purge.locations.cache,
        &purge.locations.logs,
    ] {
        assert!(
            !Path::new(location).try_exists()?,
            "empty purge root remains: {location}"
        );
    }
    let state = Path::new(&purge.locations.state);
    let receipt =
        files::read_receipt(state, &purge.operation_id)?.context("purge receipt missing")?;
    assert!(
        receipt
            .leftovers
            .iter()
            .any(|item| item.item == display_path(&state.join("setup"))
                && item.reason.contains("verify setup"))
    );
    assert!(
        transaction::Owner::settled_inno_removal(
            &journey.fixture.pointer,
            &purge.locations.program
        )?
        .is_some()
    );
    Ok(())
}

#[tokio::test]
async fn recovery_cleanup_purge_retires_records_and_allows_f3_orphaned_registration() -> Result<()>
{
    let journey = ReinstallJourney::with_private_fixture()?;
    journey
        .install(&journey.operation(201, OperationKind::Install))
        .await?;
    let purge = journey.purge(202).await?;
    journey.finish_removal(&purge).await?;
    let pointer = &journey.fixture.pointer;
    let (active, _) = transaction::read_active(pointer)?.context("settled purge owner missing")?;
    let state_setup = Path::new(&purge.locations.state).join("setup");
    assert!(state_setup.is_dir());
    let mut notices = Vec::new();
    super::recovery_cleanup::retire_records(pointer, &active, false, &mut notices)?;
    assert!(!pointer.with_file_name(transaction::ACTIVE_FILE).exists());
    assert!(!pointer.with_file_name("setup-history").exists());
    assert!(!state_setup.exists());
    let program = Path::new(&purge.locations.program);
    if program.exists() {
        fs::remove_dir(program)?;
    }
    set_fixture_uninstall_registration(Some(stock_app_key(program)), None);
    journey
        .run(
            &journey.operation(203, OperationKind::Install),
            SetupMode::Plan,
        )
        .await?;
    let text = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
    assert!(
        text.contains("AIRK found a leftover Windows uninstall entry"),
        "{text}"
    );
    Ok(())
}

#[tokio::test]
async fn recovery_cleanup_retires_verified_retry_and_superseded_receipts() -> Result<()> {
    let journey = ReinstallJourney::with_private_fixture()?;
    journey
        .install(&journey.operation(218, OperationKind::Install))
        .await?;
    let purge = journey.purge(219).await?;
    journey.finish_removal(&purge).await?;
    let pointer = &journey.fixture.pointer;
    let (active, _) = transaction::read_active(pointer)?.context("settled purge owner missing")?;
    let state = Path::new(&purge.locations.state);
    let state_setup = state.join("setup");
    let failures = state_setup.join("failures");
    airk_ipc::endpoint::prepare_root(&failures)?;
    let mut failed = new_receipt(&purge);
    failed.closed = true;
    failed.failure = Some(SetupFailure {
        code: "setup_failed".into(),
        message: "fixture stopped before retry".into(),
        at_unix_ms: purge.created_unix_ms,
    });
    let raw = canonical(&failed);
    let good_failure = failures.join(format!(
        "{}-{}.json",
        purge.operation_id,
        files::digest_bytes(&raw)
    ));
    let wrong_failure = failures.join(format!(
        "{}-{}.json",
        purge.operation_id,
        Sha256Digest::from_bytes([9; 32])
    ));
    write(&wrong_failure, &raw)?;

    let mut abandoned = active.clone();
    abandoned.operation.operation_id = Incarnation::from_bytes([220; 16]);
    abandoned.operation_sha256 = files::digest_bytes(&canonical(&abandoned.operation));
    abandoned.stage = Stage::Prepared;
    abandoned.sequence = 2;
    abandoned
        .validate()
        .map_err(|error| anyhow::anyhow!("{}", error.code()))?;
    let old_receipt = new_receipt(&abandoned.operation);
    files::write_receipt(&OpenedDirectory::open(state)?, &old_receipt)?;
    let superseded = pointer.with_file_name("setup-history").join("superseded");
    airk_ipc::endpoint::prepare_root(&superseded)?;
    let archive = canonical(&abandoned);
    write(
        &superseded.join(format!(
            "{}-{}.json",
            abandoned.operation.operation_id,
            files::digest_bytes(&archive)
        )),
        &archive,
    )?;

    let mut notices = Vec::new();
    assert!(
        super::recovery_cleanup::retire_records(pointer, &active, false, &mut notices).is_err()
    );
    assert!(pointer.with_file_name(transaction::ACTIVE_FILE).exists());
    assert!(files::read_receipt(state, &old_receipt.operation_id)?.is_some());
    fs::rename(&wrong_failure, good_failure)?;
    super::recovery_cleanup::retire_records(pointer, &active, false, &mut notices)?;
    assert!(!state_setup.exists());
    assert!(!pointer.with_file_name(transaction::ACTIVE_FILE).exists());
    Ok(())
}

#[tokio::test]
async fn recovery_cleanup_accepts_a_verified_schema_one_predecessor_and_names_the_separate_one()
-> Result<()> {
    let journey = ReinstallJourney::with_private_fixture()?;
    journey
        .install(&journey.operation(224, OperationKind::Install))
        .await?;
    let purge = journey.purge(225).await?;
    journey.finish_removal(&purge).await?;
    let pointer = &journey.fixture.pointer;
    let (active, _) = transaction::read_active(pointer)?.context("settled purge owner missing")?;
    let history = pointer.with_file_name("setup-history");
    let make_legacy = |id, locations| -> Result<PathBuf> {
        let mut older = active.clone();
        older.operation.operation_id = Incarnation::from_bytes([id; 16]);
        older.operation.locations = locations;
        older.operation.options.delete_indexes = IndexDeletion::Keep;
        older.admitted_unix_ms = active.admitted_unix_ms - 1;
        older.operation.created_unix_ms = older.admitted_unix_ms;
        older.operation_sha256 = files::digest_bytes(&canonical(&older.operation));
        let Target::Remove { installation } = &mut older.target else {
            anyhow::bail!("fixture has no removal");
        };
        installation.record.locations = older.operation.locations.clone();
        installation.record.schema = "airk-install-record/1".into();
        installation.record.version = "1.8.213".into();
        installation.record.executables.airk.path = "service/airk.exe".into();
        installation.record.executables.airkctl.path = "bin/airkctl.exe".into();
        installation.pointer.program = installation.record.locations.program.clone();
        installation.pointer.version = installation.record.version.clone();
        installation.pointer.record_sha256 = files::digest_bytes(&canonical(&installation.record));
        assert!(matches!(
            older.validate(),
            Err(airk_core::install_record::Refusal::UnknownSchema)
        ));
        older
            .validate_inno_predecessor()
            .map_err(|error| anyhow::anyhow!("{}", error.code()))?;
        let path = history.join(format!("{}.json", older.operation.operation_id));
        write(&path, &canonical(&older))?;
        Ok(path)
    };
    let matching = make_legacy(226, purge.locations.clone())?;
    let separate = make_legacy(227, journey.elsewhere(227, "earlier").locations)?;
    let bytes = fs::read(&separate)?;
    let unexpected = Path::new(&purge.locations.state).join("setup/unrecognized-test-record");
    write(
        &unexpected,
        b"keep all records while collecting the notices",
    )?;
    let mut notices = Vec::new();
    assert!(
        super::recovery_cleanup::retire_records(pointer, &active, false, &mut notices).is_err()
    );
    let separate_display = display_path(&separate);
    let matching_notices = notices
        .iter()
        .map(super::recovery_cleanup::Notice::text)
        .filter(|text| text.starts_with(&format!("{separate_display}: ")))
        .collect::<Vec<_>>();
    assert_eq!(matching_notices.len(), 1, "{matching_notices:?}");
    assert!(matching_notices[0].contains("kept indexes and settings"));
    fs::remove_file(unexpected)?;
    // A successful Windows sweep reads the archive for fallback custody too.
    let base = pointer
        .ancestors()
        .nth(3)
        .context("fixture recovery parent missing")?;
    let recovery = base.join("airk-setup-recovery-11111111111111111111111111111111");
    let projection = recovery.join("recovery-projection");
    airk_ipc::endpoint::prepare_root(&recovery)?;
    airk_ipc::endpoint::prepare_root(&projection)?;
    let request = projection.join("operation-request.json");
    write(&request, &canonical(&purge))?;
    write(
        &recovery.join("wrapper-outcome.txt"),
        format!("complete\noperation_sha256={}\n", active.operation_sha256).as_bytes(),
    )?;
    super::recovery_cleanup::sweep(
        pointer,
        &request,
        &active,
        &[],
        None,
        super::recovery_cleanup::SweepScope {
            host: Host::Windows,
            base,
            image: &journey.request,
            final_cleanup: true,
        },
    )?;
    assert!(!recovery.exists());
    assert!(!matching.exists());
    assert!(!pointer.with_file_name(transaction::ACTIVE_FILE).exists());
    assert_eq!(fs::read(&separate)?, bytes);
    Ok(())
}

#[tokio::test]
async fn recovery_cleanup_purge_consumes_an_older_generation_keep_and_keeps_separate_data()
-> Result<()> {
    let mut journey = ReinstallJourney::with_private_fixture()?;
    let old = journey
        .install(&journey.operation(204, OperationKind::Install))
        .await?;
    let keep = journey.operation(205, OperationKind::Uninstall);
    let saved = Path::new(&keep.locations.state).join("kept-settings");
    write(&saved, b"adopt these settings")?;
    journey.run(&keep, SetupMode::Complete).await?;
    journey.finish_removal(&keep).await?;

    journey.use_wrapper("other-keep")?;
    let other = journey.elsewhere(206, "other-keep");
    journey.install(&other).await?;
    let mut separate = journey.operation(207, OperationKind::Uninstall);
    separate.locations = other.locations;
    let separate_settings = Path::new(&separate.locations.state).join("separate-settings");
    write(&separate_settings, b"keep these settings")?;
    journey.run(&separate, SetupMode::Complete).await?;
    journey.finish_removal(&separate).await?;

    journey.use_wrapper("adopt-then-delete")?;
    let new = journey
        .install(&journey.operation(208, OperationKind::Install))
        .await?;
    assert_ne!(old.record.install_id, new.record.install_id);
    assert_eq!(fs::read(&saved)?, b"adopt these settings");
    let purge = journey.purge(209).await?;
    journey.finish_removal(&purge).await?;

    let pointer = &journey.fixture.pointer;
    let (active, _) = transaction::read_active(pointer)?.context("settled purge owner missing")?;
    let history = pointer.with_file_name("setup-history");
    let consumed = history.join(format!("{}.json", keep.operation_id));
    let retained = history.join(format!("{}.json", separate.operation_id));
    let active_path = pointer.with_file_name(transaction::ACTIVE_FILE);
    let kept_bytes = fs::read(&retained)?;
    let foreign = history.join("notes.txt");
    write(&foreign, b"unrelated")?;
    let mut notices = Vec::new();
    assert!(
        super::recovery_cleanup::retire_records(pointer, &active, false, &mut notices).is_err()
    );
    assert_eq!(fs::read(&active_path)?, canonical(&active));
    assert!(consumed.exists() && retained.exists());
    fs::remove_file(foreign)?;

    use std::os::windows::fs::OpenOptionsExt;
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&consumed)?;
    assert!(
        super::recovery_cleanup::retire_records(pointer, &active, false, &mut notices).is_err()
    );
    assert_eq!(fs::read(&active_path)?, canonical(&active));
    assert!(consumed.exists());
    drop(held);
    super::recovery_cleanup::retire_records(pointer, &active, false, &mut notices)?;
    assert!(!active_path.exists());
    assert!(!consumed.exists());
    assert!(!Path::new(&purge.locations.state).join("setup").exists());
    assert_eq!(fs::read(&retained)?, kept_bytes);
    assert_eq!(fs::read(&separate_settings)?, b"keep these settings");
    assert!(
        files::read_receipt(Path::new(&separate.locations.state), &separate.operation_id)?
            .is_some()
    );
    assert!(notices.iter().any(|notice| {
        notice
            .text()
            .contains("earlier uninstall kept indexes and settings")
    }));
    assert!(
        notices
            .iter()
            .any(|notice| notice.text().contains("Setup kept history"))
    );
    Ok(())
}

#[tokio::test]
async fn recovery_cleanup_purge_checks_the_cli_kit_before_retiring_it_and_its_records() -> Result<()>
{
    let mut journey = ReinstallJourney::with_private_fixture()?;
    let installed = journey
        .install(&journey.operation(210, OperationKind::Install))
        .await?;
    let mut purge = journey.operation(211, OperationKind::Uninstall);
    purge.requested_by = "airkctl".into();
    purge.options.delete_indexes = IndexDeletion::Purge;
    purge.acknowledgements.index_reset = true;
    let operations = journey.fixture.pointer.with_file_name("removal-operations");
    let kit = operations.join(format!("airk-setup-{}", purge.operation_id));
    airk_ipc::endpoint::prepare_root(&operations)?;
    airk_ipc::endpoint::prepare_root(&kit)?;
    let copy = kit.join("recovery-program");
    airk_ipc::endpoint::prepare_root(&copy)?;
    for relative in [
        &installed.record.executables.airk.path,
        &installed.record.executables.airkctl.path,
    ] {
        let target = copy.join(relative);
        airk_ipc::endpoint::prepare_root(target.parent().unwrap())?;
        write(&target, &fs::read(journey.program().join(relative))?)?;
    }
    write(&kit.join(INVENTORY_FILE), &journey.payload)?;
    journey.request = kit.join("operation.json");
    journey.run(&purge, SetupMode::Complete).await?;
    journey.finish_removal(&purge).await?;
    let pointer = &journey.fixture.pointer;
    let (active, _) = transaction::read_active(pointer)?.context("settled purge owner missing")?;
    let unexpected = kit.join("extra.txt");
    write(&unexpected, b"unrecognized")?;
    let mut notices = Vec::new();
    let refusal =
        super::recovery_cleanup::retire_records(pointer, &active, false, &mut notices).unwrap_err();
    assert!(format!("{refusal:#}").contains("extra.txt"), "{refusal:#}");
    assert!(copy.join(&installed.record.executables.airk.path).exists());
    assert!(pointer.with_file_name(transaction::ACTIVE_FILE).exists());
    fs::remove_file(unexpected)?;
    let base = pointer
        .ancestors()
        .nth(3)
        .context("fixture recovery parent missing")?;
    let retained = base.join(".airk-setup-recovery.0000000003");
    let attempt = retained.join("operation-1");
    airk_ipc::endpoint::prepare_root(&retained)?;
    airk_ipc::endpoint::prepare_root(&attempt)?;
    let retained_request = attempt.join("operation-request.json");
    write(&retained_request, b"unreadable as an AIRK request")?;
    write(&retained.join("extra.txt"), b"leave this file")?;
    let saved_request = kit.join("operation-request.json");
    let image = copy.join(&installed.record.executables.airk.path);

    use super::recovery_cleanup::{SweepScope, sweep};
    let scope = || SweepScope {
        host: Host::Linux,
        base,
        image: &image,
        final_cleanup: true,
    };
    sweep(pointer, &saved_request, &active, &[], None, scope())?;
    assert!(!copy.exists());
    assert!(saved_request.exists());
    assert!(pointer.with_file_name(transaction::ACTIVE_FILE).exists());
    assert!(files::read_receipt(Path::new(&purge.locations.state), &purge.operation_id)?.is_some());

    let mut unrelated = purge.clone();
    unrelated.operation_id = Incarnation::from_bytes([223; 16]);
    unrelated.locations = journey.elsewhere(223, "unrelated").locations;
    write(&retained_request, &canonical(&unrelated))?;
    sweep(pointer, &saved_request, &active, &[], None, scope())?;
    assert!(!operations.exists());
    assert!(!pointer.with_file_name(transaction::ACTIVE_FILE).exists());
    assert_eq!(fs::read(retained.join("extra.txt"))?, b"leave this file");
    Ok(())
}

#[tokio::test]
async fn recovery_cleanup_lasts_only_for_a_failed_deletion() -> Result<()> {
    use super::recovery_cleanup::{SweepScope, sweep};
    use std::os::windows::fs::OpenOptionsExt;

    for locked in [false, true] {
        let journey = ReinstallJourney::with_private_fixture()?;
        journey
            .install(&journey.operation(212, OperationKind::Install))
            .await?;
        let purge = journey.purge(213).await?;
        journey.finish_removal(&purge).await?;
        let pointer = &journey.fixture.pointer;
        let (active, _) =
            transaction::read_active(pointer)?.context("settled purge owner missing")?;
        let base = pointer.ancestors().nth(3).context("fixture local root")?;
        let older = base.join("airk-setup-recovery-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let current = base.join("airk-setup-recovery-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        let operation = current.join("recovery-projection");
        airk_ipc::endpoint::prepare_root(&current)?;
        airk_ipc::endpoint::prepare_root(&operation)?;
        let request = operation.join("operation-request.json");
        write(&request, &canonical(&purge))?;
        let marker = format!("complete\noperation_sha256={}\n", active.operation_sha256);
        write(&current.join("wrapper-outcome.txt"), marker.as_bytes())?;
        let current_image = current.join("airk-setup.exe");
        write(&current_image, b"present setup image")?;
        let lock = if locked {
            airk_ipc::endpoint::prepare_root(&older)?;
            write(&older.join("wrapper-outcome.txt"), marker.as_bytes())?;
            let image = older.join("airk-setup.exe");
            write(&image, b"older setup image")?;
            Some(
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(1)
                    .open(image)?,
            )
        } else {
            None
        };
        // The helper is staged in Inno's Temp, which can be a junction.
        let alias = base.join("temporary-alias");
        let real = base.join("real-temporary");
        airk_ipc::endpoint::prepare_root(&real)?;
        write(&real.join("airk-setup.exe"), b"the live temporary helper")?;
        let output = Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(display_path(&alias))
            .arg(display_path(&real))
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let helper = alias.join("airk-setup.exe");
        let swept = sweep(
            pointer,
            &request,
            &active,
            &[],
            None,
            SweepScope {
                host: Host::Windows,
                base,
                image: &helper,
                final_cleanup: true,
            },
        );
        fs::remove_dir(&alias)?;
        swept?;
        assert_eq!(
            fs::read(real.join("airk-setup.exe"))?,
            b"the live temporary helper"
        );
        assert!(!current_image.exists());
        assert_eq!(current.exists(), locked);
        assert!(pointer.with_file_name("install.lock").exists());
        if locked {
            let expected = operation.join("leftovers.txt");
            let text = fs::read_to_string(expected)?;
            assert!(text.contains("could not delete this file"), "{text}");
            assert!(text.contains("airk-setup.exe (17 bytes)"), "{text}");
            assert!(text.contains("install.lock"), "{text}");
            assert!(older.join("airk-setup.exe").exists());
        }
        drop(lock);
    }
    Ok(())
}

#[tokio::test]
async fn recovery_cleanup_keeps_the_last_inventory_for_kept_data() -> Result<()> {
    use super::recovery_cleanup::{SweepScope, sweep};
    let journey = ReinstallJourney::with_private_fixture()?;
    journey
        .install(&journey.operation(216, OperationKind::Install))
        .await?;
    let keep = journey.operation(217, OperationKind::Uninstall);
    journey.run(&keep, SetupMode::Complete).await?;
    journey.finish_removal(&keep).await?;
    let pointer = &journey.fixture.pointer;
    let (active, _) = transaction::read_active(pointer)?.context("settled Keep owner missing")?;
    let base = pointer.ancestors().nth(3).context("fixture local root")?;
    let state = Path::new(&keep.locations.state);
    let priors = state.join("setup").join("prior-inventories");
    if priors.is_dir() {
        for entry in fs::read_dir(&priors)? {
            fs::remove_file(entry?.path())?;
        }
        fs::remove_dir(priors)?;
    }
    airk_ipc::endpoint::prepare_root(journey.program())?;
    write(
        &journey.program().join("leftover-user-file.txt"),
        b"kept separately",
    )?;
    let saved = journey.legacy_removal_folder(&keep)?;
    let fallback = saved.parent().unwrap();
    let old_image = fallback.join("airk-setup.exe");
    write(&old_image, b"previous setup image")?;
    let marker = format!("complete\noperation_sha256={}\n", active.operation_sha256);
    write(&fallback.join("wrapper-outcome.txt"), marker.as_bytes())?;

    let current = base.join("airk-setup-recovery-ffffffffffffffffffffffffffffffff");
    let projection = current.join("recovery-projection");
    airk_ipc::endpoint::prepare_root(&current)?;
    airk_ipc::endpoint::prepare_root(&projection)?;
    let request = projection.join("operation-request.json");
    write(&request, &canonical(&keep))?;
    write(&current.join("wrapper-outcome.txt"), marker.as_bytes())?;
    sweep(
        pointer,
        &request,
        &active,
        &[],
        None,
        SweepScope {
            host: Host::Windows,
            base,
            image: &journey.request,
            final_cleanup: true,
        },
    )?;

    assert!(!current.exists());
    assert_eq!(fs::read(old_image)?, b"previous setup image");
    assert_eq!(fs::read(saved.join(INVENTORY_FILE))?, journey.payload);
    Ok(())
}

#[tokio::test]
async fn recovery_cleanup_each_unix_shell_retires_its_own_image_only_the_outer_retires_records()
-> Result<()> {
    use super::recovery_cleanup::{SweepScope, sweep};

    for host in [Host::Linux, Host::Macos] {
        let journey = ReinstallJourney::with_private_fixture()?;
        let installed = journey.operation(214, OperationKind::Install);
        journey.install(&installed).await?;
        let purge = journey.purge(215).await?;
        journey.finish_removal(&purge).await?;
        let pointer = &journey.fixture.pointer;
        let (active, _) =
            transaction::read_active(pointer)?.context("settled purge owner missing")?;
        let base = pointer.ancestors().nth(3).context("fixture local root")?;
        let outer = base.join(".airk-setup-recovery.0000000001");
        let inner = base.join(".airk-setup-recovery.0000000002");
        let older = base.join(".airk-setup-recovery.0000000003");
        let operation = outer.join("operation-1");
        let old_operation = older.join("operation-1");
        for path in [&outer, &inner, &older, &operation, &old_operation] {
            airk_ipc::endpoint::prepare_root(path)?;
        }
        let request = operation.join("operation-request.json");
        write(&request, &canonical(&purge))?;
        write(
            &old_operation.join("operation-request.json"),
            &canonical(&installed),
        )?;
        let image = |root: &Path| {
            if host == Host::Linux {
                root.join("airk-setup")
            } else {
                root.join("AIRK.app/Contents/MacOS/airksvc")
            }
        };
        let inner_image = image(&inner);
        let outer_image = image(&outer);
        let older_image = image(&older);
        for name in [&inner_image, &outer_image, &older_image] {
            airk_ipc::endpoint::prepare_root(name.parent().unwrap())?;
            write(name, b"setup image")?;
        }

        sweep(
            pointer,
            &request,
            &active,
            &[],
            None,
            SweepScope {
                host,
                base,
                image: &inner_image,
                final_cleanup: false,
            },
        )?;
        assert!(!inner.exists());
        assert!(outer_image.exists() && request.exists());
        assert!(older_image.exists(), "only the outer shell sweeps siblings");
        assert!(pointer.with_file_name(transaction::ACTIVE_FILE).exists());
        assert!(
            files::read_receipt(Path::new(&purge.locations.state), &purge.operation_id)?.is_some()
        );

        sweep(
            pointer,
            &request,
            &active,
            &[],
            None,
            SweepScope {
                host,
                base,
                image: &outer_image,
                final_cleanup: true,
            },
        )?;
        assert!(!outer.exists());
        assert!(!older.exists());
        assert!(!pointer.with_file_name(transaction::ACTIVE_FILE).exists());
        assert!(
            files::read_receipt(Path::new(&purge.locations.state), &purge.operation_id)?.is_none()
        );
    }
    Ok(())
}

#[tokio::test]
async fn windows_purge_reports_empty_default_parent_folders() -> Result<()> {
    let mut journey = ReinstallJourney::new()?;
    let default = home()
        .context("fixture home")?
        .join("LocalAppData")
        .join("AIRK Service");
    airk_ipc::endpoint::prepare_root(&default)?;
    let places = &mut journey.fixture.operation.locations;
    places.data = display_path(&default.join(r"data\indexes"));
    places.cache = display_path(&default.join(r"cache\service"));
    places.logs = display_path(&default.join(r"logs\service"));
    journey
        .install(&journey.operation(233, OperationKind::Install))
        .await?;
    let purge = journey.purge(234).await?;
    journey.finish_removal(&purge).await?;
    let receipt = files::read_receipt(Path::new(&purge.locations.state), &purge.operation_id)?
        .context("purge receipt missing")?;
    let summary = fs::read_to_string(journey.request.with_file_name("leftovers-summary.txt"))?;
    for role in ["data", "cache", "logs"] {
        let parent = default.join(role);
        assert!(summary.contains(&display_path(&parent)), "{summary}");
        assert!(fs::read_dir(&parent)?.next().is_none(), "{parent:?}");
        assert!(
            receipt.leftovers.iter().any(|item| {
                item.item == display_path(&parent)
                    && item.reason.contains("no record proves AIRK created")
            }),
            "missing {parent:?} in {:?}",
            receipt.leftovers
        );
    }
    Ok(())
}

async fn check_setup_after_removed_roots(purge: bool) -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(101, OperationKind::Install))
        .await?;
    let remove = if purge {
        journey.purge(102).await?
    } else {
        let keep = journey.operation(102, OperationKind::Uninstall);
        journey.run(&keep, SetupMode::Complete).await?;
        keep
    };
    journey.finish_removal(&remove).await?;
    for (_, path) in plan::roles(&remove.locations) {
        if path.try_exists()? {
            fs::remove_dir_all(path)?;
        }
    }
    let install = journey.operation(103, OperationKind::Install);
    journey
        .run(
            &install,
            SetupMode::RecoveryField(RecoveryField::WrapperLeaseHeld),
        )
        .await?;
    journey.run(&install, SetupMode::Plan).await?;
    check_starting_state_plan(&journey.request, "continue", "")?;
    let placed = journey.install(&install).await?;
    assert_ne!(placed.record.installed_by.operation_id, remove.operation_id);
    assert!(Path::new(&install.locations.state).is_dir());
    Ok(())
}

async fn check_foreign_file_before_removal() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    let installed = journey
        .install(&journey.operation(101, OperationKind::Install))
        .await?;
    let file = journey.program().join("keep-this.txt");
    write(&file, b"unrelated file")?;
    let active = journey
        .fixture
        .pointer
        .with_file_name(transaction::ACTIVE_FILE);
    let prior = fs::read(&active)?;
    let remove = journey.operation(102, OperationKind::Uninstall);
    let error = journey
        .run(&remove, SetupMode::Complete)
        .await
        .err()
        .context("uninstall with a foreign program file proceeded")?;
    let error = format!("{error:#}");
    ensure!(
        error.contains("removal_not_started:") && error.contains("keep-this.txt"),
        "{error}"
    );
    assert_eq!(
        fs::read(active).context("original active owner disappeared")?,
        prior
    );
    assert_eq!(
        files::read_installation()?
            .context("installation was removed")?
            .record,
        installed.record
    );
    assert_eq!(fs::read(&file)?, b"unrelated file");
    fs::rename(file, journey.program().with_file_name("keep-this.txt"))?;
    journey
        .run(
            &journey.operation(103, OperationKind::Uninstall),
            SetupMode::Complete,
        )
        .await
}

#[tokio::test]
async fn inno_session_releases_on_notice_before_prepared() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(104, OperationKind::Install))
        .await?;
    for stuck in [true, false] {
        PLATFORM.with_borrow(|platform| {
            platform
                .as_ref()
                .unwrap()
                .session_wait
                .replace(Some(SessionWaitProbe {
                    needs_notice: true,
                    stuck,
                    calls: Vec::new(),
                }));
        });
        let remove = journey.operation(105 + u8::from(stuck), OperationKind::Uninstall);
        let result = journey.run(&remove, SetupMode::Complete).await;
        let calls = PLATFORM.with_borrow(|platform| {
            platform
                .as_ref()
                .unwrap()
                .session_wait
                .take()
                .unwrap()
                .calls
        });
        assert_eq!(
            calls.first(),
            Some(&(true, Stage::Admitted, 1)),
            "{result:?}"
        );
        assert!(
            !journey
                .fixture
                .pointer
                .with_file_name(REPLACEMENT_NOTICE_FILE)
                .exists()
        );
        if stuck {
            assert!(format!("{:#}", result.unwrap_err()).contains("removal_not_started"));
            assert!(files::read_installation()?.is_some());
        } else {
            result?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn inno_removal_rechecks_both_installed_images_after_the_drain() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(107, OperationKind::Install))
        .await?;
    PLATFORM.with_borrow(|platform| {
        platform
            .as_ref()
            .unwrap()
            .session_wait
            .replace(Some(SessionWaitProbe {
                needs_notice: false,
                stuck: false,
                calls: Vec::new(),
            }));
    });
    journey
        .run(
            &journey.operation(108, OperationKind::Uninstall),
            SetupMode::Complete,
        )
        .await?;
    let calls = PLATFORM.with_borrow(|platform| {
        platform
            .as_ref()
            .unwrap()
            .session_wait
            .take()
            .unwrap()
            .calls
    });
    assert_eq!(calls.last(), Some(&(true, Stage::Prepared, 2)), "{calls:?}");
    Ok(())
}

#[tokio::test]
async fn cli_removal_reclaims_its_refused_and_settled_recovery_payloads() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    for refused in [true, false] {
        let mut journey = ReinstallJourney::new()?;
        let installed = journey
            .install(&journey.operation(131, OperationKind::Install))
            .await?;
        let mut remove = journey.operation(132, OperationKind::Uninstall);
        remove.requested_by = "airkctl".into();
        let custody = journey
            .fixture
            .pointer
            .with_file_name("removal-operations")
            .join(format!("airk-setup-{}", remove.operation_id));
        airk_ipc::endpoint::prepare_root(custody.parent().unwrap())?;
        airk_ipc::endpoint::prepare_root(&custody)?;
        let copy = custody.join("recovery-program");
        let copy_image = copy.join(&installed.record.executables.airk.path);
        for relative in [
            &installed.record.executables.airk.path,
            &installed.record.executables.airkctl.path,
        ] {
            let file = copy.join(relative);
            airk_ipc::endpoint::prepare_root(file.parent().unwrap().parent().unwrap())?;
            airk_ipc::endpoint::prepare_root(file.parent().unwrap())?;
            write(&file, &fs::read(journey.program().join(relative))?)?;
        }
        write(&custody.join(INVENTORY_FILE), &journey.payload)?;
        journey.request = custody.join("operation.json");
        if refused {
            let foreign = journey.program().join("unrecognized.txt");
            write(&foreign, b"stop before admission")?;
            let error = journey
                .run(&remove, SetupMode::Complete)
                .await
                .err()
                .context("uninstall should refuse")?;
            assert!(format!("{error:#}").contains("removal_not_started"));
            assert!(
                !copy_image.exists(),
                "refused image copy stayed in {}",
                copy.display()
            );
            assert_eq!(fs::read(&foreign)?, b"stop before admission");
        } else {
            let held = fs::OpenOptions::new()
                .read(true)
                .share_mode(3)
                .open(&copy_image)?;
            journey.run(&remove, SetupMode::Complete).await?;
            journey.finish_removal(&remove).await?;
            let receipt =
                files::read_receipt(Path::new(&remove.locations.state), &remove.operation_id)?
                    .context("settled receipt missing")?;
            assert!(receipt.leftovers.iter().any(
                |row| row.item.contains("recovery-program") && row.reason.contains("preserved")
            ));
            assert!(copy_image.is_file());
            drop(held);
            journey.use_wrapper("after-settled-removal")?;
            journey
                .install(&journey.operation(133, OperationKind::Install))
                .await?;
            assert!(
                !copy_image.exists(),
                "settled image copy stayed in {}",
                copy.display()
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn inno_purge_preserves_remade_cache_and_logs_with_content() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    let installed = journey
        .install(&journey.operation(109, OperationKind::Install))
        .await?;
    for path in [
        &installed.record.locations.cache,
        &installed.record.locations.logs,
    ] {
        let path = Path::new(path);
        fs::rename(path, path.with_extension("previous"))?;
    }
    {
        let _start = start_gate(Path::new(&installed.record.locations.state))?;
        for path in [
            &installed.record.locations.cache,
            &installed.record.locations.logs,
        ] {
            write(&Path::new(path).join("preserve.txt"), b"new folder content")?;
        }
    }
    let remove = journey.purge(110).await?;
    let receipt = files::read_receipt(Path::new(&remove.locations.state), &remove.operation_id)?
        .context("purge receipt missing")?;
    assert!(receipt.closed && receipt.failure.is_none());
    for path in [&remove.locations.cache, &remove.locations.logs] {
        assert_eq!(
            fs::read(Path::new(path).join("preserve.txt"))?,
            b"new folder content"
        );
        assert!(
            receipt
                .leftovers
                .iter()
                .any(|entry| entry.item == *path && entry.reason.contains("preserved"))
        );
    }
    Ok(())
}

#[tokio::test]
async fn refused_inno_uninstall_preserves_the_installed_root_guard() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    let installed = journey
        .install(&journey.operation(113, OperationKind::Install))
        .await?;
    let active = journey
        .fixture
        .pointer
        .with_file_name(transaction::ACTIVE_FILE);
    let original = fs::read(&active)?;
    PLATFORM.with_borrow(|platform| {
        platform
            .as_ref()
            .unwrap()
            .session_wait
            .replace(Some(SessionWaitProbe {
                needs_notice: false,
                stuck: true,
                calls: Vec::new(),
            }));
    });
    let error = journey
        .run(
            &journey.operation(114, OperationKind::Uninstall),
            SetupMode::Complete,
        )
        .await
        .err()
        .context("session did not stop")?;
    assert!(format!("{error:#}").contains("removal_not_started"));
    assert_eq!(fs::read(active)?, original);
    let data = Path::new(&installed.record.locations.data);
    fs::rename(data, data.with_extension("previous"))?;
    let error = start_gate(Path::new(&installed.record.locations.state))
        .err()
        .context("startup lost original data guard")?;
    assert!(
        format!("{error:#}").contains("original data folder"),
        "{error:#}"
    );
    Ok(())
}

#[tokio::test]
async fn kept_reinstall_names_the_disappeared_data_folder_and_recovery_step() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(115, OperationKind::Install))
        .await?;
    let keep = journey.operation(116, OperationKind::Uninstall);
    journey.run(&keep, SetupMode::Complete).await?;
    journey.finish_removal(&keep).await?;
    let data = Path::new(&keep.locations.data);
    fs::rename(data, data.with_extension("previous"))?;
    let cache = Path::new(&keep.locations.cache);
    let logs = Path::new(&keep.locations.logs);
    write(&cache.join("kept-cache.txt"), b"old cache")?;
    write(&logs.join("kept-log.txt"), b"old logs")?;
    let install = journey.operation(117, OperationKind::Install);
    for mode in [SetupMode::Plan, SetupMode::Prepare] {
        let error = journey
            .run(&install, mode)
            .await
            .err()
            .context("kept data disappeared")?;
        let error = format!("{error:#}");
        assert!(
            error.contains("data folder")
                && error.contains("Restore")
                && error.contains(&keep.locations.data)
                && error.contains(&keep.locations.state)
                && error.contains(&keep.locations.cache)
                && error.contains(&keep.locations.logs)
                && error.contains("move")
                && error.contains("start fresh")
                && error.contains("loses your saved settings"),
            "{error}"
        );
    }
    // Follow the displayed instructions and keep the same paths in Setup.
    for path in [Path::new(&keep.locations.state), cache, logs] {
        fs::rename(path, path.with_extension("previous"))?;
    }
    journey.run(&install, SetupMode::Plan).await?;
    journey.install(&install).await?;
    assert_eq!(
        fs::read(logs.with_extension("previous").join("kept-log.txt"))?,
        b"old logs"
    );
    assert_eq!(
        fs::read(cache.with_extension("previous").join("kept-cache.txt"))?,
        b"old cache"
    );
    Ok(())
}

#[tokio::test]
async fn settled_inno_removal_preserves_an_ambiguous_path_receipt() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(111, OperationKind::Install))
        .await?;
    let remove = journey.operation(112, OperationKind::Uninstall);
    journey.run(&remove, SetupMode::Complete).await?;
    let receipt = journey.program().join(plan::PATH_RECEIPT);
    write(&receipt, b"interrupted PATH update")?;
    journey.run(&remove, SetupMode::FinishInnoRemoval).await?;
    assert_eq!(fs::read(receipt)?, b"interrupted PATH update");
    assert!(!journey.program().join(HANDOFF_FILE).exists());
    assert!(files::read_installation()?.is_none());
    Ok(())
}

#[tokio::test]
async fn retired_inno_residue_includes_the_original_messages_file() -> Result<()> {
    for purge in [false, true] {
        check_retired_uninstaller_starting_state(purge)
            .await
            .with_context(|| format!("purge={purge}"))?;
    }
    Ok(())
}

async fn check_retired_uninstaller_starting_state(purge: bool) -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(121, OperationKind::Install))
        .await?;
    let remove = if purge {
        journey.purge(122).await?
    } else {
        let keep = journey.operation(122, OperationKind::Uninstall);
        journey.run(&keep, SetupMode::Complete).await?;
        keep
    };
    // Model the stock 1.9.0 wrapper after native completion and before it
    // removed the outer EXE, DAT, MSG, and Windows registration.
    let messages = journey.program().join("unins000.msg");
    let inno_messages = b"Inno Setup Messages (fixture)\r\n";
    write(&messages, inno_messages)?;
    for relative in files::list_files(journey.program())? {
        if !matches!(
            relative.as_str(),
            HANDOFF_FILE | "unins000.exe" | "unins000.dat" | "unins000.msg"
        ) {
            fs::remove_file(journey.program().join(relative))?;
        }
    }
    journey.legacy_removal_folder(&remove)?;
    let install = journey.operation(123, OperationKind::Install);
    let uninstaller = journey.program().join("unins000.exe");
    let data = journey.program().join("unins000.dat");
    journey.run(&install, SetupMode::Plan).await?;
    check_starting_state_plan(&journey.request, "continue", "verified retired uninstaller")?;
    write(&messages, b"unrelated file with an Inno name")?;
    let error = journey
        .run(&install, SetupMode::Plan)
        .await
        .err()
        .context("foreign MSG was accepted")?;
    ensure!(format!("{error:#}").contains("unins000.msg"), "{error:#}");
    assert_eq!(fs::read(&messages)?, b"unrelated file with an Inno name");
    write(&messages, inno_messages)?;
    let sealed_exe = fs::read(&uninstaller)?;
    fs::remove_file(&uninstaller)?;
    let error = journey
        .run(&install, SetupMode::Plan)
        .await
        .err()
        .context("MSG was accepted without the sealed EXE")?;
    assert!(format!("{error:#}").contains("unins000.msg"));
    assert_eq!(fs::read(&messages)?, inno_messages);
    write(&uninstaller, &sealed_exe)?;
    let original = fs::read(&data)?;
    write(&data, b"changed uninstall log")?;
    let error = journey
        .run(&install, SetupMode::Plan)
        .await
        .err()
        .context("changed DAT was accepted")?;
    ensure!(format!("{error:#}").contains("unins000.dat"), "{error:#}");
    assert_eq!(fs::read(&data)?, b"changed uninstall log");
    write(&data, &original)?;
    journey.run(&install, SetupMode::Plan).await?;
    check_starting_state_plan(&journey.request, "continue", "verified retired uninstaller")?;
    assert_eq!(
        fs::read_to_string(journey.request.with_file_name("retired-uninstaller.txt"))?,
        uninstaller.display().to_string()
    );
    assert!(uninstaller.is_file() && data.is_file());
    journey.run(&install, SetupMode::Prepare).await?;
    assert!(!uninstaller.exists() && !data.exists() && !messages.exists());
    Ok(())
}

#[tokio::test]
async fn wholly_removed_inno_program_still_proves_the_registered_folder() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(124, OperationKind::Install))
        .await?;
    let remove = journey.purge(125).await?;
    journey.legacy_removal_folder(&remove)?;
    for relative in files::list_files(journey.program())? {
        fs::remove_file(journey.program().join(relative))?;
    }
    let install = journey.operation(126, OperationKind::Install);
    journey.run(&install, SetupMode::Plan).await?;
    check_starting_state_plan(&journey.request, "continue", "")?;
    assert!(
        !journey
            .request
            .with_file_name("retired-uninstaller.txt")
            .exists()
    );
    assert_eq!(
        fs::read_to_string(
            journey
                .request
                .with_file_name("retired-registration-program.txt")
        )?,
        journey.program().display().to_string()
    );
    Ok(())
}

#[tokio::test]
async fn newer_inno_plan_names_the_original_installer_after_partial_placement() -> Result<()> {
    let mut journey = Journey::new("1.8.216", OperationKind::Upgrade, &[], &[])?;
    journey.prepare("upgrade").await?;
    let relative = &journey.original.record.executables.airk.path;
    let replacement = fs::read(journey.request.parent().unwrap().join(relative))?;
    write(
        &Path::new(&journey.operation.locations.program).join(relative),
        &replacement,
    )?;
    let next_at = journey.operation.expires_unix_ms + 1;
    let folder = journey.request.with_file_name("different-installer");
    let (mut next, path) = stage_candidate(
        &journey.fixture,
        &journey.original.record,
        &folder,
        "1.9.6",
        Incarnation::from_bytes([0x74; 16]),
        OperationKind::Upgrade,
        &[],
    )?;
    next.created_unix_ms = next_at;
    next.expires_unix_ms = next_at + airk_core::install_record::MAX_SETUP_OPERATION_LIFETIME_MS;
    write(&path, &canonical(&next))?;
    journey.request = path;
    PLATFORM.with_borrow(|p| {
        let platform = p.as_ref().unwrap();
        platform.version.set("1.9.6");
        platform.image.replace(folder.join(relative));
        platform.reinstall_time.set(next_at);
    });
    journey.run(SetupMode::Plan).await?;
    let plan = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
    let started = format!("Run the installer you started with (AIRK {VERSION})");
    assert!(plan.contains(&started), "{plan}");

    // The earlier setup still owns the mixed files after the refusal.
    let active = journey.fixture.pointer.with_file_name("active-setup.json");
    let owner = fs::read(&active)?;
    let refusal = format!("{:#}", journey.run(SetupMode::Prepare).await.unwrap_err());
    assert!(refusal.contains(&started), "{refusal}");
    assert!(refusal.contains("download that version again"), "{refusal}");
    assert_eq!(fs::read(active)?, owner);
    Ok(())
}

async fn check_interrupted_inno_starting_state() -> Result<()> {
    let mut journey = Journey::new("1.8.216", OperationKind::Upgrade, &[], &[])?;
    journey.prepare("upgrade").await?;
    let relative = &journey.original.record.executables.airk.path;
    let service = Path::new(&journey.operation.locations.program).join(relative);
    let candidate = fs::read(
        journey
            .request
            .parent()
            .context("package folder")?
            .join(relative),
    )?;
    write(&service, &candidate)?;
    let folder = journey.request.with_file_name("retry-wrapper");
    let (_, incoming) = stage_candidate(
        &journey.fixture,
        &journey.original.record,
        &folder,
        VERSION,
        Incarnation::from_bytes([0x73; 16]),
        OperationKind::Upgrade,
        &[],
    )?;
    journey.request = incoming.with_file_name("operation.json");
    fs::rename(incoming, &journey.request)?;
    PLATFORM.with_borrow(|p| p.as_ref().unwrap().image.replace(folder.join(relative)));
    journey
        .run(SetupMode::RecoveryField(RecoveryField::MatchingInnoRequest))
        .await?;
    let recovery = fs::read_to_string(folder.join("recovery-matching-inno-request.txt"))?;
    assert_eq!(Path::new(&recovery), folder.join("operation-request.json"));
    let result = installer_result(&folder)?;
    assert_eq!(
        (&result["state"], &result["action"]),
        (&json!("reviewed"), &json!("resume"))
    );
    assert_eq!(fs::read(&recovery)?, canonical(&journey.operation));
    journey.request = PathBuf::from(recovery);
    write(&service, b"unknown service")?;
    let error = journey
        .run(SetupMode::Prepare)
        .await
        .err()
        .context("foreign replacement was accepted")?;
    ensure!(format!("{error:#}").contains(relative), "{error:#}");
    assert_eq!(fs::read(&service)?, b"unknown service");
    write(&service, &candidate)?;
    journey.run(SetupMode::Prepare).await?;
    journey.finish().await
}

/// Save a Stop in this state, as `airk service stop` does, or clear it, as
/// `airk service start` does.
fn save_stop(state: &Path, stopped: bool) -> Result<()> {
    use airk_core::service_lifecycle::{LifecycleAction, LifecyclePhase, LifecycleRequest};
    use airk_store::service::registry::ServiceRegistry;
    let instance = Incarnation::from_bytes([0x5a; 16]);
    let mut registry = ServiceRegistry::open(state, instance)?;
    if !stopped {
        return registry.clear_service_stop();
    }
    let (namespace, epoch) = registry.request_epoch()?;
    let request = LifecycleRequest {
        caller: Incarnation::from_bytes([0x5c; 16]),
        key: airk_core::service::RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([0x5b; 16]),
        },
        action: LifecycleAction::Stop,
        expected_instance: instance,
        runtime: Sha256Digest::from_bytes([0x5d; 32]),
        manager: false,
    };
    let record = registry.begin_lifecycle(&request)?;
    registry.advance_lifecycle(&record, LifecyclePhase::Complete)?;
    ensure!(registry.service_explicitly_stopped()?, "no saved Stop");
    Ok(())
}

/// Setup keeps a saved Stop: it starts nothing, and that is a success.
#[tokio::test]
async fn setup_keeps_a_saved_stop() -> Result<()> {
    let starts = || PLATFORM.with_borrow(|p| p.as_ref().unwrap().starts.get());
    let started = |receipt: &SetupReceipt| -> Vec<String> {
        receipt
            .steps
            .iter()
            .filter(|step| matches!(step.phase, SetupPhase::Started | SetupPhase::Healthy))
            .map(|step| step.outcome.clone())
            .collect()
    };
    let note = |journey: &Journey| {
        fs::read_to_string(journey.request.with_file_name("stays-stopped.txt")).ok()
    };
    // Resume before and after the marker has been written. If the user
    // clears Stop before resuming, Setup starts AIRK and removes the marker.
    for (interrupted, starts_it, marker_written) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, true, true),
    ] {
        let journey = Journey::new("1.8.216", OperationKind::Upgrade, &[], &[])?;
        let state = PathBuf::from(&journey.operation.locations.state);
        save_stop(&state, true)?;
        journey.prepare("upgrade").await?;
        journey.place()?;
        if interrupted {
            arm_interruption("started");
            let error = journey.run(SetupMode::Complete).await.unwrap_err();
            assert!(format!("{error:#}").contains("fixture interrupted after started"));
            let receipt = journey.receipt()?;
            assert!(!receipt.closed);
            assert_eq!(started(&receipt), ["stays_stopped"]);
            assert_eq!(note(&journey), None);
        }
        if marker_written {
            // Simulate a process exit during Close, after the marker reaches
            // disk and before the receipt is saved. A returned error instead
            // closes the receipt with a failure.
            let custody =
                airk_process::directory::OpenedDirectory::open(journey.request.parent().unwrap())?;
            airk_ipc::private_record::write_private_at(
                &custody,
                super::STAYS_STOPPED_FILE,
                b"AIRK Service stays stopped, as you chose.",
                512,
                false,
            )?;
            assert_eq!(
                note(&journey).as_deref(),
                Some("AIRK Service stays stopped, as you chose.")
            );
        }
        if starts_it {
            save_stop(&state, false)?;
        }
        journey.run(SetupMode::Complete).await?;
        journey.run(SetupMode::SealInno).await?;
        let receipt = journey.receipt()?;
        assert!(receipt.closed && receipt.failure.is_none());
        assert_eq!(receipt.stays_stopped(), !starts_it);
        assert_eq!(receipt.reached(SetupPhase::Healthy), starts_it);
        assert_eq!(starts(), usize::from(starts_it));
        assert_eq!(
            note(&journey).as_deref(),
            (!starts_it).then_some("AIRK Service stays stopped, as you chose.")
        );
        assert_eq!(effects::saved_stop(&state), !starts_it);
        let (owner, _) =
            transaction::read_active(&journey.fixture.pointer)?.context("settled owner missing")?;
        assert_eq!(owner.stage, Stage::Settled);
    }
    Ok(())
}

async fn check_closed_setup_before_settlement() -> Result<()> {
    let journey = Journey::new("1.8.216", OperationKind::Upgrade, &[], &[])?;
    journey.prepare("upgrade").await?;
    journey.finish().await?;
    let active = journey
        .fixture
        .pointer
        .with_file_name(transaction::ACTIVE_FILE);
    let mut owner: ActiveSetup = serde_json::from_slice(&fs::read(&active)?)?;
    let settled = canonical(&owner);
    owner.stage = Stage::PairPublished;
    owner.sequence -= 1;
    owner
        .validate()
        .map_err(|error| anyhow::anyhow!("{}", error.code()))?;
    write(&active, &canonical(&owner))?;
    let receipt = canonical(&journey.receipt()?);
    journey.run(SetupMode::Complete).await?;
    assert_eq!(fs::read(active)?, settled);
    assert_eq!(canonical(&journey.receipt()?), receipt);
    assert_eq!(
        PLATFORM.with_borrow(|p| p.as_ref().unwrap().starts.get()),
        1
    );
    Ok(())
}

async fn check_closed_removal_before_settlement() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(125, OperationKind::Install))
        .await?;
    // Hold the roots through the successful call so this fixture can restore
    // the pre-settlement stage without also simulating a later root deletion.
    let locations = &journey.fixture.original.record.locations;
    let held = [&locations.data, &locations.cache, &locations.logs]
        .map(|path| airk_process::directory::OpenedDirectory::open(Path::new(path)))
        .into_iter()
        .collect::<std::io::Result<Vec<_>>>()?;
    let remove = journey.purge(126).await?;
    drop(held);
    let active = journey
        .fixture
        .pointer
        .with_file_name(transaction::ACTIVE_FILE);
    let mut owner: ActiveSetup = serde_json::from_slice(&fs::read(&active)?)?;
    let settled = canonical(&owner);
    owner.stage = Stage::RemovalApplied;
    owner.sequence -= 1;
    write(&active, &canonical(&owner))?;
    journey
        .run(
            &remove,
            SetupMode::RecoveryField(RecoveryField::CompletionRequired),
        )
        .await?;
    assert_eq!(
        fs::read(
            journey
                .request
                .with_file_name("recovery-completion-required.txt")
        )?,
        b"false"
    );
    assert_eq!(fs::read(active)?, settled);
    assert!(files::read_installation()?.is_none());
    Ok(())
}

async fn check_newer_installer_after_failed_start() -> Result<()> {
    let mut journey =
        Journey::new_with_version("1.8.216", "1.9.4", OperationKind::Upgrade, &[], &[])?;
    journey.prepare("upgrade").await?;
    journey.place()?;
    PLATFORM.with_borrow(|p| p.as_ref().unwrap().refuse_start.set(true));
    let error = journey
        .run(SetupMode::Complete)
        .await
        .err()
        .context("the fixture start should fail")?;
    ensure!(
        format!("{error:#}").contains("fixture candidate failed to start"),
        "{error:#}"
    );
    let interrupted = journey.operation.operation_id;
    PLATFORM.with_borrow(|p| p.as_ref().unwrap().refuse_start.set(false));
    journey.next_upgrade(VERSION, &[])?;
    journey.run(SetupMode::Plan).await?;
    check_starting_state_plan(&journey.request, "continue", &interrupted.to_string())?;
    journey.run(SetupMode::Prepare).await?;
    journey.finish().await
}

#[tokio::test]
async fn setup_names_a_missing_index_added_with_the_current_defaults_without_queueing_it()
-> Result<()> {
    use airk_catalog_control::catalog_index_setup_control::execute;
    use airk_core::catalog_setup::IndexSetupSelection;
    use airk_core::service::{ControlMethod, ControlResponse, RequestKey};
    use airk_store::service::registry::ServiceRegistry;

    let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
    let state = Path::new(&journey.operation.locations.state);
    let base = journey.fixture.pointer.parent().unwrap().parent().unwrap();
    let data = base.join("current-add-data");
    let source = base.join("current-add-source");
    fs::create_dir(&source)?;
    fs::write(source.join("notes.txt"), b"quartz lighthouse")?;

    let mut registry = if state.join("service-1.4.sqlite3").try_exists()? {
        let namespace = ServiceRegistry::open_saved(state)?.incarnation()?;
        ServiceRegistry::open(state, namespace)?
    } else {
        airk_host::catalog_test_fixture::authority_one(state, Incarnation::from_bytes([0x7a; 16]))?
    };
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let selection = IndexSetupSelection {
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([0x7b; 16]),
        },
        expected_catalog_revision: registry
            .catalog_state()?
            .context("fixture catalog")?
            .revision,
        name: "Notes".into(),
        primary_root: source.to_string_lossy().into_owned(),
        data_root: data.to_string_lossy().into_owned(),
        collection: "current-notes".into(),
        additional_roots: vec![],
        setup_watch: false,
        exclusions: vec![],
        generated_files: None,
    };
    let Some(ControlResponse::CatalogIndexSetupDraft { draft, .. }) = execute(
        &mut registry,
        state,
        &ControlMethod::CatalogIndexSetupDraft { selection },
    )?
    else {
        anyhow::bail!("expected the Add folder review");
    };
    let Some(ControlResponse::CatalogIndexSetupApplied { receipt }) = execute(
        &mut registry,
        state,
        &ControlMethod::CatalogIndexSetupApply { draft },
    )?
    else {
        anyhow::bail!("expected the approved Add folder receipt");
    };
    let project = receipt.request.registration;
    let (namespace, epoch) = registry.saved_request_epoch()?;
    let first = registry.enqueue(
        project.binding,
        Incarnation::from_bytes([0x7c; 16]),
        &RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([0x7d; 16]),
        },
        airk_core::service::JobKind::Index,
    )?;
    let worker = super::kept::rebuild_tests::start(state, &mut registry)?;
    super::kept::rebuild_tests::succeeded(&registry, first).await?;
    drop(worker);
    let previous = registry
        .inspection(project.binding)?
        .context("Add folder publication")?;
    assert!(previous.snapshot.publication.is_some());

    let collection = data.join("collections-1.4").join(&project.collection);
    let removed = base.join("stored-index-offline");
    fs::rename(&collection, &removed)?;
    let advice = "AIRK cannot rebuild the index of \"Notes\" because its stored index folder is missing. After Setup, open AIRK Management, remove the folder, then add it again with a new name.";
    journey.run(SetupMode::Plan).await?;
    let plan = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
    assert!(plan.contains(advice), "{plan}");
    assert!(!plan.contains(super::kept::REBUILD_REQUEST), "{plan}");
    journey.prepare("repair").await?;
    journey.place()?;
    journey.run(SetupMode::Complete).await?;
    let receipt = journey.receipt()?;
    assert!(receipt.failure.is_none());
    assert!(
        super::kept::repair_rebuild_completed_text(&receipt, "\r\n")
            .1
            .contains(advice)
    );
    let finish = fs::read_to_string(journey.request.with_file_name("leftovers-summary.txt"))?;
    assert!(finish.starts_with(advice), "{finish}");
    assert!(queued_rebuild_jobs(state, project.binding)?.is_empty());
    assert!(!collection.try_exists()?);
    assert!(removed.is_dir());
    Ok(())
}

async fn check_index_starting_state(starting_state: &str, disposition: &str) -> Result<()> {
    let journey = Journey::new("1.8.216", OperationKind::Upgrade, &[], &[])?;
    let storage = Path::new(&journey.operation.locations.data).join("collections-1.4/munarium");
    if starting_state == "storage absent" {
        fs::rename(&storage, storage.with_extension("offline"))?;
    } else {
        fs::remove_file(storage.join("active.json"))?;
    }
    journey.run(SetupMode::Plan).await?;
    check_starting_state_plan(&journey.request, disposition, "munarium")?;
    journey.run(SetupMode::Prepare).await?;
    let receipt = journey.receipt()?;
    if starting_state == "storage absent" {
        assert!(receipt.leftovers.iter().any(|item| item.item == "munarium"
            && item.reason == super::kept::INDEX_STORAGE_CANNOT_REBUILD));
        assert!(storage.with_extension("offline").is_dir());
    } else {
        assert!(receipt.leftovers.iter().any(|item| {
            item.item == "munarium"
                && item.reason.starts_with("index at ")
                && item.reason.ends_with(" is unreadable")
        }));
        assert!(!storage.join("active.json").try_exists()?);
        assert_eq!(
            files::read_installation()?
                .context("installed fixture")?
                .pointer,
            journey.original.pointer
        );
    }
    Ok(())
}

fn check_starting_state_plan(request: &Path, expected: &str, message: &str) -> Result<()> {
    let report: Value = serde_json::from_slice(&fs::read(request.with_file_name("plan.json"))?)?;
    let problems = report["location_problems"]
        .as_array()
        .context("location problems")?;
    let blockers = report["blockers"].as_array().context("blockers")?;
    match expected {
        "continue" => ensure!(problems.is_empty() && blockers.is_empty(), "{report}"),
        "refuse" => ensure!(!problems.is_empty() || !blockers.is_empty(), "{report}"),
        _ => unreachable!(),
    }
    let text = fs::read_to_string(request.with_file_name("plan.txt"))?;
    ensure!(text.contains(message), "expected {message:?} in {text}");
    Ok(())
}

#[test]
fn trim_newer_prepare_refuses_an_unrelated_well_formed_failure_archive() -> Result<()> {
    use effects::lifecycle::tests::{Running, Service};

    let mut replacement = Replacement::new()?;
    let operation = replacement.operation.clone();
    let state = PathBuf::from(&operation.locations.state);
    let fail_prepare = |replacement: &Replacement, resume: bool| -> Result<()> {
        let mut service = Service::new(
            SOURCE_201.version,
            SOURCE_201.protocol,
            &replacement.original.record.executables.airk.sha256,
        )?;
        service.shutdown = json!({"status": "failure", "code": "instance_changed"});
        let running = Running::start(replacement.old_state(), service)?;
        let error = if resume {
            replacement.run(SetupMode::Prepare, None)
        } else {
            replacement.prepare()
        }
        .unwrap_err();
        assert!(
            format!("{error:#}").starts_with("service_drain_refused: "),
            "{error:#}"
        );
        assert!(!running.finish()?.1);
        Ok(())
    };
    fail_prepare(&replacement, false)?;
    let first = files::read_receipt(&state, &operation.operation_id)?
        .context("first Prepare failure receipt")?;
    assert!(first.closed && first.failure.is_some());
    let first_bytes = canonical(&first);

    fail_prepare(&replacement, true)?;
    let second = files::read_receipt(&state, &operation.operation_id)?
        .context("second Prepare failure receipt")?;
    assert!(second.closed && second.failure.is_some());
    let failure_path = state.join("setup/failures");
    let archived = failure_path.join(format!(
        "{}-{}.json",
        operation.operation_id,
        files::digest_bytes(&first_bytes),
    ));
    assert_eq!(fs::read(&archived)?, first_bytes);

    let mut other_operation = operation.clone();
    other_operation.operation_id = Incarnation::from_bytes([0xcd; 16]);
    let mut unrelated = first.clone();
    unrelated.operation_id = other_operation.operation_id;
    unrelated.operation_sha256 = files::digest_bytes(&canonical(&other_operation));
    let unrelated_bytes = canonical(&unrelated);
    SetupReceipt::decode(&unrelated_bytes).map_err(|error| anyhow::anyhow!("{error:?}"))?;

    let mut wrong_digest = first;
    wrong_digest.operation_sha256 = unrelated.operation_sha256;
    let wrong_digest_bytes = canonical(&wrong_digest);
    let archive_name = |id, bytes: &[u8]| format!("{id}-{}.json", files::digest_bytes(bytes));
    let active = replacement
        .fixture
        .pointer
        .with_file_name("active-setup.json");
    let old_owner = fs::read(&active)?;
    let inventory_path = state.join("setup/prior-inventories");
    let inventory_bytes =
        fs::read(Path::new(&replacement.original.record.locations.program).join(INVENTORY_FILE))?;
    let records = [
        (
            failure_path.clone(),
            archive_name(unrelated.operation_id, &unrelated_bytes),
            unrelated_bytes.clone(),
            airk_core::install_record::MAX_SETUP_RECEIPT_BYTES,
        ),
        (
            failure_path,
            archive_name(operation.operation_id, &wrong_digest_bytes),
            wrong_digest_bytes,
            airk_core::install_record::MAX_SETUP_RECEIPT_BYTES,
        ),
        (
            state.join("setup"),
            format!("{}.json", unrelated.operation_id),
            unrelated_bytes,
            airk_core::install_record::MAX_SETUP_RECEIPT_BYTES,
        ),
        (
            inventory_path,
            format!("{}.json", unrelated.operation_id),
            inventory_bytes,
            airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
        ),
    ];

    replacement.next_package("1.9.203", 0xab, false)?;
    for (directory, name, bytes, limit) in records {
        if !directory.exists() {
            let parent = OpenedDirectory::open(directory.parent().context("record parent")?)?;
            airk_ipc::endpoint::create_root_at(
                &parent,
                directory.file_name().context("record directory")?,
            )?;
        }
        let folder = OpenedDirectory::open(&directory)?;
        airk_ipc::private_record::write_private_at(&folder, &name, &bytes, limit, false)?;
        drop(folder);
        let path = directory.join(name);

        let refusal = replacement.prepare();
        assert_eq!(fs::read(&path)?, bytes);
        assert_eq!(fs::read(&archived)?, first_bytes);
        let error = refusal.expect_err("newer Prepare admitted an unrelated well-formed record");
        assert!(
            format!("{error:#}").contains("fresh_location_occupied: state location"),
            "{path:?}: {error:#}"
        );
        assert_eq!(fs::read(&active)?, old_owner);
        fs::remove_file(path)?;
    }
    replacement.prepare()?;
    assert_eq!(fs::read(&archived)?, first_bytes);
    let (owner, _) =
        transaction::read_active(&replacement.fixture.pointer)?.context("new owner missing")?;
    assert_eq!(owner.operation, replacement.operation);

    replacement.next_package("1.9.204", 0xac, true)?;
    replacement.prepare()?;
    assert_eq!(fs::read(archived)?, first_bytes);
    let (owner, _) =
        transaction::read_active(&replacement.fixture.pointer)?.context("newer owner missing")?;
    assert_eq!(owner.operation, replacement.operation);
    Ok(())
}

fn set_fixture_uninstall_registration(
    raw: Option<inno::registration::RawRegistration>,
    probe: Option<inno::registration::PathProbe>,
) {
    PLATFORM.with_borrow(|platform| {
        *platform
            .as_ref()
            .unwrap()
            .uninstall_registration
            .borrow_mut() = (raw, probe);
    });
}

fn stock_app_key(program: &Path) -> inno::registration::RawRegistration {
    let p = display_path(program);
    let cmd = format!("\"{p}\\unins000.exe\"");
    inno::registration::RawRegistration {
        display_name: Some("AIRK Service".into()),
        publisher: Some("Ioka LLC".into()),
        app_path: Some(format!("{p}\\")),
        uninstall_string: Some(cmd.clone()),
        quiet_uninstall_string: Some(format!("{cmd} /SILENT")),
        subkeys: Vec::new(),
    }
}

fn fresh_inno_fixture() -> Result<(Fixture, PathBuf, PathBuf, Vec<u8>, SetupOperation, PathBuf)> {
    let mut base = fixture(false)?;
    // Remove pre-seeded installed files and pointer to simulate a fresh / hand-deleted machine.
    let _ = fs::remove_file(&base.pointer);
    let _ = fs::remove_file(base.pointer.with_file_name("active-setup.json"));
    for role_path in [
        &base.original.record.locations.program,
        &base.original.record.locations.data,
        &base.original.record.locations.state,
        &base.original.record.locations.cache,
        &base.original.record.locations.logs,
    ] {
        let p = Path::new(role_path);
        if p.exists() {
            let _ = fs::remove_dir_all(p);
        }
    }
    let stage = base.pointer.with_file_name("fresh-package");
    let inventory = package(
        &stage,
        &base.original.record,
        VERSION,
        b"fresh-inno-image",
        &[],
    )?;
    base.operation.requested_by = "inno".into();
    let mut operation = operation_for(&base, OperationKind::Install, &inventory);
    operation.operation_id = Incarnation::from_bytes([0xe1; 16]);
    operation.options.login_startup = false;
    operation.options.start = true;
    operation.options.skip_path_alias_check = true;
    let op_dir = stage.join("op");
    airk_ipc::endpoint::prepare_root(&op_dir)?;
    write(&op_dir.join(INVENTORY_FILE), &inventory)?;
    let request = op_dir.join("operation.json");
    write(&request, &canonical(&operation))?;
    let image = stage.join(&base.original.record.executables.airk.path);
    Ok((base, stage, image, inventory, operation, request))
}

async fn run_inno_test_request(operation: PathBuf, mode: SetupMode) -> Result<()> {
    run_with(
        SetupRequest {
            operation,
            mode,
            wrapper_script: None,
            wrapper_silent: true,
            confirm_settings_reset: false,
            cli_alias: None,
            cli_alias_search_path: None,
            managed_placement: None,
            wait_until: None,
        },
        clock,
    )
    .await
}

#[tokio::test(flavor = "current_thread")]
async fn orphaned_uninstall_entry_allows_fresh_install_discloses_once_and_cleans_leftover_login_task()
-> Result<()> {
    let (base, stage, image, _inventory, operation, request) = fresh_inno_fixture()?;
    let scope = scoped_platform(&base, image);
    let deleted_program = base
        .pointer
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("deleted-airk-program");
    assert!(!deleted_program.exists());
    set_fixture_uninstall_registration(Some(stock_app_key(&deleted_program)), None);

    let old_id = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let foreign_id = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let deleted_airk = deleted_program.join("bin").join("airk.exe");
    scope.tasks.set(
        &format!("airk-service-{old_id}"),
        deleted_airk.to_str().unwrap(),
        &format!("\"__airk_role\" \"service-login\" \"--install-id\" \"{old_id}\""),
    );
    scope.tasks.set(
        &format!("airk-service-{foreign_id}"),
        deleted_airk.to_str().unwrap(),
        &format!("\"__airk_role\" \"service-login\" \"--install-id\" \"{foreign_id}\" \"--other\""),
    );

    // 1. Plan: allowed, 1-sentence disclosure (no generic absence line), no blockers, no new plan.json fields, no unproven_preserved AppKey.
    run_inno_test_request(request.clone(), SetupMode::Plan).await?;
    let op_dir = request.parent().unwrap();
    let plan_txt = fs::read_to_string(op_dir.join("plan.txt"))?;
    let expected_disclosure = format!(
        "AIRK found a leftover Windows uninstall entry for a deleted AIRK installation at {}, so Setup will replace it and remove any leftover AIRK sign-in task, PATH entry, or shortcut for that folder.",
        display_path(&deleted_program)
    );
    assert!(plan_txt.contains(&expected_disclosure), "{plan_txt}");
    assert!(
        !plan_txt.contains("No earlier AIRK installation was found."),
        "orphaned entry review must not also print the absence sentence: {plan_txt}"
    );
    let plan_json: Value = serde_json::from_slice(&fs::read(op_dir.join("plan.json"))?)?;
    assert_eq!(plan_json["blockers"], json!([]));
    assert!(plan_json.get("orphaned_registration").is_none());
    let leftovers = plan_json["leftovers"].as_array().unwrap();
    assert!(
        !leftovers
            .iter()
            .any(|item| item["item"] == inno::registration::APP_KEY_FULL),
        "orphaned AppKey must not be listed as unproven_preserved: {leftovers:?}"
    );

    // 2. Prepare succeeds with orphaned AppKey present.
    run_inno_test_request(request.clone(), SetupMode::Prepare).await?;

    // 3. Simulate Inno deleting AppKey & placing the payload + uninstaller pair, then run Complete.
    set_fixture_uninstall_registration(None, None);
    let dest = Path::new(&operation.locations.program);
    for relative in [
        base.original.record.executables.airk.path.as_str(),
        base.original.record.executables.airkctl.path.as_str(),
        INVENTORY_FILE,
    ] {
        let target = dest.join(relative);
        airk_ipc::endpoint::prepare_root(target.parent().unwrap())?;
        write(&target, &fs::read(stage.join(relative))?)?;
    }
    write(&dest.join("unins000.exe"), b"fixture-unins-exe")?;
    write(&dest.join("unins000.dat"), b"fixture-unins-dat")?;
    run_inno_test_request(request.clone(), SetupMode::Complete).await?;

    let state = Path::new(&operation.locations.state);
    let receipt =
        files::read_receipt(state, &operation.operation_id)?.context("receipt missing")?;
    assert!(receipt.closed && receipt.failure.is_none());
    // Leftover orphaned login task was removed even though login_startup = false; foreign task stayed.
    let remaining_tasks = scope.tasks.entries();
    assert!(
        !remaining_tasks.contains_key(&format!("airk-service-{old_id}")),
        "orphaned login task should have been removed: {remaining_tasks:?}"
    );
    assert!(
        remaining_tasks.contains_key(&format!("airk-service-{foreign_id}")),
        "foreign login task must be preserved: {remaining_tasks:?}"
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn uninstall_registration_refusals_block_plan_and_prepare_and_named_missing_drive_action_unblocks()
-> Result<()> {
    let (base, _stage, image, _inventory, _operation, request) = fresh_inno_fixture()?;
    let _scope = scoped_platform(&base, image);
    let op_dir = request.parent().unwrap();

    // Case 1: Disconnected drive.
    set_fixture_uninstall_registration(
        Some(stock_app_key(Path::new(r"E:\AIRK\program"))),
        Some(inno::registration::PathProbe::DriveDisconnected { drive: "E:".into() }),
    );
    run_inno_test_request(request.clone(), SetupMode::Plan).await?;
    let plan_json: Value = serde_json::from_slice(&fs::read(op_dir.join("plan.json"))?)?;
    let blocker = plan_json["blockers"][0].as_str().unwrap().to_owned();
    assert!(
        blocker.starts_with("installation_drive_disconnected:"),
        "{blocker}"
    );
    assert!(blocker.contains("no longer exists"), "{blocker}");
    assert!(blocker.contains("Remove-Item"), "{blocker}");
    let prepare_err = run_inno_test_request(request.clone(), SetupMode::Prepare)
        .await
        .expect_err("Prepare must refuse disconnected drive");
    assert!(format!("{prepare_err:#}").contains("installation_drive_disconnected"));

    // Case 2: Unreadable folder.
    set_fixture_uninstall_registration(
        Some(stock_app_key(Path::new(r"C:\Locked\AIRK"))),
        Some(inno::registration::PathProbe::Unreadable {
            detail: "Access is denied.".into(),
        }),
    );
    run_inno_test_request(request.clone(), SetupMode::Plan).await?;
    let plan_json: Value = serde_json::from_slice(&fs::read(op_dir.join("plan.json"))?)?;
    assert!(
        plan_json["blockers"][0]
            .as_str()
            .unwrap()
            .starts_with("installation_folder_unreadable:")
    );

    // Case 3: Foreign / altered uninstall entry.
    let mut foreign = stock_app_key(Path::new(r"C:\Deleted\AIRK"));
    foreign.uninstall_string = Some(r#""C:\Deleted\AIRK\other.exe""#.into());
    set_fixture_uninstall_registration(
        Some(foreign),
        Some(inno::registration::PathProbe::DefinitelyMissing),
    );
    run_inno_test_request(request.clone(), SetupMode::Plan).await?;
    let plan_json: Value = serde_json::from_slice(&fs::read(op_dir.join("plan.json"))?)?;
    assert!(
        plan_json["blockers"][0]
            .as_str()
            .unwrap()
            .starts_with("uninstall_registration_unproven:")
    );

    // Case 4: Follow the action named in Case 1 (remove AppKey because drive E: no longer exists).
    // Now Plan has zero blockers and Prepare succeeds.
    set_fixture_uninstall_registration(None, None);
    run_inno_test_request(request.clone(), SetupMode::Plan).await?;
    let plan_json: Value = serde_json::from_slice(&fs::read(op_dir.join("plan.json"))?)?;
    assert_eq!(plan_json["blockers"], json!([]));
    run_inno_test_request(request.clone(), SetupMode::Prepare).await?;
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn drive_disconnect_between_review_and_second_plan_surfaces_disconnected_refusal()
-> Result<()> {
    let (base, _stage, image, _inventory, _operation, request) = fresh_inno_fixture()?;
    let _scope = scoped_platform(&base, image);
    let op_dir = request.parent().unwrap();

    // 1. Initial review: E:\AIRK\program is proved gone on a connected drive.
    set_fixture_uninstall_registration(
        Some(stock_app_key(Path::new(r"E:\AIRK\program"))),
        Some(inno::registration::PathProbe::DefinitelyMissing),
    );
    run_inno_test_request(request.clone(), SetupMode::Plan).await?;
    let plan_json: Value = serde_json::from_slice(&fs::read(op_dir.join("plan.json"))?)?;
    assert_eq!(plan_json["blockers"], json!([]));
    let first_plan_txt = fs::read_to_string(op_dir.join("plan.txt"))?;
    assert!(
        first_plan_txt.contains("leftover Windows uninstall entry for a deleted AIRK installation"),
        "{first_plan_txt}"
    );

    // 2. Drive E: disconnects between review and clicking Install; Inno runs the
    //    second --plan under the lease before PlacementRegistrationAllowed and
    //    surfaces plan.txt when plan-has-blockers is true.
    set_fixture_uninstall_registration(
        Some(stock_app_key(Path::new(r"E:\AIRK\program"))),
        Some(inno::registration::PathProbe::DriveDisconnected { drive: "E:".into() }),
    );
    run_inno_test_request(request.clone(), SetupMode::Plan).await?;
    let second_plan_json: Value = serde_json::from_slice(&fs::read(op_dir.join("plan.json"))?)?;
    let blockers = second_plan_json["blockers"].as_array().unwrap();
    assert_eq!(blockers.len(), 1, "{blockers:?}");
    assert!(
        blockers[0]
            .as_str()
            .unwrap()
            .starts_with("installation_drive_disconnected:"),
        "{blockers:?}"
    );
    let plan_txt = fs::read_to_string(op_dir.join("plan.txt"))?;
    assert!(
        plan_txt.contains("installation_drive_disconnected:"),
        "{plan_txt}"
    );
    assert!(plan_txt.contains("Remove-Item"), "{plan_txt}");
    assert!(
        !plan_txt.contains("Finish the original Windows uninstall"),
        "{plan_txt}"
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn saved_unfinished_removal_keeps_protection_even_with_orphaned_uninstall_entry() -> Result<()>
{
    let base = fixture(false)?;
    let mut removal_op = base.operation.clone();
    removal_op.kind = OperationKind::Uninstall;
    removal_op.requested_by = "inno".into();
    let _owner = transaction::Owner::admit(
        &base.pointer,
        &removal_op,
        clock(),
        Some(&Installed {
            pointer: base.original.pointer.clone(),
            record: base.original.record.clone(),
        }),
        None,
        None,
        None,
    )?;
    // Now prepare a fresh install request with a stock orphaned AppKey on a deleted path.
    let stage = base.pointer.with_file_name("fresh-package-2");
    let inventory = package(
        &stage,
        &base.original.record,
        VERSION,
        b"fresh-inno-image-2",
        &[],
    )?;
    let mut install_op = operation_for(&base, OperationKind::Install, &inventory);
    install_op.requested_by = "inno".into();
    install_op.operation_id = Incarnation::from_bytes([0xe2; 16]);
    let op_dir = stage.join("op");
    airk_ipc::endpoint::prepare_root(&op_dir)?;
    write(&op_dir.join(INVENTORY_FILE), &inventory)?;
    let request = op_dir.join("operation.json");
    write(&request, &canonical(&install_op))?;
    let image = stage.join(&base.original.record.executables.airk.path);
    let _scope = scoped_platform(&base, image);
    let deleted_program = base
        .pointer
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("other-deleted-airk");
    set_fixture_uninstall_registration(Some(stock_app_key(&deleted_program)), None);

    run_inno_test_request(request.clone(), SetupMode::Plan).await?;
    let plan_json: Value = serde_json::from_slice(&fs::read(op_dir.join("plan.json"))?)?;
    let blockers = plan_json["blockers"].as_array().unwrap();
    assert!(
        blockers.iter().any(|b| b
            .as_str()
            .unwrap_or("")
            .starts_with("clean_break_removal_incomplete:")),
        "saved unfinished removal must keep its refusal: {blockers:?}"
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn saved_unfinished_install_blocks_plan_before_uninstall_entry_deletion() -> Result<()> {
    let (base, stage, image, inventory, operation, request) = fresh_inno_fixture()?;
    let _scope = scoped_platform(&base, image);
    // 1. Run Prepare on an earlier fresh Inno install so active-setup.json is unsettled (Target::Place).
    run_inno_test_request(request.clone(), SetupMode::Prepare).await?;

    // 2. Now a second Inno installer arrives with a fresh operation ID and sees a stock orphaned AppKey.
    let mut second_op = operation.clone();
    second_op.operation_id = Incarnation::from_bytes([0xe3; 16]);
    second_op.created_unix_ms = clock();
    second_op.expires_unix_ms = clock() + 600_000;
    let second_dir = stage.join("op-second");
    airk_ipc::endpoint::prepare_root(&second_dir)?;
    write(&second_dir.join(INVENTORY_FILE), &inventory)?;
    let second_request = second_dir.join("operation.json");
    write(&second_request, &canonical(&second_op))?;

    let deleted_program = base
        .pointer
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("deleted-before-unfinished-install");
    assert!(!deleted_program.exists());
    set_fixture_uninstall_registration(Some(stock_app_key(&deleted_program)), None);

    // Plan must report installation_in_progress as a blocker so Inno raises before DeleteRetiredRegistration.
    run_inno_test_request(second_request.clone(), SetupMode::Plan).await?;
    let plan_json: Value = serde_json::from_slice(&fs::read(second_dir.join("plan.json"))?)?;
    let blockers = plan_json["blockers"].as_array().unwrap();
    assert!(
        blockers.iter().any(|b| b
            .as_str()
            .unwrap_or("")
            .starts_with("installation_in_progress:")),
        "saved unfinished install must block Plan before uninstall key deletion: {blockers:?}"
    );
    // Prepare must also refuse with installation_in_progress.
    let prepare_err = run_inno_test_request(second_request, SetupMode::Prepare)
        .await
        .expect_err("Prepare must refuse when another unfinished install owns setup");
    assert!(
        format!("{prepare_err:#}").contains("installation_in_progress"),
        "{prepare_err:#}"
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn saved_unfinished_install_allows_replanning_same_operation_and_blocks_second_operation()
-> Result<()> {
    let (base, stage, image, inventory, operation, request) = fresh_inno_fixture()?;
    let _scope = scoped_platform(&base, image);
    let op_dir = request.parent().unwrap();
    run_inno_test_request(request.clone(), SetupMode::Prepare).await?;

    // Re-planning the exact saved operation itself must NOT add installation_in_progress.
    run_inno_test_request(request.clone(), SetupMode::Plan).await?;
    let same_plan: Value = serde_json::from_slice(&fs::read(op_dir.join("plan.json"))?)?;
    let same_blockers = same_plan["blockers"].as_array().unwrap();
    assert!(
        !same_blockers.iter().any(|b| b
            .as_str()
            .unwrap_or("")
            .starts_with("installation_in_progress:")),
        "re-planning the saved operation itself must not block with installation_in_progress: {same_blockers:?}"
    );

    // Planning a second operation while the first is unfinished MUST block.
    let mut second_op = operation.clone();
    second_op.operation_id = Incarnation::from_bytes([0xe4; 16]);
    second_op.created_unix_ms = clock();
    second_op.expires_unix_ms = clock() + 600_000;
    let second_dir = stage.join("op-second-same-check");
    airk_ipc::endpoint::prepare_root(&second_dir)?;
    write(&second_dir.join(INVENTORY_FILE), &inventory)?;
    let second_request = second_dir.join("operation.json");
    write(&second_request, &canonical(&second_op))?;
    run_inno_test_request(second_request, SetupMode::Plan).await?;
    let second_plan: Value = serde_json::from_slice(&fs::read(second_dir.join("plan.json"))?)?;
    let second_blockers = second_plan["blockers"].as_array().unwrap();
    assert!(
        second_blockers.iter().any(|b| b
            .as_str()
            .unwrap_or("")
            .starts_with("installation_in_progress:")),
        "a second operation must block with installation_in_progress: {second_blockers:?}"
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn missing_uninstaller_or_handoff_offers_repair_not_reuse_and_restores_custody() -> Result<()>
{
    let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
    let program = PathBuf::from(&journey.original.record.locations.program);
    let wrapper = journey.request.parent().unwrap();
    // Seed a review request with identical payload inventory so a healthy install offers `reuse`.
    let review_dir = wrapper.with_file_name("row6-review");
    airk_ipc::endpoint::prepare_root(&review_dir)?;
    let installed_inventory = fs::read(program.join(INVENTORY_FILE))?;
    write(&review_dir.join(INVENTORY_FILE), &installed_inventory)?;
    // Also copy the exact original binaries into review_dir so authorize_image passes.
    let original_airk = program.join(&journey.original.record.executables.airk.path);
    let original_cli = program.join(&journey.original.record.executables.airkctl.path);
    for (rel, src) in [
        (
            &journey.original.record.executables.airk.path,
            &original_airk,
        ),
        (
            &journey.original.record.executables.airkctl.path,
            &original_cli,
        ),
    ] {
        let dest = review_dir.join(rel);
        airk_ipc::endpoint::prepare_root(dest.parent().unwrap())?;
        fs::copy(src, &dest)?;
    }
    let mut op = operation_for(
        &journey.fixture,
        OperationKind::Install,
        &installed_inventory,
    );
    op.operation_id = Incarnation::from_bytes([0xf1; 16]);
    let request = review_dir.join("operation-request.json");
    write(&request, &canonical(&op))?;
    PLATFORM.with_borrow(|p| {
        p.as_ref()
            .unwrap()
            .image
            .replace(review_dir.join(&journey.original.record.executables.airk.path));
    });
    let run_review = || {
        run_with_placement(
            managed_fixture_request(request.clone(), SetupMode::Plan),
            clock,
            Some(ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [true; 4],
                program_explicit: false,
            }),
            true,
        )
    };

    // Baseline healthy installation offers `reuse`.
    run_review().await?;
    assert_eq!(
        fs::read_to_string(review_dir.join("plan-action.txt"))?,
        "reuse\n"
    );
    assert_eq!(
        fs::read_to_string(review_dir.join("plan-has-blockers.txt"))?,
        "false\n"
    );

    // 1. Delete unins000.exe -> must offer `repair`, NOT `reuse`, with zero blockers.
    let saved_unins = fs::read(program.join("unins000.exe"))?;
    fs::remove_file(program.join("unins000.exe"))?;
    run_review().await?;
    assert_eq!(
        fs::read_to_string(review_dir.join("plan-action.txt"))?,
        "repair\n",
        "missing unins000.exe must offer repair, not reuse"
    );
    assert_eq!(
        fs::read_to_string(review_dir.join("plan-has-blockers.txt"))?,
        "false\n",
        "missing unins000.exe must not block repair: {}",
        fs::read_to_string(review_dir.join("plan.json"))?
    );

    // 2. Restore unins000.exe, delete wrapper-handoff.json -> must offer `repair`, zero blockers.
    write(&program.join("unins000.exe"), &saved_unins)?;
    let saved_handoff = fs::read(program.join(HANDOFF_FILE))?;
    fs::remove_file(program.join(HANDOFF_FILE))?;
    run_review().await?;
    assert_eq!(
        fs::read_to_string(review_dir.join("plan-action.txt"))?,
        "repair\n",
        "missing wrapper-handoff.json must offer repair, not reuse"
    );
    assert_eq!(
        fs::read_to_string(review_dir.join("plan-has-blockers.txt"))?,
        "false\n",
        "missing wrapper-handoff.json must not block repair: {}",
        fs::read_to_string(review_dir.join("plan.json"))?
    );

    // 3. Present tampered wrapper-handoff.json MUST still refuse with inno_custody_unverified.
    write(&program.join(HANDOFF_FILE), b"{not valid handoff}")?;
    run_review().await?;
    assert_eq!(
        fs::read_to_string(review_dir.join("plan-has-blockers.txt"))?,
        "true\n"
    );
    let plan_json: Value = serde_json::from_slice(&fs::read(review_dir.join("plan.json"))?)?;
    assert!(
        plan_json["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b.as_str().unwrap_or("").contains("inno_custody_unverified")),
        "tampered wrapper-handoff.json must refuse: {plan_json}"
    );

    // 4. Present tampered unins000.exe (with valid handoff) MUST still refuse.
    write(&program.join(HANDOFF_FILE), &saved_handoff)?;
    write(&program.join("unins000.exe"), b"tampered uninstaller")?;
    run_review().await?;
    assert_eq!(
        fs::read_to_string(review_dir.join("plan-has-blockers.txt"))?,
        "true\n"
    );
    let plan_json: Value = serde_json::from_slice(&fs::read(review_dir.join("plan.json"))?)?;
    assert!(
        plan_json["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b.as_str().unwrap_or("").contains("inno_custody_unverified")),
        "tampered unins000.exe must refuse: {plan_json}"
    );
    Ok(())
}

fn first_unused_windows_drive() -> Option<String> {
    ('D'..='Z')
        .rev()
        .map(|letter| format!("{letter}:"))
        .find(|drive| !Path::new(&format!("{drive}\\")).exists())
}

fn register_real_indexed_folder(
    control: &Path,
    data_root: &Path,
    source_root: &Path,
    collection: &str,
    file_name: &str,
    content: &[u8],
) -> Result<(airk_core::service::ProjectRegistration, PathBuf)> {
    let registration = register_folder(
        control,
        data_root,
        source_root,
        collection,
        file_name,
        content,
    )?;
    let canonical_data = data_root.canonicalize()?;
    let kernel = airk_kernel::Kernel::open_service_collection(
        &source_root.canonicalize()?,
        Some(canonical_data.clone()),
        collection,
    )?;
    kernel.index_service_sources()?;
    drop(kernel);
    let col_dir = canonical_data.join("collections-1.4").join(collection);
    let mut db_path = None;
    for entry in fs::read_dir(col_dir.join("incarnations"))? {
        let candidate = entry?.path().join(airk_store::index::DATABASE_FILE);
        if candidate.is_file() {
            db_path = Some(candidate);
            break;
        }
    }
    let db_path = db_path.context("indexed database missing")?;
    Ok((registration, db_path))
}

fn register_folder(
    control: &Path,
    data_root: &Path,
    source_root: &Path,
    collection: &str,
    file_name: &str,
    content: &[u8],
) -> Result<airk_core::service::ProjectRegistration> {
    use airk_core::service::ProjectRegistration;
    use airk_store::service::{
        ServiceLease, data_scope,
        registry::{ServiceRegistry, catalog::genesis::CatalogGenesis},
    };

    airk_ipc::endpoint::prepare_root(source_root)?;
    airk_ipc::endpoint::prepare_root(control)?;
    airk_ipc::endpoint::prepare_root(data_root)?;
    write(&source_root.join(file_name), content)?;
    if !control.join("service-1.4.sqlite3").exists() {
        let mut genesis = CatalogGenesis::begin(
            ServiceLease::acquire(control)?,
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
    let namespace = ServiceRegistry::open_saved(control)?.incarnation()?;
    if !data_root.join("collections-1.4").exists()
        || data_root.join("service-data-1.4.owner.json").exists()
    {
        let _bound = data_scope::bind(data_root, control, namespace)?;
    }
    let canonical_source = source_root.canonicalize()?;
    let canonical_data = data_root.canonicalize()?;
    let registration = ProjectRegistration::new(
        canonical_source.to_string_lossy().into_owned(),
        canonical_data.to_string_lossy().into_owned(),
        collection.into(),
    )?;
    let db = rusqlite::Connection::open(control.join("service-1.4.sqlite3"))?;
    let binding_str = registration.binding.to_string();
    let idx_digest = files::digest_bytes(format!("idx:{collection}").as_bytes());
    let index_id = format!("idx_{}", &idx_digest.to_string()[..32]);
    let src_digest = files::digest_bytes(format!("src:{collection}").as_bytes());
    let source_id = format!("src_{}", &src_digest.to_string()[..32]);
    db.execute(
        "INSERT INTO projects(binding,payload,epoch,paused,registered) VALUES(?1,?2,1,0,1)",
        rusqlite::params![&binding_str, serde_json::to_vec(&registration)?],
    )?;
    db.execute(
        "INSERT INTO index_definitions(id,legacy_binding,active_registration,backing_root,data_root,namespace,collection,name,definition_revision,source_revision,tombstone,policy_epoch,source_import_state) VALUES(?1,?2,?2,?3,?4,'collections-1.4',?5,?6,1,1,0,0,'complete')",
        rusqlite::params![
            &index_id,
            &binding_str,
            &registration.root,
            &registration.data_root,
            &registration.collection,
            collection,
        ],
    )?;
    db.execute(
        "INSERT INTO index_sources(id,index_id,canonical_path,owner,enabled) VALUES(?1,?2,?3,1,1)",
        rusqlite::params![&source_id, &index_id, &registration.root],
    )?;
    Ok(registration)
}

/// Give the historical fixture the saved inspection produced by a real scan.
fn record_fixture_index_inspection(
    control: &Path,
    registration: &airk_core::service::ProjectRegistration,
) -> Result<()> {
    use airk_core::service::{JobKind, JobOutcome, WorkerIdentity};
    use airk_kernel::{Kernel, service_broker::new_instance_id};
    use airk_store::service::{ProjectLease, registry::ServiceRegistry};

    let namespace = ServiceRegistry::open_saved(control)?.incarnation()?;
    let mut registry = ServiceRegistry::open(control, namespace)?;
    let mut lease = ProjectLease::acquire(control, registration.binding)?;
    let epoch = registry.admit_worker(&mut lease)?;
    let inspect = registry.enqueue_internal(
        registration.binding,
        namespace,
        JobKind::Inspect,
        new_instance_id()?,
    )?;
    let job = registry
        .claim_job(&lease)?
        .context("fixture inspection was not claimed")?;
    assert_eq!(job.id, inspect.id);
    let snapshot = Kernel::open_service_collection_for_diagnostics(
        Path::new(&registration.root),
        Some(PathBuf::from(&registration.data_root)),
        &registration.collection,
    )?
    .with_expected_source_policy(None)?
    .inspect_service(registration.binding)?;
    registry.record_inspection(
        &lease,
        WorkerIdentity {
            project: registration.binding,
            service: namespace,
            worker: new_instance_id()?,
            fencing_generation: epoch,
        },
        job.id,
        clock(),
        &snapshot,
    )?;
    registry.complete_job(
        &lease,
        job.id,
        JobOutcome::Succeeded {
            revision: snapshot.publication,
        },
    )?;
    Ok(())
}

fn queued_rebuild_jobs(
    control: &Path,
    binding: airk_core::service::ProjectBinding,
) -> Result<Vec<Sha256Digest>> {
    use airk_core::service::JobKind;
    use airk_store::service::registry::ServiceRegistry;
    let saved = ServiceRegistry::open_saved(control)?;
    let jobs = saved.queued_jobs_observation(binding, 32)?;
    Ok(jobs
        .into_iter()
        .filter(|job| job.kind == JobKind::Rebuild)
        .map(|job| job.id)
        .collect())
}

fn snapshot_tree_bytes(root: &Path) -> Result<std::collections::BTreeMap<PathBuf, Vec<u8>>> {
    let mut out = std::collections::BTreeMap::new();
    fn visit(
        base: &Path,
        dir: &Path,
        out: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>,
    ) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                visit(base, &path, out)?;
            } else if entry.file_type()?.is_file() {
                out.insert(path.strip_prefix(base)?.to_path_buf(), fs::read(&path)?);
            }
        }
        Ok(())
    }
    visit(root, root, &mut out)?;
    Ok(out)
}

#[tokio::test(flavor = "current_thread")]
async fn deleted_program_and_partial_program_repair_rules() -> Result<()> {
    // (a) Full <program> deleted with settled active-setup.json -> repair keeps exact index bytes.
    {
        let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
        let program = PathBuf::from(&journey.original.record.locations.program);
        let data = PathBuf::from(&journey.original.record.locations.data);
        let retained_snapshot_before = snapshot_tree_bytes(&data)?;
        fs::remove_dir_all(&program)?;
        assert!(!program.exists());

        journey.run(SetupMode::Plan).await?;
        let report: Value =
            serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
        assert_eq!(report["kind"], "repair");
        assert_eq!(report["location_problems"], json!([]));
        assert_eq!(report["blockers"], json!([]));
        journey.run(SetupMode::Prepare).await?;
        journey.place()?;
        write(&program.join("unins000.exe"), b"fixture uninstaller")?;
        write(&program.join("unins000.dat"), b"fixture uninstall log")?;
        journey.run(SetupMode::Complete).await?;
        assert!(program.join(RECORD_FILE).is_file());
        assert_eq!(
            snapshot_tree_bytes(&data)?,
            retained_snapshot_before,
            "readable index bytes must remain identical after repairing deleted program"
        );
    }

    // (b) Surviving modified listed file with install-record.json deleted -> refuses in_place_payload_unverified.
    {
        let journey = Journey::new(
            VERSION,
            OperationKind::Repair,
            &[("share/extra.txt", b"original extra")],
            &[("share/extra.txt", b"replacement extra")],
        )?;
        let program = PathBuf::from(&journey.original.record.locations.program);
        fs::remove_file(program.join(RECORD_FILE))?;
        write(&program.join("share/extra.txt"), b"modified extra bytes")?;
        journey.run(SetupMode::Plan).await?;
        let report: Value =
            serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
        assert!(
            report["blockers"].as_array().unwrap().iter().any(|b| b
                .as_str()
                .unwrap_or("")
                .contains("in_place_payload_unverified")),
            "modified listed file must be refused: {report}"
        );
    }

    // (c) Surviving unlisted file colliding with a new package path -> refuses and names it.
    {
        let journey = Journey::new(
            VERSION,
            OperationKind::Repair,
            &[],
            &[("share/new-needed.txt", b"new package file")],
        )?;
        let program = PathBuf::from(&journey.original.record.locations.program);
        fs::remove_file(program.join(RECORD_FILE))?;
        airk_ipc::endpoint::prepare_root(&program.join("share"))?;
        write(
            &program.join("share/new-needed.txt"),
            b"unlisted colliding file",
        )?;
        journey.run(SetupMode::Plan).await?;
        let report: Value =
            serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
        let blockers = report["blockers"].as_array().unwrap();
        assert!(
            blockers.iter().any(|b| {
                let s = b.as_str().unwrap_or("");
                s.contains("in_place_payload_unverified") && s.contains("share/new-needed.txt")
            }),
            "colliding unlisted file must be refused and named: {report}"
        );
    }

    // (d) Surviving stray user file (not colliding with new package paths) -> preserved untouched, named, repair succeeds.
    {
        let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
        let program = PathBuf::from(&journey.original.record.locations.program);
        fs::remove_file(program.join(RECORD_FILE))?;
        let stray = program.join("my-notes.txt");
        write(&stray, b"user notes must survive")?;
        journey.run(SetupMode::Plan).await?;
        let plan_txt = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
        assert!(
            plan_txt.contains("my-notes.txt"),
            "stray user file must be named in plan.txt: {plan_txt}"
        );
        journey.prepare("repair").await?;
        journey.place()?;
        journey.run(SetupMode::Complete).await?;
        assert_eq!(
            fs::read(&stray)?,
            b"user notes must survive",
            "stray user file must keep its exact bytes"
        );
    }

    // (e) Missing prior inventory with surviving files in <program> -> refuses, names <program>,
    //     and following the named rename action lets the next Setup run succeed.
    {
        let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
        let program = PathBuf::from(&journey.original.record.locations.program);
        fs::remove_file(program.join(RECORD_FILE))?;
        fs::remove_file(program.join(INVENTORY_FILE))?;
        journey.run(SetupMode::Plan).await?;
        let report: Value =
            serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
        let blockers = report["blockers"].as_array().unwrap();
        assert!(
            blockers.iter().any(|b| {
                let s = b.as_str().unwrap_or("");
                s.contains("in_place_payload_unverified")
                    && s.contains(&display_path(&program))
                    && s.to_lowercase().contains("rename")
            }),
            "missing prior inventory must refuse, name program, and offer rename: {report}"
        );
        // Perform the rename action: rename <program> away, then run Plan + Prepare + Complete.
        let renamed = program.with_file_name("program-renamed-aside");
        fs::rename(&program, &renamed)?;
        journey.run(SetupMode::Plan).await?;
        let report: Value =
            serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
        assert_eq!(report["kind"], "repair");
        assert_eq!(report["blockers"], json!([]));
        journey.run(SetupMode::Prepare).await?;
        journey.place()?;
        write(&program.join("unins000.exe"), b"fixture uninstaller")?;
        write(&program.join("unins000.dat"), b"fixture uninstall log")?;
        journey.run(SetupMode::Complete).await?;
        assert!(program.join(RECORD_FILE).is_file());
    }

    // (f) Recreated <program> containing new files (after deletion) is treated as present, NOT missing.
    {
        let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
        let program = PathBuf::from(&journey.original.record.locations.program);
        fs::remove_dir_all(&program)?;
        airk_ipc::endpoint::prepare_root(&program)?;
        write(&program.join("stranger.txt"), b"recreated folder contents")?;
        journey.run(SetupMode::Plan).await?;
        let report: Value =
            serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
        assert!(
            report["blockers"].as_array().unwrap().iter().any(|b| b
                .as_str()
                .unwrap_or("")
                .contains("in_place_payload_unverified")),
            "recreated program folder without prior inventory must be treated as present and refuse: {report}"
        );
    }

    // (g) Disconnected drive on <program> refuses with installation_drive_disconnected, NOT installation_unverified.
    if let Some(unused_drive) = first_unused_windows_drive() {
        let base = fixture(false)?;
        let mut ptr = base.original.pointer.clone();
        ptr.program = format!("{unused_drive}\\AIRK\\program");
        write(&base.pointer, &canonical(&ptr))?;
        let err = transaction::read_placement_at_pointer(&base.pointer)
            .err()
            .context("disconnected program drive must fail with installation_drive_disconnected")?;
        let msg = format!("{err:#}");
        assert!(
            msg.contains("installation_drive_disconnected"),
            "expected installation_drive_disconnected, got: {msg}"
        );
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn orphaned_current_pointer_row5_all_storage_states() -> Result<()> {
    // Helper: seed a managed installation in trim/<install_id>/state-3 layout, then delete
    // <program>, active-setup.json, and setup-history so ONLY current.json (and selected storage) remain.
    let make_orphaned = |keep_data: bool,
                         keep_state: bool|
     -> Result<(Fixture, PathBuf, InstallationImage, PathBuf, PathBuf)> {
        let mut base = fixture(false)?;
        let account = base
            .pointer
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("account");
        airk_ipc::endpoint::prepare_root(&account)?;
        let default_root = account.join("AIRK Service");
        airk_ipc::endpoint::prepare_root(&default_root)?;
        let install_id = plan::fresh_install_id(Incarnation::from_bytes([0x71; 16]));
        let trim_root = |index: usize| {
            display_path(&default_root.join(plan::managed_storage_suffix(install_id, index)))
        };
        base.original.record.locations = airk_core::install_record::Locations {
            program: display_path(&default_root.join("program")),
            data: trim_root(0),
            state: trim_root(1),
            cache: trim_root(2),
            logs: trim_root(3),
        };
        base.original.pointer.program = base.original.record.locations.program.clone();
        base.operation.locations = base.original.record.locations.clone();
        let original = seed_installed(&base, VERSION, &[]).context("row5 seed_installed")?;
        let state = PathBuf::from(&original.record.locations.state);
        let data = PathBuf::from(&original.record.locations.data);
        let source = account.join("src-row5");
        let (reg, db_path) = register_real_indexed_folder(
            &state,
            &data,
            &source,
            "row5-col",
            "doc.txt",
            b"row5 preserved lantern evidence\n",
        )
        .context("row5 register_real_indexed_folder")?;
        if !keep_data {
            record_fixture_index_inspection(&state, &reg)?;
        }
        // Delete program, active-setup.json, setup-history.
        fs::remove_dir_all(&original.record.locations.program)?;
        let _ = fs::remove_file(base.pointer.with_file_name("active-setup.json"));
        let _ = fs::remove_dir_all(base.pointer.with_file_name("setup-history"));
        if !keep_data {
            fs::remove_dir_all(&data)?;
        }
        if !keep_state {
            fs::remove_dir_all(&state)?;
        }
        Ok((base, account, original, db_path, source))
    };

    // (a) Both data and state readable -> keeps readable indexes with exact bytes unchanged.
    {
        let (base, account, original, db_path, _source) = make_orphaned(true, true)?;
        let before = fs::read(&db_path)?;
        let pkg = account.join("pkg-a");
        let (_op, req) = stage_candidate(
            &base,
            &original.record,
            &pkg,
            VERSION,
            Incarnation::from_bytes([0x81; 16]),
            OperationKind::Install,
            &[],
        )?;
        let _scope = scoped_platform(&base, pkg.join(&original.record.executables.airk.path));
        PLATFORM.with_borrow(|p| {
            let plat = p.as_ref().unwrap();
            plat.account.replace(Some(account.clone()));
            plat.version.set(VERSION);
        });
        run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Plan),
            clock,
            Some(ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [true; 4],
                program_explicit: false,
            }),
            true,
        )
        .await?;
        assert_eq!(
            fs::read_to_string(pkg.join("plan-has-blockers.txt"))?,
            "false\n"
        );
        assert_eq!(
            fs::read_to_string(pkg.join("plan-location-data.txt"))?.trim(),
            original.record.locations.data
        );
        assert_eq!(
            fs::read_to_string(pkg.join("plan-location-state.txt"))?.trim(),
            original.record.locations.state
        );
        // Complete end-to-end Prepare + Place + Complete keeping storage and replacing current.json.
        let mut reviewed_op: SetupOperation = serde_json::from_slice(&fs::read(&req)?)?;
        reviewed_op.locations.program = fs::read_to_string(pkg.join("plan-location-program.txt"))?
            .trim()
            .to_owned();
        reviewed_op.locations.data = original.record.locations.data.clone();
        reviewed_op.locations.state = original.record.locations.state.clone();
        reviewed_op.locations.cache = original.record.locations.cache.clone();
        reviewed_op.locations.logs = original.record.locations.logs.clone();
        write(&req, &canonical(&reviewed_op))?;
        run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Prepare),
            clock,
            Some(ManagedPlacement::Initial(ReviewedPlacement {
                transition: Transition::Fresh,
                prior_digest: None,
                bases: std::array::from_fn(|_| Some(account.join("AIRK Service"))),
                unchosen: [true; 4],
                operation_digest: None,
            })),
            true,
        )
        .await?;
        place_fixture_payload(&reviewed_op, &req)?;
        let placed_prog = PathBuf::from(&reviewed_op.locations.program);
        write(&placed_prog.join("unins000.exe"), b"fixture uninstaller")?;
        write(&placed_prog.join("unins000.dat"), b"fixture uninstall log")?;
        run_inno_test_request(req.clone(), SetupMode::Complete).await?;
        assert!(placed_prog.join(RECORD_FILE).is_file());
        assert_eq!(fs::read(&db_path)?, before);
    }

    // (b) state present, data gone -> keeps state, names missing index in plan.txt.
    {
        let (base, account, original, _db_path, _source) = make_orphaned(false, true)?;
        let pkg = account.join("pkg-b");
        let (_op, req) = stage_candidate(
            &base,
            &original.record,
            &pkg,
            VERSION,
            Incarnation::from_bytes([0x82; 16]),
            OperationKind::Install,
            &[],
        )?;
        let _scope = scoped_platform(&base, pkg.join(&original.record.executables.airk.path));
        PLATFORM.with_borrow(|p| {
            let plat = p.as_ref().unwrap();
            plat.account.replace(Some(account.clone()));
            plat.version.set(VERSION);
        });
        run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Plan),
            clock,
            Some(ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [true; 4],
                program_explicit: false,
            }),
            true,
        )
        .await?;
        assert_eq!(
            fs::read_to_string(pkg.join("plan-has-blockers.txt"))?,
            "false\n"
        );
        assert_eq!(
            fs::read_to_string(pkg.join("plan-location-state.txt"))?.trim(),
            original.record.locations.state
        );
        let plan_txt = fs::read_to_string(pkg.join("plan.txt"))?;
        assert!(
            plan_txt.contains("row5-col"),
            "missing index must be named: {plan_txt}"
        );
        assert!(
            plan_txt.contains(
                "keeps the saved service settings. Setup will request a rebuild for these indexes."
            ) && !plan_txt.contains("keeps its indexes and settings"),
            "Row 5 with missing data folder must not promise that indexes were kept: {plan_txt}"
        );
    }

    // (c) data present, state gone -> MUST NOT fresh-install empty storage over data!
    {
        let (base, account, original, db_path, _source) = make_orphaned(true, false)?;
        let before = fs::read(&db_path)?;
        let pkg = account.join("pkg-c");
        let (_op, req) = stage_candidate(
            &base,
            &original.record,
            &pkg,
            VERSION,
            Incarnation::from_bytes([0x83; 16]),
            OperationKind::Install,
            &[],
        )?;
        let _scope = scoped_platform(&base, pkg.join(&original.record.executables.airk.path));
        PLATFORM.with_borrow(|p| {
            let plat = p.as_ref().unwrap();
            plat.account.replace(Some(account.clone()));
            plat.version.set(VERSION);
        });
        let res = run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Plan),
            clock,
            Some(ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [true; 4],
                program_explicit: false,
            }),
            true,
        )
        .await;
        match res {
            Err(err) => {
                let msg = format!("{err:#}");
                assert!(
                    msg.contains(&original.record.locations.data) || msg.contains("state"),
                    "unexpected error when data present and state gone: {msg}"
                );
            }
            Ok(()) => {
                assert_eq!(
                    fs::read_to_string(pkg.join("plan-has-blockers.txt"))?,
                    "true\n",
                    "data present with missing state must not silently fresh-install"
                );
            }
        }
        assert_eq!(fs::read(&db_path)?, before, "data must stay untouched");
    }

    // (d) program, data, AND state ALL gone -> fresh install with 1-sentence disclosure (no "No earlier AIRK installation was found.").
    {
        let (base, account, original, _db_path, _source) = make_orphaned(false, false)?;
        let pkg = account.join("pkg-d");
        let (_op, req) = stage_candidate(
            &base,
            &original.record,
            &pkg,
            VERSION,
            Incarnation::from_bytes([0x84; 16]),
            OperationKind::Install,
            &[],
        )?;
        let _scope = scoped_platform(&base, pkg.join(&original.record.executables.airk.path));
        PLATFORM.with_borrow(|p| {
            let plat = p.as_ref().unwrap();
            plat.account.replace(Some(account.clone()));
            plat.version.set(VERSION);
        });
        run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Plan),
            clock,
            Some(ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [true; 4],
                program_explicit: false,
            }),
            true,
        )
        .await?;
        assert_eq!(
            fs::read_to_string(pkg.join("plan-has-blockers.txt"))?,
            "false\n"
        );
        assert_eq!(
            fs::read_to_string(pkg.join("plan-action.txt"))?,
            "install\n"
        );
        let plan_txt = fs::read_to_string(pkg.join("plan.txt"))?;
        assert!(
            !plan_txt.contains("No earlier AIRK installation was found."),
            "orphaned pointer disclosure must replace the empty-machine sentence: {plan_txt}"
        );
        assert!(
            plan_txt.contains(&original.record.locations.program),
            "orphaned pointer disclosure must name deleted program: {plan_txt}"
        );
        // Complete end-to-end Prepare + Place + Complete replacing the orphaned current.json.
        let mut fresh_op: SetupOperation = serde_json::from_slice(&fs::read(&req)?)?;
        fresh_op.locations.program = fs::read_to_string(pkg.join("plan-location-program.txt"))?
            .trim()
            .to_owned();
        fresh_op.locations.data = fs::read_to_string(pkg.join("plan-location-data.txt"))?
            .trim()
            .to_owned();
        fresh_op.locations.state = fs::read_to_string(pkg.join("plan-location-state.txt"))?
            .trim()
            .to_owned();
        fresh_op.locations.cache = fs::read_to_string(pkg.join("plan-location-cache.txt"))?
            .trim()
            .to_owned();
        fresh_op.locations.logs = fs::read_to_string(pkg.join("plan-location-logs.txt"))?
            .trim()
            .to_owned();
        write(&req, &canonical(&fresh_op))?;
        run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Prepare),
            clock,
            Some(ManagedPlacement::Initial(ReviewedPlacement {
                transition: Transition::Fresh,
                prior_digest: None,
                bases: std::array::from_fn(|_| Some(account.join("AIRK Service"))),
                unchosen: [true; 4],
                operation_digest: None,
            })),
            true,
        )
        .await?;
        place_fixture_payload(&fresh_op, &req)?;
        let placed_prog = PathBuf::from(&fresh_op.locations.program);
        write(&placed_prog.join("unins000.exe"), b"fixture uninstaller")?;
        write(&placed_prog.join("unins000.dat"), b"fixture uninstall log")?;
        run_inno_test_request(req.clone(), SetupMode::Complete).await?;
        let new_installed = files::read_installation()?.context("replaced installation missing")?;
        assert_ne!(
            new_installed.pointer.record_sha256,
            original.pointer.record_sha256
        );
    }

    // (e) Disconnected drive on orphaned pointer's data/state refuses with installation_drive_disconnected.
    if let Some(unused_drive) = first_unused_windows_drive() {
        let (base, account, original, _db_path, _source) = make_orphaned(false, false)?;
        let disconnected_base = PathBuf::from(format!("{unused_drive}\\AIRK"));
        let err = in_place::inspect_orphaned_pointer(
            Host::Windows,
            &original.pointer,
            &[Some(disconnected_base), None, None, None],
            true,
        )
        .err()
        .context("disconnected data base must refuse")?;
        let msg = format!("{err:#}");
        assert!(
            msg.contains("installation_drive_disconnected"),
            "expected installation_drive_disconnected, got: {msg}"
        );
        let _ = (base, account);
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn deleted_data_folder_offers_repair_names_missing_indexes_and_rebuilds_to_searchable()
-> Result<()> {
    use airk_core::SearchQuery;
    use airk_kernel::Kernel;

    let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
    let state = PathBuf::from(&journey.original.record.locations.state);
    let data = PathBuf::from(&journey.original.record.locations.data);
    let source = journey
        .fixture
        .pointer
        .parent()
        .unwrap()
        .with_file_name("row8-source");
    let (reg, _db_path) = register_real_indexed_folder(
        &state,
        &data,
        &source,
        "row8-missing",
        "guide.txt",
        b"row8 deleted data rebuild beacon\n",
    )?;
    record_fixture_index_inspection(&state, &reg)?;
    // Delete the entire <data> folder.
    fs::remove_dir_all(&data)?;
    assert!(!data.exists());

    // Normal and silent plans must BOTH offer repair, zero blockers, and name the missing index.
    for silent in [false, true] {
        run_with(
            SetupRequest {
                operation: journey.request.clone(),
                mode: SetupMode::Plan,
                wrapper_script: None,
                wrapper_silent: silent,
                confirm_settings_reset: false,
                cli_alias: None,
                cli_alias_search_path: None,
                managed_placement: None,
                wait_until: None,
            },
            clock,
        )
        .await?;
        let plan_json: Value =
            serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
        assert_eq!(
            plan_json["blockers"],
            json!([]),
            "silent={silent}: {plan_json}"
        );
        let plan_txt = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
        assert!(
            plan_txt.contains("row8-missing"),
            "silent={silent}: missing index must be named in plan.txt: {plan_txt}"
        );
    }

    journey.prepare("repair").await?;
    journey.place()?;
    journey.run(SetupMode::Complete).await?;
    assert!(data.is_dir(), "repair must recreate data folder");

    // Verify exactly ONE pending JobKind::Rebuild was queued for reg.binding.
    let rebuilds = queued_rebuild_jobs(&state, reg.binding)?;
    assert_eq!(
        rebuilds.len(),
        1,
        "expected exactly one queued Rebuild job for missing index: {rebuilds:?}"
    );
    let rebuild_job_id = rebuilds[0];

    // Run the queued rebuild end-to-end and prove the index is searchable again.
    let kernel = Kernel::open_service_collection_for_diagnostics(
        Path::new(&reg.root),
        Some(PathBuf::from(&reg.data_root)),
        &reg.collection,
    )?
    .with_expected_source_policy(None)?;
    kernel.rebuild_service(rebuild_job_id)?;
    let fresh = kernel.refresh_service_snapshot()?;
    let query = SearchQuery {
        text: "beacon".into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    };
    let hits = fresh.search(&query)?.hits;
    assert!(
        hits.iter().any(|hit| hit.citation.path == "guide.txt"),
        "rebuilt index must be searchable: {hits:?}"
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn corrupt_index_is_named_and_rebuilt_to_searchable_while_healthy_sibling_keeps_exact_bytes()
-> Result<()> {
    use airk_core::SearchQuery;
    use airk_kernel::Kernel;

    let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
    let state = PathBuf::from(&journey.original.record.locations.state);
    let data = PathBuf::from(&journey.original.record.locations.data);
    let base_dir = journey.fixture.pointer.parent().unwrap().parent().unwrap();
    let (reg_a, db_a) = register_real_indexed_folder(
        &state,
        &data,
        &base_dir.join("row3-alpha"),
        "row3-alpha",
        "alpha.txt",
        b"alpha quartz lighthouse\n",
    )?;
    let (reg_b, _db_b) = register_real_indexed_folder(
        &state,
        &data,
        &base_dir.join("row3-beta"),
        "row3-beta",
        "beta.txt",
        b"beta cedar compass\n",
    )?;
    let beta_col_dir = data.join("collections-1.4").join(&reg_b.collection);
    let beta_snapshot_before = snapshot_tree_bytes(&beta_col_dir)?;

    // Corrupt index A's SQLite file.
    fs::write(&db_a, b"corrupted non-sqlite garbage bytes for row 3")?;

    // Normal and silent plans must BOTH succeed with zero blockers, name A, and NOT name B as damaged.
    for silent in [false, true] {
        run_with(
            SetupRequest {
                operation: journey.request.clone(),
                mode: SetupMode::Plan,
                wrapper_script: None,
                wrapper_silent: silent,
                confirm_settings_reset: false,
                cli_alias: None,
                cli_alias_search_path: None,
                managed_placement: None,
                wait_until: None,
            },
            clock,
        )
        .await?;
        let plan_json: Value =
            serde_json::from_slice(&fs::read(journey.request.with_file_name("plan.json"))?)?;
        assert_eq!(
            plan_json["blockers"],
            json!([]),
            "silent={silent}: {plan_json}"
        );
        let plan_txt = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
        assert!(
            plan_txt.contains("row3-alpha"),
            "silent={silent}: corrupt index A must be named in plan.txt: {plan_txt}"
        );
        assert!(
            !plan_txt.contains("row3-beta"),
            "silent={silent}: healthy index B must NOT be named as damaged: {plan_txt}"
        );
    }

    journey.prepare("repair").await?;
    journey.place()?;
    journey.run(SetupMode::Complete).await?;

    // Healthy sibling B MUST have byte-for-byte identical files!
    let beta_snapshot_after = snapshot_tree_bytes(&beta_col_dir)?;
    assert_eq!(
        beta_snapshot_after, beta_snapshot_before,
        "healthy sibling index B must keep its exact bytes"
    );

    // Exactly ONE pending Rebuild job queued for A, ZERO for B.
    let a_rebuilds = queued_rebuild_jobs(&state, reg_a.binding)?;
    let b_rebuilds = queued_rebuild_jobs(&state, reg_b.binding)?;
    assert_eq!(
        a_rebuilds.len(),
        1,
        "expected 1 Rebuild for A: {a_rebuilds:?}"
    );
    assert_eq!(
        b_rebuilds.len(),
        0,
        "expected 0 Rebuilds for healthy B: {b_rebuilds:?}"
    );
    // Calling kept::index_again a second time for the exact same operation is idempotent (still 1 job).
    {
        let mut replay_setup = Setup {
            inventory: files::read_inventory(
                &journey.request.with_file_name(INVENTORY_FILE),
                journey.operation.payload_inventory_sha256,
            )?,
            receipt: journey.receipt()?,
            operation: journey.operation.clone(),
            operation_path: journey.request.clone(),
            mode: Mode::Complete,
            existing: Some(Installed {
                pointer: journey.original.pointer.clone(),
                record: journey.original.record.clone(),
            }),
            clock,
            host: Host::current(),
            readiness: None,
            owner: None,
            purge_control: None,
            purged_data_root: None,
            takeover: None,
        };
        super::kept::index_again(&mut replay_setup)?;
        assert_eq!(
            queued_rebuild_jobs(&state, reg_a.binding)?.len(),
            1,
            "second index_again call must not enqueue a duplicate Rebuild job"
        );
    }
    let job_a = a_rebuilds[0];

    // Run real JobKind::Rebuild on A -> A becomes searchable!
    let kernel_a = Kernel::open_service_collection_for_diagnostics(
        Path::new(&reg_a.root),
        Some(PathBuf::from(&reg_a.data_root)),
        &reg_a.collection,
    )?
    .with_expected_source_policy(None)?;
    kernel_a.rebuild_service(job_a)?;
    let fresh_a = kernel_a.refresh_service_snapshot()?;
    let query = SearchQuery {
        text: "lighthouse".into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    };
    let hits = fresh_a.search(&query)?.hits;
    assert!(
        hits.iter().any(|hit| hit.citation.path == "alpha.txt"),
        "rebuilt corrupt index A must be searchable: {hits:?}"
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn more_than_twenty_missing_indexes_summarize_in_plan_and_queue_all_and_permission_error_refuses()
-> Result<()> {
    let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
    let state = PathBuf::from(&journey.original.record.locations.state);
    let data = PathBuf::from(&journey.original.record.locations.data);
    let base_dir = journey.fixture.pointer.parent().unwrap().parent().unwrap();
    // Register 22 canonical indexes and delete their collection folders so all 22 need rebuild.
    let mut bindings = Vec::new();
    for idx in 0..22usize {
        let name = format!("many-{idx:02}");
        let (reg, _db) = register_real_indexed_folder(
            &state,
            &data,
            &base_dir.join(&name),
            &name,
            "f.txt",
            b"many index content\n",
        )?;
        record_fixture_index_inspection(&state, &reg)?;
        fs::remove_dir_all(data.join("collections-1.4").join(&reg.collection))?;
        bindings.push((name, reg.binding));
    }

    journey.run(SetupMode::Plan).await?;
    let plan_txt = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
    assert!(
        plan_txt.contains("and 2 more"),
        "plan.txt must summarize >20 indexes with 'and 2 more': {plan_txt}"
    );

    journey.prepare("repair").await?;
    journey.place()?;
    journey.run(SetupMode::Complete).await?;

    for (name, binding) in &bindings {
        let rebuilds = queued_rebuild_jobs(&state, *binding)?;
        assert_eq!(
            rebuilds.len(),
            1,
            "index {name} (past MAX_NAMED=20) must still have a Rebuild job queued"
        );
    }

    // Now test that an OS permission denial (ACL deny) on a real index folder STILL refuses
    // and is NOT classified as corrupt/rebuildable.
    let (reg_perm, db_perm) = register_real_indexed_folder(
        &state,
        &data,
        &base_dir.join("perm-denied"),
        "perm-denied",
        "secret.txt",
        b"permission refusal check\n",
    )?;
    let whoami = std::process::Command::new("whoami").arg("/user").output()?;
    ensure!(whoami.status.success(), "whoami /user failed");
    let user_sid = String::from_utf8(whoami.stdout)?
        .lines()
        .last()
        .and_then(|line| line.split_whitespace().last())
        .context("could not parse current user SID")?
        .to_owned();
    struct AclGuard {
        path: PathBuf,
        sid: String,
    }
    impl Drop for AclGuard {
        fn drop(&mut self) {
            let _ = std::process::Command::new("icacls")
                .args([
                    self.path.to_string_lossy().as_ref(),
                    "/remove:d",
                    &format!("*{}", self.sid),
                ])
                .output();
        }
    }
    let deny = std::process::Command::new("icacls")
        .args([
            db_perm.to_string_lossy().as_ref(),
            "/deny",
            &format!("*{user_sid}:(R)"),
        ])
        .output()?;
    ensure!(deny.status.success(), "icacls /deny failed: {deny:?}");
    let _guard = AclGuard {
        path: db_perm.clone(),
        sid: user_sid,
    };
    let err = in_place::recoverable_publications(&state, None, true)
        .err()
        .context("OS permission denial on index.sqlite3 must refuse, not classify as corrupt")?;
    let msg = format!("{err:#}");
    assert!(
        msg.contains("in_place_state_incompatible"),
        "expected refusal on permission error, got: {msg}"
    );
    let _ = reg_perm;
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn row5_crash_windows_preserve_keep_storage_and_all_gone_across_new_plan_and_resume()
-> Result<()> {
    for keep_storage in [true, false] {
        for boundary in ["before_admit", "admitted", "orphan_pointer_removed"] {
            let label = format!("keep_storage={keep_storage}, boundary={boundary}");
            let mut base = fixture(false)?;
            let account = base
                .pointer
                .parent()
                .unwrap()
                .with_file_name(format!("acct-p1-{keep_storage}-{boundary}"));
            let airk_root = account.join("AIRK Service");
            let install_id = plan::fresh_install_id(Incarnation::from_bytes([0x71; 16]));
            let trim_root = |index: usize| {
                airk_root
                    .join(plan::managed_storage_suffix(install_id, index))
                    .display()
                    .to_string()
            };
            base.original.record.locations = airk_core::install_record::Locations {
                program: account.join("AIRK").join("program").display().to_string(),
                data: trim_root(0),
                state: trim_root(1),
                cache: trim_root(2),
                logs: trim_root(3),
            };
            base.original.pointer.program = base.original.record.locations.program.clone();
            base.operation.locations = base.original.record.locations.clone();
            let original = seed_installed(&base, VERSION, &[])?;
            let state = PathBuf::from(&original.record.locations.state);
            let data = PathBuf::from(&original.record.locations.data);
            let source = account.join("src-p1");
            let (_reg, db_path) = register_real_indexed_folder(
                &state,
                &data,
                &source,
                "p1-col",
                "doc.txt",
                b"blocker 1 preserved healthy bytes\n",
            )?;
            let healthy_before = fs::read(&db_path)?;

            // Remove program, active-setup.json, setup-history -> true Row 5 orphan.
            fs::remove_dir_all(&original.record.locations.program)?;
            let _ = fs::remove_file(base.pointer.with_file_name("active-setup.json"));
            let _ = fs::remove_dir_all(base.pointer.with_file_name("setup-history"));
            if !keep_storage {
                fs::remove_dir_all(&data)?;
                fs::remove_dir_all(&state)?;
            }

            let pkg = account.join("pkg-main");
            let (_op, req) = stage_candidate(
                &base,
                &original.record,
                &pkg,
                VERSION,
                Incarnation::from_bytes([0x91; 16]),
                OperationKind::Install,
                &[],
            )?;
            let _scope = scoped_platform(&base, pkg.join(&original.record.executables.airk.path));
            PLATFORM.with_borrow(|p| {
                let plat = p.as_ref().unwrap();
                plat.account.replace(Some(account.clone()));
                plat.version.set(VERSION);
            });

            // 1. Initial Plan succeeds.
            run_with_placement(
                managed_fixture_request(req.clone(), SetupMode::Plan),
                clock,
                Some(ManagedPlacement::Review {
                    bases: [None, None, None, None],
                    unchosen: [true; 4],
                    program_explicit: false,
                }),
                true,
            )
            .await?;
            assert_eq!(
                fs::read_to_string(pkg.join("plan-has-blockers.txt"))?,
                "false\n",
                "{label}"
            );
            let mut reviewed_op: SetupOperation = serde_json::from_slice(&fs::read(&req)?)?;
            reviewed_op.locations.program =
                fs::read_to_string(pkg.join("plan-location-program.txt"))?
                    .trim()
                    .to_owned();
            reviewed_op.locations.data = fs::read_to_string(pkg.join("plan-location-data.txt"))?
                .trim()
                .to_owned();
            reviewed_op.locations.state = fs::read_to_string(pkg.join("plan-location-state.txt"))?
                .trim()
                .to_owned();
            reviewed_op.locations.cache = fs::read_to_string(pkg.join("plan-location-cache.txt"))?
                .trim()
                .to_owned();
            reviewed_op.locations.logs = fs::read_to_string(pkg.join("plan-location-logs.txt"))?
                .trim()
                .to_owned();
            write(&req, &canonical(&reviewed_op))?;
            if keep_storage {
                assert_eq!(
                    reviewed_op.locations.data, original.record.locations.data,
                    "{label}"
                );
                assert_eq!(
                    reviewed_op.locations.state, original.record.locations.state,
                    "{label}"
                );
            }

            // 2. Interrupt Prepare at the target crash boundary.
            arm_interruption(boundary);
            let prepare_err = run_with_placement(
                managed_fixture_request(req.clone(), SetupMode::Prepare),
                clock,
                Some(ManagedPlacement::Initial(ReviewedPlacement {
                    transition: Transition::Fresh,
                    prior_digest: None,
                    bases: std::array::from_fn(|_| Some(account.join("AIRK Service"))),
                    unchosen: [true; 4],
                    operation_digest: None,
                })),
                true,
            )
            .await
            .expect_err(&format!("{label}: expected crash at {boundary}"));
            assert!(
                format!("{prepare_err:#}")
                    .contains(&format!("fixture interrupted after {boundary}")),
                "{label}: {prepare_err:#}"
            );

            match boundary {
                "before_admit" => {
                    assert!(
                        base.pointer.is_file(),
                        "{label}: current.json must remain before admit"
                    );
                    assert!(
                        !base.pointer.with_file_name("active-setup.json").exists(),
                        "{label}: active-setup.json must not exist yet"
                    );
                }
                "admitted" => {
                    assert!(
                        base.pointer.with_file_name("active-setup.json").is_file(),
                        "{label}: active-setup.json must exist"
                    );
                    assert!(
                        base.pointer.is_file(),
                        "{label}: current.json must still exist right after admit"
                    );
                }
                "orphan_pointer_removed" => {
                    assert!(
                        base.pointer.with_file_name("active-setup.json").is_file(),
                        "{label}: active-setup.json must exist"
                    );
                    assert!(
                        !base.pointer.exists(),
                        "{label}: current.json must be removed"
                    );
                }
                _ => unreachable!(),
            }

            // 3. Plan a NEW operation (different operation_id) right after the crash.
            let pkg_new = account.join("pkg-new");
            let (_op_new, req_new) = stage_candidate(
                &base,
                &original.record,
                &pkg_new,
                VERSION,
                Incarnation::from_bytes([0x92; 16]),
                OperationKind::Install,
                &[],
            )?;
            run_with_placement(
                managed_fixture_request(req_new.clone(), SetupMode::Plan),
                clock,
                Some(ManagedPlacement::Review {
                    bases: [None, None, None, None],
                    unchosen: [true; 4],
                    program_explicit: false,
                }),
                true,
            )
            .await?;
            let new_plan_json: Value =
                serde_json::from_slice(&fs::read(pkg_new.join("plan.json"))?)?;
            if keep_storage {
                assert_eq!(
                    fs::read_to_string(pkg_new.join("plan-location-data.txt"))?.trim(),
                    original.record.locations.data,
                    "{label}: new operation plan must keep the exact same data folder"
                );
                assert_eq!(
                    fs::read_to_string(pkg_new.join("plan-location-state.txt"))?.trim(),
                    original.record.locations.state,
                    "{label}: new operation plan must keep the exact same state folder"
                );
            }
            if boundary == "before_admit" {
                assert_eq!(
                    new_plan_json["blockers"],
                    json!([]),
                    "{label}: before_admit must leave setup unblocked for a new operation"
                );
            } else {
                assert!(
                    new_plan_json["blockers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|b| b
                            .as_str()
                            .unwrap_or("")
                            .starts_with("installation_in_progress:")),
                    "{label}: admitted owner must block a second operation: {new_plan_json}"
                );
            }

            // 4. On "admitted" (current.json still on disk), verify that if <program>
            //    reappears before resume, resume refuses and leaves current.json intact!
            if boundary == "admitted" {
                let reappeared = PathBuf::from(&original.record.locations.program);
                fs::create_dir_all(&reappeared)?;
                let err = run_inno_test_request(req.clone(), SetupMode::Prepare)
                    .await
                    .expect_err("resume must refuse when deleted program reappeared");
                assert!(
                    format!("{err:#}").contains("setup_review_changed")
                        || format!("{err:#}").contains("setup_owner_refused"),
                    "{label}: unexpected error when program reappeared: {err:#}"
                );
                assert!(
                    base.pointer.is_file(),
                    "{label}: current.json must stay when program reappeared"
                );
                fs::remove_dir_all(&reappeared)?;
            }

            // 5. Resume the SAME operation and complete end-to-end.
            if boundary == "before_admit" {
                run_with_placement(
                    managed_fixture_request(req.clone(), SetupMode::Prepare),
                    clock,
                    Some(ManagedPlacement::Initial(ReviewedPlacement {
                        transition: Transition::Fresh,
                        prior_digest: None,
                        bases: std::array::from_fn(|_| Some(account.join("AIRK Service"))),
                        unchosen: [true; 4],
                        operation_digest: None,
                    })),
                    true,
                )
                .await?;
            } else {
                run_inno_test_request(req.clone(), SetupMode::Prepare).await?;
            }
            place_fixture_payload(&reviewed_op, &req)?;
            let placed_prog = PathBuf::from(&reviewed_op.locations.program);
            write(&placed_prog.join("unins000.exe"), b"fixture uninstaller")?;
            write(&placed_prog.join("unins000.dat"), b"fixture uninstall log")?;
            run_inno_test_request(req.clone(), SetupMode::Complete).await?;

            let installed = files::read_installation()?.context("completed installation")?;
            if keep_storage {
                assert_eq!(
                    installed.record.locations.data, original.record.locations.data,
                    "{label}"
                );
                assert_eq!(
                    installed.record.locations.state, original.record.locations.state,
                    "{label}"
                );
                assert_eq!(
                    fs::read(&db_path)?,
                    healthy_before,
                    "{label}: healthy index bytes must stay identical"
                );
            }
        }
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replaced_program_folder_after_review_refuses_and_new_review_discloses_and_succeeds()
-> Result<()> {
    for with_foreign_file in [false, true] {
        let label = format!("with_foreign_file={with_foreign_file}");
        let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
        let program = PathBuf::from(&journey.original.record.locations.program);
        let state = PathBuf::from(&journey.original.record.locations.state);
        // Save verified prior inventory in <state>/setup/prior-inventories so the
        // recreated-folder-with-foreign-file second run can prove the foreign file is unlisted.
        if with_foreign_file {
            let inv_bytes = fs::read(program.join(INVENTORY_FILE))?;
            let prior_dir = state.join("setup").join("prior-inventories");
            fs::create_dir_all(&prior_dir)?;
            write(&prior_dir.join("original.json"), &inv_bytes)?;
        }

        // 1. Run initial Plan on the original program folder.
        journey.run(SetupMode::Plan).await?;
        let first_plan_txt = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
        assert!(
            !first_plan_txt.contains("was created again after AIRK was installed"),
            "{label}: untouched program folder must not claim recreation: {first_plan_txt}"
        );

        // 2. Replace <program> with a brand-new real directory (empty or with one foreign file).
        fs::remove_dir_all(&program)?;
        airk_ipc::endpoint::prepare_root(&program)?;
        let foreign = program.join("foreign-note.txt");
        if with_foreign_file {
            write(&foreign, b"keep my foreign note")?;
        }

        // 3. Prepare with the stale review MUST refuse with setup_review_changed and write nothing!
        let err = journey.run(SetupMode::Prepare).await.expect_err(&format!(
            "{label}: replaced program folder after review must refuse"
        ));
        assert!(
            format!("{err:#}").contains("setup_review_changed"),
            "{label}: expected setup_review_changed, got: {err:#}"
        );
        // Verify the replaced folder is completely unchanged.
        if with_foreign_file {
            assert_eq!(fs::read(&foreign)?, b"keep my foreign note", "{label}");
        } else {
            assert!(
                fs::read_dir(&program)?.next().is_none(),
                "{label}: empty replaced folder must stay empty after refusal"
            );
        }

        // 4. A new Plan reviews the recreated folder, discloses it explicitly, and succeeds!
        journey.run(SetupMode::Plan).await?;
        let second_plan_txt = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
        assert!(
            second_plan_txt.contains("was created again after AIRK was installed")
                && second_plan_txt.contains("Setup installs AIRK's files into it."),
            "{label}: new review must disclose recreated program folder: {second_plan_txt}"
        );
        if with_foreign_file {
            assert!(
                second_plan_txt.contains("foreign-note.txt")
                    && second_plan_txt.contains(
                        "Setup will leave these unlisted files in the program folder untouched:"
                    ),
                "{label}: new review must name the foreign file: {second_plan_txt}"
            );
        }

        journey.run(SetupMode::Prepare).await?;
        journey.place()?;
        write(&program.join("unins000.exe"), b"fixture uninstaller")?;
        write(&program.join("unins000.dat"), b"fixture uninstall log")?;
        journey.run(SetupMode::Complete).await?;
        if with_foreign_file {
            assert_eq!(
                fs::read(&foreign)?,
                b"keep my foreign note",
                "{label}: foreign file must remain untouched after repair"
            );
        }
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn row5_all_gone_names_checked_folders_and_choosing_custom_base_keeps_indexes() -> Result<()>
{
    let mut base = fixture(false)?;
    let account = base.pointer.parent().unwrap().with_file_name("acct-p3");
    let custom_base = account.join("CustomStorageBase");
    let install_id = plan::fresh_install_id(Incarnation::from_bytes([0x71; 16]));
    let trim_root = |index: usize| {
        custom_base
            .join(plan::managed_storage_suffix(install_id, index))
            .display()
            .to_string()
    };
    base.original.record.locations = airk_core::install_record::Locations {
        program: account.join("AIRK").join("program").display().to_string(),
        data: trim_root(0),
        state: trim_root(1),
        cache: trim_root(2),
        logs: trim_root(3),
    };
    base.original.pointer.program = base.original.record.locations.program.clone();
    base.operation.locations = base.original.record.locations.clone();
    let original = seed_installed(&base, VERSION, &[])?;
    let state = PathBuf::from(&original.record.locations.state);
    let data = PathBuf::from(&original.record.locations.data);
    let source = account.join("src-p3");
    let (_reg, db_path) = register_real_indexed_folder(
        &state,
        &data,
        &source,
        "p3-custom-col",
        "doc.txt",
        b"custom base preserved bytes\n",
    )?;
    let healthy_before = fs::read(&db_path)?;

    // Delete program, active-setup.json, setup-history -> true Row 5 orphan with custom storage.
    fs::remove_dir_all(&original.record.locations.program)?;
    let _ = fs::remove_file(base.pointer.with_file_name("active-setup.json"));
    let _ = fs::remove_dir_all(base.pointer.with_file_name("setup-history"));

    // 1. Review with default bases -> AllGone names the checked default folders and tells the user
    //    to choose other folders again in Setup.
    let pkg_default = account.join("pkg-default");
    let (_op1, req1) = stage_candidate(
        &base,
        &original.record,
        &pkg_default,
        VERSION,
        Incarnation::from_bytes([0x93; 16]),
        OperationKind::Install,
        &[],
    )?;
    let _scope = scoped_platform(
        &base,
        pkg_default.join(&original.record.executables.airk.path),
    );
    PLATFORM.with_borrow(|p| {
        let plat = p.as_ref().unwrap();
        plat.account.replace(Some(account.clone()));
        plat.version.set(VERSION);
    });
    run_with_placement(
        managed_fixture_request(req1.clone(), SetupMode::Plan),
        clock,
        Some(ManagedPlacement::Review {
            bases: [None, None, None, None],
            unchosen: [true; 4],
            program_explicit: false,
        }),
        true,
    )
    .await?;
    let default_plan_txt = fs::read_to_string(pkg_default.join("plan.txt"))?;
    let expected_checked_data = account
        .join("AIRK Service")
        .join(plan::managed_storage_suffix(install_id, 0));
    let expected_checked_state = account
        .join("AIRK Service")
        .join(plan::managed_storage_suffix(install_id, 1));
    assert!(
        default_plan_txt.contains("AIRK found no indexes or settings of that installation in")
            && default_plan_txt.contains(&display_path(&expected_checked_data))
            && default_plan_txt.contains(&display_path(&expected_checked_state))
            && default_plan_txt.contains("Indexes in another folder are not deleted and not used")
            && default_plan_txt.contains("choose them again in Setup"),
        "AllGone review must name checked folders and advise choosing custom folders: {default_plan_txt}"
    );
    assert_eq!(fs::read(&db_path)?, healthy_before);

    // 2. Direct Plan (`placement = None`) when operation.locations uses custom_base MUST infer
    //    custom_base instead of looking only in defaults!
    let pkg_direct = account.join("pkg-direct");
    let (mut op_direct, req_direct) = stage_candidate(
        &base,
        &original.record,
        &pkg_direct,
        VERSION,
        Incarnation::from_bytes([0x94; 16]),
        OperationKind::Install,
        &[],
    )?;
    op_direct.locations = original.record.locations.clone();
    write(&req_direct, &canonical(&op_direct))?;
    run_with_placement(
        managed_fixture_request(req_direct.clone(), SetupMode::Plan),
        clock,
        None,
        true,
    )
    .await?;
    let direct_plan_txt = fs::read_to_string(pkg_direct.join("plan.txt"))?;
    assert!(
        direct_plan_txt.contains("keeps its indexes and saved service settings"),
        "direct run_locked Plan with custom operation.locations must find KeepStorage: {direct_plan_txt}"
    );

    // 3. Follow the review advice: choose custom_base in Setup -> keeps indexes & exact bytes!
    let pkg_custom = account.join("pkg-custom");
    let (_op2, req2) = stage_candidate(
        &base,
        &original.record,
        &pkg_custom,
        VERSION,
        Incarnation::from_bytes([0x95; 16]),
        OperationKind::Install,
        &[],
    )?;
    let custom_bases = std::array::from_fn(|_| Some(custom_base.clone()));
    run_with_placement(
        managed_fixture_request(req2.clone(), SetupMode::Plan),
        clock,
        Some(ManagedPlacement::Review {
            bases: custom_bases.clone(),
            unchosen: [false; 4],
            program_explicit: false,
        }),
        true,
    )
    .await?;
    let custom_plan_txt = fs::read_to_string(pkg_custom.join("plan.txt"))?;
    assert!(
        custom_plan_txt.contains("keeps its indexes and saved service settings"),
        "choosing custom base in Setup must find KeepStorage: {custom_plan_txt}"
    );
    assert_eq!(
        fs::read_to_string(pkg_custom.join("plan-location-data.txt"))?.trim(),
        original.record.locations.data
    );
    assert_eq!(
        fs::read_to_string(pkg_custom.join("plan-location-state.txt"))?.trim(),
        original.record.locations.state
    );
    let mut reviewed_op: SetupOperation = serde_json::from_slice(&fs::read(&req2)?)?;
    reviewed_op.locations.program =
        fs::read_to_string(pkg_custom.join("plan-location-program.txt"))?
            .trim()
            .to_owned();
    reviewed_op.locations.data = original.record.locations.data.clone();
    reviewed_op.locations.state = original.record.locations.state.clone();
    reviewed_op.locations.cache = original.record.locations.cache.clone();
    reviewed_op.locations.logs = original.record.locations.logs.clone();
    write(&req2, &canonical(&reviewed_op))?;
    run_with_placement(
        managed_fixture_request(req2.clone(), SetupMode::Prepare),
        clock,
        Some(ManagedPlacement::Initial(ReviewedPlacement {
            transition: Transition::Fresh,
            prior_digest: None,
            bases: custom_bases,
            unchosen: [false; 4],
            operation_digest: None,
        })),
        true,
    )
    .await?;
    place_fixture_payload(&reviewed_op, &req2)?;
    let placed_prog = PathBuf::from(&reviewed_op.locations.program);
    write(&placed_prog.join("unins000.exe"), b"fixture uninstaller")?;
    write(&placed_prog.join("unins000.dat"), b"fixture uninstall log")?;
    run_inno_test_request(req2.clone(), SetupMode::Complete).await?;
    assert_eq!(fs::read(&db_path)?, healthy_before);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn rebuild_sentence_truthful_before_queue_on_refusal_and_on_resume_after_drain() -> Result<()>
{
    let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
    let state = PathBuf::from(&journey.original.record.locations.state);
    let data = PathBuf::from(&journey.original.record.locations.data);
    let base_dir = journey.fixture.pointer.parent().unwrap().parent().unwrap();

    // Index A ("p5-ok") has a valid canonical source so JobKind::Rebuild queues cleanly.
    let (reg_ok, db_ok) = register_real_indexed_folder(
        &state,
        &data,
        &base_dir.join("src-p5-ok"),
        "p5-ok",
        "ok.txt",
        b"rebuild ok\n",
    )?;
    fs::write(&db_ok, b"corrupt sqlite bytes")?;
    // Seeded "munarium" lacks proof of the saved settings when its stored index is missing.
    fs::remove_dir_all(data.join("collections-1.4").join("munarium"))?;
    kept::failed_first_pass(&journey.original.record.locations, "p5-first")?;
    let never = "AIRK has not indexed this folder yet: \"p5-first\". Open it in AIRK Management to see why.";

    // 1. Plan (review page) may say what Setup is going to do.
    journey.run(SetupMode::Plan).await?;
    let plan_txt = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
    assert!(
        plan_txt.contains("Setup will request a rebuild for these indexes. Indexes: \"p5-ok\".")
            && plan_txt.contains("AIRK cannot rebuild the index of \"munarium\"")
            && plan_txt.contains(never),
        "review page must report each folder's own outcome: {plan_txt}"
    );

    // 2. Prepare runs through Drain (before queue runs): saved receipt MUST NOT claim a rebuild!
    journey.prepare("repair").await?;
    let after_drain = journey.receipt()?;
    assert!(after_drain.reached(SetupPhase::ServiceDrained));
    assert!(!after_drain.reached(SetupPhase::Placed));
    for item in &after_drain.leftovers {
        assert!(
            !item.reason.contains("AIRK queued it for rebuilding")
                && !item.reason.contains("will be rebuilt"),
            "receipt before queue acceptance must not claim a rebuild: {item:?}"
        );
    }

    // 3. Resume after Drain into Complete (VerifyPlacement runs kept::index_again).
    journey.place()?;
    journey.run(SetupMode::Complete).await?;
    journey.run(SetupMode::Report { failed: false }).await?;
    let final_receipt = journey.receipt()?;

    // Missing "munarium" is reported without queuing a rebuild.
    let munarium_items: Vec<_> = final_receipt
        .leftovers
        .iter()
        .filter(|item| item.item == "munarium")
        .collect();
    assert!(
        munarium_items
            .iter()
            .any(|item| item.reason == super::kept::INDEX_STORAGE_CANNOT_REBUILD),
        "unproved missing index must record the missing-storage outcome: {munarium_items:?}"
    );
    for item in &munarium_items {
        assert!(
            !item.reason.contains("AIRK queued it for rebuilding")
                && !item.reason.contains("will be rebuilt"),
            "refused index must have no rebuild claim left in receipt: {munarium_items:?}"
        );
    }

    // For accepted "p5-ok": queued rebuild recorded AND job present in service_jobs!
    let ok_items: Vec<_> = final_receipt
        .leftovers
        .iter()
        .filter(|item| item.item == "p5-ok")
        .collect();
    assert!(
        ok_items
            .iter()
            .any(|item| item.reason.contains("AIRK queued it for rebuilding")),
        "queued index must record rebuild acceptance: {ok_items:?}"
    );
    assert_eq!(queued_rebuild_jobs(&state, reg_ok.binding)?.len(), 1);
    let first = final_receipt
        .leftovers
        .iter()
        .filter(|item| item.item == "p5-first")
        .collect::<Vec<_>>();
    assert!(
        matches!(first.as_slice(), [item] if item.reason == super::kept::NEVER_INDEXED),
        "{first:?}"
    );

    // Completed installer-result.json summary truthfully reports both queued and refused
    // and never claims "Your indexes and saved service settings were kept."!
    let result_json: Value = serde_json::from_slice(&fs::read(
        journey.request.with_file_name(reuse::RESULT_FILE),
    )?)?;
    let summary = result_json["summary"].as_str().unwrap_or("");
    assert!(
        summary.contains("Your saved service settings and any healthy indexes were kept.")
            && !summary.contains("Your indexes and saved service settings were kept.")
            && summary.contains("AIRK queued these indexes for rebuilding")
            && summary.contains("p5-ok")
            && summary.contains(never)
            && summary.contains("AIRK cannot rebuild the index of \"munarium\" because its stored index folder is missing."),
        "installer result summary must report both queued and refused rebuilds truthfully: {summary}"
    );
    let finish_notice =
        fs::read_to_string(journey.request.with_file_name("leftovers-summary.txt"))?;
    let mut finish = finish_notice.lines();
    assert!(finish.next().is_some_and(|line| line.starts_with(
        "AIRK cannot rebuild the index of \"munarium\" because its stored index folder is missing."
    )));
    assert_eq!(
        finish.next(),
        Some(
            "AIRK queued these indexes for rebuilding. Check their status in AIRK Management. Indexes: \"p5-ok\"."
        )
    );
    assert_eq!(finish.next(), Some(never));
    // RecoveryField::KeepsIndexes must report reindex_refused (not "true") for this repair!
    run_inno_test_request(
        journey.request.clone(),
        SetupMode::RecoveryField(RecoveryField::KeepsIndexes),
    )
    .await?;
    assert_eq!(
        fs::read_to_string(journey.request.with_file_name("recovery-keeps-indexes.txt"))?.trim(),
        "reindex_refused"
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn repair_truthful_completion_text_and_keeps_indexes_for_deleted_db_deleted_slot_and_healthy()
-> Result<()> {
    // Part A: Repair with deleted index.sqlite3 (with leftover -wal/-shm), deleted active
    // incarnations/<slot>, and a healthy sibling index.
    {
        let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
        let state = PathBuf::from(&journey.original.record.locations.state);
        let data = PathBuf::from(&journey.original.record.locations.data);
        let base_dir = journey.fixture.pointer.parent().unwrap().parent().unwrap();

        let (reg_del_db, db_del) = register_real_indexed_folder(
            &state,
            &data,
            &base_dir.join("src-del-db"),
            "del-db",
            "a.txt",
            b"deleted db content\n",
        )?;
        let (reg_del_slot, db_slot) = register_real_indexed_folder(
            &state,
            &data,
            &base_dir.join("src-del-slot"),
            "del-slot",
            "b.txt",
            b"deleted slot content\n",
        )?;
        let (_reg_healthy, db_healthy) = register_real_indexed_folder(
            &state,
            &data,
            &base_dir.join("src-healthy"),
            "healthy-keep",
            "c.txt",
            b"healthy sibling content\n",
        )?;
        let healthy_before = fs::read(&db_healthy)?;

        // Delete index.sqlite3 leaving stale -wal and -shm files.
        let db_slot_dir = db_del.parent().unwrap().to_path_buf();
        fs::remove_file(&db_del)?;
        fs::write(db_slot_dir.join("index.sqlite3-wal"), b"stale wal")?;
        fs::write(db_slot_dir.join("index.sqlite3-shm"), b"stale shm")?;
        // Delete active incarnations/<slot> folder while active.json remains.
        fs::remove_dir_all(db_slot.parent().unwrap())?;

        journey.run(SetupMode::Plan).await?;
        let plan_txt = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
        assert!(
            plan_txt.contains("del-db")
                && plan_txt.contains("del-slot")
                && !plan_txt.contains("healthy-keep")
                && plan_txt
                    .contains("keeps the saved service settings, healthy indexes, cache and logs")
                && !plan_txt.contains("keeps its indexes"),
            "review must name deleted-db and deleted-slot indexes and not claim all indexes kept: {plan_txt}"
        );
        journey.prepare("repair").await?;
        // Right after Prepare (Drain), keeps-indexes must already report "reindex" (not "true").
        run_inno_test_request(
            journey.request.clone(),
            SetupMode::RecoveryField(RecoveryField::KeepsIndexes),
        )
        .await?;
        assert_eq!(
            fs::read_to_string(journey.request.with_file_name("recovery-keeps-indexes.txt"))?
                .trim(),
            "reindex"
        );
        journey.place()?;
        journey.run(SetupMode::Complete).await?;
        journey.run(SetupMode::Report { failed: false }).await?;

        run_inno_test_request(
            journey.request.clone(),
            SetupMode::RecoveryField(RecoveryField::KeepsIndexes),
        )
        .await?;
        assert_eq!(
            fs::read_to_string(journey.request.with_file_name("recovery-keeps-indexes.txt"))?
                .trim(),
            "reindex"
        );
        assert_eq!(queued_rebuild_jobs(&state, reg_del_db.binding)?.len(), 1);
        assert_eq!(queued_rebuild_jobs(&state, reg_del_slot.binding)?.len(), 1);
        assert_eq!(fs::read(&db_healthy)?, healthy_before);

        let result_json: Value = serde_json::from_slice(&fs::read(
            journey.request.with_file_name(reuse::RESULT_FILE),
        )?)?;
        let summary = result_json["summary"].as_str().unwrap_or("");
        assert!(
            summary.contains("Your saved service settings and any healthy indexes were kept.")
                && !summary.contains("Your indexes and saved service settings were kept.")
                && summary.contains("del-db")
                && summary.contains("del-slot"),
            "repair summary with rebuilds must not claim all indexes were kept: {summary}"
        );
    }

    // Part B: Healthy repair (no rebuilds) keeps "Your indexes and saved service settings were kept.",
    // "keeps its indexes, state, cache and logs", and "true".
    {
        let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
        journey.run(SetupMode::Plan).await?;
        let healthy_plan = fs::read_to_string(journey.request.with_file_name("plan.txt"))?;
        assert!(
            healthy_plan.contains("keeps its indexes, state, cache and logs"),
            "healthy repair plan must keep exact action sentence: {healthy_plan}"
        );
        journey.prepare("repair").await?;
        journey.place()?;
        journey.run(SetupMode::Complete).await?;
        journey.run(SetupMode::Report { failed: false }).await?;
        run_inno_test_request(
            journey.request.clone(),
            SetupMode::RecoveryField(RecoveryField::KeepsIndexes),
        )
        .await?;
        assert_eq!(
            fs::read_to_string(journey.request.with_file_name("recovery-keeps-indexes.txt"))?
                .trim(),
            "true"
        );
        let result_json: Value = serde_json::from_slice(&fs::read(
            journey.request.with_file_name(reuse::RESULT_FILE),
        )?)?;
        let summary = result_json["summary"].as_str().unwrap_or("");
        assert!(
            summary.contains("Your indexes and saved service settings were kept."),
            "healthy repair summary must keep exact sentence: {summary}"
        );
    }

    // Part C: Row 5 KeepStorage with data folder PRESENT and one damaged index + one healthy
    // sibling does not claim "keeps its indexes and settings".
    {
        let mut base = fixture(false)?;
        let account = base
            .pointer
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("account-row5-damaged");
        airk_ipc::endpoint::prepare_root(&account)?;
        let default_root = account.join("AIRK Service");
        airk_ipc::endpoint::prepare_root(&default_root)?;
        let install_id = plan::fresh_install_id(Incarnation::from_bytes([0x99; 16]));
        let trim_root = |index: usize| {
            display_path(&default_root.join(plan::managed_storage_suffix(install_id, index)))
        };
        base.original.record.locations = airk_core::install_record::Locations {
            program: display_path(&default_root.join("program")),
            data: trim_root(0),
            state: trim_root(1),
            cache: trim_root(2),
            logs: trim_root(3),
        };
        base.original.record.install_id = install_id;
        base.original.pointer.install_id = install_id;
        base.original.pointer.program = base.original.record.locations.program.clone();
        let state = PathBuf::from(&base.original.record.locations.state);
        let data = PathBuf::from(&base.original.record.locations.data);
        let program = PathBuf::from(&base.original.record.locations.program);
        airk_ipc::endpoint::prepare_root(&state)?;
        airk_ipc::endpoint::prepare_root(&data)?;
        airk_ipc::endpoint::prepare_root(&program)?;
        let (_, bad_db) = register_real_indexed_folder(
            &state,
            &data,
            &account.join("src-bad"),
            "row5-bad",
            "bad.txt",
            b"bad index content\n",
        )?;
        let (_, good_db) = register_real_indexed_folder(
            &state,
            &data,
            &account.join("src-good"),
            "row5-good",
            "good.txt",
            b"good index content\n",
        )?;
        let good_before = fs::read(&good_db)?;
        fs::write(&bad_db, b"corrupt sqlite bytes")?;
        // Orphan the pointer (delete program + active-setup + setup-history).
        fs::remove_dir_all(&program)?;
        let _ = fs::remove_file(base.pointer.with_file_name("active-setup.json"));
        let _ = fs::remove_dir_all(base.pointer.with_file_name("setup-history"));
        write(&base.pointer, &canonical(&base.original.pointer))?;

        let pkg = account.join("pkg-row5-damaged");
        let (_op, req) = stage_candidate(
            &base,
            &base.original.record,
            &pkg,
            VERSION,
            Incarnation::from_bytes([0x9a; 16]),
            OperationKind::Install,
            &[],
        )?;
        let _scope = scoped_platform(&base, pkg.join(&base.original.record.executables.airk.path));
        PLATFORM.with_borrow(|p| {
            let plat = p.as_ref().unwrap();
            plat.account.replace(Some(account.clone()));
            plat.version.set(VERSION);
        });
        run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Plan),
            clock,
            Some(ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [true; 4],
                program_explicit: false,
            }),
            true,
        )
        .await?;
        let plan_txt = fs::read_to_string(pkg.join("plan.txt"))?;
        assert!(
            plan_txt.contains("keeps the saved service settings and any healthy indexes.")
                && !plan_txt.contains("keeps its indexes and settings")
                && plan_txt.contains("row5-bad")
                && !plan_txt.contains("row5-good"),
            "Row 5 KeepStorage with present data and one damaged index must not claim all indexes kept: {plan_txt}"
        );
        assert_eq!(fs::read(&good_db)?, good_before);
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn g11_damaged_settings_repair_resumes_after_admission_and_admits_new_indexes() -> Result<()>
{
    const CHILD: &str = "AIRK_G11_ADMISSION_CHILD";
    if let Some(path) = std::env::var_os(CHILD) {
        let request = PathBuf::from(path).canonicalize()?;
        let temporary = std::env::temp_dir().canonicalize()?;
        ensure!(
            request.starts_with(temporary),
            "fixture request is outside temporary storage"
        );
        let folder = request.parent().context("fixture request folder missing")?;
        let root = folder.parent().context("fixture root missing")?;
        ensure!(
            root.file_name()
                .is_some_and(|name| name == "private-installation"),
            "fixture root differs"
        );
        let pointer = root.join("install-pointer/current.json");
        let installed = files::read_installation_at_pointer(&pointer, false)?
            .context("fixture installation missing")?;
        let _scope = scoped_pointer(
            &pointer,
            installed.record.signing.clone(),
            folder.join(&installed.record.executables.airk.path),
        );
        PLATFORM.with_borrow(|platform| {
            let platform = platform.as_ref().unwrap();
            platform.version.set("1.9.202");
            platform.exit_after_interruption.set(true);
        });
        let mut approved = managed_fixture_request(request, SetupMode::Prepare);
        approved.confirm_settings_reset = true;
        arm_interruption("admitted");
        run_with_placement(
            approved,
            clock,
            Some(ManagedPlacement::Initial(ReviewedPlacement {
                transition: Transition::Retain,
                prior_digest: Some(installed.pointer.record_sha256),
                bases: [None, None, None, None],
                unchosen: [false; 4],
                operation_digest: None,
            })),
            true,
        )
        .await?;
        bail!("the child passed the admission stop");
    }
    let mut same = SamePackage::new()?;
    let state = PathBuf::from(&same.original.record.locations.state);
    let data = PathBuf::from(&same.original.record.locations.data);
    let base = same.fixture.pointer.parent().unwrap().parent().unwrap();
    register_real_indexed_folder(
        &state,
        &data,
        &base.join("earlier-source"),
        "earlier",
        "doc.txt",
        b"keep this index",
    )?;
    let old_db = state.join("service-1.4.sqlite3");
    fs::write(&old_db, b"damaged settings kept for the owner")?;
    let review = same.review().await?;
    assert_eq!(review["action"], "new-settings");
    assert_eq!(review["placement_kind"], "repair");
    assert_eq!(review["blockers"], json!([]));
    let initial_summary = review["summary"]
        .as_str()
        .context("native review summary missing")?;
    assert!(
        initial_summary
            .contains("Setup keeps the earlier folders under these new names:\r\n  Settings: ")
    );
    assert!(initial_summary.contains("\r\n  Indexes: "));
    assert!(initial_summary.contains(settings_reset::EARLIER_FOLDERS_SPACE));
    let digest = review["settings_review_sha256"]
        .as_str()
        .context("native approval binding missing")?;
    assert_eq!(digest.len(), 64);
    fs::write(&old_db, [0; 110])?;
    let changed_diagnosis = same.review().await?;
    assert_eq!(changed_diagnosis["action"], "new-settings");
    assert_ne!(changed_diagnosis["settings_review_sha256"], digest);
    fs::write(&old_db, b"damaged settings kept for the owner")?;
    assert_eq!(same.review().await?["settings_review_sha256"], digest);
    same.operation.kind = OperationKind::Repair;
    let reviewed = || {
        ManagedPlacement::Initial(ReviewedPlacement {
            transition: Transition::Retain,
            prior_digest: Some(same.original.pointer.record_sha256),
            bases: [None, None, None, None],
            unchosen: [false; 4],
            operation_digest: None,
        })
    };
    let refused = same.run(SetupMode::Prepare, reviewed()).await.unwrap_err();
    assert!(
        format!("{refused:#}").contains("state_database_damaged"),
        "{refused:#}"
    );
    assert_eq!(fs::read(&old_db)?, b"damaged settings kept for the owner");

    let request = same.folder.join("operation-request.json");
    write(&request, &canonical(&same.operation))?;
    let test_path = module_path!().split_once("::").unwrap().1;
    let status = Command::new(std::env::current_exe()?)
        .args(["--exact", &format!("{test_path}::g11_damaged_settings_repair_resumes_after_admission_and_admits_new_indexes")])
        .env(CHILD, &request)
        .status()?;
    assert_eq!(status.code(), Some(INTERRUPTED));
    let record =
        settings_reset::Pending::load(&same.fixture.pointer)?.context("reset record missing")?;
    let saved = record
        .leftovers()
        .map(|(path, _)| path.to_path_buf())
        .collect::<Vec<_>>();
    assert_eq!(saved.len(), 2);
    assert_eq!(
        fs::read(saved[0].join("service-1.4.sqlite3"))?,
        b"damaged settings kept for the owner"
    );
    assert!(saved[1].join("service-data-1.4.owner.json").is_file());
    assert!(
        same.fixture
            .pointer
            .with_file_name("setup-history")
            .join(format!(
                "{}.json",
                same.original.record.installed_by.operation_id
            ))
            .is_file(),
        "the earlier setup must be archived before its folders move"
    );
    assert!(start_gate(&state).is_err());

    for mode in [
        SetupMode::Prepare,
        SetupMode::Complete,
        SetupMode::SealInno,
        SetupMode::Report { failed: false },
    ] {
        if mode == SetupMode::Complete {
            place_fixture_payload(&same.operation, &request)?;
        }
        run_with_placement(
            managed_fixture_request(request.clone(), mode),
            clock,
            None,
            true,
        )
        .await?;
    }
    let installed = files::read_installation()?.context("repaired installation missing")?;
    assert_eq!(
        installed.record.installed_by.operation_id,
        same.operation.operation_id
    );
    let finish = installer_result(&same.folder)?;
    let summary = finish["summary"]
        .as_str()
        .context("completion summary missing")?;
    assert!(
        summary.contains("uses new settings") && summary.contains("add your folders again"),
        "{summary}"
    );
    assert!(summary.contains("Setup kept the earlier folders under these new names:"));
    assert!(summary.contains(&format!("  Settings: {}", display_path(&saved[0]))));
    assert!(summary.contains(&format!("  Indexes: {}", display_path(&saved[1]))));
    for folder in &saved {
        assert!(summary.contains(&display_path(folder)), "{summary}");
    }
    assert!(settings_reset::Pending::load(&same.fixture.pointer)?.is_none());
    assert_eq!(
        settings_reset::previous_settings_folders(
            &same.fixture.pointer,
            installed.record.install_id
        )?
        .len(),
        2
    );

    register_real_indexed_folder(
        &state,
        &data,
        &base.join("new-source"),
        "new-folder",
        "new.txt",
        b"new index after settings reset",
    )?;
    assert!(data.join("service-data-1.4.owner.json").is_file());
    assert!(saved[1].join("collections-1.4").is_dir());

    // Remove everything applies only to the current state and indexes.
    let mut purge = same.operation.clone();
    purge.operation_id = Incarnation::from_bytes([0xbc; 16]);
    purge.kind = OperationKind::Uninstall;
    purge.acknowledgements.index_reset = true;
    purge.options.delete_indexes = IndexDeletion::Purge;
    let remove_folder = same.folder.with_file_name("remove package");
    airk_ipc::endpoint::prepare_root(&remove_folder)?;
    write(
        &remove_folder.join(INVENTORY_FILE),
        &fs::read(same.folder.join(INVENTORY_FILE))?,
    )?;
    let removal_request = remove_folder.join("operation.json");
    write(&removal_request, &canonical(&purge))?;
    run_inno_test_request(removal_request, SetupMode::Complete).await?;
    run_inno_test_request(
        remove_folder.join("operation-request.json"),
        SetupMode::FinishInnoRemoval,
    )
    .await?;
    let receipt =
        files::read_receipt(&state, &purge.operation_id)?.context("removal receipt missing")?;
    for folder in &saved {
        assert!(receipt.leftovers.iter().any(|notice| {
            notice.item == display_path(folder) && notice.reason == settings_reset::LEFT_REMOVAL
        }));
        assert!(folder.is_dir());
    }
    assert_eq!(
        fs::read(saved[0].join("service-1.4.sqlite3"))?,
        b"damaged settings kept for the owner"
    );
    assert!(saved[1].join("collections-1.4").is_dir());
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn g11_pre_admission_interruptions_restore_both_original_folders() -> Result<()> {
    const CHILD: &str = "AIRK_G11_INTERRUPT_CHILD";
    if let Some(pointer) = std::env::var_os(CHILD) {
        let pointer = PathBuf::from(pointer).canonicalize()?;
        ensure!(
            pointer.starts_with(std::env::temp_dir().canonicalize()?),
            "fixture pointer is outside temporary storage"
        );
        let pending =
            settings_reset::Pending::load(&pointer)?.context("child recovery record missing")?;
        let at = std::env::var("AIRK_G11_INTERRUPT_AT")?;
        pending.advance_observing(|checkpoint| {
            if checkpoint == at {
                std::process::exit(INTERRUPTED);
            }
            Ok(())
        })?;
        bail!("fixture did not interrupt at {at}");
    }
    let test_path = module_path!().split_once("::").unwrap().1;
    for point in [
        "record-written",
        "first-rename",
        "second-rename",
        "new-folders",
    ] {
        let mut same = SamePackage::new()?;
        let state = PathBuf::from(&same.original.record.locations.state);
        let data = PathBuf::from(&same.original.record.locations.data);
        let base = same.fixture.pointer.parent().unwrap().parent().unwrap();
        register_real_indexed_folder(
            &state,
            &data,
            &base.join("source"),
            "original",
            "note",
            b"earlier data",
        )?;
        fs::write(state.join("service-1.4.sqlite3"), b"damaged settings")?;
        let old_owner = fs::read(data.join("service-data-1.4.owner.json"))?;
        let pointer = same.fixture.pointer.clone();
        let before = fs::read(&pointer)?;
        same.operation.kind = OperationKind::Repair;
        let prior = Installed {
            pointer: same.original.pointer.clone(),
            record: same.original.record.clone(),
        };
        let review = settings_reset::review(Host::Windows, &same.operation, Some(&prior))?.unwrap();
        let pending = settings_reset::Pending::write(&pointer, &same.operation, &prior, &review)?
            .context("fixture reset journal")?;
        let saved = pending
            .leftovers()
            .map(|(path, _)| path.to_path_buf())
            .collect::<Vec<_>>();
        drop(pending);
        let status = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                &format!(
                    "{test_path}::g11_pre_admission_interruptions_restore_both_original_folders"
                ),
            ])
            .env(CHILD, &pointer)
            .env("AIRK_G11_INTERRUPT_AT", point)
            .status()?;
        assert_eq!(status.code(), Some(INTERRUPTED), "{point}");
        if point == "second-rename" {
            let start = start_gate(&state)
                .err()
                .context("AIRK could start during reset")?;
            let message = format!("{start:#}");
            assert!(
                message.contains("Open the same installer to restore the original folders")
                    && message.contains("settings-reset.json"),
                "{message}"
            );
        }
        let preview = same.folder.join("operation-preview.json");
        write(&preview, &canonical(&same.operation))?;
        let before_restore = same.review().await.unwrap_err();
        assert!(
            format!("{before_restore:#}").contains("settings-reset.json"),
            "{before_restore:#}"
        );
        settings_reset::restore(&pointer, &preview, &same.operation, Host::Windows, clock)?;
        assert_eq!(fs::read(&pointer)?, before, "{point}");
        assert_eq!(
            fs::read(state.join("service-1.4.sqlite3"))?,
            b"damaged settings",
            "{point}"
        );
        assert_eq!(
            fs::read(data.join("service-data-1.4.owner.json"))?,
            old_owner,
            "{point}"
        );
        assert!(saved.iter().all(|path| !path.exists()), "{point}");
        assert!(
            settings_reset::Pending::load(&pointer)?.is_none(),
            "{point}"
        );
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn g11_checks_both_folder_names_and_busy_files_before_moving_either_folder() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    for fault in ["collision", "file in use", "foreign record"] {
        let mut same = SamePackage::new()?;
        let state = PathBuf::from(&same.original.record.locations.state);
        let data = PathBuf::from(&same.original.record.locations.data);
        let root = same.fixture.pointer.parent().unwrap().parent().unwrap();
        register_real_indexed_folder(
            &state,
            &data,
            &root.join("chosen source"),
            "previous",
            "doc",
            b"old data",
        )?;
        fs::write(state.join("service-1.4.sqlite3"), b"corrupt")?;
        same.review().await?;
        same.operation.kind = OperationKind::Repair;
        let prior = Installed {
            pointer: same.original.pointer.clone(),
            record: same.original.record.clone(),
        };
        let review = settings_reset::review(Host::Windows, &same.operation, Some(&prior))?.unwrap();
        let name = review.data.as_ref().unwrap().destination().to_path_buf();
        let before = fs::read(&same.fixture.pointer)?;
        let lock = if fault == "file in use" {
            use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
            Some(
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(FILE_SHARE_READ)
                    .open(data.join("service-data-1.4.owner.json"))?,
            )
        } else {
            None
        };
        if fault == "collision" {
            airk_ipc::endpoint::prepare_root(&name)?;
            fs::write(name.join("belongs-to-user.txt"), b"keep")?;
        }
        if fault == "foreign record" {
            write(
                &same.fixture.pointer.with_file_name("settings-reset.json"),
                b"{\"schema\":\"unknown/22\"}",
            )?;
        }
        let request = same.folder.join("operation-request.json");
        write(&request, &canonical(&same.operation))?;
        let mut approved = managed_fixture_request(request, SetupMode::Prepare);
        approved.confirm_settings_reset = true;
        let error = run_with_placement(
            approved,
            clock,
            Some(ManagedPlacement::Initial(ReviewedPlacement {
                transition: Transition::Retain,
                prior_digest: Some(same.original.pointer.record_sha256),
                bases: [None, None, None, None],
                unchosen: [false; 4],
                operation_digest: None,
            })),
            true,
        )
        .await
        .unwrap_err();
        let detail = format!("{error:#}");
        let expected = match fault {
            "collision" => "already exists",
            "file in use" => "Close the program using",
            _ => "settings-reset.json",
        };
        assert!(detail.contains(expected), "{fault}: {detail}");
        assert_eq!(fs::read(&same.fixture.pointer)?, before, "{fault}");
        assert_eq!(
            fs::read(state.join("service-1.4.sqlite3"))?,
            b"corrupt",
            "{fault}"
        );
        assert!(data.join("collections-1.4").is_dir());
        assert!(!review.state.as_ref().unwrap().destination().exists());
        if fault == "collision" {
            assert_eq!(fs::read(name.join("belongs-to-user.txt"))?, b"keep");
        }
        if fault == "foreign record" {
            assert_eq!(
                fs::read(same.fixture.pointer.with_file_name("settings-reset.json"))?,
                b"{\"schema\":\"unknown/22\"}"
            );
        }
        drop(lock);
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn deleted_state_does_not_lose_the_original_settlement_guard() -> Result<()> {
    let same = SamePackage::new()?;
    let state = PathBuf::from(&same.original.record.locations.state);
    let program = PathBuf::from(&same.original.record.locations.program);
    let data = PathBuf::from(&same.original.record.locations.data);
    let saved_state = state.with_extension("saved");
    let saved_program = program.with_extension("saved");
    let saved_data = data.with_extension("saved");
    let pointer = fs::read(&same.fixture.pointer)?;
    fs::rename(&state, &saved_state)?;
    let before_move = same.review().await.unwrap_err();
    let before_move = format!("{before_move:#}");
    assert!(
        before_move.contains("setup_owner_refused")
            && before_move.contains("Restore the original folder")
            && before_move.contains(&display_path(&state)),
        "{before_move}"
    );
    fs::rename(&program, &saved_program)?;
    fs::rename(&data, &saved_data)?;
    let after_move = same.review().await.unwrap_err();
    assert_eq!(format!("{after_move:#}"), before_move);
    assert_eq!(fs::read(&same.fixture.pointer)?, pointer);
    assert!(!state.exists() && !program.exists() && !data.exists());
    fs::rename(&saved_state, &state)?;
    fs::rename(&saved_program, &program)?;
    fs::rename(&saved_data, &data)?;
    assert_eq!(same.review().await?["action"], "reuse");
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn private_windows_probe_of_missing_state_after_moving_the_settled_owner() -> Result<()> {
    let mut same = SamePackage::new()?;
    let base = same.fixture.pointer.parent().unwrap().parent().unwrap();
    let account = base.join("new local app data");
    airk_ipc::endpoint::prepare_root(&account)?;
    PLATFORM.with_borrow(|p| p.as_ref().unwrap().account.replace(Some(account)));
    let program = PathBuf::from(&same.original.record.locations.program);
    set_fixture_uninstall_registration(Some(stock_app_key(&program)), None);
    for path in [
        &same.original.record.locations.program,
        &same.original.record.locations.data,
        &same.original.record.locations.state,
    ] {
        let path = Path::new(path);
        fs::rename(path, path.with_extension("saved"))?;
    }
    let owner = same
        .fixture
        .pointer
        .with_file_name(transaction::ACTIVE_FILE);
    fs::rename(&owner, owner.with_extension("saved"))?;
    let reviewed = same.review().await?;
    eprintln!("Fresh review after moving active-setup.json: {reviewed}");
    assert_eq!(reviewed["action"], "install");
    assert_eq!(reviewed["blockers"], json!([]));
    same.operation.locations = serde_json::from_value(reviewed["locations"].clone())?;
    same.operation.options.skip_path_alias_check = true;
    let bases = ["data", "state", "cache", "logs"]
        .map(|role| fs::read_to_string(same.folder.join(format!("plan-base-{role}.txt"))));
    let [data, state, cache, logs] = bases;
    let placement = ManagedPlacement::Initial(ReviewedPlacement {
        transition: Transition::Fresh,
        prior_digest: None,
        bases: [data?, state?, cache?, logs?].map(|path| Some(PathBuf::from(path.trim()))),
        unchosen: [false; 4],
        operation_digest: None,
    });
    same.run(SetupMode::Prepare, placement).await?;
    set_fixture_uninstall_registration(None, None);
    let request = same.folder.join("operation-request.json");
    place_fixture_payload(&same.operation, &request)?;
    let new_program = Path::new(&same.operation.locations.program);
    write(&new_program.join("unins000.exe"), b"fixture uninstaller")?;
    write(&new_program.join("unins000.dat"), b"fixture uninstall log")?;
    run_inno_test_request(request.clone(), SetupMode::Complete).await?;
    run_inno_test_request(request, SetupMode::SealInno).await?;
    let installed = files::read_installation()?.context("new installation missing")?;
    assert_ne!(installed.record.install_id, same.original.record.install_id);
    assert!(owner.with_extension("saved").is_file());
    register_real_indexed_folder(
        Path::new(&installed.record.locations.state),
        Path::new(&installed.record.locations.data),
        &base.join("fresh source"),
        "new-source",
        "new.txt",
        b"new index after losing the state folder",
    )?;
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn missing_settings_offer_repair_and_uninitialized_install_still_offers_reuse() -> Result<()>
{
    // Part A: Fresh installation that never opened a database (no service-data-1.4.owner.json
    // and no service-1.4.sqlite3) must continue to offer Reuse with zero blockers.
    {
        let same = SamePackage::new()?;
        let state = PathBuf::from(&same.original.record.locations.state);
        let data = PathBuf::from(&same.original.record.locations.data);
        assert!(!state.join("service-1.4.sqlite3").exists());
        assert!(!data.join("service-data-1.4.owner.json").exists());
        let reviewed = same.review().await?;
        assert_eq!(reviewed["state"], "reviewed");
        assert_eq!(reviewed["action"], "reuse");
        assert_eq!(reviewed["blockers"], json!([]));
        assert_eq!(
            fs::read_to_string(same.folder.join("plan-has-blockers.txt"))?.trim(),
            "false"
        );
    }

    // Part B: When service-1.4.sqlite3, service-1.4.owner.json and index-catalog-genesis.json
    // are all deleted while <data>/service-data-1.4.owner.json remains, both Reuse and
    // Repair/Upgrade must refuse with in_place_state_incompatible before any change.
    {
        let mut same = SamePackage::new()?;
        let state = PathBuf::from(&same.original.record.locations.state);
        let data = PathBuf::from(&same.original.record.locations.data);
        let base_dir = same.fixture.pointer.parent().unwrap().parent().unwrap();
        let _ = register_real_indexed_folder(
            &state,
            &data,
            &base_dir.join("src-stripped"),
            "stripped-col",
            "doc.txt",
            b"bound data folder\n",
        )?;
        assert!(data.join("service-data-1.4.owner.json").is_file());
        // Healthy first -> offers reuse.
        let healthy = same.review().await?;
        assert_eq!(healthy["action"], "reuse");
        assert_eq!(healthy["blockers"], json!([]));

        // Delete all three registry files while leaving <state> and <state>/setup in place.
        for name in [
            "service-1.4.sqlite3",
            "service-1.4.sqlite3-wal",
            "service-1.4.sqlite3-shm",
            "service-1.4.owner.json",
            "index-catalog-genesis.json",
        ] {
            let path = state.join(name);
            if path.exists() {
                fs::remove_file(path)?;
            }
        }
        assert!(state.join("setup").is_dir());
        assert!(data.join("service-data-1.4.owner.json").is_file());

        let pointer_before = fs::read(&same.fixture.pointer)?;
        let reviewed = same.review().await?;
        assert_eq!(reviewed["action"], "repair");
        assert_eq!(reviewed["blockers"], json!([]));
        assert_eq!(
            fs::read_to_string(same.folder.join("plan-needs-state-reset-confirmation.txt"))?.trim(),
            "false"
        );
        let plan = reviewed["summary"].as_str().unwrap();
        assert!(
            plan.contains("The AIRK settings database is missing."),
            "{plan}"
        );
        assert!(
            plan.contains("add your folders again") && plan.contains("uses disk space")
                || plan.contains("use disk space"),
            "{plan}"
        );
        assert!(!plan.contains("keeps its indexes"));
        assert_eq!(fs::read(&same.fixture.pointer)?, pointer_before);
        same.operation.kind = OperationKind::Repair;
        same.run(
            SetupMode::Prepare,
            ManagedPlacement::Initial(ReviewedPlacement {
                transition: Transition::Retain,
                prior_digest: Some(same.original.pointer.record_sha256),
                bases: [None, None, None, None],
                unchosen: [false; 4],
                operation_digest: None,
            }),
        )
        .await?;
        assert!(!data.join("service-data-1.4.owner.json").exists());
        assert!(data.is_dir() && state.is_dir());
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn in_place_settings_database_refusal_actions_reach_working_installation() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    // Actions 1 & 2: Lock -> close holding program -> reuse; Corrupt -> restore backup -> repair.
    {
        let same = SamePackage::new()?;
        let state = PathBuf::from(&same.original.record.locations.state);
        let data = PathBuf::from(&same.original.record.locations.data);
        let db = state.join("service-1.4.sqlite3");
        let base_dir = same.fixture.pointer.parent().unwrap().parent().unwrap();
        let _ = register_real_indexed_folder(
            &state,
            &data,
            &base_dir.join("src-inplace-actions"),
            "inplace-actions",
            "note.txt",
            b"healthy db content\n",
        )?;
        let backup_db = fs::read(&db)?;

        // Action 1: Hold service-1.4.sqlite3 exclusively -> refusal preserves sharing cause at end.
        let held = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&db)?;
        let reviewed = same.review().await?;
        assert_eq!(reviewed["action"], "repair");
        assert_eq!(
            fs::read_to_string(same.folder.join("plan-has-blockers.txt"))?.trim(),
            "true"
        );
        let locked_plan = fs::read_to_string(same.folder.join("plan.txt"))?;
        assert!(
            locked_plan.contains("state_database_unreadable:")
                && locked_plan.contains(&display_path(&db))
                && locked_plan.contains("Nothing was changed.")
                && locked_plan.contains("Close programs using it")
                && locked_plan.contains("os error 32"),
            "{locked_plan}"
        );
        // Follow action ("Close any program using it"): release handle -> Reuse succeeds.
        drop(held);
        let after_unlock = same.review().await?;
        assert_eq!(after_unlock["action"], "reuse");
        assert_eq!(after_unlock["blockers"], json!([]));

        // Damaged settings require a dedicated approval. Restoring a backup
        // instead keeps the original healthy installation.
        fs::write(&db, b"corrupt settings database bytes")?;
        let review = same.review().await?;
        assert_eq!(review["action"], "new-settings");
        assert_eq!(review["placement_kind"], "repair");
        assert_eq!(review["blockers"], json!([]));
        assert_eq!(fs::read(&db)?, b"corrupt settings database bytes");
        fs::write(&db, &backup_db)?;
        let after_restore = same.review().await?;
        assert_eq!(after_restore["action"], "reuse");
        assert_eq!(after_restore["blockers"], json!([]));
    }

    // Action 3: Without a backup (even in WAL mode with -wal and -shm present), tested for BOTH
    // <program> present and <program> deleted while setup records (active-setup.json) stay:
    // move service-1.4.sqlite3, -wal, -shm, service-1.4.owner.json and index-catalog-genesis.json
    // out of <state> while leaving <state>/setup in place, move <data> to another folder, and run
    // Setup again (no uninstall needed). Verify the repaired AIRK works and can add a new folder.
    for (case_idx, program_deleted) in [false, true].into_iter().enumerate() {
        let mut base = fixture(true)?;
        let account = base
            .pointer
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("account-inplace-nobackup-{case_idx}"));
        airk_ipc::endpoint::prepare_root(&account)?;
        let default_root = account.join("AIRK Service");
        airk_ipc::endpoint::prepare_root(&default_root)?;
        let install_op_id = Incarnation::from_bytes([0xb1 + case_idx as u8; 16]);
        let install_id = plan::fresh_install_id(install_op_id);
        let trim_root = |root: &Path, id: Incarnation, index: usize| {
            display_path(&root.join(plan::managed_storage_suffix(id, index)))
        };
        let initial_locations = airk_core::install_record::Locations {
            program: display_path(&default_root.join("program")),
            data: trim_root(&default_root, install_id, 0),
            state: trim_root(&default_root, install_id, 1),
            cache: trim_root(&default_root, install_id, 2),
            logs: trim_root(&default_root, install_id, 3),
        };
        base.original.record.locations = initial_locations.clone();
        base.original.pointer.program = initial_locations.program.clone();
        base.operation.locations = initial_locations.clone();

        let journey = ReinstallJourney::with_fixture(base)?;
        PLATFORM.with_borrow(|p| {
            p.as_ref().unwrap().account.replace(Some(account.clone()));
        });
        let install_op = journey.operation(0xb1 + case_idx as u8, OperationKind::Install);
        let installed = journey.install(&install_op).await?;
        let program = PathBuf::from(&installed.record.locations.program);
        let state = PathBuf::from(&installed.record.locations.state);
        let data = PathBuf::from(&installed.record.locations.data);
        let _ = register_real_indexed_folder(
            &state,
            &data,
            &account.join("src-wal-corrupt"),
            "wal-corrupt",
            "file.txt",
            b"wal indexed data\n",
        )?;
        let _ = write_fixture_wal(&state, Incarnation::from_bytes([0xb9; 16]))?;
        assert!(state.join("service-1.4.sqlite3-wal").is_file());
        // Corrupt service-1.4.sqlite3 while leaving -wal, -shm, owner and genesis on disk.
        fs::write(state.join("service-1.4.sqlite3"), b"corrupt wal db bytes")?;
        if program_deleted {
            // Typical deleted-program state: program folder is gone, active-setup.json stays.
            fs::remove_dir_all(&program)?;
            assert!(
                journey
                    .fixture
                    .pointer
                    .with_file_name(transaction::ACTIVE_FILE)
                    .is_file()
            );
        }

        // Run Setup Plan (ManagedPlacement::Review) -> in-place refusal naming exact no-uninstall steps.
        let pkg = account.join("pkg-repair-action");
        let (mut repair_op, repair_req) = stage_candidate(
            &journey.fixture,
            &installed.record,
            &pkg,
            VERSION,
            Incarnation::from_bytes([0xb5 + case_idx as u8; 16]),
            OperationKind::Install,
            &[],
        )?;
        PLATFORM.with_borrow(|p| {
            let plat = p.as_ref().unwrap();
            plat.image
                .replace(pkg.join(&installed.record.executables.airk.path));
            plat.reinstall_time.set(plat.reinstall_time.get() + 10);
        });
        let reinstall_clock = || PLATFORM.with_borrow(|p| p.as_ref().unwrap().reinstall_time.get());
        run_with_placement(
            managed_fixture_request(repair_req.clone(), SetupMode::Plan),
            reinstall_clock,
            Some(ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [true; 4],
                program_explicit: false,
            }),
            true,
        )
        .await?;
        let reviewed = installer_result(&pkg)?;
        assert_eq!(reviewed["action"], "new-settings");
        assert_eq!(reviewed["blockers"], json!([]));
        assert_eq!(
            fs::read(state.join("service-1.4.sqlite3"))?,
            b"corrupt wal db bytes"
        );

        // Follow the exact instructed steps (NO uninstall):
        // 1. Move the 5 registry files out of <state>, leaving <state>/setup in place.
        let moved_registry = account.join("moved-damaged-registry");
        airk_ipc::endpoint::prepare_root(&moved_registry)?;
        for name in [
            "service-1.4.sqlite3",
            "service-1.4.sqlite3-wal",
            "service-1.4.sqlite3-shm",
            "service-1.4.owner.json",
            "index-catalog-genesis.json",
        ] {
            let src = state.join(name);
            if src.exists() {
                fs::rename(&src, moved_registry.join(name))?;
            }
        }
        assert!(state.join("setup").is_dir());

        // 2. Move <data> to another folder.
        let moved_data = account.join("moved-old-data");
        fs::rename(&data, &moved_data)?;

        // 3. Run Setup again (Plan -> Prepare -> place -> Complete).
        run_with_placement(
            managed_fixture_request(repair_req.clone(), SetupMode::Plan),
            reinstall_clock,
            Some(ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [true; 4],
                program_explicit: false,
            }),
            true,
        )
        .await?;
        assert_eq!(
            fs::read_to_string(pkg.join("plan-has-blockers.txt"))?.trim(),
            "false",
            "program_deleted={program_deleted}: plan after following steps must clear blockers: {}",
            fs::read_to_string(pkg.join("plan.txt"))?
        );
        assert_eq!(
            fs::read_to_string(pkg.join("plan-action.txt"))?.trim(),
            "repair"
        );
        repair_op.kind = OperationKind::Repair;
        repair_op.locations = installed.record.locations.clone();
        write(&repair_req, &canonical(&repair_op))?;
        run_with_placement(
            managed_fixture_request(repair_req.clone(), SetupMode::Prepare),
            reinstall_clock,
            Some(ManagedPlacement::Initial(ReviewedPlacement {
                transition: Transition::Retain,
                prior_digest: Some(installed.pointer.record_sha256),
                bases: [None, None, None, None],
                unchosen: [true; 4],
                operation_digest: None,
            })),
            true,
        )
        .await?;
        place_fixture_payload(&repair_op, &repair_req)?;
        write(&program.join("unins000.exe"), b"fixture uninstaller")?;
        write(&program.join("unins000.dat"), b"fixture uninstall log")?;
        run_inno_test_request(repair_req.clone(), SetupMode::Complete).await?;

        // Verify the repaired installation works end-to-end, including adding & indexing a folder!
        let working = files::read_installation()?.context("repaired installation missing")?;
        let repaired_state = PathBuf::from(&working.record.locations.state);
        let repaired_data = PathBuf::from(&working.record.locations.data);
        let (_new_reg, new_idx_db) = register_real_indexed_folder(
            &repaired_state,
            &repaired_data,
            &account.join("src-added-after-repair"),
            "added-after-repair",
            "hello.txt",
            b"searchable after in-place repair\n",
        )?;
        assert!(new_idx_db.is_file() && fs::metadata(&new_idx_db)?.len() > 0);
        assert!(moved_registry.join("service-1.4.sqlite3").is_file());
        assert!(moved_data.join("service-data-1.4.owner.json").is_file());
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn orphaned_pointer_and_kept_data_settings_refusal_actions_reach_working_installation()
-> Result<()> {
    // Part A: Orphaned pointer (no setup records) with damaged OR stripped service-1.4.sqlite3 ->
    // uses in_place_state_incompatible, omits the 4 file names, keeps underlying cause at end;
    // moving <state> and <data> away reaches a working fresh installation that can add a folder.
    {
        let mut base = fixture(false)?;
        let account = base
            .pointer
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("account-orphan-damaged-db");
        airk_ipc::endpoint::prepare_root(&account)?;
        let default_root = account.join("AIRK Service");
        airk_ipc::endpoint::prepare_root(&default_root)?;
        let install_id = plan::fresh_install_id(Incarnation::from_bytes([0xc1; 16]));
        let trim_root = |index: usize| {
            display_path(&default_root.join(plan::managed_storage_suffix(install_id, index)))
        };
        base.original.record.locations = airk_core::install_record::Locations {
            program: display_path(&default_root.join("program")),
            data: trim_root(0),
            state: trim_root(1),
            cache: trim_root(2),
            logs: trim_root(3),
        };
        base.original.record.install_id = install_id;
        base.original.pointer.install_id = install_id;
        base.original.pointer.program = base.original.record.locations.program.clone();
        let state = PathBuf::from(&base.original.record.locations.state);
        let data = PathBuf::from(&base.original.record.locations.data);
        let program = PathBuf::from(&base.original.record.locations.program);
        airk_ipc::endpoint::prepare_root(&state)?;
        airk_ipc::endpoint::prepare_root(&data)?;
        airk_ipc::endpoint::prepare_root(&program)?;
        let _ = register_real_indexed_folder(
            &state,
            &data,
            &account.join("src-orphan-db"),
            "orphan-db",
            "doc.txt",
            b"orphan content\n",
        )?;
        // Corrupt service-1.4.sqlite3 and orphan current.json (delete program + setup records).
        fs::write(state.join("service-1.4.sqlite3"), b"corrupt orphan db")?;
        fs::remove_dir_all(&program)?;
        let _ = fs::remove_file(base.pointer.with_file_name("active-setup.json"));
        let _ = fs::remove_dir_all(base.pointer.with_file_name("setup-history"));
        write(&base.pointer, &canonical(&base.original.pointer))?;

        let pkg = account.join("pkg-orphan-refusal");
        let (mut op, req) = stage_candidate(
            &base,
            &base.original.record,
            &pkg,
            VERSION,
            Incarnation::from_bytes([0xc2; 16]),
            OperationKind::Install,
            &[],
        )?;
        let _scope = scoped_platform(&base, pkg.join(&base.original.record.executables.airk.path));
        PLATFORM.with_borrow(|p| {
            let plat = p.as_ref().unwrap();
            plat.account.replace(Some(account.clone()));
            plat.version.set(VERSION);
        });
        let err = run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Plan),
            clock,
            Some(ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [true; 4],
                program_explicit: false,
            }),
            true,
        )
        .await
        .expect_err("orphaned pointer with damaged settings DB must refuse");
        let msg = format!("{err:#}");
        assert!(
            msg.contains("in_place_state_incompatible: cannot read the AIRK settings database")
                && msg.contains(&display_path(&state.join("service-1.4.sqlite3")))
                && msg.contains(&display_path(&state))
                && msg.contains(&display_path(&data))
                && msg.contains("Nothing was replaced or deleted.")
                && msg.contains(
                    "run Setup again to install AIRK fresh. You will then have to add your folders again. Cause: ",
                ),
            "orphaned pointer refusal must name file, folders, action, and trailing cause: {msg}"
        );
        for forbidden in [
            "-wal",
            "-shm",
            "service-1.4.owner.json",
            "index-catalog-genesis.json",
        ] {
            assert!(
                !msg.contains(forbidden),
                "orphaned pointer message must not name {forbidden}: {msg}"
            );
        }

        // Also verify the stripped-state guard runs inside inspect_orphaned_pointer when all
        // three registry files are deleted while <data>/service-data-1.4.owner.json remains.
        for name in [
            "service-1.4.sqlite3",
            "service-1.4.owner.json",
            "index-catalog-genesis.json",
        ] {
            let p = state.join(name);
            if p.exists() {
                fs::remove_file(p)?;
            }
        }
        let stripped_err = run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Plan),
            clock,
            Some(ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [true; 4],
                program_explicit: false,
            }),
            true,
        )
        .await
        .expect_err("orphaned pointer with stripped state and bound data must refuse");
        let stripped_msg = format!("{stripped_err:#}");
        assert!(
            stripped_msg.contains("in_place_state_incompatible:")
                && stripped_msg.contains(
                    "Cause: the settings database is missing while the data folder is bound to an earlier registry"
                ),
            "stripped orphaned pointer must run guard and preserve cause: {stripped_msg}"
        );

        // Follow the exact instructed action: move <state> and <data> to another folder.
        let backup_state = account.join("moved-orphan-state");
        let backup_data = account.join("moved-orphan-data");
        fs::rename(&state, &backup_state)?;
        fs::rename(&data, &backup_data)?;

        run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Plan),
            clock,
            Some(ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [true; 4],
                program_explicit: false,
            }),
            true,
        )
        .await?;
        assert_eq!(
            fs::read_to_string(pkg.join("plan-has-blockers.txt"))?.trim(),
            "false"
        );
        op.locations = airk_core::install_record::Locations {
            program: fs::read_to_string(pkg.join("plan-location-program.txt"))?
                .trim()
                .to_owned(),
            data: fs::read_to_string(pkg.join("plan-location-data.txt"))?
                .trim()
                .to_owned(),
            state: fs::read_to_string(pkg.join("plan-location-state.txt"))?
                .trim()
                .to_owned(),
            cache: fs::read_to_string(pkg.join("plan-location-cache.txt"))?
                .trim()
                .to_owned(),
            logs: fs::read_to_string(pkg.join("plan-location-logs.txt"))?
                .trim()
                .to_owned(),
        };
        let bases = [
            Some(PathBuf::from(
                fs::read_to_string(pkg.join("plan-base-data.txt"))?.trim(),
            )),
            Some(PathBuf::from(
                fs::read_to_string(pkg.join("plan-base-state.txt"))?.trim(),
            )),
            Some(PathBuf::from(
                fs::read_to_string(pkg.join("plan-base-cache.txt"))?.trim(),
            )),
            Some(PathBuf::from(
                fs::read_to_string(pkg.join("plan-base-logs.txt"))?.trim(),
            )),
        ];
        write(&req, &canonical(&op))?;
        run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Prepare),
            clock,
            Some(ManagedPlacement::Initial(ReviewedPlacement {
                transition: Transition::Fresh,
                prior_digest: None,
                bases,
                unchosen: [true; 4],
                operation_digest: None,
            })),
            true,
        )
        .await?;
        place_fixture_payload(&op, &req)?;
        let placed_prog = PathBuf::from(&op.locations.program);
        write(&placed_prog.join("unins000.exe"), b"fixture uninstaller")?;
        write(&placed_prog.join("unins000.dat"), b"fixture uninstall log")?;
        run_inno_test_request(req.clone(), SetupMode::Complete).await?;

        let working = files::read_installation()?.context("fresh install after orphan move")?;
        let new_state = PathBuf::from(&working.record.locations.state);
        let new_data = PathBuf::from(&working.record.locations.data);
        let (_new_reg, new_idx_db) = register_real_indexed_folder(
            &new_state,
            &new_data,
            &account.join("src-added-after-orphan"),
            "added-after-orphan",
            "hello.txt",
            b"searchable after orphan move\n",
        )?;
        assert!(new_idx_db.is_file() && fs::metadata(&new_idx_db)?.len() > 0);
        assert!(backup_state.is_dir());
        assert!(backup_data.join("service-data-1.4.owner.json").is_file());
    }

    // Part B: Kept data after Keep-data uninstall with damaged service-1.4.sqlite3 ->
    // kept_data_format_unsupported names file, folder, choose-other-folders action, and
    // trailing Cause (without naming the 4 files); choosing other data folders reaches a
    // working fresh installation that can add a folder while leaving kept folders untouched.
    {
        let mut base = fixture(true)?;
        let account = base
            .pointer
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("account-kept-damaged-db");
        airk_ipc::endpoint::prepare_root(&account)?;
        let default_root = account.join("AIRK Service");
        airk_ipc::endpoint::prepare_root(&default_root)?;
        let install_op_id = Incarnation::from_bytes([0xc4; 16]);
        let install_id = plan::fresh_install_id(install_op_id);
        let trim_root = |index: usize| {
            display_path(&default_root.join(plan::managed_storage_suffix(install_id, index)))
        };
        let initial_locations = airk_core::install_record::Locations {
            program: display_path(&default_root.join("program")),
            data: trim_root(0),
            state: trim_root(1),
            cache: trim_root(2),
            logs: trim_root(3),
        };
        base.original.record.locations = initial_locations.clone();
        base.original.pointer.program = initial_locations.program.clone();
        base.operation.locations = initial_locations.clone();

        let journey = ReinstallJourney::with_fixture(base)?;
        PLATFORM.with_borrow(|p| {
            p.as_ref().unwrap().account.replace(Some(account.clone()));
        });
        let install_op = journey.operation(0xc4, OperationKind::Install);
        let installed = journey.install(&install_op).await?;
        let kept_state = PathBuf::from(&installed.record.locations.state);
        let kept_data = PathBuf::from(&installed.record.locations.data);
        let _ = register_real_indexed_folder(
            &kept_state,
            &kept_data,
            &account.join("src-kept-db"),
            "kept-db",
            "doc.txt",
            b"kept content\n",
        )?;
        let uninstall_op = journey.operation(0xc5, OperationKind::Uninstall);
        journey.run(&uninstall_op, SetupMode::Complete).await?;
        journey.finish_removal(&uninstall_op).await?;

        // Corrupt service-1.4.sqlite3 in the kept state folder.
        fs::write(kept_state.join("service-1.4.sqlite3"), b"corrupt kept db")?;

        let pkg = account.join("pkg-kept-refusal");
        let (mut op, req) = stage_candidate(
            &journey.fixture,
            &installed.record,
            &pkg,
            VERSION,
            Incarnation::from_bytes([0xc6; 16]),
            OperationKind::Install,
            &[],
        )?;
        PLATFORM.with_borrow(|p| {
            let plat = p.as_ref().unwrap();
            plat.image
                .replace(pkg.join(&installed.record.executables.airk.path));
            plat.reinstall_time.set(plat.reinstall_time.get() + 10);
        });
        let reinstall_clock = || PLATFORM.with_borrow(|p| p.as_ref().unwrap().reinstall_time.get());
        let err = run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Plan),
            reinstall_clock,
            Some(ManagedPlacement::Review {
                bases: [None, None, None, None],
                unchosen: [true; 4],
                program_explicit: false,
            }),
            true,
        )
        .await
        .expect_err("kept data with damaged settings DB must refuse on default bases");
        let msg = format!("{err:#}");
        assert!(
            msg.contains(
                "kept_data_format_unsupported: cannot read the retained AIRK settings database"
            ) && msg.contains(&display_path(&kept_state.join("service-1.4.sqlite3")))
                && msg.contains(&display_path(&kept_state))
                && msg.contains("Nothing was changed.")
                && msg.contains(
                    "choose other data folders: go back in Setup, or pass /DATA and /CACHE. Cause: "
                ),
            "kept data refusal must name file, folder, action, and trailing cause: {msg}"
        );
        for forbidden in [
            "-wal",
            "-shm",
            "service-1.4.owner.json",
            "index-catalog-genesis.json",
        ] {
            assert!(
                !msg.contains(forbidden),
                "kept data message must not name {forbidden}: {msg}"
            );
        }

        // Also check active-stage refusal omits "Nothing was changed.".
        let active_err = in_place::recoverable_publications(&kept_state, Some(&kept_data), false)
            .expect_err("corrupt state must fail active check");
        let active_msg = format!("{active_err:#}");
        assert!(
            active_msg.contains("in_place_state_incompatible:")
                && !active_msg.contains("Nothing was changed."),
            "active-stage refusal must omit 'Nothing was changed.': {active_msg}"
        );

        // Follow the exact instructed action: choose other data folders.
        let other_base = account.join("other-airk-data");
        airk_ipc::endpoint::prepare_root(&other_base)?;
        let other_bases = std::array::from_fn(|_| Some(other_base.clone()));
        run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Plan),
            reinstall_clock,
            Some(ManagedPlacement::Review {
                bases: other_bases.clone(),
                unchosen: [false; 4],
                program_explicit: false,
            }),
            true,
        )
        .await?;
        assert_eq!(
            fs::read_to_string(pkg.join("plan-has-blockers.txt"))?.trim(),
            "false"
        );
        op.locations = airk_core::install_record::Locations {
            program: fs::read_to_string(pkg.join("plan-location-program.txt"))?
                .trim()
                .to_owned(),
            data: fs::read_to_string(pkg.join("plan-location-data.txt"))?
                .trim()
                .to_owned(),
            state: fs::read_to_string(pkg.join("plan-location-state.txt"))?
                .trim()
                .to_owned(),
            cache: fs::read_to_string(pkg.join("plan-location-cache.txt"))?
                .trim()
                .to_owned(),
            logs: fs::read_to_string(pkg.join("plan-location-logs.txt"))?
                .trim()
                .to_owned(),
        };
        write(&req, &canonical(&op))?;
        run_with_placement(
            managed_fixture_request(req.clone(), SetupMode::Prepare),
            reinstall_clock,
            Some(ManagedPlacement::Initial(ReviewedPlacement {
                transition: Transition::Fresh,
                prior_digest: None,
                bases: other_bases,
                unchosen: [false; 4],
                operation_digest: None,
            })),
            true,
        )
        .await?;
        place_fixture_payload(&op, &req)?;
        let placed_prog = PathBuf::from(&op.locations.program);
        write(&placed_prog.join("unins000.exe"), b"fixture uninstaller")?;
        write(&placed_prog.join("unins000.dat"), b"fixture uninstall log")?;
        run_inno_test_request(req.clone(), SetupMode::Complete).await?;

        let working = files::read_installation()?.context("fresh install in other folders")?;
        let new_state = PathBuf::from(&working.record.locations.state);
        let new_data = PathBuf::from(&working.record.locations.data);
        let (_new_reg, new_idx_db) = register_real_indexed_folder(
            &new_state,
            &new_data,
            &account.join("src-added-after-kept"),
            "added-after-kept",
            "hello.txt",
            b"searchable in other folders\n",
        )?;
        assert!(new_idx_db.is_file() && fs::metadata(&new_idx_db)?.len() > 0);
        assert_eq!(
            fs::read(kept_state.join("service-1.4.sqlite3"))?,
            b"corrupt kept db"
        );
    }
    Ok(())
}
