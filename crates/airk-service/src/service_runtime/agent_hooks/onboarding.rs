// SPDX-License-Identifier: Apache-2.0
//! A51. Compare verified contributor entry points with literal pins and CI jobs.
mod ci;
mod document;
mod pins;
#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
};
use airk_core::agent_assist::{
    hook::Observation,
    secret_marker,
    session::{SessionKey, Sessions, TaskId, TaskKind, TaskPayload, Ticket},
};
use airk_core::identity::framed_digest;
use airk_process::directory::{ObjectIdentity, OpenedDirectory};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
};
use tokio::time::Instant;

const READ_LIMITS: ReadLimits = ReadLimits {
    files: 32,
    file_bytes: 128 * 1024,
    total_bytes: 512 * 1024,
};
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 4096,
    bytes: READ_LIMITS.total_bytes as usize,
};
const MAX_WORKFLOWS: usize = 4;
const MAX_WORKFLOW_ENTRIES: usize = 64;
const MAX_SCRIPTS: usize = 4;
const MAX_COMMANDS: usize = 16;
const MAX_CI_ONLY: usize = 4;
const COMPACT_REPLY_BYTES: usize = 1600;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Site {
    path: String,
    line: usize,
}

impl Site {
    fn new(path: &str, line: usize) -> Self {
        Self {
            path: path.to_owned(),
            line,
        }
    }

    fn cite(&self, text: &mut FactText) -> Option<()> {
        text.push(&render_citation(
            &self.path,
            Some(LineAnchor {
                first: self.line as u64,
                through: None,
                outside: true,
            }),
            CitationStyle::Code,
        )?)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Command {
    text: String,
    key: String,
    directory: Option<String>,
    site: Site,
}

fn safe_path(path: &str) -> bool {
    path.len() <= 192
        && !secret_marker(path)
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-._".contains(&b))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && !path.split(['/', '_', '-', '.']).any(secret_word)
}

fn secret_word(word: &str) -> bool {
    matches!(
        word.to_ascii_lowercase().as_str(),
        "token"
            | "secret"
            | "password"
            | "credential"
            | "credentials"
            | "apikey"
            | "privatekey"
            | "auth"
    ) || word.len() >= 24
        && word.bytes().all(|b| b.is_ascii_alphanumeric())
        && word.bytes().any(|b| b.is_ascii_digit())
}

fn directory(value: &str) -> Option<String> {
    let value = value.trim();
    if matches!(value, "." | "./") {
        Some(".".into())
    } else if value == "/" {
        Some("/".into())
    } else {
        let value = value
            .strip_prefix("./")
            .unwrap_or(value)
            .trim_end_matches('/');
        safe_path(value).then(|| value.to_owned())
    }
}

fn command(text: &str, directory: Option<String>, site: Site) -> Option<Command> {
    let text = text.trim();
    if text.is_empty() || text.len() > 160 || secret_marker(text) {
        return None;
    }
    // Literal standalone invocations only. Assignments, shell syntax and user values
    // in quoted arguments are excluded from rendering as well as comparisons.
    let normalized = text.replace('\\', "/");
    if !normalized
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b" ./_+-".contains(&b))
        || normalized
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(secret_word)
    {
        return None;
    }
    let mut words = normalized.split_ascii_whitespace();
    let executable = words.next()?;
    let base = executable.strip_prefix("./").unwrap_or(executable);
    let key = match base {
        "py" | "python" | "python3" => "python",
        "cargo" | "rustup" | "dotnet" | "npm" | "pnpm" | "yarn" | "node" | "go" | "make"
        | "just" | "gradlew" | "gradlew.bat" | "ruff" | "mypy" | "pytest" => base,
        path if safe_path(path)
            && [".ps1", ".sh", ".py"]
                .iter()
                .any(|suffix| path.ends_with(suffix)) =>
        {
            path
        }
        _ => return None,
    };
    let args: Vec<_> = words.collect();
    if args.len() > 18
        || args
            .iter()
            .any(|arg| arg.starts_with('/') || arg.split('/').any(|part| part == ".."))
    {
        return None;
    }
    if matches!(key, "python" | "node")
        && args
            .first()
            .is_some_and(|arg| matches!(*arg, "-c" | "-e" | "--eval" | "--print"))
    {
        return None;
    }
    if normalized
        .split_ascii_whitespace()
        .any(|word| render_token(TokenKind::Value, word).is_none())
    {
        return None;
    }
    Some(Command {
        text: normalized
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        key: std::iter::once(key)
            .chain(args)
            .collect::<Vec<_>>()
            .join(" "),
        directory,
        site,
    })
}

fn requested(
    enabled: bool,
    sessions: &Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
) -> Option<(TaskId, Option<String>)> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let slot = sessions.task_slot(key, TaskKind::ContributorOnboarding, root)?;
    let TaskPayload::ContributorOnboarding(component) = slot.payload else {
        return None;
    };
    Some((slot.id, component.clone()))
}

