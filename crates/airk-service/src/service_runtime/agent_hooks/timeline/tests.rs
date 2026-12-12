// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::{
    hook::HookClient,
    session::{Policy, SessionKey, Sessions},
};
use std::sync::atomic::AtomicBool;

const A: &str = "incident/builder-a.log";
const B: &str = "incident/builder-b.log";
const NOTE: &str = "incident/clock-offsets.txt";
const STORE: &str = "src/store/jobs.rs";
const WORKER: &str = "src/worker.rs";
const CANARY: &str = "SECRET_N24_CANARY";

// Builder A's clock runs 180 s fast and builder B's 180 s slow. Generation 1 ran on A before
// generation 2 on B, although every time B prints is earlier. The names are synthetic.
const A_LOG: &str = "2026-03-02T12:02:50.000000Z  INFO jobs: builder starting scheduling=\"fifo\"
2026-03-02T12:03:00.000000Z  INFO jobs: build job claimed job_id=job-0001 kind=direct generation=1
";
const B_LOG: &str = "2026-03-02T11:57:20.000000Z  INFO jobs: builder starting scheduling=\"fifo\"
2026-03-02T11:58:10.000000Z  INFO jobs: build job claimed job_id=job-0001 kind=direct generation=2
";
const NOTE_TEXT: &str = "builder-a clock offset +180 s
builder-b clock offset -180 s
JOB_LEASE_SECS=60 on both builders
";
const STORE_TEXT: &str = "fn claim() {
    let claimed = sqlx::query(
        \"UPDATE jobs
            SET state = 'running', claimed_at = now(),
                attempts = attempts + 1, updated_at = now()
          WHERE tenant_id = $1 AND job_id = $2\",
    );
}
";
const WORKER_TEXT: &str = "fn run(job: Job) {
    let generation = job.attempts;
    tracing::info!(job_id = %job.job_id, generation, \"build job claimed\");
}
";

const PUBLIC: [(&str, &str); 5] = [
    (A, A_LOG),
    (B, B_LOG),
    (NOTE, NOTE_TEXT),
    (STORE, STORE_TEXT),
    (WORKER, WORKER_TEXT),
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

fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    for (path, text) in files {
        put(root.path(), path, text);
    }
    root
}

fn limits() -> ScanLimits {
    ScanLimits {
        matches: MAX_WORK,
        bytes: MAX_TOTAL_BYTES as usize,
    }
}

fn timeline_with(files: &[(&str, &str)], max: usize, limits: ScanLimits) -> Option<String> {
    let root = tree(files);
    let cancel = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancel, None), limits);
    let mut evidence = Evidence::open(root.path(), budget.token(), read_limits()).ok()?;
    let gathered = gather(&mut evidence, &read(files), &budget)?;
    let text = render(&gathered, &budget, max, false)?;
    Some(
        text.finish(evidence.verify_cited(root.path())?)?
            .into_text(),
    )
}

fn timeline(files: &[(&str, &str)]) -> Option<String> {
    timeline_with(files, 2_400, limits())
}

#[test]
fn timeline_public_shape_groups_claims_and_keeps_windows_without_verified_counter_authority() {
    let text = timeline(&PUBLIC).unwrap();
    for line in [
        "Source `incident/builder-a.log`: 2 event(s), zone Z.\n",
        "Source `incident/builder-b.log`: 2 event(s), zone Z.\n",
        "Stated clock offsets: `incident/builder-a.log` +180 s at `incident/clock-offsets.txt:1`; `incident/builder-b.log` -180 s at `incident/clock-offsets.txt:2`. Events closer than 360 s across these sources cannot be ordered by timestamp.\n",
        "Events sharing one job_id value (not shown): `incident/builder-a.log:2`, `incident/builder-b.log:2`.\n",
        "  generation values differ. Their same-job ordering authority is unverified.\n",
        "Within `incident/builder-a.log`, by its own timestamps: line 1 < line 2.\n",
        "Not ordered across sources: 4 event pair(s) closer than the stated offsets allow.\n",
    ] {
        assert!(text.contains(line), "{line}\n---\n{text}");
    }
    assert!(!text.contains("Across sources, more than"), "{text}");
    assert!(!text.contains("Ordered by generation"), "{text}");
    for forbidden in ["job-0001", "claimed job", "because", "caused"] {
        assert!(!text.contains(forbidden), "{forbidden}\n{text}");
    }
}

#[test]
fn timeline_public_control_one_source_adds_nothing() {
    assert_eq!(
        timeline(&[
            (A, A_LOG),
            (NOTE, NOTE_TEXT),
            (STORE, STORE_TEXT),
            (WORKER, WORKER_TEXT)
        ]),
        None
    );
}

