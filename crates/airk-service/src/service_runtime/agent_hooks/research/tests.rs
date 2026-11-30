// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::{
    hook::HookClient,
    session::{Policy, SessionKey, Sessions},
};
use std::sync::atomic::AtomicBool;

const REPORT: &str = "bench/results.md";
const SUMMARY: &str = "notes/summary.md";
const OVERVIEW: &str = "docs/overview.md";
const CANARY: &str = "SECRET_N35_CANARY";

// One measured run, its own report and two restatements. The names are synthetic.
const REPORT_TEXT: &str = "# Results
Measured on one workstation on 2026-01-10 with Toolkit 4.2.
| case | before | after |
| small | 40 | 30 |
";
const SUMMARY_TEXT: &str = "# Summary
The new release is faster.
Calls are 25% faster on Linux; see [the results](../bench/results.md).
Setup was also measured.
";
const OVERVIEW_TEXT: &str = "# Overview
Small calls got faster on Windows ([numbers](../bench/results.md)).
";

const PUBLIC: [(&str, &str); 3] = [
    (REPORT, REPORT_TEXT),
    (SUMMARY, SUMMARY_TEXT),
    (OVERVIEW, OVERVIEW_TEXT),
];

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Every line of each file, as returned by completed reads.
fn read(files: &[(&str, &str)]) -> Observed {
    files
        .iter()
        .map(|(path, text)| {
            let lines = text
                .trim_end_matches('\n')
                .split('\n')
                .enumerate()
                .map(|(i, line)| (i as u32 + 1, line_sha256(line)))
                .collect();
            ((*path).to_owned(), lines)
        })
        .collect()
}

fn limits() -> ScanLimits {
    ScanLimits {
        matches: MAX_WORK,
        bytes: MAX_TOTAL_BYTES as usize,
    }
}

/// Synthesize over `read`, with `tree` on disk (usually the same files).
fn research_on(
    tree: &[(&str, &str)],
    read_files: &[(&str, &str)],
    max: usize,
    limits: ScanLimits,
) -> Option<String> {
    let root = tempfile::tempdir().unwrap();
    for (path, text) in tree {
        put(root.path(), path, text);
    }
    let cancel = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancel, None), limits);
    let mut evidence = Evidence::open(root.path(), budget.token(), read_limits()).ok()?;
    let sources = gather(&mut evidence, &read(read_files), &budget)?;
    let text = render(&sources, &budget, max, false)?;
    Some(
        text.finish(evidence.verify_cited(root.path())?)?
            .into_text(),
    )
}

fn research(files: &[(&str, &str)]) -> Option<String> {
    research_on(files, files, 2_400, limits())
}

#[test]
fn research_public_positive_counts_one_run_once_and_compares_near_tokens() {
    let text = research(&PUBLIC).unwrap();
    for line in [
        "3 sources cite the same experiment `bench/results.md`: count as one.\n",
        "  Cited at `docs/overview.md:2`, `notes/summary.md:3`; `bench/results.md` is the result artifact itself.\n",
        "  `bench/results.md`: platform Windows at `docs/overview.md:2` versus platform Linux at `notes/summary.md:3`.\n",
    ] {
        assert!(text.contains(line), "{line}\n---\n{text}");
    }
    for forbidden in ["faster", "25%", "correct", "independent", "reproduced", "4.2"] {
        assert!(!text.contains(forbidden), "{forbidden}\n{text}");
    }
}

#[test]
fn research_public_control_one_source_or_no_shared_key_adds_nothing() {
    assert_eq!(research(&[(SUMMARY, SUMMARY_TEXT)]), None);
    // Both read files cite the report, but the report itself and one summary is all that was read.
    assert!(research(&[(REPORT, REPORT_TEXT), (SUMMARY, SUMMARY_TEXT)]).is_some());
    let unrelated = "# Notes\nSee DOI 10.5555/other-2 for background.\n";
    assert_eq!(
        research_on(
            &[(SUMMARY, SUMMARY_TEXT), ("notes/other.md", unrelated)],
            &[(SUMMARY, SUMMARY_TEXT), ("notes/other.md", unrelated)],
            2_400,
            limits()
        ),
        None,
        "a link to a file that does not exist is no key"
    );
}

#[test]
fn research_disabled_switch_is_not_eligible() {
    let mut settings = AssistSettings::default();
    let returned = [Observation {
        path: SUMMARY.into(),
        first_line: Some(1),
        last_line: Some(1),
        line_sha256: vec![],
    }];
    assert!(!eligible(&settings, &returned));
    settings.fact_research_sources = true;
    assert!(eligible(&settings, &returned));
    let code = [Observation {
        path: "src/lib.rs".into(),
        ..returned[0].clone()
    }];
    assert!(!eligible(&settings, &code));
}

