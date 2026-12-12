// SPDX-License-Identifier: Apache-2.0
//! Bearing C5 (A34). Locate a byte-tagged decoder, old golden tests, and policy.
mod syntax;
#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, Wording, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated, open_call, open_reads,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
    text::{TextFormat, live_spans},
};
use airk_core::{
    SearchResponse,
    agent_assist::{
        hook::Observation,
        secret_marker,
        session::{TaskKind, TaskPayload},
        settings::AssistSettings,
    },
    identity::framed_digest,
    service::ControlResponse,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use syntax::{Arm, Label, Language, Source};
use tokio::time::Instant;

const SEARCH_LIMIT: usize = 32;
const MAX_ENTRY_QUERIES: usize = 4;
const MAX_FIXTURE_FILES: usize = 6;
const MAX_POLICY_FILES: usize = 6;
const MAX_CITATIONS: usize = 8;
const POLICY_CUES: [&str; 5] = [
    "byte-identical",
    "wire protocol break",
    "reads and writes",
    "compatible with",
    "older peers",
];

const READ_LIMITS: ReadLimits = ReadLimits {
    files: MAX_FIXTURE_FILES + MAX_POLICY_FILES + 2,
    file_bytes: 128 * 1024,
    total_bytes: 512 * 1024,
};
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 160_000,
    bytes: READ_LIMITS.total_bytes as usize + 8192,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Direction {
    Encode,
    Decode,
}

impl Direction {
    fn of(name: &str) -> Option<Self> {
        let word = name.to_ascii_lowercase();
        let opens = |prefix: &str| {
            word.strip_prefix(prefix).is_some_and(|suffix| {
                suffix.is_empty()
                    || suffix.starts_with('_')
                    || name.as_bytes()[prefix.len()].is_ascii_uppercase()
            })
        };
        if ["read", "receive", "decode", "deserialize"]
            .into_iter()
            .any(opens)
        {
            Some(Self::Decode)
        } else if ["write", "send", "encode", "serialize"]
            .into_iter()
            .any(opens)
        {
            Some(Self::Encode)
        } else {
            None
        }
    }
}

fn identifier(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn public_name(value: &str) -> bool {
    identifier(value)
        && value.len() <= 64
        && !secret_marker(value)
        && !value.split('_').any(|s| {
            ["token", "private", "key"]
                .iter()
                .any(|n| s.eq_ignore_ascii_case(n))
        })
        && value.bytes().filter(u8::is_ascii_digit).count() <= 6
}

fn public_path(path: &str) -> bool {
    path.len() <= 240
        && !secret_marker(path)
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-._ ".contains(&b))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn version(value: &str) -> bool {
    value.strip_prefix(['v', 'V']).is_some_and(|suffix| {
        (1..=4).contains(&suffix.len()) && suffix.bytes().all(|b| b.is_ascii_digit())
    })
}

fn content_hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn eligible(settings: &AssistSettings, observations: &[Observation]) -> bool {
    settings.fact_persisted_formats
        && observations
            .iter()
            .any(|item| public_path(&item.path) && Language::of(&item.path).is_some())
}

struct Candidate {
    path: String,
    lang: Language,
    source_hash: String,
    constants: Option<(String, String)>,
    line: u32,
    tag: String,
    code: u8,
    owner: Option<String>,
    module: String,
    format: String,
    decode: BTreeSet<String>,
    encode: BTreeSet<String>,
    queries: BTreeSet<String>,
}

fn select<'a>(
    arms: &[Arm<'a>],
    seen: &BTreeSet<u32>,
    names: &[String],
    budget: &ScanBudget<'_>,
) -> Option<Arm<'a>> {
    let named = |tag: &str| -> Option<bool> {
        for item in budget.iter(names) {
            let name = item.ok()?;
            if name
                .rsplit_once("::")
                .map_or(name.as_str(), |(_, last)| last)
                .rsplit('.')
                .next()
                .is_some_and(|piece| piece == tag)
            {
                return Some(true);
            }
        }
        Some(false)
    };
    let mut has_named = false;
    for item in budget.iter(arms) {
        if named(item.ok()?.tag.name)? {
            has_named = true;
            break;
        }
    }
    let mut selected: Option<Arm<'a>> = None;
    for item in budget.iter(arms) {
        let arm = *item.ok()?;
        if (!has_named || named(arm.tag.name)?)
            && seen.range(arm.line..=arm.end_line).next().is_some()
        {
            if let Some(other) = selected
                && (other.tag.name != arm.tag.name || other.tag.owner != arm.tag.owner)
            {
                return None;
            }
            selected.get_or_insert(arm);
        }
    }
    selected
}

fn code_value(
    source: &Source<'_>,
    label: Label<'_>,
    path: &str,
    files: &mut Evidence<'_>,
    budget: &ScanBudget<'_>,
) -> Option<(u8, Option<(String, String)>)> {
    if let Some(code) = syntax::byte(label.name) {
        return Some((code, None));
    }
    match source.constants(label, budget)?.as_slice() {
        [value] => return Some((*value, None)),
        [] => {}
        _ => return None,
    }
    // A C# byte-code class may occupy its own file alongside the codec.
    let owner = label.owner.filter(|name| public_name(name))?;
    let (folder, _) = path.rsplit_once('/').unwrap_or(("", path));
    let other = if folder.is_empty() {
        format!("{owner}.cs")
    } else {
        format!("{folder}/{owner}.cs")
    };
    if Language::of(path)? != Language::CSharp || !public_path(&other) || other == path {
        return None;
    }
    let constants = files.load(&other).ok()??;
    let projected = Language::CSharp.project(&constants, budget)?;
    let values = Source::parse(Language::CSharp, &projected, budget)?.constants(label, budget)?;
    let [value] = values.as_slice() else {
        return None;
    };
    Some((*value, Some((other, content_hash(&constants)))))
}

fn checked_entries(
    entries: BTreeSet<&str>,
    queries: &mut BTreeSet<String>,
    budget: &ScanBudget<'_>,
) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for item in budget.iter(entries) {
        let name = item.ok()?;
        if !public_name(name) || !queries.contains(name) && queries.len() == MAX_ENTRY_QUERIES {
            return None;
        }
        queries.insert(name.to_owned());
        names.insert(name.to_owned());
    }
    Some(names)
}

