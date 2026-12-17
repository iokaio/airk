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

#[cfg(target_os = "macos")]
pub(super) fn verify_signature(
    images: &[&Path],
) -> Option<std::result::Result<airk_process::signature::Verdict, airk_process::signature::Refusal>>
{
    pointer()?;
    // The fixture does not sign payloads. Native admission still matches
    // the actual setup and installed images against the sealed byte digests.
    Some(if images.iter().all(|image| image.is_file()) {
        Ok(airk_process::signature::Verdict::Signed)
    } else {
        Err(airk_process::signature::Refusal {
            code: "signature_unverified",
            message: "missing disposable macOS fixture image".into(),
        })
    })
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
        cli_alias: None,
        cli_alias_search_path: None,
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
    unix_removal_under_cli(&[false, true], false, false)
}

#[cfg(target_os = "linux")]
#[test]
fn linux_purge_reports_unproven_empty_default_parents() -> Result<()> {
    unix_removal_under_cli(&[false], true, false)
}

#[cfg(target_os = "macos")]
#[test]
fn mac_removal_resumes_the_same_prepared_request_with_its_login_job_registered() -> Result<()> {
    unix_removal_under_cli(&[false], false, true)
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
            _ => bail!("unexpected fixture login action"),
        }
    })())
}

#[cfg(target_os = "macos")]
pub(super) fn login_image_still_open(images: &[PathBuf]) -> bool {
    pointer()
        .and_then(|pointer| fs::read_to_string(pointer.with_file_name("fixture-login")).ok())
        .is_some_and(|state| state != "absent")
        && images
            .iter()
            .any(|image| image.ends_with("AIRK.app/Contents/MacOS/airksvc"))
}

fn unix_removal_under_cli(
    blocked_states: &[bool],
    default_parents: bool,
    resume_mac_login: bool,
) -> Result<()> {
    for &blocked in blocked_states {
        let mut fixture = fixture(false)?;
        let mut record = fixture.original.record;
        record.version = VERSION.into();
        record.installed_by.installer = if resume_mac_login {
            Installer::Dmg
        } else {
            Installer::Portable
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
        let (service, client) = if resume_mac_login {
            airk_core::install_record::standalone_executables("macos")
                .context("standalone Mac payload paths missing")?
        } else {
            record.signing.portable_executables()
        };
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
        let fixture_source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/uninstall_cli_parent.rs");
        let mut compiler = Invocation::new("rustc", &["--edition=2024", "-o"]);
        compiler.args.push(display_path(&ctl_image));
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
        let mut invocation = Invocation::new(&ctl_image, &[]);
        invocation.args.push(display_path(&setup_image));
        invocation
            .args
            .extend(["--exact", CHILD, "--ignored", "--nocapture"].map(str::to_owned));
        invocation.env.insert(
            AUTHORITY.into(),
            display_path(fixture.pointer.parent().unwrap()),
        );
        if default_parents {
            invocation
                .env
                .insert("XDG_DATA_HOME".into(), display_path(&data_base));
            invocation
                .env
                .insert("XDG_CACHE_HOME".into(), display_path(&cache_base));
        }
        let marker = fixture.pointer.with_file_name("fixture-login");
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
        } else {
            let refusal = fs::read_to_string(fixture.pointer.with_file_name("result.txt"))
                .unwrap_or_default();
            assert!(result.success, "{refusal}\n{}", result.text);
            let receipt =
                files::read_receipt(Path::new(&record.locations.state), &operation.operation_id)?
                    .context("completed fixture receipt")?;
            assert!(receipt.closed && receipt.failure.is_none());
            assert!(!fixture.pointer.exists());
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
