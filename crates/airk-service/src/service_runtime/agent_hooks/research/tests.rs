// SPDX-License-Identifier: Apache-2.0
use super::super::budget::StopToken;
use super::*;
use airk_core::agent_assist::{
    hook::HookClient,
    session::{Policy, SessionKey, Sessions},
};
use std::sync::atomic::AtomicBool;

const A: &str = "notes/a.md";
const B: &str = "notes/b.md";
const RESULT: &str = "runs/result.csv";
const LINK: &str = "Results: [measurements](../runs/result.csv)\n";
const TABLE: &str = "run_id,latency_ms\nrun-23,32.1\nrun-23,38.2\n";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn observation(path: &str, first: u32, text: &str) -> Observation {
    let line_sha256: Vec<_> = text.lines().map(line_sha256).collect();
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(first + line_sha256.len() as u32 - 1),
        line_sha256,
    }
}

fn whole(files: &[(&str, &str)]) -> Observed {
    files
        .iter()
        .map(|(path, text)| {
            (
                path.to_string(),
                text.lines()
                    .enumerate()
                    .map(|(i, line)| (i as u32 + 1, line_sha256(line)))
                    .collect(),
            )
        })
        .collect()
}

fn fact(root: &Path, lines: &Observed, stop: &AtomicBool, limits: ScanLimits) -> Option<String> {
    let budget = ScanBudget::new(StopToken::new(stop, None), limits);
    build_fact(root, lines, &budget, 4096, CitationStyle::Code).map(|fact| fact.into_text())
}

fn synthesize(a: &str, b: &str, table: Option<&str>) -> Option<String> {
    let folder = airk_host::test_support::tempdir().unwrap();
    let files = [(A, a), (B, b)];
    for (path, text) in files {
        put(folder.path(), path, text);
    }
    if let Some(table) = table {
        put(folder.path(), RESULT, table);
    }
    fact(folder.path(), &whole(&files), &AtomicBool::new(false), SCAN)
}

#[test]
fn one_verified_artifact_is_counted_once_without_claim_comparison() {
    let a = format!("{LINK}N=40 and N=60. Toolkit 4.2. SECRET_CANARY\n");
    let b = format!("{LINK}N=40. Runtime 8.0.\n");
    let got = synthesize(&a, &b, Some(TABLE)).unwrap();
    assert_eq!(
        got,
        "2 current-turn sources cite the same single-run result `runs/result.csv`. Count this result artifact once. Citations: `notes/a.md:1`, `notes/b.md:1`.\n",
    );
}

#[test]
fn reports_unverified_fragments_and_publication_or_bare_ids_cannot_group() {
    for reference in [
        "[background](../runs/performance.md)\n",
        "[results](../runs/result.csv#missing)\n",
        "doi:10.5555/alpha arXiv:2301.12345v2 run_id=run-23\n",
        "https://example.invalid/arxiv.org/abs/2301.12345vbroken\n",
        "`[results](../runs/result.csv)`\n",
        "\"[results](../runs/result.csv)\"\n",
    ] {
        assert!(
            synthesize(reference, reference, Some(TABLE)).is_none(),
            "{reference}"
        );
    }
    let folder = airk_host::test_support::tempdir().unwrap();
    let report = "[background](../runs/performance.md)\n";
    put(folder.path(), A, report);
    put(folder.path(), B, report);
    put(folder.path(), "runs/performance.md", "# Run 1\n\n# Run 2\n");
    assert!(
        fact(
            folder.path(),
            &whole(&[(A, report), (B, report)]),
            &AtomicBool::new(false),
            SCAN
        )
        .is_none()
    );
}

#[test]
fn artifacts_with_missing_conflicting_or_unusable_run_fields_refuse() {
    for table in [
        None,
        Some("scope,latency\nrun-23,30\n"),
        Some("run_id,latency\nrun-23,30\nrun-24,31\n"),
        Some("run_id,experiment_id,latency\nrun-23,alt,30\n"),
        Some("run_id,latency\nrun-23,unknown\n"),
        Some("run_id,latency\n,32\n"),
        Some("run_id,latency\n"),
    ] {
        assert!(synthesize(LINK, LINK, table).is_none(), "{table:?}");
    }
}

