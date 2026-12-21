// SPDX-License-Identifier: Apache-2.0
//! Translate AIRK result envelopes into neutral hook observations.

use airk_core::{
    agent_assist::{
        hook::{
            EvidenceSource, IndexedObservation, IndexedRevision, MAX_EVENT_PATHS,
            MAX_OBSERVED_LINES, Observation, ToolEvidence, ToolKind, line_sha256,
        },
        tools::RELATED_SCHEMA,
    },
    combined_reads::materialize_ranked_origin,
    evidence_read::SEARCH_VERSION,
    index_catalog::IndexId,
    index_catalog::relative_path,
    tool_names,
};
use serde_json::Value;
use std::borrow::Cow;

pub(super) fn indexed_result_kind(name: &str) -> Option<ToolKind> {
    match tool_names::operation(name) {
        "search" | "find_code" | "related_code" => Some(ToolKind::Search),
        "read" | "read_file" => Some(ToolKind::Read),
        _ => None,
    }
}

/// Project only data from a known AIRK tool's actual response. The caller associates the
/// response with its MCP or CLI invocation. The service subsequently verifies working bytes.
pub fn project_indexed_result(name: &str, response: &Value) -> Option<ToolEvidence> {
    let tool = indexed_result_kind(name)?;
    if response["isError"] == true
        || response["is_error"] == true
        || response.get("error").is_some()
    {
        return None;
    }
    let body = body(response)?;
    if body.get("error").is_some() {
        return None;
    }
    let (source, indexed) = match tool_names::operation(name) {
        "find_code" => (EvidenceSource::AirkLocations, found(&body)),
        "related_code" => (EvidenceSource::AirkLocations, related(&body)),
        _ if tool == ToolKind::Read => (EvidenceSource::AirkRead, entries(&body, tool)),
        _ => (EvidenceSource::AirkSearch, entries(&body, tool)),
    };
    (!indexed.is_empty()).then_some(ToolEvidence { source, indexed })
}

fn body(response: &Value) -> Option<Cow<'_, Value>> {
    if let Some(body) = response
        .get("structuredContent")
        .filter(|body| body.is_object())
    {
        return Some(Cow::Borrowed(body));
    }
    if response.get("hits").is_some()
        || response.get("ranking").is_some()
        || matches!(
            response["schema"].as_str(),
            Some(SEARCH_VERSION | RELATED_SCHEMA)
        )
    {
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

fn singleton(body: &Value) -> Option<IndexId> {
    let [index] = body
        .pointer("/read_scope/index_ids")?
        .as_array()?
        .as_slice()
    else {
        return None;
    };
    index.as_str()?.parse().ok()
}

/// The files a `find_code` reply names. Each row carries its own index, folder
/// and publication, and no text whose lines could be verified.
fn found(body: &Value) -> Vec<IndexedObservation> {
    if body["schema"] != SEARCH_VERSION {
        return Vec::new();
    }
    let rows = body.pointer("/result/output/results");
    locations(
        rows.and_then(Value::as_array).into_iter().flatten(),
        |row| {
            let at = &row["at"];
            Some((
                at["path"].as_str()?,
                IndexedRevision {
                    index: at["index_id"].as_str()?.parse().ok()?,
                    source_root: Some(at["source_root_id"].as_str()?.parse().ok()?),
                    publication: row["revision"].as_str()?.parse().ok()?,
                    content_hash: None,
                },
            ))
        },
    )
}

fn related(body: &Value) -> Vec<IndexedObservation> {
    if body["schema"] != RELATED_SCHEMA || body["outcome"] != "found" {
        return Vec::new();
    }
    let Some((index, publication)) = singleton(body).zip(
        body["revision"]
            .as_str()
            .and_then(|token| token.parse().ok()),
    ) else {
        return Vec::new();
    };
    let rows = body
        .get("target")
        .into_iter()
        .chain(body["locations"].as_array().into_iter().flatten());
    locations(rows, |row| {
        Some((
            row["path"].as_str()?,
            IndexedRevision {
                index,
                source_root: None,
                publication,
                content_hash: None,
            },
        ))
    })
}

fn locations<'a>(
    rows: impl Iterator<Item = &'a Value>,
    read: impl Fn(&'a Value) -> Option<(&'a str, IndexedRevision)>,
) -> Vec<IndexedObservation> {
    let mut indexed = Vec::new();
    for (path, revision) in rows.take(MAX_EVENT_PATHS).filter_map(read) {
        if relative_path(path, false).is_err() {
            continue;
        }
        let item = IndexedObservation {
            observation: Observation {
                path: path.to_owned(),
                first_line: None,
                last_line: None,
                line_sha256: Vec::new(),
            },
            revision,
        };
        if item.observation.valid() && !indexed.contains(&item) {
            indexed.push(item);
        }
    }
    indexed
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
                        content_hash: Some(hash),
                    },
                })
            })());
        }
    } else if let Some(hits) = body["hits"].as_array() {
        // The native singleton response reports the selected index outside each hit.
        let Some(index) = singleton(body) else {
            return indexed;
        };
        let read = &body["read"];
        if tool == ToolKind::Read && (read["status"] != "content" || read["historical"] == true) {
            return indexed;
        }
        let publication = &read["publication"];
        let factored = publication.as_object().is_some_and(|fields| {
            fields.len() == 1
                && fields
                    .get("ref")
                    .is_some_and(|reference| reference == "publication")
        });
        let publication = if tool == ToolKind::Read && !factored {
            publication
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
                        content_hash: Some(citation["content_hash"].as_str()?.parse().ok()?),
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
