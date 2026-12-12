// SPDX-License-Identifier: Apache-2.0
//! Inert export of retained, already-admitted Workbench reads.
use crate::{
    combined_reads::{COMBINED_READ_SCHEMA, materialize_combined_read, materialize_ranked_origin},
    index_catalog::encoded_size,
    workbench_records::require_unique_json_keys,
};
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    borrow::Cow,
    collections::BTreeSet,
    io::{self, Write},
};

pub const MAX_CAPTURE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_DOCUMENT_BYTES: usize = 12 * 1024 * 1024;
const MAX_PAGES: usize = 128;
const MAX_ROWS: usize = 4096;
const REQUEST_SCHEMA: &str = "airk.workbench.export-request/1";

#[derive(Clone, Copy, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "WorkbenchExportKind")]
pub enum ExportKind {
    Evidence,
    Records,
    Catalog,
}

#[derive(Clone, Copy, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "WorkbenchExportFormat")]
pub enum ExportFormat {
    Json,
    Markdown,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(rename = "WorkbenchExportSelection")]
pub enum Selection {
    Complete,
    Subset {
        filter: String,
        /// Null means all matching rows. An empty list means no selected rows.
        rows: Option<Vec<String>>,
    },
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "WorkbenchExportPage")]
pub struct RetainedPage {
    pub request: Value,
    pub response: Value,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "WorkbenchExportRequest")]
pub struct ExportRequest {
    pub schema: String,
    pub kind: ExportKind,
    pub format: ExportFormat,
    pub selection: Selection,
    pub pages: Vec<RetainedPage>,
}

#[derive(Serialize)]
struct ExportDocument<'a> {
    schema: &'static str,
    kind: ExportKind,
    selection: &'a Selection,
    #[serde(skip_serializing_if = "Option::is_none")]
    complete: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    continuation: Option<Value>,
    loaded_rows: usize,
    omitted_by_filter: usize,
    omitted_by_selection: usize,
    omitted_rows: usize,
    pages: Vec<ExportPage<'a>>,
}

#[derive(Serialize)]
struct ExportPage<'a> {
    request: &'a Value,
    native_payload_omitted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    response: Option<&'a Value>,
    observations: Value,
    rows: Vec<ExportRow>,
}

#[derive(Serialize)]
struct ExportRow {
    id: String,
    result_pointer: String,
    label: String,
    value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    location: Option<Value>,
}

pub fn decode(bytes: &[u8]) -> Result<ExportRequest> {
    ensure!(
        bytes.len() <= MAX_CAPTURE_BYTES,
        "export capture exceeds its byte limit"
    );
    require_unique_json_keys(bytes)?;
    serde_json::from_slice(bytes).context("invalid retained Workbench export request")
}

