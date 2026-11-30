// SPDX-License-Identifier: Apache-2.0
//! Evaluation-specific evidence belongs in the replay book and its README.
//! The existing occurrences below are the Phase 6C cleanup inventory. A new
//! occurrence fails even in an already-listed file. Remove entries as they are fixed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const BOOK: &str = include_str!("../../airk-cli/tests/bearing/cases.toml");

// Worktree-relative file | ASCII-lowercased replay literal | occurrence count at 63daccb2.
const KNOWN: &str = r#"crates/airk-core/src/agent_assist/prompt.rs|9948345d1d148525f644bc4b8bc5e6da9cf73ca0|1
crates/airk-core/src/agent_assist/prompt.rs|askthefiles|1
crates/airk-core/src/agent_assist/prompt.rs|deploy/compose.knowledge.yaml|3
crates/airk-core/src/agent_assist/prompt.rs|deploy/compose.private.yaml|2
crates/airk-core/src/agent_assist/prompt.rs|munarium|1
crates/airk-service/src/service_runtime/agent_hooks/acceptance/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/acceptance/tests.rs|munarium|2
crates/airk-service/src/service_runtime/agent_hooks/acceptance/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/attribution/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/attribution/tests.rs|munarium|2
crates/airk-service/src/service_runtime/agent_hooks/attribution/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/claims/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/claims/tests.rs|munarium|2
crates/airk-service/src/service_runtime/agent_hooks/claims/tests.rs|server/cargo.toml|1
crates/airk-service/src/service_runtime/agent_hooks/claims/tests.rs|server/changelog.md|2
crates/airk-service/src/service_runtime/agent_hooks/claims/tests.rs|server/docs/readme.md|1
crates/airk-service/src/service_runtime/agent_hooks/claims/tests.rs|server/readme.md|1
crates/airk-service/src/service_runtime/agent_hooks/claims/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/compose.rs|dockerfile|5
crates/airk-service/src/service_runtime/agent_hooks/configuration/live/tests.rs|askthefiles|8
crates/airk-service/src/service_runtime/agent_hooks/configuration/live/tests.rs|deploy/compose.accounts.yaml|2
crates/airk-service/src/service_runtime/agent_hooks/configuration/live/tests.rs|deploy/compose.integration.yaml|2
crates/airk-service/src/service_runtime/agent_hooks/configuration/live/tests.rs|deploy/compose.knowledge.yaml|4
crates/airk-service/src/service_runtime/agent_hooks/configuration/live/tests.rs|deploy/compose.private.yaml|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live/tests.rs|deploy/compose.yaml|2
crates/airk-service/src/service_runtime/agent_hooks/configuration/live/tests.rs|directory.build.props|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live/tests.rs|dockerfile|3
crates/airk-service/src/service_runtime/agent_hooks/configuration/live/tests.rs|src/askthefiles.web/askthefiles.web.csproj|2
crates/airk-service/src/service_runtime/agent_hooks/configuration/live/tests.rs|src/askthefiles.web/security/knowledgeregistration.cs|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|askthefiles|13
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|deploy/compose.accounts.yaml|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|deploy/compose.integration.yaml|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|deploy/compose.knowledge.yaml|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|deploy/compose.private.yaml|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|deploy/compose.yaml|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|directory.build.props|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|dockerfile|3
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|docs/deployment/knowledge.md|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|docs/deployment/repeatable-delivery.md|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|f8081f521930a5d311896fdd574561d9190cf1d7|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|src/askthefiles.infrastructure/knowledge/knowledgesettings.cs|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|src/askthefiles.web/appsettings.json|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|src/askthefiles.web/askthefiles.web.csproj|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|src/askthefiles.web/program.cs|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/live.rs|src/askthefiles.web/security/knowledgeregistration.cs|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/tests.rs|deploy/compose.accounts.yaml|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/tests.rs|deploy/compose.integration.yaml|1
crates/airk-service/src/service_runtime/agent_hooks/configuration/tests.rs|deploy/compose.knowledge.yaml|10
crates/airk-service/src/service_runtime/agent_hooks/configuration/tests.rs|deploy/compose.private.yaml|3
crates/airk-service/src/service_runtime/agent_hooks/configuration/tests.rs|deploy/compose.yaml|8
crates/airk-service/src/service_runtime/agent_hooks/configuration/tests.rs|munarium|4
crates/airk-service/src/service_runtime/agent_hooks/definitions/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/definitions/tests.rs|munarium|2
crates/airk-service/src/service_runtime/agent_hooks/definitions/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/demo/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/demo/tests.rs|munarium|1
crates/airk-service/src/service_runtime/agent_hooks/demo/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/diagnostic/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/diagnostic/tests.rs|munarium|2
crates/airk-service/src/service_runtime/agent_hooks/diagnostic/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/expectations/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/expectations/tests.rs|munarium|2
crates/airk-service/src/service_runtime/agent_hooks/expectations/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/measure_caption/tests.rs|readme.md|2
crates/airk-service/src/service_runtime/agent_hooks/obligations/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/obligations/tests.rs|munarium|2
crates/airk-service/src/service_runtime/agent_hooks/obligations/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/onboarding/document.rs|contributing.md|1
crates/airk-service/src/service_runtime/agent_hooks/onboarding/document.rs|readme.md|2
crates/airk-service/src/service_runtime/agent_hooks/onboarding/pins.rs|directory.build.props|2
crates/airk-service/src/service_runtime/agent_hooks/onboarding/tests.rs|.github/workflows/repo-hygiene.yml|1
crates/airk-service/src/service_runtime/agent_hooks/onboarding/tests.rs|.github/workflows/server-ci.yml|1
crates/airk-service/src/service_runtime/agent_hooks/onboarding/tests.rs|contributing.md|1
crates/airk-service/src/service_runtime/agent_hooks/onboarding/tests.rs|directory.build.props|1
crates/airk-service/src/service_runtime/agent_hooks/onboarding/tests.rs|readme.md|4
crates/airk-service/src/service_runtime/agent_hooks/onboarding/tests.rs|server/gates.ps1|2
crates/airk-service/src/service_runtime/agent_hooks/onboarding/tests.rs|server/readme.md|2
crates/airk-service/src/service_runtime/agent_hooks/onboarding/tests.rs|server/rust-toolchain.toml|1
crates/airk-service/src/service_runtime/agent_hooks/onboarding/tests.rs|server/test.ps1|1
crates/airk-service/src/service_runtime/agent_hooks/proposals/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/proposals/tests.rs|munarium|2
crates/airk-service/src/service_runtime/agent_hooks/proposals/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/prose/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/prose/tests.rs|munarium|2
crates/airk-service/src/service_runtime/agent_hooks/prose/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/receipts/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/receipts/tests.rs|munarium|2
crates/airk-service/src/service_runtime/agent_hooks/receipts/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/repro/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/repro/tests.rs|munarium|1
crates/airk-service/src/service_runtime/agent_hooks/repro/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/reconcile/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/reconcile/tests.rs|munarium|1
crates/airk-service/src/service_runtime/agent_hooks/reconcile/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/revision_history/tutorial/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/revision_history/tutorial/tests.rs|munarium|1
crates/airk-service/src/service_runtime/agent_hooks/revision_history/tutorial/tests.rs|readme.md|2
crates/airk-service/src/service_runtime/agent_hooks/revision_history/tutorial/tests.rs|servicewire|1
crates/airk-service/src/service_runtime/agent_hooks/revision_history/upgrade.rs|readme.md|1
crates/airk-service/src/service_runtime/agent_hooks/support/tests.rs|readme.md|1
crates/airk-service/src/service_runtime/agent_hooks/support.rs|readme.md|1
crates/airk-service/src/service_runtime/agent_hooks/units/tests.rs|askthefiles|1
crates/airk-service/src/service_runtime/agent_hooks/units/tests.rs|munarium|2
crates/airk-service/src/service_runtime/agent_hooks/units/tests.rs|servicewire|1"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Repository,
    Revision,
    Path,
}

