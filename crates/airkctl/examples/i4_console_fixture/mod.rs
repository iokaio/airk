// SPDX-License-Identifier: Apache-2.0
//! Local stdio peer for explicitly confirmed role turns in the debug I4 example.
mod exporter;
mod roster;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    io::{BufRead, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Peer {
    Claude,
    Coordinator,
    Codex,
}

/// Set once the launch offered the per-turn AIRK server as an SDK server; the
/// init frame then reports it connected, as Claude Code 2.1.330 does.
static SDK_EVIDENCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn claude_peer(config: &std::ffi::OsStr, tools: &std::ffi::OsStr) -> Option<Peer> {
    if roster::verified_route(config, tools) {
        return Some(Peer::Coordinator);
    }
    let mut config: Value = serde_json::from_str(config.to_str()?).ok()?;
    let servers = config.get_mut("mcpServers")?.as_object_mut()?;
    // Claude Code safe mode keeps only in-process SDK servers, so the host
    // serves the per-turn AIRK tools over the control channel.
    let server = servers.remove("airk-workbench")?;
    if server != json!({"type":"sdk","name":"airk-workbench"}) {
        return None;
    }
    SDK_EVIDENCE.store(true, std::sync::atomic::Ordering::Relaxed);
    let evidence_tools = airk_core::tool_names::MCP_TOOLS
        .map(|tool| format!("mcp__airk-workbench__{tool}"))
        .join(",");
    let tools = tools.to_str()?;
    if servers.is_empty() {
        return (tools == evidence_tools).then_some(Peer::Claude);
    }
    let coordinator_tools = tools
        .strip_suffix(evidence_tools.as_str())?
        .strip_suffix(',')?;
    roster::verified_route(
        std::ffi::OsStr::new(&config.to_string()),
        std::ffi::OsStr::new(coordinator_tools),
    )
    .then_some(Peer::Coordinator)
}

fn codex_evidence(option: &str) -> bool {
    let Ok(executable) = std::env::current_exe().and_then(|path| path.canonicalize()) else {
        return false;
    };
    let command = json!(executable);
    let prefix = format!(
        "mcp_servers={{ airk-workbench={{ command={command}, args=[\"workbench\",\"evidence-mcp\"], env={{ AIRK_WORKBENCH_EVIDENCE_PIPE="
    );
    option
        .strip_prefix(&prefix)
        .and_then(|arg| arg.strip_suffix(" } } }"))
        .and_then(|arg| serde_json::from_str::<String>(arg).ok())
        .is_some_and(|locator| fixture_locator(&locator))
}

fn fixture_locator(locator: &str) -> bool {
    let mut parts = locator.splitn(3, ':');
    locator.len() <= 160
        && parts
            .next()
            .and_then(|pid| pid.parse::<u32>().ok())
            .is_some()
        && parts
            .next()
            .and_then(|time| time.parse::<u64>().ok())
            .is_some()
        && parts
            .next()
            .is_some_and(|pipe| pipe.starts_with(r"\\.\pipe\airk-1.4-wb-child-"))
}

impl Peer {
    pub fn arguments(args: &[std::ffi::OsString]) -> Option<Self> {
        let claude = "-p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --replay-user-messages --permission-prompts host --permission-prompt-tool stdio --safe-mode --strict-mcp-config --disable-slash-commands --tools Read,Glob,Grep,Edit,Write --restricted --permission-mode manual --no-session-persistence";
        let codex = "-c features.multi_agent=false -c features.multi_agent_v2=false -c mcp_servers={} -c sandbox_workspace_write.writable_roots=[] -c sandbox_workspace_write.network_access=false -c sandbox_workspace_write.exclude_tmpdir_env_var=true -c sandbox_workspace_write.exclude_slash_tmp=true app-server --listen stdio://";
        if let [base @ .., flag, config, allowed, tools] = args
            && flag == "--mcp-config"
            && allowed == "--allowedTools"
            && base
                .iter()
                .map(|arg| arg.to_str())
                .eq(claude.split_ascii_whitespace().map(Some))
        {
            return claude_peer(config, tools);
        }
        if args
            .iter()
            .map(|arg| arg.to_str())
            .eq(claude.split_ascii_whitespace().map(Some))
        {
            return Some(Self::Claude);
        }
        let options: Vec<_> = codex.split_ascii_whitespace().collect();
        (args.len() == options.len()
            && args.iter().zip(options).all(|(actual, expected)| {
                actual == expected
                    || (expected == "mcp_servers={}" && actual.to_str().is_some_and(codex_evidence))
            }))
        .then_some(Self::Codex)
    }

    pub fn verify_profile(root: &Path) -> Result<()> {
        let private = root.join("tmp").canonicalize()?;
        ensure!(
            private.parent() == Some(root.canonicalize()?.as_path()),
            "I4 profile escaped the installation"
        );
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
            let selected = std::env::var_os(key).context("missing isolated profile")?;
            ensure!(
                Path::new(&selected).canonicalize()? == private,
                "external fixture profile"
            );
        }
        Ok(())
    }

