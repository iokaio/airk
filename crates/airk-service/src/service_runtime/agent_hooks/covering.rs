// SPDX-License-Identifier: Apache-2.0
//! Render coverage one relationship at a time. A filename by itself does not establish coverage.
use super::{Context, Wording, after_tool_read, read_within, settings, tool_reply};
use airk_core::agent_assist::{
    hook::{HookReason, HookReply, ToolKind},
    locate::Located,
    session::Decision,
};
use airk_core::identity::framed_digest;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_SOURCE_BYTES: u64 = 512 * 1024;

fn items<'a>(value: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(field)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn strings<'a>(value: &'a Value, field: &str) -> impl Iterator<Item = &'a str> {
    items(value, field).filter_map(Value::as_str)
}

fn fact_id(kind: &str, fields: &[&str]) -> String {
    let bytes: Vec<_> = fields.iter().map(|field| field.as_bytes()).collect();
    format!("{kind}:{}", framed_digest(kind.as_bytes(), &bytes))
}

/// Each retained path is a confirmed regular file inside the actual working folder. Bytes are
/// used to interpret an observed line only if they still match the indexed reference witnesses.
struct WorkingFiles(BTreeMap<String, Option<String>>);

impl WorkingFiles {
    fn read(reply: &Value, root: &Path) -> Self {
        let mut files = BTreeMap::new();
        let Ok(root) = root.canonicalize() else {
            return Self(files);
        };
        for link in items(reply, "links") {
            let Some(path) = link["path"].as_str() else {
                continue;
            };
            let Ok(real) = root.join(path).canonicalize() else {
                continue;
            };
            if !real.starts_with(&root) || !real.is_file() {
                continue;
            }
            let source = link["content_hash"]
                .as_str()
                .and_then(|expected| verified_source(real, expected));
            files.insert(path.to_owned(), source);
        }
        Self(files)
    }
}

fn verified_source(path: PathBuf, expected: &str) -> Option<String> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_SOURCE_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_SOURCE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_SOURCE_BYTES || format!("{:x}", Sha256::digest(&bytes)) != expected
    {
        return None;
    }
    String::from_utf8(bytes).ok()
}

struct Options {
    wording: Wording,
    max_files: usize,
    include_commands: bool,
    working_folder_only: bool,
}

#[derive(Default)]
struct Addition {
    text: String,
    facts: BTreeSet<String>,
    already_supplied: bool,
    named_paths: BTreeSet<String>,
}

impl Addition {
    fn append(&mut self, line: &str, limit: usize) -> bool {
        let separator = if self.text.is_empty() { "" } else { "\n" };
        if self.text.len() + separator.len() + line.len() > limit {
            return false;
        }
        self.text.push_str(separator);
        self.text.push_str(line);
        true
    }

