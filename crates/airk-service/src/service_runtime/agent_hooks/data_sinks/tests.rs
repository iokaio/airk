// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::{
    hook::{PromptDetector, extract_prompt_with_detectors, line_sha256},
    tools::FIND_SCHEMA,
};
use std::sync::atomic::AtomicBool;

const REVISION: &str = "airk-r1:04040404040404040404040404040404:7:0505050505050505050505050505050505050505050505050505050505050505";
const TYPES: &str = "records/src/lib.rs";
const CAPTURE: &str = "service/src/capture.rs";
const CANARY: &str = "SECRET_N5_CANARY";

// Synthetic names: an upload request whose encoded body may reach an audit table.
const TYPES_TEXT: &str = "use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadRequest {
    pub filename: String,
    pub media_type: String,
    pub body_base64: String,
    #[serde(default, skip_serializing_if = \"Option::is_none\")]
    pub sha256: Option<String>,
}

pub struct Other {
    pub body_base64: String,
}
";

// The request capture keeps a small body whole and hashes only an over-cap one; the response
// path has its own redaction-named call.
const CAPTURE_TEXT: &str = r#"use records::UploadRequest;

pub async fn capture_request(state: &State, req: &UploadRequest, cap: usize) {
    let content = req.body_base64.clone();
    let request = if content.len() <= cap {
        json!({ "body_base64": content })
    } else {
        json!({ "sha256": request_hash(&content), "bytes_len": content.len() })
    };
    sqlx::query(
        "INSERT INTO audit_log
           (tenant_id, uid, request, response)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(&state.tenant)
    .bind(&request)
    .execute(&state.pool)
    .await;
}

pub fn capture_response(state: &State, body: &Value, redact: bool) {
    let stored = if redact { redacted(body) } else { body.clone() };
    tracing::debug!(bytes = stored.to_string().len(), "SECRET_N5_CANARY");
}
"#;

const POSITIVE: &str = "Data-handling path (completed read)
Field: UploadRequest.body_base64 declared at `records/src/lib.rs:7`.
Sink: SQL INSERT into audit_log at `service/src/capture.rs:10`, in capture_request (`service/src/capture.rs:3`).
  On this path: raw.
Condition: traced syntactically through 1 reading function(s) that the index's complete use list names, with receivers whose type path resolves to the struct; calls into other functions, whole-body captures and retention after storage are not traced.";

const PROMPT: &str = "Review whether `UploadRequest.body_base64` is redacted before it is stored in the audit table.";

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
    let cancel = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancel, None), limits());
    uses_of(
        &serde_json::from_value(value).unwrap(),
        "body_base64",
        &budget,
    )
}

fn listed(rows: &[(&str, u32, &str, u32, u32)]) -> Uses {
    uses(reply("body_base64", rows)).unwrap()
}

fn limits() -> ScanLimits {
    ScanLimits {
        matches: MAX_WORK,
        bytes: MAX_TOTAL_BYTES as usize,
    }
}

/// The declaration read, the trace and the guarded rendering, as the hook runs them: one budget,
/// with the second stage continuing what the first left.
fn review_with(
    root: &Path,
    field: &Field,
    read: (u32, u32),
    uses: &Uses,
    limits: ScanLimits,
    bytes: usize,
) -> Option<String> {
    review_source(root, field, (TYPES, read.0, read.1), uses, limits, bytes)
}

