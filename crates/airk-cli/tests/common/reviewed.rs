// SPDX-License-Identifier: Apache-2.0
//! Explicit fresh installed-catalog fixtures. These are locally approved development
//! images, not signed release payloads or a replacement for release qualification.
use airk_core::{
    catalog_fences::FencedReceipt,
    catalog_management::{CatalogReceipt, CatalogRequest},
    catalog_setup::{IndexSetupDraft, IndexSetupReceipt, SetupStage},
    index_catalog::{IndexId, QueryProjectId},
    service::{ControlMethod, ControlResponse, ProjectRegistration},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

pub(super) struct ReviewedService {
    pub install: PathBuf,
    pub control: PathBuf,
    pub executable: PathBuf,
    pub project: ProjectRegistration,
    /// The fixture's one Index and the Project (index set) whose membership
    /// reads it whole. Reads name them through window selections or open reads.
    pub scope: ReviewedScope,
    pub namespace: airk_core::identity::Incarnation,
    #[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
    runtime_digest: airk_core::identity::Sha256Digest,
    #[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
    stopped: Mutex<bool>,
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    i4: Mutex<super::i4_fixture::I4Service>,
}

/// The catalog identities a reviewed fixture created for one setup receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewedScope {
    pub index_id: IndexId,
    pub project_id: QueryProjectId,
}

fn nonce() -> Result<String> {
    Ok(airk_kernel::service_broker::new_instance_id()?.to_string())
}

pub(crate) fn git_environment(command: &mut Command, owner: &Path) {
    command
        .env("GIT_CONFIG_GLOBAL", owner.join("git.config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_COUNT", "0")
        .env_remove("GIT_CONFIG_PARAMETERS")
        .env_remove("GIT_CONFIG");
}

pub(crate) fn git_configuration(owner: &Path) -> Result<()> {
    let excludes = owner.join("git-empty-excludes");
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&excludes)?;
    let excludes = excludes.to_str().context("non-UTF8 private Git excludes")?;
    ensure!(
        !excludes.chars().any(char::is_control),
        "invalid private Git excludes path"
    );
    let escaped = excludes.replace('\\', "/").replace('"', "\\\"");
    let mut config = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(owner.join("git.config"))?;
    write!(config, "[core]\n\texcludesFile = \"{escaped}\"\n")?;
    Ok(())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(crate) const REPLACEMENT_RUNTIME_FIXTURE: &str = "replacement-runtime";

fn command(executable: &Path, owner: &Path) -> Result<Command> {
    let mut value = Command::new(executable);
    // The managed child hosts the HTTP frontend and project workers. Let the
    // fixture's persisted usage policy govern them; a process-wide opt-out
    // would silently defeat explicit Usage configuration and attribution tests.
    value
        .env_remove("AIRK_USAGE_MODE")
        .env("AIRK_MCP_RESPONSE_MODE", "full");
    git_environment(&mut value, owner);
    #[cfg(windows)]
    configure_runtime_fixture(&mut value, owner)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        value.creation_flags(0x08000000);
    }
    Ok(value)
}

#[cfg(windows)]
pub(super) fn configure_runtime_fixture(command: &mut Command, owner: &Path) -> Result<()> {
    #[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
    {
        let owner = owner.canonicalize()?;
        let temporary = std::env::temp_dir().canonicalize()?;
        ensure!(
            owner != temporary && owner.starts_with(&temporary),
            "reviewed runtime fixture must be under the test temporary directory"
        );
        airk_ipc::endpoint::require_existing_root(&owner)?;
        airk_ipc::endpoint::prepare_root(&owner.join("install-pointer"))?;
        command.env(airk_process::user_folders::RUNTIME_FIXTURE_ROOT_ENV, owner);
        Ok(())
    }
    #[cfg(not(all(debug_assertions, feature = "test-i4-fixture")))]
    {
        let _ = (command, owner);
        bail!("reviewed HTTP runtime requires a debug test-i4-fixture build")
    }
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(super) fn assert_private_pointer(owner: &Path, control: &Path) -> Result<()> {
    let bytes =
        airk_ipc::private_record::read_private(owner, "runtime-fixture-pointer.json", 16 * 1024)?
            .context("missing fixture path observation")?;
    let observation: Value = serde_json::from_slice(&bytes)?;
    let canonical = owner.canonicalize()?;
    let local = canonical
        .to_str()
        .and_then(|path| path.strip_prefix(r"\\?\"))
        .context("fixture owner must be on a Windows drive")?;
    let pointer = Path::new(local).join("install-pointer/current.json");
    let control = control.canonicalize()?;
    // Both observed values are compared as paths before resolving either of them.
    ensure!(
        observation["class"] == "disposable_runtime"
            && observation["pointer"].as_str().map(Path::new) == Some(pointer.as_path())
            && observation["control"].as_str().map(Path::new) == Some(control.as_path()),
        "runtime used a non-fixture installation path"
    );
    Ok(())
}

/// The child is ours; its output is file-backed, bounded before parsing, and an
/// expired command never authorizes a replay. Background service ownership is
/// settled separately by the native lifecycle receipt.
fn cli(executable: &Path, args: &[&str], input: Option<&Value>, owner: &Path) -> Result<Value> {
    let output = cli_output(executable, args, input, owner, owner)?;
    ensure!(
        output.status.success(),
        "owned fixture CLI failed ({}); retain {}: {}",
        output.status,
        owner.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).context("invalid native fixture CLI JSON")
}

fn cli_output(
    executable: &Path,
    args: &[&str],
    input: Option<&Value>,
    owner: &Path,
    receipts: &Path,
) -> Result<Output> {
    let input = input.map(serde_json::to_vec).transpose()?;
    ensure!(
        input.as_ref().is_none_or(|bytes| bytes.len() <= 16 * 1024),
        "fixture CLI input exceeds budget"
    );
    let id = nonce()?;
    let stdout = receipts.join(format!("command-{id}.stdout"));
    let stderr = receipts.join(format!("command-{id}.stderr"));
    let mut cmd = command(executable, owner)?;
    cmd.args(super::interim(args))
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(fs::File::create(&stdout)?)
        .stderr(fs::File::create(&stderr)?);
    let mut child = cmd.spawn()?;
    if let Some(bytes) = input
        && let Err(error) = child
            .stdin
            .take()
            .context("missing owned stdin")?
            .write_all(&bytes)
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error.into());
    }
    let end = Instant::now() + Duration::from_secs(180);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= end
            || fs::metadata(&stdout)?.len() > 1024 * 1024
            || fs::metadata(&stderr)?.len() > 1024 * 1024
        {
            let _ = child.kill();
            let _ = child.wait();
            bail!("owned fixture command expired; retain {}", owner.display());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    ensure!(
        fs::metadata(&stdout)?.len() <= 1024 * 1024 && fs::metadata(&stderr)?.len() <= 1024 * 1024,
        "fixture CLI output exceeds budget; retain {}",
        owner.display()
    );
    Ok(Output {
        status,
        stdout: fs::read(stdout)?,
        stderr: fs::read(stderr)?,
    })
}

pub(super) fn fixture_command(owner: &Path, args: &[&str]) -> Result<Output> {
    cli_output(
        Path::new(env!("CARGO_BIN_EXE_airksvc")),
        args,
        None,
        owner,
        owner,
    )
}

pub(super) fn fixture_command_with_receipts(
    owner: &Path,
    receipts: &Path,
    args: &[&str],
) -> Result<Output> {
    airk_ipc::endpoint::require_existing_root(receipts)?;
    cli_output(
        Path::new(env!("CARGO_BIN_EXE_airksvc")),
        args,
        None,
        owner,
        receipts,
    )
}

struct Rpc {
    control: PathBuf,
    runtime: tokio::runtime::Runtime,
    end: Instant,
    count: usize,
    bytes: usize,
    evidence: PathBuf,
}
impl Rpc {
    fn new(control: &Path, evidence: &Path) -> Result<Self> {
        Ok(Self {
            control: control.into(),
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?,
            end: Instant::now() + Duration::from_secs(120),
            count: 0,
            bytes: 0,
            evidence: evidence.into(),
        })
    }
    fn call(&mut self, method: Value) -> Result<Value> {
        self.call_scoped(method, None)
    }
    fn call_for_instance(
        &mut self,
        method: Value,
        instance: airk_core::identity::Incarnation,
    ) -> Result<Value> {
        self.call_scoped(method, Some(instance))
    }
    fn call_scoped(
        &mut self,
        method: Value,
        instance: Option<airk_core::identity::Incarnation>,
    ) -> Result<Value> {
        let method: ControlMethod = serde_json::from_value(method)?;
        let until = self.end.into();
        let control = &self.control;
        let count = std::cell::Cell::new(self.count);
        let response_bytes = std::cell::Cell::new(self.bytes);
        let evidence = &self.evidence;
        let response =
            self.runtime
                .block_on(super::registry::settle(method, until, |method| async {
                    ensure!(count.get() < 128, "reviewed fixture RPC budget exhausted");
                    count.set(count.get() + 1);
                    let response = tokio::time::timeout(Duration::from_secs(30), async {
                        match instance {
                            Some(instance) => {
                                airk_cli::service_runtime::request_for_instance(
                                    control, method, instance,
                                )
                                .await
                            }
                            None => airk_cli::service_runtime::request(control, method).await,
                        }
                    })
                    .await??;
                    let bytes = serde_json::to_vec(&response)?;
                    response_bytes.set(response_bytes.get() + bytes.len());
                    ensure!(
                        response_bytes.get() <= 1024 * 1024,
                        "reviewed fixture response budget exceeded"
                    );
                    fs::write(
                        evidence.join(format!("rpc-{}-{}.json", nonce()?, count.get())),
                        bytes,
                    )?;
                    Ok(response)
                }));
        self.count = count.get();
        self.bytes = response_bytes.get();
        Ok(serde_json::to_value(response?)?)
    }
    fn key(&mut self) -> Result<Value> {
        let value = self.call(json!("request_epoch"))?;
        ensure!(
            value["status"] == "request_epoch",
            "missing native request epoch"
        );
        Ok(json!({"namespace":value["namespace"],"epoch":value["epoch"],"nonce":nonce()?}))
    }
}

fn regular(path: &Path, max: u64) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_file() && !metadata.file_type().is_symlink() && metadata.len() <= max,
        "invalid fixture input {}",
        path.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "redirected fixture input"
        );
    }
    Ok(())
}
fn copy_file(source: &Path, target: &Path, max: u64) -> Result<()> {
    regular(source, max)?;
    ensure!(!target.try_exists()?, "fixture destination already exists");
    fs::create_dir_all(target.parent().context("fixture file has no parent")?)?;
    fs::copy(source, target)?;
    Ok(())
}
fn copy_notices(source: &Path, destination: &Path, count: &mut usize) -> Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let metadata = entry.file_type()?;
        ensure!(!metadata.is_symlink(), "linked fixture notice");
        let target = destination.join(entry.file_name());
        if metadata.is_dir() {
            copy_notices(&entry.path(), &target, count)?;
        } else {
            *count += 1;
            ensure!(
                *count <= 1800,
                "fixture notice roster exceeds installer bound"
            );
            copy_file(&entry.path(), &target, 2 * 1024 * 1024)?;
        }
    }
    Ok(())
}
fn inventory(root: &Path, entries: &mut BTreeMap<String, String>, directory: &Path) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        ensure!(!entry.file_type()?.is_symlink(), "linked fixture inventory");
        if entry.file_type()?.is_dir() {
            inventory(root, entries, &entry.path())?;
        } else {
            regular(&entry.path(), 2 * 1024 * 1024 * 1024)?;
            let name = entry
                .path()
                .strip_prefix(root)?
                .to_str()
                .context("non-UTF8 fixture inventory")?
                .replace('\\', "/");
            ensure!(
                name != "airk-install.json",
                "unexpected preexisting fixture manifest"
            );
            entries.insert(name, airk_cli::runtime_pair::digest_file(&entry.path())?);
        }
    }
    ensure!(entries.len() <= 2048, "fixture inventory exceeds bound");
    Ok(())
}