fn prepare(
    root: &Path,
    returned: &[Observation],
    names: &[String],
    budget: &ScanBudget<'_>,
) -> Option<Candidate> {
    let mut path = None;
    let mut observations = Vec::new();
    for item in budget.iter(returned) {
        let item = item.ok()?;
        if Language::of(&item.path).is_none() {
            continue;
        }
        if !public_path(&item.path) || path.is_some_and(|path| path != &item.path) {
            return None;
        }
        path = Some(&item.path);
        observations.push(item.clone());
    }
    let path = path?;
    let lang = Language::of(path)?;
    let mut files = Evidence::open(root, budget.token(), READ_LIMITS).ok()?;
    let text = files.load(path).ok()??;
    let seen = generated::observed_lines(&text, &observations)?;
    let projected = lang.project(&text, budget)?;
    let source = Source::parse(lang, &projected, budget)?;
    let arms = source.arms(budget)?;
    let selected = select(&arms, &seen, names, budget)?;
    let (mut decoder, mut encoder) = (None, None);
    for item in budget.iter(arms) {
        let arm = item.ok()?;
        if arm.tag.name != selected.tag.name
            || arm.tag.owner != selected.tag.owner
            || source.owner(arm) != source.owner(selected)
        {
            continue;
        }
        let slot = match arm.direction {
            Direction::Decode => &mut decoder,
            Direction::Encode => &mut encoder,
        };
        if slot.replace(arm).is_some() {
            return None;
        }
    }
    let decoder = decoder?;
    let (decode, versions) = source.entries(decoder, budget)?;
    let encode = if let Some(encoder) = encoder {
        source.entries(encoder, budget)?.0
    } else {
        BTreeSet::new()
    };
    let (code, constants) = code_value(&source, decoder.tag, path, &mut files, budget)?;
    let tag = decoder.tag.name;
    let format = match versions.len() {
        1 => versions.first()?.to_ascii_lowercase(),
        0 if public_name(tag) || syntax::byte(tag).is_some() => tag.to_owned(),
        _ => return None,
    };
    if !(public_name(tag) || syntax::byte(tag).is_some()) {
        return None;
    }
    let mut queries = BTreeSet::new();
    let decode = checked_entries(decode, &mut queries, budget)?;
    let encode = checked_entries(encode, &mut queries, budget)?;
    Some(Candidate {
        path: path.clone(),
        lang,
        source_hash: content_hash(&text),
        constants,
        line: decoder.line,
        tag: tag.to_owned(),
        code,
        owner: source.owner(decoder).map(str::to_owned),
        module: path.rsplit('/').next()?.rsplit_once('.')?.0.to_owned(),
        format,
        decode,
        encode,
        queries,
    })
}

