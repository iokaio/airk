// SPDX-License-Identifier: Apache-2.0
use super::super::tests::*;
use super::*;
use crate::contract::ExitClass;
use airk_core::location_tree::LocationTreeReply;
use clap::Parser;

fn payments_row() -> Value {
    json!({
        "index": {
            "id": PAYMENTS, "name": "Payments",
            "backing": {"binding": "a1".repeat(32), "root": "/work/Payments",
                "data_root": "/airk/Payments", "collection": "default"},
            "definition_revision": 3, "source_revision": 4, "policy": null,
            "tombstone": false, "source_import": "complete",
        },
        "sources": [{"id": PAYMENTS_ROOT, "index_id": PAYMENTS,
            "canonical_path": format!("/source/{PAYMENTS_ROOT}"),
            "owner": true, "enabled": true, "aliases": []}],
        "availability": null,
    })
}

#[test]
fn list_and_show_keep_the_native_rows() {
    let native = Library::new();
    let listed = list(&native).unwrap();
    assert_eq!(
        listed.text,
        format!("Payments  {PAYMENTS}  /work/Payments\nDocs  {DOCS}  /work/Docs  MCP on\n")
    );
    let listed = data(Ok(listed));
    assert_eq!(listed["catalog_revision"], 9);
    assert_eq!(listed["folders"][0], payments_row());
    assert_eq!(
        listed["folders"][1]["sources"][1]["aliases"],
        json!(["shared"])
    );
    assert_eq!(
        listed["folders"][1]["availability"],
        json!({"index_id": DOCS, "enabled": true, "revision": 8, "roots": [], "exclusions": []})
    );
    assert_eq!(
        data(show(&native, "payments")),
        json!({"catalog_revision": 9, "folder": payments_row()})
    );
    // None of these directories exists here.
    assert_eq!(
        show(&native, "Docs").unwrap().text,
        format!(
            "Docs ({DOCS})\n  Path: /work/Docs (not found)\n  Storage: /airk/Docs (not found)\n  Also: @shared /source/{SHARED_ROOT} (not found)\n  MCP access: on\n"
        )
    );
    assert_eq!(
        refusal_of(show(&native, "Everything")),
        (ExitClass::Refused, "scope_name_unknown".into())
    );
    assert!(native.changes.borrow().is_empty());
}

/// A folder that was deleted keeps its row and says so.
#[test]
fn show_marks_only_a_directory_that_is_not_there() {
    let place = tempfile::tempdir().unwrap();
    let path = place.path().join("Docs");
    let text = path.to_str().unwrap();
    assert_eq!(gone(text), " (not found)");
    std::fs::create_dir(&path).unwrap();
    assert_eq!(gone(text), "");
}

#[test]
fn an_empty_library_is_a_success_that_names_the_first_step() {
    let native = Library::new();
    native.indexes.borrow_mut().clear();
    let listed = list(&native).unwrap();
    assert_eq!(
        listed.text,
        "No folders. Add one with: airk folder add <path> --name <name>"
    );
    assert_eq!(data(Ok(listed))["folders"], json!([]));
}

fn parsed(arguments: &[&str]) -> FolderCommand {
    let line = ["airk", "folder"].iter().chain(arguments);
    match super::super::super::Cli::try_parse_from(line) {
        Ok(cli) => match cli.command {
            super::super::super::Command::Folder { command } => command,
            _ => panic!("a folder command"),
        },
        Err(error) => panic!("{arguments:?}: {error}"),
    }
}

fn change(arguments: &[&str]) -> Result<FolderEdit, CliFailure> {
    let FolderCommand::Edit(command) = parsed(&[&["edit", "Docs"], arguments].concat()) else {
        panic!("an edit")
    };
    command.change()
}

/// `airk folder add` keeps the new index current unless the user says no.
#[test]
fn a_new_folder_is_watched_by_default() {
    let watching = |arguments: &[&str]| {
        let FolderCommand::Add(add) =
            parsed(&[&["add", "work", "--name", "Work"], arguments].concat())
        else {
            panic!("an add")
        };
        add.watch
    };
    assert_eq!(watching(&[]), "on");
    assert_eq!(watching(&["--watch", "off"]), "off");
}