fn payload_manifest(root: &Path) -> Result<airk_cli::runtime_install::InstallManifest> {
    let path = root.join("airk-install.json");
    regular(&path, 512 * 1024)?;
    let manifest: airk_cli::runtime_install::InstallManifest =
        serde_json::from_slice(&fs::read(path)?)?;
    ensure!(
        matches!(
            manifest.schema,
            1 | airk_core::runtime_metadata::SPLIT_INSTALL_MANIFEST_SCHEMA
        ) && manifest.version == env!("CARGO_PKG_VERSION")
            && manifest.os == std::env::consts::OS
            && manifest.arch == std::env::consts::ARCH,
        "external fixture target/version differs"
    );
    Ok(manifest)
}

pub(crate) fn payload_service_name(root: &Path, schema: u32) -> Result<&'static str> {
    if schema == 1 {
        return Ok(airk_cli::install_files::main_name());
    }
    let metadata = root.join("airk-runtime.json");
    regular(&metadata, 4096)?;
    let split = airk_core::runtime_metadata::SplitRuntimeMetadata::decode(&fs::read(metadata)?)?;
    split.validate_target(
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    )?;
    split.service_relative_path()
}

fn payload_service(root: &Path) -> Result<PathBuf> {
    let manifest = payload_manifest(root)?;
    Ok(root.join(payload_service_name(root, manifest.schema)?))
}

fn stage_external_payload(source: &Path, root: &Path, current_hash: &str) -> Result<()> {
    let manifest = payload_manifest(source)?;
    let service = payload_service_name(source, manifest.schema)?;
    ensure!(
        manifest.files.len() <= 2048
            && manifest.files.get(service).map(String::as_str) == Some(current_hash),
        "external fixture does not contain the current Cargo service"
    );
    for (name, hash) in &manifest.files {
        let path = Path::new(name);
        ensure!(
            !path.is_absolute()
                && path
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_))),
            "invalid fixture inventory path"
        );
        regular(&source.join(path), 2 * 1024 * 1024 * 1024)?;
        ensure!(
            airk_cli::runtime_pair::digest_file(&source.join(path))? == *hash,
            "external fixture hash mismatch"
        );
        copy_file(&source.join(path), &root.join(path), 2 * 1024 * 1024 * 1024)?;
    }
    copy_file(
        &source.join("airk-install.json"),
        &root.join("airk-install.json"),
        512 * 1024,
    )
}

#[test]
fn reviewed_payload_admits_only_legacy_and_split_install_inventory_schemas() -> Result<()> {
    use sha2::{Digest, Sha256};

    let owner = tempfile::tempdir()?;
    let source = owner.path().join("candidate");
    fs::create_dir(&source)?;
    let legacy = if cfg!(windows) {
        "airk.exe"
    } else if cfg!(target_os = "macos") {
        "AIRK.app/Contents/MacOS/airk"
    } else {
        "airk"
    };
    let split = if cfg!(windows) {
        "airksvc.exe"
    } else if cfg!(target_os = "macos") {
        "AIRK.app/Contents/MacOS/airksvc"
    } else {
        "airksvc"
    };
    let contents = b"fictional externally supplied service image";
    let current_hash = format!("{:x}", Sha256::digest(contents));
    let cli = b"fictional CLI, not the Cargo service image";
    let cli_hash = format!("{:x}", Sha256::digest(cli));
    let metadata = serde_json::to_vec(&json!({
        "schema": 4, "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
        "airk_sha256": current_hash, "airkctl_sha256": cli_hash,
        "i1_protocol": 1, "i2_contract": 1, "admin_inventory_sha256": "a".repeat(64),
    }))?;
    fs::write(source.join("airk-runtime.json"), &metadata)?;
    let metadata_hash = format!("{:x}", Sha256::digest(&metadata));
    for image in [legacy, split] {
        let path = source.join(image);
        fs::create_dir_all(path.parent().context("fixture image parent missing")?)?;
        fs::write(path, contents)?;
    }
    for (schema, image, admitted) in [(1, legacy, true), (2, split, true), (3, legacy, false)] {
        let destination = owner.path().join(format!("copy-{schema}"));
        fs::create_dir(&destination)?;
        let mut files = BTreeMap::from([(image, current_hash.clone())]);
        if schema == 2 {
            fs::write(source.join(legacy), cli)?;
            files.insert(legacy, cli_hash.clone());
            files.insert("airk-runtime.json", metadata_hash.clone());
            let refusal = stage_external_payload_with_wrong_service(
                &source,
                &destination,
                schema,
                legacy,
                &current_hash,
            )?;
            assert!(refusal.contains("does not contain the current Cargo service"));
            assert!(fs::read_dir(&destination)?.next().is_none());
        }
        let inventory = serde_json::to_vec(&json!({
            "schema": schema, "version": env!("CARGO_PKG_VERSION"),
            "os": std::env::consts::OS, "arch": std::env::consts::ARCH, "files": files
        }))?;
        fs::write(source.join("airk-install.json"), &inventory)?;
        let result = stage_external_payload(&source, &destination, &current_hash);
        if admitted {
            result?;
            assert_eq!(fs::read(destination.join("airk-install.json"))?, inventory);
            assert_eq!(fs::read(destination.join(image))?, contents);
        } else {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("target/version differs")
            );
            assert!(fs::read_dir(destination)?.next().is_none());
        }
    }
    Ok(())
}