#[test]
fn inert_or_uncertain_markup_does_not_nominate_a_result() {
    for text in [
        format!("<!--\n{LINK}-->\n"),
        format!("````md\n```\n{LINK}````\n"),
        format!("```md\n    ```\n{LINK}```\n"),
        format!("<aside aria-hidden='true'>\n{LINK}</aside>\n"),
        format!("    {LINK}"),
        format!("> {LINK}"),
        format!("---\n{LINK}---\n"),
        format!("+++\n{LINK}+++\n"),
        format!("- ```markdown\n{LINK}```\n"),
    ] {
        assert!(synthesize(&text, LINK, Some(TABLE)).is_none(), "{text}");
    }
}

#[test]
fn only_a_whole_line_live_span_cites_and_inert_code_is_skipped() {
    let a = format!("{LINK}\n    {LINK}");
    let got = synthesize(&a, LINK, Some(TABLE)).unwrap();
    assert!(
        got.contains("Citations: `notes/a.md:1`, `notes/b.md:1`."),
        "{got}"
    );
    let coded = "Results: [measurements](../runs/result.csv) `run-23`\n";
    assert!(synthesize(coded, coded, Some(TABLE)).is_none());
}

#[test]
fn markup_inside_a_closed_fence_does_not_veto_a_later_citation() {
    let fenced = format!("~~~text\nvector<int> {{{{ x }}}}\n~~~\n{LINK}");
    let got = synthesize(&fenced, LINK, Some(TABLE)).unwrap();
    assert!(
        got.contains("Citations: `notes/a.md:4`, `notes/b.md:1`."),
        "{got}"
    );
    let live = format!("vector<int>\n\n{LINK}");
    assert!(synthesize(&live, LINK, Some(TABLE)).is_none());
}

#[test]
fn an_indented_opening_example_is_not_front_matter() {
    // Codex4 6C-N35 r2: an indented first line is an inert code block, not metadata.
    let indented = format!("    {{sample}}\n\n{LINK}");
    let got = synthesize(&indented, LINK, Some(TABLE)).unwrap();
    assert!(
        got.contains("Citations: `notes/a.md:3`, `notes/b.md:1`."),
        "{got}"
    );
    for opening in [format!("{{sample}}\n\n{LINK}"), format!("---\n{LINK}---\n")] {
        assert!(
            synthesize(&opening, LINK, Some(TABLE)).is_none(),
            "{opening}"
        );
    }
}

#[test]
fn measurements_are_finite_decimals_read_by_the_checked_parsers() {
    for value in [
        "40",
        "32.1",
        "-4",
        "+0.5",
        "0.99999999999999999999",
        "18446744073709551615.5",
    ] {
        assert!(measurement(value), "{value}");
    }
    for value in [
        "1e5",
        "inf",
        "NaN",
        "1.",
        ".5",
        "1.2.3",
        "+-1",
        "123456789012345678901",
        "18446744073709551616",
        "0.999999999999999999999",
    ] {
        assert!(!measurement(value), "{value}");
    }
}

