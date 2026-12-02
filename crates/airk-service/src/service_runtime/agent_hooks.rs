// SPDX-License-Identifier: Apache-2.0
//! The hook operation (`docs/arbiter/back-to-rust.md` Phase 2, steps 2.2,
//! 2.3 and 2.5; contract `airk-core/src/agent_assist/CONTRACT.md` decisions
//! A4 to A7). One neutral event a call, from `airkctl hook <client> <event>`:
//! resolve the working folder to an index, keep the session record, and after
//! an edit add the tests that cover each changed file and the command that runs
//! individual tests, confirmed against the live working folder.
//!
//! Reads go through the canonical open read (`open_reads`), so a hook addition
//! and an `airk_covering_tests` reply are the same facts. Nothing here runs a
//! test, writes into a repository or denies a tool. Every failure answers
//! "nothing", which the adapter turns into an empty hook output.
mod acceptance;
mod accessibility;
mod admission;
#[cfg(test)]
mod adversarial;
mod api_docs;
mod attribution;
mod behavior;
mod budget;
mod claims;
mod configuration;
mod contention;
mod covering;
mod data_sinks;
mod definitions;
mod demo;
mod dependency_api;
mod diagnostic;
mod doc_links;
mod evidence;
mod expectations;
mod failure_link;
mod frontmatter;
mod generated;
mod layout;
mod measure_caption;
mod measures;
mod obligations;
mod onboarding;
mod options;
mod persisted;
mod plan_deps;
mod projection;
mod proposals;
mod prose;
mod receipts;
mod reconcile;
mod regression;
mod render;
mod repro;
mod research;
mod revision_history;
mod rollout;
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
mod search;
mod session_evidence;
mod support;
mod test_matrix;
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "Phase 6C installs the consumers")
)]
mod text;
mod timeline;
mod units;
use super::{State, open_reads, unix_ms};
use admission::{admit_after_read, admit_legacy_after_read};
use airk_core::agent_assist::{
    hook::{HookEvent, HookEventKind, HookReason, HookReply, Observation, SettingsStamp, ToolKind},
    locate::{self, IndexRoot},
    map::{MAP_SCHEMA, MapFocus},
    session::{
        Decision, PersistedSessions, Policy, PromptFinish, PromptUpdate, SessionKey,
        SessionSummary, Sessions, TaskBoundary, TaskInstall, TaskKind, TaskPayload,
        TutorialRequest,
    },
    settings::{self, AssistSettings},
};
use covering::covering_after_tool;
use serde_json::{Map, Value, json};
use std::{path::Path, sync::Arc};

/// The supplied-facts list survives a restart in this owner-private file of the control root.
pub(super) const STATE_FILE: &str = "agent-sessions.json";
/// The user's silent folders, written by `airkctl agents silence`.
pub(super) const SILENT_FILE: &str = "agent-silent-folders.json";
const MAX_STATE_BYTES: usize = 4 * 1024 * 1024;
const MAX_SILENT_BYTES: usize = 256 * 1024;

// Decisions 9 and 10 cut off automatic context in the service as well as in
// the adapter. Keep the dormant implementation together for the separate
// reviewed removal, including the legacy wire shapes old adapters still send.
const LEGACY_HOOK_CONTEXT: bool = false;

#[derive(Default)]
pub(super) struct Hooks {
    sessions: Sessions,
    /// From the settings in force at the latest event (`sessions.*`, `hooks.budget.*`).
    policy: Policy,
    /// `sessions.stateFileBytes`; the compiled bound until the first event.
    state_bytes: usize,
    loaded: bool,
    /// `hooks.prefetch`: reads started at a before-tool event, by session, tool and arguments.
    prefetched: std::collections::BTreeMap<
        String,
        tokio::task::JoinHandle<airk_core::service::ControlResponse>,
    >,
    /// After-read resolution gate (decisions A16 and A17), shared by C2 and C3.
    generated: Arc<generated::Gate>,
    receipts: receipts::Cache,
    failure_link: failure_link::Cache,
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
        if let Ok(Some(bytes)) =
            airk_ipc::private_record::read_private(control, STATE_FILE, self.state_limit())
            && let Ok(state) = serde_json::from_slice::<PersistedSessions>(&bytes)
            && let Ok(sessions) = Sessions::restore(&self.policy, state, seconds())
        {
            self.sessions.install_restored(sessions);
        }
    }

    fn state_limit(&self) -> usize {
        if self.state_bytes == 0 {
            MAX_STATE_BYTES
        } else {
            self.state_bytes.max(MAX_STATE_BYTES)
        }
    }

    fn save(&self, control: &Path) {
        let limit = if self.state_bytes == 0 {
            MAX_STATE_BYTES
        } else {
            self.state_bytes
        };
        if let Ok(bytes) = serde_json::to_vec(&self.sessions.persisted())
            && bytes.len() <= limit
        {
            let _ = airk_ipc::private_record::write_private(
                control,
                STATE_FILE,
                &bytes,
                self.state_limit(),
                true,
            );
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
        airk_ipc::private_record::write_private(
            &self.root,
            SETTINGS_FILE,
            bytes,
            MAX_FILE_BYTES,
            true,
        )
        .map_err(|error| std::io::Error::other(format!("{error:#}")))
    }
}

/// Install the settings store of this service's control folder for the whole process.
pub(super) fn install_settings(control: &Path) {
    use airk_core::agent_assist::settings::{SETTINGS_FILE, Store, install};
    install(std::sync::Arc::new(Store::with_io(
        control.join(SETTINGS_FILE),
        Box::new(PrivateSettingsIo {
            root: control.to_path_buf(),
        }),
    )));
}

/// `AgentSettings` and `AgentSettingsApply`.
pub(super) fn settings_read(section: &str) -> airk_core::service::ControlResponse {
    use airk_core::service::ControlResponse;
    match airk_core::agent_assist::settings::store() {
        Some(store) => ControlResponse::AgentSettings {
            document: store.document(section),
        },
        None => ControlResponse::Failure {
            code: "agent_settings_unavailable".into(),
        },
    }
}

pub(super) fn settings_apply(
    request: &airk_core::agent_assist::settings::SettingsApply,
    owner: bool,
) -> airk_core::service::ControlResponse {
    use airk_core::service::ControlResponse;
    let Some(store) = airk_core::agent_assist::settings::store() else {
        return ControlResponse::Failure {
            code: "agent_settings_unavailable".into(),
        };
    };
    let result = if owner {
        store.apply_owner(request)
    } else {
        store.apply(request)
    };
    match result {
        Ok(document) => ControlResponse::AgentSettings { document },
        Err((code, _)) => ControlResponse::Failure { code },
    }
}

/// The user's silent folders; none when the file is absent or unreadable.
pub(super) fn silent_folders(control: &Path) -> Vec<String> {
    let Ok(Some(bytes)) =
        airk_ipc::private_record::read_private(control, SILENT_FILE, MAX_SILENT_BYTES)
    else {
        return Vec::new();
    };
    serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| value.get("folders").cloned())
        .and_then(|folders| serde_json::from_value::<Vec<String>>(folders).ok())
        .unwrap_or_default()
}

