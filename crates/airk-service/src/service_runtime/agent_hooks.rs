// SPDX-License-Identifier: Apache-2.0
//! The hook operation (`docs/arbiter/back-to-rust.md` Phase 2, steps 2.2,
//! 2.3 and 2.5; contract `airk-core/src/agent_assist/CONTRACT.md` decisions
//! A4 to A7). One neutral event a call, from `airkctl hook <client> <event>`:
//! resolve the working folder to an index, keep the session record, and after
//! an edit add the tests that cover each changed file and the command that runs
//! only those, once a file a session, confirmed against the live working folder.
//!
//! Reads go through the canonical open read (`open_reads`), so a hook addition
//! and an `airk_covering_tests` reply are the same facts. Nothing here runs a
//! test, writes into a repository or denies a tool. Every failure answers
//! "nothing", which the adapter turns into an empty hook output.
use super::{State, open_reads, unix_ms};
use airk_core::agent_assist::{
    hook::{HookEvent, HookEventKind, HookReason, HookReply, MAX_TOOL_ADDITION_BYTES, ToolKind},
    locate::{self, IndexRoot},
    map::{MAP_SCHEMA, MapFocus},
    session::{Decision, PersistedSessions, Policy, SessionKey, SessionSummary, Sessions},
};
use serde_json::{Map, Value, json};
use std::{path::Path, sync::Arc};

/// The supplied-facts list survives a restart in this owner-private file of the control root.
pub(super) const STATE_FILE: &str = "agent-sessions.json";
/// The user's silent folders, written by `airkctl agents silence`.
pub(super) const SILENT_FILE: &str = "agent-silent-folders.json";
const MAX_STATE_BYTES: usize = 4 * 1024 * 1024;
const MAX_SILENT_BYTES: usize = 256 * 1024;

#[derive(Default)]
pub(super) struct Hooks {
    sessions: Sessions,
    policy: Policy,
    loaded: bool,
}

fn seconds() -> u64 {
    unix_ms() / 1000
}

fn case_insensitive() -> bool {
    cfg!(windows) || cfg!(target_os = "macos")
}

impl Hooks {
    /// The supplied-facts list from the state file, once a service lifetime; a damaged file starts empty.
    fn load(&mut self, control: &Path) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if let Ok(Some(bytes)) = airk_ipc::private_record::read_private(control, STATE_FILE, MAX_STATE_BYTES)
            && let Ok(state) = serde_json::from_slice::<PersistedSessions>(&bytes)
            && let Ok(sessions) = Sessions::restore(&self.policy, state, seconds())
        {
            self.sessions = sessions;
        }
    }

    fn save(&self, control: &Path) {
        if let Ok(bytes) = serde_json::to_vec(&self.sessions.persisted())
            && bytes.len() <= MAX_STATE_BYTES
        {
            let _ = airk_ipc::private_record::write_private(control, STATE_FILE, &bytes, MAX_STATE_BYTES, true);
        }
    }
}

/// The user's silent folders; none when the file is absent or unreadable.
pub(super) fn silent_folders(control: &Path) -> Vec<String> {
    let Ok(Some(bytes)) = airk_ipc::private_record::read_private(control, SILENT_FILE, MAX_SILENT_BYTES) else {
        return Vec::new();
    };
    serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| value.get("folders").cloned())
        .and_then(|folders| serde_json::from_value::<Vec<String>>(folders).ok())
        .unwrap_or_default()
}

/// The top of the Git worktree containing `cwd` and its main checkout's folder, from the worktree's
/// `.git` file; read-only, at most 32 folders up.
fn worktree(cwd: &str) -> Option<(String, String)> {
    let mut folder = Some(Path::new(cwd));
    for _ in 0..32 {
        let current = folder?;
        let marker = current.join(".git");
        if marker.is_dir() {
            return None;
        }
        if marker.is_file() {
            let text = std::fs::read_to_string(&marker).ok()?;
            let main = locate::main_checkout(&text)?;
            return Some((current.to_string_lossy().replace('\\', "/"), main));
        }
        folder = current.parent();
    }
    None
}

