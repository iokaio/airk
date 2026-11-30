// SPDX-License-Identifier: Apache-2.0
//! Bearing C5 (A34). Locate a byte-tagged decoder, old golden tests, and policy.
mod syntax;
#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, admit_legacy_after_read, configuration::Files, generated, open_call,
    open_reads,
};
use airk_core::{
    SearchResponse,
    agent_assist::{hook::Observation, secret_marker, settings::AssistSettings},
    identity::framed_digest,
    service::ControlResponse,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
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

struct Budget<'a> {
    cancel: &'a AtomicBool,
    deadline: std::time::Instant,
}

impl Budget<'_> {
    fn live(&self) -> bool {
        !self.cancel.load(Ordering::Relaxed) && std::time::Instant::now() < self.deadline
    }
}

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
    files: &mut Files<'_>,
    budget: &Budget<'_>,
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
    budget: &Budget<'_>,
) -> Option<Candidate> {
    let mut paths = returned
        .iter()
        .filter(|item| Language::of(&item.path).is_some());
    let path = &paths.next()?.path;
    if !public_path(path) || paths.any(|item| item.path != *path) {
        return None;
    }
    let lang = Language::of(path)?;
    let mut files = Files::open(root, budget.cancel).ok()?;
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
        || !budget.live()
    {
        return None;
    }
    files.verified_worktree(root)?;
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

fn paths(
    reply: &SearchResponse,
    allowed: impl Fn(&str) -> bool,
    limit: usize,
) -> Option<Vec<IndexedFile>> {
    let mut out: Vec<IndexedFile> = Vec::new();
    for hit in &reply.hits {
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
            break;
        }
        out.push(IndexedFile {
            path: path.clone(),
            hash: hash.clone(),
        });
    }
    Some(out)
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

fn policy(text: &str, format: &str, budget: &Budget<'_>) -> Option<Policy> {
    let format = format.to_ascii_lowercase();
    let mut policy = Policy::default();
    let mut headings: Vec<(usize, bool)> = Vec::new();
    let mut fence = None;
    let mut comment = false;
    for (i, line) in text.lines().enumerate() {
        if !budget.live() {
            return None;
        }
        let line = line.trim_start();
        if let Some(marker) = fence {
            if line.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if let Some(marker) = ["\x60\x60\x60", "~~~"]
            .into_iter()
            .find(|marker| line.starts_with(marker))
        {
            fence = Some(marker);
            continue;
        }
        if comment || line.contains("<!--") {
            comment = !line.contains("-->");
            continue;
        }
        if line.starts_with('>') {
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
        if direct
            && ["retired", "removed", "no longer supported"]
                .into_iter()
                .any(|state| {
                    [
                        format!("format {format} is {state}"),
                        format!("{format} format is {state}"),
                        format!("{format} is {state}"),
                    ]
                    .into_iter()
                    .any(|phrase| {
                        words.strip_prefix(&phrase).is_some_and(|rest| {
                            rest.is_empty() || rest.starts_with(['.', ',', ';', ' '])
                        })
                    })
                })
        {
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
            policy.compatible.push(line_no);
        }
        if policy.compatible.len() + policy.retired.len() > MAX_CITATIONS {
            return None;
        }
    }
    Some(policy)
}

struct Prepared {
    root: PathBuf,
    text: String,
}

fn citation(path: &str, line: u32, wiki: bool) -> String {
    if wiki {
        format!("[[{path}]]:{line}")
    } else {
        format!("\x60{path}\x60:{line}")
    }
}

fn finish(
    root: &Path,
    candidate: &Candidate,
    fixture_files: &[IndexedFile],
    policy_files: &[IndexedFile],
    wiki: bool,
    budget: &Budget<'_>,
) -> Option<Prepared> {
    if fixture_files.len() > MAX_FIXTURE_FILES || policy_files.len() > MAX_POLICY_FILES {
        return None;
    }
    let mut files = Files::open(root, budget.cancel).ok()?;
    let mut load = |path, hash: &str| {
        let text = files.load(path).ok()??;
        (content_hash(&text) == hash).then_some(text)
    };
    load(&candidate.path, &candidate.source_hash)?;
    if let Some((path, hash)) = &candidate.constants {
        load(path, hash)?;
    }
    let mut policy_sites = BTreeMap::new();
    let mut retirement = BTreeMap::new();
    for file in policy_files {
        if !budget.live() {
            return None;
        }
        let text = load(&file.path, &file.hash)?;
        let policy = policy(&text, &candidate.format, budget)?;
        for line in policy.compatible {
            policy_sites.insert((&file.path, line), ());
        }
        for line in policy.retired {
            retirement.insert((&file.path, line), ());
        }
    }
    if !retirement.is_empty() {
        if !policy_sites.is_empty() || retirement.len() != 1 {
            return None;
        }
        let (&(path, line), _) = retirement.first_key_value()?;
        let text = format!(
            "format \x60{}\x60 is retired at {}, so it imposes no requirement.",
            candidate.format,
            citation(path, line, wiki)
        );
        return Some(Prepared {
            root: files.verified_worktree(root)?,
            text,
        });
    }
    if policy_sites.is_empty() || policy_sites.len() > MAX_CITATIONS {
        return None;
    }
    let mut fixtures = Vec::new();
    for file in fixture_files {
        if !budget.live() {
            return None;
        }
        let text = load(&file.path, &file.hash)?;
        let source = Source::parse(candidate.lang, &text, budget)?;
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
    if fixtures.is_empty() || !budget.live() {
        return None;
    }
    let mut text = format!(
        "Old format \x60{}\x60, \x60{}\x60 (0x{:02x}).\n- Decoder arm at {}.",
        candidate.format,
        candidate.tag,
        candidate.code,
        citation(&candidate.path, candidate.line, wiki)
    );
    let mut decoding = false;
    for (path, line, direction) in fixtures {
        let role = if direction == Direction::Decode {
            decoding = true;
            "decode"
        } else {
            "encode-only"
        };
        text.push_str(&format!(
            "\n- Golden fixture ({role}) at {}.",
            citation(path, line, wiki)
        ));
    }
    for (path, line) in policy_sites.into_keys() {
        text.push_str(&format!(
            "\n- Compatibility policy at {}.",
            citation(path, line, wiki)
        ));
    }
    if !decoding {
        text.push_str("\n- Among the inspected golden fixtures, no fixture decodes the old form: add a decode test before changing it.");
    }
    Some(Prepared {
        root: files.verified_worktree(root)?,
        text,
    })
}

pub(super) async fn after_read(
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
    let names = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        hooks.sessions.persisted_scope(cx.key, root)?.to_vec()
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    if Instant::now() >= deadline {
        return Some(Ok(HookReply::nothing(HookReason::Late)));
    }
    let root_path = PathBuf::from(root);
    let prepare_root = root_path.clone();
    let returned = returned.to_vec();
    let session = format!("{:?}", cx.key);
    let candidate = match generated::run(&gate, session.clone(), deadline, move |cancel| {
        prepare(
            &prepare_root,
            &returned,
            &names,
            &Budget {
                cancel,
                deadline: deadline.into_std(),
            },
        )
    })
    .await
    {
        generated::Run::Done(Some(candidate)) => candidate,
        generated::Run::Late => return Some(Ok(HookReply::nothing(HookReason::Late))),
        _ => return None,
    };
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
    let (fixture_reply, policy_reply) = tokio::join!(
        search(cx, index, &query, candidate.lang.index_name(), deadline),
        search(cx, index, &policy_query, "markdown", deadline),
    );
    let (fixtures, policies) = (fixture_reply?, policy_reply?);
    if fixtures.collection != policies.collection
        || fixtures.generation != policies.generation
        || Instant::now() >= deadline
    {
        return None;
    }
    let fixture_files = paths(
        &fixtures,
        |path| path != candidate.path && fixture_path(path, candidate.lang),
        MAX_FIXTURE_FILES,
    )?;
    let policy_files = paths(&policies, |path| path.ends_with(".md"), MAX_POLICY_FILES)?;
    let wiki = cx.wording.wiki;
    let prefixed = cx.wording.prefix;
    let prepared = match generated::run(&gate, session, deadline, move |cancel| {
        finish(
            &root_path,
            &candidate,
            &fixture_files,
            &policy_files,
            wiki,
            &Budget {
                cancel,
                deadline: deadline.into_std(),
            },
        )
    })
    .await
    {
        generated::Run::Done(Some(prepared)) => prepared,
        generated::Run::Late => return Some(Ok(HookReply::nothing(HookReason::Late))),
        _ => return None,
    };
    let digest = framed_digest(
        b"persisted-format/1",
        &[
            index.as_bytes(),
            prepared.root.as_os_str().as_encoded_bytes(),
            prepared.text.as_bytes(),
        ],
    );
    let text = if prefixed {
        format!("AIRK facts from the working folder\n{}", prepared.text)
    } else {
        prepared.text
    };
    Some(Ok(admit_legacy_after_read(
        cx,
        &format!("persisted:{digest}"),
        text,
        deadline,
        |sessions| sessions.persisted_scope(cx.key, root).is_some(),
    )))
}
