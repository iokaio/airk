// SPDX-License-Identifier: Apache-2.0
//! N42, decision A61: what a demo document needs and shows, before an example is chosen.
//!
//! After an explicit `prepare_demo` request that states an audience constraint (no cloud account,
//! no GPU, Linux machines or a length in minutes) and a completed read of a Markdown document
//! through A64's rooted evidence reader, the returned, hash-verified lines are scanned for three
//! things:
//!
//! - prerequisites: prose lines with a closed cue (`requires`, `prerequisite`, `you need`,
//!   `subscription`, `account`, `GPU`, `Windows only`, `Linux`, `SDK`, `API key` and similar) that
//!   no negation precedes, and list items under a prerequisites heading;
//! - version pins: package install commands in fenced blocks or inline code (`dotnet add package`,
//!   `pip install`, `npm install`, `cargo add`, `cargo install`, `go get`, `gem install`,
//!   `docker pull`), each pinned to an exact version or unpinned;
//! - learner-visible outcomes: a fenced output block or a line with `you should see`, `prints`,
//!   `expected output` or a similar closed cue.
//!
//! A prerequisite conflicts with the stated audience through a closed table only: a cloud account
//! against `no cloud account`, Windows only against Linux and a GPU against `no GPU`. Output is
//! built only from fixed text, guarded package names and versions, and citations. It never
//! repeats prose and never chooses the demo.

use super::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated,
    proposals::secret,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
};
use airk_core::agent_assist::{
    hook::Observation,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
};
use airk_core::identity::framed_digest;
use std::path::Path;
use tokio::time::Instant;

const MAX_LINE_BYTES: usize = 4096;
const MAX_FILE_BYTES: u64 = 256 * 1024;
/// Findings of one kind beyond which the document is over-bound and delivers nothing.
const MAX_FINDINGS: usize = 64;

const MAX_SPAN_LINES: usize = 400;
const MAX_PREREQUISITES: usize = 10;
const MAX_INSTALLS: usize = 12;
const MAX_OUTCOMES: usize = 8;
const MAX_TOKEN_CHARS: usize = 80;
/// How many words before a cue a negation cancels it.
const NEGATION_REACH: usize = 4;
const NEGATIONS: [&str; 10] = [
    "no", "not", "without", "never", "keyless", "none", "don't", "doesn't", "isn't", "cpu-only",
];
const PREREQUISITE_CUES: [(&str, &str); 23] = [
    ("requires", "requires"),
    ("required", "required"),
    ("prerequisite", "prerequisite"),
    ("prerequisites", "prerequisite"),
    ("you need", "you need"),
    ("you'll need", "you need"),
    ("you will need", "you need"),
    ("needs", "needs"),
    ("subscription", "subscription"),
    ("account", "account"),
    ("accounts", "account"),
    ("billing", "billing"),
    ("bills", "billing"),
    ("gpu", "GPU"),
    ("gpus", "GPU"),
    ("cuda", "CUDA"),
    ("windows only", "Windows only"),
    ("windows-only", "Windows only"),
    ("only on windows", "Windows only"),
    ("linux", "Linux"),
    ("macos", "macOS"),
    ("sdk", "SDK"),
    ("api key", "API key"),
];
const ACCOUNT_WORDS: [&str; 7] = [
    "account",
    "accounts",
    "subscription",
    "billing",
    "bills",
    "billed",
    "paid",
];
const PROVIDER_WORDS: [&str; 6] = ["cloud", "azure", "aws", "gcp", "hosted", "saas"];
const PREREQUISITE_HEADINGS: [&str; 6] = [
    "prerequisite",
    "requirement",
    "before you begin",
    "what you need",
    "you will need",
    "you'll need",
];
const OUTCOME_CUES: [&str; 11] = [
    "you should see",
    "should see",
    "should print",
    "should report",
    "should return",
    "should show",
    "prints",
    "expected output",
    "expected result",
    "ends with",
    "the output is",
];
const OUTPUT_FENCES: [&str; 6] = ["output", "text", "stdout", "log", "plaintext", "result"];

