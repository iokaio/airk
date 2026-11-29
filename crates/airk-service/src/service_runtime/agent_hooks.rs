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
    hook::{HookEvent, HookEventKind, HookReason, HookReply, SettingsStamp, ToolKind},
    locate::{self, IndexRoot},
    map::{MAP_SCHEMA, MapFocus},
    session::{Decision, PersistedSessions, Policy, SessionKey, SessionSummary, Sessions},
    settings::{self, AssistSettings},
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
    /// From the settings in force at the latest event (`sessions.*`, `hooks.budget.*`).
    policy: Policy,
    /// `sessions.stateFileBytes`; the compiled bound until the first event.
    state_bytes: usize,
    loaded: bool,
    /// `hooks.prefetch`: reads started at a before-tool event, by session, tool and arguments.
    prefetched: std::collections::BTreeMap<String, tokio::task::JoinHandle<airk_core::service::ControlResponse>>,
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
        if let Ok(Some(bytes)) = airk_ipc::private_record::read_private(control, STATE_FILE, self.state_limit())
            && let Ok(state) = serde_json::from_slice::<PersistedSessions>(&bytes)
            && let Ok(sessions) = Sessions::restore(&self.policy, state, seconds())
        {
            self.sessions = sessions;
        }
    }

    fn state_limit(&self) -> usize {
        if self.state_bytes == 0 { MAX_STATE_BYTES } else { self.state_bytes.max(MAX_STATE_BYTES) }
    }

    fn save(&self, control: &Path) {
        let limit = if self.state_bytes == 0 { MAX_STATE_BYTES } else { self.state_bytes };
        if let Ok(bytes) = serde_json::to_vec(&self.sessions.persisted())
            && bytes.len() <= limit
        {
            let _ = airk_ipc::private_record::write_private(control, STATE_FILE, &bytes, self.state_limit(), true);
        }
    }
}

/// The agent assistance settings file in the control folder, read and written
/// owner-private like the other records there (decision A14).
pub(super) struct PrivateSettingsIo {
    pub(super) root: std::path::PathBuf,
}

impl airk_core::agent_assist::settings::SettingsIo for PrivateSettingsIo {
    fn stamp(&self, path: &Path) -> airk_core::agent_assist::settings::Stamp {
        let meta = std::fs::symlink_metadata(path).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    }
    fn read(&self, _: &Path) -> std::io::Result<Option<Vec<u8>>> {
        use airk_core::agent_assist::settings::{MAX_FILE_BYTES, SETTINGS_FILE};
        airk_ipc::private_record::read_private(&self.root, SETTINGS_FILE, MAX_FILE_BYTES)
            .map_err(|error| std::io::Error::other(format!("{error:#}")))
    }
    fn write(&self, _: &Path, bytes: &[u8]) -> std::io::Result<()> {
        use airk_core::agent_assist::settings::{MAX_FILE_BYTES, SETTINGS_FILE};
        airk_ipc::private_record::write_private(&self.root, SETTINGS_FILE, bytes, MAX_FILE_BYTES, true)
            .map_err(|error| std::io::Error::other(format!("{error:#}")))
    }
}

/// Install the settings store of this service's control folder for the whole process.
pub(super) fn install_settings(control: &Path) {
    use airk_core::agent_assist::settings::{SETTINGS_FILE, Store, install};
    install(std::sync::Arc::new(Store::with_io(
        control.join(SETTINGS_FILE),
        Box::new(PrivateSettingsIo { root: control.to_path_buf() }),
    )));
}

/// `AgentSettings` and `AgentSettingsApply`.
pub(super) fn settings_read(section: &str) -> airk_core::service::ControlResponse {
    use airk_core::service::ControlResponse;
    match airk_core::agent_assist::settings::store() {
        Some(store) => ControlResponse::AgentSettings { document: store.document(section) },
        None => ControlResponse::Failure { code: "agent_settings_unavailable".into() },
    }
}

