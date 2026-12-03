// SPDX-License-Identifier: Apache-2.0
//! Claude Code's bounded, private NDJSON stream and its exact Windows job.
use super::{
    acp,
    protocol::{EditMode, History},
};
use crate::contract::workbench_admission::WorkbenchAdmissionBinding;
use airk_process::child_job::{AtomicJobChild, ChildJob};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, SyncSender, TrySendError},
    thread,
    time::Duration,
};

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
    pub require_subscription: bool,
    pub acp: Option<acp::Client>,
    pub profile: Option<std::sync::Arc<tempfile::TempDir>>,
    #[cfg(test)]
    pub fixture_args: Option<Vec<String>>,
    #[cfg(any(test, feature = "test-support"))]
    pub canary: Option<Canary>,
}

pub(super) const NATIVE_DESTINATION: &str = "Claude Code first-party subscription";
pub(super) const ADAPTER_VERSION: &str = "claude-stream/1";

pub(super) fn configured_executable(id: &str) -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from)?;
    if !appdata.is_absolute() {
        return None;
    }
    let relative = match id {
        "claude" => "npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe",
        "copilot" => {
            "npm/node_modules/@github/copilot/node_modules/@github/copilot-win32-x64/copilot.exe"
        }
        _ => return None,
    };
    let path = appdata.join(relative).canonicalize().ok()?;
    path.is_file().then_some(path)
}

pub(super) fn configured_route(adapter: &str) -> Option<(&'static str, &'static str)> {
    match adapter {
        "claude" => Some((ADAPTER_VERSION, NATIVE_DESTINATION)),
        "copilot" => Some((acp::ADAPTER_VERSION, acp::Client::Copilot.destination())),
        _ => None,
    }
}

pub(super) fn native_launch(
    binding: &WorkbenchAdmissionBinding,
) -> Result<Launch, super::claims::Refusal> {
    let unavailable = "workbench_route_unavailable";
    let acp = acp::Client::from_id(&binding.adapter_id);
    let (implementation, destination) = configured_route(&binding.adapter_id).ok_or(unavailable)?;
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
    let mut environment: BTreeMap<String, String> = std::env::vars_os()
        .filter_map(|(key, value)| {
            let key = key.into_string().ok()?;
            if !matches!(
                key.to_ascii_uppercase().as_str(),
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
                    | "CLAUDE_CONFIG_DIR"
                    | "GIT_CEILING_DIRECTORIES"
            ) {
                return None;
            }
            value.into_string().ok().map(|value| (key, value))
        })
        .collect();
    let profile = if acp.is_some() {
        let profile = tempfile::Builder::new()
            .prefix("airk-workbench-copilot-")
            .tempdir()
            .map_err(|_| unavailable)?;
        environment.insert(
            "COPILOT_HOME".into(),
            profile.path().to_str().ok_or(unavailable)?.into(),
        );
        environment.insert("COPILOT_ENABLE_TGREP".into(), "0".into());
        Some(std::sync::Arc::new(profile))
    } else {
        None
    };
    #[cfg(feature = "test-support")]
    let canary = super::standalone_canary::for_launch(&cwd).map_err(|_| unavailable)?;
    Ok(Launch {
        executable,
        cwd,
        environment,
        content: Vec::new(),
        require_subscription: true,
        acp,
        profile,
        #[cfg(test)]
        fixture_args: None,
        #[cfg(feature = "test-support")]
        canary,
        #[cfg(all(test, not(feature = "test-support")))]
        canary: None,
    })
}

impl Launch {
    pub fn verify_account(&self, account: &Value) -> bool {
        !self.require_subscription
            || account["apiProvider"] == "firstParty"
                && account["subscriptionType"]
                    .as_str()
                    .is_some_and(|kind| !kind.is_empty())
    }

