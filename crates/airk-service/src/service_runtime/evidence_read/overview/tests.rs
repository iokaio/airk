// SPDX-License-Identifier: Apache-2.0
//! The steps the executor itself takes for an overview, with written
//! expectations: what it asks of each member, how a page meets the reply's
//! byte limit and which refusal an earlier page gets.
use super::*;
use airk_core::{identity::Incarnation, project_profile::ProfileFocus};
use serde_json::json;

const INDEX: &str = "idx_01010101010101010101010101010101";
const REVISION: &str = "airk-r1:02020202020202020202020202020202:4:0505050505050505050505050505050505050505050505050505050505050505";

fn input(value: Value) -> ProfileRequest {
    serde_json::from_value(value).unwrap()
}

fn request(input: Value) -> EvidenceReadRequest {
    serde_json::from_value(json!({
        "base": {"kind": "named", "name": "group:Payouts"},
        "operation": {"op": "overview", "input": input},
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

/// One folder with `count` components, each declared in its own manifest.
fn parts(count: usize) -> ProfileParts {
    let at = |path: String| json!({"index_id": INDEX, "source_root_id": "src_03030303030303030303030303030303", "path": path});
    let claims: Vec<Value> = (0..count)
        .map(|n| {
            json!({
                "component": {"fixture": false, "weight": 1},
                "claim": {
                    "section": "components",
                    "subject": {"kind": "component", "at": at(format!("svc{n}")), "name": format!("svc{n}")},
                    "statement": {"kind": "property", "property": "build_target", "value": "cargo package"},
                    "basis": "observed",
                    "rule": {"id": "cargo-manifest", "version": 1},
                    "citations": [{
                        "at": at(format!("svc{n}/Cargo.toml")), "revision": REVISION,
                        "content_hash": "04".repeat(32), "location": {"Lines": {"start": 2, "end": 2}}
                    }]
                }
            })
        })
        .collect();
    let sections: Vec<Value> = [
        "locations",
        "stack",
        "components",
        "dependencies",
        "tests",
        "guidance",
        "requirements",
    ]
    .iter()
    .map(|section| {
        let count = if *section == "components" { count } else { 0 };
        json!({"section": section, "count": count, "complete": true})
    })
    .collect();
    let profile: MemberProfile = serde_json::from_value(json!({
        "subject": null, "matching": 0, "discovered": true, "candidates": [], "claims": claims,
        "sections": sections, "verification": [],
        "spent": {"claims": count, "reads": count, "read_bytes": 0}
    }))
    .unwrap();
    ProfileParts {
        status: serde_json::from_value(json!({
            "scope": "group:Payouts",
            "members": [{"index_id": INDEX, "name": "Payments", "revision": REVISION}],
            "selection": {"include": [{"mode": "subtree", "at": at(String::new())}]},
            "coverage": "complete"
        }))
        .unwrap(),
        members: vec![(
            IndexId::from_identity(Incarnation::from_bytes([1; 16])),
            Some(profile),
        )],
        skipped: 0,
        undecided: false,
    }
}

fn context() -> ReadContext {
    ReadContext {
        scope: Sha256Digest::from_bytes([13; 32]),
        publications: Vec::new(),
    }
}

/// Fit a page whose token only names the position it was issued for.
fn fit_page(
    parts: &ProfileParts,
    input: &ProfileRequest,
    position: u32,
    max_bytes: u64,
) -> Result<EvidenceReadReply, String> {
    fit_until(parts, input, position, max_bytes, || Ok(()))
}

/// [`fit_page`] while `live` says that the call has time left.
fn fit_until(
    parts: &ProfileParts,
    input: &ProfileRequest,
    position: u32,
    max_bytes: u64,
    live: impl Fn() -> Result<(), Stopped>,
) -> Result<EvidenceReadReply, String> {
    fitted(parts, input, position, max_bytes, &context(), live, |end| {
        Ok(format!("p_{end}"))
    })
    .map_err(|refused| match refused {
        Unanswered::Refused(code) => code.code().to_owned(),
        Unanswered::Stopped(error) => error.code,
    })
}

fn size(reply: &EvidenceReadReply) -> u64 {
    serde_json::to_vec(reply).unwrap().len() as u64
}

fn profile(reply: &EvidenceReadReply) -> &airk_core::project_profile::ProfileReply {
    let EvidenceResult::Overview(profile) = &reply.result else {
        panic!("an overview");
    };
    profile
}

#[test]
fn each_member_is_asked_for_what_the_page_can_need() {
    let of = |value: Value, members, position| {
        let ask = Ask::new(&input(value), members, position);
        (ask.skip, ask.depth)
    };
    let focused = json!({"focus": "components", "limit": 5});
    assert_eq!(of(focused.clone(), 1, 0), (0, 5));
    // A lone member leaves out what earlier pages held. Two members send the
    // whole prefix.
    assert_eq!(of(focused.clone(), 1, 10), (10, 15));
    assert_eq!(of(focused.clone(), 2, 10), (0, 15));
    // No position lies past the depth limit.
    assert_eq!(of(focused, 2, 510), (0, 512));
    // A briefing's position counts members, not claims.
    assert_eq!(of(json!({"brief": true, "focus": "components"}), 1, 3).0, 0);
}

#[test]
fn a_page_over_the_byte_limit_shows_fewer_claims_and_continues() {
    let parts = parts(9);
    let focused = input(json!({"focus": "components", "limit": 8}));
    let whole = fit_page(&parts, &focused, 0, u64::MAX).unwrap();
    assert_eq!(profile(&whole).claims.len(), 8);
    assert_eq!(whole.continuation.as_deref(), Some("p_8"));
    let limit = size(&whole) - 1;
    let short = fit_page(&parts, &focused, 0, limit).unwrap();
    assert!(size(&short) <= limit);
    assert_eq!(profile(&short).claims, profile(&whole).claims[..7]);
    assert_eq!(short.continuation.as_deref(), Some("p_7"));
    assert_eq!(short.status.coverage, CoverageState::Complete);
    // The rest follows from there.
    let rest = fit_page(&parts, &focused, 7, u64::MAX).unwrap();
    assert_eq!(profile(&rest).claims.len(), 2);
    assert_eq!(rest.continuation, None);

    // Every section at once has no token, so the cut is a size gap and the
    // reply names the read that continues.
    let every = input(json!({"limit": 8}));
    let whole = fit_page(&parts, &every, 0, u64::MAX).unwrap();
    let short = fit_page(&parts, &every, 0, size(&whole) - 1).unwrap();
    assert_eq!(short.continuation, None);
    assert_eq!(short.status.coverage_gaps, [CoverageGap::SizeBudget {}]);
    assert!(profile(&short).next.is_some());

    assert_eq!(
        fit_page(&parts, &focused, 0, 100).unwrap_err(),
        "invalid_arguments"
    );
}

/// The nine components with each cited file's check and the folder's
/// freshness as one read found them.
fn observed_parts(check: &str, freshness: Value) -> ProfileParts {
    let mut parts = parts(9);
    let (_, Some(profile)) = &mut parts.members[0] else {
        panic!("one folder answered");
    };
    profile.verification = profile
        .claims
        .iter()
        .map(|ranked| {
            serde_json::from_value(json!({"at": ranked.claim.citations[0].at, "check": check}))
                .unwrap()
        })
        .collect();
    let mut status = serde_json::to_value(&parts.status).unwrap();
    status["index_freshness"] = freshness["state"].clone();
    status["folders"] = json!([freshness]);
    parts.status = serde_json::from_value(status).unwrap();
    parts
}

/// Two reads of one publication between which the source files changed: what
/// they show, count and continue with is equal at every byte limit, and only
/// the checks and the freshness beside it differ.
#[test]
fn live_checks_never_change_the_claims_of_a_detail_page() {
    let current = json!({"index_id": INDEX, "describes": "folder", "state": "current",
        "checked_unix_ms": 1_766_000_000_000_u64, "last_reconciled_unix_ms": 1_766_000_000_000_u64});
    let stale = json!({"index_id": INDEX, "describes": "folder", "state": "changes_detected",
        "checked_unix_ms": 1_766_000_000_000_u64, "last_reconciled_unix_ms": 1_766_000_000_000_u64});
    let reads = [
        ("matched", observed_parts("matched", current)),
        ("mismatch", observed_parts("mismatch", stale.clone())),
        ("missing", observed_parts("missing", stale)),
    ];
    let focused = input(json!({"focus": "components", "limit": 8}));
    let whole: Vec<u64> = reads
        .iter()
        .map(|(_, parts)| size(&fit_page(parts, &focused, 0, u64::MAX).unwrap()))
        .collect();
    // A limit between these two sizes is where the found states alone would
    // have decided between eight claims and seven.
    assert!(whole[0] < whole[1], "{whole:?}");
    let mut lengths = BTreeSet::new();
    for limit in (whole[1] - 1_600..whole[1] + 400)
        .step_by(13)
        .chain([whole[0], whole[1] - 1])
    {
        let pages: Vec<EvidenceReadReply> = reads
            .iter()
            .map(|(_, parts)| fit_page(parts, &focused, 0, limit).unwrap())
            .collect();
        let first = profile(&pages[0]);
        lengths.insert(first.claims.len());
        for ((check, _), page) in reads.iter().zip(&pages) {
            assert!(size(page) <= limit, "{check} at {limit}");
            assert_eq!(profile(page).claims, first.claims, "{check} at {limit}");
            assert_eq!(profile(page).sections, first.sections);
            assert_eq!(page.continuation, pages[0].continuation);
            assert_eq!(page.status.coverage_gaps, pages[0].status.coverage_gaps);
            // Each cited source keeps the state this read found.
            assert_eq!(profile(page).verification.len(), first.claims.len());
            for source in &profile(page).verification {
                assert_eq!(json!(source.check), json!(check));
            }
        }
    }
    assert!(lengths.contains(&7) && lengths.contains(&8), "{lengths:?}");
}

/// The call's deadline is looked at before each length is tried.
#[test]
fn a_page_is_not_fitted_past_the_deadline() {
    let parts = parts(9);
    let focused = input(json!({"focus": "components", "limit": 8}));
    let whole = fit_page(&parts, &focused, 0, u64::MAX).unwrap();
    let tries = std::cell::Cell::new(0);
    let live = |allowed: u32| {
        tries.set(0);
        let tries = &tries;
        move || {
            tries.set(tries.get() + 1);
            if tries.get() > allowed {
                Err(stop(EvidenceRefused::ReadAttemptExpired))
            } else {
                Ok(())
            }
        }
    };
    let limit = size(&whole) - 1;
    assert_eq!(
        fit_until(&parts, &focused, 0, limit, live(1)).unwrap_err(),
        "read_attempt_expired"
    );
    assert_eq!(tries.get(), 2);
    let short = fit_until(&parts, &focused, 0, limit, live(2)).unwrap();
    assert_eq!(profile(&short).claims.len(), 7);
}

#[test]
fn a_briefing_keeps_its_length_and_an_overflow_is_its_own_refusal() {
    let mut parts = parts(1);
    let brief = input(json!({"brief": true}));
    let page = fit_page(&parts, &brief, 0, 16 * 1024).unwrap();
    assert_eq!(profile(&page).claims.len(), 1);
    assert_eq!(
        fit_page(&parts, &brief, 1, 16 * 1024).unwrap_err(),
        "continuation_invalid"
    );
    // One folder whose status alone passes 4,096 bytes.
    let arm = parts.status.selection.include[0].clone();
    parts.status.selection.include = (0..40)
        .map(|n| {
            let mut arm = arm.clone();
            arm.at.path = format!("services/{n:03}");
            arm
        })
        .collect();
    assert_eq!(
        fit_page(&parts, &brief, 0, 16 * 1024).unwrap_err(),
        "brief_scope_too_large"
    );
    // The detail of the same selection still fits its own reply.
    assert!(fit_page(&parts, &input(json!({})), 0, 256 * 1024).is_ok());
}

/// A resumed overview says that its results changed, like a resumed search.
#[test]
fn a_resumed_overview_reports_a_change_and_not_what_is_missing() {
    let mut resumed = request(json!({"focus": "components"}));
    let EvidenceOperation::Overview(asked) = &resumed.operation else {
        panic!("an overview");
    };
    assert_eq!(asked.focus, Some(ProfileFocus::Components));
    let digest = resumed.digest(&resumed.check().unwrap()).unwrap();
    let code = |stopped: Option<Stopped>| stopped.map(|error| error.code);
    let missing = EvidenceRefused::LocationNotFound;
    let (owner, agent) = (Reader { agent: false }, Reader { agent: true });
    assert_eq!(code(moved(&resumed, &digest, &owner, missing)), None);
    assert_eq!(code(lost(&resumed, &digest, &owner)), None);
    resumed.continuation =
        Some(read_continuation::issue(&digest, &Sha256Digest::from_bytes([5; 32]), 8).unwrap());
    let stale = Some("stale_continuation".to_owned());
    assert_eq!(code(moved(&resumed, &digest, &owner, missing)), stale);
    assert_eq!(code(lost(&resumed, &digest, &owner)), stale);
    assert_eq!(code(lost(&resumed, &digest, &agent)), None);
    // The token of another request is judged before the missing place.
    let other = Sha256Digest::from_bytes([9; 32]);
    resumed.continuation = Some(read_continuation::issue(&other, &digest, 8).unwrap());
    let mismatch = Some("continuation_mismatch".to_owned());
    assert_eq!(code(moved(&resumed, &digest, &owner, missing)), mismatch);
}

/// What folder 1 answered from: a publication by its generation, none yet, or
/// nothing at all.
fn answered(answer: Result<Option<u64>, Silence>) -> Evaluated {
    let mut evaluated = Evaluated::default();
    evaluated.add(
        IndexId::from_identity(Incarnation::from_bytes([1; 16])),
        answer.map(|generation| {
            generation.map(|generation| RevisionToken {
                incarnation: Incarnation::from_bytes([2; 16]),
                generation,
                revision: Sha256Digest::from_bytes([3; 32]),
            })
        }),
    );
    evaluated
}

/// The contract's order at the entry that every paged read shares: the context
/// that the caller names, then the token's state, then its position. A rule
/// that changed under an unchanged context is only a stale token.
#[test]
fn a_changed_rule_is_a_stale_token_and_a_changed_folder_a_changed_context() {
    let scope = Sha256Digest::from_bytes([6; 32]);
    let mut resumed = request(json!({"focus": "components"}));
    let digest = resumed.digest(&resumed.check().unwrap()).unwrap();
    let issued = answered(Ok(Some(1))).context(scope);
    let state = sequence_state(&resumed.operation, &issued, None).unwrap();
    // The state of the same evidence under other rules, and with a search's.
    let other = issued.state(&["airk.profile/0"]).unwrap();
    let ranked = issued.state(SEARCH_VERSIONS).unwrap();
    let token = |state, position| read_continuation::issue(&digest, state, position).unwrap();
    let owner = Reader { agent: false };
    let mut judged = |token: String, context: Option<&ReadContext>, now: &Evaluated| {
        resumed.continuation = Some(token);
        resumed.context = context.cloned();
        superseded(&resumed, &digest, scope, now, &owner, None)
            .unwrap()
            .map(|refused| (refused.code, refused.details))
    };
    let same = answered(Ok(Some(1)));
    let stale = Some(("stale_continuation".to_owned(), None));
    for context in [None, Some(&issued)] {
        assert_eq!(judged(token(&state, 8), context, &same), None);
        assert_eq!(judged(token(&other, 8), context, &same), stale);
        assert_eq!(judged(token(&ranked, 8), context, &same), stale);
        // The state is judged before a position out of range.
        assert_eq!(judged(token(&other, MAX_DEPTH + 1), context, &same), stale);
        assert_eq!(
            judged(token(&state, MAX_DEPTH + 1), context, &same),
            Some(("continuation_invalid".to_owned(), None))
        );
    }
    for moved in [answered(Ok(Some(2))), answered(Ok(None))] {
        assert_eq!(judged(token(&state, 8), None, &moved), stale);
        let what = ChangedBinding::Publication;
        assert_eq!(
            judged(token(&state, 8), Some(&issued), &moved),
            Some((
                "read_context_changed".to_owned(),
                Some(ErrorDetails::Changed { what })
            ))
        );
    }
    // A folder that the context names and this read does not use is a change.
    let mut wider = issued.clone();
    let mut unused = wider.publications[0].clone();
    unused.index_id = IndexId::from_identity(Incarnation::from_bytes([9; 16]));
    wider.publications.push(unused);
    let changed = judged(token(&state, 8), Some(&wider), &same);
    assert_eq!(changed.unwrap().0, "read_context_changed");
}

/// A silent folder leaves a token undecided, unless the token itself was
/// issued while that folder was silent: then the state is the same one.
#[test]
fn a_token_is_undecided_only_while_its_state_cannot_be_compared() {
    let scope = Sha256Digest::from_bytes([6; 32]);
    let mut resumed = request(json!({"brief": true}));
    let digest = resumed.digest(&resumed.check().unwrap()).unwrap();
    let silent = answered(Err(Silence::Lost));
    let read = answered(Ok(Some(1)));
    let state =
        |of: &Evaluated| sequence_state(&resumed.operation, &of.context(scope), None).unwrap();
    let (unread, published) = (state(&silent), state(&read));
    assert!(!undecided(&resumed, &digest, &silent, &unread));
    let mut with = |issued: &Sha256Digest, now: &Evaluated, state: &Sha256Digest| {
        resumed.continuation = Some(read_continuation::issue(&digest, issued, 1).unwrap());
        undecided(&resumed, &digest, now, state)
    };
    assert!(with(&published, &silent, &unread));
    assert!(!with(&unread, &silent, &unread));
    assert!(!with(&published, &read, &published));
}

/// The final reply gives up named gaps before it gives up a claim, says so,
/// and keeps the anonymous ones. It is measured under the longest freshness and
/// delivered with the one that the folder has.
#[test]
fn a_named_gap_gives_way_before_a_claim_does() {
    let mut parts = parts(9);
    let mut fresh = serde_json::to_value(&parts.status).unwrap();
    fresh["index_freshness"] = json!("current");
    fresh["folders"] = json!([{
        "index_id": INDEX, "describes": "folder", "state": "current",
        "checked_unix_ms": 1000, "last_reconciled_unix_ms": 900
    }]);
    parts.status = serde_json::from_value(fresh).unwrap();
    let focused = input(json!({"focus": "components", "limit": 8}));
    let plain = fit_page(&parts, &focused, 0, u64::MAX).unwrap();
    let named: Vec<CoverageGap> = (0..40)
        .map(|place| {
            serde_json::from_value(json!({"reason": "repository_uncertain", "at": {
                "index_id": INDEX, "source_root_id": "src_03030303030303030303030303030303",
                "path": format!("vendor/{place:03}")
            }}))
            .unwrap()
        })
        .collect();
    parts.status.coverage = CoverageState::Partial;
    parts.status.coverage_gaps = named.clone();
    parts.status.coverage_gaps.push(CoverageGap::Restricted {});
    let whole = fit_page(&parts, &focused, 0, u64::MAX).unwrap();
    assert_eq!(whole.status.coverage_gaps.len(), 41);
    // The same page when every named gap has given way.
    let mut without = parts.clone();
    without.status.coverage_gaps = vec![CoverageGap::SizeBudget {}, CoverageGap::Restricted {}];
    let mut kept = BTreeSet::new();
    for limit in (size(&plain) - 900..=size(&whole)).step_by(113) {
        let page = fit_page(&parts, &focused, 0, limit).unwrap();
        assert!(size(&page) <= limit, "{limit}");
        let shown = page
            .status
            .coverage_gaps
            .iter()
            .filter(|gap| named.contains(gap))
            .count();
        assert_eq!(page.status.coverage_gaps[..shown], named[..shown]);
        let mut rest = page.status.coverage_gaps[shown..].to_vec();
        assert_eq!(rest.pop(), Some(CoverageGap::Restricted {}));
        let cut = shown < named.len();
        assert_eq!(rest, vec![CoverageGap::SizeBudget {}; usize::from(cut)]);
        assert_eq!(page.status.coverage, CoverageState::Partial);
        assert_eq!(page.status.index_freshness, parts.status.index_freshness);
        assert_eq!(page.status.folders, parts.status.folders);
        // No gap takes the room of a claim; what a claim leaves, gaps fill.
        let claims = profile(&page).claims.len();
        let most = fit_page(&without, &focused, 0, limit).unwrap();
        assert!(cut || claims == 8);
        assert_eq!(claims, profile(&most).claims.len(), "{limit}");
        assert_eq!(page.continuation, Some(format!("p_{claims}")));
        kept.insert((claims, shown));
    }
    assert!(kept.iter().any(|(claims, _)| *claims < 8), "{kept:?}");
    assert!(
        kept.iter().filter(|(claims, _)| *claims == 8).count() > 3,
        "{kept:?}"
    );
}

/// `scripts/dev/read_vectors.py` derives this state from the contract's digest
/// framing and a written list of the rules, without the Rust code.
#[test]
fn a_page_token_binds_the_version_of_every_rule() {
    let context: ReadContext = serde_json::from_value(json!({
        "scope": "0d".repeat(32),
        "publications": [{"index_id": INDEX, "revision": REVISION}]
    }))
    .unwrap();
    let operation = request(json!({"focus": "components"})).operation;
    let state = |context| sequence_state(&operation, context, None).unwrap();
    assert_eq!(
        state(&context).to_string(),
        "6a9d60ec27271af2a3d5390451cb5384b5f1ff63f9f7dfe6cac1121b750bb04a"
    );
    assert_ne!(
        state(&context).to_string(),
        "25daf331786cf696f10676962015aaa768e0ab57599ab21664178ddce1b89ff1"
    );
    assert_ne!(state(&context), context.state(SEARCH_VERSIONS).unwrap());
}
