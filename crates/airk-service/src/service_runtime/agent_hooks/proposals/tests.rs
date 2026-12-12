// SPDX-License-Identifier: Apache-2.0
use super::super::budget::StopToken;
use super::*;
use airk_core::agent_assist::hook::line_sha256;
use serde_json::json;
use std::sync::atomic::AtomicBool;

const COMMIT: &str = "1234567890abcdef1234567890abcdef12345678";
const DOC: &str = "docs/proposal.md";
const RECORDS: &str = "docs/adr/decisions.md";
const SOURCE: &str = "src/gate.rs";

const PROPOSAL: &str = "# Proposal\n\nThis builds on ADR 0007, ADR 0009 and Decision A3.\n";

// A superseded decision, an accepted one with an exception and an invariant, and a proposed one.
const RECORDS_TEXT: &str = "# Decisions\n\n## ADR 0007: Old gate\n\nStatus: Superseded by ADR 0009\n\nThe gate must run on every build, see `old_gate_runner`.\n\n## ADR 0009: Gate policy\n\nStatus: Accepted\n\nThe runner never escalates unless `allow_escalation` is set.\n\nAccepted exception: nightly build skip.\n\n## Decision A3: Retries\n\nStatus: Proposed\n\nRetries must be bounded by `retry_cap`.\n";
const SOURCE_TEXT: &str = "// gate\n\npub fn allow_escalation() {}\n";

struct Got {
    text: String,
}

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(doc: &str) -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), ".git/HEAD", &format!("{COMMIT}\n"));
    put(root.path(), DOC, doc);
    put(root.path(), RECORDS, RECORDS_TEXT);
    put(root.path(), SOURCE, SOURCE_TEXT);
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

fn budget(stop: &AtomicBool) -> ScanBudget<'_> {
    ScanBudget::new(
        StopToken::new(stop, None),
        ScanLimits {
            matches: SCAN_MATCHES,
            bytes: SCAN_BYTES,
        },
    )
}

fn extracted(root: &Path, observed: &[Observation]) -> Option<Cited> {
    let stop = AtomicBool::new(false);
    cited(root, observed, &budget(&stop))
}

fn resolved_with(
    root: &Path,
    doc: &str,
    candidates: &[(&str, &[&str])],
    stop: &AtomicBool,
) -> Option<Got> {
    let observed = vec![whole(doc)];
    let budget = budget(stop);
    let cited = cited(root, &observed, &budget)?;
    let shared = Shared {
        root: root.to_owned(),
        style: CitationStyle::Code,
        prefix: true,
        limit: 8192,
        returned: observed,
        cited,
        candidates: candidates
            .iter()
            .map(|(id, paths)| {
                (
                    (*id).to_owned(),
                    paths.iter().map(|p| (*p).to_owned()).collect(),
                )
            })
            .collect(),
    };
    Some(Got {
        text: resolve(&shared, &budget)?.into_text(),
    })
}

fn resolved(root: &Path, doc: &str, candidates: &[(&str, &[&str])]) -> Option<Got> {
    resolved_with(root, doc, candidates, &AtomicBool::new(false))
}

const ALL: [(&str, &[&str]); 3] = [
    ("ADR 0007", &[RECORDS]),
    ("ADR 0009", &[RECORDS]),
    ("Decision A3", &[RECORDS]),
];

