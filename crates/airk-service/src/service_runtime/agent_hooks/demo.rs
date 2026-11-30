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
    text::{FenceLanguage, OperandKind, TextFormat, structural_spans},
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
/// Charged steps for one structural read and the walks over its spans.
const MAX_SCAN_STEPS: usize = 1 << 18;
const MAX_PREREQUISITES: usize = 10;
const MAX_INSTALLS: usize = 12;
const MAX_OUTCOMES: usize = 8;
const MAX_TOKEN_CHARS: usize = 80;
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

fn contains_cue(words: &[&str], cue: &str) -> bool {
    let cue: Vec<&str> = cue.split(' ').collect();
    words
        .windows(cue.len())
        .any(|window| window == cue.as_slice())
}

/// The closed cues of one prose line and its closed-table conflicts with the audience.
fn prerequisite(line: u32, text: &str, listed: bool, audience: &[String]) -> Option<Prerequisite> {
    let lower = text.to_lowercase();
    let lower = lower.replace('\u{2019}', "'");
    let w = words(&lower);
    if w.iter().any(|word| NEGATIONS.contains(word)) {
        return None;
    }
    let mut cues: Vec<&'static str> = Vec::new();
    for (cue, label) in PREREQUISITE_CUES {
        if contains_cue(&w, cue) && !cues.contains(&label) {
            cues.push(label);
        }
    }
    if cues.is_empty() && !listed {
        return None;
    }
    let optional = w.contains(&"optional");
    let mandatory = !optional
        && ![". ", ", ", ";", " but ", " or ", " and "]
            .iter()
            .any(|separator| lower.contains(separator))
        && (cues.iter().any(|cue| {
            matches!(
                *cue,
                "requires" | "required" | "prerequisite" | "you need" | "needs"
            )
        }) || w.starts_with(&["windows", "only"])
            || w.starts_with(&["windows-only"])
            || w.starts_with(&["only", "on", "windows"]));
    let has = |code: &str| mandatory && audience.iter().any(|c| c == code);
    let mut conflicts = Vec::new();
    if has("no-cloud-account")
        && ACCOUNT_WORDS.iter().any(|word| w.contains(word))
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

/// The narrow supported version spelling uses one to three numeric components.
fn exact(version: &str) -> bool {
    let version = version.strip_prefix('v').unwrap_or(version);
    (1..=3).contains(&version.split('.').count())
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn sha256(version: &str) -> Option<&str> {
    let hex = version.strip_prefix("sha256:")?;
    (hex.len() == 64
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then_some(hex)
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

/// Extract positionals only when all options have a known arity.
fn positional<'a>(args: &[&'a str], valued: &[&str]) -> Option<Vec<&'a str>> {
    let mut found = Vec::new();
    let mut args = args.iter().copied();
    while let Some(arg) = args.next() {
        if !arg.starts_with('-') {
            found.push(arg);
            continue;
        }
        let (flag, inline) = arg
            .split_once('=')
            .map_or((arg, None), |(flag, value)| (flag, Some(value)));
        if !valued.contains(&flag) {
            return None;
        }
        let value = inline.or_else(|| args.next())?;
        if value.is_empty() || value.starts_with('-') {
            return None;
        }
    }
    Some(found)
}

/// The package installs of one command line, each with its exact pin if any.
fn installs(line: u32, command: &str) -> Option<Vec<Install>> {
    let command = command
        .trim()
        .trim_start_matches("$ ")
        .trim_start_matches("> ")
        .trim_start_matches("PS> ")
        .trim_start_matches("sudo ");
    if command.contains([';', '|', '&', '$', '\\', '(', ')']) {
        return None;
    }
    let parts: Vec<&str> = command
        .split_whitespace()
        .take_while(|p| !matches!(*p, "&&" | "||" | "|" | ";" | "#"))
        .collect();
    let pip_command = matches!(
        parts.first(),
        Some(&("pip" | "pip3" | "python" | "python3" | "py" | "uv"))
    );
    let image_command = matches!(parts.first(), Some(&("docker" | "podman")));
    let mut found = Vec::new();
    let mut push = |package: &str, version: Option<&str>| {
        if let Some(package) = token(package) {
            let version = match version {
                None | Some("latest") => None,
                Some(value) if value.contains(['*', '<', '>', '^', '~', ',']) => None,
                Some(value)
                    if (image_command && sha256(value).is_some())
                        || (exact(value) && (value.split('.').count() == 3 || pip_command)) =>
                {
                    let Some(value) = token(value) else { return };
                    Some(value)
                }
                Some(_) => return,
            };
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
            let args = match rest {
                ["package", args @ ..] => args,
                [project, "package", args @ ..] if project.ends_with(".csproj") => args,
                _ => return None,
            };
            let packages = positional(args, &["--version", "-v"])?;
            if let [package] = packages.as_slice() {
                push(package, flag_value(args, &["--version", "-v"]));
            }
        }
        ["dotnet", "tool", "install", rest @ ..] | ["cargo", "install", rest @ ..] => {
            let valued = ["--version", "--vers", "--tool-path", "--root"];
            let packages = positional(rest, &valued)?;
            if let [package] = packages.as_slice() {
                push(package, flag_value(rest, &["--version", "--vers"]));
            }
        }
        ["gem", "install", rest @ ..] => {
            let packages = positional(rest, &["-v", "--version"])?;
            if let [package] = packages.as_slice() {
                push(package, flag_value(rest, &["-v", "--version"]));
            }
        }
        ["npm", "install" | "i" | "add", rest @ ..]
        | ["yarn" | "pnpm", "add", rest @ ..]
        | ["cargo", "add", rest @ ..]
        | ["go", "get" | "install", rest @ ..] => {
            for spec in positional(rest, &["--registry", "--features", "-F"])? {
                // `name@version`, keeping a leading scope such as `@org/name`.
                let (scope, body) = spec.strip_prefix('@').map_or(("", spec), |b| ("@", b));
                match body.split_once('@') {
                    Some((name, version)) => push(
                        &format!("{scope}{name}"),
                        (parts[0] != "cargo").then_some(version),
                    ),
                    None => push(spec, None),
                }
            }
        }
        ["docker" | "podman", "pull", rest @ ..] => {
            let images = positional(rest, &["--platform"])?;
            if let [image] = images.as_slice() {
                if let Some((name, digest)) = image.split_once('@') {
                    sha256(digest)?;
                    push(name, Some(digest));
                } else if let Some((name, tag)) = image.rsplit_once(':')
                    && !tag.contains('/')
                {
                    push(name, None);
                } else {
                    push(image, None);
                }
            }
        }
        p if pip(p).is_some() => {
            let rest = &p[pip(p).unwrap_or(p.len())..];
            for spec in positional(rest, &["-r", "-c", "-e", "--index-url", "-i", "--target"])? {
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
    Some(found)
}

fn heading(line: &str) -> Option<String> {
    let line = line.trim_start();
    let rest = line.trim_start_matches('#');
    let markers = line.len() - rest.len();
    ((1..=6).contains(&markers) && rest.starts_with([' ', '\t']))
        .then(|| rest.trim().to_lowercase())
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
    let first = *numbers.first()?;
    let last = *numbers.last()?;
    if numbers.len() > MAX_SPAN_LINES {
        return Some(Scanned::Over);
    }
    if first == 0 || last.checked_sub(first)? as usize + 1 != numbers.len() {
        return None;
    }
    let mut found = Found {
        path: path.to_owned(),
        span: (first, last),
        audience: audience.to_vec(),
        prerequisites: Vec::new(),
        installs: Vec::new(),
        outcomes: Vec::new(),
    };
    if first_line_is_front_matter(text) {
        return None;
    }
    let layout = structural_spans(text.as_bytes(), TextFormat::Markdown, budget).ok()?;
    let base = text.as_ptr() as usize;
    let at_line_start = |span: &str| {
        let offset = span.as_ptr() as usize - base;
        offset == 0
            || text.as_bytes()[offset - 1] == b'\n'
            || (offset == '\u{feff}'.len_utf8() && text.starts_with('\u{feff}'))
    };
    let mut section = false;
    let mut previous = 0;
    for span in &layout.live {
        budget.charge_matches(1).ok()?;
        let number = u32::try_from(span.line).ok()?;
        if number > last {
            break;
        }
        // Prose is the first live span of a line that starts the line, as before.
        if number == previous || !at_line_start(span.text) {
            continue;
        }
        previous = number;
        if number < first {
            continue;
        }
        if span.text.len() > MAX_LINE_BYTES {
            return Some(Scanned::Over);
        }
        if heading_section(span.text, &mut section) {
            continue;
        }
        let prose = span
            .text
            .split(['"', '\u{201c}', '\u{201d}'])
            .next()?
            .to_lowercase();
        let w = words(&prose);
        if !w.iter().any(|word| NEGATIONS.contains(word))
            && OUTCOME_CUES.iter().any(|cue| contains_cue(&w, cue))
        {
            found.outcomes.push(number);
        }
        let listed = section
            && ["- ", "* ", "+ "]
                .iter()
                .any(|prefix| span.text.trim_start().starts_with(prefix));
        if let Some(item) = prerequisite(number, &prose, listed, audience) {
            found.prerequisites.push(item);
        }
        if found.prerequisites.len() > MAX_FINDINGS || found.outcomes.len() > MAX_FINDINGS {
            return Some(Scanned::Over);
        }
    }
    for operand in &layout.operands {
        budget.charge_matches(1).ok()?;
        let opener = u32::try_from(operand.line).ok()?;
        match operand.kind {
            OperandKind::Fence(FenceLanguage::Output) => {
                let opener = opener.checked_sub(1)?;
                if (first..=last).contains(&opener) {
                    found.outcomes.push(opener);
                }
            }
            OperandKind::Fence(_) => {
                for (offset, raw) in operand.text.split('\n').enumerate() {
                    budget.charge_matches(1).ok()?;
                    let number = opener.checked_add(u32::try_from(offset).ok()?)?;
                    if number > last {
                        break;
                    }
                    if number < first {
                        continue;
                    }
                    let raw = raw.trim_end_matches('\r');
                    if raw.len() > MAX_LINE_BYTES {
                        return Some(Scanned::Over);
                    }
                    found
                        .installs
                        .extend(installs(number, raw).unwrap_or_default());
                    if found.installs.len() > MAX_FINDINGS {
                        return Some(Scanned::Over);
                    }
                }
            }
            OperandKind::InlineCode => {
                let number = opener;
                if (first..=last).contains(&number)
                    && !operand.text.is_empty()
                    && !operand.text.contains('\n')
                {
                    found
                        .installs
                        .extend(installs(number, operand.text).unwrap_or_default());
                    if found.installs.len() > MAX_FINDINGS {
                        return Some(Scanned::Over);
                    }
                }
            }
            _ => {}
        }
    }
    found.outcomes.sort_unstable();
    if found.outcomes.len() > MAX_FINDINGS {
        return Some(Scanned::Over);
    }
    Some(Scanned::Found(found))
}

/// Records whether a heading opens a prerequisite section, and reports whether `line` was one.
fn heading_section(line: &str, section: &mut bool) -> bool {
    let Some(title) = heading(line) else {
        return false;
    };
    *section = PREREQUISITE_HEADINGS
        .iter()
        .any(|tag| title.trim_end_matches(['s', ':']) == *tag);
    true
}

/// A leading `---` or `+++` line opens front matter, which is not demo prose.
fn first_line_is_front_matter(text: &str) -> bool {
    let head = &text.as_bytes()[..text.len().min(MAX_LINE_BYTES)];
    let end = head.iter().position(|byte| *byte == b'\n').unwrap_or(head.len());
    str::from_utf8(&head[..end]).is_ok_and(|line| {
        matches!(
            line.trim_start_matches('\u{feff}').trim(),
            "---" | "+++"
        )
    })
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
    let guarded = render_token(TokenKind::Value, version)?;
    if let Some(hex) = sha256(version) {
        text.literal("sha256:")?;
        text.push(&render_token(TokenKind::Value, &hex[..12])?)?;
        text.literal("\u{2026}")
    } else {
        text.push(&guarded)
    }
}

/// Installs whose package name and version render as guarded values.
fn renderable(install: &Install) -> bool {
    render_token(TokenKind::Value, &install.package).is_some()
        && install
            .version
            .as_deref()
            .is_none_or(|value| render_token(TokenKind::Value, value).is_some())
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
        let more = found.outcomes.len().saturating_sub(MAX_OUTCOMES);
        if more > 0 {
            text.literal(", and ")?;
            count(&mut text, more)?;
            text.literal(" more")?;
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
                matches: MAX_SCAN_STEPS,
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
