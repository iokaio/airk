// SPDX-License-Identifier: Apache-2.0
//! Schema checks for the adversarial scenario files. They run on every build; the
//! dispatcher runs are in `airk-cli/tests/adversarial`.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use toml::{Table, Value};

/// The replay book's external sources: their repository names, pinned revisions and files.
/// Scenarios are synthetic and must contain none of them (the same set the evaluation-literal
/// ratchet uses), read from the book so no name is spelled here.
fn evaluation_literals() -> Vec<(String, bool)> {
    let book = Path::new(env!("CARGO_MANIFEST_DIR")).join("../airk-cli/tests/bearing/cases.toml");
    let book: Table = fs::read_to_string(book).unwrap().parse().unwrap();
    let mut literals = BTreeMap::new();
    for source in book["sources"].as_table().unwrap().values() {
        let source = source.as_table().unwrap();
        let Some(name) = source.get("repository").and_then(Value::as_str) else {
            continue;
        };
        literals.insert(name.to_ascii_lowercase(), false);
        let mut values: Vec<&Value> = source.values().collect();
        while let Some(value) = values.pop() {
            match value {
                Value::Table(table) => values.extend(table.values()),
                Value::Array(array) => values.extend(array),
                Value::String(text)
                    if text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit()) =>
                {
                    literals.insert(text.to_ascii_lowercase(), false);
                }
                _ => {}
            }
        }
        for file in source
            .get("files")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            literals.insert(file.as_str().unwrap().to_ascii_lowercase(), true);
        }
    }
    assert!(
        literals.len() > 3,
        "the replay book names no external sources"
    );
    literals.into_iter().collect()
}

/// Whether `line` contains `literal`; a path matches only as a whole path spelling.
fn contains(line: &str, literal: &str, path: bool) -> bool {
    let joined = |byte: u8| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'/' | b'\\')
    };
    line.match_indices(literal).any(|(at, hit)| {
        let bytes = line.as_bytes();
        !path
            || (!at.checked_sub(1).is_some_and(|index| joined(bytes[index]))
                && !bytes.get(at + hit.len()).copied().is_some_and(joined))
    })
}
const REASONS: [&str; 4] = ["nothing_to_add", "already_supplied", "observed", "disabled"];

fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/service_runtime/agent_hooks/adversarial")
}

fn case_ids() -> BTreeSet<String> {
    (1..=10)
        .map(|i| format!("C{i}"))
        .chain((1..=42).map(|i| format!("N{i}")))
        .collect()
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
            let text = text
                .as_str()
                .unwrap_or_else(|| panic!("{context}: {path} is not text"));
            (path.clone(), text.to_owned())
        })
        .collect()
}

fn check_commit_refs(text: &str, labels: &BTreeSet<&str>) -> bool {
    if !text.contains("{{commit:") {
        return true;
    }
    text.len() <= 16 * 1024
        && text
            .split("{{commit:")
            .skip(1)
            .enumerate()
            .all(|(i, operand)| {
                i < 16
                    && operand
                        .split_once("}}")
                        .is_some_and(|(label, _)| labels.contains(label))
            })
}

#[test]
fn history_schema_refuses_unknown_and_unterminated_commit_references() {
    let labels = BTreeSet::from(["original"]);
    assert!(check_commit_refs("restore {{commit:original}}", &labels));
    assert!(!check_commit_refs("restore {{commit:unknown}}", &labels));
    assert!(!check_commit_refs("restore {{commit:original", &labels));
}

