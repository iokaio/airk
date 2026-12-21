// SPDX-License-Identifier: Apache-2.0
//! The hooks' view of one `find_code` reply (`airk.agent.find/2`, the one
//! executor's search) and the proof that it completed inside the requested
//! page.
//!
//! A hook reads one folder. The projection keeps what the hooks decide on:
//! each hit's path, line, kind, category, enclosing definition and live
//! check; the folder's publication; and whether anything was left out. A hit
//! it cannot express (a whole-file hit, or one without a line) is counted as
//! dropped, and any coverage gap or further page makes the reply incomplete,
//! so an absence is never claimed from a cut reply.

use airk_core::{
    DocumentLocation,
    agent_assist::tools::{FindKind, LimitReached, LineRange, Live, Outcome},
    evidence_read::{EvidenceReadReply, EvidenceResult, SEARCH_VERSION},
    evidence_report::CoverageGap,
    result_page::{HitKind, ResultCategory, ResultTotal},
    service::ControlResponse,
    verification::SourceCheckState,
};
use serde_json::Value;
use std::collections::BTreeSet;

/// One reply, as the hooks read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FindReply {
    /// The query the hook sent; the reply does not echo it.
    pub(super) query: String,
    /// The publication the folder was read at; empty when it was not read.
    pub(super) revision: String,
    pub(super) outcome: Outcome,
    pub(super) results: Vec<FindResult>,
    /// Every match the read selected. It equals the hits delivered only when
    /// the total is exact and nothing was cut or left for another page.
    pub(super) total: usize,
    /// Hits the projection could not express.
    pub(super) dropped: usize,
    /// Files whose live check found them changed, gone or unreadable.
    pub(super) changed: Vec<String>,
    pub(super) limit_reached: Option<LimitReached>,
}

/// One hit, as the hooks read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FindResult {
    pub(super) path: String,
    pub(super) line: usize,
    pub(super) kind: FindKind,
    pub(super) category: ResultCategory,
    /// The enclosing definition's name and lines, when one is indexed.
    pub(super) name: Option<String>,
    pub(super) range: Option<LineRange>,
    /// `Current` only when the live check matched the indexed file.
    pub(super) live: Live,
}

/// The Find tool every hook calls.
pub(super) const TOOL: &str = "airk_find_code";

/// The arguments of one hook search. Find has one full reply, so a hook sends
/// neither its settings profile nor a marker of its own; the hook keeps its
/// decision.
pub(super) fn find_arguments(
    query: &str,
    kind: FindKind,
    limit: usize,
) -> serde_json::Map<String, Value> {
    let mut arguments = serde_json::Map::new();
    arguments.insert("query".into(), query.into());
    arguments.insert("kind".into(), serde_json::json!(kind));
    arguments.insert("limit".into(), limit.into());
    arguments
}

/// The reply of a `find_code` call the hook sent with `query`. The reply
/// does not echo its request; the hook checks each hit's kind.
pub(super) fn find_reply(response: &ControlResponse, query: &str) -> Option<FindReply> {
    decode_reply(super::tool_reply(response, SEARCH_VERSION)?, query)
}

/// Project the typed `find/2` body. The scoped read's transport annotations
/// are removed first; anything else that does not decode is no reply.
pub(super) fn decode_reply(value: Value, query: &str) -> Option<FindReply> {
    let mut value = value;
    let fields = value.as_object_mut()?;
    if fields.remove("schema")?.as_str()? != SEARCH_VERSION {
        return None;
    }
    let reply: EvidenceReadReply = decode_scoped_body(value)?;
    let EvidenceResult::Search(output) = reply.result else {
        return None;
    };
    // A hook reads one folder.
    let [publication] = reply.context.publications.as_slice() else {
        return None;
    };
    let revision = publication.revision.as_ref().map(ToString::to_string);
    let mut limit_reached = None;
    let mut cut = reply.continuation.is_some();
    for gap in &reply.status.coverage_gaps {
        match gap {
            CoverageGap::TimeBudget {} => limit_reached = Some(LimitReached::Time),
            CoverageGap::SizeBudget {} | CoverageGap::DepthLimit {} => {
                limit_reached.get_or_insert(LimitReached::Size);
            }
            _ => cut = true,
        }
    }
    let (mut results, mut dropped, mut changed) = (Vec::new(), 0, BTreeSet::new());
    for hit in output.results {
        let kind = match hit.hit {
            HitKind::Definition => FindKind::Definition,
            HitKind::Reference => FindKind::Uses,
            HitKind::Text => FindKind::Text,
            HitKind::File => {
                dropped += 1;
                continue;
            }
        };
        let definition = match &hit.definition {
            Some(definition) => Some((
                definition.name.clone(),
                LineRange {
                    start: usize::try_from(definition.start_line).ok()?,
                    end: usize::try_from(definition.end_line).ok()?,
                },
            )),
            None => None,
        };
        let line = match hit.citation.as_ref().map(|citation| &citation.location) {
            Some(DocumentLocation::Lines { start, .. }) => *start,
            _ => match &definition {
                Some((_, range)) => range.start,
                None => {
                    dropped += 1;
                    continue;
                }
            },
        };
        let live = match hit.verification {
            Some(SourceCheckState::Matched) => Live::Current,
            None => Live::Unchecked,
            Some(_) => {
                changed.insert(hit.path.clone());
                Live::Unchecked
            }
        };
        let (name, range) = definition.unzip();
        results.push(FindResult {
            path: hit.path,
            line,
            kind,
            category: hit.category,
            name,
            range,
            live,
        });
    }
    let total = match output.total {
        ResultTotal::Exact { count } if !cut => usize::try_from(count).ok()?,
        _ => results.len() + dropped + 1,
    };
    let outcome = match (&revision, results.is_empty()) {
        (None, _) => Outcome::NotIndexed,
        (Some(_), true) => Outcome::NothingFound,
        (Some(_), false) => Outcome::Found,
    };
    Some(FindReply {
        query: query.to_owned(),
        revision: revision.unwrap_or_default(),
        outcome,
        results,
        total,
        dropped,
        changed: changed.into_iter().collect(),
        limit_reached,
    })
}

