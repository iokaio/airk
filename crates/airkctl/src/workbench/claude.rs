// SPDX-License-Identifier: Apache-2.0
//! Claude Code's bounded, private NDJSON stream and its native job.
#[cfg(windows)]
use super::client_folders;
use super::native::{AtomicJobChild, ChildJob};
use super::{
    acp, agent_feedback, auth, codex,
    protocol::{EditMode, History},
};
use crate::contract::workbench_admission::WorkbenchAdmissionBinding;
use airk_core::workbench_owner::inventory;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread,
    time::Duration,
};

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
use std::time::Instant;

const MAX_LINE: usize = 256 * 1024;
const OUTPUT_WINDOW: usize = 16;

#[cfg(any(test, feature = "test-support"))]
#[derive(Default)]
pub(super) struct CanaryObservations {
    pub input: Vec<Vec<u8>>,
    pub result: Option<Value>,
}

#[cfg(any(test, feature = "test-support"))]
pub(super) type Canary = std::sync::Arc<std::sync::Mutex<CanaryObservations>>;

pub(super) struct Launch {
    pub executable: PathBuf,
    pub cwd: PathBuf,
    pub environment: BTreeMap<String, String>,
    pub content: Vec<String>,
    pub require_account: bool,
    pub acp: Option<acp::Client>,
    pub codex: bool,
    #[cfg(test)]
    pub fixture_args: Option<Vec<String>>,
    #[cfg(any(test, feature = "test-support"))]
    pub canary: Option<Canary>,
}

pub(super) const NATIVE_DESTINATION: &str = "Claude Code configured account";
pub(super) const ADAPTER_VERSION: &str = "claude-stream/1";
pub(super) const INTERRUPT_LIMIT: Duration = Duration::from_secs(2);

