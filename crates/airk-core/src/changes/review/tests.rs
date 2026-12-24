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