fn review_source(
    root: &Path,
    field: &Field,
    read: (&str, u32, u32),
    uses: &Uses,
    limits: ScanLimits,
    bytes: usize,
) -> Option<String> {
    let cancel = AtomicBool::new(false);
    let first = ScanBudget::new(StopToken::new(&cancel, None), limits);
    let (path, first_line, last_line) = read;
    let text = std::fs::read_to_string(root.join(path)).unwrap();
    let declaration = prepare(
        root,
        field,
        &[observed(path, &text, first_line, last_line)],
        &first,
    )?;
    let budget = ScanBudget::new(StopToken::new(&cancel, None), first.remaining());
    let mut evidence =
        Evidence::open(root, budget.token(), read_limits(1 + MAX_READER_FILES)).ok()?;
    let traced = trace(&mut evidence, &budget, field, &declaration, uses)?;
    let fact = render(field, &declaration, uses, &traced, bytes, false, &budget)?;
    let verified = fact.finish(evidence.verify_cited(root)?)?;
    Some(verified.into_text())
}

fn review(root: &Path, field: &Field, read: (u32, u32), uses: &Uses) -> Option<String> {
    review_with(root, field, read, uses, limits(), 4_096)
}

fn tree(capture: &str) -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), TYPES, TYPES_TEXT);
    put(root.path(), CAPTURE, capture);
    root
}

fn capture_uses() -> Uses {
    listed(&[
        (TYPES, 7, "UploadRequest", 4, 10),
        (CAPTURE, 4, "capture_request", 3, 19),
    ])
}

/// One reader `audit` in the capture file, after the import, with `body` as its body lines.
fn audit(signature: &str, body: &str) -> (String, Uses) {
    let text = format!("use records::UploadRequest;\n\nfn audit({signature}) {{\n{body}}}\n");
    let end = text.lines().count() as u32;
    let lines: Vec<u32> = text
        .lines()
        .enumerate()
        .filter(|(i, line)| *i >= 3 && line.contains(".body_base64"))
        .map(|(i, _)| i as u32 + 1)
        .collect();
    let rows: Vec<(&str, u32, &str, u32, u32)> = lines
        .iter()
        .map(|line| (CAPTURE, *line, "audit", 3, end))
        .collect();
    let uses = listed(&rows);
    (text, uses)
}

fn audit_review(signature: &str, body: &str) -> Option<String> {
    let (text, uses) = audit(signature, body);
    let root = tree(&text);
    review(root.path(), &field(PROMPT), (1, 10), &uses)
}

#[test]
fn data_sinks_public_positive_reaches_the_audit_insert_with_redaction_only_in_another_branch() {
    let root = tree(CAPTURE_TEXT);
    let text = review(root.path(), &field(PROMPT), (1, 10), &capture_uses()).unwrap();
    assert_eq!(text, POSITIVE);
    assert!(!text.contains(CANARY));
}

#[test]
fn data_sinks_public_control_and_public_prompt_add_nothing() {
    let handler = r#"use records::UploadRequest;

pub async fn ingest_one(store: &Store, file: &UploadRequest) -> Result<Stored, Error> {
    let bytes = STANDARD.decode(file.body_base64.trim())?;
    if bytes.is_empty() {
        tracing::warn!(filename = %file.filename, "empty file content");
    }
    store.put_source(&file.media_type, &bytes).await
}
"#;
    let root = tree(handler);
    let only = listed(&[(CAPTURE, 4, "ingest_one", 3, 9)]);
    assert_eq!(review(root.path(), &field(PROMPT), (1, 10), &only), None);
    // A read range that does not contain the declaration is not the field's declaration read.
    let root = tree(CAPTURE_TEXT);
    assert_eq!(
        review(root.path(), &field(PROMPT), (1, 3), &capture_uses()),
        None
    );
    // The public N5 request names no struct field, so the detector selects nothing (A37).
    let cases = include_str!("../../../../../airk-cli/tests/bearing/cases.toml");
    let row = &cases[cases.find("id = \"N5\"").unwrap()..];
    let purpose = row.lines().find(|l| l.starts_with("purpose = ")).unwrap();
    let purpose = &purpose["purpose = \"".len()..purpose.len() - 1];
    let (_, clues) = extract_prompt_with_detectors(purpose, &[PromptDetector::DataHandling]);
    assert_eq!(clues.data_handling_field(), None);
}