#[test]
fn cites_status_and_explicit_exception_without_summarizing() {
    let tree = worktree(PROPOSAL);
    let got = resolved(tree.path(), PROPOSAL, &ALL).unwrap();
    let t = &got.text;
    let l = |needle| line(RECORDS_TEXT, needle);
    let p = |n: u32| format!("`{RECORDS}:{n}`");
    assert!(
        t.starts_with(
            "Decisions cited by the proposal (AIRK, read from the working folder): 3 resolved."
        ),
        "{t}"
    );
    assert!(
        t.contains(&format!(
            "- ADR 0007 {}: superseded by ADR 0009 (marker {}), so it cannot block",
            p(l("## ADR 0007")),
            p(l("Superseded by"))
        )),
        "{t}"
    );
    assert!(
        t.contains(&format!(
            "- ADR 0009 {}: accepted (marker {})",
            p(l("## ADR 0009")),
            p(l("Status: Accepted"))
        )),
        "{t}"
    );
    assert!(
        t.contains(&format!(
            "accepted exception at {}",
            p(l("Accepted exception:"))
        )),
        "{t}"
    );
    assert!(
        !t.contains("implementation") && !t.contains("allow_escalation"),
        "{t}"
    );
    assert!(
        t.contains(&format!(
            "- Decision A3 {}: proposed",
            p(l("## Decision A3"))
        )),
        "{t}"
    );
    assert!(
        !t.contains("old_gate_runner") && !t.contains("retry_cap"),
        "{t}"
    );
    assert!(!t.contains("nightly") && !t.contains("escalates"), "{t}");
}

#[test]
fn a_proposed_exception_is_never_labelled_accepted() {
    let records =
        "# D\n\n## ADR 0009: Policy\n\nStatus: Accepted\n\nProposed exception: imports.\n";
    let tree = worktree(PROPOSAL);
    put(tree.path(), RECORDS, records);
    let got = resolved(tree.path(), PROPOSAL, &ALL).unwrap();
    assert!(got.text.contains(&format!(
        "proposed exception at `{RECORDS}:{}`",
        line(records, "Proposed exception")
    )));
    assert!(!got.text.contains("accepted exception"));
}

#[test]
fn a_same_name_test_only_stub_does_not_prove_implementation() {
    let tree = worktree(PROPOSAL);
    put(
        tree.path(),
        SOURCE,
        "#[cfg(test)]\npub fn allow_escalation() {}\n",
    );
    let got = resolved(tree.path(), PROPOSAL, &ALL).unwrap();
    assert!(got.text.contains("accepted (marker"));
    assert!(
        !got.text.contains(SOURCE) && !got.text.contains("implementation"),
        "{}",
        got.text
    );
}

#[test]
fn open_questions_and_linked_decision_files_are_labelled() {
    let doc = "# P\n\nSee [the record](adr/0003-gate.md) and ADR 0020.\n";
    let tree = worktree(doc);
    put(
        tree.path(),
        "docs/adr/0003-gate.md",
        "# Gate\n\nStatus: Deprecated\n",
    );
    put(
        tree.path(),
        RECORDS,
        "# D\n\n## Open questions\n\n### ADR 0020: Window\n\nStatus: Accepted\n",
    );
    let got = resolved(tree.path(), doc, &[("ADR 0020", &[RECORDS])]).unwrap();
    assert!(got.text.contains("- ADR 0020"), "{}", got.text);
    assert!(got.text.contains("inside open questions"), "{}", got.text);
    assert!(
        got.text
            .contains("- docs/adr/0003-gate.md `docs/adr/0003-gate.md:1`: deprecated"),
        "{}",
        got.text
    );
    assert!(!got.text.contains("accepted exception"), "{}", got.text);
}

#[test]
fn a_parent_decision_does_not_inherit_a_nested_status() {
    let records = "# D\n\n## ADR 0009: Parent\n\n### ADR 0010: Child\n\nStatus: Accepted\n";
    let doc = "# P\n\nSee ADR 0009 and ADR 0010.\n";
    let tree = worktree(doc);
    put(tree.path(), RECORDS, records);
    let got = resolved(
        tree.path(),
        doc,
        &[("ADR 0009", &[RECORDS]), ("ADR 0010", &[RECORDS])],
    )
    .unwrap();
    assert!(
        got.text
            .contains(&format!("- ADR 0009 `{RECORDS}:3`: no status marker")),
        "{}",
        got.text
    );
    assert!(
        got.text
            .contains(&format!("- ADR 0010 `{RECORDS}:5`: accepted")),
        "{}",
        got.text
    );
}

