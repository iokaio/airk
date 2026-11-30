// SPDX-License-Identifier: Apache-2.0
//! Schema checks for the adversarial scenario files. They run on every build; the
//! dispatcher runs are in `airk-cli/tests/adversarial`.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use toml::{Table, Value};

/// Names of the evaluation repositories and their owners. Scenarios are synthetic.
const EVALUATION_LITERALS: [&str; 4] = ["munarium", "askthefiles", "servicewire", "tylerje"];
const REASONS: [&str; 4] = ["nothing_to_add", "already_supplied", "observed", "disabled"];

fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/service_runtime/agent_hooks/adversarial")
}

fn case_ids() -> BTreeSet<String> {
    (1..=10).map(|i| format!("C{i}")).chain((1..=42).map(|i| format!("N{i}"))).collect()
}

fn string<'a>(table: &'a Table, key: &str, context: &str) -> &'a str {
    table
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| panic!("{context}: missing {key}"))
}

fn files(table: &Table, context: &str) -> BTreeMap<String, String> {
    table
        .get("files")
        .and_then(Value::as_table)
        .unwrap_or_else(|| panic!("{context}: missing files"))
        .iter()
        .map(|(path, text)| {
            assert!(
                !path.starts_with('/') && !path.contains("..") && !path.contains('\\'),
                "{context}: unsafe path {path}"
            );
            let text = text.as_str().unwrap_or_else(|| panic!("{context}: {path} is not text"));
            (path.clone(), text.to_owned())
        })
        .collect()
}

/// Checks one scenario and returns whether it is a positive control.
fn check_scenario(case: &str, scenario: &Table, ids: &mut BTreeSet<String>) -> bool {
    let id = string(scenario, "id", case);
    assert!(id.starts_with(&format!("{case}-")), "{id}: the ID must start with {case}-");
    assert!(ids.insert(id.to_owned()), "{id}: duplicate scenario ID");
    let finding = string(scenario, "finding", id);
    assert!(finding.contains("/reviews/") && finding.contains(".md"), "{id}: finding must name a review report");
    string(scenario, "prompt", id);
    let mut tree = files(scenario, id);
    for generate in scenario.get("generate").and_then(Value::as_array).into_iter().flatten() {
        let generate = generate.as_table().unwrap_or_else(|| panic!("{id}: generate entry"));
        let pattern = string(generate, "pattern", id);
        let count = generate.get("count").and_then(Value::as_integer).unwrap_or(0);
        assert!(pattern.contains("{n}") && (1..=200).contains(&count), "{id}: generate needs {{n}} and 1-200 copies");
        let text = string(generate, "text", id);
        for n in 1..=count {
            tree.insert(pattern.replace("{n}", &n.to_string()), text.replace("{n}", &n.to_string()));
        }
    }
    for commit in scenario.get("history").and_then(Value::as_array).into_iter().flatten() {
        let commit = commit.as_table().unwrap_or_else(|| panic!("{id}: history entry"));
        string(commit, "message", id);
        tree.extend(files(commit, id));
    }
    let events = scenario.get("events").and_then(Value::as_array).unwrap_or_else(|| panic!("{id}: missing events"));
    assert!(!events.is_empty(), "{id}: no events");
    for event in events {
        let event = event.as_table().unwrap_or_else(|| panic!("{id}: event"));
        let tool = string(event, "tool", id);
        assert!(["read", "search", "edit", "other", "mutate", "command"].contains(&tool), "{id}: tool {tool}");
        if tool == "command" {
            let argv = event.get("argv").and_then(Value::as_array).map_or(0, Vec::len);
            assert!(argv >= 2, "{id}: a command step needs its argv");
            continue;
        }
        if tool == "mutate" {
            if event.contains_key("files") {
                tree.extend(files(event, id));
            }
            for path in event.get("remove").and_then(Value::as_array).into_iter().flatten() {
                let path = path.as_str().unwrap_or_default();
                assert!(tree.remove(path).is_some(), "{id}: mutate removes a missing file {path}");
            }
            continue;
        }
        for range in event.get("returned").and_then(Value::as_array).into_iter().flatten() {
            let range = range.as_table().unwrap_or_else(|| panic!("{id}: range"));
            let path = string(range, "path", id);
            let text = tree.get(path).unwrap_or_else(|| panic!("{id}: returned range names a missing file {path}"));
            let first = range.get("first").and_then(Value::as_integer).unwrap_or(0);
            let last = range.get("last").and_then(Value::as_integer).unwrap_or(0);
            let lines = i64::try_from(text.lines().count()).unwrap();
            assert!(1 <= first && first <= last && last <= lines, "{id}: range {first}-{last} outside {path} ({lines} lines)");
            assert!(last - first < 256, "{id}: a returned range holds at most 256 lines (the hook observation limit)");
        }
    }
    let expect = scenario.get("expect").and_then(Value::as_table).unwrap_or_else(|| panic!("{id}: missing expect"));
    let silent = expect.get("silent").map(|value| {
        value.as_array().unwrap_or_else(|| panic!("{id}: silent is a list of reasons")).iter().for_each(|reason| {
            let reason = reason.as_str().unwrap_or_default();
            assert!(REASONS.contains(&reason), "{id}: reason {reason} is not a silent reason");
        });
    });
    let listed = |key: &str| expect.get(key).and_then(Value::as_array).is_some_and(|list| !list.is_empty());
    assert!(silent.is_some() || listed("forbidden") || listed("required"), "{id}: expect needs silent, forbidden or required");
    listed("required")
}

#[test]
fn adversarial_scenarios_are_well_formed_synthetic_and_reconciled() {
    let known_ids = case_ids();
    let mut ids = BTreeSet::new();
    let mut files_seen = 0;
    let mut controls = BTreeSet::new();
    for entry in fs::read_dir(directory().join("scenarios")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "toml") {
            continue;
        }
        files_seen += 1;
        let text = fs::read_to_string(&path).unwrap();
        let lower = text.to_ascii_lowercase();
        for literal in EVALUATION_LITERALS {
            assert!(!lower.contains(literal), "{} contains the evaluation literal {literal}", path.display());
        }
        let table: Table = text.parse().unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let case = string(&table, "case", &path.display().to_string());
        assert!(known_ids.contains(case), "{case} is not a Bearing case");
        assert_eq!(path.file_stem().and_then(|stem| stem.to_str()), Some(case), "{} names case {case}", path.display());
        assert!(string(&table, "switch", case).starts_with("hooks.facts."), "{case}: switch must be a hooks.facts key");
        let mut has_control = false;
        for scenario in table.get("scenario").and_then(Value::as_array).into_iter().flatten() {
            if check_scenario(case, scenario.as_table().unwrap(), &mut ids) {
                has_control = true;
                controls.insert(string(scenario.as_table().unwrap(), "id", case).to_owned());
            }
        }
        assert!(has_control, "{case}: every case file needs a positive control (a scenario with required)");
    }
    assert!(files_seen > 0, "no scenario files");
    let known: Table = fs::read_to_string(directory().join("known_failures.toml")).unwrap().parse().unwrap();
    let mut listed = BTreeSet::new();
    for entry in known.get("failure").and_then(Value::as_array).into_iter().flatten() {
        let entry = entry.as_table().unwrap();
        let id = string(entry, "id", "known_failures.toml");
        string(entry, "reason", id);
        assert!(ids.contains(id), "known failure {id} names no scenario");
        assert!(!controls.contains(id), "{id} is a positive control and cannot be a known failure");
        assert!(listed.insert(id.to_owned()), "known failure {id} listed twice");
    }
}