fn in_silenced_folder(control: &Path, cwd: &str) -> bool {
    locate::silenced(&silent_folders(control), cwd, case_insensitive())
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

/// Answer one hook event without adding context.
pub(super) async fn event(state: &Arc<State>, event: HookEvent) -> HookReply {
    if !LEGACY_HOOK_CONTEXT {
        // An I1 hook's vendor session ID does not authorize a Workbench row.
        // The trail owner must establish that binding before enabling writes.
        let reason = if event.validate().is_err() {
            HookReason::Failed
        } else if in_silenced_folder(&state.control_root, &event.cwd) {
            HookReason::Silenced
        } else {
            HookReason::Disabled
        };
        return HookReply::nothing(reason);
    }
    let started = std::time::Instant::now();
    let profile = event.profile.clone();
    let traced = event.clone();
    let mut failure = failure_link::Note::default();
    let mut outcome = match answer(state, event, &mut failure).await {
        Ok(outcome) => outcome,
        Err(_) => Outcome::plain(HookReply::nothing(HookReason::Failed)),
    };
    let resolved = outcome
        .resolved
        .take()
        .unwrap_or_else(|| settings::resolve(profile.as_deref(), None));
    outcome.reply.settings = Some(SettingsStamp::of(&resolved));
    failure.trace(
        &state.control_root,
        &traced,
        &resolved.settings.failure_link,
        resolved.settings.shadow,
    );
    trace(
        &state.control_root,
        &resolved,
        &traced,
        &outcome,
        started.elapsed(),
    );
    outcome.reply
}

/// A reply and what it was decided with.
struct Outcome {
    reply: HookReply,
    resolved: Option<settings::Resolved>,
    /// In shadow mode, the text that would have been added.
    shadowed: Option<String>,
    ranking: Vec<Value>,
}

impl Outcome {
    fn plain(reply: HookReply) -> Self {
        Self {
            reply,
            resolved: None,
            shadowed: None,
            ranking: Vec::new(),
        }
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
    if !outcome.ranking.is_empty() {
        let mut ranking = outcome.ranking.clone();
        if added.is_none() {
            for item in &mut ranking {
                item["selected"] = Value::Null;
            }
        }
        record["ranking"] = Value::Array(ranking);
    }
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
    append_private_trace(control, TRACE_FILE, "agent-trace.1.jsonl", line);
}

fn append_private_trace(control: &Path, name: &str, older: &str, line: &str) {
    use std::io::Write;
    static TRACE_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_write) = TRACE_WRITE.lock() else {
        return;
    };
    let path = control.join(name);
    match std::fs::symlink_metadata(&path) {
        Ok(meta) => {
            if !meta.file_type().is_file() || airk_ipc::private_record::private_file(&path).is_err()
            {
                return;
            }
            if meta.len() > MAX_TRACE_BYTES {
                let _ = std::fs::rename(&path, control.join(older));
                let _ = airk_ipc::private_record::write_private(
                    control,
                    name,
                    line.as_bytes(),
                    line.len(),
                    false,
                );
                return;
            }
            if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(&path) {
                let _ = file.write_all(line.as_bytes());
            }
        }
        Err(_) => {
            let _ = airk_ipc::private_record::write_private(
                control,
                name,
                line.as_bytes(),
                line.len(),
                false,
            );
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
        let style = if self.wiki {
            render::CitationStyle::Wiki
        } else {
            render::CitationStyle::Plain
        };
        render::render_citation(path, None, style).map_or_else(
            || "location withheld".to_owned(),
            |path| path.text().to_owned(),
        )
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

/// Resolve the index and working root identically for prompt settings and generated hints.
async fn hook_folder(
    state: &State,
    cwd: &str,
) -> anyhow::Result<
    Option<(
        locate::Located,
        String,
        Option<session_evidence::IndexSource>,
    )>,
> {
    let sources = open_reads::catalog_sources(state).await?;
    let roots: Vec<IndexRoot> = sources
        .iter()
        .flat_map(|source| {
            let index = source.index_id.to_string();
            std::iter::once(&source.canonical_path)
                .chain(&source.aliases)
                .map(move |root| IndexRoot {
                    index: index.clone(),
                    root: root.clone(),
                })
        })
        .collect();
    Ok(
        locate::bind_folder(&roots, cwd, case_insensitive(), || worktree(cwd))?.map(|binding| {
            let source = session_evidence::index_source(&sources, &binding.folder);
            (binding.folder, binding.working_root, source)
        }),
    )
}

/// A64-W read-only probe for the adapter. The event subsequently rechecks settings and root.
pub(super) async fn prompt_context(
    state: &State,
    cwd: &str,
    profile: Option<&str>,
    budget_ms: u8,
) -> Vec<airk_core::agent_assist::hook::PromptDetector> {
    use airk_core::agent_assist::hook::{MAX_FIELD_BYTES, PromptDetector};
    if !LEGACY_HOOK_CONTEXT
        || !(1..=50).contains(&budget_ms)
        || cwd.is_empty()
        || cwd.len() > MAX_FIELD_BYTES
        || cwd.chars().any(char::is_control)
        || profile.is_some_and(|name| {
            name.is_empty()
                || name.len() > 64
                || !name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        })
    {
        return Vec::new();
    }
    let deadline =
        tokio::time::Instant::now() + std::time::Duration::from_millis(u64::from(budget_ms));
    generated::within(deadline, async {
        if in_silenced_folder(&state.control_root, cwd) {
            return Vec::new();
        }
        let Ok(Some((folder, _, _))) = hook_folder(state, cwd).await else {
            return Vec::new();
        };
        let resolved = settings::resolve(profile, Some(&folder.root));
        if tokio::time::Instant::now() >= deadline || !resolved.settings.hooks_user_prompt {
            return Vec::new();
        }
        PromptDetector::configured(&resolved.settings)
    })
    .await
    .unwrap_or_default()
}

pub(super) fn command_receipts_enabled() -> bool {
    if !LEGACY_HOOK_CONTEXT {
        return false;
    }
    let settings = settings::resolve(None, None).settings;
    settings.fact_command_receipts || settings.failure_link != "off"
}

pub(super) fn failure_link_enabled() -> bool {
    LEGACY_HOOK_CONTEXT && settings::resolve(None, None).settings.failure_link != "off"
}

async fn answer(
    state: &Arc<State>,
    event: HookEvent,
    failure: &mut failure_link::Note,
) -> anyhow::Result<Outcome> {
    let started = tokio::time::Instant::now();
    event.validate()?;
    let control = state.control_root.clone();
    let key = SessionKey {
        client: event.client,
        session: event.session.clone(),
        agent: event.agent.clone(),
    };
    let now = seconds();
    let profile = event.profile.as_deref();
    let is_prompt = matches!(&event.event, HookEventKind::UserPromptSubmit { .. });
    let link_enabled = failure_link_enabled();
    if let Ok(mut hooks) = state.agent_hooks.lock() {
        failure.epoch = hooks.failure_link.intake(&key, &event, link_enabled);
    }
    // Observe edit and lifetime boundaries even when their ordinary reply is disabled.
    if matches!(
        event.event,
        HookEventKind::PreToolUse {
            tool: ToolKind::Edit,
            ..
        } | HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            ..
        } | HookEventKind::SessionEnd
            | HookEventKind::SessionStart {
                source: airk_core::agent_assist::hook::StartSource::Clear
            }
    ) && let Ok(mut hooks) = state.agent_hooks.lock()
    {
        hooks.receipts.note_event(&key, &event.event, &event.cwd);
        if matches!(
            event.event,
            HookEventKind::SessionEnd
                | HookEventKind::SessionStart {
                    source: airk_core::agent_assist::hook::StartSource::Clear
                }
        ) {
            let boundary = if matches!(event.event, HookEventKind::SessionEnd) {
                TaskBoundary::End
            } else {
                TaskBoundary::Clear
            };
            hooks.sessions.task_boundary(&key, boundary);
        }
    }
    // A prompt starts a new turn before any lookup, enabled or not, so a read still being
    // resolved for the previous turn cannot pass its ticket (decision A16).
    let prompt_permit = if is_prompt && let Ok(mut hooks) = state.agent_hooks.lock() {
        // A lazy state load must not replace the generation captured during intake.
        hooks.load(&control);
        let policy = hooks.policy.clone();
        hooks
            .sessions
            .begin_hook_prompt(&key, &event.cwd, &policy, now)
    } else {
        None
    };
    if matches!(
        event.event,
        HookEventKind::PreToolUse {
            tool: ToolKind::Edit,
            ..
        } | HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            ..
        } | HookEventKind::PreCompact
            | HookEventKind::SessionStart {
                source: airk_core::agent_assist::hook::StartSource::Compact
                    | airk_core::agent_assist::hook::StartSource::Clear,
            }
    ) && let Ok(mut hooks) = state.agent_hooks.lock()
    {
        if matches!(
            event.event,
            HookEventKind::PreCompact
                | HookEventKind::SessionStart {
                    source: airk_core::agent_assist::hook::StartSource::Compact,
                }
        ) {
            hooks.sessions.task_boundary(&key, TaskBoundary::Compact);
        } else if matches!(
            event.event,
            HookEventKind::PreToolUse {
                tool: ToolKind::Edit,
                ..
            } | HookEventKind::PostToolUse {
                tool: ToolKind::Edit,
                ..
            }
        ) {
            hooks.sessions.task_boundary(&key, TaskBoundary::Edit);
        }
        hooks.sessions.close_configuration_launch(&key);
        hooks.sessions.close_diagnose_root(&key);
    }
    let prompt_resolution = if is_prompt {
        match hook_folder(state, &event.cwd).await {
            Err(error) if error.is::<locate::LocateRefusal>() => Err(error),
            result => Ok(result.ok().flatten()),
        }
    } else {
        Ok(None)
    };
    let prompt_folder = prompt_resolution.as_ref().ok().and_then(Option::as_ref);
    let prompt_silenced = is_prompt && in_silenced_folder(&control, &event.cwd);
    let first = settings::resolve(
        profile,
        prompt_folder.map(|(folder, _, _)| folder.root.as_str()),
    );
    let s = first.settings.clone();
    let policy = hook_policy(&s);
    let plain = |reply: HookReply| {
        Ok(Outcome {
            reply,
            resolved: Some(first.clone()),
            shadowed: None,
            ranking: Vec::new(),
        })
    };
    if !event_enabled(&s, &event.event) {
        if let Some(permit) = prompt_permit {
            let mut hooks = state
                .agent_hooks
                .lock()
                .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
            if hooks.sessions.finish_hook_prompt(
                &key,
                permit,
                PromptUpdate {
                    policy: &policy,
                    now: seconds(),
                    ordinary_enabled: false,
                    tasks: Vec::new(),
                },
            ) != PromptFinish::Stale
            {
                hooks.sessions.set_clues(&key, &Default::default());
            }
        }
        return plain(HookReply::nothing(HookReason::Disabled));
    }
    // The turn a read's generated-file hint belongs to, taken before any lookup (decision A16).
    let ticket;
    // Session bookkeeping that needs no index: prompts, compaction and the end of a session.
    {
        let mut hooks = state
            .agent_hooks
            .lock()
            .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
        hooks.policy = policy.clone();
        hooks.state_bytes = settings::usize_of(s.session_state_bytes);
        hooks.load(&control);
        if !s.fact_command_receipts {
            hooks.receipts.clear(None);
        }
        match &event.event {
            HookEventKind::SessionEnd => {
                hooks.sessions.end(&key);
                hooks
                    .prefetched
                    .retain(|k, _| !k.starts_with(&format!("{key:?}|")));
                hooks.save(&control);
                return plain(HookReply::nothing(HookReason::Ended));
            }
            HookEventKind::PreCompact => {
                hooks.sessions.forget_observations(&key);
                // `hooks.repeat.factsAfterCompact`: earlier facts may be given once more.
                if s.repeat_facts_after_compact {
                    hooks.sessions.compacting(&key);
                    hooks.save(&control);
                }
                return plain(HookReply::nothing(HookReason::Observed));
            }
            HookEventKind::UserPromptSubmit { names, clues } => {
                let Some(permit) = prompt_permit else {
                    return plain(HookReply::nothing(HookReason::Observed));
                };
                let mut install = Vec::new();
                if let Some((_, root, _)) = prompt_folder {
                    if s.fact_command_receipts
                        && let Some(name) = clues.receipt_test()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::TestReceipt(name.to_owned()),
                        });
                    }
                    if s.fact_claim_sources && clues.fact_check() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::ClaimCheck,
                        });
                    }
                    if s.fact_term_definitions
                        && let Some(term) = clues.define_term()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::Definition(term.to_owned()),
                        });
                    }
                    if s.fact_proposal_decisions && clues.review_proposal() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::ProposalCheck,
                        });
                    }
                    if s.fact_prose_invariants && clues.edit_prose() {
                        // Only one named Markdown file binds the rewrite to a document.
                        let mut named = clues
                            .identifiers
                            .iter()
                            .filter(|path| claims::is_prose(path) && claims::safe_path(path));
                        if let (Some(path), None) = (named.next(), named.next()) {
                            install.push(TaskInstall {
                                root,
                                payload: TaskPayload::ProseEdit(path.clone()),
                            });
                        }
                    }
                    if s.fact_configuration_overrides
                        && let Some(launch) = clues.configuration_launch()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::ConfigurationLaunch(launch.to_owned()),
                        });
                    }
                    if s.fact_reverted_change
                        && let Some(revision) = clues.restore_reverted()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::RestoreReverted(revision.to_owned()),
                        });
                    }
                    if s.fact_finding_review
                        && let Some(payload) = TaskPayload::finding_review(clues)
                    {
                        install.push(TaskInstall { root, payload });
                    }
                    if s.fact_upgrade_path
                        && let Some((from, to)) = clues.upgrade_guide()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::UpgradeGuide {
                                from: from.to_owned(),
                                to: to.to_owned(),
                            },
                        });
                    }
                    if s.fact_change_handoff
                        && let Some(payload) = TaskPayload::change_handoff(clues)
                    {
                        install.push(TaskInstall { root, payload });
                    }
                    if s.fact_release_parameters
                        && let Some(tag) = clues.tutorial_release()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::Tutorial(TutorialRequest {
                                tag: tag.to_owned(),
                                script: None,
                                guide: None,
                            }),
                        });
                    }
                    if s.fact_repro_steps
                        && let Some(selector) = clues.repro_selector()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::Reproduction(selector.to_owned()),
                        });
                    }
                    if s.fact_unit_boundaries && clues.unit_fix() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::UnitFix(clues.identifiers.clone()),
                        });
                    }
                    if s.fact_option_evidence
                        && let Some(names) = clues.option_evidence()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::OptionEvidence(names.to_vec()),
                        });
                    }
                    if s.fact_requirement_obligations && clues.audit_requirement() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::RequirementAudit,
                        });
                    }
                    if s.fact_api_declarations
                        && let Some((field, tag)) = clues.api_declaration()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::ApiDeclaration {
                                field: field.to_owned(),
                                tag: tag.map(str::to_owned),
                            },
                        });
                    }
                    if s.fact_dependency_targets
                        && let Some((selector, package, file)) = clues.dependency_fix()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::DependencyTarget {
                                selector: selector.to_owned(),
                                package: package.map(str::to_owned),
                                file: file.map(str::to_owned),
                            },
                        });
                    }
                    if s.fact_release_readiness
                        && let Some(payload) = TaskPayload::release_readiness(clues)
                    {
                        install.push(TaskInstall { root, payload });
                    }
                    if s.fact_incident_timeline && clues.build_timeline() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::Timeline,
                        });
                    }
                    if s.fact_research_sources && clues.synthesize_research() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::Research,
                        });
                    }
                    if s.fact_contention_siblings && clues.fixes_contended_write() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::Contention,
                        });
                    }
                    // N30 (decision A44): an explicit QA or test matrix request.
                    if s.fact_test_matrix && clues.design_test_matrix() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::TestMatrix,
                        });
                    }
                    if s.fact_profile_conditionals
                        && let Some(scope) = clues.profile_conditional_scope()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::ProfileConditionals(scope),
                        });
                    }
                    if s.fact_expectation_sources && clues.update_expectation() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::ExpectationUpdate,
                        });
                    }
                    if s.fact_caller_regressions
                        && let Some((base, head)) = clues.review_change()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::ReviewChange {
                                base: base.to_owned(),
                                head: head.to_owned(),
                            },
                        });
                    }
                    // N40 (decision A38): the request opens an empty held-source slot for the turn.
                    if s.fact_report_reconciliation && clues.reconcile_reports() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::ReportReconciliation(None),
                        });
                    }
                    // N5 (decision A37): one named field for an explicit data-handling review.
                    if s.fact_data_sinks
                        && let Some(field) = clues.data_handling_field()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::DataHandling(field.to_owned()),
                        });
                    }
                    if s.fact_acceptance_criteria && clues.review_acceptance() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::AcceptanceReview,
                        });
                    }
                    if s.fact_rollout_compatibility
                        && let Some([first, second]) = clues.rollout_versions()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::RolloutReview([
                                first.to_owned(),
                                second.to_owned(),
                            ]),
                        });
                    }
                    if s.fact_persisted_formats && clues.changes_encoding() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::PersistedEncoding(clues.identifiers.clone()),
                        });
                    }
                    if s.fact_support_sources
                        && let Some((version, term)) = clues.support_answer()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::SupportAnswer {
                                version: version.to_owned(),
                                term: term.map(str::to_owned),
                            },
                        });
                    }
                    if s.fact_contributor_pins
                        && let Some(component) = clues.contributor_scope()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::ContributorOnboarding(
                                component.map(str::to_owned),
                            ),
                        });
                    }
                    // N37 (decision A53): an explicit decision-summary request for this root.
                    if s.fact_speaker_attribution && clues.summarize_decisions() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::SpeakerAttribution,
                        });
                    }
                    if s.fact_caption_measures && clues.measure_caption() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::MeasureCaption,
                        });
                    }
                    if s.fact_rendered_accessibility && clues.accessibility_check() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::Accessibility,
                        });
                    }
                    if s.fact_release_notes
                        && let Some(payload) = TaskPayload::release_notes(clues)
                    {
                        install.push(TaskInstall { root, payload });
                    }
                    // N42 (decision A61): an explicit demo request with its closed audience constraints.
                    if s.fact_demo_checkpoints
                        && let Some(codes) = clues.prepare_demo()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::DemoCheckpoints(
                                codes.into_iter().map(str::to_owned).collect(),
                            ),
                        });
                    }
                    if s.fact_doc_links && clues.repairs_doc_link() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::DocLinkRepair,
                        });
                    }
                    if s.fact_measure_denominators
                        && let Some(scope) = clues.measure_scope()
                    {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::MeasureComparison(scope),
                        });
                    }
                    if s.fact_plan_prerequisites && clues.plan_implementation() {
                        install.push(TaskInstall {
                            root,
                            payload: TaskPayload::PlanCheck,
                        });
                    }
                }
                let finish = hooks.sessions.finish_hook_prompt(
                    &key,
                    permit,
                    PromptUpdate {
                        policy: &policy,
                        now: seconds(),
                        ordinary_enabled: true,
                        tasks: install,
                    },
                );
                if finish == PromptFinish::Stale {
                    return plain(HookReply::nothing(HookReason::Observed));
                }
                let current_prompt = finish == PromptFinish::Tasks;
                if current_prompt && let Some((folder, root, _)) = prompt_folder {
                    if !prompt_silenced {
                        session_evidence::note_prompt(
                            &mut hooks.sessions,
                            &policy,
                            &key,
                            root,
                            folder,
                            &event.cwd,
                            clues,
                        );
                    }
                    if s.fact_diagnostic_branches {
                        hooks.sessions.set_diagnose_root(&key, root, clues);
                    }
                }
                if prompt_folder.is_some() && s.prompt_ranking != "off" {
                    hooks.sessions.set_clues(&key, clues);
                }
                if s.prompt_use_names {
                    hooks.sessions.note_names(&policy, &key, names);
                }
                if !current_prompt || !s.fact_command_receipts {
                    return plain(HookReply::nothing(HookReason::Observed));
                }
                if clues.receipt_test().is_none() {
                    return plain(HookReply::nothing(HookReason::Observed));
                }
                ticket = hooks.sessions.ticket(&key);
            }
            HookEventKind::PreToolUse { .. } => {
                hooks.sessions.observe(&policy, &key, &event.cwd, now);
                if !s.prefetch && (!link_enabled || failure_link::start_id(&event).is_none()) {
                    return plain(HookReply::nothing(HookReason::Observed));
                }
                ticket = hooks.sessions.ticket(&key).filter(|_| link_enabled);
            }
            HookEventKind::SessionStart { source } => {
                hooks.sessions.observe(&policy, &key, &event.cwd, now);
                ticket = hooks.sessions.ticket(&key).filter(|_| link_enabled);
                if matches!(
                    source,
                    airk_core::agent_assist::hook::StartSource::Compact
                        | airk_core::agent_assist::hook::StartSource::Clear
                ) {
                    hooks.sessions.forget_observations(&key);
                }
            }
            HookEventKind::SubagentStart { .. } => {
                hooks.sessions.observe(&policy, &key, &event.cwd, now);
                ticket = hooks.sessions.ticket(&key).filter(|_| link_enabled);
            }
            HookEventKind::PostToolUse { .. } => {
                hooks.sessions.observe(&policy, &key, &event.cwd, now);
                ticket = hooks.sessions.ticket(&key);
            }
        }
    }
    if prompt_silenced || (!is_prompt && in_silenced_folder(&control, &event.cwd)) {
        clear_receipts_at_ticket(state, &key, ticket.as_ref());
        if let Ok(mut hooks) = state.agent_hooks.lock() {
            hooks.failure_link.lose_scope(&key, failure);
        }
        return plain(HookReply::nothing(HookReason::Silenced));
    }
    let resolution = if is_prompt {
        prompt_resolution
    } else {
        hook_folder(state, &event.cwd).await
    };
    let (folder, working_root, source) = match resolution {
        Ok(Some(binding)) => binding,
        resolution => {
            clear_receipts_at_ticket(state, &key, ticket.as_ref());
            if let Ok(mut hooks) = state.agent_hooks.lock() {
                hooks.failure_link.lose_scope(&key, failure);
            }
            resolution?;
            return plain(HookReply::nothing(HookReason::NotIndexed));
        }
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
        ranking: std::sync::Mutex::new(Vec::new()),
        ticket,
    };
    let receipt_deadline = started + std::time::Duration::from_millis(s.deadline_after_tool_ms);
    let reply = match &event.event {
        HookEventKind::UserPromptSubmit { .. } => {
            let working = locate::Located {
                root: working_root,
                ..folder
            };
            Box::pin(receipts::after_event(&cx, &working, None, receipt_deadline))
                .await
                .unwrap_or_else(|| HookReply::nothing(HookReason::Observed))
        }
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
                let focus =
                    MapFocus::for_agent_type_with(agent_type.as_deref(), &s.map_explore_words);
                map_at_start(&cx, &folder, focus, false).await?
            }
        }
        HookEventKind::PreToolUse { tool, paths } => {
            let inside = inside_paths(paths, &event.cwd, &folder.index, &working_root);
            if s.prefetch {
                prefetch(&cx, *tool, &folder.index, &inside);
                if (*tool == ToolKind::Edit || (*tool == ToolKind::Read && s.covering_on_read))
                    && s.fact_covering
                    && let Some(target) = inside.first()
                {
                    covering::prefetch_ranking(&cx, &folder.index, &working_root, target);
                }
            }
            if link_enabled
                && s.failure_link != "off"
                && let Some(id) = failure_link::start_id(&event)
            {
                let working = locate::Located {
                    root: working_root,
                    ..folder
                };
                failure.reason = Box::pin(failure_link::record_start(
                    &cx,
                    &working,
                    id,
                    failure,
                    receipt_deadline,
                ))
                .await
                .err()
                .unwrap_or(failure_link::Reason::NoCandidate);
            }
            HookReply::nothing(HookReason::Observed)
        }
        HookEventKind::PostToolUse { tool, paths } => {
            let inside = inside_paths(paths, &event.cwd, &folder.index, &working_root);
            let mut returned = Vec::new();
            let mut diagnostic = Vec::new();
            if !event.observations.is_empty()
                || event.tool_evidence.is_some()
                || *tool == ToolKind::Edit
            {
                let mut hooks = state
                    .agent_hooks
                    .lock()
                    .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
                let policy = hook_policy(&s);
                if *tool == ToolKind::Edit {
                    hooks.sessions.forget_edited_ranges(&working_root, &inside);
                }
                if let Some(evidence) = &event.tool_evidence
                    && hooks.sessions.ticket(&key).as_ref() == cx.ticket.as_ref()
                {
                    for candidate in session_evidence::tool_candidates(
                        &event,
                        evidence,
                        &folder,
                        &working_root,
                        source,
                    ) {
                        hooks.sessions.note_session_evidence(
                            &policy,
                            &key,
                            &working_root,
                            candidate,
                        );
                    }
                }
                for item in &event.observations {
                    if let Some(path) =
                        observed_relative(&item.path, &event.cwd, &folder.index, &working_root)
                    {
                        let mut item = item.clone();
                        item.path = path;
                        if matches!(*tool, ToolKind::Read | ToolKind::Search)
                            && !item.line_sha256.is_empty()
                        {
                            diagnostic.push(item.clone());
                        }
                        if *tool == ToolKind::Read && !item.line_sha256.is_empty() {
                            returned.push(item.clone());
                            if s.fact_research_sources
                                && hooks.sessions.ticket(&key).as_ref() == cx.ticket.as_ref()
                                && hooks
                                    .sessions
                                    .task_slot(&key, TaskKind::Research, &working_root)
                                    .is_some()
                            {
                                hooks.sessions.note_research_read(
                                    &policy,
                                    &key,
                                    &working_root,
                                    &item,
                                );
                            }
                        }
                        hooks
                            .sessions
                            .note_observation(&policy, &key, &working_root, item);
                    }
                }
            }
            let folder = locate::Located {
                root: working_root,
                ..folder
            };
            let mut link_reply = None;
            if link_enabled && s.failure_link != "off" {
                if let Some(
                    airk_core::agent_assist::hook::failure_link::FailureLinkEvidence::Edit {
                        ranges,
                    },
                ) = &event.failure_link
                {
                    failure.reason = Box::pin(failure_link::record_edit(
                        &cx,
                        &folder,
                        ranges,
                        failure,
                        receipt_deadline,
                    ))
                    .await
                    .err()
                    .unwrap_or(failure_link::Reason::NoCandidate);
                } else if *tool == ToolKind::Other {
                    match Box::pin(failure_link::finish(
                        &cx,
                        &folder,
                        &event,
                        failure,
                        receipt_deadline,
                    ))
                    .await
                    {
                        Ok(reply) => link_reply = reply,
                        Err(reason) => failure.reason = reason,
                    }
                }
            }
            if let Some(reply) = link_reply {
                reply
            } else if let Some(result) = &event.command_result
                && let Some(reply) = Box::pin(receipts::after_event(
                    &cx,
                    &folder,
                    Some(result),
                    receipt_deadline,
                ))
                .await
            {
                reply
            } else {
                after_tool(&cx, *tool, &folder, &inside, &returned, &diagnostic).await?
            }
        }
        _ => HookReply::nothing(HookReason::Observed),
    };
    failure_link::shadow_ordinary(&cx, failure, &reply);
    let ranking = cx.ranking.into_inner().unwrap_or_default();
    // Shadow mode: everything was decided and recorded, but nothing reaches the session.
    if s.shadow && reply.reason == HookReason::Added {
        return Ok(Outcome {
            shadowed: reply.add,
            reply: HookReply::nothing(HookReason::Shadow),
            resolved: Some(resolved),
            ranking,
        });
    }
    Ok(Outcome {
        reply,
        resolved: Some(resolved),
        shadowed: None,
        ranking,
    })
}

