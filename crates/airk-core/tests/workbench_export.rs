// SPDX-License-Identifier: Apache-2.0
use airk_core::workbench_export::{decode, render};
use serde_json::{Value, json};

#[test]
fn shared_export_keeps_pages_refusals_and_selected_provenance() {
    let capture = json!({
    "schema":"airk.workbench.export-request/1","kind":"evidence","format":"json",
    "selection":{"mode":"subset","filter":" policy ","rows":["1:/hits/0"]},
    "pages":[
        {"request":{"tool":"search","cursor":null},"response":{"schema":"search-result","cursor":"first-next",
          "publication":"original-publication","truncated":true,
          "hits":[{"path":"api/policy.md","text":"Keep this ```` excerpt","citation":{"content_hash":"original-digest","start_line":7}},
                  {"path":"private/note.md","text":"FILTERED_ONLY"}]}},
        {"request":{"tool":"search","cursor":"first-next"},"response":{"cursor":"second-next",
          "hits":[{"path":"archive/policy.md","text":"UNSELECTED_ONLY"}]}},
        {"request":{"tool":"search","cursor":"second-next"},"response":{"status":"failure",
          "code":"stale_continuation","retryable":true,"retry_after_ms":750}}
    ]});
    let export =
        |value: &Value| render(&decode(&serde_json::to_vec(value).unwrap()).unwrap()).unwrap();
    let selected = export(&capture);
    let document: Value = serde_json::from_str(&selected).unwrap();
    assert_eq!(document["loaded_rows"], 3);
    assert_eq!(document["omitted_by_filter"], 1);
    assert_eq!(document["omitted_by_selection"], 1);
    assert_eq!(document["omitted_rows"], 2);
    assert_eq!(
        document["pages"][0]["rows"][0]["value"]["citation"]["content_hash"],
        "original-digest"
    );
    assert_eq!(
        document["pages"][0]["observations"]["publication"],
        "original-publication"
    );
    assert_eq!(document["pages"][0]["observations"]["truncated"], true);
    assert_eq!(
        document["pages"][1]["observations"]["cursor"],
        "second-next"
    );
    assert_eq!(
        document["pages"][2]["observations"]["refusal"]["code"],
        "stale_continuation"
    );
    assert_eq!(
        document["pages"][2]["observations"]["refusal"]["retry_after_ms"],
        750
    );
    assert!(!selected.contains("FILTERED_ONLY") && !selected.contains("UNSELECTED_ONLY"));

    let mut markdown = capture.clone();
    markdown["format"] = json!("markdown");
    let markdown = export(&markdown);
    let fenced = markdown.split_once("\n\n`````json\n").unwrap().1;
    assert_eq!(fenced.strip_suffix("`````\n").unwrap(), selected);

    let mut complete = capture.clone();
    complete["selection"] = json!({"mode":"complete"});
    let export: Value = serde_json::from_str(&export(&complete)).unwrap();
    assert_eq!(export["omitted_rows"], 0);
    for (number, original) in capture["pages"].as_array().unwrap().iter().enumerate() {
        assert_eq!(export["pages"][number]["request"], original["request"]);
        assert_eq!(export["pages"][number]["response"], original["response"]);
    }
}

#[test]
fn selected_record_exports_preserve_disclosure_and_refuse_unknown_ids() {
    let mut capture = json!({
      "schema":"airk.workbench.export-request/1","kind":"records","format":"json",
      "selection":{"mode":"subset","filter":"Decision","rows":null},
      "pages":[{"request":{"name":"read_work","view":"list"},"response":{"schema":"airk.workbench.read-work-list/1",
        "result":{"disclosure":"titles_only","next_cursor":"accepted-record-cursor","records":[
          {"ref":{"class":"decision","id":"one"},"record":{"title":"Decision A","full_text":null,"citations":[{"locator":{"source_relative_path":"notes/a.md","publication":"a"}}]}},
          {"ref":{"class":"brief","id":"two"},"record":{"title":"Other brief","full_text":null}}
        ]}}}]
    });
    let project = |value: &Value| render(&decode(&serde_json::to_vec(value).unwrap()).unwrap());
    let out: Value = serde_json::from_str(&project(&capture).unwrap()).unwrap();
    assert_eq!(out["omitted_rows"], 1);
    assert_eq!(
        out["pages"][0]["observations"]["result"]["disclosure"],
        "titles_only"
    );
    assert_eq!(
        out["pages"][0]["observations"]["result"]["next_cursor"],
        "accepted-record-cursor"
    );
    assert_eq!(
        out["pages"][0]["rows"][0]["value"]["record"],
        capture["pages"][0]["response"]["result"]["records"][0]["record"]
    );
    capture["selection"]["rows"] = json!(["1:/result/records/20"]);
    assert!(project(&capture).is_err());
}
