// SPDX-License-Identifier: Apache-2.0
//! N31 (A55): bind each option's result and qualifiers to checked Markdown locations.

mod document;
#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, Wording, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    evidence::{Evidence, ReadLimits},
    generated, proposals,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
};
use airk_core::{
    agent_assist::{
        hook::Observation,
        session::{TaskKind, TaskPayload},
        tools::{FindReply, Outcome},
    },
    identity::framed_digest,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use tokio::time::Instant;

const MAX_ANCHORS: usize = 4;
const MAX_EXTRA: usize = 4;
const LOOKUP_LIMIT: usize = 2;
const MAX_MENTIONS: usize = 40;
const SHOWN: usize = 3;
const DOC_BYTES: u64 = 64 * 1024;
const READ_LIMITS: ReadLimits = ReadLimits {
    files: MAX_ANCHORS + MAX_EXTRA,
    file_bytes: DOC_BYTES,
    total_bytes: 8 * DOC_BYTES,
};
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 32_768,
    bytes: 8 * DOC_BYTES as usize,
};

fn is_doc(path: &str) -> bool {
    path.ends_with(".md") || path.ends_with(".markdown")
}

fn eligible(enabled: bool, returned: &[Observation]) -> bool {
    enabled && returned.iter().any(|item| is_doc(&item.path))
}

#[derive(Clone, Copy)]
struct At {
    doc: usize,
    line: u32,
}

struct Measurement {
    unit: &'static str,
    metric: Option<&'static str>,
    conditions: document::Conditions,
    workload: Option<String>,
}

impl Measurement {
    fn differs(&self, other: &Self) -> bool {
        self.unit != other.unit
            || known_difference(self.metric, other.metric)
            || self.conditions.differs(other.conditions)
            || known_difference(self.workload.as_deref(), other.workload.as_deref())
    }
}

fn known_difference(a: Option<&str>, b: Option<&str>) -> bool {
    a.zip(b).is_some_and(|(a, b)| a != b)
}

enum Mention {
    Measurement(Measurement),
    Constraint,
    Counter,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Measurement,
    Constraint,
    Counter,
}

impl Mention {
    fn kind(&self) -> Kind {
        match self {
            Self::Measurement(_) => Kind::Measurement,
            Self::Constraint => Kind::Constraint,
            Self::Counter => Kind::Counter,
        }
    }
}

#[derive(Default)]
struct Report {
    facts: Vec<(At, Mention)>,
}

impl Report {
    fn record(&mut self, at: At, mention: Mention, scan: &ScanBudget<'_>) -> Option<()> {
        scan.charge_matches(1).ok()?;
        if self.facts.len() == MAX_MENTIONS {
            return None;
        }
        self.facts.push((at, mention));
        Some(())
    }

    fn measurements(&self) -> impl Iterator<Item = (At, &Measurement)> {
        self.facts.iter().filter_map(|(at, fact)| match fact {
            Mention::Measurement(measurement) => Some((*at, measurement)),
            _ => None,
        })
    }
}

type Fingerprints = BTreeMap<String, [u8; 32]>;

struct Plan {
    fingerprints: Fingerprints,
    unmeasured: Vec<String>,
}

struct Scanned {
    fingerprints: Fingerprints,
    paths: Vec<String>,
    reports: Vec<Report>,
}