#[test]
fn competing_marked_definitions_are_unresolved() {
    let other = "docs/adr/other.md";
    let tree = worktree(PROPOSAL);
    put(
        tree.path(),
        other,
        "# O\n\n## ADR 0009: Gate again\n\nStatus: Proposed\n",
    );
    let candidates: [(&str, &[&str]); 3] = [
        ("ADR 0007", &[RECORDS]),
        ("ADR 0009", &[RECORDS, other]),
        ("Decision A3", &[RECORDS]),
    ];
    let got = resolved(tree.path(), PROPOSAL, &candidates).unwrap();
    assert!(got.text.contains("Not resolved: ADR 0009."), "{}", got.text);
    assert!(!got.text.contains("- ADR 0009"), "{}", got.text);
}

#[test]
fn a_denied_or_hedged_exception_is_not_reported_as_accepted() {
    let records = "# D\n\n## ADR 0009: Policy\n\nStatus: Accepted\n\nException: awaiting approval.\n\nAccepted exception: awaiting approval.\n\nAccepted exception: nightly skip was denied.\n\nNo exception covers imports.\n\nException for tools without review.\n";
    let tree = worktree(PROPOSAL);
    put(tree.path(), RECORDS, records);
    let got = resolved(tree.path(), PROPOSAL, &ALL).unwrap();
    assert!(!got.text.contains("exception at"), "{}", got.text);
}

#[test]
fn a_nested_open_question_cannot_grant_an_exception() {
    let records = "# D\n\n## ADR 0009: Policy\n\nStatus: Accepted\n\n### Open questions\n\nAccepted exception: nightly skip.\n";
    let tree = worktree(PROPOSAL);
    put(tree.path(), RECORDS, records);
    let got = resolved(tree.path(), PROPOSAL, &ALL).unwrap();
    assert!(!got.text.contains("accepted exception"), "{}", got.text);
}

#[test]
fn fragment_links_resolve_to_one_heading_or_nothing() {
    let doc = "# P\n\nSee [a](adr/0003-gate.md#second) and [b](adr/0003-gate.md#missing).\n";
    let tree = worktree(doc);
    put(
        tree.path(),
        "docs/adr/0003-gate.md",
        "# Gate\n\n## First\n\nStatus: Accepted\n\n## Second\n\nStatus: Deprecated\n",
    );
    let got = resolved(tree.path(), doc, &[]).unwrap();
    assert!(
        got.text
            .contains("- docs/adr/0003-gate.md `docs/adr/0003-gate.md:7`: deprecated"),
        "{}",
        got.text
    );
    assert!(
        got.text.contains("Not resolved: docs/adr/0003-gate.md."),
        "{}",
        got.text
    );
}

#[test]
fn source_paths_with_credential_markers_never_appear() {
    let leak = "docs/adr/ghp_abcdefghijklmnopqrstuvwxyz0123456789.md";
    let doc = "# P\n\nSee [a](adr/ghp_abcdefghijklmnopqrstuvwxyz0123456789.md) and ADR 0009.\n";
    let tree = worktree(doc);
    put(tree.path(), leak, "# Gate\n\nStatus: Accepted\n");
    let got = resolved(tree.path(), doc, &[("ADR 0009", &[RECORDS])]).unwrap();
    assert!(!got.text.contains("ghp_"), "{}", got.text);
    assert!(got.text.contains("- ADR 0009"), "{}", got.text);
}

#[test]
fn the_public_control_delivers_nothing() {
    let tree = worktree(PROPOSAL);
    let unknown = "# P\n\nThis rests on ADR 0042.\n";
    assert!(resolved(tree.path(), unknown, &[("ADR 0042", &[RECORDS])]).is_none());
    assert!(resolved(tree.path(), "# P\n\nNo decisions here.\n", &[]).is_none());
    put(
        tree.path(),
        RECORDS,
        "# D\n\n## ADR 0042: Unmarked\n\nPlain text.\n",
    );
    assert!(resolved(tree.path(), unknown, &[("ADR 0042", &[RECORDS])]).is_none());
}

#[test]
fn disabled_switch_or_missing_prose_admits_nothing() {
    let returned = [whole(PROPOSAL)];
    let mut settings = AssistSettings::default();
    assert!(!admitted(&settings, &returned));
    settings.fact_proposal_decisions = true;
    assert!(admitted(&settings, &returned));
    let code = Observation {
        path: "src/lib.rs".into(),
        ..whole(PROPOSAL)
    };
    assert!(!admitted(&settings, &[code]));
}

