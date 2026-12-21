// SPDX-License-Identifier: Apache-2.0
use super::super::search::{decode_reply, fixture as find};
use super::*;
use airk_core::agent_assist::hook::line_sha256;
use airk_core::agent_assist::tools::LimitReached;
use serde_json::json;
use std::sync::atomic::AtomicBool;

const DOC: &str = "docs/requirements.md";
const TODAY: Day = (2026, 11, 29);
const CODE: Style = Style {
    wiki: false,
    prefix: true,
    max_bytes: 8192,
};

// Three bold-labelled paragraphs after anchors. T2 carries its own exclusion; T1 has none.
const REQUIREMENT: &str = "# Console login\n\nStatus: Accepted\n\n<a id=\"login1\"></a>\n**LOGIN1. Upgrades.** Keep legacy login active during the rolling upgrade; the cutover MUST be explicit. Preflight reports `fleet_preflight` and \"capability unknown\".\n\n<a id=\"login1-t1\"></a>\n**LOGIN1-T1.** Exercise the cutover with `rollout_state` and a mixed fleet.\n\n**LOGIN1-T2.** Sign in on one replica, then roll back. The separate single-use `launch_proposal` is outside this login requirement.\n";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(doc: &str) -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), DOC, doc);
    put(
        root.path(),
        "src/fleet.rs",
        "fn a() {}\n// fleet_preflight\n// capability unknown\n",
    );
    put(root.path(), "src/fleet/tests.rs", "// fleet_preflight\n");
    put(root.path(), "docs/design.md", "see fleet_preflight\n");
    put(root.path(), "src/rollout.rs", "let rollout_state = 1;\n");
    root
}

fn line(text: &str, needle: &str) -> u32 {
    text.lines().position(|l| l.contains(needle)).unwrap() as u32 + 1
}

fn whole(text: &str) -> Observation {
    Observation {
        path: DOC.into(),
        first_line: Some(1),
        last_line: Some(text.lines().count() as u32),
        line_sha256: text.lines().map(line_sha256).collect(),
    }
}

fn plan_of(root: &Path, text: &str) -> Option<Plan> {
    plan(root, &[whole(text)], &AtomicBool::new(false))
}

fn hit(path: &str, line: u32, role: &str) -> serde_json::Value {
    let category = match role {
        "source" => "code",
        "test" => "tests",
        "document" => "documents",
        other => panic!("fixture role {other}"),
    };
    let line = usize::try_from(line).unwrap();
    find::hit(path, line, "text", category, None, "matched")
}

/// The complete `find/2` reply of one folder, as the hook reads it.
fn index_reply(query: &str, results: Vec<serde_json::Value>) -> FindReply {
    let total = results.len();
    decode_reply(find::body(results, total, Vec::new()), query).unwrap()
}

fn searched(plan: &Plan, replies: &[(&str, Vec<serde_json::Value>)]) -> BTreeMap<String, Searched> {
    plan.queries
        .iter()
        .map(|query| {
            let results = replies
                .iter()
                .find(|(name, _)| name == query)
                .map(|(_, r)| r.clone())
                .unwrap_or_default();
            (
                query.clone(),
                hits_of(index_reply(query, results), &plan.doc).unwrap(),
            )
        })
        .collect()
}

fn deliver(root: &Path, plan: &Plan, hits: &BTreeMap<String, Searched>) -> Option<String> {
    finish(root, CODE, TODAY, plan, hits, &AtomicBool::new(false))
        .map(|fact| fact.text().to_owned())
}

fn review(text: &str) -> Option<String> {
    let tree = worktree(text);
    let plan = plan_of(tree.path(), text)?;
    deliver(tree.path(), &plan, &searched(&plan, &[]))
}

