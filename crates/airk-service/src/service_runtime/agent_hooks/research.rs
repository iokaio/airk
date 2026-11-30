// SPDX-License-Identifier: Apache-2.0
//! Bearing N35 (decision A50). After an explicit request to synthesize or weigh research, use only
//! Markdown or text files returned in that request's turn, two to six of them. Each verified line
//! is scanned for experiment keys: a DOI, an arXiv ID, a run ID under a named run field, or a link
//! to a result artifact that exists in the worktree (read through the rooted evidence reader). A
//! source that is itself a result artifact holds its own path. Sources holding an identical key
//! count as one source for that experiment. Dates and population or condition tokens are compared
//! only within two lines of each citation. The fact never judges a claim, never quotes prose, and
//! delivers nothing when a key is partial, a bound is reached or any line is unverified.

#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated,
    render::{CitationStyle, FactText, LineAnchor, TokenKind, render_citation, render_token},
};
use airk_core::agent_assist::{
    hook::{Observation, line_sha256},
    secret_marker,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
};
use airk_core::identity::framed_digest;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use tokio::time::Instant;

/// Sources in one synthesis; more is over the bound.
const MAX_SOURCES: usize = 6;
/// Distinct linked result artifacts; more is over the bound.
const MAX_ARTIFACTS: usize = 16;
/// Returned lines considered in one source; more is over the bound.
const MAX_LINES: usize = 1_000;
/// A longer returned line is over the bound, so no key is cut short.
const MAX_LINE_BYTES: usize = 2_000;
/// Keys or marks found in one source; more is over the bound.
const MAX_KEYS: usize = 64;
const MAX_MARKS: usize = 200;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_TOTAL_BYTES: u64 = 1024 * 1024;
/// Lines, keys, marks and comparisons charged to one resolution.
const MAX_WORK: usize = 400_000;
const MAX_SHARED: usize = 8;
const MAX_SINGLE: usize = 6;
const MAX_DIFFS: usize = 12;
const MAX_CITES: usize = 6;
/// Lines on each side of a citation whose tokens belong to it.
const NEAR: u32 = 2;
const RUN_FIELDS: [&str; 4] = ["run_id", "benchmark_id", "experiment_id", "trial_id"];
const DATA_EXTENSIONS: [&str; 4] = ["csv", "tsv", "json", "jsonl"];
const REPORT_EXTENSIONS: [&str; 4] = ["md", "markdown", "txt", "html"];
const REPORT_WORDS: [&str; 7] = [
    "perf",
    "bench",
    "result",
    "report",
    "eval",
    "experiment",
    "measure",
];
const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
/// Counted population nouns, singular, with the label rendered for each.
const COUNTED: [&str; 11] = [
    "participant",
    "subject",
    "machine",
    "run",
    "sample",
    "user",
    "device",
    "host",
    "trial",
    "node",
    "server",
];
const PLATFORMS: [&str; 14] = [
    "windows", "linux", "macos", "ubuntu", "debian", "fedora", "android", "ios", "freebsd",
    "wsl", "docker", "kubernetes", ".net", "dotnet",
];

fn safe_path(path: &str) -> bool {
    path.len() <= 512
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && !secret_marker(path)
}

fn source_file(path: &str) -> bool {
    safe_path(path)
        && [".md", ".markdown", ".txt"]
            .iter()
            .any(|ext| path.to_ascii_lowercase().ends_with(ext))
}

fn eligible(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_research_sources && returned.iter().any(|item| source_file(&item.path))
}

fn artifact_like(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    DATA_EXTENSIONS.contains(&extension)
        || (REPORT_EXTENSIONS.contains(&extension) && REPORT_WORDS.iter().any(|w| stem.contains(w)))
}

/// An experiment key. File keys keep the linked section, so two runs in one report stay apart.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Doi(String),
    Arxiv(String),
    Run(&'static str, String),
    File(String, Option<String>),
}

/// A date or population token: its fixed label and its words.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Mark {
    label: &'static str,
    words: Vec<String>,
}

#[derive(Default)]
struct Source {
    path: String,
    /// Keys by the line citing them; `None` for a source that is itself the artifact.
    keys: BTreeMap<Key, BTreeSet<Option<u32>>>,
    marks: Vec<(u32, Mark)>,
}

