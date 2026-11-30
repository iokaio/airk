// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::hook::{PromptDetector, extract_prompt_with_detectors, line_sha256};
use std::sync::atomic::AtomicBool;

const REVISION: &str = "airk-r1:04040404040404040404040404040404:7:0505050505050505050505050505050505050505050505050505050505050505";
const TYPES: &str = "src/types.rs";
const CAPTURE: &str = "src/capture.rs";
const CANARY: &str = "SECRET_N5_CANARY";

const TYPES_TEXT: &str = "use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestFileRequest {
    pub filename: String,
    pub media_type: String,
    pub content_base64: String,
    #[serde(default, skip_serializing_if = \"Option::is_none\")]
    pub sha256: Option<String>,
}

pub struct Other {
    pub content_base64: String,
}
";

// The request capture keeps a small body whole and hashes only an over-cap one; the only
// redaction marker is on the response path.
const CAPTURE_TEXT: &str = r#"pub fn capture_request(state: &State, req: &IngestFileRequest, cap: usize) {
    let content = req.content_base64.clone();
    let request = if content.len() <= cap {
        json!({ "content_base64": content })
    } else {
        json!({ "sha256": request_hash(&content), "bytes_len": content.len() })
    };
    let result = sqlx::query(
        "INSERT INTO interactions
           (tenant_id, uid, request, response)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(&state.tenant)
    .bind(&request)
    .execute(&state.pool);
    drop(result);
}

pub fn capture_response(state: &State, body: &Value, redact: bool) {
    let stored = if redact { redacted(body) } else { body.clone() };
    tracing::debug!(bytes = stored.to_string().len(), "SECRET_N5_CANARY");
}
"#;

const POSITIVE: &str = "Data-handling path (completed read)
Field: IngestFileRequest.content_base64 declared at `src/types.rs:7`.
Sink: SQL INSERT into interactions at `src/capture.rs:8`, in capture_request (`src/capture.rs:1`).
  On this path: no redaction on this path.
  Redaction at `src/capture.rs:6` is on a different path and does not cover this sink.
  Redaction at `src/capture.rs:20` is on a different path and does not cover this sink.
Condition: traced syntactically through 1 reading function(s) that the index's use list names, with typed receivers only; uses the index did not list, calls into other functions, whole-body captures and retention after storage are not traced.";

const PROMPT: &str = "Review whether `IngestFileRequest.content_base64` is redacted before it is stored in the audit table.";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn observed(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: text
            .split('\n')
            .skip((first - 1) as usize)
            .take((last - first + 1) as usize)
            .map(line_sha256)
            .collect(),
    }
}

fn field(prompt: &str) -> Field {
    let (_, clues) = extract_prompt_with_detectors(prompt, &[PromptDetector::DataHandling]);
    Field::parse(clues.data_handling_field().unwrap()).unwrap()
}

/// An index reply listing uses as `(path, line, enclosing name, start, end)`.
fn reply(query: &str, uses: &[(&str, u32, &str, u32, u32)]) -> serde_json::Value {
    let results: Vec<serde_json::Value> = uses
        .iter()
        .map(|(path, line, name, start, end)| {
            json!({"path": path, "line": line, "kind": "uses", "role": "source", "name": name,
                   "range": {"start": start, "end": end}, "live": "current"})
        })
        .collect();
    json!({"schema": FIND_SCHEMA, "query": query, "kind": "uses", "revision": REVISION,
           "outcome": "found", "total": results.len(), "dropped": 0, "results": results})
}

fn uses(value: serde_json::Value) -> Option<Uses> {
    uses_of(serde_json::from_value(value).unwrap(), "content_base64")
}

fn listed(rows: &[(&str, u32, &str, u32, u32)]) -> Uses {
    uses(reply("content_base64", rows)).unwrap()
}

fn limits() -> ScanLimits {
    ScanLimits {
        matches: MAX_WORK,
        bytes: MAX_TOTAL_BYTES as usize,
    }
}

/// The declaration read, the trace and the guarded rendering, as the hook runs them.
fn review_with(
    root: &Path,
    field: &Field,
    read: (u32, u32),
    uses: &Uses,
    limits: ScanLimits,
    bytes: usize,
) -> Option<String> {
    let cancel = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancel, None), limits);
    let text = std::fs::read_to_string(root.join(TYPES)).unwrap();
    let declaration = prepare(
        root,
        field,
        &[observed(TYPES, &text, read.0, read.1)],
        &budget,
    )?;
    let mut evidence =
        Evidence::open(root, budget.token(), read_limits(1 + MAX_READER_FILES)).ok()?;
    let traced = trace(&mut evidence, &budget, field, &declaration, uses)?;
    let fact = render(field, &declaration, uses, &traced, bytes, false)?;
    let verified = fact.finish(evidence.verify_cited(root)?)?;
    Some(verified.into_text())
}