/// Answer one hook event. Never fails: an error is "nothing".
pub(super) async fn event(state: &Arc<State>, event: HookEvent) -> HookReply {
    match answer(state, event).await {
        Ok(reply) => reply,
        Err(_) => HookReply::nothing(HookReason::Failed),
    }
}

async fn answer(state: &Arc<State>, event: HookEvent) -> anyhow::Result<HookReply> {
    event.validate()?;
    let control = state.control_root.clone();
    let key = SessionKey { client: event.client, session: event.session.clone(), agent: event.agent.clone() };
    let now = seconds();
    // Session bookkeeping that needs no index: prompts, compaction and the end of a session.
    {
        let mut hooks = state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
        hooks.load(&control);
        let policy = hooks.policy.clone();
        match &event.event {
            HookEventKind::SessionEnd => {
                hooks.sessions.end(&key);
                hooks.save(&control);
                return Ok(HookReply::nothing(HookReason::Ended));
            }
            HookEventKind::PreCompact => {
                hooks.sessions.compacting(&key);
                hooks.save(&control);
                return Ok(HookReply::nothing(HookReason::Observed));
            }
            HookEventKind::UserPromptSubmit => {
                hooks.sessions.observe(&policy, &key, &event.cwd, now);
                hooks.sessions.prompt(&key);
                return Ok(HookReply::nothing(HookReason::Observed));
            }
            HookEventKind::PreToolUse { .. } => {
                hooks.sessions.observe(&policy, &key, &event.cwd, now);
                return Ok(HookReply::nothing(HookReason::Observed));
            }
            HookEventKind::SessionStart { .. } | HookEventKind::SubagentStart { .. } | HookEventKind::PostToolUse { .. } => {
                hooks.sessions.observe(&policy, &key, &event.cwd, now);
            }
        }
    }
    if locate::silenced(&silent_folders(&control), &event.cwd, case_insensitive()) {
        return Ok(HookReply::nothing(HookReason::Silenced));
    }
    let listing = open_reads::catalog_sources(state).await?;
    let roots: Vec<IndexRoot> = listing
        .into_iter()
        .map(|(index, root)| IndexRoot { index, root })
        .collect();
    // The working tree the agent edits: an indexed folder itself, or a Git worktree of one, which is
    // served by its main checkout's index and confirmed against its own files (decision A6).
    let (folder, working_root) = match locate::locate(&roots, &event.cwd, case_insensitive()) {
        Some(folder) => {
            let root = folder.root.clone();
            (folder, root)
        }
        None => match worktree(&event.cwd).and_then(|(top, main)| {
            locate::locate(&roots, &main, case_insensitive()).map(|folder| (folder, top))
        }) {
            Some(found) => found,
            None => return Ok(HookReply::nothing(HookReason::NotIndexed)),
        },
    };
    // Session start and sub-agent start: the session map, once a record (decision A8).
    let paths = match &event.event {
        HookEventKind::SessionStart { source } => {
            let again = *source == airk_core::agent_assist::hook::StartSource::Compact;
            return map_at_start(state, &control, &key, &folder.index, MapFocus::Full, again, now).await;
        }
        HookEventKind::SubagentStart { agent_type } => {
            let focus = MapFocus::for_agent_type(agent_type.as_deref());
            return map_at_start(state, &control, &key, &folder.index, focus, false, now).await;
        }
        HookEventKind::PostToolUse { paths, .. } => paths,
        _ => return Ok(HookReply::nothing(HookReason::Observed)),
    };
    let HookEventKind::PostToolUse { tool, .. } = &event.event else {
        return Ok(HookReply::nothing(HookReason::Observed));
    };
    // Edited paths inside the working tree, relative to its top, which is also their indexed path.
    let tree = IndexRoot { index: folder.index.clone(), root: working_root.clone() };
    let inside: Vec<String> = paths
        .iter()
        .filter_map(|path| {
            let absolute = if Path::new(path).is_absolute() { path.clone() } else { format!("{}/{}", event.cwd, path) };
            locate::locate(std::slice::from_ref(&tree), &absolute, case_insensitive())
                .map(|found| found.relative)
                .filter(|relative| !relative.is_empty())
        })
        .collect();
    let folder = locate::Located { root: working_root, ..folder };
    match tool {
        ToolKind::Read | ToolKind::Search => {
            // After a search or a read on tracing work, a few related locations (decision A13).
            let tracing = {
                let mut hooks = state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
                let policy = hooks.policy.clone();
                if *tool == ToolKind::Read {
                    hooks.sessions.note_paths(&policy, &key, &inside, &[]);
                }
                hooks
                    .sessions
                    .get(&key)
                    .and_then(|record| record.working.as_ref())
                    .is_some_and(|working| working.read.len() >= TRACING_READS && working.edited.is_empty())
            };
            if !tracing || inside.is_empty() {
                return Ok(HookReply::nothing(if *tool == ToolKind::Read { HookReason::Observed } else { HookReason::NothingToAdd }));
            }
            related_after_read(state, &control, &key, &folder, &inside, now).await
        }
        ToolKind::Other => Ok(HookReply::nothing(HookReason::NothingToAdd)),
        ToolKind::Edit => covering_after_edit(state, &control, &key, &folder, &inside, now).await,
    }
}

