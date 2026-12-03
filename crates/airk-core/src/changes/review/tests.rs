// SPDX-License-Identifier: Apache-2.0
use super::*;
use serde_json::json;

fn page(input: serde_json::Value) -> Result<Page> {
    serde_json::from_value::<Request>(json!({"view":"tests","input":input}))?.page()
}

#[test]
fn review_paths_diff_and_editor_git_keep_equivalent_changed_paths() -> Result<()> {
    let manual = page(json!({"format":"paths","text":"src/thing_spec.ts\r\nsrc/api.ts"}))?;
    let diff = page(json!({"format":"diff","text":concat!(
        "diff --git a/src/api.ts b/src/api.ts\n--- a/src/api.ts\n+++ b/src/api.ts\n",
        "@@ -1 +1 @@\n-old\n+new\n",
        "diff --git a/src/thing_spec.ts b/src/thing_spec.ts\n",
        "--- a/src/thing_spec.ts\n+++ b/src/thing_spec.ts\n@@ -1 +1 @@\n-old\n+new\n",
    )}))?;
    let editor = page(json!({"format":"editor_git","files":[
        {"path":"src/api.ts","change":"modified","staged":true,"unstaged":true,"dirty":true},
        {"path":"src/thing_spec.ts","change":"modified","unstaged":true},
    ]}))?;
    assert_eq!(manual.files, diff.files);
    assert_eq!(manual.files[0].path, editor.files[0].path);
    assert_eq!(manual.files[1].path, editor.files[1].path);
    assert!(editor.files[0].staged && editor.files[0].unstaged && editor.files[0].dirty);
    assert!(!manual.files[0].dirty);
    assert!(test_pattern(r"_spec\.ts$")?.is_match(&editor.files[1].path));
    assert!(!test_pattern(r"_spec\.ts$")?.is_match(&editor.files[0].path));
    assert!(test_pattern("[").is_err());
    Ok(())
}

#[test]
fn review_refuses_incomplete_diffs_unsafe_paths_and_duplicate_paths() {
    for text in [
        "./src/api.ts",
        "src/../api.ts",
        "src//api.ts",
        "C:/api.ts",
        "safe\u{0000}path",
        "src/api.ts\nsrc/api.ts",
    ] {
        assert!(
            page(json!({"format":"paths","text":text})).is_err(),
            "{text:?}"
        );
    }
    let text = "diff --git a/src/api.ts b/src/api.ts\n--- a/src/api.ts\n+++ b/src/api.ts\n@@ -1 +1 @@\n-old\n";
    assert!(page(json!({"format":"diff","text":text})).is_err());
}

#[test]
fn retained_review_exports_preserve_original_child_receipts_and_selection() -> Result<()> {
    use crate::workbench_export::{
        ExportFormat, ExportKind, ExportRequest, RetainedPage, Selection, render,
    };
    let original = json!({"kind":"test_candidate","path":"src/thing_spec.ts","extension_field":"exact native bytes"});
    let request =
        json!({"view":"tests","input":{"format":"paths","text":"src/thing_spec.ts\nsrc/api.ts"}});
    let response = json!({
        "schema":"airk.workbench.review/1", "input_source":"manual_paths",
        "dirty_buffers":"unavailable", "candidate_basis":"static_candidates",
        "tests_executed":0, "test_path_pattern": r"_spec\.ts$", "next_offset":16, "truncated":true,
        "files":[
            {"path":"src/api.ts","test_candidate":false,"reads":[{"response":{"isError":true,"structuredContent":{"error":{"code":"tool_disabled"}}}}]},
            {"path":"src/thing_spec.ts","test_candidate":true,"reads":[{"response":original}]},
        ]
    });
    let mut export = ExportRequest {
        schema: "airk.workbench.export-request/1".into(),
        kind: ExportKind::Evidence,
        format: ExportFormat::Json,
        selection: Selection::Complete,
        pages: vec![RetainedPage {
            request: request.clone(),
            response: response.clone(),
        }],
    };
    let complete = render(&export)?;
    let complete: serde_json::Value = serde_json::from_str(&complete)?;
    assert_eq!(complete["pages"][0]["request"], request);
    assert_eq!(complete["pages"][0]["response"], response);
    assert_eq!(complete["pages"][0]["rows"].as_array().unwrap().len(), 2);
    export.selection = Selection::Subset {
        filter: String::new(),
        rows: Some(vec!["1:/files/1".into()]),
    };
    let selected = render(&export)?;
    let selected: serde_json::Value = serde_json::from_str(&selected)?;
    assert_eq!(selected["omitted_rows"], 1);
    assert_eq!(selected["pages"][0]["request"], request);
    assert_eq!(selected["pages"][0]["native_payload_omitted"], true);
    assert!(selected["pages"][0].get("response").is_none());
    assert_eq!(selected["pages"][0]["observations"]["next_offset"], 16);
    assert_eq!(
        selected["pages"][0]["rows"][0]["value"]["reads"][0]["response"],
        original
    );
    export.format = ExportFormat::Markdown;
    let markdown = render(&export)?;
    assert!(markdown.contains("1 of 2 loaded rows exported (1 omitted)."));
    assert!(markdown.contains("exact native bytes"));
    Ok(())
}

#[test]
fn unrelated_evidence_exports_keep_their_prior_observation_fields() -> Result<()> {
    use crate::workbench_export::{
        ExportFormat, ExportKind, ExportRequest, RetainedPage, Selection, render,
    };
    let export = ExportRequest {
        schema: "airk.workbench.export-request/1".into(),
        kind: ExportKind::Evidence,
        format: ExportFormat::Json,
        selection: Selection::Subset {
            filter: String::new(),
            rows: None,
        },
        pages: vec![RetainedPage {
            request: json!({"tool":"document_facts"}),
            response: json!({"schema":"existing-evidence","view":"all","total":23,"facts":[]}),
        }],
    };
    let rendered: serde_json::Value = serde_json::from_str(&render(&export)?)?;
    assert_eq!(
        rendered["pages"][0]["observations"],
        json!({"schema":"existing-evidence"})
    );
    Ok(())
}
