// SPDX-License-Identifier: Apache-2.0
//! `search --refresh` against the in-memory folder library of the management
//! tests. The expectations are written from read contract section 7: nothing
//! starts before the request and every folder are checked, and an older index
//! never answers as if it were refreshed.
use super::super::{
    super::manage::{
        Native,
        tests::{DOCS, Library, PAYMENTS, PAYMENTS_ROOT, Reply, binding, failure, job, job_row},
    },
    Pipe,
};
use super::native::{Scripted, ask, found, one_folder, refused, scripted, tree_status};
use super::*;
use crate::contract::ErrorLine;
use airk_core::{
    identity::{Incarnation, RevisionToken, Sha256Digest},
    service::{ControlMethod, ControlResponse, JobKind, JobOutcome, JobState},
};

/// One service: its folder library and its evidence reads.
struct Service {
    library: Library,
    reads: Scripted,
}

impl Pipe for &mut Service {
    fn send(&mut self, method: ControlMethod) -> Result<ControlResponse, ErrorLine> {
        // Everything before the read, so the order can be checked.
        self.library.methods.borrow_mut().push("read".into());
        (&mut self.reads).send(method)
    }

    fn native(&self) -> &dyn Native {
        &self.library
    }
}

fn publication(byte: u8) -> RevisionToken {
    RevisionToken {
        incarnation: Incarnation::from_bytes([byte; 16]),
        generation: 3,
        revision: Sha256Digest::from_bytes([byte; 32]),
    }
}

/// The written form of `publication`.
fn token(byte: &str) -> String {
    format!("airk-r1:{}:3:{}", byte.repeat(16), byte.repeat(32))
}

fn ended(byte: u8, index: &str, state: JobState, outcome: JobOutcome) -> Reply {
    let mut job = job(byte, index, state);
    job.attempts = 2;
    job.outcome = Some(outcome);
    Ok(ControlResponse::Job { job })
}

fn published(byte: u8, index: &str) -> Reply {
    let revision = Some(publication(byte));
    ended(
        byte,
        index,
        JobState::Succeeded,
        JobOutcome::Succeeded { revision },
    )
}

/// A library that accepts one job for each of `folders` and then answers
/// each wait with the next of `jobs`.
fn accepts(folders: &[(u8, &str)], jobs: impl IntoIterator<Item = Reply>) -> Library {
    let each = |reply: &dyn Fn(u8, &str) -> Reply| -> Vec<Reply> {
        folders
            .iter()
            .map(|&(byte, index)| reply(byte, index))
            .collect()
    };
    Library::new()
        .script(
            "client_request_prepare",
            each(&|byte, index| {
                Ok(ControlResponse::ClientRequestPrepared {
                    nonce: Incarnation::from_bytes([byte; 16]),
                    project: binding(index),
                    kind: JobKind::Index,
                    duplicate: false,
                })
            }),
        )
        .script(
            "client_request_submit",
            each(&|byte, index| {
                Ok(ControlResponse::Job {
                    job: job(byte, index, JobState::Pending),
                })
            }),
        )
        .script(
            "client_request_forget",
            each(&|_, _| Ok(ControlResponse::Stopping)),
        )
        .script("job", jobs)
}

fn service(library: Library, reads: impl IntoIterator<Item = Value>) -> Service {
    Service {
        library,
        reads: scripted(reads),
    }
}

/// The status before any refresh: each folder with its own publication.
fn before(folders: &[(&str, &str, &str)]) -> Value {
    let mut status = tree_status();
    status["members"] = (folders.iter())
        .map(
            |(index, name, byte)| json!({"index_id": index, "name": name, "revision": token(byte)}),
        )
        .collect();
    status
}

/// The folder tree's answer: `status` and its first row.
fn tree(status: &Value) -> Reply {
    Ok(serde_json::from_value(json!({
        "status": "location_tree",
        "reply": {
            "status": status,
            "rows": [{"at": {"index_id": PAYMENTS, "source_root_id": PAYMENTS_ROOT, "path": ""},
                "path": ".", "kind": "root", "level": 0, "children": true, "coverage": "complete"}],
            "total": {"kind": "exact", "count": 1},
        },
    }))
    .expect("a tree reply"))
}

