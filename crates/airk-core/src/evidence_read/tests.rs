// SPDX-License-Identifier: Apache-2.0
//! Hand-written wire examples of `EvidenceRead`: one per base, operation,
//! reply and refusal. The expected JSON and values are typed here, never
//! produced by the encoder under test.
use super::*;
use crate::{
    evidence_report::CoverageState,
    location_selection::{LocationMode, LocationSelector},
    read_attempt::ReadClock,
    result_page::{HitKind, MatchMode, ResultCategory, ResultOrder, ResultTotal},
};
use serde_json::{Value, json};

const INDEX: &str = "idx_01010101010101010101010101010101";
const ROOT: &str = "src_03030303030303030303030303030303";
const REVISION: &str = "airk-r1:02020202020202020202020202020202:4:0505050505050505050505050505050505050505050505050505050505050505";

fn attempt() -> Value {
    json!({
        "schema": 1,
        "request_id": "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
        "clock": "windows_performance_counter",
        "expires_monotonic_ns": 9_000_000_000_u64,
        "remaining_ns": 5_000_000_000_u64
    })
}

fn decode<T: serde::de::DeserializeOwned>(value: Value) -> anyhow::Result<T> {
    Ok(serde_json::from_value(value)?)
}

#[test]
fn a_named_group_search_decodes_every_written_field() -> anyhow::Result<()> {
    let request: EvidenceReadRequest = decode(json!({
        "base": {"kind": "named", "name": "group:Payouts"},
        "operation": {"op": "search", "input": {
            "query": "settlement window",
            "match": "phrase",
            "kind": "definition",
            "filters": {"categories": ["code", "tests"], "exclude_extensions": [".d.ts"]},
            "order": "code_first",
            "limit": 12,
            "detail": true
        }},
        "usage_client": "cli",
        "read_attempt": attempt()
    }))?;
    assert_eq!(
        request.base,
        EvidenceBase::Named {
            name: "group:Payouts".into()
        }
    );
    let EvidenceOperation::Search(input) = &request.operation else {
        panic!("a search");
    };
    assert_eq!(input.query, "settlement window");
    assert_eq!(input.match_mode, MatchMode::Phrase);
    assert_eq!(input.kind, Some(HitKind::Definition));
    assert_eq!(
        input.filters.categories,
        [ResultCategory::Code, ResultCategory::Tests]
    );
    assert_eq!(input.filters.exclude_extensions, [".d.ts"]);
    assert_eq!(input.order, ResultOrder::CodeFirst);
    assert_eq!((input.limit, input.detail), (12, true));
    assert_eq!(request.operation.tool(), "search");
    assert_eq!(
        request.read_attempt.clock,
        ReadClock::WindowsPerformanceCounter
    );
    assert!(request.locations.include.is_none() && request.context.is_none());
    Ok(())
}

#[test]
fn defaults_fill_an_omitted_search_input() -> anyhow::Result<()> {
    let request: EvidenceReadRequest = decode(json!({
        "base": {"kind": "named", "name": "folder:Payments"},
        "operation": {"op": "search", "input": {"query": "payout"}},
        "usage_client": "cli",
        "read_attempt": attempt()
    }))?;
    let EvidenceOperation::Search(input) = &request.operation else {
        panic!("a search");
    };
    assert_eq!(input.match_mode, MatchMode::Terms);
    assert_eq!(input.order, ResultOrder::Best);
    assert_eq!((input.limit, input.kind, input.detail), (8, None, false));
    let limits = request.check().unwrap();
    assert_eq!((limits.time_ms, limits.max_bytes), (120_000, 262_144));
    Ok(())
}

#[test]
fn a_workspace_search_with_locations_and_a_later_page_decodes() -> anyhow::Result<()> {
    let request: EvidenceReadRequest = decode(json!({
        "base": {"kind": "workspace", "path": "/work/payments"},
        "locations": {
            "include": [
                {"mode": "subtree", "at": {"folder": "Payments", "path": "src/api"}},
                {"mode": "repository", "at": {"path": "@shared/tools"}}
            ],
            "exclude": [{"path": "src/api/old"}]
        },
        "operation": {"op": "search", "input": {"query": "refund", "match": "exact", "order": "path"}},
        "limits": {"time_ms": 30_000, "max_bytes": 65_536},
        "continuation": "p_AAAA",
        "context": {
            "scope": "0d".repeat(32),
            "publications": [{"index_id": INDEX, "revision": REVISION}]
        },
        "usage_client": "codex",
        "read_attempt": attempt()
    }))?;
    assert_eq!(
        request.base,
        EvidenceBase::Workspace {
            path: "/work/payments".into()
        }
    );
    let include = request.locations.include.as_ref().unwrap();
    assert_eq!(include[0].mode, LocationMode::Subtree);
    assert_eq!(
        include[0].at,
        LocationSelector {
            folder: Some("Payments".into()),
            path: "src/api".into()
        }
    );
    assert_eq!(include[1].mode, LocationMode::Repository);
    assert_eq!(request.locations.exclude[0].path, "src/api/old");
    let context = request.context.as_ref().unwrap();
    assert_eq!(context.publications[0].index_id.to_string(), INDEX);
    assert_eq!(
        context.publications[0].revision.unwrap().to_string(),
        REVISION
    );
    assert_eq!(request.continuation.as_deref(), Some("p_AAAA"));
    let limits = request.check().unwrap();
    assert_eq!((limits.time_ms, limits.max_bytes), (30_000, 65_536));
    Ok(())
}

#[test]
fn a_document_read_names_its_folder_and_keeps_the_document_budget() -> anyhow::Result<()> {
    let request: EvidenceReadRequest = decode(json!({
        "base": {"kind": "named", "name": "group:Payouts"},
        "operation": {"op": "read", "input": {
            "folder": "Payments",
            "path": "docs/settlement.md",
            "section": "Cut-off"
        }},
        "continuation": "airk-doc2:abc",
        "usage_client": "claude_code",
        "read_attempt": attempt()
    }))?;
    let EvidenceOperation::Read(input) = &request.operation else {
        panic!("a read");
    };
    assert_eq!(input.folder.as_deref(), Some("Payments"));
    assert_eq!(input.path.as_deref(), Some("docs/settlement.md"));
    assert_eq!(input.section.as_deref(), Some("Cut-off"));
    assert_eq!(request.operation.tool(), "read_document");
    let limits = request.check().unwrap();
    assert_eq!((limits.time_ms, limits.max_bytes), (5_000, 262_144));
    Ok(())
}

#[test]
fn malformed_requests_never_decode_or_pass_the_check() {
    let base = |operation: Value, extra: Value| {
        let mut request = json!({
            "base": {"kind": "named", "name": "Payments"},
            "operation": operation,
            "usage_client": "cli",
            "read_attempt": attempt()
        });
        for (key, value) in extra.as_object().unwrap() {
            request[key] = value.clone();
        }
        request
    };
    let search = |input: Value| json!({"op": "search", "input": input});
    for (name, request) in [
        (
            "unknown field",
            base(search(json!({"query": "x"})), json!({"reader": "agent"})),
        ),
        (
            "removed match",
            base(search(json!({"query": "x", "match": "all"})), json!({})),
        ),
        (
            "removed order",
            base(
                search(json!({"query": "x", "order": "relevance"})),
                json!({}),
            ),
        ),
        (
            "empty query",
            base(search(json!({"query": "  "})), json!({})),
        ),
        (
            "limit zero",
            base(search(json!({"query": "x", "limit": 0})), json!({})),
        ),
        (
            "limit 33",
            base(search(json!({"query": "x", "limit": 33})), json!({})),
        ),
        (
            "relative workspace",
            json!({
                "base": {"kind": "workspace", "path": "work/payments"},
                "operation": search(json!({"query": "x"})),
                "usage_client": "cli",
                "read_attempt": attempt()
            }),
        ),
        (
            "unknown operation",
            base(json!({"op": "list", "input": {}}), json!({})),
        ),
    ] {
        assert!(decode::<EvidenceReadRequest>(request).is_err(), "{name}");
    }
    for (name, limits) in [
        ("time above the search ceiling", json!({"time_ms": 120_001})),
        ("reply below 16 KiB", json!({"max_bytes": 16_383})),
        ("reply above 1 MiB", json!({"max_bytes": 1_048_577})),
    ] {
        let request: EvidenceReadRequest = decode(base(
            search(json!({"query": "x"})),
            json!({"limits": limits}),
        ))
        .unwrap();
        assert_eq!(
            request.check(),
            Err(EvidenceRefused::InvalidArguments),
            "{name}"
        );
    }
    let read: EvidenceReadRequest = decode(base(
        json!({"op": "read", "input": {"path": "a.md"}}),
        json!({"limits": {"time_ms": 5_001}}),
    ))
    .unwrap();
    assert_eq!(read.check(), Err(EvidenceRefused::InvalidArguments));
}