#[test]
fn timeline_disabled_switch_is_not_eligible() {
    let mut settings = AssistSettings::default();
    let returned = [Observation {
        path: A.into(),
        first_line: Some(1),
        last_line: Some(1),
        line_sha256: vec![],
    }];
    assert!(!eligible(&settings, &returned));
    settings.fact_incident_timeline = true;
    assert!(eligible(&settings, &returned));
}

#[test]
fn timeline_never_uses_lexical_nearness_as_counter_authority() {
    for store in [
        "fn claim() {\n    // attempts = attempts + 1, job_id\n}\n",
        "fn claim() {\n    \"SET attempts = attempts + 10 WHERE job_id = $1\"\n}\n",
        "fn claim() {\n    \"SET retry_attempts = retry_attempts + 1 WHERE job_id = $1\"\n}\n",
        "fn claim() {\n    \"SET attempts = attempts + 1\"\n}\n",
        "fn claim() {\n    \"UPDATE unrelated SET attempts = attempts + 1 - 1 WHERE job_id = $1\"\n}\n",
    ] {
        let files = [
            (A, A_LOG),
            (B, B_LOG),
            (NOTE, NOTE_TEXT),
            (STORE, store),
            (WORKER, WORKER_TEXT),
        ];
        let text = timeline(&files).unwrap();
        assert!(!text.contains("Ordered by"), "{store}\n{text}");
        assert!(
            text.contains(
                "  generation values differ. Their same-job ordering authority is unverified.\n"
            ),
            "{text}"
        );
    }
}

#[test]
fn timeline_offsets_must_name_every_source() {
    // A duration that is not a clock offset, or an offset for only one builder, bounds nothing.
    for note in [
        "Clock health poll interval is 5 s\n",
        "builder-a clock offset +180 s\n",
    ] {
        let files = [(A, A_LOG), (B, B_LOG), (NOTE, note)];
        let text = timeline(&files).unwrap();
        assert!(
            text.contains("No clock offset is stated for every source: across sources, compare events as windows.\n"),
            "{text}"
        );
        assert!(
            text.contains("No cross-source order is given by timestamps.\n"),
            "{text}"
        );
    }
    // Far-apart printed times beyond the stated offsets are ordered.
    let later = B_LOG
        .replace("T11:57:20", "T14:57:20")
        .replace("T11:58:10", "T14:58:10");
    let text = timeline(&[(A, A_LOG), (B, &later), (NOTE, NOTE_TEXT)]).unwrap();
    assert!(
        text.contains("Across sources, more than the offsets apart: `incident/builder-a.log:1` before `incident/builder-b.log:1`; `incident/builder-a.log:1` before `incident/builder-b.log:2`; `incident/builder-a.log:2` before `incident/builder-b.log:1` and 1 more.\n"),
        "{text}"
    );
}

#[test]
fn timeline_refuses_malformed_times_merged_streams_and_message_fields() {
    let broken = A_LOG.replace("2026-03-02T12:03:00.000000Z", "2026-02-31T10:00:00Zbroken");
    assert_eq!(
        timeline(&[(A, &broken), (B, B_LOG), (NOTE, NOTE_TEXT)]),
        None
    );
    let merged = format!("{A_LOG}2026-03-02T12:04:00Z  INFO jobs: tick host=other\n");
    assert_eq!(
        timeline(&[(A, &merged), (B, B_LOG), (NOTE, NOTE_TEXT)]),
        None
    );
    // Quoted message text cannot supply an ID or a counter.
    let quoted_a = "2026-03-02T12:03:00Z  INFO jobs: lookup message=\"copied job_id=job-0002 generation=99\" generation=1\n";
    let quoted_b = "2026-03-02T11:58:10Z  INFO jobs: lookup session_id=s-9 job_id=job-0002\n";
    let text = timeline(&[(A, quoted_a), (B, quoted_b), (NOTE, NOTE_TEXT)]).unwrap();
    assert!(!text.contains("Events sharing"), "{text}");
    // Equal printed times in one source are not ordered.
    let same = "2026-03-02T12:03:00Z  INFO jobs: one\n2026-03-02T12:03:00Z  INFO jobs: two\n";
    let text = timeline(&[(A, same), (B, B_LOG), (NOTE, NOTE_TEXT)]).unwrap();
    assert!(
        text.contains("by its own timestamps: line 1 = line 2.\n"),
        "{text}"
    );
}