#[test]
fn lists_each_criterion_with_its_own_exclusion_and_where_its_identifiers_occur_without_prose() {
    let tree = worktree(REQUIREMENT);
    let plan = plan_of(tree.path(), REQUIREMENT).unwrap();
    assert_eq!(
        plan.queries,
        ["fleet_preflight", "rollout_state", "capability unknown"]
    );
    let hits = searched(
        &plan,
        &[
            (
                "fleet_preflight",
                vec![
                    hit("src/fleet.rs", 2, "source"),
                    hit("src/fleet/tests.rs", 1, "test"),
                    hit("docs/design.md", 1, "document"),
                    hit(DOC, 2, "document"),
                ],
            ),
            ("capability unknown", vec![hit("src/fleet.rs", 3, "source")]),
        ],
    );
    let got = deliver(tree.path(), &plan, &hits).unwrap();
    let p = |n: u32| format!("`{DOC}:{n}`");
    let l = |needle| line(REQUIREMENT, needle);
    assert!(got.contains("criteria: 3; searches: 3"), "{got}");
    assert!(
        got.contains(&format!("- LOGIN1 {}", p(l("**LOGIN1.")))),
        "{got}"
    );
    assert!(
        got.contains("referenced in code at `src/fleet.rs:2`, `src/fleet.rs:3`"),
        "{got}"
    );
    assert!(
        got.contains("referenced in tests at `src/fleet/tests.rs:1`"),
        "{got}"
    );
    assert!(
        got.contains("referenced in docs at `docs/design.md:1`"),
        "{got}"
    );
    assert!(!got.contains(&format!("`{DOC}:2`")), "{got}");
    // The exclusion sits on T2's own line and belongs to T2 alone.
    assert_eq!(got.matches("exception or exclusion").count(), 1, "{got}");
    let t2 = got.split("- LOGIN1-T2").nth(1).unwrap();
    assert!(
        t2.contains(&format!(
            "exception or exclusion {}",
            p(l("**LOGIN1-T2.**"))
        )),
        "{got}"
    );
    assert!(t2.contains("names nothing to search"), "{got}");
    let t1 = got
        .split("- LOGIN1-T1")
        .nth(1)
        .unwrap()
        .split("\n- ")
        .next()
        .unwrap();
    assert!(
        t1.contains("its identifiers: not found in the completed search")
            && !t1.contains("exception"),
        "{got}"
    );
    assert!(
        !plan.queries.iter().any(|q| q == "launch_proposal"),
        "an excluded identifier is searched"
    );
    for prose in [
        "legacy login",
        "rolling upgrade",
        "mixed fleet",
        "Sign in",
        "single-use",
    ] {
        assert!(!got.contains(prose), "{prose}: {got}");
    }
    assert!(
        !got.contains("is missing") && !got.contains("not implemented"),
        "{got}"
    );
    assert!(
        got.contains("index locator") && got.contains("can be met indirectly"),
        "{got}"
    );
}

#[test]
fn an_inline_exclusion_stays_with_its_owner_even_with_siblings_in_the_section() {
    let text = "# Spec\n\n**R1-T1.** First `one_name`.\n**R1-T2.** Second `two_name`. A later `skipped_name` is deferred.\n**R1-T3.** Third `three_name`.\n";
    let tree = worktree(text);
    let plan = plan_of(tree.path(), text).unwrap();
    let owners: Vec<(Option<&str>, usize)> = plan
        .criteria
        .iter()
        .map(|c| (c.id.as_deref(), c.exceptions.len()))
        .collect();
    assert_eq!(
        owners,
        [(Some("R1-T1"), 0), (Some("R1-T2"), 1), (Some("R1-T3"), 0)]
    );
    assert_eq!(plan.queries, ["one_name", "two_name", "three_name"]);
}

#[test]
fn a_standalone_exclusion_binds_to_the_labels_it_names_and_an_unnamed_one_must_be_unambiguous() {
    let named = "# Spec\n\n**R1-T1.** First `one_name`.\n\n**R1-T2.** Second `two_name`.\n\nR1-T2 is out of scope until 2027-01-01.\n";
    let tree = worktree(named);
    let plan = plan_of(tree.path(), named).unwrap();
    assert!(plan.criteria[0].exceptions.is_empty());
    assert_eq!(plan.criteria[1].exceptions.len(), 1);
    assert_eq!(
        plan.criteria[1].exceptions[0].expiry,
        Expiry::Dated((2027, 1, 1))
    );
    let unnamed = "# Spec\n\n**R1-T1.** First `one_name`.\n\n**R1-T2.** Second `two_name`.\n\nThe launch step is out of scope.\n";
    assert!(plan_of(worktree(unnamed).path(), unnamed).is_none());
    let alone = "# Spec\n\n**R1-T1.** First `one_name`.\n\nThe launch step is out of scope.\n";
    let tree = worktree(alone);
    assert_eq!(
        plan_of(tree.path(), alone).unwrap().criteria[0]
            .exceptions
            .len(),
        1
    );
}

