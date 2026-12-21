// SPDX-License-Identifier: Apache-2.0
//! N30, decision A44: which stated combinations existing tests are named for, before a check is added.
//!
//! After an explicit `design_test_matrix` request and a completed read of a Markdown document, the
//! returned, hash-verified lines must hold exactly one table whose header names at least two
//! dimensions from a closed list (`platform`, `OS`, `runtime`, `version`, `mode`, `profile`,
//! `backend`, `database` and similar). Each table row is a stated configuration, so only the value
//! pairs that a row states are combinations; nothing is crossed. At most six distinct values are
//! searched in the index; each search must be complete. The Rust test files it returns are read
//! through the rooted evidence reader. A test counts for a value only when its function name
//! contains the value's words; a test under any `cfg` or `ignore` attribute, or a file with a
//! non-test `cfg`, refuses the whole fact, and comments and strings are never parsed as code.
//!
//! Output names the closed dimension labels, guarded values and citations: for each combination,
//! the tests named for both values, or that no inspected test is named for both. Test names show
//! intent, not what a test exercises, and no oracle is ever named.

use super::{
    Context, HookReason, HookReply, admit_after_read,
    behavior::syntax::{Kind, Token, declaration_conditional_ranges, lex_rust_declarations},
    budget::{Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits, valid_relative_path},
    generated,
    proposals::find,
    render::{
        AbsenceClaim, CitationStyle, ClaimText, LineAnchor, TokenKind, VerifiedFact,
        render_citation, render_token,
    },
    search::{CompleteSearch, FindReply, SearchCompleteness, classify},
    text::{TextFormat, live_spans},
};
use airk_core::agent_assist::{
    hook::Observation,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
    tools::FindKind,
};
use airk_core::identity::framed_digest;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use tokio::time::Instant;