/// Decode a typed body after removing the transport annotations a scoped
/// read adds beside the evidence.
pub(super) fn decode_scoped_body<T: serde::de::DeserializeOwned>(mut value: Value) -> Option<T> {
    let fields = value.as_object_mut()?;
    for field in ["read_scope", "request_id", "scope_observation"] {
        fields.remove(field);
    }
    serde_json::from_value(value).ok()
}

pub(super) struct CompleteSearch<'a> {
    reply: &'a FindReply,
}

impl<'a> CompleteSearch<'a> {
    pub(super) fn reply(&self) -> &'a FindReply {
        self.reply
    }
}

#[must_use = "incomplete search evidence cannot support an absence claim"]
pub(super) enum SearchCompleteness<'a> {
    Complete(CompleteSearch<'a>),
    Incomplete,
}

pub(super) fn classify(reply: &FindReply, requested_limit: usize) -> SearchCompleteness<'_> {
    if reply.outcome != Outcome::NotIndexed
        && reply.dropped == 0
        && reply.limit_reached.is_none()
        && reply.total == reply.results.len()
        && reply.results.len() < requested_limit
    {
        SearchCompleteness::Complete(CompleteSearch { reply })
    } else {
        SearchCompleteness::Incomplete
    }
}

/// Hand-written `find/2` bodies for the hooks' tests.
#[cfg(test)]
pub(super) mod fixture {
    use serde_json::{Value, json};

    /// One change to an otherwise complete reply.
    pub(in crate::service_runtime::agent_hooks) type Change = fn(&mut super::FindReply);

    pub(in crate::service_runtime::agent_hooks) const INDEX: &str =
        "idx_4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a4a";
    pub(in crate::service_runtime::agent_hooks) const ROOT: &str =
        "src_5b5b5b5b5b5b5b5b5b5b5b5b5b5b5b5b";
    pub(in crate::service_runtime::agent_hooks) const REVISION: &str = "airk-r1:6c6c6c6c6c6c6c6c6c6c6c6c6c6c6c6c:3:7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d7d";
    const HASH: &str = "8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e8e";

    /// One hit: `kind` is `definition`, `reference` or `text`; `category`
    /// `code`, `tests`, `configuration`, `documents` or `misc`. A definition
    /// is `(name, start, end)`.
    pub(in crate::service_runtime::agent_hooks) fn hit(
        path: &str,
        line: usize,
        kind: &str,
        category: &str,
        definition: Option<(&str, usize, usize)>,
        verification: &str,
    ) -> Value {
        let at = json!({"index_id": INDEX, "source_root_id": ROOT, "path": path});
        let mut hit = json!({
            "at": at, "path": path, "revision": REVISION, "content_hash": HASH,
            "category": category, "hit": kind, "verification": verification,
            "citation": {"at": at, "revision": REVISION, "content_hash": HASH,
                "location": {"Lines": {"start": line, "end": line}}},
        });
        if let Some((name, start, end)) = definition {
            hit["definition"] = json!({"name": name, "start_line": start, "end_line": end});
        }
        hit
    }

    /// A complete `find/2` body over one folder with `hits`, an exact
    /// `total` and the given coverage gaps.
    pub(in crate::service_runtime::agent_hooks) fn body(
        hits: Vec<Value>,
        total: usize,
        gaps: Vec<Value>,
    ) -> Value {
        let mut status = json!({
            "scope": "selection",
            "members": [{"index_id": INDEX, "name": "fixture", "revision": REVISION}],
            "selection": {"include": []},
            "coverage": if gaps.is_empty() { "complete" } else { "partial" },
            "index_freshness": "current",
            "folders": [{"index_id": INDEX, "describes": "selection", "state": "current",
                "checked_unix_ms": 5}],
        });
        if !gaps.is_empty() {
            status["coverage_gaps"] = Value::Array(gaps);
        }
        json!({
            "schema": "airk.agent.find/2",
            "status": status,
            "result": {"op": "search", "output": {"results": hits,
                "total": {"kind": "exact", "count": total}}},
            "context": {"scope": "9f".repeat(32),
                "publications": [{"index_id": INDEX, "revision": REVISION}]},
        })
    }

    /// The tool result that carries `body`, as a hook receives it.
    pub(in crate::service_runtime::agent_hooks) fn response(
        body: &Value,
    ) -> airk_core::service::ControlResponse {
        airk_core::service::ControlResponse::ToolResult {
            result: json!({
                "content": [{"type": "text", "text": body.to_string()}],
                "structuredContent": body,
                "isError": false,
            }),
        }
    }
}

#[cfg(test)]
mod tests;