pub(super) fn settings_apply(
    request: &airk_core::agent_assist::settings::SettingsApply,
) -> airk_core::service::ControlResponse {
    use airk_core::service::ControlResponse;
    let Some(store) = airk_core::agent_assist::settings::store() else {
        return ControlResponse::Failure { code: "agent_settings_unavailable".into() };
    };
    match store.apply(request) {
        Ok(document) => ControlResponse::AgentSettings { document },
        Err((code, _)) => ControlResponse::Failure { code },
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

/// Answer one hook event. Never fails: an error is "nothing". Every reply carries the stamp of
/// the settings that produced it, and is traced when `trace.level` asks (decision A14).
pub(super) async fn event(state: &Arc<State>, event: HookEvent) -> HookReply {
    let started = std::time::Instant::now();
    let profile = event.profile.clone();
    let traced = event.clone();
    let mut outcome = match answer(state, event).await {
        Ok(outcome) => outcome,
        Err(_) => Outcome::plain(HookReply::nothing(HookReason::Failed)),
    };
    let resolved = outcome
        .resolved
        .take()
        .unwrap_or_else(|| settings::resolve(profile.as_deref(), None));
    outcome.reply.settings = Some(SettingsStamp::of(&resolved));
    trace(&state.control_root, &resolved, &traced, &outcome, started.elapsed());
    outcome.reply
}

/// A reply and what it was decided with.
struct Outcome {
    reply: HookReply,
    resolved: Option<settings::Resolved>,
    /// In shadow mode, the text that would have been added.
    shadowed: Option<String>,
}

impl Outcome {
    fn plain(reply: HookReply) -> Self {
        Self { reply, resolved: None, shadowed: None }
    }
}

/// One line of the hook trace (`agent-trace.jsonl` in the control root), when `trace.level` is not off.
fn trace(
    control: &Path,
    resolved: &settings::Resolved,
    event: &HookEvent,
    outcome: &Outcome,
    elapsed: std::time::Duration,
) {
    let level = resolved.settings.trace_level.as_str();
    if level == "off" {
        return;
    }
    let kind = serde_json::to_value(&event.event)
        .ok()
        .and_then(|v| v.get("kind").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_default();
    let added = outcome.reply.add.as_deref().or(outcome.shadowed.as_deref());
    let mut record = json!({
        "at_ms": unix_ms(),
        "client": event.client.name(),
        "session": event.session,
        "agent": event.agent,
        "event": kind,
        "reason": outcome.reply.reason,
        "bytes": added.map_or(0, str::len),
        "elapsed_ms": elapsed.as_millis() as u64,
        "shadow": outcome.shadowed.is_some(),
        "profile": resolved.profile,
        "digest": resolved.digest,
        "label": resolved.settings.trace_label,
    });
    if level == "full"
        && let Some(text) = added
    {
        record["text"] = json!(text);
    }
    append_trace(control, &(record.to_string() + "\n"));
}

pub(super) const TRACE_FILE: &str = "agent-trace.jsonl";
/// The trace file is renamed to `agent-trace.1.jsonl` past this size; one older file is kept.
const MAX_TRACE_BYTES: u64 = 16 * 1024 * 1024;

fn append_trace(control: &Path, line: &str) {
    use std::io::Write;
    let path = control.join(TRACE_FILE);
    match std::fs::symlink_metadata(&path) {
        Ok(meta) => {
            if !meta.file_type().is_file() || airk_ipc::private_record::private_file(&path).is_err() {
                return;
            }
            if meta.len() > MAX_TRACE_BYTES {
                let _ = std::fs::rename(&path, control.join("agent-trace.1.jsonl"));
                let _ = airk_ipc::private_record::write_private(control, TRACE_FILE, line.as_bytes(), line.len(), false);
                return;
            }
            if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(&path) {
                let _ = file.write_all(line.as_bytes());
            }
        }
        Err(_) => {
            let _ = airk_ipc::private_record::write_private(control, TRACE_FILE, line.as_bytes(), line.len(), false);
        }
    }
}

/// Whether each event kind is answered (`hooks.events.*`).
fn event_enabled(s: &AssistSettings, event: &HookEventKind) -> bool {
    match event {
        HookEventKind::SessionStart { .. } => s.hooks_session_start,
        HookEventKind::SubagentStart { .. } => s.hooks_subagent_start,
        HookEventKind::UserPromptSubmit { .. } => s.hooks_user_prompt,
        HookEventKind::PreToolUse { .. } => s.hooks_pre_tool,
        HookEventKind::PostToolUse { .. } => s.hooks_post_tool,
        HookEventKind::PreCompact => s.hooks_pre_compact,
        HookEventKind::SessionEnd => s.hooks_session_end,
    }
}

/// How additions are worded (`hooks.wording.*`) and bounded (`hooks.addition.maxBytes`).
#[derive(Clone, Copy)]
pub(super) struct Wording {
    pub(super) full: bool,
    pub(super) prefix: bool,
    pub(super) wiki: bool,
    pub(super) max_bytes: usize,
}

impl Wording {
    pub(super) fn of(s: &AssistSettings) -> Self {
        Self {
            full: s.wording_style == "full",
            prefix: s.wording_facts_prefix,
            wiki: s.wording_path_style == "wikiLink",
            max_bytes: settings::usize_of(s.addition_max_bytes),
        }
    }
    fn path(&self, path: &str) -> String {
        if self.wiki { format!("[[{path}]]") } else { path.to_owned() }
    }
    fn source(&self) -> &'static str {
        if self.prefix { " (AIRK index)" } else { "" }
    }
}

impl Default for Wording {
    fn default() -> Self {
        Self::of(&AssistSettings::default())
    }
}

fn hook_policy(s: &AssistSettings) -> Policy {
    Policy::from(s)
}

/// The key of a prefetched read: session, tool and arguments.
fn prefetch_key(key: &SessionKey, tool: &str, arguments: &Map<String, Value>) -> String {
    format!("{key:?}|{tool}|{}", Value::Object(arguments.clone()))
}

/// Most prefetched reads held at once; the oldest are dropped.
const MAX_PREFETCH: usize = 64;

async fn answer(state: &Arc<State>, event: HookEvent) -> anyhow::Result<Outcome> {
    event.validate()?;
    let control = state.control_root.clone();
    let key = SessionKey { client: event.client, session: event.session.clone(), agent: event.agent.clone() };
    let now = seconds();
    let profile = event.profile.as_deref();
    let first = settings::resolve(profile, None);
    let s = first.settings.clone();
    let policy = hook_policy(&s);
    let plain = |reply: HookReply| Ok(Outcome { reply, resolved: Some(first.clone()), shadowed: None });
    if !event_enabled(&s, &event.event) {
        return plain(HookReply::nothing(HookReason::Disabled));
    }
    // Session bookkeeping that needs no index: prompts, compaction and the end of a session.
    {
        let mut hooks = state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
        hooks.policy = policy.clone();
        hooks.state_bytes = settings::usize_of(s.session_state_bytes);
        hooks.load(&control);
        match &event.event {
            HookEventKind::SessionEnd => {
                hooks.sessions.end(&key);
                hooks.prefetched.retain(|k, _| !k.starts_with(&format!("{key:?}|")));
                hooks.save(&control);
                return plain(HookReply::nothing(HookReason::Ended));
            }
            HookEventKind::PreCompact => {
                // `hooks.repeat.factsAfterCompact`: earlier facts may be given once more.
                if s.repeat_facts_after_compact {
                    hooks.sessions.compacting(&key);
                    hooks.save(&control);
                }
                return plain(HookReply::nothing(HookReason::Observed));
            }
            HookEventKind::UserPromptSubmit { names } => {
                hooks.sessions.observe(&policy, &key, &event.cwd, now);
                hooks.sessions.prompt(&key);
                if s.prompt_use_names {
                    hooks.sessions.note_names(&policy, &key, names);
                }
                return plain(HookReply::nothing(HookReason::Observed));
            }
            HookEventKind::PreToolUse { .. } => {
                hooks.sessions.observe(&policy, &key, &event.cwd, now);
                if !s.prefetch {
                    return plain(HookReply::nothing(HookReason::Observed));
                }
            }
            HookEventKind::SessionStart { .. } | HookEventKind::SubagentStart { .. } | HookEventKind::PostToolUse { .. } => {
                hooks.sessions.observe(&policy, &key, &event.cwd, now);
            }
        }
    }
    if locate::silenced(&silent_folders(&control), &event.cwd, case_insensitive()) {
        return plain(HookReply::nothing(HookReason::Silenced));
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
            None => return plain(HookReply::nothing(HookReason::NotIndexed)),
        },
    };
    // The settings of this repository (its `[repository:PATH]` section) for the facts themselves.
    let resolved = settings::resolve(profile, Some(&folder.root));
    let s = resolved.settings.clone();
    let cx = Context {
        state,
        control: &control,
        key: &key,
        now,
        s: &s,
        profile: event.profile.clone(),
        wording: Wording::of(&s),
        model: model_allowed(state, &s),
    };
    let reply = match &event.event {
        // Session start and sub-agent start: the session map, once a record (decision A8).
        HookEventKind::SessionStart { source } => {
            if !s.fact_map {
                HookReply::nothing(HookReason::Disabled)
            } else {
                use airk_core::agent_assist::hook::StartSource;
                let again = (*source == StartSource::Compact && s.repeat_map_after_compact)
                    || (*source == StartSource::Resume && s.repeat_map_on_resume);
                map_at_start(&cx, &folder, MapFocus::Full, again).await?
            }
        }
        HookEventKind::SubagentStart { agent_type } => {
            if !s.fact_subagent_map {
                HookReply::nothing(HookReason::Disabled)
            } else {
                let focus = MapFocus::for_agent_type_with(agent_type.as_deref(), &s.map_explore_words);
                map_at_start(&cx, &folder, focus, false).await?
            }
        }
        HookEventKind::PreToolUse { tool, paths } => {
            let inside = inside_paths(paths, &event.cwd, &folder.index, &working_root);
            prefetch(&cx, *tool, &folder.index, &inside);
            HookReply::nothing(HookReason::Observed)
        }
        HookEventKind::PostToolUse { tool, paths } => {
            let inside = inside_paths(paths, &event.cwd, &folder.index, &working_root);
            let folder = locate::Located { root: working_root, ..folder };
            after_tool(&cx, *tool, &folder, &inside).await?
        }
        _ => HookReply::nothing(HookReason::Observed),
    };
    // Shadow mode: everything was decided and recorded, but nothing reaches the session.
    if s.shadow && reply.reason == HookReason::Added {
        return Ok(Outcome { shadowed: reply.add, reply: HookReply::nothing(HookReason::Shadow), resolved: Some(resolved) });
    }
    Ok(Outcome { reply, resolved: Some(resolved), shadowed: None })
}

/// What one answer needs after the folder is located.
struct Context<'a> {
    state: &'a Arc<State>,
    control: &'a Path,
    key: &'a SessionKey,
    now: u64,
    s: &'a AssistSettings,
    profile: Option<String>,
    wording: Wording,
    /// Whether a hook may use the local model now (`model.hook`, `model.hooksOnCpu`, `model.hooksYield`).
    model: bool,
}