#[cfg(test)]
fn stage_external_payload_with_wrong_service(
    source: &Path,
    destination: &Path,
    schema: u32,
    wrong_image: &str,
    hash: &str,
) -> Result<String> {
    fs::write(
        source.join("airk-install.json"),
        serde_json::to_vec(&json!({
            "schema": schema, "version": env!("CARGO_PKG_VERSION"), "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH, "files": { (wrong_image): hash }
        }))?,
    )?;
    Ok(stage_external_payload(source, destination, hash)
        .unwrap_err()
        .to_string())
}

fn payload(owner: &Path) -> Result<(PathBuf, String)> {
    let root = owner.join("payload");
    fs::create_dir(&root)?;
    let current = Path::new(env!("CARGO_BIN_EXE_airksvc"));
    let current_hash = airk_cli::runtime_pair::digest_file(current)?;
    if let Some(source) = std::env::var_os("AIRK_TEST_RUNTIME_DIR") {
        stage_external_payload(&PathBuf::from(source).canonicalize()?, &root, &current_hash)?;
    } else {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .context("the Cargo fixture crate has no repository root")?
            .canonicalize()
            .context("resolve single-image fixture repository")?;
        copy_file(
            current,
            &root.join(airk_cli::install_files::main_name()),
            2 * 1024 * 1024 * 1024,
        )
        .context("copy the current single-image Cargo service")?;
        for name in ["LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md"] {
            copy_file(&repository.join(name), &root.join(name), 2 * 1024 * 1024)?;
        }
        copy_notices(
            &repository.join("third_party/licenses"),
            &root.join("notices/checked-in"),
            &mut 0,
        )?;
        fs::write(
            root.join("airk-runtime.json"),
            serde_json::to_vec(
                &json!({"schema":2,"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"airk_sha256":current_hash}),
            )?,
        )?;
        fs::create_dir_all(root.join("notices"))?;
        fs::write(
            root.join("notices/fixture-provenance.json"),
            serde_json::to_vec(
                &json!({"schema":1,"purpose":"private Cargo integration fixture","approval":"explicit local organization digest","release_qualified":false,"signature_qualified":false,"linked_dependency_notice_qualified":false}),
            )?,
        )?;
        let mut files = BTreeMap::new();
        inventory(&root, &mut files, &root)?;
        fs::write(
            root.join("airk-install.json"),
            serde_json::to_vec(&airk_cli::runtime_install::InstallManifest {
                schema: 1,
                version: env!("CARGO_PKG_VERSION").into(),
                os: std::env::consts::OS.into(),
                arch: std::env::consts::ARCH.into(),
                files,
            })?,
        )?;
    }
    let service = payload_service(&root)?;
    airk_cli::runtime_pair::verify_installed_pair(&service, env!("CARGO_PKG_VERSION"))?;
    let manifest = root.join("airk-runtime.json");
    regular(&manifest, 4096)?;
    let pair: airk_cli::runtime_pair::RuntimePair = serde_json::from_slice(&fs::read(&manifest)?)?;
    pair.validate_target(env!("CARGO_PKG_VERSION"))?;
    ensure!(
        pair.is_single_executable() && pair.airk_sha256 == current_hash,
        "fixture runtime pair does not match the current Cargo service"
    );
    let digest = airk_cli::runtime_pair::digest_file(&root.join("airk-install.json"))?;
    Ok((root, digest))
}

/// The registry's own unknown outcome: a registry request outlived its reply window, so it may or
/// may not have committed (`service_management` answers `registry_response_unknown_retry_with_key`).
/// Like `catalog_outcome_unknown`, it is settled by reading the receipt by key under the RPC
/// budget's deadline, never by submitting the mutation again.
fn registry_unknown(response: &Value) -> bool {
    response["status"] == "failure"
        && response["code"] == "registry_response_unknown_retry_with_key"
}

fn apply(rpc: &mut Rpc, request: Value, preview: Value) -> Result<Value> {
    let typed: CatalogRequest = serde_json::from_value(request.clone())?;
    let digest = typed.identity()?;
    // Submit once. Uncertain transport outcomes permit public receipt reads,
    // never another mutation request.
    let mut response = match rpc
        .call(json!({"catalog_apply":{"request":request,"preview_digest":preview}}))
    {
        Ok(value) => value,
        Err(error) if error.is::<super::registry::CatalogReceiptRecoveryFailed>() => {
            return Err(error);
        }
        Err(error) => {
            fs::write(
                rpc.evidence
                    .join(format!("unknown-catalog-{}.txt", nonce()?)),
                format!("{error:#}"),
            )?;
            rpc.call(json!({"catalog_receipt":{"caller":request["caller"],"key":request["key"]}}))?
        }
    };
    loop {
        let receipt =
            if response["status"] == "catalog_applied" || response["status"] == "catalog_receipt" {
                response.get("receipt").filter(|v| !v.is_null())
            } else {
                None
            };
        if let Some(receipt) = receipt {
            let receipt: CatalogReceipt = serde_json::from_value(receipt.clone())?;
            ensure!(
                receipt.schema == 1
                    && receipt.operation_id
                        == airk_core::catalog_management::catalog_operation_id(
                            typed.caller,
                            &typed.key
                        )?
                    && receipt.caller == typed.caller
                    && receipt.key == typed.key
                    && receipt.request_digest == digest
                    && receipt.catalog_revision == typed.expected_catalog_revision.next()?,
                "crossed native catalog receipt"
            );
            if receipt.authority_fence_required {
                let proof = if response["status"] == "catalog_applied" {
                    response.get("fenced_receipt")
                } else {
                    response.pointer("/fence/value")
                };
                if let Some(proof) = proof.filter(|v| !v.is_null())
                    && (response["status"] == "catalog_applied"
                        || response
                            .pointer("/fence/state")
                            .is_some_and(|v| v == "applied"))
                {
                    let proof: FencedReceipt = serde_json::from_value(proof.clone())?;
                    proof.validate()?;
                    ensure!(
                        proof.request == typed
                            && serde_json::to_value(proof.preview_digest)? == preview
                            && proof.metadata == receipt,
                        "crossed native fence proof"
                    );
                    return Ok(serde_json::to_value(receipt.catalog_revision)?);
                }
            } else {
                return Ok(serde_json::to_value(receipt.catalog_revision)?);
            }
        } else if response["status"] == "catalog_outcome_unknown" {
            ensure!(
                response["caller"] == request["caller"]
                    && response["key"] == request["key"]
                    && response["request_digest"] == serde_json::to_value(digest)?,
                "crossed unknown catalog outcome"
            );
        } else if registry_unknown(&response) {
            // Settled below by the receipt read.
        } else if response["status"] != "catalog_receipt" {
            bail!("native reviewed mutation failed: {response}");
        }
        std::thread::sleep(Duration::from_millis(20));
        response =
            rpc.call(json!({"catalog_receipt":{"caller":request["caller"],"key":request["key"]}}))?;
    }
}

fn setup_once(rpc: &mut Rpc, draft: Value) -> Result<IndexSetupReceipt> {
    let typed: IndexSetupDraft = serde_json::from_value(draft.clone())?;
    typed.validate()?;
    let digest = typed.request.identity()?;
    let mut response = match rpc.call(json!({"catalog_index_setup_apply":{"draft":draft}})) {
        Ok(value) => value,
        Err(error) if error.is::<super::registry::CatalogReceiptRecoveryFailed>() => {
            return Err(error);
        }
        Err(error) => {
            fs::write(
                rpc.evidence.join("unknown-index-setup.txt"),
                format!("{error:#}"),
            )?;
            rpc.call(json!({"catalog_index_setup_receipt":{"caller":typed.request.caller,"key":typed.request.key}}))?
        }
    };
    loop {
        if response["status"] == "catalog_index_setup_applied"
            || response["status"] == "catalog_index_setup_receipt"
        {
            if let Some(receipt) = response.get("receipt").filter(|value| !value.is_null()) {
                let receipt: IndexSetupReceipt = serde_json::from_value(receipt.clone())?;
                receipt.validate()?;
                ensure!(
                    receipt.request == typed.request && receipt.request_digest == digest,
                    "crossed native setup receipt"
                );
                if receipt.stage == SetupStage::Ready {
                    return Ok(receipt);
                }
            }
        } else if response["status"] == "catalog_outcome_unknown" {
            ensure!(
                response["caller"] == serde_json::to_value(typed.request.caller)?
                    && response["key"] == serde_json::to_value(&typed.request.key)?
                    && response["request_digest"] == serde_json::to_value(digest)?,
                "crossed unknown setup outcome"
            );
        } else if registry_unknown(&response) {
            // Settled below by the receipt read.
        } else {
            bail!("native reviewed setup failed: {response}");
        }
        std::thread::sleep(Duration::from_millis(50));
        response = rpc.call(json!({"catalog_index_setup_receipt":{"caller":typed.request.caller,"key":typed.request.key}}))?;
    }
}

fn selection(
    rpc: &mut Rpc,
    registration: &ProjectRegistration,
    setup: Option<IndexSetupReceipt>,
) -> Result<ReviewedScope> {
    let context_key = format!("{}{}", nonce()?, nonce()?);
    let descriptor = rpc.call(
        json!({"catalog_host_context":{"key":context_key,"expected_catalog_revision":null}}),
    )?;
    let (index, sources, mut revision) = if let Some(setup) = setup {
        setup.validate()?;
        ensure!(
            setup.stage == SetupStage::Ready && setup.request.registration == *registration,
            "crossed or incomplete setup receipt"
        );
        (
            serde_json::to_value(setup.index_id)?,
            setup.source_ids,
            descriptor["descriptor"]["catalog_revision"].clone(),
        )
    } else {
        bail!("reviewed selection requires this fixture's exact setup receipt");
    };
    let project = format!("prj_{}", nonce()?);
    for operation in [
        json!({"operation":"create_project","id":project,"name":"Owned native fixture Project"}),
        json!({"operation":"set_membership","membership":{"project_id":project,"index_id":index,"revision":1,"scope":[{"source_root_id":sources.first().context("setup has no source")?,"kind":"subtree","path":""}]},"expected_scope_revision":1,"expected_membership_revision":null}),
    ] {
        let request = json!({"caller":nonce()?,"key":rpc.key()?,"expected_catalog_revision":revision,"operation":operation});
        let preview = rpc.call(json!({"catalog_preview":{"request":request}}))?;
        revision = apply(rpc, request, preview["preview_digest"].clone())?;
    }
    let descriptor_now = rpc.call(
        json!({"catalog_host_context":{"key":context_key,"expected_catalog_revision":revision}}),
    )?;
    ensure!(
        descriptor_now["descriptor"]["namespace"] == descriptor["descriptor"]["namespace"],
        "fixture namespace changed"
    );
    let detail = rpc.call(json!({"catalog_detail":{"entity":{"kind":"index","id":index},"expected_catalog_revision":revision}}))?;
    ensure!(
        detail["status"] == "catalog_detail",
        "fixture catalog detail unavailable: {detail}"
    );
    ensure!(
        detail["detail"]["item"]["value"]["backing"] == serde_json::to_value(registration)?,
        "fixture backing changed"
    );
    Ok(ReviewedScope {
        index_id: serde_json::from_value(index)?,
        project_id: project.parse()?,
    })
}

fn installed_paths(
    executable: &Path,
    install: &Path,
    state: &Path,
    owner: &Path,
) -> Result<(PathBuf, PathBuf)> {
    let inspected = cli(
        executable,
        &[
            "runtime",
            "inspect",
            "--install-dir",
            install.to_str().context("non-UTF8 install")?,
        ],
        None,
        owner,
    )?;
    let control = PathBuf::from(
        inspected["control_dir"]
            .as_str()
            .context("missing installed control")?,
    )
    .canonicalize()?;
    let selected = PathBuf::from(
        inspected["executable"]
            .as_str()
            .context("missing selected executable")?,
    )
    .canonicalize()?;
    ensure!(
        control == state.join("control").canonicalize()?
            && selected.starts_with(install.canonicalize()?)
            && airk_cli::runtime_pair::digest_file(&selected)?
                == airk_cli::runtime_pair::digest_file(executable)?,
        "fixture installed paths/image escaped owner"
    );
    Ok((control, selected))
}

fn prepare_reviewed_roots(
    root: &Path,
    data: &Path,
    owner: &Path,
) -> Result<(PathBuf, PathBuf, PathBuf)> {
    let root = root.canonicalize()?;
    let owner = owner.canonicalize()?;
    git_configuration(&owner)?;
    ensure!(
        !root.starts_with(&owner) && !owner.starts_with(&root),
        "fixture source overlaps service owner"
    );
    ensure!(
        !data.try_exists()? || fs::read_dir(data)?.next().is_none(),
        "reviewed fresh fixture refuses existing index data"
    );
    fs::create_dir_all(data)?;
    let data = data.canonicalize()?;
    ensure!(
        !data.starts_with(&root)
            && !root.starts_with(&data)
            && !data.starts_with(&owner)
            && !owner.starts_with(&data),
        "fixture data overlaps source or owner"
    );
    Ok((root, data, owner))
}

fn setup_reviewed_project(
    control: &Path,
    owner: &Path,
    root: &Path,
    data: &Path,
    label: &str,
) -> Result<(
    ProjectRegistration,
    airk_core::identity::Incarnation,
    ReviewedScope,
)> {
    let mut rpc = Rpc::new(control, owner)?;
    let descriptor = rpc.call(json!({"catalog_host_context":{"key":format!("{}{}",nonce()?,nonce()?),"expected_catalog_revision":null}}))?;
    let ControlResponse::CatalogHostContext { descriptor, .. } =
        serde_json::from_value(descriptor)?
    else {
        bail!("reviewed fixture catalog is unavailable");
    };
    let key = rpc.key()?;
    let draft = rpc.call(json!({"catalog_index_setup_draft":{"selection":{"key":key,"expected_catalog_revision":descriptor.catalog_revision,"name":"Owned native fixture Index","primary_root":root,"data_root":data,"collection":label,"additional_roots":[],"setup_watch":false}}}))?;
    let setup = setup_once(&mut rpc, draft["draft"].clone())?;
    let project = setup.request.registration.clone();
    let expected = airk_kernel::service_projects::registration(root, data, label)?;
    ensure!(project == expected, "native setup changed fixture roots");
    fs::write(
        owner.join("reviewed-setup.json"),
        serde_json::to_vec(&setup)?,
    )?;
    let namespace = setup.request.key.namespace;
    let scope = selection(&mut rpc, &project, Some(setup))?;
    Ok((project, namespace, scope))
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(super) fn start(
    root: &Path,
    data: &Path,
    label: &str,
    owner: &Path,
) -> Result<ReviewedService> {
    let (root, data, owner) = prepare_reviewed_roots(root, data, owner)?;
    let client =
        super::i4_fixture::isolated_client(std::env::var_os("AIRK_ISOLATED_FIXTURE_CLIENT"))?;
    let mut fixture = super::i4_fixture::I4Fixture::prepare(&owner, &client)?;
    fixture.set_reviewed_owner(&owner);
    airkctl::install::with_fixture_discovery(fixture.discovery(), || {
        ensure!(
            airkctl::install::pointer_path().is_err()
                && matches!(
                    airkctl::install::discover(),
                    airkctl::install::Discovery::Verified(_)
                ),
            "reviewed installation failed its private I4 pointer and record proof"
        );
        Ok(())
    })?;
    let install = fixture
        .airk
        .parent()
        .context("missing fixture program root")?
        .to_owned();
    let control = fixture.control.clone();
    let executable = fixture.airk.clone();
    // The foreground I4 role does not run the installer's first-start Genesis.
    // Seed only the empty catalog; the running owner creates the Index below.
    drop(airk_host::catalog_test_fixture::authority_one(
        &control,
        airk_kernel::service_broker::new_instance_id()?,
    )?);
    let i4 = fixture.start()?;
    let (project, namespace, scope) =
        setup_reviewed_project(&control, &owner, &root, &data, label)?;
    Ok(ReviewedService {
        install,
        control,
        executable,
        project,
        scope,
        namespace,
        i4: Mutex::new(i4),
    })
}

#[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
pub(super) fn start(
    root: &Path,
    data: &Path,
    label: &str,
    owner: &Path,
) -> Result<ReviewedService> {
    let started = Instant::now();
    let (root, data, owner) = prepare_reviewed_roots(root, data, owner)?;
    let (payload, digest) = payload(&owner)?;
    super::diagnostic(&format!(
        "reviewed payload sealed at {} ms",
        started.elapsed().as_millis()
    ));
    let executable = payload_service(&payload)?;
    let install = owner.join("install");
    let state = owner.join("state");
    let path = |path: &Path| {
        path.to_str()
            .map(str::to_owned)
            .context("non-UTF8 fixture path")
    };
    cli(
        &executable,
        &[
            "runtime",
            "stage",
            "--source",
            &path(&payload)?,
            "--install-dir",
            &path(&install)?,
            "--state-dir",
            &path(&state)?,
            "--approved-sha256",
            &digest,
            "--verification-basis",
            "organization-digest",
        ],
        None,
        &owner,
    )?;
    super::diagnostic(&format!(
        "reviewed payload staged at {} ms",
        started.elapsed().as_millis()
    ));
    let result = (|| -> Result<_> {
        cli(
            &executable,
            &[
                "runtime",
                "activate",
                "--install-dir",
                &path(&install)?,
                "--runtime-sha256",
                &digest,
            ],
            None,
            &owner,
        )?;
        let (control, executable) = installed_paths(&executable, &install, &state, &owner)?;
        super::diagnostic(&format!(
            "reviewed service activated at {} ms",
            started.elapsed().as_millis()
        ));
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        assert_private_pointer(&owner, &control)?;
        let (project, namespace, scope) =
            setup_reviewed_project(&control, &owner, &root, &data, label)?;
        super::diagnostic(&format!(
            "reviewed project bound at {} ms",
            started.elapsed().as_millis()
        ));
        Ok(ReviewedService {
            install: install.clone(),
            control,
            executable,
            project,
            scope,
            namespace,
            runtime_digest: digest.parse()?,
            stopped: Mutex::new(false),
        })
    })();
    if result.is_err() {
        // The caller retains its TempDir on any error, including an uncertain
        // activation. Never delete a possibly live service's private state.
        let cleanup = installed_paths(&executable, &install, &state, &owner)
            .and_then(|(control, selected)| shutdown_paths(&install, &control, &selected, None));
        let _ = fs::write(
            owner.join("start-failed-retain.txt"),
            format!(
                "Startup failed; retain fixture evidence. Canonical Stop observation: {cleanup:?}\n"
            ),
        );
    }
    result
}

/// Fresh private runtime for process tests that retain their own child handles.
/// The caller retains its directory on failure and proves each later child exit.
pub(super) fn installed_runtime(owner: &Path) -> Result<(PathBuf, PathBuf, PathBuf)> {
    let owner = owner.canonicalize()?;
    git_configuration(&owner)?;
    let (payload, digest) = payload(&owner)?;
    let executable = payload_service(&payload)?;
    let install = owner.join("install");
    let state = owner.join("state");
    let path = |value: &Path| {
        value
            .to_str()
            .context("non-UTF8 fixture path")
            .map(str::to_owned)
    };
    cli(
        &executable,
        &[
            "runtime",
            "stage",
            "--source",
            &path(&payload)?,
            "--install-dir",
            &path(&install)?,
            "--state-dir",
            &path(&state)?,
            "--approved-sha256",
            &digest,
            "--verification-basis",
            "organization-digest",
        ],
        None,
        &owner,
    )?;
    cli(
        &executable,
        &[
            "runtime",
            "activate",
            "--install-dir",
            &path(&install)?,
            "--runtime-sha256",
            &digest,
        ],
        None,
        &owner,
    )?;
    let (control, executable) = installed_paths(&executable, &install, &state, &owner)?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    assert_private_pointer(&owner, &control)?;
    let stopped = Rpc::new(&control, &owner)?.call(json!("shutdown"))?;
    ensure!(
        stopped["status"] == "stopping",
        "fixture bootstrap did not acknowledge shutdown: {stopped}"
    );
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(lease) = airk_store::service::ServiceLease::acquire(&control) {
            drop(lease);
            break;
        }
        ensure!(
            Instant::now() < until,
            "fixture bootstrap retained native ownership"
        );
        std::thread::yield_now();
    }
    Ok((install, control, executable))
}

/// An actual selected-main foreground child; its process handle, not a later PID
/// lookup, proves which predecessor the replacement must finish shutting down.
pub(crate) struct FixtureForeground {
    child: Child,
    control: PathBuf,
    owner: PathBuf,
    stdout: PathBuf,
    stderr: PathBuf,
    namespace: airk_core::identity::Incarnation,
    runtime: String,
    executable_sha256: String,
    instance: Option<airk_core::identity::Incarnation>,
    id: String,
}
impl FixtureForeground {
    pub fn spawn(install: &Path, owner: &Path) -> Result<Self> {
        let owner = owner.canonicalize()?;
        ensure!(
            install.canonicalize()? == owner.join("install").canonicalize()?,
            "foreground install escaped fixture"
        );
        let (control, executable) = installed_paths(
            &payload_service(&owner.join("payload"))?,
            install,
            &owner.join("state"),
            &owner,
        )?;
        let namespace =
            airk_store::service::registry::ServiceRegistry::open_saved(&control)?.incarnation()?;
        let selection: Value = serde_json::from_slice(&fs::read(install.join("selected.json"))?)?;
        let runtime = selection["active"]
            .as_str()
            .context("foreground runtime missing")?
            .to_owned();
        let executable_sha256 = airk_cli::runtime_pair::digest_file(&executable)?;
        let id = nonce()?;
        let stdout = owner.join(format!("foreground-{id}.stdout"));
        let stderr = owner.join(format!("foreground-{id}.stderr"));
        let child = command(&executable, &owner)?
            .args(["__airk_role", "setup-interim"])
            .args([
                "runtime",
                "foreground",
                "--install-dir",
                install.to_str().context("non-UTF8 foreground install")?,
            ])
            .stdin(Stdio::null())
            .stdout(fs::File::create(&stdout)?)
            .stderr(fs::File::create(&stderr)?)
            .spawn()?;
        Ok(Self {
            child,
            control,
            owner,
            stdout,
            stderr,
            namespace,
            runtime,
            executable_sha256,
            instance: None,
            id,
        })
    }

    fn output_bounded(&self) -> Result<()> {
        ensure!(
            fs::metadata(&self.stdout)?.len() <= 1024 * 1024
                && fs::metadata(&self.stderr)?.len() <= 1024 * 1024,
            "foreground fixture output exceeded budget; retain {}",
            self.owner.display()
        );
        Ok(())
    }

    pub fn wait_ready(&mut self) -> Result<()> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            self.output_bounded()?;
            ensure!(
                self.child.try_wait()?.is_none(),
                "owned foreground exited before ready; retain {}",
                self.owner.display()
            );
            let remaining = until.saturating_duration_since(Instant::now());
            ensure!(
                !remaining.is_zero(),
                "owned foreground readiness expired; retain {}",
                self.owner.display()
            );
            // NotFound means the listener has not appeared. Yield under the
            // existing deadline rather than spending the RPC result budget on
            // an arbitrary number of pre-listener connection attempts.
            let response = runtime.block_on(async {
                tokio::time::timeout(
                    remaining,
                    airk_cli::service_runtime::request(&self.control, ControlMethod::Health),
                )
                .await
            });
            if let Ok(Ok(response)) = response {
                let bytes = serde_json::to_vec(&response)?;
                ensure!(
                    bytes.len() <= 1024 * 1024,
                    "foreground health exceeded budget"
                );
                fs::write(
                    self.owner
                        .join(format!("foreground-ready-{}.json", self.id)),
                    bytes,
                )?;
                let ControlResponse::Health { observation } = response else {
                    bail!("foreground did not return canonical health")
                };
                ensure!(
                    observation.process_id == self.child.id()
                        && observation.version == env!("CARGO_PKG_VERSION")
                        && observation.runtime_sha256.as_deref() == Some(self.runtime.as_str())
                        && observation.executable_sha256 == self.executable_sha256
                        && observation
                            .catalog_clock
                            .is_some_and(|clock| clock.namespace == self.namespace),
                    "foreground health does not bind the exact owned process/runtime/namespace"
                );
                self.instance = Some(observation.instance);
                return Ok(());
            }
            std::thread::yield_now();
        }
    }

    /// Raw graceful shutdown preserves the start-allowed fixture state for the
    /// byte-preservation refusal check. This is not a lifecycle Stop receipt.
    pub fn shutdown_raw(&mut self) -> Result<()> {
        let instance = self
            .instance
            .context("foreground has no verified instance")?;
        let mut rpc = Rpc::new(&self.control, &self.owner)?;
        let health = rpc.call_for_instance(json!("health"), instance)?;
        let ControlResponse::Health { observation } = serde_json::from_value(health)? else {
            bail!("foreground health unavailable before raw shutdown")
        };
        ensure!(
            observation.instance == instance
                && observation.process_id == self.child.id()
                && observation.runtime_sha256.as_deref() == Some(self.runtime.as_str())
                && observation.executable_sha256 == self.executable_sha256
                && observation
                    .catalog_clock
                    .is_some_and(|clock| clock.namespace == self.namespace),
            "raw fixture shutdown identity changed"
        );
        let stopped = rpc.call_for_instance(json!("shutdown"), instance)?;
        ensure!(
            stopped["status"] == "stopping",
            "raw fixture shutdown was not acknowledged: {stopped}"
        );
        let until = Instant::now() + Duration::from_secs(30);
        while self.child.try_wait()?.is_none() {
            ensure!(
                Instant::now() < until,
                "owned foreground retained its process after raw shutdown"
            );
            std::thread::yield_now();
        }
        self.require_exited()
    }

    pub fn require_exited(&mut self) -> Result<()> {
        self.output_bounded()?;
        let status = self
            .child
            .try_wait()?
            .context("replacement did not finish stopping the exact owned predecessor process")?;
        fs::write(
            self.owner
                .join(format!("foreground-exited-{}.json", self.id)),
            serde_json::to_vec(
                &json!({"process_id":self.child.id(),"service_instance":self.instance,"namespace":self.namespace,"runtime":self.runtime,"exit_code":status.code(),"success":status.success(),"proof":"owned_child_wait"}),
            )?,
        )?;
        Ok(())
    }
}