#[derive(Eq, PartialEq)]
struct IndexedFile {
    path: String,
    hash: String,
}

fn search_reply(response: ControlResponse) -> Option<SearchResponse> {
    fn parse(value: &Value, remaining: usize) -> Option<SearchResponse> {
        if value.get("hits").is_some() && value.get("collection").is_some() {
            serde_json::from_value(value.clone()).ok()
        } else {
            let remaining = remaining.checked_sub(1)?;
            for key in ["data", "result", "response"] {
                if let Some(nested) = value.get(key)
                    && let Some(reply) = parse(nested, remaining)
                {
                    return Some(reply);
                }
            }
            None
        }
    }
    const MAX_WRAPPERS: usize = 3;
    let ControlResponse::ToolResult { result } = response else {
        return None;
    };
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if let Some(value) = result.get("structuredContent")
        && let Some(reply) = parse(value, MAX_WRAPPERS)
    {
        return Some(reply);
    }
    let text = result.pointer("/content/0/text")?.as_str()?;
    parse(&serde_json::from_str(text).ok()?, MAX_WRAPPERS)
}

/// The allowed files of one search reply, and whether they are all of them: false when
/// the index reported truncation or more allowed files matched than `limit`.
fn paths(
    reply: &SearchResponse,
    allowed: impl Fn(&str) -> bool,
    limit: usize,
    budget: &ScanBudget<'_>,
) -> Option<(Vec<IndexedFile>, bool)> {
    let mut complete = !reply.truncated
        && reply.hits.len() < SEARCH_LIMIT
        && reply
            .execution
            .as_ref()
            .is_none_or(|execution| !execution.incomplete);
    let mut out: Vec<IndexedFile> = Vec::new();
    for hit in budget.iter(&reply.hits) {
        let hit = hit.ok()?;
        let path = &hit.citation.path;
        if !allowed(path) || !public_path(path) {
            continue;
        }
        let hash = &hit.citation.content_hash;
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        if let Some(file) = out.iter().find(|file| file.path == *path) {
            if file.hash != *hash {
                return None;
            }
            continue;
        }
        if out.len() == limit {
            complete = false;
            break;
        }
        budget.charge_matches(1).ok()?;
        out.push(IndexedFile {
            path: path.clone(),
            hash: hash.clone(),
        });
    }
    Some((out, complete))
}

/// Whether each search returned every matching file within its cap.
#[derive(Clone, Copy)]
struct Coverage {
    fixtures: bool,
    policies: bool,
}

async fn search(
    cx: &Context<'_>,
    index: &str,
    query: &str,
    language: &str,
    deadline: Instant,
) -> Option<SearchResponse> {
    if Instant::now() >= deadline {
        return None;
    }
    // These searches identify files for rooted rereads. The default snippet cap sets
    // SearchResponse::truncated even when it omitted no hit, so request full chunks
    // while retaining the hard total text budget and the result-count limit.
    let arguments = json!({
        "query": query, "mode": "lexical", "language": language, "limit": SEARCH_LIMIT,
        "max_bytes": 12288, "full_chunks": true, "verification": "off"
    })
    .as_object()?
    .clone();
    let call = open_call(index, "airk_search", arguments);
    let context =
        airk_mcp::read_attempt::ReadAttemptContext::new(deadline.into_std(), Default::default());
    let _cancel = context.cancellation().clone().drop_guard();
    search_reply(
        generated::within(
            deadline,
            open_reads::response_with_context(cx.state, call, context),
        )
        .await?,
    )
}

/// Keep search futures out of the shared Windows dispatcher frame.
#[inline(never)]
fn search_evidence<'a>(
    cx: &'a Context<'_>,
    index: &'a str,
    candidate: &'a Candidate,
    cutoff: Instant,
) -> impl std::future::Future<Output = Option<(Vec<SearchResponse>, SearchResponse)>> + 'a {
    Box::pin(async move {
        let mut fixtures = Vec::with_capacity(candidate.queries.len());
        // Lexical search intersects words. Encode-only tests, for example, need
        // not mention the decoder at all. Search each selected entry by itself.
        for name in &candidate.queries {
            fixtures.push(search(cx, index, name, candidate.lang.index_name(), cutoff).await?);
        }
        // Retrieve the named format; rooted policy parsing checks the statements.
        let policies = search(cx, index, &candidate.format, "markdown", cutoff).await?;
        Some((fixtures, policies))
    })
}

