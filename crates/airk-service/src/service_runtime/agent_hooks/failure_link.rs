// SPDX-License-Identifier: Apache-2.0
//! A73. Join same-actor edit, pre-command publication and attributable result.

#[cfg(test)]
mod tests;

use super::{
    Context, HookReply, Wording,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits, Stop},
    case_insensitive,
    evidence::{Evidence, ReadLimits, Snapshot, VerifiedEvidence},
    observed_relative, open_call, open_reads, receipts,
    render::{CitationStyle, FactText, LineAnchor, TokenKind, render_citation, render_token},
    tool_reply,
};
use airk_core::{
    agent_assist::{
        CoveringTests, LinkEvidence, TESTS_SCHEMA,
        hook::{
            HookEvent, HookEventKind, StartSource, ToolKind,
            failure_link::{EditedRange, FailureLinkEvidence},
        },
        locate::{self, Located},
        receipt::build_directory_digest,
        session::{Admission, Policy, SessionKey, Ticket},
    },
    identity::{Sha256Digest, framed_digest},
};
use airk_kernel::rust_failure_link;
use serde::Serialize;
use serde_json::{Map, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Duration,
};
use tokio::time::Instant;

const MAX_ACTORS: usize = 256;
const MAX_LINKS: usize = 16;
const ACTOR_TTL: Duration = Duration::from_secs(60 * 60);
const RUN_TTL: Duration = Duration::from_secs(15 * 60);
const READ_LIMITS: ReadLimits = ReadLimits {
    files: 24,
    file_bytes: 128 * 1024,
    total_bytes: 512 * 1024,
};
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 64,
    bytes: 1024 * 1024,
};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Reason {
    #[default]
    Unsupported,
    NoCandidate,
    ProofFailed,
    Duplicate,
    Late,
    Budget,
    Rendered,
}

impl From<Stop> for Reason {
    fn from(stop: Stop) -> Self {
        match stop {
            Stop::Late | Stop::Cancelled => Self::Late,
            Stop::Busy | Stop::Limit => Self::Budget,
            Stop::Failed => Self::ProofFailed,
        }
    }
}

#[derive(Default)]
pub(super) struct Note {
    pub(super) reason: Reason,
    pub(super) epoch: Option<u64>,
    proof: Option<Audit>,
}

#[derive(Serialize)]
struct Audit {
    invocation: Sha256Digest,
    index: String,
    publication: String,
    test: String,
    target: String,
    test_path: String,
    definition_line: u32,
    reference_line: u32,
    symbol: String,
    edit_path: String,
    edit_first: u32,
    edit_last: u32,
}

impl Note {
    pub(super) fn trace(&self, control: &Path, event: &HookEvent, mode: &str, global_shadow: bool) {
        let kind = match event.event {
            HookEventKind::SessionStart { .. } => "session_start",
            HookEventKind::SubagentStart { .. } => "subagent_start",
            HookEventKind::UserPromptSubmit { .. } => "user_prompt_submit",
            HookEventKind::PreToolUse { .. } => "pre_tool_use",
            HookEventKind::PostToolUse { .. } => "post_tool_use",
            HookEventKind::PreCompact => "pre_compact",
            HookEventKind::SessionEnd => "session_end",
        };
        let actor = framed_digest(
            b"airk.failure-link.actor/1",
            &[
                event.client.name().as_bytes(),
                event.session.as_bytes(),
                event.agent.as_deref().unwrap_or_default().as_bytes(),
            ],
        );
        let row = json!({
            "at_ms": super::unix_ms(),
            "actor": actor,
            "event": kind,
            "mode": mode,
            "shadow": mode == "shadow" || (mode == "on" && global_shadow),
            "reason": self.reason,
            "proof": self.proof,
        });
        super::append_private_trace(
            control,
            "failure-link-trace.jsonl",
            "failure-link-trace.1.jsonl",
            &(row.to_string() + "\n"),
        );
    }
}

#[derive(Clone)]
struct Edit {
    folder: Located,
    generation: u64,
    path: String,
    ranges: Vec<EditedRange>,
    snapshot: Snapshot,
}

#[derive(Clone)]
struct Candidate {
    proof: rust_failure_link::Link,
    test_path: String,
    edit_first: u32,
    edit_last: u32,
    already_seen: bool,
}

