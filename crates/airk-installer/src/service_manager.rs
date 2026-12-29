// SPDX-License-Identifier: Apache-2.0
//! Explicit per-user OS lifecycle. Inspection never installs or starts a worker.
use airk_host::native_command::{Invocation, MAX_CONFIG, Output, windows_tool};
use airk_host::native_process::windows_argument;
use airk_kernel::Kernel;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

#[cfg(test)]
mod direct_tests;
#[cfg(target_os = "linux")]
#[path = "service_manager_linux.rs"]
mod linux;
mod login_carry;
pub use login_carry::{
    CarriedLogin, forget_login_choice, holds_only_login_choice, login_choice_file,
    login_choice_pending,
};
#[cfg(any(target_os = "macos", test))]
#[path = "service_manager_macos.rs"]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod macos;
#[cfg(all(windows, any(test, feature = "test-support")))]
pub mod task_fixture;

/// An earlier AIRK split-login entry left in place because its executable path
/// could not be confirmed deleted (for example on an unmounted/disconnected
/// volume or unreadable parent folder).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptOrphanLogin {
    pub entry: String,
    pub executable: String,
    pub reason: String,
}

/// Outcome of scanning for leftover `airk-service-<32hex>` split-login entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrphanLoginCleanup {
    pub removed: Vec<String>,
    pub kept: Vec<KeptOrphanLogin>,
}

/// Identity prefix of a split installation's login registration (Phase 7).
const SPLIT_LOGIN_PREFIX: &str = "airk-service-";

/// How a split installation's login registration is named after the prefix.
#[derive(Clone, Copy)]
enum LoginName {
    /// The installation ID, which a replacement keeps.
    Installation,
    /// A digest of the user and state folder, as AIRK before 1.9.202 named it.
    StateFolder,
}

fn execute(invocation: &Invocation) -> Result<Output> {
    #[cfg(all(windows, any(test, feature = "test-support")))]
    if let Some(reply) = task_fixture::reply(invocation) {
        return reply;
    }
    airk_host::native_command::execute(invocation)
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Platform {
    Windows,
    Linux,
    Macos,
}

#[derive(Debug, Serialize)]
pub struct ServicePlan {
    pub id: String,
    pub platform: &'static str,
    pub definition_path: PathBuf,
    pub definition: String,
    pub executable: PathBuf,
    pub arguments: Vec<String>,
    pub scope: &'static str,
}

#[derive(Debug, Serialize)]
pub struct ServiceStatus {
    pub id: String,
    pub platform: &'static str,
    pub definition_path: PathBuf,
    pub installed: bool,
    pub loaded: Option<bool>,
    pub running: Option<bool>,
    pub registered_definition_matches: Option<bool>,
    pub registration_verification_error: Option<String>,
    pub manager_output: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    schema: u32,
    id: String,
    data_root: String,
    definition_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    runtime: Option<RuntimeExecution>,
}

/// Captured immutable image, retained across selection changes for safe removal.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct RuntimeExecution {
    executable: PathBuf,
    arguments: Vec<String>,
    runtime_sha256: String,
    executable_sha256: String,
}

#[derive(Clone)]
pub struct ServiceManager {
    legacy_review: bool,
    platform: Platform,
    id: String,
    principal: String,
    data: String,
    executable: PathBuf,
    args: Vec<String>,
    definition: PathBuf,
    receipt: PathBuf,
}