fn fixture_paths(
    replies: &[SearchResponse],
    candidate: &Candidate,
    policies: &SearchResponse,
    budget: &ScanBudget<'_>,
) -> Option<(Vec<IndexedFile>, bool)> {
    let mut files: Vec<IndexedFile> = Vec::new();
    let mut complete = true;
    for reply in budget.iter(replies) {
        let reply = reply.ok()?;
        if reply.collection != policies.collection || reply.generation != policies.generation {
            return None;
        }
        let (paths, covered) = paths(
            reply,
            |path| path != candidate.path && fixture_path(path, candidate.lang),
            MAX_FIXTURE_FILES,
            budget,
        )?;
        complete &= covered;
        for file in budget.iter(paths) {
            let file = file.ok()?;
            if let Some(previous) = files.iter().find(|previous| previous.path == file.path) {
                if previous.hash != file.hash {
                    return None;
                }
            } else if files.len() == MAX_FIXTURE_FILES {
                complete = false;
            } else {
                files.push(file);
            }
        }
    }
    Some((files, complete))
}

fn fixture_path(path: &str, lang: Language) -> bool {
    if Language::of(path) != Some(lang) {
        return false;
    }
    let path = path.to_ascii_lowercase();
    let stem = path.rsplit('/').next().unwrap_or(&path);
    path.split('/')
        .any(|part| matches!(part, "test" | "tests" | "spec" | "specs"))
        || stem.starts_with("test_")
        || ["test.cs", "tests.cs", "_test.rs", "_tests.rs", "tests.rs"]
            .iter()
            .any(|suffix| stem.ends_with(suffix))
}

fn format_word(line: &str, format: &str, budget: &ScanBudget<'_>) -> Option<bool> {
    for item in budget.iter(line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))) {
        if item.ok()? == format {
            return Some(true);
        }
    }
    Some(false)
}

#[derive(Default)]
struct Policy {
    compatible: Vec<u32>,
    retired: Vec<u32>,
}

fn policy(text: &str, format: &str, budget: &ScanBudget<'_>) -> Option<Policy> {
    let format = format.to_ascii_lowercase();
    let mut policy = Policy::default();
    let mut headings: Vec<(usize, bool)> = Vec::new();
    let mut layout = Vec::new();
    for item in budget.iter(text.lines()) {
        let raw = item.ok()?;
        layout.push((raw.as_ptr().addr(), raw.len()));
    }
    let spans = live_spans(
        text.as_bytes(),
        1..=layout.len().max(1),
        TextFormat::Markdown,
        budget,
    )
    .ok()?;
    for item in budget.iter(spans) {
        let span = item.ok()?;
        // A partial live statement could carry counterevidence on either side of
        // an inline operand or an inert gap. The policy is indeterminate.
        let position = (span.text.as_ptr().addr(), span.text.len());
        if layout.get(span.line.checked_sub(1)?) != Some(&position) {
            return None;
        }
        let line = span.text.trim().to_ascii_lowercase();
        let level = line.bytes().take_while(|&b| b == b'#').count();
        if level > 0 && line.as_bytes().get(level) == Some(&b' ') {
            while headings
                .last()
                .is_some_and(|(previous, _)| *previous >= level)
            {
                budget.charge_matches(1).ok()?;
                headings.pop();
            }
            headings.push((level, format_word(&line, &format, budget)?));
        }
        let direct = format_word(&line, &format, budget)?;
        // Inherit a named format only for an explicit reference to "this format"
        // under its heading, never from an earlier paragraph.
        let contextual =
            line.contains("this format") && headings.last().is_some_and(|(_, selected)| *selected);
        let line_no = u32::try_from(span.line).ok()?;
        let words = line.replace('*', "");
        if direct && retirement_statement(&words, &format) {
            budget.charge_matches(1).ok()?;
            policy.retired.push(line_no);
        } else if (direct || contextual)
            && POLICY_CUES.iter().any(|cue| line.contains(cue))
            && ![
                "not compatible",
                "incompatible",
                "not byte-identical",
                "not support",
                "unsupported",
                "never reads",
                "no longer",
                "breaks compatibility",
            ]
            .iter()
            .any(|cue| line.contains(cue))
        {
            budget.charge_matches(1).ok()?;
            policy.compatible.push(line_no);
        }
        if policy.compatible.len() + policy.retired.len() > MAX_CITATIONS {
            return None;
        }
    }
    Some(policy)
}