    pub fn run(self, root: &Path) -> Result<()> {
        let file = root.join("console-role-folders.json");
        airk_ipc::endpoint::require_owner_private(&file)?;
        let folders: [PathBuf; 2] = serde_json::from_slice(&std::fs::read(&file)?)?;
        let cwd = std::env::current_dir()?.canonicalize()?;
        let installation = root.parent().context("I4 owner")?.canonicalize()?;
        let temporary = installation.parent().context("fixture TEMP")?;
        let catalog = cwd.parent().context("fixture catalog")?;
        let container = catalog.parent().context("fixture source container")?;
        let fixture_name = container
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix("airk-private-fixture-"));
        ensure!(
            !container.starts_with(&installation)
                && container
                    .parent()
                    .is_some_and(|parent| parent.starts_with(temporary))
                && catalog.ends_with("private")
                && fixture_name.is_some_and(|name| {
                    name.len() == 32 && name.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
                && folders.iter().any(|dir| dir == &cwd),
            "expected a registered role folder in the private source fixture"
        );
        let _catalog = airk_process::directory::OpenedDirectory::open(catalog)?;
        let _source = airk_process::directory::OpenedDirectory::open(&cwd)?;
        airk_ipc::endpoint::require_owner_private(catalog)?;
        airk_ipc::endpoint::require_owner_private(&cwd)?;
        let mut input = std::io::stdin().lock();
        let mut out = std::io::stdout().lock();
        let session = "local-role-session";
        match self {
            Self::Claude | Self::Coordinator => {
                let init = frame(&mut input)?;
                ensure!(
                    init["type"] == "control_request" && init["request"]["subtype"] == "initialize",
                    "expected initialize"
                );
                send(
                    &mut out,
                    json!({"type":"control_response","response":{
                    "subtype":"success","request_id":init["request_id"],"response":{
                        "current_permission_mode":"default","account":{"loggedIn":true}}}}),
                )?;
                let prompt = frame(&mut input)?;
                ensure!(
                    prompt["type"] == "user" && prompt["uuid"].is_string(),
                    "expected user message"
                );
                let content = &prompt["message"]["content"];
                let task = content[0]["text"]
                    .as_str()
                    .context("expected fixture task")?;
                let leaf =
                    self == Self::Claude && std::env::var_os("AIRK_WORKBENCH_CHILD_PIPE").is_none();
                let answer = match task {
                    roster::READ if leaf => "Contract check complete.",
                    roster::WRITE if leaf => "Release note needs approval.",
                    _ => reply(content, root, &folders[1])?,
                };
                let mcp_servers = if SDK_EVIDENCE.load(std::sync::atomic::Ordering::Relaxed) {
                    json!([{"name":"airk-workbench","status":"connected"}])
                } else {
                    json!([])
                };
                send(
                    &mut out,
                    json!({"type":"system","subtype":"init","session_id":session,
                        "permissionMode":"default","mcp_servers":mcp_servers}),
                )?;
                send(
                    &mut out,
                    json!({"type":"user","isReplay":true,"uuid":prompt["uuid"],"session_id":session}),
                )?;
                send(
                    &mut out,
                    json!({"type":"stream_event","session_id":session,"event":{
                    "type":"content_block_delta","delta":{"type":"text_delta","text":answer}}}),
                )?;
                if self == Self::Coordinator {
                    ensure!(task == roster::PARENT, "unexpected coordinator task");
                    roster::supervise()?;
                }
                if answer == "Reviewing the guide." || (leaf && task == roster::WRITE) {
                    send(
                        &mut out,
                        json!({"type":"control_request","request_id":"review-guide","session_id":session,"request":{
                        "subtype":"can_use_tool","tool_name":"Write","input":{"file_path":cwd.join("docs/compatibility.md"),"content":"proposed guide edit"}}}),
                    )?;
                    let choice = frame(&mut input)?;
                    ensure!(
                        choice["response"]["request_id"] == "review-guide"
                            && choice["response"]["response"]["behavior"] == "deny",
                        "expected explicit denial"
                    );
                }
                send(
                    &mut out,
                    json!({"type":"result","session_id":session,"is_error":false}),
                )
            }
            Self::Codex => {
                let init = method(&mut input, "initialize")?;
                send(
                    &mut out,
                    json!({"id":init["id"],"result":{"userAgent":"local-role-fixture"}}),
                )?;
                method(&mut input, "initialized")?;
                let account = method(&mut input, "account/read")?;
                send(
                    &mut out,
                    json!({"id":account["id"],"result":{"account":{"type":"local-fixture"}}}),
                )?;
                let thread = method(&mut input, "thread/start")?;
                let params = &thread["params"];
                ensure!(
                    params["sandbox"] == "read-only"
                        && params["approvalPolicy"] == "on-request"
                        && params["ephemeral"] == true
                        && params["cwd"]
                            .as_str()
                            .and_then(|p| Path::new(p).canonicalize().ok())
                            .as_ref()
                            == Some(&cwd),
                    "unexpected thread policy"
                );
                send(
                    &mut out,
                    json!({"id":thread["id"],"result":{
                    "thread":{"id":session},"cwd":cwd,"modelProvider":"openai","approvalPolicy":"on-request",
                    "approvalsReviewer":"user","sandbox":{"type":"readOnly","networkAccess":false}}}),
                )?;
                let turn = method(&mut input, "turn/start")?;
                ensure!(
                    turn["params"]["threadId"] == session
                        && turn["params"]["sandboxPolicy"]["networkAccess"] == false,
                    "unexpected turn policy"
                );
                let answer = reply(&turn["params"]["input"], root, &folders[1])?;
                let id = "local-role-turn";
                send(
                    &mut out,
                    json!({"id":turn["id"],"result":{"turn":{"id":id,"status":"inProgress"}}}),
                )?;
                send(
                    &mut out,
                    json!({"method":"item/agentMessage/delta","params":{
                    "threadId":session,"turnId":id,"itemId":"local-answer","delta":answer}}),
                )?;
                send(
                    &mut out,
                    json!({"method":"turn/completed","params":{
                    "threadId":session,"turn":{"id":id,"status":"completed"}}}),
                )
            }
        }
    }
}

fn frame(input: &mut impl BufRead) -> Result<Value> {
    const LIMIT: u64 = 1 << 20;
    let mut bytes = Vec::new();
    input.take(LIMIT).read_until(b'\n', &mut bytes)?;
    ensure!(
        bytes.last() == Some(&b'\n'),
        "incomplete or oversized fixture request"
    );
    Ok(serde_json::from_slice(&bytes)?)
}

fn method(input: &mut impl BufRead, expected: &str) -> Result<Value> {
    let frame = frame(input)?;
    ensure!(frame["method"] == expected, "unexpected fixture request");
    Ok(frame)
}

fn send(out: &mut impl Write, value: Value) -> Result<()> {
    writeln!(out, "{value}")?;
    Ok(out.flush()?)
}

fn reply(blocks: &Value, root: &Path, exporter: &Path) -> Result<&'static str> {
    let blocks = blocks.as_array().context("expected text blocks")?;
    let prompt = blocks
        .first()
        .and_then(|v| v["text"].as_str())
        .context("expected a prompt")?;
    let attachment = blocks
        .last()
        .and_then(|v| v["text"].as_str())
        .context("expected an attachment")?;
    let packet: Value = serde_json::from_str(attachment)?;
    ensure!(
        packet["schema"] == "airk.workbench.attachment/1",
        "expected native packet"
    );
    let items = packet["items"].as_array().context("expected evidence")?;
    let carries = |path: &str| {
        items.iter().any(|item| {
            item["origin"]["source_relative_path"] == path
                && item["text"].as_str().is_some_and(|s| !s.is_empty())
        })
    };
    match prompt {
        roster::PARENT if carries("docs/compatibility.md") => {
            Ok("Reviewing the guide with the local roster.")
        }
        "Compare the remedies and identify who can decide."
            if carries("export-contract.docx") && carries("src/docx_writer.rs") =>
        {
            Ok(
                "Restoring omission brings the writer back to the contract. Supporting Cut scenes in Manuscript DOCX instead would change the contract and needs the product owner's approval.",
            )
        }
        "Revise the guide's claim and show its source."
            if carries("export-contract.docx") && carries("docs/compatibility.md") =>
        {
            Ok(
                "Section 4 requires Manuscript DOCX exports to omit Cut scenes. Cite the implementation discrepancy separately. Archive needs its own evidence.",
            )
        }
        "Inspect the earlier two-scene worksheet and the exported DOCX."
            if carries("runs/qa-17.md") && carries("out/manuscript-old.docx") =>
        {
            Ok(
                "QA-17 records BLUE HARBOR and AMBER LANTERN in the earlier DOCX. The Cut scene was present. Archive was outside this check.",
            )
        }
        "Compare the patched retest report with its recorded activity."
            if carries("runs/retest-exit-zero.md") =>
        {
            Ok(
                "The report says BLUE HARBOR is present and AMBER LANTERN is absent. Exit 0 and a recorded file read do not witness either sentinel outcome.",
            )
        }
        "Review the v2 candidate against the workbook definition and run the exporter checks."
            if carries("Payments.xlsx") && carries("reviews/candidate-v2.rs") =>
        {
            exporter::checks(root, exporter)?;
            Ok(
                "The six exporter checks passed against the v1 writer. The candidate and the importer remain untested. Run log: reviews/exporter-tests.txt",
            )
        }
        "Review the indexed exporter log against the v2 candidate and the workbook."
            if carries("Payments.xlsx")
                && carries("reviews/candidate-v2.rs")
                && carries("reviews/exporter-tests.txt") =>
        {
            Ok(
                "The indexed log records 6 passed on the v1 writer. Check the v2 candidate against the bank posting date and run the importer before claiming compatibility.",
            )
        }
        "Review the proposed edit to the compatibility guide."
            if carries("docs/compatibility.md") =>
        {
            Ok("Reviewing the guide.")
        }
        _ => anyhow::bail!("unsupported prompt or missing named indexed evidence"),
    }
}