#[test]
fn a_new_turn_retains_only_its_disjoint_returned_read_ranges() {
    let root = airk_host::test_support::tempdir().unwrap();
    let path = root.path().to_str().unwrap();
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "scope".into(),
        agent: None,
    };
    let mut sessions = Sessions::default();
    let policy = Policy::default();
    sessions.observe(&policy, &key, path, 1);
    put(root.path(), A, &format!("{LINK}An unrelated note.\n"));
    put(root.path(), B, LINK);
    put(root.path(), RESULT, TABLE);
    sessions.note_research_read(&policy, &key, path, &observation(A, 1, LINK));
    sessions.prompt(&key);
    let turn = sessions.get(&key).unwrap().turn;
    sessions.note_research_read(
        &policy,
        &key,
        path,
        &observation(A, 2, "An unrelated note.\n"),
    );
    sessions.note_research_read(&policy, &key, path, &observation(B, 1, LINK));
    // The ordinary ledger can contain search observations; those cannot supply research lines.
    sessions.note_observation(&policy, &key, path, observation(A, 1, LINK));
    let snapshot = sessions
        .research_reads(&key, path, turn, source_file, 7, 1001)
        .unwrap();
    assert_eq!(snapshot.lines[A].keys().copied().collect::<Vec<_>>(), [2]);
    assert!(fact(root.path(), &snapshot.lines, &AtomicBool::new(false), SCAN).is_none());

    sessions.note_research_read(&policy, &key, path, &observation(A, 1, LINK));
    assert!(!sessions.research_reads_current(&key, turn, snapshot.generation));
    let snapshot = sessions
        .research_reads(&key, path, turn, source_file, 7, 1001)
        .unwrap();
    assert!(fact(root.path(), &snapshot.lines, &AtomicBool::new(false), SCAN).is_some());
    sessions.note_research_read(&policy, &key, path, &observation(A, 1, "changed\n"));
    assert!(
        sessions
            .research_reads(&key, path, turn, source_file, 7, 1001)
            .is_none()
    );
}

#[test]
fn a_truncated_research_read_refuses_the_snapshot() {
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "bounded".into(),
        agent: None,
    };
    let mut sessions = Sessions::default();
    let policy = Policy {
        max_paths: 1,
        ..Policy::default()
    };
    sessions.observe(&policy, &key, "/work", 1);
    let turn = sessions.get(&key).unwrap().turn;
    sessions.note_research_read(
        &policy,
        &key,
        "/work",
        &observation(A, 1, "first\nsecond\n"),
    );
    assert!(
        sessions
            .research_reads(&key, "/work", turn, source_file, 7, 1001)
            .is_none()
    );
}

#[test]
fn stale_cancelled_and_over_bound_reads_deliver_nothing() {
    let folder = airk_host::test_support::tempdir().unwrap();
    put(folder.path(), A, LINK);
    put(folder.path(), B, LINK);
    put(folder.path(), RESULT, TABLE);
    let lines = whole(&[(A, LINK), (B, LINK)]);
    assert!(fact(folder.path(), &lines, &AtomicBool::new(true), SCAN).is_none());
    let tiny = ScanLimits { matches: 5, ..SCAN };
    assert!(fact(folder.path(), &lines, &AtomicBool::new(false), tiny).is_none());
    put(folder.path(), B, "changed\n");
    assert!(fact(folder.path(), &lines, &AtomicBool::new(false), SCAN).is_none());
    let over = format!("{LINK}{}\n", "x".repeat(MAX_LINE_BYTES + 1));
    assert!(synthesize(&over, LINK, Some(TABLE)).is_none());
    let over_row = format!("run_id,value\nrun-23,{}\n", "1".repeat(MAX_LINE_BYTES));
    assert!(synthesize(LINK, LINK, Some(&over_row)).is_none());
}

#[test]
fn private_or_credential_paths_and_disabled_switch_are_ineligible() {
    for path in [
        "notes/api_key.md",
        ".airk/observation.md",
        "temp/x.md",
        "other.rs",
    ] {
        assert!(!source_file(path), "{path}");
    }
    assert!(
        synthesize(
            "[results](../runs/api_key.csv)\n",
            "[results](../runs/api_key.csv)\n",
            Some(TABLE)
        )
        .is_none()
    );
    let mut settings = AssistSettings::default();
    let seen = observation(A, 1, LINK);
    assert!(!eligible(&settings, std::slice::from_ref(&seen)));
    settings.fact_research_sources = true;
    assert!(eligible(&settings, &[seen]));
}