/// The session map for a new session or sub-agent, through the canonical read of the located index.
/// Given once a record; after a compaction (the client's `compact` start, or a marked record) again.
async fn map_at_start(
    state: &Arc<State>,
    control: &Path,
    key: &SessionKey,
    index: &str,
    focus: MapFocus,
    again: bool,
    now: u64,
) -> anyhow::Result<HookReply> {
    let fact = "map";
    let decision = {
        let hooks = state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
        hooks.sessions.decide(&hooks.policy, key, fact)
    };
    if decision == Decision::AlreadySupplied && !again {
        return Ok(HookReply::nothing(HookReason::AlreadySupplied));
    }
    let mut arguments = Map::new();
    arguments.insert("focus".into(), serde_json::to_value(focus)?);
    let response = open_reads::response(
        state,
        open_reads::OpenCall {
            index_names: vec![index.to_owned()],
            set_names: Vec::new(),
            workspace: None,
            configured_scope: None,
            tool: "airk_session_map".into(),
            arguments,
            mode: airk_core::service::ToolResponseMode::Full,
            client: airk_core::usage::ClientFamily::ClaudeCode,
        },
    )
    .await;
    let Some(map) = tool_reply(&response, MAP_SCHEMA) else {
        return Ok(HookReply::nothing(HookReason::NothingToAdd));
    };
    let Some(text) = map.get("text").and_then(Value::as_str).filter(|text| !text.is_empty()) else {
        return Ok(HookReply::nothing(HookReason::NothingToAdd));
    };
    let mut hooks = state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
    let policy = hooks.policy.clone();
    hooks.sessions.supplied(&policy, key, fact, now);
    // The map is a session's own starting context, not a per-request addition.
    hooks.sessions.prompt(key);
    hooks.save(control);
    Ok(HookReply::added(text.to_owned()))
}

/// Files the session must have read, with nothing edited, before reads count as tracing work.
const TRACING_READS: usize = 3;
/// Related locations one addition names (section 6.10: two to four).
const MIN_RELATED: usize = 2;
const MAX_RELATED: usize = 4;

/// Related locations for a file just read or searched: facts only, confirmed in the working folder,
/// never a file the session has already read, never one already supplied.
async fn related_after_read(
    state: &Arc<State>,
    control: &Path,
    key: &SessionKey,
    folder: &locate::Located,
    paths: &[String],
    now: u64,
) -> anyhow::Result<HookReply> {
    let mut last_reason = HookReason::NothingToAdd;
    for relative in paths.iter().take(2) {
        let fact = format!("related:{relative}");
        let decision = {
            let hooks = state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
            hooks.sessions.decide(&hooks.policy, key, &fact)
        };
        match decision {
            Decision::AlreadySupplied => {
                last_reason = HookReason::AlreadySupplied;
                continue;
            }
            Decision::BudgetSpent => return Ok(HookReply::nothing(HookReason::BudgetSpent)),
            Decision::Supply => {}
        }
        let mut arguments = Map::new();
        arguments.insert("target".into(), json!(relative));
        let response = open_reads::response(
            state,
            open_reads::OpenCall {
                index_names: vec![folder.index.clone()],
                set_names: Vec::new(),
                workspace: None,
                configured_scope: None,
                tool: "airk_related_code".into(),
                arguments,
                mode: airk_core::service::ToolResponseMode::Full,
                client: airk_core::usage::ClientFamily::ClaudeCode,
            },
        )
        .await;
        let Some(reply) = tool_reply(&response, airk_core::agent_assist::tools::RELATED_SCHEMA) else { continue };
        let mut hooks = state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
        let policy = hooks.policy.clone();
        let rendered = render_related(&reply, &folder.root, relative, &|path| hooks.sessions.has_read(key, path), &|id| {
            hooks.sessions.decide(&policy, key, id) == Decision::Supply
        });
        if let Some((text, ids)) = rendered {
            hooks.sessions.supplied(&policy, key, &fact, now);
            for id in &ids {
                hooks.sessions.supplied(&policy, key, id, now);
            }
            hooks.save(control);
            return Ok(HookReply::added(text));
        }
    }
    Ok(HookReply::nothing(last_reason))
}