#[test]
fn research_keys_are_specific_to_one_experiment() {
    // A shared methods page is not a result artifact.
    let a = "# A\nMethod in [methods](../docs/methods.md), on Linux.\n";
    let b = "# B\nMethod in [methods](../docs/methods.md), on Windows.\n";
    let methods = ("docs/methods.md", "# Methods\n");
    assert_eq!(research(&[("notes/a.md", a), ("notes/b.md", b), methods]), None);
    // Two sections of one report are two runs.
    let a = "# A\nSee [run a](../bench/results.md#run-a).\n";
    let b = "# B\nSee [run b](../bench/results.md#run-b).\n";
    assert_eq!(
        research_on(
            &[("notes/a.md", a), ("notes/b.md", b), (REPORT, REPORT_TEXT)],
            &[("notes/a.md", a), ("notes/b.md", b)],
            2_400,
            limits()
        ),
        None
    );
    let same = "# B\nSee [run a](../bench/results.md#run-a).\n";
    let text = research_on(
        &[("notes/a.md", a), ("notes/b.md", same), (REPORT, REPORT_TEXT)],
        &[("notes/a.md", a), ("notes/b.md", same)],
        2_400,
        limits(),
    )
    .unwrap();
    assert!(
        text.contains("2 sources cite the same experiment `bench/results.md` section run-a"),
        "{text}"
    );
    // Run IDs are scoped by their field and keep their case.
    let a = "# A\nrun_id=Rx-42 on Linux.\n";
    let b = "# B\ntrial_id=Rx-42 on Linux.\n";
    assert_eq!(research(&[("notes/a.md", a), ("notes/b.md", b)]), None);
    let c = "# C\nrun_id=rx-42 on Linux.\n";
    assert_eq!(research(&[("notes/a.md", a), ("notes/c.md", c)]), None);
    let d = "# D\nrun_id: Rx-42 on Linux.\n";
    let text = research(&[("notes/a.md", a), ("notes/d.md", d)]).unwrap();
    assert!(text.contains("2 sources cite the same experiment run_id=Rx-42"), "{text}");
    // DOIs are case-insensitive identifiers; arXiv versions name one paper.
    let a = "# A\nPublished as doi:10.5555/Bench-7.\n";
    let b = "# B\nSee https://doi.org/10.5555/bench-7 and arXiv:2401.01234v2.\n";
    let text = research(&[("notes/a.md", a), ("notes/b.md", b)]).unwrap();
    assert!(text.contains("2 sources cite the same experiment DOI 10.5555/bench-7"), "{text}");
    assert!(text.contains("Keys cited by one source only: arXiv 2401.01234 at `notes/b.md:2`."), "{text}");
}

#[test]
fn research_partial_or_unusable_keys_refuse_the_fact() {
    let good = (OVERVIEW, OVERVIEW_TEXT);
    for line in [
        "See DOI 10.5555/(odd)suffix here.",
        "run_id=x",
        "run_id: pending",
        "See [run](../bench/results.md#Run A).",
    ] {
        let text = format!("# S\n{line} [the results](../bench/results.md)\n");
        assert_eq!(
            research(&[("notes/s.md", &text), good, (REPORT, REPORT_TEXT)]),
            None,
            "{line}"
        );
    }
    // A high-entropy run value cannot be rendered, so nothing is delivered.
    let opaque = "# S\nrun_id=a9f3c2e81b7d4f6a0c5e9b2d [the results](../bench/results.md)\n";
    assert_eq!(
        research(&[("notes/s.md", opaque), good, (REPORT, REPORT_TEXT)]),
        None
    );
}

#[test]
fn research_turn_and_change_tracking_bind_sources_to_one_reading() {
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "research".into(),
        agent: None,
    };
    let policy = Policy::default();
    let mut sessions = Sessions::default();
    sessions.observe(&policy, &key, "/work", 1);
    let observation = |path: &str, text: &str| Observation {
        path: path.into(),
        first_line: Some(1),
        last_line: Some(1),
        line_sha256: vec![line_sha256(text)],
    };
    sessions.note_observation(&policy, &key, "/work", observation("old.md", "x"));
    sessions.note_observation(&policy, &key, "/work", observation("old.md", "y"));
    sessions.prompt(&key);
    let turn = sessions.get(&key).unwrap().turn;
    // A change before the request's turn does not count.
    assert!(!sessions.observation_changed_since(&key, "/work", turn, |_| true));
    sessions.note_observation(&policy, &key, "/work", observation("a.md", "x"));
    sessions.note_observation(&policy, &key, "/work", observation("a.md", "x"));
    assert!(!sessions.observation_changed_since(&key, "/work", turn, |_| true));
    // The same line returned with different content in this turn is a changed reading.
    sessions.note_observation(&policy, &key, "/work", observation("a.md", "z"));
    assert!(sessions.observation_changed_since(&key, "/work", turn, |_| true));
    assert!(!sessions.observation_changed_since(&key, "/elsewhere", turn, |_| true));
    sessions.forget_observations(&key);
    assert!(!sessions.observation_changed_since(&key, "/work", turn, |_| true));
}

