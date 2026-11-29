// SPDX-License-Identifier: Apache-2.0
//! Rank existing verified methods without changing the facts a hook is allowed to deliver.
use super::{WorkingFiles, fact_id, items, positive_line, strings};
use serde_json::Value;
use std::collections::BTreeSet;

const MAX_CANDIDATES: usize = 32;
const MAX_EVIDENCE_CHARS: usize = 640;

pub(super) struct Candidate {
    pub(super) id: String,
    pub(super) path: String,
    pub(super) test: String,
    pub(super) document: String,
}

pub(super) fn candidates(
    reply: &Value,
    files: &WorkingFiles,
    target: &str,
    returned: Option<&BTreeSet<u32>>,
    eligible: impl Fn(&str, &str, &str, &Value) -> bool,
) -> Vec<Candidate> {
    let mut rows = Vec::new();
    for link in items(reply, "links") {
        let Some(path) = link["path"].as_str() else {
            continue;
        };
        let Some(Some(source)) = files.sources.get(path) else {
            continue;
        };
        let mut lines = None;
        for reference in items(link, "verified_references") {
            let (Some(test), Some(symbol), Some(line)) = (
                reference["test"].as_str(),
                reference["symbol"].as_str(),
                positive_line(reference, "line"),
            ) else {
                continue;
            };
            if !strings(link, "tests").any(|item| item == test)
                || !eligible(path, test, source, link)
            {
                continue;
            }
            if let Some(returned) = returned {
                let (Some(first), Some(last)) = (
                    positive_line(reference, "source_start"),
                    positive_line(reference, "source_end"),
                ) else {
                    continue;
                };
                if first > last || returned.range(first..=last).next().is_none() {
                    continue;
                }
            }
            let source_lines: &Vec<&str> = lines.get_or_insert_with(|| source.lines().collect());
            let Some(evidence) = source_lines.get(line as usize - 1) else {
                continue;
            };
            if rows
                .iter()
                .any(|c: &Candidate| c.path == path && c.test == test)
            {
                continue;
            }
            let document = format!(
                "{test}\n{symbol}\n{path}\n{}",
                evidence
                    .trim()
                    .chars()
                    .take(MAX_EVIDENCE_CHARS)
                    .collect::<String>()
            );
            rows.push(Candidate {
                id: fact_id("cover-candidate", &[target, path, test]),
                path: path.to_owned(),
                test: test.to_owned(),
                document: document.chars().take(MAX_EVIDENCE_CHARS).collect(),
            });
            if rows.len() == MAX_CANDIDATES {
                return rows;
            }
        }
    }
    rows
}

/// Include both identifiers and their camel/acronym components so a symptom like
/// "socket timeout" also matches a method named HandlesSocketTimeout.
fn tokens(text: &str, out: &mut BTreeSet<String>) {
    for word in text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        out.insert(word.to_ascii_lowercase());
        let bytes = word.as_bytes();
        let mut start = 0;
        for i in 1..bytes.len() {
            if bytes[i].is_ascii_uppercase()
                && (bytes[i - 1].is_ascii_lowercase()
                    || bytes.get(i + 1).is_some_and(u8::is_ascii_lowercase)
                        && bytes[i - 1].is_ascii_uppercase())
            {
                out.insert(word[start..i].to_ascii_lowercase());
                start = i;
            }
        }
        out.insert(word[start..].to_ascii_lowercase());
    }
}

pub(super) fn literal_scores<'a>(
    clues: &str,
    rows: &'a [Candidate],
) -> Vec<(usize, &'a Candidate)> {
    let mut query = BTreeSet::new();
    tokens(clues, &mut query);
    let mut scores = Vec::new();
    for row in rows {
        let mut features = BTreeSet::new();
        tokens(&row.document, &mut features);
        let score = query.intersection(&features).count();
        scores.push((score, row));
    }
    scores.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scores
}

pub(super) fn literal_order(clues: &str, rows: &[Candidate]) -> Vec<(String, String)> {
    literal_scores(clues, rows)
        .into_iter()
        .filter(|(score, _)| *score > 0)
        .map(|(_, row)| (row.path.clone(), row.test.clone()))
        .collect()
}

/// PreToolUse supplies a path; different members require the actual returned source range.
pub(super) fn shared_member(reply: &Value) -> bool {
    let mut member = None;
    for link in items(reply, "links") {
        for r in items(link, "verified_references") {
            let (Some(symbol), Some(start), Some(end)) = (
                r["symbol"].as_str(),
                positive_line(r, "source_start"),
                positive_line(r, "source_end"),
            ) else {
                return false;
            };
            if start > end || member.is_some_and(|prior| prior != (symbol, start, end)) {
                return false;
            }
            member = Some((symbol, start, end));
        }
    }
    member.is_some()
}

/// Require the complete set of authenticated witnesses and a permutation, before accepting
/// any native result. Projection to method order happens only after the full comparison.
pub(super) fn native_order(
    current: &Value,
    files: &WorkingFiles,
    rows: &[Candidate],
    ranking: &Value,
) -> Option<Vec<(String, String)>> {
    let candidates = ranking["candidates"].as_array()?;
    let ranked = ranking["ranked"].as_array()?;
    if !(2..=16).contains(&candidates.len()) || ranked.len() != candidates.len() {
        return None;
    }
    let mut expected = BTreeSet::new();
    let mut unique = BTreeSet::new();
    for link in items(current, "links") {
        let path = link["path"].as_str()?;
        for reference in items(link, "verified_references") {
            let test = reference["test"].as_str()?;
            let symbol = reference["symbol"].as_str()?;
            if !unique.insert((path, test, symbol)) {
                continue;
            }
            if !files.sources.get(path).is_some_and(Option::is_some) {
                return None;
            }
            expected.insert((
                path,
                test,
                symbol,
                positive_line(reference, "line")?,
                link["content_hash"].as_str()?,
            ));
        }
    }
    if expected.len() != candidates.len()
        || expected
            .iter()
            .any(|(path, test, _, _, _)| !rows.iter().any(|r| r.path == *path && r.test == *test))
    {
        return None;
    }
    let mut order = Vec::new();
    for pos in ranked {
        let row = candidates.get(usize::try_from(pos.as_u64()?).ok()?)?;
        let path = row["path"].as_str()?;
        let test = row["test"].as_str()?;
        if !expected.remove(&(
            path,
            test,
            row["symbol"].as_str()?,
            positive_line(row, "line")?,
            row["test_hash"].as_str()?,
        )) {
            return None;
        }
        let pair = (path.to_owned(), test.to_owned());
        if !order.contains(&pair) {
            order.push(pair);
        }
    }
    expected.is_empty().then_some(order)
}

pub(super) fn audit(
    mode: &str,
    source: &str,
    rows: &[Candidate],
    order: &[(String, String)],
    model: Option<Value>,
    reason: &str,
) -> Value {
    let mut by_rank: Vec<_> = rows.iter().collect();
    by_rank.sort_by_key(|row| {
        order
            .iter()
            .position(|(p, t)| p == &row.path && t == &row.test)
            .unwrap_or(usize::MAX)
    });
    serde_json::json!({"mode":mode,"source":source,"candidates":rows.iter().map(|r| &r.id).collect::<Vec<_>>(),
        "ordered":by_rank.iter().map(|r| &r.id).collect::<Vec<_>>(),"selected":null,"model":model,"reason":reason})
}