/// Two to four related locations as statements of fact, or `None`. Each returned identifier is the
/// session fact for one location (`related-at:<path>:<start>`).
pub(super) fn render_related(
    reply: &Value,
    root: &str,
    relative: &str,
    already_read: &dyn Fn(&str) -> bool,
    may_supply: &dyn Fn(&str) -> bool,
) -> Option<(String, Vec<String>)> {
    let mut lines = Vec::new();
    let mut ids = Vec::new();
    for location in reply.get("locations")?.as_array()? {
        if lines.len() == MAX_RELATED {
            break;
        }
        let path = location.get("path")?.as_str()?;
        let role = location.get("role").and_then(Value::as_str).unwrap_or("");
        // Facts only (question 13), never the file just read, a definition of it, or a file already read.
        if location.get("basis").and_then(Value::as_str) != Some("fact")
            || role == "definition"
            || path == relative
            || already_read(path)
            || !Path::new(root).join(path).is_file()
        {
            continue;
        }
        let range = location.get("range")?;
        let (start, end) = (range.get("start")?.as_u64()?, range.get("end")?.as_u64()?);
        let id = format!("related-at:{path}:{start}");
        if !may_supply(&id) {
            continue;
        }
        let why = location.get("why").and_then(Value::as_str).unwrap_or(role);
        lines.push(format!("- {path}:{start}-{end} ({role}): {why}"));
        ids.push(id);
    }
    if lines.len() < MIN_RELATED {
        return None;
    }
    let mut text = format!("Related to {relative} (AIRK index):\n{}", lines.join("\n"));
    if text.len() > MAX_TOOL_ADDITION_BYTES {
        let mut cut = MAX_TOOL_ADDITION_BYTES;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        if let Some(line) = text.rfind('\n') {
            text.truncate(line);
        }
    }
    Some((text, ids))
}

async fn covering_after_edit(
    state: &Arc<State>,
    control: &Path,
    key: &SessionKey,
    folder: &locate::Located,
    edited: &[String],
    now: u64,
) -> anyhow::Result<HookReply> {
    let mut parts = Vec::new();
    let mut last_reason = HookReason::NothingToAdd;
    for relative in edited {
        let fact = format!("tests:{relative}");
        let decision = {
            let mut hooks = state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
            let policy = hooks.policy.clone();
            hooks.sessions.note_paths(&policy, key, &[], std::slice::from_ref(relative));
            hooks.sessions.decide(&policy, key, &fact)
        };
        match decision {
            Decision::AlreadySupplied => {
                last_reason = HookReason::AlreadySupplied;
                continue;
            }
            Decision::BudgetSpent => {
                last_reason = HookReason::BudgetSpent;
                break;
            }
            Decision::Supply => {}
        }
        let mut arguments = Map::new();
        arguments.insert("path".into(), json!(relative));
        let response = open_reads::response(
            state,
            open_reads::OpenCall {
                index_names: vec![folder.index.clone()],
                set_names: Vec::new(),
                workspace: None,
                configured_scope: None,
                tool: "airk_covering_tests".into(),
                arguments,
                mode: airk_core::service::ToolResponseMode::Full,
                client: airk_core::usage::ClientFamily::ClaudeCode,
            },
        )
        .await;
        let Some(reply) = tool_reply(&response, airk_core::agent_assist::TESTS_SCHEMA) else { continue };
        if let Some(text) = render(&reply, &folder.root, relative) {
            parts.push(text);
            let mut hooks = state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
            let policy = hooks.policy.clone();
            hooks.sessions.supplied(&policy, key, &fact, now);
            hooks.save(control);
        }
    }
    if parts.is_empty() {
        return Ok(HookReply::nothing(last_reason));
    }
    let mut text = parts.join("\n");
    if text.len() > MAX_TOOL_ADDITION_BYTES {
        let mut cut = MAX_TOOL_ADDITION_BYTES;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        if let Some(line) = text.rfind('\n') {
            text.truncate(line);
        }
        text.push_str("\n(cut to the hook's size limit)");
    }
    Ok(HookReply::added(text))
}