#[test]
fn a_search_reply_decodes_with_its_status_page_and_context() -> anyhow::Result<()> {
    let reply: EvidenceReadReply = decode(json!({
        "status": {
            "scope": "group:Payouts",
            "members": [{"index_id": INDEX, "name": "Payments", "revision": REVISION}],
            "selection": {"include": [
                {"mode": "subtree", "at": {"index_id": INDEX, "source_root_id": ROOT, "path": "src"}}
            ]},
            "coverage": "partial",
            "coverage_gaps": [{"reason": "restricted"}],
            "index_freshness": "current",
            "folders": [{"index_id": INDEX, "describes": "selection", "state": "current", "checked_unix_ms": 5}]
        },
        "result": {"op": "search", "output": {
            "results": [{
                "at": {"index_id": INDEX, "source_root_id": ROOT, "path": "src/payout.rs"},
                "path": "src/payout.rs",
                "revision": REVISION,
                "content_hash": "04".repeat(32),
                "category": "code",
                "hit": "definition",
                "text": "pub fn settle_payout()"
            }],
            "total": {"kind": "exact", "count": 9},
            "filtered": {"hid_every_match": false, "hidden": ["tests"]},
            "verification": []
        }},
        "continuation": "p_AAAA",
        "context": {"scope": "0d".repeat(32), "publications": [{"index_id": INDEX, "revision": REVISION}]}
    }))?;
    assert_eq!(reply.status.scope, "group:Payouts");
    assert_eq!(reply.status.coverage, CoverageState::Partial);
    let EvidenceResult::Search(output) = &reply.result else {
        panic!("a search output");
    };
    assert_eq!(output.total, ResultTotal::Exact { count: 9 });
    assert_eq!(output.results[0].hit, HitKind::Definition);
    assert_eq!(output.results[0].category, ResultCategory::Code);
    assert!(output.results[0].citation.is_none());
    assert_eq!(
        output.filtered,
        Some(FilterNotice {
            hid_every_match: false,
            hidden: vec![ResultCategory::Tests]
        })
    );
    assert_eq!(reply.continuation.as_deref(), Some("p_AAAA"));
    Ok(())
}

#[test]
fn every_refusal_has_its_written_code_and_agent_form() {
    // (code, what an agent receives, retryable)
    let written = [
        ("location_malformed", "location_malformed", false),
        ("invalid_arguments", "invalid_arguments", false),
        ("scope_required", "scoped_read_unavailable", false),
        ("scope_name_unknown", "scoped_read_unavailable", false),
        ("scope_name_ambiguous", "scoped_read_unavailable", false),
        ("location_folder_required", "scoped_read_unavailable", false),
        ("location_not_found", "scoped_read_unavailable", false),
        ("left_out_for_size", "left_out_for_size", false),
        ("repository_not_found", "scoped_read_unavailable", false),
        ("repository_unresolved", "scoped_read_unavailable", false),
        ("selection_empty", "scoped_read_unavailable", false),
        ("agent_scope_too_large", "scoped_read_unavailable", false),
        ("group_review_required", "scoped_read_unavailable", false),
        (
            "recipe_filter_unsupported",
            "recipe_filter_unsupported",
            false,
        ),
        ("continuation_invalid", "continuation_invalid", false),
        ("continuation_mismatch", "continuation_mismatch", false),
        ("stale_continuation", "stale_continuation", false),
        ("read_context_changed", "read_context_changed", false),
        ("brief_scope_too_large", "brief_scope_too_large", false),
        ("scoped_read_unavailable", "scoped_read_unavailable", false),
        ("read_attempt_expired", "read_attempt_expired", true),
        ("reference_invalid", "reference_invalid", false),
        ("reference_changed", "reference_changed", false),
        ("reference_not_found", "scoped_read_unavailable", false),
    ];
    for (code, agent, retryable) in written {
        let refused = EvidenceRefused::from_code(code).unwrap_or_else(|| panic!("{code}"));
        assert_eq!(refused.code(), code);
        assert_eq!(refused.for_agent().code(), agent, "{code}");
        let error = serde_json::to_value(refused.error()).unwrap();
        assert_eq!(error["code"], code);
        assert_eq!(error["retryable"], retryable, "{code}");
        assert!(error.get("details").is_none() && error.get("context").is_none());
        assert!(error.get("retry_after_ms").is_none(), "{code}");
    }
    assert_eq!(EvidenceRefused::from_code("registry_busy"), None);
}

#[test]
fn refusal_details_have_their_written_shapes() -> anyhow::Result<()> {
    let changed: EvidenceReadError = decode(json!({
        "code": "read_context_changed",
        "message": "the selection changed",
        "retryable": false,
        "details": {"kind": "changed", "what": "publication"},
        "context": {"scope": "0d".repeat(32), "publications": []}
    }))?;
    assert_eq!(
        changed.details,
        Some(ErrorDetails::Changed {
            what: ChangedBinding::Publication
        })
    );
    let ambiguous: EvidenceReadError = decode(json!({
        "code": "scope_name_ambiguous",
        "message": "more than one folder or group has this name",
        "retryable": false,
        "details": {"kind": "candidates", "names": [format!("folder:{INDEX}")]}
    }))?;
    assert!(matches!(
        ambiguous.details,
        Some(ErrorDetails::Candidates { ref names }) if names.len() == 1
    ));
    assert!(
        decode::<EvidenceReadError>(json!({
            "code": "read_context_changed", "message": "", "retryable": false,
            "details": {"kind": "changed", "what": "access"}
        }))
        .is_err(),
        "a lost access is never a changed binding"
    );
    Ok(())
}

#[test]
fn member_replies_have_their_written_states() -> anyhow::Result<()> {
    let unpublished: EvidenceMemberReply = decode(json!({"state": "unpublished"}))?;
    assert!(matches!(unpublished, EvidenceMemberReply::Unpublished));
    let refused: EvidenceMemberReply = decode(json!({
        "state": "refused",
        "code": "repository_unresolved",
        "evaluated": REVISION,
    }))?;
    assert!(matches!(
        refused,
        EvidenceMemberReply::Refused {
            code: EvidenceRefused::RepositoryUnresolved,
            total_lines: None,
            ..
        }
    ));
    // A refusal without a line count is written as before. Only a read that
    // starts after the last line of the file carries one.
    assert_eq!(
        serde_json::to_value(&refused)?,
        json!({"state": "refused", "code": "repository_unresolved", "evaluated": REVISION})
    );
    let counted = json!({
        "state": "refused",
        "code": "invalid_arguments",
        "evaluated": REVISION,
        "total_lines": 4,
    });
    let past: EvidenceMemberReply = decode(counted.clone())?;
    assert!(matches!(
        past,
        EvidenceMemberReply::Refused {
            code: EvidenceRefused::InvalidArguments,
            total_lines: Some(4),
            ..
        }
    ));
    assert_eq!(serde_json::to_value(&past)?, counted);
    // A refusal without the publication it was decided against proves nothing.
    assert!(
        decode::<EvidenceMemberReply>(json!({"state": "refused", "code": "repository_unresolved"}))
            .is_err()
    );
    let member: EvidenceMember = decode(json!({
        "audience": "agent",
        "index_id": INDEX,
        "roots": [{"source_root_id": ROOT, "aliases": []}],
        "selection": {
            "index_id": INDEX,
            "arms": [{"include": {
                "at": {"index_id": INDEX, "source_root_id": ROOT, "path": ""},
                "repository": null
            }}],
            "exclude": [],
        },
        "included": [{"index_id": INDEX, "source_root_id": ROOT, "path": "src"}],
        "excluded": [],
        "repositories": [],
        "refresh": null,
        "operation": {"search": {"input": {"query": "payout"}, "depth": 16}}
    }))?;
    assert!(matches!(
        member.operation,
        MemberOperation::Search { depth: 16, .. }
    ));
    let located: MemberOutput = decode(json!({"located": [true, false]}))?;
    assert!(matches!(located, MemberOutput::Located(rows) if rows == [true, false]));
    Ok(())
}

fn freshness(
    n: u8,
    state: crate::index_freshness::IndexFreshness,
) -> crate::index_freshness::FolderFreshness {
    crate::index_freshness::FolderFreshness {
        index_id: Some(IndexId::from_identity(
            crate::identity::Incarnation::from_bytes([n; 16]),
        )),
        describes: crate::index_freshness::FreshnessCoverage::Selection,
        state,
        reason: (state == crate::index_freshness::IndexFreshness::Unknown)
            .then_some(crate::index_freshness::FreshnessReason::EvidenceUnavailable),
        checked_unix_ms: 5,
        last_reconciled_unix_ms: None,
        changes: None,
        job: None,
        failure: None,
    }
}

fn read_status(
    folders: Vec<crate::index_freshness::FolderFreshness>,
    summary: Option<crate::index_freshness::IndexFreshness>,
    partial: bool,
) -> anyhow::Result<crate::evidence_report::ReadStatus> {
    use crate::evidence_report::{CoverageGap, ReadStatus, SelectedMember};
    let member = |n: u8, name: &str| SelectedMember {
        index_id: IndexId::from_identity(crate::identity::Incarnation::from_bytes([n; 16])),
        name: name.into(),
        revision: RevisionToken {
            incarnation: crate::identity::Incarnation::from_bytes([n; 16]),
            generation: 1,
            revision: Sha256Digest::from_bytes([n; 32]),
        },
    };
    ReadStatus {
        scope: "selection".into(),
        members: vec![member(1, "Payments"), member(2, "Exporter")],
        selection: crate::location_selection::LocationSet {
            include: Vec::new(),
            exclude: Vec::new(),
        },
        coverage: if partial {
            CoverageState::Partial
        } else {
            CoverageState::Complete
        },
        coverage_gaps: if partial {
            vec![CoverageGap::MemberUnavailable {
                index_id: IndexId::from_identity(crate::identity::Incarnation::from_bytes([3; 16])),
                cause: None,
            }]
        } else {
            Vec::new()
        },
        index_freshness: summary,
        folders,
    }
    .checked()
}

