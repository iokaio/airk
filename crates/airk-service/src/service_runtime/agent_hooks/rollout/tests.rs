// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::hook::line_sha256;
use std::sync::atomic::AtomicBool;

const DOC: &str = "docs/upgrading-to-v4.md";
const WORDING: Wording = Wording { full: false, prefix: true, wiki: false, max_bytes: 4096 };

// A synthetic guide in the shape of a real one, with its own product name.
const GUIDE: &str = "# Upgrading Lanternfish to 4.0\n\
\n\
## Rollout\n\
\n\
You can upgrade in any order. There is no flag day.\n\
\n\
| Server \\ Client | 3.x client | 4.0 client |\n\
|---|---|---|\n\
| 3.x server | supported | supported |\n\
| 4.0 server | supported | supported |\n\
\n\
A strict serializer on a 3.x client may fail to read the 4.0 status map.\n\
\n\
```text\n\
Upgrade the servers first.\n\
```\n\
\n\
<!-- Upgrade the clients first. -->\n\
\n\
Do not replace a 4.0 server with a 3.x server on the same endpoint while clients are connected.\n\
Replacing a 4.0 server with a 3.x server on the same endpoint while clients are connected drops sessions.\n";

fn budget() -> ScanBudget<'static> {
    static CANCEL: AtomicBool = AtomicBool::new(false);
    ScanBudget::new(StopToken::new(&CANCEL, None), SCAN)
}

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn observed(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: text.lines().skip(first as usize - 1).take((last - first + 1) as usize).map(line_sha256).collect(),
    }
}

fn whole(path: &str, text: &str) -> Observation {
    observed(path, text, 1, text.lines().count() as u32)
}

fn versions() -> [String; 2] {
    ["4.0".to_owned(), "3.2.1".to_owned()]
}

fn run(root: &Path, versions: &[String; 2], returned: &[Observation], wording: Wording) -> Option<String> {
    let request = Request { versions, returned, wording };
    prepare(root, &request, &budget()).map(|fact| fact.text().to_owned())
}

fn tree(text: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), DOC, text);
    root
}

#[test]
fn a_guide_reports_order_pairings_caveats_and_failures() {
    let root = tree(GUIDE);
    let got = run(root.path(), &versions(), &[whole(DOC, GUIDE)], WORDING).unwrap();
    assert_eq!(
        got,
        "Rollout compatibility (AIRK, read from the working folder) for 4.0 and 3.2.1, from the document only:\n\
- order: the document says no rollout order is required at `docs/upgrading-to-v4.md:5`.\n\
- version pairings: a table at `docs/upgrading-to-v4.md:7-10` with 2 version rows and 2 version columns.\n\
- rollback or replacement caveat naming both versions: `docs/upgrading-to-v4.md:21`.\n\
- failure condition naming both versions: `docs/upgrading-to-v4.md:12`.\n\
These are the document's statements; the code paths they describe are not verified."
    );
    // No prose is quoted.
    for hidden in ["Lanternfish", "serializer", "endpoint", "flag day", "supported"] {
        assert!(!got.contains(hidden), "{hidden}: {got}");
    }
}

#[test]
fn fenced_and_commented_order_lines_are_not_statements() {
    let lines = statement_lines(GUIDE).unwrap();
    let text: Vec<&str> = lines.iter().map(|(_, l)| l.as_str()).collect();
    assert!(!text.iter().any(|l| l.contains("servers first")), "{text:?}");
    assert!(!text.iter().any(|l| l.contains("clients first")), "{text:?}");
    // A shorter or different fence does not close an outer fence.
    let nested = "````md\n```\nUpgrade the hosts first.\n````\nok\n";
    let lines = statement_lines(nested).unwrap();
    assert_eq!(lines.iter().map(|(n, l)| (*n, l.as_str())).collect::<Vec<_>>(), [(5, "ok")]);
    let spanning = "a <!-- open\nUpgrade the hosts first.\n--> b\n";
    let lines: Vec<String> = statement_lines(spanning).unwrap().into_iter().map(|(_, l)| l).collect();
    assert_eq!(lines, ["a ", "", " b"]);
}

#[test]
fn a_guide_without_an_order_statement_stays_silent() {
    let text = GUIDE.replace("You can upgrade in any order. There is no flag day.", "Read the release notes.");
    let root = tree(&text);
    assert!(run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).is_none());
}

#[test]
fn conflicting_order_statements_refuse() {
    let text = GUIDE.replace("There is no flag day.", "Upgrade the servers first.");
    let root = tree(&text);
    assert!(run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).is_none());
}

