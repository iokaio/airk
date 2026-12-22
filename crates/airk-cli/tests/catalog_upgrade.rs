// SPDX-License-Identifier: Apache-2.0
//! Process-level compatibility checks in disposable control state only. The
//! in-place catalog upgrade commands remain parseable but are refused.
mod common;
use airk_core::{
    catalog_setup::SetupSource,
    group_rules::GroupRuleDraft,
    identity::{Incarnation, Sha256Digest},
    index_catalog::IndexId,
    service::{ControlMethod, ControlResponse, ProjectRegistration},
};
use airk_store::service::registry::ServiceRegistry;
use anyhow::{Context, Result, ensure};
use common::{ctl::Ctl, read_retry};
use rusqlite::{Connection, params};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

// TempDir owns cleanup; only a newly created child is a native control root.
// Do not repair permissions on existing caller/shared/user directories.
struct PrivateFixture {
    owner: tempfile::TempDir,
    control: PathBuf,
}
impl PrivateFixture {
    fn path(&self) -> &Path {
        &self.control
    }
}

fn fixture() -> Result<PrivateFixture> {
    let root = private_fixture()?;
    seed_registration(
        root.path(),
        "/fictional/offline-source".into(),
        "/fictional/offline-index".into(),
    )?;
    fs::write(
        root.path().join("source-and-collection-sentinel"),
        b"untouched",
    )?;
    Ok(root)
}
fn private_fixture() -> Result<PrivateFixture> {
    let owner = match std::env::var_os("AIRK_PRIVATE_CENSUS_BASE") {
        Some(base) => tempfile::Builder::new()
            .prefix("airk-catalog-upgrade-")
            .tempdir_in(base)?,
        None => tempfile::tempdir()?,
    };
    ensure!(
        !owner.path().join("native-control").try_exists()?,
        "native fixture control child already exists"
    );
    let control = common::runtime_control(owner.path(), "native-control")?;
    airk_cli::local_ipc::prepare_root(&control)?;
    Ok(PrivateFixture { owner, control })
}
fn seed_registration(root: &Path, source: String, data: String) -> Result<()> {
    drop(ServiceRegistry::open(
        root,
        Incarnation::from_bytes([1; 16]),
    )?);
    let registration = ProjectRegistration::new(source, data, "fixture".into())?;
    let connection = Connection::open(root.join("service-1.4.sqlite3"))?;
    connection.execute(
        "INSERT INTO projects(binding,payload,epoch,paused,registered) VALUES(?1,?2,7,1,1)",
        params![
            registration.binding.to_string(),
            serde_json::to_vec(&registration)?
        ],
    )?;
    Ok(())
}

struct FixtureService {
    #[cfg(unix)]
    child: airk_process::GroupChild,
    #[cfg(not(unix))]
    child: std::process::Child,
    #[cfg(not(unix))]
    job: airk_process::ChildJob,
}
impl FixtureService {
    fn start(mut command: Command) -> Result<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        #[cfg(unix)]
        {
            Ok(Self {
                child: airk_process::GroupChild::spawn(&mut command)?,
            })
        }
        #[cfg(not(unix))]
        {
            let mut child = command.spawn()?;
            let job = match airk_process::ChildJob::attach(&mut child) {
                Ok(job) => job,
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
            };
            Ok(Self { child, job })
        }
    }
}
impl Drop for FixtureService {
    fn drop(&mut self) {
        #[cfg(unix)]
        self.child.drain();
        #[cfg(not(unix))]
        {
            self.job.drain();
            let _ = self.child.wait();
        }
    }
}

