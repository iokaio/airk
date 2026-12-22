// SPDX-License-Identifier: Apache-2.0
//! The executor's pure steps, with written expectations: the merged order, the
//! reader's view of a refusal, a member's setup envelope and the byte fit.
use super::*;
use airk_core::{
    evidence_report::MAX_COVERAGE_GAPS,
    identity::{Incarnation, RevisionToken},
    index_catalog::{IndexId, SourceRootId},
    result_page::{HitKind, ResultCategory, ResultOrder},
};
use serde_json::json;

fn index(n: u8) -> IndexId {
    IndexId::from_identity(Incarnation::from_bytes([n; 16]))
}

fn root(n: u8) -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([n; 16]))
}

fn result(folder: u8, path: &str, category: ResultCategory, text: &str) -> SearchResult {
    SearchResult {
        at: Location {
            index_id: index(folder),
            source_root_id: root(folder),
            path: path.into(),
        },
        path: path.into(),
        revision: RevisionToken {
            incarnation: Incarnation::from_bytes([2; 16]),
            generation: 1,
            revision: Sha256Digest::from_bytes([3; 32]),
        },
        content_hash: Sha256Digest::from_bytes([4; 32]),
        category,
        hit: HitKind::Text,
        text: Some(text.into()),
        definition: None,
        citation: None,
        reference: None,
    }
}

fn ranked(rank: usize, result: SearchResult) -> Ranked {
    Ranked {
        score: rank_contribution(rank),
        result,
    }
}

fn paths(order: ResultOrder, mut rows: Vec<Ranked>) -> Vec<String> {
    rows.sort_by(|one, two| merged_order(order, one, two));
    rows.into_iter()
        .map(|row| format!("{}:{}", row.result.at.index_id, row.result.path))
        .collect()
}

/// Two members: Payments (1) and Exporter (2), each ranked on its own.
fn payouts() -> Vec<Ranked> {
    vec![
        ranked(
            0,
            result(1, "docs/payouts.md", ResultCategory::Documents, "payout"),
        ),
        ranked(
            1,
            result(1, "src/payout.rs", ResultCategory::Code, "payout"),
        ),
        ranked(
            0,
            result(2, "src/export.rs", ResultCategory::Code, "payout"),
        ),
        ranked(
            1,
            result(2, "tests/export.rs", ResultCategory::Tests, "payout"),
        ),
    ]
}

#[test]
fn the_payouts_search_merges_members_by_equal_weight_rank() {
    let one = "idx_01010101010101010101010101010101";
    let two = "idx_02020202020202020202020202020202";
    // Equal first ranks tie on score and continue by index; then the seconds.
    assert_eq!(
        paths(ResultOrder::Best, payouts()),
        [
            format!("{one}:docs/payouts.md"),
            format!("{two}:src/export.rs"),
            format!("{one}:src/payout.rs"),
            format!("{two}:tests/export.rs"),
        ]
    );
    // Code and tests come first together, by score, then everything else.
    assert_eq!(
        paths(ResultOrder::CodeFirst, payouts()),
        [
            format!("{two}:src/export.rs"),
            format!("{one}:src/payout.rs"),
            format!("{two}:tests/export.rs"),
            format!("{one}:docs/payouts.md"),
        ]
    );
    // Category order is the declared one: code, tests, configuration,
    // documents, misc.
    assert_eq!(
        paths(ResultOrder::Category, payouts()),
        [
            format!("{two}:src/export.rs"),
            format!("{one}:src/payout.rs"),
            format!("{two}:tests/export.rs"),
            format!("{one}:docs/payouts.md"),
        ]
    );
    // Path order compares the root, then the path by component.
    assert_eq!(
        paths(ResultOrder::Path, payouts()),
        [
            format!("{one}:docs/payouts.md"),
            format!("{one}:src/payout.rs"),
            format!("{two}:src/export.rs"),
            format!("{two}:tests/export.rs"),
        ]
    );
}

#[test]
fn a_hidden_match_changes_neither_the_order_nor_the_others_scores() {
    // A member's rank counts only what it may return, so removing a row
    // the reader may not see leaves every other row where it was.
    let visible = vec![
        ranked(0, result(1, "src/a.rs", ResultCategory::Code, "x")),
        ranked(1, result(1, "src/b.rs", ResultCategory::Code, "x")),
    ];
    assert_eq!(
        paths(ResultOrder::Best, visible),
        [
            "idx_01010101010101010101010101010101:src/a.rs",
            "idx_01010101010101010101010101010101:src/b.rs",
        ]
    );
}

#[test]
fn an_agent_sees_only_codes_that_reveal_nothing_and_never_details() {
    let owner = Reader { agent: false };
    let agent = Reader { agent: true };
    let refused = || ResolveRefused {
        code: EvidenceRefused::ScopeNameAmbiguous,
        details: Some(ErrorDetails::Candidates {
            names: vec!["folder:Payments".into()],
        }),
        target: false,
    };
    let shown = owner.resolve(refused());
    assert_eq!(shown.code, "scope_name_ambiguous");
    assert!(shown.details.is_some());
    let hidden = agent.resolve(refused());
    assert_eq!(hidden.code, "scoped_read_unavailable");
    assert!(hidden.details.is_none());
    assert_eq!(
        agent.refuse(EvidenceRefused::StaleContinuation).code,
        "stale_continuation"
    );
    assert_eq!(
        agent.refuse(EvidenceRefused::LocationNotFound).code,
        "scoped_read_unavailable"
    );
}

#[test]
fn a_member_setup_envelope_is_a_retry_or_unavailable_never_its_text() {
    let busy = json!({"structuredContent": {"error": {
        "code": "registry_busy", "retryable": true, "retry_after_ms": 250,
        "message": "C:/private/path is busy"
    }}});
    let error = member_reply(busy).unwrap_err();
    assert_eq!(
        (error.code.as_str(), error.retryable, error.retry_after_ms),
        ("registry_busy", true, Some(250))
    );
    assert!(!error.message.contains("private"));
    let refused = json!({"structuredContent": {"error": {
        "code": "scope_read_refused", "retryable": false
    }}});
    assert_eq!(
        member_reply(refused).unwrap_err().code,
        "scoped_read_unavailable"
    );
    let typed = member_reply(json!({"state": "unpublished"})).unwrap();
    assert!(matches!(typed, Ok(EvidenceMemberReply::Unpublished)));
}

/// A worker that finds the storage busy says so in the body itself, beside the
/// scope that it observed. Only the code and the delay go further.
#[test]
fn a_member_that_finds_the_storage_busy_is_a_retry() {
    let hint = |retryable: bool| {
        json!({"status": "retry", "retryable": retryable, "code": "selection_busy",
            "retry_after_ms": 25, "action": "repeat_same_request",
            "scope_observation": {"fingerprint": "private"}})
    };
    for envelope in [
        hint(true),
        json!({"isError": true, "structuredContent": hint(true)}),
        json!({"isError": true, "content": [{"type": "text", "text": hint(true).to_string()}]}),
    ] {
        let error = member_reply(envelope).unwrap_err();
        assert!(evidence_free(&error));
        assert_eq!(
            serde_json::to_value(&error).unwrap(),
            json!({"code": "selection_busy", "message": "the service is busy. Try again",
                "retryable": true, "retry_after_ms": 25})
        );
    }
    for ended in [
        hint(false),
        json!({"isError": true, "structuredContent": hint(false)}),
    ] {
        assert_eq!(
            member_reply(ended).unwrap_err().code,
            "scoped_read_unavailable"
        );
    }
}

/// A worker that used up its starts keeps its public code and guidance in the
/// native and the tool shape. It names no evidence, so it has no context.
#[test]
fn a_worker_that_cannot_start_keeps_its_code_and_guidance() {
    let envelope = json!({"isError": true, "structuredContent": {"error": {
        "code": "worker_start_exhausted", "message": "C:/private/path",
        "retryable": false, "query_submitted": false}}});
    assert_eq!(
        member_reply(envelope).unwrap().unwrap_err(),
        Silence::Exhausted
    );
    let error = exhausted();
    assert!(evidence_free(&error));
    assert_eq!(
        serde_json::to_value(&error).unwrap(),
        json!({"code": "worker_start_exhausted", "retryable": false,
            "message": "Restore access to the folder and its index storage, then use Restart project to retry. If the worker still fails to start, review its startup log."})
    );
    assert_eq!(
        tool_failure(&error)["structuredContent"],
        json!({"error": {"code": "worker_start_exhausted", "retryable": false,
            "message": "Restore access to the folder and its index storage, then use Restart project to retry. If the worker still fails to start, review its startup log.",
            "query_submitted": false}})
    );
}

/// The code answers a read only when nothing else does. A folder that did
/// answer keeps its evidence, and the one that cannot start leaves its gap.
#[test]
fn a_worker_that_cannot_start_refuses_only_a_read_without_any_answer() {
    let with = |folders: &[Result<Answered, Silence>]| {
        let mut evaluated = Evaluated::default();
        for (folder, id) in folders.iter().zip(1u8..) {
            evaluated.add(index(id), *folder);
        }
        evaluated.unanswered().map(|error| error.code)
    };
    let (exhausted, lost) = (Err(Silence::Exhausted), Err(Silence::Lost));
    let code = Some("worker_start_exhausted".to_string());
    assert_eq!(with(&[exhausted]), code);
    assert_eq!(with(&[lost, exhausted]), code);
    assert_eq!(with(&[lost]), None);
    assert_eq!(with(&[exhausted, Ok(Some(revision(1)))]), None);
    assert_eq!(with(&[exhausted, Ok(None)]), None);
    assert_eq!(with(&[]), None);
}

fn request() -> EvidenceReadRequest {
    serde_json::from_value(json!({
        "base": {"kind": "named", "name": "group:Payouts"},
        "operation": {"op": "search", "input": {"query": "payout", "limit": 8}},
        "usage_client": "cli",
        "read_attempt": {
            "schema": 1,
            "request_id": "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
            "clock": "windows_performance_counter",
            "expires_monotonic_ns": 9_000_000_000_u64,
            "remaining_ns": 5_000_000_000_u64
        }
    }))
    .unwrap()
}

struct AgentEvidenceFixture {
    source: tempfile::TempDir,
    _data: tempfile::TempDir,
    owner: airk_kernel::Kernel,
    worker: airk_kernel::Kernel,
    resolved: Resolved,
}