    fn render(
        &mut self,
        reply: &Value,
        files: &WorkingFiles,
        (root, target): (&str, &str),
        options: &Options,
        known: impl Fn(&str) -> bool,
        saw_reference: impl Fn(&str, u32, &str) -> bool,
    ) {
        let mut eligible = BTreeSet::new();
        let mut has_header = false;
        for link in items(reply, "links") {
            let Some(path) = link["path"].as_str() else {
                continue;
            };
            if self.named_paths.len() >= options.max_files && !self.named_paths.contains(path) {
                continue;
            }
            if options.working_folder_only && !files.0.contains_key(path) {
                continue;
            }
            let source = files.0.get(path).and_then(Option::as_deref);
            let mut tests: Vec<_> = strings(link, "tests").map(Some).collect();
            if tests.is_empty() {
                tests.push(None)
            }
            for test in tests {
                // Names and references describe indexed bytes. Only a filename-based hint
                // remains meaningful when the file in the working folder has changed.
                if source.is_none() && (test.is_some() || link["evidence"] != "naming") {
                    continue;
                }
                let fact = fact_id("cover-test", &[root, target, path, test.unwrap_or("")]);
                if known(&fact) || self.facts.contains(&fact) {
                    self.already_supplied = true;
                    eligible.insert((path, test));
                    continue;
                }
                let witnesses: Vec<_> = items(link, "witnesses")
                    .filter(|w| {
                        test.is_some()
                            && w["test"].as_str() == test
                            && w["symbol"]
                                .as_str()
                                .is_some_and(|symbol| strings(link, "uses").any(|s| s == symbol))
                    })
                    .collect();
                if source.is_some_and(|text| {
                    witnesses.iter().any(|w| {
                        w["line"]
                            .as_u64()
                            .and_then(|n| u32::try_from(n).ok())
                            .is_some_and(|line| line > 0 && saw_reference(path, line, text))
                    })
                }) {
                    eligible.insert((path, test));
                    continue;
                }
                let names: BTreeSet<_> = witnesses
                    .iter()
                    .filter_map(|w| w["symbol"].as_str())
                    .collect();
                let why = match test {
                    Some(test) if !names.is_empty() => format!(
                        "{test} uses {}",
                        names.into_iter().take(3).collect::<Vec<_>>().join(", ")
                    ),
                    Some(test) => test.to_owned(),
                    None if link["evidence"] == "naming" => "is named after it".to_owned(),
                    None => format!(
                        "uses {}",
                        strings(link, "uses").take(3).collect::<Vec<_>>().join(", ")
                    ),
                };
                let mut line = if !has_header {
                    format!(
                        "Tests that cover {}{}:\n",
                        options.wording.path(target),
                        options.wording.source()
                    )
                } else {
                    String::new()
                };
                line.push_str(&format!("- {}: {why}", options.wording.path(path)));
                if self.append(&line, options.wording.max_bytes) {
                    self.facts.insert(fact);
                    has_header = true;
                    eligible.insert((path, test));
                    self.named_paths.insert(path.to_owned());
                }
            }
        }

        if options.include_commands {
            for cmd in items(reply, "commands") {
                let (Some(command), Some(selects)) =
                    (cmd["command"].as_str(), cmd["selects"].as_array())
                else {
                    continue;
                };
                let [path] = selects.as_slice() else { continue };
                let Some(path) = path.as_str() else { continue };
                if self.named_paths.len() >= options.max_files && !self.named_paths.contains(path) {
                    continue;
                }
                let method = cmd["method"].as_str();
                // A file command is exact only for an explicitly file-level relationship.
                if cmd["whole_file"].as_bool().unwrap_or(false) == method.is_some() {
                    continue;
                }
                if !eligible.contains(&(path, method))
                    || !files.0.get(path).is_some_and(Option::is_some)
                {
                    continue;
                }
                let fact = fact_id(
                    "cover-command",
                    &[root, path, method.unwrap_or(""), command],
                );
                if !known(&fact)
                    && !self.facts.contains(&fact)
                    && self.append(
                        &format!("Run {}: {command}", method.unwrap_or(path)),
                        options.wording.max_bytes,
                    )
                {
                    self.facts.insert(fact);
                    self.named_paths.insert(path.to_owned());
                }
            }
        }
        if options.wording.full && has_header {
            self.append(
                "These test files exercise the code just edited.",
                options.wording.max_bytes,
            );
        }
    }
}