#[derive(Clone)]
struct Run {
    invocation: Sha256Digest,
    ticket: Ticket,
    folder: Located,
    started: Instant,
    coverage: CoveringTests,
    edit_path: String,
    project: Project,
    links: Vec<Candidate>,
    snapshot: Snapshot,
}

struct Actor {
    epoch: u64,
    at: Instant,
    edit: Option<Edit>,
    run: Option<Run>,
    interrupted: Option<(Sha256Digest, Instant)>,
    rendered_invocation: Option<Sha256Digest>,
    shown: BTreeSet<Sha256Digest>,
    shadow_shown: BTreeSet<Sha256Digest>,
    shadow_budget: ShadowBudget,
}

#[derive(Default)]
struct ShadowBudget {
    generation: u64,
    turn: u64,
    messages: u32,
    turn_messages: u32,
    turn_bytes: usize,
}

impl ShadowBudget {
    fn charge(&mut self, policy: &Policy, ticket: &Ticket, bytes: usize, max_bytes: usize) -> bool {
        if self.generation != ticket.generation {
            *self = Self {
                generation: ticket.generation,
                ..Self::default()
            };
        }
        if self.turn != ticket.turn {
            self.turn = ticket.turn;
            self.turn_messages = 0;
            self.turn_bytes = 0;
        }
        if self.messages >= policy.session_budget
            || self.turn_messages >= policy.request_budget
            || self.turn_bytes.saturating_add(bytes) > max_bytes
        {
            return false;
        }
        self.messages += 1;
        self.turn_messages += 1;
        self.turn_bytes += bytes;
        true
    }
}

#[derive(Default)]
pub(super) struct Cache {
    actors: BTreeMap<SessionKey, Actor>,
    epoch: u64,
}

impl Cache {
    pub(super) fn clear(
        &mut self,
        which: Option<(airk_core::agent_assist::hook::HookClient, &str)>,
    ) {
        self.actors.retain(|actor, _| {
            which
                .is_some_and(|(client, session)| actor.client != client || actor.session != session)
        });
    }

    pub(super) fn intake(
        &mut self,
        key: &SessionKey,
        event: &HookEvent,
        enabled: bool,
    ) -> Option<u64> {
        if !enabled {
            self.clear(None);
            return None;
        }
        if matches!(
            event.event,
            HookEventKind::SessionEnd
                | HookEventKind::SessionStart {
                    source: StartSource::Clear | StartSource::Startup
                }
        ) {
            self.actors.retain(|actor, _| {
                actor.client != key.client
                    || actor.session != key.session
                    || (key.agent.is_some() && actor.agent != key.agent)
            });
            if matches!(event.event, HookEventKind::SessionEnd) {
                return None;
            }
        }
        let now = Instant::now();
        self.actors
            .retain(|_, actor| now.saturating_duration_since(actor.at) < ACTOR_TTL);
        if self.actors.len() >= MAX_ACTORS && !self.actors.contains_key(key) {
            return None;
        }
        self.epoch = self.epoch.checked_add(1)?;
        let actor = self.actors.entry(key.clone()).or_insert_with(|| Actor {
            epoch: 0,
            at: now,
            edit: None,
            run: None,
            interrupted: None,
            rendered_invocation: None,
            shown: BTreeSet::new(),
            shadow_shown: BTreeSet::new(),
            shadow_budget: ShadowBudget::default(),
        });
        actor.epoch = self.epoch;
        actor.at = now;
        if actor.edit.as_ref().is_some_and(|edit| {
            let scope = locate::IndexRoot {
                index: edit.folder.index.clone(),
                root: edit.folder.root.clone(),
            };
            locate::locate(&[scope], &event.cwd, case_insensitive()).is_none()
        }) {
            actor.edit = None;
        }
        if !event
            .command_result
            .as_ref()
            .and_then(receipts::observed)
            .is_some_and(|result| {
                actor
                    .run
                    .as_ref()
                    .is_some_and(|run| run.invocation == result.invocation_id)
            })
            && let Some(run) = actor.run.take()
        {
            actor.interrupted = Some((run.invocation, now));
        }
        if matches!(
            event.event,
            HookEventKind::PreToolUse {
                tool: ToolKind::Edit,
                ..
            } | HookEventKind::PostToolUse {
                tool: ToolKind::Edit,
                ..
            }
        ) {
            actor.edit = None;
        }
        Some(actor.epoch)
    }