fn evidence_fixture(files: &[(&str, &str)], withheld: &[&str]) -> AgentEvidenceFixture {
    use airk_core::{
        index_catalog::{IndexDefinition, QueryProjectId, SourceImportState},
        location_tree::TreeRoot,
        read_scope::{EffectiveArm, EffectiveMember, EffectiveScope, ResolvedBase},
        scoped_reads::{ReadArm, SourceDescriptor},
        service::ProjectRegistration,
    };
    use airk_kernel::{Kernel, scoped_reads::SelectionReadAuthority};

    let source = airk_host::test_support::tempdir().unwrap();
    let data = airk_host::test_support::tempdir().unwrap();
    for (file, text) in files {
        std::fs::write(source.path().join(file), text).unwrap();
    }
    let owner = Kernel::open(source.path(), Some(data.path().into())).unwrap();
    owner.configure_vectors(false).unwrap();
    let source_id = root(2);
    let sources = vec![SourceDescriptor {
        source_root_id: source_id,
        original_root: owner.root().to_string_lossy().into_owned(),
    }];
    owner.observe_catalog_sources(sources.clone()).unwrap();
    owner.index().unwrap();
    let backing = ProjectRegistration::new(
        owner.root().to_string_lossy().into_owned(),
        owner.data_dir().to_string_lossy().into_owned(),
        owner.collection().into(),
    )
    .unwrap();
    let folder = index(1);
    let group = QueryProjectId::from_identity(Incarnation::from_bytes([3; 16]));
    let at = |path: &str| Location {
        index_id: folder,
        source_root_id: source_id,
        path: path.into(),
    };
    let selection = MemberSelection {
        index_id: folder,
        arms: vec![ReadArm::below(at(""))],
        exclude: Vec::new(),
        withheld: withheld.iter().map(|path| at(path)).collect(),
    };
    let grant = SelectionScopeRef {
        owner: SelectionOwnerKind::Agent,
        grant_nonce: Incarnation::from_bytes([4; 16]),
        service_instance: Incarnation::from_bytes([5; 16]),
        scope_identity: SCOPE,
        catalog_revision: CatalogRevision::INITIAL,
    };
    let worker = owner
        .with_selection_reads(SelectionReadAuthority {
            schema: SelectionReadAuthority::SCHEMA,
            backing: backing.binding,
            index_id: folder,
            project_ids: vec![group],
            selection: grant,
            arms: vec![(group, selection.arms[0].clone())],
            exclude: selection.exclude.clone(),
            withheld: selection.withheld.clone(),
            availability_revision: Some(1),
            scope: SCOPE,
            sources,
            membership_revisions: vec![(group, CatalogRevision::INITIAL)],
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: 0,
            policy_digest: None,
        })
        .unwrap();
    let effective = EffectiveMember {
        index_id: folder,
        source_revision: CatalogRevision::INITIAL,
        policy_epoch: 0,
        policy_digest: None,
        include: vec![EffectiveArm {
            at: at(""),
            repository: None,
        }],
        exclude: Vec::new(),
    };
    let resolved = Resolved {
        resolution: Resolution {
            label: "group:Payouts".into(),
            scope: EffectiveScope {
                audience: ReadAudience::Agent,
                base: ResolvedBase::Group {
                    group_id: group,
                    revision: CatalogRevision::INITIAL,
                },
                availability_revision: Some(1),
                members: vec![effective.clone()],
            },
            members: vec![ResolvedRead {
                index: IndexDefinition {
                    id: folder,
                    name: "Payouts".into(),
                    backing,
                    definition_revision: CatalogRevision::INITIAL,
                    source_revision: CatalogRevision::INITIAL,
                    policy: None,
                    tombstone: false,
                    source_import: SourceImportState::Complete,
                    description: None,
                    index_data: None,
                },
                roots: vec![TreeRoot {
                    source_root_id: source_id,
                    aliases: Vec::new(),
                }],
                base: selection.clone(),
                member: selection,
                included: Vec::new(),
                excluded: Vec::new(),
                repositories: Vec::new(),
                shown: LocationSet {
                    include: vec![airk_core::location_selection::LocationArm {
                        mode: airk_core::location_selection::LocationMode::Subtree,
                        at: at(""),
                    }],
                    exclude: Vec::new(),
                },
                effective,
            }],
            restricted: !withheld.is_empty(),
            target: None,
            unproved: Vec::new(),
        },
        scope: SCOPE,
        worker: Worker {
            reader: grant,
            namespace: grant.service_instance,
        },
        just_refreshed: false,
    };
    AgentEvidenceFixture {
        source,
        _data: data,
        owner,
        worker,
        resolved,
    }
}

#[tokio::test]
async fn a_full_agent_status_still_asks_the_worker_to_confirm_the_file() {
    use airk_core::{
        evidence_read::MIN_REPLY_BYTES,
        location_selection::{LocationArm, LocationMode},
    };

    let text = "A passage that exceeds the allowance of zero bytes.";
    let AgentEvidenceFixture {
        source,
        _data,
        owner: _owner,
        worker,
        mut resolved,
    } = evidence_fixture(
        &[("visible.md", text), ("withheld.md", text)],
        &["withheld.md"],
    );
    let folder = index(1);
    let at = |path: &str| Location {
        index_id: folder,
        source_root_id: root(2),
        path: path.into(),
    };
    let read = &mut resolved.resolution.members[0];
    let binding = read.index.backing.binding;
    read.shown.include = (0..80)
        .map(|n| LocationArm {
            mode: LocationMode::Subtree,
            at: at(&format!("padding/{n:03}-{}", "x".repeat(82))),
        })
        .collect();
    // A live source change would ordinarily produce a verification error.
    // The worker must refuse the zero allowance before that check.
    std::fs::write(
        source.path().join("visible.md"),
        "Edited after publication.",
    )
    .unwrap();
    let reader = Reader { agent: true };
    let context =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(30), Default::default());
    let mut hidden = Vec::new();
    for (path, target, code) in [
        ("withheld.md", None, "scoped_read_unavailable"),
        (
            "absent.md",
            Some(at("absent.md")),
            "scoped_read_unavailable",
        ),
        ("visible.md", Some(at("visible.md")), "invalid_arguments"),
    ] {
        resolved.resolution.target = target;
        let mut request = request();
        request.operation =
            EvidenceOperation::Read(serde_json::from_value(json!({"path":path})).unwrap());
        let EvidenceOperation::Read(input) = &request.operation else {
            unreachable!();
        };
        let digest = request.digest(&request.check().unwrap()).unwrap();
        let call = Call {
            request: &request,
            request_digest: &digest,
            reader: &reader,
            cited: None,
            max_bytes: MIN_REPLY_BYTES,
            shape: Shape::Agent,
            context: &context,
        };
        assert_eq!(
            payload_bytes(call, &resolved, &resolved.resolution.members[0], &[])
                .unwrap_err()
                .code,
            "invalid_arguments",
            "the constructed status alone exhausts the reply budget",
        );
        let mut asked = false;
        let worker = &worker;
        let failure = passage::read_with(
            call,
            &resolved,
            input,
            &mut Evaluated::default(),
            async |read: &ResolvedRead, operation: MemberOperation, evaluated: &mut Evaluated| {
                asked = true;
                assert!(matches!(
                    &operation,
                    MemberOperation::Read { request, payload_bytes: 0, .. } if request.path == path
                ));
                let worker_reply = worker
                    .scoped_evidence_member(
                        binding,
                        &call.member(&resolved, read, operation),
                        context.deadline(),
                    )
                    .unwrap();
                assert!(matches!(worker_reply, EvidenceMemberReply::Refused { .. }));
                assert!(!serde_json::to_string(&worker_reply).unwrap().contains(text));
                Ok(evaluated.answer(folder, Ok(worker_reply)))
            },
        )
        .await
        .unwrap_err();
        assert_eq!(asked, path != "withheld.md");
        assert_eq!(failure.code, code, "{path}");
        let envelope = agent::refused(*failure);
        assert!(!envelope.to_string().contains(text));
        if code == "scoped_read_unavailable" {
            hidden.push(envelope);
        }
    }
    assert_eq!(hidden[0], hidden[1]);
}

/// A page token names a selection and publications that once answered. What
/// is missing of them now has changed, unless an agent lost its access.
#[test]
fn a_resumed_search_reports_a_change_and_not_what_is_missing() {
    use airk_core::read_continuation::issue;
    let first = request();
    let digest = first.digest(&first.check().unwrap()).unwrap();
    let missing = EvidenceRefused::RepositoryNotFound;
    let (owner, agent) = (Reader { agent: false }, Reader { agent: true });
    let code = |stopped: Option<Stopped>| stopped.map(|error| error.code);
    assert_eq!(code(moved(&first, &digest, &owner, missing)), None);
    assert_eq!(code(lost(&first, &digest, &owner)), None);

    let mut resumed = request();
    resumed.continuation = Some(issue(&digest, &Sha256Digest::from_bytes([5; 32]), 8).unwrap());
    let stale = Some("stale_continuation".to_owned());
    assert_eq!(code(moved(&resumed, &digest, &owner, missing)), stale);
    assert_eq!(code(lost(&resumed, &digest, &owner)), stale);
    assert_eq!(code(lost(&resumed, &digest, &agent)), None);
    // A fault of the request stays one.
    assert_eq!(
        code(moved(
            &resumed,
            &digest,
            &owner,
            EvidenceRefused::InvalidArguments
        )),
        None
    );
    // The version and the request of the token come before its state.
    let other = Sha256Digest::from_bytes([9; 32]);
    let another = issue(&other, &Sha256Digest::from_bytes([5; 32]), 8).unwrap();
    for (token, refused) in [
        ("p_zz", "continuation_invalid"),
        (another.as_str(), "continuation_mismatch"),
    ] {
        resumed.continuation = Some(token.into());
        let refused = Some(refused.to_owned());
        assert_eq!(code(lost(&resumed, &digest, &owner)), refused);
        assert_eq!(code(moved(&resumed, &digest, &owner, missing)), refused);
    }

    let mut named = request();
    named.context = Some(ReadContext {
        scope: Sha256Digest::from_bytes([6; 32]),
        publications: Vec::new(),
    });
    let refused = lost(&named, &digest, &owner).unwrap();
    assert_eq!(refused.code, "read_context_changed");
    let what = ChangedBinding::Scope;
    assert_eq!(refused.details, Some(ErrorDetails::Changed { what }));
    // A caller may name the context of an earlier refusal. What was missing in
    // it is missing still, and the publications were compared already.
    assert_eq!(code(moved(&named, &digest, &owner, missing)), None);
}

fn reply(total: ResultTotal) -> EvidenceReadReply {
    let line = "payout ".repeat(40);
    EvidenceReadReply {
        status: ReadStatus {
            scope: "group:Payouts".into(),
            members: Vec::new(),
            selection: LocationSet {
                include: Vec::new(),
                exclude: Vec::new(),
            },
            coverage: CoverageState::Complete,
            coverage_gaps: Vec::new(),
            index_freshness: None,
            folders: Vec::new(),
        },
        result: EvidenceResult::Search(SearchOutput {
            results: (0..6)
                .map(|n| result(1, &format!("src/{n}.rs"), ResultCategory::Code, &line))
                .collect(),
            total,
            filtered: None,
            verification: Vec::new(),
        }),
        continuation: None,
        context: ReadContext {
            scope: Sha256Digest::from_bytes([13; 32]),
            publications: Vec::new(),
        },
    }
}

fn kept(reply: &EvidenceReadReply) -> usize {
    match &reply.result {
        EvidenceResult::Search(output) => output.results.len(),
        _ => 0,
    }
}

/// A page that starts at 4 under one request and state.
fn sequence(settled: bool) -> Sequence<'static> {
    const REQUEST: Sha256Digest = Sha256Digest::from_bytes([21; 32]);
    Sequence {
        request: &REQUEST,
        state: Sha256Digest::from_bytes([22; 32]),
        start: 4,
        settled,
    }
}

fn bytes(reply: &EvidenceReadReply) -> u64 {
    serde_json::to_vec(reply).unwrap().len() as u64
}

fn total(reply: &EvidenceReadReply) -> ResultTotal {
    match &reply.result {
        EvidenceResult::Search(output) => output.total,
        _ => panic!("a search"),
    }
}

#[test]
fn a_settled_page_over_the_byte_limit_ends_early_with_a_token() {
    let count = ResultTotal::Exact { count: 20 };
    let whole = bytes(&reply(count));
    let page = sequence(true);
    let fitted = fit(reply(count), whole - 300, Some(&page)).unwrap();
    assert!(bytes(&fitted) <= whole - 300);
    let left = kept(&fitted);
    assert!((1..6).contains(&left), "{left}");
    // The token names the row after the last one shown.
    let token = fitted.continuation.as_deref().expect("a token");
    assert_eq!(
        read_continuation::resume(token, page.request, &page.state, MAX_DEPTH),
        Ok(4 + left as u32)
    );
    assert_eq!(fitted.status.coverage, CoverageState::Complete);
    assert_eq!(total(&fitted), count);
}

#[test]
fn a_page_that_cannot_continue_reports_the_cut_as_a_size_gap() {
    let whole = bytes(&reply(ResultTotal::Exact { count: 6 }));
    let fitted = fit(
        reply(ResultTotal::Exact { count: 6 }),
        whole - 300,
        Some(&sequence(false)),
    )
    .unwrap();
    assert!(fitted.continuation.is_none());
    assert!((1..6).contains(&kept(&fitted)));
    assert_eq!(fitted.status.coverage, CoverageState::Partial);
    assert_eq!(fitted.status.coverage_gaps, [CoverageGap::SizeBudget {}]);
    // What was cut can no longer be reached, so the count is a lower bound.
    assert_eq!(total(&fitted), ResultTotal::AtLeast { count: 6 });
    // Not even an empty page fits.
    assert_eq!(
        fit(
            reply(ResultTotal::AtLeast { count: 6 }),
            10,
            Some(&sequence(false))
        )
        .unwrap_err()
        .code,
        "invalid_arguments"
    );
}

/// A reply with long repository names, at the smallest limit a caller may set.
fn uncertain(rows: usize, total: ResultTotal) -> EvidenceReadReply {
    let mut reply = reply(total);
    if let EvidenceResult::Search(output) = &mut reply.result {
        output.results.truncate(rows);
    }
    let mut gaps: BTreeSet<CoverageGap> = (0..200)
        .map(|n| CoverageGap::RepositoryUncertain {
            at: Location {
                index_id: index(1),
                source_root_id: root(1),
                path: format!("services/{}/{n:03}", "nested/".repeat(20)),
            },
        })
        .collect();
    gaps.insert(CoverageGap::Restricted {});
    reply.status.coverage = CoverageState::Partial;
    reply.status.coverage_gaps = gaps.into_iter().collect();
    reply
}