impl Drop for FixtureForeground {
    fn drop(&mut self) {
        match self.child.try_wait() {
            Ok(Some(_)) => {
                let _ = self.child.wait();
            }
            other => {
                // Only this actual spawned Child is terminated. No PID lookup,
                // canonical Stop receipt or successful cleanup is manufactured.
                let killed = self.child.kill();
                let reaped = self.child.wait();
                eprintln!(
                    "unexpected owned foreground escape; retained {}: observed={other:?}, kill={killed:?}, wait={reaped:?}",
                    self.owner.display()
                );
            }
        }
    }
}

/// Read the real fresh service before stopping it; keep every native field and
/// bind all samples to one verified service instance.
pub(super) fn observe_empty_installed_fixture(
    install: &Path,
    owner: &Path,
    label: &str,
) -> Result<(
    airk_core::identity::Incarnation,
    airk_core::service_resources::ResourceSnapshot,
)> {
    ensure!(
        !label.is_empty()
            && label.len() <= 64
            && label
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'-'),
        "invalid empty fixture observation label"
    );
    let owner = owner.canonicalize()?;
    let (control, executable) = installed_paths(
        &payload_service(&owner.join("payload"))?,
        install,
        &owner.join("state"),
        &owner,
    )?;
    let mut rpc = Rpc::new(&control, &owner)?;
    let health = rpc.call(json!("health"))?;
    let ControlResponse::Health { observation } = serde_json::from_value(health.clone())? else {
        bail!("fresh service health unavailable")
    };
    let selection: Value = serde_json::from_slice(&fs::read(install.join("selected.json"))?)?;
    ensure!(
        observation.version == env!("CARGO_PKG_VERSION")
            && observation.executable_sha256 == airk_cli::runtime_pair::digest_file(&executable)?
            && observation.runtime_sha256.as_deref() == selection["active"].as_str(),
        "fresh service image differs from selected fixture"
    );
    let clock = observation
        .catalog_clock
        .context("fresh service has no native catalog clock")?;
    ensure!(
        clock.namespace
            == airk_store::service::registry::ServiceRegistry::open_saved(&control)?
                .incarnation()?,
        "fresh health namespace differs from current registry"
    );
    let instance = observation.instance;
    let mut evidence = json!({"label":label,"health":health,"catalog_pages":[]});
    let mut resources = None;
    for kind in [
        airk_core::catalog_management::CatalogKind::Indexes,
        airk_core::catalog_management::CatalogKind::Projects,
    ] {
        let request = airk_core::catalog_management::CatalogPageRequest {
            kind,
            index_id: None,
            project_id: None,
            after: None,
            expected_catalog_revision: Some(clock.revision),
            limit: 32,
            max_bytes: 48 * 1024,
        };
        request.validate()?;
        let response = rpc.call_for_instance(
            serde_json::to_value(ControlMethod::CatalogPage { request })?,
            instance,
        )?;
        let ControlResponse::CatalogPage { page, .. } = serde_json::from_value(response.clone())?
        else {
            bail!("fresh catalog page unavailable")
        };
        ensure!(
            page.namespace == clock.namespace
                && page.revision == clock.revision
                && page.items.is_empty()
                && page.continuation.is_none(),
            "fresh service retained catalog indexes or index sets"
        );
        evidence["catalog_pages"]
            .as_array_mut()
            .unwrap()
            .push(response);
    }
    for method in [
        ControlMethod::EmbeddingStatus,
        ControlMethod::SourceStatus,
        ControlMethod::Resources,
    ] {
        let response = rpc.call_for_instance(serde_json::to_value(method)?, instance)?;
        let parsed: ControlResponse = serde_json::from_value(response.clone())?;
        match parsed {
            ControlResponse::EmbeddingStatus {
                process_id,
                loads,
                reuses,
                sessions,
                provider,
                ..
            } => {
                ensure!(
                    process_id.is_none() && loads == 0 && reuses == 0 && sessions == 0,
                    "fresh service allocated embedding work"
                );
                if let Some(provider) = provider {
                    provider.validate()?;
                    ensure!(
                        provider.provider.service_instance == instance
                            && provider.provider.approved_execution_sha256.to_string()
                                == observation.executable_sha256
                            && provider.queued_outstanding == 0
                            && provider.running_outstanding == 0
                            && provider.callback_outstanding == 0
                            && provider.delivery_outstanding == 0
                            && provider.model_references_outstanding == 0
                            && provider.failure.is_none(),
                        "fresh inference provider retains work or changed ownership"
                    );
                }
                evidence["embedding"] = response;
            }
            ControlResponse::SourceStatus {
                available,
                process_id,
                watched_directories,
                projects,
                pending_events,
                blocked,
                predecessor_draining,
                ..
            } => {
                ensure!(
                    !available
                        && process_id.is_none()
                        && watched_directories.is_none_or(|count| count == 0)
                        && projects.is_none_or(|count| count == 0)
                        && pending_events.is_none_or(|count| count == 0)
                        && !blocked
                        && !predecessor_draining,
                    "fresh service retained a source watcher or source work"
                );
                evidence["source"] = response;
            }
            ControlResponse::Resources {
                observation,
                configuration_error,
                ..
            } => {
                ensure!(
                    !configuration_error
                        && observation.running_jobs == 0
                        && observation.waiting_projects == 0
                        && observation.resident_workers == 0
                        && observation.pending_provider_drains == 0
                        && !observation.provider_drain_error
                        && observation.extraction_threads_reserved == 0
                        && observation.background_io_reserved_bytes_per_second == 0,
                    "fresh service retained admitted workers/jobs/resources"
                );
                // This includes idle model/service/watcher policy headroom.
                // Its expected value comes from the independently observed
                // cold predecessor, not a second invocation of admission code.
                resources = Some(*observation);
                evidence["resources"] = response;
            }
            _ => bail!("fresh service resource observation unavailable: {response}"),
        }
    }
    let after = rpc.call_for_instance(json!("health"), instance)?;
    let ControlResponse::Health {
        observation: after_health,
    } = serde_json::from_value(after.clone())?
    else {
        bail!("fresh service final health unavailable")
    };
    ensure!(
        after_health.instance == instance
            && after_health.process_id == observation.process_id
            && after_health.executable_sha256 == observation.executable_sha256
            && after_health.runtime_sha256 == observation.runtime_sha256
            && after_health.catalog_clock == Some(clock),
        "fresh live observations crossed service/catalog identity"
    );
    evidence["health_after"] = after;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(owner.join(format!("{label}-live-observation-{}.json", clock.namespace)))?
        .write_all(&serde_json::to_vec(&evidence)?)?;
    Ok((
        clock.namespace,
        resources.context("empty fixture omitted native resources")?,
    ))
}