/// Identical UTF-8 output for the same retained input. No provider, filesystem,
/// scope grant, record mutation or authorization is consulted here.
pub fn render(request: &ExportRequest) -> Result<String> {
    ensure!(
        request.schema == REQUEST_SCHEMA,
        "unknown Workbench export request"
    );
    ensure!(
        (1..=MAX_PAGES).contains(&request.pages.len()),
        "invalid export page count"
    );
    encoded_size(request, MAX_CAPTURE_BYTES)?;
    let (filter, wanted): (String, Option<BTreeSet<&str>>) = match &request.selection {
        Selection::Complete => (String::new(), None),
        Selection::Subset { filter, rows } => {
            ensure!(filter.len() <= 4096, "export filter exceeds its byte limit");
            let wanted = rows
                .as_ref()
                .map(|rows| {
                    let ids: BTreeSet<&str> = rows.iter().map(String::as_str).collect();
                    ensure!(
                        ids.len() == rows.len() && ids.len() <= MAX_ROWS,
                        "invalid export selection"
                    );
                    Ok::<_, anyhow::Error>(ids)
                })
                .transpose()?;
            (filter.trim().to_lowercase(), wanted)
        }
    };

    let continuation = matches!(request.kind, ExportKind::Catalog)
        .then(|| catalog_progress(&request.pages))
        .transpose()?;
    let mut document = ExportDocument {
        schema: "airk.workbench.export-document/1",
        kind: request.kind,
        selection: &request.selection,
        complete: continuation.as_ref().map(Value::is_null),
        continuation,
        loaded_rows: 0,
        omitted_by_filter: 0,
        omitted_by_selection: 0,
        omitted_rows: 0,
        pages: Vec::with_capacity(request.pages.len()),
    };
    let mut loaded_ids = BTreeSet::new();
    let complete = matches!(request.selection, Selection::Complete);
    for (page_index, page) in request.pages.iter().enumerate() {
        ensure!(
            page.request.is_object() && page.response.is_object(),
            "invalid retained page"
        );
        let response = match request.kind {
            ExportKind::Catalog => catalog_response(&page.response)?,
            _ => &page.response,
        };
        let (body, refusal) = native_body(response)?;
        let rows = if refusal.is_some() {
            Vec::new()
        } else {
            rows(&body, request.kind, page_index + 1)?
        };
        document.loaded_rows += rows.len();
        ensure!(
            document.loaded_rows <= MAX_ROWS,
            "export row limit exceeded"
        );
        let mut kept = Vec::new();
        for row in rows {
            ensure!(
                loaded_ids.insert(row.id.clone()),
                "duplicate retained export row"
            );
            if !filter.is_empty() && !matches_filter(&row, &filter) {
                document.omitted_by_filter += 1;
            } else if wanted
                .as_ref()
                .is_some_and(|ids| !ids.contains(row.id.as_str()))
            {
                document.omitted_by_selection += 1;
            } else {
                kept.push(row);
            }
        }
        document.pages.push(ExportPage {
            request: &page.request,
            native_payload_omitted: !complete,
            response: complete.then_some(response),
            observations: observations(&body, refusal),
            rows: kept,
        });
    }
    if let Some(wanted) = wanted {
        ensure!(
            wanted.iter().all(|id| loaded_ids.contains(*id)),
            "selection refers to an unloaded row"
        );
    }
    document.omitted_rows = document.omitted_by_filter + document.omitted_by_selection;
    let mut bytes = DocumentBytes(Vec::new());
    serde_json::to_writer_pretty(&mut bytes, &document)?;
    let json = String::from_utf8(bytes.0)?;
    let out = match request.format {
        ExportFormat::Json => json + "\n",
        ExportFormat::Markdown => {
            let fence_len = json
                .split(|character| character != '`')
                .map(str::len)
                .max()
                .unwrap_or(0);
            let fence = "`".repeat(fence_len.saturating_add(1).max(3));
            let kind = match request.kind {
                ExportKind::Evidence => "evidence",
                ExportKind::Records => "records",
                ExportKind::Catalog => "catalog",
            };
            let omitted = document.omitted_rows;
            format!(
                "# AIRK Workbench {kind}\n\n{} of {} loaded rows exported ({omitted} omitted).\n\n{fence}json\n{json}\n{fence}\n",
                document.loaded_rows - omitted,
                document.loaded_rows
            )
        }
    };
    ensure!(
        out.len() <= MAX_DOCUMENT_BYTES,
        "export document exceeds its byte limit"
    );
    Ok(out)
}

struct DocumentBytes(Vec<u8>);