    fn current(&mut self, key: &SessionKey, note: &Note) -> Option<&mut Actor> {
        self.actors
            .get_mut(key)
            .filter(|actor| Some(actor.epoch) == note.epoch)
    }

    pub(super) fn lose_scope(&mut self, key: &SessionKey, note: &Note) {
        if self.current(key, note).is_some() {
            self.actors.remove(key);
        }
    }
}

fn install_edit(
    root: &Path,
    folder: Located,
    generation: u64,
    path: String,
    ranges: Vec<EditedRange>,
    scan: &ScanBudget<'_>,
) -> Option<Edit> {
    let mut evidence = Evidence::open_for_rebuild(root, scan.token(), READ_LIMITS).ok()?;
    let path = evidence.indexed_spelling(&path)?;
    let text = evidence.load_charged(&path, scan).ok()??;
    for range in &ranges {
        let mut lines = text.lines().skip(range.first_line as usize - 1);
        for expected in &range.line_sha256 {
            if Sha256Digest::from_bytes(Sha256::digest(lines.next()?.as_bytes()).into())
                != *expected
            {
                return None;
            }
        }
    }
    evidence.verify_cited_charged(root, scan)?;
    Some(Edit {
        folder,
        generation,
        path,
        ranges,
        snapshot: evidence.snapshot()?,
    })
}

pub(super) async fn record_edit(
    cx: &Context<'_>,
    folder: &Located,
    ranges: &[EditedRange],
    note: &mut Note,
    deadline: Instant,
) -> Result<(), Reason> {
    let ticket = cx.ticket.as_ref().ok_or(Reason::Late)?;
    let folder = folder.clone();
    let path = observed_relative(
        &ranges.first().ok_or(Reason::NoCandidate)?.path,
        &ticket.cwd,
        &folder.index,
        &folder.root,
    )
    .filter(|path| {
        Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext == "rs" || cfg!(windows) && ext.eq_ignore_ascii_case("rs"))
    })
    .ok_or(Reason::Unsupported)?;
    if ranges.iter().any(|range| {
        observed_relative(&range.path, &ticket.cwd, &folder.index, &folder.root)
            .is_none_or(|relative| !locate::same_path(&relative, &path, cfg!(windows)))
    }) {
        return Err(Reason::Unsupported);
    }
    let gate = cx
        .state
        .agent_hooks
        .lock()
        .map_err(|_| Reason::ProofFailed)?
        .generated
        .clone();
    let mut work = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)?;
    let root = folder.root.clone();
    let range = ranges.to_vec();
    let generation = ticket.generation;
    let edit = work
        .blocking(SCAN_LIMITS, move |scan| {
            install_edit(Path::new(&root), folder, generation, path, range, scan)
        })
        .await?
        .ok_or(Reason::ProofFailed)?;
    let mut hooks = cx
        .state
        .agent_hooks
        .lock()
        .map_err(|_| Reason::ProofFailed)?;
    if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
        return Err(Reason::Late);
    }
    hooks
        .failure_link
        .current(cx.key, note)
        .ok_or(Reason::Late)?
        .edit = Some(edit);
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Project {
    package: String,
    target: String,
}

fn project(text: &str) -> Option<Project> {
    let manifest = text.parse::<toml::Table>().ok()?;
    if manifest.iter().any(|(key, value)| {
        match key.as_str() {
            "package" | "lib" => false,
            // Dependencies can also build this package as a supporting unit.
            "dependencies" | "dev-dependencies" => {
                !value.as_table().is_some_and(toml::Table::is_empty)
            }
            _ => true,
        }
    }) {
        return None;
    }
    let package = manifest.get("package")?.as_table()?;
    if package.contains_key("workspace")
        || package.contains_key("build")
        || package
            .get("autolib")
            .is_some_and(|value| value.as_bool() != Some(true))
    {
        return None;
    }
    let package = package.get("name")?.as_str()?;
    render_token(TokenKind::Value, package)?;
    let target = match manifest.get("lib") {
        Some(lib) => {
            let lib = lib.as_table()?;
            if lib.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "name" | "path" | "test" | "harness" | "doctest"
                )
            }) || lib
                .get("path")
                .is_some_and(|value| value.as_str() != Some("src/lib.rs"))
                || ["test", "harness"].iter().any(|key| {
                    lib.get(*key)
                        .is_some_and(|value| value.as_bool() != Some(true))
                })
            {
                return None;
            }
            match lib.get("name") {
                Some(name) => name.as_str()?.to_owned(),
                None => package.replace('-', "_"),
            }
        }
        None => package.replace('-', "_"),
    };
    render_token(TokenKind::Identifier, &target)?;
    Some(Project {
        package: package.to_owned(),
        target,
    })
}