/// Named gaps give way before a reply is refused. A search that found nothing
/// keeps the first of them that fit, and one that found something keeps its rows.
#[test]
fn long_named_gaps_give_way_to_the_byte_limit_and_restricted_stays() {
    use airk_core::evidence_read::MIN_REPLY_BYTES;
    let none = ResultTotal::Exact { count: 0 };
    let whole = uncertain(0, none);
    assert!(bytes(&whole) > MIN_REPLY_BYTES);
    let fitted = fit(uncertain(0, none), MIN_REPLY_BYTES, Some(&sequence(true))).unwrap();
    assert!(bytes(&fitted) <= MIN_REPLY_BYTES);
    assert_eq!((kept(&fitted), total(&fitted)), (0, none));
    let gaps = &fitted.status.coverage_gaps;
    assert!(gaps.contains(&CoverageGap::Restricted {}));
    assert!(gaps.contains(&CoverageGap::SizeBudget {}));
    let named: Vec<_> = gaps
        .iter()
        .filter(|gap| matches!(gap, CoverageGap::RepositoryUncertain { .. }))
        .collect();
    assert!(!named.is_empty());
    assert!(
        named
            .iter()
            .copied()
            .eq(&whole.status.coverage_gaps[..named.len()])
    );
    // One more named gap would not have fitted.
    let next = serde_json::to_vec(&whole.status.coverage_gaps[named.len()]).unwrap();
    assert!(bytes(&fitted) + next.len() as u64 + 1 > MIN_REPLY_BYTES);
    // The same reply is cut the same way.
    let again = fit(
        uncertain(0, ResultTotal::Exact { count: 0 }),
        MIN_REPLY_BYTES,
        None,
    )
    .unwrap();
    assert_eq!(again.status, fitted.status);

    let count = ResultTotal::Exact { count: 6 };
    let fitted = fit(uncertain(6, count), MIN_REPLY_BYTES, Some(&sequence(true))).unwrap();
    assert!(bytes(&fitted) <= MIN_REPLY_BYTES);
    assert_eq!((kept(&fitted), total(&fitted)), (6, count));
    let gaps = &fitted.status.coverage_gaps;
    let named = gaps.len() - 2;
    assert_eq!(gaps[..named], whole.status.coverage_gaps[..named]);
    assert_eq!(
        gaps[named..],
        [CoverageGap::SizeBudget {}, CoverageGap::Restricted {}]
    );
}

/// With all named gaps five rows fit, and without one of them all six do. The
/// row stays and the gap goes.
#[test]
fn a_named_gap_gives_way_before_the_last_row_does() {
    let count = ResultTotal::Exact { count: 6 };
    let gap = |n: usize| CoverageGap::RepositoryUncertain {
        at: Location {
            index_id: index(1),
            source_root_id: root(1),
            path: format!("services/{}/{n}", "nested/".repeat(60)),
        },
    };
    let six = || {
        let mut six = reply(count);
        six.status.coverage = CoverageState::Partial;
        six.status.coverage_gaps = vec![gap(0), gap(1), CoverageGap::Restricted {}];
        six
    };
    let sequence = sequence(true);
    let limit = bytes(&six()) - 20;
    // The alternative that must not be chosen is a real one.
    let mut five = six();
    let EvidenceResult::Search(output) = &mut five.result else {
        panic!("a search");
    };
    output.results.truncate(5);
    five.continuation =
        Some(read_continuation::issue(sequence.request, &sequence.state, 9).unwrap());
    assert!(bytes(&five) <= limit);
    let fitted = fit(six(), limit, Some(&sequence)).unwrap();
    assert!(bytes(&fitted) <= limit);
    assert_eq!((kept(&fitted), total(&fitted)), (6, count));
    assert_eq!(fitted.continuation, None);
    assert_eq!(fitted.status.coverage, CoverageState::Partial);
    assert_eq!(
        fitted.status.coverage_gaps,
        [
            gap(0),
            CoverageGap::SizeBudget {},
            CoverageGap::Restricted {}
        ]
    );
    // One byte less than six rows without any named gap: now a row must go,
    // and every named gap has room again.
    let mut bare = six();
    bare.status.coverage_gaps = vec![CoverageGap::SizeBudget {}, CoverageGap::Restricted {}];
    let limit = bytes(&bare) - 1;
    let fitted = fit(six(), limit, Some(&sequence)).unwrap();
    assert!((1..6).contains(&kept(&fitted)));
    assert!(fitted.continuation.is_some());
    assert_eq!(total(&fitted), count);
}

/// What the old tool shapes add is exactly what the byte limit reserves.
#[test]
fn a_tool_shape_adds_the_bytes_that_were_reserved() {
    let reply = reply(ResultTotal::Exact { count: 6 });
    for (tool, schema) in [
        ("find_code", "airk.agent.find/2"),
        ("airk_related_code", "airk.agent.related/2"),
    ] {
        let mut body = serde_json::to_value(&reply).unwrap();
        body["schema"] = json!(schema);
        assert_eq!(
            serde_json::to_vec(&body).unwrap().len() as u64,
            bytes(&reply) + LegacyTool::of(tool).unwrap().shape_bytes(),
            "{tool}"
        );
    }
}

/// A resumed page shows rows only from a settled order, and a settled token
/// always has a row after it.
#[test]
fn a_page_starts_only_where_the_settled_order_has_a_row() {
    let (first, resumed) = ((false, true), (true, true));
    assert_eq!(page_of(0, 8, 20, first), Ok(0..8));
    assert_eq!(page_of(8, 8, 20, resumed), Ok(8..16));
    assert_eq!(page_of(16, 8, 20, resumed), Ok(16..20));
    // A first page may be empty, or cut.
    assert_eq!(page_of(0, 8, 0, first), Ok(0..0));
    assert_eq!(page_of(0, 8, 3, (false, false)), Ok(0..3));
    // A member stopped early: its missing rows could belong before the start,
    // also where the position itself could not be judged.
    for start in [0, 8] {
        assert_eq!(page_of(start, 8, 20, (true, false)), Ok(0..0));
    }
    // A forged position at the end, or past it.
    for start in [20, 21] {
        assert_eq!(
            page_of(start, 8, 20, resumed),
            Err(ContinuationRefused::Invalid)
        );
    }
}

/// What one member found: `hits` rows in its own order, of `total`.
fn found(folder: u8, hits: u32, total: ResultTotal, stable: bool) -> EvidenceMemberPage {
    EvidenceMemberPage {
        revision: RevisionToken {
            incarnation: Incarnation::from_bytes([2; 16]),
            generation: 1,
            revision: Sha256Digest::from_bytes([3; 32]),
        },
        freshness: FolderFreshness::unavailable(
            Some(index(folder)),
            FreshnessCoverage::Selection,
            1,
        ),
        gaps: Vec::new(),
        output: MemberOutput::Search(airk_core::evidence_read::MemberSearch {
            hits: (0..hits)
                .map(|rank| airk_core::evidence_read::MemberHit {
                    rank,
                    result: result(
                        folder,
                        &format!("src/{rank:04}.rs"),
                        ResultCategory::Code,
                        "x",
                    ),
                })
                .collect(),
            total,
            stable,
            filtered: None,
            verification: Vec::new(),
        }),
    }
}

/// The gap of a member that failed.
fn unread(folder: u8) -> CoverageGap {
    CoverageGap::MemberUnavailable {
        index_id: index(folder),
        cause: None,
    }
}

fn merged(
    start: u32,
    limit: u32,
    resumed: bool,
    members: &[Option<&EvidenceMemberPage>],
) -> Merged {
    let input: SearchInput = serde_json::from_value(json!({"query": "x", "limit": limit})).unwrap();
    let members: Vec<_> = members
        .iter()
        .zip(1..)
        .map(|(page, folder)| page.ok_or_else(|| unread(folder)))
        .collect();
    merge(&input, start, resumed, &members).unwrap()
}

/// Each member stops at the depth limit on its own, and so does what they hold
/// together: the page that reaches it says so, and no token goes past it.
#[test]
fn the_depth_limit_holds_for_the_members_together() {
    let exact = |count| ResultTotal::Exact { count };
    let (one, two) = (
        found(1, 512, exact(600), true),
        found(2, 300, exact(300), true),
    );
    let page = merged(500, 32, true, &[Some(&one), Some(&two)]);
    assert_eq!(page.output.results.len(), 12);
    assert_eq!(page.output.total, ResultTotal::AtLeast { count: 900 });
    assert_eq!(page.gaps, [CoverageGap::DepthLimit {}].into());
    assert_eq!(page.next, None);
    // The page before it continues to it, with the exact count.
    let page = merged(468, 32, true, &[Some(&one), Some(&two)]);
    assert_eq!(page.output.results.len(), 32);
    assert_eq!((page.output.total, page.next), (exact(900), Some(500)));
    assert!(page.gaps.is_empty());
    // When the bytes end the last page early, its token stays inside the limit.
    let page = merged(500, 32, true, &[Some(&one), Some(&two)]);
    let mut whole = reply(page.output.total);
    whole.result = EvidenceResult::Search(page.output);
    let sequence = Sequence {
        start: 500,
        ..sequence(true)
    };
    let limit = bytes(&whole) - 300;
    let fitted = fit(whole, limit, Some(&sequence)).unwrap();
    let shown = kept(&fitted) as u32;
    assert!((1..12).contains(&shown), "{shown}");
    assert_eq!(
        read_continuation::resume(
            fitted.continuation.as_deref().unwrap(),
            sequence.request,
            &sequence.state,
            MAX_DEPTH
        ),
        Ok(500 + shown)
    );
    // Exactly as many as the limit are all of them.
    let (one, two) = (
        found(1, 256, exact(256), true),
        found(2, 256, exact(256), true),
    );
    let page = merged(500, 32, true, &[Some(&one), Some(&two)]);
    assert_eq!(page.output.results.len(), 12);
    assert_eq!((page.output.total, page.next), (exact(512), None));
    assert!(page.gaps.is_empty());
}

/// A total is exact only for a settled order, on a first page too, and the reply
/// always says why it is partial.
#[test]
fn an_unsettled_order_has_no_exact_total_and_no_token() {
    let exact = |count| ResultTotal::Exact { count };
    let (cut, whole) = (found(1, 6, exact(6), false), found(2, 6, exact(6), true));
    let at_least = ResultTotal::AtLeast { count: 12 };
    let page = merged(0, 8, false, &[Some(&cut), Some(&whole)]);
    assert_eq!(page.output.results.len(), 8);
    assert_eq!((page.output.total, page.next), (at_least, None));
    assert_eq!(page.gaps, [CoverageGap::TimeBudget {}].into());
    assert!(!page.settled);
    let page = merged(8, 8, true, &[Some(&cut), Some(&whole)]);
    assert_eq!(page.output.results.len(), 0);
    assert_eq!((page.output.total, page.next), (at_least, None));
    assert_eq!(page.gaps, [CoverageGap::TimeBudget {}].into());
    // A member that says why keeps its own reason.
    let mut sized = found(1, 6, exact(6), false);
    sized.gaps = vec![CoverageGap::SizeBudget {}];
    let page = merged(0, 8, false, &[Some(&sized), Some(&whole)]);
    assert_eq!(page.gaps, [CoverageGap::SizeBudget {}].into());
    // A member that could not be read unsettles the order as well.
    let page = merged(0, 8, false, &[None, Some(&whole)]);
    assert_eq!(page.output.results.len(), 6);
    assert_eq!(page.output.total, ResultTotal::AtLeast { count: 6 });
    assert_eq!(page.gaps, [unread(1)].into());
    // The control: both settled.
    let one = found(1, 6, exact(6), true);
    let page = merged(0, 8, false, &[Some(&one), Some(&whole)]);
    assert_eq!((page.output.total, page.next), (exact(12), Some(8)));
    assert!(page.gaps.is_empty() && page.settled);
}

