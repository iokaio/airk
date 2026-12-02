// SPDX-License-Identifier: Apache-2.0
//! N6, decision A28: which decisions a design proposal rests on, and what each one's status is.
//!
//! Resolve decisions named on observed proposal lines. Only owned headings and explicit status
//! markers can establish a decision. Uncertain markup, incomplete replies, and exhausted budgets
//! fail open. Delivery holds guarded labels and citations without implementation claims.

use super::budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits};
use super::claims::{MAX_DOC_BYTES, is_prose, safe_path};
use super::definitions::{Status, block_text, has_term, heading, word_byte};
use super::evidence::{Evidence, ReadLimits};
use super::render::{
    CitationStyle, FactText, Guarded, LineAnchor, TokenKind, VerifiedFact, render_citation,
    render_token,
};
use super::{Context, HookReason, HookReply, admit_after_read, generated, read_within, tool_reply};
use airk_core::agent_assist::session::TaskKind;
use airk_core::agent_assist::{
    hook::Observation,
    settings::AssistSettings,
    tools::{FIND_SCHEMA, FindKind, FindReply, Live, Outcome},
};
use airk_core::identity::framed_digest;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use tokio::time::Instant;

const MAX_DECISIONS: usize = 6;
const MAX_CANDIDATES: usize = 4;
const MAX_EXCEPTIONS: usize = 2;
const SEARCH_LIMIT: usize = 16;
const MAX_LINE_BYTES: usize = 4_096;
const SCAN_MATCHES: usize = 400_000;
const SCAN_BYTES: usize = 8 * MAX_DOC_BYTES as usize;
// The proposal discovery reads one file. The second job leaves room to verify every input.
const DISCOVERY_LIMITS: ScanLimits = ScanLimits {
    matches: 32_768,
    bytes: MAX_DOC_BYTES as usize,
};
const RESOLUTION_LIMITS: ScanLimits = ScanLimits {
    matches: SCAN_MATCHES - DISCOVERY_LIMITS.matches,
    bytes: (SCAN_BYTES - DISCOVERY_LIMITS.bytes) / 2,
};
const DISCOVERY_READS: ReadLimits = ReadLimits {
    files: 1,
    file_bytes: MAX_DOC_BYTES,
    total_bytes: MAX_DOC_BYTES,
};
const RESOLUTION_READS: ReadLimits = ReadLimits {
    files: 39,
    file_bytes: MAX_DOC_BYTES,
    total_bytes: RESOLUTION_LIMITS.bytes as u64,
};

const SECRET_MARKERS: [&str; 10] = [
    "secret",
    "passw",
    "token",
    "credential",
    "apikey",
    "api_key",
    "private_key",
    "bearer",
    "sk-",
    "akia",
];

/// The decision identifiers in a line, as `(byte offset, canonical form)`: `ADR 0028` or
/// `Decision A14`, never a longer word or number.
fn cites(line: &str) -> Vec<(usize, String)> {
    let lower = line.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut found = Vec::new();
    for (word, adr) in [("adr", true), ("decision", false)] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(word) {
            let (start, end) = (from + at, from + at + word.len());
            from = end;
            if (start > 0 && word_byte(bytes[start - 1]))
                || !matches!(bytes.get(end), Some(b' ' | b'-'))
            {
                continue;
            }
            let mut at = end + 1;
            let mut letter = String::new();
            if !adr
                && bytes.get(at).is_some_and(u8::is_ascii_lowercase)
                && bytes.get(at + 1).is_some_and(u8::is_ascii_digit)
            {
                letter.push(bytes[at].to_ascii_uppercase() as char);
                at += 1;
            }
            let digits = bytes[at..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            let sized = if adr {
                (2..=5).contains(&digits)
            } else {
                (1..=3).contains(&digits)
            };
            if !sized || bytes.get(at + digits).is_some_and(|b| word_byte(*b)) {
                continue;
            }
            let number = &lower[at..at + digits];
            found.push((
                start,
                if adr {
                    format!("ADR {number}")
                } else {
                    format!("Decision {letter}{number}")
                },
            ));
        }
    }
    found.sort();
    found
}