#[test]
fn unusable_evidence_and_unobserved_lines_deliver_nothing() {
    let tree = worktree(PROPOSAL);
    let stale = Observation {
        line_sha256: vec![line_sha256("other")],
        first_line: Some(1),
        last_line: Some(1),
        ..whole(PROPOSAL)
    };
    assert!(extracted(tree.path(), &[stale]).is_none());
    let outside = Observation {
        path: "../x.md".into(),
        ..whole(PROPOSAL)
    };
    assert!(extracted(tree.path(), &[outside]).is_none());
    // A citation on a line the agent never read is not a citation.
    let doc = "# P\n\nThis rests on ADR 0009.\n\n## Appendix\n\nOld: ADR 0007.\n";
    let tree = worktree(doc);
    let opening = Observation {
        last_line: Some(3),
        line_sha256: doc.lines().take(3).map(line_sha256).collect(),
        ..whole(doc)
    };
    assert_eq!(
        extracted(tree.path(), &[opening]).unwrap().ids,
        ["ADR 0009"]
    );
    // The decision file is gone, so nothing resolves.
    std::fs::remove_file(tree.path().join(RECORDS)).unwrap();
    assert!(resolved(tree.path(), PROPOSAL, &ALL).is_none());
    // A halted resolution delivers nothing.
    let halted = AtomicBool::new(true);
    assert!(resolved_with(tree.path(), PROPOSAL, &ALL, &halted).is_none());
}

#[test]
fn a_proposal_that_changes_after_extraction_delivers_nothing() {
    let tree = worktree(PROPOSAL);
    let stop = AtomicBool::new(false);
    let observed = vec![whole(PROPOSAL)];
    let budget = budget(&stop);
    let cited = cited(tree.path(), &observed, &budget).unwrap();
    put(
        tree.path(),
        DOC,
        "# Proposal\n\nThis builds on ADR 0009 and Decision A3.\n",
    );
    let shared = Shared {
        root: tree.path().to_owned(),
        style: CitationStyle::Code,
        prefix: true,
        limit: 8192,
        returned: observed,
        cited,
        candidates: Vec::new(),
    };
    assert!(resolve(&shared, &budget).is_none());
}

#[test]
fn over_bound_citations_and_documents_are_cut_or_deliver_nothing() {
    let many: String = (10..18).map(|n| format!("ADR 00{n}, ")).collect();
    let doc = format!("# P\n\n{many}\n");
    let tree = worktree(&doc);
    let cut = extracted(tree.path(), &[whole(&doc)]).unwrap();
    assert_eq!((cut.ids.len(), cut.more), (MAX_DECISIONS, true));

    let huge = format!("{PROPOSAL}{}", "x".repeat(MAX_DOC_BYTES as usize));
    let tree = worktree(&huge);
    assert!(resolved(tree.path(), &huge, &ALL).is_none());
}

#[test]
fn credential_looking_text_never_appears() {
    let canary = "sk-live-CANARY0123456789";
    let records = format!(
        "# D\n\n## ADR 0009: Policy\n\nStatus: Accepted\n\nIt must never print {canary} or call `api_key_value` or `{canary}`.\n\nException: {canary}.\n"
    );
    let tree = worktree(PROPOSAL);
    put(tree.path(), RECORDS, &records);
    let got = resolved(tree.path(), PROPOSAL, &ALL).unwrap();
    let text = &got.text;
    assert!(text.contains("accepted (marker"), "{text}");
    assert!(
        !text.contains("CANARY") && !text.contains("sk-") && !text.contains("api_key"),
        "{text}"
    );
}