fn workflow_names(
    root: &Path,
    scan: &ScanBudget<'_>,
) -> Option<(Option<ObjectIdentity>, Vec<String>)> {
    let parent = OpenedDirectory::open(root).ok()?;
    let github = parent.open_child(OsStr::new(".github"));
    let workflows = github.and_then(|github| github.open_child(OsStr::new("workflows")));
    let handle = match workflows {
        Ok(handle) => handle,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Some((None, Vec::new())),
        Err(_) => return None,
    };
    let path = root.join(".github/workflows");
    let identity = handle.identity().ok()?;
    let mut names = Vec::new();
    for (index, entry) in scan.iter(std::fs::read_dir(&path).ok()?).enumerate() {
        if index >= MAX_WORKFLOW_ENTRIES {
            return None;
        }
        let entry = entry.ok()?.ok()?;
        let Some(name) = entry.file_name().into_string().ok() else {
            continue;
        };
        if name.ends_with(".yml") || name.ends_with(".yaml") {
            if !safe_path(&name) {
                return None;
            }
            scan.charge_matches(1).ok()?;
            names.push(name);
        }
    }
    let reopened = OpenedDirectory::open(root)
        .ok()?
        .open_child(OsStr::new(".github"))
        .ok()?
        .open_child(OsStr::new("workflows"))
        .ok()?;
    if reopened.identity().ok()? != identity {
        return None;
    }
    names.sort_unstable();
    Some((Some(identity), names))
}

fn workflow_rank(name: &str, doc: &document::Doc) -> u8 {
    if doc.workflow_names.contains(name) {
        return 0;
    }
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    if let Some(component) = &doc.component
        && let Some(component) = component.rsplit('/').next()
        && stem
            .split(['-', '_'])
            .any(|part| part.eq_ignore_ascii_case(component))
    {
        return 1;
    }
    if matches!(
        stem,
        "ci" | "build" | "test" | "validate" | "validation" | "checks" | "lint" | "repo-hygiene"
    ) {
        2
    } else {
        3
    }
}

fn script_paths(doc: &document::Doc, scan: &ScanBudget<'_>) -> Option<BTreeSet<String>> {
    let mut paths = BTreeSet::new();
    for named in scan.iter(&doc.commands) {
        let named = named.ok()?;
        let executable = named.key.split_ascii_whitespace().next()?;
        if !executable.ends_with(".ps1") {
            continue;
        }
        let directory = named.directory.as_deref()?;
        let path = if directory == "." {
            executable.to_owned()
        } else {
            format!("{directory}/{executable}")
        };
        if !safe_path(&path) {
            return None;
        }
        paths.insert(path);
        if paths.len() > MAX_SCRIPTS {
            return None;
        }
    }
    Some(paths)
}

fn push_code(text: &mut FactText, value: &str) -> Option<()> {
    text.literal("\x60")?;
    for (i, word) in value.split_ascii_whitespace().enumerate() {
        if i > 0 {
            text.literal(" ")?;
        }
        text.push(&render_token(TokenKind::Value, word)?)?;
    }
    text.literal("\x60")
}

fn range_separator(ch: char) -> Option<&'static str> {
    Some(match ch {
        '<' => "<",
        '>' => ">",
        '=' => "=",
        '!' => "!",
        '^' => "^",
        '~' => "~",
        '*' => "*",
        ',' => ",",
        ' ' => " ",
        _ => return None,
    })
}

