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
}

fn select<'a>(arms: &'a [Arm<'a>], seen: &BTreeSet<u32>, names: &[String]) -> Option<Arm<'a>> {
    let named = |tag: &str| {
        names.iter().any(|name| {
            name.rsplit_once("::")
                .map_or(name.as_str(), |(_, last)| last)
                .rsplit('.')
                .next()
                .is_some_and(|piece| piece == tag)
        })
    };
    let has_named_tag = arms.iter().any(|arm| named(arm.tag.name));
    let mut matching = arms.iter().filter(|arm| {
        (!has_named_tag || named(arm.tag.name))
            && seen.range(arm.line..=arm.end_line).next().is_some()
    });
    let arm = *matching.next()?;
    matching
        .all(|other| other.tag.name == arm.tag.name && other.tag.owner == arm.tag.owner)
        .then_some(arm)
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
    let values = Source::parse(Language::CSharp, &constants, budget)?.constants(label, budget)?;
    let [value] = values.as_slice() else {
        return None;
    };
    Some((*value, Some((other, content_hash(&constants)))))
}

fn prepare(
    root: &Path,
    returned: &[Observation],
    names: &[String],
    budget: &ScanBudget<'_>,
) -> Option<Candidate> {
    let mut paths = returned
        .iter()
        .filter(|item| Language::of(&item.path).is_some());
    let path = &paths.next()?.path;
    if !public_path(path) || paths.any(|item| item.path != *path) {
        return None;
    }
    let lang = Language::of(path)?;
    let mut files = Evidence::open(root, budget.token(), READ_LIMITS).ok()?;
    let text = files.load(path).ok()??;
    let observations: Vec<_> = returned
        .iter()
        .filter(|item| item.path == *path)
        .cloned()
        .collect();
    let seen = generated::observed_lines(&text, &observations)?;
    let source = Source::parse(lang, &text, budget)?;
    let arms = source.arms(budget)?;
    let selected = select(&arms, &seen, names)?;
    let same = |item: &&Arm<'_>| {
        item.tag.name == selected.tag.name
            && item.tag.owner == selected.tag.owner
            && source.owner(**item) == source.owner(selected)
    };
    let mut decoders = arms
        .iter()
        .filter(same)
        .filter(|arm| arm.direction == Direction::Decode);
    let decoder = *decoders.next()?;
    if decoders.next().is_some() {
        return None;
    }
    let mut encoders = arms
        .iter()
        .filter(same)
        .filter(|arm| arm.direction == Direction::Encode);
    let encoder = encoders.next().copied();
    if encoders.next().is_some() {
        return None;
    }
    let (decode, versions) = source.entries(decoder, budget)?;
    let encode = if let Some(encoder) = encoder {
        source.entries(encoder, budget)?.0
    } else {
        BTreeSet::new()
    };
    let (code, constants) = code_value(&source, decoder.tag, path, &mut files, budget)?;
    let tag = decoder.tag.name;
    let format = match versions.into_iter().collect::<Vec<_>>().as_slice() {
        [one] => one.to_ascii_lowercase(),
        [] if public_name(tag) || syntax::byte(tag).is_some() => tag.to_owned(),
        _ => return None,
    };
    if !(public_name(tag) || syntax::byte(tag).is_some())
        || !decode.iter().chain(&encode).all(|name| public_name(name))
        || budget.token().checkpoint().is_err()
    {
        return None;
    }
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
        decode: decode.into_iter().map(str::to_owned).collect(),
        encode: encode.into_iter().map(str::to_owned).collect(),
    })
}

#[derive(Eq, PartialEq)]
struct IndexedFile {
    path: String,
    hash: String,
}

fn search_reply(response: ControlResponse) -> Option<SearchResponse> {
    fn parse(value: Value) -> Option<SearchResponse> {
        if value.get("hits").is_some() && value.get("collection").is_some() {
            serde_json::from_value(value).ok()
        } else {
            for key in ["data", "result", "response"] {
                if let Some(nested) = value.get(key)
                    && let Some(reply) = parse(nested.clone())
                {
                    return Some(reply);
                }
            }
            None
        }
    }
    let ControlResponse::ToolResult { result } = response else {
        return None;
    };
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if let Some(value) = result.get("structuredContent")
        && let Some(reply) = parse(value.clone())
    {
        return Some(reply);
    }
    let text = result.pointer("/content/0/text")?.as_str()?;
    parse(serde_json::from_str(text).ok()?)
}