#[test]
fn a_status_marker_counts_only_in_the_criterion_own_section() {
    let text = "# Spec\n\nStatus: Accepted\n\n## Login\n\n**R1.** Login `one_name`.\n\n## Export\n\nStatus: Draft\n\n**R2.** Export `two_name`.\n";
    let tree = worktree(text);
    let plan = plan_of(tree.path(), text).unwrap();
    assert!(
        plan.criteria[0].status.is_none(),
        "an unrelated section's marker was reported"
    );
    assert_eq!(plan.criteria[1].status.map(|(_, word)| word), Some("draft"));
}

#[test]
fn criteria_are_list_items_under_a_criteria_heading_or_capitalised_keyword_lines() {
    let text = "# Spec\n\n## Acceptance criteria\n\n- The export is complete `export_all`\n- It lists `row_count` first\n\nIt SHALL reject `bad_input`.\n\n## Notes\n\n- an unrelated bullet `note_item`\n\nIt must stay lowercase `lower_only`.\n";
    let tree = worktree(text);
    let plan = plan_of(tree.path(), text).unwrap();
    let lines: Vec<u32> = plan.criteria.iter().map(|c| c.line).collect();
    assert_eq!(
        lines,
        [
            line(text, "export_all"),
            line(text, "row_count"),
            line(text, "SHALL")
        ]
    );
    assert_eq!(plan.queries, ["export_all", "row_count", "bad_input"]);
}

#[test]
fn identifiers_are_backticked_names_and_quoted_literals_outside_exclusion_sentences() {
    assert_eq!(
        tokens(
            "It MUST call `open_store()` and \u{201c}hard stop\u{201d}, not `a b`. Also `other_name` and `open_store`."
        ),
        ["open_store", "hard stop", "other_name"]
    );
    assert_eq!(tokens("Plain words and `x` only."), Vec::<String>::new());
    assert_eq!(
        tokens("It MUST hold. The `later_part` is out of scope."),
        Vec::<String>::new()
    );
    assert_eq!(
        bold_label("<a id=\"x\"></a> **LOGIN1-T2.** text").as_deref(),
        Some("LOGIN1-T2")
    );
    assert_eq!(bold_label("**Note.** text"), None);
    assert_eq!(bold_label("**AB** text").as_deref(), None);
    assert_eq!(
        named("Out of scope: LOGIN1-T2, UTF-8 and SEC-3."),
        ["LOGIN1-T2", "SEC-3"]
    );
}

#[test]
fn searches_are_capped_and_take_the_first_token_of_every_criterion_first() {
    let many: String = (0..8)
        .map(|n| format!("**C{n}.** Needs `first_{n}` and `second_{n}`.\n\n"))
        .collect();
    let tree = worktree(&many);
    let plan = plan_of(tree.path(), &many).unwrap();
    assert_eq!(plan.queries.len(), MAX_SEARCHES);
    assert_eq!(
        plan.queries[..6],
        [
            "first_0", "first_1", "first_2", "first_3", "first_4", "first_5"
        ]
    );
    let got = deliver(tree.path(), &plan, &searched(&plan, &[])).unwrap();
    assert!(
        got.contains("search incomplete for its identifiers"),
        "{got}"
    );
    let too_many: String = (0..=MAX_CRITERIA)
        .map(|n| format!("**C{n}.** Needs `name_{n}`.\n\n"))
        .collect();
    assert!(plan_of(worktree(&too_many).path(), &too_many).is_none());
}

#[test]
fn a_stale_or_unreadable_hit_delivers_nothing() {
    let tree = worktree(REQUIREMENT);
    let plan = plan_of(tree.path(), REQUIREMENT).unwrap();
    let ok = |path: &str, line: u32| {
        searched(
            &plan,
            &[("fleet_preflight", vec![hit(path, line, "source")])],
        )
    };
    assert!(deliver(tree.path(), &plan, &ok("src/fleet.rs", 2)).is_some());
    // The indexed file is gone, shorter than the hit line, or no longer holds the searched text.
    assert!(deliver(tree.path(), &plan, &ok("src/gone.rs", 2)).is_none());
    assert!(deliver(tree.path(), &plan, &ok("src/fleet.rs", 99)).is_none());
    assert!(deliver(tree.path(), &plan, &ok("src/rollout.rs", 1)).is_none());
    // An out-of-scope path cannot turn a hit into a negative result: a reply
    // that holds one is no reply at all.
    let outside = find::body(vec![hit("../x.rs", 1, "source")], 1, Vec::new());
    assert!(decode_reply(outside, "fleet_preflight").is_none());
    put(
        tree.path(),
        "keys/sk-live-CANARY0123456789.rs",
        "fleet_preflight\n",
    );
    assert!(
        deliver(
            tree.path(),
            &plan,
            &ok("keys/sk-live-CANARY0123456789.rs", 1)
        )
        .is_none()
    );
    // The requirement changed between the extraction and the delivery.
    put(
        tree.path(),
        DOC,
        "# Changed\n\n**LOGIN1.** Other `fleet_preflight`.\n",
    );
    assert!(deliver(tree.path(), &plan, &ok("src/fleet.rs", 2)).is_none());
}

