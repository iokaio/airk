// SPDX-License-Identifier: Apache-2.0
//! Native setup subprocess tests. The parent executable is a shell fixture
//! placed at the installation's exact client image path. No real I4 pointer,
//! service registration or running service participates.
use super::*;
use airk_core::install_record::{
    IndexDeletion, OperationKind, payload_inventory::INVENTORY_SCHEMA,
};
use airk_process::bounded_command::{self, Invocation};
use std::{
    cell::RefCell,
    fs,
    process::{Command, Stdio},
    time::Duration,
};
use transaction::tests::{fixture, write};

const AUTHORITY: &str = "AIRK_TEST_UNIX_REMOVAL_AUTHORITY";
const CHILD: &str = "setup_role::unix_removal_journey::remove_from_exact_fixture_request";

thread_local! {
    static TEST_POINTER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

pub(super) fn pointer() -> Option<PathBuf> {
    TEST_POINTER.with_borrow(Option::clone)
}

/// Run `check` with this fixture pointer instead of the account's.
pub(super) fn with_pointer<T>(pointer: &Path, check: impl FnOnce() -> T) -> T {
    TEST_POINTER.with_borrow_mut(|selected| *selected = Some(pointer.to_owned()));
    let checked = check();
    TEST_POINTER.with_borrow_mut(|selected| *selected = None);
    checked
}

#[cfg(target_os = "macos")]
pub(super) fn verify_signature(
    images: &[&Path],
) -> Option<std::result::Result<airk_process::signature::Verdict, airk_process::signature::Refusal>>
{
    let selected = pointer()?;
    let fixture = selected.parent()?.parent()?;
    // A private fixture provides the native signature adapter. The setup
    // role still checks the exact roster, bytes and installation authority.
    Some(
        if images.iter().all(|image| {
            image.is_file()
                || (image.starts_with(fixture)
                    && image.file_name().is_some_and(|name| name == "AIRK.app")
                    && image.is_dir())
        }) {
            Ok(airk_process::signature::Verdict::Signed)
        } else {
            Err(airk_process::signature::Refusal {
                code: "signature_unverified",
                message: "missing disposable macOS fixture image".into(),
            })
        },
    )
}

#[tokio::test]
#[ignore = "launched beneath the disposable installed CLI image"]
async fn remove_from_exact_fixture_request() -> Result<()> {
    let authority =
        PathBuf::from(std::env::var_os(AUTHORITY).context("missing fixture authority")?);
    ensure!(
        authority.is_absolute() && authority.canonicalize()? == authority,
        "fixture authority changed"
    );
    airk_ipc::endpoint::require_existing_root(&authority)?;
    TEST_POINTER.with_borrow_mut(|pointer| *pointer = Some(authority.join("current.json")));
    let result = run(SetupRequest {
        operation: authority.join("operation.json"),
        mode: SetupMode::Complete,
        wrapper_script: None,
        wrapper_silent: true,
        confirm_settings_reset: false,
        cli_alias: None,
        cli_alias_search_path: None,
        managed_placement: None,
        wait_until: None,
    })
    .await;
    TEST_POINTER.with_borrow_mut(|pointer| *pointer = None);
    if let Err(error) = &result {
        write(
            &authority.join("result.txt"),
            format!("{error:#}").as_bytes(),
        )?;
    }
    result
}

#[test]
fn unix_removal_waits_for_other_cli_processes_but_completes_under_its_own_client() -> Result<()> {
    unix_removal_under_cli(&[false, true], false, false, false)
}

#[cfg(target_os = "linux")]
#[test]
fn linux_purge_reports_unproven_empty_default_parents() -> Result<()> {
    unix_removal_under_cli(&[false], true, false, false)
}

#[cfg(target_os = "macos")]
#[test]
fn mac_removal_resumes_the_same_prepared_request_with_its_login_job_registered() -> Result<()> {
    unix_removal_under_cli(&[false], false, true, false)
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn mac_setup_wrapper_continues_the_190_cli_removal() -> Result<()> {
    older_cli_removal("1.9.0", false, OlderMacLogin::Off).await
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn mac_setup_wrapper_continues_the_198_cli_removal() -> Result<()> {
    older_cli_removal("1.9.8", true, OlderMacLogin::SupportedSubmitted).await
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn mac_older_removal_authorizes_the_placed_login_helper_only_at_prepared() -> Result<()> {
    older_cli_removal("1.9.0", false, OlderMacLogin::Placed).await
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn mac_older_removal_submitted_login_refusal_can_resume_after_turning_off_airk() -> Result<()>
{
    older_cli_removal("1.9.0", false, OlderMacLogin::Submitted).await
}

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum OlderMacLogin {
    Off,
    Placed,
    Submitted,
    SupportedSubmitted,
}

#[cfg(target_os = "macos")]
async fn older_cli_removal(version: &str, prepared: bool, login: OlderMacLogin) -> Result<()> {
    use airk_core::install_record::{
        SetupPhase, SetupStep,
        setup_recovery::active::{EXPECTED_POINTER_FILE, EXPECTED_RECORD_FILE, Stage},
    };
    use std::os::unix::fs::PermissionsExt;

    let mut fixture = fixture(false)?;
    let mut installed = fixture.original;
    let record = &mut installed.record;
    record.version = version.into();
    record.installed_by.installer = Installer::Dmg;
    record.signing = Signing::Macos {
        team_id: airk_process::signature::identity()
            .map_err(|error| anyhow::anyhow!("{error}"))?
            .macos_team_id
            .clone(),
    };
    record.target = format!("{}-apple-darwin", std::env::consts::ARCH);
    let install_id = airk_core::identity::framed_digest(
        b"airk/install-id/1",
        &[record.installed_by.operation_id.as_bytes()],
    );
    let install_id = Incarnation::from_bytes(install_id.as_bytes()[..16].try_into()?);
    record.install_id = install_id;
    installed.pointer.install_id = install_id;
    let program = PathBuf::from(&record.locations.program);
    let (service, client) = airk_core::install_record::standalone_executables("macos")
        .context("missing Mac executable layout")?;
    let mut payload = serde_json::Map::new();
    let authority = fixture.pointer.parent().context("fixture authority")?;
    let seed = files::digest_bytes(authority.to_str().unwrap().as_bytes());
    let id = Incarnation::from_bytes(seed.as_bytes()[..16].try_into()?);
    let base = if prepared {
        let path = authority.join("removal-operations");
        airk_ipc::endpoint::prepare_root(&path)?;
        path
    } else {
        std::env::temp_dir().canonicalize()?
    };
    let original = base.join(format!("airk-setup-{id}"));
    airk_ipc::endpoint::prepare_root(&original)?;
    for (executable, relative) in [
        (&mut record.executables.airk, service),
        (&mut record.executables.airkctl, client),
    ] {
        let bytes = if relative == service {
            // The old role checks both the exact installation ID and Prepared.
            // Calls to this script exercise actual mac_login process dispatch.
            let active = Setup::posix_quote(authority.join("active-setup.json").to_str().unwrap());
            let trace = Setup::posix_quote(authority.join("fixture-login-calls").to_str().unwrap());
            let job =
                Setup::posix_quote(authority.join("fixture-launchd-removal").to_str().unwrap());
            format!(
                r#"#!/bin/sh
printf '%s\n' "$6" >> {trace}
if [ "$1" != __airk_role ] || [ "$2" != service-login-control ] || [ "$4" != '{install_id}' ] || ! /usr/bin/grep -Fq '"stage":"prepared"' {active}; then
    printf '%s\n' 'Error: login_startup_owner_unproven: removal registration not authorized' >&2
    exit 1
fi
case "$6" in
    status)
        if /usr/bin/grep -qxE 'placed|submitted' {job}; then echo enabled; else echo not_registered; fi ;;
    unregister)
        printf absent > {job}
        echo not_registered ;;
    *) exit 73 ;;
esac
"#
            )
        } else {
            format!("#!/bin/sh\nexit 73 # {relative} was dispatched\n")
        };
        for root in [program.clone(), original.join("recovery-program")] {
            let target = root.join(relative);
            airk_ipc::endpoint::prepare_root(target.parent().unwrap())?;
            write(&target, bytes.as_bytes())?;
            fs::set_permissions(&target, fs::Permissions::from_mode(0o755))?;
        }
        executable.path = relative.into();
        executable.sha256 = files::digest_bytes(bytes.as_bytes());
        executable.bytes = bytes.len() as u64;
        payload.insert(
            relative.into(),
            json!({"sha256":executable.sha256,"bytes":executable.bytes}),
        );
    }
    let inventory = json!({
        "schema": INVENTORY_SCHEMA, "version": version, "target": record.target,
        "channel": record.channel, "signing": record.signing, "admin_assets": record.admin_assets,
        "executables": {"airk":service,"airkctl":client}, "files": payload,
    });
    let inventory_bytes = canonical(&inventory);
    write(&program.join(INVENTORY_FILE), &inventory_bytes)?;
    write(&original.join(INVENTORY_FILE), &inventory_bytes)?;
    let record_bytes = canonical(record);
    installed.pointer.version = version.into();
    installed.pointer.record_sha256 = files::digest_bytes(&record_bytes);
    let pointer_bytes = canonical(&installed.pointer);
    write(&fixture.pointer, &pointer_bytes)?;
    write(&program.join(RECORD_FILE), &record_bytes)?;
    write(&original.join(EXPECTED_POINTER_FILE), &pointer_bytes)?;
    write(&original.join(EXPECTED_RECORD_FILE), &record_bytes)?;

    // On the Neo the original placement is archived before the failed removal.
    // Recreate that proof so this fixture also exercises full program retirement.
    let mut placement = fixture.operation.clone();
    placement.requested_by = "dmg".into();
    placement.operation_id = installed.record.installed_by.operation_id;
    placement.payload_inventory_sha256 = files::digest_bytes(&inventory_bytes);
    placement.options.start = false;
    placement.options.login_startup = login != OlderMacLogin::Off;
    placement.options.trust = None;
    let mut previous = transaction::Owner::admit(
        &fixture.pointer,
        &placement,
        placement.created_unix_ms,
        None,
        Some(installed.clone()),
        None,
        None,
    )?
    .active
    .clone();
    previous.stage = Stage::Settled;
    previous.sequence = 4;
    let receipt_root =
        airk_process::directory::OpenedDirectory::open(Path::new(&placement.locations.state))?;
    files::write_receipt(
        &receipt_root,
        &SetupReceipt {
            schema: SETUP_RECEIPT_SCHEMA.into(),
            operation_id: placement.operation_id,
            operation_sha256: previous.operation_sha256,
            kind: placement.kind,
            expires_unix_ms: placement.expires_unix_ms,
            steps: [
                Some((SetupPhase::RecordWritten, "written")),
                Some((SetupPhase::PointerWritten, "written")),
                placement
                    .options
                    .login_startup
                    .then_some((SetupPhase::LoginRegistered, "registered")),
                Some((SetupPhase::Complete, "closed")),
            ]
            .into_iter()
            .flatten()
            .map(|(phase, outcome)| SetupStep {
                phase,
                outcome: outcome.into(),
                at_unix_ms: placement.created_unix_ms,
                detail: String::new(),
            })
            .collect(),
            retired: vec![],
            leftovers: vec![],
            failure: None,
            closed: true,
        },
    )?;
    let previous_bytes = canonical(&previous);
    write(&authority.join("active-setup.json"), &previous_bytes)?;
    transaction::archive_settled(
        &airk_process::directory::OpenedDirectory::open(authority)?,
        &previous,
        &previous_bytes,
    )?;

    let mut operation = fixture.operation.clone();
    operation.kind = OperationKind::Uninstall;
    operation.operation_id = id;
    operation.requested_by = "airkctl".into();
    operation.acknowledgements.index_reset = true;
    operation.acknowledgements.predecessor_removal = false;
    operation.options.delete_indexes = if prepared {
        IndexDeletion::Keep
    } else {
        IndexDeletion::Purge
    };
    operation.options.login_startup = false;
    operation.options.start = false;
    operation.options.trust = None;
    operation.payload_inventory_sha256 = files::digest_bytes(&inventory_bytes);
    operation.created_unix_ms = system_clock() - 120_000;
    operation.expires_unix_ms = operation.created_unix_ms + 60_000;
    let admitted = operation.created_unix_ms + 100;
    let raw = canonical(&operation);
    let saved = original.join(if prepared {
        "operation-request.json"
    } else {
        "operation.json"
    });
    write(&original.join("operation.json"), &raw)?;
    if prepared {
        write(&saved, &raw)?;
    }
    let old_error = b"installation_files_in_use: programs still use AIRK";
    write(&original.join("error.txt"), old_error)?;
    let installed = Installed {
        pointer: installed.pointer,
        record: installed.record,
    };
    let mut owner = transaction::Owner::admit(
        &fixture.pointer,
        &operation,
        admitted,
        Some(&installed),
        None,
        None,
        None,
    )?;
    if prepared {
        owner.advance(Stage::Prepared)?;
    }
    drop(owner);
    files::write_receipt(
        &airk_process::directory::OpenedDirectory::open(Path::new(&operation.locations.state))?,
        &SetupReceipt {
            schema: SETUP_RECEIPT_SCHEMA.into(),
            operation_id: id,
            operation_sha256: files::digest_bytes(&raw),
            kind: operation.kind,
            expires_unix_ms: operation.expires_unix_ms,
            steps: vec![SetupStep {
                phase: SetupPhase::Locked,
                at_unix_ms: admitted,
                outcome: "locked".into(),
                detail: "Complete".into(),
            }],
            retired: vec![],
            leftovers: vec![],
            closed: true,
            failure: Some(SetupFailure {
                code: "installation_files_in_use".into(),
                message: String::from_utf8_lossy(old_error).into_owned(),
                at_unix_ms: admitted + 1,
            }),
        },
    )?;
    let observed_job = authority.join("fixture-launchd-removal");
    let helper_calls = authority.join("fixture-login-calls");
    write(
        &observed_job,
        match login {
            OlderMacLogin::Off => b"absent",
            OlderMacLogin::Placed => b"placed",
            OlderMacLogin::Submitted | OlderMacLogin::SupportedSubmitted => b"submitted",
        },
    )?;

    let mut candidate_inventory = inventory;
    let (digest, bytes) =
        own_image().and_then(|(path, hash)| Ok((hash, path.metadata()?.len())))?;
    candidate_inventory["version"] = json!(VERSION);
    candidate_inventory["files"][service] = json!({"sha256":digest,"bytes":bytes});
    let incoming_inventory = canonical(&candidate_inventory);
    let incoming_root = authority.join("incoming");
    airk_ipc::endpoint::prepare_root(&incoming_root)?;
    write(&incoming_root.join(INVENTORY_FILE), &incoming_inventory)?;
    fixture.operation.operation_id = Incarnation::from_bytes([0x9c; 16]);
    fixture.operation.requested_by = "dmg".into();
    fixture.operation.options.start = false;
    fixture.operation.options.login_startup = false;
    fixture.operation.options.delete_indexes = IndexDeletion::Keep;
    fixture.operation.payload_inventory_sha256 = files::digest_bytes(&incoming_inventory);
    fixture.operation.created_unix_ms = system_clock();
    fixture.operation.expires_unix_ms = fixture.operation.created_unix_ms + 60_000;
    let incoming = incoming_root.join("operation.json");
    write(&incoming, &canonical(&fixture.operation))?;
    let request = |operation: &Path, mode| SetupRequest {
        operation: operation.to_path_buf(),
        mode,
        wrapper_script: None,
        wrapper_silent: true,
        confirm_settings_reset: false,
        cli_alias: None,
        cli_alias_search_path: None,
        managed_placement: None,
        wait_until: None,
    };
    TEST_POINTER.with_borrow_mut(|tested| *tested = Some(fixture.pointer.clone()));
    let result = async {
        let guide = match run_with(request(&incoming, SetupMode::Plan), system_clock).await {
            Ok(()) => fs::read_to_string(incoming_root.join("plan.txt"))?,
            Err(error) => format!("{error:#}"),
        };
        let command = format!(
            "'./Install AIRK.command' --resume {}",
            Setup::posix_quote(saved.to_str().unwrap())
        );
        // Start with the same native projections the current DMG wrapper consumes.
        for field in [
            RecoveryField::Kind,
            RecoveryField::RequestedBy,
            RecoveryField::Program,
            RecoveryField::Data,
            RecoveryField::State,
            RecoveryField::Cache,
            RecoveryField::Logs,
            RecoveryField::WrapperLeaseHeld,
            RecoveryField::CompletionRequired,
        ] {
            run_with(
                request(&saved, SetupMode::RecoveryField(field)),
                system_clock,
            )
            .await
            .with_context(|| format!("{} from {version}: {guide}", field.name()))?;
        }
        assert!(guide.contains(&command), "{guide}");

        let retained_image = original.join("recovery-program").join(service);
        let original_image = fs::read(&retained_image)?;
        for (mode, bytes, condition) in [
            (0o775, original_image.as_slice(), "mode 0775"),
            (
                0o755,
                b"changed image".as_slice(),
                "bytes differ from the original installation",
            ),
        ] {
            fs::set_permissions(&retained_image, fs::Permissions::from_mode(mode))?;
            fs::write(&retained_image, bytes)?;
            let failure = run_with(
                request(&saved, SetupMode::RecoveryField(RecoveryField::Kind)),
                system_clock,
            )
            .await;
            fs::set_permissions(&retained_image, fs::Permissions::from_mode(0o755))?;
            fs::write(&retained_image, &original_image)?;
            let reason = format!("{:#}", failure.expect_err("unverified image was accepted"));
            assert!(
                reason.contains(retained_image.to_str().unwrap()) && reason.contains(condition),
                "{reason}"
            );
            assert!(fixture.pointer.is_file());
        }

        if login == OlderMacLogin::Off {
            for missing in [true, false] {
                let history = authority
                    .join("setup-history")
                    .join(format!("{}.json", placement.operation_id));
                if missing {
                    fs::remove_file(&history)?;
                } else {
                    write(&observed_job, b"unreadable")?;
                }
                let failure = run_with(request(&saved, SetupMode::Complete), system_clock)
                    .await
                    .expect_err("both no-login proofs are required");
                let text = format!("{failure:#}");
                assert!(text.contains(&command), "{text}");
                assert!(
                    text.contains(if missing {
                        "original login choice"
                    } else {
                        "Could not verify the AIRK sign-in entry"
                    }),
                    "{text}"
                );
                assert!(!helper_calls.exists());
                assert_eq!(
                    transaction::read_active(&fixture.pointer)?.unwrap().0.stage,
                    Stage::Admitted
                );
                if missing {
                    write(&history, &previous_bytes)?;
                } else {
                    write(&observed_job, b"absent")?;
                }
            }
        }
        if login == OlderMacLogin::Submitted {
            let failure = run_with(request(&saved, SetupMode::Complete), system_clock)
                .await
                .expect_err("legacy bundle cannot prove a Submitted job");
            let text = format!("{failure:#}");
            assert!(text.contains("Service Management (Submitted)"), "{text}");
            assert!(
                text.contains("System Settings > General > Login Items & Extensions"),
                "{text}"
            );
            assert!(text.lines().any(|line| line == command), "{text}");
            assert!(!helper_calls.exists());
            assert_eq!(
                transaction::read_active(&fixture.pointer)?.unwrap().0.stage,
                Stage::Admitted
            );
            // Turning off the matching item makes its job absent. The saved
            // install choice is still On; the bound helper returns NotRegistered.
            write(&observed_job, b"absent")?;
        }

        run_with(request(&saved, SetupMode::Complete), system_clock).await?;
        let calls = fs::read_to_string(&helper_calls).ok();
        assert_eq!(
            calls.as_deref(),
            match login {
                OlderMacLogin::Off => None,
                OlderMacLogin::Placed | OlderMacLogin::SupportedSubmitted =>
                    Some("status\nunregister\n"),
                OlderMacLogin::Submitted => Some("status\n"),
            }
        );
        let receipt = files::read_receipt(Path::new(&operation.locations.state), &id)?
            .context("missing resumed receipt")?;
        assert!(receipt.closed && receipt.failure.is_none());
        assert_eq!(receipt.operation_sha256, files::digest_bytes(&raw));
        assert_eq!(receipt.reached(SetupPhase::DataPurged), !prepared);
        let login = receipt
            .steps
            .iter()
            .find(|step| step.phase == SetupPhase::LoginUnregistered)
            .context("missing login removal result")?;
        assert_eq!(
            login.outcome,
            if calls.as_deref() == Some("status\nunregister\n") {
                "removed"
            } else {
                "absent"
            }
        );
        assert!(!fixture.pointer.exists());
        assert!(!program.join(INVENTORY_FILE).exists());
        assert!(!program.join(service).exists());
        assert_eq!(Path::new(&operation.locations.data).is_dir(), prepared);
        Ok(())
    }
    .await;
    TEST_POINTER.with_borrow_mut(|tested| *tested = None);
    result
}

/// Inject only the output of the read-only launchd command. The real
/// observation classifier, transaction owner and effects still run.
#[cfg(target_os = "macos")]
pub(super) fn launchd_removal_job(
    bundle: &Path,
    channel: &str,
) -> Option<Result<airk_installer::service_manager::MacRemovalJob>> {
    Some(launchd_reply(bundle, channel)?.and_then(|(present, text)| {
        airk_installer::service_manager::classify_macos_removal_job(bundle, channel, present, &text)
    }))
}

/// As [`launchd_removal_job`], for the status read. The real job check and the
/// signed-bundle bridge still run.
#[cfg(target_os = "macos")]
pub(super) fn launchd_login_status(
    bundle: &Path,
    channel: &str,
) -> Option<Result<airk_installer::service_manager::MacLoginState>> {
    Some(launchd_reply(bundle, channel)?.and_then(|(present, text)| {
        airk_installer::service_manager::macos_i4_login_status_with(bundle, channel, present, &text)
    }))
}

/// The launchd reply that the fixture names, or `None` without a fixture.
#[cfg(target_os = "macos")]
fn launchd_reply(bundle: &Path, channel: &str) -> Option<Result<(bool, String)>> {
    let fixture = pointer()?.with_file_name("fixture-launchd-removal");
    let state = match fs::read_to_string(fixture) {
        Ok(state) => state,
        Err(error) => return Some(Err(error.into())),
    };
    let label = format!("io.iokaio.airk.service.{channel}");
    Some(Ok(match state.as_str() {
        "absent" => (
            false,
            format!("Could not find service \"{label}\" in domain for user gui: 501"),
        ),
        "placed" => (
            true,
            format!(
                "gui/501/{label} = {{\n  path = {0}/Contents/Library/LaunchAgents/{label}.plist\n  program = {0}/Contents/MacOS/airksvc\n  arguments = {{\n    airksvc\n    __airk_role\n    service-login-current\n  }}\n}}",
                bundle.display(),
            ),
        ),
        "submitted" => (
            true,
            format!(
                "gui/501/{label} = {{\n  path = (submitted by smd.501)\n  type = Submitted\n  managed_by = com.apple.xpc.ServiceManagement\n  program identifier = Contents/MacOS/airksvc (mode: 2)\n  parent bundle identifier = io.iokaio.airk.service\n  arguments = {{\n    airksvc\n    __airk_role\n    service-login-current\n  }}\n}}"
            ),
        ),
        _ => return Some(Err(anyhow::anyhow!("unexpected fixture launchd state"))),
    }))
}

#[cfg(target_os = "macos")]
pub(super) fn login(
    action: &str,
    service: &Path,
) -> Option<Result<airk_installer::service_manager::MacLoginState>> {
    use airk_installer::service_manager::MacLoginState::{Enabled, NotRegistered};
    let marker = pointer()?.with_file_name("fixture-login");
    let state = fs::read_to_string(&marker).ok()?;
    Some((|| {
        let installed = files::read_installation()?.context("fixture installation missing")?;
        ensure!(
            Path::new(&installed.record.locations.program)
                .join(&installed.record.executables.airk.path)
                == service,
            "fixture login image differs"
        );
        match (action, state.as_str()) {
            (_, "absent") => Ok(NotRegistered),
            ("status", _) => Ok(Enabled),
            ("unregister", "interrupted") => bail!("fixture interrupted before login unregister"),
            ("unregister", "registered") => {
                write(&marker, b"absent")?;
                Ok(NotRegistered)
            }
            ("register", "idle") => {
                write(&marker, b"renewed")?;
                Ok(Enabled)
            }
            _ => bail!("unexpected fixture login action"),
        }
    })())
}

#[cfg(target_os = "macos")]
pub(super) fn login_image_still_open(images: &[PathBuf]) -> bool {
    pointer()
        .and_then(|pointer| fs::read_to_string(pointer.with_file_name("fixture-login")).ok())
        .is_some_and(|state| !matches!(state.as_str(), "absent" | "idle" | "renewed"))
        && images
            .iter()
            .any(|image| image.ends_with("AIRK.app/Contents/MacOS/airksvc"))
}

/// The installed client's stand-in: it runs its arguments and waits, or holds
/// on its input with `--hold`.
pub(super) fn compile_client(destination: &Path) -> Result<()> {
    let fixture_source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/uninstall_cli_parent.rs");
    let mut compiler = Invocation::new("rustc", &["--edition=2024", "-o"]);
    compiler
        .env
        .insert("AIRK_TEST_CLIENT_VERSION".into(), VERSION.into());
    compiler.args.push(display_path(destination));
    compiler.args.push(display_path(&fixture_source));
    if let Some(linker) = std::env::var_os("CC") {
        compiler.args.extend([
            "-C".into(),
            format!("linker={}", Path::new(&linker).display()),
        ]);
    }
    let compiled = bounded_command::execute_with_timeout(&compiler, Duration::from_secs(30))?;
    ensure!(
        compiled.success,
        "fixture client compilation failed: {}",
        compiled.text
    );
    Ok(())
}

pub(super) fn installed_client_invocation(
    client: &Path,
    setup_image: &Path,
    pointer: &Path,
) -> Invocation {
    let mut invocation = Invocation::new(client, &[]);
    invocation.args.push(display_path(setup_image));
    invocation
        .args
        .extend(["--exact", CHILD, "--ignored", "--nocapture"].map(str::to_owned));
    invocation.env.insert(
        AUTHORITY.into(),
        display_path(pointer.parent().expect("fixture authority")),
    );
    invocation
}

#[test]
fn unix_installer_removal_refuses_damaged_settings_and_requires_purge() -> Result<()> {
    unix_removal_under_cli(&[false], false, false, true)
}

fn unix_removal_under_cli(
    blocked_states: &[bool],
    default_parents: bool,
    resume_mac_login: bool,
    damaged_settings: bool,
) -> Result<()> {
    for &blocked in blocked_states {
        let mut fixture = fixture(false)?;
        let mut record = fixture.original.record;
        record.version = VERSION.into();
        record.installed_by.installer = if cfg!(target_os = "macos") {
            Installer::Dmg
        } else {
            Installer::InstallSh
        };
        if cfg!(target_os = "macos") {
            record.signing = Signing::Macos {
                team_id: airk_process::signature::identity()
                    .map_err(|error| anyhow::anyhow!(error.to_string()))?
                    .macos_team_id
                    .clone(),
            };
            record.target = if cfg!(target_arch = "aarch64") {
                "aarch64-apple-darwin"
            } else {
                "x86_64-apple-darwin"
            }
            .into();
        } else {
            record.target = if cfg!(target_arch = "aarch64") {
                "aarch64-unknown-linux-gnu"
            } else {
                "x86_64-unknown-linux-gnu"
            }
            .into();
        }
        let (service, client) =
            airk_core::install_record::standalone_executables(std::env::consts::OS)
                .context("standalone payload paths missing")?;
        let program = Path::new(&record.locations.program);
        let parent = program.parent().context("fixture program parent")?;
        let data_base = parent.join("xdg-data");
        let cache_base = parent.join("xdg-cache");
        let data_parent = data_base.join("airk");
        let cache_parent = cache_base.join("airk");
        if default_parents {
            let data = data_parent.join("indexes");
            let cache = cache_parent.join("service");
            airk_ipc::endpoint::prepare_root(&data)?;
            airk_ipc::endpoint::prepare_root(&cache)?;
            record.locations.data = display_path(&data);
            record.locations.cache = display_path(&cache);
        }
        let setup_image = std::env::current_exe()?.canonicalize()?;
        let ctl_image = program.join(client);
        airk_ipc::endpoint::prepare_root(ctl_image.parent().context("fixture client parent")?)?;
        compile_client(&ctl_image)?;
        let mut files = serde_json::Map::new();
        for (item, relative, source) in [
            (&mut record.executables.airk, service, setup_image.as_path()),
            (&mut record.executables.airkctl, client, ctl_image.as_path()),
        ] {
            let destination = program.join(relative);
            airk_ipc::endpoint::prepare_root(
                destination.parent().context("fixture image parent")?,
            )?;
            if source != destination {
                fs::copy(source, &destination)?;
            }
            let (digest, size) = files::digest_file(&destination)?;
            item.path = relative.into();
            item.sha256 = digest;
            item.bytes = size;
            files.insert(relative.into(), json!({"sha256": digest, "bytes": size}));
        }
        let (inventory_sha256, bundle_sha256) = airk_https::admin_plane::embedded_asset_digests();
        record.admin_assets = serde_json::from_value(json!({
            "inventory_sha256": inventory_sha256, "bundle_sha256": bundle_sha256
        }))?;
        let inventory = serde_json::to_vec(&json!({
            "schema": INVENTORY_SCHEMA,
            "version": VERSION,
            "channel": record.channel,
            "target": record.target,
            "executables": {"airk": service, "airkctl": client},
            "files": files,
            "admin_assets": record.admin_assets,
            "signing": record.signing,
        }))?;
        write(&program.join(INVENTORY_FILE), &inventory)?;
        let record_bytes = canonical(&record);
        write(&program.join(RECORD_FILE), &record_bytes)?;
        fixture.original.pointer.version = record.version.clone();
        fixture.original.pointer.record_sha256 = files::digest_bytes(&record_bytes);
        write(&fixture.pointer, &canonical(&fixture.original.pointer))?;

        let mut operation = fixture.operation;
        operation.locations = record.locations.clone();
        operation.kind = OperationKind::Uninstall;
        operation.operation_id = Incarnation::from_bytes([0x93; 16]);
        operation.requested_by = "airkctl".into();
        operation.payload_inventory_sha256 = files::digest_bytes(&inventory);
        operation.created_unix_ms = system_clock();
        operation.expires_unix_ms = operation.created_unix_ms + 60_000;
        operation.acknowledgements.index_reset = true;
        operation.acknowledgements.predecessor_removal = false;
        operation.options.delete_indexes = IndexDeletion::Purge;
        operation.options.login_startup = false;
        operation.options.start = false;
        operation.options.trust = None;
        write(
            &fixture.pointer.with_file_name("operation.json"),
            &canonical(&operation),
        )?;

        // The optional parallel process runs the identical executable, but
        // it is not the setup child's direct parent. Keep its stdin open.
        let mut other = blocked
            .then(|| {
                Command::new(&ctl_image)
                    .arg("--hold")
                    .stdin(Stdio::piped())
                    .spawn()
            })
            .transpose()?;
        let mut invocation =
            installed_client_invocation(&ctl_image, &setup_image, &fixture.pointer);
        if default_parents {
            invocation
                .env
                .insert("XDG_DATA_HOME".into(), display_path(&data_base));
            invocation
                .env
                .insert("XDG_CACHE_HOME".into(), display_path(&cache_base));
        }
        let marker = fixture.pointer.with_file_name("fixture-login");
        if cfg!(target_os = "macos") && !resume_mac_login {
            write(&marker, b"absent")?;
        }
        let state = Path::new(&operation.locations.state);
        let data = Path::new(&operation.locations.data);
        let database = state.join("service-1.4.sqlite3");
        let kept = data.join("keep.txt");
        if damaged_settings {
            use airk_store::service::{ServiceLease, data_scope, registry::ServiceRegistry};

            let namespace = {
                let lease = ServiceLease::acquire(state)?;
                let registry =
                    ServiceRegistry::open_for_service(&lease, Incarnation::from_bytes([9; 16]))?;
                registry.incarnation()?
            };
            data_scope::bind(data, state, namespace)?;
            // Leave a stopped registry with no overlays so this case reaches
            // SQLite's damaged-main-file refusal.
            {
                let db = rusqlite::Connection::open(&database)?;
                let journal: String =
                    db.query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))?;
                assert_eq!(journal, "delete");
            }
            fs::write(&database, b"damaged settings database")?;
            fs::write(&kept, b"earlier data")?;
            let first =
                bounded_command::execute_with_timeout(&invocation, Duration::from_secs(50))?;
            let failure = fs::read_to_string(fixture.pointer.with_file_name("result.txt"))?;
            assert!(
                !first.success && failure.contains("file is not a database"),
                "{failure}\n{}",
                first.text
            );
            assert_eq!(fs::read(&database)?, b"damaged settings database");
            assert_eq!(fs::read(&kept)?, b"earlier data");
            assert!(fixture.pointer.is_file());
            operation.operation_id = Incarnation::from_bytes([0x95; 16]);
            operation.options.delete_indexes = IndexDeletion::Keep;
            operation.acknowledgements.index_reset = false;
            write(
                &fixture.pointer.with_file_name("operation.json"),
                &canonical(&operation),
            )?;
        }
        if resume_mac_login {
            write(&marker, b"interrupted")?;
            let first =
                bounded_command::execute_with_timeout(&invocation, Duration::from_secs(50))?;
            assert!(!first.success, "fixture did not interrupt the removal");
            let failure = fs::read_to_string(fixture.pointer.with_file_name("result.txt"))?;
            assert!(
                failure.contains("fixture interrupted before login unregister"),
                "{failure}"
            );
            let current = airk_ipc::install_reader::active_owner(&fixture.pointer)?
                .context("interrupted removal lost its owner")?;
            assert_eq!(
                current.stage,
                airk_core::install_record::setup_recovery::active::Stage::Prepared
            );
            assert_eq!(current.operation, operation);
            write(&marker, b"registered")?;
        }
        let result = bounded_command::execute_with_timeout(&invocation, Duration::from_secs(50));
        let other_id = if let Some(other) = &mut other {
            let id = other.id();
            drop(other.stdin.take());
            other.wait()?;
            Some(id)
        } else {
            None
        };
        let result = result?;
        if let Some(id) = other_id {
            let refusal = fs::read_to_string(fixture.pointer.with_file_name("result.txt"))?;
            let parent = result
                .text
                .lines()
                .find_map(|line| line.strip_prefix("waiting client process "))
                .context("fixture parent did not report its PID")?;
            assert!(!result.success);
            assert!(
                refusal.contains("installation_files_in_use")
                    && refusal.contains(&format!("(process {id})"))
                    && !refusal.contains(&format!("(process {parent})")),
                "{refusal}"
            );
            assert!(fixture.pointer.is_file());
        } else if damaged_settings {
            let refusal = fs::read_to_string(fixture.pointer.with_file_name("result.txt"))?;
            assert!(
                !result.success && refusal.contains("uninstall requires an acknowledged purge"),
                "{refusal}\n{}",
                result.text
            );
            assert!(fixture.pointer.is_file() && ctl_image.is_file());
            assert_eq!(fs::read(&database)?, b"damaged settings database");
            assert_eq!(fs::read(&kept)?, b"earlier data");
        } else {
            let refusal = fs::read_to_string(fixture.pointer.with_file_name("result.txt"))
                .unwrap_or_default();
            assert!(result.success, "{refusal}\n{}", result.text);
            let receipt =
                files::read_receipt(Path::new(&record.locations.state), &operation.operation_id)?
                    .context("completed fixture receipt")?;
            assert!(receipt.closed && receipt.failure.is_none());
            assert!(!fixture.pointer.exists());
            let authority = display_path(fixture.pointer.parent().unwrap());
            assert!(
                receipt.leftovers.iter().any(|item| {
                    item.item == authority && item.reason.contains("setup ownership")
                }),
                "{:?}",
                receipt.leftovers
            );
            let summary =
                fs::read_to_string(fixture.pointer.with_file_name("leftovers-summary.txt"))?;
            assert!(
                summary.contains(&authority) && summary.contains("setup ownership"),
                "{summary}"
            );
            if resume_mac_login {
                assert_eq!(fs::read_to_string(&marker)?, "absent");
                assert!(receipt.reached(SetupPhase::LoginUnregistered));
            }
            if default_parents {
                for parent in [data_parent, cache_parent] {
                    assert!(fs::read_dir(&parent)?.next().is_none());
                    assert!(
                        receipt.leftovers.iter().any(|item| {
                            item.item == display_path(&parent)
                                && item.reason.contains("no record proves AIRK created")
                        }),
                        "{parent:?}: {:?}",
                        receipt.leftovers
                    );
                }
            }
        }
    }
    Ok(())
}