impl ServiceManager {
    /// Inspect/remove an explicitly selected former root scheduler. Never launch
    /// its command or open its Kernel/index to establish ownership.
    pub(crate) fn for_reviewed_legacy(
        root: &Path,
        data: &Path,
        collection: &str,
        executable: &Path,
    ) -> Result<Self> {
        ensure!(
            root.is_absolute() && data.is_absolute() && executable.is_absolute(),
            "legacy review requires absolute paths"
        );
        airk_store::validate_collection(collection)?;
        let source = absolute_existing_ancestor(root)?;
        let data = absolute_existing_ancestor(data)?;
        let executable = if executable.try_exists()? {
            ensure!(
                fs::metadata(executable)?.is_file(),
                "legacy executable path must name a file"
            );
            executable.canonicalize()?
        } else {
            absolute_existing_ancestor(
                executable
                    .parent()
                    .context("legacy executable parent missing")?,
            )?
            .join(
                executable
                    .file_name()
                    .context("legacy executable filename missing")?,
            )
        };
        ensure!(
            executable
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case(if cfg!(windows) {
                    "airk.exe"
                } else {
                    "airk"
                })),
            "legacy command must name an explicitly reviewed AIRK executable"
        );
        for path in [&source, &data, &executable] {
            ensure!(
                path.to_str().is_some_and(|value| value.len() <= 4096),
                "legacy review path exceeds budget"
            );
        }
        let args = vec![
            "--root".into(),
            source.to_str().context("non-UTF-8 source")?.into(),
            "--data-dir".into(),
            data.to_str().context("non-UTF-8 data")?.into(),
            "--collection".into(),
            collection.into(),
            "schedule".into(),
            "run".into(),
            "--watch".into(),
        ];
        let mut manager = Self::for_command(&data, executable, args, false)?;
        manager.legacy_review = true;
        Ok(manager)
    }
    pub(crate) fn legacy_definition_digest(&self) -> Result<Option<String>> {
        ensure!(self.legacy_review, "legacy review role required");
        if !self.check_owned()? {
            return Ok(None);
        }
        Ok(Some(format!(
            "{:x}",
            Sha256::digest(
                read_config(&self.definition)?.context("owned legacy definition missing")?
            )
        )))
    }
    pub fn for_kernel(kernel: &Kernel) -> Result<Self> {
        let data = absolute_existing_ancestor(kernel.data_dir())?;
        let args = vec![
            "--root".into(),
            kernel
                .root()
                .to_str()
                .context("service root must be UTF-8")?
                .into(),
            "--data-dir".into(),
            data.to_str()
                .context("service data root must be UTF-8")?
                .into(),
            "--collection".into(),
            kernel.collection().into(),
            "schedule".into(),
            "run".into(),
            "--watch".into(),
        ];
        Self::for_command(&data, std::env::current_exe()?.canonicalize()?, args, false)
    }

    /// A separate shared-service identity never overwrites an old root scheduler.
    pub fn for_runtime(root: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let launcher = airk_host::install_files::launcher_path(&root);
        Self::for_command(
            &root,
            launcher,
            vec![
                "__airk_role".into(),
                "setup-interim".into(),
                "runtime".into(),
                "foreground".into(),
                "--install-dir".into(),
                root.to_str().context("install root must be UTF-8")?.into(),
            ],
            true,
        )
    }

    /// Split Phase 7: the login registration of an AIRK Service installation
    /// (`setup_role`; `docs/split/contracts.md` §5.7). It runs the install
    /// record's `airk` as `__airk_role service-login --install-id <id>`. Its
    /// Windows definition and its ownership receipt live in the installation's
    /// owner-only state folder (`<state>/login/`), so no pre-split roster or
    /// receipt names it. The installation ID names the entry, so a replacement
    /// that moves the state folder keeps one name (`login_carry`).
    pub fn for_installation(state: &Path, airk: &Path, install_id: &str) -> Result<Self> {
        Self::split_login(state, airk, install_id, LoginName::Installation)
    }

    fn split_login(state: &Path, airk: &Path, install_id: &str, name: LoginName) -> Result<Self> {
        let _: airk_core::identity::Incarnation = install_id
            .parse()
            .context("invalid installation identity")?;
        let arguments = vec![
            "__airk_role".into(),
            "service-login".into(),
            "--install-id".into(),
            install_id.into(),
        ];
        let mut manager = Self::for_command(state, airk.to_path_buf(), arguments, false)?;
        let name = match name {
            LoginName::Installation => install_id,
            LoginName::StateFolder => manager
                .id
                .strip_prefix("airk-")
                .context("service identity prefix")?,
        };
        manager.id = format!("{SPLIT_LOGIN_PREFIX}{name}");
        let login = Path::new(&manager.data).join("login");
        manager.definition = match manager.platform {
            Platform::Windows => login.join(format!("{}.xml", manager.id)),
            Platform::Linux => manager
                .definition
                .with_file_name(format!("{}.service", manager.id)),
            Platform::Macos => manager
                .definition
                .with_file_name(format!("{}.plist", manager.id)),
        };
        manager.receipt = login.join("login-owner.json");
        Ok(manager)
    }

    /// A split installation's login registration (`for_installation`).
    fn is_split_login(&self) -> bool {
        self.id.starts_with(SPLIT_LOGIN_PREFIX)
    }

    fn for_command(
        data_path: &Path,
        executable: PathBuf,
        args: Vec<String>,
        shared: bool,
    ) -> Result<Self> {
        let platform = if cfg!(windows) {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::Macos
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else {
            bail!("per-user service management is supported on Windows, macOS and Linux");
        };
        #[cfg(all(windows, any(test, feature = "test-support")))]
        let platform = task_fixture::platform().unwrap_or(platform);
        let principal = crate::local_ipc::current_user()?;
        let data = absolute_existing_ancestor(data_path)?;
        let data = data
            .to_str()
            .context("service data root must be UTF-8")?
            .to_owned();
        let prefix = if shared { "airksvc-" } else { "airk-" };
        let id = format!(
            "{prefix}{:x}",
            Sha256::digest(format!("{principal}\0{data}").as_bytes())
        );
        let id = id[..prefix.len() + 32].to_owned();
        let home = airk_host::user_paths::home()?;
        let config = airk_host::user_paths::configuration_base()?;
        #[cfg(all(windows, any(test, feature = "test-support")))]
        let config = task_fixture::configuration().unwrap_or(config);
        ensure!(
            config.is_absolute(),
            "per-user configuration directory must be absolute"
        );
        let definition = match platform {
            Platform::Windows => config.join("services").join(format!("{id}.xml")),
            Platform::Linux => config.join("systemd/user").join(format!("{id}.service")),
            Platform::Macos => home
                .join("Library/LaunchAgents")
                .join(format!("{id}.plist")),
        };
        let receipt = if shared {
            // On-demand startup must not require access to OS login configuration.
            // Only a private install-side receipt opts into manager ownership.
            Path::new(&data).join("startup-owner.json")
        } else {
            config.join("airk/services").join(format!("{id}.json"))
        };
        for argument in args.iter().map(String::as_str).chain([executable
            .to_str()
            .context("service executable must be UTF-8")?])
        {
            ensure!(
                !argument.chars().any(char::is_control),
                "service paths cannot contain control characters"
            );
            ensure!(
                argument.len() <= 32768,
                "service argument exceeds path budget"
            );
        }
        Ok(Self {
            legacy_review: false,
            platform,
            id,
            principal,
            data,
            executable,
            args,
            definition,
            receipt,
        })
    }

    pub fn plan(&self) -> Result<ServicePlan> {
        #[cfg(target_os = "macos")]
        if self.platform == Platform::Macos && self.id.starts_with("airksvc-") {
            return macos::Manager::new(self).plan();
        }
        let (executable, arguments) = self.execution()?;
        self.plan_for_execution(&executable, &arguments)
    }

    fn plan_for_execution(&self, executable: &Path, arguments: &[String]) -> Result<ServicePlan> {
        let executable_text = executable.to_str().context("non-UTF-8 executable")?;
        let definition = match self.platform {
            Platform::Linux => render_systemd_unit(&self.id, executable_text, arguments),
            Platform::Macos => {
                let args = std::iter::once(executable_text)
                    .chain(arguments.iter().map(String::as_str))
                    .map(|arg| format!("<string>{}</string>", xml(arg)))
                    .collect::<String>();
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>{}</string><key>ProgramArguments</key><array>{args}</array><key>RunAtLoad</key><true/><key>KeepAlive</key><true/><key>ThrottleInterval</key><integer>10</integer><key>ProcessType</key><string>Background</string></dict></plist>\n",
                    xml(&self.id)
                )
            }
            Platform::Windows => {
                let arguments = arguments
                    .iter()
                    .map(|arg| windows_argument(arg))
                    .collect::<Vec<_>>()
                    .join(" ");
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\"><RegistrationInfo><Description>AIRK managed per-user scheduler {}</Description></RegistrationInfo><Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{}</UserId></LogonTrigger></Triggers><Principals><Principal id=\"User\"><UserId>{}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals><Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><RestartOnFailure><Interval>PT1M</Interval><Count>3</Count></RestartOnFailure></Settings><Actions Context=\"User\"><Exec><Command>{}</Command><Arguments>{}</Arguments></Exec></Actions></Task>\n",
                    xml(&self.id),
                    xml(&self.principal),
                    xml(&self.principal),
                    xml(&windows_path(executable_text)),
                    xml(&arguments)
                )
            }
        };
        ensure!(
            definition.len() as u64 <= MAX_CONFIG,
            "service definition exceeds 128 KiB"
        );
        Ok(ServicePlan {
            id: self.id.clone(),
            platform: self.platform_name(),
            definition_path: self.definition.clone(),
            definition,
            executable: executable.to_path_buf(),
            arguments: arguments.to_vec(),
            scope: if self.id.starts_with("airksvc-") {
                "current-user shared AIRK service; optional login registration"
            } else {
                "current-user login session; one worker per canonical data root"
            },
        })
    }

    fn is_direct_runtime(&self) -> bool {
        self.id.starts_with("airksvc-") && self.platform != Platform::Macos
    }

    fn runtime_arguments(&self) -> Vec<String> {
        vec![
            "__airk_role".into(),
            "setup-interim".into(),
            "runtime".into(),
            "managed-serve".into(),
            "--install-dir".into(),
            self.data.clone(),
        ]
    }

    /// The command every pre-split installation captured in its schema-2
    /// receipt, before the interim selector (U93) prefixed it. Accepted only
    /// so a predecessor stays inspectable and removable (split setup
    /// retirement); `check_launchable` still requires `runtime_arguments`,
    /// so it is never started.
    fn pre_split_runtime_arguments(&self) -> Vec<String> {
        vec![
            "runtime".into(),
            "managed-serve".into(),
            "--install-dir".into(),
            self.data.clone(),
        ]
    }

    fn validate_runtime_execution(&self, captured: &RuntimeExecution) -> Result<()> {
        ensure!(
            self.is_direct_runtime(),
            "runtime receipt requires a shared native manager"
        );
        for digest in [&captured.runtime_sha256, &captured.executable_sha256] {
            let _: airk_core::identity::Sha256Digest = digest.parse()?;
        }
        let payload = Path::new(&self.data)
            .join("runtimes")
            .join(&captured.runtime_sha256);
        let legacy_image = payload.join(airk_host::install_files::main_name());
        let split_image =
            payload.join(crate::runtime_install::InstallManifest::split_service_path());
        let interim = captured.arguments == self.runtime_arguments();
        // Retained receipts must still be inspectable after their payload is
        // removed. New execution separately verifies the selected inventory.
        ensure!(
            (captured.executable == legacy_image
                && (interim || captured.arguments == self.pre_split_runtime_arguments()))
                || (captured.executable == split_image && interim),
            "captured runtime manager command differs from its installation"
        );
        Ok(())
    }

    fn read_receipt(&self) -> Result<Option<Receipt>> {
        let Some(bytes) = read_config(&self.receipt)? else {
            return Ok(None);
        };
        let receipt: Receipt = serde_json::from_slice(&bytes).context("invalid service receipt")?;
        ensure!(
            receipt.id == self.id && receipt.data_root == self.data,
            "service receipt belongs to another data root"
        );
        match (receipt.schema, &receipt.runtime) {
            (1, None) => (),
            (2, Some(captured)) => self.validate_runtime_execution(captured)?,
            _ => bail!("unsupported service ownership receipt"),
        }
        Ok(Some(receipt))
    }

    fn selected_execution(&self) -> Result<RuntimeExecution> {
        let (_, executable, approval) = crate::runtime_install::selected(Path::new(&self.data))?;
        let captured = RuntimeExecution {
            executable_sha256: airk_host::runtime_pair::digest_file(&executable)?,
            executable,
            arguments: self.runtime_arguments(),
            runtime_sha256: approval.manifest_sha256,
        };
        self.validate_runtime_execution(&captured)?;
        Ok(captured)
    }

    fn execution(&self) -> Result<(PathBuf, Vec<String>)> {
        if !self.is_direct_runtime() {
            return Ok((self.executable.clone(), self.args.clone()));
        }
        if let Some(receipt) = self.read_receipt()? {
            return match receipt.runtime {
                Some(captured) => Ok((captured.executable, captured.arguments)),
                // A predecessor remains inspectable/removable with its exact
                // old command. It is never regenerated as a new installation.
                None => Ok((self.executable.clone(), self.args.clone())),
            };
        }
        let selected = self.selected_execution()?;
        Ok((selected.executable, selected.arguments))
    }

    /// The new same-image entry validates the retained manager, never a launcher.
    pub fn require_direct_entry(&self, executable: &Path, runtime_sha256: &str) -> Result<()> {
        ensure!(
            self.is_direct_runtime() && self.check_owned()?,
            "owned direct manager required"
        );
        let receipt = self
            .read_receipt()?
            .context("direct manager receipt missing")?;
        let captured = receipt
            .runtime
            .context("legacy startup requires reviewed migration")?;
        ensure!(
            captured.runtime_sha256 == runtime_sha256
                && captured.executable.canonicalize()? == executable.canonicalize()?
                && airk_host::runtime_pair::digest_file(executable)? == captured.executable_sha256,
            "direct service differs from captured approved image"
        );
        let status = self.status()?;
        self.require_registered(&status)?;
        ensure!(
            status.running == Some(true),
            "direct service manager is not running"
        );
        Ok(())
    }

    pub fn status(&self) -> Result<ServiceStatus> {
        #[cfg(target_os = "macos")]
        if self.platform == Platform::Macos && self.id.starts_with("airksvc-") {
            return macos::Manager::new(self).status();
        }
        let installed = self.check_owned()?;
        self.require_legacy_domain()?;
        let output = execute(&self.query(installed)?)?;
        let (loaded, running) = self.observed_state(&output);
        let verification = if installed && loaded == Some(true) {
            self.verify_registration(&output)
        } else {
            Ok(None)
        };
        let (registered_definition_matches, registration_verification_error) = match verification {
            Ok(matches) => (matches, None),
            Err(error) => (None, Some(error.to_string().chars().take(512).collect())),
        };
        Ok(ServiceStatus {
            id: self.id.clone(),
            platform: self.platform_name(),
            definition_path: self.definition.clone(),
            installed,
            loaded,
            running,
            registered_definition_matches,
            registration_verification_error,
            manager_output: output.text,
        })
    }

    fn verify_registration(&self, output: &Output) -> Result<Option<bool>> {
        #[cfg(any(target_os = "macos", test))]
        if self.platform == Platform::Macos && self.legacy_review {
            self.verify_legacy_mac_job(&output.text)?;
            return Ok(Some(true));
        }
        if self.platform == Platform::Windows {
            let value: serde_json::Value = serde_json::from_str(&output.text)?;
            return Ok(Some(
                value
                    .get("definition_matches")
                    .and_then(serde_json::Value::as_bool)
                    .context("Task Scheduler did not return a definition comparison")?,
            ));
        }
        #[cfg(target_os = "linux")]
        if self.platform == Platform::Linux {
            return linux::verify(self).map(Some);
        }
        #[cfg(all(windows, any(test, feature = "test-support")))]
        if self.platform == Platform::Linux {
            return task_fixture::verify_unit(self).map(Some);
        }
        bail!("registered configuration inspection is unavailable on this platform")
    }

    /// Explicit user action: register login startup and start immediately.
    pub fn install(&self) -> Result<ServiceStatus> {
        self.install_with(true)
    }

    /// Register login startup without starting now (split setup role: the
    /// service is started separately through its detached role).
    pub fn register(&self) -> Result<ServiceStatus> {
        self.install_with(false)
    }

    fn install_with(&self, start: bool) -> Result<ServiceStatus> {
        #[cfg(target_os = "macos")]
        if self.platform == Platform::Macos && self.id.starts_with("airksvc-") {
            return macos::Manager::new(self).install();
        }
        self.require_registration_adapter()?;
        self.check_launchable()?;
        ensure!(
            !self.check_owned()?,
            "service already installed; use start or uninstall before reinstalling"
        );
        ensure!(
            !self.definition.try_exists()? && !self.receipt.try_exists()?,
            "refusing to replace an existing service definition"
        );
        let status = self.status()?;
        ensure!(
            status.loaded == Some(false),
            "service manager must confirm the service is absent before installation: {}",
            status.manager_output
        );
        let plan = self.plan()?;
        let runtime = if self.is_direct_runtime() {
            let captured = self.selected_execution()?;
            ensure!(
                captured.executable == plan.executable && captured.arguments == plan.arguments,
                "approved service image changed while preparing registration"
            );
            Some(captured)
        } else {
            None
        };
        let definition = self.definition_bytes(&plan.definition);
        write_new(&self.definition, &definition)?;
        let receipt = Receipt {
            schema: if self.is_direct_runtime() { 2 } else { 1 },
            id: self.id.clone(),
            data_root: self.data.clone(),
            definition_sha256: format!("{:x}", Sha256::digest(&definition)),
            runtime,
        };
        if let Err(error) = write_new(&self.receipt, &serde_json::to_vec(&receipt)?) {
            let _ = fs::remove_file(&self.definition);
            return Err(error);
        }
        self.register_and(start)
    }

    pub fn start(&self) -> Result<ServiceStatus> {
        #[cfg(target_os = "macos")]
        if self.platform == Platform::Macos && self.id.starts_with("airksvc-") {
            return macos::Manager::new(self).start();
        }
        self.require_registration_adapter()?;
        self.check_launchable()?;
        ensure!(self.check_owned()?, "service is not installed");
        let status = self.status()?;
        ensure!(
            status.loaded.is_some(),
            "service manager status is unavailable: {}",
            status.manager_output
        );
        if status.loaded == Some(false) {
            return self.register_and(true);
        }
        self.require_registered(&status)?;
        let invocation = match self.platform {
            Platform::Windows => self.schtasks(&["/Run", "/TN", &self.id])?,
            Platform::Linux => self.systemctl(&["start", &self.unit()]),
            Platform::Macos => self.launchctl(&["kickstart", &self.target()]),
        };
        checked(&invocation)?;
        self.status()
    }

    /// Stop this login's process, retaining automatic startup for the next login.
    pub fn stop(&self) -> Result<ServiceStatus> {
        #[cfg(target_os = "macos")]
        if self.platform == Platform::Macos && self.id.starts_with("airksvc-") {
            return macos::Manager::new(self).stop();
        }
        ensure!(self.check_owned()?, "service is not installed");
        let status = self.status()?;
        ensure!(
            status.loaded.is_some(),
            "service manager status is unavailable: {}",
            status.manager_output
        );
        if status.loaded == Some(false) {
            return Ok(status);
        }
        self.require_registered(&status)?;
        if status.running == Some(false) && self.platform != Platform::Macos {
            return Ok(status);
        }
        let invocation = match self.platform {
            Platform::Windows => self.schtasks(&["/End", "/TN", &self.id])?,
            Platform::Linux => self.systemctl(&["stop", &self.unit()]),
            Platform::Macos => self.launchctl(&["bootout", &self.target()]),
        };
        checked(&invocation)?;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let status = self.status()?;
            if status.running == Some(false)
                && (self.platform != Platform::Macos || status.loaded == Some(false))
            {
                return Ok(status);
            }
            ensure!(
                Instant::now() < deadline,
                "service manager has not confirmed the worker stopped"
            );
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// Verify the local definition and the loaded service entry before a caller
    /// stops the installed service. The removal path repeats these checks. What
    /// an interrupted switch staged passes too: the removal takes it back.
    pub fn preflight_uninstall(&self) -> Result<()> {
        let verify = || -> Result<()> {
            if self.holds_staged_switch()? || !self.owned_registration_exists()? {
                return Ok(());
            }
            let status = self.status()?;
            ensure!(
                status.loaded.is_some(),
                "service manager status is unavailable: {}",
                status.manager_output
            );
            if status.loaded == Some(true) {
                self.require_registered(&status)?;
            }
            Ok(())
        };
        verify().with_context(|| format!(
            "sign-in entry {} ({}); restore the original definition or remove the entry in the OS sign-in settings before uninstalling AIRK",
            self.id, self.definition.display()
        ))
    }

    pub fn uninstall(&self) -> Result<ServiceStatus> {
        #[cfg(target_os = "macos")]
        if self.platform == Platform::Macos && self.id.starts_with("airksvc-") {
            return macos::Manager::new(self).uninstall();
        }
        ensure!(self.check_owned()?, "service is not installed");
        self.unregister_owned()?;
        ensure!(
            self.check_owned()?,
            "service ownership changed during uninstall"
        );
        fs::remove_file(&self.definition)?;
        fs::remove_file(&self.receipt)?;
        self.reload_user_manager()?;
        self.status()
    }
    fn unregister_owned(&self) -> Result<()> {
        let status = self.stop()?;
        if status.loaded == Some(true) {
            self.require_registered(&self.status()?)?;
        }
        match self.platform {
            _ if status.loaded == Some(false) => (),
            Platform::Windows => checked(&self.schtasks(&["/Delete", "/TN", &self.id, "/F"])?)?,
            Platform::Linux => checked(&self.systemctl(&["disable", &self.unit()]))?,
            Platform::Macos => (),
        }
        Ok(())
    }
    fn reload_user_manager(&self) -> Result<()> {
        if self.platform == Platform::Linux {
            checked(&self.systemctl(&["daemon-reload"]))?;
        }
        Ok(())
    }
    pub(crate) fn legacy_paths(&self) -> Result<(&Path, &Path)> {
        ensure!(self.legacy_review, "legacy removal role required");
        Ok((&self.definition, &self.receipt))
    }
    pub(crate) fn disable_reviewed_legacy(&self) -> Result<()> {
        ensure!(self.legacy_review, "legacy removal role required");
        self.unregister_owned()
    }
    pub(crate) fn legacy_manager_state(&self) -> Result<(Option<bool>, Option<bool>)> {
        ensure!(self.legacy_review, "legacy removal role required");
        self.require_legacy_domain()?;
        Ok(self.observed_state(&execute(&self.query(false)?)?))
    }

    fn require_legacy_domain(&self) -> Result<()> {
        if self.platform == Platform::Macos && self.legacy_review {
            // Ask about this one label. A whole GUI domain listing exceeds the
            // native command output bound on an ordinary Mac.
            let output = execute(&self.launchctl(&["print", &self.target()]))?;
            ensure!(
                matches!(
                    mac_label(&self.id, output.success, &output.text),
                    MacLabel::Present | MacLabel::Absent
                ),
                "service manager command failed: {}",
                output.text
            );
        }
        Ok(())
    }
    fn observed_state(&self, output: &Output) -> (Option<bool>, Option<bool>) {
        if self.platform == Platform::Macos && self.legacy_review && !output.success {
            return if output
                .text
                .contains(&format!("Could not find service \"{}\"", self.id))
            {
                (Some(false), Some(false))
            } else {
                (None, None)
            };
        }
        parse_status(self.platform, output)
    }
    #[cfg(any(target_os = "macos", test))]
    fn verify_legacy_mac_job(&self, text: &str) -> Result<()> {
        ensure!(
            self.legacy_review && self.platform == Platform::Macos,
            "legacy Mac ownership required"
        );
        ensure!(
            text.lines()
                .next()
                .is_some_and(|line| line.trim() == format!("{} = {{", self.target())),
            "Mac legacy label or user domain differs"
        );
        let executable = self
            .executable
            .to_str()
            .context("non-UTF-8 legacy executable")?;
        let arguments = std::iter::once(executable)
            .chain(self.args.iter().map(String::as_str))
            .collect::<Vec<_>>();
        crate::runtime_install::macos_login::verify_job_scope(
            text,
            &self.executable,
            &self.definition,
            &arguments,
        )
    }
    pub(crate) fn reload_reviewed_legacy(&self) -> Result<()> {
        ensure!(self.legacy_review, "legacy removal role required");
        self.reload_user_manager()
    }

    pub fn owned_registration_exists(&self) -> Result<bool> {
        #[cfg(target_os = "macos")]
        if self.platform == Platform::Macos && self.id.starts_with("airksvc-") {
            return macos::Manager::new(self).owned();
        }
        self.check_owned()
    }

    /// Split login only: remove an orphaned OS login entry with this
    /// installation's derived name before `register`, plus any earlier
    /// `airk-service-<32hex>` split-login entry whose exact command targets
    /// this installation's `airk` image or a provably deleted `airk` image on
    /// a connected, readable drive/parent. A same-named foreign entry is
    /// refused, naming what differed; unrelated or non-matching other entries
    /// are left untouched.
    pub fn replace_orphaned_split_login(&self) -> Result<Option<String>> {
        if !self.is_split_login() || self.platform == Platform::Macos || self.check_owned()? {
            return Ok(None);
        }
        let expected = self
            .executable
            .to_str()
            .context("service executable must be UTF-8")?;
        let refusal = || {
            format!(
                "login_startup_ownership_unproven: OS startup entry {} exists without this installation's ownership records and is not its AIRK login entry; inspect OS startup configuration",
                self.id
            )
        };
        let replaced = match self.platform {
            Platform::Windows => {
                // A leftover local definition is not an orphan of this rule;
                // registration keeps refusing it unchanged.
                if self.definition.try_exists()? {
                    None
                } else {
                    let output = execute(&self.query(false)?)?;
                    match self.observed_state(&output).0 {
                        Some(false) => None,
                        Some(true) => {
                            let old = windows_observed_entry(&output.text)
                                .and_then(|observed| {
                                    orphaned_split_login(
                                        expected,
                                        Some(&self.principal),
                                        &observed,
                                        true,
                                    )
                                })
                                .with_context(refusal)?;
                            checked(&self.schtasks(&["/Delete", "/TN", &self.id, "/F"])?)?;
                            Some(old)
                        }
                        None => bail!("service manager status is unavailable: {}", output.text),
                    }
                }
            }
            Platform::Linux => {
                if let Some(unit) = read_config(&self.definition)? {
                    let units_dir = self
                        .definition
                        .parent()
                        .context("systemd unit has no parent directory")?;
                    let unit_text = String::from_utf8(unit)
                        .context("unit file is not UTF-8")
                        .with_context(refusal)?;
                    let old = systemd_observed_entry(&unit_text)
                        .and_then(|observed| {
                            ensure!(
                                !systemd_drop_in_exists(units_dir, &self.unit()),
                                "unit has a systemd drop-in folder ({}.d)",
                                self.unit()
                            );
                            let id = orphaned_split_login(expected, None, &observed, false)?;
                            let (exec, _) = &observed.exec[0];
                            ensure!(
                                systemd_unit_matches_generated(&self.id, exec, &id, &unit_text),
                                "unit file was modified from the AIRK-generated definition"
                            );
                            Ok(id)
                        })
                        .with_context(refusal)?;
                    checked(&self.systemctl(&["disable", &self.unit()]))?;
                    fs::remove_file(&self.definition)?;
                    self.reload_user_manager()?;
                    Some(old)
                } else {
                    None
                }
            }
            Platform::Macos => None,
        };
        Ok(replaced)
    }

    /// Split login only: scan other `airk-service-<32hex>` entries (distinct
    /// from `self.id`) and remove ONLY those that are provably orphaned AIRK
    /// split-login entries — single exec action, exact `__airk_role
    /// service-login --install-id <32hex>` arguments, and an executable that
    /// either matches `self.executable` or is a provably missing AIRK client
    /// path (`.../bin/airk.exe` on Windows, `.../bin/airk` on Linux) on a
    /// connected, mounted, readable parent. Never removes entries with altered
    /// arguments, extra actions, live executables at other paths, or
    /// unmounted/disconnected/unreadable locations; unverified AIRK split-login
    /// entries on disconnected or unreadable locations are returned in `kept`
    /// so Setup leaves them in place and names them.
    pub fn clean_orphaned_split_logins(&self) -> Result<OrphanLoginCleanup> {
        if !self.is_split_login() || self.platform == Platform::Macos {
            return Ok(OrphanLoginCleanup::default());
        }
        let expected = self
            .executable
            .to_str()
            .context("service executable must be UTF-8")?;
        let mut cleanup = OrphanLoginCleanup::default();
        match self.platform {
            Platform::Windows => {
                let mut invocation = self.query(false)?;
                invocation.env.remove("AIRK_SERVICE_ID");
                invocation
                    .env
                    .insert("AIRK_SERVICE_SCAN".into(), "1".into());
                let output = execute(&invocation)?;
                ensure!(
                    output.success,
                    "service manager scan is unavailable: {}",
                    output.text
                );
                let value: serde_json::Value = serde_json::from_str(&output.text)
                    .context("Task Scheduler scan report is unreadable")?;
                let entries = value
                    .get("entries")
                    .and_then(serde_json::Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                for entry in entries {
                    let Some(id) = entry.get("id").and_then(serde_json::Value::as_str) else {
                        continue;
                    };
                    if id == self.id || !is_split_login_entry_name(id) {
                        continue;
                    }
                    let Ok(observed) = windows_observed_entry(&entry.to_string()) else {
                        continue;
                    };
                    match classify_orphaned_split_login(
                        expected,
                        Some(&self.principal),
                        &observed,
                        true,
                    ) {
                        OrphanLoginDecision::Remove(old_id) => {
                            // Recheck the single task by name immediately before deleting
                            // so principal, trigger SID and command cannot have changed.
                            let mut recheck = self.query(false)?;
                            recheck.env.insert("AIRK_SERVICE_ID".into(), id.to_owned());
                            let recheck_out = execute(&recheck)?;
                            if self.observed_state(&recheck_out).0 != Some(true) {
                                continue;
                            }
                            let Ok(rechecked) = windows_observed_entry(&recheck_out.text) else {
                                continue;
                            };
                            if matches!(
                                classify_orphaned_split_login(
                                    expected,
                                    Some(&self.principal),
                                    &rechecked,
                                    true,
                                ),
                                OrphanLoginDecision::Remove(ref confirmed_id) if confirmed_id == &old_id
                            ) {
                                checked(&self.schtasks(&["/Delete", "/TN", id, "/F"])?)?;
                                cleanup.removed.push(old_id);
                            }
                        }
                        OrphanLoginDecision::KeepUnproven { executable, reason } => {
                            cleanup.kept.push(KeptOrphanLogin {
                                entry: id.to_owned(),
                                executable,
                                reason,
                            });
                        }
                        OrphanLoginDecision::Ignore => {}
                    }
                }
            }
            Platform::Linux => {
                let Some(units_dir) = self.definition.parent() else {
                    return Ok(OrphanLoginCleanup::default());
                };
                let Ok(dir_entries) = fs::read_dir(units_dir) else {
                    return Ok(OrphanLoginCleanup::default());
                };
                let mut changed = false;
                for entry in dir_entries.take(256) {
                    let Ok(entry) = entry else {
                        continue;
                    };
                    let file_name = entry.file_name();
                    let Some(file_name) = file_name.to_str() else {
                        continue;
                    };
                    let Some(id) = file_name.strip_suffix(".service") else {
                        continue;
                    };
                    if id == self.id || !is_split_login_entry_name(id) {
                        continue;
                    }
                    let path = entry.path();
                    let Ok(Some(unit_bytes)) = read_config(&path) else {
                        continue;
                    };
                    let Ok(unit) = String::from_utf8(unit_bytes) else {
                        cleanup.kept.push(KeptOrphanLogin {
                            entry: id.to_owned(),
                            executable: path.display().to_string(),
                            reason: "unit file is not valid UTF-8".into(),
                        });
                        continue;
                    };
                    let Ok(observed) = systemd_observed_entry(&unit) else {
                        cleanup.kept.push(KeptOrphanLogin {
                            entry: id.to_owned(),
                            executable: path.display().to_string(),
                            reason: "unit file was modified from the AIRK-generated definition"
                                .into(),
                        });
                        continue;
                    };
                    match classify_orphaned_split_login(expected, None, &observed, false) {
                        OrphanLoginDecision::Remove(old_id) => {
                            let exec = observed.exec[0].0.clone();
                            if systemd_drop_in_exists(units_dir, file_name) {
                                cleanup.kept.push(KeptOrphanLogin {
                                    entry: id.to_owned(),
                                    executable: exec,
                                    reason: format!(
                                        "unit has a systemd drop-in folder ({file_name}.d)"
                                    ),
                                });
                                continue;
                            }
                            if !systemd_unit_matches_generated(id, &exec, &old_id, &unit) {
                                cleanup.kept.push(KeptOrphanLogin {
                                    entry: id.to_owned(),
                                    executable: exec,
                                    reason:
                                        "unit file was modified from the AIRK-generated definition"
                                            .into(),
                                });
                                continue;
                            }
                            checked(&self.systemctl(&["disable", file_name]))?;
                            fs::remove_file(&path)?;
                            cleanup.removed.push(old_id);
                            changed = true;
                        }
                        OrphanLoginDecision::KeepUnproven { executable, reason } => {
                            cleanup.kept.push(KeptOrphanLogin {
                                entry: id.to_owned(),
                                executable,
                                reason,
                            });
                        }
                        OrphanLoginDecision::Ignore => {
                            // Keep an unmodified live AIRK installation silently; keep and name
                            // any edited unit or unit with a systemd drop-in folder, even when
                            // its executable still exists.
                            let live_id = (observed.other_actions == 0 && observed.exec.len() == 1)
                                .then(|| split_login_install_id(&observed.exec[0].1).ok())
                                .flatten();
                            let has_drop_in = systemd_drop_in_exists(units_dir, file_name);
                            let is_unmodified_other_live_airk = !has_drop_in
                                && live_id.as_deref().is_some_and(|other_id| {
                                    let exec = &observed.exec[0].0;
                                    crate::path_absence::probe_path(Path::new(exec))
                                        == crate::path_absence::PathProbe::Present
                                        && systemd_unit_matches_generated(id, exec, other_id, &unit)
                                });
                            if !is_unmodified_other_live_airk {
                                let reason = if has_drop_in {
                                    format!("unit has a systemd drop-in folder ({file_name}.d)")
                                } else {
                                    "unit file was modified from the AIRK-generated definition"
                                        .into()
                                };
                                cleanup.kept.push(KeptOrphanLogin {
                                    entry: id.to_owned(),
                                    executable: observed
                                        .exec
                                        .first()
                                        .map(|(exec, _)| exec.clone())
                                        .unwrap_or_else(|| path.display().to_string()),
                                    reason,
                                });
                            }
                        }
                    }
                }
                if changed {
                    self.reload_user_manager()?;
                }
            }
            Platform::Macos => {}
        }
        Ok(cleanup)
    }

    fn require_registration_adapter(&self) -> Result<()> {
        ensure!(
            !(self.id.starts_with("airksvc-") && self.platform == Platform::Macos),
            "shared LaunchAgent configuration proof is unavailable; retain on-demand mode until the native adapter is implemented and qualified"
        );
        Ok(())
    }

    /// Establish actual restart ownership before an upgrade can save an intent.
    /// Absent local receipts do not authorize altering an unrelated OS definition.
    pub fn owns_restart(&self) -> Result<bool> {
        #[cfg(target_os = "macos")]
        if self.platform == Platform::Macos && self.id.starts_with("airksvc-") {
            return macos::Manager::new(self).owns_restart();
        }
        if !self.check_owned()? {
            return Ok(false);
        }
        self.require_registration_adapter()?;
        let status = self.status()?;
        ensure!(
            status.loaded.is_some(),
            "startup manager state is unavailable"
        );
        if status.loaded == Some(true) {
            self.require_registered(&status)?;
        }
        Ok(true)
    }

    pub fn require_stopped_for_maintenance(&self) -> Result<()> {
        #[cfg(target_os = "macos")]
        if self.platform == Platform::Macos && self.id.starts_with("airksvc-") {
            return macos::Manager::new(self).require_stopped();
        }
        if !self.check_owned()? {
            return Ok(());
        }
        let status = self.status()?;
        ensure!(
            status.loaded.is_some(),
            "startup manager state is unavailable; stop and inspect it before launcher maintenance"
        );
        if status.loaded == Some(true) {
            self.require_registered(&status)?;
            ensure!(
                status.running == Some(false) && self.platform != Platform::Macos,
                "stop the owned login service before launcher maintenance"
            );
        }
        Ok(())
    }

    fn check_launchable(&self) -> Result<()> {
        ensure!(
            !self.legacy_review,
            "legacy review/removal never starts or executes the old command"
        );
        if self.id.starts_with("airksvc-") {
            let root = Path::new(&self.data);
            let (selected, approval) = crate::runtime_install::startup_selected(root)?;
            let (planned, arguments) = self.execution()?;
            ensure!(
                arguments == self.runtime_arguments()
                    && planned.canonicalize()? == selected.canonicalize()?,
                "startup registration needs reviewed direct-image migration before starting"
            );
            if let Some(receipt) = self.read_receipt()? {
                let captured = receipt
                    .runtime
                    .context("legacy startup requires reviewed migration")?;
                ensure!(
                    captured.runtime_sha256 == approval.manifest_sha256
                        && airk_host::runtime_pair::digest_file(&selected)?
                            == captured.executable_sha256,
                    "startup registration belongs to another approved runtime"
                );
            }
        }
        Ok(())
    }
    fn require_registered(&self, status: &ServiceStatus) -> Result<()> {
        if self.id.starts_with("airksvc-") || self.legacy_review || self.is_split_login() {
            ensure!(
                status.loaded == Some(true) && status.registered_definition_matches == Some(true),
                "registered service definition is different or could not be verified; inspect OS startup configuration before changing it"
            );
        }
        Ok(())
    }
    fn register_and(&self, start: bool) -> Result<ServiceStatus> {
        if self.platform == Platform::Windows {
            checked(
                &self.schtasks(&[
                    "/Create",
                    "/TN",
                    &self.id,
                    "/XML",
                    self.definition
                        .to_str()
                        .context("non-UTF-8 task definition")?,
                ])?,
            )?;
            let status = self.status()?;
            self.require_registered(&status)?;
            if start {
                checked(&self.schtasks(&["/Run", "/TN", &self.id])?)?;
            }
        } else if self.platform == Platform::Linux {
            checked(&self.systemctl(&["daemon-reload"]))?;
            let status = self.status()?;
            self.require_registered(&status)?;
            checked(&self.systemctl(&["enable", &self.unit()]))?;
            let status = self.status()?;
            self.require_registered(&status)?;
            if start {
                checked(&self.systemctl(&["start", &self.unit()]))?;
            }
        } else {
            // bootstrap takes the exact owned file, not a previously loaded label.
            checked(
                &self.launchctl(&[
                    "bootstrap",
                    &self.domain(),
                    self.definition
                        .to_str()
                        .context("non-UTF-8 service definition")?,
                ]),
            )?;
            let status = self.status()?;
            self.require_registered(&status)?;
        }
        self.status()
    }

    fn check_owned(&self) -> Result<bool> {
        let Some(receipt) = self.read_receipt()? else {
            return Ok(false);
        };
        let definition =
            read_config(&self.definition)?.context("installed service definition is missing")?;
        ensure!(
            format!("{:x}", Sha256::digest(&definition)) == receipt.definition_sha256,
            "service definition was modified; refusing to alter it"
        );
        if self.legacy_review || self.is_direct_runtime() || self.is_split_login() {
            ensure!(
                definition == self.definition_bytes(&self.plan()?.definition),
                "legacy definition differs from the reviewed executable, source, data or collection"
            );
        }
        Ok(true)
    }
    fn platform_name(&self) -> &'static str {
        match self.platform {
            Platform::Windows => "windows_task_scheduler",
            Platform::Linux => "systemd_user",
            Platform::Macos => "launchd_user",
        }
    }
    fn definition_bytes(&self, definition: &str) -> Vec<u8> {
        if self.platform == Platform::Windows {
            // schtasks imports UTF-16 XML. The BOM and declaration must agree.
            std::iter::once(0xfeffu16)
                .chain(definition.encode_utf16())
                .flat_map(u16::to_le_bytes)
                .collect()
        } else {
            definition.as_bytes().to_vec()
        }
    }
    fn unit(&self) -> String {
        format!("{}.service", self.id)
    }
    fn domain(&self) -> String {
        format!("gui/{}", self.principal)
    }
    fn target(&self) -> String {
        format!("{}/{}", self.domain(), self.id)
    }
    fn systemctl(&self, args: &[&str]) -> Invocation {
        let mut invocation = Invocation::new("/usr/bin/systemctl", &["--user", "--no-pager"]);
        invocation.args.extend(args.iter().map(|arg| (*arg).into()));
        invocation.env.insert("SYSTEMD_PAGER".into(), String::new());
        #[cfg(target_os = "linux")]
        {
            // Match the authority inspected by the SDK, independent of inherited
            // session-bus overrides from the invoking editor or shell.
            let directory = format!("/run/user/{}", unsafe { libc::geteuid() });
            invocation.env.insert(
                "DBUS_SESSION_BUS_ADDRESS".into(),
                format!("unix:path={directory}/bus"),
            );
            invocation.env.insert("XDG_RUNTIME_DIR".into(), directory);
        }
        invocation
    }
    fn launchctl(&self, args: &[&str]) -> Invocation {
        Invocation::new("/bin/launchctl", args)
    }
    fn schtasks(&self, args: &[&str]) -> Result<Invocation> {
        Ok(Invocation::new(windows_tool("schtasks.exe")?, args))
    }
    fn query(&self, installed: bool) -> Result<Invocation> {
        Ok(match self.platform {
            Platform::Linux => self.systemctl(&[
                "show",
                &self.unit(),
                "--property=LoadState",
                "--property=ActiveState",
                "--property=UnitFileState",
            ]),
            Platform::Macos => self.launchctl(&["print", &self.target()]),
            Platform::Windows => {
                // Task identity is data in the environment, never interpolated into PowerShell code.
                let mut invocation = Invocation::new(
                    windows_tool("WindowsPowerShell/v1.0/powershell.exe")?,
                    &[
                        "-NoLogo",
                        "-NoProfile",
                        "-NonInteractive",
                        "-Command",
                        include_str!("service_manager_windows.ps1"),
                    ],
                );
                invocation
                    .env
                    .insert("AIRK_SERVICE_ID".into(), self.id.clone());
                let expected = if installed {
                    let bytes =
                        read_config(&self.definition)?.context("owned task definition missing")?;
                    ensure!(
                        bytes.starts_with(&[0xff, 0xfe]) && bytes.len() % 2 == 0,
                        "owned task definition is not UTF-16LE"
                    );
                    let text = String::from_utf16(
                        &bytes[2..]
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|bytes| u16::from_le_bytes(*bytes))
                            .collect::<Vec<_>>(),
                    )?;
                    text.into_bytes()
                } else {
                    Vec::new()
                };
                invocation.input = Some(expected);
                invocation
            }
        })
    }
}