/// `model.hook`, then the Arbiter's own gate: busy or CPU-only stages are skipped as the settings say.
fn model_allowed(state: &Arc<State>, s: &AssistSettings) -> bool {
    s.model_hook
        && state
            .arbiter
            .as_ref()
            .is_some_and(|owner| owner.hook_model_gate(s.model_hooks_on_cpu, s.model_hooks_yield))
}

/// Paths inside the working tree, relative to its top, which is also their indexed path.
fn inside_paths(paths: &[String], cwd: &str, index: &str, working_root: &str) -> Vec<String> {
    let tree = IndexRoot { index: index.to_owned(), root: working_root.to_owned() };
    paths
        .iter()
        .filter_map(|path| {
            let absolute = if Path::new(path).is_absolute() { path.clone() } else { format!("{cwd}/{path}") };
            locate::locate(std::slice::from_ref(&tree), &absolute, case_insensitive())
                .map(|found| found.relative)
                .filter(|relative| !relative.is_empty())
        })
        .collect()
}

/// The arguments of the read an after-tool event makes for `tool` on `relative`.
fn after_tool_read(cx: &Context<'_>, tool: ToolKind, relative: &str) -> Option<(&'static str, Map<String, Value>)> {
    let mut arguments = Map::new();
    let name = match tool {
        ToolKind::Edit => {
            arguments.insert("path".into(), json!(relative));
            "airk_covering_tests"
        }
        ToolKind::Read | ToolKind::Search => {
            arguments.insert("target".into(), json!(relative));
            "airk_related_code"
        }
        ToolKind::Other => return None,
    };
    if let Some(profile) = &cx.profile {
        arguments.insert("assist_profile".into(), json!(profile));
    }
    arguments.insert("assist_hook".into(), json!(cx.model));
    Some((name, arguments))
}

