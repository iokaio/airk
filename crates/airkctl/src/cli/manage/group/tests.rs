// SPDX-License-Identifier: Apache-2.0
use super::super::tests::*;
use super::*;
use crate::contract::{ExitClass, reads::read_base};
use airk_core::agent_workspace::WorkspaceScopeDefaultsResult;
use clap::Parser;

#[test]
fn list_and_show_name_each_rule_with_its_id() {
    let native = Library::new();
    let everything = format!(
        "Everything ({EVERYTHING})\n  subtree Payments:.  {PAYMENTS_RULE}\n  subtree Docs:.  rule_09090909090909090909090909090909\n  subtree Docs:.  rule_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a\n"
    );
    let shown = show(&native, "everything").unwrap();
    assert_eq!(shown.text, everything);
    let shown = data(Ok(shown));
    assert_eq!(shown["catalog_revision"], 9);
    assert_eq!(
        shown["group"],
        json!({"id": EVERYTHING, "name": "Everything", "definition_revision": 5,
            "scope_revision": 6, "defaults_revision": 7, "default_indexes": [],
            "group": {"rules": 0, "repositories": 0, "exclusions": 0}})
    );
    assert_eq!(shown["members"][0]["index_id"], PAYMENTS);
    assert_eq!(shown["members"][0]["rules"][0]["id"], PAYMENTS_RULE);
    let listed = list(&native).unwrap();
    assert_eq!(
        listed.text,
        format!(
            "{everything}Specs ({SPECS})\n  subtree Docs:specs  rule_0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b\n"
        )
    );
    let listed = data(Ok(listed));
    assert_eq!(listed["groups"][1]["group"]["id"], SPECS);
    assert_eq!(
        listed["groups"][1]["members"][0]["rules"][0]["at"]["path"],
        "specs"
    );
    native.groups.borrow_mut().clear();
    assert_eq!(
        list(&native).unwrap().text,
        "No groups. Create one with: airk group create <name> --member <folder>"
    );
}

fn parsed(arguments: &[&str]) -> GroupCommand {
    match super::super::super::Cli::try_parse_from(["airk", "group"].iter().chain(arguments)) {
        Ok(cli) => match cli.command {
            super::super::super::Command::Group { command } => command,
            _ => panic!("a group command"),
        },
        Err(error) => panic!("{arguments:?}: {error}"),
    }
}

fn edit_of(arguments: &[&str]) -> Box<EditGroup> {
    let GroupCommand::Edit(command) = parsed(&[&["edit", "Everything"], arguments].concat()) else {
        panic!("an edit")
    };
    command
}

/// A whole folder is one rule for each of its enabled roots; the other forms
/// are one rule each.
#[test]
fn members_and_locations_become_rules() {
    let native = Library::new();
    let library = Catalog::read(&native).unwrap();
    let GroupCommand::Create { members, rules, .. } = parsed(&[
        "create",
        "New",
        "--member",
        "Docs",
        "--path",
        "Payments:src/",
        "--repo",
        "Payments:libs/core",
        "--exclude-path",
        "Docs:@shared/old",
    ]) else {
        panic!("a create")
    };
    let drafts = rules.drafts(&members, &native, &library).unwrap();
    let draft = |index: &str, root: &str, path: &str, mode: &str| json!({"at": {"index_id": index, "source_root_id": root, "path": path}, "mode": mode});
    assert_eq!(
        serde_json::to_value(drafts).unwrap(),
        json!([
            draft(DOCS, DOCS_ROOT, "", "subtree"),
            draft(DOCS, SHARED_ROOT, "", "subtree"),
            draft(PAYMENTS, PAYMENTS_ROOT, "src", "subtree"),
            draft(PAYMENTS, PAYMENTS_ROOT, "libs/core", "repository"),
            draft(DOCS, SHARED_ROOT, "old", "exclude"),
        ])
    );
    for source in native.sources.borrow_mut().iter_mut() {
        source.enabled = false;
    }
    assert_eq!(
        refusal_of(rules.drafts(&members, &native, &library)).1,
        "selection_empty"
    );
}