/// Relative Markdown link targets of a line that name a decision file, with any fragment.
fn links(line: &str, dir: &str) -> Vec<(String, Option<String>)> {
    let mut found: Vec<(String, Option<String>)> = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        rest = &rest[at + 2..];
        let Some(end) = rest.find(')') else { break };
        let (target, fragment) = match rest[..end].split_once('#') {
            Some((target, fragment)) => (target, Some(fragment.to_ascii_lowercase())),
            None => (&rest[..end], None),
        };
        if target.is_empty()
            || target.contains("://")
            || target.starts_with(['/', '#'])
            || !is_prose(target)
        {
            continue;
        }
        let mut parts: Vec<&str> = if dir.is_empty() {
            Vec::new()
        } else {
            dir.split('/').collect()
        };
        for part in target.split('/') {
            match part {
                "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        parts.clear();
                        break;
                    }
                }
                other => parts.push(other),
            }
        }
        let path = parts.join("/");
        let decision_file = path
            .to_ascii_lowercase()
            .split(['/', '-', '_', '.'])
            .any(|word| matches!(word, "adr" | "adrs" | "decision" | "decisions" | "rfc"));
        let link = (path, fragment.filter(|f| !f.is_empty()));
        if decision_file && safe_path(&link.0) && !found.contains(&link) {
            found.push(link);
        }
    }
    found
}