fn parse_status(platform: Platform, output: &Output) -> (Option<bool>, Option<bool>) {
    match platform {
        Platform::Windows if output.success => {
            let value: serde_json::Value = serde_json::from_str(&output.text).unwrap_or_default();
            (
                value.get("loaded").and_then(serde_json::Value::as_bool),
                value.get("running").and_then(serde_json::Value::as_bool),
            )
        }
        Platform::Linux if output.success => {
            let values: BTreeMap<_, _> = output
                .text
                .lines()
                .filter_map(|line| line.split_once('='))
                .collect();
            (
                values.get("LoadState").map(|state| *state != "not-found"),
                values
                    .get("ActiveState")
                    .map(|state| matches!(*state, "active" | "activating")),
            )
        }
        Platform::Macos if output.success => (
            Some(true),
            Some(
                output
                    .text
                    .lines()
                    .any(|line| line.trim() == "state = running"),
            ),
        ),
        Platform::Macos
            if output.text.contains("Could not find service")
                || output.text.contains("service not found") =>
        {
            (Some(false), Some(false))
        }
        _ => (None, None),
    }
}

fn absolute_existing_ancestor(path: &Path) -> Result<PathBuf> {
    let mut parent = std::path::absolute(path)?;
    let mut suffix = Vec::new();
    while !parent.try_exists()? {
        suffix.push(
            parent
                .file_name()
                .context("missing existing data ancestor")?
                .to_owned(),
        );
        ensure!(parent.pop(), "missing existing data ancestor");
    }
    ensure!(parent.is_dir(), "data root ancestor must be a directory");
    let mut path = parent.canonicalize()?;
    for component in suffix.into_iter().rev() {
        path.push(component);
    }
    Ok(path)
}
fn config_directory(path: &Path, metadata: &fs::Metadata) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: geteuid takes no pointers and observes this process's user identity.
        let uid = unsafe { libc::geteuid() };
        if metadata.file_type().is_symlink() {
            ensure!(
                metadata.uid() == 0,
                "redirected user startup configuration directory"
            );
            return Ok(()); // Root-owned host aliases are checked again after canonicalization.
        }
        let mode = metadata.permissions().mode();
        ensure!(
            metadata.is_dir()
                && (metadata.uid() == uid || metadata.uid() == 0)
                && (mode & 0o022 == 0 || (metadata.uid() == 0 && mode & 0o1000 != 0)),
            "unsafe startup configuration directory: {}",
            path.display()
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.is_dir() && metadata.file_attributes() & 0x400 == 0,
            "redirected startup configuration directory: {}",
            path.display()
        );
    }
    Ok(())
}

