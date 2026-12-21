// SPDX-License-Identifier: Apache-2.0
use super::super::tests::*;
use super::*;
use crate::contract::ExitClass;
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

/// The report of the shared client-file writer, in words.
#[test]
fn an_edit_report_names_each_file_and_its_copy() {
    let report = json!({"schema": 1, "blockers": [], "actions": [
        {"file": "/home/me/.codex/config.toml", "changed": true, "error": null,
            "recovery": {"message": "The earlier file was kept as config.toml.airk-1."}},
        {"file": "/home/me/.claude.json", "changed": false, "error": null},
    ]});
    let shown = edited(report.clone()).unwrap();
    assert_eq!(
        shown.text,
        "Changed /home/me/.codex/config.toml\nThe earlier file was kept as config.toml.airk-1.\nAlready set: /home/me/.claude.json\n"
    );
    assert_eq!(data(Ok(shown)), report);
    assert_eq!(
        edited(json!({"schema": 1, "actions": [], "blockers": []}))
            .unwrap()
            .text,
        "Nothing to change."
    );
}

/// A client file that could not be changed fails the command.
#[test]
fn a_failed_edit_is_a_failure_with_the_report() {
    let report = json!({"schema": 1, "blockers": [], "actions": [
        {"file": "/a", "changed": true, "error": null},
        {"file": "/b", "changed": false, "error": "the file is locked"},
    ]});
    let failure = edited(report.clone()).err().unwrap();
    assert_eq!(failure.class, ExitClass::Refused);
    assert_eq!(failure.error.code, "agent_config_edit_refused");
    assert_eq!(failure.error.message, "the file is locked");
    assert_eq!(failure.data.unwrap().into_value(), report);
}

#[test]
fn skills_are_listed_for_each_agent() {
    assert_eq!(
        skills_text(&json!([
            {"agent": "claude", "skills": [
                {"skill": "airk-search", "status": "installed"},
                {"skill": "airk-review", "status": "not_installed"}]},
            {"agent": "codex", "skills": []},
        ])),
        "claude\n  airk-search  installed\n  airk-review  not installed\ncodex\n"
    );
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
}

/// The endpoint and the defaults come from the service. Without it, the
/// client files are still reported. Every agent home is a private folder.
#[test]
fn status_without_a_service_still_reports_the_clients() {
    let root = tempfile::tempdir().unwrap();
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