/// The allowed files of one search reply, and whether they are all of them: false when
/// the index reported truncation or more allowed files matched than `limit`.
fn paths(
    reply: &SearchResponse,
    allowed: impl Fn(&str) -> bool,
    limit: usize,
    budget: &ScanBudget<'_>,
) -> Option<(Vec<IndexedFile>, bool)> {
    let mut complete = !reply.truncated;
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
    let arguments = json!({
        "query": query, "mode": "lexical", "language": language, "limit": 32,
        "max_bytes": 12288, "verification": "off"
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

/// The joined searches are their own frame. A large search future left inside
/// the case still overflowed Windows after the dispatcher call was boxed.
#[inline(never)]
fn both_searches<'a>(
    cx: &'a Context<'_>,
    index: &'a str,
    query: &'a str,
    policy_query: &'a str,
    language: &'a str,
    cutoff: Instant,
) -> impl std::future::Future<Output = (Option<SearchResponse>, Option<SearchResponse>)> + 'a {
    Box::pin(async move {
        tokio::join!(
            search(cx, index, query, language, cutoff),
            search(cx, index, policy_query, "markdown", cutoff),
        )
    })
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

fn format_word(line: &str, format: &str) -> bool {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|word| word == format)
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
    let mut fence: Option<(u8, usize)> = None;
    let mut comment = false;
    for item in budget.iter(text.lines().enumerate()) {
        let (i, line) = item.ok()?;
        let indented = line.starts_with('\t') || line.starts_with("    ");
        let line = line.trim_start();
        if let Some((mark, length)) = fence {
            let run = line.bytes().take_while(|&b| b == mark).count();
            if run >= length && line[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if let Some(mark) = line.as_bytes().first().copied().filter(|b| b"\x60~".contains(b))
        {
            let run = line.bytes().take_while(|&b| b == mark).count();
            if run >= 3 {
                fence = Some((mark, run));
                continue;
            }
        }
        if comment || line.contains("<!--") {
            comment = !line.contains("-->");
            continue;
        }
        if indented || line.starts_with('>') {
            continue;
        }
        let line = line.to_ascii_lowercase();
        let level = line.bytes().take_while(|&b| b == b'#').count();
        if level > 0 && line.as_bytes().get(level) == Some(&b' ') {
            while headings
                .last()
                .is_some_and(|(previous, _)| *previous >= level)
            {
                headings.pop();
            }
            headings.push((level, format_word(&line, &format)));
        }
        let direct = format_word(&line, &format);
        // Inherit a named format only for an explicit reference to "this format"
        // under its heading, never from an earlier paragraph.
        let contextual =
            line.contains("this format") && headings.last().is_some_and(|(_, selected)| *selected);
        let line_no = u32::try_from(i + 1).ok()?;
        let words = line.replace(['\x60', '*'], "");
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
    finish_covered(root, candidate, fixture_files, policy_files, complete, wording, budget)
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
        policy_sites.extend(policy.compatible.into_iter().map(|line| (&file.path, line)));
        retirement.extend(policy.retired.into_iter().map(|line| (&file.path, line)));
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
            let source = Source::parse(candidate.lang, &source_text, budget)?;
            let matches = source.fixtures(
                candidate.code,
                &candidate.decode,
                &candidate.encode,
                candidate.owner.as_deref(),
                &candidate.module,
                budget,
            )?;
            fixtures.extend(
                matches
                    .into_iter()
                    .map(|(line, direction)| (&file.path, line, direction)),
            );
            if fixtures.len() > MAX_CITATIONS {
                return None;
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
        let query = candidate
            .decode
            .iter()
            .chain(&candidate.encode)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        let policy_query = format!(
            "{} byte-identical wire protocol break reads and writes compatible with older peers retired removed no longer supported",
            candidate.format
        );
        let (fixture_reply, policy_reply) = job
            .search(Box::pin(both_searches(
                cx,
                index,
                &query,
                &policy_query,
                candidate.lang.index_name(),
                cutoff,
            )))
            .await
            .ok()?;
        let (fixtures, policies) = (fixture_reply?, policy_reply?);
        if fixtures.collection != policies.collection || fixtures.generation != policies.generation {
            return None;
        }
        let wording = cx.wording;
        let fact = job
            .blocking(SCAN_LIMITS, move |budget| {
                let (fixture_files, fixtures_complete) = paths(
                    &fixtures,
                    |path| path != candidate.path && fixture_path(path, candidate.lang),
                    MAX_FIXTURE_FILES,
                    budget,
                )?;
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