/// The reply object of `schema` inside a tool envelope, wherever the scoped reply put it.
fn tool_reply(response: &airk_core::service::ControlResponse, schema: &str) -> Option<Value> {
    let airk_core::service::ControlResponse::ToolResult { result } = response else { return None };
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let text = result.get("content")?.as_array()?.iter().find_map(|part| part.get("text")?.as_str())?;
    find_schema(&serde_json::from_str::<Value>(text).ok()?, schema).cloned()
}

fn find_schema<'a>(value: &'a Value, schema: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) if map.get("schema").and_then(Value::as_str) == Some(schema) => Some(value),
        Value::Object(map) => map.values().find_map(|v| find_schema(v, schema)),
        Value::Array(items) => items.iter().find_map(|v| find_schema(v, schema)),
        _ => None,
    }
}

/// A short statement of fact: each covering test file confirmed to exist in the working folder, why it
/// covers the change, and the command that runs only those. `None` when nothing is confirmed.
pub(super) fn render(reply: &Value, root: &str, relative: &str) -> Option<String> {
    let links = reply.get("links")?.as_array()?;
    let mut lines = Vec::new();
    let mut confirmed = Vec::new();
    for link in links.iter().take(4) {
        let path = link.get("path")?.as_str()?;
        // Live confirmation: a test AIRK cannot find in the working folder is left out.
        if !Path::new(root).join(path).is_file() {
            continue;
        }
        let uses: Vec<&str> = link.get("uses")?.as_array()?.iter().filter_map(Value::as_str).take(3).collect();
        let tests: Vec<&str> = link.get("tests").and_then(Value::as_array).map_or_else(Vec::new, |t| t.iter().filter_map(Value::as_str).take(3).collect());
        let evidence = link.get("evidence").and_then(Value::as_str).unwrap_or("");
        let why = match (evidence, tests.is_empty()) {
            ("reference", false) => format!("{} use {}", tests.join(", "), uses.join(", ")),
            ("naming", _) => "is named after it".to_owned(),
            _ => format!("uses {}", uses.join(", ")),
        };
        lines.push(format!("- {path}: {why}"));
        confirmed.push(path.to_owned());
    }
    if lines.is_empty() {
        return None;
    }
    let mut text = format!("Tests that cover {relative} (AIRK index):\n{}", lines.join("\n"));
    let commands: Vec<String> = reply
        .get("commands")
        .and_then(Value::as_array)
        .map(|commands| {
            commands
                .iter()
                .filter(|command| {
                    command.get("selects").and_then(Value::as_array).is_some_and(|selects| {
                        selects.iter().filter_map(Value::as_str).any(|path| confirmed.iter().any(|c| c == path))
                    })
                })
                .filter_map(|command| command.get("command").and_then(Value::as_str).map(str::to_owned))
                .take(3)
                .collect()
        })
        .unwrap_or_default();
    if !commands.is_empty() {
        text.push_str(&format!("\nTo run only these: {}", commands.join(" ; ")));
    }
    Some(text)
}

