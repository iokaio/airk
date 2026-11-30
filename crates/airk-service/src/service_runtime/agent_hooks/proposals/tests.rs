// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::hook::line_sha256;

const COMMIT: &str = "1234567890abcdef1234567890abcdef12345678";
const DOC: &str = "docs/proposal.md";
const RECORDS: &str = "docs/adr/decisions.md";
const SOURCE: &str = "src/gate.rs";

const PROPOSAL: &str = "# Proposal\n\nThis builds on ADR 0007, ADR 0009 and Decision A3.\n";

// A superseded decision, an accepted one with an exception and an invariant, and a proposed one.
const RECORDS_TEXT: &str = "# Decisions\n\n## ADR 0007: Old gate\n\nStatus: Superseded by ADR 0009\n\nThe gate must run on every build, see `old_gate_runner`.\n\n## ADR 0009: Gate policy\n\nStatus: Accepted\n\nThe runner never escalates unless `allow_escalation` is set.\n\nException: nightly builds may skip it.\n\n## Decision A3: Retries\n\nStatus: Proposed\n\nRetries must be bounded by `retry_cap`.\n";
const SOURCE_TEXT: &str = "// gate\n\npub fn allow_escalation() {}\n";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(doc: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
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

fn resolved(
    root: &Path,
    doc: &str,
    candidates: &[(&str, &[&str])],
    defs: &[(&str, &str, u32)],
) -> Option<Resolved> {
    let (observed, cancel) = ([whole(doc)], AtomicBool::new(false));
    let cited = cited(root, &observed, &cancel)?;
    let candidates: Vec<(String, Vec<String>)> = candidates
        .iter()
        .map(|(id, paths)| {
            (
                (*id).to_owned(),
                paths.iter().map(|p| (*p).to_owned()).collect(),
            )
        })
        .collect();
    let defs: Vec<Def> = defs
        .iter()
        .map(|(ident, path, line)| Def {
            ident: (*ident).into(),
            path: (*path).into(),
            line: *line,
        })
        .collect();
    resolve(
        &Request {
            root,
            wiki: false,
            prefix: true,
            returned: &observed,
            cited: &cited,
            candidates: &candidates,
            defs: &defs,
        },
        &cancel,
    )
}

const ALL: [(&str, &[&str]); 3] = [
    ("ADR 0007", &[RECORDS]),
    ("ADR 0009", &[RECORDS]),
    ("Decision A3", &[RECORDS]),
];

#[test]
fn cites_status_exception_and_implementation_without_summarizing() {
    let tree = worktree(PROPOSAL);
    let got = resolved(
        tree.path(),
        PROPOSAL,
        &ALL,
        &[("allow_escalation", SOURCE, 3)],
    )
    .unwrap();
    let t = &got.text;
    let l = |needle| line(RECORDS_TEXT, needle);
    let p = |n: u32| format!("`{RECORDS}:{n}`");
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
        t.contains(&format!("accepted exception at {}", p(l("Exception:")))),
        "{t}"
    );
    assert!(
        t.contains(&format!(
            "invariant {} names `allow_escalation`; implementation `{SOURCE}:3`",
            p(l("never escalates"))
        )),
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
    assert!(
        got.identifiers == ["allow_escalation"],
        "{:?}",
        got.identifiers
    );
}

#[test]
fn an_unfound_implementation_is_stated_and_a_proposed_exception_is_labelled() {
    let records = "# D\n\n## ADR 0009: Policy\n\nStatus: Accepted\n\nIt must never call `forbidden_call`.\n\nA proposed exception covers imports.\n";
    let tree = worktree(PROPOSAL);
    put(tree.path(), RECORDS, records);
    let got = resolved(tree.path(), PROPOSAL, &ALL, &[]).unwrap();
    assert!(
        got.text
            .contains("names `forbidden_call`; no implementation found"),
        "{}",
        got.text
    );
    assert!(got.text.contains(&format!(
        "proposed exception at `{RECORDS}:{}`",
        line(records, "proposed exception")
    )));
    assert!(
        got.text.contains("Not resolved: ADR 0007, Decision A3."),
        "{}",
        got.text
    );
}

#[test]
fn a_definition_that_the_working_file_does_not_hold_is_not_cited() {
    let tree = worktree(PROPOSAL);
    let got = resolved(
        tree.path(),
        PROPOSAL,
        &ALL,
        &[("allow_escalation", SOURCE, 1)],
    )
    .unwrap();
    assert!(got.text.contains("no implementation found"), "{}", got.text);
    assert!(!got.text.contains(SOURCE), "{}", got.text);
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
    let got = resolved(tree.path(), doc, &[("ADR 0020", &[RECORDS])], &[]).unwrap();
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
fn the_public_control_delivers_nothing() {
    let tree = worktree(PROPOSAL);
    // A citation that no indexed file defines.
    let unknown = "# P\n\nThis rests on ADR 0042.\n";
    assert!(resolved(tree.path(), unknown, &[("ADR 0042", &[RECORDS])], &[]).is_none());
    // No citation at all.
    assert!(resolved(tree.path(), "# P\n\nNo decisions here.\n", &[], &[]).is_none());
    // A decision that carries no status marker.
    put(
        tree.path(),
        RECORDS,
        "# D\n\n## ADR 0042: Unmarked\n\nPlain text.\n",
    );
    assert!(resolved(tree.path(), unknown, &[("ADR 0042", &[RECORDS])], &[]).is_none());
}

#[test]
fn disabled_switch_or_missing_request_admits_nothing() {
    let returned = [whole(PROPOSAL)];
    let mut settings = AssistSettings::default();
    assert!(!admitted(&settings, true, &returned));
    settings.fact_proposal_decisions = true;
    assert!(admitted(&settings, true, &returned));
    assert!(!admitted(&settings, false, &returned));
    let code = Observation {
        path: "src/lib.rs".into(),
        ..whole(PROPOSAL)
    };
    assert!(!admitted(&settings, true, &[code]));
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let tree = worktree(PROPOSAL);
    let cancel = AtomicBool::new(false);
    let stale = Observation {
        line_sha256: vec![line_sha256("other")],
        first_line: Some(1),
        last_line: Some(1),
        ..whole(PROPOSAL)
    };
    assert!(cited(tree.path(), &[stale], &cancel).is_none());
    let outside = Observation {
        path: "../x.md".into(),
        ..whole(PROPOSAL)
    };
    assert!(cited(tree.path(), &[outside], &cancel).is_none());
    // The decision file is gone, so nothing resolves.
    std::fs::remove_file(tree.path().join(RECORDS)).unwrap();
    assert!(resolved(tree.path(), PROPOSAL, &ALL, &[]).is_none());
    // A halted resolution delivers nothing.
    let halted = AtomicBool::new(true);
    assert!(cited(tree.path(), &[whole(PROPOSAL)], &halted).is_none());
}

#[test]
fn over_bound_citations_documents_and_lookups_are_cut_or_deliver_nothing() {
    let many: String = (10..18).map(|n| format!("ADR 00{n}, ")).collect();
    let doc = format!("# P\n\n{many}\n");
    let tree = worktree(&doc);
    let cancel = AtomicBool::new(false);
    let found = cited(tree.path(), &[whole(&doc)], &cancel).unwrap();
    assert_eq!((found.ids.len(), found.more), (MAX_DECISIONS, 2));

    let records: String = (1..=6)
        .map(|n| format!("## ADR 000{n}: T\n\nStatus: Accepted\n\nIt must call `call_one_{n}` and `call_two_{n}`.\n\n"))
        .collect();
    let doc = "# P\n\nADR 0001, ADR 0002, ADR 0003, ADR 0004, ADR 0005, ADR 0006.\n";
    let tree = worktree(doc);
    put(tree.path(), RECORDS, &records);
    let ids = [
        "ADR 0001", "ADR 0002", "ADR 0003", "ADR 0004", "ADR 0005", "ADR 0006",
    ];
    let candidates: Vec<(&str, &[&str])> = ids.iter().map(|id| (*id, &[RECORDS][..])).collect();
    let got = resolved(tree.path(), doc, &candidates, &[]).unwrap();
    assert_eq!(got.identifiers.len(), MAX_LOOKUPS, "{:?}", got.identifiers);

    let huge = format!("{PROPOSAL}{}", "x".repeat(MAX_DOC_BYTES as usize));
    let tree = worktree(&huge);
    assert!(resolved(tree.path(), &huge, &ALL, &[]).is_none());
}

#[test]
fn credential_looking_text_never_appears() {
    let canary = "sk-live-CANARY0123456789";
    let records = format!(
        "# D\n\n## ADR 0009: Policy\n\nStatus: Accepted\n\nIt must never print {canary} or call `api_key_value` or `{canary}`.\n\nException: {canary}.\n"
    );
    let tree = worktree(PROPOSAL);
    put(tree.path(), RECORDS, &records);
    if let Some(got) = resolved(tree.path(), PROPOSAL, &ALL, &[("api_key_value", SOURCE, 3)]) {
        let text = &got.text;
        assert!(
            !text.contains("CANARY") && !text.contains("sk-") && !text.contains("api_key"),
            "{text}"
        );
        assert!(got.identifiers.is_empty());
    }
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
            "[a](../adr/0001-x.md#top) [b](https://e.test/adr/1.md) [c](notes.md) [d](../../../out/adr.md)",
            "docs/design"
        ),
        ["docs/adr/0001-x.md"]
    );
    assert!(
        identifier("allow_escalation") && identifier("Store::push_item") && identifier("RetryCap")
    );
    assert!(
        !identifier("retry")
            && !identifier("api_key_value")
            && !identifier("a/b_c")
            && !identifier("x_")
    );
    assert_eq!(
        superseded_by("Status: Superseded by ADR 0031."),
        Some("ADR 0031".into())
    );
    assert_eq!(superseded_by("Superseded"), None);
}

#[test]
fn indexed_results_keep_markdown_and_the_first_non_test_definition() {
    let docs = json!({ "results": [
        { "path": "docs/a.md" }, { "path": "src/a.rs" }, { "path": "docs/a.md" }, { "path": "../b.md" },
        { "path": "d/c.markdown" }, { "path": "d/e.md" }, { "path": "d/f.md" }, { "path": "d/g.md" }
    ] });
    assert_eq!(
        indexed_markdown(&docs),
        ["docs/a.md", "d/c.markdown", "d/e.md", "d/f.md"]
    );
    let defs = json!({ "results": [
        { "path": "tests/t.rs", "line": 4, "kind": "definition", "role": "test" },
        { "path": "src/uses.rs", "line": 5, "kind": "uses", "role": "source" },
        { "path": "src/gate.rs", "line": 3, "kind": "definition", "role": "source" }
    ] });
    assert_eq!(
        indexed_definition(&defs),
        Some(("src/gate.rs".to_owned(), 3))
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
