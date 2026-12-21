// SPDX-License-Identifier: Apache-2.0
use super::super::tests::*;
use super::*;
use clap::Parser;

#[test]
fn access_lists_every_folder() {
    let native = Library::new();
    let listed = access(&native).unwrap();
    assert_eq!(listed.text, "Payments: off\nDocs: on\n");
    assert_eq!(
        data(Ok(listed)),
        json!({"catalog_revision": 9, "folders": [
            {"index_id": PAYMENTS, "name": "Payments", "availability": null},
            {"index_id": DOCS, "name": "Docs", "availability": {"index_id": DOCS,
                "enabled": true, "revision": 8, "roots": [], "exclusions": []}},
        ]})
    );
    native.indexes.borrow_mut().clear();
    assert_eq!(access(&native).unwrap().text, "No folders.");
}

#[test]
fn a_connection_names_a_client_and_a_scope() {
    let line = |arguments: &[&str]| {
        super::super::super::Cli::try_parse_from(["airk", "mcp"].iter().chain(arguments)).is_ok()
    };
    assert!(line(&["connect", "codex", "--in", "group:Everything"]));
    assert!(line(&[
        "connect",
        "codex",
        "--in",
        "Docs",
        "--project-folder",
        "."
    ]));
    assert!(line(&["config", "codex"]));
    assert!(line(&["disconnect", "codex"]));
    assert!(line(&["access", "list"]));
    assert!(!line(&["connect", "codex"]), "the scope is required");
    assert!(
        !line(&["connect", "--in", "Docs"]),
        "the client is required"
    );
    assert!(!line(&["connect", "nothing", "--in", "Docs"]));
    for client in [
        "codex",
        "claude",
        "vscode",
        "copilot",
        "grok",
        "antigravity",
    ] {
        assert!(line(&["connect", client, "--in", "Docs", "--preview"]));
        assert!(line(&["config", client]));
        assert!(line(&["disconnect", client, "--apply", "mcp_1"]));
    }
    assert!(!line(&[
        "disconnect",
        "codex",
        "--preview",
        "--apply",
        "mcp_1"
    ]));
}

/// The endpoint and the defaults come from the service. Without it, the
/// client files are still reported. Every agent home is a private folder.
#[test]
fn status_without_a_service_still_reports_the_clients() {
    let root = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let (control, project) = (root.path().join("control"), root.path().join("project"));
    std::fs::create_dir_all(&control).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    let shown = manage::list(&manage::Inputs {
        control: &control,
        version: VERSION,
        projects: vec![project],
        user: false,
    })
    .unwrap();
    assert!(
        shown["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["status"].is_null())
    );
    assert!(crate::agents::endpoint(&control, VERSION).is_err());
}