/// S3: freshness records are distinct reported members in member order; the
/// summary is their least certain state, or `unknown` beside an unread
/// member; only the folder tree reports none.
#[test]
fn freshness_records_follow_the_members_and_the_summary_admits_an_unread_member() {
    use crate::index_freshness::IndexFreshness::{Current, Unknown};
    assert!(
        read_status(
            vec![freshness(1, Current), freshness(2, Unknown)],
            Some(Unknown),
            false
        )
        .is_ok()
    );
    assert!(
        read_status(
            vec![freshness(2, Current), freshness(1, Current)],
            Some(Current),
            false
        )
        .is_err()
    );
    assert!(
        read_status(
            vec![freshness(1, Current), freshness(1, Current)],
            Some(Current),
            false
        )
        .is_err()
    );
    assert!(read_status(vec![freshness(4, Current)], Some(Current), false).is_err());
    // An unread member always makes the selection unknown, and nothing else
    // does while the others are current.
    assert!(read_status(vec![freshness(1, Current)], Some(Unknown), true).is_ok());
    assert!(read_status(vec![freshness(1, Current)], Some(Unknown), false).is_err());
    assert!(read_status(vec![freshness(1, Current)], Some(Current), true).is_err());
    assert!(read_status(vec![freshness(1, Current)], Some(Current), false).is_ok());
    // No member could be read: the summary is unknown and says why.
    assert!(read_status(Vec::new(), Some(Unknown), true).is_ok());
    assert!(read_status(Vec::new(), Some(Unknown), false).is_err());
    assert!(read_status(Vec::new(), Some(Current), true).is_err());
    // The tree's exception: no records and no summary.
    assert!(read_status(Vec::new(), None, false).is_ok());
}

/// A4: only a folder that could not be read turns the summary unknown.
#[test]
fn another_gap_never_makes_a_current_selection_unknown() -> anyhow::Result<()> {
    use crate::{
        evidence_report::CoverageGap,
        index_freshness::IndexFreshness::{Current, Unknown},
    };
    let mut status = read_status(vec![freshness(1, Current)], Some(Unknown), true)?;
    status.coverage_gaps = vec![CoverageGap::Restricted {}];
    assert!(status.checked().is_err());
    Ok(())
}

/// Row 17: whatever room the gaps get, the one that explains an `unknown`
/// summary stays, so a fitted status still decodes and never claims `current`.
#[test]
fn fitted_gaps_keep_the_reason_for_an_unknown_summary() -> anyhow::Result<()> {
    use crate::{
        evidence_report::CoverageGap,
        index_freshness::IndexFreshness::{Current, Unknown},
        location_selection::Location,
    };
    let folder = |n: u8| IndexId::from_identity(crate::identity::Incarnation::from_bytes([n; 16]));
    let unread = |n| CoverageGap::MemberUnavailable {
        index_id: folder(n),
        cause: None,
    };
    let long = CoverageGap::RepositoryUncertain {
        at: Location {
            index_id: folder(1),
            source_root_id: crate::index_catalog::SourceRootId::from_identity(
                crate::identity::Incarnation::from_bytes([9; 16]),
            ),
            path: "d".repeat(4_000),
        },
    };
    let all = std::collections::BTreeSet::from([
        unread(3),
        unread(4),
        long.clone(),
        CoverageGap::Restricted {},
    ]);
    let both = serde_json::to_vec(&unread(3))?.len() as u64 * 2 + 2;
    for (room, expected) in [
        (
            u64::MAX,
            vec![unread(3), unread(4), long, CoverageGap::Restricted {}],
        ),
        (
            both,
            vec![
                unread(3),
                unread(4),
                CoverageGap::SizeBudget {},
                CoverageGap::Restricted {},
            ],
        ),
        (
            0,
            vec![
                unread(3),
                CoverageGap::SizeBudget {},
                CoverageGap::Restricted {},
            ],
        ),
    ] {
        let gaps = CoverageGap::fitted(all.clone(), room);
        assert_eq!(gaps, expected, "{room} bytes");
        let mut status = read_status(vec![freshness(1, Current)], Some(Unknown), true)?;
        status.coverage_gaps = gaps;
        let sent = serde_json::to_value(status)?;
        let read: crate::evidence_report::ReadStatus = serde_json::from_value(sent.clone())?;
        assert_eq!(read.index_freshness, Some(Unknown));
        let mut claimed = sent;
        claimed["index_freshness"] = "current".into();
        assert!(serde_json::from_value::<crate::evidence_report::ReadStatus>(claimed).is_err());
    }
    Ok(())
}

/// One reply can name everything that is missing from a folder. Each kind
/// keeps its own word and its own counts, and none replaces another.
#[test]
fn one_reply_names_every_kind_of_content_that_is_missing() -> anyhow::Result<()> {
    use crate::index_freshness::IndexFreshness::{Current, Unknown};
    let folder = IndexId::from_identity(crate::identity::Incarnation::from_bytes([1; 16]));
    let gaps = [
        CoverageGap::Restricted {},
        CoverageGap::RenamedImport { index_id: folder },
        CoverageGap::SkippedLinks {
            index_id: folder,
            links: Some(3),
            directories: Some(2),
        },
        CoverageGap::FilesInUse {
            index_id: folder,
            files: Some(5),
            stale_files: Some(0),
        },
        CoverageGap::LeftOutForSize {
            index_id: folder,
            folders: Some(4),
            paths: vec!["runs".into()],
        },
        CoverageGap::GeneratedFiles {
            index_id: folder,
            files: Some(6),
        },
    ];
    let mut status = read_status(vec![freshness(1, Current)], Some(Unknown), true)?;
    status.index_freshness = Some(Current);
    status.coverage_gaps = CoverageGap::fitted(gaps.into(), u64::MAX);
    let sent = serde_json::to_value(&status)?;
    assert_eq!(
        sent["coverage_gaps"],
        serde_json::json!([
            {"reason": "left_out_for_size", "index_id": folder, "folders": 4, "paths": ["runs"]},
            {"reason": "files_in_use", "index_id": folder, "files": 5, "stale_files": 0},
            {"reason": "skipped_links", "index_id": folder, "links": 3, "directories": 2},
            {"reason": "generated_files", "index_id": folder, "files": 6},
            {"reason": "renamed_import", "index_id": folder},
            {"reason": "restricted"},
        ])
    );
    let read: crate::evidence_report::ReadStatus = serde_json::from_value(sent)?;
    assert_eq!(read, status);
    Ok(())
}

/// The names of the folders that were left out go first, then their number,
/// and only then the gap itself.
#[test]
fn a_gap_for_the_size_loses_its_names_before_its_number() {
    let folder = IndexId::from_identity(crate::identity::Incarnation::from_bytes([1; 16]));
    let gap = |folders, paths: &[&str]| CoverageGap::LeftOutForSize {
        index_id: folder,
        folders,
        paths: paths.iter().map(|path| (*path).to_owned()).collect(),
    };
    let forms = [
        gap(Some(28), &["testdata/runs", "logs"]),
        gap(Some(28), &[]),
        gap(None, &[]),
    ];
    let held = |form: &CoverageGap| serde_json::to_vec(form).unwrap().len() as u64 + 1;
    let fitted = |bytes| {
        let all = [forms[0].clone(), CoverageGap::Restricted {}].into();
        CoverageGap::fitted(all, bytes)
    };
    for (place, form) in forms.iter().enumerate() {
        let whole = [form.clone(), CoverageGap::Restricted {}];
        assert_eq!(fitted(held(form)), whole);
        let shorter = match forms.get(place + 1) {
            Some(next) => [next.clone(), CoverageGap::Restricted {}],
            None => [CoverageGap::SizeBudget {}, CoverageGap::Restricted {}],
        };
        assert_eq!(fitted(held(form) - 1), shorter);
    }
}

/// Row 17: the literal order of the keys of a status.
#[test]
fn a_status_has_its_keys_in_the_frozen_order() -> anyhow::Result<()> {
    use crate::index_freshness::IndexFreshness::Unknown;
    let status = read_status(vec![freshness(1, Unknown)], Some(Unknown), true)?;
    let sent = serde_json::to_string(&status)?;
    let keys = [
        "{\"scope\":",
        ",\"members\":",
        ",\"selection\":{",
        ",\"coverage\":",
        ",\"coverage_gaps\":[",
        ",\"index_freshness\":\"unknown\"",
        ",\"folders\":[",
    ];
    let mut rest = sent.as_str();
    for key in keys {
        assert_eq!(sent.matches(key).count(), 1, "{key} in {sent}");
        let at = rest
            .find(key)
            .ok_or_else(|| anyhow::anyhow!("{key} in {sent}"))?;
        rest = &rest[at + key.len()..];
    }
    Ok(())
}

/// Who reads is the service's to say. The private request always names it, and
/// a public one that tries is refused.
#[test]
fn only_the_private_request_names_the_reader() -> anyhow::Result<()> {
    let member = json!({
        "audience": "owner",
        "index_id": "idx_01010101010101010101010101010101",
        "roots": [],
        "selection": {
            "index_id": "idx_01010101010101010101010101010101",
            "arms": [],
            "exclude": [],
        },
        "included": [],
        "excluded": [],
        "repositories": [],
        "refresh": null,
        "operation": {"locate": {"at": [], "files": false}},
    });
    assert_eq!(
        serde_json::from_value::<EvidenceMember>(member.clone())?.audience,
        ReadAudience::Owner
    );
    let mut unnamed = member;
    unnamed
        .as_object_mut()
        .expect("an object")
        .remove("audience");
    assert!(serde_json::from_value::<EvidenceMember>(unnamed).is_err());

    let request = json!({
        "base": {"kind": "workspace", "path": "/work/payments"},
        "operation": {"op": "search", "input": {"query": "needle"}},
        "usage_client": "cli",
        "read_attempt": attempt(),
    });
    assert!(serde_json::from_value::<EvidenceReadRequest>(request.clone()).is_ok());
    for audience in ["owner", "agent"] {
        let mut named = request.clone();
        named["audience"] = audience.into();
        assert!(serde_json::from_value::<EvidenceReadRequest>(named).is_err());
    }
    Ok(())
}