/// A candidate link to a result artifact, before it is confirmed through the rooted reader.
struct Link {
    line: u32,
    path: String,
    anchor: Option<String>,
}

fn normalized(base: &str, target: &str) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    let joined = parts.join("/");
    safe_path(&joined).then_some(joined)
}

fn anchor_ok(anchor: &str) -> bool {
    (1..=64).contains(&anchor.len())
        && anchor
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn boundary(before: Option<char>) -> bool {
    !before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '.')
}

/// A DOI (`10.NNNN/suffix`), lowercased. A suffix with characters outside the narrow set is a
/// partial key: the whole fact is refused.
fn dois(line: &str, out: &mut Vec<Key>) -> Option<()> {
    let mut from = 0;
    while let Some(at) = line[from..].find("10.").map(|at| at + from) {
        from = at + 3;
        if !boundary(line[..at].chars().next_back()) {
            continue;
        }
        let rest = &line[at + 3..];
        let registrant = rest.bytes().take_while(u8::is_ascii_digit).count();
        if !(4..=9).contains(&registrant) || !rest[registrant..].starts_with('/') {
            continue;
        }
        let tail = &rest[registrant + 1..];
        let end = tail
            .find(|c: char| c.is_whitespace() || ")]>\"'`".contains(c))
            .unwrap_or(tail.len());
        let suffix = tail[..end].trim_end_matches(['.', ',', ';', ':']);
        if suffix.is_empty() {
            continue;
        }
        if suffix.len() > 120
            || !suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
        {
            return None;
        }
        out.push(Key::Doi(
            format!("10.{}/{suffix}", &rest[..registrant]).to_ascii_lowercase(),
        ));
    }
    Some(())
}

/// A new-style arXiv identifier after `arXiv:` or an arxiv.org abstract or PDF path, without its
/// version.
fn arxiv(line: &str, out: &mut Vec<Key>) {
    let lower = line.to_ascii_lowercase();
    for marker in ["arxiv:", "arxiv.org/abs/", "arxiv.org/pdf/"] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(marker).map(|at| at + from + marker.len()) {
            from = at;
            let rest = &lower[at..];
            let head = rest.bytes().take_while(u8::is_ascii_digit).count();
            let Some(tail) = rest[head..].strip_prefix('.') else {
                continue;
            };
            let number = tail.bytes().take_while(u8::is_ascii_digit).count();
            let next = tail[number..].chars().next();
            if head == 4
                && (4..=5).contains(&number)
                && !next.is_some_and(|c| c.is_ascii_alphanumeric() && c != 'v')
            {
                out.push(Key::Arxiv(format!("{}.{}", &rest[..4], &tail[..number])));
            }
        }
    }
}

fn words(line: &str) -> Vec<&str> {
    line.split_whitespace()
        .map(|w| w.trim_matches(|c: char| ",;()[]*`\"'".contains(c)))
        .map(|w| w.trim_end_matches(['.', ':', '!', '?']))
        .filter(|w| !w.is_empty())
        .collect()
}

/// A run ID written as `run_id=VALUE` or `run_id: VALUE`, scoped by its field. A named field with
/// an unusable value is a partial key.
fn runs(line: &str, out: &mut Vec<Key>) -> Option<()> {
    let raw: Vec<&str> = line.split_whitespace().collect();
    for (at, token) in raw.iter().enumerate() {
        let token = token.trim_matches(|c: char| ",;()[]*`\"'".contains(c));
        let (field, value) = match token.split_once('=') {
            Some((field, value)) => (field, value.to_owned()),
            None => match token.strip_suffix(':') {
                Some(field) => (
                    field,
                    raw.get(at + 1)
                        .map(|v| {
                            v.trim_matches(|c: char| ",;()[]*`\"'".contains(c))
                                .trim_end_matches('.')
                                .to_owned()
                        })
                        .unwrap_or_default(),
                ),
                None => continue,
            },
        };
        let Some(field) = RUN_FIELDS
            .iter()
            .find(|f| f.eq_ignore_ascii_case(field))
            .copied()
        else {
            continue;
        };
        let value = value.trim_end_matches(['.', ',']);
        if !(3..=64).contains(&value.len())
            || !value.bytes().any(|b| b.is_ascii_digit())
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return None;
        }
        out.push(Key::Run(field, value.to_owned()));
    }
    Some(())
}