pub(super) fn observe_empty_stopped_fixture(
    control: &Path,
    owner: &Path,
    namespace: airk_core::identity::Incarnation,
) -> Result<()> {
    let _lease = airk_store::service::ServiceLease::acquire(control)?;
    let snapshot = airk_store::service::registry::checkpoint::snapshot(control)?;
    fs::write(
        owner.join("fresh-stopped-checkpoint.json"),
        serde_json::to_vec(&snapshot)?,
    )?;
    ensure!(
        snapshot.complete
            && snapshot.namespace == Some(namespace)
            && snapshot.indexes.is_empty()
            && snapshot.project_bindings.is_empty()
            && snapshot.jobs.is_empty()
            && snapshot.unfinished.is_empty()
            && snapshot.retained_intents.is_empty(),
        "fresh service checkpoint retained indexes or work"
    );
    for name in [
        "service_jobs",
        "service_watch",
        "index_definitions",
        "query_projects",
    ] {
        let table = snapshot
            .tables
            .iter()
            .find(|table| table.name == name)
            .with_context(|| format!("fresh native checkpoint omitted {name}"))?;
        ensure!(
            !table.ephemeral_or_observation_only
                && table.rows == Some(0)
                && table.rows_digest.is_some(),
            "fresh native checkpoint retained {name} history or lacked complete evidence"
        );
    }
    Ok(())
}