/// Row 16: 256 terms are the most one query holds. A legal 512-byte query of
/// 256 joined words has one more, the whole identifier, and its text alone is
/// enough to refuse it.
#[test]
fn a_query_with_too_many_terms_is_refused_from_its_text() -> anyhow::Result<()> {
    let ask = |parts: usize| -> anyhow::Result<EvidenceReadRequest> {
        let query: String = ('A'..='Z')
            .flat_map(|upper| ('a'..='z').map(move |lower| format!("{upper}{lower}")))
            .take(parts)
            .collect();
        assert_eq!(query.len(), 2 * parts);
        decode(json!({
            "base": {"kind": "named", "name": "folder:Payments"},
            "operation": {"op": "search", "input": {"query": query}},
            "usage_client": "cli",
            "read_attempt": attempt()
        }))
    };
    assert!(ask(255)?.check().is_ok());
    assert_eq!(ask(256)?.check(), Err(EvidenceRefused::InvalidArguments));
    Ok(())
}

/// A4: a selection's record holds no state, count or job of the whole folder,
/// so an agent cannot learn that something it may not read changed.
#[test]
fn a_selection_never_reports_the_whole_folders_state() {
    use crate::index_freshness::{
        FreshnessCoverage, FreshnessReason,
        IndexFreshness::{ChangesDetected, Current, Unknown},
    };
    let accepts = |record: crate::index_freshness::FolderFreshness| {
        let state = record.state;
        read_status(vec![record], Some(state), false).is_ok()
    };
    let mut current = freshness(1, Current);
    current.last_reconciled_unix_ms = Some(4);
    assert!(accepts(current.clone()));
    let mut reason = current.clone();
    reason.reason = Some(FreshnessReason::EvidenceUnavailable);
    assert!(!accepts(reason));
    let changed = freshness(1, ChangesDetected);
    assert!(!accepts(changed.clone()));
    // The same state of a whole folder is the owner's to see.
    let mut whole = changed;
    whole.describes = FreshnessCoverage::Folder;
    assert!(accepts(whole));
    let unknown = freshness(1, Unknown);
    assert!(accepts(unknown.clone()));
    let mut dated = unknown.clone();
    dated.last_reconciled_unix_ms = Some(4);
    assert!(!accepts(dated));
    let mut unexplained = unknown;
    unexplained.reason = None;
    assert!(!accepts(unexplained));
}

/// Section 2: an evidence reply states freshness and a folder tree does not.
#[test]
fn each_reply_kind_refuses_the_other_kinds_freshness() -> anyhow::Result<()> {
    use crate::index_freshness::IndexFreshness::{Current, Unknown};
    let mut stated = read_status(vec![freshness(1, Current)], Some(Unknown), true)?;
    // The second reported member has no record.
    assert!(stated.clone().for_evidence().is_err());
    stated.members.truncate(1);
    assert!(stated.clone().for_evidence().is_ok());
    assert!(stated.clone().for_tree().is_err());
    let silent = read_status(Vec::new(), None, false)?;
    assert!(silent.clone().for_tree().is_ok());
    assert!(silent.clone().for_evidence().is_err());

    let context = json!({"scope": "0d".repeat(32), "publications": []});
    let evidence = |status: &crate::evidence_report::ReadStatus| {
        decode::<EvidenceReadReply>(json!({
            "status": status,
            "result": {"op": "search", "output": {
                "results": [], "total": {"kind": "exact", "count": 0}, "verification": []
            }},
            "context": context,
        }))
    };
    assert!(evidence(&stated).is_ok());
    assert!(evidence(&silent).is_err());
    let tree = |status: &crate::evidence_report::ReadStatus| {
        decode::<crate::location_tree::LocationTreeReply>(json!({
            "status": status, "rows": [], "total": {"kind": "exact", "count": 0},
        }))
    };
    let refused = tree(&stated).unwrap_err().to_string();
    assert!(refused.contains("reports no freshness"), "{refused}");
    Ok(())
}

/// Section 2: `code_first` puts code and tests before other evidence, and
/// neither before the other, so relevance still decides between them.
#[test]
fn code_first_promotes_code_and_tests_together() {
    let key = |order, category| {
        order_key(
            order,
            category,
            decode(json!(ROOT)).unwrap(),
            "a.rs",
            || None,
        )
    };
    let code_first = |category| key(ResultOrder::CodeFirst, category);
    assert_eq!(
        code_first(ResultCategory::Code),
        code_first(ResultCategory::Tests)
    );
    for later in [
        ResultCategory::Configuration,
        ResultCategory::Documents,
        ResultCategory::Misc,
    ] {
        assert!(code_first(ResultCategory::Tests) < code_first(later));
    }
    // `documents_first` is unchanged: tests are not documents.
    let documents_first = |category| key(ResultOrder::DocumentsFirst, category);
    assert!(documents_first(ResultCategory::Documents) < documents_first(ResultCategory::Tests));
}

/// Section 2, row 16: a document in an evidence reply is closed at every
/// depth, while a document reply on its own still ignores a later field.
#[test]
fn a_document_in_a_reply_refuses_an_unknown_field_at_any_depth() -> anyhow::Result<()> {
    let written = json!({
        "schema": crate::agent_assist::document::DOCUMENT_SCHEMA,
        "path": "Spec.docx",
        "revision": REVISION,
        "outcome": "found",
        "locations": [{
            "text": "Payouts settle daily.",
            "start_line": 1,
            "end_line": 1,
            "location": {"Block": {"number": 1}},
        }],
        "truncated": false,
        "indexed_detail_limited": false,
    });
    let output = |mut reply: Value| {
        reply["kind"] = json!("document");
        decode::<ReadOutput>(reply)
    };
    assert!(matches!(output(written.clone())?, ReadOutput::Document(_)));
    let mut top = written.clone();
    top["later"] = json!(1);
    assert!(output(top.clone()).is_err());
    assert!(decode::<crate::agent_assist::document::DocumentReply>(top).is_ok());
    let mut nested = written;
    nested["locations"][0]["later"] = json!(1);
    assert!(output(nested.clone()).is_err());
    assert!(decode::<crate::agent_assist::document::DocumentReply>(nested).is_ok());
    Ok(())
}

#[test]
fn same_file_office_locators_order_by_their_numbers() {
    use crate::DocumentLocation::{Lines, Slide, WorksheetRow};
    let row = |row: usize| WorksheetRow {
        sheet: "Payouts".into(),
        row,
    };
    // Numbers compare as numbers: row 3 before row 10, slide 2 before 10.
    assert!(locator_key(&row(3)) < locator_key(&row(10)));
    assert!(locator_key(&Slide { number: 2 }) < locator_key(&Slide { number: 10 }));
    assert!(locator_key(&Lines { start: 9, end: 9 }) < locator_key(&Lines { start: 10, end: 10 }));
    // A wider span at the same start follows the narrower one.
    assert!(locator_key(&Lines { start: 4, end: 4 }) < locator_key(&Lines { start: 4, end: 6 }));
    // Two different locators never share a key.
    assert_ne!(
        locator_key(&row(3)),
        locator_key(&WorksheetRow {
            sheet: "Limits".into(),
            row: 3,
        })
    );
}

/// The worked page token of `scripts/dev/read_vectors.py`, derived there from
/// the contract's framing without this code: page 1 of `payout` in
/// `group:Payouts` at the publication `REVISION` of `INDEX`.
const TOKEN: &str = "p_016fff052e510db7ad86b86c9eb3c4f854fb5fe5edbb941d219667febd0db26c0800000001";
const REQUEST_DIGEST: &str = "6fff052e510db7ad86b86c9eb3c4f8541c733c90c68899806e9c368123d81d5d";
const STATE_DIGEST: &str = "fb5fe5edbb941d219667febd0db26c082195e4bc289c452dce22308cfff3457f";

fn written(text: &str) -> String {
    text.replace("{INDEX}", INDEX)
        .replace("{ROOT}", ROOT)
        .replace("{REVISION}", REVISION)
        .replace("{TOKEN}", TOKEN)
        .replace("{SEARCH_REF}", SEARCH_REF)
        .replace("{READ_REF}", READ_REF)
        .replace("{SCOPE}", &"0d".repeat(32))
        .replace("{HASH}", &"04".repeat(32))
        .replace(char::is_whitespace, "")
        .replace('~', " ")
}

const ATTEMPT: &str = r#""read_attempt":{"schema":1,"request_id":"0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a","clock":"windows_performance_counter","expires_monotonic_ns":9000000000,"remaining_ns":5000000000}"#;
const CONTEXT: &str =
    r#"{"scope":"{SCOPE}","publications":[{"index_id":"{INDEX}","revision":"{REVISION}"}]}"#;

/// One protocol-3 frame decodes and encodes back to exactly its written bytes.
fn frame<T: Serialize + serde::de::DeserializeOwned>(text: &str) -> anyhow::Result<T> {
    let value: T = serde_json::from_str(text)?;
    assert_eq!(serde_json::to_string(&value)?, text);
    Ok(value)
}