fn review(root: &Path, field: &Field, read: (u32, u32), uses: &Uses) -> Option<String> {
    review_with(root, field, read, uses, limits(), 1_600)
}

fn tree(capture: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), TYPES, TYPES_TEXT);
    put(root.path(), CAPTURE, capture);
    root
}

fn capture_uses() -> Uses {
    listed(&[
        (TYPES, 7, "IngestFileRequest", 4, 10),
        (CAPTURE, 2, "capture_request", 1, 17),
    ])
}

#[test]
fn data_sinks_public_positive_reaches_the_audit_insert_with_redaction_only_elsewhere() {
    let root = tree(CAPTURE_TEXT);
    let text = review(root.path(), &field(PROMPT), (1, 10), &capture_uses()).unwrap();
    assert_eq!(text, POSITIVE);
    assert!(!text.contains(CANARY));
}

#[test]
fn data_sinks_public_control_handler_read_without_a_closed_set_sink_adds_nothing() {
    let handler = r#"pub async fn ingest_one(store: &Store, file: &IngestFileRequest) -> Result<Stored, Error> {
    let bytes = STANDARD.decode(file.content_base64.trim())?;
    if bytes.is_empty() {
        tracing::warn!(filename = %file.filename, "empty file content");
    }
    store.put_source(&file.media_type, &bytes).await
}
"#;
    let root = tree(handler);
    let only = listed(&[(CAPTURE, 2, "ingest_one", 1, 7)]);
    assert_eq!(review(root.path(), &field(PROMPT), (1, 10), &only), None);
    // A read range that does not contain the declaration is not the field's declaration read.
    let root = tree(CAPTURE_TEXT);
    assert_eq!(
        review(root.path(), &field(PROMPT), (1, 3), &capture_uses()),
        None
    );
}

#[test]
fn data_sinks_disabled_switch_and_non_rust_reads_are_not_eligible() {
    let mut settings = AssistSettings::default();
    let read = [observed(TYPES, TYPES_TEXT, 1, 10)];
    assert!(!settings.fact_data_sinks);
    assert!(!eligible(&settings, &read));
    settings.fact_data_sinks = true;
    assert!(eligible(&settings, &read));
    assert!(!eligible(
        &settings,
        &[observed("docs/guide.md", "x\n", 1, 1)]
    ));
    // With the detector off the prompt carries no task payload at all.
    let (_, clues) = extract_prompt_with_detectors(PROMPT, &[]);
    assert_eq!(clues.data_handling_field(), None);
}

#[test]
fn data_sinks_mixed_raw_and_redacted_inputs_are_not_redacted() {
    let capture = r#"fn audit(req: &IngestFileRequest) {
    tracing::info!(digest = %mask(&req.content_base64), raw = %req.content_base64);
    tracing::info!(digest = %mask(&req.content_base64));
}
"#;
    let root = tree(capture);
    let text = review(
        root.path(),
        &field(PROMPT),
        (1, 10),
        &listed(&[(CAPTURE, 2, "audit", 1, 4)]),
    )
    .unwrap();
    assert!(
        text.contains("Sink: log tracing::info! at `src/capture.rs:2`, in audit (`src/capture.rs:1`).\n  On this path: no redaction on this path.\n"),
        "{text}"
    );
    assert!(
        text.contains("Sink: log tracing::info! at `src/capture.rs:3`, in audit (`src/capture.rs:1`).\n  On this path: every value reaching the sink passed the redaction call at `src/capture.rs:3`.\n"),
        "{text}"
    );
}

#[test]
fn data_sinks_reassignment_and_discarded_redaction_leave_the_value_raw() {
    let capture = r#"fn audit(req: &IngestFileRequest) {
    let mut value = mask(&req.content_base64);
    value = req.content_base64.clone();
    tracing::info!(v = %value);
    let other = mask(&req.content_base64);
    tracing::info!(v = %other);
    let plain = req.content_base64.clone();
    plain.mask();
    tracing::info!(v = %plain);
    let mut cut = req.content_base64.clone();
    cut.truncate(8);
    tracing::info!(v = %cut);
}
"#;
    let root = tree(capture);
    let text = review_with(
        root.path(),
        &field(PROMPT),
        (1, 10),
        &listed(&[(CAPTURE, 2, "audit", 1, 13)]),
        limits(),
        8_192,
    )
    .unwrap();
    let block = |line: u32| {
        let start = text
            .find(&format!("`src/capture.rs:{line}`, in audit"))
            .unwrap();
        text[start..].lines().nth(1).unwrap().to_owned()
    };
    assert_eq!(
        block(4),
        "  On this path: no redaction on this path.",
        "{text}"
    );
    assert!(
        block(6).contains("redaction call at `src/capture.rs:5`"),
        "{text}"
    );
    assert_eq!(
        block(9),
        "  On this path: no redaction on this path.",
        "{text}"
    );
    assert!(
        block(12).contains("redaction call at `src/capture.rs:11`"),
        "{text}"
    );
}