fn error(stdout: &str) -> (Value, Value) {
    let reply = envelope(stdout);
    assert_eq!(
        (&reply["ok"], &reply["command"]),
        (&json!(false), &json!("search"))
    );
    (reply["error"].clone(), reply["data"].clone())
}

/// Every job ends before the one read, which names each job by its folder in
/// ascending order, whatever order the group lists them in.
#[test]
fn a_group_refresh_reads_once_after_every_job_and_names_them() {
    let library = accepts(
        &[(2, DOCS), (1, PAYMENTS)],
        [published(2, DOCS), published(1, PAYMENTS)],
    );
    library.members.borrow_mut().reverse();
    let mut service = service(
        library,
        [found(one_folder("current"), Vec::new(), Some("p_2"))],
    );
    let arguments = ["search", "payout", "--in", "group:Everything", "--refresh"];
    let (code, stdout, stderr) = ask(&mut service, &arguments);
    assert_eq!((code, stderr.as_str()), (0, ""), "{stdout}");
    assert!(
        stdout.contains("airk search payout --in group:Everything --continue p_2"),
        "the next page continues without another refresh: {stdout}"
    );
    let methods = service.library.methods.borrow();
    let work: Vec<&str> = (methods.iter().map(String::as_str))
        .filter(|method| !["catalog_page", "request_epoch"].contains(method))
        .collect();
    assert_eq!(
        work,
        [
            "location_tree",
            "client_request_prepare",
            "client_request_prepare",
            "client_request_submit",
            "client_request_forget",
            "client_request_submit",
            "client_request_forget",
            "job",
            "job",
            "read",
        ]
    );
    assert_eq!(service.reads.sent.len(), 1);
    let sent = serde_json::to_value(&service.reads.sent[0]).unwrap();
    assert_eq!(
        sent["base"],
        json!({"kind": "named", "name": "group:Everything"})
    );
    assert_eq!(
        sent["refresh"],
        json!([
            {"index_id": PAYMENTS, "job_id": "01".repeat(32), "attempt": 2, "publication": token("01")},
            {"index_id": DOCS, "job_id": "02".repeat(32), "attempt": 2, "publication": token("02")},
        ])
    );
}

/// `--strict` judges the reply that came after the refresh. A finished job is
/// no excuse for an index that is not current.
#[test]
fn strict_still_judges_the_reply_after_a_refresh() {
    let library = accepts(&[(1, PAYMENTS)], [published(1, PAYMENTS)]);
    let mut service = service(library, [found(one_folder("unknown"), Vec::new(), None)]);
    let (code, stdout, _) = ask(
        &mut service,
        &[
            "search",
            "x",
            "--in",
            "Payments",
            "--refresh",
            "--strict",
            "--json",
        ],
    );
    assert_eq!(code, 1);
    assert_eq!(error(&stdout).0["code"], "strict_unmet");
}

/// What the command refuses before it starts anything. The library would
/// accept no job, so a submitted one fails the test by itself.
#[test]
fn a_refused_refresh_starts_no_job_and_reads_nothing() {
    let refusal = |library: Library, base: &str| {
        let mut service = service(library, []);
        let (code, stdout, _) = ask(
            &mut service,
            &["search", "x", "--in", base, "--refresh", "--json"],
        );
        assert_eq!(service.library.count("client_request_submit"), 0, "{base}");
        assert!(service.reads.sent.is_empty(), "{base}");
        let (error, data) = error(&stdout);
        assert!(data.get("refresh").is_none(), "{base}: {data}");
        (code, error["code"].as_str().unwrap().to_owned())
    };
    // Only `specs` of Docs is in this group.
    assert_eq!(
        refusal(Library::new(), "group:Specs"),
        (1, "partial_group".into())
    );
    assert_eq!(
        refusal(Library::new(), "folder:Nowhere"),
        (1, "scope_name_unknown".into())
    );
    // The second folder may not be refreshed, so the first is not either.
    let one = Library::new().script(
        "client_request_prepare",
        [
            Ok(ControlResponse::ClientRequestPrepared {
                nonce: Incarnation::from_bytes([1; 16]),
                project: binding(PAYMENTS),
                kind: JobKind::Index,
                duplicate: false,
            }),
            failure("client_journal_full"),
        ],
    );
    let one = one.script("client_request_forget", [Ok(ControlResponse::Stopping)]);
    assert_eq!(
        refusal(one, "group:Everything"),
        (1, "client_journal_full".into())
    );
}