/// Only a finished search can say that the filter hid every match. The hidden
/// categories were seen, so they are told either way.
#[test]
fn only_a_finished_search_says_that_every_match_was_hidden() {
    let member = |folder, total, stable| {
        let mut page = found(folder, 0, total, stable);
        let MemberOutput::Search(search) = &mut page.output else {
            panic!("a search page");
        };
        search.filtered = Some(FilterNotice {
            hid_every_match: true,
            hidden: vec![ResultCategory::Tests],
        });
        page
    };
    let none = ResultTotal::Exact { count: 0 };
    let hidden = |second: Option<EvidenceMemberPage>| {
        let first = member(1, none, true);
        let notice = merged(0, 8, false, &[Some(&first), second.as_ref()])
            .output
            .filtered
            .unwrap();
        assert_eq!(notice.hidden, [ResultCategory::Tests]);
        notice.hid_every_match
    };
    assert!(hidden(Some(member(2, none, true))));
    assert!(hidden(Some(found(2, 0, none, true))));
    // A silent member, one that ran out of time and one that counted a part.
    assert!(!hidden(None));
    assert!(!hidden(Some(member(2, none, false))));
    assert!(!hidden(Some(found(2, 0, none, false))));
    assert!(!hidden(Some(member(
        2,
        ResultTotal::AtLeast { count: 0 },
        true
    ))));
    assert!(!hidden(Some(member(2, ResultTotal::Unknown {}, true))));
}

fn revision(generation: u64) -> RevisionToken {
    RevisionToken {
        incarnation: Incarnation::from_bytes([2; 16]),
        generation,
        revision: Sha256Digest::from_bytes([3; 32]),
    }
}

const SCOPE: Sha256Digest = Sha256Digest::from_bytes([6; 32]);

/// What the folders 1, 2 and so on answered from: a publication, none, or
/// nothing at all because the member could not be read.
fn answered(members: &[Option<Option<u64>>]) -> Evaluated {
    let mut evaluated = Evaluated::default();
    for (member, folder) in members.iter().zip(1u8..) {
        evaluated.add(
            index(folder),
            member
                .map(|generation| generation.map(revision))
                .ok_or(Silence::Lost),
        );
    }
    evaluated
}

/// The contract's order: the request, then the state, then the position. A
/// position out of range is not reported while the state is unknown or changed.
#[test]
fn a_token_is_judged_by_request_then_state_then_position() {
    let mut request = request();
    let digest = request.digest(&request.check().unwrap()).unwrap();
    let issued = answered(&[Some(Some(1))]);
    let state = sequence_state(&request.operation, &issued.context(SCOPE), None).unwrap();
    let good = read_continuation::issue(&digest, &state, 8).unwrap();
    let past = read_continuation::issue(&digest, &state, MAX_DEPTH + 1).unwrap();
    assert_eq!(start(&good, &digest, MAX_DEPTH), Ok(8));
    assert_eq!(start(&past, &digest, MAX_DEPTH), Ok(0));
    let other = Sha256Digest::from_bytes([9; 32]);
    assert_eq!(
        start(&past, &other, MAX_DEPTH),
        Err(ContinuationRefused::Mismatch)
    );
    assert_eq!(
        start("p_zz", &digest, MAX_DEPTH),
        Err(ContinuationRefused::Invalid)
    );

    let owner = Reader { agent: false };
    let mut judged = |token: &str, now: &[Option<Option<u64>>]| {
        request.continuation = Some(token.into());
        superseded(&request, &digest, SCOPE, &answered(now), &owner, None)
            .unwrap()
            .map(|refused| refused.code)
    };
    let (one, two) = (Some(Some(1)), Some(Some(2)));
    let stale = Some("stale_continuation".to_owned());
    assert_eq!(judged(&good, &[one]), None);
    assert_eq!(judged(&good, &[two]), stale);
    assert_eq!(judged(&past, &[two]), stale);
    assert_eq!(judged(&past, &[one]), Some("continuation_invalid".into()));
    // A folder without a publication has changed.
    assert_eq!(judged(&good, &[Some(None)]), stale);
    // A member that failed has not, and with it nothing is known that a state
    // or a position could be judged by.
    assert_eq!(judged(&good, &[None]), None);
    assert_eq!(judged(&past, &[None]), None);
}

/// A member that did not answer leaves the token undecided, whatever the
/// caller's context names for it. The change of another member is still one,
/// and a position is not judged in its place.
#[test]
fn a_member_without_an_answer_decides_nothing_about_a_token() {
    let mut request = request();
    let digest = request.digest(&request.check().unwrap()).unwrap();
    let issued = answered(&[Some(Some(1)), Some(Some(1))]).context(SCOPE);
    let state = sequence_state(&request.operation, &issued, None).unwrap();
    let owner = Reader { agent: false };
    for position in [8, MAX_DEPTH + 1] {
        let token = read_continuation::issue(&digest, &state, position).unwrap();
        request.continuation = Some(token);
        for named in [None, Some(issued.clone())] {
            let changed = named.is_some().then(|| "read_context_changed".to_owned());
            request.context = named;
            let judged = |now: &[Option<Option<u64>>]| {
                superseded(&request, &digest, SCOPE, &answered(now), &owner, None)
                    .unwrap()
                    .map(|refused| refused.code)
            };
            assert_eq!(judged(&[Some(Some(1)), None]), None);
            assert_eq!(judged(&[Some(Some(2)), None]), changed);
        }
    }
}

#[test]
fn an_agent_token_for_another_request_is_stale_with_a_silent_member() {
    let agent = Reader { agent: true };
    let published = answered(&[Some(Some(1)), Some(Some(1))]);
    let silent = answered(&[Some(Some(1)), None]);
    assert!(silent.state(SCOPE).is_none());
    let before = published.context(SCOPE);
    for (issued, resumed) in [
        (
            json!({"op":"search","input":{"query":"first"}}),
            json!({"op":"search","input":{"query":"second"}}),
        ),
        (
            json!({"op":"overview","input":{"focus":"locations"}}),
            json!({"op":"overview","input":{"focus":"components"}}),
        ),
    ] {
        let mut earlier = request();
        earlier.operation = serde_json::from_value(issued).unwrap();
        let earlier_digest = earlier.digest(&earlier.check().unwrap()).unwrap();
        let earlier_state = sequence_state(&earlier.operation, &before, None).unwrap();
        let mut current = request();
        current.operation = serde_json::from_value(resumed).unwrap();
        let current_digest = current.digest(&current.check().unwrap()).unwrap();
        current.continuation =
            Some(read_continuation::issue(&earlier_digest, &earlier_state, 1).unwrap());
        assert_eq!(
            superseded(&current, &current_digest, SCOPE, &silent, &agent, None)
                .unwrap()
                .unwrap()
                .code,
            "stale_continuation"
        );
        assert!(
            superseded(&earlier, &earlier_digest, SCOPE, &silent, &agent, None)
                .unwrap()
                .is_none()
        );

        let context =
            ReadAttemptContext::new(Instant::now() + Duration::from_secs(1), Default::default());
        for continuation in [current.continuation.clone(), None] {
            current.continuation = continuation;
            let call = Call {
                request: &current,
                request_digest: &current_digest,
                reader: &agent,
                cited: None,
                max_bytes: airk_core::evidence_read::MIN_REPLY_BYTES,
                shape: Shape::Agent,
                context: &context,
            };
            let withheld = Unresolved::Selection(EvidenceRefused::LocationNotFound.into());
            let absent = Unresolved::Location(EvidenceRefused::LocationNotFound.into());
            let withheld = unproven(call, withheld, false, &silent);
            let absent = unproven(call, absent, false, &silent);
            assert_eq!(withheld.code, "scoped_read_unavailable");
            assert_eq!(absent.code, "scoped_read_unavailable");
            assert_eq!(
                super::agent::refused(*withheld),
                super::agent::refused(*absent)
            );
        }
    }
}

/// A search compares the context that a caller names with each member that
/// answered, whether it answered with a page or refused. A folder that the
/// context does not name yet is no difference, and one that the search does not
/// use is.
#[test]
fn a_named_context_differs_by_what_the_members_answered_from() {
    let owner = Reader { agent: false };
    let mut request = request();
    let digest = request.digest(&request.check().unwrap()).unwrap();
    let mut changed = |sent: &[Option<Option<u64>>], now: &[Option<Option<u64>>]| {
        request.context = Some(answered(sent).context(SCOPE));
        let refused = superseded(&request, &digest, SCOPE, &answered(now), &owner, None).unwrap();
        refused.is_some_and(|refused| {
            assert_eq!(refused.code, "read_context_changed");
            let what = ChangedBinding::Publication;
            assert_eq!(refused.details, Some(ErrorDetails::Changed { what }));
            true
        })
    };
    let (one, two, unpublished, unread) = (Some(Some(1)), Some(Some(2)), Some(None), None);
    assert!(!changed(&[one, two], &[one, two]));
    assert!(changed(&[one, two], &[one, one]));
    assert!(changed(&[one, two], &[one, unpublished]));
    // A member that was unread and is published now.
    assert!(changed(&[one, unread], &[one, two]));
    assert!(changed(&[one, unpublished], &[one, two]));
    assert!(!changed(&[one, unread], &[one, unpublished]));
    // A transient failure of a member says nothing, and does not hide another
    // member's change.
    assert!(!changed(&[one, two], &[one, unread]));
    assert!(changed(&[one, two], &[two, unread]));
    // A folder that the context does not name yet is not bound.
    assert!(!changed(&[one], &[one, two]));
    assert!(!changed(&[], &[one]));
    assert!(changed(&[one], &[two, two]));
    // One that the search does not use is a difference, also when unread then.
    assert!(changed(&[one, two], &[one]));
    assert!(changed(&[one, unread], &[one]));
}

/// A document read is bound to the folder that it reads, and names only it.
/// The entries of other folders are ignored, moved or not, and so is a folder
/// that the context does not name yet.
#[test]
fn a_document_read_is_compared_with_the_folder_that_it_reads() {
    let mut request = request();
    request.operation = EvidenceOperation::Read(
        serde_json::from_value(serde_json::json!({"path": "docs/plan.md"})).unwrap(),
    );
    let digest = request.digest(&request.check().unwrap()).unwrap();
    // The document is in folder 2.
    let mut judged = |sent: &[Option<Option<u64>>], now: &[Option<Option<u64>>]| {
        request.context = Some(answered(sent).context(SCOPE));
        let own = answered(now).of(index(2));
        let judge = |agent| {
            superseded(&request, &digest, SCOPE, &own, &Reader { agent }, None)
                .unwrap()
                .map(|refused| refused.code)
        };
        let named: Vec<_> = own
            .context(SCOPE)
            .publications
            .iter()
            .map(|publication| publication.index_id)
            .collect();
        assert_eq!(named, [index(2)]);
        assert_eq!(judge(true), judge(false));
        judge(false)
    };
    let (one, two) = (Some(Some(1)), Some(Some(2)));
    let changed = Some("read_context_changed".to_owned());
    assert_eq!(judged(&[one, one], &[one, one]), None);
    // Another folder moved, or was not asked.
    assert_eq!(judged(&[one, one], &[two, one]), None);
    assert_eq!(judged(&[one, one], &[None, one]), None);
    // Its own folder moved, or has its first publication.
    assert_eq!(judged(&[one, one], &[one, two]), changed);
    assert_eq!(judged(&[one, Some(None)], &[one, one]), changed);
    // Its own folder is not named.
    assert_eq!(judged(&[one], &[two, one]), None);
    assert_eq!(judged(&[], &[one, two]), None);
}

/// The context names every member in order, without a publication for one that
/// has none or gave no answer. Only the folder's own words say that it has none.
#[test]
fn an_outcome_names_every_member_in_order() {
    let evaluated = answered(&[Some(Some(1)), Some(None), None]);
    assert!(evaluated.unpublished());
    assert!(!answered(&[Some(Some(1)), None]).unpublished());
    let context = evaluated.context(SCOPE);
    context.validate().unwrap();
    let named: Vec<_> = context
        .publications
        .iter()
        .map(|publication| (publication.index_id, publication.revision))
        .collect();
    assert_eq!(
        named,
        [
            (index(1), Some(revision(1))),
            (index(2), None),
            (index(3), None)
        ]
    );
}

/// A folder can answer twice, for a proof and for the operation. One that then
/// falls silent keeps the publication that its proof rests on, and leaves a
/// token undecided. One that answered from two publications says so.
#[test]
fn a_folder_that_answers_twice_answers_from_one_publication() {
    let one = answered(&[Some(Some(1))]);
    let again = |mut now: Evaluated, answer: Option<Option<u64>>| {
        let next = answered(&[answer]).folders.remove(&index(1)).unwrap();
        now.add(index(1), next.answered.ok_or(Silence::Lost));
        now
    };
    let silent = again(one.clone(), None);
    assert!(silent.silent() && !silent.mixed);
    assert_eq!(silent.context(SCOPE), one.context(SCOPE));
    assert!(silent.state(SCOPE).is_none());
    let same = again(silent, Some(Some(1)));
    assert!(!same.silent() && !same.mixed);
    assert!(same.state(SCOPE).is_some());
    for other in [Some(Some(2)), Some(None)] {
        assert!(again(one.clone(), other).mixed, "{other:?}");
    }
}