/// Checks one scenario and returns whether it is a positive control.
fn check_scenario(case: &str, scenario: &Table, ids: &mut BTreeSet<String>) -> bool {
    let id = string(scenario, "id", case);
    assert!(
        id.starts_with(&format!("{case}-")),
        "{id}: the ID must start with {case}-"
    );
    assert!(ids.insert(id.to_owned()), "{id}: duplicate scenario ID");
    let finding = string(scenario, "finding", id);
    let report = finding.contains("/reviews/") && finding.contains(".md");
    let playbook = finding.starts_with("docs/history/campaigns/bearing/coding-playbook.md#");
    assert!(
        report || playbook,
        "{id}: finding must name a review report or playbook case"
    );
    let prompt = string(scenario, "prompt", id);
    let mut tree = files(scenario, id);
    for generate in scenario
        .get("generate")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let generate = generate
            .as_table()
            .unwrap_or_else(|| panic!("{id}: generate entry"));
        let pattern = string(generate, "pattern", id);
        let count = generate
            .get("count")
            .and_then(Value::as_integer)
            .unwrap_or(0);
        assert!(
            pattern.contains("{n}") && (1..=200).contains(&count),
            "{id}: generate needs {{n}} and 1-200 copies"
        );
        let text = string(generate, "text", id);
        for n in 1..=count {
            tree.insert(
                pattern.replace("{n}", &n.to_string()),
                text.replace("{n}", &n.to_string()),
            );
        }
    }
    let mut labels = BTreeSet::new();
    for commit in scenario
        .get("history")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let commit = commit
            .as_table()
            .unwrap_or_else(|| panic!("{id}: history entry"));
        assert!(
            check_commit_refs(string(commit, "message", id), &labels),
            "{id}: invalid commit reference in history"
        );
        if commit.contains_key("label") {
            let label = string(commit, "label", id);
            assert!(
                (1..=32).contains(&label.len())
                    && label.bytes().all(|byte| byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-'))
                    && labels.len() < 32
                    && labels.insert(label),
                "{id}: invalid or duplicate commit label"
            );
        }
        tree.extend(files(commit, id));
    }
    assert!(
        check_commit_refs(prompt, &labels),
        "{id}: invalid commit reference in prompt"
    );
    let events = scenario
        .get("events")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("{id}: missing events"));
    assert!(!events.is_empty(), "{id}: no events");
    for event in events {
        let event = event.as_table().unwrap_or_else(|| panic!("{id}: event"));
        let tool = string(event, "tool", id);
        assert!(
            ["read", "search", "edit", "other", "mutate", "command"].contains(&tool),
            "{id}: tool {tool}"
        );
        if tool == "command" {
            let argv = event
                .get("argv")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            assert!(argv >= 2, "{id}: a command step needs its argv");
            continue;
        }
        if tool == "mutate" {
            if event.contains_key("files") {
                tree.extend(files(event, id));
            }
            for path in event
                .get("remove")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let path = path.as_str().unwrap_or_default();
                assert!(
                    tree.remove(path).is_some(),
                    "{id}: mutate removes a missing file {path}"
                );
            }
            continue;
        }
        for range in event
            .get("returned")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let range = range.as_table().unwrap_or_else(|| panic!("{id}: range"));
            let path = string(range, "path", id);
            let text = tree
                .get(path)
                .unwrap_or_else(|| panic!("{id}: returned range names a missing file {path}"));
            let first = range.get("first").and_then(Value::as_integer).unwrap_or(0);
            let last = range.get("last").and_then(Value::as_integer).unwrap_or(0);
            let lines = i64::try_from(text.lines().count()).unwrap();
            assert!(
                1 <= first && first <= last && last <= lines,
                "{id}: range {first}-{last} outside {path} ({lines} lines)"
            );
            assert!(
                last - first < 256,
                "{id}: a returned range holds at most 256 lines (the hook observation limit)"
            );
        }
    }
    let expect = scenario
        .get("expect")
        .and_then(Value::as_table)
        .unwrap_or_else(|| panic!("{id}: missing expect"));
    let silent = expect.get("silent").map(|value| {
        value
            .as_array()
            .unwrap_or_else(|| panic!("{id}: silent is a list of reasons"))
            .iter()
            .for_each(|reason| {
                let reason = reason.as_str().unwrap_or_default();
                assert!(
                    REASONS.contains(&reason),
                    "{id}: reason {reason} is not a silent reason"
                );
            });
    });
    let listed = |key: &str| {
        expect
            .get(key)
            .and_then(Value::as_array)
            .is_some_and(|list| !list.is_empty())
    };
    assert!(
        silent.is_some() || listed("forbidden") || listed("required"),
        "{id}: expect needs silent, forbidden or required"
    );
    listed("required")
}

#[test]
fn adversarial_scenarios_are_well_formed_synthetic_and_reconciled() {
    let known_ids = case_ids();
    let mut ids = BTreeSet::new();
    let evaluation = evaluation_literals();
    let mut files_seen = 0;
    let mut controls = BTreeSet::new();
    for entry in fs::read_dir(directory().join("scenarios")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "toml") {
            continue;
        }
        files_seen += 1;
        let text = fs::read_to_string(&path).unwrap();
        for (number, line) in text.lines().enumerate() {
            let line = line.to_ascii_lowercase();
            for (literal, is_path) in &evaluation {
                assert!(
                    !contains(&line, literal, *is_path),
                    "{}:{} contains an evaluation literal from the replay book",
                    path.display(),
                    number + 1
                );
            }
        }
        let table: Table = text
            .parse()
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let case = string(&table, "case", &path.display().to_string());
        assert!(known_ids.contains(case), "{case} is not a Bearing case");
        assert_eq!(
            path.file_stem().and_then(|stem| stem.to_str()),
            Some(case),
            "{} names case {case}",
            path.display()
        );
        assert!(
            string(&table, "switch", case).starts_with("hooks.facts."),
            "{case}: switch must be a hooks.facts key"
        );
        let mut has_control = false;
        for scenario in table
            .get("scenario")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if check_scenario(case, scenario.as_table().unwrap(), &mut ids) {
                has_control = true;
                controls.insert(string(scenario.as_table().unwrap(), "id", case).to_owned());
            }
        }
        assert!(
            has_control,
            "{case}: every case file needs a positive control (a scenario with required)"
        );
    }
    assert!(files_seen > 0, "no scenario files");
    let known: Table = fs::read_to_string(directory().join("known_failures.toml"))
        .unwrap()
        .parse()
        .unwrap();
    let mut listed = BTreeSet::new();
    for entry in known
        .get("failure")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let entry = entry.as_table().unwrap();
        let id = string(entry, "id", "known_failures.toml");
        string(entry, "reason", id);
        assert!(ids.contains(id), "known failure {id} names no scenario");
        assert!(
            !controls.contains(id),
            "{id} is a positive control and cannot be a known failure"
        );
        assert!(
            listed.insert(id.to_owned()),
            "known failure {id} listed twice"
        );
    }
}