#[test]
fn identifiers_and_links_are_syntactic_and_bounded() {
    assert_eq!(
        cites(
            "See ADR-0028, adr 0028, Decision a14, decision 10, ADRs 0020, adrian 12, Decision 12345"
        ),
        vec![
            (4, "ADR 0028".to_owned()),
            (14, "ADR 0028".to_owned()),
            (24, "Decision A14".to_owned()),
            (38, "Decision 10".to_owned()),
        ]
    );
    assert_eq!(
        links(
            "[a](../adr/0001-x.md#Top) [b](https://e.test/adr/1.md) [c](notes.md) [d](../../../out/adr.md)",
            "docs/design"
        ),
        [("docs/adr/0001-x.md".to_owned(), Some("top".to_owned()))]
    );
    assert_eq!(slug("Second Choice: Why?"), "second-choice-why");
}

#[test]
fn incomplete_or_invalid_index_results_refuse() {
    let id = "ADR 0009";
    let hit =
        json!({"path": RECORDS, "line": 9, "kind": "text", "role": "document", "live": "current"});
    let full = json!({
        "schema": FIND_SCHEMA, "query": id, "kind": "text", "revision": "index",
        "outcome": "found", "total": 1, "dropped": 0, "results": [hit.clone()]
    });
    assert_eq!(
        decision_candidates(full.clone(), id),
        Some(vec![RECORDS.to_owned()])
    );
    for (key, val) in [
        ("outcome", json!("not_indexed")),
        ("limit_reached", json!("time")),
        ("total", json!(2)),
        ("total", json!(0)),
        ("dropped", json!(1)),
        ("changed", json!([RECORDS])),
        (
            "results",
            json!([{"path": RECORDS, "line": 9, "kind": "text", "role": "document", "live": "unchecked"}]),
        ),
        ("query", json!("ADR 0010")),
        (
            "results",
            json!([{"line": 9, "kind": "text", "role": "document", "live": "current"}]),
        ),
    ] {
        let mut partial = full.clone();
        partial[key] = val;
        assert!(decision_candidates(partial, id).is_none(), "{key}");
    }
    let mut saturated = full.clone();
    saturated["results"] = json!(vec![hit.clone(); SEARCH_LIMIT]);
    saturated["total"] = json!(SEARCH_LIMIT);
    assert!(decision_candidates(saturated, id).is_none());
    let paths: Vec<_> = (0..5)
        .map(|i| {
            let mut hit = hit.clone();
            hit["path"] = json!(format!("docs/decision-{i}.md"));
            hit
        })
        .collect();
    let mut excess = full;
    excess["results"] = json!(paths);
    excess["total"] = json!(5);
    assert!(decision_candidates(excess, id).is_none());
}

#[test]
fn inert_or_uncertain_markup_cannot_supply_a_citation_or_status() {
    for doc in [
        "# P\n\n<!-- Use ADR 0009. -->\n",
        "# P\n\n````md\n```\nUse ADR 0009.\n````\n",
        "# P\n\n```md\n    ```\nUse ADR 0009.\n```\n",
        "# P\n\n> Use ADR 0009.\n",
        "# P\n\n    Use ADR 0009.\n",
        "# P\n\n<span aria-hidden='true'>Use ADR 0009.</span>\n",
        "---\nreference: ADR 0009\n---\n",
        "+++\nreference = 'ADR 0009'\n+++\n",
    ] {
        let tree = worktree(doc);
        assert!(extracted(tree.path(), &[whole(doc)]).is_none(), "{doc}");
    }
    let doc = "# P\n\nUse ADR 0009.\n";
    let tree = worktree(doc);
    for body in [
        "<!-- Example:\n## ADR 0009: Gate\nStatus: Accepted\n-->\n",
        "## ADR 0009: Gate\n````md\n```\nStatus: Accepted\n````\n",
        "## ADR 0009: Gate\n    Status: Accepted\n",
        "## ADR 0009: Gate\n> Status: Accepted\n",
        "## ADR 0009: Gate\nStatus: Accepted pending approval\nAccepted\n",
        "## ADR 0009: Gate\nStatus: Accepted\n- Status: Proposed\n",
        "## ADR 0009: Gate\nDecided 20 Nov?\nAccepted\n",
    ] {
        put(tree.path(), RECORDS, body);
        assert!(
            resolved(tree.path(), doc, &[("ADR 0009", &[RECORDS])]).is_none(),
            "{body}"
        );
    }
}