#[test]
fn a_mixed_map_refuses_an_agent_before_comparing_its_page() {
    let mut request = request();
    request.operation = serde_json::from_value(json!({
        "op":"map",
        "input":{"subject":{"kind":"target","target":"Cargo.toml"}}
    }))
    .unwrap();
    let digest = request.digest(&request.check().unwrap()).unwrap();
    let state = answered(&[Some(Some(1)), Some(Some(3))]);
    let mut mixed = state.clone();
    let newer = answered(&[Some(Some(2))]);
    mixed.add(
        index(1),
        newer.folders[&index(1)].answered.ok_or(Silence::Lost),
    );
    assert!(mixed.mixed);
    request.continuation =
        Some(read_continuation::issue(&digest, &Sha256Digest::from_bytes([8; 32]), 1).unwrap());
    let context =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(1), Default::default());
    for (agent, expected) in [
        (true, "scoped_read_unavailable"),
        (false, "stale_continuation"),
    ] {
        let reader = Reader { agent };
        let call = Call {
            request: &request,
            request_digest: &digest,
            reader: &reader,
            cited: None,
            max_bytes: airk_core::evidence_read::MIN_REPLY_BYTES,
            shape: if agent { Shape::Agent } else { Shape::Native },
            context: &context,
        };
        assert!(map::one_publication(call, &state).is_ok());
        assert_eq!(
            map::one_publication(call, &mixed).unwrap_err().code,
            expected
        );
    }
}

#[tokio::test]
async fn map_refuses_a_mixed_publication_before_checking_the_agent_page() {
    let fixture = evidence_fixture(&[("visible.rs", "pub fn target() {}")], &[]);
    let map_request = |target: &str| {
        let mut request = request();
        request.operation = serde_json::from_value(json!({
            "op": "map",
            "input": {"subject": {"kind": "target", "target": target}}
        }))
        .unwrap();
        request
    };
    let other = map_request("other.rs");
    let other_digest = other.digest(&other.check().unwrap()).unwrap();
    let mut request = map_request("visible.rs");
    let request_digest = request.digest(&request.check().unwrap()).unwrap();
    assert_ne!(other_digest, request_digest);
    let state = Sha256Digest::from_bytes([8; 32]);
    let token = read_continuation::issue(&other_digest, &state, 1).unwrap();
    assert!(matches!(
        read_continuation::position(&token, &request_digest),
        Err(ContinuationRefused::Mismatch),
    ));
    request.continuation = Some(token);
    let context =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(30), Default::default());
    let call = Call {
        request: &request,
        request_digest: &request_digest,
        reader: &Reader { agent: true },
        cited: None,
        max_bytes: airk_core::evidence_read::MIN_REPLY_BYTES,
        shape: Shape::Agent,
        context: &context,
    };
    let EvidenceOperation::Map(input) = &request.operation else {
        panic!("expected a map");
    };
    let mut earlier = answered(&[Some(Some(1))]);
    let resolved = &fixture.resolved;

    let failure = map::map(
        map::MemberReader::Fixture(&fixture.worker),
        call,
        resolved,
        input,
        &mut earlier,
    )
    .await
    .unwrap_err();
    assert!(
        earlier.mixed,
        "the worker answered from a later publication"
    );
    assert_eq!(failure.code, "scoped_read_unavailable");
}

#[tokio::test]
async fn a_changed_shared_citation_is_refused_like_a_removed_file() {
    async fn read(
        fixture: &mut AgentEvidenceFixture,
        arguments: Value,
        expected: Option<EvidenceRefused>,
    ) -> std::result::Result<EvidenceReadReply, Stopped> {
        let mut request = request();
        request.operation =
            serde_json::from_value(json!({"op": "read", "input": arguments})).unwrap();
        let EvidenceOperation::Read(input) = &request.operation else {
            panic!("expected a source read");
        };
        let cited = input
            .reference
            .as_deref()
            .map(|reference| EvidenceReference::parse(reference).unwrap());
        fixture.resolved.resolution.target = Some(match &cited {
            Some(cited) => cited.at.clone(),
            None => Location {
                index_id: index(1),
                source_root_id: root(2),
                path: input.path.clone().unwrap(),
            },
        });
        let digest = request.digest(&request.check().unwrap()).unwrap();
        let context =
            ReadAttemptContext::new(Instant::now() + Duration::from_secs(30), Default::default());
        let call = Call {
            request: &request,
            request_digest: &digest,
            reader: &Reader { agent: true },
            cited: cited.as_ref(),
            max_bytes: airk_core::evidence_read::MIN_REPLY_BYTES,
            shape: Shape::Agent,
            context: &context,
        };
        let resolved = &fixture.resolved;
        let worker = &fixture.worker;
        passage::read_with(
            call,
            resolved,
            input,
            &mut Evaluated::default(),
            async |read: &ResolvedRead, operation, evaluated: &mut Evaluated| {
                let reply = worker
                    .scoped_evidence_member(
                        read.index.backing.binding,
                        &call.member(resolved, read, operation),
                        context.deadline(),
                    )
                    .unwrap();
                match expected {
                    Some(wanted) => assert!(
                        matches!(reply, EvidenceMemberReply::Refused { code, .. } if code == wanted),
                        "{reply:?}",
                    ),
                    None => assert!(matches!(reply, EvidenceMemberReply::Page(_)), "{reply:?}"),
                }
                Ok(evaluated.answer(read.index.id, Ok(reply)))
            },
        )
        .await
    }

    let mut fixture = evidence_fixture(
        &[
            ("visible.rs", "pub fn original() {}"),
            ("remaining.rs", "pub fn remaining() {}"),
        ],
        &[],
    );
    let path = fixture.source.path().join("visible.rs");
    let original = read(&mut fixture, json!({"path":"visible.rs"}), None)
        .await
        .unwrap();
    let EvidenceResult::Read(source) = original.result else {
        panic!("expected a passage");
    };
    let ReadOutput::Code(code) = *source else {
        panic!("expected cited source lines");
    };
    let reference = code.reference.expect("the original passage has a citation");
    let arguments = json!({"ref":reference});
    read(&mut fixture, arguments.clone(), None).await.unwrap();

    std::fs::write(&path, "pub fn changed() {}").unwrap();
    fixture.owner.index().unwrap();
    read(&mut fixture, json!({"path":"visible.rs"}), None)
        .await
        .unwrap();
    let changed = read(
        &mut fixture,
        arguments.clone(),
        Some(EvidenceRefused::ReferenceChanged),
    )
    .await
    .unwrap_err();

    std::fs::remove_file(path).unwrap();
    fixture.owner.index().unwrap();
    let removed = read(
        &mut fixture,
        arguments,
        Some(EvidenceRefused::ReferenceNotFound),
    )
    .await
    .unwrap_err();
    assert_eq!(changed.code, "scoped_read_unavailable");
    assert_eq!(agent::refused(*changed), agent::refused(*removed));
}

/// One look at a folder that contradicted the index stays the word on it for
/// the whole reply: a later look, at other files, does not take it back.
#[test]
fn a_folder_that_was_not_current_once_stays_so_in_one_reply() {
    let state = |state: &str, checked: u64| -> FolderFreshness {
        serde_json::from_value(json!({
            "index_id": index(1), "describes": "folder", "state": state, "checked_unix_ms": checked,
        }))
        .unwrap()
    };
    let mut evaluated = Evaluated::default();
    let mut told = |folder: u8, mut found: FolderFreshness| {
        evaluated.keep_contradiction(index(folder), &mut found);
        found
    };
    assert_eq!(told(1, state("current", 1)), state("current", 1));
    assert_eq!(
        told(1, state("changes_detected", 2)),
        state("changes_detected", 2)
    );
    assert_eq!(told(1, state("current", 3)), state("changes_detected", 2));
    // Another state is news, and the first one is what a later `current` keeps.
    assert_eq!(told(1, state("refreshing", 4)), state("refreshing", 4));
    assert_eq!(told(1, state("current", 5)), state("changes_detected", 2));
    // Another folder has its own word.
    assert_eq!(told(2, state("current", 6)), state("current", 6));
}

/// The query of a worker with every field of its envelope at its longest.
fn frame(member: EvidenceMember) -> std::io::Result<usize> {
    let digest = Sha256Digest::from_bytes([0xab; 32]);
    let query: airk_host::project_protocol::Query = serde_json::from_value(json!({
        "read_attempt": {
            "schema": u32::MAX,
            "request_id": Incarnation::from_bytes([0xab; 16]),
            "clock": ReadClock::WindowsPerformanceCounter,
            "expires_monotonic_ns": u64::MAX,
            "remaining_ns": u64::MAX,
            "native_retry_expires_monotonic_ns": u64::MAX,
        },
        "frontend": null,
        "tool": "",
        "arguments": {},
        "native": NativeRead::EvidenceRead(Box::new(member)),
        "status_receipt": {
            "schema": "airk.status.receipt/2", "read_scope": digest, "freshness": digest,
            "discovery_readiness": digest, "discovery_observation": digest, "indexing": digest,
        },
    }))
    .unwrap();
    let mut sent = Vec::new();
    airk_ipc::frame::write_frame(&mut sent, &query)?;
    Ok(sent.len())
}

/// The room of a selection is what the real frame has left. A question list
/// that `batches` admits goes through it, and a selection without any room is
/// known before a session opens for it.
#[test]
fn every_batch_that_has_room_fits_into_the_real_frame() {
    use airk_core::{
        change_map::member::{MapLookup, MemberMapAsk, batches},
        scoped_reads::ReadArm,
    };
    let place = |n: usize| Location {
        index_id: index(1),
        source_root_id: root(1),
        path: format!("{n:04}/{}", "x".repeat(200)),
    };
    let member = |excluded: usize, lookups: Vec<MapLookup>| EvidenceMember {
        audience: ReadAudience::Owner,
        index_id: index(1),
        roots: vec![airk_core::location_tree::TreeRoot {
            source_root_id: root(1),
            aliases: Vec::new(),
        }],
        selection: MemberSelection {
            index_id: index(1),
            arms: vec![ReadArm::below(Location {
                path: String::new(),
                ..place(0)
            })],
            exclude: (0..excluded).map(place).collect(),
            withheld: Vec::new(),
        },
        included: Vec::new(),
        excluded: Vec::new(),
        repositories: Vec::new(),
        refresh: None,
        operation: MemberOperation::Map(Box::new(MemberMapAsk {
            lookups,
            checks: Vec::new(),
        })),
    };
    let question = |bytes: usize| MapLookup::Path {
        path: "y".repeat(bytes),
        line: None,
        max: u32::MAX,
    };
    let (mut small, mut refused) = (false, false);
    for excluded in (0..=240).step_by(8) {
        let Some(room) = room(member(excluded, Vec::new())) else {
            refused = true;
            continue;
        };
        assert!(!refused, "a longer selection has no more room");
        small |= room < 4_096;
        // Short questions, and one that alone is as long as the room.
        let asked = [vec![question(300); 400], vec![question(room)]].concat();
        let (sent, unsent) = batches(asked, usize::MAX, room).unwrap();
        assert_eq!(unsent.len(), 1, "the longest question is a cut");
        assert_eq!(sent.iter().map(Vec::len).sum::<usize>(), 400);
        for lookups in sent {
            let bytes = frame(member(excluded, lookups)).expect("the frame holds the batch");
            assert!(bytes <= MAX_FRAME_BYTES + 4);
        }
    }
    assert!(small && refused, "the selections reach the end of the room");
}

/// While a selection is being proved, only the folders asked so far can have
/// moved away from what the caller names.
#[test]
fn a_named_context_is_compared_with_the_folders_that_proved_the_selection() {
    let sent = answered(&[Some(Some(1)), Some(Some(1)), Some(None)]).context(SCOPE);
    let moved = |now: &[Option<Option<u64>>]| answered(now).moved(&sent);
    assert!(!moved(&[]));
    assert!(!moved(&[Some(Some(1))]));
    assert!(!moved(&[None, Some(Some(1))]));
    assert!(moved(&[None, Some(Some(2))]));
    assert!(moved(&[None, None, Some(Some(1))]));
}