fn request_frame(text: &str) -> anyhow::Result<EvidenceReadRequest> {
    let control: crate::service::ControlRequest = frame(text)?;
    assert_eq!(control.protocol, crate::service::PROTOCOL_VERSION);
    assert_eq!(control.protocol, 3);
    // Section 5's transport rows for the method.
    assert_eq!(control.method.request_frame_budget(), 128 * 1024);
    assert_eq!(control.method.response_frame_budget(), 4 * 1024 * 1024);
    assert_eq!(
        control.method.metadata_relay_refusal(),
        Some("console_method_not_reviewed")
    );
    match control.method {
        crate::service::ControlMethod::EvidenceRead { request } => Ok(*request),
        _ => anyhow::bail!("an evidence read frame"),
    }
}

fn reply_frame(text: &str) -> anyhow::Result<EvidenceReadReply> {
    match frame::<crate::service::ControlResponse>(text)? {
        crate::service::ControlResponse::EvidenceRead { reply } => Ok(*reply),
        _ => anyhow::bail!("an evidence reply frame"),
    }
}

fn error_frame(text: &str) -> anyhow::Result<EvidenceReadError> {
    match frame::<crate::service::ControlResponse>(text)? {
        crate::service::ControlResponse::EvidenceReadFailed { error } => Ok(*error),
        _ => anyhow::bail!("an evidence refusal frame"),
    }
}

#[test]
fn complete_protocol_3_frames_keep_their_written_bytes() -> anyhow::Result<()> {
    use crate::{identity::Sha256Digest, read_continuation};

    // A named group search, first page of one result.
    let first = request_frame(&written(&format!(
        r#"{{"protocol":3,"method":{{"evidence_read":{{"request":{{
            "base":{{"kind":"named","name":"group:Payouts"}},
            "locations":{{}},
            "operation":{{"op":"search","input":{{"query":"payout","match":"terms","kind":null,
                "filters":{{}},"order":"best","limit":1,"detail":false}}}},
            "limits":{{"time_ms":null,"max_bytes":null}},
            "usage_client":"cli",{ATTEMPT}}}}}}}}}"#
    )))?;
    let limits = first.check().map_err(anyhow::Error::from)?;
    assert_eq!(
        limits,
        ReadLimits {
            time_ms: 120_000,
            max_bytes: 262_144
        }
    );
    let request = first.digest(&limits)?;
    assert_eq!(request.to_string(), REQUEST_DIGEST);

    // Its reply: one cited definition of nine, a token and the context.
    let page = reply_frame(&written(
        r#"{"status":"evidence_read","reply":{
            "status":{"scope":"group:Payouts",
                "members":[{"index_id":"{INDEX}","name":"Payments","revision":"{REVISION}"}],
                "selection":{"include":[{"mode":"subtree","at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"src"}}]},
                "coverage":"complete","index_freshness":"current",
                "folders":[{"index_id":"{INDEX}","describes":"selection","state":"current","checked_unix_ms":1766000000000}]},
            "result":{"op":"search","output":{"results":[{
                "at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"src/payout.rs"},
                "path":"src/payout.rs","revision":"{REVISION}","content_hash":"{HASH}",
                "category":"code","hit":"definition","text":"pub~fn~settle_payout()",
                "definition":{"name":"settle_payout","start_line":12,"end_line":30},
                "citation":{"at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"src/payout.rs"},
                    "revision":"{REVISION}","content_hash":"{HASH}","location":{"Lines":{"start":12,"end":12}}},
                "ref":"{SEARCH_REF}"}],
                "total":{"kind":"exact","count":9},
                "verification":[{"at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"src/payout.rs"},"check":"matched"}]}},
            "continuation":"{TOKEN}",
            "context":{"scope":"{SCOPE}","publications":[{"index_id":"{INDEX}","revision":"{REVISION}"}]}}}"#,
    ))?;
    let state = page.context.state(SEARCH_VERSIONS)?;
    assert_eq!(state.to_string(), STATE_DIGEST);
    // The token the service issues after one result is the worked token, and
    // it resumes at that position under the same request and state.
    assert_eq!(read_continuation::issue(&request, &state, 1)?, TOKEN);
    assert_eq!(page.continuation.as_deref(), Some(TOKEN));
    assert_eq!(
        read_continuation::resume(TOKEN, &request, &state, MAX_DEPTH),
        Ok(1)
    );
    let other = Sha256Digest::from_bytes([9; 32]);
    assert_eq!(
        read_continuation::resume(TOKEN, &request, &other, MAX_DEPTH),
        Err(read_continuation::ContinuationRefused::Stale)
    );
    assert_eq!(
        read_continuation::resume(TOKEN, &other, &state, MAX_DEPTH),
        Err(read_continuation::ContinuationRefused::Mismatch)
    );

    // The next page sends the token and the context back unchanged; neither
    // is part of the request digest.
    let second = request_frame(&written(&format!(
        r#"{{"protocol":3,"method":{{"evidence_read":{{"request":{{
            "base":{{"kind":"named","name":"group:Payouts"}},
            "locations":{{}},
            "operation":{{"op":"search","input":{{"query":"payout","match":"terms","kind":null,
                "filters":{{}},"order":"best","limit":1,"detail":false}}}},
            "limits":{{"time_ms":null,"max_bytes":null}},
            "continuation":"{{TOKEN}}","context":{CONTEXT},
            "usage_client":"cli",{ATTEMPT}}}}}}}}}"#
    )))?;
    assert_eq!(
        second.digest(&second.check().map_err(anyhow::Error::from)?)?,
        request
    );
    assert_eq!(second.context.as_ref(), Some(&page.context));

    // A workspace base reading lines of a code file.
    let read = request_frame(&written(&format!(
        r#"{{"protocol":3,"method":{{"evidence_read":{{"request":{{
            "base":{{"kind":"workspace","path":"/work/payments"}},
            "locations":{{}},
            "operation":{{"op":"read","input":{{"folder":"Payments","path":"src/payout.rs",
                "ref":null,"outline":false,
                "lines":{{"start":10,"end":30}},"section":null,"slide":null,"block":null,
                "table":null,"row":null,"sheet":null,"range":null,"header":null,
                "phrase":null,"detail":false}}}},
            "limits":{{"time_ms":5000,"max_bytes":65536}},
            "usage_client":"cli",{ATTEMPT}}}}}}}}}"#
    )))?;
    assert_eq!(
        read.check().map_err(anyhow::Error::from)?,
        ReadLimits {
            time_ms: 5_000,
            max_bytes: 65_536
        }
    );
    let code = reply_frame(&written(
        r#"{"status":"evidence_read","reply":{
            "status":{"scope":"folder:Payments",
                "members":[{"index_id":"{INDEX}","name":"Payments","revision":"{REVISION}"}],
                "selection":{"include":[{"mode":"subtree","at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"src"}}]},
                "coverage":"complete","index_freshness":"current",
                "folders":[{"index_id":"{INDEX}","describes":"folder","state":"current","checked_unix_ms":1766000000000}]},
            "result":{"op":"read","output":{"kind":"code",
                "at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"src/payout.rs"},
                "path":"src/payout.rs","language":"rust","lines":{"start":10,"end":12},
                "total_lines":12,"truncated":false,"text":"//~ten\n//~eleven\n}",
                "verification":"matched",
                "citation":{"at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"src/payout.rs"},
                    "revision":"{REVISION}","content_hash":"{HASH}","location":{"Lines":{"start":10,"end":12}}},
                "ref":"{READ_REF}"}},
            "context":{"scope":"{SCOPE}","publications":[{"index_id":"{INDEX}","revision":"{REVISION}"}]}}}"#,
    ))?;
    let EvidenceResult::Read(output) = &code.result else {
        anyhow::bail!("a read output");
    };
    let ReadOutput::Code(lines) = output.as_ref() else {
        anyhow::bail!("a code read");
    };
    assert_eq!(lines.lines, LineSpan { start: 10, end: 12 });
    assert_eq!(code.continuation, None);

    // Typed refusals: context and details, a service retry, and the expired
    // attempt, each exactly as written.
    let changed = error_frame(&written(&format!(
        r#"{{"status":"evidence_read_failed","error":{{"code":"read_context_changed",
            "message":"the~selection~or~a~publication~changed~since~this~read~began.~Start~again",
            "retryable":false,"details":{{"kind":"changed","what":"publication"}},
            "context":{CONTEXT}}}}}"#
    )))?;
    let mut expected = EvidenceRefused::ReadContextChanged.error();
    expected.details = Some(ErrorDetails::Changed {
        what: ChangedBinding::Publication,
    });
    expected.context = Some(page.context.clone());
    assert_eq!(changed, expected);
    let folder = error_frame(&written(
        r#"{"status":"evidence_read_failed","error":{"code":"location_folder_required",
            "message":"more~than~one~folder~could~hold~this~path.~Name~the~folder",
            "retryable":false,"details":{"kind":"candidates",
            "names":["folder:idx_01010101010101010101010101010101","folder:idx_02020202020202020202020202020202"]}}}"#,
    ))?;
    assert_eq!(folder.code, "location_folder_required");
    let busy = error_frame(&written(
        r#"{"status":"evidence_read_failed","error":{"code":"registry_busy",
            "message":"the~service~is~busy.~Try~again","retryable":true,"retry_after_ms":250}}"#,
    ))?;
    assert_eq!((busy.retryable, busy.retry_after_ms), (true, Some(250)));
    let expired = error_frame(&written(
        r#"{"status":"evidence_read_failed","error":{"code":"read_attempt_expired",
            "message":"the~call's~time~ran~out~before~the~read.~Send~it~again~with~a~new~attempt",
            "retryable":true}}"#,
    ))?;
    assert_eq!(expired, EvidenceRefused::ReadAttemptExpired.error());
    let invalid = error_frame(&written(
        r#"{"status":"evidence_read_failed","error":{"code":"invalid_arguments",
            "message":"the~operation~input~or~its~limits~are~invalid","retryable":false}}"#,
    ))?;
    assert_eq!(invalid, EvidenceRefused::InvalidArguments.error());

    // Closed types: an unknown operation and an unknown field never decode.
    for refused in [
        r#"{"protocol":3,"method":{"evidence_read":{"request":{"base":{"kind":"named","name":"group:Payouts"},"operation":{"op":"related","input":{}},"usage_client":"cli",ATTEMPT}}}}"#,
        r#"{"protocol":3,"method":{"evidence_read":{"request":{"base":{"kind":"named","name":"group:Payouts"},"operation":{"op":"search","input":{"query":"payout"}},"scope":"all","usage_client":"cli",ATTEMPT}}}}"#,
    ] {
        let text = refused.replace("ATTEMPT", ATTEMPT);
        assert!(serde_json::from_str::<crate::service::ControlRequest>(&text).is_err());
    }
    Ok(())
}