#[test]
fn an_edit_changes_the_name_or_the_rules() {
    assert!(edit_of(&["--rename", "All"]).check().unwrap().is_empty());
    assert_eq!(
        edit_of(&["--add", "Docs", "--remove", PAYMENTS_RULE])
            .check()
            .unwrap()
            .len(),
        1
    );
    for (arguments, code) in [
        (&[][..], "invalid_argument"),
        (&["--rename", "All", "--add", "Docs"], "invalid_argument"),
        (&["--remove", "rule_1"], "invalid_argument"),
        (&["--path", "src"], "invalid_location"),
        (&["--repo", "Docs:../x"], "invalid_location"),
        (&["--rename", ""], "invalid_name"),
    ] {
        assert_eq!(
            refusal_of(edit_of(arguments).check()),
            (ExitClass::Usage, code.into()),
            "{arguments:?}"
        );
    }
}

/// The service replaces the complete rule set, so an edit sends every rule
/// that stays.
#[test]
fn an_edit_keeps_the_rules_it_does_not_name() {
    let native = Library::new();
    let library = Catalog::read(&native).unwrap();
    let group = library.group("Everything").unwrap();
    let removed = [PAYMENTS_RULE.to_owned().try_into().unwrap()];
    let added = GroupRuleDraft {
        at: at(PAYMENTS, PAYMENTS_ROOT, "src"),
        mode: RuleMode::Subtree,
    };
    let present = GroupRuleDraft {
        at: at(DOCS, DOCS_ROOT, ""),
        mode: RuleMode::Subtree,
    };
    let rules = edited_rules(
        group,
        &library,
        vec![added.clone(), present.clone()],
        &removed,
    )
    .unwrap();
    assert_eq!(
        rules,
        [
            present,
            GroupRuleDraft {
                at: at(DOCS, SHARED_ROOT, ""),
                mode: RuleMode::Subtree,
            },
            added,
        ]
    );
    let other = ["rule_0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b"
        .to_owned()
        .try_into()
        .unwrap()];
    assert_eq!(
        refusal_of(edited_rules(group, &library, Vec::new(), &other)).1,
        "rule_not_found",
        "the rule of another group"
    );
}

#[test]
fn a_workspace_default_names_one_scope_or_clears_it() {
    let answered = || {
        let defaults: WorkspaceScopeDefaultsResult =
            serde_json::from_value(json!({"entries": []})).unwrap();
        Ok(ControlResponse::WorkspaceScopeDefaults(defaults))
    };
    let native = Library::new().script(
        "workspace_scope_default",
        [answered(), answered(), answered(), lost()],
    );
    let set = |base: Option<&str>| {
        let base = base.map(|base| read_base(base).unwrap());
        set_default(&native, vec!["/work".into()], base.as_ref())
    };
    let saved = set(Some("Docs")).unwrap();
    assert_eq!(saved.text, "Saved the default scope of /work.");
    assert_eq!(data(Ok(saved)), json!({"schema": 1, "entries": []}));
    set(Some("group:Everything")).unwrap();
    assert_eq!(
        set(None).unwrap().text,
        "Removed the default scope of /work."
    );
    let request = |indexes: Value, groups: Value| {
        json!({"workspace_scope_default":
            {"folders": ["/work"], "index_ids": indexes, "index_set_ids": groups}})
    };
    assert_eq!(
        *native.changes.borrow(),
        [
            request(json!([DOCS]), json!([])),
            request(json!([]), json!([EVERYTHING])),
            request(json!([]), json!([])),
        ]
    );
    assert_eq!(
        refusal_of(set(None)),
        (
            ExitClass::OutcomeUnknown,
            "service_request_outcome_unknown".into()
        )
    );
    // An unknown name reaches no change.
    assert_eq!(refusal_of(set(Some("Nothing"))).1, "scope_name_unknown");
    assert_eq!(native.count("workspace_scope_default"), 4);
}

#[test]
fn a_default_needs_a_workspace_and_a_scope_or_clear() {
    let line = |arguments: &[&str]| {
        super::super::super::Cli::try_parse_from(
            ["airk", "group", "default"].iter().chain(arguments),
        )
        .is_ok()
    };
    assert!(line(&["--workspace", ".", "--in", "Docs"]));
    assert!(line(&["--workspace", ".", "--clear"]));
    assert!(!line(&["--in", "Docs"]));
    assert!(!line(&["--workspace", "."]));
    assert!(!line(&["--workspace", ".", "--in", "Docs", "--clear"]));
}