#[derive(Clone, Debug, PartialEq)]
struct Prerequisite {
    line: u32,
    cues: Vec<&'static str>,
    /// Listed under a prerequisites heading.
    listed: bool,
    optional: bool,
    /// Closed-table conflicts: the prerequisite and the audience constraint it contradicts.
    conflicts: Vec<(&'static str, &'static str)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Install {
    line: u32,
    package: String,
    version: Option<String>,
}

#[derive(Debug, PartialEq)]
struct Found {
    path: String,
    span: (u32, u32),
    audience: Vec<String>,
    prerequisites: Vec<Prerequisite>,
    installs: Vec<Install>,
    outcomes: Vec<u32>,
}

fn is_doc(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".md", ".markdown", ".mdx", ".txt"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn credential_like(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    secret(text)
        || ["sk-", "ghp_", "gho_", "github_pat_", "akia", "xox", "eyj"]
            .iter()
            .any(|marker| lower.contains(marker))
}

fn words(lower: &str) -> Vec<&str> {
    lower
        .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '\''))
        .filter(|w| !w.is_empty())
        .collect()
}

/// Where `cue` (one or more words) occurs in `words` with no negation just before it.
fn affirmed(words: &[&str], cue: &str) -> bool {
    let cue: Vec<&str> = cue.split(' ').collect();
    words.windows(cue.len()).enumerate().any(|(at, window)| {
        window == cue.as_slice()
            && !words[at.saturating_sub(NEGATION_REACH)..at]
                .iter()
                .any(|w| NEGATIONS.contains(w))
    })
}

/// The closed cues of one prose line and its closed-table conflicts with the audience.
fn prerequisite(line: u32, text: &str, listed: bool, audience: &[String]) -> Option<Prerequisite> {
    let lower = text.to_lowercase();
    let w = words(&lower);
    let mut cues: Vec<&'static str> = Vec::new();
    for (cue, label) in PREREQUISITE_CUES {
        if affirmed(&w, cue) && !cues.contains(&label) {
            cues.push(label);
        }
    }
    if cues.is_empty() && !listed {
        return None;
    }
    let has = |code: &str| audience.iter().any(|c| c == code);
    let mut conflicts = Vec::new();
    if has("no-cloud-account")
        && ACCOUNT_WORDS.iter().any(|word| affirmed(&w, word))
        && PROVIDER_WORDS.iter().any(|word| w.contains(word))
    {
        conflicts.push(("cloud account", "no cloud account"));
    }
    if has("linux") && cues.contains(&"Windows only") {
        conflicts.push(("Windows only", "Linux"));
    }
    if has("no-gpu") && (cues.contains(&"GPU") || cues.contains(&"CUDA")) {
        conflicts.push(("GPU", "no GPU"));
    }
    let optional = lower
        .trim_start_matches(['-', '*', ' '])
        .starts_with("optional")
        || lower.contains("(optional)");
    Some(Prerequisite {
        line,
        cues,
        listed,
        optional,
        conflicts,
    })
}

fn token(text: &str) -> Option<String> {
    let text = text.trim_matches(|c: char| "\"'`,;".contains(c));
    ((1..=MAX_TOKEN_CHARS).contains(&text.chars().count())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-/@:+~=<>!*".contains(c))
        && !credential_like(text))
    .then(|| text.to_owned())
}

/// An exact version, not a range, a tag such as `latest` or a wildcard.
fn exact(version: &str) -> bool {
    version
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit() || c == 'v')
        && version.chars().any(|c| c.is_ascii_digit())
        && !version.contains(['*', '<', '>', '^', '~', ','])
}

fn short(version: &str) -> String {
    match version.strip_prefix("sha256:") {
        Some(hex) if hex.len() > 12 => format!("sha256:{}\u{2026}", &hex[..12]),
        _ => version.to_owned(),
    }
}

/// The value after `flag` in `args`, as in `--version 1.2.3`.
fn flag_value<'a>(args: &[&'a str], flags: &[&str]) -> Option<&'a str> {
    args.windows(2)
        .find(|pair| flags.contains(&pair[0]))
        .map(|pair| pair[1])
        .or_else(|| {
            args.iter()
                .find_map(|a| flags.iter().find_map(|f| a.strip_prefix(&format!("{f}="))))
        })
}

/// Positional arguments: not a flag and not a flag's value.
fn positional<'a>(args: &[&'a str], valued: &[&str]) -> Vec<&'a str> {
    let mut found = Vec::new();
    let mut skip = false;
    for arg in args {
        if skip {
            skip = false;
            continue;
        }
        if arg.starts_with('-') {
            skip = valued.contains(arg);
            continue;
        }
        found.push(*arg);
    }
    found
}