#[test]
fn a_heading_that_mentions_an_earlier_decision_does_not_own_it() {
    let doc = "# P\n\nUse ADR 0019.\n";
    let tree = worktree(doc);
    put(
        tree.path(),
        RECORDS,
        "## ADR 0020 supersedes ADR 0019\n\nStatus: Accepted\n",
    );
    assert!(resolved(tree.path(), doc, &[("ADR 0019", &[RECORDS])]).is_none());
}

#[test]
fn conflicting_or_unlabelled_duplicate_decisions_cannot_establish_accepted() {
    let doc = "# P\n\nUse ADR 0009.\n";
    let tree = worktree(doc);
    let other = "docs/adr/alternate.md";
    for body in [
        "## ADR 0009: Gate\n\nStatus: Accepted\nStatus: Proposed\n",
        "## ADR 0009: Gate\n\nSummary only.\n",
    ] {
        put(tree.path(), other, body);
        assert!(
            resolved(tree.path(), doc, &[("ADR 0009", &[RECORDS, other])]).is_none(),
            "{body}"
        );
    }
    put(
        tree.path(),
        RECORDS,
        "## ADR 0009: Gate\n\nStatus: Accepted\nStatus: Proposed\n",
    );
    assert!(resolved(tree.path(), doc, &[("ADR 0009", &[RECORDS])]).is_none());
}

#[test]
fn a_fragmentless_link_cannot_take_status_from_an_overview() {
    let doc = "# P\n\nSee [gate](adr/0003-gate.md).\n";
    let tree = worktree(doc);
    put(
        tree.path(),
        "docs/adr/0003-gate.md",
        "# Overview\n\nStatus: Accepted\n\n## ADR 0003: Gate\n\nStatus: Superseded\n",
    );
    assert!(resolved(tree.path(), doc, &[]).is_none());
}

#[test]
fn discovery_and_verification_share_the_resolution_byte_envelope() {
    let doc = "# P\n\nUse ADR 0009.\n";
    let tree = worktree(doc);
    let paths = [RECORDS, "docs/adr/a.md", "docs/adr/b.md", "docs/adr/c.md"];
    // Each input is below the per-file limit. Together they leave no room to verify
    // within the resolution envelope, including the proposal discovery read.
    let filler = format!("{}\n", "x".repeat(2_047)).repeat(120);
    put(
        tree.path(),
        RECORDS,
        &format!("## ADR 0009: Gate\n\nStatus: Accepted\n\n{filler}"),
    );
    for path in &paths[1..] {
        put(tree.path(), path, &filler);
    }
    assert!(resolved(tree.path(), doc, &[("ADR 0009", &paths[..3])]).is_some());
    assert!(resolved(tree.path(), doc, &[("ADR 0009", &paths)]).is_none());
}

#[test]
fn duplicate_headings_and_inner_body_scans_refuse_without_partial_results() {
    let doc = "# P\n\nUse ADR 0009.\n";
    let tree = worktree(doc);
    let duplicates = "## ADR 0009: Gate\n\nStatus: Accepted\n\n".repeat(3_000);
    put(tree.path(), RECORDS, &duplicates);
    assert!(resolved(tree.path(), doc, &[("ADR 0009", &[RECORDS])]).is_none());

    let stopped = AtomicBool::new(false);
    let parsed = Parsed::new(RECORDS_TEXT, &budget(&stopped)).unwrap();
    let small = ScanBudget::new(
        StopToken::new(&stopped, None),
        ScanLimits {
            matches: 2,
            bytes: 1_024,
        },
    );
    assert!(
        row_of(
            &parsed,
            RECORDS,
            Label::Decision("ADR 0009".into()),
            2,
            &small
        )
        .is_none()
    );
}

#[test]
fn module_source_has_no_evaluation_repository_literals() {
    let source = include_str!("../proposals.rs");
    for word in [
        "munarium",
        "MUNARIUM",
        "askthefiles",
        "ServiceWire",
        "ClearView",
        "COMPAT",
    ] {
        assert!(!source.contains(word), "{word}");
    }
}