/// Only unconditional, standalone statements can waive fixture evidence.
fn retirement_statement(line: &str, format: &str) -> bool {
    let line = line.trim();
    let line = line.strip_suffix('.').unwrap_or(line);
    let subject = format!("format {format}");
    if let Some(state) = line
        .strip_prefix(&subject)
        .and_then(|rest| rest.strip_prefix(" is "))
    {
        return matches!(state, "retired" | "no longer supported");
    }
    line == format!("support for {subject} was removed")
}

fn citation(path: &str, line: u32, style: CitationStyle) -> Option<super::render::Guarded<String>> {
    render_citation(
        path,
        Some(LineAnchor {
            first: u64::from(line),
            through: None,
            outside: true,
        }),
        style,
    )
}

#[cfg(test)]
fn finish(
    root: &Path,
    candidate: &Candidate,
    fixture_files: &[IndexedFile],
    policy_files: &[IndexedFile],
    wording: Wording,
    budget: &ScanBudget<'_>,
) -> Option<VerifiedFact> {
    let complete = Coverage {
        fixtures: true,
        policies: true,
    };
    finish_covered(
        root,
        candidate,
        fixture_files,
        policy_files,
        complete,
        wording,
        budget,
    )
}

fn finish_covered(
    root: &Path,
    candidate: &Candidate,
    fixture_files: &[IndexedFile],
    policy_files: &[IndexedFile],
    coverage: Coverage,
    wording: Wording,
    budget: &ScanBudget<'_>,
) -> Option<VerifiedFact> {
    // Every policy conclusion, compatible or retired, depends on having seen any
    // conflicting statement, so a cut policy search refuses the fact.
    if !coverage.policies
        || fixture_files.len() > MAX_FIXTURE_FILES
        || policy_files.len() > MAX_POLICY_FILES
    {
        return None;
    }
    let mut files = Evidence::open(root, budget.token(), READ_LIMITS).ok()?;
    let mut load = |path, hash: &str| {
        let text = files.load(path).ok()??;
        budget.charge_bytes(text.len()).ok()?;
        (content_hash(&text) == hash).then_some(text)
    };
    load(&candidate.path, &candidate.source_hash)?;
    if let Some((path, hash)) = &candidate.constants {
        load(path, hash)?;
    }
    let mut policy_sites = BTreeSet::new();
    let mut retirement = BTreeSet::new();
    for file in budget.iter(policy_files) {
        let file = file.ok()?;
        let text = load(&file.path, &file.hash)?;
        let policy = policy(&text, &candidate.format, budget)?;
        for item in budget.iter(policy.compatible) {
            if policy_sites.len() == MAX_CITATIONS {
                return None;
            }
            policy_sites.insert((&file.path, item.ok()?));
        }
        for item in budget.iter(policy.retired) {
            if !retirement.is_empty() {
                return None;
            }
            retirement.insert((&file.path, item.ok()?));
        }
    }
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let mut text = FactText::new(wording.max_bytes);
    if wording.prefix {
        text.literal("AIRK facts from the working folder\n")?;
    }
    let format = render_token(TokenKind::Value, &candidate.format)?;
    if !retirement.is_empty() {
        if !policy_sites.is_empty() || retirement.len() != 1 {
            return None;
        }
        let &(path, line) = retirement.first()?;
        text.literal("format `")?;
        text.push(&format)?;
        text.literal("` is retired at ")?;
        text.push(&citation(path, line, style)?)?;
        text.literal(", so it imposes no requirement.")?;
    } else {
        if policy_sites.is_empty() || policy_sites.len() > MAX_CITATIONS {
            return None;
        }
        let mut fixtures = Vec::new();
        for file in budget.iter(fixture_files) {
            let file = file.ok()?;
            let source_text = load(&file.path, &file.hash)?;
            let projected = candidate.lang.project(&source_text, budget)?;
            let source = Source::parse(candidate.lang, &projected, budget)?;
            let matches = source.fixtures(
                candidate.code,
                &candidate.decode,
                &candidate.encode,
                candidate.owner.as_deref(),
                &candidate.module,
                budget,
            )?;
            for item in budget.iter(matches) {
                let (line, direction) = item.ok()?;
                if fixtures.len() == MAX_CITATIONS {
                    return None;
                }
                fixtures.push((&file.path, line, direction));
            }
        }
        if fixtures.is_empty() {
            return None;
        }
        let tag_kind = if syntax::byte(&candidate.tag).is_some() {
            TokenKind::Value
        } else {
            TokenKind::Identifier
        };
        let code = format!("0x{:02x}", candidate.code);
        text.literal("Old format `")?;
        text.push(&format)?;
        text.literal("`, `")?;
        text.push(&render_token(tag_kind, &candidate.tag)?)?;
        text.literal("` (")?;
        text.push(&render_token(TokenKind::Value, &code)?)?;
        text.literal(").\n- Decoder arm at ")?;
        text.push(&citation(&candidate.path, candidate.line, style)?)?;
        text.literal(".")?;
        let mut decoding = false;
        for item in budget.iter(fixtures) {
            let (path, line, direction) = item.ok()?;
            if direction == Direction::Decode {
                decoding = true;
                text.literal("\n- Golden fixture (decode) at ")?;
            } else {
                text.literal("\n- Golden fixture (encode-only) at ")?;
            }
            text.push(&citation(path, line, style)?)?;
            text.literal(".")?;
        }
        for item in budget.iter(policy_sites) {
            let (path, line) = item.ok()?;
            text.literal("\n- Compatibility policy at ")?;
            text.push(&citation(path, line, style)?)?;
            text.literal(".")?;
        }
        if !decoding {
            // An absent decode fixture is claimed only from a complete fixture search.
            if !coverage.fixtures {
                return None;
            }
            text.literal("\n- Among the inspected golden fixtures, no fixture decodes the old form: add a decode test before changing it.")?;
        }
    }
    let fact = text.finish(files.verify_cited(root)?)?;
    budget.charge_bytes(fact.text().len()).ok()?;
    Some(fact)
}

