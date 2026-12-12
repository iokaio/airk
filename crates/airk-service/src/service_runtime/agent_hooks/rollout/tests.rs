// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::hook::line_sha256;
use std::sync::atomic::AtomicBool;

const DOC: &str = "docs/upgrading-to-v4.md";
const WORDING: Wording = Wording {
    full: false,
    prefix: true,
    wiki: false,
    max_bytes: 4096,
};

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
        line_sha256: text
            .lines()
            .skip(first as usize - 1)
            .take((last - first + 1) as usize)
            .map(line_sha256)
            .collect(),
    }
}

fn whole(path: &str, text: &str) -> Observation {
    observed(path, text, 1, text.lines().count() as u32)
}

fn versions() -> [String; 2] {
    ["4.0".to_owned(), "3.2.1".to_owned()]
}

fn run(
    root: &Path,
    versions: &[String; 2],
    returned: &[Observation],
    wording: Wording,
) -> Option<String> {
    let request = Request {
        versions,
        returned,
        wording,
    };
    prepare(root, &request, &budget()).map(|fact| fact.text().to_owned())
}

fn tree(text: &str) -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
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
- unclassified references naming both versions with rollback or replacement wording: `docs/upgrading-to-v4.md:21`.\n\
- unclassified references naming both versions with failure wording: `docs/upgrading-to-v4.md:12`.\n\
These are the document's statements; the code paths they describe are not verified."
    );
    // No prose is quoted.
    for hidden in [
        "Lanternfish",
        "serializer",
        "endpoint",
        "flag day",
        "supported",
    ] {
        assert!(!got.contains(hidden), "{hidden}: {got}");
    }
}

#[test]
fn fenced_and_commented_order_lines_are_not_statements() {
    let lines = statement_lines(GUIDE, &budget()).unwrap();
    let text: Vec<&str> = lines.iter().map(|(_, l)| l.as_str()).collect();
    assert!(
        !text.iter().any(|l| l.contains("servers first")),
        "{text:?}"
    );
    assert!(
        !text.iter().any(|l| l.contains("clients first")),
        "{text:?}"
    );
    // A shorter or different fence does not close an outer fence.
    let nested = "````md\n```\nUpgrade the hosts first.\n````\nok\n";
    let lines = statement_lines(nested, &budget()).unwrap();
    assert_eq!(
        lines
            .iter()
            .map(|(n, l)| (*n, l.as_str()))
            .collect::<Vec<_>>(),
        [(5, "ok")]
    );
    // A comment that splits a line's live parts means the line is not one statement: refuse.
    let spanning = "a <!-- open\nUpgrade the hosts first.\n--> b\n";
    assert!(statement_lines(spanning, &budget()).is_none());
    let inline = "Run in any order <!-- not --> today.\n";
    assert!(statement_lines(inline, &budget()).is_none());
    // Inline code stays in place as a blank and never ends the statement.
    let code = "Upgrade in `any` order; see `7.0`.\n";
    let lines = statement_lines(code, &budget()).unwrap();
    assert_eq!(lines, [(1, "Upgrade in   order; see  .".to_owned())]);
}

#[test]
fn a_guide_without_an_order_statement_stays_silent() {
    let text = GUIDE.replace(
        "You can upgrade in any order. There is no flag day.",
        "Read the release notes.",
    );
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
    let text = GUIDE.replace(
        "You can upgrade in any order. There is no flag day.",
        "Upgrade the servers first.",
    );
    let root = tree(&text);
    let got = run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).unwrap();
    assert!(
        got.contains("the document requires a rollout order at `docs/upgrading-to-v4.md:5`."),
        "{got}"
    );
}

#[test]
fn other_versions_refuse() {
    let root = tree(GUIDE);
    for wanted in [
        ["5.0".to_owned(), "3.2.1".to_owned()],
        ["4.0".to_owned(), "4.1".to_owned()],
    ] {
        assert!(
            run(root.path(), &wanted, &[whole(DOC, GUIDE)], WORDING).is_none(),
            "{wanted:?}"
        );
    }
}

#[test]
fn only_returned_lines_count() {
    let root = tree(GUIDE);
    // The order statement is outside the returned range.
    assert!(
        run(
            root.path(),
            &versions(),
            &[observed(DOC, GUIDE, 7, 21)],
            WORDING
        )
        .is_none()
    );
    // Review follow-up 8: without the table rows, the order still delivers and no table is cited.
    let got = run(
        root.path(),
        &versions(),
        &[observed(DOC, GUIDE, 1, 8)],
        WORDING,
    )
    .unwrap();
    assert!(
        got.contains("no rollout order is required at `docs/upgrading-to-v4.md:5`."),
        "{got}"
    );
    assert!(!got.contains("version pairings"), "{got}");
}