fn push_pin(text: &mut FactText, pin: &pins::Pin) -> Option<()> {
    text.literal(pin.tool)?;
    text.literal(" \x60")?;
    let mut start = 0;
    for (at, ch) in pin.value.char_indices() {
        let Some(separator) = range_separator(ch) else {
            continue;
        };
        if start < at {
            text.push(&render_token(TokenKind::Value, &pin.value[start..at])?)?;
        }
        text.literal(separator)?;
        start = at + ch.len_utf8();
    }
    if start < pin.value.len() {
        text.push(&render_token(TokenKind::Value, &pin.value[start..])?)?;
    }
    text.literal("\x60")
}

fn push_ci_command(text: &mut FactText, command: &Command, documented: Option<&str>) -> Option<()> {
    text.literal("CI runs ")?;
    push_code(text, &command.text)?;
    if let Some(working) = command.directory.as_deref() {
        text.literal(" from ")?;
        push_code(text, working)?;
    }
    text.literal(" at ")?;
    command.site.cite(text)?;
    match (command.directory.as_deref(), documented) {
        (Some(working), Some(documented)) if working != documented => {
            text.literal("; the doc runs it from ")?;
            push_code(text, documented)?;
        }
        (None, _) => text.literal(" with unresolved working directory")?,
        _ => {}
    }
    text.literal(".")
}

fn render(
    doc: &document::Doc,
    pins: &[pins::Pin],
    workflows: &ci::Evidence,
    omitted_workflows: usize,
    max_bytes: usize,
    scan: &ScanBudget<'_>,
) -> Option<FactText> {
    let mut text = FactText::new(max_bytes);
    text.literal("Contributor setup evidence at ")?;
    doc.source.cite(&mut text)?;
    text.literal(".")?;
    let documented = doc.full_text.to_ascii_lowercase();
    for pin in scan.iter(pins) {
        let pin = pin.ok()?;
        text.literal("\n- ")?;
        let missing = pin.required && !pin.mentioned(&documented, scan)?;
        if missing {
            text.literal("The doc does not mention ")?;
        }
        push_pin(&mut text, pin)?;
        text.literal(if missing { ", which " } else { " at " })?;
        pin.site.cite(&mut text)?;
        text.literal(if missing { " requires." } else { "." })?;
    }
    let mut setups = BTreeSet::new();
    for setup in scan.iter(&workflows.setups) {
        let setup = setup.ok()?;
        if setups.insert((setup.tool, &setup.value, &setup.site.path)) {
            text.literal("\n- CI setup ")?;
            push_pin(&mut text, setup)?;
            text.literal(" at ")?;
            setup.site.cite(&mut text)?;
            text.literal(".")?;
        }
    }
    for item in scan.iter(&workflows.directories) {
        let (working, site) = item.ok()?;
        text.literal("\n- CI working directory ")?;
        push_code(&mut text, working)?;
        text.literal(" at ")?;
        site.cite(&mut text)?;
        text.literal(".")?;
    }
    let mut matched = BTreeSet::new();
    for named in scan.iter(&doc.commands) {
        let named = named.ok()?;
        text.literal("\n- Doc names ")?;
        push_code(&mut text, &named.text)?;
        text.literal(" at ")?;
        named.site.cite(&mut text)?;
        text.literal(".")?;
        let mut directories = BTreeMap::new();
        for item in scan.iter(&workflows.commands) {
            let command = item.ok()?;
            if command.key == named.key {
                directories
                    .entry(command.directory.as_deref())
                    .or_insert(command);
            }
        }
        if directories.is_empty() {
            text.literal(" No literal CI match in the inspected workflows.")?;
        } else {
            matched.insert(named.key.as_str());
            for command in scan.iter(directories.into_values()) {
                text.literal(" ")?;
                push_ci_command(&mut text, command.ok()?, named.directory.as_deref())?;
            }
        }
    }
    // Preserve the pins and literal guide comparisons in default-sized replies.
    let ci_examples = if max_bytes <= COMPACT_REPLY_BYTES {
        1
    } else {
        MAX_CI_ONLY
    };
    let mut other = 0;
    for item in scan.iter(&workflows.commands) {
        let command = item.ok()?;
        if !matched.contains(command.key.as_str()) {
            if other < ci_examples {
                text.literal("\n- ")?;
                push_ci_command(&mut text, command, None)?;
            }
            other += 1;
        }
    }
    if other > ci_examples || omitted_workflows > 0 {
        text.literal("\nOmitted ")?;
        let commands = other.saturating_sub(ci_examples).to_string();
        text.push(&render_token(TokenKind::Value, &commands)?)?;
        text.literal(" additional literal CI commands and ")?;
        let workflows = omitted_workflows.to_string();
        text.push(&render_token(TokenKind::Value, &workflows)?)?;
        text.literal(" other workflow candidates.")?;
    }
    Some(text)
}