pub(super) fn additional_project(
    service: &ReviewedService,
    root: &Path,
    data: &Path,
    label: &str,
) -> Result<ProjectRegistration> {
    setup_project(&service.control, root, data, label)
}

pub(super) fn setup_project(
    control: &Path,
    root: &Path,
    data: &Path,
    label: &str,
) -> Result<ProjectRegistration> {
    let root = root.canonicalize()?;
    let owner = control
        .parent()
        .and_then(Path::parent)
        .context("reviewed owner missing")?;
    ensure!(
        !root.starts_with(owner) && !owner.starts_with(&root),
        "additional fixture source overlaps service owner"
    );
    ensure!(
        data.is_absolute(),
        "additional fixture data root must be explicit"
    );
    let mut rpc = Rpc::new(control, owner)?;
    let descriptor = rpc.call(json!({"catalog_host_context":{"key":format!("{}{}",nonce()?,nonce()?),"expected_catalog_revision":null}}))?;
    let key = rpc.key()?;
    let draft = rpc.call(json!({"catalog_index_setup_draft":{"selection":{"key":key,
        "expected_catalog_revision":descriptor["descriptor"]["catalog_revision"],"name":format!("Owned additional {label}"),
        "primary_root":root,"data_root":data,"collection":label,"additional_roots":[],"setup_watch":false}}}))?;
    ensure!(
        draft["draft"].is_object(),
        "additional native IndexSetup draft refused: {draft}"
    );
    let setup = setup_once(&mut rpc, draft["draft"].clone())?;
    let project = setup.request.registration.clone();
    ensure!(
        project == airk_kernel::service_projects::registration(&root, data, label)?,
        "additional canonical setup changed source/storage identity"
    );
    fs::write(
        owner.join(format!("additional-setup-{}.json", project.binding)),
        serde_json::to_vec(&setup)?,
    )?;
    Ok(project)
}