fn module_name(path: &str) -> Option<&str> {
    let module = path.strip_prefix("src/")?.strip_suffix(".rs")?;
    if module == "lib" || module.contains('.') {
        return None;
    }
    render_token(TokenKind::Identifier, module).map(|_| module)
}

fn same_revision(text: &str, expected: Option<&str>) -> bool {
    expected
        .and_then(|hash| hash.parse::<Sha256Digest>().ok())
        .is_some_and(|hash| {
            hash == Sha256Digest::from_bytes(Sha256::digest(text.as_bytes()).into())
        })
}

struct Inputs<'a> {
    publication: &'a CoveringTests,
    edit: &'a Edit,
    root: &'a Path,
}

struct Prepared {
    project: Project,
    candidates: Vec<Candidate>,
    snapshot: Snapshot,
    texts: Vec<(String, String)>,
}

fn prepare(inputs: Inputs<'_>, scan: &ScanBudget<'_>) -> Option<Prepared> {
    let Inputs {
        publication,
        edit,
        root,
    } = inputs;
    let mut evidence = Evidence::open_for_rebuild(root, scan.token(), READ_LIMITS).ok()?;
    let project = project(&evidence.load_charged("Cargo.toml", scan).ok()??)?;
    for forbidden in ["build.rs", ".cargo/config", ".cargo/config.toml"] {
        if evidence.load_charged(forbidden, scan).ok()?.is_some() {
            return None;
        }
    }
    let library = evidence.load_charged("src/lib.rs", scan).ok()??;
    let source = if edit.path == "src/lib.rs" {
        None
    } else {
        let name = module_name(&edit.path)?;
        if evidence
            .load_charged(&format!("src/{name}/mod.rs"), scan)
            .ok()?
            .is_some()
        {
            return None;
        }
        Some((name, evidence.load_charged(&edit.path, scan).ok()??))
    };
    let source_text = source
        .as_ref()
        .map_or(library.as_str(), |(_, text)| text.as_str());
    if !same_revision(source_text, publication.target_hash.as_deref()) {
        return None;
    }
    let mut candidates = Vec::new();
    let mut texts = vec![(edit.path.clone(), source_text.to_owned())];
    for link in publication
        .links
        .iter()
        .filter(|link| link.evidence == LinkEvidence::Reference)
    {
        scan.checkpoint().ok()?;
        let Some(module) = module_name(&link.path) else {
            continue;
        };
        let test = evidence.load_charged(&link.path, scan).ok()??;
        if !same_revision(&test, link.content_hash.as_deref())
            || evidence
                .load_charged(&format!("src/{module}/mod.rs"), scan)
                .ok()?
                .is_some()
        {
            return None;
        }
        for witness in scan.iter(&link.witnesses) {
            let witness = witness.ok()?;
            let qualified_test = format!("{module}::{}", witness.test);
            let Some(proof) = rust_failure_link::prove(
                &library,
                source.as_ref().map(|(name, text)| (*name, text.as_str())),
                Some((module, &test)),
                &qualified_test,
                &witness.symbol,
            )
            .filter(|proof| proof.reference_line as usize == witness.line) else {
                continue;
            };
            for range in &edit.ranges {
                let edit_last = range.last_line()?;
                if range.first_line > proof.symbol_first
                    && edit_last < proof.symbol_last
                    && !candidates
                        .iter()
                        .any(|candidate: &Candidate| candidate.proof == proof)
                {
                    if candidates.len() >= MAX_LINKS {
                        return None;
                    }
                    candidates.push(Candidate {
                        proof: proof.clone(),
                        test_path: link.path.clone(),
                        edit_first: range.first_line,
                        edit_last,
                        already_seen: false,
                    });
                }
            }
        }
        texts.push((link.path.clone(), test));
    }
    evidence.verify_cited_charged(root, scan)?;
    let snapshot = evidence.snapshot()?;
    if !snapshot.same_file(&edit.snapshot, &edit.path) {
        return None;
    }
    Some(Prepared {
        project,
        candidates,
        snapshot,
        texts,
    })
}

