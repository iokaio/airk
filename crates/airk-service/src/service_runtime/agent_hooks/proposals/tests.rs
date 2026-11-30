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
const RECORDS_TEXT: &str = "# Decisions\n\n## ADR 0007: Old gate\n\nStatus: Superseded by ADR 0009\n\nThe gate must run on every build, see `old_gate_runner`.\n\n## ADR 0009: Gate policy\n\nStatus: Accepted\n\nThe runner never escalates unless `allow_escalation` is set.\n\nException: nightly builds may skip it.\n\n## Decision A3: Retries\n\nStatus: Proposed\n\nRetries must be bounded by `retry_cap`.\n";
const SOURCE_TEXT: &str = "// gate\n\npub fn allow_escalation() {}\n";

struct Got {
    identifiers: Vec<String>,
    text: String,
}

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

fn budget(stop: &AtomicBool) -> ScanBudget<'_> {
    ScanBudget::new(
        StopToken::new(stop, None),
        ScanLimits { matches: SCAN_MATCHES, bytes: SCAN_BYTES },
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
    lookups: &[(&str, Lookup)],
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
            .map(|(id, paths)| ((*id).to_owned(), paths.iter().map(|p| (*p).to_owned()).collect()))
            .collect(),
    };
    let lookups: Vec<(String, Lookup)> = lookups.iter().map(|(n, l)| ((*n).to_owned(), l.clone())).collect();
    let got = resolve(&shared, &lookups, &budget)?;
    Some(Got { identifiers: got.identifiers, text: got.fact.into_text() })
}

fn resolved(
    root: &Path,
    doc: &str,
    candidates: &[(&str, &[&str])],
    lookups: &[(&str, Lookup)],
) -> Option<Got> {
    resolved_with(root, doc, candidates, lookups, &AtomicBool::new(false))
}

fn found(path: &str, line: u32) -> Lookup {
    Lookup::Found { path: path.into(), line }
}

const ALL: [(&str, &[&str]); 3] = [("ADR 0007", &[RECORDS]), ("ADR 0009", &[RECORDS]), ("Decision A3", &[RECORDS])];

#[test]
fn cites_status_exception_and_implementation_without_summarizing() {
    let tree = worktree(PROPOSAL);
    let got = resolved(tree.path(), PROPOSAL, &ALL, &[("allow_escalation", found(SOURCE, 3))]).unwrap();
    let t = &got.text;
    let l = |needle| line(RECORDS_TEXT, needle);
    let p = |n: u32| format!("`{RECORDS}:{n}`");
    assert!(
        t.starts_with("Decisions cited by the proposal (AIRK, read from the working folder): 3 resolved."),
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
        t.contains(&format!("- ADR 0009 {}: accepted (marker {})", p(l("## ADR 0009")), p(l("Status: Accepted")))),
        "{t}"
    );
    assert!(t.contains(&format!("accepted exception at {}", p(l("Exception:")))), "{t}");
    assert!(
        t.contains(&format!(
            "invariant {} names `allow_escalation`; implementation `{SOURCE}:3`",
            p(l("never escalates"))
        )),
        "{t}"
    );
    assert!(t.contains(&format!("- Decision A3 {}: proposed", p(l("## Decision A3")))), "{t}");
    assert!(!t.contains("old_gate_runner") && !t.contains("retry_cap"), "{t}");
    assert!(!t.contains("nightly") && !t.contains("escalates"), "{t}");
    assert!(got.identifiers == ["allow_escalation"], "{:?}", got.identifiers);
}

#[test]
fn an_unfound_implementation_is_stated_and_a_proposed_exception_is_labelled() {
    let records = "# D\n\n## ADR 0009: Policy\n\nStatus: Accepted\n\nIt must never call `forbidden_call`.\n\nA proposed exception covers imports.\n";
    let tree = worktree(PROPOSAL);
    put(tree.path(), RECORDS, records);
    let got = resolved(tree.path(), PROPOSAL, &ALL, &[("forbidden_call", Lookup::NoImplementation)]).unwrap();
    assert!(got.text.contains("names `forbidden_call`; no implementation found"), "{}", got.text);
    assert!(got
        .text
        .contains(&format!("proposed exception at `{RECORDS}:{}`", line(records, "proposed exception"))));
    assert!(got.text.contains("Not resolved: ADR 0007, Decision A3."), "{}", got.text);
    // Without a verified lookup the invariant is left out, not reported as unimplemented.
    let silent = resolved(tree.path(), PROPOSAL, &ALL, &[]).unwrap();
    assert!(!silent.text.contains("forbidden_call"), "{}", silent.text);
}