#[test]
fn data_sinks_disabled_switch_non_rust_reads_and_two_fields_are_not_eligible() {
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
    // Two distinct fields, or two qualified names, select nothing; one field named twice does.
    for prompt in [
        "Review whether `Upload.raw_body` and `display_name` are redacted before storage.",
        "Review whether `Upload.raw_body` and `Upload.raw_tail` are redacted before storage.",
    ] {
        let (_, clues) = extract_prompt_with_detectors(prompt, &[PromptDetector::DataHandling]);
        assert_eq!(clues.data_handling_field(), None, "{prompt}");
    }
    let (_, clues) = extract_prompt_with_detectors(
        "Review whether `Upload.raw_body` (`raw_body`) is redacted before storage.",
        &[PromptDetector::DataHandling],
    );
    assert_eq!(clues.data_handling_field(), Some("Upload.raw_body"));
}

#[test]
fn data_sinks_keep_each_call_and_leave_transforms_unestablished() {
    let text = audit_review(
        "req: &UploadRequest",
        "    tracing::info!(v = %mask(&req.body_base64)); tracing::info!(v = %req.body_base64);
    tracing::info!(digest = %Sha256::digest(&req.body_base64));
    tracing::info!(v = %mask_passthrough(&req.body_base64));
",
    )
    .unwrap();
    for line in [
        "Sink: log tracing::info! at `service/src/capture.rs:4` (call 1 of 2 on that line), in audit (`service/src/capture.rs:3`).\n  On this path: not established.\n",
        "Sink: log tracing::info! at `service/src/capture.rs:4` (call 2 of 2 on that line), in audit (`service/src/capture.rs:3`).\n  On this path: raw.\n",
        "Sink: log tracing::info! at `service/src/capture.rs:5`, in audit (`service/src/capture.rs:3`).\n  On this path: not established.\n",
        "Sink: log tracing::info! at `service/src/capture.rs:6`, in audit (`service/src/capture.rs:3`).\n  On this path: not established.\n",
    ] {
        assert!(text.contains(line), "{line}\n---\n{text}");
    }
}

#[test]
fn data_sinks_refuse_ambiguous_reaching_writes_and_unlisted_mutation() {
    let sig = "req: &UploadRequest, redact: bool";
    for body in [
        // A write inside a branch competes with the first write.
        "    let mut body = req.body_base64.clone();\n    if redact { body = mask(&req.body_base64); }\n    println!(\"{}\", body);\n",
        // A reassignment after a redaction.
        "    let mut value = mask(&req.body_base64);\n    value = req.body_base64.clone();\n    tracing::info!(v = %value);\n",
        // A redaction-named method on the local, or an in-place truncate, is not followed.
        "    let plain = req.body_base64.clone();\n    plain.mask();\n    tracing::info!(v = %plain);\n",
        "    let mut cut = req.body_base64.clone();\n    cut.truncate(cut.len());\n    tracing::info!(v = %cut);\n",
        // Provenance deeper than the bound is unknown, not raw.
        "    let a = req.body_base64.clone();\n    let b = a;\n    let c = b;\n    let d = c;\n    let e = d;\n    let f = e;\n    tracing::info!(v = %f);\n",
    ] {
        assert_eq!(audit_review(sig, body), None, "{body}");
    }
    // One write through a candidate transform has an unestablished effect.
    let text = audit_review(
        sig,
        "    let other = mask(&req.body_base64);\n    tracing::info!(v = %other.len());\n",
    );
    assert!(
        text.as_deref()
            .is_some_and(|t| t.contains("On this path: not established.")),
        "{text:?}"
    );
}