/// `hooks.prefetch`: start the after-tool read now, so the after-tool event collects it.
fn prefetch(cx: &Context<'_>, tool: ToolKind, index: &str, inside: &[String]) {
    let Some(relative) = inside.first() else { return };
    let Some((name, arguments)) = after_tool_read(cx, tool, relative) else { return };
    let id = prefetch_key(cx.key, name, &arguments);
    let state = cx.state.clone();
    let call = open_call(index, name, arguments);
    let Ok(mut hooks) = cx.state.agent_hooks.lock() else { return };
    if hooks.prefetched.contains_key(&id) {
        return;
    }
    while hooks.prefetched.len() >= MAX_PREFETCH {
        let Some(oldest) = hooks.prefetched.keys().next().cloned() else { break };
        if let Some(handle) = hooks.prefetched.remove(&oldest) {
            handle.abort();
        }
    }
    hooks.prefetched.insert(id, tokio::spawn(async move { open_reads::response(&state, call).await }));
}

fn open_call(index: &str, tool: &str, arguments: Map<String, Value>) -> open_reads::OpenCall {
    open_reads::OpenCall {
        index_names: vec![index.to_owned()],
        set_names: Vec::new(),
        workspace: None,
        configured_scope: None,
        tool: tool.into(),
        arguments,
        mode: airk_core::service::ToolResponseMode::Full,
        client: airk_core::usage::ClientFamily::ClaudeCode,
    }
}