pub(super) async fn covering_after_edit(
    cx: &Context<'_>,
    folder: &Located,
    edited: &[String],
) -> anyhow::Result<HookReply> {
    let deadline = std::time::Duration::from_millis(cx.s.deadline_after_tool_ms);
    let options = Options {
        wording: cx.wording,
        max_files: settings::usize_of(cx.s.covering_max_tests),
        include_commands: cx.s.covering_include_command,
        working_folder_only: cx.s.covering_working_folder_only,
    };
    let mut replies = Vec::new();
    let mut reason = HookReason::NothingToAdd;
    {
        let mut hooks = cx
            .state
            .agent_hooks
            .lock()
            .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
        let policy = hooks.policy.clone();
        hooks.sessions.note_paths(&policy, cx.key, &[], edited);
    }
    for target in edited {
        let Some((tool, args)) = after_tool_read(cx, ToolKind::Edit, target) else {
            continue;
        };
        let Some(response) = read_within(cx, &folder.index, tool, args, deadline).await else {
            reason = HookReason::Late;
            continue;
        };
        if let Some(reply) = tool_reply(&response, airk_core::agent_assist::TESTS_SCHEMA) {
            let files = WorkingFiles::read(&reply, Path::new(&folder.root));
            replies.push((target, reply, files));
        }
    }
    // Decide and spend in one critical section, including concurrent edits to the same file.
    let mut hooks = cx
        .state
        .agent_hooks
        .lock()
        .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
    let policy = hooks.policy.clone();
    let mut addition = Addition::default();
    for (target, reply, files) in replies {
        // Older A5 records delivered all links for an edited path under this single identifier.
        match hooks
            .sessions
            .decide(&policy, cx.key, &format!("tests:{target}"))
        {
            Decision::AlreadySupplied => {
                addition.already_supplied = true;
                continue;
            }
            Decision::BudgetSpent => return Ok(HookReply::nothing(HookReason::BudgetSpent)),
            Decision::Supply => {}
        }
        addition.render(
            &reply,
            &files,
            (&folder.root, target),
            &options,
            |id| hooks.sessions.decide(&policy, cx.key, id) == Decision::AlreadySupplied,
            |path, line, source| {
                hooks
                    .sessions
                    .observed_live_range(cx.key, &folder.root, path, line, line, source)
            },
        );
    }
    if addition.facts.is_empty() {
        return Ok(HookReply::nothing(if addition.already_supplied {
            HookReason::AlreadySupplied
        } else {
            reason
        }));
    }
    let Some(record) = hooks.sessions.get(cx.key) else {
        return Ok(HookReply::nothing(HookReason::NothingToAdd));
    };
    let needed = addition
        .facts
        .iter()
        .filter(|id| !record.supplied.iter().any(|s| &s.fact == *id))
        .count();
    if record.supplied.len().saturating_add(needed) > policy.max_facts
        || record.request_bytes.saturating_add(addition.text.len())
            > settings::usize_of(cx.s.addition_max_bytes_per_prompt)
    {
        return Ok(HookReply::nothing(HookReason::BudgetSpent));
    }
    hooks.sessions.supplied_batch(
        &policy,
        cx.key,
        &addition.facts.into_iter().collect::<Vec<_>>(),
        cx.now,
    );
    hooks.sessions.add_bytes(cx.key, addition.text.len());
    hooks.save(cx.control);
    Ok(HookReply::added(addition.text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SOURCE: &str = "fn Alpha\n    Widget.make()\nfn Beta\n    Widget.make()\n";
    fn fixture() -> (tempfile::TempDir, Value) {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("Spec.cs"), SOURCE).unwrap();
        let reply = json!({
            "links":[
                {"path":"Spec.cs", "tests":["Alpha","Beta"], "uses":["Widget"], "content_hash":format!("{:x}", Sha256::digest(SOURCE.as_bytes())),
                 "witnesses":[{"test":"Alpha","symbol":"Widget","line":2},{"test":"Beta","symbol":"Widget","line":4}]},
                {"path":"Absent.cs","tests":["Absent"],"uses":["Widget"]}
            ],
            "commands":[
                {"command":"dotnet test --filter FullyQualifiedName=Spec.Alpha","method":"Alpha","selects":["Spec.cs"]},
                {"command":"dotnet test --filter FullyQualifiedName=Spec.Beta","method":"Beta","selects":["Spec.cs"]},
                {"command":"third","method":"Unrelated","selects":["Spec.cs"]},
                {"command":"hidden","method":"Alpha","selects":["Spec.cs","Other.cs"]},
                {"command":"class-wide","selects":["Spec.cs"]}
            ]
        });
        (root, reply)
    }

    fn run(
        root: &Path,
        reply: &Value,
        known: &BTreeSet<String>,
        seen: &[u32],
        limit: usize,
    ) -> Addition {
        let mut addition = Addition::default();
        let options = Options {
            wording: Wording {
                full: false,
                prefix: false,
                wiki: false,
                max_bytes: limit,
            },
            max_files: 4,
            include_commands: true,
            working_folder_only: true,
        };
        let files = WorkingFiles::read(reply, root);
        addition.render(
            reply,
            &files,
            ("root", "Widget.cs"),
            &options,
            |id| known.contains(id),
            |path, line, text| path == "Spec.cs" && text == SOURCE && seen.contains(&line),
        );
        addition
    }

    #[test]
    fn covering_suppresses_only_witnessed_rows_and_keeps_independent_exact_commands() {
        let (root, reply) = fixture();
        let known = BTreeSet::new();
        let partial = run(root.path(), &reply, &known, &[1, 2, 3], 1000);
        assert_eq!(
            partial.text,
            "Tests that cover Widget.cs:\n- Spec.cs: Beta uses Widget\nRun Alpha: dotnet test --filter FullyQualifiedName=Spec.Alpha\nRun Beta: dotnet test --filter FullyQualifiedName=Spec.Beta"
        );
        assert_eq!(partial.facts.len(), 3);
        let next = run(root.path(), &reply, &partial.facts, &[2], 1000);
        assert!(next.text.is_empty());
        assert!(next.facts.is_empty());
        let only = run(root.path(), &reply, &known, &[2, 4], 1000);
        assert_eq!(
            only.text,
            "Run Alpha: dotnet test --filter FullyQualifiedName=Spec.Alpha\nRun Beta: dotnet test --filter FullyQualifiedName=Spec.Beta"
        );
        assert_eq!(only.facts.len(), 2);
        assert!(
            run(root.path(), &reply, &only.facts, &[2, 4], 1000)
                .text
                .is_empty()
        );
    }

    #[test]
    fn covering_omits_renamed_methods_and_stale_commands_but_keeps_filename_hints() {
        let (root, mut reply) = fixture();
        std::fs::write(
            root.path().join("Spec.cs"),
            SOURCE.replace("Alpha", "Renamed"),
        )
        .unwrap();
        let addition = run(root.path(), &reply, &BTreeSet::new(), &[2, 4], 1000);
        assert!(addition.text.is_empty());
        assert!(addition.facts.is_empty());
        reply["links"][0]["tests"] = json!([]);
        reply["links"][0]["evidence"] = json!("naming");
        let hint = run(root.path(), &reply, &BTreeSet::new(), &[], 1000);
        assert_eq!(
            hint.text,
            "Tests that cover Widget.cs:\n- Spec.cs: is named after it"
        );
        assert_eq!(hint.facts.len(), 1);
    }

    #[test]
    fn covering_only_runs_whole_file_for_an_explicit_file_relationship() {
        let (root, mut reply) = fixture();
        reply["commands"]
            .as_array_mut()
            .unwrap()
            .push(json!({"command":"pytest Spec.cs", "selects":["Spec.cs"], "whole_file":true}));
        assert!(
            !run(root.path(), &reply, &BTreeSet::new(), &[], 1000)
                .text
                .contains("pytest")
        );
        reply["links"][0]["tests"] = json!([]);
        reply["links"][0]["evidence"] = json!("naming");
        let known = run(root.path(), &reply, &BTreeSet::new(), &[], 1000);
        assert_eq!(
            known.text,
            "Tests that cover Widget.cs:\n- Spec.cs: is named after it\nRun Spec.cs: pytest Spec.cs"
        );
        assert_eq!(known.facts.len(), 2);
        let relationship = known
            .facts
            .into_iter()
            .filter(|f| f.starts_with("cover-test:"))
            .collect();
        let command = run(root.path(), &reply, &relationship, &[], 1000);
        assert_eq!(command.text, "Run Spec.cs: pytest Spec.cs");
    }

    #[test]
    fn covering_records_only_complete_rows_that_fit_the_delivery() {
        let (root, reply) = fixture();
        let first = "Tests that cover Widget.cs:\n- Spec.cs: Alpha uses Widget";
        let addition = run(root.path(), &reply, &BTreeSet::new(), &[], first.len());
        assert_eq!(addition.text, first);
        assert_eq!(addition.facts.len(), 1);
        let next = run(root.path(), &reply, &addition.facts, &[], 1000);
        assert!(next.text.contains("- Spec.cs: Beta uses Widget"));
        assert!(!next.text.contains("- Spec.cs: Alpha"));
        assert_eq!(next.facts.len(), 3);
    }
}