/// Markdown link targets and code spans that name a result artifact. A malformed section is a
/// partial key.
fn links(source: &str, number: u32, line: &str, out: &mut Vec<Link>) -> Option<()> {
    let mut from = 0;
    while let Some(at) = line[from..].find("](").map(|at| at + from + 2) {
        from = at;
        let Some(end) = line[at..].find(')') else {
            continue;
        };
        let target = line[at..at + end].trim();
        let target = target
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_matches(['<', '>']);
        if target.is_empty()
            || target.contains("://")
            || target.contains('\\')
            || target.starts_with(['#', '/'])
            || target.to_ascii_lowercase().starts_with("mailto:")
        {
            continue;
        }
        let (path, anchor) = match target.split_once('#') {
            Some((path, anchor)) => (path, Some(anchor)),
            None => (target, None),
        };
        if !artifact_like(path) {
            continue;
        }
        if anchor.is_some_and(|a| !anchor_ok(a)) {
            return None;
        }
        if let Some(path) = normalized(source, path) {
            out.push(Link {
                line: number,
                path,
                anchor: anchor.map(str::to_owned),
            });
        }
    }
    for (index, span) in line.split('`').enumerate() {
        if index % 2 == 1 && span.contains('/') && artifact_like(span) && safe_path(span) {
            out.push(Link {
                line: number,
                path: span.to_owned(),
                anchor: None,
            });
        }
    }
    Some(())
}

fn version(word: &str) -> bool {
    word.len() <= 24
        && word.bytes().any(|b| b.is_ascii_digit())
        && word.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && word.starts_with(|c: char| c.is_ascii_digit())
}

fn date(word: &str) -> bool {
    let b = word.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let number = |range: std::ops::Range<usize>| word[range].parse::<u32>().ok();
    match (number(0..4), number(5..7), number(8..10)) {
        (Some(year), Some(month), Some(day)) => {
            (1900..=2100).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day)
        }
        _ => false,
    }
}

fn mark(label: &'static str, words: &[&str]) -> Mark {
    Mark {
        label,
        words: words.iter().map(|w| (*w).to_owned()).collect(),
    }
}

/// Dates and population or condition tokens on one line.
fn marks(line: &str, out: &mut Vec<Mark>) {
    let words = words(line);
    for (at, word) in words.iter().enumerate() {
        let lower = word.to_ascii_lowercase();
        let next = words.get(at + 1).copied();
        if date(word) {
            out.push(mark("date", &[word]));
        } else if let Some(year) = next.filter(|_| {
            MONTHS
                .iter()
                .any(|m| *m == lower || (lower.len() == 3 && m.starts_with(&lower)))
        }) && year.len() == 4
            && year.parse::<u32>().is_ok_and(|y| (1900..=2100).contains(&y))
        {
            out.push(mark("date", &[word, year]));
        } else if let Some(count) = lower.strip_prefix("n=").filter(|n| version(n) && !n.contains('.')) {
            out.push(mark("sample size", &["N", count]));
        } else if lower == "n"
            && next == Some("=")
            && let Some(count) = words.get(at + 2).filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
        {
            out.push(mark("sample size", &["N", count]));
        } else if word.bytes().all(|b| b.is_ascii_digit() || b == b',')
            && word.starts_with(|c: char| c.is_ascii_digit())
            && let Some(noun) = next.map(str::to_ascii_lowercase).and_then(|noun| {
                COUNTED
                    .iter()
                    .find(|c| noun == **c || noun.strip_suffix('s') == Some(**c))
                    .copied()
            })
        {
            out.push(mark(noun, &[word]));
        } else if lower == "on"
            && let Some(platform) = next.filter(|p| PLATFORMS.contains(&p.to_ascii_lowercase().as_str()))
        {
            match words.get(at + 2).filter(|v| version(v)) {
                Some(v) => out.push(mark("platform", &[platform, v])),
                None => out.push(mark("platform", &[platform])),
            }
        } else if lower == "with"
            && let (Some(name), Some(v)) = (next, words.get(at + 2))
            && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '.')
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
            && version(v)
        {
            out.push(mark("version", &[name, v]));
        }
    }
}