/// Lines 12 and 10–12 of `src/payout.rs`, as `scripts/dev/read_vectors.py`
/// writes their references.
const SEARCH_REF: &str = "ref_AQEBAQEBAQEBAQEBAQEBAQEDAwMDAwMDAwMDAwMDAwMDBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQNc3JjL3BheW91dC5ycwAMDABGRqQBgk5r8A";
const READ_REF: &str = "ref_AQEBAQEBAQEBAQEBAQEBAQEDAwMDAwMDAwMDAwMDAwMDBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQNc3JjL3BheW91dC5ycwAKDAAuln_TzbkzRg";

/// The requests that name a reference, an outline or a map, and the replies
/// to them, byte for byte.
#[test]
fn map_verify_and_outline_frames_keep_their_written_bytes() -> anyhow::Result<()> {
    let request = |operation: &str| {
        request_frame(
            &written(
                r#"{"protocol":3,"method":{"evidence_read":{"request":{
                    "base":{"kind":"named","name":"group:Payouts"},"locations":{},
                    "operation":OPERATION,"limits":{"time_ms":null,"max_bytes":null},
                    "usage_client":"cli",ATTEMPT}}}}"#,
            )
            .replace("OPERATION", &written(operation))
            .replace("ATTEMPT", ATTEMPT),
        )
    };
    let reply = |result: &str| {
        reply_frame(
            &written(
                r#"{"status":"evidence_read","reply":{
                    "status":{"scope":"group:Payouts",
                        "members":[{"index_id":"{INDEX}","name":"Payments","revision":"{REVISION}"}],
                        "selection":{"include":[{"mode":"subtree","at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":""}}]},
                        "coverage":"complete","index_freshness":"current",
                        "folders":[{"index_id":"{INDEX}","describes":"selection","state":"current","checked_unix_ms":1766000000000}]},
                    "result":RESULT,"context":CONTEXT}}"#,
            )
            .replace("RESULT", &written(result))
            .replace("CONTEXT", &written(CONTEXT)),
        )
    };
    let ceiling = |request: &EvidenceReadRequest| {
        request
            .check()
            .map(|limits| limits.time_ms)
            .map_err(anyhow::Error::from)
    };

    let map = request(
        r#"{"op":"map","input":{"subject":{"kind":"target","target":"settle_payout"},
            "focus":null,"filters":{},"order":"best","limit":4}}"#,
    )?;
    assert_eq!(ceiling(&map)?, 120_000);
    let verify = request(r#"{"op":"verify","input":{"ref":"{SEARCH_REF}"}}"#)?;
    assert_eq!(ceiling(&verify)?, 60_000);
    let nothing = r#""lines":null,"section":null,"slide":null,"block":null,"table":null,"row":null,
        "sheet":null,"range":null,"header":null,"phrase":null,"detail":false}}"#;
    let cited = request(&format!(
        r#"{{"op":"read","input":{{"folder":null,"path":null,"ref":"{{SEARCH_REF}}","outline":false,{nothing}"#
    ))?;
    assert_eq!(ceiling(&cited)?, 5_000);
    let outline = request(&format!(
        r#"{{"op":"read","input":{{"folder":null,"path":"src/payout.rs","ref":null,"outline":true,{nothing}"#
    ))?;
    // The page tokens, derived by hand in `scripts/dev/read_vectors.py`.
    let context: ReadContext = serde_json::from_str(&written(CONTEXT))?;
    for (request, versions, position, digest, state, token) in [
        (
            &map,
            &[
                "airk.map.document/1",
                "airk.map.evidence/1",
                "airk.map.order/1",
                "airk.map.target/1",
            ][..],
            4,
            "a849c1dc9879c75aafc067266afb87fdbc30e4e88e5cb2fbb0544e4569524a14",
            "c032ede60881ee0ca3eedd9558a55b7d3dcbe0cb330b4a3c75a6d4a0f2de26b5",
            "p_01a849c1dc9879c75aafc067266afb87fdc032ede60881ee0ca3eedd9558a55b7d00000004",
        ),
        (
            &outline,
            &[OUTLINE_VERSION],
            128,
            "7395b4c531eb733896f32ff6075ac36e93745b2bff2623ff9d5c01f02ec6bba4",
            "3646e0b69942e4d78910362ee70ff9ad8eb4daf20970f3cd395a893c35516e5b",
            "p_017395b4c531eb733896f32ff6075ac36e3646e0b69942e4d78910362ee70ff9ad00000080",
        ),
    ] {
        let asked = request.digest(&request.check().map_err(anyhow::Error::from)?)?;
        let answered = context.state(versions)?;
        assert_eq!(
            (asked.to_string(), answered.to_string()),
            (digest.to_owned(), state.to_owned())
        );
        let issued = crate::read_continuation::issue(&asked, &answered, position)?;
        assert_eq!(issued, token);
    }

    // An answer names the cited place beside the new one.
    let place =
        r#"{"at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"PATH"},"path":"PATH"}"#;
    let (here, there) = (
        place.replace("PATH", "src/payout.rs"),
        place.replace("PATH", "lib/payout.rs"),
    );
    let answer = |reference: &str, outcome: &str, more: &str| {
        // A cause stands beside the outcome, everything else at the end.
        let (cause, more) = if more.contains("cause") {
            (more, "")
        } else {
            ("", more)
        };
        reply(&format!(
            r#"{{"op":"verify","output":{{"ref":"{reference}","outcome":"{outcome}"{cause},"cited":{here},
                "content_hash":"{{HASH}}","location":{{"Lines":{{"start":12,"end":12}}}}{more}}}}}"#
        ))
    };
    let moved = format!(r#","moved_to":{there}"#);
    for (outcome, more) in [
        ("matched", ""),
        ("changed", ""),
        ("unchecked", r#","cause":"not_indexed""#),
        ("unchecked", r#","cause":"unreadable""#),
        ("unchecked", r#","cause":"search_incomplete""#),
        ("missing", ""),
        ("missing", r#","copies":2"#),
        ("moved", moved.as_str()),
    ] {
        answer("{SEARCH_REF}", outcome, more)?;
    }
    for (name, reference, outcome, more) in [
        (
            "a moved file without its place",
            "{SEARCH_REF}",
            "moved",
            "",
        ),
        ("a place without a move", "{SEARCH_REF}", "missing", &moved),
        (
            "one copy is a move",
            "{SEARCH_REF}",
            "missing",
            r#","copies":1"#,
        ),
        (
            "copies of a file in place",
            "{SEARCH_REF}",
            "changed",
            r#","copies":2"#,
        ),
        ("another reference", "{READ_REF}", "matched", ""),
        (
            "nothing settled for no reason",
            "{SEARCH_REF}",
            "unchecked",
            "",
        ),
        (
            "a reason beside a verdict",
            "{SEARCH_REF}",
            "missing",
            r#","cause":"unreadable""#,
        ),
    ] {
        assert!(answer(reference, outcome, more).is_err(), "{name}");
    }

    let outline = |reference: &str| {
        reply(&format!(
            r#"{{"op":"read","output":{{"kind":"outline",
                "at":{{"index_id":"{{INDEX}}","source_root_id":"{{ROOT}}","path":"src/payout.rs"}},
                "path":"src/payout.rs","language":"rust","revision":"{{REVISION}}","content_hash":"{{HASH}}",
                "entries":[{{"level":0,"kind":"function","name":"settle_payout",
                    "citation":{{"at":{{"index_id":"{{INDEX}}","source_root_id":"{{ROOT}}","path":"src/payout.rs"}},
                        "revision":"{{REVISION}}","content_hash":"{{HASH}}","location":{{"Lines":{{"start":12,"end":12}}}}}}{reference}}}],
                "total":{{"kind":"exact","count":9}},"verification":"matched"}}}}"#
        ))
    };
    outline(r#","ref":"{SEARCH_REF}""#)?;
    assert!(outline(r#","ref":"{READ_REF}""#).is_err());
    assert!(outline("").is_err(), "a citation has its reference");
    Ok(())
}

/// A reference stands alone, a path has one form of selection, and what a
/// reference says is judged from its text.
#[test]
fn a_read_names_one_file_in_one_way() {
    let check = |input: Value| {
        decode::<EvidenceReadRequest>(json!({
            "base": {"kind": "named", "name": "Payments"},
            "operation": {"op": "read", "input": input},
            "usage_client": "cli",
            "read_attempt": attempt()
        }))
        .unwrap()
        .check()
        .map(|_| ())
    };
    for input in [
        json!({"ref": SEARCH_REF}),
        json!({"path": "a.rs"}),
        json!({"path": "a.rs", "outline": true}),
        json!({"folder": "Payments", "path": "a.rs", "lines": {"start": 1, "end": 2}}),
    ] {
        assert_eq!(check(input.clone()), Ok(()), "{input}");
    }
    for input in [
        json!({}),
        json!({"ref": SEARCH_REF, "path": "src/payout.rs"}),
        json!({"ref": SEARCH_REF, "folder": "Payments"}),
        json!({"ref": SEARCH_REF, "lines": {"start": 1, "end": 2}}),
        json!({"ref": SEARCH_REF, "outline": true}),
        json!({"outline": true}),
        json!({"path": "a.rs", "outline": true, "lines": {"start": 1, "end": 2}}),
        json!({"path": "a.md", "outline": true, "section": "One"}),
        json!({"path": "a.md", "outline": true, "detail": true}),
    ] {
        assert_eq!(
            check(input.clone()),
            Err(EvidenceRefused::InvalidArguments),
            "{input}"
        );
    }
    for damaged in ["", "ref_", &SEARCH_REF[..100]] {
        assert_eq!(
            check(json!({"ref": damaged})),
            Err(EvidenceRefused::ReferenceInvalid),
            "{damaged}"
        );
    }
    let verify = |more: Value| {
        let mut request = json!({
            "base": {"kind": "named", "name": "Payments"},
            "operation": {"op": "verify", "input": {"ref": SEARCH_REF}},
            "usage_client": "cli",
            "read_attempt": attempt()
        });
        for (key, value) in more.as_object().unwrap() {
            request[key] = value.clone();
        }
        decode::<EvidenceReadRequest>(request)
            .unwrap()
            .check()
            .map(|_| ())
    };
    assert_eq!(verify(json!({})), Ok(()));
    // One answer has no pages and takes no refresh.
    for more in [
        json!({"continuation": TOKEN}),
        json!({"refresh": [refreshed(INDEX)]}),
        json!({"operation": {"op": "verify", "input": {"ref": "src/payout.rs:12"}}}),
    ] {
        assert!(verify(more.clone()).is_err(), "{more}");
    }
}

const EXPORTER: &str = "idx_02020202020202020202020202020202";

fn refreshed(index: &str) -> Value {
    json!({"index_id": index, "job_id": "07".repeat(32), "attempt": 2, "publication": REVISION})
}

/// A first search page of `group:Payouts`, with `changes` over its fields.
fn after_refresh(changes: Value) -> anyhow::Result<EvidenceReadRequest> {
    let mut request = json!({
        "base": {"kind": "named", "name": "group:Payouts"},
        "operation": {"op": "search", "input": {"query": "payout"}},
        "refresh": [refreshed(INDEX), refreshed(EXPORTER)],
        "usage_client": "cli",
        "read_attempt": attempt()
    });
    for (name, value) in changes.as_object().unwrap() {
        request[name] = value.clone();
    }
    decode(request)
}

#[test]
fn a_refresh_names_one_job_for_each_folder() -> anyhow::Result<()> {
    let request = after_refresh(json!({}))?;
    assert!(request.check().is_ok());
    let first = request.refresh[0];
    assert_eq!(first.index_id.to_string(), INDEX);
    assert_eq!(first.job_id.to_string(), "07".repeat(32));
    assert_eq!(first.attempt, 2);
    assert_eq!(first.publication.to_string(), REVISION);
    assert_eq!(
        serde_json::to_value(&request)?["refresh"],
        json!([refreshed(INDEX), refreshed(EXPORTER)])
    );
    // A folder's worker gets its own entry, without the folder's name.
    assert_eq!(
        serde_json::to_value(FinishedRefresh::from(first))?,
        json!({"job_id": "07".repeat(32), "attempt": 2, "publication": REVISION})
    );
    // Absent and empty are the same, and nothing is written for either.
    let plain = after_refresh(json!({"refresh": []}))?;
    assert!(plain.check().is_ok());
    assert!(serde_json::to_value(&plain)?.get("refresh").is_none());
    // The list is no part of the request identity.
    let limits = request.check().unwrap();
    assert_eq!(request.digest(&limits)?, plain.digest(&limits)?);
    // A proof is not a wire value.
    for unknown in [json!([{"proof": {}}]), json!([with_proof()])] {
        assert!(after_refresh(json!({"refresh": unknown})).is_err());
    }
    Ok(())
}

fn with_proof() -> Value {
    let mut folder = refreshed(INDEX);
    folder["proof"] = json!({});
    folder
}

#[test]
fn a_refresh_is_refused_except_on_the_first_search_page_of_a_whole_base() -> anyhow::Result<()> {
    for (name, changes) in [
        (
            "a read",
            json!({"operation": {"op": "read", "input": {"path": "src/a.rs"}}}),
        ),
        (
            "an inclusion",
            json!({"locations": {
            "include": [{"mode": "subtree", "at": {"path": "src"}}]}}),
        ),
        (
            "an exclusion",
            json!({"locations": {"exclude": [{"path": "src/old"}]}}),
        ),
        ("a later page", json!({"continuation": "p_AAAA"})),
        (
            "an earlier context",
            json!({"context": {
            "scope": "0d".repeat(32),
            "publications": [{"index_id": INDEX, "revision": REVISION}]}}),
        ),
        (
            "a folder twice",
            json!({"refresh": [refreshed(INDEX), refreshed(INDEX)]}),
        ),
        (
            "another order",
            json!({"refresh": [refreshed(EXPORTER), refreshed(INDEX)]}),
        ),
    ] {
        assert_eq!(
            after_refresh(changes.clone())?.check(),
            Err(EvidenceRefused::InvalidArguments),
            "{name}"
        );
        // The same request without the refresh passes the check.
        let mut plain = changes;
        plain["refresh"] = json!([]);
        assert!(after_refresh(plain)?.check().is_ok(), "{name}");
    }
    Ok(())
}

const OVERVIEW_TOKEN: &str =
    "p_019c403eccb5330b3a5fb8d5a8f462736b6a9d60ec27271af2a3d5390451cb538400000001";
const OVERVIEW_REQUEST: &str = "9c403eccb5330b3a5fb8d5a8f462736b5c98ef826832dac3caedf1a5a4195153";
const OVERVIEW_STATE: &str = "6a9d60ec27271af2a3d5390451cb5384b5f1ff63f9f7dfe6cac1121b750bb04a";
/// The versions of every profile rule, the briefing selection and the reply's
/// shape, sorted.
const PROFILE_VERSIONS: [&str; 18] = [
    "airk.profile.brief/2",
    "airk.profile.cargo-manifest/1",
    "airk.profile.composer-manifest/1",
    "airk.profile.dotnet-project/1",
    "airk.profile.dotnet-solution/1",
    "airk.profile.entry-names/1",
    "airk.profile.go-module/1",
    "airk.profile.guidance-paths/1",
    "airk.profile.layout-directories/1",
    "airk.profile.lockfile-resolved/1",
    "airk.profile.npm-manifest/1",
    "airk.profile.office-locations/1",
    "airk.profile.python-pyproject/1",
    "airk.profile.requirement-ids/1",
    "airk.profile.stack-languages/1",
    "airk.profile.test-files/1",
    "airk.profile.tests-catalog/1",
    "airk.profile/1",
];

/// One overview request on the wire: its written input, and what follows the
/// limits.
fn overview_request(input: &str, after: &str) -> String {
    written(&format!(
        r#"{{"protocol":3,"method":{{"evidence_read":{{"request":{{
            "base":{{"kind":"named","name":"group:Payouts"}},
            "locations":{{}},
            "operation":{{"op":"overview","input":{input}}},
            "limits":{{"time_ms":null,"max_bytes":null}},{after}
            "usage_client":"cli",{ATTEMPT}}}}}}}}}"#
    ))
    .replace("p_TOKEN", OVERVIEW_TOKEN)
}