#[test]
fn an_oversized_hit_file_delivers_nothing() {
    let tree = worktree(REQUIREMENT);
    let plan = plan_of(tree.path(), REQUIREMENT).unwrap();
    put(
        tree.path(),
        "src/big.rs",
        &format!(
            "fleet_preflight\n{}",
            "x".repeat(HIT_READS.file_bytes as usize)
        ),
    );
    let hits = searched(
        &plan,
        &[("fleet_preflight", vec![hit("src/big.rs", 1, "source")])],
    );
    assert!(deliver(tree.path(), &plan, &hits).is_none());
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let tree = worktree(REQUIREMENT);
    let stale = Observation {
        first_line: Some(3),
        last_line: Some(6),
        ..whole("a\nb\nc\nd\n")
    };
    assert!(plan(tree.path(), &[stale], &AtomicBool::new(false)).is_none());
    assert!(plan(tree.path(), &[whole(REQUIREMENT)], &AtomicBool::new(true)).is_none());
    let outside = Observation {
        path: "../x.md".into(),
        ..whole(REQUIREMENT)
    };
    assert!(plan(tree.path(), &[outside], &AtomicBool::new(false)).is_none());
    let missing = Observation {
        path: "docs/none.md".into(),
        ..whole(REQUIREMENT)
    };
    assert!(plan(tree.path(), &[missing], &AtomicBool::new(false)).is_none());
    let huge = format!("{REQUIREMENT}{}", "x".repeat(MAX_DOC_BYTES as usize));
    put(tree.path(), DOC, &huge);
    assert!(plan_of(tree.path(), &huge).is_none());
    let plain = "# Nothing here\n\nPlain words.\n";
    assert!(plan_of(worktree(plain).path(), plain).is_none());
}

#[test]
fn credential_looking_text_never_appears_or_is_searched() {
    let canary = "sk-live-CANARY0123456789";
    let token = format!("# P\n\n**R1.** Needs `{canary}`.\n");
    assert!(review(&token).is_none());
    let prose = format!("# P\n\n**R1.** Needs `real_name`; the old value was {canary}.\n");
    let got = review(&prose).unwrap();
    assert!(!got.contains("CANARY") && !got.contains("sk-"), "{got}");
}

#[test]
fn the_switch_and_a_prose_read_admit_a_review() {
    let returned = [whole(REQUIREMENT)];
    let mut settings = AssistSettings::default();
    assert!(!admitted(&settings, &returned));
    settings.fact_acceptance_criteria = true;
    assert!(admitted(&settings, &returned));
    let code = Observation {
        path: "src/lib.rs".into(),
        ..whole(REQUIREMENT)
    };
    assert!(!admitted(&settings, &[code]));
}

#[test]
fn module_source_has_no_evaluation_repository_literals_and_no_legacy_admission() {
    let source = include_str!("../acceptance.rs");
    for word in ["artifact-damage", "RUSTSEC", "LOGIN1", "head_commit"] {
        assert!(!source.contains(word), "{word}");
    }
    assert!(!source.contains(concat!("admit_", "legacy_after_read")));
}