#[test]
fn a_definition_that_is_a_comment_or_missing_is_not_cited() {
    let tree = worktree(PROPOSAL);
    for line in [1, 2, 99] {
        let got = resolved(tree.path(), PROPOSAL, &ALL, &[("allow_escalation", found(SOURCE, line))]).unwrap();
        assert!(!got.text.contains(SOURCE) && !got.text.contains("names `allow_escalation`"), "{}", got.text);
    }
    put(tree.path(), SOURCE, "// pub fn allow_escalation() {}\n");
    let got = resolved(tree.path(), PROPOSAL, &ALL, &[("allow_escalation", found(SOURCE, 1))]).unwrap();
    assert!(!got.text.contains(SOURCE), "{}", got.text);
    // A file that cannot be read refuses instead of being skipped.
    std::fs::remove_file(tree.path().join(SOURCE)).unwrap();
    assert!(resolved(tree.path(), PROPOSAL, &ALL, &[("allow_escalation", found(SOURCE, 3))]).is_some());
    std::fs::create_dir_all(tree.path().join(SOURCE)).unwrap();
    assert!(resolved(tree.path(), PROPOSAL, &ALL, &[("allow_escalation", found(SOURCE, 3))]).is_none());
}

#[test]
fn qualified_invariant_names_are_not_looked_up() {
    let records = "# D\n\n## ADR 0009: Policy\n\nStatus: Accepted\n\nIt must never call `active::apply_rule`.\n";
    let tree = worktree(PROPOSAL);
    put(tree.path(), RECORDS, records);
    let got = resolved(tree.path(), PROPOSAL, &ALL, &[]).unwrap();
    assert!(got.identifiers.is_empty() && !got.text.contains("apply_rule"), "{}", got.text);
}