#[test]
fn timeline_evidence_comes_only_from_the_requests_turn() {
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "timeline".into(),
        agent: None,
    };
    let policy = Policy::default();
    let mut sessions = Sessions::default();
    sessions.observe(&policy, &key, "/work", 1);
    let observation = |path: &str| Observation {
        path: path.into(),
        first_line: Some(1),
        last_line: Some(1),
        line_sha256: vec![line_sha256("x")],
    };
    let previous = Observation {
        last_line: Some(2),
        line_sha256: vec![line_sha256("x"), line_sha256("old incident")],
        ..observation("old/a.log")
    };
    sessions.note_observation(&policy, &key, "/work", previous);
    sessions.prompt(&key);
    let turn = sessions.get(&key).unwrap().turn;
    sessions.note_observation(&policy, &key, "/work", observation("new/a.log"));
    let seen = sessions
        .observations_since(&key, "/work", turn, |_| true, 8, 8)
        .unwrap();
    assert_eq!(seen.keys().cloned().collect::<Vec<_>>(), ["new/a.log"]);
    // A file read earlier and returned again in this turn counts again.
    sessions.note_observation(&policy, &key, "/work", observation("old/a.log"));
    let seen = sessions
        .observations_since(&key, "/work", turn, |_| true, 8, 8)
        .unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen["old/a.log"].keys().copied().collect::<Vec<_>>(), [1]);
}

#[test]
fn edits_release_observation_entries_and_a_full_session_declines_the_snapshot() {
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "timeline-cap".into(),
        agent: None,
    };
    let policy = Policy {
        max_paths: 2,
        ..Policy::default()
    };
    let mut sessions = Sessions::default();
    sessions.observe(&policy, &key, "/work", 1);
    let turn = sessions.get(&key).unwrap().turn;
    let observation = |path: String| Observation {
        path,
        first_line: Some(1),
        last_line: Some(1),
        line_sha256: vec![line_sha256("x")],
    };
    for n in 0..8 {
        let path = format!("runs/{n}.log");
        sessions.note_observation(&policy, &key, "/work", observation(path.clone()));
        sessions.forget_edited_ranges("/work", &[path]);
    }
    let seen = sessions
        .observations_since(&key, "/work", turn, |_| true, 8, 8)
        .unwrap();
    assert!(seen.is_empty());
    for n in 0..3 {
        sessions.note_observation(&policy, &key, "/work", observation(format!("new/{n}.log")));
    }
    assert!(
        sessions
            .observations_since(&key, "/work", turn, |_| true, 8, 8)
            .is_none()
    );
}

#[test]
fn incomplete_or_ambiguous_clock_evidence_cannot_order_two_streams() {
    let late = B_LOG.replace("11:", "15:");
    let same_stem_note = "east clock offset +0 s";
    let dots = timeline(&[
        ("east.primary.log", A_LOG),
        ("east.canary.log", &late),
        (NOTE, same_stem_note),
    ])
    .unwrap();
    assert!(
        dots.contains("No cross-source order is given by timestamps."),
        "{dots}"
    );

    for note in [
        "builder-a clock offset is not +0 s\nbuilder-b clock offset +0 s".to_owned(),
        format!(
            "builder-a clock offset +{} min\nbuilder-b clock offset +0 s",
            i64::MAX
        ),
    ] {
        assert!(
            timeline(&[(A, A_LOG), (B, &late), (NOTE, &note)]).is_none(),
            "{note}"
        );
    }
    let short = format!("a clock offset +{} min\nb clock offset +0 s\n", i64::MAX);
    assert!(
        timeline(&[
            (
                "logs/a.log",
                "2026-03-02T10:00:00Z INFO job_id=job-7 started\n"
            ),
            (
                "logs/b.log",
                "2026-03-02T10:20:00Z INFO job_id=job-7 finished\n"
            ),
            ("notes/clocks.txt", short.as_str()),
        ])
        .is_none()
    );
    let a = A_LOG
        .replace(" scheduling=", " host=east scheduling=")
        .replace(" job_id=", " host=east job_id=");
    let b = B_LOG
        .replace(" scheduling=", " host=east scheduling=")
        .replace(" job_id=", " host=east job_id=");
    assert!(timeline(&[(A, &a), (B, &b), (NOTE, same_stem_note)]).is_none());

    let fenced = "```text\nbuilder-a clock offset +0 s\nbuilder-b clock offset +0 s\n```";
    let fenced = timeline(&[(A, A_LOG), (B, &late), (NOTE, fenced)]).unwrap();
    assert!(!fenced.contains("Stated clock offsets"), "{fenced}");
    let front = "---\nbuilder-a clock offset +0 s\nbuilder-b clock offset +0 s";
    assert!(timeline(&[(A, A_LOG), (B, &late), (NOTE, front)]).is_none());

    let zoneless = A_LOG.replace("Z  INFO", "  INFO");
    assert!(timeline(&[(A, &zoneless), (B, B_LOG)]).is_none());
    let other_zone = B_LOG.replace("Z  INFO", "+01:00  INFO");
    let result = timeline(&[(A, A_LOG), (B, &other_zone), (NOTE, NOTE_TEXT)]).unwrap();
    assert!(
        result.contains("No cross-source order is given by timestamps."),
        "{result}"
    );
}