async fn covering(
    cx: &Context<'_>,
    folder: &Located,
    path: &str,
    work: &mut Resolution,
) -> Result<CoveringTests, Reason> {
    let mut args = Map::new();
    args.insert("path".into(), json!(path));
    args.insert("assist_hook".into(), json!(false));
    if let Some(profile) = &cx.profile {
        args.insert("assist_profile".into(), json!(profile));
    }
    let response = work
        .search(Box::pin(open_reads::response(
            cx.state,
            open_call(&folder.index, "airk_covering_tests", args),
        )))
        .await?;
    let reply = tool_reply(&response, TESTS_SCHEMA).ok_or(Reason::ProofFailed)?;
    decode_coverage(reply, &folder.index, path).ok_or(Reason::ProofFailed)
}

fn decode_coverage(reply: serde_json::Value, index: &str, path: &str) -> Option<CoveringTests> {
    let scope = reply.get("read_scope")?;
    if scope["source"] != "named" || scope["index_ids"] != json!([index]) {
        return None;
    }
    let coverage: CoveringTests = super::search::decode_scoped_body(reply)?;
    if coverage.target.path != path
        || coverage.language != "rust"
        || coverage
            .hook_publication
            .as_deref()
            .is_none_or(|token| token.parse::<airk_core::identity::RevisionToken>().is_err())
        || coverage.examination_truncated
        || coverage.more_links != 0
    {
        return None;
    }
    Some(coverage)
}

pub(super) async fn record_start(
    cx: &Context<'_>,
    folder: &Located,
    invocation: Sha256Digest,
    note: &Note,
    deadline: Instant,
) -> Result<(), Reason> {
    let ticket = cx.ticket.as_ref().ok_or(Reason::Late)?;
    if !locate::same_path(&ticket.cwd, &folder.root, case_insensitive()) {
        return Err(Reason::Unsupported);
    }
    let (edit, gate) = {
        let mut hooks = cx
            .state
            .agent_hooks
            .lock()
            .map_err(|_| Reason::ProofFailed)?;
        let actor = hooks
            .failure_link
            .current(cx.key, note)
            .ok_or(Reason::Late)?;
        let edit = actor
            .edit
            .as_ref()
            .filter(|edit| {
                edit.generation == ticket.generation
                    && edit.folder.root == folder.root
                    && edit.folder.index == folder.index
            })
            .cloned()
            .ok_or(Reason::NoCandidate)?;
        (edit, hooks.generated.clone())
    };
    let started = Instant::now();
    let mut work = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)?;
    let coverage = covering(cx, folder, &edit.path, &mut work).await?;
    let run_coverage = coverage.clone();
    let edit_path = edit.path.clone();
    let root = folder.root.clone();
    let Prepared {
        project,
        candidates: mut links,
        snapshot,
        texts,
    } = work
        .blocking(SCAN_LIMITS, move |scan| {
            prepare(
                Inputs {
                    publication: &run_coverage,
                    edit: &edit,
                    root: Path::new(&root),
                },
                scan,
            )
        })
        .await?
        .ok_or(Reason::ProofFailed)?;
    if links.is_empty() {
        return Err(Reason::NoCandidate);
    }
    let mut hooks = cx
        .state
        .agent_hooks
        .lock()
        .map_err(|_| Reason::ProofFailed)?;
    if Instant::now() >= work.deadline()
        || hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
        || super::settings::resolve(None, None).settings.failure_link != cx.s.failure_link
    {
        return Err(Reason::Late);
    }
    for candidate in &mut links {
        let seen = |path: &str, first, last| {
            texts
                .iter()
                .find(|(found, _)| found == path)
                .is_some_and(|(_, text)| {
                    hooks.sessions.observed_live_range(
                        cx.key,
                        &folder.root,
                        path,
                        first,
                        last,
                        text,
                    )
                })
        };
        candidate.already_seen = seen(
            &candidate.test_path,
            candidate.proof.test_line,
            candidate.proof.test_line,
        ) && seen(
            &candidate.test_path,
            candidate.proof.reference_line,
            candidate.proof.reference_line,
        ) && seen(&edit_path, candidate.edit_first, candidate.edit_last);
    }
    hooks
        .failure_link
        .current(cx.key, note)
        .ok_or(Reason::Late)?
        .run = Some(Run {
        invocation,
        ticket: ticket.clone(),
        folder: folder.clone(),
        started,
        coverage,
        edit_path,
        project,
        links,
        snapshot,
    });
    Ok(())
}