/// One read for a hook: a prefetched result when there is one, else the read itself, within
/// `deadline`. `None` when it was not ready in time.
async fn read_within(
    cx: &Context<'_>,
    index: &str,
    tool: &str,
    arguments: Map<String, Value>,
    deadline: std::time::Duration,
) -> Option<airk_core::service::ControlResponse> {
    let id = prefetch_key(cx.key, tool, &arguments);
    let ready = cx.state.agent_hooks.lock().ok().and_then(|mut hooks| hooks.prefetched.remove(&id));
    match ready {
        Some(handle) => tokio::time::timeout(deadline, handle).await.ok().and_then(Result::ok),
        None => tokio::time::timeout(deadline, open_reads::response(cx.state, open_call(index, tool, arguments)))
            .await
            .ok(),
    }
}

async fn after_tool(cx: &Context<'_>, tool: ToolKind, folder: &locate::Located, inside: &[String]) -> anyhow::Result<HookReply> {
    let s = cx.s;
    match tool {
        ToolKind::Read | ToolKind::Search => {
            // After a search or a read on tracing work, a few related locations (decision A13).
            let (tracing, expired) = {
                let mut hooks = cx.state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
                let policy = hooks.policy.clone();
                if tool == ToolKind::Read {
                    hooks.sessions.note_paths(&policy, cx.key, inside, &[]);
                }
                let record = hooks.sessions.get(cx.key);
                (
                    record
                        .and_then(|record| record.working.as_ref())
                        .is_some_and(|working| {
                            working.read.len() >= settings::usize_of(s.related_tracing_reads) && working.edited.is_empty()
                        }),
                    record.is_some_and(|record| record.expired),
                )
            };
            let wanted = match s.related_tools.as_str() {
                "read" => tool == ToolKind::Read,
                "search" => tool == ToolKind::Search,
                _ => true,
            };
            if !s.fact_related || !wanted {
                return Ok(HookReply::nothing(HookReason::Disabled));
            }
            if !tracing || inside.is_empty() || (expired && s.expired_stricter) {
                return Ok(HookReply::nothing(if tool == ToolKind::Read { HookReason::Observed } else { HookReason::NothingToAdd }));
            }
            related_after_read(cx, folder, inside).await
        }
        ToolKind::Other => Ok(HookReply::nothing(HookReason::NothingToAdd)),
        ToolKind::Edit => {
            if !s.fact_covering {
                let mut hooks = cx.state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
                let policy = hooks.policy.clone();
                hooks.sessions.note_paths(&policy, cx.key, &[], inside);
                return Ok(HookReply::nothing(HookReason::Disabled));
            }
            covering_after_edit(cx, folder, inside).await
        }
    }
}