#[test]
fn an_edit_makes_one_valid_change() {
    assert!(
        matches!(change(&["--rename", "Papers"]), Ok(FolderEdit::Rename(name)) if name == "Papers")
    );
    assert!(matches!(
        change(&["--watch", "off"]),
        Ok(FolderEdit::Watch(false))
    ));
    assert!(matches!(
        change(&["--mcp", "on", "--mcp-exclude", "a", "--mcp-exclude", "b/", "--mcp-remove-exclusion", "c"]),
        Ok(FolderEdit::Mcp { enabled: Some(true), add, remove }) if add == ["a", "b/"] && remove == ["c"]
    ));
    for (arguments, code) in [
        (&[][..], "invalid_argument"),
        (&["--rename", "A", "--watch", "on"], "invalid_argument"),
        (&["--exclude", "a", "--mcp", "off"], "invalid_argument"),
        (&["--watch", "on", "--preview"], "invalid_argument"),
        (&["--rename", "a\nb"], "invalid_name"),
        (&["--exclude", "../private"], "invalid_location"),
        (&["--exclude", "Docs:specs"], "invalid_location"),
        (&["--mcp-exclude", "/etc"], "invalid_location"),
    ] {
        assert_eq!(
            refusal_of(change(arguments)),
            (ExitClass::Usage, code.into()),
            "{arguments:?}"
        );
    }
}

/// Each edit as the service gets it.
#[test]
fn an_edit_becomes_one_native_operation() {
    let native = Library::new();
    let library = Catalog::read(&native).unwrap();
    let edited =
        |arguments: &[&str]| folder_edit(&native, &library, "Docs", change(arguments).unwrap());
    let operation = |arguments: &[&str]| match edited(arguments) {
        Ok(Edit::Operation(operation)) => serde_json::to_value(operation).unwrap(),
        Ok(Edit::Source(..)) => panic!("{arguments:?}: not a source change"),
        Err(failure) => panic!("{arguments:?}: {}", failure.error.message),
    };
    assert_eq!(
        operation(&["--rename", "Papers"]),
        json!({"operation": "rename_index", "id": DOCS,
            "expected_definition_revision": 3, "name": "Papers"})
    );
    let location =
        |root: &str, path: &str| json!({"index_id": DOCS, "source_root_id": root, "path": path});
    assert_eq!(
        operation(&["--mcp-exclude", "private/", "--mcp-exclude", "@shared/keys"]),
        json!({"operation": "set_agent_availability", "id": DOCS, "expected_revision": 8,
            "enabled": true, "exclusions": [
                location(DOCS_ROOT, "private"), location(SHARED_ROOT, "keys")]})
    );
    assert_eq!(
        operation(&["--mcp", "off"]),
        json!({"operation": "set_agent_availability", "id": DOCS, "expected_revision": 8,
            "enabled": false, "exclusions": []})
    );
    for (path, root, kind, below) in [
        ("old/notes.md", DOCS_ROOT, "exact", "old/notes.md"),
        ("old/", DOCS_ROOT, "subtree", "old"),
        ("@shared/old/", SHARED_ROOT, "subtree", "old"),
    ] {
        let Ok(Edit::Source(index, change)) = edited(&["--exclude", path]) else {
            panic!("{path}: a source change")
        };
        assert_eq!(index.to_string(), DOCS);
        assert_eq!(
            serde_json::to_value(change).unwrap(),
            json!({"operation": "trim_path", "source_root_id": root, "kind": kind, "path": below}),
            "{path}"
        );
    }
    // An exclusion that is not there cannot be taken away.
    assert_eq!(
        refusal_of(edited(&["--mcp-remove-exclusion", "private"])),
        (ExitClass::Refused, "location_not_found".into())
    );
}