/// One overview reply on the wire: its written output, and what follows it.
fn overview_reply(output: &str, after: &str) -> String {
    written(&format!(
        r#"{{"status":"evidence_read","reply":{{
            "status":{{"scope":"group:Payouts",
                "members":[{{"index_id":"{{INDEX}}","name":"Payments","revision":"{{REVISION}}"}}],
                "selection":{{"include":[{{"mode":"subtree","at":{{"index_id":"{{INDEX}}","source_root_id":"{{ROOT}}","path":""}}}}]}},
                "coverage":"complete","index_freshness":"current",
                "folders":[{{"index_id":"{{INDEX}}","describes":"folder","state":"current","checked_unix_ms":1766000000000}}]}},
            "result":{{"op":"overview","output":{output}}},{after}
            "context":{CONTEXT}}}}}"#
    ))
    .replace("p_TOKEN", OVERVIEW_TOKEN)
}

#[test]
fn overview_frames_keep_their_written_bytes() -> anyhow::Result<()> {
    use crate::{
        project_profile::{
            Claim, ClaimBasis, NextRead, ProfileFocus, ProfileRequest, Property, Statement,
        },
        read_continuation::{self, ContinuationRefused},
        verification::SourceCheckState,
    };

    // The first page of one section, one claim long.
    let focused = r#"{"focus":"components","brief":false,"limit":1}"#;
    let first = request_frame(&overview_request(focused, ""))?;
    let EvidenceOperation::Overview(input) = &first.operation else {
        anyhow::bail!("an overview");
    };
    assert_eq!(
        *input,
        ProfileRequest {
            component: None,
            active_path: None,
            focus: Some(ProfileFocus::Components),
            brief: false,
            limit: 1,
        }
    );
    assert_eq!(
        (first.operation.name(), first.operation.tool()),
        ("overview", "overview")
    );
    let limits = first.check().map_err(anyhow::Error::from)?;
    assert_eq!(
        limits,
        ReadLimits {
            time_ms: 120_000,
            max_bytes: 262_144
        }
    );
    let request = first.digest(&limits)?;
    assert_eq!(request.to_string(), OVERVIEW_REQUEST);

    // Its reply, the detail form: one cited claim of two and a token.
    let page = reply_frame(&overview_reply(
        r#"{"schema":"airk.profile/1","member_total":{"kind":"exact","count":1},
            "claims":[{"section":"components",
                "subject":{"kind":"component","at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"api"},"name":"payout-api"},
                "statement":{"kind":"property","property":"build_target","value":"cargo~package"},
                "basis":"observed","rule":{"id":"cargo-manifest","version":1},
                "citations":[{"at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"api/Cargo.toml"},
                    "revision":"{REVISION}","content_hash":"{HASH}","location":{"Lines":{"start":2,"end":2}}}]}],
            "sections":[{"section":"components","shown":1,"total":{"kind":"exact","count":2}}],
            "verification":[{"at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"api/Cargo.toml"},"check":"matched"}]}"#,
        r#""continuation":"p_TOKEN","#,
    ))?;
    let EvidenceResult::Overview(profile) = &page.result else {
        anyhow::bail!("an overview output");
    };
    let [
        Claim {
            section: ProfileFocus::Components,
            statement:
                Statement::Property {
                    property: Property::BuildTarget,
                    value,
                },
            basis: ClaimBasis::Observed,
            ..
        },
    ] = profile.claims.as_slice()
    else {
        anyhow::bail!("one component claim: {:?}", profile.claims);
    };
    assert_eq!(value, "cargo package");
    assert_eq!(profile.verification[0].check, SourceCheckState::Matched);
    let state = page.context.state(&PROFILE_VERSIONS)?;
    assert_eq!(state.to_string(), OVERVIEW_STATE);
    assert_eq!(
        read_continuation::issue(&request, &state, 1)?,
        OVERVIEW_TOKEN
    );
    assert_eq!(page.continuation.as_deref(), Some(OVERVIEW_TOKEN));
    // A search's versions, or one rule at another version, is another state.
    let mut changed = PROFILE_VERSIONS;
    changed[0] = "airk.profile.brief/3";
    for versions in [SEARCH_VERSIONS, &changed] {
        assert_eq!(
            read_continuation::resume(
                OVERVIEW_TOKEN,
                &request,
                &page.context.state(versions)?,
                MAX_DEPTH
            ),
            Err(ContinuationRefused::Stale)
        );
    }

    // The next page sends the token back under the same request digest.
    let second = request_frame(&overview_request(
        focused,
        &format!(r#""continuation":"p_TOKEN","context":{CONTEXT},"#),
    ))?;
    assert_eq!(
        second.digest(&second.check().map_err(anyhow::Error::from)?)?,
        request
    );
    assert_eq!(second.context.as_ref(), Some(&page.context));

    // A briefing at the caller's working location, and its reply: the
    // component it centers on, a section with more than it shows and the read
    // that shows it.
    let brief = request_frame(&overview_request(
        r#"{"active_path":{"folder":"Payments","path":"api/src/main.rs"},"brief":true,"limit":8}"#,
        "",
    ))?;
    assert!(matches!(
        &brief.operation,
        EvidenceOperation::Overview(ProfileRequest { brief: true, active_path: Some(at), .. })
            if at.path == "api/src/main.rs"
    ));
    let briefing = reply_frame(&overview_reply(
        r#"{"schema":"airk.profile/1","member_total":{"kind":"exact","count":2},
            "subject":{"kind":"component","at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"api"},"name":"payout-api"},
            "claims":[],
            "sections":[{"section":"stack","shown":0,"total":{"kind":"at_least","count":3}},
                {"section":"deployment","shown":0,"total":{"kind":"unknown"}}],
            "next":{"op":"overview","input":{"active_path":{"folder":"Payments","path":"api/src/main.rs"},
                "focus":"stack","brief":false,"limit":8}}}"#,
        "",
    ))?;
    assert_eq!(briefing.continuation, None);
    assert!(matches!(
        &briefing.result,
        EvidenceResult::Overview(profile)
            if matches!(&profile.next, Some(NextRead::Overview(next)) if next.focus == Some(ProfileFocus::Stack))
    ));

    // A component name that two components have: candidates and no claims.
    let named = request_frame(&overview_request(
        r#"{"component":"core","brief":false,"limit":8}"#,
        "",
    ))?;
    assert!(named.check().is_ok());
    let candidate = |path: &str| {
        format!(
            r#"{{"subject":{{"kind":"component","at":{{"index_id":"{{INDEX}}","source_root_id":"{{ROOT}}","path":"{path}"}},"name":"core"}},
                "citation":{{"at":{{"index_id":"{{INDEX}}","source_root_id":"{{ROOT}}","path":"{path}/Cargo.toml"}},
                    "revision":"{{REVISION}}","content_hash":"{{HASH}}","location":{{"Lines":{{"start":2,"end":2}}}}}}}}"#
        )
    };
    let ambiguous = reply_frame(&overview_reply(
        &format!(
            r#"{{"schema":"airk.profile/1","member_total":{{"kind":"exact","count":1}},
                "candidates":[{},{}],"claims":[],
                "sections":[{{"section":"components","shown":2,"total":{{"kind":"exact","count":2}}}}]}}"#,
            candidate("a/core"),
            candidate("b/core")
        ),
        "",
    ))?;
    assert!(matches!(
        &ambiguous.result,
        EvidenceResult::Overview(profile) if profile.candidates.len() == 2
    ));

    // The refusals an overview can end with, each as written.
    for (code, message) in [
        (
            "brief_scope_too_large",
            "the~selection~does~not~fit~a~briefing.~Choose~fewer~locations,~or~ask~for~the~detail",
        ),
        (
            "continuation_invalid",
            "the~page~token~is~damaged~or~out~of~range",
        ),
        (
            "continuation_mismatch",
            "the~page~token~belongs~to~another~request",
        ),
        (
            "stale_continuation",
            "the~results~changed.~Start~again~without~the~page~token",
        ),
        (
            "location_not_found",
            "nothing~is~published~there~in~this~selection",
        ),
        (
            "location_folder_required",
            "more~than~one~folder~could~hold~this~path.~Name~the~folder",
        ),
        (
            "scoped_read_unavailable",
            "read~is~outside~the~installed~authority~or~cannot~be~safely~scoped",
        ),
    ] {
        let error = error_frame(&written(&format!(
            r#"{{"status":"evidence_read_failed","error":{{"code":"{code}",
                "message":"{message}","retryable":false}}}}"#
        )))?;
        let refused = EvidenceRefused::from_code(code)
            .ok_or_else(|| anyhow::anyhow!("no refusal is named {code}"))?;
        assert_eq!(error, refused.error(), "{code}");
    }

    // Closed input: a bound past the page, two centers, an unknown field and
    // an empty name never decode, and a claim outside the counted sections is
    // no reply.
    for refused in [
        r#"{"brief":false,"limit":33}"#,
        r#"{"brief":false,"limit":0}"#,
        r#"{"component":"core","active_path":{"path":"api"},"brief":false,"limit":8}"#,
        r#"{"component":"","brief":false,"limit":8}"#,
        r#"{"depth":2,"brief":false,"limit":8}"#,
        r#"{"focus":"architecture","brief":false,"limit":8}"#,
    ] {
        let text = overview_request(refused, "");
        assert!(
            serde_json::from_str::<crate::service::ControlRequest>(&text).is_err(),
            "{refused}"
        );
    }
    let uncounted = r#"{"schema":"airk.profile/1","member_total":{"kind":"exact","count":1},
        "claims":[{"section":"tests",
            "subject":{"kind":"component","at":{"index_id":"{INDEX}","source_root_id":"{ROOT}","path":"api"},"name":"payout-api"},
            "statement":{"kind":"property","property":"test_command","value":"cargo~test"},
            "basis":"unknown","rule":{"id":"tests-catalog","version":1},"gaps":["budget"]}],
        "sections":[{"section":"components","shown":1,"total":{"kind":"exact","count":2}}]}"#;
    let text = overview_reply(uncounted, "");
    assert!(serde_json::from_str::<crate::service::ControlResponse>(&text).is_err());
    // The same reply decodes once the claim's own section is the counted one.
    let text = text.replace(r#""section":"components""#, r#""section":"tests""#);
    reply_frame(&text)?;
    Ok(())
}

/// Only a search takes a finished refresh. An overview reads what is published.
#[test]
fn an_overview_takes_no_refresh() -> anyhow::Result<()> {
    let mut request = request_frame(&overview_request(r#"{"brief":false,"limit":8}"#, ""))?;
    assert!(request.check().is_ok());
    request.refresh = vec![decode(refreshed(INDEX))?];
    assert_eq!(
        request.check().err(),
        Some(EvidenceRefused::InvalidArguments)
    );
    Ok(())
}