/// The package installs of one command line, each with its exact pin if any.
fn installs(line: u32, command: &str) -> Vec<Install> {
    let command = command
        .trim()
        .trim_start_matches("$ ")
        .trim_start_matches("> ")
        .trim_start_matches("PS> ")
        .trim_start_matches("sudo ");
    let parts: Vec<&str> = command
        .split_whitespace()
        .take_while(|p| !matches!(*p, "&&" | "||" | "|" | ";" | "#"))
        .collect();
    let mut found = Vec::new();
    let mut push = |package: &str, version: Option<&str>| {
        if let Some(package) = token(package) {
            let version = version
                .filter(|v| exact(v.trim_start_matches("sha256:")) || v.starts_with("sha256:"))
                .and_then(token)
                .map(|v| short(&v));
            found.push(Install {
                line,
                package,
                version,
            });
        }
    };
    let pip = |p: &[&str]| -> Option<usize> {
        match p {
            ["pip" | "pip3", "install", ..] => Some(2),
            ["python" | "python3" | "py", "-m", "pip", "install", ..] => Some(4),
            ["uv", "pip", "install", ..] => Some(3),
            _ => None,
        }
    };
    match parts.as_slice() {
        ["dotnet", "add", rest @ ..] => {
            let rest = rest.strip_prefix(&["package"][..]).or_else(|| {
                rest.iter()
                    .position(|p| *p == "package")
                    .map(|at| &rest[at + 1..])
            });
            if let Some(rest) = rest
                && let Some(package) = rest.first()
            {
                push(package, flag_value(rest, &["--version", "-v"]));
            }
        }
        ["dotnet", "tool", "install", rest @ ..] | ["cargo", "install", rest @ ..] => {
            let valued = ["--version", "--vers", "-v", "--tool-path", "--root"];
            for package in positional(rest, &valued) {
                push(package, flag_value(rest, &["--version", "--vers"]));
            }
        }
        ["gem", "install", rest @ ..] => {
            for package in positional(rest, &["-v", "--version"]) {
                push(package, flag_value(rest, &["-v", "--version"]));
            }
        }
        ["npm", "install" | "i" | "add", rest @ ..]
        | ["yarn" | "pnpm", "add", rest @ ..]
        | ["cargo", "add", rest @ ..]
        | ["go", "get" | "install", rest @ ..] => {
            for spec in positional(rest, &["--registry", "--features", "-F"]) {
                // `name@version`, keeping a leading scope such as `@org/name`.
                let (scope, body) = spec.strip_prefix('@').map_or(("", spec), |b| ("@", b));
                match body.split_once('@') {
                    Some((name, version)) => push(&format!("{scope}{name}"), Some(version)),
                    None => push(spec, None),
                }
            }
        }
        ["docker" | "podman", "pull", rest @ ..] => {
            if let Some(image) = positional(rest, &["--platform"]).first() {
                if let Some((name, digest)) = image.split_once('@') {
                    push(name, Some(digest));
                } else if let Some((name, tag)) = image.rsplit_once(':')
                    && !tag.contains('/')
                {
                    push(name, Some(tag).filter(|t| *t != "latest"));
                } else {
                    push(image, None);
                }
            }
        }
        p if pip(p).is_some() => {
            let rest = &p[pip(p).unwrap_or(p.len())..];
            for spec in positional(rest, &["-r", "-c", "-e", "--index-url", "-i", "--target"]) {
                if spec.contains('/') || spec.starts_with('.') {
                    continue;
                }
                match spec.split_once("==") {
                    Some((name, version)) => push(name, Some(version)),
                    None => {
                        let name = spec
                            .split(['<', '>', '~', '!', '=', '['])
                            .next()
                            .unwrap_or(spec);
                        push(name, None);
                    }
                }
            }
        }
        _ => {}
    }
    found
}

fn inline_code(line: &str) -> Vec<&str> {
    line.split('`').skip(1).step_by(2).collect()
}

fn heading(line: &str) -> Option<String> {
    let line = line.trim_start();
    line.starts_with('#')
        .then(|| line.trim_start_matches('#').trim().to_lowercase())
}