/// Verified returned lines, by file.
type Observed = BTreeMap<String, BTreeMap<u32, String>>;

fn gather(
    evidence: &mut Evidence<'_>,
    observed: &Observed,
    budget: &ScanBudget<'_>,
) -> Option<Vec<Source>> {
    let paths: Vec<&String> = observed.keys().filter(|p| source_file(p)).collect();
    if !(2..=MAX_SOURCES).contains(&paths.len()) {
        return None;
    }
    let mut sources = Vec::new();
    let mut candidates = Vec::new();
    for path in budget.iter(paths) {
        let path = path.ok()?;
        let lines = &observed[path];
        if lines.len() > MAX_LINES {
            return None;
        }
        let text = evidence.load(path).ok()??;
        budget.charge_bytes(text.len()).ok()?;
        let all: Vec<&str> = text.split('\n').collect();
        let mut source = Source {
            path: path.clone(),
            ..Source::default()
        };
        if artifact_like(path) {
            source
                .keys
                .entry(Key::File(path.clone(), None))
                .or_default()
                .insert(None);
        }
        let mut found = 0;
        for item in budget.iter(lines) {
            let (&number, digest) = item.ok()?;
            let line = *all.get((number as usize).checked_sub(1)?)?;
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line_sha256(line) != *digest || line.len() > MAX_LINE_BYTES {
                return None;
            }
            let mut keys = Vec::new();
            dois(line, &mut keys)?;
            arxiv(line, &mut keys);
            runs(line, &mut keys)?;
            let mut found_links = Vec::new();
            links(path, number, line, &mut found_links)?;
            let mut line_marks = Vec::new();
            marks(line, &mut line_marks);
            budget
                .charge_matches(keys.len() + found_links.len() + line_marks.len())
                .ok()?;
            found += keys.len() + found_links.len();
            if found > MAX_KEYS {
                return None;
            }
            for key in keys {
                source.keys.entry(key).or_default().insert(Some(number));
            }
            source
                .marks
                .extend(line_marks.into_iter().map(|m| (number, m)));
            if source.marks.len() > MAX_MARKS {
                return None;
            }
            candidates.extend(found_links.into_iter().map(|link| (sources.len(), link)));
        }
        sources.push(source);
    }
    // Confirm each linked artifact through the rooted reader; a missing file is no key.
    let mut present: BTreeMap<String, bool> = BTreeMap::new();
    for (index, link) in candidates {
        let exists = match present.get(&link.path) {
            Some(exists) => *exists,
            None => {
                if present.len() >= MAX_ARTIFACTS {
                    return None;
                }
                // Any read failure, including a bound, refuses the whole fact.
                let exists = evidence.load(&link.path).ok()?.is_some();
                present.insert(link.path.clone(), exists);
                exists
            }
        };
        if exists {
            sources[index]
                .keys
                .entry(Key::File(link.path, link.anchor))
                .or_default()
                .insert(Some(link.line));
        }
    }
    Some(sources)
}

struct Writer {
    text: FactText,
    wiki: bool,
}

impl Writer {
    fn literal(&mut self, text: &'static str) -> Option<()> {
        self.text.literal(text)
    }

    fn value(&mut self, value: &str) -> Option<()> {
        self.text.push(&render_token(TokenKind::Value, value)?)
    }

    fn cite(&mut self, path: &str, line: Option<u32>) -> Option<()> {
        let style = if self.wiki {
            CitationStyle::Wiki
        } else {
            CitationStyle::Code
        };
        self.text.push(&render_citation(
            path,
            line.map(|first| LineAnchor {
                first: u64::from(first),
                through: None,
                outside: false,
            }),
            style,
        )?)
    }

    fn key(&mut self, key: &Key) -> Option<()> {
        match key {
            Key::Doi(doi) => {
                self.literal("DOI ")?;
                self.value(doi)
            }
            Key::Arxiv(id) => {
                self.literal("arXiv ")?;
                self.value(id)
            }
            Key::Run(field, value) => {
                self.text
                    .push(&render_token(TokenKind::Identifier, field)?)?;
                self.literal("=")?;
                self.value(value)
            }
            Key::File(path, anchor) => {
                self.cite(path, None)?;
                if let Some(anchor) = anchor {
                    self.literal(" section ")?;
                    self.value(anchor)?;
                }
                Some(())
            }
        }
    }