    fn arguments(&self, mode: EditMode, history: &History) -> Vec<String> {
        #[cfg(test)]
        if let Some(args) = &self.fixture_args {
            return args.clone();
        }
        if self.acp == Some(acp::Client::Copilot) {
            return acp::copilot_arguments(mode);
        }
        let (mode, tools) = match mode {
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
            "--restricted",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--tools",
            tools,
            "--permission-mode",
            mode,
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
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

pub(super) enum Event {
    Frame(Value),
    Written { response_id: String },
    Closed,
}

struct PendingWrite {
    frame: Value,
    response_id: Option<String>,
}

pub(super) struct Link {
    child: AtomicJobChild,
    job: std::sync::Arc<ChildJob>,
    tx: SyncSender<PendingWrite>,
    rx: Receiver<Event>,
    _profile: Option<std::sync::Arc<tempfile::TempDir>>,
}

impl Link {
    pub fn spawn(launch: &Launch, mode: EditMode, history: &History) -> anyhow::Result<Self> {
        Self::spawn_in(launch, mode, history, None, None)
    }

    pub fn spawn_in(
        launch: &Launch,
        mode: EditMode,
        history: &History,
        containment: Option<(&ChildJob, std::sync::Arc<ChildJob>)>,
        coordinator: Option<&str>,
    ) -> anyhow::Result<Self> {
        let (outer, job) = match containment {
            Some((outer, leaf)) => (Some(outer), leaf),
            None => (None, std::sync::Arc::new(ChildJob::unassigned()?)),
        };
        let mut args = launch.arguments(mode, history);
        let mut environment = launch.environment.clone();
        if let Some(locator) = coordinator {
            attach_coordinator(launch, &mut args, locator)?;
            environment.insert(super::children::pipe::LOCATOR.into(), locator.into());
        }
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
        let (stdout, stderr) = if launch.fixture_args.is_some() {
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
        thread::Builder::new()
            .name("workbench-agent-stderr".into())
            .spawn(move || {
                let _ = io::copy(&mut &stderr, &mut io::sink());
            })?;
        Ok(Self {
            child,
            job,
            tx: writer,
            rx: reader,
            _profile: launch.profile.clone(),
        })
    }

    pub fn job_observer(&self) -> std::sync::Weak<ChildJob> {
        std::sync::Arc::downgrade(&self.job)
    }

    pub fn enqueue(&self, frame: Value, response_id: Option<String>) -> bool {
        match self.tx.try_send(PendingWrite { frame, response_id }) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => false,
        }
    }

    pub fn take_events(&self) -> Vec<Event> {
        self.rx.try_iter().take(OUTPUT_WINDOW).collect()
    }

    pub fn drain(&mut self) -> bool {
        self.job
            .terminate_and_wait(Duration::from_millis(10))
            .is_ok()
            && self.child.try_wait().is_ok_and(|status| status.is_some())
    }

    #[cfg(test)]
    pub fn members(&self) -> Vec<u32> {
        self.job.member_pids().unwrap()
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
            Ok(1..=MAX_LINE) if bytes.last() == Some(&b'\n') => {
                let Ok(frame) = serde_json::from_slice::<Value>(&bytes) else {
                    break;
                };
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
    let _ = events.send(Event::Closed);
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
    let _ = events.send(Event::Closed);
}

/// Claude reports manual mode as "default" in control and system frames.
pub(super) fn reported_permission_mode(mode: EditMode) -> &'static str {
    match mode {
        EditMode::Automatic => "acceptEdits",
        EditMode::AskBeforeEditing => "default",
        EditMode::ReadOnly => "plan",
    }
}

pub(super) fn initialize(id: &str) -> Value {
    json!({"type":"control_request","request_id":id,"request":{"subtype":"initialize"}})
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
    use super::*;

    fn base_launch(acp: Option<acp::Client>) -> Launch {
        Launch {
            executable: std::env::current_exe().unwrap(),
            cwd: std::env::current_dir().unwrap(),
            environment: BTreeMap::new(),
            content: Vec::new(),
            require_subscription: false,
            acp,
            profile: None,
            fixture_args: None,
            canary: None,
        }
    }

    fn flag_value<'a>(args: &'a [String], flag: &str) -> &'a str {
        let index = args.iter().position(|arg| arg == flag).unwrap();
        &args[index + 1]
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
                    "view,grep,glob,edit,create,airk-child-start,airk-child-send,airk-child-read,airk-child-wait,airk-child-stop,airk-child-list"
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