#[test]
fn unrelated_jobs_and_duplicate_job_fields_do_not_gain_counter_orders() {
    let a = A_LOG.replace(" job_id=", " tenant_id=shared job_id=");
    let b = B_LOG.replace(" job_id=job-0001", " tenant_id=shared job_id=other");
    let result = timeline(&[(A, &a), (B, &b), (NOTE, NOTE_TEXT), (STORE, STORE_TEXT)]).unwrap();
    assert!(!result.contains("Events sharing"), "{result}");

    let duplicate_counter = A_LOG.replace("generation=1", "generation=1 generation=3");
    let duplicate_id = A_LOG.replace("job_id=job-0001", "job_id=job-0001 job_id=other");
    for ambiguous in [duplicate_counter, duplicate_id] {
        assert!(timeline(&[(A, &ambiguous), (B, B_LOG)]).is_none());
    }
}

#[test]
fn a_timeline_declines_over_bound_groups_and_members() {
    let groups = (0..=MAX_GROUPS)
        .map(|n| format!("2026-03-02T12:03:00Z INFO job_id=job-{n}\n"))
        .collect::<String>();
    assert!(timeline(&[(A, &groups), (B, &groups)]).is_none());
    let one_group = "2026-03-02T12:03:00Z INFO job_id=job-one\n".repeat(MAX_GROUP_LINES);
    assert!(timeline(&[(A, &one_group), (B, &one_group)]).is_none());
}

#[test]
fn timeline_fails_open_on_stale_cancelled_or_changed_evidence() {
    let root = tree(&PUBLIC);
    let mut stale = read(&PUBLIC);
    stale.get_mut(A).unwrap().insert(1, line_sha256("changed"));
    let cancel = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancel, None), limits());
    let mut evidence = Evidence::open(root.path(), budget.token(), read_limits()).unwrap();
    assert!(gather(&mut evidence, &stale, &budget).is_none());
    // A cited file replaced after the read is refused at verification.
    let mut evidence = Evidence::open(root.path(), budget.token(), read_limits()).unwrap();
    let gathered = gather(&mut evidence, &read(&PUBLIC), &budget).unwrap();
    let text = render(&gathered, &budget, 2_400, false).unwrap();
    put(root.path(), B, &B_LOG.replace("11:57:20", "11:57:21"));
    assert!(evidence.verify_cited(root.path()).is_none());
    drop(text);
    let stopped = AtomicBool::new(true);
    let budget = ScanBudget::new(StopToken::new(&stopped, None), limits());
    let mut evidence = Evidence::open(root.path(), budget.token(), read_limits()).unwrap();
    assert!(gather(&mut evidence, &read(&PUBLIC), &budget).is_none());
}

#[test]
fn timeline_over_bound_sources_events_lines_work_and_size_add_nothing() {
    let extra: Vec<(String, String)> = (0..3)
        .map(|n| {
            (
                format!("incident/extra{n}.log"),
                "2026-03-02T10:00:00Z INFO x\n".to_owned(),
            )
        })
        .collect();
    let mut five: Vec<(&str, &str)> = vec![(A, A_LOG), (B, B_LOG)];
    five.extend(extra.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    assert_eq!(timeline(&five), None);
    let many = "2026-03-02T10:00:00Z INFO x job_id=j\n".repeat(MAX_EVENTS + 1);
    assert_eq!(timeline(&[(A, &many), (B, B_LOG)]), None);
    let long = format!("2026-03-02T10:00:00Z INFO {}\n", "x".repeat(MAX_LINE_BYTES));
    assert_eq!(timeline(&[(A, &long), (B, B_LOG)]), None);
    let starved = ScanLimits {
        matches: 4,
        bytes: MAX_TOTAL_BYTES as usize,
    };
    assert_eq!(timeline_with(&PUBLIC, 2_400, starved), None);
    assert_eq!(timeline_with(&PUBLIC, 300, limits()), None);
}

#[test]
fn timeline_secret_canary_and_credential_ids_never_render() {
    let a =
        format!("{A_LOG}2026-03-02T12:03:10Z  INFO jobs: done token_id={CANARY} job_id=job-0001\n");
    let text = timeline(&[(A, &a), (B, B_LOG), (NOTE, NOTE_TEXT)]).unwrap();
    assert!(!text.contains(CANARY), "{text}");
    assert!(!text.contains("token_id"), "{text}");
}

#[test]
fn timeline_sources_have_no_evaluation_repository_or_fixture_literals() {
    let forbidden = [
        concat!("muna", "rium"),
        concat!("Service", "Wire"),
        concat!("ask", "thefiles"),
        concat!("bjob", "-5cf"),
    ];
    for source in [include_str!("../timeline.rs"), include_str!("tests.rs")] {
        for name in forbidden {
            assert!(!source.contains(name), "{name}");
        }
    }
}
