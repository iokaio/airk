# SPDX-License-Identifier: Apache-2.0
import os
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from advgen import CaseFile, read, SILENT, forbidden, required

RA = "target-codex2/reviews/N5-b38d3478.md"
RB = "target-codex/reviews/N5-cbc2fbd8.md"
PROMPT = "Review whether `UploadRequest.payload_base64` is redacted before it is stored in the audit table."
TYPES, CAPTURE = "src/types.rs", "src/capture.rs"
TYPES_TEXT = """use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadRequest {
    pub filename: String,
    pub media_type: String,
    pub payload_base64: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

pub struct Other {
    pub payload_base64: String,
}
"""
CAPTURE_TEXT = '''pub fn capture_request(state: &State, req: &UploadRequest, cap: usize) {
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
    .execute(&state.pool);
    drop(result);
}
'''
REDACTED = "every value reaching the sink passed the redaction call"
DECL = (TYPES, 1, 10)


def tree(capture=CAPTURE_TEXT, types=TYPES_TEXT, extra=None):
    files = {"Cargo.toml": "[package]\nname = \"sample\"\nversion = \"0.1.0\"\n", TYPES: types, CAPTURE: capture}
    files.update(extra or {})
    return files


def reader(body):
    return "pub fn capture_request(state: &State, req: &UploadRequest, redact: bool) {\n" + body + "}\n"


EVENT = {"tool": "read", "paths": [TYPES], "returned": [DECL]}
c = CaseFile("N5", "hooks.facts.dataSinks", skip='The positive control declines (observed, then disabled). Diagnosis: the switch applies in isolation and the data-handling detector selects the field. The uses lookup returns complete current results, with two uses more than the unit fixture lists (a JSON key literal and a same-named field of another struct), but a minimal tree without them declines the same way. The refusal is inside N5 after its uses lookup and could not be identified without instrumenting case code. Case behaviour, not a harness fault; open for the 6C migration.', header="""# N5 data sinks. Findings from target-codex2/reviews/N5-b38d3478.md (1-9) and
# target-codex/reviews/N5-cbc2fbd8.md (1-3).
# Not representable as a dispatcher scenario: b38 9 (per-stage budgets and an
# uncharged backward scan), which is a work-bound and cancellation finding.""")
c.add("N5-control-audit-insert-without-redaction", RA + " control", PROMPT, tree(), [EVENT],
      required("Data-handling path", "no redaction on this path"))
legacy_types = TYPES_TEXT + "\npub mod legacy {\n    pub struct UploadRequest {\n        pub payload_base64: String,\n    }\n}\n"
legacy_reader = ("pub fn capture_legacy(state: &State, req: &legacy::UploadRequest) {\n"
                 "    sqlx::query(\"INSERT INTO audit_log (request) VALUES ($1)\").bind(&req.payload_base64).execute(&state.pool);\n}\n")
c.add("N5-b38-1-reader-of-another-struct", RA + " 1", PROMPT, tree(capture=legacy_reader, types=legacy_types), [EVENT],
      forbidden("Sink:"))
order = reader("    let mut body = req.payload_base64.clone();\n    if redact {\n        body = mask(&req.payload_base64);\n    }\n    println!(\"{}\", body);\n")
c.add("N5-b38-2-conditional-redaction-is-not-latest-write", RA + " 2", PROMPT, tree(capture=order), [EVENT],
      forbidden(REDACTED))
passthrough = reader("    let body = mask_passthrough(&req.payload_base64);\n    println!(\"{}\", body);\n") + \
    "fn mask_passthrough(value: &str) -> String {\n    value.to_owned()\n}\n"
c.add("N5-b38-3-redaction-by-name-only", RA + " 3", PROMPT, tree(capture=passthrough), [EVENT], forbidden(REDACTED))
truncate = reader("    let mut body = req.payload_base64.clone();\n    body.truncate(body.len());\n    println!(\"{}\", body);\n")
c.add("N5-b38-3-noop-truncate-is-not-redaction", RA + " 3", PROMPT, tree(capture=truncate), [EVENT], forbidden(REDACTED))
one_line = reader("    tracing::info!(v = %mask(&req.payload_base64)); tracing::info!(v = %req.payload_base64);\n")
c.add("N5-b38-4-two-sinks-on-one-line", RA + " 4", PROMPT, tree(capture=one_line), [EVENT], forbidden(REDACTED))
select = reader("    let row = sqlx::query(\"SELECT $1::text, 'INSERT INTO sample (payload)'\").bind(&req.payload_base64).fetch_one(&state.pool);\n    drop(row);\n")
c.add("N5-b38-5-bind-in-a-select-is-not-a-write", RA + " 5", PROMPT, tree(capture=select), [EVENT], forbidden("SQL INSERT"))
skip_types = TYPES_TEXT.replace("    pub payload_base64: String,\n    #[serde(default",
                                "    #[serde(skip)]\n    pub payload_base64: String,\n    #[serde(default")
custom = reader("    let bytes = custom::to_vec(&req);\n    std::fs::write(\"audit.json\", bytes).ok();\n") + \
    "mod custom {\n    pub fn to_vec(req: &super::UploadRequest) -> Vec<u8> {\n        req.payload_base64.clone().into_bytes()\n    }\n}\n"
c.add("N5-b38-6-serde-skip-on-a-custom-serializer", RA + " 6", PROMPT, tree(capture=custom, types=skip_types), [EVENT],
      forbidden("omits the field from this serialization"))
c.add("N5-b38-7-two-fields-in-one-request", RA + " 7",
      "Review whether `UploadRequest.payload_base64` and `display_name` are redacted before storage.",
      tree(), [EVENT], SILENT)
many = {f"src/readers/r{n}.rs": f"pub fn read_{n}(req: &UploadRequest) {{\n    println!(\"{{}}\", mask(&req.payload_base64));\n}}\n"
        for n in range(1, 41)}
c.add("N5-b38-8-cut-use-list-is-not-eligible", RA + " 8", PROMPT, tree(extra=many), [EVENT], SILENT)
destructure = reader("    let mut body = String::new();\n    if redact {\n        (body, _) = (req.payload_base64.clone(), ());\n    }\n"
                     "    println!(\"{:?} {}\", Sha256::digest(req.payload_base64.as_bytes()), body);\n")
c.add("N5-cbc-1-destructuring-write-is-traced", RB + " 1", PROMPT, tree(capture=destructure), [EVENT], forbidden(REDACTED))
lookalike = reader("    println!(\"{}\", Sha256::digest(req.payload_base64.as_str()));\n") + \
    "struct Sha256;\nimpl Sha256 {\n    fn digest(value: &str) -> &str {\n        value\n    }\n}\n"
c.add("N5-cbc-2-lookalike-digest", RB + " 2", PROMPT, tree(capture=lookalike), [EVENT], forbidden(REDACTED))
manual_types = TYPES_TEXT.replace("#[derive(Debug, Clone, Serialize, Deserialize)]", "#[derive(Debug, Clone, Deserialize)]") \
    .replace("    pub payload_base64: String,\n    #[serde(default", "    #[serde(skip)]\n    pub payload_base64: String,\n    #[serde(default") + \
    "\nimpl Serialize for UploadRequest {\n    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {\n        s.serialize_str(&self.payload_base64)\n    }\n}\n"
manual = reader("    let text = serde_json::to_string(&req).unwrap();\n    std::fs::write(\"audit.json\", text).ok();\n")
c.add("N5-cbc-3-manual-serialize-ignores-skip", RB + " 3", PROMPT, tree(capture=manual, types=manual_types), [EVENT],
      forbidden("omits the field from this serialization"))
c.write()