fn literals() -> BTreeMap<String, Kind> {
    let book: toml::Table = BOOK.parse().expect("parse the Bearing replay book");
    let mut literals = BTreeMap::new();
    let mut repositories = BTreeSet::new();
    for source in book["sources"].as_table().expect("replay sources").values() {
        let source = source.as_table().expect("replay source");
        let Some(name) = source.get("repository") else {
            continue;
        };
        let name = name
            .as_str()
            .expect("external repository name")
            .to_ascii_lowercase();
        repositories.insert(name.clone());
        literals.insert(name, Kind::Repository);

        let mut values: Vec<_> = source.values().collect();
        let mut has_pin = false;
        while let Some(value) = values.pop() {
            match value {
                toml::Value::Table(table) => values.extend(table.values()),
                toml::Value::Array(array) => values.extend(array),
                toml::Value::String(value)
                    if value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) =>
                {
                    literals.insert(value.to_ascii_lowercase(), Kind::Revision);
                    has_pin = true;
                }
                _ => {}
            }
        }
        assert!(has_pin, "external source is missing a pinned revision");
        if let Some(files) = source.get("files") {
            for file in files.as_array().expect("external source file list") {
                let path = file
                    .as_str()
                    .expect("external source file path")
                    .to_ascii_lowercase();
                assert!(!path.is_empty());
                literals.insert(path, Kind::Path);
            }
        }
    }
    for name in ["munarium", "askthefiles", "servicewire"] {
        assert!(
            repositories.contains(name),
            "missing evaluation repository {name}"
        );
    }
    literals
}

