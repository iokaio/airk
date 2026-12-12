// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::{budget::StopToken, revision_history::tests::Repo};
use airk_core::agent_assist::{
    hook::{HookClient, line_sha256},
    session::{Policy, PromptFinish, PromptUpdate, TaskBoundary, TaskInstall},
};
use std::{fs, sync::atomic::AtomicBool, time::Duration};

const TARGET: &str = "src/limits.rs";
const CALLER: &str = "src/runner.rs";
const LIB: &str = "pub mod limits;\npub mod runner;\n";
const MANIFEST: &str = "[package]\nname = \"try-it\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
const BASE: &str = "pub fn limit(value: u32) -> u32 {\n    if value < 1 { return 10; }\n    0\n}\n";
const HEAD: &str = "pub fn limit(value: u32) -> u32 {\n    if value < 2 { return 10; }\n    0\n}\n";
const CALL: &str = "pub fn run() -> u32 {\n    crate::limits::limit(1)\n}\n";
const CANARY: &str = "sk_live_RegressionCanary";
const HEX_CANARY: &str = "0123456789abcdef0123456789abcdef01234567";
const WORDING: Wording = Wording {
    full: true,
    prefix: false,
    wiki: false,
    max_bytes: 4096,
};

fn put(repo: &Repo, path: &str, text: &str) {
    let path = repo.root().join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn snapshot(repo: &Repo, label: &str) -> String {
    repo.git(&["add", "."]);
    repo.commit(label)
}

fn history(lib: &str, before: &str, after: &str, callers: &[(&str, &str)]) -> (Repo, Review) {
    let repo = Repo::new();
    put(&repo, "Cargo.toml", MANIFEST);
    put(&repo, "src/lib.rs", lib);
    put(&repo, TARGET, before);
    for (path, body) in callers {
        put(&repo, path, body);
    }
    let base = snapshot(&repo, "Before");
    put(&repo, TARGET, after);
    let head = snapshot(&repo, "After");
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

fn with_scan<T>(apply: impl FnOnce(&ScanBudget<'_>, Instant) -> T) -> T {
    let cutoff = Instant::now() + Duration::from_secs(10);
    let cancelled = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&cancelled, Some(cutoff)), SCAN_LIMITS);
    apply(&scan, cutoff)
}

fn resolve(repo: &Repo, review: &Review, anchor: &Observation, refs: Vec<Site>) -> Option<String> {
    with_scan(|scan, cutoff| {
        prepare(repo.root(), review, anchor, scan, cutoff, WORDING, |name| {
            assert_eq!(name, "limit");
            Some(refs)
        })
        .map(VerifiedFact::into_text)
    })
}

#[test]
fn a_bound_rust_caller_cites_both_revisions_without_claiming_an_observation() {
    let call_with_comment = format!("{CALL}// {CANARY} {HEX_CANARY}\n");
    let (repo, review) = history(LIB, BASE, HEAD, &[(CALLER, &call_with_comment)]);
    let text = resolve(
        &repo,
        &review,
        &observed(TARGET, HEAD, 2),
        vec![site(CALLER, 2)],
    )
    .unwrap();
    assert_eq!(
        text,
        format!(
            "Caller review evidence\nBase {}: \x60src/limits.rs\x60:1-4. Changed conditional at \x60src/limits.rs\x60:2.\nHead {}: \x60src/limits.rs\x60:1-4. Changed conditional at \x60src/limits.rs\x60:2.\n- Unchanged direct caller at \x60src/runner.rs\x60:2.\nThese callers were verified from bounded index results. The list is not exhaustive.\nThe behavior difference must be established by running or reasoning about the caller. Bearing did not observe it.",
            review.0, review.1
        )
    );
    assert!(!text.contains(CANARY));
    assert!(!text.contains(HEX_CANARY));
    assert!(!text.contains("value <"));
}

#[test]
fn uncertain_module_and_assembly_identity_do_not_supply_a_caller() {
    let anchor = observed(TARGET, HEAD, 2);
    for lib in [
        "pub mod limits;\n",
        "pub mod limits;\n#[path = \"somewhere_else.rs\"]\npub mod runner;\n",
        "pub use another::limits;\npub mod runner;\n",
    ] {
        let (repo, review) = history(lib, BASE, HEAD, &[(CALLER, CALL)]);
        assert!(resolve(&repo, &review, &anchor, vec![site(CALLER, 2)]).is_none());
    }
    let (repo, review) = history(LIB, BASE, HEAD, &[(CALLER, CALL)]);
    with_scan(|scan, cutoff| {
        let anchor = observed(
            "src/Tools/Limits.cs",
            "public static int Limit() { return 2; }",
            1,
        );
        assert!(
            prepare(repo.root(), &review, &anchor, scan, cutoff, WORDING, |_| {
                panic!("unbound assembly must not search")
            })
            .is_none()
        );
    });
    assert!(
        resolve(
            &repo,
            &review,
            &anchor,
            vec![site("tests/other/src/runner.rs", 2)]
        )
        .is_none()
    );
}

#[test]
fn guarded_calls_and_renames_do_not_supply_findings() {
    let (repo, review) = history(
        LIB,
        BASE,
        HEAD,
        &[(
            CALLER,
            "pub fn run() -> u32 {\n    if false { return crate::limits::limit(1); }\n    0\n}\n",
        )],
    );
    assert!(
        resolve(
            &repo,
            &review,
            &observed(TARGET, HEAD, 2),
            vec![site(CALLER, 2)]
        )
        .is_none()
    );
    let renamed = BASE.replace("value", "input");
    let (repo, review) = history(LIB, BASE, &renamed, &[(CALLER, CALL)]);
    assert!(
        resolve(
            &repo,
            &review,
            &observed(TARGET, &renamed, 2),
            vec![site(CALLER, 2)]
        )
        .is_none()
    );
}

#[test]
fn an_over_bound_base_file_cannot_be_hidden_by_a_small_head() {
    let large_base = format!("{BASE}//{}\n", "x".repeat(128 * 1024));
    let (repo, review) = history(LIB, &large_base, HEAD, &[(CALLER, CALL)]);
    let anchor = observed(TARGET, HEAD, 2);
    with_scan(|scan, cutoff| {
        assert!(
            prepare(repo.root(), &review, &anchor, scan, cutoff, WORDING, |_| {
                panic!("over-bound base must not search")
            })
            .is_none()
        );
    });
}

#[test]
fn path_budget_includes_the_manifest_root_and_observed_file() {
    let names: Vec<_> = (0..6).map(|i| format!("src/caller_{i}.rs")).collect();
    let lib: String = (0..6).map(|i| format!("pub mod caller_{i};\n")).collect();
    let files: Vec<_> = names.iter().map(|name| (name.as_str(), CALL)).collect();
    let (repo, review) = history(&format!("pub mod limits;\n{lib}"), BASE, HEAD, &files);
    let anchor = observed(TARGET, HEAD, 2);
    let hits = || names.iter().map(|name| site(name, 2));
    let text = resolve(&repo, &review, &anchor, hits().take(5).collect()).unwrap();
    assert_eq!(text.matches("Unchanged direct caller").count(), 5);
    assert!(resolve(&repo, &review, &anchor, hits().collect()).is_none());
    assert!(resolve(&repo, &review, &anchor, vec![site(&names[0], 2); 24]).is_none());
}

#[test]
fn dirty_or_replaced_dependencies_cannot_supply_a_stale_citation() {
    let (repo, review) = history(LIB, BASE, HEAD, &[(CALLER, CALL)]);
    let anchor = observed(TARGET, HEAD, 2);
    let hits = || vec![site(CALLER, 2)];
    put(&repo, TARGET, BASE);
    assert!(resolve(&repo, &review, &anchor, hits()).is_none());
    put(&repo, TARGET, HEAD);
    put(&repo, CALLER, &format!("{CALL}// uncommitted\n"));
    assert!(resolve(&repo, &review, &anchor, hits()).is_none());
    put(&repo, CALLER, CALL);

    // Replace the observed file with identical bytes after its initial rooted
    // read. Content equality cannot stand in for identity at delivery.
    assert!(
        with_scan(|scan, cutoff| prepare(
            repo.root(),
            &review,
            &anchor,
            scan,
            cutoff,
            WORDING,
            |_| {
                fs::rename(repo.root().join(TARGET), repo.root().join("retired.rs")).unwrap();
                put(&repo, TARGET, HEAD);
                Some(hits())
            }
        ))
        .is_none()
    );
    assert!(resolve(&repo, &review, &anchor, hits()).is_some());
}

#[test]
fn the_changed_caller_is_excluded_even_when_another_one_qualifies() {
    const SECOND: &str = "src/worker.rs";
    let (repo, mut review) = history(
        &format!("{LIB}pub mod worker;\n"),
        BASE,
        HEAD,
        &[(CALLER, CALL), (SECOND, CALL)],
    );
    put(
        &repo,
        CALLER,
        &format!("{CALL}// changed across the range\n"),
    );
    review.1 = snapshot(&repo, "Change one caller");
    let text = resolve(
        &repo,
        &review,
        &observed(TARGET, HEAD, 2),
        vec![site(CALLER, 2), site(SECOND, 2)],
    )
    .unwrap();
    assert!(text.contains("src/worker.rs"));
    assert!(!text.contains(CALLER));
}

#[test]
fn rendered_paths_refuse_credential_markers() {
    let (repo, review) = history(LIB, BASE, HEAD, &[(CALLER, CALL)]);
    with_scan(|scan, cutoff| {
        let range = ReviewRange::open(repo.root(), review.selectors(), scan.token().flag(), cutoff)
            .unwrap();
        let commits = range.commits().unwrap();
        let base = Code::parse("limits", BASE, scan).unwrap();
        let head = Code::parse("limits", HEAD, scan).unwrap();
        let change = head.change_from(&base, &[2].into(), scan).unwrap();
        let caller = site(CALLER, 2);
        let exposed = site(&format!("src/{CANARY}.rs"), 2);
        assert!(text_for(&change, TARGET, &[&caller], &commits, WORDING).is_some());
        assert!(text_for(&change, &exposed.path, &[&caller], &commits, WORDING).is_none());
        assert!(text_for(&change, TARGET, &[&exposed], &commits, WORDING).is_none());
    });
}

#[test]
fn a_resolved_high_entropy_id_requires_its_commit_proof() {
    let repo = Repo::new();
    let tree = repo.git(&["write-tree"]);
    let mut parent = String::new();
    // Fixed commit bytes make the entropy control independent of wall-clock time.
    let [base, head] = ["Base", "Head"].map(|subject| {
        let body = format!(
            "tree {tree}\n{parent}author Bearing Test <bearing@example.invalid> 946684800 +0000\ncommitter Bearing Test <bearing@example.invalid> 946684800 +0000\n\n{subject}\n"
        );
        put(&repo, "commit-input", &body);
        let id = repo.git(&["hash-object", "-t", "commit", "-w", "commit-input"]);
        parent = format!("parent {id}\n");
        id
    });
    with_scan(|scan, cutoff| {
        let range =
            ReviewRange::open(repo.root(), (&base, &head), scan.token().flag(), cutoff).unwrap();
        for ((proof, id), expected) in range.commits().unwrap().into_iter().zip([base, head]) {
            assert_eq!(id, expected);
            assert_eq!(
                render_token(TokenKind::GitCommit(proof), &id)
                    .unwrap()
                    .text(),
                id
            );
            assert!(render_token(TokenKind::Value, &id).is_none());
            assert!(render_token(TokenKind::GitCommit(proof), HEX_CANARY).is_none());
        }
    });
}

#[test]
fn review_is_opt_in_root_turn_and_prompt_permit_bound() {
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "review".into(),
        agent: None,
    };
    let mut sessions = Sessions::default();
    let policy = Policy::default();
    let install = || PromptUpdate {
        policy: &policy,
        now: 1,
        ordinary_enabled: true,
        tasks: vec![TaskInstall {
            root: "/checkout",
            payload: TaskPayload::ReviewChange {
                base: "old".into(),
                head: "refs/heads/topic".into(),
            },
        }],
    };
    let permit = sessions
        .begin_hook_prompt(&key, "/checkout", &policy, 1)
        .unwrap();
    sessions.task_boundary(&key, TaskBoundary::Edit);
    assert!(sessions.finish_hook_prompt(&key, permit, install()) == PromptFinish::Ordinary);
    let ticket = sessions.ticket(&key).unwrap();
    assert!(request_for(true, &sessions, &key, "/checkout", &ticket).is_none());

    let permit = sessions
        .begin_hook_prompt(&key, "/checkout", &policy, 1)
        .unwrap();
    assert!(sessions.finish_hook_prompt(&key, permit, install()) == PromptFinish::Tasks);
    let current = sessions.ticket(&key).unwrap();
    assert!(request_for(true, &sessions, &key, "/checkout", &ticket).is_none());
    assert!(request_for(true, &sessions, &key, "/sibling", &current).is_none());
    assert!(request_for(false, &sessions, &key, "/checkout", &current).is_none());
    let (_, review) = request_for(true, &sessions, &key, "/checkout", &current).unwrap();
    assert_eq!(review.selectors(), ("old", "refs/heads/topic"));
    sessions.task_boundary(&key, TaskBoundary::Edit);
    assert!(request_for(true, &sessions, &key, "/checkout", &current).is_none());
}