#[test]
fn data_sinks_require_a_typed_receiver_for_the_named_struct() {
    let capture = r#"fn other(req: &Other) {
    tracing::info!(v = %req.content_base64);
}

fn loose(req: Box<IngestFileRequest>) {
    tracing::info!(v = %req.content_base64);
}
"#;
    let root = tree(capture);
    let both = listed(&[(CAPTURE, 2, "other", 1, 3), (CAPTURE, 6, "loose", 5, 7)]);
    assert_eq!(review(root.path(), &field(PROMPT), (1, 10), &both), None);
}

#[test]
fn data_sinks_serde_skip_applies_only_to_a_whole_struct_serialization() {
    let types = TYPES_TEXT.replace(
        "    pub content_base64: String,\n    #[serde(default",
        "    #[serde(skip)]\n    pub content_base64: String,\n    #[serde(default",
    );
    let capture = r#"fn audit(req: &IngestFileRequest) {
    let body = serde_json::to_string(&req).unwrap();
    std::fs::write("audit.json", &body).unwrap();
    println!("{}", req.content_base64);
}
"#;
    let root = tree(capture);
    put(root.path(), TYPES, &types);
    let text = review(
        root.path(),
        &field(PROMPT),
        (1, 11),
        &listed(&[(CAPTURE, 4, "audit", 1, 5)]),
    )
    .unwrap();
    assert!(
        text.contains("Sink: serialization serde_json::to_string at `src/capture.rs:2`, serializing the whole IngestFileRequest, in audit (`src/capture.rs:1`).\n  The serde skip at `src/types.rs:7` omits the field from this serialization.\n"),
        "{text}"
    );
    // The serialized result does not carry the skipped field to the file write.
    assert!(!text.contains("file write"), "{text}");
    assert!(
        text.contains("Sink: log println! at `src/capture.rs:4`, in audit (`src/capture.rs:1`).\n  On this path: no redaction on this path.\n  The serde skip at `src/types.rs:7` applies to serializing the whole struct only and does not cover this sink.\n"),
        "{text}"
    );
    assert!(!text.contains("audit.json"));
}

#[test]
fn data_sinks_sql_needs_a_query_call_with_the_value_bound() {
    let capture = r#"fn audit(req: &IngestFileRequest, pool: &Pool) {
    tracing::info!(sql = "INSERT INTO records (content_base64)", v = %req.content_base64);
    let fixed = sqlx::query("INSERT INTO records (content_base64) VALUES ($1)").bind("constant").execute(pool);
    let stored = sqlx::query("UPDATE records SET content_base64 = $1").bind(&req.content_base64).execute(pool);
}
"#;
    let root = tree(capture);
    let text = review(
        root.path(),
        &field(PROMPT),
        (1, 10),
        &listed(&[(CAPTURE, 2, "audit", 1, 5)]),
    )
    .unwrap();
    assert!(
        text.contains("Sink: log tracing::info! at `src/capture.rs:2`"),
        "{text}"
    );
    assert!(!text.contains("records at `src/capture.rs:2`"), "{text}");
    assert!(!text.contains("`src/capture.rs:3`"), "{text}");
    assert!(
        text.contains(
            "Sink: SQL UPDATE of records (a column named like the field) at `src/capture.rs:4`"
        ),
        "{text}"
    );
}

#[test]
fn data_sinks_fail_open_on_stale_cut_or_changed_evidence() {
    let root = tree(CAPTURE_TEXT);
    let request = field(PROMPT);
    let mut moved = reply("content_base64", &[(CAPTURE, 2, "capture_request", 1, 17)]);
    moved["results"][0]["live"] = json!("moved");
    assert_eq!(uses(moved), None);
    let mut cut = reply("content_base64", &[(CAPTURE, 2, "capture_request", 1, 17)]);
    cut["limit_reached"] = json!("time");
    assert_eq!(uses(cut), None);
    let mut revision = reply("content_base64", &[(CAPTURE, 2, "capture_request", 1, 17)]);
    revision["revision"] = json!("index:1");
    assert_eq!(uses(revision), None);
    // An indexed use line that no longer holds a typed read of the field.
    let stale = listed(&[(CAPTURE, 3, "capture_request", 1, 17)]);
    assert_eq!(review(root.path(), &request, (1, 10), &stale), None);
    // Returned hashes that no longer match the file.
    let cancel = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancel, None), limits());
    let changed = observed(TYPES, &TYPES_TEXT.replace("filename", "file_name"), 1, 10);
    assert_eq!(prepare(root.path(), &request, &[changed], &budget), None);
    // A reader file that has gone.
    std::fs::remove_file(root.path().join(CAPTURE)).unwrap();
    assert_eq!(
        review(root.path(), &request, (1, 10), &capture_uses()),
        None
    );
    // Cancellation.
    let cancelled = AtomicBool::new(true);
    let stopped = ScanBudget::new(StopToken::new(&cancelled, None), limits());
    assert_eq!(
        prepare(
            root.path(),
            &request,
            &[observed(TYPES, TYPES_TEXT, 1, 10)],
            &stopped
        ),
        None
    );
}