/// A selection or path that does not resolve. A search reports a change of any
/// folder first. A document read reports only one of the folder that it is
/// about, and without such a folder the resolver's refusal stands.
#[test]
fn an_unresolved_read_is_compared_with_the_folder_that_it_is_about() {
    let context =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(60), Default::default());
    let mut read = request();
    read.operation =
        EvidenceOperation::Read(serde_json::from_value(json!({"path": "docs/plan.md"})).unwrap());
    let sent = answered(&[Some(Some(1)), Some(Some(1))]).context(SCOPE);
    let judged = |request: &EvidenceReadRequest, about| {
        let mut request = request.clone();
        request.context = Some(sent.clone());
        let digest = request.digest(&request.check().unwrap()).unwrap();
        let reader = Reader { agent: false };
        let call = Call {
            request: &request,
            request_digest: &digest,
            reader: &reader,
            max_bytes: 65_536,
            shape: Shape::Native,
            context: &context,
            cited: None,
        };
        // Folder 2 moved.
        let mut now = answered(&[Some(Some(1)), Some(Some(2))]);
        now.about = about;
        let missing = || ResolveRefused {
            code: EvidenceRefused::LocationNotFound,
            details: None,
            target: false,
        };
        let codes = [
            Unresolved::Selection(missing()),
            Unresolved::Location(missing()),
        ]
        .map(|refused| unproven(call, refused, false, &now).code);
        assert_eq!(codes[0], codes[1]);
        codes[0].clone()
    };
    assert_eq!(judged(&read, None), "location_not_found");
    assert_eq!(judged(&read, Some(index(1))), "location_not_found");
    assert_eq!(judged(&read, Some(index(2))), "read_context_changed");
    assert_eq!(judged(&request(), None), "read_context_changed");
}