fn join<'a>(
    project: &Project,
    root: &str,
    candidates: &'a [Candidate],
    failed: &[receipts::FailedTest<'_>],
    unshown: impl Fn(&Candidate) -> bool,
) -> Result<&'a Candidate, Reason> {
    let directory = build_directory_digest(root);
    let mut matches = candidates
        .iter()
        .filter(|candidate| {
            failed.iter().any(|test| {
                test.build_directory == directory
                    && test.package == project.package
                    && test.target == project.target
                    && test.name == candidate.proof.test
            })
        })
        .peekable();
    if matches.peek().is_none() {
        return Err(Reason::ProofFailed);
    }
    matches
        .find(|candidate| !candidate.already_seen && unshown(candidate))
        .ok_or(Reason::Duplicate)
}

fn fact_id(run: &Run, candidate: &Candidate) -> Sha256Digest {
    framed_digest(
        b"airk.failure-link.fact/1",
        &[
            run.folder.index.as_bytes(),
            run.folder.root.as_bytes(),
            run.project.target.as_bytes(),
            candidate.proof.test.as_bytes(),
            candidate.test_path.as_bytes(),
            &candidate.proof.test_line.to_be_bytes(),
            run.edit_path.as_bytes(),
            candidate.proof.symbol.as_bytes(),
            &candidate.edit_first.to_be_bytes(),
            &candidate.edit_last.to_be_bytes(),
        ],
    )
}

fn render(
    run: &Run,
    candidate: &Candidate,
    wording: Wording,
    evidence: VerifiedEvidence,
) -> Option<String> {
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let mut text = FactText::new(wording.max_bytes);
    let test = render_token(TokenKind::Identifier, &candidate.proof.test)?;
    let target = render_token(TokenKind::Value, &run.project.target)?;
    let symbol = render_token(TokenKind::Identifier, &candidate.proof.symbol)?;
    text.literal("The runner reported test ")?;
    text.push(&test)?;
    text.literal(" failed in target ")?;
    text.push(&target)?;
    text.literal(". ")?;
    text.push(&test)?;
    text.literal("'s definition at ")?;
    text.push(&render_citation(
        &candidate.test_path,
        Some(LineAnchor {
            first: candidate.proof.test_line.into(),
            through: None,
            outside: true,
        }),
        style,
    )?)?;
    text.literal(" contains a reference to ")?;
    text.push(&symbol)?;
    text.literal(", which this session changed at ")?;
    text.push(&render_citation(
        &run.edit_path,
        Some(LineAnchor {
            first: candidate.edit_first.into(),
            through: (candidate.edit_last > candidate.edit_first)
                .then(|| candidate.edit_last.into()),
            outside: true,
        }),
        style,
    )?)?;
    text.literal(".")?;
    Some(text.finish(evidence)?.into_text())
}