#[test]
fn a_stale_read_refuses() {
    let root = tree(GUIDE);
    let returned = whole(DOC, GUIDE);
    put(
        root.path(),
        DOC,
        &GUIDE.replace("any order", "a careful order"),
    );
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
    assert!(
        run(
            root.path(),
            &versions(),
            &[whole("src/Host.cs", GUIDE)],
            WORDING
        )
        .is_none()
    );
}

#[test]
fn a_cancelled_scan_refuses() {
    static CANCELLED: AtomicBool = AtomicBool::new(true);
    let root = tree(GUIDE);
    let request = Request {
        versions: &versions(),
        returned: &[whole(DOC, GUIDE)],
        wording: WORDING,
    };
    let budget = ScanBudget::new(StopToken::new(&CANCELLED, None), SCAN);
    assert!(prepare(root.path(), &request, &budget).is_none());
}

#[test]
fn versions_are_read_from_dotted_tokens_only() {
    let parts = |line: &str| {
        super::versions(line, &budget())
            .unwrap()
            .into_iter()
            .map(|v| v.join("."))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        parts("| 6.x client | 7.0 host | v6.0.1 |"),
        ["6.x", "7.0", "6.0.1"]
    );
    assert!(parts("net8.0 and 1.5x faster, port 8080, ISO 9001, 1.2.3.4.5").is_empty());
    assert_eq!(parts("(7.0.0) and 6.0."), ["7.0.0", "6.0"]);
}

#[test]
fn negated_caveats_and_failures_are_not_cited() {
    for line in [
        "A 3.x client will not fail against a 4.0 server.",
        "3.x clients can’t fail when talking to a 4.0 host.",
    ] {
        let text = GUIDE.replace(
            "A strict serializer on a 3.x client may fail to read the 4.0 status map.",
            line,
        );
        let root = tree(&text);
        let got = run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).unwrap();
        assert!(!got.contains("failure wording"), "{got}");
    }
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
        GUIDE.replace(
            "There is no flag day.",
            "<span aria-hidden=\"true\">Upgrade the servers first.</span>",
        ),
        GUIDE.replace(
            "There is no flag day.",
            "<div hidden>Upgrade the servers first.</div>",
        ),
        format!("---\ntitle: guide\n{GUIDE}"),
    ] {
        let root = tree(&text);
        assert!(
            run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).is_none(),
            "{text}"
        );
    }
    // Closed front matter is skipped, not refused.
    let text = format!("---\ntitle: guide\n---\n{GUIDE}");
    let root = tree(&text);
    let got = run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).unwrap();
    assert!(
        got.contains("required at `docs/upgrading-to-v4.md:8`."),
        "{got}"
    );
}

// Review blocker 1: a negated order statement refuses rather than reversing the advice.
#[test]
fn negated_order_statements_refuse() {
    for line in [
        "You cannot upgrade 3.x and 4.0 peers in any order.",
        "No need to upgrade the servers first.",
        "You can’t upgrade in whatever order you like.",
        "It is not true that the order does not matter.",
        "There is no flag day, but you cannot upgrade in any order.",
    ] {
        let text = GUIDE.replace("You can upgrade in any order. There is no flag day.", line);
        let root = tree(&text);
        assert!(
            run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).is_none(),
            "{line}"
        );
    }
}

// Confirmation blocker 1: each of A67's closed free-order phrases delivers "no order required",
// including the two that carry their own negation word.
#[test]
fn each_free_order_phrase_says_no_order_is_required() {
    for line in [
        "You can upgrade in any order.",
        "Upgrade hosts and clients in whatever order suits you.",
        "There is no flag day.",
        "Nothing has to move in lockstep.",
        "The order does not matter.",
    ] {
        let text = GUIDE.replace("You can upgrade in any order. There is no flag day.", line);
        let root = tree(&text);
        let got = run(root.path(), &versions(), &[whole(DOC, &text)], WORDING)
            .unwrap_or_else(|| panic!("{line}"));
        assert!(
            got.contains("no rollout order is required at `docs/upgrading-to-v4.md:5`."),
            "{line}: {got}"
        );
    }
}

// Review blocker 2: an order rule scoped to another release line or product version refuses.
#[test]
fn order_statements_for_other_versions_refuse() {
    for line in [
        "During the 3.9 to 4.9 pilot you could upgrade in any order.",
        "Moving from 2.x to 3.x can happen in any order.",
    ] {
        let text = GUIDE.replace("You can upgrade in any order. There is no flag day.", line);
        let root = tree(&text);
        assert!(
            run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).is_none(),
            "{line}"
        );
    }
    // A version sharing a requested major but not its numbers anywhere in the read refuses.
    let text = format!("{GUIDE}The archived 4.9 notes still apply.\n");
    let root = tree(&text);
    assert!(run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).is_none());
}

