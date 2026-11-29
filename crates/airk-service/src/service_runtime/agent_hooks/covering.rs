// SPDX-License-Identifier: Apache-2.0
//! Render coverage one relationship at a time. A filename by itself does not establish coverage.
mod ranking;
#[cfg(test)]
mod study;
use super::{Context, Wording, after_tool_read, read_within, settings, tool_reply};
use airk_core::agent_assist::{
    hook::{HookReason, HookReply, Observation, ToolKind, line_sha256},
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
struct WorkingFiles {
    sources: BTreeMap<String, Option<String>>,
    order: Vec<(String, String)>,
    #[cfg(test)]
    study: Option<study::Decision>,
}

impl WorkingFiles {
    fn priority(&self, path: &str, test: &str) -> usize {
        self.order
            .iter()
            .position(|(p, t)| p == path && t == test)
            .unwrap_or(usize::MAX)
    }
    fn read(reply: &Value, root: &Path) -> Self {
        let mut files = BTreeMap::new();
        let Ok(root) = root.canonicalize() else {
            return Self {
                sources: files,
                order: Vec::new(),
                #[cfg(test)]
                study: None,
            };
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
        Self {
            sources: files,
            order: Vec::new(),
            #[cfg(test)]
            study: None,
        }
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

/// Source lines actually returned in this event, checked against the indexed working file.
fn returned_lines(
    root: &Path,
    target: &str,
    reply: &Value,
    observations: &[Observation],
) -> BTreeSet<u32> {
    let confirmed = || {
        let root = root.canonicalize().ok()?;
        let path = root.join(target).canonicalize().ok()?;
        if !path.starts_with(root) || !path.is_file() {
            return None;
        }
        verified_source(path, reply["target_hash"].as_str()?)
    };
    let Some(source) = confirmed() else {
        return BTreeSet::new();
    };
    let mut lines = BTreeSet::new();
    let source: Vec<_> = source.lines().collect();
    for item in observations.iter().filter(|o| o.path == target) {
        let Some(first) = item.first_line else {
            continue;
        };
        for (index, digest) in item.line_sha256.iter().enumerate() {
            let Some(line) = first.checked_add(index as u32).filter(|n| *n > 0) else {
                continue;
            };
            if let Some(text) = source.get(line as usize - 1)
                && !text.trim().is_empty()
                && &line_sha256(text) == digest
            {
                lines.insert(line);
            }
        }
    }
    lines
}

fn positive_line(reference: &Value, key: &str) -> Option<u32> {
    reference[key]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n > 0)
}

struct Options {
    wording: Wording,
    max_files: usize,
    include_commands: bool,
    working_folder_only: bool,
}

/// Fingerprint only inputs that can change which coverage the actor sees. The indexed digest
/// in a link identifies verified source bytes; the live flags distinguish stale and absent files.
fn selection_id(
    reply: &Value,
    files: &WorkingFiles,
    root: &str,
    target: &str,
    options: &Options,
    observed: &BTreeSet<(&str, u32)>,
) -> String {
    let live: Vec<_> = files
        .sources
        .iter()
        .map(|(path, text)| (path, text.is_some()))
        .collect();
    let mut input = serde_json::json!([
        reply["links"],
        reply["commands"],
        live,
        observed,
        options.max_files,
        options.include_commands,
        options.working_folder_only,
        options.wording.full,
        options.wording.prefix,
        options.wording.wiki,
        options.wording.max_bytes
    ]);
    if !files.order.is_empty()
        && let Some(fields) = input.as_array_mut()
    {
        fields.push(serde_json::json!(files.order));
    }
    fact_id("cover-selection", &[root, target, &input.to_string()])
}

#[derive(Default)]
struct Addition {
    text: String,
    facts: BTreeSet<String>,
    already_supplied: bool,
    named_paths: BTreeSet<String>,
    skipped: usize,
    chosen: Option<String>,
    ambiguous_pair: Option<[String; 2]>,
    second: Option<String>,
}

impl Addition {
    fn append(&mut self, line: &str, limit: usize) -> bool {
        let separator = if self.text.is_empty() { "" } else { "\n" };
        if self.text.len() + separator.len() + line.len() > limit {
            self.skipped += 1;
            return false;
        }
        self.text.push_str(separator);
        self.text.push_str(line);
        true
    }

    /// Render the first proved example and, for an explicitly ambiguous study pair, its runner-up.
    fn representative(
        &mut self,
        reply: &Value,
        files: &WorkingFiles,
        (root, target): (&str, &str),
        (returned, wording): (&BTreeSet<u32>, Wording),
        known: impl Fn(&str) -> bool,
        saw_reference: impl Fn(&str, u32, &str) -> bool,
    ) {
        let mut rows: Vec<_> = items(reply, "links")
            .flat_map(|link| items(link, "verified_references").map(move |r| (link, r)))
            .collect();
        if !files.order.is_empty() {
            rows.sort_by_key(|(link, r)| {
                files.priority(
                    link["path"].as_str().unwrap_or(""),
                    r["test"].as_str().unwrap_or(""),
                )
            });
        }
        for (link, reference) in rows {
            let Some(path) = link["path"].as_str() else {
                continue;
            };
            let Some(Some(source)) = files.sources.get(path) else {
                continue;
            };
            let (Some(test), Some(symbol), Some(line), Some(first), Some(last)) = (
                reference["test"].as_str(),
                reference["symbol"].as_str(),
                positive_line(reference, "line"),
                positive_line(reference, "source_start"),
                positive_line(reference, "source_end"),
            ) else {
                continue;
            };
            if first > last
                || returned.range(first..=last).next().is_none()
                || !strings(link, "tests").any(|name| name == test)
                || items(link, "verified_references").any(|r| {
                    r["test"].as_str() == Some(test)
                        && positive_line(r, "line").is_some_and(|n| saw_reference(path, n, source))
                })
            {
                continue;
            }
            let candidate = fact_id("cover-candidate", &[target, path, test]);
            if self.chosen.is_some()
                && self
                    .ambiguous_pair
                    .as_ref()
                    .is_none_or(|pair| pair[1] != candidate)
            {
                continue;
            }
            let fact = fact_id("cover-test", &[root, target, path, test]);
            if known(&fact) {
                self.already_supplied = true;
                return;
            }
            let bullet = format!("- {}:{line}: {test} uses {symbol}", wording.path(path));
            let text = if self.chosen.is_some() {
                bullet
            } else {
                format!(
                    "Representative test for {}{}:\n{bullet}",
                    wording.path(target),
                    wording.source()
                )
            };
            if !self.append(&text, wording.max_bytes) {
                return;
            }
            self.facts.insert(fact);
            if self.chosen.is_some() {
                self.second = Some(candidate);
                return;
            }
            let seek_second = self
                .ambiguous_pair
                .as_ref()
                .is_some_and(|pair| pair[0] == candidate);
            self.chosen = Some(candidate);
            if !seek_second {
                return;
            }
        }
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
        let mut observed = BTreeSet::new();
        for link in items(reply, "links") {
            let Some(path) = link["path"].as_str() else {
                continue;
            };
            let Some(Some(source)) = files.sources.get(path) else {
                continue;
            };
            for witness in items(link, "verified_references") {
                if let Some(line) = witness["line"].as_u64().and_then(|n| u32::try_from(n).ok())
                    && line > 0
                    && saw_reference(path, line, source)
                {
                    observed.insert((path, line));
                }
            }
        }
        let selection = selection_id(reply, files, root, target, options, &observed);
        if known(&selection) || self.facts.contains(&selection) {
            self.already_supplied = true;
            return;
        }
        let before = self.facts.len();
        let skipped_before = self.skipped;
        let mut eligible = BTreeSet::new();
        let mut has_header = false;
        let mut rows = Vec::new();
        for link in items(reply, "links") {
            let before = rows.len();
            rows.extend(strings(link, "tests").map(|test| (link, Some(test))));
            if before == rows.len() {
                rows.push((link, None));
            }
        }
        if !files.order.is_empty() {
            rows.sort_by_key(|(link, test)| {
                files.priority(link["path"].as_str().unwrap_or(""), test.unwrap_or(""))
            });
        }
        for (link, test) in rows {
            let Some(path) = link["path"].as_str() else {
                continue;
            };
            if self.named_paths.len() >= options.max_files && !self.named_paths.contains(path) {
                self.skipped += 1;
                continue;
            }
            if options.working_folder_only && !files.sources.contains_key(path) {
                continue;
            }
            let source = files.sources.get(path).and_then(Option::as_deref);
            // Names and references describe indexed bytes. Only a filename-based hint
            // remains meaningful when the file in the working folder has changed.
            if source.is_none() && (test.is_some() || link["evidence"] != "naming") {
                continue;
            }
            let fact = fact_id("cover-test", &[root, target, path, test.unwrap_or("")]);
            let witnesses: Vec<_> = items(link, "verified_references")
                .filter(|w| {
                    test.is_some()
                        && w["test"].as_str() == test
                        && w["symbol"]
                            .as_str()
                            .is_some_and(|symbol| strings(link, "uses").any(|s| s == symbol))
                })
                .collect();
            if (test.is_some() && witnesses.is_empty())
                || (test.is_none() && link["evidence"] != "naming")
            {
                continue;
            }
            if known(&fact) || self.facts.contains(&fact) {
                self.already_supplied = true;
                eligible.insert((path, test));
                continue;
            }
            if witnesses.iter().any(|w| {
                w["line"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .is_some_and(|line| observed.contains(&(path, line)))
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
                if self.chosen.is_none()
                    && let Some(test) = test
                {
                    self.chosen = Some(fact_id("cover-candidate", &[target, path, test]));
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
                    self.skipped += 1;
                    continue;
                }
                let method = cmd["method"].as_str();
                // A file command is exact only for an explicitly file-level relationship.
                if cmd["whole_file"].as_bool().unwrap_or(false) == method.is_some() {
                    continue;
                }
                if !eligible.contains(&(path, method))
                    || !files.sources.get(path).is_some_and(Option::is_some)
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
        // Remember the bounded selection only when this target contributed visible facts.
        // Unshown relationships and commands never receive a supplied identifier.
        if self.facts.len() > before && self.skipped > skipped_before {
            self.facts.insert(selection);
        }
        if options.wording.full && has_header {
            self.append(
                "These test files exercise the code just edited.",
                options.wording.max_bytes,
            );
        }
    }
}

fn query_for(hooks: &super::Hooks, key: &airk_core::agent_assist::session::SessionKey) -> String {
    let mut query = String::new();
    if let Some(work) = hooks.sessions.get(key).and_then(|r| r.working.as_ref()) {
        for term in work.clues.terms() {
            if !query.is_empty() {
                query.push(' ');
            }
            query.push_str(term);
        }
    }
    query
}

fn rank_key(cx: &Context<'_>, index: &str, root: &str, target: &str, query: &str) -> String {
    format!(
        "{:?}|{}",
        cx.key,
        fact_id(
            "cover-prefetch",
            &[
                index,
                root,
                target,
                cx.profile.as_deref().unwrap_or(""),
                query
            ]
        )
    )
}

pub(super) fn prefetch_ranking(cx: &Context<'_>, index: &str, root: &str, target: &str) {
    if cx.s.prompt_ranking != "qwen" || !cx.model {
        return;
    }
    let Some(query) = cx
        .state
        .agent_hooks
        .lock()
        .ok()
        .map(|hooks| query_for(&hooks, cx.key))
        .filter(|q| !q.is_empty())
    else {
        return;
    };
    let Some((tool, mut args)) = after_tool_read(cx, ToolKind::Edit, target) else {
        return;
    };
    let key = rank_key(cx, index, root, target, &query);
    let state = cx.state.clone();
    let session = cx.key.clone();
    let (index, root, target) = (index.to_owned(), root.to_owned(), target.to_owned());
    super::spawn_prefetch(cx, key, async move {
        let baseline =
            super::open_reads::response(&state, super::open_call(&index, tool, args.clone())).await;
        let Some(reply) = tool_reply(&baseline, airk_core::agent_assist::TESTS_SCHEMA) else {
            return baseline;
        };
        let files = WorkingFiles::read(&reply, Path::new(&root));
        let clues = {
            let Ok(hooks) = state.agent_hooks.lock() else {
                return baseline;
            };
            if query_for(&hooks, &session) != query {
                return baseline;
            }
            let rows = eligible_rows(&hooks, &session, (&root, &target), &reply, &files, None);
            let all = ranking::candidates(&reply, &files, &target, None, |_, _, _, _| true);
            if !(2..=16).contains(&rows.len())
                || rows.len() != all.len()
                || !ranking::shared_member(&reply)
            {
                return baseline;
            }
            let Some(work) = hooks
                .sessions
                .get(&session)
                .and_then(|r| r.working.as_ref())
            else {
                return baseline;
            };
            work.clues.clone()
        };
        let (Some(publication), Some(hash)) = (
            reply["hook_publication"].as_str(),
            reply["target_hash"].as_str(),
        ) else {
            return baseline;
        };
        let Some(permit) = airk_mcp::hook_rank_permit::issue(&target, publication, hash, &clues)
        else {
            return baseline;
        };
        args.insert(
            "assist_rank_permit".into(),
            serde_json::json!(permit.token()),
        );
        let ranked =
            super::open_reads::response(&state, super::open_call(&index, tool, args)).await;
        drop(permit);
        ranked
    });
}

async fn ready_ranking(
    cx: &Context<'_>,
    folder: &Located,
    target: &str,
    query: &str,
) -> Result<Value, &'static str> {
    if !cx.model {
        return Err("model_gate_closed");
    }
    let id = rank_key(cx, &folder.index, &folder.root, target, query);
    let handle = {
        let mut hooks = cx.state.agent_hooks.lock().map_err(|_| "unavailable")?;
        let job = hooks.prefetched.get(&id).ok_or("no_prefetch")?;
        if !job.is_finished() {
            return Err("pending");
        }
        hooks.prefetched.remove(&id).ok_or("no_prefetch")?
    };
    let response = handle.await.map_err(|_| "unavailable")?;
    let reply =
        tool_reply(&response, airk_core::agent_assist::TESTS_SCHEMA).ok_or("unavailable")?;
    let rank = reply
        .get("hook_ranking")
        .cloned()
        .ok_or("no_native_ranking")?;
    Ok(rank)
}

/// Anchor a ranked read to the actual members it returned; a second identical read cannot
/// successively exhaust a shortlist merely because its previous winner is now supplied.
fn read_choice(
    reply: &Value,
    files: &WorkingFiles,
    root: &str,
    target: &str,
    lines: &BTreeSet<u32>,
    mode: &str,
    query: &str,
) -> String {
    let candidates = ranking::candidates(reply, files, target, Some(lines), |_, _, _, _| true);
    let context = serde_json::json!([
        reply["target_hash"],
        reply["links"],
        candidates.iter().map(|c| &c.id).collect::<Vec<_>>()
    ])
    .to_string();
    fact_id("cover-read", &[root, target, mode, query, &context])
}

fn eligible_rows(
    hooks: &super::Hooks,
    key: &airk_core::agent_assist::session::SessionKey,
    (root, target): (&str, &str),
    reply: &Value,
    files: &WorkingFiles,
    returned: Option<&BTreeSet<u32>>,
) -> Vec<ranking::Candidate> {
    ranking::candidates(
        reply,
        files,
        target,
        returned,
        |path, test, source, link| {
            let id = fact_id("cover-test", &[root, target, path, test]);
            hooks.sessions.decide(&hooks.policy, key, &id) == Decision::Supply
                && !items(link, "verified_references").any(|r| {
                    r["test"].as_str() == Some(test)
                        && positive_line(r, "line").is_some_and(|n| {
                            hooks
                                .sessions
                                .observed_live_range(key, root, path, n, n, source)
                        })
                })
        },
    )
}

fn rank_decision(
    cx: &Context<'_>,
    reply: &Value,
    files: &mut WorkingFiles,
    rows: &[ranking::Candidate],
    (_target, query): (&str, &str),
    native: Result<Value, &'static str>,
) -> Option<Value> {
    let mode = cx.s.prompt_ranking.as_str();
    let trace = cx.s.trace_level != "off";
    if mode == "off" && !trace {
        return None;
    }
    if rows.len() < 2 {
        return None;
    }
    let mut source = if mode == "off" { "off" } else { "literal" };
    let mut reason = if mode == "off" {
        "disabled"
    } else if query.is_empty() {
        "no_clues"
    } else {
        "literal"
    };
    let mut model = None;
    if mode != "off" && !query.is_empty() {
        files.order = ranking::literal_order(query, rows);
        if mode == "qwen" {
            let verified = native.and_then(|rank| {
                if reply["hook_publication"].is_null()
                    || reply["hook_publication"] != rank["publication"]
                {
                    return Err("stale_publication");
                }
                let native =
                    serde_json::from_value::<airk_core::agent_assist::HookRanking>(rank.clone())
                        .map_err(|_| "invalid_receipt")?;
                if !cx
                    .state
                    .arbiter
                    .as_ref()
                    .is_some_and(|owner| owner.hook_ranking_identity_matches(&native))
                {
                    return Err("stale_model");
                }
                let order =
                    ranking::native_order(reply, files, rows, &rank).ok_or("candidate_drift")?;
                Ok((rank, order))
            });
            match verified {
                Ok((rank, order)) => {
                    files.order = order;
                    source = "qwen";
                    reason = "applied";
                    model = Some(
                        serde_json::json!({"identity":rank["identity"],"publication":rank["publication"],
                        "input_digest":rank["input_digest"],"native_original_order":rank["native_original_order"],"native_ranked_order":rank["native_ranked_order"],"inference_us":rank["inference_us"]}),
                    );
                }
                Err(why) => {
                    reason = why;
                }
            }
        }
    }
    #[cfg(test)]
    if let Some(audit) = study::apply(cx, reply, files, _target, query, rows) {
        return Some(audit);
    }
    trace.then(|| ranking::audit(mode, source, rows, &files.order, model, reason))
}

pub(super) async fn covering_after_tool(
    cx: &Context<'_>,
    folder: &Located,
    paths: &[String],
    read: Option<&[Observation]>,
) -> anyhow::Result<HookReply> {
    let deadline = std::time::Duration::from_millis(cx.s.deadline_after_tool_ms);
    let options = Options {
        wording: cx.wording,
        max_files: settings::usize_of(cx.s.covering_max_tests),
        include_commands: cx.s.covering_include_command,
        working_folder_only: cx.s.covering_working_folder_only,
    };
    let query = if cx.s.prompt_ranking == "off" {
        String::new()
    } else {
        cx.state
            .agent_hooks
            .lock()
            .ok()
            .map(|hooks| query_for(&hooks, cx.key))
            .unwrap_or_default()
    };
    let mut replies = Vec::new();
    let mut reason = HookReason::NothingToAdd;
    if read.is_none() {
        let mut hooks = cx
            .state
            .agent_hooks
            .lock()
            .map_err(|_| anyhow::anyhow!("hook state poisoned"))?;
        let policy = hooks.policy.clone();
        hooks.sessions.note_paths(&policy, cx.key, &[], paths);
    }
    for target in paths {
        if read.is_some_and(|items| {
            !items
                .iter()
                .any(|o| &o.path == target && !o.line_sha256.is_empty())
        }) {
            continue;
        }
        let Some((tool, args)) = after_tool_read(cx, ToolKind::Edit, target) else {
            continue;
        };
        // Validate a native warmup against a post-event publication, never its pre-edit snapshot.
        let response = if cx.s.prompt_ranking == "qwen" && !query.is_empty() && cx.model {
            tokio::time::timeout(
                deadline,
                super::open_reads::response(cx.state, super::open_call(&folder.index, tool, args)),
            )
            .await
            .ok()
        } else {
            read_within(cx, &folder.index, tool, args, deadline).await
        };
        let Some(response) = response else {
            reason = HookReason::Late;
            continue;
        };
        if let Some(reply) = tool_reply(&response, airk_core::agent_assist::TESTS_SCHEMA) {
            let root = Path::new(&folder.root);
            let returned = read.map(|items| returned_lines(root, target, &reply, items));
            if returned.as_ref().is_some_and(BTreeSet::is_empty) {
                continue;
            }
            let files = WorkingFiles::read(&reply, root);
            #[cfg(test)]
            let files = {
                let decision = study::evaluate(
                    cx,
                    folder,
                    target,
                    &reply,
                    &files,
                    returned.as_ref(),
                    &query,
                )
                .await;
                WorkingFiles {
                    study: decision,
                    ..files
                }
            };
            let native = if cx.s.prompt_ranking == "qwen" && !query.is_empty() {
                ready_ranking(cx, folder, target, &query).await
            } else {
                Err("disabled")
            };
            replies.push((target, reply, files, returned, native));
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
    let mut audits = Vec::new();
    for (target, reply, mut files, returned, native) in replies {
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
        // A new prompt can arrive while the reads are in flight. Use only its current clues.
        let active_query = if cx.s.prompt_ranking == "off" {
            String::new()
        } else {
            query_for(&hooks, cx.key)
        };
        let native = if active_query == query {
            native
        } else {
            Err("prompt_changed")
        };
        let choice = returned
            .as_ref()
            .filter(|_| cx.s.prompt_ranking != "off" && !active_query.is_empty())
            .map(|lines| {
                read_choice(
                    &reply,
                    &files,
                    &folder.root,
                    target,
                    lines,
                    &cx.s.prompt_ranking,
                    &active_query,
                )
            });
        if choice.as_ref().is_some_and(|id| {
            hooks.sessions.decide(&policy, cx.key, id) == Decision::AlreadySupplied
        }) {
            addition.already_supplied = true;
            continue;
        }
        addition.chosen = None;
        let audit_needed = cx.s.trace_level != "off" || cx.s.prompt_ranking != "off";
        let rows = if audit_needed {
            eligible_rows(
                &hooks,
                cx.key,
                (&folder.root, target),
                &reply,
                &files,
                returned.as_ref(),
            )
        } else {
            Vec::new()
        };
        let mut audit = rank_decision(
            cx,
            &reply,
            &mut files,
            &rows,
            (target, &active_query),
            native,
        );
        let known =
            |id: &str| hooks.sessions.decide(&policy, cx.key, id) == Decision::AlreadySupplied;
        let saw = |path: &str, line, source: &str| {
            hooks
                .sessions
                .observed_live_range(cx.key, &folder.root, path, line, line, source)
        };
        if let Some(lines) = returned {
            addition.ambiguous_pair = audit
                .as_ref()
                .and_then(|a| serde_json::from_value(a.get("ambiguous_pair")?.clone()).ok());
            addition.representative(
                &reply,
                &files,
                (&folder.root, target),
                (&lines, options.wording),
                known,
                saw,
            );
        } else {
            addition.render(&reply, &files, (&folder.root, target), &options, known, saw);
        }
        if addition.chosen.is_some()
            && let Some(choice) = choice
        {
            addition.facts.insert(choice);
        }
        if let Some(mut audit) = audit.take() {
            audit["selected"] = serde_json::json!(addition.chosen.take());
            if let Some(second) = addition.second.take() {
                audit["selected_second"] = serde_json::json!(second);
            }
            audits.push(audit);
        }
        if read.is_some() && !addition.facts.is_empty() {
            break;
        }
    }
    if let Ok(mut ranking) = cx.ranking.lock() {
        ranking.extend(audits);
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
                 "verified_references":[{"test":"Alpha","symbol":"Widget","line":2,"source_start":2,"source_end":4},{"test":"Beta","symbol":"Widget","line":4,"source_start":2,"source_end":4}]},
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
    fn prompt_clues_order_proved_tests_by_method_or_witness_without_admitting_distractors() {
        let (root, mut reply) = fixture();
        let source = "fn Alpha\nWidget.make()\nfn Beta\nWidget.make(); assert_error(EPIPE)\nfn Distractor\nEPIPE\n";
        std::fs::write(root.path().join("Spec.cs"), source).unwrap();
        let link = &mut reply["links"][0];
        link["content_hash"] = json!(format!("{:x}", Sha256::digest(source.as_bytes())));
        link["tests"] = json!(["Alpha", "Beta", "Distractor"]);
        link["witnesses"] = json!([{"test":"Distractor","symbol":"Widget","line":6}]);
        let lines = BTreeSet::from([2]);
        let mut files = WorkingFiles::read(&reply, root.path());
        let rows =
            ranking::candidates(&reply, &files, "Widget.cs", Some(&lines), |_, _, _, _| true);
        assert_eq!(
            rows.iter().map(|r| r.test.as_str()).collect::<Vec<_>>(),
            ["Alpha", "Beta"]
        );
        let read = |files: &WorkingFiles| {
            let mut addition = Addition::default();
            addition.representative(
                &reply,
                files,
                ("root", "Widget.cs"),
                (&lines, Wording::default()),
                |_| false,
                |_, _, _| false,
            );
            addition.text
        };
        assert!(read(&files).contains("Alpha uses Widget")); // off
        files.order = ranking::literal_order("connection EPIPE", &rows);
        assert!(read(&files).contains("Beta uses Widget"));
        for clue in ["", "unmatched", "Widget"] {
            files.order = ranking::literal_order(clue, &rows);
            assert!(read(&files).contains("Alpha uses Widget"));
        }
        reply["links"][0]["verified_references"][1]["source_start"] = json!(20);
        reply["links"][0]["verified_references"][1]["source_end"] = json!(30);
        assert!(!ranking::shared_member(&reply));
        let only =
            ranking::candidates(&reply, &files, "Widget.cs", Some(&lines), |_, _, _, _| true);
        assert_eq!(
            only.iter().map(|r| r.test.as_str()).collect::<Vec<_>>(),
            ["Alpha"]
        );
    }

    #[test]
    fn native_ranking_rejects_duplicates_stale_hashes_and_ineligible_members() {
        let (root, reply) = fixture();
        let files = WorkingFiles::read(&reply, root.path());
        let rows = ranking::candidates(&reply, &files, "Widget.cs", None, |_, _, _, _| true);
        let hash = &reply["links"][0]["content_hash"];
        let mut native = json!({"candidates":[{"path":"Spec.cs","test":"Alpha","symbol":"Widget","line":2,"test_hash":hash},{"path":"Spec.cs","test":"Beta","symbol":"Widget","line":4,"test_hash":hash}],"ranked":[1,0]});
        let order = ranking::native_order(&reply, &files, &rows, &native).unwrap();
        assert_eq!(order[0], ("Spec.cs".to_owned(), "Beta".to_owned()));
        assert!(ranking::native_order(&reply, &files, &rows[..1], &native).is_none());
        native["ranked"] = json!([0, 0]);
        assert!(ranking::native_order(&reply, &files, &rows, &native).is_none());
        native["ranked"] = json!([1, 0]);
        native["candidates"][1]["test_hash"] = json!("stale");
        assert!(ranking::native_order(&reply, &files, &rows, &native).is_none());
    }

    #[test]
    fn second_hint_requires_a_delivered_leader_and_an_unseen_complete_verified_runner_up() {
        let (root, reply) = fixture();
        let alpha = fact_id("cover-candidate", &["Widget.cs", "Spec.cs", "Alpha"]);
        let beta = fact_id("cover-candidate", &["Widget.cs", "Spec.cs", "Beta"]);
        let beta_fact = fact_id("cover-test", &["root", "Widget.cs", "Spec.cs", "Beta"]);
        let read = |pair, limit, known_beta, seen_beta| {
            let mut addition = Addition {
                ambiguous_pair: pair,
                ..Default::default()
            };
            let files = WorkingFiles::read(&reply, root.path());
            addition.representative(
                &reply,
                &files,
                ("root", "Widget.cs"),
                (
                    &BTreeSet::from([2]),
                    Wording {
                        max_bytes: limit,
                        ..Wording::default()
                    },
                ),
                |fact| known_beta && fact == beta_fact,
                |_, line, _| seen_beta && line == 4,
            );
            addition
        };
        let baseline = read(None, 4096, false, false);
        assert_eq!(baseline.facts.len(), 1);
        let pair = || Some([alpha.clone(), beta.clone()]);
        let both = read(pair(), 4096, false, false);
        assert_eq!(both.chosen, Some(alpha.clone()));
        assert_eq!(both.second, Some(beta.clone()));
        assert!(both.text.starts_with(&baseline.text));
        assert!(both.text.ends_with("Spec.cs:4: Beta uses Widget"));
        assert_eq!(both.facts.len(), 2);
        for suppressed in [
            read(pair(), both.text.len() - 1, false, false),
            read(pair(), 4096, true, false),
            read(pair(), 4096, false, true),
            read(Some([beta.clone(), alpha]), 4096, false, false),
        ] {
            assert_eq!(suppressed.text, baseline.text);
            assert_eq!(suppressed.facts, baseline.facts);
            assert_eq!(suppressed.second, None);
        }
        std::fs::write(root.path().join("Spec.cs"), "stale").unwrap();
        assert!(
            read(Some([String::new(), beta]), 4096, false, false)
                .facts
                .is_empty()
        );
    }

    #[test]
    fn representative_uses_the_current_read_and_shares_only_the_relationship_with_edit() {
        let (root, mut reply) = fixture();
        let text = "class Widget\nstatic void Make()\n    return;\n}\n";
        std::fs::write(root.path().join("Widget.cs"), text).unwrap();
        reply["target_hash"] = json!(format!("{:x}", Sha256::digest(text.as_bytes())));
        let returned = |line: u32, output: &str| {
            returned_lines(
                root.path(),
                "Widget.cs",
                &reply,
                &[Observation {
                    path: "Widget.cs".into(),
                    first_line: Some(line),
                    last_line: Some(line),
                    line_sha256: vec![line_sha256(output)],
                }],
            )
        };
        let files = WorkingFiles::read(&reply, root.path());
        let read = |lines: BTreeSet<u32>, known: &BTreeSet<String>| {
            let mut addition = Addition::default();
            addition.representative(
                &reply,
                &files,
                ("root", "Widget.cs"),
                (&lines, Wording::default()),
                |id| known.contains(id),
                |_, _, _| false,
            );
            addition
        };
        assert!(
            read(returned(1, "class Widget"), &BTreeSet::new())
                .text
                .is_empty()
        );
        assert!(
            read(returned(2, "wrong contents"), &BTreeSet::new())
                .text
                .is_empty()
        );
        let known = read(returned(2, "static void Make()"), &BTreeSet::new());
        assert_eq!(
            known.text,
            "Representative test for Widget.cs (AIRK index):\n- Spec.cs:2: Alpha uses Widget"
        );
        assert_eq!(known.facts.len(), 1);
        assert!(
            read(returned(2, "static void Make()"), &known.facts)
                .text
                .is_empty()
        );
        let edited = run(root.path(), &reply, &known.facts, &[], 1000);
        assert!(!edited.text.contains("- Spec.cs: Alpha"));
        assert!(edited.text.contains("Run Alpha: dotnet test"));
        std::fs::write(
            root.path().join("Widget.cs"),
            text.replace("return;", "return 0;"),
        )
        .unwrap();
        assert!(returned(2, "static void Make()").is_empty());
    }

    #[test]
    fn lexical_member_collision_never_becomes_coverage_or_an_exact_command() {
        let (root, mut reply) = fixture();
        reply["links"][0]["witnesses"] = json!([{"test":"Alpha","symbol":"Dispose","line":2}]);
        reply["links"][0]["verified_references"] = json!([]);
        let edited = run(root.path(), &reply, &BTreeSet::new(), &[], 1000);
        assert!(edited.text.is_empty());
        assert!(edited.facts.is_empty());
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
    fn covering_repeat_keeps_the_same_four_files_until_candidates_change() {
        let root = tempfile::tempdir().unwrap();
        let mut reply = json!({"links":[]});
        for path in [
            "First.cs",
            "Second.cs",
            "Third.cs",
            "Fourth.cs",
            "Fifth.cs",
            "Sixth.cs",
        ] {
            std::fs::write(root.path().join(path), "test").unwrap();
            reply["links"]
                .as_array_mut()
                .unwrap()
                .push(json!({"path":path,"evidence":"naming"}));
        }
        let first = run(root.path(), &reply, &BTreeSet::new(), &[], 1000);
        assert_eq!(
            first.text,
            "Tests that cover Widget.cs:\n- First.cs: is named after it\n- Second.cs: is named after it\n- Third.cs: is named after it\n- Fourth.cs: is named after it"
        );
        assert_eq!(
            first
                .facts
                .iter()
                .filter(|f| f.starts_with("cover-test:"))
                .count(),
            4
        );
        let repeated = run(root.path(), &reply, &first.facts, &[], 1000);
        assert!(repeated.text.is_empty());
        assert!(repeated.facts.is_empty());
        reply["links"][4]["path"] = json!("New.cs");
        std::fs::write(root.path().join("New.cs"), "new test").unwrap();
        let changed = run(root.path(), &reply, &first.facts, &[], 1000);
        assert!(changed.text.contains("- New.cs: is named after it"));
        assert!(!changed.text.contains("First.cs"));
    }

    #[test]
    fn covering_records_only_complete_rows_that_fit_the_delivery() {
        let (root, reply) = fixture();
        let first = "Tests that cover Widget.cs:\n- Spec.cs: Alpha uses Widget";
        let addition = run(root.path(), &reply, &BTreeSet::new(), &[], first.len());
        assert_eq!(addition.text, first);
        assert_eq!(
            addition
                .facts
                .iter()
                .filter(|f| f.starts_with("cover-test:"))
                .count(),
            1
        );
        let next = run(root.path(), &reply, &addition.facts, &[], 1000);
        assert!(next.text.contains("- Spec.cs: Beta uses Widget"));
        assert!(!next.text.contains("- Spec.cs: Alpha"));
        assert_eq!(next.facts.len(), 3);
    }
}