#[test]
fn open_questions_and_linked_decision_files_are_labelled() {
    let doc = "# P\n\nSee [the record](adr/0003-gate.md) and ADR 0020.\n";
    let tree = worktree(doc);
    put(tree.path(), "docs/adr/0003-gate.md", "# Gate\n\nStatus: Deprecated\n");
    put(tree.path(), RECORDS, "# D\n\n## Open questions\n\n### ADR 0020: Window\n\nStatus: Accepted\n");
    let got = resolved(tree.path(), doc, &[("ADR 0020", &[RECORDS])], &[]).unwrap();
    assert!(got.text.contains("- ADR 0020"), "{}", got.text);
    assert!(got.text.contains("inside open questions"), "{}", got.text);
    assert!(
        got.text.contains("- docs/adr/0003-gate.md `docs/adr/0003-gate.md:1`: deprecated"),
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
    let got = resolved(tree.path(), doc, &[("ADR 0009", &[RECORDS]), ("ADR 0010", &[RECORDS])], &[]).unwrap();
    assert!(got.text.contains(&format!("- ADR 0009 `{RECORDS}:3`: no status marker")), "{}", got.text);
    assert!(got.text.contains(&format!("- ADR 0010 `{RECORDS}:5`: accepted")), "{}", got.text);
}

#[test]
fn competing_marked_definitions_are_unresolved() {
    let other = "docs/adr/other.md";
    let tree = worktree(PROPOSAL);
    put(tree.path(), other, "# O\n\n## ADR 0009: Gate again\n\nStatus: Proposed\n");
    let candidates: [(&str, &[&str]); 3] =
        [("ADR 0007", &[RECORDS]), ("ADR 0009", &[RECORDS, other]), ("Decision A3", &[RECORDS])];
    let got = resolved(tree.path(), PROPOSAL, &candidates, &[]).unwrap();
    assert!(got.text.contains("Not resolved: ADR 0009."), "{}", got.text);
    assert!(!got.text.contains("- ADR 0009"), "{}", got.text);
}

#[test]
fn a_denied_or_hedged_exception_is_not_reported_as_accepted() {
    let records = "# D\n\n## ADR 0009: Policy\n\nStatus: Accepted\n\nException: the nightly skip was denied.\n\nNo exception covers imports.\n\nException for tools without review.\n";
    let tree = worktree(PROPOSAL);
    put(tree.path(), RECORDS, records);
    let got = resolved(tree.path(), PROPOSAL, &ALL, &[]).unwrap();
    assert!(!got.text.contains("exception at"), "{}", got.text);
}

#[test]
fn an_invariant_in_a_nested_open_question_does_not_govern() {
    let records = "# D\n\n## ADR 0009: Policy\n\nStatus: Accepted\n\nIt must never call `settled_call`.\n\n### Open questions\n\nIt must never call `unsettled_call`.\n";
    let tree = worktree(PROPOSAL);
    put(tree.path(), RECORDS, records);
    let got = resolved(tree.path(), PROPOSAL, &ALL, &[]).unwrap();
    assert!(got.identifiers == ["settled_call"], "{:?}", got.identifiers);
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
    let got = resolved(tree.path(), doc, &[], &[]).unwrap();
    assert!(
        got.text.contains("- docs/adr/0003-gate.md `docs/adr/0003-gate.md:7`: deprecated"),
        "{}",
        got.text
    );
    assert!(got.text.contains("Not resolved: docs/adr/0003-gate.md."), "{}", got.text);
}

#[test]
fn source_paths_with_credential_markers_never_appear() {
    let leak = "docs/adr/ghp_abcdefghijklmnopqrstuvwxyz0123456789.md";
    let doc = "# P\n\nSee [a](adr/ghp_abcdefghijklmnopqrstuvwxyz0123456789.md) and ADR 0009.\n";
    let tree = worktree(doc);
    put(tree.path(), leak, "# Gate\n\nStatus: Accepted\n");
    let got = resolved(tree.path(), doc, &[("ADR 0009", &[RECORDS])], &[]).unwrap();
    assert!(!got.text.contains("ghp_"), "{}", got.text);
    assert!(got.text.contains("- ADR 0009"), "{}", got.text);
}

#[test]
fn the_public_control_delivers_nothing() {
    let tree = worktree(PROPOSAL);
    let unknown = "# P\n\nThis rests on ADR 0042.\n";
    assert!(resolved(tree.path(), unknown, &[("ADR 0042", &[RECORDS])], &[]).is_none());
    assert!(resolved(tree.path(), "# P\n\nNo decisions here.\n", &[], &[]).is_none());
    put(tree.path(), RECORDS, "# D\n\n## ADR 0042: Unmarked\n\nPlain text.\n");
    assert!(resolved(tree.path(), unknown, &[("ADR 0042", &[RECORDS])], &[]).is_none());
}

#[test]
fn disabled_switch_or_missing_prose_admits_nothing() {
    let returned = [whole(PROPOSAL)];
    let mut settings = AssistSettings::default();
    assert!(!admitted(&settings, &returned));
    settings.fact_proposal_decisions = true;
    assert!(admitted(&settings, &returned));
    let code = Observation { path: "src/lib.rs".into(), ..whole(PROPOSAL) };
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
    let outside = Observation { path: "../x.md".into(), ..whole(PROPOSAL) };
    assert!(extracted(tree.path(), &[outside]).is_none());
    // A citation on a line the agent never read is not a citation.
    let doc = "# P\n\nThis rests on ADR 0009.\n\n## Appendix\n\nOld: ADR 0007.\n";
    let tree = worktree(doc);
    let opening = Observation {
        last_line: Some(3),
        line_sha256: doc.lines().take(3).map(line_sha256).collect(),
        ..whole(doc)
    };
    assert_eq!(extracted(tree.path(), &[opening]).unwrap().ids, ["ADR 0009"]);
    // The decision file is gone, so nothing resolves.
    std::fs::remove_file(tree.path().join(RECORDS)).unwrap();
    assert!(resolved(tree.path(), PROPOSAL, &ALL, &[]).is_none());
    // A halted resolution delivers nothing.
    let halted = AtomicBool::new(true);
    assert!(resolved_with(tree.path(), PROPOSAL, &ALL, &[], &halted).is_none());
}

#[test]
fn a_proposal_that_changes_after_extraction_delivers_nothing() {
    let tree = worktree(PROPOSAL);
    let stop = AtomicBool::new(false);
    let observed = vec![whole(PROPOSAL)];
    let budget = budget(&stop);
    let cited = cited(tree.path(), &observed, &budget).unwrap();
    put(tree.path(), DOC, "# Proposal\n\nThis builds on ADR 0009 and Decision A3.\n");
    let shared = Shared {
        root: tree.path().to_owned(),
        style: CitationStyle::Code,
        prefix: true,
        limit: 8192,
        returned: observed,
        cited,
        candidates: Vec::new(),
    };
    assert!(resolve(&shared, &[], &budget).is_none());
}

#[test]
fn over_bound_citations_documents_and_lookups_are_cut_or_deliver_nothing() {
    let many: String = (10..18).map(|n| format!("ADR 00{n}, ")).collect();
    let doc = format!("# P\n\n{many}\n");
    let tree = worktree(&doc);
    let cut = extracted(tree.path(), &[whole(&doc)]).unwrap();
    assert_eq!((cut.ids.len(), cut.more), (MAX_DECISIONS, true));

    let records: String = (1..=6)
        .map(|n| format!("## ADR 000{n}: T\n\nStatus: Accepted\n\nIt must call `call_one_{n}` and `call_two_{n}`.\n\n"))
        .collect();
    let doc = "# P\n\nADR 0001, ADR 0002, ADR 0003, ADR 0004, ADR 0005, ADR 0006.\n";
    let tree = worktree(doc);
    put(tree.path(), RECORDS, &records);
    let ids = ["ADR 0001", "ADR 0002", "ADR 0003", "ADR 0004", "ADR 0005", "ADR 0006"];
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
    if let Some(got) = resolved(tree.path(), PROPOSAL, &ALL, &[("api_key_value", found(SOURCE, 3))]) {
        let text = &got.text;
        assert!(!text.contains("CANARY") && !text.contains("sk-") && !text.contains("api_key"), "{text}");
        assert!(got.identifiers.is_empty());
    }
}

#[test]
fn identifiers_and_links_are_syntactic_and_bounded() {
    assert_eq!(
        cites("See ADR-0028, adr 0028, Decision a14, decision 10, ADRs 0020, adrian 12, Decision 12345"),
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
    assert!(identifier("allow_escalation") && identifier("Store::push_item") && identifier("RetryCap"));
    assert!(!identifier("retry") && !identifier("api_key_value") && !identifier("a/b_c") && !identifier("x_"));
    assert_eq!(superseded_by("Status: Superseded by ADR 0031."), Some("ADR 0031".into()));
    assert_eq!(superseded_by("Superseded"), None);
    assert_eq!(slug("Second Choice: Why?"), "second-choice-why");
}

#[test]
fn only_real_definition_lines_count() {
    assert!(defines("pub fn apply_rule(x: u8) {", "apply_rule"));
    assert!(defines("    pub(crate) async fn apply_rule<T>() {", "apply_rule"));
    assert!(!defines("const fn apply_rule() {}", "apply_rule"));
    assert!(defines("pub struct Rule;", "Rule"));
    assert!(!defines("// pub fn apply_rule() {}", "apply_rule"));
    assert!(!defines("    apply_rule(1);", "apply_rule"));
    assert!(!defines("pub fn apply_rules() {}", "apply_rule"));
    assert!(!defines("/// fn apply_rule is documented", "apply_rule"));
}

#[test]
fn indexed_results_keep_markdown_and_only_a_unique_non_test_definition() {
    let docs = json!({ "results": [
        { "path": "docs/a.md" }, { "path": "src/a.rs" }, { "path": "docs/a.md" }, { "path": "../b.md" },
        { "path": "d/c.markdown" }, { "path": "d/e.md" }, { "path": "d/f.md" }, { "path": "d/g.md" }
    ] });
    assert_eq!(indexed_markdown(&docs), ["docs/a.md", "d/c.markdown", "d/e.md", "d/f.md"]);
    let one = json!({ "results": [
        { "path": "tests/t.rs", "line": 4, "kind": "definition", "role": "test" },
        { "path": "src/uses.rs", "line": 5, "kind": "uses", "role": "source" },
        { "path": "src/gate.rs", "line": 3, "kind": "definition", "role": "source" }
    ] });
    assert_eq!(lookup_of(&one), Some(found("src/gate.rs", 3)));
    let two = json!({ "results": [
        { "path": "src/a.rs", "line": 3, "kind": "definition", "role": "source" },
        { "path": "src/b.rs", "line": 9, "kind": "definition", "role": "source" }
    ] });
    assert_eq!(lookup_of(&two), None);
    let page = json!({ "results": [
        { "path": "src/a.rs", "line": 1, "kind": "uses" }, { "path": "src/b.rs", "line": 1, "kind": "uses" },
        { "path": "src/c.rs", "line": 1, "kind": "uses" }, { "path": "src/d.rs", "line": 1, "kind": "uses" }
    ] });
    assert_eq!(lookup_of(&page), None);
    assert_eq!(lookup_of(&json!({ "results": [] })), Some(Lookup::NoImplementation));
    assert_eq!(lookup_of(&json!({})), None);
}

#[test]
fn module_source_has_no_evaluation_repository_literals() {
    let source = include_str!("../proposals.rs");
    for word in ["munarium", "MUNARIUM", "askthefiles", "ServiceWire", "ClearView", "COMPAT"] {
        assert!(!source.contains(word), "{word}");
    }
}