fn load(files: &mut Evidence<'_>, path: &str, scan: &ScanBudget<'_>) -> Option<Option<String>> {
    let body = files.load(path).ok()?;
    if let Some(body) = &body {
        scan.charge_bytes(body.len()).ok()?;
    }
    Some(body)
}

fn prepare(
    root: &Path,
    returned: &[Observation],
    component: Option<&str>,
    scan: &ScanBudget<'_>,
    max_bytes: usize,
) -> Option<VerifiedFact> {
    let mut path = None;
    let mut anchors = Vec::new();
    for item in scan.iter(returned) {
        let item = item.ok()?;
        if document::eligible(&item.path) {
            if path
                .replace(&item.path)
                .is_some_and(|previous| previous != &item.path)
            {
                return None;
            }
            scan.charge_matches(1).ok()?;
            let (first, last) = (item.first_line?, item.last_line?);
            if first == 0
                || last.checked_sub(first)?.checked_add(1)? as usize != item.line_sha256.len()
            {
                return None;
            }
            anchors.push(item.clone());
        }
    }
    let path = path?;
    let mut files = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let body = load(&mut files, path, scan)??;
    let observed = generated::observed_lines(&body, &anchors)?;
    let doc = document::parse(path, body, &observed, component, scan)?;
    let scripts = script_paths(&doc, scan)?;
    let pins = pins::collect(&mut files, &doc, &scripts, scan)?;
    if pins.is_empty() {
        return None;
    }
    let snapshot = workflow_names(root, scan)?;
    let mut ranked = Vec::new();
    for name in scan.iter(&snapshot.1) {
        let name = name.ok()?;
        ranked.push((workflow_rank(name, &doc), name));
    }
    ranked.sort_unstable();
    let omitted = ranked.len().saturating_sub(MAX_WORKFLOWS);
    let mut workflows = ci::Evidence::default();
    for candidate in scan.iter(ranked.into_iter().take(MAX_WORKFLOWS)) {
        let (_, name) = candidate.ok()?;
        let path = format!(".github/workflows/{name}");
        let body = load(&mut files, &path, scan)??;
        ci::collect(&path, &body, &doc, scan, &mut workflows)?;
    }
    if workflows.commands.is_empty() {
        return None;
    }
    let text = render(&doc, &pins, &workflows, omitted, max_bytes, scan)?;
    if workflow_names(root, scan)? != snapshot {
        return None;
    }
    text.finish(files.verify_cited(root)?)
}

pub(super) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let ((slot_id, component), gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        (
            requested(
                cx.s.fact_contributor_pins,
                &hooks.sessions,
                cx.key,
                root,
                ticket,
            )?,
            hooks.generated.clone(),
        )
    };
    if !returned.iter().any(|item| document::eligible(&item.path)) {
        return None;
    }
    let Ok(mut resolution) =
        Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = resolution.deadline();
    let folder = PathBuf::from(root);
    let observations = returned.to_vec();
    let max_bytes = cx.wording.max_bytes;
    let Ok(Some(fact)) = resolution
        .blocking(SCAN_LIMITS, move |scan| {
            prepare(
                &folder,
                &observations,
                component.as_deref(),
                scan,
                max_bytes,
            )
        })
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let id = framed_digest(
        b"airk.bearing.n16/1",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let reply = admit_after_read(cx, &format!("n16:{id}"), fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::ContributorOnboarding, root)
            .is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}