fn scan_docs(
    files: &mut Evidence<'_>,
    names: &[String],
    returned: &[Observation],
    extra: &[String],
    expected: Option<&Fingerprints>,
    scan: &ScanBudget<'_>,
) -> Option<Scanned> {
    if !(2..=4).contains(&names.len())
        || names
            .iter()
            .any(|name| render_token(TokenKind::Value, name).is_none())
    {
        return None;
    }
    let mut anchors = BTreeMap::<&str, Vec<Observation>>::new();
    for item in scan.iter(returned) {
        let item = item.ok()?;
        if is_doc(&item.path) {
            render_token(TokenKind::Path, &item.path)?;
            anchors.entry(&item.path).or_default().push(item.clone());
        }
    }
    if anchors.is_empty() || anchors.len() > MAX_ANCHORS || extra.len() > MAX_EXTRA {
        return None;
    }

    let names: Vec<_> = names.iter().map(|name| name.to_ascii_lowercase()).collect();
    let mut reports: Vec<_> = names.iter().map(|_| Report::default()).collect();
    let mut paths = Vec::new();
    let mut fingerprints = BTreeMap::new();
    for item in scan.iter(
        anchors
            .iter()
            .map(|(&path, observations)| (path, Some(observations)))
            .chain(extra.iter().map(|path| (path.as_str(), None))),
    ) {
        let (path, observed) = item.ok()?;
        if observed.is_none() && anchors.contains_key(path) {
            continue;
        }
        render_token(TokenKind::Path, path)?;
        let source = files.load(path).ok()??;
        scan.charge_bytes(source.len()).ok()?;
        let seen = if let Some(observed) = observed {
            let digest: [u8; 32] = Sha256::digest(source.as_bytes()).into();
            if expected.is_some_and(|expected| expected.get(path) != Some(&digest)) {
                return None;
            }
            fingerprints.insert(path.to_owned(), digest);
            Some(generated::observed_lines(&source, observed)?)
        } else {
            None
        };
        document::scan(
            &source,
            paths.len(),
            seen.as_ref(),
            &names,
            &mut reports,
            scan,
        )?;
        paths.push(path.to_owned());
    }
    // Require some supported evidence. A list of names alone is silent.
    reports
        .iter()
        .any(|report| !report.facts.is_empty())
        .then_some(Scanned {
            fingerprints,
            paths,
            reports,
        })
}

fn plan(
    root: &Path,
    names: &[String],
    returned: &[Observation],
    scan: &ScanBudget<'_>,
) -> Option<Plan> {
    let mut files = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let result = scan_docs(&mut files, names, returned, &[], None, scan)?;
    let unmeasured = names
        .iter()
        .zip(result.reports)
        .filter(|(_, report)| report.measurements().next().is_none())
        .map(|(name, _)| name.clone())
        .collect();
    Some(Plan {
        fingerprints: result.fingerprints,
        unmeasured,
    })
}

fn cite(text: &mut FactText, paths: &[String], at: At, style: CitationStyle) -> Option<()> {
    text.push(&render_citation(
        paths.get(at.doc)?,
        Some(LineAnchor {
            first: u64::from(at.line),
            through: None,
            outside: false,
        }),
        style,
    )?)
}

fn list(
    text: &mut FactText,
    paths: &[String],
    locations: impl Iterator<Item = At>,
    style: CitationStyle,
) -> Option<()> {
    for (index, at) in locations.take(SHOWN + 1).enumerate() {
        if index != 0 {
            text.literal(", ")?;
        }
        if index == SHOWN {
            text.literal("additional locations omitted")?;
            break;
        }
        cite(text, paths, at, style)?;
    }
    Some(())
}

fn rendered(
    result: &Scanned,
    names: &[String],
    wording: Wording,
    scan: &ScanBudget<'_>,
) -> Option<FactText> {
    let mut text = FactText::new(wording.max_bytes);
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Plain
    };
    text.literal("Option evidence from checked Markdown:\n")?;
    for item in scan.iter(names.iter().zip(&result.reports)) {
        let (name, report) = item.ok()?;
        text.literal("- ")?;
        text.push(&render_token(TokenKind::Value, name)?)?;
        if report.measurements().next().is_none() {
            text.literal(" has no measurement in the read evidence: unmeasured.\n")?;
        } else {
            text.literal(" measurements (")?;
            list(
                &mut text,
                &result.paths,
                report.measurements().map(|(at, _)| at),
                style,
            )?;
            text.literal(").\n")?;
        }
        for (kind, label) in [
            (Kind::Constraint, "  constraints ("),
            (Kind::Counter, "  counterevidence ("),
        ] {
            let mut facts = report
                .facts
                .iter()
                .filter_map(|(at, fact)| (fact.kind() == kind).then_some(*at))
                .peekable();
            if facts.peek().is_some() {
                text.literal(label)?;
                list(&mut text, &result.paths, facts, style)?;
                text.literal(").\n")?;
            }
        }
    }
    for (a, report) in result.reports.iter().enumerate() {
        for (b, other) in result.reports.iter().enumerate().skip(a + 1) {
            let mut mismatch = None;
            'pairs: for first in scan.iter(report.measurements()) {
                let (first_at, first) = first.ok()?;
                for second in scan.iter(other.measurements()) {
                    let (second_at, second) = second.ok()?;
                    if first.differs(second) {
                        mismatch = Some((first_at, second_at));
                        break 'pairs;
                    }
                }
            }
            if let Some((first, second)) = mismatch {
                text.literal("measurements for ")?;
                text.push(&render_token(TokenKind::Value, &names[a])?)?;
                text.literal(" and ")?;
                text.push(&render_token(TokenKind::Value, &names[b])?)?;
                text.literal(" use different metrics, units or conditions (")?;
                cite(&mut text, &result.paths, first, style)?;
                text.literal(", ")?;
                cite(&mut text, &result.paths, second, style)?;
                text.literal("): not directly comparable.\n")?;
            }
        }
    }
    Some(text)
}

