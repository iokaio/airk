// SPDX-License-Identifier: Apache-2.0
//! Independent Workbench 1A contract vectors. These use the existing public
//! Rust types for shared fields and fixed outcomes from the proposed contract.

use airk_core::{
    agent_assist::tools::LineRange,
    combined_reads::{
        MemberAllocation, MemberPublication, PublicationMemberRef, RankedOrigin, SharedBudgets,
    },
    evidence::RevisionEnvelope,
    identity::{Incarnation, RevisionToken, Sha256Digest},
    index_catalog::{IndexId, SourceRootId},
};
use anyhow::Result;
use serde_json::{Value, json};
use std::{fs, path::Path};

const RELATIVE_PATH: &str = "src/probe.rs";

fn index(byte: u8) -> IndexId {
    IndexId::from_identity(Incarnation::from_bytes([byte; 16]))
}

fn root(byte: u8) -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([10 + byte; 16]))
}

fn revision(byte: u8) -> RevisionEnvelope {
    RevisionEnvelope::new(
        format!("probe-{byte}"),
        RevisionToken {
            incarnation: Incarnation::from_bytes([byte; 16]),
            generation: u64::from(byte),
            revision: Sha256Digest::from_bytes([byte; 32]),
        },
    )
}

fn publication(byte: u8) -> MemberPublication {
    MemberPublication::observed(index(byte), Some(revision(byte)))
}

fn origin(byte: u8) -> RankedOrigin {
    RankedOrigin {
        index_id: index(byte),
        source_root_id: root(byte),
        project_ids: vec![],
        source_relative_path: RELATIVE_PATH.into(),
        publication_ref: PublicationMemberRef {
            member: usize::from(byte) - 1,
        },
    }
}

fn line(number: usize) -> LineRange {
    LineRange {
        start: number,
        end: number,
    }
}

fn location(pointer: &str, byte: u8, indexed_line: usize, live_line: usize, state: &str) -> Value {
    json!({
        "result_pointer": pointer,
        "origin": origin(byte),
        "indexed_range": line(indexed_line),
        "live_range": line(live_line),
        "source_state": state,
    })
}

fn supporting_location(pointer: &str, byte: u8) -> Value {
    json!({
        "result_pointer": format!("{pointer}/first_uses/0"),
        "origin": origin(byte),
        "indexed_range": line(3),
        "source_state": "indexed_only",
    })
}

fn coverage(byte: u8, state: &str, reasons: &[&str], locations: Vec<Value>) -> Value {
    json!({
        "index_id": index(byte),
        "admitted_source_root_ids": [root(byte)],
        "coverage": state,
        "reasons": reasons,
        "locations": locations,
    })
}

fn evidence(
    operation: &str,
    budget: SharedBudgets,
    members: Vec<Value>,
    continuation: Value,
) -> Value {
    json!({
        "schema": "airk.combined.agent-evidence/1",
        "operation": operation,
        "effective_budget": budget,
        "members": members,
        "continuation": continuation,
    })
}

fn no_continuation() -> Value {
    json!({"state": "unavailable", "reason": "incomplete_member_coverage"})
}

fn budget(limit: usize) -> SharedBudgets {
    SharedBudgets {
        limit,
        max_bytes: 8193,
        deadline_ms: 1001,
        verification_max_sources: 3,
        verification_max_bytes: 16385,
        verification_deadline_ms: 1000,
        limit_per_index: None,
    }
}

fn publication_proof(byte: u8) -> Value {
    json!({
        "index_id": index(byte),
        "source_root_id": root(byte),
        "publication": revision(byte),
    })
}

fn find_body(byte: u8, result_line: usize) -> Value {
    json!({
        "structuredContent": {
            "schema": "airk.agent.find/1",
            "query": "probe_marker",
            "kind": "definition",
            "revision": revision(byte).token.to_string(),
            "outcome": "found",
            "results": [{
                "path": RELATIVE_PATH,
                "line": result_line,
                "kind": "definition",
                "role": "source",
                "name": "probe_marker",
                "range": line(result_line),
                "live": "current",
                "first_uses": ["src/probe.rs:3"],
            }],
            "total": 1,
            "dropped": 0,
        },
    })
}

fn related_body(byte: u8, result_line: usize) -> Value {
    json!({
        "structuredContent": {
            "schema": "airk.agent.related/1",
            "purpose": "change",
            "revision": revision(byte).token.to_string(),
            "outcome": "found",
            "locations": [{
                "path": RELATIVE_PATH,
                "range": line(result_line),
                "name": "probe_marker",
                "role": "definition",
                "file_role": "source",
                "why": "Definition of probe_marker.",
                "basis": "fact",
                "live": "current",
            }],
            "more": 0,
            "dropped": 0,
            "order": "rule",
        },
    })
}