impl Write for DocumentBytes {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.len().saturating_add(bytes.len()) > MAX_DOCUMENT_BYTES {
            return Err(io::Error::other("export document exceeds its byte limit"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn native_body(response: &Value) -> Result<(Cow<'_, Value>, Option<Cow<'_, Value>>)> {
    if response["ok"] == false || response["kind"] == "transport" || response["status"] == "failure"
    {
        return Ok((
            Cow::Borrowed(response),
            Some(Cow::Owned(refusal_fields(response))),
        ));
    }
    let packet = if response["status"] == "tool_result" {
        &response["result"]
    } else {
        response
    };
    let body = if let Some(body) = packet
        .get("structuredContent")
        .filter(|body| body.is_object())
    {
        Cow::Borrowed(body)
    } else if let Some(text) = packet.pointer("/content/0/text").and_then(Value::as_str) {
        Cow::Owned(serde_json::from_str(text).context("invalid original native tool body")?)
    } else {
        Cow::Borrowed(packet)
    };
    if packet["isError"] == true
        || body["status"] == "refused"
        || body.pointer("/result/reason").is_some()
    {
        let details = refusal_fields(&body);
        return Ok((body, Some(Cow::Owned(details))));
    }
    ensure!(body.is_object(), "invalid native observation");
    Ok((body, None))
}

fn catalog_response(response: &Value) -> Result<&Value> {
    let accepted = match response["kind"].as_str() {
        Some("ok") => true,
        Some("failed") => false,
        _ => return Ok(response),
    };
    let envelope = &response["envelope"];
    ensure!(
        envelope["schema"] == "airk-admin/1"
            && envelope["operation"] == "catalog.page"
            && envelope["ok"] == accepted,
        "invalid retained catalog transport envelope"
    );
    if accepted {
        envelope
            .get("result")
            .filter(|value| value.is_object())
            .context("catalog transport envelope has no result")
    } else {
        Ok(envelope)
    }
}

fn catalog_progress(pages: &[RetainedPage]) -> Result<Value> {
    let mut header: Option<(Value, Value)> = None;
    let mut prior = Value::Null;
    let mut cursors = BTreeSet::new();
    let first = &pages[0].request["catalog_page"]["request"];
    ensure!(
        first["kind"].is_string(),
        "catalog capture lacks its original request"
    );
    for page in pages {
        let request = &page.request["catalog_page"]["request"];
        ensure!(
            request["kind"] == first["kind"]
                && request["index_id"] == first["index_id"]
                && request["project_id"] == first["project_id"]
                && request.get("after") == Some(&prior),
            "catalog page request crossed its accepted scope or cursor"
        );
        let (body, error) = native_body(catalog_response(&page.response)?)?;
        if error.is_some() {
            continue;
        }
        let observed = &body["page"];
        let namespace = &observed["namespace"];
        let revision = &observed["revision"];
        ensure!(
            namespace.is_string() && revision.as_u64().is_some() && observed["items"].is_array(),
            "invalid accepted catalog page"
        );
        if let Some((namespace_before, revision_before)) = &header {
            ensure!(
                !prior.is_null()
                    && namespace_before == namespace
                    && revision_before == revision
                    && &request["expected_catalog_revision"] == revision,
                "catalog namespace or revision changed"
            );
        }
        header = Some((namespace.clone(), revision.clone()));
        let next = observed
            .get("continuation")
            .context("accepted catalog page has no continuation field")?;
        ensure!(
            next.is_null()
                || (&next["namespace"] == namespace
                    && &next["revision"] == revision
                    && cursors.insert(next.to_string())),
            "catalog continuation belongs to another observation"
        );
        prior = next.clone();
    }
    ensure!(header.is_some(), "catalog export has no accepted page");
    Ok(prior)
}

fn refusal_fields(body: &Value) -> Value {
    if let Some(error) = body.get("error") {
        return error.clone();
    }
    let source = body
        .get("result")
        .filter(|value| value.is_object())
        .unwrap_or(body);
    let mut fields = Map::new();
    for key in [
        "kind",
        "status",
        "code",
        "reason",
        "message",
        "retryable",
        "retry_after_ms",
        "required_bytes",
        "ref",
        "continuation",
        "next_cursor",
    ] {
        if let Some(value) = source.get(key) {
            fields.insert(key.into(), value.clone());
        }
    }
    Value::Object(fields)
}

fn rows(body: &Value, kind: ExportKind, page: usize) -> Result<Vec<ExportRow>> {
    if body["schema"] == COMBINED_READ_SCHEMA && matches!(kind, ExportKind::Evidence) {
        return combined_rows(body, page);
    }

    let mut out = Vec::new();
    match kind {
        ExportKind::Catalog => {
            let items = body
                .pointer("/page/items")
                .and_then(Value::as_array)
                .context("invalid catalog rows")?;
            append_rows(&mut out, page, "/page/items", items)?;
        }
        ExportKind::Records => {
            ensure!(
                body["schema"] == crate::workbench_records::reads::READ_WORK_SCHEMA
                    || body["schema"] == crate::workbench_records::reads::READ_WORK_LIST_SCHEMA
                    || body["schema"] == crate::workbench_records::reads::PROJECT_WORK_LIST_SCHEMA,
                "record exports require a native read_work observation"
            );
            if let Some(record) = body
                .pointer("/result/record")
                .filter(|value| value.is_object())
            {
                out.push(row(page, "/result/record", record, None, None));
            } else if let Some(records) = body.pointer("/result/records").and_then(Value::as_array)
            {
                append_rows(&mut out, page, "/result/records", records)?;
            }
        }
        ExportKind::Evidence => {
            if body["schema"] == crate::changes::review::RESULT_SCHEMA {
                let files = body["files"].as_array().context("invalid review rows")?;
                append_rows(&mut out, page, "/files", files)?;
                return Ok(out);
            }
            for field in ["hits", "results", "facts", "spans"] {
                if let Some(values) = body[field].as_array() {
                    append_rows(&mut out, page, &format!("/{field}"), values)?;
                }
            }
        }
    }
    Ok(out)
}

fn append_rows(
    out: &mut Vec<ExportRow>,
    page: usize,
    pointer: &str,
    values: &[Value],
) -> Result<()> {
    ensure!(
        out.len().saturating_add(values.len()) <= MAX_ROWS,
        "export page row limit exceeded"
    );
    for (offset, value) in values.iter().enumerate() {
        out.push(row(page, &format!("{pointer}/{offset}"), value, None, None));
    }
    Ok(())
}

fn combined_rows(body: &Value, page: usize) -> Result<Vec<ExportRow>> {
    // Preserve the original delivery and expand verified native metadata in
    // the derived row view only.
    let logical = materialize_combined_read(body)?;
    let mut out = Vec::new();
    if let Some(members) = body
        .pointer("/agent_evidence/members")
        .and_then(Value::as_array)
    {
        for (member, observation) in members.iter().enumerate() {
            if let Some(locations) = observation["locations"].as_array() {
                ensure!(
                    out.len().saturating_add(locations.len()) <= MAX_ROWS,
                    "export page row limit exceeded"
                );
                for (offset, location) in locations.iter().enumerate() {
                    let address = format!("/agent_evidence/members/{member}/locations/{offset}");
                    let rank =
                        json!({"index_id":observation["index_id"],"origin":location["origin"]});
                    out.push(combined_row(
                        body, &logical, page, &address, &rank, location,
                    )?);
                }
            }
        }
    } else {
        let ranking = body["ranking"]
            .as_array()
            .context("native combined ranking is missing")?;
        for (offset, rank) in ranking.iter().enumerate() {
            let address = format!("/ranking/{offset}");
            out.push(combined_row(body, &logical, page, &address, rank, rank)?);
        }
    }
    Ok(out)
}

fn combined_row(
    body: &Value,
    logical: &Value,
    page: usize,
    id: &str,
    origin: &Value,
    location: &Value,
) -> Result<ExportRow> {
    let pointer = location["result_pointer"]
        .as_str()
        .context("native row lacks a result pointer")?;
    let matched = pointer
        .strip_prefix("/members/")
        .and_then(|tail| tail.split_once("/result/"))
        .and_then(|(index, rest)| index.parse::<usize>().ok().map(|n| (n, rest)))
        .context("row points outside a native member response")?;
    let member = logical["members"]
        .get(matched.0)
        .context("row names an unloaded member")?;
    ensure!(
        member["index_id"] == origin["index_id"] && member["outcome"] == "complete",
        "row names a different or incomplete member"
    );
    let target = logical
        .pointer(pointer)
        .or_else(|| {
            // A tool's compact representation may lack its zero-copy wrapper in
            // the materialized view. Resolve only the exact member payload path.
            let payload_path = matched
                .1
                .strip_prefix("structuredContent/")
                .unwrap_or(matched.1);
            member["result"]
                .pointer(&format!("/{payload_path}"))
                .or_else(|| {
                    member["result"]["structuredContent"].pointer(&format!("/{payload_path}"))
                })
        })
        .context("native row pointer is unresolved")?;
    let qualified = serde_json::to_value(materialize_ranked_origin(body, origin)?)?;
    let mut exported = row(page, id, target, Some(qualified), Some(location.clone()));
    exported.result_pointer = pointer.into();
    Ok(exported)
}

fn row(
    page: usize,
    pointer: &str,
    value: &Value,
    origin: Option<Value>,
    location: Option<Value>,
) -> ExportRow {
    let label = ["title", "name", "path", "id"]
        .into_iter()
        .find_map(|field| value[field].as_str())
        .or_else(|| value.pointer("/value/name").and_then(Value::as_str))
        .or_else(|| value.pointer("/value/id").and_then(Value::as_str))
        .or_else(|| value.pointer("/record/title").and_then(Value::as_str))
        .or_else(|| value.pointer("/ref/id").and_then(Value::as_str))
        .or_else(|| {
            origin
                .as_ref()
                .and_then(|origin| origin["source_relative_path"].as_str())
        })
        .unwrap_or(pointer)
        .to_owned();
    ExportRow {
        id: format!("{page}:{pointer}"),
        result_pointer: pointer.into(),
        label,
        value: value.clone(),
        origin,
        location,
    }
}

fn matches_filter(row: &ExportRow, filter: &str) -> bool {
    row.label.to_lowercase().contains(filter)
        || row.id.to_lowercase().contains(filter)
        || row
            .origin
            .as_ref()
            .and_then(|origin| origin["source_relative_path"].as_str())
            .is_some_and(|path| path.to_lowercase().contains(filter))
        || [
            "/citation/path",
            "/locator/source_relative_path",
            "/value/id",
            "/value/name",
        ]
        .into_iter()
        .filter_map(|pointer| row.value.pointer(pointer).and_then(Value::as_str))
        .any(|path| path.to_lowercase().contains(filter))
}

fn observations(body: &Value, refusal: Option<Cow<'_, Value>>) -> Value {
    fn fields(body: &Value) -> Map<String, Value> {
        // These qualify the delivery or page as a whole. Exclude row payloads
        // and any verification receipt for unselected saved sources.
        let keys = [
            "schema",
            "status",
            "outcome",
            "is_error",
            "index_id",
            "index_name",
            "namespace",
            "revision",
            "project_id",
            "ref",
            "selection",
            "scope_identity",
            "read_scope",
            "scope_observation",
            "effective_budget",
            "operation",
            "admitted_source_root_ids",
            "reasons",
            "publication",
            "publication_vector",
            "allocation",
            "partial",
            "truncated",
            "cutoff",
            "coverage",
            "delivery_observation",
            "limit",
            "limits",
            "bounds",
            "max_bytes",
            "cursor",
            "next_cursor",
            "continuation",
            "continuation_unavailable",
            "reason",
            "error",
            "retryable",
            "retry_after_ms",
            "disclosure",
            "requested_count",
            "omitted_count",
            "warnings",
            "completeness",
        ];
        keys.into_iter()
            .filter_map(|key| body.get(key).map(|value| (key.into(), value.clone())))
            .collect()
    }
    let mut data = fields(body);
    if body["schema"] == crate::changes::review::RESULT_SCHEMA {
        let review_fields = [
            "input_source",
            "dirty_buffers",
            "candidate_basis",
            "tests_executed",
            "test_path_pattern",
            "view",
            "offset",
            "total",
            "next_offset",
            "read_errors",
        ];
        data.extend(
            review_fields
                .into_iter()
                .filter_map(|key| body.get(key).map(|value| (key.into(), value.clone()))),
        );
    }
    for key in ["result", "page"] {
        if let Some(inner) = body.get(key).filter(|value| value.is_object()) {
            let value = fields(inner);
            if !value.is_empty() {
                data.insert(key.into(), Value::Object(value));
            }
        }
    }
    if let Some(members) = body["members"].as_array() {
        let members: Vec<_> = members
            .iter()
            .map(|member| {
                let mut details = fields(member);
                if let Ok((body, refusal)) = native_body(&member["result"]) {
                    let mut summary = fields(&body);
                    if let Some(error) = refusal {
                        summary.insert("refusal".into(), error.into_owned());
                    }
                    details.insert("result_observations".into(), Value::Object(summary));
                }
                Value::Object(details)
            })
            .collect();
        data.insert("members".into(), json!(members));
    }
    if let Some(agent) = body.get("agent_evidence").filter(|value| value.is_object()) {
        let mut evidence = fields(agent);
        if let Some(members) = agent["members"].as_array() {
            evidence.insert(
                "members".into(),
                json!(members.iter().map(fields).collect::<Vec<_>>()),
            );
        }
        data.insert("agent_evidence".into(), Value::Object(evidence));
    }
    if let Some(error) = refusal {
        data.insert("refusal".into(), error.into_owned());
    }
    Value::Object(data)
}