fn finish(
    root: &Path,
    names: &[String],
    returned: &[Observation],
    extra: &[String],
    planned: &Plan,
    wording: Wording,
    scan: &ScanBudget<'_>,
) -> Option<VerifiedFact> {
    let mut files = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let result = scan_docs(
        &mut files,
        names,
        returned,
        extra,
        Some(&planned.fingerprints),
        scan,
    )?;
    rendered(&result, names, wording, scan)?.finish(files.verify_cited(root)?)
}

fn lookup_is_complete(reply: &FindReply) -> bool {
    reply.outcome != Outcome::NotIndexed
        && reply.results.len() < LOOKUP_LIMIT
        && reply.total == reply.results.len()
        && reply.limit_reached.is_none()
        && reply.dropped == 0
        && reply.changed.is_empty()
}

async fn paths_for(
    cx: &Context<'_>,
    index: &str,
    plan: &Plan,
    deadline: Instant,
) -> Option<Vec<String>> {
    let mut paths = BTreeSet::new();
    for name in &plan.unmeasured {
        let result = Box::pin(proposals::find(
            cx,
            index,
            name,
            "text",
            LOOKUP_LIMIT,
            deadline,
        ))
        .await??;
        let reply: FindReply = serde_json::from_value(result).ok()?;
        if reply.query != *name || !lookup_is_complete(&reply) {
            return None;
        }
        for hit in reply.results {
            let path = hit.path;
            if is_doc(&path) && !plan.fingerprints.contains_key(&path) {
                render_token(TokenKind::Path, &path)?;
                paths.insert(path);
                if paths.len() > MAX_EXTRA {
                    return None;
                }
            }
        }
    }
    Some(paths.into_iter().collect())
}

// Construct the document resolver on its own frame. The shared Windows hook
// dispatcher holds a pointer rather than another inline search/scan future.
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
    if !eligible(cx.s.fact_option_evidence, returned) {
        return None;
    }
    let ticket = cx.ticket.as_ref()?;
    let (options, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::OptionEvidence, root)?;
        let TaskPayload::OptionEvidence(options) = slot.payload else {
            return None;
        };
        (options.clone(), slot.id)
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let mut job =
        Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE).ok()?;
    let cutoff = job.deadline();
    let worktree = Path::new(root).to_owned();
    let observed = returned.to_vec();
    let (read_root, read_options, read_observed) =
        (worktree.clone(), options.clone(), observed.clone());
    let planned = job
        .blocking(SCAN_LIMITS, move |scan| {
            plan(&read_root, &read_options, &read_observed, scan)
        })
        .await
        .ok()??;
    let extra = job
        .search(Box::pin(paths_for(cx, index, &planned, cutoff)))
        .await
        .ok()??;
    let wording = cx.wording;
    let fact = job
        .blocking(SCAN_LIMITS, move |scan| {
            finish(
                &worktree, &options, &observed, &extra, &planned, wording, scan,
            )
        })
        .await
        .ok()??;
    let digest = framed_digest(
        b"option-evidence/1",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let reply = admit_after_read(cx, &format!("options:{digest}"), fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::OptionEvidence, root)
            .is_some_and(|slot| slot.id == slot_id)
    });
    (reply.reason != HookReason::Late).then_some(Ok(reply))
}
