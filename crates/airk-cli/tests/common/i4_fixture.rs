// SPDX-License-Identifier: Apache-2.0
//! Same-user Windows I4 fixture with an owned foreground service and job.
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    install_record::{
        AdminAssets, Contracts, Executable, Executables, InstallPointer, InstallRecord,
        InstalledBy, Installer, Locations, MAX_POINTER_BYTES, MAX_RECORD_BYTES, POINTER_SCHEMA,
        PORTABLE_RUNTIME_DIR, RECORD_FILE, RECORD_SCHEMA, Signing, WINDOWS_PORTABLE_EXECUTABLES,
        canonical,
    },
    service::{ControlMethod, ControlResponse},
    workbench_scoring::{GTE_INSTALL_DIR, GteCatalog},
};
use airk_ipc::{endpoint, private_record};
use airk_process::{
    child_job::{AtomicJobChild, ChildJob},
    directory::OpenedDirectory,
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    io::{Read, Seek},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
};

const MAX_FIXTURE_IMAGE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Wait until the startup warm-up of the scorer has settled.
///
/// A service whose installation holds the gte model loads it once at start
/// and keeps the single scoring lane meanwhile. A read that arrives during
/// that load is answered in ordinary order with the reason `busy`, and the
/// same read a moment later is scored. Tests that compare one read across
/// surfaces need the settled state, so every fixture start waits for it here.
/// The wait ends when scoring status names the resident model, when both
/// scoring uses are off, or when the model was refused as missing or
/// altered. It returns at once for an installation without a staged model,
/// and for a build without `local-inference`, whose service never loads one.
pub(crate) async fn scorer_settled(control: &Path, root: &Path) -> Result<()> {
    use airk_core::workbench_scoring::{Request, Verification};

    if !cfg!(feature = "local-inference")
        || !root.join("program").join(GTE_INSTALL_DIR).try_exists()?
    {
        return Ok(());
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let reply = airk_cli::service_runtime::request(
            control,
            ControlMethod::WorkbenchScoring {
                request: Request::Status,
            },
        )
        .await;
        if let Ok(ControlResponse::WorkbenchScoring { scoring }) = &reply
            && (scoring.active_route.is_some()
                || !(scoring.search_enabled || scoring.screen_context_enabled)
                || matches!(
                    scoring.verification,
                    Verification::Missing | Verification::IntegrityFailed
                ))
        {
            return Ok(());
        }
        ensure!(
            Instant::now() < deadline,
            "the staged scorer did not settle after service start: {}",
            match &reply {
                Ok(reply) => serde_json::to_string(reply)?,
                Err(error) => format!("{error:#}"),
            }
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

pub(crate) fn isolated_client(requested: Option<std::ffi::OsString>) -> Result<PathBuf> {
    let client = PathBuf::from(
        requested.context("set AIRK_ISOLATED_FIXTURE_CLIENT to the owned debug I4 test client")?,
    );
    ensure!(
        client.is_absolute(),
        "the isolated I4 test client must use an absolute path"
    );
    Ok(client)
}

pub(crate) struct I4Fixture {
    owner: tempfile::TempDir,
    pub root: PathBuf,
    pub control: PathBuf,
    pub pointer: PathBuf,
    pub airk: PathBuf,
    pub airkctl: PathBuf,
    image_hash: Sha256Digest,
    git_owner: Option<FixtureGitOwner>,
}

struct FixtureGitOwner {
    root: PathBuf,
    reviewed: bool,
}

impl I4Fixture {
    /// `airk` is an explicit local companion, copied without executing it.
    /// Prepare the owned state before start when a test needs a seeded catalog.
    pub fn prepare(parent: &Path, airkctl: &Path) -> Result<Self> {
        Self::prepare_with_service(
            parent,
            Path::new(env!("CARGO_BIN_EXE_airksvc")),
            airkctl,
            super::GtePayload::FromEnvironment,
        )
    }

    pub(crate) fn prepare_with_service(
        parent: &Path,
        service: &Path,
        airkctl: &Path,
        gte_payload: super::GtePayload,
    ) -> Result<Self> {
        let _parent = OpenedDirectory::open(parent)?;
        let owner = tempfile::tempdir_in(parent)?;
        let canonical_root = owner.path().canonicalize()?.join("i4");
        // I4 stores ordinary absolute drive paths. Windows canonicalization
        // gives a verbatim path, which the persisted contract does not accept.
        let root = PathBuf::from(
            canonical_root
                .to_str()
                .and_then(|path| path.strip_prefix(r"\\?\"))
                .context("I4 fixture root must be a local Windows drive path")?,
        );
        endpoint::create_root(&root)?;
        for relative in [
            "program",
            "state",
            "data",
            "cache",
            "logs",
            "install-pointer",
            "tmp",
        ] {
            endpoint::create_root(&root.join(relative))?;
        }
        let program = root.join("program");
        endpoint::create_root(&program.join(PORTABLE_RUNTIME_DIR))?;
        let (service_image, client_image) = WINDOWS_PORTABLE_EXECUTABLES;
        let airk = program.join(service_image);
        let paired = program.join(client_image);
        for (source, destination) in [(service, &airk), (airkctl, &paired)] {
            let input = fs::OpenOptions::new()
                .read(true)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(source)?;
            let metadata = input.metadata()?;
            ensure!(
                metadata.is_file()
                    && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
                    && metadata.len() <= MAX_FIXTURE_IMAGE_BYTES,
                "I4 fixture source is not a bounded regular image"
            );
            let mut output = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(destination)?;
            let bytes = std::io::copy(&mut input.take(MAX_FIXTURE_IMAGE_BYTES + 1), &mut output)?;
            ensure!(
                bytes == metadata.len(),
                "I4 fixture image length changed during copy"
            );
        }
        let executable = |path: &Path, relative: &str| -> Result<Executable> {
            endpoint::require_owner_private(path)?;
            Ok(Executable {
                path: relative.into(),
                bytes: fs::metadata(path)?.len(),
                sha256: airk_cli::runtime_pair::digest_file(path)?.parse()?,
            })
        };
        let main = executable(&airk, service_image)?;
        let image_hash = main.sha256;
        let location = |name: &str| -> Result<String> {
            root.join(name)
                .into_os_string()
                .into_string()
                .ok()
                .context("I4 fixture location is not UTF-8")
        };
        let install_id = airk_kernel::service_broker::new_instance_id()?;
        let (inventory_sha256, bundle_sha256) = airk_https::admin_plane::embedded_asset_digests();
        let record = InstallRecord {
            schema: RECORD_SCHEMA.into(),
            install_id,
            version: env!("CARGO_PKG_VERSION").into(),
            channel: "stable".into(),
            target: format!("{}-pc-windows-msvc", std::env::consts::ARCH),
            contracts: Contracts {
                i1_protocol: airk_core::service::PROTOCOL_VERSION,
                i2_contract: 1,
                i3_admin: 1,
                i4_record: 2,
                state: "airk-state/1".into(),
            },
            executables: Executables {
                airkctl: executable(&paired, client_image)?,
                airk: main,
            },
            admin_assets: AdminAssets {
                inventory_sha256,
                bundle_sha256,
            },
            locations: Locations {
                program: location("program")?,
                data: location("data")?,
                state: location("state")?,
                cache: location("cache")?,
                logs: location("logs")?,
            },
            signing: Signing::Windows {
                publisher: "AIRK disposable I4 fixture".into(),
                identity_eku: "0.0".into(),
            },
            installed_by: InstalledBy {
                operation_id: install_id,
                installer: Installer::Portable,
                installed_unix_ms: 1,
            },
        };
        let record_bytes = canonical(&record);
        let pointer = InstallPointer {
            schema: POINTER_SCHEMA.into(),
            install_id,
            program: record.locations.program.clone(),
            record: RECORD_FILE.into(),
            record_sha256: Sha256Digest::from_bytes(Sha256::digest(&record_bytes).into()),
            version: record.version,
            written_unix_ms: 1,
        };
        private_record::write_private(
            &root.join("program"),
            RECORD_FILE,
            &record_bytes,
            MAX_RECORD_BYTES,
            false,
        )?;
        let pointer_bytes = canonical(&pointer);
        let decoded = InstallPointer::decode(&pointer_bytes)
            .map_err(|error| anyhow::anyhow!("I4 fixture pointer: {}", error.code()))?;
        InstallRecord::decode(&record_bytes, &decoded)
            .map_err(|error| anyhow::anyhow!("I4 fixture record: {}", error.code()))?;
        let pointer_folder = root.join("install-pointer");
        private_record::write_private(
            &pointer_folder,
            "current.json",
            &pointer_bytes,
            MAX_POINTER_BYTES,
            false,
        )?;
        let fixture = Self {
            owner,
            control: root.join("state"),
            pointer: pointer_folder.join("current.json"),
            root,
            airk,
            airkctl: paired,
            image_hash,
            git_owner: None,
        };
        match gte_payload {
            super::GtePayload::FromEnvironment => {
                if let Some(source) =
                    std::env::var_os("AIRK_TEST_I4_GTE_PAYLOAD").filter(|value| !value.is_empty())
                {
                    fixture.stage_gte_model(Path::new(&source))?;
                }
            }
            super::GtePayload::Absent => ensure!(
                !program.join(GTE_INSTALL_DIR).try_exists()?,
                "model-absent I4 fixture contains a GTE payload"
            ),
        }
        Ok(fixture)
    }

    pub(crate) fn stage_gte_model(&self, source: &Path) -> Result<()> {
        const CATALOG: &[u8] =
            include_bytes!("../../../../scripts/workbench-scoring/gte-catalog.json");

        ensure!(
            source.is_absolute(),
            "I4 gte payload must use an absolute path"
        );
        let input_root = OpenedDirectory::open(source)?;
        let catalog = GteCatalog::decode(CATALOG)?;
        let mut model = self.root.join("program");
        for component in Path::new(GTE_INSTALL_DIR).components() {
            model.push(component.as_os_str());
            endpoint::create_root(&model)?;
        }
        let output_root = OpenedDirectory::open(&model)?;
        for row in catalog.files {
            let name = OsStr::new(&row.path);
            let input = input_root.open_regular_file(name)?;
            endpoint::require_owner_private(&source.join(name))?;
            ensure!(
                input.metadata()?.len() == row.bytes,
                "I4 gte input length differs for {}",
                row.path
            );
            let mut output = output_root.create_file(name)?;
            endpoint::require_owner_private(&model.join(name))?;
            let copied = std::io::copy(&mut input.take(row.bytes + 1), &mut output)?;
            ensure!(
                copied == row.bytes,
                "I4 gte copy length differs for {}",
                row.path
            );
            output.rewind()?;
            let mut digest = Sha256::new();
            std::io::copy(&mut output, &mut digest)?;
            let actual = Sha256Digest::from_bytes(digest.finalize().into());
            ensure!(
                actual == row.sha256,
                "I4 gte digest differs for {}",
                row.path
            );
        }
        Ok(())
    }

    pub(super) fn set_reviewed_owner(&mut self, owner: &Path) {
        self.git_owner = Some(FixtureGitOwner {
            root: owner.to_owned(),
            reviewed: true,
        });
    }

    pub(crate) fn set_source_git_owner(&mut self, owner: &Path) {
        self.git_owner = Some(FixtureGitOwner {
            root: owner.to_owned(),
            reviewed: false,
        });
    }

    pub(super) fn retain_under_parent(mut self) -> (PathBuf, PathBuf, PathBuf) {
        self.owner.disable_cleanup(true);
        (self.airk, self.root, self.control)
    }

    pub(crate) fn discovery(
        &self,
    ) -> impl Fn() -> airkctl::install::Discovery + Send + Sync + 'static {
        assert_eq!(self.pointer, self.root.join("install-pointer/current.json"));
        assert_eq!(self.control, self.root.join("state"));
        Self::discovery_at(self.root.clone())
    }

    pub(crate) fn discovery_at(
        root: PathBuf,
    ) -> impl Fn() -> airkctl::install::Discovery + Send + Sync + 'static {
        let pointer = root.join("install-pointer/current.json");
        let control = root.join("state");
        move || {
            use airkctl::install::{Discovery, read};

            let bytes = private_record::read_private(
                &root.join("install-pointer"),
                "current.json",
                MAX_POINTER_BYTES,
            )
            .expect("read private fixture pointer")
            .expect("fixture pointer is present");
            let selected = InstallPointer::decode(&bytes).expect("decode private fixture pointer");
            assert_eq!(Path::new(&selected.program), root.join("program"));
            let observed = read(&pointer, |signing, images| {
                let verify = || {
                    let runtime = root.join("program").join(PORTABLE_RUNTIME_DIR);
                    endpoint::require_existing_root(&runtime)?;
                    let _runtime = OpenedDirectory::open(&runtime)?;
                    airk_ipc::install_reader::verify_i4_fixture_images(&root, signing, images)
                };
                verify().map_err(|error| ("installation_unverified".into(), error.to_string()))
            });
            if let Discovery::Verified(installed) = &observed {
                assert_eq!(Path::new(&installed.record.locations.state), control);
                assert_eq!(Path::new(&installed.pointer.program), root.join("program"));
            }
            observed
        }
    }

    pub(crate) fn spawn(&self) -> Result<(ChildJob, AtomicJobChild)> {
        let job = ChildJob::unassigned()?;
        let scratch = self
            .root
            .join("tmp")
            .into_os_string()
            .into_string()
            .ok()
            .context("I4 fixture scratch is not UTF-8")?;
        let mut environment: BTreeMap<String, String> = std::env::vars_os()
            .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
            .filter(|(key, _)| !key.starts_with('='))
            .collect();
        environment
            .retain(|key, _| !key.eq_ignore_ascii_case("TMP") && !key.eq_ignore_ascii_case("TEMP"));
        environment.insert("TMP".into(), scratch.clone());
        environment.insert("TEMP".into(), scratch);
        if let Some(owner) = &self.git_owner {
            let mut command = std::process::Command::new(&self.airk);
            super::reviewed::git_environment(&mut command, &owner.root);
            if owner.reviewed {
                command
                    .env_remove("AIRK_USAGE_MODE")
                    .env("AIRK_MCP_RESPONSE_MODE", "full");
            }
            for (key, value) in command.get_envs() {
                let key = key
                    .to_str()
                    .context("reviewed fixture environment key is not UTF-8")?;
                environment.retain(|name, _| !name.eq_ignore_ascii_case(key));
                if let Some(value) = value {
                    environment.insert(
                        key.into(),
                        value
                            .to_str()
                            .context("reviewed fixture environment value is not UTF-8")?
                            .into(),
                    );
                }
            }
        }
        let arguments = [
            "__airk_role",
            "service-foreground",
            "--runtime-dir",
            self.control
                .to_str()
                .context("I4 fixture control is not UTF-8")?,
            "--fixture-i4-root",
            self.root.to_str().context("I4 fixture root is not UTF-8")?,
        ]
        .map(str::to_owned);
        let mut child =
            job.spawn_guarded_command(&self.airk, &arguments, &self.root, &environment)?;
        drop(child.stdin.take());
        Ok((job, child))
    }

    pub fn start(mut self) -> Result<I4Service> {
        let (job, child) = match self.spawn() {
            Ok(process) => process,
            Err(error) => {
                close_fixture(self.owner).with_context(|| {
                    format!("I4 fixture cleanup after spawn failure: {error:#}")
                })?;
                return Err(error);
            }
        };
        self.owner.disable_cleanup(true);
        let root = self.owner.path().to_path_buf();
        let mut service = I4Service {
            fixture: Some(self),
            child,
            job,
            instance: None,
            stopped: false,
        };
        service
            .wait_ready()
            .with_context(|| format!("fixture retained at {}", root.display()))?;
        Ok(service)
    }
}

pub(crate) struct I4Service {
    fixture: Option<I4Fixture>,
    child: AtomicJobChild,
    job: ChildJob,
    instance: Option<Incarnation>,
    stopped: bool,
}

impl I4Service {
    pub fn process_id(&self) -> u32 {
        self.child.id()
    }

    pub fn installation(&self) -> &I4Fixture {
        self.fixture.as_ref().expect("live I4 fixture")
    }

    fn wait_ready(&mut self) -> Result<()> {
        let control = self.installation().control.clone();
        let expected = self.installation().image_hash.to_string();
        let deadline = Instant::now() + Duration::from_secs(30);
        ensure!(
            self.child.assigned_to(&self.job)?,
            "I4 fixture child is outside its job"
        );
        let pid = self.child.id();
        let instance = super::block_on(async {
            loop {
                if let Some(status) = self.child.try_wait()? {
                    self.job.terminate_and_wait(Duration::from_secs(5))?;
                    let mut stderr = Vec::new();
                    if let Some(pipe) = self.child.stderr.take() {
                        pipe.take(4096).read_to_end(&mut stderr)?;
                    }
                    anyhow::bail!(
                        "I4 fixture exited before health ({status}): {}",
                        String::from_utf8_lossy(&stderr)
                    );
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                ensure!(
                    !remaining.is_zero(),
                    "I4 fixture readiness deadline expired"
                );
                if let Ok(Ok(ControlResponse::Health { observation })) = tokio::time::timeout(
                    remaining,
                    airk_cli::service_runtime::request(&control, ControlMethod::Health),
                )
                .await
                {
                    ensure!(
                        observation.process_id == pid
                            && observation.executable_sha256 == expected
                            && observation.version == env!("CARGO_PKG_VERSION"),
                        "I4 fixture health came from another image"
                    );
                    return Ok(observation.instance);
                }
                tokio::task::yield_now().await;
            }
        })?;
        self.instance = Some(instance);
        let root = self.installation().root.clone();
        super::block_on(scorer_settled(&control, &root))
    }

    pub fn request(&self, method: ControlMethod) -> Result<ControlResponse> {
        let instance = self.instance.context("I4 fixture instance unavailable")?;
        super::block_on(async {
            super::registry::request_until(
                &self.installation().control,
                Some(instance),
                method,
                tokio::time::Instant::now() + Duration::from_secs(30),
            )
            .await
        })
    }

    pub(super) fn stop_retaining_installation(&mut self) -> Result<()> {
        if self.stopped {
            drop(airk_store::service::ServiceLease::acquire(
                &self.installation().control,
            )?);
            return Ok(());
        }
        ensure!(
            matches!(
                self.request(ControlMethod::Shutdown)?,
                ControlResponse::Stopping
            ),
            "I4 fixture did not acknowledge the exact shutdown"
        );
        self.wait_for_clean_exit()
    }

    pub(crate) fn wait_for_clean_exit(&mut self) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(90);
        let status = loop {
            if let Some(status) = self.child.try_wait()? {
                break status;
            }
            ensure!(
                Instant::now() < deadline,
                "I4 fixture retained its service process"
            );
            std::thread::yield_now();
        };
        ensure!(status.success(), "I4 fixture service exited with {status}");
        self.job.terminate_and_wait(Duration::from_secs(10))?;
        ensure!(
            self.job.member_pids()?.is_empty(),
            "I4 fixture job retained descendants"
        );
        drop(airk_store::service::ServiceLease::acquire(
            &self.installation().control,
        )?);
        self.stopped = true;
        self.instance = None;
        Ok(())
    }

    /// Kill only the contained fixture and keep the old native handle until the
    /// replacement has read its exit status. No extra process stays resident.
    pub(crate) fn force_exit_and_restart(&mut self) -> Result<u32> {
        ensure!(
            !self.stopped && self.child.assigned_to(&self.job)?,
            "I4 fixture child is outside its job"
        );
        self.child.kill()?;
        let status = self
            .child
            .wait_until(Instant::now() + Duration::from_secs(10))?;
        self.job.terminate_and_wait(Duration::from_secs(10))?;
        ensure!(
            self.job.member_pids()?.is_empty(),
            "I4 fixture job retained descendants"
        );
        drop(airk_store::service::ServiceLease::acquire(
            &self.installation().control,
        )?);
        self.instance = None;
        self.stopped = true;
        let (job, child) = self.installation().spawn()?;
        let predecessor = std::mem::replace(&mut self.child, child);
        self.job = job;
        self.stopped = false;
        self.wait_ready()?;
        drop(predecessor);
        Ok(status
            .code()
            .context("Windows fixture exit code unavailable")? as u32)
    }

    pub(super) fn restart_retained_installation(&mut self) -> Result<()> {
        ensure!(
            self.stopped,
            "fixture restart requires its exact stopped owner"
        );
        let (job, child) = self.installation().spawn()?;
        self.job = job;
        self.child = child;
        self.stopped = false;
        self.wait_ready()
    }

    pub fn shutdown(mut self) -> Result<()> {
        self.stop_retaining_installation()?;
        let mut fixture = self
            .fixture
            .take()
            .context("I4 fixture ownership unavailable")?;
        fixture.owner.disable_cleanup(false);
        close_fixture(fixture.owner)
    }
}

fn close_fixture(owner: tempfile::TempDir) -> Result<()> {
    let root = owner.path().to_path_buf();
    owner.close()?;
    ensure!(!root.try_exists()?, "I4 fixture remained after cleanup");
    Ok(())
}

#[test]
fn isolated_i4_spawn_failure_cleans_up_unstarted_fixture() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let root = owner.path().to_path_buf();
    let fixture = I4Fixture {
        owner,
        control: root.join("state"),
        pointer: root.join("current.json"),
        airk: root.join("missing-airk.exe"),
        airkctl: root.join("airk.exe"),
        image_hash: Sha256Digest::from_bytes([0; 32]),
        git_owner: None,
        root: root.clone(),
    };
    fs::write(&fixture.airkctl, b"disposable companion")?;
    let error = fixture.start().err().context("missing image started")?;
    assert!(!format!("{error:#}").contains("I4 fixture cleanup after spawn failure"));
    assert!(!root.try_exists()?);
    Ok(())
}

impl Drop for I4Service {
    fn drop(&mut self) {
        if !self.stopped
            && let Some(fixture) = &self.fixture
        {
            // Incomplete runs retain their fixture. Explicit shutdown owns removal
            // after verifying the instance, job exit and released service lease.
            let drain = self.job.terminate_and_wait(Duration::from_secs(10));
            eprintln!(
                "I4 fixture retained at {} after an incomplete run: {drain:?}",
                fixture.root.display()
            );
        }
    }
}