    fn mark(&mut self, mark: &Mark) -> Option<()> {
        self.literal(match mark.label {
            "date" => "date ",
            "sample size" => "sample size ",
            "platform" => "platform ",
            "version" => "version ",
            _ => "count of ",
        })?;
        if let Some(noun) = COUNTED.iter().find(|c| **c == mark.label) {
            self.literal(noun)?;
            self.literal(" ")?;
        }
        for (index, word) in mark.words.iter().enumerate() {
            if index > 0 {
                self.literal(" ")?;
            }
            self.value(word)?;
        }
        Some(())
    }
}

/// The marks within `NEAR` lines of any of the source's citing lines.
fn near<'s>(source: &'s Source, lines: &BTreeSet<Option<u32>>) -> Vec<&'s (u32, Mark)> {
    source
        .marks
        .iter()
        .filter(|(at, _)| {
            lines
                .iter()
                .flatten()
                .any(|line| at.abs_diff(*line) <= NEAR)
        })
        .collect()
}

fn render(sources: &[Source], budget: &ScanBudget<'_>, limit: usize, wiki: bool) -> Option<FactText> {
    let mut holders: BTreeMap<&Key, Vec<usize>> = BTreeMap::new();
    for (index, source) in sources.iter().enumerate() {
        for key in source.keys.keys() {
            holders.entry(key).or_default().push(index);
        }
    }
    budget.charge_matches(holders.len()).ok()?;
    let shared: Vec<(&Key, &Vec<usize>)> = holders
        .iter()
        .filter(|(_, held)| held.len() >= 2)
        .map(|(key, held)| (*key, held))
        .collect();
    if shared.is_empty() {
        return None;
    }
    let mut w = Writer {
        text: FactText::new(limit),
        wiki,
    };
    w.literal("Research sources (reads in this request's turn)\n")?;
    for (key, held) in shared.iter().take(MAX_SHARED) {
        w.value(&held.len().to_string())?;
        w.literal(" sources cite the same experiment ")?;
        w.key(key)?;
        w.literal(": count as one.\n  Cited at ")?;
        let mut first = true;
        let mut itself = None;
        let mut shown = 0;
        let mut total = 0;
        for index in held.iter() {
            for line in &sources[*index].keys[*key] {
                match line {
                    None => itself = Some(&sources[*index].path),
                    Some(line) => {
                        total += 1;
                        if shown < MAX_CITES {
                            if !first {
                                w.literal(", ")?;
                            }
                            w.cite(&sources[*index].path, Some(*line))?;
                            first = false;
                            shown += 1;
                        }
                    }
                }
            }
        }
        if total > shown {
            w.literal(" and ")?;
            w.value(&(total - shown).to_string())?;
            w.literal(" more")?;
        }
        if first {
            w.literal("no line")?;
        }
        if let Some(path) = itself {
            w.literal("; ")?;
            w.cite(path, None)?;
            w.literal(" is the result artifact itself")?;
        }
        w.literal(".\n")?;
    }
    if shared.len() > MAX_SHARED {
        w.value(&(shared.len() - MAX_SHARED).to_string())?;
        w.literal(" further shared experiment keys are not listed.\n")?;
    }
    let single: Vec<(&Key, usize)> = holders
        .iter()
        .filter(|(_, held)| held.len() == 1)
        .map(|(key, held)| (*key, held[0]))
        .collect();
    if !single.is_empty() {
        w.literal("Keys cited by one source only: ")?;
        for (index, (key, source)) in single.iter().take(MAX_SINGLE).enumerate() {
            if index > 0 {
                w.literal("; ")?;
            }
            w.key(key)?;
            w.literal(" at ")?;
            let line = sources[*source].keys[*key].iter().flatten().next().copied();
            w.cite(&sources[*source].path, line)?;
        }
        if single.len() > MAX_SINGLE {
            w.literal(" and ")?;
            w.value(&(single.len() - MAX_SINGLE).to_string())?;
            w.literal(" more")?;
        }
        w.literal(".\n")?;
    }
    // Tokens of one label near two sources' citations of one experiment that do not match.
    let mut diffs = 0;
    for (key, held) in &shared {
        for (at, left) in held.iter().enumerate() {
            for right in &held[at + 1..] {
                let (a, b) = (&sources[*left], &sources[*right]);
                let near_a = near(a, &a.keys[*key]);
                let near_b = near(b, &b.keys[*key]);
                budget.charge_matches(near_a.len() * near_b.len() + 1).ok()?;
                let labels: BTreeSet<&str> = near_a.iter().map(|(_, m)| m.label).collect();
                for label in labels {
                    let side = |marks: &[&'_ (u32, Mark)]| -> BTreeSet<Vec<String>> {
                        marks
                            .iter()
                            .filter(|(_, m)| m.label == label)
                            .map(|(_, m)| m.words.clone())
                            .collect()
                    };
                    let (values_a, values_b) = (side(&near_a), side(&near_b));
                    if values_b.is_empty() || values_a == values_b {
                        continue;
                    }
                    diffs += 1;
                    if diffs > MAX_DIFFS {
                        continue;
                    }
                    if diffs == 1 {
                        w.literal("Near-citation tokens that differ between sources of one experiment:\n")?;
                    }
                    w.literal("  ")?;
                    w.key(key)?;
                    w.literal(": ")?;
                    let shown_a = near_a.iter().find(|(_, m)| m.label == label)?;
                    let shown_b = near_b.iter().find(|(_, m)| m.label == label)?;
                    w.mark(&shown_a.1)?;
                    w.literal(" at ")?;
                    w.cite(&a.path, Some(shown_a.0))?;
                    w.literal(" versus ")?;
                    w.mark(&shown_b.1)?;
                    w.literal(" at ")?;
                    w.cite(&b.path, Some(shown_b.0))?;
                    w.literal(".\n")?;
                }
            }
        }
    }
    if diffs > MAX_DIFFS {
        w.value(&(diffs - MAX_DIFFS).to_string())?;
        w.literal(" further differing tokens are not listed.\n")?;
    }
    w.literal("Condition: sources are grouped only by an identical DOI, arXiv ID, scoped run ID or linked result artifact, so restatements without a shared key are not detected; tokens are compared only within two lines of each citation; no claim is judged.")?;
    Some(w.text)
}