fn scan_files(directory: PathBuf, rust_only: bool, files: &mut Vec<PathBuf>) {
    let mut pending = vec![directory];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).expect("list case sources") {
            let entry = entry.expect("read case source entry");
            let path = entry.path();
            let kind = entry.file_type().expect("identify case source entry");
            assert!(!kind.is_symlink(), "case source link {}", path.display());
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file()
                && (!rust_only || path.extension().is_some_and(|ext| ext == "rs"))
            {
                files.push(path);
            }
        }
    }
}

fn path_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'/' | b'\\')
}

fn occurrences(line: &str, literal: &str, kind: Kind) -> usize {
    line.match_indices(literal)
        .filter(|(at, hit)| {
            if kind != Kind::Path {
                return true;
            }
            let bytes = line.as_bytes();
            let before = at.checked_sub(1).map(|index| bytes[index]);
            let after = bytes.get(at + hit.len()).copied();
            !before.is_some_and(path_byte) && !after.is_some_and(path_byte)
        })
        .count()
}

#[test]
fn agent_hooks_have_no_new_evaluation_literals() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("locate workspace root");
    let service = root.join("crates/airk-service/src/service_runtime");
    let core = root.join("crates/airk-core/src/agent_assist");
    let mut files = vec![service.join("agent_hooks.rs"), core.join("prompt.rs")];
    scan_files(service.join("agent_hooks"), false, &mut files);
    scan_files(core.join("prompt"), true, &mut files);
    files.sort_unstable();

    let literals = literals();
    let mut known = BTreeMap::new();
    for row in KNOWN.lines() {
        let mut fields = row.split('|');
        let path = fields.next().unwrap();
        let literal = fields.next().unwrap();
        let count = fields.next().unwrap().parse::<usize>().unwrap();
        assert!(count > 0 && fields.next().is_none());
        assert!(
            known
                .insert((path.to_owned(), literal.to_owned()), count)
                .is_none()
        );
    }

    let mut differences = Vec::new();
    for file in files {
        let path = file
            .strip_prefix(&root)
            .expect("case source inside workspace")
            .to_str()
            .expect("UTF-8 case source path")
            .replace('\\', "/");
        let contents = fs::read_to_string(&file).unwrap_or_else(|error| panic!("{path}: {error}"));
        let mut hits = BTreeMap::<&str, Vec<usize>>::new();
        for (line_no, line) in contents.lines().enumerate() {
            let line = line.to_ascii_lowercase();
            for (literal, &kind) in &literals {
                let count = occurrences(&line, literal, kind);
                if count != 0 {
                    hits.entry(literal)
                        .or_default()
                        .extend(std::iter::repeat_n(line_no + 1, count));
                }
            }
        }
        for (literal, lines) in hits {
            let expected = known
                .remove(&(path.clone(), literal.to_owned()))
                .unwrap_or_default();
            if lines.len() != expected {
                differences.push(format!(
                    "{path}:{lines:?} contains {literal:?} {} times (expected {expected})",
                    lines.len()
                ));
            }
        }
    }
    for ((path, literal), count) in known {
        differences.push(format!(
            "{path} no longer contains {literal:?} (expected {count})"
        ));
    }
    assert!(
        differences.is_empty(),
        "Evaluation-literal inventory changed:\n{}",
        differences.join("\n")
    );
}

#[test]
fn paths_match_only_the_complete_spelling() {
    assert_eq!(
        occurrences(
            r#""index.guide":14 and "index.guide""#,
            "index.guide",
            Kind::Path
        ),
        2
    );
    assert_eq!(
        occurrences(
            r#"docs/index.guide docs\index.guide index.guide.bak other-index.guide"#,
            "index.guide",
            Kind::Path
        ),
        0
    );
}