#[test]
fn index_supplies_only_checked_locations_and_cannot_overrun_the_budget() {
    let reply = |items: Vec<Value>| ControlResponse::ToolResult {
        result: json!({"content": [{"type": "text", "text": json!({"evidence": {"hits": items}}).to_string()}]}),
    };
    let hit = json!({"text": CANARY, "citation": {"path": CALLER, "start_line": 2, "end_line": 2}});
    let escape = json!({"citation": {"path": "../escape.rs", "start_line": 2, "end_line": 2}});
    with_scan(|scan, _| {
        assert!(references(&reply(vec![hit.clone(), escape]), scan).unwrap() == [site(CALLER, 2)]);
        assert!(references(&reply(vec![hit; 24]), scan).is_none());
    });
    let cancelled = AtomicBool::new(true);
    let scan = ScanBudget::new(StopToken::new(&cancelled, None), SCAN_LIMITS);
    assert!(references(&reply(vec![]), &scan).is_none());
}

#[test]
fn a_reference_inside_inert_source_cannot_supply_a_live_caller() {
    let caller = concat!(
        "// crate::limits::limit(1)\n",
        "fn example() { let _ = \"crate::limits::limit(1)\"; }\n",
        "pub fn run() -> u32 { crate::limits::limit(1) }\n",
    );
    let (repo, review) = history(LIB, BASE, HEAD, &[(CALLER, caller)]);
    let anchor = observed(TARGET, HEAD, 2);
    assert!(
        resolve(
            &repo,
            &review,
            &anchor,
            vec![site(CALLER, 1), site(CALLER, 2)]
        )
        .is_none()
    );
    let fact = resolve(
        &repo,
        &review,
        &anchor,
        vec![site(CALLER, 1), site(CALLER, 2), site(CALLER, 3)],
    )
    .unwrap();
    assert!(fact.contains("Unchanged direct caller at \x60src/runner.rs\x60:3"));
    assert!(!fact.contains("\x60src/runner.rs\x60:1"));
    assert!(!fact.contains("\x60src/runner.rs\x60:2"));
}