pub(super) fn scope_for_fixture_registration(
    control: &Path,
    registration: &ProjectRegistration,
) -> Result<ReviewedScope> {
    let owner = control
        .parent()
        .and_then(Path::parent)
        .context("reviewed owner missing")?;
    let path = owner.join(format!("additional-setup-{}.json", registration.binding));
    regular(&path, 16 * 1024)?;
    let setup: IndexSetupReceipt = serde_json::from_slice(&fs::read(path)?)?;
    selection(&mut Rpc::new(control, owner)?, registration, Some(setup))
}

/// Actual native IPC draft/apply with one mutation and its original fenced
/// receipt. This is not a separate qualification of CLI JSON-stream framing.
pub(super) fn retire_index(service: &ReviewedService) -> Result<Value> {
    let owner = service.install.parent().context("reviewed owner missing")?;
    let selection = &service.scope;
    let mut rpc = Rpc::new(&service.control, owner)?;
    let descriptor = rpc.call(json!({"catalog_host_context":{
        "key":format!("{}{}",nonce()?,nonce()?),"expected_catalog_revision":null
    }}))?;
    let key = rpc.key()?;
    let response = rpc.call(json!({"catalog_source_mutation_draft":{"selection":{
        "key":key,"expected_catalog_revision":descriptor["descriptor"]["catalog_revision"],
        "index_id":selection.index_id,"change":{"operation":"retire_index"}
    }}}))?;
    let draft: airk_core::catalog_source_draft::SourceMutationDraft =
        serde_json::from_value(response["draft"].clone())
            .with_context(|| format!("native retirement draft refused: {response}"))?;
    draft.validate()?;
    ensure!(
        matches!(&draft.request.operation,
        airk_core::catalog_management::CatalogOperation::RetireIndex { id, .. } if *id == selection.index_id),
        "retirement draft crossed the selected Index"
    );
    fs::write(
        owner.join("headless-retirement-draft.json"),
        serde_json::to_vec(&draft)?,
    )?;
    apply(
        &mut rpc,
        serde_json::to_value(&draft.request)?,
        serde_json::to_value(draft.preview_digest)?,
    )
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(super) fn configure_i4_foreground(
    service: &ReviewedService,
    command: &mut Command,
) -> Result<()> {
    let owner = service
        .i4
        .lock()
        .map_err(|_| anyhow::anyhow!("fixture lifecycle lock poisoned"))?;
    let installation = owner.installation();
    ensure!(
        Path::new(command.get_program()) == installation.airk,
        "reviewed foreground command must use its own I4 service image"
    );
    command
        .env_remove(airk_process::user_folders::RUNTIME_FIXTURE_ROOT_ENV)
        .arg("--fixture-i4-root")
        .arg(&installation.root);
    Ok(())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(super) fn fixture_discovery(service: &ReviewedService) -> super::ctl::FixtureDiscovery {
    let fixture = service.i4.lock().expect("reviewed I4 owner");
    std::sync::Arc::new(fixture.installation().discovery())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(super) fn shutdown(service: &ReviewedService) -> Result<()> {
    service
        .i4
        .lock()
        .map_err(|_| anyhow::anyhow!("fixture lifecycle lock poisoned"))?
        .stop_retaining_installation()
}

#[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
pub(super) fn shutdown(service: &ReviewedService) -> Result<()> {
    let mut stopped = service
        .stopped
        .lock()
        .map_err(|_| anyhow::anyhow!("fixture lifecycle lock poisoned"))?;
    if !*stopped {
        shutdown_paths(
            &service.install,
            &service.control,
            &service.executable,
            Some((service.namespace, service.runtime_digest)),
        )?;
        *stopped = true;
    }
    verify_stopped(service)?;
    Ok(())
}

/// Fresh and replacement installs share a path but have different namespaces.
/// Authenticate the current installation and instance on every cleanup attempt;
/// an earlier namespace's receipt cannot authorize cleanup of its successor.
pub(super) fn shutdown_installed_fixture(install: &Path, owner: &Path) -> Result<()> {
    use airk_core::service_lifecycle::{LifecycleAction, LifecyclePhase, LifecycleRecord};
    use airk_store::service::{ServiceLease, registry::ServiceRegistry};
    let owner = owner.canonicalize()?;
    ensure!(
        install.canonicalize()? == owner.join("install").canonicalize()?,
        "shutdown installation escaped exact fixture owner"
    );
    let payload = payload_service(&owner.join("payload"))?;
    let (control, executable) = installed_paths(&payload, install, &owner.join("state"), &owner)?;
    let inspected = cli(
        &executable,
        &[
            "runtime",
            "inspect",
            "--install-dir",
            install.to_str().context("non-UTF8 fixture install")?,
        ],
        None,
        &owner,
    )?;
    let namespace: airk_core::identity::Incarnation =
        serde_json::from_value(inspected["registry_namespace"].clone())?;
    let runtime: airk_core::identity::Sha256Digest = inspected["selection"]["active"]
        .as_str()
        .context("fixture runtime digest missing")?
        .parse()?;
    if inspected["lifecycle"]["explicitly_stopped"] != true {
        shutdown_paths(install, &control, &executable, Some((namespace, runtime)))?;
    }
    let receipt_path = owner.join("shutdown-complete.json");
    regular(&receipt_path, 64 * 1024)?;
    let receipt: Value = serde_json::from_slice(&fs::read(&receipt_path)?)?;
    let record: LifecycleRecord = serde_json::from_value(receipt["record"].clone())?;
    let registry = ServiceRegistry::open_saved(&control)?;
    ensure!(
        receipt["status"] == "lifecycle"
            && record.phase == LifecyclePhase::Complete
            && record.request.action == LifecycleAction::Stop
            && record.request.key.namespace == namespace
            && record.request.runtime == runtime
            && registry.incarnation()? == namespace
            && registry.recorded_service_instance()? == Some(record.request.expected_instance),
        "fixture Stop receipt does not bind the current namespace/runtime/instance"
    );
    let durable = registry
        .lifecycle_by_id(record.id)?
        .context("current fixture Stop receipt is absent from native ledger")?;
    ensure!(
        serde_json::to_value(&durable)? == serde_json::to_value(&record)?
            && registry.service_explicitly_stopped()?
            && registry.pending_lifecycle()?.is_none(),
        "fixture Stop receipt is incomplete or differs from canonical native lifecycle state"
    );
    drop(registry);
    let _lease = ServiceLease::acquire(&control)?;
    ensure!(
        Rpc::new(&control, &owner)?.call(json!("health")).is_err(),
        "fixture service remains reachable after verified Stop"
    );
    for stem in ["shutdown-request", "shutdown-complete"] {
        let latest = owner.join(format!("{stem}.json"));
        regular(&latest, 64 * 1024)?;
        let bytes = fs::read(&latest)?;
        let archive = owner.join(format!("{stem}-{}.json", record.id));
        if archive.try_exists()? {
            regular(&archive, 64 * 1024)?;
            ensure!(
                fs::read(&archive)? == bytes,
                "fixture lifecycle archive changed"
            );
        } else {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&archive)?
                .write_all(&bytes)?;
        }
    }
    Ok(())
}

#[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
fn verify_stopped(service: &ReviewedService) -> Result<()> {
    let owner = service.install.parent().context("missing fixture owner")?;
    let observed = cli(
        &service.executable,
        &[
            "runtime",
            "inspect",
            "--install-dir",
            service.install.to_str().context("non-UTF8 install")?,
        ],
        None,
        owner,
    )?;
    ensure!(
        observed["lifecycle"]["explicitly_stopped"] == true
            && observed["lifecycle"]["pending"].is_null()
            && observed["registry_namespace"] == serde_json::to_value(service.namespace)?
            && observed["selection"]["active"] == service.runtime_digest.to_string(),
        "fixture Stop no longer owns the same stopped installation"
    );
    let _lease = airk_store::service::ServiceLease::acquire(&service.control)?;
    Ok(())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(super) fn with_stopped_owner<T>(
    service: &ReviewedService,
    callback: impl FnOnce(&ProjectRegistration) -> Result<T>,
) -> Result<T> {
    let mut i4 = service
        .i4
        .lock()
        .map_err(|_| anyhow::anyhow!("fixture lifecycle lock poisoned"))?;
    i4.stop_retaining_installation()?;
    let lease = airk_store::service::ServiceLease::acquire(&service.control)?;
    let outcome = callback(&service.project);
    drop(lease);
    i4.restart_retained_installation()?;
    let ControlResponse::Health { observation } = i4.request(ControlMethod::Health)? else {
        bail!("fixture restart health missing");
    };
    ensure!(
        observation
            .catalog_clock
            .is_some_and(|clock| clock.namespace == service.namespace),
        "fixture restart changed its catalog namespace"
    );
    outcome
}

#[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
pub(super) fn with_stopped_owner<T>(
    service: &ReviewedService,
    callback: impl FnOnce(&ProjectRegistration) -> Result<T>,
) -> Result<T> {
    let mut stopped = service
        .stopped
        .lock()
        .map_err(|_| anyhow::anyhow!("fixture lifecycle lock poisoned"))?;
    if !*stopped {
        shutdown_paths(
            &service.install,
            &service.control,
            &service.executable,
            Some((service.namespace, service.runtime_digest)),
        )?;
        *stopped = true;
    }
    verify_stopped(service)?;
    let lease = airk_store::service::ServiceLease::acquire(&service.control)?;
    let outcome = callback(&service.project);
    drop(lease);
    // Start is submitted once. A lost response leaves this owner retained;
    // subsequent cleanup may only stop a newly authenticated owned instance.
    *stopped = false;
    let owner = service.install.parent().context("missing fixture owner")?;
    cli(
        &service.executable,
        &[
            "runtime",
            "start",
            "--install-dir",
            service.install.to_str().context("non-UTF8 install")?,
        ],
        None,
        owner,
    )?;
    let mut rpc = Rpc::new(&service.control, owner)?;
    let response = rpc.call(json!("health"))?;
    ensure!(
        response["status"] == "health",
        "fixture restart health missing"
    );
    let health: airk_core::service::ServiceHealth =
        serde_json::from_value(response["observation"].clone())?;
    ensure!(
        health.version == env!("CARGO_PKG_VERSION")
            && health.executable_sha256
                == airk_cli::runtime_pair::digest_file(&service.executable)?
            && health.runtime_sha256.as_deref()
                == Some(service.runtime_digest.to_string().as_str())
            && health
                .catalog_clock
                .is_some_and(|clock| clock.namespace == service.namespace),
        "fixture restart namespace/image identity changed"
    );
    outcome
}

fn shutdown_paths(
    install: &Path,
    control: &Path,
    executable: &Path,
    expected: Option<(
        airk_core::identity::Incarnation,
        airk_core::identity::Sha256Digest,
    )>,
) -> Result<()> {
    let owner = install.parent().context("missing fixture owner")?;
    ensure!(
        control.canonicalize()? == owner.join("state/control").canonicalize()?
            && executable
                .canonicalize()?
                .starts_with(install.canonicalize()?),
        "shutdown fixture owner changed"
    );
    let mut rpc = Rpc::new(control, owner)?;
    let health = rpc.call(json!("health"))?;
    ensure!(
        health["status"] == "health",
        "missing owned service health observation"
    );
    let health: airk_core::service::ServiceHealth =
        serde_json::from_value(health["observation"].clone())?;
    ensure!(
        health.version == env!("CARGO_PKG_VERSION")
            && health.executable_sha256 == airk_cli::runtime_pair::digest_file(executable)?,
        "shutdown service image differs"
    );
    let inspected = cli(
        executable,
        &[
            "runtime",
            "inspect",
            "--install-dir",
            install.to_str().context("non-UTF8 install")?,
        ],
        None,
        owner,
    )?;
    let runtime: airk_core::identity::Sha256Digest = health
        .runtime_sha256
        .as_ref()
        .context("owned health has no installed runtime digest")?
        .parse()?;
    if let Some((namespace, expected_runtime)) = expected {
        ensure!(
            runtime == expected_runtime
                && health
                    .catalog_clock
                    .is_some_and(|clock| clock.namespace == namespace),
            "shutdown owned namespace/runtime changed"
        );
    }
    ensure!(
        inspected["selection"]["active"] == runtime.to_string()
            && inspected["approval"]["manifest_sha256"] == runtime.to_string()
            && inspected["executable"]
                .as_str()
                .map(Path::new)
                .context("missing inspected executable")?
                .canonicalize()?
                == executable.canonicalize()?,
        "shutdown runtime approval/selection changed"
    );
    let key = rpc.key()?;
    let request = json!({"caller":nonce()?,"key":key,"action":"stop","expected_instance":health.instance,"runtime":runtime,"force":false});
    fs::write(
        owner.join("shutdown-request.json"),
        serde_json::to_vec(&request)?,
    )?;
    let response = cli(
        executable,
        &[
            "runtime",
            "lifecycle",
            "--install-dir",
            install.to_str().context("non-UTF8 install")?,
        ],
        Some(&request),
        owner,
    )?;
    let mut expected = request;
    expected
        .as_object_mut()
        .context("invalid lifecycle request")?
        .remove("force");
    expected["manager"] = json!(false);
    ensure!(
        response["status"] == "lifecycle"
            && response["record"]["phase"] == "complete"
            && response["record"]["request"] == expected,
        "missing exact native Stop receipt"
    );
    fs::write(
        owner.join("shutdown-complete.json"),
        serde_json::to_vec(&response)?,
    )?;
    ensure!(
        Rpc::new(control, owner)?.call(json!("health")).is_err(),
        "owned service remains available after Stop"
    );
    Ok(())
}

/// Pin receipt recovery to the service's own wire form of the response.
#[cfg(test)]
mod registry_unknown_tests {
    use super::*;

    fn wire(code: &str) -> Value {
        serde_json::to_value(ControlResponse::Failure { code: code.into() }).unwrap()
    }

    #[test]
    fn an_unknown_registry_reply_is_settled_by_receipt() {
        assert!(registry_unknown(&wire(
            "registry_response_unknown_retry_with_key"
        )));
    }

    #[test]
    fn other_failures_still_fail_the_fixture() {
        // A full queue never submitted the request; it is not an unknown outcome.
        assert!(!registry_unknown(&wire("registry_busy")));
        assert!(!registry_unknown(&wire("catalog_setup_refused")));
        assert!(!registry_unknown(
            &json!({"status": "catalog_outcome_unknown"})
        ));
    }
}