#[test]
fn activated_format_serves_actual_control_and_post_start_writes_refuse_restore() -> Result<()> {
    let owner = private_fixture()?;
    #[cfg(windows)]
    let control = owner.path().to_owned();
    #[cfg(not(windows))]
    let control = owner.path().join("control");
    let workspace = owner.owner.path().join("native-control");
    let source = workspace.join("source");
    let data = workspace.join("data");
    airk_cli::local_ipc::prepare_root(&control)?;
    for path in [&source, &data] {
        fs::create_dir(path)?;
    }
    let source = source.canonicalize()?;
    let data = data.canonicalize()?;
    fs::write(source.join("sentinel.txt"), b"source remains unchanged")?;
    drop(ServiceRegistry::open(
        &control,
        Incarnation::from_bytes([1; 16]),
    )?);
    activated_without_qualification(
        &control,
        airk_cli::runtime_pair::engine_identity_at(&candidate())?,
    )?;
    // A group names a folder of the library. The folder is paused, so the
    // service plans no work for it and creates no index storage.
    let registration = ProjectRegistration::new(
        source.to_str().context("fixture source path")?.into(),
        data.to_str().context("fixture data path")?.into(),
        "fixture".into(),
    )?;
    let mut registry = ServiceRegistry::open(&control, Incarnation::from_bytes([1; 16]))?;
    let folder = airk_host::catalog_test_fixture::reviewed_folder(
        &mut registry,
        &registration,
        vec![SetupSource {
            canonical_path: registration.root.clone(),
            aliases: Vec::new(),
            owner: true,
        }],
        30,
    )?;
    registry.pause(registration.binding, true)?;
    drop(registry);
    let log = workspace.join("service.log");
    let mut command = Command::new(candidate());
    common::configure_runtime_child(&mut command, &control)?;
    // The private foreground service role (split Phase 4; was `airk serve`).
    command
        .args(["__airk_role", "service-foreground", "--runtime-dir"])
        .arg(&control)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(fs::File::create(&log)?));
    let mut service = FixtureService::start(command)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let reply = runtime.block_on(airk_cli::service_runtime::request(
            &control,
            ControlMethod::RequestEpoch,
        ));
        if matches!(reply, Ok(ControlResponse::RequestEpoch { .. })) {
            break;
        }
        ensure!(
            service.child.try_wait()?.is_none(),
            "candidate service exited before registry readiness: {}",
            fs::read_to_string(&log)?
        );
        ensure!(
            Instant::now() < deadline,
            "registry readiness failed: {}; {}",
            match &reply {
                Ok(response) => serde_json::to_string(response)?,
                Err(error) => format!("{error:#}"),
            },
            fs::read_to_string(&log)?
        );
        // No job/configuration key exists: reacquiring only the metadata epoch
        // cannot replay user work. This is the canonical setup-epoch boundary.
        std::thread::sleep(Duration::from_millis(25));
    }
    exercise_native_catalog_transports(&control, &runtime, folder.rules())?;
    let deadline = Instant::now() + Duration::from_secs(20);
    let response = runtime.block_on(airk_cli::service_runtime::request(
        &control,
        ControlMethod::Shutdown,
    ))?;
    ensure!(
        !matches!(response, ControlResponse::Failure { .. }),
        "shutdown refused: {}",
        serde_json::to_string(&response)?
    );
    while service.child.try_wait()?.is_none() {
        ensure!(
            Instant::now() < deadline,
            "candidate did not drain; {}",
            fs::read_to_string(&log)?
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    drop(service);
    let registry = ServiceRegistry::open_saved(&control)?;
    assert!(
        registry.catalog_state()?.unwrap().accepted_new_writes,
        "shutdown lost the post-write restore barrier"
    );
    drop(registry);
    assert_eq!(
        fs::read(source.join("sentinel.txt"))?,
        b"source remains unchanged"
    );
    assert!(
        !data.join("collections-1.4/fixture").exists(),
        "catalog activation must not create index storage"
    );
    Ok(())
}
/// Format/transport fixture only: the real owned Genesis step that writes the
/// inactive catalog, then a manual activation with its admission fence
/// cleared. This does not qualify managed activation or bypass the production
/// gate in the distributed command path.
fn activated_without_qualification(control: &Path, installer: Sha256Digest) -> Result<()> {
    use airk_store::service::{ServiceLease, registry::catalog::genesis::CatalogGenesis};
    let mut genesis = CatalogGenesis::begin(
        ServiceLease::acquire(control)?,
        installer,
        Incarnation::from_bytes([2; 16]),
    )?;
    genesis.initialize()?;
    drop(genesis);
    let connection = Connection::open(control.join("service-1.4.sqlite3"))?;
    connection.execute("UPDATE index_catalog_meta SET activated=1", [])?;
    drop(connection);
    let record = control.join("service-1.4.owner.json");
    let mut metadata: serde_json::Value = serde_json::from_slice(&fs::read(&record)?)?;
    metadata
        .as_object_mut()
        .context("fixture owner record")?
        .remove("catalog_upgrade");
    fs::write(record, serde_json::to_vec(&metadata)?)?;
    Ok(())
}

fn candidate() -> PathBuf {
    std::env::var_os("AIRK_CATALOG_CANDIDATE_BINARY")
        .map(PathBuf::from)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_airksvc").into())
}

fn refused(output: &Output, command: &str) -> Result<()> {
    let stderr = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.code() == Some(1)
            && stderr.contains("catalog_upgrade_unsupported")
            && !stderr.contains("Usage:"),
        "{command} was not refused as an unsupported in-place upgrade: {output:?}"
    );
    Ok(())
}

