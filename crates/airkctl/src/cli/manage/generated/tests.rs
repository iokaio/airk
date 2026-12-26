// SPDX-License-Identifier: Apache-2.0
use super::super::tests::{DOCS, DOCS_ROOT, SHARED_ROOT};
use super::*;

const GIB: u64 = 1 << 30;

fn status(document: Value) -> GeneratedFilesStatus {
    serde_json::from_value(document).unwrap()
}

/// 40 folders of logs, and the packages of Python in another source folder.
fn found(truncated: bool) -> Value {
    let mut found = json!({"files": 5_000, "source_bytes": 3 * GIB, "total_folders": 41, "places": [
        {"root": DOCS_ROOT, "place": {"parent": "runs", "name": "logs"}, "folders": 40,
         "reason": "generated_files", "files": 4_000, "source_bytes": 2 * GIB},
        {"root": SHARED_ROOT, "alias": "shared", "place": {"path": "env/lib"}, "folders": 1,
         "reason": "python_packages", "files": 1_000, "source_bytes": GIB},
    ]});
    if truncated {
        found["total_folders"] = json!(90);
        found["truncated"] = json!(true);
    }
    found
}

const ROWS: &str = "    logs/ in 40 subfolders of runs/ (2.0 GiB, 4000 files)\n    @shared/env/lib/ (1.0 GiB, 1000 files, installed Python packages)\n";

#[test]
fn a_status_says_what_is_left_out_kept_or_only_suggested() {
    let id: IndexId = DOCS.parse().unwrap();
    let text = |document| status_text(id, &status(document));
    let left_out = |total: &str, rows: &str| {
        format!(
            "  Generated files left out: 5000 files (3.0 GiB) in {total} folders\n    These are files that a program wrote by itself, such as logs.\n{rows}    To keep some of them: airk folder edit {DOCS} --keep-generated <directory> --preview\n"
        )
    };
    assert_eq!(
        text(json!({"rule": 1, "state": "on", "left_out": found(false)})),
        left_out("41", ROWS)
    );
    // The total stays complete when the list is not.
    assert_eq!(
        text(json!({"rule": 1, "state": "on", "left_out": found(true)})),
        left_out(
            "90",
            &format!("{ROWS}    and other folders that are not listed here\n")
        )
    );
    let kept = json!([
        {"root": DOCS_ROOT, "place": {"parent": "", "name": "logs"}},
        {"root": SHARED_ROOT, "alias": "shared", "place": {"parent": "", "name": "logs"}},
        {"root": SHARED_ROOT, "alias": "shared", "place": {"path": "env"}},
    ]);
    let rows = format!(
        "    logs/ in every subfolder\n    logs/ in every subfolder of @shared/\n    @shared/env/\n    To take one back: airk folder edit {DOCS} --stop-keeping-generated <directory> --preview\n"
    );
    assert_eq!(
        text(json!({"rule": 1, "state": "on", "kept": kept, "pending": true})),
        format!(
            "  Generated files: AIRK shows what it leaves out after the next complete check of the folder\n  Generated files kept in the index:\n{rows}"
        )
    );
    assert_eq!(
        text(json!({"rule": 1, "state": "off", "kept": kept})),
        format!(
            "  Generated files: indexed, as you chose\n    To leave them out: airk folder edit {DOCS} --leave-out-generated on --preview\n  Kept when you leave out generated files again:\n{rows}"
        )
    );
    assert_eq!(
        text(json!({"rule": 1, "state": "suggested", "suggested": found(false)})),
        format!(
            "  Suggestion: leave out 5000 files (3.0 GiB) in 41 folders with files that a program wrote by itself, such as logs\n{ROWS}    To leave them out: airk folder edit {DOCS} --leave-out-generated on --preview\n    To index them and end this suggestion: airk folder edit {DOCS} --leave-out-generated off --preview\n"
        )
    );
    // Nothing was found, or no check has looked yet.
    for quiet in [
        json!({"rule": 1, "state": "on"}),
        json!({"rule": 1, "state": "suggested", "pending": true}),
    ] {
        assert_eq!(text(quiet), "");
    }
}

/// The option that a review prints is one that this command takes back.
#[test]
fn the_review_of_a_new_folder_prints_an_option_that_works() {
    let shown = |document| setup_text(&status(document), Shell::Posix);
    let mut left_out = found(false);
    assert_eq!(
        shown(json!({"rule": 1, "state": "on", "left_out": left_out})),
        format!(
            "  Generated files left out: 5000 files (3.0 GiB) in 41 folders\n    These are files that a program wrote by itself, such as logs.\n{ROWS}    To keep some of them, run the command again and add, for example: --keep-generated 'runs/*/logs/'\n    To index them all, add: --leave-out-generated off\n"
        )
    );
    // `*` in a name of the folder itself cannot be written as an option.
    left_out["places"][0]["place"] = json!({"path": "a*"});
    left_out["places"][1]["place"] = json!({"path": "b?"});
    let text = shown(json!({"rule": 1, "state": "on", "left_out": left_out}));
    assert!(!text.contains("--keep-generated"), "{text}");
    assert_eq!(
        shown(json!({"rule": 1, "state": "off"})),
        "  Generated files: indexed. These are files that a program wrote by itself, such as logs.\n"
    );
    assert_eq!(shown(json!({"rule": 1, "state": "on"})), "");
}

#[test]
fn a_directory_or_one_star_before_the_last_name_is_a_place() {
    for (typed, place) in [
        ("logs/", FolderPlace::folder("logs")),
        ("runs/1/logs", FolderPlace::folder("runs/1/logs")),
        ("*/logs/", FolderPlace::class("", "logs")),
        ("a/runs/*/logs/", FolderPlace::class("a/runs", "logs")),
    ] {
        assert_eq!(
            parsed(KEEP, typed).map_err(|failure| failure.error),
            Ok(place),
            "{typed}"
        );
    }
    for typed in [
        ".",
        "*",
        "runs/*",
        "*/*/logs",
        "runs/*/a/logs",
        "r?ns/*/logs",
        "logs*",
    ] {
        let failure = parsed(KEEP, typed).unwrap_err();
        assert_eq!(failure.error.code, "invalid_location", "{typed}");
    }
}