// Review blocker 3: only a verified pairing table counts.
#[test]
fn unverified_tables_are_not_pairings() {
    let root = tree(GUIDE);
    // The separator line was not returned.
    let split = [observed(DOC, GUIDE, 1, 7), observed(DOC, GUIDE, 9, 21)];
    let got = run(root.path(), &versions(), &split, WORDING).unwrap();
    assert!(!got.contains("version pairings"), "{got}");
    for (from, to) in [
        // A benchmark table names versions but no producer or consumer role.
        (
            "| Server \\ Client | 3.x client | 4.0 client |",
            "| Benchmark | 3.x | 4.0 |",
        ),
        // A separator of another width.
        ("|---|---|---|", "|---|---|"),
        // A separator that is not a separator row.
        ("|---|---|---|", "| --- | n/a | --- |"),
    ] {
        let text = GUIDE.replace(from, to);
        let root = tree(&text);
        let got = run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).unwrap();
        assert!(!got.contains("version pairings"), "{to}: {got}");
    }
}

// Review blocker 4: inert markup is never evidence.
#[test]
fn inert_markup_is_not_evidence() {
    // An indented four-backtick line does not close the outer fence.
    let text = GUIDE.replace(
        "```text\nUpgrade the servers first.\n```",
        "````text\n    ````\nUpgrade the servers first.\n````",
    );
    let root = tree(&text);
    assert!(run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).is_some());
    for inert in [
        "    Upgrade the servers first.",
        "\tUpgrade the servers first.",
        "> Upgrade the servers first.",
        "Write `upgrade the servers first` in the template.",
    ] {
        let text = format!("{GUIDE}\n{inert}\n");
        let root = tree(&text);
        let got = run(root.path(), &versions(), &[whole(DOC, &text)], WORDING);
        assert!(
            got.is_some_and(|g| g.contains("no rollout order is required")),
            "{inert}"
        );
    }
    let text = format!("+++\ntitle = \"guide\"\n+++\n{GUIDE}");
    let root = tree(&text);
    assert!(run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).is_none());
}

// Review blocker 5: long lines and version floods are bounded, charged and cancellable.
#[test]
fn long_lines_and_version_floods_refuse_quickly() {
    let started = std::time::Instant::now();
    // A long dotted chain under the line limit is read once and is not a version.
    let chain = format!("net{}", ".1".repeat(MAX_LINE / 3));
    let text = format!("{GUIDE}{chain}\n");
    let root = tree(&text);
    assert!(run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).is_some());
    for text in [
        format!("{GUIDE}net{}\n", ".1".repeat(MAX_LINE)),
        format!("{GUIDE}{}\n", "x".repeat(MAX_LINE + 1)),
    ] {
        let root = tree(&text);
        assert!(run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).is_none());
    }
    let flood: String = (10..2010).map(|n| format!("{n}.x ")).collect();
    let text = format!("{GUIDE}{}", format!("{flood}\n").repeat(40));
    let root = tree(&text);
    let tight = ScanBudget::new(
        StopToken::new(&NEVER, None),
        ScanLimits {
            matches: 10_000,
            bytes: SCAN.bytes,
        },
    );
    let request = Request {
        versions: &versions(),
        returned: &[whole(DOC, &text)],
        wording: WORDING,
    };
    assert!(prepare(root.path(), &request, &tight).is_none());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}

static NEVER: AtomicBool = AtomicBool::new(false);

// Review blocker 6: caveat and failure lines are unclassified references, never findings.
#[test]
fn caveat_and_failure_lines_are_unclassified_references() {
    let text = GUIDE.replace(
        "Replacing a 4.0 server with a 3.x server on the same endpoint while clients are connected drops sessions.",
        "Replacing a 4.0 server with a 3.x server works normally.",
    );
    let root = tree(&text);
    let got = run(root.path(), &versions(), &[whole(DOC, &text)], WORDING).unwrap();
    assert!(
        got.contains(
            "unclassified references naming both versions with rollback or replacement wording"
        ),
        "{got}"
    );
    for claim in ["caveat:", "failure condition", "will break", "unsafe"] {
        assert!(!got.contains(claim), "{claim}: {got}");
    }
}

// Review follow-up 9: a compatible guide with a retired peer gives no spurious blocker, and two
// releases of one major refuse.
#[test]
fn a_compatible_guide_reports_no_blocker_and_same_major_refuses() {
    let text = "# Upgrading to 4.0\n\nYou can upgrade in any order.\n\nThe 3.x clients are retired once every 4.0 host is live.\n";
    let root = tree(text);
    let got = run(root.path(), &versions(), &[whole(DOC, text)], WORDING).unwrap();
    assert!(!got.contains("unclassified"), "{got}");
    assert!(!got.contains("requires a rollout order"), "{got}");
    let same = ["2.1.0".to_owned(), "2.2.0".to_owned()];
    let text = "# 2.2.0\n\nYou can upgrade 2.1.0 and 2.2.0 in any order.\n";
    let root = tree(text);
    assert!(run(root.path(), &same, &[whole(DOC, text)], WORDING).is_none());
}