/// `airkctl agents sessions`: list, or clear one session or all.
pub(super) fn sessions(state: &Arc<State>, clear: Option<Option<(String, String)>>) -> anyhow::Result<(Vec<SessionSummary>, usize)> {
    let mut hooks = state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
    hooks.load(&state.control_root);
    let policy = hooks.policy.clone();
    hooks.sessions.prune(&policy, seconds());
    let cleared = match clear {
        None => 0,
        Some(None) => hooks.sessions.clear(None),
        Some(Some((client, session))) => {
            let client = airk_core::agent_assist::hook::HookClient::parse(&client).ok_or_else(|| anyhow::anyhow!("unknown hook client"))?;
            hooks.sessions.clear(Some((&client, &session)))
        }
    };
    if cleared > 0 {
        hooks.save(&state.control_root);
    }
    Ok((hooks.sessions.summaries(), cleared))
}

#[cfg(test)]
mod tests {
    use super::{render, render_related};
    use serde_json::json;

    #[test]
    fn related_locations_are_facts_present_in_the_working_folder_and_not_yet_read() {
        let root = tempfile::tempdir().unwrap();
        for path in ["src/lib.rs", "src/price.rs", "src/read.rs", "config/app.toml"] {
            std::fs::create_dir_all(root.path().join(path).parent().unwrap()).unwrap();
            std::fs::write(root.path().join(path), "x").unwrap();
        }
        let location = |path: &str, start: u64, role: &str, basis: &str, why: &str| {
            json!({"path": path, "range": {"start": start, "end": start + 2}, "role": role, "basis": basis, "why": why})
        };
        let reply = json!({
            "schema": "airk.agent.related/1",
            "locations": [
                location("src/price.rs", 5, "definition", "fact", "defines apply_tax"),
                location("src/lib.rs", 2, "caller", "fact", "checkout calls apply_tax"),
                location("src/legacy.rs", 1, "callee", "fact", "gone from the working folder"),
                location("src/other.rs", 1, "callee", "candidate", "one of 2 definitions"),
                location("src/read.rs", 9, "caller", "fact", "already read"),
                location("config/app.toml", 1, "configuration", "fact", "names apply_tax"),
            ]
        });
        let root = root.path().to_str().unwrap();
        let (text, ids) = render_related(&reply, root, "src/price.rs", &|p| p == "src/read.rs", &|_| true).unwrap();
        assert_eq!(
            text,
            "Related to src/price.rs (AIRK index):\n- src/lib.rs:2-4 (caller): checkout calls apply_tax\n\
             - config/app.toml:1-3 (configuration): names apply_tax"
        );
        assert_eq!(ids, ["related-at:src/lib.rs:2", "related-at:config/app.toml:1"]);
        // Once supplied, a location is not offered again, and one alone is not worth adding.
        assert_eq!(
            render_related(&reply, root, "src/price.rs", &|p| p == "src/read.rs", &|id| id != "related-at:src/lib.rs:2"),
            None
        );
    }

    #[test]
    fn an_addition_names_only_test_files_present_in_the_working_folder() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("tests")).unwrap();
        std::fs::write(root.path().join("tests/WidgetTests.cs"), "x").unwrap();
        let reply = json!({
            "schema": "airk.agent.tests/1",
            "links": [
                {"path": "tests/WidgetTests.cs", "evidence": "reference", "uses": ["WidgetBuilder"], "tests": ["BuildsOne"]},
                {"path": "tests/GoneTests.cs", "evidence": "mention", "uses": ["WidgetBuilder"], "tests": []}
            ],
            "commands": [
                {"command": "dotnet test tests/App.Tests.csproj --filter FullyQualifiedName~WidgetTests", "selects": ["tests/WidgetTests.cs"]},
                {"command": "dotnet test tests/App.Tests.csproj --filter FullyQualifiedName~GoneTests", "selects": ["tests/GoneTests.cs"]}
            ]
        });
        assert_eq!(
            render(&reply, root.path().to_str().unwrap(), "src/Widget.cs").unwrap(),
            "Tests that cover src/Widget.cs (AIRK index):\n- tests/WidgetTests.cs: BuildsOne use WidgetBuilder\n\
             To run only these: dotnet test tests/App.Tests.csproj --filter FullyQualifiedName~WidgetTests"
        );
        let gone = json!({"links": [{"path": "tests/GoneTests.cs", "evidence": "mention", "uses": ["X"]}], "commands": []});
        assert_eq!(render(&gone, root.path().to_str().unwrap(), "src/Widget.cs"), None);
    }
}