// The debug I4 companion normally installs itself as the local vendor stand-in.
#[cfg(all(windows, debug_assertions, feature = "test-support"))]
struct ConsoleFixture {
    executable: PathBuf,
    environment: BTreeMap<String, String>,
    live_acp: Option<I4ConsoleLiveAcp>,
    started: Instant,
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
pub struct I4ConsoleLiveAcp {
    adapter: String,
    executable: PathBuf,
    environment: BTreeMap<String, String>,
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
static CONSOLE_FIXTURE: std::sync::OnceLock<ConsoleFixture> = std::sync::OnceLock::new();

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
pub fn capture_i4_console_live_acp() -> anyhow::Result<Option<I4ConsoleLiveAcp>> {
    let Some(adapter) = std::env::var_os("AIRK_TEST_I4_REAL_ACP") else {
        return Ok(None);
    };
    let adapter = adapter
        .into_string()
        .map_err(|_| anyhow::anyhow!("invalid live ACP adapter"))?;
    anyhow::ensure!(
        matches!(adapter.as_str(), "grok" | "agy"),
        "unsupported live ACP fixture adapter"
    );
    let executable = configured_executable(&adapter)
        .ok_or_else(|| anyhow::anyhow!("the installed ACP executable is unavailable"))?;
    let environment = client_environment(&adapter).map_err(|reason| anyhow::anyhow!(reason))?;
    Ok(Some(I4ConsoleLiveAcp {
        adapter,
        executable,
        environment,
    }))
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
fn console_fixture_environment(
    profile: &Path,
    inherited: impl Iterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) -> anyhow::Result<BTreeMap<String, String>> {
    let profile_text = profile
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("invalid private profile"))?;
    let mut result = BTreeMap::new();
    for (key, value) in inherited {
        let key = key.to_string_lossy().to_ascii_uppercase();
        match key.as_str() {
            "CLAUDE_CONFIG_DIR" | "CODEX_HOME" | "COPILOT_HOME" => {
                anyhow::ensure!(
                    Path::new(&value) == profile,
                    "external vendor profile selector refused"
                );
            }
            "SYSTEMROOT" | "WINDIR" => {
                result.insert(
                    key,
                    value
                        .into_string()
                        .map_err(|_| anyhow::anyhow!("invalid Windows folder"))?,
                );
            }
            _ => {}
        }
    }
    for key in [
        "TEMP",
        "TMP",
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "CLAUDE_CONFIG_DIR",
        "CODEX_HOME",
        "COPILOT_HOME",
    ] {
        result.insert(key.to_owned(), profile_text.to_owned());
    }
    Ok(result)
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
pub fn bind_i4_console_fixture_vendor(live_acp: Option<I4ConsoleLiveAcp>) -> anyhow::Result<()> {
    let crate::install::Discovery::Verified(install) = crate::install::discover() else {
        anyhow::bail!("expected the verified disposable pair")
    };
    let exe = std::env::current_exe()?.canonicalize()?;
    let root = crate::install::i4_console_fixture_root(&exe)
        .ok_or_else(|| anyhow::anyhow!("expected I4 root"))?;
    anyhow::ensure!(
        root.starts_with(std::env::temp_dir().canonicalize()?)
            && root.ends_with("i4")
            && exe == install.airkctl.canonicalize()?
            && root.join("state").canonicalize()?
                == Path::new(&install.record.locations.state).canonicalize()?,
        "console fixture requires its installed image and private service"
    );
    let profile = root.join("tmp").canonicalize()?;
    anyhow::ensure!(profile.parent() == Some(root), "private profile escaped I4");
    let environment = console_fixture_environment(&profile, std::env::vars_os())?;
    CONSOLE_FIXTURE
        .set(ConsoleFixture {
            executable: exe,
            environment,
            live_acp,
            started: Instant::now(),
        })
        .map_err(|_| anyhow::anyhow!("fixture already bound"))?;
    if i4_acp_discovery_only() {
        observe_i4_acp(I4AcpObservation::DiscoveryEnabled);
    }
    Ok(())
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
pub(super) fn i4_acp_discovery_only() -> bool {
    CONSOLE_FIXTURE
        .get()
        .is_some_and(|fixture| fixture.live_acp.is_some())
        && i4_console_root().is_some_and(|root| {
            airk_ipc::endpoint::require_owner_private(&root.join("tmp/live-acp-discovery-only"))
                .is_ok()
        })
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
pub(super) fn i4_acp_empty_mcp() -> bool {
    i4_acp_discovery_only()
        && i4_console_root().is_some_and(|root| {
            airk_ipc::endpoint::require_owner_private(&root.join("tmp/live-acp-empty-mcp")).is_ok()
        })
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
pub(super) fn i4_console_root() -> Option<&'static Path> {
    crate::install::i4_console_fixture_root(&CONSOLE_FIXTURE.get()?.executable)
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
#[derive(serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum I4AcpObservation {
    DiscoveryEnabled,
    DescriptorSent,
    EmptyMcpSent,
    PromptSent,
    SessionNewReply,
    PromptToolProgress,
    StartupTimedOut,
    PromptHeld,
    #[cfg(test)]
    BridgeEntered,
    BridgeServedList,
    Frame {
        direction: &'static str,
        method: &'static str,
        elapsed_ms: u64,
    },
    PromptStop {
        reason: &'static str,
    },
    PromptError {
        code: Option<i32>,
        class: &'static str,
    },
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
pub(super) fn observe_i4_acp_frame(direction: &'static str, method: &'static str) {
    if let Some(fixture) = CONSOLE_FIXTURE.get()
        && fixture.live_acp.is_some()
        && let Ok(elapsed_ms) = u64::try_from(fixture.started.elapsed().as_millis())
    {
        observe_i4_acp(I4AcpObservation::Frame {
            direction,
            method,
            elapsed_ms,
        });
    }
}

#[cfg(all(windows, debug_assertions, feature = "test-support"))]
pub(super) fn observe_i4_acp(observation: I4AcpObservation) {
    let Some(root) = i4_console_root() else {
        return;
    };
    let path = root.join("tmp/live-acp-observations.jsonl");
    if airk_ipc::endpoint::require_owner_private(&path).is_err() {
        return;
    }
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options
        .append(true)
        .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    if let (Ok(mut file), Ok(mut row)) = (options.open(path), serde_json::to_vec(&observation))
        && file.metadata().is_ok_and(|meta| meta.len() < 16_000)
    {
        row.push(b'\n');
        let _ = file.write_all(&row);
    }
}

#[cfg(windows)]
pub(super) fn configured_executable(id: &str) -> Option<PathBuf> {
    #[cfg(all(debug_assertions, feature = "test-support"))]
    if let Some(fixture) = CONSOLE_FIXTURE.get() {
        if let Some(vendor) = fixture
            .live_acp
            .as_ref()
            .filter(|vendor| vendor.adapter == id)
        {
            return Some(vendor.executable.clone());
        }
        return matches!(id, "claude" | "codex").then(|| fixture.executable.clone());
    }
    let adapter = id.to_owned();
    airk_process::user_folders::bounded_user_lookup(std::time::Duration::from_secs(2), move || {
        use airk_process::user_folders::{self, KnownFolder};

        let fallback = |folder, relative: &str| {
            let folder = match folder {
                inventory::ClientFolder::Profile => KnownFolder::Profile,
                inventory::ClientFolder::Local => KnownFolder::LocalAppData,
                inventory::ClientFolder::Roaming => KnownFolder::RoamingAppData,
            };
            client_folders::executable(folder, relative)
        };
        #[cfg(all(debug_assertions, feature = "test-support"))]
        if client_folders::fixture_active() {
            return inventory::windows_executable(&adapter, fallback);
        }

        let folders = inventory::search_folders(user_folders::windows_search_folders().folders);
        inventory::windows_executable_with_path(&adapter, &folders, fallback, |folder, name| {
            inventory::resolve_windows_candidate(
                &adapter,
                folder,
                name,
                user_folders::local_discovery_path,
            )
            .filter(|path| {
                path.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            })
        })
    })
    .flatten()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn configured_executable(id: &str) -> Option<PathBuf> {
    if !airk_core::workbench_owner::agent_catalog::definition(id)
        .is_some_and(|agent| !agent.executable_candidates.is_empty())
    {
        return None;
    }
    let adapter = id.to_owned();
    airk_process::user_folders::bounded_user_lookup(std::time::Duration::from_secs(2), move || {
        use airk_process::user_folders;
        let home = user_folders::home().ok();
        let prefix = home.as_deref().and_then(user_folders::npm_prefix);
        let path = std::env::var_os("PATH").unwrap_or_default();
        let defaults = inventory::unix_search_folders(home.as_deref(), prefix);
        let folders = inventory::search_folders(std::env::split_paths(&path).chain(defaults));
        user_folders::path_executable_in(&adapter, &folders)
    })
    .flatten()
}

pub(super) fn configured_route(adapter: &str) -> Option<(&'static str, &'static str)> {
    match adapter {
        "claude" => Some((ADAPTER_VERSION, NATIVE_DESTINATION)),
        "codex" => Some((codex::ADAPTER_VERSION, codex::DESTINATION)),
        _ => {
            acp::Client::from_id(adapter).map(|client| (acp::ADAPTER_VERSION, client.destination()))
        }
    }
}

pub(super) fn native_launch(
    binding: &WorkbenchAdmissionBinding,
) -> Result<Launch, super::claims::Refusal> {
    let unavailable = "workbench_route_unavailable";
    let acp = acp::Client::from_id(&binding.adapter_id);
    let (implementation, destination) = configured_route(&binding.adapter_id).ok_or(unavailable)?;
    if !acp::admitted_modes(&binding.adapter_id).contains(&binding.effective_edit_mode) {
        return Err("workbench_edit_mode_unavailable");
    }
    if binding.adapter_version != implementation || binding.destination != destination {
        return Err(unavailable);
    }
    let executable = configured_executable(&binding.adapter_id).ok_or(unavailable)?;
    let requested = Path::new(&binding.executable);
    if !requested.is_absolute() || requested.canonicalize().ok().as_ref() != Some(&executable) {
        return Err(unavailable);
    }
    let cwd = Path::new(&binding.working_directory)
        .canonicalize()
        .map_err(|_| unavailable)?;
    if !cwd.is_dir() {
        return Err(unavailable);
    }
    let environment = client_environment(&binding.adapter_id)?;
    #[cfg(all(windows, feature = "test-support"))]
    let canary = super::standalone_canary::for_launch(&cwd).map_err(|_| unavailable)?;
    Ok(Launch {
        executable,
        cwd,
        environment,
        content: Vec::new(),
        require_account: true,
        acp,
        codex: binding.adapter_id == "codex",
        #[cfg(test)]
        fixture_args: None,
        #[cfg(all(windows, feature = "test-support"))]
        canary,
        #[cfg(all(
            any(test, feature = "test-support"),
            not(all(windows, feature = "test-support"))
        ))]
        canary: None,
    })
}

pub(super) fn client_environment(
    adapter: &str,
) -> Result<BTreeMap<String, String>, super::claims::Refusal> {
    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
    if let Some(fixture) = CONSOLE_FIXTURE.get() {
        let environment = fixture
            .live_acp
            .as_ref()
            .filter(|vendor| vendor.adapter == adapter)
            .map_or(&fixture.environment, |vendor| &vendor.environment);
        return Ok(environment.clone());
    }
    let mut environment: BTreeMap<String, String> = std::env::vars_os()
        .filter_map(|(key, value)| {
            let key = key.into_string().ok()?;
            if !admitted_variable(adapter, &key.to_ascii_uppercase()) {
                return None;
            }
            value.into_string().ok().map(|value| (key, value))
        })
        .collect();
    if adapter == "copilot" {
        environment.insert("COPILOT_ENABLE_TGREP".into(), "0".into());
    }
    let key = match adapter {
        "claude" => Some("CLAUDE_CONFIG_DIR"),
        "codex" => Some("CODEX_HOME"),
        "copilot" => Some("COPILOT_HOME"),
        _ => None,
    };
    if let Some(key) = key
        && let Some(value) = std::env::var_os(key)
    {
        let dir = checked_profile(Path::new(&value))?;
        environment.insert(key.into(), dir);
    }
    Ok(environment)
}

/// Whether one inherited variable, named in upper case, reaches the client.
fn admitted_variable(adapter: &str, upper: &str) -> bool {
    let credential = matches!(
        (adapter, upper),
        (
            "claude",
            "ANTHROPIC_API_KEY" | "ANTHROPIC_AUTH_TOKEN" | "CLAUDE_CODE_OAUTH_TOKEN"
        ) | ("codex", "OPENAI_API_KEY" | "CODEX_API_KEY")
            | (
                "copilot",
                "COPILOT_GITHUB_TOKEN" | "GH_TOKEN" | "GITHUB_TOKEN"
            )
    );
    let posix_profile = cfg!(unix)
        && matches!(
            upper,
            "HOME"
                | "USER"
                | "LOGNAME"
                | "TMPDIR"
                | "LANG"
                | "LC_ALL"
                | "XDG_CONFIG_HOME"
                | "XDG_DATA_HOME"
                | "XDG_STATE_HOME"
                | "XDG_CACHE_HOME"
                | "XDG_RUNTIME_DIR"
        );
    // Windows expands system and shared-data folders from the child environment.
    let windows_profile =
        cfg!(windows) && matches!(upper, "SYSTEMDRIVE" | "PROGRAMDATA" | "ALLUSERSPROFILE");
    // Copilot falls back to the GitHub CLI sign-in (`gh auth token`) and finds
    // `gh.exe` through the executable extensions in PATHEXT. Without it the
    // signed-in account is invisible and ACP refuses with "Authentication required".
    let copilot_sign_in_lookup = cfg!(windows) && adapter == "copilot" && upper == "PATHEXT";
    credential
        || posix_profile
        || windows_profile
        || copilot_sign_in_lookup
        || matches!(
            upper,
            "APPDATA"
                | "LOCALAPPDATA"
                | "USERPROFILE"
                | "HOMEDRIVE"
                | "HOMEPATH"
                | "SYSTEMROOT"
                | "WINDIR"
                | "COMSPEC"
                | "PATH"
                | "TEMP"
                | "TMP"
                | "GIT_CEILING_DIRECTORIES"
        )
}

pub(super) fn checked_profile(path: &Path) -> Result<String, super::claims::Refusal> {
    const INVALID: &str = "workbench_client_profile_unavailable";
    let path = airk_process::user_folders::checked(path.to_owned()).map_err(|_| INVALID)?;
    if path
        .components()
        .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return Err(INVALID);
    }
    let directory = airk_process::directory::OpenedDirectory::open(&path).map_err(|_| INVALID)?;
    airk_ipc::endpoint::require_protected_parent_handle(directory.as_file())
        .map_err(|_| INVALID)?;
    path.into_os_string().into_string().map_err(|_| INVALID)
}

fn account_refusal(account: &Value) -> Option<super::claims::Refusal> {
    if !account.is_object() {
        return Some(auth::AUTH_UNAVAILABLE);
    }
    let reported = |field: &str| {
        account[field]
            .as_str()
            .is_some_and(|value| !value.trim().is_empty() && !matches!(value, "none" | "unknown"))
    };
    if account["loggedIn"] == false {
        return Some(auth::NOT_SIGNED_IN);
    }
    if account["loggedIn"] == true
        || ["subscriptionType", "tokenSource", "apiKeySource"]
            .into_iter()
            .any(reported)
        || matches!(
            account["apiProvider"].as_str(),
            Some("bedrock" | "vertex" | "foundry")
        )
    {
        return None;
    }
    if account["apiProvider"] == "firstParty" {
        Some(auth::NOT_SIGNED_IN)
    } else {
        Some(auth::AUTH_UNAVAILABLE)
    }
}

#[cfg(test)]
#[test]
fn workbench_claude_send_accepts_non_subscription_authentication() {
    for account in [
        json!({"apiProvider":"firstParty","subscriptionType":"max"}),
        json!({"apiProvider":"firstParty","apiKeySource":"ANTHROPIC_API_KEY"}),
        json!({"apiProvider":"firstParty","tokenSource":"oauth"}),
        json!({"apiProvider":"bedrock"}),
    ] {
        assert_eq!(account_refusal(&account), None);
    }
    assert_eq!(
        account_refusal(&json!({"apiProvider":"firstParty","apiKeySource":"none"})),
        Some(auth::NOT_SIGNED_IN)
    );
    assert_eq!(account_refusal(&Value::Null), Some(auth::AUTH_UNAVAILABLE));
}

impl Launch {
    pub fn account_refusal(&self, account: &Value) -> Option<super::claims::Refusal> {
        self.require_account
            .then(|| account_refusal(account))
            .flatten()
    }

    fn arguments(&self, mode: EditMode, history: &History) -> Vec<String> {
        #[cfg(test)]
        if let Some(args) = &self.fixture_args {
            return args.clone();
        }
        if self.codex {
            return codex::arguments();
        }
        if let Some(client) = self.acp {
            return client.arguments(mode);
        }
        let (permission, tools) = match mode {
            EditMode::FullAccess => ("bypassPermissions", "Read,Glob,Grep,Edit,Write,Bash"),
            EditMode::Automatic => ("acceptEdits", "Read,Glob,Grep,Edit,Write"),
            EditMode::AskBeforeEditing => ("manual", "Read,Glob,Grep,Edit,Write"),
            EditMode::ReadOnly => ("plan", "Read,Glob,Grep"),
        };
        let mut args: Vec<String> = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--replay-user-messages",
            "--permission-prompts",
            "host",
            "--permission-prompt-tool",
            "stdio",
            "--safe-mode",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--tools",
            tools,
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        if mode == EditMode::FullAccess {
            args.push("--dangerously-skip-permissions".into());
        } else {
            args.extend(["--restricted", "--permission-mode", permission].map(str::to_owned));
        }
        #[cfg(any(test, feature = "test-support"))]
        if self.canary.is_some() {
            let tools = args.iter().position(|arg| arg == "--tools").unwrap();
            args[tools + 1].clear();
            args.extend(
                [
                    "--model=claude-haiku-5-5",
                    "--max-turns=1",
                    "--max-budget-usd=0.25",
                ]
                .map(str::to_owned),
            );
        }
        match history {
            History::Fresh => args.push("--no-session-persistence".into()),
            History::Resume { vendor_session_id } => {
                args.push(format!("--resume={vendor_session_id}"));
            }
        }
        args
    }
}

/// Claude's `--safe-mode` keeps only in-process `sdk` MCP servers, so the
/// stdio `airk-child` coordinator server never loads. Until the 1.9.x design
/// lands, a Claude turn refuses Workbench children with this typed reason.
pub(super) const CHILDREN_UNAVAILABLE: &str = "workbench_claude_children_unavailable";

fn attach_coordinator(
    launch: &Launch,
    args: &mut Vec<String>,
    locator: &str,
) -> anyhow::Result<()> {
    use super::children::mcp::{self, SERVER, TOOLS};
    #[cfg(test)]
    if launch.fixture_args.is_some() {
        return Ok(());
    }
    let copilot = launch.acp == Some(acp::Client::Copilot);
    anyhow::ensure!(
        launch.acp.is_none() || copilot,
        "unqualified coordinator adapter"
    );
    let executable = std::env::current_exe()?.canonicalize()?;
    let config = mcp::configuration(&executable, locator, copilot).to_string();
    if copilot {
        let filter = args
            .iter()
            .position(|arg| arg == "--available-tools")
            .ok_or_else(|| anyhow::anyhow!("Copilot tool filter unavailable"))?;
        for (name, _) in TOOLS {
            args[filter + 1].push_str(&format!(",{SERVER}-{name}"));
            args.push(format!("--allow-tool={SERVER}({name})"));
        }
        args.push("--disable-mcp-server=computer-use".into());
        args.push(format!("--additional-mcp-config={config}"));
    } else {
        let names = TOOLS
            .map(|(name, _)| format!("mcp__{SERVER}__{name}"))
            .join(",");
        args.extend([
            "--mcp-config".into(),
            config,
            "--allowedTools".into(),
            names,
        ]);
    }
    Ok(())
}

fn attach_evidence(
    launch: &Launch,
    args: &mut Vec<String>,
    config: super::evidence_mcp::Configuration,
) -> anyhow::Result<Option<Value>> {
    use super::evidence_mcp::SERVER;
    if launch.codex {
        let option = args
            .iter_mut()
            .find(|arg| arg.as_str() == "mcp_servers={}")
            .ok_or_else(|| anyhow::anyhow!("Codex MCP isolation option unavailable"))?;
        *option = config.codex();
    } else if let Some(client) = launch.acp {
        if client == acp::Client::Copilot {
            let flag = args
                .iter()
                .position(|arg| arg == "--available-tools")
                .ok_or_else(|| anyhow::anyhow!("Copilot tool filter unavailable"))?;
            for tool in airk_core::tool_names::MCP_TOOLS {
                args[flag + 1].push_str(&format!(",{SERVER}-{tool}"));
                args.push(format!("--allow-tool={SERVER}({tool})"));
            }
        }
        return Ok(Some(config.acp()));
    } else {
        attach_claude_evidence(args, config.claude())?;
    }
    Ok(None)
}

/// Claude runs with `--safe-mode`, which keeps only in-process `sdk` MCP
/// servers. The host serves the turn connection over the control channel.
fn attach_claude_evidence(args: &mut Vec<String>, server: Value) -> anyhow::Result<()> {
    use super::evidence_mcp::{Configuration, SERVER};
    if let Some(flag) = args.iter().position(|arg| arg == "--mcp-config") {
        let mut servers: Value = serde_json::from_str(&args[flag + 1])?;
        servers["mcpServers"][SERVER] = server;
        args[flag + 1] = servers.to_string();
    } else {
        args.extend([
            "--mcp-config".into(),
            json!({"mcpServers":{SERVER:server}}).to_string(),
        ]);
    }
    let tools = Configuration::claude_tools();
    if let Some(flag) = args.iter().position(|arg| arg == "--allowedTools") {
        args[flag + 1].push(',');
        args[flag + 1].push_str(&tools);
    } else {
        args.extend(["--allowedTools".into(), tools]);
    }
    Ok(())
}

pub(super) enum Event {
    Frame(Value),
    Written { response_id: String },
    Diagnostic(agent_feedback::Diagnostic),
    StdoutClosed,
    WriterClosed,
}

struct PendingWrite {
    frame: Value,
    response_id: Option<String>,
}

pub(super) struct Link {
    child: AtomicJobChild,
    job: std::sync::Arc<ChildJob>,
    tx: Option<SyncSender<PendingWrite>>,
    rx: Receiver<Event>,
    import_wait: std::sync::Arc<AtomicBool>,
    diagnostics_closed: std::sync::Arc<AtomicBool>,
    evidence_endpoint: Option<super::evidence_mcp::Endpoint>,
    sdk_evidence: Option<super::evidence_mcp::SdkServer>,
    acp_evidence: Option<Value>,
    diagnostic: std::sync::Arc<Mutex<Option<agent_feedback::Diagnostic>>>,
}

impl Link {
    pub fn spawn_help(launch: &Launch, args: Vec<String>) -> anyhow::Result<Self> {
        #[cfg(test)]
        let args = launch.fixture_args.clone().unwrap_or(args);
        let mut environment = launch.environment.clone();
        environment.retain(|key, _| {
            !matches!(
                key.to_ascii_uppercase().as_str(),
                "ANTHROPIC_AUTH_TOKEN" | "CLAUDE_CODE_OAUTH_TOKEN"
            )
        });
        Self::spawn_command(launch, args, environment, None, None)
    }

    pub fn spawn_in(
        launch: &Launch,
        mode: EditMode,
        history: &History,
        containment: Option<(&ChildJob, std::sync::Arc<ChildJob>)>,
        coordinator: Option<&str>,
        evidence: Option<super::recording::EvidenceRelay>,
    ) -> anyhow::Result<Self> {
        let mut args = launch.arguments(mode, history);
        let mut environment = launch.environment.clone();
        if let Some(locator) = coordinator {
            attach_coordinator(launch, &mut args, locator)?;
            environment.insert(super::children::pipe::LOCATOR.into(), locator.into());
        }
        Self::spawn_command(launch, args, environment, containment, evidence)
    }

    fn spawn_command(
        launch: &Launch,
        mut args: Vec<String>,
        mut environment: BTreeMap<String, String>,
        containment: Option<(&ChildJob, std::sync::Arc<ChildJob>)>,
        evidence: Option<super::recording::EvidenceRelay>,
    ) -> anyhow::Result<Self> {
        if launch.acp == Some(acp::Client::Copilot) {
            environment.insert(
                "COPILOT_CLI_DISABLE_WEBSOCKET_RESPONSES".into(),
                "true".into(),
            );
        }
        let (outer, job) = match containment {
            Some((outer, leaf)) => (Some(outer), leaf),
            None => (None, std::sync::Arc::new(ChildJob::unassigned()?)),
        };
        let mut acp_evidence = None;
        let mut sdk_evidence = None;
        let evidence_endpoint = match evidence {
            Some(relay) if !launch.codex && launch.acp.is_none() => {
                // The libtest fixture takes its own fixed arguments.
                #[cfg(test)]
                let attach = launch.fixture_args.is_none();
                #[cfg(not(test))]
                let attach = true;
                if attach {
                    attach_claude_evidence(
                        &mut args,
                        super::evidence_mcp::SdkServer::descriptor(),
                    )?;
                }
                sdk_evidence = Some(super::evidence_mcp::SdkServer::start(relay)?);
                None
            }
            Some(relay) => {
                let endpoint = super::evidence_mcp::bind(job.clone(), relay)?;
                let config = super::evidence_mcp::Configuration::for_endpoint(
                    endpoint.locator().to_owned(),
                )?;
                acp_evidence = attach_evidence(launch, &mut args, config)?;
                Some(endpoint)
            }
            None => None,
        };
        let mut child = if let Some(outer) = outer {
            job.spawn_guarded_nested_command(
                outer,
                &launch.executable,
                &args,
                &launch.cwd,
                &environment,
            )?
        } else {
            job.spawn_guarded_command(&launch.executable, &args, &launch.cwd, &environment)?
        };
        anyhow::ensure!(child.assigned_to(&job)?, "agent job witness unavailable");
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow::anyhow!("agent stdin unavailable"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("agent stdout unavailable"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| anyhow::anyhow!("agent stderr unavailable"))?;
        // The libtest fixture reserves stderr for protocol frames and leaves
        // its test runner's stdout on the discarded diagnostics pipe.
        #[cfg(test)]
        let (stdout, stderr) = if launch
            .fixture_args
            .as_ref()
            .and_then(|args| args.first())
            .is_some_and(|arg| arg == "--ignored")
        {
            (stderr, stdout)
        } else {
            (stdout, stderr)
        };
        let (writer, writes) = mpsc::sync_channel(4);
        let (events, reader) = mpsc::sync_channel(OUTPUT_WINDOW);
        let writer_events = events.clone();
        #[cfg(any(test, feature = "test-support"))]
        let (input_audit, output_audit) = (launch.canary.clone(), launch.canary.clone());
        thread::Builder::new()
            .name("workbench-agent-stdin".into())
            .spawn(move || {
                write_loop(
                    stdin,
                    writes,
                    writer_events,
                    #[cfg(any(test, feature = "test-support"))]
                    input_audit,
                )
            })?;
        thread::Builder::new()
            .name("workbench-agent-stdout".into())
            .spawn(move || {
                read_loop(
                    stdout,
                    events,
                    #[cfg(any(test, feature = "test-support"))]
                    output_audit,
                )
            })?;
        let import_wait = std::sync::Arc::new(AtomicBool::new(false));
        let diagnostics_closed = std::sync::Arc::new(AtomicBool::new(false));
        let import_observer = import_wait.clone();
        let diagnostics_observer = diagnostics_closed.clone();
        let diagnostic = std::sync::Arc::new(Mutex::new(None));
        let diagnostic_observer = diagnostic.clone();
        let is_codex = launch.codex;
        thread::Builder::new()
            .name("workbench-agent-stderr".into())
            .spawn(move || {
                observe_stderr(stderr, is_codex, &import_observer, &diagnostic_observer);
                diagnostics_observer.store(true, Ordering::Release);
            })?;
        Ok(Self {
            child,
            job,
            tx: Some(writer),
            rx: reader,
            import_wait,
            diagnostics_closed,
            evidence_endpoint,
            sdk_evidence,
            acp_evidence,
            diagnostic,
        })
    }

    pub fn import_wait(&self) -> bool {
        self.import_wait.load(Ordering::Acquire)
    }

    pub fn diagnostics_closed(&self) -> bool {
        self.diagnostics_closed.load(Ordering::Acquire)
    }

    pub fn take_diagnostic(&self) -> Option<agent_feedback::Diagnostic> {
        self.diagnostic.lock().ok()?.take()
    }

    pub fn job_observer(&self) -> std::sync::Weak<ChildJob> {
        std::sync::Arc::downgrade(&self.job)
    }

    pub fn enqueue(&self, frame: Value, response_id: Option<String>) -> bool {
        let Some(tx) = &self.tx else {
            return false;
        };
        match tx.try_send(PendingWrite { frame, response_id }) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => false,
        }
    }

    pub fn close_input(&mut self) {
        self.tx.take();
    }

    pub fn take_events(&self) -> Vec<Event> {
        self.rx.try_iter().take(OUTPUT_WINDOW).collect()
    }

    pub fn observed_exit(&mut self) -> Option<airk_core::agent_assist::receipt::Termination> {
        use airk_core::agent_assist::receipt::Termination;
        let status = self.child.try_wait().ok()??;
        if let Some(code) = status.code() {
            return Some(Termination::Exit { code });
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            if let Some(number) = status
                .signal()
                .and_then(|signal| u16::try_from(signal).ok())
            {
                return Some(Termination::Signal { number });
            }
        }
        Some(Termination::Unknown)
    }

    pub fn acp_evidence(&self) -> Option<&Value> {
        self.acp_evidence.as_ref()
    }

    pub fn revoke_evidence(&mut self) {
        if let Some(endpoint) = &self.evidence_endpoint {
            endpoint.revoke();
        }
        if let Some(server) = &self.sdk_evidence {
            server.revoke();
        }
    }

    /// Queues a Claude in-process MCP message for the turn connection.
    pub fn serve_evidence(&self, frame: &Value, calls_open: bool) -> bool {
        self.sdk_evidence
            .as_ref()
            .is_some_and(|server| server.accept(frame, calls_open))
    }

    pub fn take_evidence_replies(&self) -> Vec<Value> {
        self.sdk_evidence
            .as_ref()
            .map(super::evidence_mcp::SdkServer::take_replies)
            .unwrap_or_default()
    }

    pub fn serves_sdk_evidence(&self) -> bool {
        self.sdk_evidence.is_some()
    }

    pub fn drain(&mut self) -> bool {
        self.job
            .terminate_and_wait(Duration::from_millis(10))
            .is_ok()
            && self.child.try_wait().is_ok_and(|status| status.is_some())
    }

    #[cfg(all(windows, test))]
    pub fn members(&self) -> Vec<u32> {
        self.job.member_pids().unwrap()
    }
}

fn observe_stderr(
    stderr: impl Read,
    is_codex: bool,
    import_wait: &AtomicBool,
    latest: &Mutex<Option<agent_feedback::Diagnostic>>,
) {
    let mut reader = BufReader::new(stderr);
    loop {
        let mut bytes = Vec::new();
        match reader
            .by_ref()
            .take((MAX_LINE + 1) as u64)
            .read_until(b'\n', &mut bytes)
        {
            Ok(0) | Err(_) => break,
            Ok(_) if bytes.len() > MAX_LINE => {
                let _ = io::copy(&mut reader, &mut io::sink());
                break;
            }
            Ok(_) => {
                let line = String::from_utf8_lossy(&bytes);
                if is_codex && codex::state_import_wait(&line) {
                    import_wait.store(true, Ordering::Release);
                }
                if let Some(next) = agent_feedback::Diagnostic::read(&line, None)
                    && let Ok(mut prior) = latest.lock()
                    && (next.actionable() || prior.as_ref().is_none_or(|old| !old.actionable()))
                {
                    *prior = Some(next);
                }
            }
        }
    }
}

fn read_loop(
    stdout: impl Read,
    events: SyncSender<Event>,
    #[cfg(any(test, feature = "test-support"))] audit: Option<Canary>,
) {
    let mut reader = BufReader::new(stdout);
    loop {
        let mut bytes = Vec::new();
        let count = reader
            .by_ref()
            .take((MAX_LINE + 1) as u64)
            .read_until(b'\n', &mut bytes);
        match count {
            Ok(1..=MAX_LINE) => {
                let Ok(frame) = serde_json::from_slice::<Value>(&bytes) else {
                    let line = String::from_utf8_lossy(&bytes);
                    if !line.trim_start().starts_with(['{', '['])
                        && let Some(note) = agent_feedback::Diagnostic::read(&line, None)
                    {
                        let _ = events.send(Event::Diagnostic(note));
                    }
                    break;
                };
                if bytes.last() != Some(&b'\n') {
                    break;
                }
                #[cfg(any(test, feature = "test-support"))]
                if let Some(audit) = &audit
                    && frame["type"] == "result"
                {
                    audit.lock().unwrap().result = Some(json!({
                        "total_cost_usd":frame["total_cost_usd"],"usage":frame["usage"],
                        "modelUsage":frame["modelUsage"],"is_error":frame["is_error"],
                        "num_turns":frame["num_turns"],"result":frame["result"],
                    }));
                }
                if events.send(Event::Frame(frame)).is_err() {
                    return;
                }
            }
            _ => break,
        }
    }
    let _ = events.send(Event::StdoutClosed);
}

fn write_loop(
    mut stdin: impl Write,
    writes: Receiver<PendingWrite>,
    events: SyncSender<Event>,
    #[cfg(any(test, feature = "test-support"))] audit: Option<Canary>,
) {
    for pending in writes {
        let Ok(data) = serde_json::to_vec(&pending.frame) else {
            break;
        };
        if data.len() >= MAX_LINE
            || stdin.write_all(&data).is_err()
            || stdin.write_all(b"\n").is_err()
            || stdin.flush().is_err()
        {
            break;
        }
        #[cfg(all(windows, debug_assertions, feature = "test-support"))]
        match pending.frame["method"].as_str() {
            Some("initialize") => observe_i4_acp_frame("sent", "initialize"),
            Some("session/new") => {
                observe_i4_acp_frame("sent", "session/new");
                match pending.frame["params"]["mcpServers"].as_array() {
                    Some(servers) if servers.is_empty() => {
                        observe_i4_acp(I4AcpObservation::EmptyMcpSent);
                    }
                    Some(_) => observe_i4_acp(I4AcpObservation::DescriptorSent),
                    None => {}
                }
            }
            Some("session/prompt") => {
                observe_i4_acp_frame("sent", "session/prompt");
                observe_i4_acp(I4AcpObservation::PromptSent);
            }
            _ => {}
        }
        #[cfg(any(test, feature = "test-support"))]
        if let Some(audit) = &audit
            && pending.frame["type"] == "user"
        {
            audit.lock().unwrap().input.push(data);
        }
        if let Some(response_id) = pending.response_id
            && events.send(Event::Written { response_id }).is_err()
        {
            return;
        }
    }
    let _ = events.send(Event::WriterClosed);
}

/// Claude reports manual mode as "default" in control and system frames.
pub(super) fn reported_permission_mode(mode: EditMode) -> &'static str {
    match mode {
        EditMode::FullAccess => "bypassPermissions",
        EditMode::Automatic => "acceptEdits",
        EditMode::AskBeforeEditing => "default",
        EditMode::ReadOnly => "plan",
    }
}

pub(super) fn initialize(id: &str) -> Value {
    json!({"type":"control_request","request_id":id,"request":{"subtype":"initialize"}})
}

pub(super) fn interrupt(id: &str) -> Value {
    json!({"type":"control_request","request_id":id,"request":{"subtype":"interrupt"}})
}

pub(super) fn turn_content(packet: &airk_core::workbench_packet::TurnRequest) -> Vec<String> {
    let mut content = vec![packet.prompt().to_owned()];
    if !packet.history().is_empty() {
        content.push(json!({"history":packet.history()}).to_string());
    }
    if let Some(skill) = packet.skill() {
        content.push(json!({"skill":skill}).to_string());
    }
    if !packet.attachment_bytes().is_empty() {
        let attachment =
            std::str::from_utf8(packet.attachment_bytes()).expect("TurnRequest stores UTF-8");
        content.push(attachment.to_owned());
    }
    content
}

pub(super) fn user_message(id: &str, content: Vec<String>) -> Value {
    let blocks: Vec<_> = content
        .into_iter()
        .map(|text| json!({"type":"text","text":text}))
        .collect();
    json!({
        "type":"user","uuid":id,"session_id":"","parent_tool_use_id":null,
        "message":{"role":"user","content":blocks},
    })
}

pub(super) fn permission_reply(request_id: &str, input: &Value, allow: bool) -> Value {
    let decision = if allow {
        json!({"behavior":"allow","updatedInput":input})
    } else {
        json!({"behavior":"deny","message":"Declined in Workbench."})
    };
    json!({
        "type":"control_response",
        "response":{"subtype":"success","request_id":request_id,"response":decision},
    })
}

#[cfg(test)]
mod tests {
    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
    #[test]
    fn workbench_console_fixture_pins_profiles_and_omits_provider_credentials() {
        use super::console_fixture_environment;
        let folder = tempfile::tempdir().unwrap();
        let private = folder.path().join("private");
        let outside = folder.path().join("other");
        for dir in [&private, &outside] {
            airk_ipc::endpoint::create_root(dir).unwrap();
        }
        assert!(super::checked_profile(&outside).is_ok());
        let private = private.canonicalize().unwrap();
        assert!(
            console_fixture_environment(
                &private,
                [("CODEX_HOME".into(), outside.into_os_string())].into_iter()
            )
            .is_err()
        );
        let vars = [
            ("CLAUDE_CONFIG_DIR".into(), private.clone().into_os_string()),
            ("ANTHROPIC_API_KEY".into(), "fixture-only".into()),
            ("OPENAI_API_KEY".into(), "fixture-only".into()),
        ];
        let env = console_fixture_environment(&private, vars.into_iter()).unwrap();
        assert_eq!(env["CODEX_HOME"], private.to_str().unwrap());
        assert_eq!(env["CLAUDE_CONFIG_DIR"], env["USERPROFILE"]);
        assert!(!env.contains_key("OPENAI_API_KEY") && !env.contains_key("ANTHROPIC_API_KEY"));
    }