/// The hidden installer-only P5 commands and the explicit legacy-retirement
/// commands keep parsing but refuse before touching stdin, the installation or
/// any control state, whether or not a saved upgrade admission exists.
#[test]
fn in_place_upgrade_commands_are_refused_before_any_state_access() -> Result<()> {
    let binary = candidate();
    let nonce = Incarnation::from_bytes([4; 16]);
    let host = Sha256Digest::from_bytes([5; 32]);
    let control_commands = |control: &Path, id: Incarnation| {
        let mut migrate = Command::new(&binary);
        migrate
            .args([
                "__airk_role",
                "setup-interim",
                "runtime",
                "catalog-upgrade-migrate",
                "--control-root",
            ])
            .arg(control)
            .arg("--upgrade-id")
            .arg(id.to_string());
        let mut probe = Command::new(&binary);
        probe
            .args([
                "__airk_role",
                "setup-interim",
                "runtime",
                "catalog-upgrade-probe",
                "--control-root",
            ])
            .arg(control)
            .arg("--upgrade-id")
            .arg(id.to_string())
            .arg("--nonce")
            .arg(nonce.to_string());
        let mut authority = Command::new(&binary);
        authority
            .args([
                "__airk_role",
                "setup-interim",
                "runtime",
                "catalog-authority-probe",
                "--control-root",
            ])
            .arg(control)
            .arg("--operation")
            .arg(id.to_string())
            .arg("--native-host")
            .arg(host.to_string())
            .arg("--nonce")
            .arg(nonce.to_string());
        [
            ("catalog-upgrade-migrate", migrate),
            ("catalog-upgrade-probe", probe),
            ("catalog-authority-probe --native-host", authority),
        ]
    };
    // false: no admission. true: an in-place upgrade journal and its admission
    // fence retained from a predecessor; no current writer can produce them.
    for admitted in [false, true] {
        let root = fixture()?;
        let id = Incarnation::from_bytes([201; 16]);
        if admitted {
            // The predecessor's upgrade owner held the service lease.
            drop(airk_store::service::ServiceLease::acquire(root.path())?);
            fs::write(
                root.path().join("index-catalog-upgrade.json"),
                b"retained predecessor upgrade journal",
            )?;
            let record = root.path().join("service-1.4.owner.json");
            let mut metadata: serde_json::Value = serde_json::from_slice(&fs::read(&record)?)?;
            metadata["catalog_upgrade"] = serde_json::to_value(id)?;
            fs::write(record, serde_json::to_vec(&metadata)?)?;
        }
        let before = files(root.path())?;
        for (name, command) in control_commands(root.path(), id) {
            refused(&run(&command)?, name)?;
            assert!(files(root.path())? == before, "{name} changed state");
        }
        if admitted {
            // No client-side reader opens the store after the split (airk
            // reaches only the service), so only service startup is checked.
            let mut service = Command::new(&binary);
            common::configure_runtime_child(&mut service, root.path())?;
            service
                .args(["__airk_role", "service-foreground", "--runtime-dir"])
                .arg(root.path());
            for invalid_registry in [false, true] {
                if invalid_registry {
                    // The same refusal must win even when the registry header is unreadable.
                    fs::write(root.path().join("service-1.4.sqlite3"), b"foreign registry")?;
                }
                let before = files(root.path())?;
                let output =
                    run(&service).context("ordinary startup with a retired upgrade fence")?;
                let stderr = String::from_utf8_lossy(&output.stderr);
                ensure!(
                    !output.status.success()
                        && stderr.contains("catalog upgrade is pending")
                        && stderr.contains("fresh setup and rebuild every index"),
                    "ordinary startup must refuse the retired catalog fence: {output:?}"
                );
                assert_eq!(
                    files(root.path())?,
                    before,
                    "pending startup must not create endpoints or start source/helper supervisors"
                );
            }
        }
    }
    let owner = tempfile::tempdir()?;
    let missing = owner.path().join("not-installed");
    let index = IndexId::from_identity(Incarnation::from_bytes([6; 16])).to_string();
    for (action, extra) in [
        ("legacy-retirement-candidates", vec![]),
        (
            "legacy-retirement-review",
            vec!["--index-id", index.as_str()],
        ),
        ("legacy-retirement-authorize", vec![]),
        ("legacy-retirement-receipt", vec![]),
        ("legacy-retirement-resume", vec![]),
    ] {
        let mut command = Command::new(&binary);
        command
            .args([
                "__airk_role",
                "setup-interim",
                "runtime",
                action,
                "--install-dir",
            ])
            .arg(&missing)
            .args(extra);
        refused(&run(&command)?, action)?;
        assert!(!missing.exists(), "{action} created a missing installation");
    }
    Ok(())
}

