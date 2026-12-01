// SPDX-License-Identifier: Apache-2.0
//! Project only complete, source-addressed line spans from AIRK result envelopes.

use airk_core::{
    agent_assist::hook::{
        EvidenceSource, HookEventKind, IndexedObservation, IndexedRevision, MAX_EVENT_PATHS,
        MAX_OBSERVED_LINES, Observation, ToolEvidence, ToolKind, line_sha256,
    },
    combined_reads::materialize_ranked_origin,
    index_catalog::relative_path,
    tool_names,
};
use serde_json::Value;
use std::borrow::Cow;

pub(in crate::hook) fn indexed_kind(name: &str) -> Option<ToolKind> {
    match tool_names::operation(name.strip_prefix("mcp__airk__")?) {
        "search" => Some(ToolKind::Search),
        "read" | "read_file" => Some(ToolKind::Read),
        _ => None,
    }
}

pub(super) fn capture(event: &HookEventKind, input: &Value) -> Option<ToolEvidence> {
    let name = input["tool_name"]
        .as_str()
        .or_else(|| input["toolName"].as_str())?;
    let tool = indexed_kind(name)?;
    if !matches!(event, HookEventKind::PostToolUse { tool: observed, .. } if *observed == tool)
        || input["is_error"] == true
        || input.get("error").is_some()
    {
        return None;
    }
    let response = if let Some(response) = input.get("tool_response") {
        Cow::Borrowed(response)
    } else {
        let result = &input["toolResult"];
        if result["resultType"] != "success" {
            return None;
        }
        Cow::Owned(serde_json::from_str(result["textResultForLlm"].as_str()?).ok()?)
    };
    if response["isError"] == true
        || response["is_error"] == true
        || response.get("error").is_some()
    {
        return None;
    }
    let body = body(&response)?;
    if body.get("error").is_some() {
        return None;
    }
    let indexed = entries(&body, tool);
    (!indexed.is_empty()).then_some(ToolEvidence {
        source: if tool == ToolKind::Read {
            EvidenceSource::AirkRead
        } else {
            EvidenceSource::AirkSearch
        },
        indexed,
    })
}

fn body(response: &Value) -> Option<Cow<'_, Value>> {
    if let Some(body) = response
        .get("structuredContent")
        .filter(|body| body.is_object())
    {
        return Some(Cow::Borrowed(body));
    }
    if response.get("hits").is_some() || response.get("ranking").is_some() {
        return Some(Cow::Borrowed(response));
    }
    let content = response.get("content").unwrap_or(response);
    let text = content.as_str().or_else(|| {
        let [block] = content.as_array()?.as_slice() else {
            return None;
        };
        (block["type"] == "text")
            .then(|| block["text"].as_str())
            .flatten()
    })?;
    Some(Cow::Owned(serde_json::from_str(text).ok()?))
}

fn entries(body: &Value, tool: ToolKind) -> Vec<IndexedObservation> {
    let mut indexed = Vec::new();
    let mut lines = 0;
    let mut push = |item: Option<IndexedObservation>| {
        let Some(item) = item else { return };
        let next = lines + item.observation.line_sha256.len();
        if next <= MAX_OBSERVED_LINES && !indexed.contains(&item) {
            lines = next;
            indexed.push(item);
        }
    };
    if let Some(ranking) = body["ranking"].as_array() {
        for rank in ranking.iter().take(MAX_EVENT_PATHS) {
            push((|| {
                let origin = materialize_ranked_origin(body, rank).ok()?;
                let pointer = rank["result_pointer"].as_str()?;
                if pointer.len() > 128 || !pointer.starts_with("/members/") {
                    return None;
                }
                let hit = body.pointer(pointer)?;
                let hash = hit["citation"]["content_hash"].as_str()?.parse().ok()?;
                Some(IndexedObservation {
                    observation: span(hit, &origin.source_relative_path)?,
                    revision: IndexedRevision {
                        index: origin.index_id,
                        source_root: Some(origin.source_root_id),
                        publication: origin.publication.token,
                        content_hash: hash,
                    },
                })
            })());
        }
    } else if let Some(hits) = body["hits"].as_array() {
        // The native singleton response reports the selected index outside each hit.
        let Some([index]) = body
            .pointer("/read_scope/index_ids")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
        else {
            return indexed;
        };
        let Some(index) = index.as_str().and_then(|value| value.parse().ok()) else {
            return indexed;
        };
        let read = &body["read"];
        if tool == ToolKind::Read && (read["status"] != "content" || read["historical"] == true) {
            return indexed;
        }
        let publication = if tool == ToolKind::Read {
            &read["publication"]
        } else {
            &body["publication"]
        };
        let Some(publication) = publication["token"]
            .as_str()
            .and_then(|token| token.parse().ok())
        else {
            return indexed;
        };
        for hit in hits.iter().take(MAX_EVENT_PATHS) {
            push((|| {
                let citation = &hit["citation"];
                Some(IndexedObservation {
                    observation: span(hit, citation["path"].as_str()?)?,
                    revision: IndexedRevision {
                        index,
                        source_root: None,
                        publication,
                        content_hash: citation["content_hash"].as_str()?.parse().ok()?,
                    },
                })
            })());
        }
    }
    indexed
}

fn span(hit: &Value, path: &str) -> Option<Observation> {
    let citation = &hit["citation"];
    if hit["truncated"] != false || relative_path(path, false).is_err() {
        return None;
    }
    let start = u32::try_from(citation["start_line"].as_u64()?).ok()?;
    let end = u32::try_from(citation["end_line"].as_u64()?).ok()?;
    let location = &citation["location"]["Lines"];
    if location["start"].as_u64()? != u64::from(start)
        || location["end"].as_u64()? != u64::from(end)
    {
        return None;
    }
    let line_sha256: Vec<_> = hit["text"]
        .as_str()?
        .lines()
        .take(MAX_OBSERVED_LINES + 1)
        .map(line_sha256)
        .collect();
    let item = Observation {
        path: path.to_owned(),
        first_line: Some(start),
        last_line: Some(end),
        line_sha256,
    };
    item.valid().then_some(item)
}