    use super::*;

    #[test]
    fn only_copilot_receives_pathext_for_its_github_cli_sign_in() {
        assert_eq!(admitted_variable("copilot", "PATHEXT"), cfg!(windows));
        for adapter in ["claude", "codex", "grok", "antigravity", "gemini"] {
            assert!(!admitted_variable(adapter, "PATHEXT"), "{adapter}");
        }
        // The admission stays narrow: nearby Windows variables remain stripped.
        for name in [
            "USERNAME",
            "PROGRAMFILES",
            "COMPUTERNAME",
            "OS",
            "GH_CONFIG_DIR",
        ] {
            assert!(!admitted_variable("copilot", name), "{name}");
        }
        assert!(admitted_variable("copilot", "PATH"));
        assert!(admitted_variable("copilot", "GH_TOKEN"));
        assert!(!admitted_variable("claude", "GH_TOKEN"));
    }

    fn base_launch(acp: Option<acp::Client>) -> Launch {
        Launch {
            executable: std::env::current_exe().unwrap(),
            cwd: std::env::current_dir().unwrap(),
            environment: BTreeMap::new(),
            content: Vec::new(),
            require_account: false,
            acp,
            codex: false,
            fixture_args: None,
            canary: None,
        }
    }

    #[test]
    fn copilot_http_override_reaches_only_the_acp_child() {
        let key = "COPILOT_CLI_DISABLE_WEBSOCKET_RESPONSES";
        let parent_value = std::env::var_os(key);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let (reaper, owner) = {
            // The libtest image is the fake agent. Only the package's real
            // binary handles the private reaper role. Cargo can place libtest
            // in deps/ or in a build-script output below the same profile.
            let reaper = std::env::current_exe()
                .unwrap()
                .ancestors()
                .find(|directory| directory.join(".cargo-lock").is_file())
                .expect("Cargo test profile")
                .join("airk")
                .canonicalize()
                .expect("build the airkctl package tests with the airk binary");
            let owner = ChildJob::with_reaper(reaper.clone()).unwrap();
            (reaper, owner)
        };
        for (client, codex, expected) in [
            (Some(acp::Client::Copilot), false, json!([[key, "true"]])),
            (Some(acp::Client::Grok), false, json!([])),
            (Some(acp::Client::Antigravity), false, json!([])),
            (None, true, json!([])),
            (None, false, json!([])),
        ] {
            let mut launch = base_launch(client);
            launch.codex = codex;
            launch
                .environment
                .extend(std::env::vars().filter(|(name, _)| {
                    matches!(name.to_ascii_uppercase().as_str(), "SYSTEMROOT" | "WINDIR")
                }));
            launch.fixture_args = Some(
                [
                    "--ignored",
                    "--exact",
                    "workbench::claude::tests::observe_copilot_http_override",
                    "--nocapture",
                ]
                .map(str::to_owned)
                .into(),
            );
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let containment = Some((
                &owner,
                std::sync::Arc::new(ChildJob::with_reaper(reaper.clone()).unwrap()),
            ));
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            let containment = None;
            let link = Link::spawn_in(
                &launch,
                EditMode::FullAccess,
                &History::Fresh,
                containment,
                None,
                None,
            )
            .unwrap();
            assert!(link.enqueue(json!({}), None));
            let Ok(Event::Frame(actual)) = link.rx.recv_timeout(Duration::from_secs(5)) else {
                panic!("missing child environment observation for {client:?}, Codex={codex}");
            };
            assert_eq!(actual, expected, "{client:?}, Codex={codex}");
        }
        assert_eq!(std::env::var_os(key), parent_value);
    }

