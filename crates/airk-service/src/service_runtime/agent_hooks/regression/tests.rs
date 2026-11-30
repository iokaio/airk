// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::revision_history::tests::Repo;
use airk_core::agent_assist::hook::{HookClient, PromptDetector, extract_prompt_with_detectors, line_sha256};
use airk_core::agent_assist::session::Policy;
use std::{fs, time::Duration};

const TARGET: &str = "src/Limits.cs";
const CONSUMER: &str = "src/Runner.cs";
const BASE: &str = "namespace Trial {\npublic static class Limits {\npublic static int Poll(int timeout) {\n    if (timeout < 0) { return 10; }\n    return 0;\n}\n}\n}\n";
const LIVE: &str = "namespace Trial {\npublic static class Runner {\npublic static int Send(int timeout) {\n    return global::Trial.Limits.Poll(timeout);\n}\n}\n}\n";
const DEAD: &str = "namespace Trial {\npublic static class Runner {\npublic static int Send(int timeout) {\n    if (false) { return global::Trial.Limits.Poll(timeout); }\n    return 0;\n}\n}\n}\n";
const CANARY: &str = "private-bearer-CANARY-938424";
const LIMITATION: &str = "The behavior difference must be established by running or reasoning about the caller. Bearing did not observe it.";

fn put(repo: &Repo, path: &str, text: &str) {
    let path = repo.root().join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn history(before: &str, after: &str, callers: &[(&str, &str)]) -> (Repo, Review) {
    let repo = Repo::new();
    put(&repo, TARGET, before);
    for (path, text) in callers {
        put(&repo, path, text);
    }
    repo.git(&["add", "."]);
    let base = repo.commit("Before");
    put(&repo, TARGET, after);
    repo.git(&["add", "."]);
    let head = repo.commit("After");
    (repo, Review(base, head))
}

fn observed(path: &str, text: &str, line: u32) -> Observation {
    Observation {
        path: path.to_owned(),
        first_line: Some(line),
        last_line: Some(line),
        line_sha256: vec![line_sha256(text.lines().nth(line as usize - 1).unwrap())],
    }
}

fn site(path: &str, line: u32) -> Site {
    Site {
        path: path.to_owned(),
        line,
    }
}

fn resolve(repo: &Repo, review: &Review, anchor: &Observation, refs: Vec<Site>) -> Option<String> {
    prepare(
        repo.root(),
        review,
        anchor,
        &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(10),
        |name| {
            assert_eq!(name, "Poll");
            Some(refs)
        },
    )
}

#[test]
fn timeout_boundary_candidates_cite_both_revisions_without_a_behavior_claim() {
    let head = BASE.replace("timeout < 0", "timeout < 1");
    let note = format!("// {CANARY}\n{LIVE}");
    let (repo, review) = history(BASE, &head, &[(CONSUMER, &note)]);
    let anchor = observed(TARGET, &head, 4);
    let text = resolve(&repo, &review, &anchor, vec![site(CONSUMER, 5)]).unwrap();
    assert_eq!(
        text,
        format!(
            "Caller review evidence\nBase {}: `{TARGET}`:3-6. Changed conditional at `{TARGET}`:4.\nHead {}: `{TARGET}`:3-6. Changed conditional at `{TARGET}`:4.\n- Unchanged direct caller at `{CONSUMER}`:5.\n{LIMITATION}",
            review.0, review.1
        )
    );
    assert!(!text.contains(CANARY));
    assert!(!text.contains("timeout <"));
}

#[test]
fn a_dead_guard_or_a_value_preserving_refactor_produces_no_finding() {
    let head = BASE.replace("timeout < 0", "timeout < 1");
    let guarded = LIVE
        .replace(
            "return global::Trial.Limits.Poll(timeout);",
            "if (On) return global::Trial.Limits.Poll(timeout); return 0;",
        )
        .replace(
            "public static int Send",
            "const bool On = false; public static int Send",
        );
    for caller in [
        DEAD.to_owned(),
        format!("#if false\n{LIVE}#endif\n"),
        guarded,
    ] {
        let (repo, review) = history(BASE, &head, &[(CONSUMER, &caller)]);
        let call_line = caller
            .lines()
            .position(|line| line.contains("Limits.Poll"))
            .unwrap() as u32
            + 1;
        assert!(
            resolve(
                &repo,
                &review,
                &observed(TARGET, &head, 4),
                vec![site(CONSUMER, call_line)]
            )
            .is_none()
        );
    }
    for head in [
        BASE.replace("timeout", "limit"),
        BASE.replace("return 10;", "return SameValue;").replace(
            "public static int Poll",
            "const int SameValue = 10; public static int Poll",
        ),
    ] {
        let (repo, review) = history(BASE, &head, &[(CONSUMER, LIVE)]);
        assert!(
            resolve(
                &repo,
                &review,
                &observed(TARGET, &head, 4),
                vec![site(CONSUMER, 4)]
            )
            .is_none()
        );
    }
}

#[test]
fn rust_returned_constant_and_qualified_call_are_recognized() {
    let cancel = AtomicBool::new(false);
    let base = Code::parse("src/limits.rs", b"pub fn limit() -> u32 { 100 }", &cancel).unwrap();
    let head = Code::parse("src/limits.rs", b"pub fn limit() -> u32 { 200 }", &cancel).unwrap();
    let caller = Code::parse(
        "src/runner.rs",
        b"pub fn run() -> u32 { crate::limits::limit() }",
        &cancel,
    )
    .unwrap();
    let change = head.change_from(&base, &[1].into()).unwrap();
    assert_eq!(change.kind, "constant");
    assert_eq!(change.sites, [1, 1]);
    assert!(caller.calls(&change, 1));
}

#[test]
fn stale_changed_or_over_bound_inputs_fail_open() {
    let head = BASE.replace("timeout < 0", "timeout < 1");
    let files: Vec<_> = (0..8).map(|n| format!("src/Runner{n}.cs")).collect();
    let callers: Vec<_> = files.iter().map(|path| (path.as_str(), LIVE)).collect();
    let (repo, mut review) = history(BASE, &head, &callers);
    let anchor = observed(TARGET, &head, 4);
    assert!(
        resolve(
            &repo,
            &review,
            &anchor,
            files.iter().map(|path| site(path, 4)).collect()
        )
        .is_none()
    );
    put(&repo, &files[0], &format!("{LIVE}// changed caller\n"));
    repo.git(&["add", "."]);
    review.1 = repo.commit("Change a caller");
    assert!(resolve(&repo, &review, &anchor, vec![site(&files[0], 4)]).is_none());
    put(&repo, TARGET, BASE);
    assert!(resolve(&repo, &review, &anchor, vec![site(&files[1], 4)]).is_none());
    put(&repo, TARGET, &head);
    let late = Instant::now();
    assert!(
        prepare(
            repo.root(),
            &review,
            &anchor,
            &AtomicBool::new(false),
            late,
            |_| panic!("expired review searched")
        )
        .is_none()
    );
}

#[test]
fn review_is_opt_in_root_and_turn_bound() {
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "review".into(),
        agent: None,
    };
    let mut sessions = Sessions::default();
    sessions.observe(&Policy::default(), &key, "/checkout", 1);
    let clues = extract_prompt_with_detectors("Please review the change from old to refs/heads/topic.", &[PromptDetector::ReviewChange]).1;
    assert_eq!(clues.review_change(), Some(("old", "refs/heads/topic")));
    assert!(clues.valid());
    assert_eq!(clues.terms().collect::<Vec<_>>(), ["review_change"]);
    for prompt in [
        "Review commit topic.",
        "Do not review changes from old to topic.",
        "\"Review changes from old to topic.\"",
        "Review changes from topic to topic.",
        "Explain how to review changes from old to topic.",
    ] {
        assert!(
            extract_prompt_with_detectors(prompt, &[PromptDetector::ReviewChange]).1.review_change().is_none(),
            "{prompt}"
        );
    }
    sessions.set_review_change(&key, "/checkout", &clues);
    let ticket = sessions.ticket(&key).unwrap();
    assert!(request_for(false, &sessions, &key, "/checkout", &ticket).is_none());
    assert!(request_for(true, &sessions, &key, "/checkout", &ticket).is_some());
    assert!(request_for(true, &sessions, &key, "/sibling", &ticket).is_none());
    sessions.close_review_change(&key);
    assert!(request_for(true, &sessions, &key, "/checkout", &ticket).is_none());
    // A pending prompt cannot reopen the review after an edit in that turn.
    sessions.prompt(&key);
    sessions.set_review_change(&key, "/checkout", &clues);
    let after_edit = sessions.ticket(&key).unwrap();
    assert!(request_for(true, &sessions, &key, "/checkout", &after_edit).is_none());
    sessions.new_turn(&key);
    sessions.set_review_change(&key, "/checkout", &clues);
    assert!(request_for(true, &sessions, &key, "/checkout", &after_edit).is_none());
    let new_ticket = sessions.ticket(&key).unwrap();
    assert!(request_for(true, &sessions, &key, "/checkout", &new_ticket).is_some());
}

#[test]
fn reference_envelope_supplies_only_location_candidates() {
    let body = json!({"evidence":{"hits":[{"text": CANARY, "citation":{
        "path":CONSUMER,"start_line":4,"end_line":4}},
        {"citation":{"path":"../escape.cs","start_line":4,"end_line":4}}]}});
    let response = ControlResponse::ToolResult {
        result: json!({
            "content":[{"type":"text","text":body.to_string()}]
        }),
    };
    let sites = references(&response).unwrap();
    assert!(sites == vec![site(CONSUMER, 4)]);
}

#[test]
fn module_has_no_evaluation_repository_literals() {
    for source in [include_str!("../regression.rs"), include_str!("syntax.rs")] {
        for name in [
            "munarium",
            "MUNARIUM",
            "askthefiles",
            "ServiceWire",
            "TcpChannel",
            "CreateSocket",
        ] {
            assert!(!source.contains(name), "{name}");
        }
    }
}