/// Keep C5's resolution future off the shared hook dispatcher's Windows
/// debug stack. Construct it on a separate frame even when the caller has
/// other expensive hook branches.
#[inline(never)]
pub(super) fn after_read<'a>(
    cx: &'a Context<'_>,
    index: &'a str,
    root: &'a str,
    returned: &'a [Observation],
    deadline: Instant,
) -> impl std::future::Future<Output = Option<anyhow::Result<HookReply>>> + 'a {
    Box::pin(resolve_after_read(cx, index, root, returned, deadline))
}

async fn resolve_after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    if !eligible(cx.s, returned) {
        return None;
    }
    let ticket = cx.ticket.as_ref()?;
    let (slot_id, names) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::PersistedEncoding, root)?;
        let TaskPayload::PersistedEncoding(names) = slot.payload else {
            return None;
        };
        (slot.id, names.clone())
    };
    let reply = async {
        let gate = generated::gate_of(&cx.state.agent_hooks)?;
        let mut job =
            Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE).ok()?;
        let cutoff = job.deadline();
        let root_path = PathBuf::from(root);
        let prepare_root = root_path.clone();
        let returned = returned.to_vec();
        let candidate = job
            .blocking(SCAN_LIMITS, move |budget| {
                prepare(&prepare_root, &returned, &names, budget)
            })
            .await
            .ok()??;
        let (fixtures, policies) = job
            .search(Box::pin(search_evidence(cx, index, &candidate, cutoff)))
            .await
            .ok()??;
        let wording = cx.wording;
        let fact = job
            .blocking(SCAN_LIMITS, move |budget| {
                let (fixture_files, fixtures_complete) =
                    fixture_paths(&fixtures, &candidate, &policies, budget)?;
                let (policy_files, policies_complete) = paths(
                    &policies,
                    |path| path.ends_with(".md"),
                    MAX_POLICY_FILES,
                    budget,
                )?;
                finish_covered(
                    &root_path,
                    &candidate,
                    &fixture_files,
                    &policy_files,
                    Coverage {
                        fixtures: fixtures_complete,
                        policies: policies_complete,
                    },
                    wording,
                    budget,
                )
            })
            .await
            .ok()??;
        let digest = framed_digest(
            b"persisted-format/1",
            &[
                index.as_bytes(),
                fact.root().as_os_str().as_encoded_bytes(),
                fact.text().as_bytes(),
            ],
        );
        let reply = admit_after_read(
            cx,
            &format!("persisted:{digest}"),
            fact,
            cutoff,
            |sessions| {
                sessions
                    .task_slot(cx.key, TaskKind::PersistedEncoding, root)
                    .is_some_and(|slot| slot.id == slot_id)
            },
        );
        (reply.reason != HookReason::Late).then_some(reply)
    }
    .await;
    Some(Ok(reply.unwrap_or_else(|| {
        HookReply::nothing(HookReason::NothingToAdd)
    })))
}