/// The complete request is checked before the service is asked anything.
#[test]
fn a_request_that_no_search_would_take_is_refused_first() {
    let query = "word ".repeat(2_000);
    let mut service = service(Library::new(), []);
    let (code, stdout, _) = ask(
        &mut service,
        &["search", &query, "--in", "Payments", "--refresh", "--json"],
    );
    assert_eq!(code, 2, "{stdout}");
    assert!(service.library.methods.borrow().is_empty());
}

/// A failed job is a failure with its ID. The index from before the refresh is
/// named apart, without a claim about its freshness, and is never searched for
/// this reply. Payments has a newer publication by then: the reply still names
/// the one that it had, because the tree was read before the first job.
#[test]
fn a_failed_job_reports_the_earlier_index_apart() {
    let earlier = before(&[(PAYMENTS, "Payments", "0a"), (DOCS, "Docs", "0b")]);
    let failed = ended(
        2,
        DOCS,
        JobState::Failed,
        JobOutcome::Failed {
            code: "source_unavailable".into(),
        },
    );
    let library = accepts(
        &[(1, PAYMENTS), (2, DOCS)],
        [published(1, PAYMENTS), failed],
    )
    .script("location_tree", [tree(&earlier)]);
    let mut service = service(library, []);
    let (code, stdout, stderr) = ask(
        &mut service,
        &[
            "search",
            "x",
            "--in",
            "group:Everything",
            "--refresh",
            "--json",
        ],
    );
    assert_eq!((code, stderr.as_str()), (1, ""));
    assert!(service.reads.sent.is_empty());
    let (error, data) = error(&stdout);
    assert_eq!(error["code"], "job_failed");
    assert_eq!(error["job_id"], "02".repeat(32));
    assert_eq!(
        error["message"],
        "The job failed: source_unavailable. Nothing was searched. To search the index as it is, run the command without --refresh."
    );
    assert_eq!(data["earlier"], earlier);
    let methods = service.library.methods.borrow();
    let place = |name: &str| methods.iter().position(|method| method == name).unwrap();
    assert!(place("location_tree") < place("client_request_submit"));
    assert_eq!(service.library.count("location_tree"), 1, "{methods:?}");
    let jobs = &data["refresh"]["folders"];
    assert_eq!(jobs[1]["job"]["state"], "failed");
    assert_eq!(jobs[0]["job"]["state"], "succeeded");
    assert_eq!(
        (&jobs[1]["name"], &jobs[1]["job"]["id"]),
        (&json!("Docs"), &json!("02".repeat(32)))
    );
    assert_eq!(
        data.as_object().unwrap().len(),
        2,
        "no search field: {data}"
    );
}

/// A wait that ends leaves the job running and says how to follow it. When
/// the earlier index cannot be described, the reply claims nothing about it.
#[test]
fn a_refresh_that_outlasts_the_timeout_keeps_its_job() {
    let running = Ok(ControlResponse::Job {
        job: job(1, PAYMENTS, JobState::Running),
    });
    let library = accepts(&[(1, PAYMENTS)], [running])
        .script("location_tree", [failure("scoped_read_unavailable")]);
    let mut service = service(library, []);
    let (code, stdout, _) = ask(
        &mut service,
        &[
            "search",
            "x",
            "--in",
            "Payments",
            "--refresh",
            "--timeout",
            "1ms",
            "--json",
        ],
    );
    assert_eq!(code, 1);
    assert!(service.reads.sent.is_empty());
    let (error, data) = error(&stdout);
    assert_eq!(
        (&error["code"], &error["retryable"]),
        (&json!("job_wait_timeout"), &json!(true))
    );
    assert_eq!(error["job_id"], "01".repeat(32));
    assert_eq!(error["hint"], format!("airk job wait {}", "01".repeat(32)));
    assert_eq!(
        data,
        json!({"refresh": {"folders": [{"index_id": PAYMENTS, "name": "Payments",
            "job": job_row(1, PAYMENTS, "running"), "request_nonce": "01".repeat(16)}]}})
    );
}