pub(super) async fn finish(
    cx: &Context<'_>,
    folder: &Located,
    event: &HookEvent,
    note: &mut Note,
    deadline: Instant,
) -> Result<Option<HookReply>, Reason> {
    let result = event
        .command_result
        .as_ref()
        .and_then(receipts::observed)
        .ok_or(Reason::Unsupported)?;
    let failed = receipts::failed_tests(result).ok_or(Reason::NoCandidate)?;
    if failed.is_empty() {
        return Err(Reason::NoCandidate);
    }
    let ticket = cx.ticket.as_ref().ok_or(Reason::Late)?;
    let shadow = cx.s.failure_link == "shadow" || cx.s.shadow;
    let (run, gate, candidate, id) = {
        let mut hooks = cx
            .state
            .agent_hooks
            .lock()
            .map_err(|_| Reason::ProofFailed)?;
        let actor = hooks
            .failure_link
            .current(cx.key, note)
            .ok_or(Reason::Late)?;
        let run = match actor.run.take() {
            Some(run) => run,
            None if actor.rendered_invocation == Some(result.invocation_id) => {
                return Err(Reason::Duplicate);
            }
            None if actor
                .interrupted
                .is_some_and(|(id, at)| id == result.invocation_id && at.elapsed() < RUN_TTL) =>
            {
                return Err(Reason::Late);
            }
            None => return Err(Reason::NoCandidate),
        };
        if run.invocation != result.invocation_id
            || &run.ticket != ticket
            || &run.folder != folder
            || run.started.elapsed() >= RUN_TTL
        {
            return Err(Reason::Late);
        }
        let shown = if shadow {
            &actor.shadow_shown
        } else {
            &actor.shown
        };
        let candidate = join(
            &run.project,
            &folder.root,
            &run.links,
            &failed,
            |candidate| !shown.contains(&fact_id(&run, candidate)),
        )?
        .clone();
        let id = fact_id(&run, &candidate);
        (run, hooks.generated.clone(), candidate, id)
    };
    let mut work = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)?;
    let current = covering(cx, folder, &run.edit_path, &mut work).await?;
    if current.hook_publication != run.coverage.hook_publication
        || current.target_hash != run.coverage.target_hash
        || current.links != run.coverage.links
    {
        return Err(Reason::ProofFailed);
    }
    let snapshot = run.snapshot.clone();
    let root = folder.root.clone();
    let verified = work
        .blocking(SCAN_LIMITS, move |scan| {
            snapshot.recheck(Path::new(&root), scan)
        })
        .await?
        .ok_or(Reason::ProofFailed)?;
    let text = render(&run, &candidate, cx.wording, verified).ok_or(Reason::Budget)?;
    let publication = current.hook_publication.ok_or(Reason::ProofFailed)?;
    let policy = Policy::from(cx.s);
    let max_bytes = airk_core::agent_assist::settings::usize_of(cx.s.addition_max_bytes_per_prompt);
    let mut hooks = cx
        .state
        .agent_hooks
        .lock()
        .map_err(|_| Reason::ProofFailed)?;
    if Instant::now() >= work.deadline()
        || hooks.sessions.ticket(cx.key).as_ref() != Some(ticket)
        || super::settings::resolve(None, None).settings.failure_link != cx.s.failure_link
    {
        return Err(Reason::Late);
    }
    let super::Hooks {
        failure_link,
        sessions,
        ..
    } = &mut *hooks;
    let actor = failure_link.current(cx.key, note).ok_or(Reason::Late)?;
    let shown = if shadow {
        &mut actor.shadow_shown
    } else {
        &mut actor.shown
    };
    if shown.contains(&id) {
        return Err(Reason::Duplicate);
    }
    if shown.len() >= policy.max_facts {
        return Err(Reason::Budget);
    }
    let admitted = if shadow {
        actor
            .shadow_budget
            .charge(&policy, ticket, text.len(), max_bytes)
    } else {
        sessions.admit_transient(&policy, cx.key, ticket, text.len(), max_bytes, true)
            == Admission::Admitted
    };
    if !admitted {
        return Err(Reason::Budget);
    }
    shown.insert(id);
    actor.rendered_invocation = Some(run.invocation);
    note.reason = Reason::Rendered;
    note.proof = Some(Audit {
        invocation: run.invocation,
        index: folder.index.clone(),
        publication,
        target: run.project.target,
        test: candidate.proof.test,
        test_path: candidate.test_path,
        definition_line: candidate.proof.test_line,
        reference_line: candidate.proof.reference_line,
        symbol: candidate.proof.symbol,
        edit_path: run.edit_path,
        edit_first: candidate.edit_first,
        edit_last: candidate.edit_last,
    });
    Ok((!shadow).then(|| HookReply::added(text)))
}

pub(super) fn shadow_ordinary(cx: &Context<'_>, note: &Note, reply: &HookReply) {
    let shadow = cx.s.failure_link == "shadow" || (cx.s.failure_link == "on" && cx.s.shadow);
    if !shadow || note.reason == Reason::Rendered {
        return;
    }
    if let (Some(text), Some(ticket), Ok(mut hooks)) =
        (&reply.add, &cx.ticket, cx.state.agent_hooks.lock())
        && let Some(actor) = hooks.failure_link.current(cx.key, note)
    {
        actor.shadow_budget.charge(
            &Policy::from(cx.s),
            ticket,
            text.len(),
            airk_core::agent_assist::settings::usize_of(cx.s.addition_max_bytes_per_prompt),
        );
    }
}

pub(super) fn start_id(event: &HookEvent) -> Option<Sha256Digest> {
    let Some(FailureLinkEvidence::CommandStart { invocation_id }) = &event.failure_link else {
        return None;
    };
    Some(*invocation_id)
}