    #[test]
    #[ignore = "launched by the Workbench adapter environment process test"]
    fn observe_copilot_http_override() {
        assert_ne!(std::io::stdin().read_line(&mut String::new()).unwrap(), 0);
        let variables: Vec<_> = std::env::vars()
            .filter(|(name, _)| {
                name.eq_ignore_ascii_case("COPILOT_CLI_DISABLE_WEBSOCKET_RESPONSES")
            })
            .collect();
        eprintln!("{}", json!(variables));
    }

    #[test]
    fn full_access_uses_each_native_bypass_without_enabling_subagents() {
        for (client, flag, tools_flag) in [
            (None, "--dangerously-skip-permissions", "--tools"),
            (
                Some(acp::Client::Copilot),
                "--allow-all",
                "--available-tools",
            ),
        ] {
            let launch = base_launch(client);
            let args = launch.arguments(EditMode::FullAccess, &History::Fresh);
            assert!(args.iter().any(|arg| arg == flag));
            assert!(
                !args
                    .iter()
                    .any(|arg| arg == "--restricted" || arg.contains("airk-child"))
            );
            let tools = flag_value(&args, tools_flag).to_ascii_lowercase();
            assert!(tools.split(',').any(|name| name == "bash"));
            assert!(
                !tools
                    .split(',')
                    .any(|name| matches!(name, "agent" | "task"))
            );
            let ask = launch.arguments(EditMode::AskBeforeEditing, &History::Fresh);
            assert!(!ask.iter().any(|arg| arg == flag));
        }
    }