/// A fence opener or closer: its marker character, length and whether it carries no info string.
fn fence_marker(line: &str) -> Option<(char, usize, bool)> {
    let line = line.trim_start();
    let marker = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = line.chars().take_while(|c| *c == marker).count();
    (length >= 3).then(|| (marker, length, line[length..].trim().is_empty()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fence {
    Open,
    Inside,
    Close,
    Prose,
}

/// Each line's fence role. A closer must use the opener's marker, be at least as long and carry no
/// info string.
fn fences(lines: &[&str]) -> Vec<Fence> {
    let mut open: Option<(char, usize)> = None;
    lines
        .iter()
        .map(|raw| match (open, fence_marker(raw)) {
            (None, Some((marker, length, _))) => {
                open = Some((marker, length));
                Fence::Open
            }
            (Some((marker, length)), Some((m, l, bare))) if m == marker && l >= length && bare => {
                open = None;
                Fence::Close
            }
            (Some(_), _) => Fence::Inside,
            (None, None) => Fence::Prose,
        })
        .collect()
}

#[derive(Debug, PartialEq)]
enum Scanned {
    Found(Found),
    Over,
}

fn scan(
    path: &str,
    text: &str,
    numbers: &[u32],
    audience: &[String],
    budget: &ScanBudget<'_>,
) -> Option<Scanned> {
    let lines: Vec<&str> = text.split('\n').collect();
    if numbers.len() > MAX_SPAN_LINES
        || numbers.iter().any(|n| {
            lines
                .get(*n as usize - 1)
                .is_none_or(|l| l.len() > MAX_LINE_BYTES)
        })
    {
        return Some(Scanned::Over);
    }
    let roles = fences(&lines);
    // Prerequisite sections over the whole file, so a returned range that starts inside a section
    // is read correctly.
    let mut listed = vec![false; lines.len()];
    let mut section = false;
    for (index, raw) in lines.iter().enumerate() {
        if roles[index] != Fence::Prose {
            continue;
        }
        if let Some(title) = heading(raw) {
            section = PREREQUISITE_HEADINGS.iter().any(|h| title.contains(h));
            continue;
        }
        let item = raw.trim_start();
        listed[index] = section
            && (item.starts_with(['-', '*', '+'])
                || item.chars().next().is_some_and(|c| c.is_ascii_digit()));
    }
    let mut found = Found {
        path: path.to_owned(),
        span: (*numbers.first()?, *numbers.last()?),
        audience: audience.to_vec(),
        prerequisites: Vec::new(),
        installs: Vec::new(),
        outcomes: Vec::new(),
    };
    for number in budget.iter(numbers) {
        let number = *number.ok()?;
        let index = number as usize - 1;
        let raw = lines[index].trim_end_matches('\r');
        budget.charge_bytes(raw.len()).ok()?;
        match roles[index] {
            Fence::Open => {
                let info = raw
                    .trim()
                    .trim_start_matches(['`', '~'])
                    .trim()
                    .to_lowercase();
                let kind = info.split([' ', ',', '{']).next().unwrap_or("");
                if OUTPUT_FENCES.contains(&kind) {
                    found.outcomes.push(number);
                }
            }
            Fence::Inside => found.installs.extend(installs(number, raw)),
            Fence::Close => {}
            Fence::Prose => {
                if heading(raw).is_some() {
                    continue;
                }
                for code in inline_code(raw) {
                    found.installs.extend(installs(number, code));
                }
                let lower = raw.to_lowercase();
                if OUTCOME_CUES.iter().any(|cue| lower.contains(cue)) {
                    found.outcomes.push(number);
                }
                if let Some(item) = prerequisite(number, raw, listed[index], audience) {
                    found.prerequisites.push(item);
                }
            }
        }
        if found.prerequisites.len() > MAX_FINDINGS
            || found.installs.len() > MAX_FINDINGS
            || found.outcomes.len() > MAX_FINDINGS
        {
            return Some(Scanned::Over);
        }
    }
    Some(Scanned::Found(found))
}

// ---------------------------------------------------------------------------------------------
// Rendering.

#[derive(Clone, Copy)]
struct Style {
    wiki: bool,
    prefix: bool,
    max_bytes: usize,
}

fn push_audience(text: &mut FactText, code: &str) -> Option<()> {
    match code {
        "no-cloud-account" => text.literal("no cloud account"),
        "no-gpu" => text.literal("no GPU"),
        "linux" => text.literal("Linux"),
        other => {
            let minutes = other.strip_prefix("minutes-")?;
            text.push(&render_token(TokenKind::Value, minutes)?)?;
            text.literal(" minutes")
        }
    }
}

/// An install's version: a digest as its algorithm and first twelve hex digits, otherwise the
/// version itself as a guarded value.
fn push_version(text: &mut FactText, version: &str) -> Option<()> {
    match version.strip_prefix("sha256:") {
        Some(hex) => {
            let short: String = hex.chars().take(12).collect();
            if short.len() < 12 || !short.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            text.literal("sha256:")?;
            text.push(&render_token(TokenKind::Value, &short)?)?;
            text.literal("\u{2026}")
        }
        None => text.push(&render_token(TokenKind::Value, version)?),
    }
}

/// Installs whose package name and version render as guarded values.
fn renderable(install: &Install) -> bool {
    render_token(TokenKind::Value, &install.package).is_some()
        && install
            .version
            .as_deref()
            .is_none_or(|v| v.starts_with("sha256:") || render_token(TokenKind::Value, v).is_some())
}

fn render(found: &Found, style: Style) -> Option<FactText> {
    let installs: Vec<&Install> = found.installs.iter().filter(|i| renderable(i)).collect();
    if found.prerequisites.is_empty() && installs.is_empty() && found.outcomes.is_empty() {
        return None;
    }
    let cite_style = if style.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let at = |line: u32| {
        Some(LineAnchor {
            first: u64::from(line),
            through: None,
            outside: false,
        })
    };
    let mut text = FactText::new(style.max_bytes);
    let cite = |text: &mut FactText, line: u32| -> Option<()> {
        text.push(&render_citation(&found.path, at(line), cite_style)?)
    };
    let count = |text: &mut FactText, n: usize| -> Option<()> {
        text.push(&render_token(TokenKind::Value, &n.to_string())?)
    };
    text.literal("Demo evidence in ")?;
    let (first, last) = found.span;
    text.push(&render_citation(
        &found.path,
        Some(LineAnchor {
            first: u64::from(first),
            through: Some(u64::from(last)),
            outside: false,
        }),
        cite_style,
    )?)?;
    if style.prefix {
        text.literal(" (AIRK, read from the working folder)")?;
    }
    text.literal(" for the stated audience (")?;
    for (n, code) in found.audience.iter().enumerate() {
        if n > 0 {
            text.literal(", ")?;
        }
        text.literal("`")?;
        push_audience(&mut text, code)?;
        text.literal("`")?;
    }
    text.literal("):")?;
    if !found.prerequisites.is_empty() {
        text.literal("\n- prerequisites: ")?;
        for (n, item) in found
            .prerequisites
            .iter()
            .take(MAX_PREREQUISITES)
            .enumerate()
        {
            if n > 0 {
                text.literal(", ")?;
            }
            cite(&mut text, item.line)?;
            text.literal(" (")?;
            let mut notes = 0;
            let mut note = |text: &mut FactText, piece: &'static str, quoted: bool| -> Option<()> {
                if notes > 0 {
                    text.literal(", ")?;
                }
                notes += 1;
                if quoted {
                    text.literal("`")?;
                    text.literal(piece)?;
                    text.literal("`")
                } else {
                    text.literal(piece)
                }
            };
            if item.optional {
                note(&mut text, "optional", false)?;
            }
            for cue in &item.cues {
                note(&mut text, cue, true)?;
            }
            if item.listed {
                note(&mut text, "listed under a prerequisites heading", false)?;
            }
            text.literal(")")?;
        }
        let more = found.prerequisites.len().saturating_sub(MAX_PREREQUISITES);
        if more > 0 {
            text.literal(", and ")?;
            count(&mut text, more)?;
            text.literal(" more")?;
        }
    }
    for item in &found.prerequisites {
        for (what, constraint) in &item.conflicts {
            text.literal("\n- prerequisite `")?;
            text.literal(what)?;
            text.literal("`")?;
            if item.optional {
                text.literal(" (optional)")?;
            }
            text.literal(" at ")?;
            cite(&mut text, item.line)?;
            text.literal(" conflicts with the stated audience constraint `")?;
            text.literal(constraint)?;
            text.literal("`")?;
        }
    }
    for install in installs.iter().take(MAX_INSTALLS) {
        match &install.version {
            Some(version) => {
                text.literal("\n- install of `")?;
                text.push(&render_token(TokenKind::Value, &install.package)?)?;
                text.literal("` at ")?;
                cite(&mut text, install.line)?;
                text.literal(" pins `")?;
                push_version(&mut text, version)?;
                text.literal("`")?;
            }
            None => {
                text.literal("\n- the install at ")?;
                cite(&mut text, install.line)?;
                text.literal(
                    " is unpinned: a floating restore does not reproduce this revision (`",
                )?;
                text.push(&render_token(TokenKind::Value, &install.package)?)?;
                text.literal("`)")?;
            }
        }
    }
    let more = installs.len().saturating_sub(MAX_INSTALLS);
    if more > 0 {
        text.literal("\n- ")?;
        count(&mut text, more)?;
        text.literal(" further installs not listed")?;
    }
    if found.outcomes.is_empty() {
        text.literal("\n- no learner-visible outcome found in the lines read")?;
    } else {
        text.literal("\n- learner-visible outcome: ")?;
        for (n, line) in found.outcomes.iter().take(MAX_OUTCOMES).enumerate() {
            if n > 0 {
                text.literal(", ")?;
            }
            cite(&mut text, *line)?;
        }
    }
    text.literal("\nThese are the document's stated facts; choosing the example is left to you.")?;
    Some(text)
}

// ---------------------------------------------------------------------------------------------
// Resolution and delivery.

fn prepare(
    root: &Path,
    doc: &str,
    observed: &[Observation],
    audience: &[String],
    style: Style,
    budget: &ScanBudget<'_>,
) -> Option<Option<VerifiedFact>> {
    let mut evidence = Evidence::open(
        root,
        budget.token(),
        ReadLimits {
            files: 1,
            file_bytes: MAX_FILE_BYTES,
            total_bytes: MAX_FILE_BYTES,
        },
    )
    .ok()?;
    let text = evidence.load(doc).ok()??;
    let spanned: Vec<Observation> = observed.iter().filter(|o| o.path == doc).cloned().collect();
    let numbers: Vec<u32> = generated::observed_lines(&text, &spanned)?
        .into_iter()
        .collect();
    let Scanned::Found(found) = scan(doc, &text, &numbers, audience, budget)? else {
        return Some(None);
    };
    let Some(fact) = render(&found, style) else {
        return Some(None);
    };
    let verified = evidence.verify_cited(root)?;
    Some(fact.finish(verified))
}

/// Whether this event may start: the switch, an open request and a ranged document read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_demo_checkpoints && requested && doc_of(returned).is_some()
}

/// The first returned range of a Markdown or text document.
fn doc_of(returned: &[Observation]) -> Option<&str> {
    returned
        .iter()
        .find(|o| {
            is_doc(&o.path)
                && super::evidence::valid_relative_path(&o.path)
                && o.first_line.is_some()
                && o.last_line.is_some()
                && !o.line_sha256.is_empty()
        })
        .map(|o| o.path.as_str())
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (slot_id, audience) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::DemoCheckpoints, root)?;
        let TaskPayload::DemoCheckpoints(audience) = slot.payload else {
            return None;
        };
        if audience.is_empty() || !admitted(cx.s, true, returned) {
            return None;
        }
        (slot.id, audience.clone())
    };
    let doc = doc_of(returned)?.to_owned();
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        deadline,
        std::time::Duration::from_millis(100),
    ) else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = job.deadline();
    let style = Style {
        wiki: cx.wording.wiki,
        prefix: cx.wording.prefix,
        max_bytes: cx.wording.max_bytes,
    };
    let (root_path, observed) = (Path::new(root).to_owned(), returned.to_vec());
    let Ok(Some(Some(fact))) = job
        .blocking(
            ScanLimits {
                matches: MAX_SPAN_LINES,
                bytes: MAX_FILE_BYTES as usize,
            },
            move |budget| prepare(&root_path, &doc, &observed, &audience, style, budget),
        )
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"demo-checkpoints/2",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let id = format!("demo:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::DemoCheckpoints, root)
            .is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

#[cfg(test)]
mod tests;