fn run(command: &Command) -> Result<Output> {
    // native read: installer probes are single-shot, under held ownership leases;
    // negative reads and writer refusals must never be retried into success.
    Ok(read_retry::once_until(
        command,
        Instant::now() + Duration::from_secs(30),
    )?)
}
fn files(root: &Path) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    fn collect(root: &Path, path: &Path, entries: &mut BTreeMap<PathBuf, Vec<u8>>) -> Result<()> {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                collect(root, &entry.path(), entries)?;
            } else {
                // Ownership locks are fixed empty files. Windows locks a byte
                // beyond EOF; do not issue a read against the held lock range.
                let bytes = if entry.metadata()?.len() == 0 {
                    Vec::new()
                } else {
                    fs::read(entry.path())?
                };
                entries.insert(entry.path().strip_prefix(root)?.into(), bytes);
            }
        }
        Ok(())
    }
    let mut entries = BTreeMap::new();
    collect(root, root, &mut entries)?;
    Ok(entries)
}

// Actual owned service and the airk metadata relay both retain full canonical
// administrative results. This fixture does not qualify production activation.
fn exercise_native_catalog_transports(
    control: &Path,
    runtime: &tokio::runtime::Runtime,
    rules: Vec<GroupRuleDraft>,
) -> Result<()> {
    use airk_core::{catalog_management::*, index_catalog::*, service::RequestKey};
    let direct = |method| runtime.block_on(common::registry::request(control, method));
    let cli_once = |method: ControlMethod, until| async move {
        let mut command = Ctl::new();
        command
            .arg("--service-runtime-dir")
            .arg(control)
            .args(["service", "rpc", "--stdin"])
            .input(serde_json::to_vec(&method)?);
        let output = common::read_retry::once_until(&command, until)?;
        ensure!(
            output.status.success(),
            "catalog RPC failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(serde_json::from_slice(&output.stdout)?)
    };
    let cli = |method: &ControlMethod| -> Result<ControlResponse> {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        runtime.block_on(common::registry::settle(
            method.clone(),
            until.into(),
            |method| cli_once(method, until),
        ))
    };
    // The trusted console is retired (split Phase 4); its relay filter is the
    // one `airk service rpc` applies, so the relay comparison runs there.
    let console = |method: ControlMethod| cli(&method);
    let equal = |a: ControlResponse, b: ControlResponse| -> Result<()> {
        ensure!(
            serde_json::to_value(a)? == serde_json::to_value(b)?,
            "canonical catalog results differ"
        );
        Ok(())
    };
    let page = ControlMethod::CatalogPage {
        request: CatalogPageRequest {
            kind: CatalogKind::Projects,
            index_id: None,
            project_id: None,
            after: None,
            expected_catalog_revision: None,
            limit: 1,
            max_bytes: MAX_PAGE_BYTES,
        },
    };
    equal(direct(page.clone())?, cli(&page)?)?;
    equal(direct(page.clone())?, console(page.clone())?)?;
    let ControlResponse::CatalogPage { page, capabilities } = direct(page)? else {
        anyhow::bail!("catalog page unavailable")
    };
    ensure!(
        capabilities == airk_store::service::registry::catalog::capabilities(),
        "catalog transport lost native capabilities"
    );
    let ControlResponse::RequestEpoch { namespace, epoch } = direct(ControlMethod::RequestEpoch)?
    else {
        anyhow::bail!("catalog epoch unavailable")
    };
    let id = QueryProjectId::from_identity(Incarnation::from_bytes([91; 16]));
    let request = CatalogRequest {
        caller: Incarnation::from_bytes([92; 16]),
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([93; 16]),
        },
        expected_catalog_revision: page.revision,
        operation: CatalogOperation::CreateGroup {
            id,
            name: "Native catalog fixture".into(),
            rules,
        },
    };
    let preview_method = ControlMethod::CatalogPreview {
        request: request.clone(),
    };
    let preview = cli(&preview_method)?;
    equal(direct(preview_method.clone())?, console(preview_method)?)?;
    let ControlResponse::CatalogPreview {
        preview,
        preview_digest,
    } = preview
    else {
        anyhow::bail!("catalog preview unavailable")
    };
    ensure!(
        !preview.authority_fence_required,
        "create unexpectedly requires authority"
    );
    ensure!(
        preview_digest == preview.identity()?,
        "native preview digest differs"
    );
    let apply = ControlMethod::CatalogApply {
        request: request.clone(),
        preview_digest,
    };
    // This negative case inspects the initial unknown response itself.
    let invalid = runtime.block_on(cli_once(
        ControlMethod::CatalogApply {
            request: request.clone(),
            preview_digest: Sha256Digest::from_bytes([0; 32]),
        },
        std::time::Instant::now() + std::time::Duration::from_secs(60),
    ))?;
    let ControlResponse::CatalogOutcomeUnknown {
        code,
        caller,
        key,
        request_digest,
        observation,
    } = invalid
    else {
        anyhow::bail!("changed preview did not retain its canonical uncertain outcome")
    };
    ensure!(
        code == "catalog_apply_outcome_unknown"
            && caller == request.caller
            && key == request.key
            && request_digest == request.identity()?
            && observation.is_none(),
        "changed preview lost original native request identity"
    );
    let ControlResponse::CatalogDetail {
        detail,
        capabilities,
    } = direct(ControlMethod::CatalogDetail {
        entity: CatalogEntity::Project { id },
        expected_catalog_revision: Some(request.expected_catalog_revision),
    })?
    else {
        anyhow::bail!("failed preview changed the native catalog clock")
    };
    ensure!(
        capabilities == airk_store::service::registry::catalog::capabilities(),
        "catalog detail lost native capabilities"
    );
    ensure!(
        detail.namespace == namespace
            && detail.revision == request.expected_catalog_revision
            && detail.item.is_none(),
        "failed preview changed catalog project metadata"
    );
    ensure!(
        matches!(
            direct(ControlMethod::CatalogReceipt {
                caller: request.caller,
                key: request.key.clone()
            })?,
            ControlResponse::CatalogReceipt {
                receipt: None,
                fence: None
            }
        ),
        "failed review committed a receipt"
    );
    let applied = console(apply.clone())?;
    let ControlResponse::CatalogApplied {
        ref receipt,
        fenced_receipt: None,
    } = applied
    else {
        anyhow::bail!("catalog apply unavailable")
    };
    ensure!(
        receipt.request_digest == request.identity()?,
        "receipt lost request identity"
    );
    let revision = receipt.catalog_revision;
    // Reconciliation and explicit keyed replay preserve the original receipt.
    equal(applied, cli(&apply)?)?;
    let receipt = ControlMethod::CatalogReceipt {
        caller: request.caller,
        key: request.key.clone(),
    };
    equal(direct(receipt.clone())?, cli(&receipt)?)?;
    equal(direct(receipt.clone())?, console(receipt)?)?;
    let detail = ControlMethod::CatalogDetail {
        entity: CatalogEntity::Project { id },
        expected_catalog_revision: Some(revision),
    };
    equal(direct(detail.clone())?, cli(&detail)?)?;
    equal(direct(detail.clone())?, console(detail)?)?;
    let host_context = ControlMethod::CatalogHostContext {
        key: Sha256Digest::from_bytes([95; 32]),
        expected_catalog_revision: Some(revision),
    };
    equal(direct(host_context.clone())?, cli(&host_context)?)?;
    equal(
        direct(host_context.clone())?,
        console(host_context.clone())?,
    )?;
    let ControlResponse::CatalogHostContext {
        descriptor,
        capabilities,
    } = direct(host_context.clone())?
    else {
        anyhow::bail!("native host context unavailable")
    };
    descriptor.validate()?;
    ensure!(
        capabilities == airk_store::service::registry::catalog::capabilities()
            && capabilities.policy_contract >= 1,
        "native host context lost the connected runtime's source-policy capability"
    );
    ensure!(
        descriptor.namespace == namespace
            && descriptor.catalog_revision == revision
            && descriptor.context.is_none(),
        "host context inferred an association or changed its snapshot"
    );
    let mut claimed_host = serde_json::to_value(&host_context)?;
    claimed_host["catalog_host_context"]["host"] = serde_json::to_value(descriptor.host)?;
    ensure!(
        serde_json::from_value::<ControlMethod>(claimed_host).is_err(),
        "native host context accepted a claimed wire host"
    );
    ensure!(
        matches!(
            direct(ControlMethod::CatalogHostContext {
                key: descriptor.key,
                expected_catalog_revision: Some(page.revision),
            })?,
            response @ ControlResponse::Failure { .. } if !common::registry::unknown(&response)
        ),
        "host context ignored its expected catalog revision"
    );
    equal(direct(host_context.clone())?, console(host_context)?)?;
    let context = ControlMethod::CatalogContext {
        host: Sha256Digest::from_bytes([94; 32]),
        key: Sha256Digest::from_bytes([95; 32]),
        expected_catalog_revision: Some(revision),
    };
    equal(direct(context.clone())?, cli(&context)?)?;
    equal(direct(context.clone())?, console(context)?)?;
    let mut revoke = request.clone();
    revoke.key.nonce = Incarnation::from_bytes([96; 16]);
    revoke.expected_catalog_revision = revision;
    revoke.operation = CatalogOperation::DeleteProject {
        id,
        expected_definition_revision: CatalogRevision::INITIAL,
        expected_scope_revision: CatalogRevision::INITIAL,
        expected_defaults_revision: CatalogRevision::INITIAL,
    };
    // A mismatched review must leave both the group and the fence roster intact.
    let refusal = cli(&ControlMethod::CatalogApply {
        request: revoke.clone(),
        preview_digest: Sha256Digest::from_bytes([0; 32]),
    })?;
    ensure!(
        matches!(&refusal, ControlResponse::Failure { code } if code == "catalog_revision_changed"),
        "delete with a mismatched preview was not refused: {}",
        serde_json::to_string(&refusal)?
    );
    let observed = direct(ControlMethod::CatalogReceipt {
        caller: revoke.caller,
        key: revoke.key.clone(),
    })?;
    let ControlResponse::CatalogReceiptUnprepared {
        request: unprepared,
        request_digest,
        catalog_clock,
    } = observed
    else {
        anyhow::bail!(
            "refused deletion must report an unprepared fence: {}",
            serde_json::to_string(&observed)?
        );
    };
    assert_eq!(unprepared, revoke);
    assert_eq!(request_digest, revoke.identity()?);
    assert_eq!(catalog_clock.namespace, namespace);
    assert_eq!(catalog_clock.revision, revision);
    ensure!(
        matches!(
            direct(ControlMethod::CatalogDetail {
                entity: CatalogEntity::Project { id },
                expected_catalog_revision: Some(revision)
            })?,
            ControlResponse::CatalogDetail {
                detail: CatalogDetail { item: Some(_), .. },
                ..
            }
        ),
        "refused deletion changed catalog"
    );

    // A new review needs a new request key after the confirmed refusal.
    revoke.key.nonce = Incarnation::from_bytes([97; 16]);
    let ControlResponse::CatalogPreview {
        preview,
        preview_digest,
    } = direct(ControlMethod::CatalogPreview {
        request: revoke.clone(),
    })?
    else {
        anyhow::bail!("delete preview unavailable")
    };
    ensure!(
        preview.authority_fence_required,
        "delete omitted authority fence"
    );
    let applied = cli(&ControlMethod::CatalogApply {
        request: revoke.clone(),
        preview_digest,
    })?;
    let ControlResponse::CatalogApplied {
        receipt,
        fenced_receipt: Some(fenced),
    } = applied
    else {
        anyhow::bail!(
            "delete must return a fenced receipt: {}",
            serde_json::to_string(&applied)?
        );
    };
    fenced.validate()?;
    assert_eq!(fenced.request, revoke);
    assert_eq!(fenced.preview_digest, preview_digest);
    assert_eq!(fenced.metadata, receipt);
    let ControlResponse::CatalogReceipt {
        receipt: Some(saved),
        fence: Some(airk_core::catalog_fences::FenceObservation::Applied(saved_fence)),
    } = direct(ControlMethod::CatalogReceipt {
        caller: revoke.caller,
        key: revoke.key,
    })?
    else {
        anyhow::bail!("delete did not save its applied fence")
    };
    assert_eq!(saved, receipt);
    assert_eq!(saved_fence, fenced);
    let ControlResponse::CatalogDetail { detail, .. } = direct(ControlMethod::CatalogDetail {
        entity: CatalogEntity::Project { id },
        expected_catalog_revision: Some(receipt.catalog_revision),
    })?
    else {
        anyhow::bail!("deleted group detail unavailable at the fenced revision")
    };
    assert!(
        detail.item.is_none(),
        "fenced deletion left the group intact"
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn schema_13_is_refused_by_startup_setup_and_stopped_lifecycle_without_writes() -> Result<()> {
    use airk_host::install_layout::{LAYOUT, Layout, record_control, record_registry};
    use airk_installer::runtime_install::{RuntimeChannel, lifecycle, quiescent};

    for sidecars in [
        &[][..],
        &["-journal"][..],
        &["-wal", "-shm"][..],
        &["-journal", "-wal", "-shm"][..],
    ] {
        let fixture = private_fixture()?;
        let control = fixture.path();
        let layout = Layout {
            schema: 1,
            install: control
                .parent()
                .and_then(Path::parent)
                .context("installation")?
                .canonicalize()?,
            state: control.parent().context("state")?.canonicalize()?,
            logs: None,
            channel: RuntimeChannel::Stable,
            ready: true,
            managed_catalog_origin: None,
        };
        // Match the owned standalone layout without invoking platform installers.
        fs::write(layout.install.join(LAYOUT), serde_json::to_vec(&layout)?)?;
        fs::write(
            layout.state.join(airk_host::install_layout::OWNER),
            serde_json::to_vec(&layout)?,
        )?;
        let lease = airk_store::service::ServiceLease::acquire(control)?;
        record_control(&lease)?;
        let registry = ServiceRegistry::open(control, Incarnation::from_bytes([13; 16]))?;
        record_registry(&lease, registry.incarnation()?)?;
        drop(registry);
        drop(lease);
        assert!(lifecycle::inspect(&layout.install).is_ok());
        drop(quiescent(&layout.install)?);

        let database = control.join("service-1.4.sqlite3");
        if sidecars.contains(&"-wal") {
            // Keep SQLite attached to the original fixture while copying a
            // quiescent, committed WAL snapshot into the control root.
            let snapshot = fixture.owner.path().join("schema-13-wal");
            fs::create_dir(&snapshot)?;
            let filename = "service-1.4.sqlite3";
            let source = snapshot.join(filename);
            fs::copy(&database, &source)?;
            let wal = Connection::open(&source)?;
            let journal: String =
                wal.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
            assert_eq!(journal, "wal");
            wal.pragma_update(None, "wal_autocheckpoint", 0)?;
            wal.pragma_update(None, "user_version", 13)?;
            // Write the schema number into the main header before producing
            // a separate committed WAL frame that still needs recovery.
            let busy: i64 =
                wal.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
            assert_eq!(busy, 0);
            assert_eq!(
                wal.execute("UPDATE service_lifecycle_state SET keep_running=0", [])?,
                1
            );
            for suffix in ["", "-wal", "-shm"] {
                let name = format!("{filename}{suffix}");
                fs::copy(snapshot.join(&name), control.join(name))?;
            }
            assert!(fs::metadata(control.join(format!("{filename}-wal")))?.len() > 32);
            assert!(fs::metadata(control.join(format!("{filename}-shm")))?.len() > 0);
        } else {
            Connection::open(&database)?.pragma_update(None, "user_version", 13)?;
        }
        if sidecars.contains(&"-journal") {
            fs::write(
                control.join("service-1.4.sqlite3-journal"),
                b"retained rollback journal",
            )?;
        }
        let header = fs::read(&database)?;
        assert_eq!(&header[60..64], &13_i32.to_be_bytes());
        assert_eq!(
            &header[18..20],
            if sidecars.contains(&"-wal") {
                &[2, 2]
            } else {
                &[1, 1]
            }
        );
        let before = files(control)?;
        let assert_refused = |label: &str, error: &str| -> Result<()> {
            assert!(
                error.contains("service_registry_schema_unsupported"),
                "{label} with {sidecars:?}: {error}"
            );
            assert_eq!(
                files(control)?,
                before,
                "{label} changed state with {sidecars:?}"
            );
            Ok(())
        };

        let mut command = Command::new(candidate());
        common::configure_runtime_child(&mut command, control)?;
        command
            .args(["__airk_role", "service-foreground", "--runtime-dir"])
            .arg(control);
        let output = run(&command)?;
        assert!(!output.status.success(), "{output:?}");
        assert_refused("service start", &String::from_utf8_lossy(&output.stderr))?;
        let setup = quiescent(&layout.install)
            .err()
            .context("setup admitted schema 13")?;
        assert_refused("setup quiescence", &format!("{setup:#}"))?;
        let stopped = lifecycle::inspect(&layout.install).unwrap_err();
        assert_refused("stopped lifecycle", &format!("{stopped:#}"))?;
    }
    Ok(())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn killed_service_resumes_first_start_after_initialize_before_qualification() -> Result<()> {
    use airk_store::service::registry::catalog::genesis::{GenesisStage, pending};
    use common::i4_fixture::{I4Fixture, isolated_client};

    let parent = airk_ipc::test_support::PrivateTempDir::new()?;
    let client = isolated_client(std::env::var_os("AIRK_ISOLATED_FIXTURE_CLIENT"))?;
    let fixture = I4Fixture::prepare_with_service(parent.path(), &candidate(), &client)?;
    let control = fixture.control.clone();
    let interrupted = common::block_on(async {
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        fs::write(
            fixture.root.join("tmp/genesis-test-rendezvous"),
            listener.local_addr()?.port().to_string(),
        )?;
        let (job, mut child) = fixture.spawn()?;
        let task = tokio::time::timeout(Duration::from_secs(10), listener.accept()).await?;
        let (_signal, _) = task?;
        let receipt = pending(&control)?.context("missing initialized Genesis receipt")?;
        assert_eq!(receipt.stage, GenesisStage::Initialized);
        assert!(
            receipt.authority_v1.is_none(),
            "qualification already started"
        );
        assert!(
            child.try_wait()?.is_none(),
            "service exited before interruption"
        );
        job.terminate_and_wait(Duration::from_secs(5))?;
        assert!(
            !child
                .try_wait()?
                .context("service remained alive")?
                .success()
        );
        Ok::<_, anyhow::Error>(receipt)
    })?;
    assert_eq!(
        pending(&control)?
            .context("interrupted receipt disappeared")?
            .stage,
        GenesisStage::Initialized
    );
    let service = fixture.start()?;
    let settled = pending(&control)?.context("resumed service has no settled receipt")?;
    assert_eq!(settled.stage, GenesisStage::Settled);
    assert_eq!(settled.operation, interrupted.operation);
    assert_eq!(settled.namespace, interrupted.namespace);
    assert!(settled.authority_v1.is_some());
    let catalog = ServiceRegistry::open_saved(&control)?
        .catalog_state()?
        .context("resumed catalog missing")?;
    assert!(catalog.activated);
    service.shutdown()
}