#[test]
fn a_required_order_is_reported_as_required() {
    let text = GUIDE.replace("You can upgrade in any order. There is no flag day.", "Upgrade the servers first.");
    let root = tree(&text);
    let got = run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).unwrap();
    assert!(got.contains("the document requires a rollout order at `docs/upgrading-to-v4.md:5`."), "{got}");
}

#[test]
fn other_versions_refuse() {
    let root = tree(GUIDE);
    for wanted in [["5.0".to_owned(), "3.2.1".to_owned()], ["4.0".to_owned(), "4.1".to_owned()]] {
        assert!(run(root.path(), &wanted, &[whole(DOC, GUIDE)], WORDING).is_none(), "{wanted:?}");
    }
}

#[test]
fn only_returned_lines_count() {
    let root = tree(GUIDE);
    // The order statement is outside the returned range.
    assert!(run(root.path(), &versions(), &[observed(DOC, GUIDE, 7, 21)], WORDING).is_none());
    // Without the table rows, no table is cited.
    let got = run(root.path(), &versions(), &[observed(DOC, GUIDE, 1, 8)], WORDING);
    assert!(got.is_none_or(|g| !g.contains("version pairings")));
}

#[test]
fn a_stale_read_refuses() {
    let root = tree(GUIDE);
    let returned = whole(DOC, GUIDE);
    put(root.path(), DOC, &GUIDE.replace("any order", "a careful order"));
    assert!(run(root.path(), &versions(), &[returned], WORDING).is_none());
}

#[test]
fn too_many_cited_lines_refuse() {
    let extra = "Upgrade in any order.\n".repeat(MAX_CITED);
    let text = format!("{GUIDE}{extra}");
    let root = tree(&text);
    assert!(run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).is_none());
}

#[test]
fn a_code_read_is_not_a_guide() {
    let root = tree(GUIDE);
    put(root.path(), "src/Host.cs", GUIDE);
    assert!(run(root.path(), &versions(), &[whole("src/Host.cs", GUIDE)], WORDING).is_none());
}

#[test]
fn a_cancelled_scan_refuses() {
    static CANCELLED: AtomicBool = AtomicBool::new(true);
    let root = tree(GUIDE);
    let request = Request { versions: &versions(), returned: &[whole(DOC, GUIDE)], wording: WORDING };
    let budget = ScanBudget::new(StopToken::new(&CANCELLED, None), SCAN);
    assert!(prepare(root.path(), &request, &budget).is_none());
}

#[test]
fn version_majors_are_read_from_dotted_versions_only() {
    assert_eq!(majors("| 6.x client | 7.0 host | v6.0.1 |"), BTreeSet::from([6, 7]));
    assert_eq!(majors("net8.0 and 1.5x faster, port 8080, ISO 9001"), BTreeSet::new());
    assert_eq!(majors("(7.0.0) and 6.0"), BTreeSet::from([6, 7]));
}

#[test]
fn negated_caveats_and_failures_are_not_cited() {
    let text = GUIDE.replace(
        "A strict serializer on a 3.x client may fail to read the 4.0 status map.",
        "A 3.x client will not fail against a 4.0 server.",
    );
    let root = tree(&text);
    let got = run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).unwrap();
    assert!(!got.contains("failure condition"), "{got}");
}

#[test]
fn the_switch_and_a_markdown_read_gate_the_check() {
    let mut settings = AssistSettings::default();
    let returned = [whole(DOC, GUIDE)];
    assert!(!admitted(&settings, true, &returned));
    settings.fact_rollout_compatibility = true;
    assert!(admitted(&settings, true, &returned));
    assert!(!admitted(&settings, false, &returned));
    assert!(!admitted(&settings, true, &[whole("src/Host.cs", GUIDE)]));
}

#[test]
fn the_module_names_no_evaluation_repository() {
    let source = include_str!("../rollout.rs");
    let tests = include_str!("tests.rs");
    let name = ["Service", "Wire"].concat();
    assert!(!source.contains(&name) && !tests.contains(&name));
}

#[test]
fn hidden_markup_and_uncertain_front_matter_refuse() {
    for text in [
        GUIDE.replace("There is no flag day.", "<span aria-hidden=\"true\">Upgrade the servers first.</span>"),
        GUIDE.replace("There is no flag day.", "<div hidden>Upgrade the servers first.</div>"),
        format!("---\ntitle: guide\n{GUIDE}"),
    ] {
        let root = tree(&text);
        assert!(run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).is_none(), "{text}");
    }
    // Closed front matter is skipped, not refused.
    let text = format!("---\ntitle: guide\n---\n{GUIDE}");
    let root = tree(&text);
    let got = run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).unwrap();
    assert!(got.contains("required at `docs/upgrading-to-v4.md:8`."), "{got}");
}