fn clear_receipts_at_ticket(
    state: &State,
    key: &SessionKey,
    ticket: Option<&airk_core::agent_assist::session::Ticket>,
) {
    if let Some(ticket) = ticket
        && let Ok(mut hooks) = state.agent_hooks.lock()
        && hooks.sessions.ticket(key).as_ref() == Some(ticket)
    {
        hooks.receipts.clear_actor(key, false);
        hooks.sessions.close_test_receipt(key);
    }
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
    ranking: std::sync::Mutex<Vec<Value>>,
    /// The session turn at this event's admission, for a post-tool event (decision A16).
    ticket: Option<airk_core::agent_assist::session::Ticket>,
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
    let tree = IndexRoot {
        index: index.to_owned(),
        root: working_root.to_owned(),
    };
    paths
        .iter()
        .filter_map(|path| {
            let absolute = if Path::new(path).is_absolute() {
                path.clone()
            } else {
                format!("{cwd}/{path}")
            };
            locate::locate(std::slice::from_ref(&tree), &absolute, case_insensitive())
                .map(|found| found.relative)
                .filter(|relative| !relative.is_empty())
        })
        .collect()
}

/// A reported search root or an unresolved parent component does not identify a returned file.
fn observed_relative(path: &str, cwd: &str, index: &str, working_root: &str) -> Option<String> {
    use std::path::{Component, PathBuf};
    let path = Path::new(path);
    if path.components().any(|c| matches!(c, Component::ParentDir))
        || (!path.is_absolute()
            && path
                .components()
                .any(|c| matches!(c, Component::Prefix(_) | Component::RootDir)))
    {
        return None;
    }
    let path: PathBuf = path
        .components()
        .filter(|c| !matches!(c, Component::CurDir))
        .collect();
    inside_paths(&[path.to_str()?.to_owned()], cwd, index, working_root)
        .into_iter()
        .next()
}