/// Without `--in`, the base of the read itself is refreshed: the tree says
/// what the working directory selects.
#[test]
fn the_working_directory_names_the_folders_to_refresh() {
    let library = accepts(&[(1, PAYMENTS)], [published(1, PAYMENTS)])
        .script("location_tree", [tree(&tree_status())]);
    let mut service = service(library, [found(one_folder("current"), Vec::new(), None)]);
    let (code, _, stderr) = ask(&mut service, &["search", "x", "--refresh"]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let sent = serde_json::to_value(&service.reads.sent[0]).unwrap();
    assert_eq!(sent["base"]["kind"], "workspace");
    assert_eq!(sent["refresh"][0]["index_id"], PAYMENTS);
    assert_eq!(service.library.count("location_tree"), 1);

    // The same tree is the earlier index when the job fails.
    let earlier = before(&[(PAYMENTS, "Payments", "0a")]);
    let failed = ended(
        1,
        PAYMENTS,
        JobState::Failed,
        JobOutcome::Failed {
            code: "source_unavailable".into(),
        },
    );
    let library = accepts(&[(1, PAYMENTS)], [failed]).script("location_tree", [tree(&earlier)]);
    let mut service = self::service(library, []);
    let (code, stdout, _) = ask(&mut service, &["search", "x", "--refresh", "--json"]);
    assert_eq!(code, 1);
    assert_eq!(error(&stdout).1["earlier"], earlier);
    assert_eq!(service.library.count("location_tree"), 1);

    // A saved default of several folders and groups is no single base.
    let mut several = tree_status();
    several["scope"] = "selection".into();
    let library = Library::new().script("location_tree", [tree(&several)]);
    let mut service = self::service(library, []);
    let (code, stdout, _) = ask(&mut service, &["search", "x", "--refresh", "--json"]);
    assert_eq!(code, 2);
    assert_eq!(error(&stdout).0["code"], "refresh_refused");
    assert_eq!(
        service.library.methods.borrow().as_slice(),
        ["location_tree"]
    );
}

/// The folders changed between the jobs and the read. The refusal stays the
/// service's own and keeps the finished jobs.
#[test]
fn a_read_refused_after_the_refresh_keeps_its_jobs() {
    let library = accepts(&[(1, PAYMENTS)], [published(1, PAYMENTS)]);
    let mut service = service(
        library,
        [refused(json!({"code": "scoped_read_unavailable",
            "message": "the selection is no longer available", "retryable": false}))],
    );
    let (code, stdout, _) = ask(
        &mut service,
        &["search", "x", "--in", "Payments", "--refresh", "--json"],
    );
    assert_eq!(code, 1);
    let (error, data) = error(&stdout);
    assert_eq!(error["code"], "scoped_read_unavailable");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.ends_with("The folders were refreshed before this read."),
        "{message}"
    );
    assert_eq!(data["refresh"]["folders"][0]["job"]["id"], "01".repeat(32));
}

/// Success without a publication proves nothing to read.
#[test]
fn a_job_without_its_publication_is_not_a_refresh() {
    let silent = ended(
        1,
        PAYMENTS,
        JobState::Succeeded,
        JobOutcome::Succeeded { revision: None },
    );
    let mut service = service(accepts(&[(1, PAYMENTS)], [silent]), []);
    let (code, stdout, _) = ask(
        &mut service,
        &["search", "x", "--in", "Payments", "--refresh", "--json"],
    );
    assert_eq!(code, 8);
    assert_eq!(error(&stdout).0["code"], "invalid_native_reply");
    assert!(service.reads.sent.is_empty());
}