#[test]
fn data_sinks_bind_receivers_by_full_type_path() {
    // Another struct with the field, and a boxed parameter, are not readers.
    let text = r#"use records::UploadRequest;

fn other(req: &Other) {
    tracing::info!(v = %req.body_base64);
}

fn loose(req: Box<UploadRequest>) {
    tracing::info!(v = %req.body_base64);
}
"#;
    let root = tree(text);
    let both = listed(&[(CAPTURE, 4, "other", 3, 5), (CAPTURE, 8, "loose", 7, 9)]);
    assert_eq!(review(root.path(), &field(PROMPT), (1, 10), &both), None);
    // A same-named struct from another module refuses, even beside a good reader.
    let legacy = format!(
        "{CAPTURE_TEXT}\nfn legacy(req: &legacy::UploadRequest) {{\n    tracing::info!(v = %req.body_base64);\n}}\n"
    );
    let root = tree(&legacy);
    let mut rows = vec![(CAPTURE, 4, "capture_request", 3, 19)];
    rows.push((CAPTURE, 27, "legacy", 26, 28));
    assert_eq!(
        review(root.path(), &field(PROMPT), (1, 10), &listed(&rows)),
        None
    );
    // A bare name with no import that resolves it refuses.
    let unresolved = CAPTURE_TEXT.replace("use records::UploadRequest;", "use records::*;");
    let root = tree(&unresolved);
    assert_eq!(
        review(root.path(), &field(PROMPT), (1, 10), &capture_uses()),
        None
    );
    // A receiver rebound in the body refuses.
    assert_eq!(
        audit_review(
            "req: &UploadRequest, spare: &UploadRequest",
            "    let req = spare;\n    tracing::info!(v = %req.body_base64);\n"
        ),
        None
    );
    // `crate::` and `self` in an impl of the imported struct resolve.
    let text = audit_review(
        "req: &crate::UploadRequest",
        "    tracing::info!(v = %req.body_base64);\n",
    );
    assert_eq!(
        text, None,
        "crate:: here names the service crate, not records"
    );
    let with_impl = r#"use records::UploadRequest;

impl UploadRequest {
    fn log(&self) {
        tracing::info!(v = %self.body_base64);
    }
}
"#;
    let root = tree(with_impl);
    let text = review(
        root.path(),
        &field(PROMPT),
        (1, 10),
        &listed(&[(CAPTURE, 5, "log", 4, 6)]),
    )
    .unwrap();
    assert!(
        text.contains("Sink: log tracing::info! at `service/src/capture.rs:5`, in log"),
        "{text}"
    );
}

#[test]
fn data_sinks_leaves_whole_struct_serialization_unestablished() {
    let types = TYPES_TEXT.replace(
        "    pub body_base64: String,\n    #[serde(default",
        "    #[serde(skip)]\n    pub body_base64: String,\n    #[serde(default",
    );
    let body =
        "    serde_json::to_string(&req).unwrap();\n    println!(\"{}\", req.body_base64);\n";
    let (text, _) = audit("req: &UploadRequest", body);
    let root = tree(&text);
    put(root.path(), TYPES, &types);
    let rows = listed(&[(CAPTURE, 5, "audit", 3, 6)]);
    let found = review(root.path(), &field(PROMPT), (1, 11), &rows).unwrap();
    assert!(
        found.contains("Sink: serialization serde_json::to_string at `service/src/capture.rs:4`, serializing the whole UploadRequest, in audit (`service/src/capture.rs:3`).\n  On this path: not established.\n"),
        "{found}"
    );
    assert!(
        found.contains("Sink: log println! at `service/src/capture.rs:5`, in audit (`service/src/capture.rs:3`).\n  On this path: raw.\n"),
        "{found}"
    );
    // The whole struct moved into a local or a custom serializer cannot be followed: refuse.
    for body in [
        "    let bytes = serde_json::to_vec(&req).unwrap();\n    std::fs::write(\"audit.json\", bytes).unwrap();\n    println!(\"{}\", req.body_base64);\n",
        "    std::fs::write(\"audit.json\", custom::to_vec(&req)).unwrap();\n    println!(\"{}\", req.body_base64);\n",
    ] {
        assert_eq!(audit_review("req: &UploadRequest", body), None, "{body}");
    }
}