fn config_ancestry(path: &Path, create: bool) -> Result<()> {
    let parent = path
        .parent()
        .context("service configuration has no parent")?;
    ensure!(
        parent.is_absolute(),
        "service configuration requires an absolute parent"
    );
    let ancestors = parent
        .ancestors()
        .filter(|path| !path.as_os_str().is_empty())
        .collect::<Vec<_>>();
    let mut missing = Vec::new();
    for directory in ancestors.iter().rev() {
        match fs::symlink_metadata(directory) {
            Ok(metadata) => config_directory(directory, &metadata)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => missing.push(*directory),
            Err(error) => return Err(error.into()),
        }
    }
    // Resolve trusted host aliases, then check their actual target ancestry too.
    if let Some(existing) = ancestors.iter().find(|directory| directory.exists()) {
        for directory in existing.canonicalize()?.ancestors() {
            config_directory(directory, &fs::symlink_metadata(directory)?)?;
        }
    }
    if create {
        for directory in missing {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                fs::DirBuilder::new().mode(0o700).create(directory)?;
            }
            #[cfg(windows)]
            crate::local_ipc::prepare_root(directory)?;
            config_directory(directory, &fs::symlink_metadata(directory)?)?;
        }
    }
    Ok(())
}

fn read_config(path: &Path) -> Result<Option<Vec<u8>>> {
    config_ancestry(path, false)?;
    let metadata = match fs::symlink_metadata(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    ensure!(
        metadata.is_file() && !metadata.file_type().is_symlink() && metadata.len() <= MAX_CONFIG,
        "invalid, linked or oversized service configuration"
    );
    airk_host::install_files::safe_file(path)?;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_CONFIG + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_CONFIG,
        "service configuration exceeds size limit"
    );
    Ok(Some(bytes))
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    ensure!(
        bytes.len() as u64 <= MAX_CONFIG,
        "service configuration exceeds size limit"
    );
    config_ancestry(path, true)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}
fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
fn systemd_argument(value: &str) -> String {
    format!(
        "\"{}\"",
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
    )
}
fn windows_path(value: &str) -> String {
    value
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .unwrap_or_else(|| value.trim_start_matches(r"\\?\").into())
}
/// What one `launchctl print gui/<uid>/<label>` reply says. launchd names a
/// missing service only inside a domain it found, so the label query also
/// answers whether the GUI domain exists. No caller lists the whole domain,
/// whose output exceeds the native command bound on an ordinary Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MacLabel {
    Present,
    Absent,
    DomainMissing,
    Unknown,
}

pub(crate) fn mac_label(label: &str, success: bool, text: &str) -> MacLabel {
    if success {
        MacLabel::Present
    } else if text.contains(&format!("Could not find service \"{label}\"")) {
        MacLabel::Absent
    } else if text.contains("Could not find domain") {
        MacLabel::DomainMissing
    } else {
        MacLabel::Unknown
    }
}

fn checked(invocation: &Invocation) -> Result<()> {
    let output = execute(invocation)?;
    ensure!(
        output.success,
        "service manager command failed: {}",
        output.text
    );
    Ok(())
}

fn render_systemd_unit(id: &str, executable: &str, arguments: &[String]) -> String {
    let command = std::iter::once(executable)
        .chain(arguments.iter().map(String::as_str))
        .map(systemd_argument)
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "# AIRK managed per-user scheduler {id}\n[Unit]\nDescription=AIRK native indexing scheduler\n\n[Service]\nType=simple\nExecStart=:{command}\nRestart=on-failure\nRestartSec=10\nTimeoutStopSec=30\nNoNewPrivileges=yes\nUMask=0077\n\n[Install]\nWantedBy=default.target\n"
    )
}

fn systemd_unit_matches_generated(
    unit_id: &str,
    executable: &str,
    install_id: &str,
    observed_unit: &str,
) -> bool {
    let args = vec![
        "__airk_role".to_owned(),
        "service-login".to_owned(),
        "--install-id".to_owned(),
        install_id.to_owned(),
    ];
    observed_unit == render_systemd_unit(unit_id, executable, &args)
}

fn systemd_drop_in_exists(units_dir: &Path, unit_file_name: &str) -> bool {
    let drop_in = units_dir.join(format!("{unit_file_name}.d"));
    match fs::symlink_metadata(&drop_in) {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

/// Resolved Windows Task Scheduler principal and logon trigger identities.
#[derive(Debug, Clone, PartialEq, Eq)]
struct WindowsTaskIdentity {
    principal_sids: Vec<String>,
    trigger_sids: Vec<String>,
    other_triggers: usize,
}

/// The commands an existing OS startup entry runs, as the OS reports them.
#[derive(Debug)]
struct ObservedEntry {
    /// Each command action: executable and its argument tokens.
    exec: Vec<(String, Vec<String>)>,
    /// Actions that are not commands (Task Scheduler e-mail/message/COM
    /// handlers; systemd `Exec*` hooks other than `ExecStart`).
    other_actions: usize,
    /// Windows Task Scheduler principal and trigger SIDs, when reported.
    windows_identity: Option<WindowsTaskIdentity>,
}

fn windows_identity_matches(observed: &ObservedEntry, expected_principal: &str) -> Result<()> {
    let identity = observed
        .windows_identity
        .as_ref()
        .context("Task Scheduler did not report principal and trigger identities")?;
    ensure!(
        identity.other_triggers == 0,
        "it has {} non-logon trigger(s)",
        identity.other_triggers
    );
    ensure!(
        !expected_principal.is_empty(),
        "current user SID is unavailable"
    );
    let [principal_sid] = identity.principal_sids.as_slice() else {
        bail!(
            "it has {} principal(s), not exactly one",
            identity.principal_sids.len()
        );
    };
    ensure!(
        principal_sid.eq_ignore_ascii_case(expected_principal),
        "its principal SID `{principal_sid}` does not match installing user `{expected_principal}`"
    );
    let [trigger_sid] = identity.trigger_sids.as_slice() else {
        bail!(
            "it has {} logon trigger(s), not exactly one",
            identity.trigger_sids.len()
        );
    };
    ensure!(
        trigger_sid.eq_ignore_ascii_case(expected_principal),
        "its logon trigger SID `{trigger_sid}` does not match installing user `{expected_principal}`"
    );
    Ok(())
}

fn is_split_login_entry_name(name: &str) -> bool {
    name.strip_prefix(SPLIT_LOGIN_PREFIX).is_some_and(|rest| {
        rest.len() == 32
            && rest
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn split_login_install_id(arguments: &[String]) -> Result<String> {
    match arguments {
        [role, name, flag, id]
            if role == "__airk_role"
                && name == "service-login"
                && flag == "--install-id"
                && id.len() == 32
                && id
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            Ok(id.clone())
        }
        _ => bail!(
            "its arguments {arguments:?} are not `__airk_role service-login --install-id <32 lowercase hex>`"
        ),
    }
}

/// Split login orphan proof: the install id named by an entry that runs this
/// installation's `airk` image as exactly `__airk_role service-login
/// --install-id <id>` (and on Windows, with principal and logon trigger both
/// resolved to the installing user's SID). Any difference is an error naming it.
fn orphaned_split_login(
    expected_executable: &str,
    expected_principal: Option<&str>,
    observed: &ObservedEntry,
    case_insensitive: bool,
) -> Result<String> {
    if let Some(principal) = expected_principal {
        windows_identity_matches(observed, principal)?;
    }
    ensure!(
        observed.other_actions == 0,
        "it has {} non-command action(s)",
        observed.other_actions
    );
    let [(executable, arguments)] = observed.exec.as_slice() else {
        bail!(
            "it has {} command actions, not exactly one",
            observed.exec.len()
        );
    };
    let (found, expected) = (
        comparable_executable(executable),
        comparable_executable(expected_executable),
    );
    ensure!(
        if case_insensitive {
            found.eq_ignore_ascii_case(&expected)
        } else {
            found == expected
        },
        "it runs `{executable}`, not this installation's `{expected_executable}`"
    );
    split_login_install_id(arguments)
}

/// Orphan proof for scanning OTHER `airk-service-<32hex>` entries: accepts
/// either this installation's executable OR an AIRK client executable path
/// (`.../bin/airk.exe` on Windows, `.../bin/airk` on Linux) that is provably
/// missing on a connected, mounted, readable drive/parent. On Windows, both
/// principal and logon trigger must resolve to `expected_principal`. Unmounted
/// or unreadable AIRK split-login entries are returned as `KeepUnproven` so
/// Setup leaves them in place and names them.
enum OrphanLoginDecision {
    Remove(String),
    KeepUnproven { executable: String, reason: String },
    Ignore,
}

fn classify_orphaned_split_login(
    expected_executable: &str,
    expected_principal: Option<&str>,
    observed: &ObservedEntry,
    windows_paths: bool,
) -> OrphanLoginDecision {
    if windows_paths {
        let Some(principal) = expected_principal else {
            return OrphanLoginDecision::Ignore;
        };
        if windows_identity_matches(observed, principal).is_err() {
            return OrphanLoginDecision::Ignore;
        }
    }
    if observed.other_actions != 0 {
        return OrphanLoginDecision::Ignore;
    }
    let [(executable, arguments)] = observed.exec.as_slice() else {
        return OrphanLoginDecision::Ignore;
    };
    let Ok(id) = split_login_install_id(arguments) else {
        return OrphanLoginDecision::Ignore;
    };
    let (found, expected) = (
        comparable_executable(executable),
        comparable_executable(expected_executable),
    );
    let same_image = if windows_paths {
        found.eq_ignore_ascii_case(&expected)
    } else {
        found == expected
    };
    if same_image {
        return OrphanLoginDecision::Remove(id);
    }
    let unquoted = executable
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(executable);
    let candidate = Path::new(unquoted);
    let expected_name = if windows_paths { "airk.exe" } else { "airk" };
    let is_absolute = if windows_paths {
        candidate.is_absolute()
    } else {
        unquoted.starts_with('/') || candidate.is_absolute()
    };
    let airk_layout = is_absolute
        && candidate
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                if windows_paths {
                    name.eq_ignore_ascii_case(expected_name)
                } else {
                    name == expected_name
                }
            })
        && candidate
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                if windows_paths {
                    name.eq_ignore_ascii_case("bin")
                } else {
                    name == "bin"
                }
            });
    if !airk_layout {
        return OrphanLoginDecision::Ignore;
    }
    match crate::path_absence::probe_path(candidate) {
        crate::path_absence::PathProbe::DefinitelyMissing => OrphanLoginDecision::Remove(id),
        crate::path_absence::PathProbe::Present => OrphanLoginDecision::Ignore,
        crate::path_absence::PathProbe::DriveDisconnected { drive } => {
            OrphanLoginDecision::KeepUnproven {
                executable: unquoted.to_owned(),
                reason: format!("volume or drive {drive} is not mounted or connected"),
            }
        }
        crate::path_absence::PathProbe::Unreadable { detail } => {
            OrphanLoginDecision::KeepUnproven {
                executable: unquoted.to_owned(),
                reason: detail,
            }
        }
    }
}

/// An absolute existing path resolves to its canonical, unprefixed form;
/// anything else compares as written.
fn comparable_executable(path: &str) -> String {
    let unquoted = path
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(path);
    let candidate = Path::new(unquoted);
    match candidate.is_absolute().then(|| candidate.canonicalize()) {
        Some(Ok(resolved)) => windows_path(&resolved.to_string_lossy()),
        _ => windows_path(unquoted),
    }
}

fn parse_sid_list(value: &serde_json::Value, key: &str) -> Result<Vec<String>> {
    match value.get(key) {
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .with_context(|| format!("Task Scheduler {key} entry is not text"))
            })
            .collect(),
        Some(serde_json::Value::String(single)) => Ok(vec![single.clone()]),
        _ => bail!("Task Scheduler did not report {key}"),
    }
}

/// The Task Scheduler adapter's report of a loaded task's actions and identities.
fn windows_observed_entry(report: &str) -> Result<ObservedEntry> {
    let value: serde_json::Value =
        serde_json::from_str(report).context("Task Scheduler report is unreadable")?;
    let other_actions = value
        .get("other_actions")
        .and_then(serde_json::Value::as_u64)
        .context("Task Scheduler did not report the task's actions")?;
    let actions = match value.get("exec") {
        Some(serde_json::Value::Array(actions)) => actions.as_slice(),
        Some(action @ serde_json::Value::Object(_)) => std::slice::from_ref(action),
        _ => bail!("Task Scheduler did not report the task's command actions"),
    };
    let exec = actions
        .iter()
        .map(|action| {
            let path = action
                .get("path")
                .and_then(serde_json::Value::as_str)
                .context("Task Scheduler command action has no executable")?;
            let arguments = match action.get("arguments") {
                None | Some(serde_json::Value::Null) => Vec::new(),
                Some(text) => windows_command_arguments(
                    text.as_str()
                        .context("Task Scheduler command arguments are not text")?,
                )?,
            };
            Ok((path.to_owned(), arguments))
        })
        .collect::<Result<Vec<_>>>()?;
    let principal_sids = parse_sid_list(&value, "principal_sids")?;
    let trigger_sids = parse_sid_list(&value, "trigger_sids")?;
    let other_triggers = value
        .get("other_triggers")
        .and_then(serde_json::Value::as_u64)
        .context("Task Scheduler did not report the task's triggers")?;
    Ok(ObservedEntry {
        exec,
        other_actions: usize::try_from(other_actions)?,
        windows_identity: Some(WindowsTaskIdentity {
            principal_sids,
            trigger_sids,
            other_triggers: usize::try_from(other_triggers)?,
        }),
    })
}

/// Task Scheduler argument text as tokens: whitespace-separated, each plain or
/// wholly double-quoted. Escaped or embedded quotes are not an AIRK shape and
/// are refused rather than interpreted.
fn windows_command_arguments(text: &str) -> Result<Vec<String>> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        let Some(first) = chars.next() else {
            return Ok(tokens);
        };
        let mut token = String::new();
        if first == '"' {
            loop {
                match chars.next() {
                    None => bail!("command arguments have an unterminated quote"),
                    Some('"') => break,
                    Some('\\') if chars.peek() == Some(&'"') => {
                        bail!("command arguments contain an escaped quote")
                    }
                    Some(c) => token.push(c),
                }
            }
            ensure!(
                chars.peek().is_none_or(|c| c.is_whitespace()),
                "command arguments contain an embedded quote"
            );
        } else {
            token.push(first);
            while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
                token.push(c);
            }
            ensure!(
                !token.contains('"'),
                "command arguments contain an embedded quote"
            );
        }
        tokens.push(token);
    }
}

/// A systemd user unit's commands. Only `ExecStart=` is a command action;
/// every other `Exec*` key counts as another action.
fn systemd_observed_entry(unit: &str) -> Result<ObservedEntry> {
    let mut exec = Vec::new();
    let mut other_actions = 0;
    for line in unit.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        ensure!(!line.ends_with('\\'), "unit uses line continuations");
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "ExecStart" => exec.push(systemd_command(value.trim())?),
            key if key.starts_with("Exec") => other_actions += 1,
            _ => (),
        }
    }
    Ok(ObservedEntry {
        exec,
        other_actions,
        windows_identity: None,
    })
}

/// One `ExecStart=` value: optional `:` (no environment expansion), then
/// plain or double-quoted words with `\\`, `\"` and `%%` escapes. Other
/// prefixes, specifiers or escapes are not an AIRK shape and are refused.
fn systemd_command(value: &str) -> Result<(String, Vec<String>)> {
    let (literal, command) = match value.strip_prefix(':') {
        Some(rest) => (true, rest),
        None => (false, value),
    };
    ensure!(
        !command.starts_with(['-', '@', '+', '!', '|', ':']),
        "ExecStart uses an execution prefix"
    );
    ensure!(
        literal || !command.contains('$'),
        "ExecStart expands environment variables"
    );
    let mut words = Vec::new();
    let mut chars = command.chars().peekable();
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        let Some(first) = chars.next() else {
            break;
        };
        let mut word = String::new();
        let quoted = first == '"';
        let mut next = if quoted { chars.next() } else { Some(first) };
        loop {
            match next {
                None if quoted => bail!("ExecStart has an unterminated quote"),
                None => break,
                Some('"') if quoted => {
                    ensure!(
                        chars.peek().is_none_or(|c| c.is_whitespace()),
                        "ExecStart has an embedded quote"
                    );
                    break;
                }
                Some(c) if !quoted && c.is_whitespace() => break,
                Some('\\') => match chars.next() {
                    Some(c @ ('\\' | '"')) => word.push(c),
                    _ => bail!("ExecStart uses an unsupported escape"),
                },
                Some('%') => {
                    ensure!(chars.next() == Some('%'), "ExecStart uses a unit specifier");
                    word.push('%');
                }
                Some('"' | '\'') if !quoted => bail!("ExecStart has an embedded quote"),
                Some(c) => word.push(c),
            }
            next = chars.next();
        }
        words.push(word);
    }
    let mut words = words.into_iter();
    let executable = words.next().context("ExecStart is empty")?;
    Ok((executable, words.collect()))
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn verify_macos_login_intent(
    root: &Path,
    identity: &str,
    channel: crate::runtime_install::RuntimeChannel,
) -> Result<()> {
    macos::verify_intent(root, identity, channel)
}
/// The same bounded native command adapter also checks the paired helper's role/version.
pub fn check_executable_identity(program: &Path, expected: &str) -> Result<()> {
    let output = execute(&Invocation::new(program, &["--version"]))?;
    ensure!(
        output.success && output.text.trim() == expected,
        "paired executable identity mismatch"
    );
    Ok(())
}