/// C1 / Fable B1: When `--refresh` on an explicit folder resumes a failed
/// exclusion (`Configure`, `work: applying_exclusion`) that succeeds without a
/// publication, both `search --refresh` and `map --refresh` queue one ordinary
/// `Index` with a new key within the original deadline and name that `Index`
/// job's proof in the final read.
#[test]
fn search_and_map_with_refresh_follow_up_applied_exclusion_with_ordinary_index() {
    let make_service = |read_reply: Value| {
        let mut excl_pending = job(1, PAYMENTS, JobState::Pending);
        excl_pending.kind = JobKind::Configure;
        excl_pending.work = Some(airk_core::service_progress::JobWork::ApplyingExclusion);
        excl_pending.can_stop = Some(false);
        let mut excl_done = excl_pending.clone();
        excl_done.state = JobState::Succeeded;
        excl_done.attempts = 1;
        excl_done.outcome = Some(JobOutcome::Succeeded { revision: None });

        let idx_pending = job(2, PAYMENTS, JobState::Pending);
        let idx_done = published(2, PAYMENTS);

        let library = Library::new()
            .script("location_tree", [failure("source_policy_unavailable")])
            .script(
                "client_request_prepare",
                [
                    Ok(ControlResponse::ClientRequestPrepared {
                        nonce: Incarnation::from_bytes([1; 16]),
                        project: binding(PAYMENTS),
                        kind: JobKind::Index,
                        duplicate: false,
                    }),
                    Ok(ControlResponse::ClientRequestPrepared {
                        nonce: Incarnation::from_bytes([2; 16]),
                        project: binding(PAYMENTS),
                        kind: JobKind::Index,
                        duplicate: false,
                    }),
                ],
            )
            .script(
                "client_request_submit",
                [
                    Ok(ControlResponse::Job { job: excl_pending }),
                    Ok(ControlResponse::Job { job: idx_pending }),
                ],
            )
            .script(
                "client_request_forget",
                [
                    Ok(ControlResponse::ClientRequestForgotten {
                        nonce: Incarnation::from_bytes([1; 16]),
                        existed: true,
                    }),
                    Ok(ControlResponse::ClientRequestForgotten {
                        nonce: Incarnation::from_bytes([2; 16]),
                        existed: true,
                    }),
                ],
            )
            .script(
                "job",
                [Ok(ControlResponse::Job { job: excl_done }), idx_done],
            );

        service(library, [read_reply])
    };

    // 1. `airk search x --in Payments --refresh --json`
    let mut search_service = make_service(found(one_folder("current"), Vec::new(), None));
    let (code, stdout, _) = ask(
        &mut search_service,
        &["search", "x", "--in", "Payments", "--refresh", "--json"],
    );
    assert_eq!(code, 0, "search --refresh failed: {stdout}");
    let sent_search = serde_json::to_value(
        search_service
            .reads
            .sent
            .last()
            .expect("final search read must be sent"),
    )
    .unwrap();
    assert_eq!(
        sent_search["refresh"][0]["job_id"],
        "02".repeat(32),
        "final search read must name the follow-up Index job proof: {sent_search}"
    );
    assert_eq!(sent_search["refresh"][0]["publication"], token("02"));

    // 2. `airk map sym --in Payments --refresh --json`
    let map_reply = json!({
        "status": "evidence_read",
        "reply": {
            "status": one_folder("current"),
            "result": {
                "op": "map",
                "output": {
                    "schema": "airk.agent.related/2",
                    "targets": [],
                    "relationships": [],
                    "total": { "kind": "exact", "count": 0 },
                    "missing": [],
                    "filtered": { "hidden": 0, "roles": [] },
                    "rules": [],
                    "verification": []
                }
            },
            "context": {
                "scope": "c4".repeat(32),
                "publications": [{"index_id": PAYMENTS, "revision": token("02")}]
            }
        }
    });
    let mut map_service = make_service(map_reply);
    let (map_code, map_stdout, _) = ask(
        &mut map_service,
        &["map", "sym", "--in", "Payments", "--refresh", "--json"],
    );
    assert_eq!(map_code, 0, "map --refresh failed: {map_stdout}");
    assert_eq!(
        search_service.library.count("client_request_prepare"),
        2,
        "search must prepare a fresh key for the follow-up Index"
    );
    assert_eq!(
        map_service.library.count("client_request_prepare"),
        2,
        "map must prepare a fresh key for the follow-up Index"
    );
    let sent_map = serde_json::to_value(
        map_service
            .reads
            .sent
            .last()
            .expect("final map read must be sent"),
    )
    .unwrap();
    assert_eq!(
        sent_map["refresh"][0]["job_id"],
        "02".repeat(32),
        "final map read must name the follow-up Index job proof: {sent_map}"
    );
    assert_eq!(sent_map["refresh"][0]["publication"], token("02"));
}