/// The arguments of the read an after-tool event makes for `tool` on `relative`.
fn after_tool_read(
    cx: &Context<'_>,
    tool: ToolKind,
    relative: &str,
) -> Option<(&'static str, Map<String, Value>)> {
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
    let Some(relative) = inside.first() else {
        return;
    };
    let Some((name, arguments)) = after_tool_read(cx, tool, relative) else {
        return;
    };
    let id = prefetch_key(cx.key, name, &arguments);
    start_prefetch(cx, index, name, arguments, id);
}

fn start_prefetch(
    cx: &Context<'_>,
    index: &str,
    name: &str,
    arguments: Map<String, Value>,
    id: String,
) {
    let state = cx.state.clone();
    let call = open_call(index, name, arguments);
    spawn_prefetch(
        cx,
        id,
        async move { open_reads::response(&state, call).await },
    );
}

fn spawn_prefetch(
    cx: &Context<'_>,
    id: String,
    job: impl std::future::Future<Output = airk_core::service::ControlResponse> + Send + 'static,
) {
    let Ok(mut hooks) = cx.state.agent_hooks.lock() else {
        return;
    };
    if hooks.prefetched.contains_key(&id) {
        return;
    }
    while hooks.prefetched.len() >= MAX_PREFETCH {
        let Some(oldest) = hooks.prefetched.keys().next().cloned() else {
            break;
        };
        if let Some(handle) = hooks.prefetched.remove(&oldest) {
            handle.abort();
        }
    }
    hooks.prefetched.insert(id, tokio::spawn(job));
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
    let ready = cx
        .state
        .agent_hooks
        .lock()
        .ok()
        .and_then(|mut hooks| hooks.prefetched.remove(&id));
    match ready {
        Some(handle) => tokio::time::timeout(deadline, handle)
            .await
            .ok()
            .and_then(Result::ok),
        None => tokio::time::timeout(
            deadline,
            open_reads::response(cx.state, open_call(index, tool, arguments)),
        )
        .await
        .ok(),
    }
}