/// Whether `text` fits what may still be added before the next prompt (`hooks.addition.maxBytesPerPrompt`).
fn fits_prompt_bytes(cx: &Context<'_>, text: &str) -> bool {
    cx.state.agent_hooks.lock().ok().is_some_and(|hooks| {
        hooks.sessions.get(cx.key).is_none_or(|record| {
            record.request_bytes + text.len() <= settings::usize_of(cx.s.addition_max_bytes_per_prompt)
        })
    })
}

/// The session map for a new session or sub-agent, through the canonical read of the located index.
/// Given once a record; again when `again` (a compaction or resume the settings repeat it for).
async fn map_at_start(cx: &Context<'_>, folder: &locate::Located, focus: MapFocus, again: bool) -> anyhow::Result<HookReply> {
    let fact = "map";
    let supplied = {
        let hooks = cx.state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
        hooks.sessions.was_supplied(cx.key, fact)
    };
    if supplied && !again {
        return Ok(HookReply::nothing(HookReason::AlreadySupplied));
    }
    let mut arguments = Map::new();
    arguments.insert("focus".into(), serde_json::to_value(focus)?);
    if let Some(profile) = &cx.profile {
        arguments.insert("assist_profile".into(), json!(profile));
    }
    arguments.insert("assist_hook".into(), json!(false));
    if let Some(cap) = cx.s.client_cap(client_family(cx.key)) {
        arguments.insert("max_tokens".into(), json!(cap));
    }
    if !folder.relative.is_empty() {
        arguments.insert("folder".into(), json!(folder.relative));
    }
    let deadline = std::time::Duration::from_millis(cx.s.deadline_start_ms);
    let Some(response) = read_within(cx, &folder.index, "airk_session_map", arguments, deadline).await else {
        return Ok(HookReply::nothing(HookReason::Late));
    };
    let Some(map) = tool_reply(&response, MAP_SCHEMA) else {
        return Ok(HookReply::nothing(HookReason::NothingToAdd));
    };
    let Some(text) = map.get("text").and_then(Value::as_str).filter(|text| !text.is_empty()) else {
        return Ok(HookReply::nothing(HookReason::NothingToAdd));
    };
    let mut hooks = cx.state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
    let policy = hooks.policy.clone();
    hooks.sessions.supplied(&policy, cx.key, fact, cx.now);
    // The map is a session's own starting context, not a per-request addition.
    hooks.sessions.prompt(cx.key);
    hooks.save(cx.control);
    Ok(HookReply::added(text.to_owned()))
}

/// The client's name in the settings' `map.clientCap.*`.
fn client_family(key: &SessionKey) -> &'static str {
    match key.client {
        airk_core::agent_assist::hook::HookClient::ClaudeCode => "claude",
    }
}