/// A folder without a record starts from off, and a turned-off root is not a
/// place to name.
#[test]
fn mcp_access_starts_from_off() {
    let native = Library::new();
    let library = Catalog::read(&native).unwrap();
    let access =
        |arguments: &[&str]| folder_edit(&native, &library, "Payments", change(arguments).unwrap());
    let Ok(Edit::Operation(operation)) = access(&["--mcp", "on"]) else {
        panic!("an availability change")
    };
    assert_eq!(
        serde_json::to_value(operation).unwrap(),
        json!({"operation": "set_agent_availability", "id": PAYMENTS, "expected_revision": null,
            "enabled": true, "exclusions": []})
    );
    native.sources.borrow_mut()[0].enabled = false;
    assert_eq!(
        refusal_of(access(&["--mcp-exclude", "private"])),
        (ExitClass::Refused, "location_not_found".into())
    );
}

#[test]
fn a_collection_name_follows_the_folder_name() {
    for (name, collection) in [
        ("Payments", "payments"),
        ("My Docs (2026)", "my-docs-2026"),
        ("  -- ", "index"),
        ("Überblick", "berblick"),
        ("資料", "index"),
    ] {
        assert_eq!(collection_from(name), collection, "{name}");
    }
    assert_eq!(collection_from(&"a".repeat(80)).len(), 64);
}

#[test]
fn a_tree_page_is_rows_and_a_next_command() {
    let reply: LocationTreeReply = serde_json::from_value(json!({
        "status": {
            "scope": "group:Everything",
            "members": [
                {"index_id": PAYMENTS, "name": "Payments",
                    "revision": format!("airk-r1:{}:3:{}", "1a".repeat(16), "2b".repeat(32))},
                {"index_id": DOCS, "name": "Docs",
                    "revision": format!("airk-r1:{}:4:{}", "3c".repeat(16), "4d".repeat(32))},
            ],
            "selection": {"include": [{"mode": "subtree",
                "at": {"index_id": PAYMENTS, "source_root_id": PAYMENTS_ROOT, "path": ""}}]},
            "coverage": "partial",
            "coverage_gaps": [{"reason": "scan_incomplete", "index_id": DOCS}],
        },
        "rows": [
            {"at": {"index_id": PAYMENTS, "source_root_id": PAYMENTS_ROOT, "path": ""},
                "path": ".", "kind": "root", "level": 0, "children": true, "coverage": "complete"},
            {"at": {"index_id": PAYMENTS, "source_root_id": PAYMENTS_ROOT, "path": "libs/core"},
                "path": "libs/core", "kind": "repository", "level": 1, "children": false,
                "coverage": "repository_uncertain"},
        ],
        "total": {"kind": "at_least", "count": 40},
        "continuation": "next-page",
    }))
    .unwrap();
    let answer = tree_answer(&reply, |token| {
        format!("airk folder tree --in Everything --continue {token}")
    })
    .unwrap();
    assert_eq!(
        answer.text,
        "group:Everything   2 folders   Coverage partial\nGap   scan incomplete in Docs\n\n\
         Payments:.  [root]\n  Payments:libs/core  [repository]  (repository not settled)\n\n\
         Directories on this page: 2\nTotal at least 40\n\
         Next page: airk folder tree --in Everything --continue next-page\n"
    );
    let document = data(Ok(answer));
    assert_eq!(document["scope"], "group:Everything");
    assert_eq!(document["coverage"], "partial");
    assert_eq!(document["rows"][1]["path"], "libs/core");
    assert_eq!(document["total"], json!({"kind": "at_least", "count": 40}));
    assert_eq!(document["continuation"], "next-page");
}

#[test]
fn tree_limits_are_checked_by_the_parser() {
    let line = |option: &str, value: &str| {
        super::super::super::Cli::try_parse_from([
            "airk", "folder", "tree", "--in", "Docs", option, value,
        ])
        .is_ok()
    };
    assert!(line("--depth", "16") && line("--limit", "500"));
    for (option, value) in [
        ("--depth", "0"),
        ("--depth", "17"),
        ("--limit", "0"),
        ("--limit", "501"),
    ] {
        assert!(!line(option, value), "{option} {value}");
    }
}