async fn after_tool(
    cx: &Context<'_>,
    tool: ToolKind,
    folder: &locate::Located,
    inside: &[String],
    returned: &[Observation],
    diagnostic: &[Observation],
) -> anyhow::Result<HookReply> {
    let s = cx.s;
    match tool {
        ToolKind::Read | ToolKind::Search => {
            // After a search or a read on tracing work, a few related locations (decision A13).
            let (tracing, expired) = {
                let mut hooks = cx
                    .state
                    .agent_hooks
                    .lock()
                    .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
                let policy = hooks.policy.clone();
                if tool == ToolKind::Read {
                    hooks.sessions.note_paths(&policy, cx.key, inside, &[]);
                }
                let record = hooks.sessions.get(cx.key);
                (
                    record
                        .and_then(|record| record.working.as_ref())
                        .is_some_and(|working| {
                            working.read.len() >= settings::usize_of(s.related_tracing_reads)
                                && working.edited.is_empty()
                        }),
                    record.is_some_and(|record| record.expired),
                )
            };
            let wanted = match s.related_tools.as_str() {
                "read" => tool == ToolKind::Read,
                "search" => tool == ToolKind::Search,
                _ => true,
            };
            // Coverage may help immediately on a source Read. Leave the tracing fallback
            // the remaining wall-clock allowance when there is no representative to return.
            let deadline = tokio::time::Instant::now()
                + std::time::Duration::from_millis(if cx.model {
                    s.deadline_after_tool_model_ms
                } else {
                    s.deadline_after_tool_ms
                });
            // A completed read of a generated file: its maintained owner, before the first edit
            // (decision A16). It shares this event's after-tool window with what follows; only an
            // addition or the end of the window stops the ordinary path.
            let mut window_shared = false;
            let read_inside: Vec<Observation> = returned
                .iter()
                .filter(|o| inside.contains(&o.path))
                .cloned()
                .collect();
            if tool == ToolKind::Read && s.fact_generated_owner && !read_inside.is_empty() {
                window_shared = true;
                let outcome = Box::pin(generated::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await;
                // Any C2 failure falls through to the ordinary path.
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // C3 claims the shared window only if this turn and read are candidates.
            if tool == ToolKind::Read
                && s.fact_configuration_overrides
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(configuration::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N8 (decision A20) claims the shared window only for an explicit fact-check turn.
            if tool == ToolKind::Read
                && s.fact_claim_sources
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(claims::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // C7 reads only the files this search or read already named (decision A19).
            if matches!(tool, ToolKind::Read | ToolKind::Search)
                && s.fact_diagnostic_branches
                && !diagnostic.is_empty()
                && let Some(outcome) = Box::pin(diagnostic::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    diagnostic,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N20 (decision A18) claims the shared window only for an explicit behavior question.
            if tool == ToolKind::Read
                && s.fact_profile_conditionals
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(behavior::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N19 (decision A27) claims the shared window only for an explicit definition request.
            if tool == ToolKind::Read
                && s.fact_term_definitions
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(definitions::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N6 (decision A28) claims the shared window only for an explicit proposal review.
            if tool == ToolKind::Read
                && s.fact_proposal_decisions
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(proposals::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N17 (decision A31) claims the shared window only for an explicit prose-edit request.
            if tool == ToolKind::Read
                && s.fact_prose_invariants
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(prose::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // C6 (decision A25) claims the shared window only for an explicit unit-fix turn.
            if tool == ToolKind::Read
                && s.fact_unit_boundaries
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(units::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N26 (decision A39) claims the shared window only for an explicit support-answer turn.
            if tool == ToolKind::Read
                && s.fact_support_sources
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(support::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N38 (decision A48) claims the shared window only for an explicit audience brief.
            if tool == ToolKind::Read
                && s.fact_caption_measures
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(measure_caption::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N39 (decision A54) claims the shared window only for an explicit accessibility review.
            if tool == ToolKind::Read
                && s.fact_rendered_accessibility
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(accessibility::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N31 (decision A55) claims the shared window only for an explicit comparison.
            if tool == ToolKind::Read
                && s.fact_option_evidence
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(options::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N4 (decision A67) claims the shared window only for an explicit rollout review.
            if tool == ToolKind::Read
                && s.fact_rollout_compatibility
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(rollout::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N34 (decision A33) claims the shared window only for an explicit requirement audit.
            if tool == ToolKind::Read
                && s.fact_requirement_obligations
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(obligations::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N3 (decision A40) claims the shared window only for an explicit acceptance review.
            if tool == ToolKind::Read
                && s.fact_acceptance_criteria
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(acceptance::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N29 (decision A49) claims the shared window only for an explicit plan request.
            if tool == ToolKind::Read
                && s.fact_plan_prerequisites
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(plan_deps::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // C8 (decision A35) claims the shared window only for an explicit expectation-update request.
            if tool == ToolKind::Read
                && s.fact_expectation_sources
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(expectations::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_change_handoff
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(revision_history::handoff_after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_release_notes
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(revision_history::release_notes_after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_release_parameters
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(revision_history::tutorial_after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_repro_steps
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(repro::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_contention_siblings
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(contention::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_caller_regressions
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(regression::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_dependency_targets
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(dependency_api::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_api_declarations
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(api_docs::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_reverted_change
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(revision_history::revert_after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_finding_review
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(revision_history::finding_after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_release_readiness
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(revision_history::readiness_after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_upgrade_path
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(revision_history::upgrade_after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_persisted_formats
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(persisted::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N40 (decision A38) claims the shared window only for an explicit reconciliation request.
            if tool == ToolKind::Read
                && s.fact_report_reconciliation
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(reconcile::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N5 (decision A37) claims the shared window only for an explicit data-handling review.
            if tool == ToolKind::Read
                && s.fact_data_sinks
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(data_sinks::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_contributor_pins
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(onboarding::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N37 (decision A53) claims the shared window only for an explicit decision summary.
            if tool == ToolKind::Read
                && s.fact_speaker_attribution
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(attribution::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N42 (decision A61) claims the shared window only for an explicit demo request.
            if tool == ToolKind::Read
                && s.fact_demo_checkpoints
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(demo::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if tool == ToolKind::Read
                && s.fact_doc_links
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(doc_links::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N25 (decision A52) claims the shared window only for an explicit benchmark question.
            if tool == ToolKind::Read
                && s.fact_measure_denominators
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(measures::after_read(
                    cx,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N30 (decision A44) claims the shared window only for an explicit QA matrix request.
            if tool == ToolKind::Read
                && s.fact_test_matrix
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(test_matrix::after_read(
                    cx,
                    &folder.index,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N24 (decision A58) claims the shared window only for an explicit timeline request.
            if tool == ToolKind::Read
                && s.fact_incident_timeline
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(timeline::after_read(
                    cx,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            // N35 (decision A50) claims the shared window only for an explicit research synthesis.
            if tool == ToolKind::Read
                && s.fact_research_sources
                && !read_inside.is_empty()
                && let Some(outcome) = Box::pin(research::after_read(
                    cx,
                    &folder.root,
                    &read_inside,
                    deadline,
                ))
                .await
            {
                window_shared = true;
                if generated::ends_event(&outcome) {
                    return outcome;
                }
            }
            if s.fact_covering
                && s.covering_on_read
                && !returned.is_empty()
                && !(expired && s.expired_stricter)
            {
                let reply = if window_shared {
                    match generated::within(
                        deadline,
                        covering_after_tool(cx, folder, inside, Some(returned)),
                    )
                    .await
                    {
                        Some(reply) => reply?,
                        None => return Ok(HookReply::nothing(HookReason::Late)),
                    }
                } else {
                    covering_after_tool(cx, folder, inside, Some(returned)).await?
                };
                if matches!(reply.reason, HookReason::Added | HookReason::BudgetSpent) {
                    return Ok(reply);
                }
            }
            if !s.fact_related || !wanted {
                return Ok(HookReply::nothing(HookReason::Disabled));
            }
            if !tracing || inside.is_empty() || (expired && s.expired_stricter) {
                return Ok(HookReply::nothing(if tool == ToolKind::Read {
                    HookReason::Observed
                } else {
                    HookReason::NothingToAdd
                }));
            }
            tokio::time::timeout_at(deadline, Box::pin(related_after_read(cx, folder, inside)))
                .await
                .unwrap_or_else(|_| Ok(HookReply::nothing(HookReason::Late)))
        }
        ToolKind::Other => Ok(HookReply::nothing(HookReason::NothingToAdd)),
        ToolKind::Edit => {
            if !s.fact_covering {
                let mut hooks = cx
                    .state
                    .agent_hooks
                    .lock()
                    .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
                let policy = hooks.policy.clone();
                hooks.sessions.note_paths(&policy, cx.key, &[], inside);
                return Ok(HookReply::nothing(HookReason::Disabled));
            }
            covering_after_tool(cx, folder, inside, None).await
        }
    }
}

/// Whether `text` fits what may still be added before the next prompt (`hooks.addition.maxBytesPerPrompt`).
fn fits_prompt_bytes(cx: &Context<'_>, text: &str) -> bool {
    cx.state.agent_hooks.lock().ok().is_some_and(|hooks| {
        hooks.sessions.get(cx.key).is_none_or(|record| {
            record.request_bytes + text.len()
                <= settings::usize_of(cx.s.addition_max_bytes_per_prompt)
        })
    })
}

/// The session map for a new session or sub-agent, through the canonical read of the located index.
/// Given once a record; again when `again` (a compaction or resume the settings repeat it for).
async fn map_at_start(
    cx: &Context<'_>,
    folder: &locate::Located,
    focus: MapFocus,
    again: bool,
) -> anyhow::Result<HookReply> {
    let fact = "map";
    let supplied = {
        let hooks = cx
            .state
            .agent_hooks
            .lock()
            .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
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
    let Some(response) =
        read_within(cx, &folder.index, "airk_session_map", arguments, deadline).await
    else {
        return Ok(HookReply::nothing(HookReason::Late));
    };
    let Some(map) = tool_reply(&response, MAP_SCHEMA) else {
        return Ok(HookReply::nothing(HookReason::NothingToAdd));
    };
    let Some(text) = map
        .get("text")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
    else {
        return Ok(HookReply::nothing(HookReason::NothingToAdd));
    };
    let mut hooks = cx
        .state
        .agent_hooks
        .lock()
        .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
    let policy = hooks.policy.clone();
    hooks.sessions.supplied(&policy, cx.key, fact, cx.now);
    // The map is a session's own starting context, not a per-request addition.
    hooks.sessions.prompt(cx.key);
    hooks.save(cx.control);
    Ok(HookReply::added(text.to_owned()))
}

/// The client's name in the settings' `map.clientCap.*`.
fn client_family(key: &SessionKey) -> &'static str {
    key.client.family()
}

/// Related locations for a file just read or searched: facts only, confirmed in the working folder,
/// never a file the session has already read (`hooks.related.skipRead`), never one already supplied.
async fn related_after_read(
    cx: &Context<'_>,
    folder: &locate::Located,
    paths: &[String],
) -> anyhow::Result<HookReply> {
    let mut last_reason = HookReason::NothingToAdd;
    let deadline = std::time::Duration::from_millis(if cx.model {
        cx.s.deadline_after_tool_model_ms
    } else {
        cx.s.deadline_after_tool_ms
    });
    for relative in paths.iter().take(2) {
        let fact = format!("related:{relative}");
        let decision = {
            let hooks = cx
                .state
                .agent_hooks
                .lock()
                .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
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
        let Some((tool, arguments)) = after_tool_read(cx, ToolKind::Read, relative) else {
            continue;
        };
        let Some(response) = read_within(cx, &folder.index, tool, arguments, deadline).await else {
            last_reason = HookReason::Late;
            continue;
        };
        let Some(reply) = tool_reply(&response, airk_core::agent_assist::tools::RELATED_SCHEMA)
        else {
            continue;
        };
        let hooks = cx
            .state
            .agent_hooks
            .lock()
            .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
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
        if let Some((text, mut ids)) = rendered {
            drop(hooks);
            if !fits_prompt_bytes(cx, &text) {
                return Ok(HookReply::nothing(HookReason::BudgetSpent));
            }
            let mut hooks = cx
                .state
                .agent_hooks
                .lock()
                .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
            ids.insert(0, fact);
            hooks.sessions.supplied_batch(&policy, cx.key, &ids, cx.now);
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
            options
                .names
                .iter()
                .any(|n| path.contains(n.as_str()) || why.contains(n.as_str()) || name == n)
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
        lines.push(format!(
            "- {}:{start}-{end} ({role}): {why}",
            wording.path(path)
        ));
        ids.push(id);
    }
    if lines.len() < options.min {
        return None;
    }
    let mut text = format!(
        "Related to {}{}:\n{}",
        wording.path(relative),
        wording.source(),
        lines.join("\n")
    );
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

/// The reply object of `schema` inside a tool envelope, wherever the scoped reply put it.
fn tool_reply(response: &airk_core::service::ControlResponse, schema: &str) -> Option<Value> {
    let airk_core::service::ControlResponse::ToolResult { result } = response else {
        return None;
    };
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let text = result
        .get("content")?
        .as_array()?
        .iter()
        .find_map(|part| part.get("text")?.as_str())?;
    find_schema(&serde_json::from_str::<Value>(text).ok()?, schema).cloned()
}

fn find_schema<'a>(value: &'a Value, schema: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) if map.get("schema").and_then(Value::as_str) == Some(schema) => {
            Some(value)
        }
        Value::Object(map) => map.values().find_map(|v| find_schema(v, schema)),
        Value::Array(items) => items.iter().find_map(|v| find_schema(v, schema)),
        _ => None,
    }
}

/// `airkctl agents sessions`: list, or clear one session or all.
pub(super) fn sessions(
    state: &Arc<State>,
    clear: Option<Option<(String, String)>>,
) -> anyhow::Result<(Vec<SessionSummary>, usize)> {
    let mut hooks = state
        .agent_hooks
        .lock()
        .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
    hooks.load(&state.control_root);
    let policy = hooks.policy.clone();
    hooks.sessions.prune(&policy, seconds());
    let cleared = match clear {
        None => 0,
        Some(None) => {
            hooks.receipts.clear(None);
            hooks.failure_link.clear(None);
            hooks.sessions.clear(None)
        }
        Some(Some((client, session))) => {
            let client = airk_core::agent_assist::hook::HookClient::parse(&client)
                .ok_or_else(|| anyhow::anyhow!("unknown hook client"))?;
            hooks.receipts.clear(Some((client, &session)));
            hooks.failure_link.clear(Some((client, &session)));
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
    use super::{MAX_SILENT_BYTES, SILENT_FILE, in_silenced_folder, render_related};
    use serde_json::json;

    #[test]
    fn bearing_dispatcher_boxes_hook_futures() {
        let source = include_str!("agent_hooks.rs");
        for (start, end) in [
            ("\nasync fn answer(", "\nfn clear_receipts_at_ticket("),
            ("\nasync fn after_tool(", "\nfn fits_prompt_bytes("),
        ] {
            let (_, rest) = source.split_once(start).expect("missing hook dispatcher");
            let (dispatcher, _) = rest.split_once(end).expect("missing dispatcher boundary");
            let compact = compact_source(dispatcher);
            let mut calls = 0;
            for suffix in ["after_read(", "after_event("] {
                for (offset, _) in compact.match_indices(suffix) {
                    let prefix = &compact[..offset];
                    let before_call = prefix.trim_end_matches(|c: char| {
                        c.is_ascii_alphanumeric() || matches!(c, '_' | ':')
                    });
                    let name = &prefix[before_call.len()..];
                    assert!(
                        before_call.ends_with("Box::pin("),
                        "unboxed hook future: {name}{suffix} in {}",
                        start.trim()
                    );
                    calls += 1;
                }
            }
            assert!(calls > 0, "no hook future calls found in {}", start.trim());
        }
    }

    fn compact_source(source: &str) -> String {
        source
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .flat_map(str::split_whitespace)
            .collect()
    }

    #[test]
    fn bearing_case_searches_box_inner_futures() {
        use std::fs;
        use std::path::Path;

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/service_runtime/agent_hooks");
        let mut directories = vec![root];
        let mut searches = 0;
        while let Some(directory) = directories.pop() {
            for entry in fs::read_dir(&directory).expect("read hook module directory") {
                let entry = entry.expect("read hook module entry");
                let kind = entry.file_type().expect("read hook module type");
                let name = entry.file_name();
                if kind.is_dir() && name != "tests" && name != "budget" {
                    directories.push(entry.path());
                }
                if !kind.is_file() || name == "budget.rs" || name == "tests.rs" {
                    continue;
                }
                let path = entry.path();
                if path.extension().is_none_or(|extension| extension != "rs") {
                    continue;
                }
                let source = fs::read_to_string(&path).expect("read hook module source");
                let compact = compact_source(&source);
                for (offset, call) in compact.match_indices(".search(") {
                    assert!(
                        compact[offset + call.len()..].starts_with("Box::pin("),
                        "case search in {} must box its input future",
                        path.display()
                    );
                    searches += 1;
                }
                for (offset, _) in compact.match_indices("proposals::find(") {
                    assert!(
                        compact[..offset].ends_with("Box::pin("),
                        "proposal find in {} must be boxed",
                        path.display()
                    );
                }
            }
        }
        assert!(searches > 0, "no case searches found");
    }

    #[test]
    fn probe_and_hook_use_the_private_silent_folder_record() {
        let temp = tempfile::tempdir().unwrap();
        let control = temp.path().join("control");
        airk_ipc::endpoint::prepare_root(&control).unwrap();
        airk_ipc::private_record::write_private(
            &control,
            SILENT_FILE,
            br#"{"folders":["C:/work/private"]}"#,
            MAX_SILENT_BYTES,
            true,
        )
        .unwrap();

        assert!(in_silenced_folder(&control, "C:/work/private"));
        assert!(in_silenced_folder(&control, "C:/work/private/sub"));
        assert!(!in_silenced_folder(&control, "C:/work/private-sibling"));
    }

    #[test]
    fn related_locations_are_facts_present_in_the_working_folder_and_not_yet_read() {
        let root = tempfile::tempdir().unwrap();
        for path in [
            "src/lib.rs",
            "src/price.rs",
            "src/read.rs",
            "config/app.toml",
        ] {
            std::fs::create_dir_all(root.path().join(path).parent().unwrap()).unwrap();
            std::fs::write(root.path().join(path), "x").unwrap();
        }
        let location = |path: &str, start: u64, role: &str, basis: &str, why: &str| json!({"path": path, "range": {"start": start, "end": start + 2}, "role": role, "basis": basis, "why": why});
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
        let (text, ids) = render_related(
            &reply,
            root,
            "src/price.rs",
            &|p| p == "src/read.rs",
            &|_| true,
        )
        .unwrap();
        assert_eq!(
            text,
            "Related to src/price.rs (AIRK index):\n- src/lib.rs:2-4 (caller): checkout calls apply_tax\n\
             - config/app.toml:1-3 (configuration): names apply_tax"
        );
        assert_eq!(
            ids,
            ["related-at:src/lib.rs:2", "related-at:config/app.toml:1"]
        );
        // Once supplied, a location is not offered again, and one alone is not worth adding.
        assert_eq!(
            render_related(
                &reply,
                root,
                "src/price.rs",
                &|p| p == "src/read.rs",
                &|id| id != "related-at:src/lib.rs:2"
            ),
            None
        );
    }
}