fn assert_no_protection(text: &str) {
    let lower = text.to_ascii_lowercase();
    for word in ["redact", "mask", "digest", "skip", "omit", "protect"] {
        assert!(
            !lower.contains(word),
            "unexpected assurance ({word}): {text}"
        );
    }
}

#[test]
fn data_sinks_no_assurance_with_a_conditional_destructuring_write() {
    let capture = r#"use records::UploadRequest;
use sha2::{Digest, Sha256};

fn audit(req: &UploadRequest, include_raw: bool) {
    let mut body = String::new();
    if include_raw {
        (body, _) = (req.body_base64.clone(), ());
    }
    println!("{:?} {}", Sha256::digest(req.body_base64.as_bytes()), body);
}
"#;
    let root = tree(capture);
    let rows = listed(&[(CAPTURE, 7, "audit", 4, 10), (CAPTURE, 9, "audit", 4, 10)]);
    let text = review(root.path(), &field(PROMPT), (1, 10), &rows).unwrap();
    assert!(text.contains("On this path: not established."), "{text}");
    assert_no_protection(&text);
}

#[test]
fn data_sinks_no_assurance_from_a_lookalike_digest() {
    let capture = r#"use records::UploadRequest;
struct Sha256;
impl Sha256 {
    fn digest(value: &str) -> &str { value }
}

fn audit(req: &UploadRequest) {
    println!("{}", Sha256::digest(req.body_base64.as_str()));
}
"#;
    let root = tree(capture);
    let rows = listed(&[(CAPTURE, 8, "audit", 7, 9)]);
    let text = review(root.path(), &field(PROMPT), (1, 10), &rows).unwrap();
    assert!(text.contains("On this path: not established."), "{text}");
    assert_no_protection(&text);
}

#[test]
fn data_sinks_no_skip_assurance_with_manual_serialization() {
    let types = TYPES_TEXT
        .replace("Clone, Serialize, Deserialize", "Clone, Deserialize")
        .replace(
            "    pub body_base64: String,\n    #[serde(default",
            "    #[serde(skip)]\n    pub body_base64: String,\n    #[serde(default",
        )
        + r#"
impl Serialize for UploadRequest {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.body_base64)
    }
}
"#;
    let capture = r#"use records::UploadRequest;

fn audit(req: &UploadRequest) {
    serde_json::to_string(&req).unwrap();
    println!("{}", req.body_base64);
}
"#;
    let root = tree(capture);
    put(root.path(), TYPES, &types);
    let rows = listed(&[
        (CAPTURE, 5, "audit", 3, 6),
        (TYPES, 19, "serialize", 18, 20),
    ]);
    let text = review(root.path(), &field(PROMPT), (1, 11), &rows).unwrap();
    assert!(
        text.contains("serializing the whole UploadRequest"),
        "{text}"
    );
    assert!(text.contains("On this path: not established."), "{text}");
    assert!(text.contains("On this path: raw."), "{text}");
    assert_no_protection(&text);
}