#[test]
fn research_fails_open_on_stale_cancelled_or_changed_evidence() {
    let root = tempfile::tempdir().unwrap();
    for (path, text) in PUBLIC {
        put(root.path(), path, text);
    }
    let mut stale = read(&PUBLIC);
    stale.get_mut(SUMMARY).unwrap().insert(3, line_sha256("changed"));
    let cancel = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancel, None), limits());
    let mut evidence = Evidence::open(root.path(), budget.token(), read_limits()).unwrap();
    assert!(gather(&mut evidence, &stale, &budget).is_none());
    // A cited source or the linked artifact replaced after the read is refused at verification.
    for path in [OVERVIEW, REPORT] {
        let mut evidence = Evidence::open(root.path(), budget.token(), read_limits()).unwrap();
        let sources = gather(&mut evidence, &read(&PUBLIC), &budget).unwrap();
        assert!(render(&sources, &budget, 2_400, false).is_some());
        let original = std::fs::read_to_string(root.path().join(path)).unwrap();
        put(root.path(), path, &format!("{original}extra\n"));
        assert!(evidence.verify_cited(root.path()).is_none(), "{path}");
        put(root.path(), path, &original);
    }
    // The linked artifact removed: the link no longer names a present file.
    std::fs::remove_file(root.path().join(REPORT)).unwrap();
    let mut evidence = Evidence::open(root.path(), budget.token(), read_limits()).unwrap();
    let read_two = read(&[(SUMMARY, SUMMARY_TEXT), (OVERVIEW, OVERVIEW_TEXT)]);
    let sources = gather(&mut evidence, &read_two, &budget).unwrap();
    assert!(render(&sources, &budget, 2_400, false).is_none());
    let stopped = AtomicBool::new(true);
    let budget = ScanBudget::new(StopToken::new(&stopped, None), limits());
    let mut evidence = Evidence::open(root.path(), budget.token(), read_limits()).unwrap();
    assert!(gather(&mut evidence, &read(&PUBLIC), &budget).is_none());
}

#[test]
fn research_over_bound_sources_lines_keys_work_and_size_add_nothing() {
    let extra: Vec<(String, String)> = (0..5)
        .map(|n| (format!("notes/extra{n}.md"), "# x\n".to_owned()))
        .collect();
    let mut seven: Vec<(&str, &str)> = PUBLIC.to_vec();
    seven.extend(extra.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    assert_eq!(seven.len(), MAX_SOURCES + 2);
    assert_eq!(research(&seven), None);
    let long = format!("{SUMMARY_TEXT}{}\n", "x".repeat(MAX_LINE_BYTES + 1));
    assert_eq!(
        research(&[(REPORT, REPORT_TEXT), (SUMMARY, &long), (OVERVIEW, OVERVIEW_TEXT)]),
        None
    );
    let many: String = (0..=MAX_KEYS)
        .map(|n| format!("doi:10.5555/k-{n}\n"))
        .collect();
    assert_eq!(
        research(&[(REPORT, REPORT_TEXT), (SUMMARY, &many), (OVERVIEW, OVERVIEW_TEXT)]),
        None
    );
    let starved = ScanLimits {
        matches: 4,
        bytes: MAX_TOTAL_BYTES as usize,
    };
    assert_eq!(research_on(&PUBLIC, &PUBLIC, 2_400, starved), None);
    assert_eq!(research_on(&PUBLIC, &PUBLIC, 200, limits()), None);
}

#[test]
fn research_secret_canary_never_renders() {
    let prose = format!("{SUMMARY_TEXT}The {CANARY} note sits beside the citation.\n");
    let text = research(&[(REPORT, REPORT_TEXT), (SUMMARY, &prose), (OVERVIEW, OVERVIEW_TEXT)])
        .unwrap();
    assert!(!text.contains(CANARY), "{text}");
    // A credential-shaped key or source path delivers nothing rather than rendering it.
    let doi = format!("{SUMMARY_TEXT}doi:10.5555/api_key_{CANARY}\n");
    assert_eq!(
        research(&[(REPORT, REPORT_TEXT), (SUMMARY, &doi), (OVERVIEW, OVERVIEW_TEXT)]),
        None
    );
    let text = research(&[
        (REPORT, REPORT_TEXT),
        ("notes/api_key_summary.md", SUMMARY_TEXT),
        (OVERVIEW, OVERVIEW_TEXT),
    ])
    .unwrap();
    assert!(!text.contains("api_key"), "{text}");
}

#[test]
fn research_sources_have_no_evaluation_repository_or_fixture_literals() {
    let forbidden = [
        concat!("muna", "rium"),
        concat!("Service", "Wire"),
        concat!("ask", "thefiles"),
        concat!("Tcp", "Sim"),
    ];
    for source in [include_str!("../research.rs"), include_str!("tests.rs")] {
        for name in forbidden {
            assert!(!source.contains(name), "{name}");
        }
    }
}