/// The former combined Find reply. AIRK no longer produces it: only the
/// Workbench search view still reads this shape, until T12 replaces it.
fn colliding_definitions() -> Value {
    let budget = budget(5);
    let first_pointer = "/members/0/result/structuredContent/results/0";
    let second_pointer = "/members/1/result/structuredContent/results/0";
    // The odd remainders go to the first canonical index by the allocation
    // contract. The literals are independent of SharedBudgets::allocate.
    let allocations = [
        MemberAllocation {
            index_id: index(1),
            limit: 3,
            max_bytes: 4097,
            deadline_ms: 501,
            verification_max_sources: 2,
            verification_max_bytes: 8193,
            verification_deadline_ms: 500,
        },
        MemberAllocation {
            index_id: index(2),
            limit: 2,
            max_bytes: 4096,
            deadline_ms: 500,
            verification_max_sources: 1,
            verification_max_bytes: 8192,
            verification_deadline_ms: 500,
        },
    ];
    json!({
        "name": "find_colliding_relative_paths",
        "input": {
            "operation": "find_code",
            "request": {"query": "probe_marker", "kind": "definition", "limit": 5},
            "effective_budget": budget,
            "publication_proofs": [publication_proof(1), publication_proof(2)],
            "native_member_results": [find_body(1, 1), find_body(2, 2)],
        },
        "expected": {
            "partial": false,
            "truncated": false,
            "allocations": allocations,
            "publications": [publication(1), publication(2)],
            "ranking_pointers": [first_pointer, second_pointer],
            "agent_evidence": evidence("find_code", budget, vec![
                coverage(1, "complete", &[], vec![location(first_pointer, 1, 1, 1, "current"), supporting_location(first_pointer, 1)]),
                coverage(2, "complete", &[], vec![location(second_pointer, 2, 2, 2, "current"), supporting_location(second_pointer, 2)]),
            ], json!({"state": "complete"})),
        },
    })
}

fn relocated_definition() -> Value {
    let budget = budget(5);
    let target = "/members/0/result/structuredContent/target";
    let first_location = "/members/0/result/structuredContent/locations/0";
    json!({
        "name": "related_move_keeps_indexed_range_and_reports_cutoff",
        "input": {
            "operation": "related_code",
            "request": {"target": "probe_marker"},
            "effective_budget": budget,
            "publication_proofs": [publication_proof(1)],
            "indexed_ranges": [{"result_pointer": first_location, "indexed_range": line(2)}],
            "native_member_results": [{"structuredContent": {
                "schema": "airk.agent.related/1",
                "purpose": "change",
                "revision": revision(1).token.to_string(),
                "outcome": "found",
                "target": {"path": RELATIVE_PATH, "range": line(2), "name": "probe_marker"},
                "locations": [{
                    "path": RELATIVE_PATH,
                    "range": line(4),
                    "name": "probe_marker",
                    "role": "definition",
                    "file_role": "source",
                    "why": "Definition of probe_marker.",
                    "basis": "fact",
                    "live": "moved",
                }],
                "changed": [RELATIVE_PATH],
                "more": 2,
                "dropped": 0,
                "order": "rule",
                "limit_reached": "time",
            }}],
        },
        "expected": {
            "partial": false,
            "truncated": true,
            "publications": [publication(1)],
            "ranking_pointers": [first_location],
            "agent_evidence": evidence("related_code", budget, vec![
                coverage(1, "partial", &["deadline"], vec![
                    json!({
                        "result_pointer": target,
                        "origin": origin(1),
                        "indexed_range": line(2),
                        "source_state": "indexed_only",
                    }),
                    location(first_location, 1, 2, 4, "moved"),
                ]),
            ], no_continuation()),
        },
    })
}