/// Related locations for a file just read or searched: facts only, confirmed in the working folder,
/// never a file the session has already read (`hooks.related.skipRead`), never one already supplied.
async fn related_after_read(cx: &Context<'_>, folder: &locate::Located, paths: &[String]) -> anyhow::Result<HookReply> {
    let mut last_reason = HookReason::NothingToAdd;
    let deadline = std::time::Duration::from_millis(if cx.model {
        cx.s.deadline_after_tool_model_ms
    } else {
        cx.s.deadline_after_tool_ms
    });
    for relative in paths.iter().take(2) {
        let fact = format!("related:{relative}");
        let decision = {
            let hooks = cx.state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
            hooks.sessions.decide(&hooks.policy, cx.key, &fact)
        };
        match decision {
            Decision::AlreadySupplied => {
                last_reason = HookReason::AlreadySupplied;
                continue;
            }
            Decision::BudgetSpent => return Ok(HookReply::nothing(HookReason::BudgetSpent)),
            Decision::Supply => {}
        }
        let Some((tool, arguments)) = after_tool_read(cx, ToolKind::Read, relative) else { continue };
        let Some(response) = read_within(cx, &folder.index, tool, arguments, deadline).await else {
            last_reason = HookReason::Late;
            continue;
        };
        let Some(reply) = tool_reply(&response, airk_core::agent_assist::tools::RELATED_SCHEMA) else { continue };
        let hooks = cx.state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
        let policy = hooks.policy.clone();
        let names: Vec<String> = if cx.s.prompt_use_names {
            hooks
                .sessions
                .get(cx.key)
                .and_then(|record| record.working.as_ref())
                .map(|working| working.names.iter().cloned().collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let options = RelatedOptions {
            wording: cx.wording,
            min: settings::usize_of(cx.s.related_min),
            max: settings::usize_of(cx.s.related_max),
            names: &names,
        };
        let skip_read = cx.s.related_skip_read;
        let rendered = render_related_with(
            &reply,
            &folder.root,
            relative,
            &|path| skip_read && hooks.sessions.has_read(cx.key, path),
            &|id| hooks.sessions.decide(&policy, cx.key, id) == Decision::Supply,
            &options,
        );
        if let Some((text, ids)) = rendered {
            drop(hooks);
            if !fits_prompt_bytes(cx, &text) {
                return Ok(HookReply::nothing(HookReason::BudgetSpent));
            }
            let mut hooks = cx.state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
            hooks.sessions.supplied(&policy, cx.key, &fact, cx.now);
            for id in &ids {
                hooks.sessions.supplied(&policy, cx.key, id, cx.now);
            }
            hooks.sessions.add_bytes(cx.key, text.len());
            hooks.save(cx.control);
            return Ok(HookReply::added(text));
        }
    }
    Ok(HookReply::nothing(last_reason))
}

/// How related locations are chosen and worded.
pub(super) struct RelatedOptions<'a> {
    pub(super) wording: Wording,
    pub(super) min: usize,
    pub(super) max: usize,
    /// Names from the session's prompts: locations that mention one come first.
    pub(super) names: &'a [String],
}

/// Two to four related locations as statements of fact, or `None`, with the default settings.
#[cfg(test)]
pub(super) fn render_related(
    reply: &Value,
    root: &str,
    relative: &str,
    already_read: &dyn Fn(&str) -> bool,
    may_supply: &dyn Fn(&str) -> bool,
) -> Option<(String, Vec<String>)> {
    let defaults = AssistSettings::default();
    let options = RelatedOptions {
        wording: Wording::of(&defaults),
        min: settings::usize_of(defaults.related_min),
        max: settings::usize_of(defaults.related_max),
        names: &[],
    };
    render_related_with(reply, root, relative, already_read, may_supply, &options)
}

/// Related locations as statements of fact, or `None`. Each returned identifier is the session
/// fact for one location (`related-at:<path>:<start>`).
pub(super) fn render_related_with(
    reply: &Value,
    root: &str,
    relative: &str,
    already_read: &dyn Fn(&str) -> bool,
    may_supply: &dyn Fn(&str) -> bool,
    options: &RelatedOptions<'_>,
) -> Option<(String, Vec<String>)> {
    let wording = options.wording;
    let mut locations: Vec<&Value> = reply.get("locations")?.as_array()?.iter().collect();
    if !options.names.is_empty() {
        let mentions = |location: &Value| {
            let path = location.get("path").and_then(Value::as_str).unwrap_or("");
            let why = location.get("why").and_then(Value::as_str).unwrap_or("");
            let name = location.get("name").and_then(Value::as_str).unwrap_or("");
            options.names.iter().any(|n| path.contains(n.as_str()) || why.contains(n.as_str()) || name == n)
        };
        locations.sort_by_key(|location| !mentions(location));
    }
    let mut lines = Vec::new();
    let mut ids = Vec::new();
    for location in locations {
        if lines.len() == options.max {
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
        lines.push(format!("- {}:{start}-{end} ({role}): {why}", wording.path(path)));
        ids.push(id);
    }
    if lines.len() < options.min {
        return None;
    }
    let mut text = format!("Related to {}{}:\n{}", wording.path(relative), wording.source(), lines.join("\n"));
    if wording.full {
        text.push_str("\nThese places are linked to the file just read by the index's facts (calls, uses, configuration), not by guesswork.");
    }
    cut_to(&mut text, wording.max_bytes, false);
    Some((text, ids))
}

/// Cut `text` at a line boundary to at most `max` bytes, saying so when `note`.
fn cut_to(text: &mut String, max: usize, note: bool) {
    if text.len() <= max {
        return;
    }
    let mut cut = max;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text.truncate(cut);
    if let Some(line) = text.rfind('\n') {
        text.truncate(line);
    }
    if note {
        text.push_str("\n(cut to the hook's size limit)");
    }
}

async fn covering_after_edit(cx: &Context<'_>, folder: &locate::Located, edited: &[String]) -> anyhow::Result<HookReply> {
    let mut parts = Vec::new();
    let mut facts = Vec::new();
    let mut last_reason = HookReason::NothingToAdd;
    let deadline = std::time::Duration::from_millis(cx.s.deadline_after_tool_ms);
    let options = CoveringOptions {
        wording: cx.wording,
        max_tests: settings::usize_of(cx.s.covering_max_tests),
        include_command: cx.s.covering_include_command,
        working_folder_only: cx.s.covering_working_folder_only,
    };
    for relative in edited {
        let fact = format!("tests:{relative}");
        let decision = {
            let mut hooks = cx.state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
            let policy = hooks.policy.clone();
            hooks.sessions.note_paths(&policy, cx.key, &[], std::slice::from_ref(relative));
            hooks.sessions.decide(&policy, cx.key, &fact)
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
        let Some((tool, arguments)) = after_tool_read(cx, ToolKind::Edit, relative) else { continue };
        let Some(response) = read_within(cx, &folder.index, tool, arguments, deadline).await else {
            last_reason = HookReason::Late;
            continue;
        };
        let Some(reply) = tool_reply(&response, airk_core::agent_assist::TESTS_SCHEMA) else { continue };
        if let Some(text) = render_with(&reply, &folder.root, relative, &options) {
            parts.push(text);
            facts.push(fact);
        }
    }
    if parts.is_empty() {
        return Ok(HookReply::nothing(last_reason));
    }
    let mut text = parts.join("\n");
    cut_to(&mut text, cx.wording.max_bytes, true);
    if !fits_prompt_bytes(cx, &text) {
        return Ok(HookReply::nothing(HookReason::BudgetSpent));
    }
    let mut hooks = cx.state.agent_hooks.lock().map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
    let policy = hooks.policy.clone();
    for fact in &facts {
        hooks.sessions.supplied(&policy, cx.key, fact, cx.now);
    }
    hooks.sessions.add_bytes(cx.key, text.len());
    hooks.save(cx.control);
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

/// How covering tests are chosen and worded.
pub(super) struct CoveringOptions {
    pub(super) wording: Wording,
    pub(super) max_tests: usize,
    pub(super) include_command: bool,
    pub(super) working_folder_only: bool,
}

/// A short statement of fact with the default settings.
#[cfg(test)]
pub(super) fn render(reply: &Value, root: &str, relative: &str) -> Option<String> {
    let defaults = AssistSettings::default();
    render_with(
        reply,
        root,
        relative,
        &CoveringOptions {
            wording: Wording::of(&defaults),
            max_tests: settings::usize_of(defaults.covering_max_tests),
            include_command: defaults.covering_include_command,
            working_folder_only: defaults.covering_working_folder_only,
        },
    )
}

/// A short statement of fact: each covering test file confirmed to exist in the working folder
/// (`hooks.covering.workingFolderOnly`), why it covers the change, and the command that runs only
/// those (`hooks.covering.includeCommand`). `None` when nothing is confirmed.
pub(super) fn render_with(reply: &Value, root: &str, relative: &str, options: &CoveringOptions) -> Option<String> {
    let wording = options.wording;
    let links = reply.get("links")?.as_array()?;
    let mut lines = Vec::new();
    let mut confirmed = Vec::new();
    for link in links.iter().take(options.max_tests) {
        let path = link.get("path")?.as_str()?;
        // Live confirmation: a test AIRK cannot find in the working folder is left out.
        if options.working_folder_only && !Path::new(root).join(path).is_file() {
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
        lines.push(format!("- {}: {why}", wording.path(path)));
        confirmed.push(path.to_owned());
    }
    if lines.is_empty() {
        return None;
    }
    let mut text = format!("Tests that cover {}{}:\n{}", wording.path(relative), wording.source(), lines.join("\n"));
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
    if options.include_command && !commands.is_empty() {
        text.push_str(&format!("\nTo run only these: {}", commands.join(" ; ")));
    }
    if wording.full {
        text.push_str("\nThese test files exercise the code just edited; running only them checks the change.");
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