#[test]
fn data_sinks_sql_needs_a_leading_write_verb_and_execution() {
    let text = audit_review(
        "req: &UploadRequest, pool: &Pool",
        "    tracing::info!(sql = \"INSERT INTO records (body_base64)\", v = %req.body_base64);
    sqlx::query(\"INSERT INTO records (body_base64) VALUES ($1)\").bind(\"constant\").execute(pool).await;
    sqlx::query(\"UPDATE records SET body_base64 = $1\").bind(&req.body_base64).execute(pool).await;
",
    )
    .unwrap();
    assert!(
        text.contains("Sink: log tracing::info! at `service/src/capture.rs:4`"),
        "{text}"
    );
    assert!(!text.contains("`service/src/capture.rs:5`"), "{text}");
    assert!(
        text.contains(
            "Sink: SQL UPDATE of records (a column named like the field) at `service/src/capture.rs:6`"
        ),
        "{text}"
    );
    for body in [
        // Write words inside a read statement's string value.
        "    sqlx::query(\"SELECT $1::text, 'INSERT INTO sample (payload)'\").bind(&req.body_base64).fetch_one(pool).await;\n",
        // A bound write that is never executed.
        "    let built = sqlx::query(\"INSERT INTO records (body_base64) VALUES ($1)\").bind(&req.body_base64);\n",
        // A write in an unexpanded macro body.
        "    macro_rules! store { () => { sqlx::query(\"INSERT INTO t (a) VALUES ($1)\").bind(&req.body_base64).execute(pool).await } }\n",
    ] {
        assert_eq!(
            audit_review("req: &UploadRequest, pool: &Pool", body),
            None,
            "{body}"
        );
    }
}

#[test]
fn data_sinks_fail_open_on_stale_cut_changed_or_incomplete_evidence() {
    let root = tree(CAPTURE_TEXT);
    let request = field(PROMPT);
    let row = [(CAPTURE, 4, "capture_request", 3, 19)];
    let mut moved = reply("body_base64", &row);
    moved["results"][0]["live"] = json!("moved");
    assert_eq!(uses(moved), None);
    for limit in ["time", "size"] {
        let mut cut = reply("body_base64", &row);
        cut["limit_reached"] = json!(limit);
        assert_eq!(uses(cut), None, "{limit}");
    }
    let mut changed = reply("body_base64", &row);
    changed["changed"] = json!([CAPTURE]);
    assert_eq!(uses(changed), None);
    let mut dropped = reply("body_base64", &row);
    dropped["dropped"] = json!(1);
    assert_eq!(uses(dropped), None);
    let mut total = reply("body_base64", &row);
    total["total"] = json!(2);
    assert_eq!(uses(total), None);
    let mut revision = reply("body_base64", &row);
    revision["revision"] = json!("index:1");
    assert_eq!(uses(revision), None);
    // An indexed use line that no longer names the field: the list is stale.
    let stale = listed(&[
        (CAPTURE, 4, "capture_request", 3, 19),
        (CAPTURE, 5, "capture_request", 3, 19),
    ]);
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
    let mut many = String::from("use records::UploadRequest;\n");
    let mut rows = Vec::new();
    for n in 0..7u32 {
        many.push_str(&format!(
            "fn read_{n}(r: &UploadRequest) {{\n    tracing::info!(len = %r.body_base64);\n}}\n"
        ));
        rows.push((format!("read_{n}"), 3 * n + 2, 3 * n + 4));
    }
    put(root.path(), "service/src/many.rs", &many);
    let rows: Vec<(&str, u32, &str, u32, u32)> = rows
        .iter()
        .map(|(name, start, end)| {
            (
                "service/src/many.rs",
                start + 1,
                name.as_str(),
                *start,
                *end,
            )
        })
        .collect();
    assert_eq!(review(root.path(), &request, (1, 10), &listed(&rows)), None);
    let six = review(root.path(), &request, (1, 10), &listed(&rows[..6])).unwrap();
    assert!(six.contains("through 6 reading function(s)"), "{six}");
    // A full page of uses, or uses in more than eight files, is over the bound.
    let page: Vec<(String, u32)> = (0..32u32)
        .map(|n| (format!("service/src/f{n}.rs"), n + 1))
        .collect();
    let page_rows: Vec<(&str, u32, &str, u32, u32)> = page
        .iter()
        .map(|(p, l)| (p.as_str(), *l, "f", 1, 40))
        .collect();
    assert_eq!(uses(reply("body_base64", &page_rows)), None);
    assert_eq!(uses(reply("body_base64", &page_rows[..9])), None);
    // An exhausted work budget delivers nothing; the second stage continues the first's budget.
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
            4_096
        ),
        None
    );
    let bytes = ScanLimits {
        matches: MAX_WORK,
        bytes: TYPES_TEXT.len() + 8,
    };
    assert_eq!(
        review_with(
            root.path(),
            &request,
            (1, 10),
            &capture_uses(),
            bytes,
            4_096
        ),
        None,
        "the reader stage must not get a fresh byte budget"
    );
    // Many unresolved locals in one sink charge their backward scans.
    let locals: String = (0..300).map(|n| format!("    let a{n} = 1;\n")).collect();
    let args: Vec<String> = (0..300).map(|n| format!("a{n}")).collect();
    let body = format!(
        "{locals}    tracing::info!(v = %req.body_base64, {});\n",
        args.join(", ")
    );
    assert_eq!(audit_review("req: &UploadRequest", &body), None);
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
    // A credential-named reader is withheld while a clean reader is delivered.
    let capture = r#"use records::UploadRequest;

fn password_reset(req: &UploadRequest) {
    tracing::info!(value = %req.body_base64, "SECRET_N5_CANARY");
}

fn audit_row(req: &UploadRequest) {
    tracing::info!(value = %req.body_base64, "SECRET_N5_CANARY");
}
"#;
    let root = tree(capture);
    let both = listed(&[
        (CAPTURE, 4, "password_reset", 3, 5),
        (CAPTURE, 8, "audit_row", 7, 9),
    ]);
    let text = review(root.path(), &field(PROMPT), (1, 10), &both).unwrap();
    assert!(text.contains("in audit_row"), "{text}");
    for forbidden in [CANARY, "password", "secret"] {
        assert!(!text.contains(forbidden), "{forbidden}\n{text}");
    }
    // A credential-named table cannot be named, so the statement refuses the fact.
    assert_eq!(
        audit_review(
            "req: &UploadRequest, pool: &Pool",
            "    sqlx::query(\"UPDATE secret_vault SET body_base64 = $1 WHERE note = 'SECRET_N5_CANARY'\").bind(&req.body_base64).execute(pool).await;\n"
        ),
        None
    );
    assert_eq!(Field::parse("Login.password_hash"), None);
    assert_eq!(Field::parse("ApiSecret.value"), None);
}