fn missing_publication() -> Value {
    let budget = budget(6);
    let first = "/members/0/result/structuredContent/locations/0";
    let second = "/members/1/result/structuredContent/locations/0";
    let error = json!({"error":{
        "code":"index_unavailable",
        "message":"No current publication.",
        "detail": {"source_root_id": root(3), "source_relative_path": RELATIVE_PATH},
    }});
    let native_error = json!({"error":{
        "code": "index_unavailable",
        "message": "Failed reading /outside/admitted/private.txt with test-secret-token-42.",
        "path": "/outside/admitted/private.txt",
        "api_key": "test-secret-token-42",
        "detail": {
            "source_root_id": root(3),
            "source_relative_path": RELATIVE_PATH,
            "actual_path": "/outside/admitted/another-private.txt",
            "credential": "test-secret-token-42",
        },
    }});
    json!({
        "name": "selected_index_publication_could_not_be_verified",
        "input": {
            "operation": "related_code",
            "effective_budget": budget,
            "publication_proofs": [publication_proof(1), publication_proof(2)],
            "admitted_indexes": [index(1), index(2), index(3)],
            "native_member_results": [related_body(1, 1), related_body(2, 2), {"structuredContent":native_error,"isError":true}],
        },
        "expected": {
            "partial": true,
            "publications": [publication(1), publication(2), MemberPublication::unobserved(index(3), None)],
            "native_member_error": error,
            "report_error": null,
            "require_error": {"code":"member_unavailable","retryable":false,"failed_members":[index(3)]},
            "agent_evidence": evidence("related_code", budget, vec![
                coverage(1, "complete", &[], vec![location(first, 1, 1, 1, "current")]),
                coverage(2, "complete", &[], vec![location(second, 2, 2, 2, "current")]),
                coverage(3, "unavailable", &["member_unavailable"], vec![]),
            ], no_continuation()),
        },
    })
}

fn zero_remaining_allocation() -> Value {
    let budget = budget(1);
    let first = "/members/0/result/structuredContent/locations/0";
    json!({
        "name": "zero_allocated_locations_leave_member_unqueried",
        "input": {
            "operation": "related_code",
            "effective_budget": budget,
            "admitted_indexes": [index(1), index(2)],
            "publication_proofs": [publication_proof(1), publication_proof(2)],
            "native_member_results": [related_body(1, 1), null],
        },
        "expected": {
            "partial": true,
            "truncated": true,
            "publications": [publication(1), MemberPublication::unobserved(index(2), Some(revision(2)))],
            "report_error": null,
            "require_error": {"code":"member_unavailable","retryable":false,"failed_members":[index(2)]},
            "unqueried_member": {"index_id": index(2), "limit": 0, "result": null},
            "agent_evidence": evidence("related_code", budget, vec![
                coverage(1, "complete", &[], vec![location(first, 1, 1, 1, "current")]),
                coverage(2, "unqueried", &["shared_budget_exhausted"], vec![]),
            ], no_continuation()),
        },
    })
}

#[test]
fn emit_workbench_scope_evidence_semantic_cases() -> Result<()> {
    let document = json!({
        "schema": "airk.workbench.scope-evidence.cases/1",
        "cases": [
            colliding_definitions(),
            relocated_definition(),
            missing_publication(),
            zero_remaining_allocation(),
            {
                "name": "cursor_input_is_refused",
                "input": {"operation": "related_code", "request": {"target":"probe_marker","cursor":"opaque"}},
                "expected": {"error": "invalid_native_arguments"},
            },
            {
                "name": "equal_depth_owners_require_explicit_selection",
                "input": {
                    "eligible_roots": [
                        {"index_id":index(1),"source_root_id":root(1),"folder":"/fixture/inner"},
                        {"index_id":index(2),"source_root_id":root(2),"folder":"/fixture/inner"},
                    ],
                    "initial_folder": "/fixture/inner/src",
                },
                "expected": {"error": "originating_index_required"},
            },
            {
                "name": "canonical_and_alias_spellings_share_an_owner",
                "input": {
                    "eligible_roots": [
                        {"index_id":index(1),"source_root_id":root(1),"folder":"C:/fixture/inner"},
                        {"index_id":index(1),"source_root_id":root(1),"folder":"c:\\FIXTURE\\INNER\\"},
                    ],
                    "initial_folder": "C:/Fixture/Inner/src",
                    "case_insensitive": true,
                },
                "expected": {
                    "initial_index_id": index(1),
                    "initial_source_root_id": root(1),
                    "working_root": "C:/fixture/inner",
                    "relative": "src",
                },
            },
            {
                "name": "sibling_prefix_is_not_containment",
                "input": {
                    "eligible_roots": [
                        {"index_id":index(1),"source_root_id":root(1),"folder":"/fixture"},
                        {"index_id":index(2),"source_root_id":root(2),"folder":"/fixture/inner"},
                    ],
                    "initial_folder": "/fixture/inner-other/src",
                },
                "expected": {"initial_index_id":index(1),"initial_source_root_id":root(1)},
            },
            {
                "name": "nested_folder_binds_once_and_active_file_cannot_rebind",
                "input": {
                    "eligible_roots": [
                        {"index_id":index(1),"source_root_id":root(1),"folder":"/fixture"},
                        {"index_id":index(2),"source_root_id":root(2),"folder":"/fixture/inner"},
                    ],
                    "initial_folder": "/fixture/inner/src",
                    "intended_write_folder": "/fixture/inner",
                    "new_active_file": "/fixture/src/probe.rs",
                },
                "expected": {
                    "initial_index_id": index(2),
                    "initial_source_root_id": root(2),
                    "index_id_after_active_file_change": index(2),
                    "source_root_id_after_active_file_change": root(2),
                    "intended_write_folder_after_active_file_change": "/fixture/inner",
                },
            },
        ],
    });
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/wire/workbench_scope_evidence_cases.json");
    if std::env::var_os("AIRK_WRITE_WORKBENCH_SCOPE_EVIDENCE_CASES").as_deref()
        == Some(std::ffi::OsStr::new("1"))
    {
        fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&document)?),
        )?;
        return Ok(());
    }
    let retained: Value = serde_json::from_slice(&fs::read(path)?)?;
    assert_eq!(
        retained, document,
        "Workbench scope and evidence contract fixture drift"
    );
    Ok(())
}