/// Read-only launchd evidence for a cross-version removal. Submitted reports
/// the OS representation, which cannot authorize an older bundle's mutation.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacRemovalJob {
    Absent,
    Placed,
    Submitted,
}

#[cfg(target_os = "macos")]
pub fn macos_removal_job(bundle: &Path, channel: &str) -> Result<MacRemovalJob> {
    let (present, text) = observe_macos_i4_job(channel)?;
    classify_macos_removal_job(bundle, channel, present, &text)
}

#[cfg(target_os = "macos")]
fn observe_macos_i4_job(channel: &str) -> Result<(bool, String)> {
    ensure!(
        matches!(channel, "stable" | "preview"),
        "invalid Mac login channel"
    );
    let target = format!(
        "gui/{}/io.iokaio.airk.service.{channel}",
        crate::local_ipc::current_user()?
    );
    airk_host::native_command::execute_native_observation(
        Path::new("/bin/launchctl"),
        &["print", &target],
    )
}

#[cfg(any(target_os = "macos", test))]
pub fn classify_macos_removal_job(
    bundle: &Path,
    channel: &str,
    present: bool,
    text: &str,
) -> Result<MacRemovalJob> {
    ensure!(
        matches!(channel, "stable" | "preview"),
        "invalid Mac login channel"
    );
    if !present {
        require_macos_i4_job_absent(text, channel)?;
        return Ok(MacRemovalJob::Absent);
    }
    let bundle_text = bundle
        .to_str()
        .context("Mac bundle path is not UTF-8")?
        .trim_end_matches('/');
    let main = PathBuf::from(format!("{bundle_text}/Contents/MacOS/airksvc"));
    // Recognize the Submitted description solely to report it. No observed
    // Submitted job is used to authorize this legacy bundle to mutate it.
    let mut submitted = false;
    verify_split_mac_job(text, &main, bundle, channel, |_| {
        submitted = true;
        Ok(true)
    })?;
    Ok(if submitted {
        MacRemovalJob::Submitted
    } else {
        MacRemovalJob::Placed
    })
}

#[cfg(any(target_os = "macos", test))]
fn require_macos_i4_job_absent(text: &str, channel: &str) -> Result<()> {
    let expected = format!(r#"Could not find service "io.iokaio.airk.service.{channel}""#);
    ensure!(
        text.lines().any(|line| {
            line.trim() == expected
                || line
                    .trim()
                    .strip_prefix(&expected)
                    .is_some_and(|rest| rest.starts_with(" in domain "))
        }),
        "login_startup_ownership_unproven: launchd absence unverified"
    );
    Ok(())
}

/// Actual SMAppService state; API success does not imply approved registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacLoginState {
    NotRegistered,
    Enabled,
    RequiresApproval,
    NotFound,
}

/// I4 adapter to the same native bridge used by managed legacy bundles.
/// The caller verifies strict I4, exact executing bundle/C10 and mutation fence.
pub fn macos_i4_login(bundle: &Path, channel: &str, action: &str) -> Result<MacLoginState> {
    i4_login(bundle, channel, action, None)
}

/// The read-only `status` of [`macos_i4_login`] for a private test bundle. The
/// supplied reply stands for launchd's, so this account's own AIRK job has no
/// part in it. The signed-bundle bridge still runs.
#[cfg(all(target_os = "macos", feature = "test-support"))]
pub fn macos_i4_login_status_with(
    bundle: &Path,
    channel: &str,
    present: bool,
    text: &str,
) -> Result<MacLoginState> {
    i4_login(bundle, channel, "status", Some((present, text)))
}

/// `reply` replaces the launchd query, in tests only.
fn i4_login(
    bundle: &Path,
    channel: &str,
    action: &str,
    reply: Option<(bool, &str)>,
) -> Result<MacLoginState> {
    ensure!(
        matches!(channel, "stable" | "preview"),
        "invalid Mac login channel"
    );
    let operation = match action {
        "status" => 0,
        "register" => 1,
        "unregister" => 2,
        _ => bail!("invalid Mac login action"),
    };
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (bundle, operation, reply);
        bail!("Mac login requires macOS 13 or later")
    }
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        unsafe extern "C" {
            fn airk_macos_login(
                action: i32,
                split: i32,
                plist: *const std::ffi::c_char,
                bundle: *const std::ffi::c_char,
                observed: *mut i32,
                error: *mut i64,
            ) -> i32;
        }
        let main = bundle.join("Contents/MacOS/airksvc");
        let plist = CString::new(format!("io.iokaio.airk.service.{channel}.plist"))?;
        let native_bundle = CString::new(bundle.to_str().context("non-UTF-8 Mac bundle")?)?;
        let registration = |operation| {
            let mut observed = -1;
            let mut error = 0;
            // SAFETY: live terminated inputs and exact initialized native outputs.
            let result = unsafe {
                airk_macos_login(
                    operation,
                    1,
                    plist.as_ptr(),
                    native_bundle.as_ptr(),
                    &mut observed,
                    &mut error,
                )
            };
            match result {
                0 => {}
                -1 => bail!("login_startup_unsupported: macOS 13 or later required"),
                -2 => bail!("login_startup_identity_mismatch: exact signed bundle/plist required"),
                -5 => bail!(
                    "login_startup_consent_required: approve AIRK in System Settings Login Items"
                ),
                _ => bail!(
                    "login_startup_failed: SMAppService returned {result}, native error {error}"
                ),
            }
            Ok(match observed {
                0 => MacLoginState::NotRegistered,
                1 => MacLoginState::Enabled,
                2 => MacLoginState::RequiresApproval,
                3 => MacLoginState::NotFound,
                _ => bail!("unknown SMAppService state"),
            })
        };
        let observe = || -> Result<bool> {
            let (present, text) = match reply {
                Some((present, text)) => (present, text.to_owned()),
                None => observe_macos_i4_job(channel)?,
            };
            if present {
                verify_split_mac_job(&text, &main, bundle, channel, |pid| {
                    if let Some(pid) = pid {
                        let main = main.canonicalize()?;
                        return Ok(airk_process::unix_peer::UnixPeer::open(pid).is_ok_and(
                            |peer| peer.image_path() == main && peer.image_is_current(),
                        ));
                    }
                    // The native bridge proves the calling bundle, image and plist
                    // before reading the exact SMAppService registration.
                    Ok(registration(0)? == MacLoginState::Enabled)
                })?;
            } else {
                require_macos_i4_job_absent(&text, channel)?;
            }
            Ok(present)
        };
        reconcile_split_mac_registration(operation, observe, registration)
    }
}

#[cfg(any(target_os = "macos", test))]
fn reconcile_split_mac_registration(
    operation: i32,
    observe: impl Fn() -> Result<bool>,
    registration: impl Fn(i32) -> Result<MacLoginState>,
) -> Result<MacLoginState> {
    let present = observe()?;
    if operation == 2 && !present {
        let state = registration(0)?;
        if matches!(
            state,
            MacLoginState::NotRegistered | MacLoginState::NotFound
        ) && !observe()?
        {
            return Ok(state);
        }
    }
    let state = registration(operation)?;
    let present = observe()?;
    ensure!(
        state != MacLoginState::NotRegistered || !present,
        "login_startup_ownership_unproven: launchd job remains after unregister"
    );
    Ok(state)
}