/// Only the owner learns that a folder has no index yet, and only from the
/// folder itself. A worker that failed proves nothing about its index.
#[test]
fn a_folder_is_not_indexed_only_for_the_owner_and_in_its_own_words() {
    let mut now = answered(&[Some(None), None, Some(None)]);
    now.add(index(3), Err(Silence::Lost));
    let gap = |folder, agent| match now.unread(index(folder), &Reader { agent }) {
        CoverageGap::MemberUnavailable { index_id, cause } => {
            assert_eq!(index_id, index(folder));
            cause
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(gap(1, false), Some(UnavailableCause::NotIndexed));
    for (folder, agent) in [(1, true), (2, false), (2, true), (3, false), (3, true)] {
        assert_eq!(gap(folder, agent), None, "{folder} {agent}");
    }
}

/// T10's guidance reaches the caller, and names no path.
#[test]
fn a_document_refusal_keeps_its_guidance() {
    use airk_core::agent_assist::tools::AgentToolErrorCode;
    for (code, name, retryable, message) in [
        (
            AgentToolErrorCode::Stale,
            "stale",
            true,
            "The document or continuation is stale. Refresh the index or restart the read.",
        ),
        (
            AgentToolErrorCode::SourceMissing,
            "source_missing",
            false,
            "The source is no longer at its indexed path. Refresh the index.",
        ),
    ] {
        let refused = document_refused(code);
        assert_eq!(
            (refused.code.as_str(), refused.retryable),
            (name, retryable)
        );
        assert_eq!(refused.message, message);
        assert_eq!((&refused.details, &refused.context), (&None, &None));
        let shown = tool_failure(&refused);
        assert_eq!(shown["structuredContent"]["error"]["message"], message);
    }
}

/// The name alone decides that a format is unsupported, so an agent is told so
/// only of a file that is proved inside its selection. Any other name gets the
/// refusal of a withheld path.
#[test]
fn an_agent_hears_of_a_format_only_for_a_file_it_may_read() {
    use airk_core::agent_assist::tools::AgentToolErrorCode;
    let (owner, agent) = (Reader { agent: false }, Reader { agent: true });
    let format = AgentToolErrorCode::UnsupportedFormat;
    let named = document_refused(format);
    assert_eq!(named.code, "unsupported_format");
    for known in [true, false] {
        assert_eq!(owner.document(format, known), named);
    }
    assert_eq!(agent.document(format, true), named);
    let withheld = agent.refuse(EvidenceRefused::LocationNotFound);
    assert_eq!(agent.document(format, false), withheld);
}

/// Only a refusal without evidence skips the check of its publication.
#[test]
fn every_refusal_decided_from_evidence_is_held_to_its_publication() {
    for refused in [
        EvidenceRefused::LocationNotFound,
        EvidenceRefused::StaleContinuation,
        EvidenceRefused::ReadContextChanged,
        EvidenceRefused::InvalidArguments,
    ] {
        assert!(!evidence_free(&refused.error()), "{refused:?}");
    }
    assert!(evidence_free(
        &EvidenceRefused::ScopedReadUnavailable.error()
    ));
    assert!(evidence_free(&EvidenceRefused::ReadAttemptExpired.error()));
}

/// An attempt is judged and built from one sample. The host clock is the
/// service's own, so its failure is not the caller's fault. An attempt that the
/// judgement refuses is.
#[test]
fn a_clock_failure_is_unavailable_and_a_bad_attempt_is_invalid() {
    let samples = std::cell::Cell::new(0);
    let judged = |attempt, clock: Result<u64>| {
        samples.set(0);
        let answer = sampled(attempt, "find_code", || {
            samples.set(samples.get() + 1);
            clock
        });
        assert_eq!(samples.get(), 1);
        answer
    };
    let second = Duration::from_secs(1).as_nanos() as u64;
    let attempt = ReadAttemptBudget {
        schema: 1,
        request_id: Incarnation::from_bytes([10; 16]),
        clock: HOST_CLOCK,
        expires_monotonic_ns: 90 * second,
        remaining_ns: 60 * second,
        native_retry_expires_monotonic_ns: None,
    };
    let code = |answer: Result<ReadAttemptContext, Stopped>| answer.err().unwrap().code;
    let before = Instant::now();
    // The tick that judged the attempt is also the one that it is built from.
    let read = judged(attempt, Ok(80 * second)).ok().unwrap();
    assert!(read.deadline() >= before + Duration::from_secs(10));
    assert!(read.deadline() <= Instant::now() + Duration::from_secs(10));
    assert_eq!(
        code(judged(attempt, Err(anyhow::anyhow!("no counter")))),
        "scoped_read_unavailable"
    );
    let malformed = ReadAttemptBudget {
        schema: 2,
        ..attempt
    };
    assert_eq!(code(judged(malformed, Ok(second))), "invalid_arguments");
}

/// The attempt of a request, with the real clock: whole, malformed and over.
#[test]
fn an_attempt_is_judged_once_against_this_host() {
    let context =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(60), Default::default());
    let mut asked = request();
    asked.read_attempt =
        airk_host::read_attempt::encode(&context, Incarnation::from_bytes([10; 16])).unwrap();
    let read = read_context(&asked).ok().unwrap();
    assert!(read.deadline() <= context.deadline() + Duration::from_millis(1));
    let mut malformed = asked.clone();
    malformed.read_attempt.schema = 2;
    let mut long = asked.clone();
    long.read_attempt.remaining_ns = Duration::from_secs(126).as_nanos() as u64;
    let mut over = asked;
    over.read_attempt.expires_monotonic_ns = 1;
    for (request, code) in [
        (malformed, "invalid_arguments"),
        (long, "invalid_arguments"),
        (over, "read_attempt_expired"),
    ] {
        assert_eq!(read_context(&request).err().unwrap().code, code);
    }
}

/// The old tools end at their operation's own limit, or at the caller's when
/// that is earlier, from the first step of the entry.
#[test]
fn an_old_tool_call_has_its_operations_time_limit_from_its_entry() {
    let before = Instant::now();
    let deadline = |tool: &str| tools_call::read_context(tool, None).unwrap().deadline();
    let limit = Duration::from_secs(120);
    for tool in ["find_code", "airk_find_code"] {
        let deadline = deadline(tool);
        assert!(deadline >= before + limit, "{tool}");
        assert!(deadline <= Instant::now() + limit, "{tool}");
    }
    assert!(deadline("read_document") <= Instant::now() + Duration::from_secs(5));
    // Another tool keeps its transport's allowance.
    assert!(deadline("airk_search") > Instant::now() + limit);
    let near = ReadAttemptContext::new(before + Duration::from_secs(1), Default::default());
    assert_eq!(
        near.clone().within_operation("find_code").deadline(),
        near.deadline()
    );
}

#[test]
fn the_find_adapter_only_translates_its_arguments() {
    use airk_core::{
        location_selection::LocationMode,
        result_page::{HitKind, MatchMode},
        usage::ClientFamily,
    };
    let context =
        ReadAttemptContext::for_tool("find_code", tokio_util::sync::CancellationToken::new());
    let mut arguments = json!({
        "query": "settle_payout", "kind": "uses", "path": "src/api", "limit": 5,
        "continuation": "p_AAAA",
        "context": {"scope": "0d".repeat(32), "publications": []}
    })
    .as_object()
    .unwrap()
    .clone();
    let request = find_request(
        &mut arguments,
        ToolResponseMode::Full,
        ClientFamily::Codex,
        &context,
    )
    .unwrap();
    let EvidenceOperation::Search(input) = &request.operation else {
        panic!("a search");
    };
    assert_eq!(input.query, "settle_payout");
    assert_eq!(input.kind, Some(HitKind::Reference));
    assert_eq!((input.match_mode, input.limit), (MatchMode::Terms, 5));
    let include = request.locations.include.as_ref().unwrap();
    assert_eq!(include.len(), 1);
    assert_eq!(include[0].mode, LocationMode::Subtree);
    assert_eq!(
        (include[0].at.folder.as_deref(), include[0].at.path.as_str()),
        (None, "src/api")
    );
    assert_eq!(request.continuation.as_deref(), Some("p_AAAA"));
    assert!(request.context.is_some());
    for refused in [
        json!({"query": "x", "limit": 0}),
        json!({"query": "x", "limit": 33}),
        json!({"query": ""}),
        json!({"query": "x", "continuation": 7}),
    ] {
        let mut arguments = refused.as_object().unwrap().clone();
        assert_eq!(
            find_request(
                &mut arguments,
                ToolResponseMode::Full,
                ClientFamily::Codex,
                &context
            )
            .unwrap_err(),
            EvidenceRefused::InvalidArguments,
            "{refused}"
        );
    }
}

/// The transport's mode stands for an argument the caller left out: the full
/// reply satisfies `full` and never `terse`.
#[test]
fn the_outer_response_mode_is_accepted_or_refused_like_the_argument() {
    use airk_core::usage::ClientFamily;
    let context =
        ReadAttemptContext::for_tool("find_code", tokio_util::sync::CancellationToken::new());
    for (arguments, mode, accepted) in [
        (json!({"query": "x"}), ToolResponseMode::Full, true),
        (json!({"query": "x"}), ToolResponseMode::Terse, false),
        (
            json!({"query": "x", "response_mode": null}),
            ToolResponseMode::Terse,
            false,
        ),
        (
            json!({"query": "x", "response_mode": "full"}),
            ToolResponseMode::Terse,
            true,
        ),
        (
            json!({"query": "x", "response_mode": "terse"}),
            ToolResponseMode::Full,
            false,
        ),
    ] {
        let mut given = arguments.as_object().unwrap().clone();
        let request = find_request(&mut given, mode, ClientFamily::Codex, &context);
        assert_eq!(request.is_ok(), accepted, "{arguments} {mode:?}");
        if let Err(code) = request {
            assert_eq!(code, EvidenceRefused::InvalidArguments);
        }
    }
}

/// The excerpt token goes out sealed to the `index` a caller sent and comes
/// back only under the same one; every selector travels as given.
#[test]
fn the_read_adapter_only_translates_its_arguments() {
    use airk_core::usage::ClientFamily;
    let context =
        ReadAttemptContext::for_tool("read_document", tokio_util::sync::CancellationToken::new());
    let own = format!("airk-doc2:{}:7:0", "3c".repeat(32));
    let ask = |index: Option<&str>, token: Option<&str>| {
        let mut arguments = json!({
            "path": "payments/requirements.xlsx", "index": index, "sheet": "Payouts",
            "header": "Status", "phrase": "PAY-1047", "detail": true, "continuation": token,
        })
        .as_object()
        .unwrap()
        .clone();
        read_request(&mut arguments, ClientFamily::Codex, &context)
    };
    let (request, selector) = ask(Some("Payments"), None).unwrap();
    assert_eq!(selector.as_deref(), Some("Payments"));
    assert_eq!(request.continuation, None);
    assert!(request.locations.include.is_none() && request.context.is_none());
    let EvidenceOperation::Read(input) = &request.operation else {
        panic!("a read");
    };
    assert_eq!(
        (input.folder.as_deref(), input.path.as_deref()),
        (Some("Payments"), Some("payments/requirements.xlsx"))
    );
    assert_eq!(
        (input.sheet.as_deref(), input.header.as_deref()),
        (Some("Payouts"), Some("Status"))
    );
    assert_eq!(input.phrase.as_deref(), Some("PAY-1047"));
    assert!(input.detail && input.lines.is_none());

    for sent in [None, Some("Payments")] {
        let sealed =
            airk_core::agent_assist::document::seal_continuation(&own, sent).expect("well formed");
        for repeated in [None, Some("Payments"), Some("payments"), Some("Other")] {
            let (next, _) = ask(repeated, Some(&sealed)).unwrap();
            assert_eq!(
                next.continuation.as_deref() == Some(own.as_str()),
                repeated == sent,
                "sent {sent:?}, repeated {repeated:?}"
            );
        }
    }
    assert_eq!(
        ask(None, Some("airk-doc2:short:7:0")).unwrap_err(),
        EvidenceRefused::ContinuationInvalid
    );
    for refused in [
        json!({}),
        json!({"path": "../a.docx"}),
        json!({"path": "a.docx", "page": 2}),
    ] {
        let mut arguments = refused.as_object().unwrap().clone();
        assert_eq!(
            read_request(&mut arguments, ClientFamily::Codex, &context).unwrap_err(),
            EvidenceRefused::InvalidArguments,
            "{refused}"
        );
    }
}

/// B6: the legacy combined selectors narrow the held grant before anything
/// resolves, or are refused; they never widen it.
#[test]
fn legacy_selectors_narrow_the_held_grant_or_are_refused() {
    use airk_core::index_catalog::QueryProjectId;
    let group = |n: u8| QueryProjectId::from_identity(Incarnation::from_bytes([n; 16]));
    let held = || Held {
        base: BaseChoice {
            folders: vec![index(1)],
            groups: vec![group(20), group(22)],
        },
        within: None,
        grant: None,
        requested: None,
    };
    let narrow = |arguments: serde_json::Value| {
        let mut held = held();
        let mut arguments = arguments.as_object().unwrap().clone();
        held.narrow(&mut arguments).map(|()| (held, arguments))
    };
    // Nothing named: the grant as held, and the find arguments untouched.
    let (same, rest) = narrow(json!({"query": "x"})).unwrap();
    assert_eq!(same.base, held().base);
    assert_eq!((same.within, same.requested), (None, None));
    assert_eq!(rest, *json!({"query": "x"}).as_object().unwrap());
    // Groups alone drop the held direct folder.
    let (groups, rest) =
        narrow(json!({"query": "x", "project_ids": [group(22)], "member_availability": "report"}))
            .unwrap();
    assert_eq!(
        groups.base,
        BaseChoice {
            folders: Vec::new(),
            groups: vec![group(22)]
        }
    );
    assert_eq!(groups.requested, None);
    assert_eq!(rest, *json!({"query": "x"}).as_object().unwrap());
    // Named folders keep a held direct folder and bound the group members.
    let (folders, _) =
        narrow(json!({"project_ids": [group(20)], "index_ids": [index(1), index(5)]})).unwrap();
    assert_eq!(
        folders.base,
        BaseChoice {
            folders: vec![index(1)],
            groups: vec![group(20)]
        }
    );
    assert_eq!(folders.requested, Some(vec![index(1), index(5)]));
    for refused in [
        json!({"index_ids": [index(1)]}),
        json!({"member_availability": "report"}),
        json!({"project_ids": [group(21)]}),
        json!({"project_ids": [group(20), group(20)]}),
        json!({"project_ids": [group(20)], "index_ids": [index(1), index(1)]}),
        json!({"project_ids": []}),
        json!({"project_ids": [group(20)], "member_availability": "require"}),
        json!({"project_ids": [group(20)], "member_availability": "sometimes"}),
        json!({"origin_publication": "p"}),
        json!({"limit_per_index": 1}),
        json!({"project": "b"}),
        json!({"workspace": "/w"}),
        json!({"project_ids": "prj"}),
    ] {
        assert_eq!(
            narrow(refused.clone()).err(),
            Some(EvidenceRefused::InvalidArguments),
            "{refused}"
        );
    }
}

fn unavailable(n: u16) -> CoverageGap {
    let [high, low] = n.to_be_bytes();
    let mut bytes = [0; 16];
    bytes[0] = high;
    bytes[1] = low;
    CoverageGap::MemberUnavailable {
        index_id: IndexId::from_identity(Incarnation::from_bytes(bytes)),
        cause: None,
    }
}

/// S3: past the bound, the list keeps `restricted` and stands `size_budget`
/// for what was cut.
#[test]
fn an_overfull_gap_list_keeps_restricted_and_reports_the_cut() {
    let mut gaps: BTreeSet<CoverageGap> = (0..300).map(unavailable).collect();
    gaps.insert(CoverageGap::Restricted {});
    let bounded = CoverageGap::bounded(gaps);
    assert_eq!(bounded.len(), MAX_COVERAGE_GAPS);
    assert!(bounded.contains(&CoverageGap::Restricted {}));
    assert!(bounded.contains(&CoverageGap::SizeBudget {}));
    assert!(bounded.is_sorted());
    // A list at the bound is unchanged.
    let full: BTreeSet<CoverageGap> = (0..MAX_COVERAGE_GAPS as u16).map(unavailable).collect();
    assert_eq!(
        CoverageGap::bounded(full.clone()),
        full.into_iter().collect::<Vec<_>>()
    );
}

/// S3: a size cut on a reply whose gap list is already full keeps every row
/// and `restricted`, drops the last named gaps for `size_budget`, and still
/// yields a status that validates.
#[test]
fn a_size_cut_on_a_full_gap_list_stays_within_the_bound() {
    let full = || {
        let mut reply = reply(ResultTotal::AtLeast { count: 6 });
        let mut gaps: BTreeSet<CoverageGap> = (0..(MAX_COVERAGE_GAPS - 1) as u16)
            .map(unavailable)
            .collect();
        gaps.insert(CoverageGap::Restricted {});
        reply.status.coverage_gaps = gaps.into_iter().collect();
        reply.status.coverage = CoverageState::Partial;
        reply.status = reply.status.checked().unwrap();
        reply
    };
    let whole = bytes(&full());
    let fitted = fit(full(), whole - 300, Some(&sequence(false))).unwrap();
    assert_eq!(kept(&fitted), 6);
    assert!(bytes(&fitted) <= whole - 300);
    let gaps = &fitted.status.coverage_gaps;
    let named: Vec<_> = gaps.iter().filter(|gap| is_unavailable(gap)).collect();
    assert!(gaps.len() < MAX_COVERAGE_GAPS && named.len() > MAX_COVERAGE_GAPS - 10);
    assert!(
        (0..)
            .map(unavailable)
            .zip(named.iter().copied())
            .all(|(first, gap)| first == *gap)
    );
    assert!(gaps.contains(&CoverageGap::Restricted {}));
    assert!(gaps.contains(&CoverageGap::SizeBudget {}));
    // One more would not have fitted.
    let next = serde_json::to_vec(&unavailable(named.len() as u16)).unwrap();
    assert!(bytes(&fitted) + next.len() as u64 + 1 > whole - 300);
    assert!(fitted.status.clone().checked().is_ok());
}

/// A folder that gave no evidence makes the summary freshness `unknown`, and no
/// byte limit removes the last gap that says so. What is sent still decodes.
#[test]
fn a_byte_cut_keeps_the_gap_that_explains_the_unknown_freshness() {
    let partial = || {
        let mut partial = reply(ResultTotal::AtLeast { count: 6 });
        partial.status.coverage = CoverageState::Partial;
        partial.status.coverage_gaps = (1..=40)
            .map(unavailable)
            .chain([CoverageGap::Restricted {}])
            .collect();
        partial.status.index_freshness = Some(IndexFreshness::Unknown);
        partial
    };
    let sequence = sequence(false);
    let kept = |limit: u64| {
        let fitted = fit(partial(), limit, Some(&sequence)).ok()?;
        let sent = serde_json::to_vec(&fitted).unwrap();
        assert!(sent.len() as u64 <= limit);
        let decoded: EvidenceReadReply = serde_json::from_slice(&sent).unwrap();
        assert_eq!(serde_json::to_vec(&decoded).unwrap(), sent);
        Some(fitted.status)
    };
    // The smallest limit that any reply fits, found from below.
    let whole = bytes(&partial());
    let least = (1..=whole).find(|limit| kept(*limit).is_some()).unwrap();
    let smallest = kept(least).unwrap();
    assert_eq!(smallest.index_freshness, Some(IndexFreshness::Unknown));
    assert_eq!(
        smallest.coverage_gaps,
        [
            unavailable(1),
            CoverageGap::SizeBudget {},
            CoverageGap::Restricted {}
        ]
    );
    // With room for more, the first of them stay in order.
    let some = kept(whole - 200).unwrap().coverage_gaps;
    assert!(some.len() > 3 && some.len() < 42, "{}", some.len());
    assert_eq!(some[1], unavailable(2));
}

#[test]
fn a_bad_or_expired_attempt_is_a_typed_refusal_never_the_tool_form() -> anyhow::Result<()> {
    let clock = if cfg!(windows) {
        "windows_performance_counter"
    } else {
        "unix_monotonic"
    };
    let request = |schema: u32, expires: u64, remaining: u64| -> anyhow::Result<_> {
        Ok(serde_json::from_value::<EvidenceReadRequest>(json!({
            "base": {"kind": "named", "name": "group:Payouts"},
            "operation": {"op": "search", "input": {"query": "payout"}},
            "usage_client": "cli",
            "read_attempt": {
                "schema": schema,
                "request_id": "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
                "clock": clock,
                "expires_monotonic_ns": expires,
                "remaining_ns": remaining
            }
        }))?)
    };
    // An attempt that cannot be decoded, or that asks for more than a
    // search's 125 seconds, is malformed input.
    for bad in [
        request(2, u64::MAX, 1_000_000_000)?,
        request(1, u64::MAX, 126_000_000_000)?,
    ] {
        let error = read_context(&bad).err().expect("refused");
        assert_eq!(*error, EvidenceRefused::InvalidArguments.error());
        assert!(!error.retryable);
    }
    // A deadline that already passed may be sent again with a new attempt,
    // and the refusal carries nothing else.
    let error = read_context(&request(1, 0, 1_000_000_000)?)
        .err()
        .expect("expired");
    assert_eq!(*error, EvidenceRefused::ReadAttemptExpired.error());
    assert_eq!(error.code, "read_attempt_expired");
    assert!(error.retryable);
    assert_eq!(
        (error.retry_after_ms, &error.details, &error.context),
        (None, &None, &None)
    );
    // A live attempt passes.
    assert!(read_context(&request(1, u64::MAX, 1_000_000_000)?).is_ok());
    Ok(())
}

/// What an agent may read is compared for the folders of its read, with every
/// denial, although the policy's own fence has not moved.
#[test]
fn a_policy_reads_alike_only_with_the_same_denials() {
    use airk_core::agent_availability::FolderPolicy;
    use airk_core::index_catalog::SourceRootId;
    let policy = |folder: u8, available: bool, excluded: &[&str]| {
        let root = SourceRootId::from_identity(Incarnation::from_bytes([folder; 16]));
        FolderPolicy {
            index_id: index(folder),
            roots: BTreeSet::from([root]),
            available,
            exclusions: excluded
                .iter()
                .map(|path| Location {
                    index_id: index(folder),
                    source_root_id: root,
                    path: (*path).into(),
                })
                .collect(),
        }
    };
    let snapshot = |revision: u64, folders: &[FolderPolicy]| {
        AvailabilitySnapshot::project(revision, folders, &[], &BTreeSet::new())
    };
    let admitted = snapshot(4, &[policy(1, true, &["private"]), policy(2, true, &[])]);
    let alike =
        |now: &AvailabilitySnapshot| reads_alike(&admitted, now, &BTreeSet::from([index(1)]));
    assert!(alike(&admitted));
    // A folder that the read does not name changes nothing for it.
    let other = [policy(1, true, &["private"]), policy(2, false, &[])];
    assert!(alike(&snapshot(4, &other)));
    assert!(!alike(&snapshot(5, &other)));
    for now in [
        policy(1, false, &["private"]),
        policy(1, true, &["private", "drafts"]),
        policy(1, true, &[]),
    ] {
        assert!(!alike(&snapshot(4, &[now, policy(2, true, &[])])));
    }
    assert!(!alike(&snapshot(4, &[policy(2, true, &[])])));
}

/// A refresh list names finished index jobs of its folders. Nothing else that
/// the registry knows, or does not know, is a refresh of them.
#[test]
fn a_named_refresh_is_a_finished_index_job_of_its_folder() -> anyhow::Result<()> {
    use airk_core::service::{ProjectRegistration, RequestKey};
    let owner = airk_host::test_support::tempdir()?;
    let root = owner.path().join("runtime");
    crate::local_ipc::prepare_root(&root)?;
    let caller = Incarnation::from_bytes([92; 16]);
    let mut registry = ServiceRegistry::open(&root, caller)?;
    let publication = |byte: u8| RevisionToken {
        incarnation: Incarnation::from_bytes([byte; 16]),
        generation: 3,
        revision: Sha256Digest::from_bytes([byte; 32]),
    };
    // One folder for each job, so that none waits for another.
    let mut nonce = 0;
    let mut run = |kind: JobKind, outcome: Option<JobOutcome>| -> anyhow::Result<_> {
        nonce += 1;
        let name = format!("folder-{nonce}");
        let folder = ProjectRegistration::new(
            owner.path().join(&name).to_str().unwrap().into(),
            owner
                .path()
                .join("data")
                .join(&name)
                .to_str()
                .unwrap()
                .into(),
            name,
        )?;
        registry.register(&folder)?;
        let (namespace, epoch) = registry.request_epoch()?;
        let key = RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([nonce; 16]),
        };
        let job = registry.enqueue(folder.binding, caller, &key, kind)?;
        if let Some(outcome) = outcome {
            let mut lease = airk_store::service::ProjectLease::acquire(&root, folder.binding)?;
            registry.admit_worker(&mut lease)?;
            registry.claim_job_id(&lease, job.id)?;
            if outcome == JobOutcome::Canceled {
                registry.request_cancellation(job.id)?;
            }
            registry.complete_job(&lease, job.id, outcome)?;
        }
        let named = FolderRefresh {
            index_id: index(nonce),
            job_id: job.id,
            attempt: 1,
            publication: publication(1),
        };
        Ok((named, folder.binding))
    };
    let succeeded = || {
        Some(JobOutcome::Succeeded {
            revision: Some(publication(1)),
        })
    };
    let payments = run(JobKind::Index, succeeded())?;
    let exporter = run(JobKind::Index, succeeded())?;
    let refused = [
        ("pending", run(JobKind::Index, None)?),
        (
            "failed",
            run(
                JobKind::Index,
                Some(JobOutcome::Failed {
                    code: "source_unavailable".into(),
                }),
            )?,
        ),
        ("canceled", run(JobKind::Index, Some(JobOutcome::Canceled))?),
        ("another kind", run(JobKind::Reconcile, succeeded())?),
        (
            "no publication",
            run(
                JobKind::Index,
                Some(JobOutcome::Succeeded { revision: None }),
            )?,
        ),
        ("another folder", (payments.0, exporter.1)),
        (
            "another attempt",
            (
                FolderRefresh {
                    attempt: 2,
                    ..payments.0
                },
                payments.1,
            ),
        ),
        (
            "another publication",
            (
                FolderRefresh {
                    publication: publication(2),
                    ..payments.0
                },
                payments.1,
            ),
        ),
        (
            "unknown",
            (
                FolderRefresh {
                    job_id: Sha256Digest::from_bytes([9; 32]),
                    ..payments.0
                },
                payments.1,
            ),
        ),
    ];
    let saved = ServiceRegistry::open_saved(&root)?;
    let end = |named: &FolderRefresh| {
        let end = saved.job_succeeded_at(named.job_id, named.attempt);
        end.unwrap().expect("the journal has the job's end")
    };
    let last = end(&payments.0).max(end(&exporter.0));
    let both = [payments, exporter];
    let judged = |now| named_jobs(&saved, &both, now).unwrap();
    assert_eq!(judged(last), NamedRefresh::JustEnded);
    assert_eq!(judged(last + 60_000), NamedRefresh::JustEnded);
    // The same list again, a minute later: valid, and no longer a dated check.
    assert_eq!(judged(last + 60_001), NamedRefresh::Past);
    assert_eq!(judged(last - 1), NamedRefresh::Past);
    for (what, entry) in refused {
        assert_eq!(
            named_jobs(&saved, &[entry], last)?,
            NamedRefresh::Invalid,
            "{what}"
        );
        assert_eq!(
            named_jobs(&saved, &[payments, entry], last)?,
            NamedRefresh::Invalid,
            "{what} beside a finished one"
        );
    }
    Ok(())
}