#[test]
fn reviewed_agent_cases_match_kernel_composition_and_scope_binding() -> Result<()> {
    use airk_core::{
        agent_assist::locate::{IndexRoot, bind_folder},
        combined_reads::{
            MemberAvailability, QuerySelection,
            agent_evidence::{AgentCodeMemberRead, AgentCodeOperation},
        },
        index_catalog::CatalogRevision,
        scoped_reads::{
            MemberSourceProjection, ScopeSelectionObservation, ScopedSourceProjection,
            SelectionOwnerKind,
        },
        workbench::ConversationScope,
    };
    use airk_kernel::combined_reads::{AgentMemberInput, CompositionRequest, compose_agent};
    use anyhow::Context;

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/wire/workbench_scope_evidence_cases.json");
    let document: Value = serde_json::from_slice(&fs::read(fixture)?)?;
    let observe = ScopeSelectionObservation {
        owner: SelectionOwnerKind::Agent,
        catalog_revision: CatalogRevision::INITIAL,
        scope_identity: Sha256Digest::from_bytes([9; 32]),
    };
    let source_root = std::env::current_dir()?;
    for case in document["cases"].as_array().context("cases absent")? {
        let input = &case["input"];
        let expected = &case["expected"];
        if let Some(roots) = input["eligible_roots"].as_array() {
            let eligible_roots: Vec<_> = roots
                .iter()
                .map(|root| IndexRoot {
                    index: root["index_id"].as_str().unwrap().into(),
                    root: root["folder"].as_str().unwrap().into(),
                })
                .collect();
            let folder = input["initial_folder"].as_str().unwrap();
            let case_insensitive = input["case_insensitive"].as_bool().unwrap_or(false);
            let outcome = bind_folder(&eligible_roots, folder, case_insensitive, || {
                panic!("an indexed folder must not fall back to its main checkout")
            });
            if let Some(error) = expected["error"].as_str() {
                assert_eq!(outcome.unwrap_err().code().as_str(), error);
                let fallback = bind_folder(&eligible_roots, "/detached", case_insensitive, || {
                    Some(("/detached".into(), folder.into()))
                });
                assert_eq!(fallback.unwrap_err().code().as_str(), error);
                continue;
            }
            let binding = outcome.expect("unambiguous root").context("no root")?;
            let located = binding.folder;
            assert_eq!(located.index, expected["initial_index_id"]);
            let located_root = roots
                .iter()
                .find(|root| root["folder"] == located.root && root["index_id"] == located.index)
                .context("binding did not retain an eligible root")?;
            assert_eq!(
                located_root["source_root_id"],
                expected["initial_source_root_id"]
            );
            if let Some(working_root) = expected["working_root"].as_str() {
                assert_eq!(binding.working_root, working_root);
                assert_eq!(located.relative, expected["relative"]);
            }
            if let Some(active_file) = input["new_active_file"].as_str() {
                let root_id: SourceRootId =
                    serde_json::from_value(expected["initial_source_root_id"].clone())?;
                let index_id: IndexId = located.index.parse()?;
                let read = QuerySelection {
                    index_ids: Some(vec![index_id]),
                    project_ids: vec![],
                    member_availability: MemberAvailability::Report,
                }
                .resolve_open(
                    &[airk_core::scoped_reads::MemberSelection::whole(
                        index_id,
                        [root_id],
                    )],
                    observe,
                )?
                .observation()?;
                let mut conversation = ConversationScope::capture(
                    read.clone(),
                    input["intended_write_folder"].as_str().unwrap().into(),
                )?;
                conversation.observe_active_file(Some(active_file.into()))?;
                conversation.require_read_scope(&read)?;
                let mut rebound = read;
                rebound.index_ids = vec![index(1)];
                assert!(conversation.require_read_scope(&rebound).is_err());
                assert_eq!(conversation.active_file(), Some(active_file));
                assert_eq!(
                    conversation.intended_write_folder(),
                    expected["intended_write_folder_after_active_file_change"]
                );
            }
            continue;
        }
        let Some(native) = input["native_member_results"].as_array() else {
            continue;
        };
        // Nothing composes a combined Find any more; that case is the
        // Workbench reader's input only.
        if input["operation"] == "find_code" {
            continue;
        }
        let operation: AgentCodeOperation = serde_json::from_value(input["operation"].clone())?;
        let mut basis = Vec::new();
        let mut members = Vec::new();
        for (offset, result) in native.iter().enumerate() {
            let byte = u8::try_from(offset + 1)?;
            let id = index(byte);
            basis.push((id, vec![root(byte)]));
            let proof = input["publication_proofs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|proof| proof["index_id"] == id.to_string());
            let projection = proof
                .map(|proof| -> Result<_> {
                    Ok(ScopedSourceProjection {
                        publication: serde_json::from_value(proof["publication"].clone())?,
                        scope_fingerprint: observe.scope_identity,
                        sources: vec![MemberSourceProjection {
                            source_root_id: root(byte),
                            original_root: source_root
                                .join(format!("fixture-{byte}"))
                                .to_string_lossy()
                                .into(),
                            primary: true,
                            aliases: vec![],
                        }],
                    })
                })
                .transpose()?;
            let ranges = match input["indexed_ranges"].as_array() {
                Some(rows) => rows
                    .iter()
                    .map(|row| serde_json::from_value(row["indexed_range"].clone()))
                    .collect::<std::result::Result<Vec<_>, _>>()?,
                None => result["structuredContent"]["locations"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|row| serde_json::from_value(row["range"].clone()))
                    .collect::<std::result::Result<Vec<_>, _>>()?,
            };
            members.push(AgentMemberInput {
                index_id: id,
                elapsed_ms: None,
                read: AgentCodeMemberRead {
                    result: result.clone(),
                    projection,
                    indexed_ranges: ranges,
                    source_check_limited: false,
                },
            });
        }

        let compose = |availability| -> Result<Value> {
            let selection = QuerySelection {
                index_ids: Some(basis.iter().map(|(index, _)| *index).collect()),
                project_ids: vec![],
                member_availability: availability,
            }
            .resolve_open(
                &basis
                    .iter()
                    .map(|(index, roots)| {
                        airk_core::scoped_reads::MemberSelection::whole(
                            *index,
                            roots.iter().copied(),
                        )
                    })
                    .collect::<Vec<_>>(),
                observe,
            )?;
            let composition = CompositionRequest {
                selection,
                budgets: serde_json::from_value(input["effective_budget"].clone())?,
                authority: observe.scope_identity,
                observed_from_unix_ms: 1,
                observed_to_unix_ms: 2,
                index_names: Default::default(),
            };
            let members = members
                .iter()
                .map(|member| AgentMemberInput {
                    index_id: member.index_id,
                    read: member.read.clone(),
                    elapsed_ms: member.elapsed_ms,
                })
                .collect();
            Ok(serde_json::to_value(compose_agent(
                &composition,
                operation,
                members,
            )?)?)
        };
        let report = compose(MemberAvailability::Report)?;
        assert_eq!(
            report["agent_evidence"], expected["agent_evidence"],
            "{}",
            case["name"]
        );
        assert_eq!(
            report["publication_vector"]["members"],
            expected["publications"]
        );
        assert_eq!(report["partial"], expected["partial"]);
        if let Some(truncated) = expected.get("truncated") {
            assert_eq!(&report["truncated"], truncated);
        }
        if let Some(allocations) = expected.get("allocations") {
            let actual: Vec<_> = report["members"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row["allocation"].clone())
                .collect();
            assert_eq!(json!(actual), *allocations);
        }
        if let Some(error) = expected.get("native_member_error") {
            assert_eq!(&report["members"][2]["result"], error);
            let encoded = report.to_string();
            assert!(
                !encoded.contains("test-secret-token-42") && !encoded.contains("/outside/admitted")
            );
        }
        if let Some(error) = expected.get("require_error") {
            assert_eq!(report["error"], expected["report_error"]);
            assert_eq!(&compose(MemberAvailability::Require)?["error"], error);
        }
    }
    Ok(())
}