#[cfg(any(target_os = "macos", test))]
fn verify_split_mac_job(
    text: &str,
    main: &Path,
    bundle: &Path,
    channel: &str,
    witness: impl FnOnce(Option<u32>) -> Result<bool>,
) -> Result<()> {
    ensure!(
        matches!(channel, "stable" | "preview"),
        "invalid Mac channel"
    );
    // This verifies a macOS observation, including in tests on other hosts.
    // Build its POSIX path without importing the test host's separator rules.
    let bundle = bundle.to_str().context("Mac bundle path is not UTF-8")?;
    let bundle = bundle.trim_end_matches('/');
    ensure!(
        main == Path::new(&format!("{bundle}/Contents/MacOS/airksvc")),
        "login_startup_ownership_unproven: expected the current service image"
    );
    let plist = PathBuf::from(format!(
        "{bundle}/Contents/Library/LaunchAgents/io.iokaio.airk.service.{channel}.plist"
    ));
    crate::runtime_install::macos_login::verify_job_scope_with_registration(
        text,
        main,
        &plist,
        &["airksvc", "__airk_role", "service-login-current"],
        witness,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_host::native_command::execute_with_timeout;
    #[cfg(target_os = "linux")]
    use std::process::{Command, Stdio};
    #[cfg(windows)]
    #[test]
    #[ignore = "requires explicit owned native Task Scheduler qualification"]
    fn reviewed_legacy_task_removal_preserves_sources_and_replays_receipt() -> Result<()> {
        use crate::legacy_startup::{Target, remove_target, review_target};
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().canonicalize()?;
        let source = root.join("source");
        let data = root.join("old-data");
        let control = root.join("control");
        for path in [&source, &data, &control] {
            fs::create_dir(path)?;
        }
        fs::write(source.join("original.txt"), b"original source")?;
        fs::write(data.join("settings.json"), b"saved settings")?;
        fs::write(data.join("index.dat"), b"retained old index")?;
        let executable = root.join("airk.exe");
        fs::write(&executable, b"deliberately invalid executable; never run")?;
        let target = Target {
            root: source.clone(),
            data_dir: data.clone(),
            collection: "owned-legacy-fixture".into(),
            executable,
        };
        airk_store::service::registry::ServiceRegistry::open(
            &control,
            airk_core::identity::Incarnation::from_bytes([61; 16]),
        )?;
        let manager = ServiceManager::for_reviewed_legacy(
            &target.root,
            &target.data_dir,
            &target.collection,
            &target.executable,
        )?;
        ensure!(
            manager.status()?.loaded == Some(false),
            "fixture task already exists"
        );
        let plan = manager.plan()?;
        let definition = manager.definition_bytes(&plan.definition);
        write_new(&manager.definition, &definition)?;
        let receipt = Receipt {
            schema: 1,
            id: manager.id.clone(),
            data_root: manager.data.clone(),
            definition_sha256: format!("{:x}", Sha256::digest(&definition)),
            runtime: None,
        };
        write_new(&manager.receipt, &serde_json::to_vec(&receipt)?)?;
        struct Cleanup(ServiceManager);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                if let Err(error) = self.0.uninstall()
                    && self.0.definition.exists()
                {
                    eprintln!("owned legacy fixture cleanup failed: {error:#}");
                }
            }
        }
        let cleanup = Cleanup(manager);
        let manager = &cleanup.0;
        checked(&manager.schtasks(&[
            "/Create",
            "/TN",
            &manager.id,
            "/XML",
            manager.definition.to_str().context("fixture task path")?,
        ])?)?;
        let status = manager.status()?;
        assert_eq!(status.running, Some(false));
        assert_eq!(status.registered_definition_matches, Some(true));
        let review = serde_json::to_value(review_target(&control, &target)?)?;
        let approval = serde_json::from_value(review["approval"].clone())?;
        let result = remove_target(&control, &target, approval)?;
        assert_eq!(result["startup_removed"], true);
        assert_eq!(manager.status()?.loaded, Some(false));
        assert!(!manager.definition.exists() && !manager.receipt.exists());
        assert_eq!(remove_target(&control, &target, approval)?, result);
        assert_eq!(fs::read(source.join("original.txt"))?, b"original source");
        assert_eq!(fs::read(data.join("settings.json"))?, b"saved settings");
        assert_eq!(fs::read(data.join("index.dat"))?, b"retained old index");
        Ok(())
    }
    #[test]
    fn manager_command_fixture() -> Result<()> {
        let Ok(mode) = std::env::var("AIRK_MANAGER_COMMAND_FIXTURE") else {
            return Ok(());
        };
        match mode.as_str() {
            "blocked-input" => thread::sleep(Duration::from_secs(60)),
            #[cfg(target_os = "linux")]
            "leave-descendant" => {
                let descendant = Command::new(std::env::current_exe()?)
                    .args([
                        "--exact",
                        "service_manager::tests::manager_command_fixture",
                        "--nocapture",
                    ])
                    .env("AIRK_MANAGER_COMMAND_FIXTURE", "blocked-input")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()?;
                fs::write(
                    std::env::var_os("AIRK_MANAGER_TEST_PID").unwrap(),
                    descendant.id().to_string(),
                )?;
                let release = std::env::var_os("AIRK_MANAGER_TEST_RELEASE").unwrap();
                let until = Instant::now() + Duration::from_secs(10);
                while !Path::new(&release).exists() {
                    ensure!(Instant::now() < until, "fixture release expired");
                    thread::sleep(Duration::from_millis(5));
                }
                // Test owner must prove this child's death despite closed pipes.
            }
            "oversized-output" => std::io::stdout().write_all(&vec![b'x'; 70 * 1024])?,
            "echo" => {
                let mut bytes = Vec::new();
                std::io::stdin().read_to_end(&mut bytes)?;
                ensure!(bytes == b"owned fixture input", "fixture input changed");
                std::io::stdout().write_all(b"owned fixture output")?;
            }
            _ => bail!("unknown command fixture"),
        }
        Ok(())
    }

    fn command_fixture(mode: &str) -> Result<Invocation> {
        let mut invocation = Invocation::new(
            std::env::current_exe()?,
            &[
                "--exact",
                "service_manager::tests::manager_command_fixture",
                "--nocapture",
            ],
        );
        invocation
            .env
            .insert("AIRK_MANAGER_COMMAND_FIXTURE".into(), mode.into());
        Ok(invocation)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn manager_command_completion_drains_descendants_with_closed_pipes() -> Result<()> {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        let directory = airk_host::test_support::tempdir()?;
        let pid_path = directory.path().join("pid");
        let release = directory.path().join("release");
        let mut invocation = command_fixture("leave-descendant")?;
        invocation.env.insert(
            "AIRK_MANAGER_TEST_PID".into(),
            pid_path.display().to_string(),
        );
        invocation.env.insert(
            "AIRK_MANAGER_TEST_RELEASE".into(),
            release.display().to_string(),
        );
        let execution =
            thread::spawn(move || execute_with_timeout(&invocation, Duration::from_secs(10)));
        let until = Instant::now() + Duration::from_secs(5);
        let pid = loop {
            if let Ok(text) = fs::read_to_string(&pid_path)
                && let Ok(pid) = text.parse::<libc::pid_t>()
            {
                break pid;
            }
            ensure!(Instant::now() < until, "fixture did not create descendant");
            thread::sleep(Duration::from_millis(5));
        };
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
        ensure!(fd >= 0, "native descendant handle unavailable");
        let handle = unsafe { OwnedFd::from_raw_fd(fd as i32) };
        let mut observation = libc::pollfd {
            fd: handle.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        assert_eq!(unsafe { libc::poll(&mut observation, 1, 0) }, 0);
        fs::write(release, b"release")?;
        assert!(execution.join().unwrap()?.success);
        assert_eq!(unsafe { libc::poll(&mut observation, 1, 0) }, 1);
        assert_ne!(observation.revents & libc::POLLIN, 0);
        Ok(())
    }

    #[test]
    fn manager_command_deadline_covers_blocked_stdin_and_output_is_not_silently_truncated()
    -> Result<()> {
        fn diagnostic(stage: &str) {
            if std::env::var_os("AIRK_PROCESS_DIAGNOSTICS").is_some() {
                eprintln!("airk-manager fixture: {stage}");
            }
        }
        let mut blocked = command_fixture("blocked-input")?;
        blocked.input = Some(vec![b'x'; MAX_CONFIG as usize]);
        diagnostic("blocked-input command started");
        let began = Instant::now();
        assert!(execute_with_timeout(&blocked, Duration::from_millis(250)).is_err());
        diagnostic("blocked-input command returned");
        assert!(began.elapsed() < Duration::from_secs(5));
        diagnostic("oversized-output command started");
        assert!(
            execute_with_timeout(
                &command_fixture("oversized-output")?,
                Duration::from_secs(5)
            )
            .is_err()
        );
        diagnostic("oversized-output command returned");
        let mut echo = command_fixture("echo")?;
        echo.input = Some(b"owned fixture input".to_vec());
        diagnostic("echo command started");
        let output = execute_with_timeout(&echo, Duration::from_secs(5))?;
        diagnostic("echo command returned");
        assert!(output.success && output.text.contains("owned fixture output"));
        Ok(())
    }

    #[test]
    fn startup_configuration_preserves_aliases_and_creates_only_private_missing_parents()
    -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().canonicalize()?;
        let path = root.join("new/configuration/fixture.conf");
        write_new(&path, b"Owned configuration fixture.")?;
        assert_eq!(
            read_config(&path)?.unwrap(),
            b"Owned configuration fixture."
        );
        let alias = root.join("alias.conf");
        fs::hard_link(&path, &alias)?;
        assert!(read_config(&alias).is_err());
        assert!(write_new(&alias, b"Do not replace.").is_err());
        assert_eq!(fs::read(&path)?, b"Owned configuration fixture.");
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            assert_eq!(
                fs::metadata(path.parent().unwrap())?.permissions().mode() & 0o777,
                0o700
            );
            let existing = root.join("existing-user-units");
            fs::create_dir(&existing)?;
            fs::set_permissions(&existing, fs::Permissions::from_mode(0o755))?;
            write_new(
                &existing.join("unit.service"),
                b"Owned existing-directory fixture.",
            )?;
            assert_eq!(fs::metadata(&existing)?.permissions().mode() & 0o777, 0o755);
            // Ordinary users cannot redirect startup writes into another source.
            if unsafe { libc::geteuid() } != 0 {
                let redirected = root.join("redirected");
                symlink(&existing, &redirected)?;
                assert!(write_new(&redirected.join("nested/new.service"), b"Refused.").is_err());
                assert!(!existing.join("nested").exists());
            }
            fs::set_permissions(&existing, fs::Permissions::from_mode(0o777))?;
            assert!(write_new(&existing.join("refused.service"), b"Refused.").is_err());
            assert!(!existing.join("refused.service").exists());
        }
        Ok(())
    }

    #[test]
    fn shared_on_demand_ownership_is_read_from_the_private_installation() -> Result<()> {
        let root = airk_host::test_support::tempdir()?;
        let mut service = ServiceManager::for_runtime(root.path())?;
        assert_eq!(
            service.receipt,
            root.path().canonicalize()?.join("startup-owner.json")
        );
        // An absent install-side opt-in must not inspect unavailable OS config.
        service.definition = root.path().join("unavailable/definition");
        fs::write(
            root.path().join("unavailable"),
            b"Not an accessible directory.",
        )?;
        assert!(!service.owns_restart()?);
        Ok(())
    }
    #[test]
    fn mac_label_query_answers_domain_and_job_without_a_domain_listing() {
        let label = "io.iokaio.airk.service.stable";
        // Replies recorded on macOS 26.5 for a present label, a missing label
        // and a missing GUI domain.
        assert_eq!(
            mac_label(
                label,
                true,
                "gui/501/io.iokaio.airk.service.stable = {\n}\n"
            ),
            MacLabel::Present
        );
        assert_eq!(
            mac_label(
                label,
                false,
                "Bad request.\nCould not find service \"io.iokaio.airk.service.stable\" in domain for user gui: 501\n"
            ),
            MacLabel::Absent
        );
        assert_eq!(
            mac_label(
                label,
                false,
                "Bad request.\nCould not find domain for user gui: 99999\n"
            ),
            MacLabel::DomainMissing
        );
        // An oversized or otherwise failed command never becomes an absence.
        assert_eq!(
            mac_label(label, false, "manager output exceeds 64 KiB"),
            MacLabel::Unknown
        );
    }

    #[test]
    fn legacy_mac_job_requires_exact_user_label_origin_program_and_all_arguments() -> Result<()> {
        let root = airk_host::test_support::tempdir()?;
        let mut service = fixture(Platform::Macos, root.path());
        service.legacy_review = true;
        service.args = vec![
            "--root".into(),
            "/fixture source/é".into(),
            "--data-dir".into(),
            "/fixture data".into(),
            "--collection".into(),
            "example".into(),
            "schedule".into(),
            "run".into(),
            "--watch".into(),
        ];
        let argv = std::iter::once(service.executable.to_str().unwrap())
            .chain(service.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join("\n\t\t");
        let text = format!(
            "{} = {{\n\tpath = {}\n\tprogram = {}\n\targuments = {{\n\t\t{argv}\n\t}}\n\tstate = running\n}}\n",
            service.target(),
            service.definition.display(),
            service.executable.display()
        );
        let observed = Output {
            success: true,
            text: text.clone(),
        };
        assert_eq!(service.verify_registration(&observed)?, Some(true));
        assert_eq!(service.observed_state(&observed), (Some(true), Some(true)));
        for changed in [
            text.replace("gui/1000/", "gui/1001/"),
            text.replace("airk-fixture =", "foreign-fixture ="),
            text.replace(
                &format!("path = {}", service.definition.display()),
                "path = /foreign.plist",
            ),
            text.replace("program = /fixture", "program = /foreign"),
            text.replace("\t\t--watch", "\t\t--foreign"),
            text.replace(
                "\tstate = running",
                "\tprogram = /duplicate\n\tstate = running",
            ),
            text.replace("\targuments = {", "\tignored = {\n\targuments = {") + "}\n",
            "x".repeat(65_537),
        ] {
            assert!(service.verify_legacy_mac_job(&changed).is_err());
        }
        for (message, expected) in [
            (
                "Could not find service \"airk-fixture\" in domain",
                (Some(false), Some(false)),
            ),
            ("Could not find service \"foreign\" in domain", (None, None)),
            ("Could not find domain for user", (None, None)),
        ] {
            assert_eq!(
                service.observed_state(&Output {
                    success: false,
                    text: message.into()
                }),
                expected
            );
        }
        service.legacy_review = false;
        assert!(service.verify_legacy_mac_job(&text).is_err());
        Ok(())
    }
    #[test]
    fn unavailable_shared_launchagent_proof_refuses_registration_before_any_write() -> Result<()> {
        let root = airk_host::test_support::tempdir()?;
        let mut service = fixture(Platform::Macos, root.path());
        service.id = "airksvc-native-proof-fixture".into();
        assert!(!service.owns_restart()?);
        assert!(service.install().is_err());
        assert!(!service.definition.exists() && !service.receipt.exists());
        Ok(())
    }
    pub(super) fn fixture(platform: Platform, root: &Path) -> ServiceManager {
        ServiceManager {
            legacy_review: false,
            platform,
            id: "airk-fixture".into(),
            principal: "1000".into(),
            data: root.to_string_lossy().into(),
            executable: PathBuf::from("/fixture path/$bin%/airk"),
            args: vec![
                "--root".into(),
                "/fixture & \"quoted\"/$name%/".into(),
                "schedule".into(),
                "run".into(),
                "--watch".into(),
            ],
            definition: root.join("fixture.conf"),
            receipt: root.join("receipt.json"),
        }
    }

    #[test]
    fn reviewed_legacy_role_refuses_launch_and_requires_exact_saved_and_os_configuration()
    -> Result<()> {
        let root = airk_host::test_support::tempdir()?;
        let mut service = fixture(Platform::Linux, root.path());
        service.legacy_review = true;
        assert!(service.install().is_err());
        assert!(service.start().is_err());
        assert!(!service.definition.exists() && !service.receipt.exists());
        let definition = service.definition_bytes(&service.plan()?.definition);
        write_new(&service.definition, &definition)?;
        let mut receipt = Receipt {
            schema: 1,
            id: service.id.clone(),
            data_root: service.data.clone(),
            definition_sha256: format!("{:x}", Sha256::digest(&definition)),
            runtime: None,
        };
        write_new(&service.receipt, &serde_json::to_vec(&receipt)?)?;
        assert!(service.legacy_definition_digest()?.is_some());
        let mut status = ServiceStatus {
            id: service.id.clone(),
            platform: "systemd_user",
            definition_path: service.definition.clone(),
            installed: true,
            loaded: Some(true),
            running: Some(false),
            registered_definition_matches: None,
            registration_verification_error: None,
            manager_output: String::new(),
        };
        assert!(service.require_registered(&status).is_err());
        status.registered_definition_matches = Some(true);
        service.require_registered(&status)?;
        let foreign = b"foreign source or collection definition";
        fs::write(&service.definition, foreign)?;
        receipt.definition_sha256 = format!("{:x}", Sha256::digest(foreign));
        fs::write(&service.receipt, serde_json::to_vec(&receipt)?)?;
        assert!(service.legacy_definition_digest().is_err());
        assert_eq!(fs::read(&service.definition)?, foreign);
        Ok(())
    }
    #[test]
    fn service_rendering_escapes_all_platform_arguments_without_shells() -> Result<()> {
        let root = airk_host::test_support::tempdir()?;
        let linux = fixture(Platform::Linux, root.path()).plan()?;
        assert!(
            linux
                .definition
                .contains("ExecStart=:\"/fixture path/$bin%%/airk\"")
        );
        assert!(linux.definition.contains("\\\"quoted\\\"/$name%%/"));
        let mac = fixture(Platform::Macos, root.path()).plan()?;
        assert!(mac.definition.contains("&amp; &quot;quoted&quot;"));
        assert!(mac.definition.contains("<key>ProgramArguments</key>"));
        let windows_service = fixture(Platform::Windows, root.path());
        let windows = windows_service.plan()?;
        let bytes = windows_service.definition_bytes(&windows.definition);
        assert_eq!(&bytes[..2], &[0xff, 0xfe]);
        let decoded = String::from_utf16(
            &bytes[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
                .collect::<Vec<_>>(),
        )?;
        assert_eq!(decoded, windows.definition);
        assert!(decoded.starts_with("<?xml version=\"1.0\" encoding=\"UTF-16\"?>"));
        assert!(
            windows
                .definition
                .contains("<LogonType>InteractiveToken</LogonType>")
        );
        assert!(
            windows
                .definition
                .contains("<RunLevel>LeastPrivilege</RunLevel>")
        );
        assert_eq!(windows_argument("trailing\\"), "\"trailing\\\\\"");
        assert_eq!(windows_argument("a\\\"b"), "\"a\\\\\\\"b\"");
        assert!(
            !root.path().join("fixture.conf").exists(),
            "plan is read only"
        );
        Ok(())
    }
    #[test]
    fn service_receipt_refuses_modified_or_foreign_configuration() -> Result<()> {
        let root = airk_host::test_support::tempdir()?;
        let service = fixture(Platform::Linux, root.path());
        assert!(!service.check_owned()?);
        let definition = service.plan()?.definition;
        write_new(&service.definition, definition.as_bytes())?;
        let receipt = Receipt {
            schema: 1,
            id: service.id.clone(),
            data_root: service.data.clone(),
            definition_sha256: format!("{:x}", Sha256::digest(definition.as_bytes())),
            runtime: None,
        };
        write_new(&service.receipt, &serde_json::to_vec(&receipt)?)?;
        assert!(service.check_owned()?);
        fs::write(&service.definition, "user modified unit")?;
        assert!(service.check_owned().is_err());
        assert!(write_new(&service.definition, b"replacement").is_err());
        assert_eq!(
            fs::read_to_string(&service.definition)?,
            "user modified unit"
        );
        Ok(())
    }
    #[test]
    fn service_status_distinguishes_absent_running_and_manager_failure() {
        assert_eq!(
            parse_status(
                Platform::Linux,
                &Output {
                    success: true,
                    text: "LoadState=not-found\nActiveState=inactive\n".into()
                }
            ),
            (Some(false), Some(false))
        );
        assert_eq!(
            parse_status(
                Platform::Windows,
                &Output {
                    success: true,
                    text: "{\"loaded\":true,\"running\":true}".into()
                }
            ),
            (Some(true), Some(true))
        );
        assert_eq!(
            parse_status(
                Platform::Macos,
                &Output {
                    success: true,
                    text: "service = {\n state = running\n}".into()
                }
            ),
            (Some(true), Some(true))
        );
        assert_eq!(
            parse_status(
                Platform::Linux,
                &Output {
                    success: false,
                    text: "Failed to connect to bus".into()
                }
            ),
            (None, None)
        );
    }

    #[test]
    fn shared_service_mutation_requires_registered_definition_proof() -> Result<()> {
        let root = airk_host::test_support::tempdir()?;
        let mut service = fixture(Platform::Linux, root.path());
        service.id = "airksvc-fixture".into();
        let mut status = ServiceStatus {
            id: service.id.clone(),
            platform: "systemd_user",
            definition_path: service.definition.clone(),
            installed: true,
            loaded: Some(true),
            running: Some(false),
            registered_definition_matches: None,
            registration_verification_error: None,
            manager_output: String::new(),
        };
        assert!(
            service.require_registered(&status).is_err(),
            "an owned file does not prove manager identity"
        );
        status.registered_definition_matches = Some(false);
        assert!(
            service.require_registered(&status).is_err(),
            "a foreign inactive registration must survive"
        );
        status.registered_definition_matches = Some(true);
        service.require_registered(&status)?;
        status.loaded = None;
        assert!(service.require_registered(&status).is_err());
        Ok(())
    }

    #[test]
    #[cfg(windows)]
    fn task_scheduler_schema_compares_actions_principals_and_generated_metadata() -> Result<()> {
        let root = airk_host::test_support::tempdir()?;
        let mut service = fixture(Platform::Windows, root.path());
        service.principal = crate::local_ipc::current_user()?;
        service.executable = root
            .path()
            .join("runtimes")
            .join("ab".repeat(32))
            .join("airk.exe");
        service.args = service.runtime_arguments();
        let expected = service.plan()?.definition;
        // Native schema normalization, with an in-memory task and fake folder.
        // No connection, registration, login trigger or process is created.
        let fixture = r#"
$airkFixtureNative = New-Object -ComObject 'Schedule.Service'
$airkFixtureDefinition = $airkFixtureNative.NewTask(0)
$airkFixtureDefinition.XmlText = $env:AIRK_FIXTURE_XML.Replace('__AIRK_CURRENT_ACCOUNT__', [System.Security.Principal.WindowsIdentity]::GetCurrent().Name)
$airkFixtureTask = [pscustomobject]@{ State = [int] $env:AIRK_FIXTURE_STATE; Definition = $airkFixtureDefinition }
$airkFixtureFolder = [pscustomobject]@{}
$airkFixtureFolder | Add-Member ScriptMethod GetTask { param($name) return $script:airkFixtureTask }
$airkFixtureScheduler = [pscustomobject]@{}
$airkFixtureScheduler | Add-Member ScriptMethod Connect {}
$airkFixtureScheduler | Add-Member ScriptMethod GetFolder { param($path) return $script:airkFixtureFolder }
$airkFixtureScheduler | Add-Member ScriptMethod NewTask { param($flags) return $script:airkFixtureNative.NewTask($flags) }
"#;
        let adapter = include_str!("service_manager_windows.ps1").replace(
            "New-Object -ComObject 'Schedule.Service'",
            "$airkFixtureScheduler",
        );
        for (xml, matches, state, running) in [
            (expected.clone(), true, 3, Some(false)),
            (
                expected.replacen(
                    &format!("<UserId>{}</UserId>", service.principal),
                    "<UserId>__AIRK_CURRENT_ACCOUNT__</UserId>",
                    1,
                ),
                true,
                3,
                Some(false),
            ),
            (
                expected.replacen(
                    &format!("<UserId>{}</UserId>", service.principal),
                    if service.principal == "S-1-5-18" {
                        "<UserId>S-1-5-19</UserId>"
                    } else {
                        "<UserId>S-1-5-18</UserId>"
                    },
                    1,
                ),
                false,
                3,
                Some(false),
            ),
            (expected.clone(), true, 2, Some(true)),
            (expected.clone(), true, 0, None),
            (
                expected.replace(
                    "<Description>",
                    "<Author>generated by OS</Author><Description>",
                ),
                true,
                3,
                Some(false),
            ),
            (
                expected.replace("<Command>", "<Command>changed-"),
                false,
                3,
                Some(false),
            ),
            (
                expected.replace("managed-serve", "foreground"),
                false,
                3,
                Some(false),
            ),
            (
                expected.replace(
                    "<RunLevel>LeastPrivilege</RunLevel>",
                    "<RunLevel>HighestAvailable</RunLevel>",
                ),
                false,
                3,
                Some(false),
            ),
            (
                expected.replace(
                    "</Actions>",
                    "<Exec><Command>other.exe</Command></Exec></Actions>",
                ),
                false,
                3,
                Some(false),
            ),
        ] {
            let mut invocation = Invocation::new(
                windows_tool("WindowsPowerShell/v1.0/powershell.exe")?,
                &[
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    &format!("{fixture}\n{adapter}"),
                ],
            );
            invocation.env.insert("AIRK_FIXTURE_XML".into(), xml);
            invocation
                .env
                .insert("AIRK_FIXTURE_STATE".into(), state.to_string());
            invocation.input = Some(expected.as_bytes().to_vec());
            let output = execute(&invocation)?;
            ensure!(
                output.success,
                "native schema fixture failed: {}",
                output.text
            );
            let result: serde_json::Value = serde_json::from_str(&output.text)?;
            assert_eq!(result["loaded"], true);
            assert_eq!(result["running"], serde_json::to_value(running)?);
            assert_eq!(result["definition_matches"], matches);
            // The same report carries the registered commands and resolved SIDs as data.
            let observed = windows_observed_entry(&output.text)?;
            assert_eq!(observed.other_actions, 0);
            assert!(!observed.exec.is_empty());
            assert!(observed.windows_identity.is_some());
        }
        // Also exercise AIRK_SERVICE_SCAN=1 through real PowerShell XML + SID translation.
        let scan_fixture = r#"
$airkFixtureNative = New-Object -ComObject 'Schedule.Service'
$airkFixtureDef = $airkFixtureNative.NewTask(0)
$airkFixtureDef.XmlText = $env:AIRK_FIXTURE_XML.Replace('__AIRK_CURRENT_ACCOUNT__', [System.Security.Principal.WindowsIdentity]::GetCurrent().Name)
$airkFixtureItem = [pscustomobject]@{ Name = 'airk-service-11111111111111111111111111111111'; Definition = $airkFixtureDef }
$airkFixtureFolder = [pscustomobject]@{}
$airkFixtureFolder | Add-Member ScriptMethod GetTasks { param($flags) return @($script:airkFixtureItem) }
$airkFixtureScheduler = [pscustomobject]@{}
$airkFixtureScheduler | Add-Member ScriptMethod Connect {}
$airkFixtureScheduler | Add-Member ScriptMethod GetFolder { param($path) return $script:airkFixtureFolder }
"#;
        let scan_adapter = include_str!("service_manager_windows.ps1").replace(
            "New-Object -ComObject 'Schedule.Service'",
            "$airkFixtureScheduler",
        );
        let account_xml = expected.replacen(
            &format!("<UserId>{}</UserId>", service.principal),
            "<UserId>__AIRK_CURRENT_ACCOUNT__</UserId>",
            1,
        );
        let mut scan_inv = Invocation::new(
            windows_tool("WindowsPowerShell/v1.0/powershell.exe")?,
            &[
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!("{scan_fixture}\n{scan_adapter}"),
            ],
        );
        scan_inv.env.insert("AIRK_SERVICE_SCAN".into(), "1".into());
        scan_inv.env.insert("AIRK_FIXTURE_XML".into(), account_xml);
        scan_inv.input = Some(Vec::new());
        let scan_out = execute(&scan_inv)?;
        ensure!(
            scan_out.success,
            "Windows scan adapter failed: {}",
            scan_out.text
        );
        let scan_json: serde_json::Value = serde_json::from_str(&scan_out.text)?;
        let entries = scan_json["entries"]
            .as_array()
            .context("scan entries array")?;
        assert_eq!(entries.len(), 1);
        let scanned = windows_observed_entry(&entries[0].to_string())?;
        let identity = scanned.windows_identity.as_ref().unwrap();
        assert_eq!(identity.principal_sids, vec![service.principal.clone()]);
        assert_eq!(identity.trigger_sids, vec![service.principal.clone()]);
        assert_eq!(identity.other_triggers, 0);
        Ok(())
    }

    const ORPHAN_ID: &str = "fea7aa5fb3e96425b381d59a7c64168e";

    fn login_entry(executable: &str, arguments: &[&str]) -> ObservedEntry {
        ObservedEntry {
            exec: vec![(
                executable.into(),
                arguments
                    .iter()
                    .map(|argument| (*argument).into())
                    .collect(),
            )],
            other_actions: 0,
            windows_identity: None,
        }
    }

    #[test]
    fn orphaned_split_login_accepts_only_the_exact_login_shape_of_this_image() -> Result<()> {
        let image = r"C:\Users\fixture\AIRK Service\program\service\airk.exe";
        let exact = ["__airk_role", "service-login", "--install-id", ORPHAN_ID];
        assert_eq!(
            orphaned_split_login(image, None, &login_entry(image, &exact), true)?,
            ORPHAN_ID
        );
        let other_id = "0123456789abcdef0123456789abcdef";
        assert_eq!(
            orphaned_split_login(
                image,
                None,
                &login_entry(
                    &image.to_uppercase(),
                    &["__airk_role", "service-login", "--install-id", other_id]
                ),
                true
            )?,
            other_id
        );
        assert_eq!(
            orphaned_split_login(
                image,
                None,
                &login_entry(&format!("\"{image}\""), &exact),
                true
            )?,
            ORPHAN_ID
        );
        // Case differs only where the platform compares case-insensitively.
        assert!(
            orphaned_split_login(
                image,
                None,
                &login_entry(&image.to_uppercase(), &exact),
                false
            )
            .is_err()
        );
        let refusals: [(ObservedEntry, &str); 9] = [
            (
                login_entry(r"C:\Users\fixture\other\airk.exe", &exact),
                "not this installation's",
            ),
            (
                login_entry(image, &["__airk_role", "service-login", "--install-id"]),
                "are not",
            ),
            (
                login_entry(
                    image,
                    &[
                        "__airk_role",
                        "service-login",
                        "--install-id",
                        ORPHAN_ID,
                        "--x",
                    ],
                ),
                "are not",
            ),
            (
                login_entry(
                    image,
                    &["__airk_role", "service", "--install-id", ORPHAN_ID],
                ),
                "are not",
            ),
            (
                login_entry(
                    image,
                    &[
                        "__airk_role",
                        "service-login",
                        "--install-id",
                        "FEA7AA5FB3E96425B381D59A7C64168E",
                    ],
                ),
                "are not",
            ),
            (
                login_entry(
                    image,
                    &[
                        "__airk_role",
                        "service-login",
                        "--install-id",
                        "fea7aa5fb3e96425b381d59a7c64168",
                    ],
                ),
                "are not",
            ),
            (
                login_entry(
                    image,
                    &[
                        "__airk_role",
                        "service-login",
                        "--install-id",
                        "gea7aa5fb3e96425b381d59a7c64168e",
                    ],
                ),
                "are not",
            ),
            (
                ObservedEntry {
                    exec: vec![
                        login_entry(image, &exact).exec.remove(0),
                        (image.into(), Vec::new()),
                    ],
                    other_actions: 0,
                    windows_identity: None,
                },
                "2 command actions",
            ),
            (
                ObservedEntry {
                    other_actions: 1,
                    ..login_entry(image, &exact)
                },
                "1 non-command action",
            ),
        ];
        for (observed, reason) in refusals {
            let error = orphaned_split_login(image, None, &observed, true)
                .expect_err("a different entry must be refused")
                .to_string();
            assert!(error.contains(reason), "{error}");
        }
        assert!(
            orphaned_split_login(
                image,
                None,
                &ObservedEntry {
                    exec: Vec::new(),
                    other_actions: 0,
                    windows_identity: None,
                },
                true
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn task_scheduler_arguments_and_report_parse_only_plain_or_wholly_quoted_tokens() -> Result<()>
    {
        assert_eq!(
            windows_command_arguments(&format!(
                "\"__airk_role\" \"service-login\" \"--install-id\" \"{ORPHAN_ID}\""
            ))?,
            ["__airk_role", "service-login", "--install-id", ORPHAN_ID]
        );
        assert_eq!(
            windows_command_arguments(&format!(
                "  __airk_role service-login\t--install-id {ORPHAN_ID} "
            ))?,
            ["__airk_role", "service-login", "--install-id", ORPHAN_ID]
        );
        assert_eq!(windows_command_arguments("\"a b\" c")?, ["a b", "c"]);
        assert!(windows_command_arguments("")?.is_empty());
        for refused in ["\"open", "\"a\"b", "a\"b\"", "\"a\\\"b\""] {
            assert!(windows_command_arguments(refused).is_err(), "{refused}");
        }
        let report = format!(
            r#"{{"exec":[{{"arguments":"\"__airk_role\" \"service-login\" \"--install-id\" \"{ORPHAN_ID}\"","path":"C:\\AIRK\\airk.exe"}}],"loaded":true,"running":false,"definition_matches":false,"other_actions":0,"principal_sids":["S-1-5-21-1"],"trigger_sids":["S-1-5-21-1"],"other_triggers":0}}"#
        );
        let observed = windows_observed_entry(&report)?;
        assert_eq!(observed.other_actions, 0);
        assert_eq!(
            observed.exec,
            [(
                r"C:\AIRK\airk.exe".to_owned(),
                vec![
                    "__airk_role".to_owned(),
                    "service-login".into(),
                    "--install-id".into(),
                    ORPHAN_ID.into()
                ]
            )]
        );
        let single = windows_observed_entry(
            r#"{"exec":{"arguments":null,"path":"a.exe"},"other_actions":2,"principal_sids":"S-1-5-21-1","trigger_sids":"S-1-5-21-1","other_triggers":0}"#,
        )?;
        assert_eq!(single.exec, [("a.exe".to_owned(), Vec::new())]);
        assert_eq!(single.other_actions, 2);
        // A report without actions or identities proves nothing.
        assert!(
            windows_observed_entry(r#"{"loaded":true,"running":false,"definition_matches":false}"#)
                .is_err()
        );
        assert!(
            windows_observed_entry(
                r#"{"exec":[{"arguments":"","path":"a.exe"}],"other_actions":0}"#
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn systemd_unit_exec_start_parses_the_rendered_login_command_only() -> Result<()> {
        let unit = format!(
            "# AIRK managed per-user scheduler airk-service-x\n[Unit]\nDescription=AIRK\n\n[Service]\nType=simple\nExecStart=:\"/home/fixture/AIRK Service/100%%/airk\" \"__airk_role\" \"service-login\" \"--install-id\" \"{ORPHAN_ID}\"\nRestart=on-failure\n"
        );
        let observed = systemd_observed_entry(&unit)?;
        assert_eq!(observed.other_actions, 0);
        assert_eq!(
            observed.exec,
            [(
                "/home/fixture/AIRK Service/100%/airk".to_owned(),
                vec![
                    "__airk_role".to_owned(),
                    "service-login".into(),
                    "--install-id".into(),
                    ORPHAN_ID.into()
                ]
            )]
        );
        assert_eq!(
            orphaned_split_login(
                "/home/fixture/AIRK Service/100%/airk",
                None,
                &observed,
                false
            )?,
            ORPHAN_ID
        );
        assert_eq!(
            systemd_command(r#"/usr/bin/airk plain "q \" \\ x" "it's""#)?,
            (
                "/usr/bin/airk".to_owned(),
                vec!["plain".to_owned(), "q \" \\ x".into(), "it's".into()]
            )
        );
        let hooked = systemd_observed_entry(&format!(
            "{unit}ExecStartPre=/bin/true\nExecStopPost=/bin/true\n"
        ))?;
        assert_eq!(hooked.other_actions, 2);
        assert_eq!(
            systemd_observed_entry(&format!("{unit}ExecStart=/bin/true\n"))?
                .exec
                .len(),
            2
        );
        for refused in [
            "-/usr/bin/airk",
            "@/usr/bin/airk name",
            "/usr/bin/airk $HOME",
            "/usr/bin/airk %h",
            "/usr/bin/airk \"open",
            "/usr/bin/airk \"a\"b",
            "/usr/bin/airk \\n",
            "/usr/bin/airk it's",
            "",
        ] {
            assert!(systemd_command(refused).is_err(), "{refused}");
        }
        assert_eq!(systemd_command(":/usr/bin/airk $HOME")?.1, ["$HOME"]);
        assert!(systemd_observed_entry("[Service]\nExecStart=/a \\\n  b\n").is_err());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn replace_orphaned_split_login_cleans_earlier_windows_install_id_and_preserves_foreign()
    -> Result<()> {
        let temp = airk_host::test_support::tempdir()?;
        let state = temp.path().join("state");
        let program = temp.path().join("program");
        let airk = program.join("bin").join("airk.exe");
        let deleted_airk = temp
            .path()
            .join("deleted-program")
            .join("bin")
            .join("airk.exe");
        let other_live = temp.path().join("other-live").join("bin").join("airk.exe");
        fs::create_dir_all(&state)?;
        fs::create_dir_all(airk.parent().unwrap())?;
        fs::write(&airk, b"stub")?;
        fs::create_dir_all(other_live.parent().unwrap())?;
        fs::write(&other_live, b"other")?;

        let scheduler = task_fixture::Scheduler::new();
        let old_same_id = "11111111111111111111111111111111";
        let old_deleted_id = "22222222222222222222222222222222";
        let foreign_id = "33333333333333333333333333333333";
        let other_live_id = "44444444444444444444444444444444";
        let new_id = "55555555555555555555555555555555";

        scheduler.set(
            &format!("airk-service-{old_same_id}"),
            airk.to_str().unwrap(),
            &format!("\"__airk_role\" \"service-login\" \"--install-id\" \"{old_same_id}\""),
        );
        scheduler.set(
            &format!("airk-service-{old_deleted_id}"),
            deleted_airk.to_str().unwrap(),
            &format!("\"__airk_role\" \"service-login\" \"--install-id\" \"{old_deleted_id}\""),
        );
        scheduler.set(
            &format!("airk-service-{foreign_id}"),
            airk.to_str().unwrap(),
            &format!(
                "\"__airk_role\" \"service-login\" \"--install-id\" \"{foreign_id}\" \"--extra\""
            ),
        );
        scheduler.set(
            &format!("airk-service-{other_live_id}"),
            other_live.to_str().unwrap(),
            &format!("\"__airk_role\" \"service-login\" \"--install-id\" \"{other_live_id}\""),
        );
        scheduler.set(
            "unrelated-task",
            r"C:\Windows\System32\cmd.exe",
            "/c echo hi",
        );

        let manager = ServiceManager::for_installation(&state, &airk, new_id)?;
        let cleanup = manager.clean_orphaned_split_logins()?;
        assert_eq!(
            cleanup.removed.len(),
            2,
            "expected both orphaned earlier install-id login tasks to be cleaned: {cleanup:?}"
        );
        assert!(cleanup.kept.is_empty(), "{cleanup:?}");
        let remaining = scheduler.entries();
        assert!(!remaining.contains_key(&format!("airk-service-{old_same_id}")));
        assert!(!remaining.contains_key(&format!("airk-service-{old_deleted_id}")));
        assert!(remaining.contains_key(&format!("airk-service-{foreign_id}")));
        assert!(remaining.contains_key(&format!("airk-service-{other_live_id}")));
        assert!(remaining.contains_key("unrelated-task"));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn replace_orphaned_split_login_cleans_earlier_systemd_install_id_and_preserves_foreign()
    -> Result<()> {
        let temp = airk_host::test_support::tempdir()?;
        let config = temp.path().join("config");
        let units = config.join("systemd").join("user");
        let state = temp.path().join("state");
        let program = temp.path().join("program");
        let airk = program.join("bin").join("airk");
        let deleted_airk = temp.path().join("deleted-program").join("bin").join("airk");
        let other_live = temp.path().join("other-live").join("bin").join("airk");
        fs::create_dir_all(&units)?;
        fs::create_dir_all(&state)?;
        fs::create_dir_all(airk.parent().unwrap())?;
        fs::write(&airk, b"stub")?;
        fs::create_dir_all(other_live.parent().unwrap())?;
        fs::write(&other_live, b"other")?;

        let scheduler = task_fixture::Scheduler::systemd(&config);
        let old_same_id = "11111111111111111111111111111111";
        let old_deleted_id = "22222222222222222222222222222222";
        let foreign_id = "33333333333333333333333333333333";
        let other_live_id = "44444444444444444444444444444444";
        let unmounted_mnt_id = "66666666666666666666666666666666";
        let unmounted_media_id = "77777777777777777777777777777777";
        let unmounted_run_media_id = "88888888888888888888888888888888";
        let new_id = "55555555555555555555555555555555";

        let write_unit = |name: &str, exec: &str, id: &str, extra: &str| -> Result<()> {
            let args = vec![
                "__airk_role".to_owned(),
                "service-login".to_owned(),
                "--install-id".to_owned(),
                id.to_owned(),
            ];
            let mut body = render_systemd_unit(name, exec, &args);
            if !extra.is_empty() {
                body = body.replace(
                    "Restart=on-failure\n",
                    &format!("{extra}\nRestart=on-failure\n"),
                );
            }
            fs::write(units.join(format!("{name}.service")), body)?;
            scheduler.set_enabled(name, true);
            Ok(())
        };
        write_unit(
            &format!("airk-service-{old_same_id}"),
            airk.to_str().unwrap(),
            old_same_id,
            "",
        )?;
        write_unit(
            &format!("airk-service-{old_deleted_id}"),
            deleted_airk.to_str().unwrap(),
            old_deleted_id,
            "",
        )?;
        write_unit(
            &format!("airk-service-{foreign_id}"),
            airk.to_str().unwrap(),
            foreign_id,
            "ExecStartPre=/bin/true",
        )?;
        write_unit(
            &format!("airk-service-{other_live_id}"),
            other_live.to_str().unwrap(),
            other_live_id,
            "",
        )?;
        write_unit(
            &format!("airk-service-{unmounted_mnt_id}"),
            "/mnt/unplugged-usb/airk/bin/airk",
            unmounted_mnt_id,
            "",
        )?;
        write_unit(
            &format!("airk-service-{unmounted_media_id}"),
            "/media/alice/unplugged-usb/airk/bin/airk",
            unmounted_media_id,
            "",
        )?;
        write_unit(
            &format!("airk-service-{unmounted_run_media_id}"),
            "/run/media/alice/unplugged-usb/airk/bin/airk",
            unmounted_run_media_id,
            "",
        )?;

        let manager = ServiceManager::for_installation(&state, &airk, new_id)?;
        let cleanup = manager.clean_orphaned_split_logins()?;
        assert_eq!(
            cleanup.removed.len(),
            2,
            "expected both orphaned earlier systemd login units to be cleaned: {cleanup:?}"
        );
        assert_eq!(
            cleanup.kept.len(),
            4,
            "expected three unplugged-volume units and the modified foreign unit to be left and named: {cleanup:?}"
        );
        for unmounted_id in [unmounted_mnt_id, unmounted_media_id, unmounted_run_media_id] {
            let entry_name = format!("airk-service-{unmounted_id}");
            assert!(
                units.join(format!("{entry_name}.service")).exists(),
                "{entry_name} must remain in place"
            );
            assert!(scheduler.enabled().contains(&entry_name));
            assert!(
                cleanup.kept.iter().any(|k| k.entry == entry_name),
                "{entry_name} must be named in kept: {:?}",
                cleanup.kept
            );
        }
        assert!(
            !units
                .join(format!("airk-service-{old_same_id}.service"))
                .exists()
        );
        assert!(
            !units
                .join(format!("airk-service-{old_deleted_id}.service"))
                .exists()
        );
        assert!(
            units
                .join(format!("airk-service-{foreign_id}.service"))
                .exists()
        );
        assert!(
            units
                .join(format!("airk-service-{other_live_id}.service"))
                .exists()
        );
        assert!(
            !scheduler
                .enabled()
                .contains(&format!("airk-service-{old_same_id}"))
        );
        assert!(
            !scheduler
                .enabled()
                .contains(&format!("airk-service-{old_deleted_id}"))
        );
        assert!(
            scheduler
                .enabled()
                .contains(&format!("airk-service-{foreign_id}"))
        );
        assert!(
            scheduler
                .enabled()
                .contains(&format!("airk-service-{other_live_id}"))
        );
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn windows_orphan_scan_never_deletes_task_of_different_principal_or_trigger_user() -> Result<()>
    {
        let temp = airk_host::test_support::tempdir()?;
        let state = temp.path().join("state");
        let program = temp.path().join("program");
        let airk = program.join("bin").join("airk.exe");
        fs::create_dir_all(&state)?;
        fs::create_dir_all(airk.parent().unwrap())?;
        fs::write(&airk, b"stub")?;

        let scheduler = task_fixture::Scheduler::new();
        let current_sid = crate::local_ipc::current_user()?;
        let other_sid = if current_sid == "S-1-5-18" {
            "S-1-5-19"
        } else {
            "S-1-5-18"
        };
        let other_principal_id = "12121212121212121212121212121212";
        let other_trigger_id = "34343434343434343434343434343434";
        let new_id = "56565656565656565656565656565656";

        scheduler.set_with_identities(
            &format!("airk-service-{other_principal_id}"),
            airk.to_str().unwrap(),
            &format!("\"__airk_role\" \"service-login\" \"--install-id\" \"{other_principal_id}\""),
            other_sid,
            &current_sid,
        );
        scheduler.set_with_identities(
            &format!("airk-service-{other_trigger_id}"),
            airk.to_str().unwrap(),
            &format!("\"__airk_role\" \"service-login\" \"--install-id\" \"{other_trigger_id}\""),
            &current_sid,
            other_sid,
        );

        let manager = ServiceManager::for_installation(&state, &airk, new_id)?;
        let cleanup = manager.clean_orphaned_split_logins()?;
        assert!(
            cleanup.removed.is_empty(),
            "tasks belonging to another principal or trigger user must never be removed: {cleanup:?}"
        );
        assert!(
            scheduler.changes().is_empty(),
            "no /Delete may be issued for another account's task: {:?}",
            scheduler.changes()
        );
        let remaining = scheduler.entries();
        assert!(remaining.contains_key(&format!("airk-service-{other_principal_id}")));
        assert!(remaining.contains_key(&format!("airk-service-{other_trigger_id}")));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn linux_orphan_scan_preserves_edited_unit_and_drop_in_folder() -> Result<()> {
        let temp = airk_host::test_support::tempdir()?;
        let config = temp.path().join("config");
        let units = config.join("systemd").join("user");
        let state = temp.path().join("state");
        let program = temp.path().join("program");
        let airk = program.join("bin").join("airk");
        fs::create_dir_all(&units)?;
        fs::create_dir_all(&state)?;
        fs::create_dir_all(airk.parent().unwrap())?;
        fs::write(&airk, b"stub")?;

        let scheduler = task_fixture::Scheduler::systemd(&config);
        let edited_id = "abababababababababababababababab";
        let dropin_id = "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd";
        let new_id = "efefefefefefefefefefefefefefefef";

        let exe = systemd_argument(airk.to_str().unwrap());
        let edited_name = format!("airk-service-{edited_id}");
        let edited_body = format!(
            "# AIRK managed per-user scheduler {edited_name}\n[Unit]\nDescription=AIRK native indexing scheduler\n\n[Service]\nType=simple\nEnvironment=AIRK_USER_CUSTOM=1\nExecStart=:{exe} \"__airk_role\" \"service-login\" \"--install-id\" \"{edited_id}\"\nRestart=on-failure\nRestartSec=10\nTimeoutStopSec=30\nNoNewPrivileges=yes\nUMask=0077\n\n[Install]\nWantedBy=default.target\n"
        );
        let edited_path = units.join(format!("{edited_name}.service"));
        fs::write(&edited_path, &edited_body)?;
        scheduler.set_enabled(&edited_name, true);

        let dropin_name = format!("airk-service-{dropin_id}");
        let dropin_body = format!(
            "# AIRK managed per-user scheduler {dropin_name}\n[Unit]\nDescription=AIRK native indexing scheduler\n\n[Service]\nType=simple\nExecStart=:{exe} \"__airk_role\" \"service-login\" \"--install-id\" \"{dropin_id}\"\nRestart=on-failure\nRestartSec=10\nTimeoutStopSec=30\nNoNewPrivileges=yes\nUMask=0077\n\n[Install]\nWantedBy=default.target\n"
        );
        let dropin_path = units.join(format!("{dropin_name}.service"));
        fs::write(&dropin_path, &dropin_body)?;
        let dropin_dir = units.join(format!("{dropin_name}.service.d"));
        fs::create_dir_all(&dropin_dir)?;
        fs::write(
            dropin_dir.join("override.conf"),
            "[Service]\nEnvironment=DROPIN=1\n",
        )?;
        scheduler.set_enabled(&dropin_name, true);

        let manager = ServiceManager::for_installation(&state, &airk, new_id)?;
        let cleanup = manager.clean_orphaned_split_logins()?;
        assert!(
            cleanup.removed.is_empty(),
            "edited unit and drop-in unit must not be removed: {cleanup:?}"
        );
        assert_eq!(
            cleanup.kept.len(),
            2,
            "both edited and drop-in units must be named in kept: {cleanup:?}"
        );
        assert!(cleanup.kept.iter().any(|k| k.entry == edited_name));
        assert!(cleanup.kept.iter().any(|k| k.entry == dropin_name));
        assert_eq!(fs::read_to_string(&edited_path)?, edited_body);
        assert_eq!(fs::read_to_string(&dropin_path)?, dropin_body);
        assert!(scheduler.enabled().contains(&edited_name));
        assert!(scheduler.enabled().contains(&dropin_name));
        assert!(
            !scheduler.changes().iter().any(|c| c == "disable"),
            "no disable may be sent for edited or drop-in units: {:?}",
            scheduler.changes()
        );
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn linux_orphan_scan_names_edited_and_drop_in_units_even_when_second_program_exists()
    -> Result<()> {
        let temp = airk_host::test_support::tempdir()?;
        let config = temp.path().join("config");
        let units = config.join("systemd").join("user");
        let state = temp.path().join("state");
        let program = temp.path().join("program");
        let airk = program.join("bin").join("airk");
        let second_live = temp.path().join("second-live").join("bin").join("airk");
        fs::create_dir_all(&units)?;
        fs::create_dir_all(&state)?;
        fs::create_dir_all(airk.parent().unwrap())?;
        fs::write(&airk, b"stub")?;
        fs::create_dir_all(second_live.parent().unwrap())?;
        fs::write(&second_live, b"second-live")?;

        let scheduler = task_fixture::Scheduler::systemd(&config);
        let unmodified_id = "10101010101010101010101010101010";
        let edited_live_id = "20202020202020202020202020202020";
        let dropin_live_id = "30303030303030303030303030303030";
        let new_id = "40404040404040404040404040404040";

        let make_unit = |name: &str, id: &str| {
            let args = vec![
                "__airk_role".to_owned(),
                "service-login".to_owned(),
                "--install-id".to_owned(),
                id.to_owned(),
            ];
            render_systemd_unit(name, second_live.to_str().unwrap(), &args)
        };

        let unmodified_name = format!("airk-service-{unmodified_id}");
        let unmodified_body = make_unit(&unmodified_name, unmodified_id);
        fs::write(
            units.join(format!("{unmodified_name}.service")),
            &unmodified_body,
        )?;
        scheduler.set_enabled(&unmodified_name, true);

        let edited_name = format!("airk-service-{edited_live_id}");
        let edited_body = make_unit(&edited_name, edited_live_id).replace(
            "Type=simple\n",
            "Type=simple\nEnvironment=SECOND_CUSTOM=1\n",
        );
        fs::write(units.join(format!("{edited_name}.service")), &edited_body)?;
        scheduler.set_enabled(&edited_name, true);

        let dropin_name = format!("airk-service-{dropin_live_id}");
        let dropin_body = make_unit(&dropin_name, dropin_live_id);
        fs::write(units.join(format!("{dropin_name}.service")), &dropin_body)?;
        let dropin_dir = units.join(format!("{dropin_name}.service.d"));
        fs::create_dir_all(&dropin_dir)?;
        fs::write(
            dropin_dir.join("override.conf"),
            "[Service]\nEnvironment=DROPIN=1\n",
        )?;
        scheduler.set_enabled(&dropin_name, true);

        let manager = ServiceManager::for_installation(&state, &airk, new_id)?;
        let cleanup = manager.clean_orphaned_split_logins()?;
        assert!(cleanup.removed.is_empty(), "{cleanup:?}");
        assert!(
            !cleanup.kept.iter().any(|k| k.entry == unmodified_name),
            "unmodified second live AIRK unit should stay silent: {cleanup:?}"
        );
        assert!(
            cleanup.kept.iter().any(|k| k.entry == edited_name),
            "edited unit pointing to a live program must be named: {cleanup:?}"
        );
        assert!(
            cleanup.kept.iter().any(|k| k.entry == dropin_name),
            "drop-in unit pointing to a live program must be named: {cleanup:?}"
        );
        assert_eq!(
            fs::read_to_string(units.join(format!("{edited_name}.service")))?,
            edited_body
        );
        assert_eq!(
            fs::read_to_string(units.join(format!("{dropin_name}.service")))?,
            dropin_body
        );
        assert!(scheduler.changes().is_empty());
        Ok(())
    }

    #[test]
    fn systemd_unit_exact_match_rejects_extra_environment_line_and_drop_in_folder() -> Result<()> {
        let temp = airk_host::test_support::tempdir()?;
        let id = "airk-service-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let install_id = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let exe = "/home/alice/.local/lib/airk-service/bin/airk";
        let args = vec![
            "__airk_role".to_owned(),
            "service-login".to_owned(),
            "--install-id".to_owned(),
            install_id.to_owned(),
        ];
        let exact = render_systemd_unit(id, exe, &args);
        assert!(systemd_unit_matches_generated(id, exe, install_id, &exact));
        let edited = exact.replace(
            "Type=simple\n",
            "Type=simple\nEnvironment=AIRK_USER_CUSTOM=1\n",
        );
        assert!(!systemd_unit_matches_generated(
            id, exe, install_id, &edited
        ));
        let unit_file = format!("{id}.service");
        assert!(!systemd_drop_in_exists(temp.path(), &unit_file));
        fs::create_dir(temp.path().join(format!("{unit_file}.d")))?;
        assert!(systemd_drop_in_exists(temp.path(), &unit_file));
        Ok(())
    }

    #[test]
    fn windows_identity_matches_rejects_foreign_principal_or_trigger_sid() -> Result<()> {
        let exe = r"C:\Users\alice\AppData\Local\AIRK Service\program\bin\airk.exe";
        let id = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let make = |principal: &str, trigger: &str, other_triggers: usize| ObservedEntry {
            windows_identity: Some(WindowsTaskIdentity {
                principal_sids: vec![principal.into()],
                trigger_sids: vec![trigger.into()],
                other_triggers,
            }),
            ..login_entry(exe, &["__airk_role", "service-login", "--install-id", id])
        };
        let user_sid = "S-1-5-21-1000";
        let other_sid = "S-1-5-21-2000";
        assert!(matches!(
            classify_orphaned_split_login(
                exe,
                Some(user_sid),
                &make(user_sid, user_sid, 0),
                true
            ),
            OrphanLoginDecision::Remove(found) if found == id
        ));
        assert!(matches!(
            classify_orphaned_split_login(exe, Some(user_sid), &make(other_sid, user_sid, 0), true),
            OrphanLoginDecision::Ignore
        ));
        assert!(matches!(
            classify_orphaned_split_login(exe, Some(user_sid), &make(user_sid, other_sid, 0), true),
            OrphanLoginDecision::Ignore
        ));
        assert!(matches!(
            classify_orphaned_split_login(exe, Some(user_sid), &make(user_sid, user_sid, 1), true),
            OrphanLoginDecision::Ignore
        ));
        Ok(())
    }

    #[test]
    fn classify_orphaned_split_login_preserves_unmounted_linux_removable_volumes() {
        let current = "/home/alice/.local/lib/airk-service/bin/airk";
        let id = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        for (exe, expected_mount) in [
            ("/mnt/usb-unmounted/airk/bin/airk", "/mnt/usb-unmounted"),
            (
                "/media/alice/usb-unmounted/airk/bin/airk",
                "/media/alice/usb-unmounted",
            ),
            (
                "/run/media/alice/usb-unmounted/airk/bin/airk",
                "/run/media/alice/usb-unmounted",
            ),
        ] {
            let observed = login_entry(exe, &["__airk_role", "service-login", "--install-id", id]);
            match classify_orphaned_split_login(current, None, &observed, false) {
                OrphanLoginDecision::KeepUnproven { executable, reason } => {
                    assert_eq!(executable, exe);
                    assert!(reason.contains(expected_mount), "{reason}");
                }
                _ => panic!("expected KeepUnproven for {exe}"),
            }
        }
    }
}