/// The minute runs from the end of the last job, however long before it the
/// others ended. An end that the clock has not reached dates nothing.
#[test]
fn a_refresh_dates_only_a_read_within_a_minute_of_its_last_job() {
    let last = |ends: &[Option<u64>]| ends.iter().copied().max().flatten();
    let hour = 3_600_000;
    let now = 10 * hour;
    for (ends, dated) in [
        (&[Some(now)][..], true),
        (&[Some(now - 60_000)], true),
        (&[Some(now - 60_001)], false),
        (&[Some(now - 5 * hour), Some(now - 59_000)], true),
        (&[Some(now - 59_000), Some(now - 5 * hour)], true),
        (&[Some(now - 5 * hour), Some(now - 61_000)], false),
        (&[Some(now + 1)], false),
        (&[Some(now - 1), Some(now + 1)], false),
        // The journal has dropped the end of the older job, or of all.
        (&[None, Some(now - 1_000)], true),
        (&[None], false),
        (&[], false),
    ] {
        assert_eq!(just_ended(last(ends), now), dated, "{ends:?}");
    }
}

/// A folder session that counts its releases.
#[derive(Default)]
struct Session {
    closed: std::sync::atomic::AtomicU32,
    released: std::sync::atomic::AtomicU32,
}
impl airk_mcp::remote::RemoteTools for Session {
    fn close(&self) {
        self.closed
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    fn shutdown(&self) -> airk_mcp::remote::ReadyFuture<'_> {
        Box::pin(async {
            // A release takes its own time, also after the caller has left.
            tokio::task::yield_now().await;
            self.released
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        })
    }
    fn call(
        &self,
        _: String,
        _: serde_json::Map<String, Value>,
    ) -> airk_mcp::remote::RemoteFuture<'_> {
        unreachable!("the read is passed in")
    }
}

/// The caller that leaves ends the read it waited for, long before the
/// deadline. The session that was opened for it is still released, once.
#[tokio::test]
async fn a_caller_that_leaves_ends_the_read_and_its_session_is_released() {
    let left = tokio_util::sync::CancellationToken::new();
    let context = ReadAttemptContext::new(Instant::now() + Duration::from_secs(600), left.clone());
    let session = Session::default();
    let counts = |session: &Session| {
        use std::sync::atomic::Ordering::SeqCst;
        (session.closed.load(SeqCst), session.released.load(SeqCst))
    };
    let answered = read_and_release(&session, Box::pin(async { Ok(json!(7)) }), &context).await;
    assert_eq!(answered.unwrap().unwrap(), json!(7));
    assert_eq!(counts(&session), (1, 1));

    let waiting = Box::pin(async {
        left.cancel();
        std::future::pending().await
    });
    let ended = tokio::time::timeout(
        Duration::from_secs(60),
        read_and_release(&session, waiting, &context),
    )
    .await
    .expect("the read ends with its caller");
    assert!(ended.is_none());
    assert_eq!(counts(&session), (2, 2));

    // Nothing more is opened for a caller that has left.
    let mut opened = false;
    let next = bounded(&context, async {
        opened = true;
        Ok(())
    })
    .await;
    assert_eq!(
        next.unwrap_err().code,
        EvidenceRefused::ReadAttemptExpired.code()
    );
    assert!(!opened);
}

/// A page of a map gives up its last rows before it breaks its byte limit. It
/// is measured with the longest source check, which another look could find, and
/// it keeps the checks of the files that it still cites.
#[test]
fn a_map_page_over_the_byte_limit_ends_early_with_the_checks_of_its_rows() {
    use airk_core::verification::SourceCheckState;
    let place = |n: usize| json!({"index_id": index(1), "source_root_id": root(1), "path": format!("src/{n}.rs")});
    let row = |n: usize| {
        let symbol = json!({"kind": "symbol", "at": place(n), "name": "payout_row",
            "location": {"Lines": {"start": 3, "end": 9}}});
        let cited: airk_core::evidence_report::EvidenceCitation = serde_json::from_value(json!({
            "at": place(n), "revision": revision(7), "content_hash": "66".repeat(32),
            "location": {"Lines": {"start": 3, "end": 9}}}))
        .unwrap();
        let token = EvidenceReference::of(&cited).token();
        json!({
            "role": "edit_site", "support": "definition", "basis": "observed",
            "subject": symbol, "relation": "declares",
            "target": {"state": "resolved", "subject": symbol}, "condition": null,
            "rule": {"id": "map.definition", "version": 1},
            "citations": [cited], "ref": token, "target_citations": [cited],
            "target_ref": token, "missing": [],
        })
    };
    let output: ChangeMapReply = serde_json::from_value(json!({
        "schema": "airk.agent.related/2", "targets": [], "missing": [],
        "total": {"kind": "exact", "count": 20}, "filtered": {"hidden": 0, "roles": []},
        "rules": [{"id": "map.definition", "version": 1}],
        "relationships": (0..6).map(row).collect::<Vec<_>>(),
        "verification": (0..6)
            .map(|n| json!({"at": place(n), "check": "matched"}))
            .collect::<Vec<_>>(),
    }))
    .unwrap();
    let page = |settled| {
        let whole = EvidenceReadReply {
            result: EvidenceResult::Map(Box::new(output.clone())),
            ..reply(ResultTotal::Unknown {})
        };
        // As long as it is now. A file that changes before the next look is
        // longer than this limit.
        let limit = bytes(&whole);
        let fitted = fit(whole, limit, Some(&sequence(settled))).unwrap();
        assert!(bytes(&fitted) <= limit);
        let EvidenceResult::Map(map) = &fitted.result else {
            panic!("a map");
        };
        let rows = map.relationships.len();
        assert!((1..6).contains(&rows), "{rows}");
        assert_eq!(map.relationships[..], output.relationships[..rows]);
        assert_eq!(map.verification[..], output.verification[..rows]);
        assert!((map.verification.iter()).all(|file| file.check == SourceCheckState::Matched));
        (
            rows,
            map.total,
            fitted.continuation,
            fitted.status.coverage_gaps,
        )
    };
    let kept = sequence(true);
    let (rows, total, token, gaps) = page(true);
    assert_eq!(
        read_continuation::resume(&token.unwrap(), kept.request, &kept.state, MAX_DEPTH),
        Ok(4 + rows as u32)
    );
    assert_eq!((total, gaps), (ResultTotal::Exact { count: 20 }, vec![]));
    let (_, total, token, gaps) = page(false);
    assert_eq!(token, None);
    assert_eq!(
        (total, gaps),
        (
            ResultTotal::AtLeast { count: 20 },
            vec![CoverageGap::SizeBudget {}]
        )
    );
}

/// The state of a map binds the rules that ran and the version of their
/// evidence. The canonical list of versions is sorted, whatever their names.
#[test]
fn a_map_binds_its_rules_and_its_evidence_in_canonical_order() {
    use airk_core::{change_map::ChangeMapRequest, evidence_read::ReadContext};
    let input: ChangeMapRequest =
        serde_json::from_value(json!({"subject": {"kind": "target", "target": "total"}})).unwrap();
    let answer = airk_kernel::change_map::Mapping::new(&input, [])
        .step(false)
        .unwrap()
        .expect("nobody is left to ask");
    let context: ReadContext =
        serde_json::from_value(json!({"scope": "0d".repeat(32), "publications": []})).unwrap();
    let versions = [
        "airk.map.evidence/1",
        "airk.map.order/1",
        "airk.map.target/1",
    ];
    assert_eq!(
        sequence_state(
            &EvidenceOperation::Map(input.clone()),
            &context,
            Some(&answer)
        )
        .unwrap(),
        context.state(&versions).unwrap()
    );
    // Without an answer there is nothing to bind.
    assert!(sequence_state(&EvidenceOperation::Map(input), &context, None).is_err());
}