#[test]
fn data_sinks_over_bound_readers_files_and_work_add_nothing() {
    let root = tree(CAPTURE_TEXT);
    let request = field(PROMPT);
    let mut many = String::new();
    let mut rows = Vec::new();
    for n in 0..7u32 {
        many.push_str(&format!(
            "fn read_{n}(r: &IngestFileRequest) {{\n    tracing::info!(len = %r.content_base64);\n}}\n"
        ));
        rows.push((format!("read_{n}"), 3 * n + 1, 3 * n + 3));
    }
    put(root.path(), "src/many.rs", &many);
    let rows: Vec<(&str, u32, &str, u32, u32)> = rows
        .iter()
        .map(|(name, start, end)| ("src/many.rs", start + 1, name.as_str(), *start, *end))
        .collect();
    assert_eq!(review(root.path(), &request, (1, 10), &listed(&rows)), None);
    let six = review(root.path(), &request, (1, 10), &listed(&rows[..6])).unwrap();
    assert!(six.contains("through 6 reading function(s)"), "{six}");
    // A full page of uses, or uses in more than eight files, is over the bound.
    let page: Vec<(String, u32)> = (0..32u32)
        .map(|n| (format!("src/f{n}.rs"), n + 1))
        .collect();
    let page_rows: Vec<(&str, u32, &str, u32, u32)> = page
        .iter()
        .map(|(p, l)| (p.as_str(), *l, "f", 1, 40))
        .collect();
    assert_eq!(uses(reply("content_base64", &page_rows)), None);
    assert_eq!(uses(reply("content_base64", &page_rows[..9])), None);
    // An exhausted work budget delivers nothing.
    let starved = ScanLimits {
        matches: 2,
        bytes: MAX_TOTAL_BYTES as usize,
    };
    assert_eq!(
        review_with(
            root.path(),
            &request,
            (1, 10),
            &capture_uses(),
            starved,
            1_600
        ),
        None
    );
    // A declaration file over the 128 KiB read bound.
    let large = format!("{TYPES_TEXT}//{}", "x".repeat(128 * 1024));
    put(root.path(), TYPES, &large);
    assert_eq!(
        review(root.path(), &request, (1, 10), &capture_uses()),
        None
    );
}

#[test]
fn data_sinks_secret_canary_and_credential_names_never_render() {
    let capture = r#"fn password_reset(req: &IngestFileRequest) {
    tracing::info!(value = %req.content_base64, "SECRET_N5_CANARY");
}

fn store_row(req: &IngestFileRequest, pool: &Pool) {
    let raw = req.content_base64.clone();
    sqlx::query("UPDATE secret_vault SET content_base64 = $1 WHERE note = 'SECRET_N5_CANARY'").bind(&raw).execute(pool);
}
"#;
    let root = tree(capture);
    let both = listed(&[
        (CAPTURE, 2, "password_reset", 1, 3),
        (CAPTURE, 6, "store_row", 5, 8),
    ]);
    let text = review(root.path(), &field(PROMPT), (1, 10), &both);
    for forbidden in [CANARY, "password", "secret", "$1", "WHERE", "note"] {
        assert!(
            text.as_deref().is_none_or(|t| !t.contains(forbidden)),
            "{forbidden}\n{text:?}"
        );
    }
    assert_eq!(Field::parse("Login.password_hash"), None);
    assert_eq!(Field::parse("ApiSecret.value"), None);
}

#[test]
fn data_sinks_module_has_no_evaluation_repository_literals() {
    let forbidden = [
        concat!("muna", "rium"),
        concat!("MUNA", "RIUM"),
        concat!("ask", "thefiles"),
    ];
    for source in [include_str!("../data_sinks.rs"), include_str!("tests.rs")] {
        for name in forbidden {
            assert!(!source.contains(name), "{name}");
        }
    }
}