fn read_limits() -> ReadLimits {
    ReadLimits {
        files: MAX_SOURCES + MAX_ARTIFACTS,
        file_bytes: MAX_FILE_BYTES,
        total_bytes: MAX_TOTAL_BYTES,
    }
}

pub(super) async fn after_read(
    cx: &Context<'_>,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    if !eligible(cx.s, returned) {
        return None;
    }
    let ticket = cx.ticket.as_ref()?;
    let (observed, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks.sessions.task_slot(cx.key, TaskKind::Research, root)?;
        if !matches!(slot.payload, TaskPayload::Research) {
            return None;
        }
        // A source whose returned lines changed within the request's turn is not one reading.
        if hooks
            .sessions
            .observation_changed_since(cx.key, root, slot.turn, source_file)
        {
            return None;
        }
        let observed = hooks.sessions.observations_since(
            cx.key,
            root,
            slot.turn,
            source_file,
            MAX_SOURCES + 1,
            MAX_LINES + 1,
        )?;
        (observed, slot.id)
    };
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return nothing();
    };
    let cutoff = job.deadline();
    let (root_path, wording) = (Path::new(root).to_owned(), cx.wording);
    let Ok(Some(fact)) = job
        .blocking(
            ScanLimits {
                matches: MAX_WORK,
                bytes: MAX_TOTAL_BYTES as usize,
            },
            move |budget| {
                let mut evidence =
                    Evidence::open(&root_path, budget.token(), read_limits()).ok()?;
                let sources = gather(&mut evidence, &observed, budget)?;
                let text = render(&sources, budget, wording.max_bytes, wording.wiki)?;
                text.finish(evidence.verify_cited(&root_path)?)
            },
        )
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"research-sources/2",
        &[
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let reply = admit_after_read(
        cx,
        &format!("research:{digest}"),
        fact,
        cutoff,
        |sessions| {
            sessions
                .task_slot(cx.key, TaskKind::Research, root)
                .is_some_and(|slot| slot.id == slot_id)
        },
    );
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}