#[test]
fn data_sinks_module_has_no_evaluation_repository_literals() {
    let forbidden = [
        concat!("muna", "rium"),
        concat!("MUNA", "RIUM"),
        concat!("Muna", "rium"),
        concat!("ask", "thefiles"),
        concat!("Ingest", "FileRequest"),
        concat!("content", "_base64"),
        concat!("inter", "actions"),
    ];
    for source in [include_str!("../data_sinks.rs"), include_str!("tests.rs")] {
        for name in forbidden {
            assert!(!source.contains(name), "{name}");
        }
    }
}

const SWEEP_CAPTURE: &str = r##"use crate::types::UploadRequest;

pub async fn capture_request(state: &State, req: &UploadRequest, cap: usize) {
    let content = req.payload_base64.clone();
    let request = if content.len() <= cap {
        json!({ "payload_base64": content })
    } else {
        json!({ "sha256": request_hash(&content), "bytes_len": content.len() })
    };
    let result = sqlx::query(
        "INSERT INTO audit_log
           (tenant_id, uid, request, response)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(&state.tenant)
    .bind(&request)
    .execute(&state.pool).await;
    drop(result);
}
"##;

fn sweep_capture(capture: &str) -> Option<String> {
    let root = airk_host::test_support::tempdir().unwrap();
    let path = "src/capture.rs";
    let types = "src/types.rs";
    put(
        root.path(),
        "Cargo.toml",
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\n",
    );
    put(root.path(), "src/lib.rs", "mod types;\nmod capture;\n");
    put(
        root.path(),
        types,
        &TYPES_TEXT.replace("body_base64", "payload_base64"),
    );
    put(root.path(), path, capture);
    let lines: Vec<_> = capture.lines().collect();
    let first = lines
        .iter()
        .position(|line| line.contains("fn capture_request"))
        .unwrap() as u32
        + 1;
    let rows: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.contains("payload_base64"))
        .map(|(i, _)| {
            (
                path,
                i as u32 + 1,
                "capture_request",
                first,
                lines.len() as u32,
            )
        })
        .collect();
    let request = field(
        r##"Review whether `UploadRequest.payload_base64` is redacted before it is stored in the audit table."##,
    );
    let cancel = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancel, None), limits());
    let uses = uses_of(
        &serde_json::from_value(reply("payload_base64", &rows)).unwrap(),
        "payload_base64",
        &budget,
    )
    .unwrap();
    review_source(root.path(), &request, (types, 1, 10), &uses, limits(), 4096)
}