const MAX_SPAN_LINES: usize = 400;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_ROWS: usize = 24;
const MAX_VALUES: usize = 6;
const MAX_COLUMNS: usize = 8;
const MAX_VALUE_CHARS: usize = 40;
const MAX_FILES: usize = 8;
const MAX_TESTS: usize = 400;
const MAX_LISTED: usize = 8;
const MAX_SITES: usize = 3;
const SEARCH_LIMIT: usize = 20;
const SCAN_LIMITS: ScanLimits = ScanLimits {
    // The result cap and the shared Rust lexer's token cap bound the second pass.
    matches: MAX_SPAN_LINES * MAX_COLUMNS * MAX_COLUMNS + MAX_FILES * 65_536,
    bytes: (1 + MAX_FILES) * MAX_FILE_BYTES as usize,
};
/// Closed dimension headers and how each is shown.
const DIMENSIONS: [(&str, &str); 18] = [
    ("platform", "platform"),
    ("os", "OS"),
    ("operating system", "operating system"),
    ("runtime", "runtime"),
    ("version", "version"),
    ("mode", "mode"),
    ("profile", "profile"),
    ("backend", "backend"),
    ("database", "database"),
    ("store", "store"),
    ("transport", "transport"),
    ("browser", "browser"),
    ("arch", "arch"),
    ("architecture", "architecture"),
    ("configuration", "configuration"),
    ("deployment", "deployment"),
    ("edition", "edition"),
    ("tier", "tier"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Combination {
    row: u32,
    first: (&'static str, String),
    second: (&'static str, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Table {
    first: u32,
    last: u32,
    combinations: Vec<Combination>,
    values: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Test {
    path: String,
    line: u32,
    name: String,
}

// ---------------------------------------------------------------------------------------------
// The table.

/// The cells of a table row: exactly one leading and one trailing pipe are removed, so an empty
/// cell keeps its column. `None` when the row is not delimited by pipes.
fn cells(row: &str) -> Option<Vec<String>> {
    let inner = row.trim().strip_prefix('|')?.strip_suffix('|')?;
    Some(
        inner
            .split('|')
            .take(MAX_COLUMNS + 1)
            .map(|cell| cell.trim().trim_matches(['`', '*']).trim().to_owned())
            .collect(),
    )
}

/// A separator row with exactly `width` cells of dashes and optional alignment colons.
fn separator(line: &str, width: usize) -> bool {
    cells(line).is_some_and(|cells| {
        cells.len() == width
            && cells.iter().all(|cell| {
                let core = cell.trim_start_matches(':').trim_end_matches(':');
                !core.is_empty() && core.chars().all(|c| c == '-')
            })
    })
}

fn dimension(header: &str) -> Option<&'static str> {
    let lower = header.to_ascii_lowercase();
    DIMENSIONS
        .iter()
        .find(|(key, _)| *key == lower)
        .map(|(_, shown)| *shown)
}

/// The single dimension table of the returned lines; `None` when there is none, more than one,
/// or any of its values is not a bounded single token.
fn table(text: &str, numbers: &BTreeSet<u32>, budget: &ScanBudget<'_>) -> Option<Table> {
    if numbers.len() > MAX_SPAN_LINES {
        return None;
    }
    let first = *numbers.first()? as usize;
    let last = *numbers.last()? as usize;
    let spans = live_spans(text.as_bytes(), first..=last, TextFormat::Markdown, budget).ok()?;
    let lines: Vec<&str> = text.lines().collect();
    let mut live = BTreeMap::new();
    for item in budget.iter(spans) {
        let span = item.ok()?;
        let number = u32::try_from(span.line).ok()?;
        // A table row must be one intact live line. Inert spans must not join
        // neighboring fragments or hide a cell's contents.
        if numbers.contains(&number) && lines.get(span.line - 1) == Some(&span.text) {
            live.insert(number, span.text);
        }
    }
    let mut found: Option<Table> = None;
    for line in budget.iter(&live) {
        let (&number, &header) = line.ok()?;
        let Some(rule) = live.get(&number.checked_add(1)?) else {
            continue;
        };
        let Some(heads) = cells(header) else { continue };
        if !separator(rule, heads.len()) {
            continue;
        }
        let dims: Vec<(usize, &'static str)> = heads
            .iter()
            .enumerate()
            .filter_map(|(at, h)| dimension(h).map(|d| (at, d)))
            .collect();
        if dims.len() < 2 {
            continue;
        }
        // A repeated dimension, or more columns than the pair bound allows, states no matrix.
        let distinct: BTreeSet<&str> = dims.iter().map(|(_, name)| *name).collect();
        if distinct.len() != dims.len() || heads.len() > MAX_COLUMNS {
            return None;
        }
        if found.is_some() {
            // Two dimension tables in the lines read: which one applies is not established.
            return None;
        }
        let mut combinations = Vec::new();
        let mut values: Vec<String> = Vec::new();
        let mut row = number + 2;
        let mut last = number + 1;
        while let Some(&line) = live
            .get(&row)
            .filter(|line| line.trim_start().starts_with('|'))
        {
            budget.checkpoint().ok()?;
            let cells = cells(line).filter(|cells| cells.len() == heads.len())?;
            let mut stated: Vec<(&'static str, String)> = Vec::new();
            for &(at, name) in &dims {
                let value = cells.get(at)?;
                if value.is_empty()
                    || value.chars().count() > MAX_VALUE_CHARS
                    || render_token(TokenKind::Value, value).is_none()
                {
                    return None;
                }
                if !values.contains(value) {
                    values.push(value.clone());
                    if values.len() > MAX_VALUES {
                        return None;
                    }
                }
                stated.push((name, value.clone()));
            }
            for i in 0..stated.len() {
                for j in i + 1..stated.len() {
                    budget.charge_matches(1).ok()?;
                    let combination = Combination {
                        row,
                        first: stated[i].clone(),
                        second: stated[j].clone(),
                    };
                    if !combinations.iter().any(|c: &Combination| {
                        c.first == combination.first && c.second == combination.second
                    }) {
                        combinations.push(combination);
                    }
                }
            }
            last = row;
            row += 1;
            if (row - number - 2) as usize > MAX_ROWS {
                return None;
            }
        }
        if combinations.is_empty() || values.len() > MAX_VALUES {
            return None;
        }
        found = Some(Table {
            first: number,
            last,
            combinations,
            values,
        });
    }
    found
}

// ---------------------------------------------------------------------------------------------
// Rust tests.

/// A local import, alias, module or glob might change what a test attribute resolves to.
/// Neither its identity nor the absence of a test is proved in that file.
fn test_attributes_unshadowed(tokens: &[Token<'_>], budget: &ScanBudget<'_>) -> Option<()> {
    let protected = |name| matches!(name, "test" | "tokio" | "async_std");
    for item in budget.iter(tokens.iter().enumerate()) {
        let (index, token) = item.ok()?;
        if token.opaque || token.kind != Kind::Word {
            continue;
        }
        if matches!(token.text, "mod" | "as" | "crate")
            && tokens
                .get(index + 1)
                .is_some_and(|next| protected(next.text))
        {
            return None;
        }

        if token.text != "use" {
            continue;
        }
        for entry in budget.iter(tokens[index + 1..].iter().enumerate()) {
            let (offset, part) = entry.ok()?;
            if part.text == ";" && part.parent == token.parent {
                break;
            }
            // The leading crate in a qualified import is a reference, not a new name.
            if part.text == "*"
                || (protected(part.text)
                    && !(offset == 0
                        && tokens.get(index + 2).is_some_and(|next| next.text == "::")))
            {
                return None;
            }
        }
    }
    Some(())
}

/// Read declarations for the libtest inventory. Only the existing literal cfg(test) module
/// wrapper is supported. Dropping an ambiguous declaration could make an absence claim false.
fn rust_tests(path: &str, text: &str, budget: &ScanBudget<'_>) -> Option<Vec<Test>> {
    let tokens = lex_rust_declarations(text.trim_start_matches('\u{feff}'), budget)?;
    test_attributes_unshadowed(&tokens, budget)?;
    let mut tests = Vec::new();
    let mut named_test = false;
    let mut ignored = false;
    let mut test_wrappers = BTreeSet::new();
    for entry in budget.iter(tokens.iter().enumerate()) {
        let (at, token) = entry.ok()?;
        let before = |n| {
            at.checked_sub(n)
                .and_then(|i| tokens.get(i))
                .map(|t| t.text)
        };
        // The shared lexer marks "![...]" as opaque. A live "#![...]" is an inner
        // attribute, so inspect its head without treating macro bodies as code.
        let inner_attribute = token.text == "["
            && before(1) == Some("!")
            && before(2) == Some("#")
            && token.parent.is_none_or(|parent| {
                let parent = tokens[parent];
                parent.text == "{" && !parent.opaque
            });
        if !matches!(token.kind, Kind::Word | Kind::Punct) || (token.opaque && !inner_attribute) {
            continue;
        }
        match token.text {
            "macro_rules" => return None,
            "[" if before(1) == Some("#") || inner_attribute => {
                let attr = tokens.get(at + 1..token.close)?;
                budget.charge_matches(attr.len()).ok()?;
                let head = attr.split(|t| t.text == "(").next()?;
                let name = head.last().filter(|t| t.kind == Kind::Word)?.text;
                if !inner_attribute && attr.iter().map(|t| t.text).eq(["cfg", "(", "test", ")"]) {
                    let mut module = token.close + 1;
                    if tokens.get(module).is_some_and(|next| next.text == "pub") {
                        module += 1;
                    }
                    if tokens.get(module).is_some_and(|next| next.text == "mod")
                        && tokens.get(module + 2).is_some_and(|next| next.text == "{")
                    {
                        test_wrappers.insert(at);
                    }
                }
                ignored |= name == "ignore";
                if name == "test" {
                    match head {
                        [marker] if marker.kind == Kind::Word && attr.len() == 1 => {}
                        [root, separator, marker]
                            if matches!(root.text, "tokio" | "async_std")
                                && root.kind == Kind::Word
                                && separator.text == "::"
                                && marker.kind == Kind::Word => {}
                        _ => return None,
                    }
                    named_test = true;
                }
            }
            "fn" => {
                if named_test {
                    if ignored {
                        return None;
                    }
                    let name = tokens.get(at + 1).filter(|t| t.kind == Kind::Word)?.text;
                    if name.chars().count() > 160 {
                        return None;
                    }
                    tests.push(Test {
                        path: path.to_owned(),
                        line: token.line,
                        name: name.into(),
                    });
                    if tests.len() > MAX_TESTS {
                        return None;
                    }
                }
                named_test = false;
                ignored = false;
            }
            ";" | "{" | "}" => {
                named_test = false;
                ignored = false;
            }
            _ => {}
        }
    }
    let ranges = declaration_conditional_ranges(&tokens, budget, |at| test_wrappers.contains(&at))?;
    ranges.is_empty().then_some(tests)
}

fn words_of(text: &str) -> Vec<String> {
    text.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether a test name contains the value's words, in order and adjacent.
fn names(test: &str, value: &str) -> bool {
    let name = words_of(test);
    let wanted = words_of(value);
    !wanted.is_empty() && name.windows(wanted.len()).any(|w| w == wanted.as_slice())
}

// ---------------------------------------------------------------------------------------------
// Rendering.

#[derive(Clone, Copy)]
struct Style {
    wiki: bool,
    prefix: bool,
    max_bytes: usize,
}

fn render(
    doc: &str,
    table: &Table,
    tests: &[Test],
    files: usize,
    searches: &[CompleteSearch<'_>],
    style: Style,
) -> Option<ClaimText> {
    let cite_style = if style.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Code
    };
    let anchor = |first: u32, through: Option<u32>| {
        Some(LineAnchor {
            first: u64::from(first),
            through: through.map(u64::from),
            outside: false,
        })
    };
    let number = |text: &mut ClaimText, n: usize| {
        text.push(&render_token(TokenKind::Value, &n.to_string())?)
    };
    let mut text = ClaimText::new(style.max_bytes);
    text.literal("QA matrix evidence for the table at ")?;
    text.push(&render_citation(
        doc,
        anchor(table.first, Some(table.last)),
        cite_style,
    )?)?;
    if style.prefix {
        text.literal(" (AIRK, read from the working folder)")?;
    }
    text.literal(": ")?;
    number(&mut text, table.combinations.len())?;
    text.literal(" stated combinations, from ")?;
    number(&mut text, files)?;
    text.literal(" Rust test files found by ")?;
    number(&mut text, searches.len())?;
    text.literal(" complete index searches.")?;
    for combination in table.combinations.iter().take(MAX_LISTED) {
        text.literal("\n- ")?;
        for (n, (name, value)) in [&combination.first, &combination.second]
            .into_iter()
            .enumerate()
        {
            if n > 0 {
                text.literal(" \u{d7} ")?;
            }
            text.literal(name)?;
            text.literal(" `")?;
            text.push(&render_token(TokenKind::Value, value)?)?;
            text.literal("`")?;
        }
        text.literal(" (")?;
        text.push(&render_citation(
            doc,
            anchor(combination.row, None),
            cite_style,
        )?)?;
        text.literal("): ")?;
        let sites: Vec<&Test> = tests
            .iter()
            .filter(|t| {
                names(&t.name, &combination.first.1) && names(&t.name, &combination.second.1)
            })
            .collect();
        if sites.is_empty() {
            let proof = searches
                .iter()
                .find(|proof| proof.reply().query == combination.first.1)?;
            text.absence(AbsenceClaim::NoMatchingTestName, proof)?;
            continue;
        }
        text.literal("tests named for both at ")?;
        for (n, site) in sites.iter().take(MAX_SITES).enumerate() {
            if n > 0 {
                text.literal(", ")?;
            }
            text.push(&render_citation(
                &site.path,
                anchor(site.line, None),
                cite_style,
            )?)?;
        }
        if sites.len() > MAX_SITES {
            text.literal(", and ")?;
            number(&mut text, sites.len() - MAX_SITES)?;
            text.literal(" more")?;
        }
    }
    let more = table.combinations.len().saturating_sub(MAX_LISTED);
    if more > 0 {
        text.literal("\n")?;
        number(&mut text, more)?;
        text.literal(" further combinations not listed.")?;
    }
    text.literal("\nTest names show intent, not what a test exercises; no oracle is inferred.")?;
    Some(text)
}

// ---------------------------------------------------------------------------------------------
// Resolution and delivery.

fn read_table(
    root: &Path,
    doc: &str,
    observed: &[Observation],
    budget: &ScanBudget<'_>,
) -> Option<Table> {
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
    let numbers = generated::observed_lines(&text, &spanned)?;
    table(&text, &numbers, budget)
}

fn complete_searches(replies: &[FindReply], cap: usize) -> Option<Vec<CompleteSearch<'_>>> {
    replies
        .iter()
        .map(|reply| match classify(reply, cap) {
            SearchCompleteness::Complete(proof) => Some(proof),
            SearchCompleteness::Incomplete => None,
        })
        .collect()
}

/// The rooted Rust test files from the complete query set.
fn test_files(searches: &[CompleteSearch<'_>]) -> Option<Vec<String>> {
    let mut paths: Vec<String> = Vec::new();
    for proof in searches {
        let reply = proof.reply();
        for result in &reply.results {
            if result.category != airk_core::result_page::ResultCategory::Tests
                || !result.path.ends_with(".rs")
            {
                continue;
            }
            if !valid_relative_path(&result.path) {
                return None;
            }
            if !paths.contains(&result.path) {
                paths.push(result.path.clone());
            }
        }
    }
    (paths.len() <= MAX_FILES).then_some(paths)
}

#[allow(clippy::too_many_arguments)]
fn prepare(
    root: &Path,
    doc: &str,
    observed: &[Observation],
    expected: &Table,
    replies: &[FindReply],
    cap: usize,
    style: Style,
    budget: &ScanBudget<'_>,
) -> Option<Option<VerifiedFact>> {
    let mut evidence = Evidence::open(
        root,
        budget.token(),
        ReadLimits {
            files: 1 + MAX_FILES,
            file_bytes: MAX_FILE_BYTES,
            total_bytes: (1 + MAX_FILES as u64) * MAX_FILE_BYTES,
        },
    )
    .ok()?;
    let text = evidence.load(doc).ok()??;
    let spanned: Vec<Observation> = observed.iter().filter(|o| o.path == doc).cloned().collect();
    let numbers = generated::observed_lines(&text, &spanned)?;
    if table(&text, &numbers, budget).as_ref() != Some(expected) {
        return None;
    }
    if replies.len() != expected.values.len()
        || !replies
            .iter()
            .map(|reply| &reply.query)
            .eq(&expected.values)
    {
        return None;
    }
    let searches = complete_searches(replies, cap)?;
    let paths = test_files(&searches)?;
    let mut tests = Vec::new();
    for path in budget.iter(&paths) {
        let path = path.ok()?;
        // An unreadable or vanished test file refuses the whole fact.
        let source = evidence.load(path).ok()??;
        tests.extend(rust_tests(path, &source, budget)?);
        if tests.len() > MAX_TESTS {
            return None;
        }
    }
    let Some(fact) = render(doc, expected, &tests, paths.len(), &searches, style) else {
        return Some(None);
    };
    let verified = evidence.verify_cited(root)?;
    Some(fact.finish(verified))
}

/// Whether this event may start: the switch, an open request and a ranged Markdown read.
fn admitted(settings: &AssistSettings, requested: bool, returned: &[Observation]) -> bool {
    settings.fact_test_matrix && requested && doc_of(returned).is_some()
}

fn doc_of(returned: &[Observation]) -> Option<&str> {
    returned
        .iter()
        .find(|o| {
            let lower = o.path.to_ascii_lowercase();
            (lower.ends_with(".md") || lower.ends_with(".markdown"))
                && valid_relative_path(&o.path)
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
    let slot_id = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::TestMatrix, root)?;
        if slot.payload != &TaskPayload::TestMatrix || !admitted(cx.s, true, returned) {
            return None;
        }
        slot.id
    };
    let doc = doc_of(returned)?.to_owned();
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let nothing = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let Ok(mut job) = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        deadline,
        std::time::Duration::from_millis(100),
    ) else {
        return nothing();
    };
    let cutoff = job.deadline();
    let (root_path, observed, path) = (Path::new(root).to_owned(), returned.to_vec(), doc.clone());
    let Ok(Some(table)) = job
        .blocking(SCAN_LIMITS, move |budget| {
            read_table(&root_path, &path, &observed, budget)
        })
        .await
    else {
        return nothing();
    };
    let cap = SEARCH_LIMIT.min(usize::try_from(cx.s.find_text_hits).unwrap_or(SEARCH_LIMIT));
    let mut replies = Vec::new();
    for value in &table.values {
        let Ok(Some(Some(reply))) = job
            .search(Box::pin(find(
                cx,
                index,
                value,
                FindKind::Text,
                cap,
                cutoff,
            )))
            .await
        else {
            return nothing();
        };
        if reply.query != *value || matches!(classify(&reply, cap), SearchCompleteness::Incomplete)
        {
            return nothing();
        }
        replies.push(reply);
    }
    let style = Style {
        wiki: cx.wording.wiki,
        prefix: cx.wording.prefix,
        max_bytes: cx.wording.max_bytes,
    };
    let (root_path, observed) = (Path::new(root).to_owned(), returned.to_vec());
    let Ok(Some(Some(fact))) = job
        .blocking(SCAN_LIMITS, move |budget| {
            prepare(
                &root_path, &doc, &observed, &table, &replies, cap, style, budget,
            )
        })
        .await
    else {
        return nothing();
    };
    let digest = framed_digest(
        b"test-matrix/1",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let id = format!("test-matrix:{digest}");
    let reply = admit_after_read(cx, &id, fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::TestMatrix, root)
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