#[test]
fn an_unindexed_capped_or_incomplete_reply_cannot_supply_absence() {
    let query = "fleet_preflight";
    let docs_hit = hit("docs/design.md", 1, "document");
    let empty = index_reply(query, vec![]);
    let one_doc = index_reply(query, vec![docs_hit.clone()]);
    let mut not_indexed = empty.clone();
    not_indexed.outcome = Outcome::NotIndexed;
    let mut dropped = one_doc.clone();
    dropped.dropped = 1;
    let mut missing_rows = one_doc.clone();
    missing_rows.total = 2;
    let mut time_limited = empty.clone();
    time_limited.limit_reached = Some(LimitReached::Time);
    let mut size_limited = one_doc.clone();
    size_limited.limit_reached = Some(LimitReached::Size);
    let capped = index_reply(query, vec![docs_hit; 8]);
    for reply in [
        not_indexed,
        dropped,
        missing_rows,
        time_limited,
        size_limited,
        capped,
    ] {
        assert!(hits_of(reply, DOC).is_none());
    }

    let spec = "# Spec\n\n**R1.** Keep `fleet_preflight` available.\n";
    let tree = worktree(spec);
    let plan = plan_of(tree.path(), spec).unwrap();
    let hits = |reply| BTreeMap::from([(query.to_owned(), hits_of(reply, DOC).unwrap())]);
    let no_hits = deliver(tree.path(), &plan, &hits(empty)).unwrap();
    assert!(
        no_hits.contains("its identifiers: not found in the completed search"),
        "{no_hits}"
    );
    let docs_only = deliver(tree.path(), &plan, &hits(one_doc)).unwrap();
    assert!(
        docs_only.contains("code and tests: not found in the completed search"),
        "{docs_only}"
    );
}

#[test]
fn a_partial_criterion_with_a_document_hit_does_not_assert_code_absence() {
    let spec =
        "# Spec\n\n**R1.** Check `fleet_preflight`, `latency`, `traffic`, `boot` and `health`.\n";
    let tree = worktree(spec);
    let plan = plan_of(tree.path(), spec).unwrap();
    let hits = searched(
        &plan,
        &[(
            "fleet_preflight",
            vec![hit("docs/design.md", 1, "document")],
        )],
    );
    let got = deliver(tree.path(), &plan, &hits).unwrap();
    assert!(
        got.contains("referenced in docs") && got.contains("search incomplete"),
        "{got}"
    );
    assert!(!got.contains("not found in the completed search"), "{got}");
}

#[test]
fn ordinary_uses_of_deferred_outside_and_exceptions_keep_criteria_searchable() {
    let spec = "# Spec\n\n**R4.** `DeferredQueue` MUST drain deferred jobs on shutdown.\n\n**R5.** A request that is outside the allowed origin MUST be rejected by `OriginCheck`.\n\n**R6.** Unhandled exceptions MUST be logged by `Recorder`.\n\n**R7.** `ExportWriter` MUST flush. If a plug-in is out of scope, use `Fallback`.\n";
    let tree = worktree(spec);
    let plan = plan_of(tree.path(), spec).unwrap();
    assert!(
        plan.criteria
            .iter()
            .all(|criterion| criterion.exceptions.is_empty())
    );
    assert_eq!(
        plan.queries,
        [
            "DeferredQueue",
            "OriginCheck",
            "Recorder",
            "ExportWriter",
            "Fallback"
        ]
    );
    let got = deliver(tree.path(), &plan, &searched(&plan, &[])).unwrap();
    assert!(!got.contains("exception or exclusion"), "{got}");
    assert!(!got.contains("names nothing to search"), "{got}");
    assert!(!exclusion("The mode is out-of-scope-check."));
    assert!(!exclusion("The toggle is deferred_execution."));
    assert!(exclusion("Deferred: revisit the sunset deadline."));
}

#[test]
fn the_shared_expiry_keeps_a_dated_waiver_after_an_ordinary_preposition() {
    let spec = "# Spec\n\n**R7.** Keep `ExportWriter` available.\n\nWaiver for R7, routed through the mirror, expires 2026-01-15.\n";
    let expired = review(spec).unwrap();
    assert!(
        expired.contains("exception or exclusion") && expired.contains("expired (2026-01-15)"),
        "{expired}"
    );
    let mixed = spec.replace("routed through the mirror", "until further notice");
    let mixed = review(&mixed).unwrap();
    assert!(
        mixed.contains("expiry unclear") && !mixed.contains("in force"),
        "{mixed}"
    );
}

#[test]
fn a_delivered_reply_with_transport_fields_still_decodes() {
    let query = "fleet_preflight";
    let mut body = find::body(vec![hit("src/fleet.rs", 2, "source")], 1, Vec::new());
    body["request_id"] = json!("0123456789abcdef");
    body["scope_observation"] = json!({"qualifier": "selected_subset"});
    let reply = decode_reply(body, query).unwrap();
    let searched =
        hits_of(reply, DOC).expect("the transport fields are not part of the find reply");
    assert_eq!(searched.hits.len(), 1);
}