    fn flag_value<'a>(args: &'a [String], flag: &str) -> &'a str {
        let index = args.iter().position(|arg| arg == flag).unwrap();
        &args[index + 1]
    }

    /// Claude Code 2.1.330 safe mode drops every MCP server whose type is
    /// not `sdk`. The 1.8.220 gate turns had no AIRK tools for that reason.
    #[test]
    fn claude_turn_connection_survives_safe_mode_in_every_edit_mode() -> anyhow::Result<()> {
        for mode in [
            EditMode::FullAccess,
            EditMode::Automatic,
            EditMode::AskBeforeEditing,
            EditMode::ReadOnly,
        ] {
            let mut args = base_launch(None).arguments(mode, &History::Fresh);
            assert!(args.iter().any(|arg| arg == "--safe-mode"), "{mode:?}");
            attach_claude_evidence(
                &mut args,
                super::super::evidence_mcp::SdkServer::descriptor(),
            )?;
            let config: Value = serde_json::from_str(flag_value(&args, "--mcp-config"))?;
            assert_eq!(
                config,
                json!({"mcpServers":{"airk-workbench":{"type":"sdk","name":"airk-workbench"}}}),
                "{mode:?}"
            );
            assert_eq!(
                flag_value(&args, "--allowedTools"),
                "mcp__airk-workbench__find_code,mcp__airk-workbench__related_code,\
                 mcp__airk-workbench__airk_help,mcp__airk-workbench__trail_query,\
                 mcp__airk-workbench__read_work,mcp__airk-workbench__read_document",
                "{mode:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn claude_init_must_report_the_connected_turn_server() {
        use super::super::evidence_mcp::claude_init_connected;
        let init = |servers: Value| json!({"type":"system","subtype":"init","mcp_servers":servers});
        assert!(claude_init_connected(&init(
            json!([{"name":"airk-workbench","status":"connected"}])
        )));
        for servers in [
            json!([]),
            json!([{"name":"airk-workbench","status":"failed"}]),
            json!([{"name":"airk-workbench","status":"pending"}]),
            json!([{"name":"other","status":"connected"}]),
            Value::Null,
        ] {
            assert!(!claude_init_connected(&init(servers.clone())), "{servers}");
        }
    }

    #[test]
    fn child_mcp_attaches_only_the_exact_vendor_coordinator_flags() -> anyhow::Result<()> {
        let locator = "fixture-child-locator";
        let executable = serde_json::to_value(std::env::current_exe()?.canonicalize()?)?;
        for client in [None, Some(acp::Client::Copilot)] {
            let launch = base_launch(client);
            let mut args = launch.arguments(EditMode::AskBeforeEditing, &History::Fresh);
            // A normal or child launch uses this base directly. Claude keeps
            // strict mode even with zero configured MCP servers.
            assert!(!args.iter().any(|arg| {
                arg == "--mcp-config"
                    || arg == "--allowedTools"
                    || arg.starts_with("--additional-mcp-config=")
                    || arg.starts_with("--allow-tool=")
                    || arg.contains("airk-child")
            }));
            attach_coordinator(&launch, &mut args, locator)?;
            let config: Value = if client.is_none() {
                assert!(args.iter().any(|arg| arg == "--strict-mcp-config"));
                assert_eq!(
                    flag_value(&args, "--allowedTools"),
                    "mcp__airk-child__start,mcp__airk-child__send,mcp__airk-child__read,mcp__airk-child__wait,mcp__airk-child__stop,mcp__airk-child__list"
                );
                assert_eq!(flag_value(&args, "--tools"), "Read,Glob,Grep,Edit,Write");
                serde_json::from_str(flag_value(&args, "--mcp-config"))?
            } else {
                assert!(
                    args.iter()
                        .any(|arg| arg == "--disable-mcp-server=computer-use")
                );
                assert_eq!(
                    flag_value(&args, "--available-tools"),
                    "view,grep,glob,apply_patch,airk-child-start,airk-child-send,airk-child-read,airk-child-wait,airk-child-stop,airk-child-list"
                );
                let allow: Vec<_> = args
                    .iter()
                    .filter_map(|arg| arg.strip_prefix("--allow-tool="))
                    .collect();
                assert_eq!(
                    allow,
                    [
                        "airk-child(start)",
                        "airk-child(send)",
                        "airk-child(read)",
                        "airk-child(wait)",
                        "airk-child(stop)",
                        "airk-child(list)",
                    ]
                );
                let json = args
                    .iter()
                    .find_map(|arg| arg.strip_prefix("--additional-mcp-config="))
                    .unwrap();
                serde_json::from_str(json)?
            };
            let servers = config["mcpServers"].as_object().unwrap();
            assert_eq!(servers.len(), 1);
            let server = &servers["airk-child"];
            assert_eq!(server["command"], executable);
            assert_eq!(server["args"], json!(["workbench", "child-mcp"]));
            assert_eq!(server["env"], json!({"AIRK_WORKBENCH_CHILD_PIPE":locator}));
            if client.is_some() {
                assert_eq!(
                    server["tools"],
                    json!(["start", "send", "read", "wait", "stop", "list"])
                );
            }
        }
        Ok(())
    }
}