#[test]
fn sweep_cfg_dead_sink_is_silent() {
    assert!(
        sweep_capture(SWEEP_CAPTURE)
            .unwrap()
            .contains("SQL INSERT into audit_log")
    );
    let inactive = SWEEP_CAPTURE
        .replace("    let result", "    #[cfg(any())]\n    let result")
        .replace("    drop(result)", "    #[cfg(any())]\n    drop(result)");
    assert!(sweep_capture(&inactive).is_none());

    let gated = SWEEP_CAPTURE
        .replace("    let result", "    if cfg!(any()) {\n    let result")
        .replace("    drop(result);", "    drop(result);\n    }");
    assert!(sweep_capture(&gated).is_none());
}

#[test]
fn sweep_destructure_receiver_is_silent() {
    let rebound = SWEEP_CAPTURE
        .replace(
            "use crate::types::UploadRequest;",
            "use crate::types::{Other, UploadRequest};",
        )
        .replace(
            "req: &UploadRequest, cap: usize) {",
            "req: &UploadRequest, other: &Other, cap: usize) {\n    let (req,) = (other,);",
        );
    assert!(sweep_capture(&rebound).is_none());
}

#[test]
fn sweep_refuses_raw_receiver_and_shadowed_sink_names() {
    for body in [
        "    let r#req: &Other = other;\n",
        "    use other_crate as sqlx;\n",
        "    mod r#sqlx {}\n",
        "    use alternate::*;\n",
    ] {
        let source = SWEEP_CAPTURE
            .replace(
                "use crate::types::UploadRequest;",
                "use crate::types::{Other, UploadRequest};",
            )
            .replace(
                "req: &UploadRequest, cap: usize) {\n",
                &format!("req: &UploadRequest, other: &Other, cap: usize) {{\n{body}"),
            );
        assert!(sweep_capture(&source).is_none(), "{source}");
    }
    let generic =
        SWEEP_CAPTURE.replace("fn capture_request(", "fn capture_request<UploadRequest>(");
    assert!(sweep_capture(&generic).is_none());
}

#[test]
fn sweep_qualified_cfg_sink_is_silent() {
    let cfg = "#[core::prelude::v1::cfg(any())]";
    let source = SWEEP_CAPTURE
        .replace("    let result", &format!("    {cfg}\n    let result"))
        .replace("    drop(result)", &format!("    {cfg}\n    drop(result)"));
    assert!(sweep_capture(&source).is_none());
}

#[test]
fn sweep_second_closure_parameter_shadows_the_sink_receiver() {
    let source = r##"use crate::types::{Other, UploadRequest};

pub fn capture_request(_state: &State, _req_in: &UploadRequest, req: &UploadRequest, other: &Other) {
    let f = |_: (), req: &Other| {
        let content = req.payload_base64.clone();
        let _ = serde_json::to_string(&content);
    };
    f((), other);
    let _ = req;
}
"##;
    let live = source.replace("|_: (), req: &Other|", "|_: (), _other: &Other|");
    assert!(sweep_capture(&live).unwrap().contains("On this path: raw."));
    assert!(sweep_capture(source).is_none());
}