pub(super) fn secret(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    SECRET_MARKERS.iter().any(|marker| lower.contains(marker))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exception {
    Proposed,
    Granted,
}

fn exception_kind(line: &str) -> Option<Exception> {
    let (kind, body) = if let Some(body) = line.strip_prefix("accepted exception: ") {
        (Exception::Granted, body)
    } else {
        (
            Exception::Proposed,
            line.strip_prefix("proposed exception: ")?,
        )
    };
    let uncertain = [
        "awaiting",
        "pending",
        "denied",
        "declined",
        "rejected",
        "unapproved",
        "provisional",
        "tbd",
        "todo",
        "if",
        "whether",
        "may",
        "might",
        "could",
        "would",
        "unless",
        "except",
        "no",
        "not",
        "never",
    ];
    (!body.trim().is_empty()
        && !body.contains('?')
        && !uncertain.iter().any(|word| has_term(body, word)))
    .then_some(kind)
}

/// A heading title as a link fragment: lowercase words joined by hyphens.
fn slug(title: &str) -> String {
    title
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// A small Markdown subset. Fence contents are ignored. Uncertain containers are refused.
fn visible_lines<'a>(text: &'a str, budget: &ScanBudget<'_>) -> Option<Vec<Option<&'a str>>> {
    let mut visible = Vec::new();
    let mut fenced: Option<(u8, usize)> = None;
    let mut opening = true;
    for item in budget.iter(text.lines()) {
        let raw = item.ok()?;
        if raw.len() > MAX_LINE_BYTES {
            return None;
        }
        let line = raw.trim_start_matches('\u{feff}').trim();
        let fence = line
            .as_bytes()
            .first()
            .copied()
            .filter(|b| matches!(b, b'`' | b'~'))
            .and_then(|mark| {
                let len = line.bytes().take_while(|b| *b == mark).count();
                (len >= 3).then_some((mark, len))
            });
        if let Some((mark, len)) = fenced {
            if raw.len() - raw.trim_start_matches(' ').len() <= 3
                && !raw.trim_start_matches(' ').starts_with('\t')
                && fence.is_some_and(|(m, n)| m == mark && n >= len && line[n..].is_empty())
            {
                fenced = None;
            }
            visible.push(None);
            continue;
        }
        if line.is_empty() {
            visible.push(None);
            continue;
        }
        // Trimming more than three leading spaces would interpret indented code as prose.
        if (opening && line == "+++")
            || line.bytes().all(|b| b == b'=')
            || line.bytes().all(|b| b == b'-')
            || raw.len() - raw.trim_start().len() >= 4
            || raw.trim_start_matches(' ').starts_with('\t')
            || line.contains(['<', '>'])
        {
            return None;
        }
        opening = false;
        if let Some((mark, len)) = fence {
            if mark == b'`' && line[len..].contains('`') {
                return None;
            }
            fenced = Some((mark, len));
            visible.push(None);
        } else {
            visible.push(Some(line));
        }
    }
    fenced.is_none().then_some(visible)
}

/// A deliberately closed status grammar. The outer option distinguishes refusal from no marker.
fn status_marker(line: &str) -> Option<Option<(Status, Option<String>)>> {
    let lower = line.to_ascii_lowercase();
    let marked = lower.strip_prefix("status:");
    let text = marked.unwrap_or(&lower).trim();
    let text = text.strip_suffix('.').unwrap_or(text);
    let possible_marker = block_text(&lower).trim_start_matches(['*', '_', '`']);
    let status = match text {
        "accepted" => Status::Accepted,
        "proposed" => Status::Proposed,
        "deprecated" => Status::Deprecated,
        "draft" => Status::Draft,
        "superseded" => Status::Superseded,
        rest if rest.starts_with("superseded by ") => {
            let target = rest.strip_prefix("superseded by ")?;
            let ids = cites(target);
            let [(0, id)] = ids.as_slice() else {
                return None;
            };
            if !target.eq_ignore_ascii_case(id) {
                return None;
            }
            return Some(Some((Status::Superseded, Some(id.clone()))));
        }
        // A date, qualifier or question is not an exact marker. Never let a later
        // bare "Accepted" silently select a record with such a marker.
        _ if possible_marker.starts_with("status")
            || [
                "accepted",
                "decided",
                "superseded",
                "proposed",
                "draft",
                "deprecated",
            ]
            .iter()
            .any(|word| {
                possible_marker
                    .strip_prefix(word)
                    .is_some_and(|tail| !tail.as_bytes().first().is_some_and(|b| word_byte(*b)))
            }) =>
        {
            return None;
        }
        _ => return Some(None),
    };
    Some(Some((status, None)))
}

struct Heading {
    line: u32,
    slug: String,
    owner: Option<String>,
    open: Option<u32>,
}

struct Parsed {
    lines: Vec<Option<String>>,
    headings: Vec<Heading>,
}

impl Parsed {
    fn new(text: &str, budget: &ScanBudget<'_>) -> Option<Self> {
        let mut lines = Vec::new();
        let mut headings = Vec::new();
        let mut open: Option<(usize, u32)> = None;
        for item in budget.iter(visible_lines(text, budget)?.into_iter().enumerate()) {
            let (index, raw) = item.ok()?;
            lines.push(raw.map(str::to_owned));
            let Some((level, title)) = raw.and_then(heading) else {
                continue;
            };
            let line = index as u32 + 1;
            if open.is_some_and(|(prior, _)| prior >= level) {
                open = None;
            }
            if open.is_none() && title.to_ascii_lowercase().contains("open question") {
                open = Some((level, line));
            }
            let references = cites(title);
            let owner = if let Some((0, id)) = references.first() {
                // Only an exact name or NAME: title owns the record. A heading of the
                // form "ADR 0002 supersedes ADR 0001" owns neither.
                let suffix = title.get(id.len()..)?;
                if references.len() != 1 || !(suffix.is_empty() || suffix.starts_with(':')) {
                    return None;
                }
                Some(id.clone())
            } else {
                None
            };
            headings.push(Heading {
                line,
                slug: slug(title),
                owner,
                open: open.map(|(_, line)| line),
            });
        }
        Some(Self { lines, headings })
    }
}

enum Label {
    Decision(String),
    File,
}

struct Row {
    label: Label,
    path: String,
    line: u32,
    status: Option<(u32, Status)>,
    superseded_by: Option<String>,
    open: Option<u32>,
    exceptions: Vec<(u32, Exception)>,
}

/// A decision can bind status and exceptions only from the direct body of its own heading.
fn row_of(
    parsed: &Parsed,
    path: &str,
    label: Label,
    section: usize,
    budget: &ScanBudget<'_>,
) -> Option<Row> {
    let head = &parsed.headings[section];
    let start = head.line as usize;
    let end = parsed
        .headings
        .get(section + 1)
        .map_or(parsed.lines.len(), |next| next.line as usize - 1);
    let mut row = Row {
        label,
        path: path.to_owned(),
        line: head.line,
        status: None,
        superseded_by: None,
        open: head.open,
        exceptions: Vec::new(),
    };
    for item in budget.iter(parsed.lines[start..end].iter().enumerate()) {
        let (offset, candidate) = item.ok()?;
        let Some(line) = candidate.as_deref() else {
            continue;
        };
        let number = (start + offset + 1) as u32;
        let lower = line.to_ascii_lowercase();
        if ["accepted exception:", "proposed exception:"]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
        {
            if row.exceptions.len() < MAX_EXCEPTIONS
                && let Some(kind) = exception_kind(&lower)
            {
                row.exceptions.push((number, kind));
            }
            continue;
        }
        if let Some((kind, successor)) = status_marker(line)? {
            // More than one marker is ambiguous, even if both spell the same status.
            if row.status.is_some() {
                return None;
            }
            row.status = Some((number, kind));
            row.superseded_by = successor;
        }
    }
    Some(row)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Link {
    path: String,
    fragment: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Cited {
    doc: String,
    ids: Vec<String>,
    links: Vec<Link>,
    /// Citations beyond the decision bound, which are not examined.
    more: bool,
}

/// The decision identifiers and decision-file links on the observed lines of the document.
fn extract(doc: &str, text: &str, seen: &BTreeSet<u32>, budget: &ScanBudget<'_>) -> Option<Cited> {
    let dir = doc.rsplit_once('/').map_or("", |(dir, _)| dir);
    let (mut ids, mut linked) = (Vec::<String>::new(), Vec::<Link>::new());
    let mut more = false;
    for item in budget.iter(visible_lines(text, budget)?.into_iter().enumerate()) {
        let (index, line) = item.ok()?;
        let Some(line) = line else { continue };
        if !seen.contains(&(index as u32 + 1)) {
            continue;
        }
        for (_, id) in cites(line) {
            if ids.contains(&id) {
                continue;
            }
            if ids.len() + linked.len() >= MAX_DECISIONS {
                more = true;
            } else {
                ids.push(id);
            }
        }
        for (path, fragment) in links(line, dir) {
            let link = Link { path, fragment };
            if linked.contains(&link) {
                continue;
            }
            if ids.len() + linked.len() >= MAX_DECISIONS {
                more = true;
            } else {
                linked.push(link);
            }
        }
    }
    (!ids.is_empty() || !linked.is_empty()).then_some(Cited {
        doc: doc.to_owned(),
        ids,
        links: linked,
        more,
    })
}

/// The proposal document, its text and the lines the agent observed of it.
fn proposal(
    files: &mut Evidence<'_>,
    budget: &ScanBudget<'_>,
    returned: &[Observation],
) -> Option<(String, String, BTreeSet<u32>)> {
    let doc = returned
        .iter()
        .find(|o| is_prose(&o.path) && safe_path(&o.path))?
        .path
        .clone();
    let observed: Vec<Observation> = returned.iter().filter(|o| o.path == doc).cloned().collect();
    let text = files.load(&doc).ok()??;
    budget.charge_bytes(text.len()).ok()?;
    let seen = generated::observed_lines(&text, &observed)?;
    Some((doc, text, seen))
}

fn cited(root: &Path, returned: &[Observation], budget: &ScanBudget<'_>) -> Option<Cited> {
    let mut files = Evidence::open(root, budget.token(), DISCOVERY_READS).ok()?;
    let (doc, text, seen) = proposal(&mut files, budget, returned)?;
    extract(&doc, &text, &seen, budget)
}

#[derive(Clone)]
struct Shared {
    root: PathBuf,
    style: CitationStyle,
    prefix: bool,
    limit: usize,
    returned: Vec<Observation>,
    cited: Cited,
    candidates: Vec<(String, Vec<String>)>,
}

/// Reads and parses each document once. A missing named candidate is incomplete evidence.
fn ensure(
    files: &mut Evidence<'_>,
    budget: &ScanBudget<'_>,
    docs: &mut BTreeMap<String, Parsed>,
    path: &str,
) -> Option<()> {
    if !docs.contains_key(path) {
        if !safe_path(path) || !is_prose(path) {
            return None;
        }
        let text = files.load(path).ok()??;
        budget.charge_bytes(text.len()).ok()?;
        docs.insert(path.to_owned(), Parsed::new(&text, budget)?);
    }
    Some(())
}

fn cite(path: &str, line: u32, style: CitationStyle) -> Option<Guarded<String>> {
    render_citation(
        path,
        Some(LineAnchor {
            first: u64::from(line),
            through: None,
            outside: false,
        }),
        style,
    )
}

/// A canonical decision identifier (`ADR 0028`, `Decision A14`): the fixed kind word, then its
/// number as a guarded value.
fn push_id(out: &mut FactText, id: &str) -> Option<()> {
    let (kind, number) = id.split_once(' ')?;
    out.literal(match kind {
        "ADR" => "ADR ",
        "Decision" => "Decision ",
        _ => return None,
    })?;
    out.push(&render_token(TokenKind::Value, number)?)
}

fn write_row(out: &mut FactText, row: &Row, style: CitationStyle) -> Option<()> {
    out.literal("\n- ")?;
    match &row.label {
        Label::Decision(id) => push_id(out, id)?,
        Label::File => out.push(&render_token(TokenKind::Path, &row.path)?)?,
    }
    out.literal(" ")?;
    out.push(&cite(&row.path, row.line, style)?)?;
    out.literal(": ")?;
    match row.status {
        Some((at, Status::Superseded)) => {
            out.literal("superseded")?;
            if let Some(by) = &row.superseded_by {
                out.literal(" by ")?;
                push_id(out, by)?;
            }
            out.literal(" (marker ")?;
            out.push(&cite(&row.path, at, style)?)?;
            out.literal("), so it cannot block")?;
        }
        Some((at, status)) => {
            out.literal(status.word())?;
            out.literal(" (marker ")?;
            out.push(&cite(&row.path, at, style)?)?;
            out.literal(")")?;
        }
        None => out.literal("no status marker")?,
    }
    if let Some(at) = row.open {
        out.literal("; inside open questions (")?;
        out.push(&cite(&row.path, at, style)?)?;
        out.literal(")")?;
    }
    if row.open.is_none() && row.status.is_some_and(|(_, status)| status.accepted()) {
        for (at, kind) in &row.exceptions {
            out.literal(match kind {
                Exception::Proposed => "\n  proposed exception at ",
                Exception::Granted => "\n  accepted exception at ",
            })?;
            out.push(&cite(&row.path, *at, style)?)?;
        }
    }
    Some(())
}

/// Resolves the cited decisions against the working folder. Every read goes through one evidence
/// set that is verified again before the fact is returned.
fn resolve(shared: &Shared, budget: &ScanBudget<'_>) -> Option<VerifiedFact> {
    let mut files = Evidence::open(&shared.root, budget.token(), RESOLUTION_READS).ok()?;
    let (doc_path, text, seen) = proposal(&mut files, budget, &shared.returned)?;
    if doc_path != shared.cited.doc || extract(&doc_path, &text, &seen, budget)? != shared.cited {
        return None;
    }
    let mut docs = BTreeMap::from([(doc_path.clone(), Parsed::new(&text, budget)?)]);
    let cited = &shared.cited;
    let mut rows = Vec::new();
    let mut unresolved = Vec::new();
    for id in &cited.ids {
        let mut paths: BTreeSet<&str> = shared
            .candidates
            .iter()
            .find(|(known, _)| known == id)
            .map(|(_, paths)| paths.iter().map(String::as_str).collect())
            .unwrap_or_default();
        paths.insert(&doc_path);
        let mut owner = None;
        let mut duplicate = false;
        for path in paths {
            ensure(&mut files, budget, &mut docs, path)?;
            for item in budget.iter(docs.get(path)?.headings.iter().enumerate()) {
                let (section, head) = item.ok()?;
                if head.owner.as_ref() == Some(id) && owner.replace((path, section)).is_some() {
                    duplicate = true;
                    break;
                }
            }
            if duplicate {
                break;
            }
        }
        if let Some((path, section)) = owner
            && !duplicate
        {
            rows.push(row_of(
                docs.get(path)?,
                path,
                Label::Decision(id.clone()),
                section,
                budget,
            )?);
        } else {
            unresolved.push((false, id.clone()));
        }
    }
    for link in &cited.links {
        ensure(&mut files, budget, &mut docs, &link.path)?;
        let parsed = docs.get(&link.path)?;
        let mut target = None;
        if let Some(fragment) = &link.fragment {
            for item in budget.iter(parsed.headings.iter().enumerate()) {
                let (index, head) = item.ok()?;
                if head.slug == *fragment && target.replace(index).is_some() {
                    target = None;
                    break;
                }
            }
        } else if parsed.headings.len() == 1 {
            target = Some(0);
        }
        if let Some(section) = target {
            rows.push(row_of(parsed, &link.path, Label::File, section, budget)?);
        } else {
            unresolved.push((true, link.path.clone()));
        }
    }
    if rows.iter().all(|row| row.status.is_none()) {
        return None;
    }
    let style = shared.style;
    let kept: Vec<&Row> = rows
        .iter()
        .filter(|row| write_row(&mut FactText::new(shared.limit), row, style).is_some())
        .collect();
    if kept.is_empty() {
        return None;
    }
    let mut out = FactText::new(shared.limit);
    out.literal("Decisions cited by the proposal")?;
    if shared.prefix {
        out.literal(" (AIRK, read from the working folder)")?;
    }
    out.literal(": ")?;
    out.push(&render_token(TokenKind::Value, &kept.len().to_string())?)?;
    out.literal(" resolved.")?;
    for row in &kept {
        write_row(&mut out, row, style)?;
    }
    // Unresolved links are guarded paths; unresolved identifiers keep their fixed kind word and a
    // guarded number. Names that fail their guard are left out, as before.
    let names: Vec<&(bool, String)> = unresolved
        .iter()
        .filter(|(path, name)| {
            if *path {
                render_token(TokenKind::Path, name).is_some()
            } else {
                push_id(&mut FactText::new(shared.limit), name).is_some()
            }
        })
        .collect();
    if !names.is_empty() {
        out.literal("\nNot resolved: ")?;
        for (index, (path, name)) in names.iter().enumerate() {
            if index > 0 {
                out.literal(", ")?;
            }
            if *path {
                out.push(&render_token(TokenKind::Path, name)?)?;
            } else {
                push_id(&mut out, name)?;
            }
        }
        out.literal(".")?;
    }
    if cited.more {
        out.literal("\nFurther citations were not examined (limit six).")?;
    }
    out.finish(files.verify_cited(&shared.root)?)
}

/// Refuse partial replies before extracting paths; a full page is not a completeness witness.
fn decision_candidates(reply: Value, id: &str) -> Option<Vec<String>> {
    let reply: FindReply = serde_json::from_value(reply).ok()?;
    let expected = if reply.results.is_empty() {
        Outcome::NothingFound
    } else {
        Outcome::Found
    };
    if reply.query != id
        || reply.kind != Some(FindKind::Text)
        || reply.outcome != expected
        || reply.total != reply.results.len()
        || reply.total >= SEARCH_LIMIT
        || reply.dropped != 0
        || !reply.changed.is_empty()
        || reply.limit_reached.is_some()
    {
        return None;
    }
    let mut paths = BTreeSet::new();
    for hit in reply.results {
        if !safe_path(&hit.path)
            || hit.kind != FindKind::Text
            || hit.line == 0
            || hit.live != Live::Current
        {
            return None;
        }
        if is_prose(&hit.path) && paths.insert(hit.path) && paths.len() > MAX_CANDIDATES {
            return None;
        }
    }
    Some(paths.into_iter().collect())
}

/// Whether this event may start a proposal review: the switch and a prose read. The open request
/// is the installed `ProposalCheck` slot.
fn admitted(settings: &AssistSettings, returned: &[Observation]) -> bool {
    settings.fact_proposal_decisions
        && returned
            .iter()
            .any(|o| is_prose(&o.path) && safe_path(&o.path))
}

/// One bounded index search. `None` means the window closed or the read failed.
pub(super) async fn find(
    cx: &Context<'_>,
    index: &str,
    query: &str,
    kind: &str,
    limit: usize,
    deadline: Instant,
) -> Option<Option<Value>> {
    if Instant::now() >= deadline {
        return None;
    }
    let mut arguments = Map::new();
    arguments.insert("query".into(), json!(query));
    arguments.insert("kind".into(), json!(kind));
    arguments.insert("limit".into(), json!(limit));
    if let Some(profile) = &cx.profile {
        arguments.insert("assist_profile".into(), json!(profile));
    }
    arguments.insert("assist_hook".into(), json!(false));
    let remaining = deadline.saturating_duration_since(Instant::now());
    let response = read_within(cx, index, "airk_find_code", arguments, remaining).await?;
    Some(tool_reply(&response, FIND_SCHEMA))
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let slot_id = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::ProposalCheck, root)?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) || !admitted(cx.s, returned) {
            return None;
        }
        slot.id
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Ok(mut job) = Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return nothing();
    };
    let cutoff = job.deadline();
    let root_path = Path::new(root).to_owned();
    let observed = returned.to_vec();
    let found = {
        let (root_path, observed) = (root_path.clone(), observed.clone());
        job.blocking(DISCOVERY_LIMITS, move |budget| {
            cited(&root_path, &observed, budget)
        })
        .await
    };
    let Ok(Some(cited)) = found else {
        return nothing();
    };
    // A search that fails or runs out of time is not the same as one that finds nothing.
    let mut candidates = Vec::new();
    for id in &cited.ids {
        let Ok(Some(Some(reply))) = job
            .search(Box::pin(find(cx, index, id, "text", SEARCH_LIMIT, cutoff)))
            .await
        else {
            return nothing();
        };
        let Some(paths) = decision_candidates(reply, id) else {
            return nothing();
        };
        candidates.push((id.clone(), paths));
    }
    let shared = Shared {
        root: root_path,
        style: if cx.wording.wiki {
            CitationStyle::Wiki
        } else {
            CitationStyle::Code
        },
        prefix: cx.wording.prefix,
        limit: cx.wording.max_bytes,
        returned: observed,
        cited,
        candidates,
    };
    let Ok(Some(prepared)) = job
        .blocking(RESOLUTION_LIMITS, move |budget| resolve(&shared, budget))
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"proposal-decisions/2",
        &[
            index.as_bytes(),
            prepared.root().as_os_str().as_encoded_bytes(),
            prepared.text().as_bytes(),
        ],
    );
    let fact = format!("proposals:{digest}");
    let reply = admit_after_read(cx, &fact, prepared, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::ProposalCheck, root)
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
