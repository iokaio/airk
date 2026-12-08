// SPDX-License-Identifier: Apache-2.0
//! Complete native handler bodies through the actual MCP and public adapters.
use super::*;
use airk_core::{
    combined_reads::{MemberAvailability, QuerySelection, SharedBudgets},
    identity::{Incarnation, Sha256Digest},
    index_catalog::*,
    scoped_reads::SourceDescriptor,
    service::ProjectRegistration,
};
use airk_kernel::{
    Kernel,
    combined_reads::{CompositionRequest, MemberInput, MemberSource, compose},
    scoped_reads::SelectionReadAuthority,
};
use rmcp::{ServiceExt, model::CallToolRequestParams};
use serde_json::{Map, Value, json};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

struct Retained {
    selection: CombinedScope,
    result: Value,
    calls: AtomicUsize,
    failed: AtomicBool,
    typed_failure: AtomicBool,
    arguments: Mutex<Vec<(String, Map<String, Value>)>>,
}
struct Finalized {
    selection: CombinedScope,
    member_body: Value,
    observed_capacity: AtomicUsize,
}
impl RemoteTools for Finalized {
    fn combined_scope(&self) -> Option<CombinedScope> {
        Some(self.selection.clone())
    }
    fn query_concurrency(&self) -> usize {
        32
    }
    fn catalog(&self) -> Vec<Tool> {
        crate::combined::catalog()
    }
    fn call(&self, tool: String, args: Map<String, Value>) -> RemoteFuture<'_> {
        self.call_with_capacity(tool, args, 16)
    }
    fn call_with_capacity(
        &self,
        tool: String,
        _: Map<String, Value>,
        limit: usize,
    ) -> RemoteFuture<'_> {
        Box::pin(async move {
            self.observed_capacity.store(limit, Ordering::SeqCst);
            let mut body = if matches!(tool.as_str(), "parse" | "airk_parse") {
                let result = json!({"query_concurrency":limit,"native_members":self.member_body});
                let bytes = serde_json::to_vec(&result)?.len();
                json!({"schema":"airk.workbench.result/1","collection":"combined","publication":null,
                    "status":"complete","executed":true,"plan":airk_core::workbench::Plan::default(),
                    "requires_input":[],"steps":[{"id":"query","tool":"status","arguments":{},"status":"complete","elapsed_ms":1,"result":result,"error":null}],
                    "evidence":[],"warnings":[],"truncated":false,"completeness":[],"calls":1,"payload_bytes":bytes})
            } else {
                let mut body = self.member_body.clone();
                body["query_concurrency"] = limit.into();
                body
            };
            let digest = airk_core::identity::framed_digest(
                b"airk/combined-delivery-result/1",
                &[&serde_json::to_vec(&body)?],
            );
            body["delivery_observation"] = json!({"digest_basis":"canonical_body_without_delivery_observation","receipt":airk_core::service::CombinedDeliveryReceipt {
                schema:1,service_instance:id(41),namespace:id(10),catalog_revision:CatalogRevision::INITIAL,
                scope_identity:Sha256Digest::from_bytes([42;32]),result_digest:digest,
            }});
            Ok(crate::unified::success(body))
        })
    }
}
type SubmittedDraft = (Option<String>, Map<String, Value>);
#[derive(Default)]
struct Drafts(Mutex<Vec<SubmittedDraft>>);
impl crate::unified::ExplorerTools for Drafts {
    fn call(
        &self,
        project: Option<String>,
        _: String,
        arguments: Map<String, Value>,
        _: airk_core::usage::ClientFamily,
    ) -> RemoteFuture<'_> {
        Box::pin(async move {
            self.0.lock().unwrap().push((project, arguments));
            Ok(crate::unified::success(
                json!({"applied":false,"executed":false,"draft_received":true}),
            ))
        })
    }
}
impl RemoteTools for Retained {
    fn combined_scope(&self) -> Option<CombinedScope> {
        Some(self.selection.clone())
    }
    fn catalog(&self) -> Vec<Tool> {
        crate::combined::catalog()
    }
    fn call(&self, tool: String, arguments: Map<String, Value>) -> RemoteFuture<'_> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.arguments.lock().unwrap().push((tool, arguments));
            if self.typed_failure.load(Ordering::SeqCst) {
                return Err(anyhow::anyhow!("native publication admission")
                    .context(airk_kernel::CurrentGateContention::Applying));
            }
            if self.failed.load(Ordering::SeqCst) {
                anyhow::bail!("private/transport/path");
            }
            Ok(self.result.clone())
        })
    }
}

fn id(n: u8) -> Incarnation {
    Incarnation::from_bytes([n; 16])
}
struct PublishedPair {
    _owner: tempfile::TempDir,
    selection: CombinedScope,
    request: CompositionRequest,
    inputs: Vec<MemberInput>,
    binding: String,
}

async fn publish_pair() -> anyhow::Result<PublishedPair> {
    let owner = tempfile::tempdir()?;
    let project = QueryProjectId::from_identity(id(1));
    let shared_project = QueryProjectId::from_identity(id(2));
    let indexes = [IndexId::from_identity(id(3)), IndexId::from_identity(id(4))];
    let roots = [
        SourceRootId::from_identity(id(5)),
        SourceRootId::from_identity(id(6)),
    ];
    let member = |project_id, index_id, source_root_id, path: &str| GrantedMembership {
        membership: Membership {
            project_id,
            index_id,
            revision: CatalogRevision::INITIAL,
            scope: vec![ScopeAtom {
                source_root_id,
                kind: PathScope::Subtree,
                path: path.into(),
            }],
        },
        source_revision: CatalogRevision::INITIAL,
        policy_epoch: 0,
        policy_digest: None,
    };
    let memberships = vec![
        member(project, indexes[0], roots[0], "public/api"),
        member(shared_project, indexes[0], roots[0], "public/impl"),
        member(project, indexes[1], roots[1], ""),
    ];
    let observed = airk_core::scoped_reads::ScopeSelectionObservation {
        owner: airk_core::scoped_reads::SelectionOwnerKind::Window,
        scope_identity: Sha256Digest::from_bytes([9; 32]),
        catalog_revision: CatalogRevision::INITIAL,
    };
    let selection = CombinedScope {
        project_ids: vec![project, shared_project],
        index_ids: None,
        requested: json!({"project_ids":[project, shared_project]}),
    };
    let resolved = QuerySelection {
        project_ids: selection.project_ids.clone(),
        index_ids: None,
        member_availability: MemberAvailability::Report,
    }
    .resolve_selection(&memberships, observed)?;
    let mut inputs = Vec::new();
    let mut first_binding = None;
    for n in 0..2 {
        let source = owner.path().join(format!("source{n}"));
        std::fs::create_dir_all(source.join("public/api"))?;
        std::fs::create_dir_all(source.join("public/impl"))?;
        std::fs::write(
            source.join("public/api/a.rs"),
            "// Marker\npub struct MarkerApi;\n",
        )?;
        std::fs::write(
            source.join("public/impl/b.rs"),
            "// Marker\npub struct MarkerImpl;\n",
        )?;
        std::fs::write(
            source.join("private.rs"),
            "// Marker\npub struct MarkerPrivate;\n",
        )?;
        let kernel = Kernel::open(&source, Some(owner.path().join(format!("data{n}"))))?;
        kernel.configure_vectors(false)?;
        kernel.index()?;
        let backing = ProjectRegistration::new(
            kernel.root().to_str().unwrap().into(),
            kernel.data_dir().to_str().unwrap().into(),
            kernel.collection().into(),
        )?
        .binding;
        first_binding.get_or_insert_with(|| backing.to_string());
        let granted = memberships
            .iter()
            .filter(|granted| granted.membership.index_id == indexes[n])
            .collect::<Vec<_>>();
        let kernel = kernel.with_selection_reads(SelectionReadAuthority {
            schema: 1,
            backing,
            index_id: indexes[n],
            project_ids: resolved.members[n].project_ids(),
            selection: airk_core::scoped_reads::SelectionScopeRef {
                owner: observed.owner,
                grant_nonce: id(12),
                service_instance: id(13),
                scope_identity: observed.scope_identity,
                catalog_revision: observed.catalog_revision,
            },
            atoms: granted
                .iter()
                .flat_map(|granted| {
                    granted
                        .membership
                        .scope
                        .iter()
                        .map(|atom| (granted.membership.project_id, atom.clone()))
                })
                .collect(),
            membership_revisions: granted
                .iter()
                .map(|granted| (granted.membership.project_id, granted.membership.revision))
                .collect(),
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: 0,
            policy_digest: None,
            sources: vec![SourceDescriptor {
                source_root_id: roots[n],
                original_root: kernel.root().to_str().unwrap().into(),
            }],
        })?;
        let mut tools = crate::local::LocalTools::new(kernel.clone()).await?;
        let result=tools.call("airk_search".into(),json!({"query":"Marker","mode":"lexical","limit":3,"max_bytes":1024,"verification":"report","response_mode":"full"}).as_object().unwrap().clone()).await?;
        assert_ne!(result.is_error, Some(true), "{result:?}");
        let mut result = serde_json::to_value(result)?;
        if result.get("structuredContent").is_none() {
            result["structuredContent"] =
                serde_json::from_str(result["content"][0]["text"].as_str().unwrap())?;
        }
        inputs.push(MemberInput {
            index_id: indexes[n],
            result,
            is_error: false,
            exhausted: false,
            sources: vec![MemberSource {
                source_root_id: roots[n],
                original_root: kernel.root().to_str().unwrap().into(),
                primary: true,
                aliases: Vec::new(),
            }],
            elapsed_ms: None,
        });
        tools.close().await?;
    }
    Ok(PublishedPair {
        _owner: owner,
        selection,
        inputs,
        binding: first_binding.unwrap(),
        request: CompositionRequest {
            selection: resolved,
            budgets: SharedBudgets {
                limit: 6,
                max_bytes: 2048,
                deadline_ms: 5000,
                verification_max_sources: 8,
                verification_max_bytes: 16 * 1024 * 1024,
                verification_deadline_ms: 2000,
                limit_per_index: None,
            },
            authority: Sha256Digest::from_bytes([11; 32]),
            observed_from_unix_ms: 1,
            observed_to_unix_ms: 2,
            index_names: Default::default(),
        },
    })
}

impl Retained {
    fn new(selection: &CombinedScope, result: Value) -> Arc<Self> {
        Arc::new(Self {
            selection: selection.clone(),
            result,
            calls: AtomicUsize::new(0),
            failed: AtomicBool::new(false),
            typed_failure: AtomicBool::new(false),
            arguments: Mutex::new(Vec::new()),
        })
    }
}

async fn native_composition() -> anyhow::Result<(tempfile::TempDir, Arc<Retained>, String)> {
    let published = publish_pair().await?;
    let composition = compose(&published.request, published.inputs)?;
    assert_eq!(composition.ranking.len(), 5);
    assert_eq!(
        composition
            .ranking
            .iter()
            .filter(|row| row.index_id == IndexId::from_identity(id(3)))
            .count(),
        2
    );
    let result = crate::unified::success(serde_json::to_value(composition)?);
    Ok((
        published._owner,
        Retained::new(&published.selection, result),
        published.binding,
    ))
}

#[tokio::test]
async fn actual_combined_mcp_and_public_routes_preserve_complete_native_results()
-> anyhow::Result<()> {
    let (_owner, backend, _binding) = native_composition().await?;
    let finalized = Arc::new(Finalized {
        selection: backend.selection.clone(),
        member_body: backend.result["structuredContent"].clone(),
        observed_capacity: AtomicUsize::new(0),
    });
    let bridge = ReadSessionFactory::default().session(
        backend.clone(),
        ReadSessionPreferences {
            response_mode: crate::response::ResponseMode::Full,
            client: airk_core::usage::ClientFamily::Unknown,
        },
    );
    let (client_transport, server_transport) = tokio::io::duplex(128 * 1024);
    let (mut client, mut server) = tokio::try_join!(
        async { Ok::<_, anyhow::Error>(().serve(client_transport).await?) },
        async { Ok::<_, anyhow::Error>(bridge.serve(server_transport).await?) }
    )?;
    let catalog = client.list_all_tools().await?;
    let find = catalog
        .iter()
        .find(|tool| tool.name == "find_code")
        .unwrap();
    // An agent never chooses scope (27 November 2026): MCP advertises no
    // selector and no query_scope; the connection's selection applies.
    assert!(find.input_schema["properties"].get("project_ids").is_none());
    assert!(!catalog.iter().any(|tool| tool.name == "airk_query_scope"));
    let args = json!({"query":"Marker","project_ids":backend.selection.project_ids,"response_mode":"full"});
    // MCP offers only the two agent tools (decision A13, 28 November 2026): a
    // search is refused before the owner runs, and the CLI side keeps it.
    let refused = client
        .call_tool(
            CallToolRequestParams::new("airk_search")
                .with_arguments(args.as_object().unwrap().clone()),
        )
        .await?;
    assert_eq!(
        refused.structured_content.as_ref().unwrap()["error"]["code"],
        "UNKNOWN_TOOL"
    );
    assert!(backend.arguments.lock().unwrap().is_empty());
    let public_reply = client
        .call_tool(CallToolRequestParams::new("find_code"))
        .await?;
    assert_ne!(public_reply.is_error, Some(true));
    assert_eq!(
        backend.arguments.lock().unwrap().remove(0).0,
        "airk_find_code"
    );
    let drafts = Arc::new(Drafts::default());
    let unified = crate::unified::Unified::combined(backend.clone(), Some(drafts.clone()))?;
    let public = unified
        .call("search_passages".into(), args.as_object().unwrap().clone())
        .await?;
    assert_eq!(public, backend.result);
    assert_eq!(backend.arguments.lock().unwrap()[0].0, "airk_search");
    assert_eq!(
        backend.arguments.lock().unwrap()[0].1,
        args.as_object().unwrap().clone()
    );
    // The CLI-side catalog keeps the selector the MCP schema leaves out.
    assert!(
        unified
            .catalog()
            .iter()
            .find(|tool| tool.name == "search_passages")
            .unwrap()
            .input_schema["properties"]["project_ids"]
            .is_object()
    );
    assert!(find.input_schema["properties"]["project_ids"].is_null());
    let discovery = unified.call("projects".into(), Map::new()).await?;
    assert_eq!(discovery["structuredContent"]["projects"], json!([]));
    assert_eq!(
        discovery["structuredContent"]["default_project"],
        Value::Null
    );
    let draft = json!({"schema_version":"1.0","idempotency_key":"combined-draft","title":"Selected search","draft":{"query":"Marker","project_ids":backend.selection.project_ids}});
    let draft_reply = unified
        .call("draft_search".into(), draft.as_object().unwrap().clone())
        .await?;
    assert_eq!(draft_reply["structuredContent"]["executed"], false);
    assert_eq!(drafts.0.lock().unwrap()[0].0, None);
    assert_eq!(
        drafts.0.lock().unwrap()[0].1,
        draft.as_object().unwrap().clone()
    );
    let bad = unified
        .call(
            "draft_search".into(),
            json!({"draft":{"query":"Marker"}})
                .as_object()
                .unwrap()
                .clone(),
        )
        .await?;
    assert_eq!(bad["isError"], true);
    assert_eq!(drafts.0.lock().unwrap().len(), 1);
    backend.typed_failure.store(true, Ordering::SeqCst);
    let native_error = backend
        .call("airk_help".into(), Map::new())
        .await
        .unwrap_err();
    let expected =
        serde_json::to_value(crate::response::typed_error_result(&native_error).unwrap())?;
    for tool in ["help", "airk_help", "search_passages", "airk_search"] {
        let before = backend.calls.load(Ordering::SeqCst);
        let actual = unified.call(tool.into(), Map::new()).await?;
        assert_eq!(actual, expected, "complete typed {tool} refusal");
        assert_eq!(
            backend.calls.load(Ordering::SeqCst),
            before + 1,
            "no implicit replay"
        );
    }
    backend.typed_failure.store(false, Ordering::SeqCst);
    backend.failed.store(true, Ordering::SeqCst);
    for tool in ["help", "airk_help", "search_passages", "airk_search"] {
        let before = backend.calls.load(Ordering::SeqCst);
        let actual = unified.call(tool.into(), Map::new()).await?;
        let body = &actual["structuredContent"];
        assert_eq!(body["error"]["code"], "combined_observation_unavailable");
        assert_eq!(body["error"]["query_submitted"], Value::Null);
        assert_eq!(body["error"]["query_replay_safe"], false);
        assert!(!actual.to_string().contains("private/transport"));
        assert_eq!(backend.calls.load(Ordering::SeqCst), before + 1);
    }
    let lost = call_observed(backend.as_ref(), "airk_search".into(), Map::new()).await?;
    assert_eq!(lost["isError"], true);
    assert_eq!(
        lost["structuredContent"]["error"]["query_submitted"],
        Value::Null
    );
    assert_eq!(
        lost["structuredContent"]["error"]["query_replay_safe"],
        false
    );
    assert!(!lost.to_string().contains("private/transport"));
    client.close().await?;
    server.close().await?;
    // The owner seals the genuine native member payload after the outer
    // frontend supplies capacity. Neither direct nor public MCP may then alter
    // it or drop its delivery receipt while mapping a prepared plan.
    let public = Arc::new(crate::unified::Unified::combined(finalized.clone(), None)?);
    let bridge = ReadSessionFactory::default().session(
        public,
        ReadSessionPreferences {
            response_mode: crate::response::ResponseMode::Full,
            client: airk_core::usage::ClientFamily::Unknown,
        },
    );
    let (client_io, server_io) = tokio::io::duplex(128 * 1024);
    let (mut client, mut server) = tokio::try_join!(
        async { Ok::<_, anyhow::Error>(().serve(client_io).await?) },
        async { Ok::<_, anyhow::Error>(bridge.serve(server_io).await?) }
    )?;
    for tool in ["index_status", "airk_status", "parse", "airk_parse"] {
        let reply = client.call_tool(CallToolRequestParams::new(tool)).await?;
        if !airk_core::tool_names::MCP_TOOLS.contains(&tool) {
            // Status and Parse are CLI operations only (27 November 2026):
            // MCP refuses them before the owner runs.
            assert_eq!(
                reply.structured_content.as_ref().unwrap()["error"]["code"],
                "UNKNOWN_TOOL",
                "{tool}"
            );
            continue;
        }
        assert_ne!(reply.is_error, Some(true), "{reply:?}");
        assert_eq!(finalized.observed_capacity.load(Ordering::SeqCst), 32);
        let mut body = reply.structured_content.unwrap();
        let observation = body
            .as_object_mut()
            .unwrap()
            .remove("delivery_observation")
            .unwrap();
        let receipt: airk_core::service::CombinedDeliveryReceipt =
            serde_json::from_value(observation["receipt"].clone())?;
        assert_eq!(
            receipt.result_digest,
            airk_core::identity::framed_digest(
                b"airk/combined-delivery-result/1",
                &[&serde_json::to_vec(&body)?]
            ),
            "{tool}"
        );
        if matches!(tool, "parse" | "airk_parse") {
            assert_eq!(body["steps"][0]["result"]["query_concurrency"], 32);
        } else {
            assert_eq!(body["query_concurrency"], 32);
        }
    }
    client.close().await?;
    server.close().await?;
    Ok(())
}

/// Replay the same kernel publications through both public adapters. Each row changes
/// only the second worker's observation. Cold startup, clocks and worker admission
/// have their own integration cases.
#[tokio::test]
async fn frozen_find_observations_preserve_exact_results_through_native_and_framed_mcp()
-> anyhow::Result<()> {
    use airk_core::combined_reads::agent_evidence::{AgentCodeMemberRead, AgentCodeOperation};
    use airk_kernel::combined_reads::{AgentMemberInput, compose_agent};

    let pair = publish_pair().await?;
    let published = compose(&pair.request, pair.inputs.clone())?;
    let mut reads = Vec::new();
    for (offset, input) in pair.inputs.iter().enumerate() {
        let proof = published.publication_vector.members[offset]
            .current()
            .unwrap();
        let range = json!({"start":2, "end":2});
        let reply = json!({"result":{"schema":"airk.agent.find/1","query":"MarkerApi",
            "kind":"definition","revision":proof.token.to_string(),"outcome":"found",
            "total":1,"dropped":0,"results":[{"path":"public/api/a.rs","line":2,"range":range,
                "kind":"definition","role":"source","live":"current"}]},
            "projection":{"publication":proof,"scope_fingerprint":pair.request.authority,
                "sources":input.sources},"indexed_ranges":[range],"source_check_limited":false});
        reads.push(serde_json::from_value::<AgentCodeMemberRead>(reply)?);
    }
    // Expected coverage, failure and cardinality follow the declared script,
    // independently of the composer, the delivery formatter and the tool catalog.
    for (script, coverage, reasons, second_outcome, ranks, outer_error) in [
        ("published", "complete", vec![], "complete", 2, None),
        (
            "no_budget",
            "unqueried",
            vec!["shared_budget_exhausted"],
            "unqueried",
            1,
            None,
        ),
        (
            "deadline",
            "unavailable",
            vec!["deadline"],
            "failed",
            1,
            None,
        ),
        (
            "require_deadline",
            "unavailable",
            vec!["deadline"],
            "failed",
            1,
            Some("member_unavailable"),
        ),
        (
            "source_check_limit",
            "partial",
            vec!["source_check_limit"],
            "complete",
            2,
            None,
        ),
        (
            "scope_refused",
            "unavailable",
            vec!["member_unavailable"],
            "failed",
            1,
            None,
        ),
        (
            "origin_publication_expired",
            "unavailable",
            vec!["member_unavailable"],
            "failed",
            1,
            None,
        ),
    ] {
        let mut request = pair.request.clone();
        request.budgets.max_bytes = 16_384;
        let mut observations = reads.clone();
        match script {
            "no_budget" => {
                request.budgets.limit = 1;
                observations.pop();
            }
            "published" => {}
            "source_check_limit" => observations[1].source_check_limited = true,
            code => {
                let code = if matches!(code, "deadline" | "require_deadline") {
                    "member_deadline_exhausted"
                } else {
                    code
                };
                observations[1] = serde_json::from_value(json!({"result":{"error":{"code":code}},
                    "projection":null,"indexed_ranges":[],"source_check_limited":false}))?;
            }
        }
        if script == "require_deadline" {
            request.selection.member_availability = MemberAvailability::Require;
        }
        let inputs = pair
            .inputs
            .iter()
            .zip(observations)
            .map(|(member, read)| AgentMemberInput {
                index_id: member.index_id,
                read,
                elapsed_ms: None,
            })
            .collect();
        let result = compose_agent(&request, AgentCodeOperation::FindCode, inputs)?;
        let body = serde_json::to_value(&result)?;
        assert_eq!(body["members"][0]["outcome"], "complete", "{script}");
        assert_eq!(body["members"][1]["outcome"], second_outcome, "{script}");
        assert_eq!(body["members"].as_array().unwrap().len(), 2);
        assert_eq!(body["error"]["code"].as_str(), outer_error, "{script}");
        assert_eq!(body["ranking"].as_array().unwrap().len(), ranks, "{script}");
        assert_eq!(
            body["partial"],
            !matches!(script, "published" | "source_check_limit"),
            "{script}"
        );
        if matches!(
            script,
            "deadline" | "require_deadline" | "scope_refused" | "origin_publication_expired"
        ) {
            let expected = if matches!(script, "deadline" | "require_deadline") {
                "member_deadline_exhausted"
            } else {
                script
            };
            assert_eq!(
                body["members"][1]["result"]["error"]["code"], expected,
                "{script}"
            );
            assert_eq!(
                body["publication_vector"]["members"][1]["state"], "unobserved",
                "{script}"
            );
        }
        for (i, member) in body["members"].as_array().unwrap().iter().enumerate() {
            assert_eq!(
                member["index_id"],
                json!(IndexId::from_identity(id(3 + i as u8)))
            );
            if member["outcome"] == "complete" {
                assert_eq!(
                    body["publication_vector"]["members"][i]["publication"],
                    json!(published.publication_vector.members[i].current().unwrap()),
                    "{script}"
                );
                assert_eq!(member["result"]["results"][0]["path"], "public/api/a.rs");
            }
        }
        let evidence = &body["agent_evidence"];
        assert_eq!(evidence["members"][1]["coverage"], coverage, "{script}");
        assert_eq!(
            evidence["members"][1]["reasons"],
            json!(reasons),
            "{script}"
        );
        assert_eq!(
            evidence["continuation"]["state"],
            if script == "published" {
                "complete"
            } else {
                "unavailable"
            }
        );
        let mut envelope = crate::unified::success(body);
        envelope["isError"] = json!(outer_error.is_some());
        let backend = Retained::new(&pair.selection, envelope.clone());
        let args = json!({"query":"MarkerApi","kind":"definition","response_mode":"full"})
            .as_object()
            .unwrap()
            .clone();
        let direct = call_observed(backend.as_ref(), "airk_find_code".into(), args.clone()).await?;
        assert_eq!(direct, envelope, "{script} direct");
        let bridge = ReadSessionFactory::default().session(
            backend.clone(),
            ReadSessionPreferences {
                response_mode: crate::response::ResponseMode::Full,
                client: airk_core::usage::ClientFamily::Unknown,
            },
        );
        let (client_io, server_io) = tokio::io::duplex(128 * 1024);
        let (mut client, mut server) = tokio::try_join!(
            async { Ok::<_, anyhow::Error>(().serve(client_io).await?) },
            async { Ok::<_, anyhow::Error>(bridge.serve(server_io).await?) }
        )?;
        let reply = client
            .call_tool(CallToolRequestParams::new("find_code").with_arguments(args.clone()))
            .await?;
        assert_eq!(serde_json::to_value(reply)?, envelope, "{script} MCP");
        assert_eq!(
            *backend.arguments.lock().unwrap(),
            vec![
                ("airk_find_code".to_owned(), args.clone()),
                ("airk_find_code".to_owned(), args)
            ]
        );
        client.close().await?;
        server.close().await?;
        if script == "published" {
            assert_cancellation_before_delivery(envelope).await?;
        }
    }
    Ok(())
}

async fn assert_cancellation_before_delivery(published: Value) -> anyhow::Result<()> {
    use crate::read_attempt::ReadAttemptContext;
    use rmcp::{model::CallToolRequest, service::PeerRequestOptions};
    use tokio_util::sync::CancellationToken;

    struct Held {
        published: Value,
        observed: tokio::sync::mpsc::UnboundedSender<&'static str>,
    }
    impl RemoteTools for Held {
        fn call(&self, _: String, _: Map<String, Value>) -> RemoteFuture<'_> {
            panic!("the admitted call must carry its cancellation context")
        }
        fn call_with_read_context(
            &self,
            _: String,
            _: Map<String, Value>,
            _: usize,
            context: ReadAttemptContext,
        ) -> RemoteFuture<'_> {
            Box::pin(async move {
                self.observed.send("admitted")?;
                context.cancellation().cancelled().await;
                self.observed.send("canceled")?;
                Ok(self.published.clone())
            })
        }
    }
    let (events, mut observed) = tokio::sync::mpsc::unbounded_channel();
    let backend = Arc::new(Held {
        published,
        observed: events,
    });
    let canceled = CancellationToken::new();
    let context = ReadAttemptContext::for_tool("airk_find_code", canceled.clone());
    let args = json!({"query":"MarkerApi","response_mode":"full"})
        .as_object()
        .unwrap()
        .clone();
    // Bound a broken test harness. Admission and cancellation below are both
    // ordered by the reader's acknowledgements.
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let direct = call_observed_with_context(
            backend.as_ref(),
            "airk_find_code".into(),
            args.clone(),
            context,
        );
        let cancel_direct = async {
            assert_eq!(observed.recv().await, Some("admitted"));
            canceled.cancel();
            assert_eq!(observed.recv().await, Some("canceled"));
        };
        let (value, ()) = tokio::join!(direct, cancel_direct);
        assert!(
            value
                .unwrap_err()
                .is::<crate::read_attempt::ReadAttemptClosed>()
        );
        let bridge = ReadSessionFactory::default().session(
            backend,
            ReadSessionPreferences {
                response_mode: crate::response::ResponseMode::Full,
                client: airk_core::usage::ClientFamily::Unknown,
            },
        );
        let (client_io, server_io) = tokio::io::duplex(128 * 1024);
        let (mut client, mut server) = tokio::try_join!(
            async { Ok::<_, anyhow::Error>(().serve(client_io).await?) },
            async { Ok::<_, anyhow::Error>(bridge.serve(server_io).await?) }
        )?;
        let request =
            CallToolRequest::new(CallToolRequestParams::new("find_code").with_arguments(args));
        let handle = client
            .send_request_with_option(request.into(), PeerRequestOptions::no_options())
            .await?;
        assert_eq!(observed.recv().await, Some("admitted"));
        handle
            .cancel(Some("cancel the admitted read".to_owned()))
            .await?;
        assert_eq!(observed.recv().await, Some("canceled"));
        client.close().await?;
        server.close().await?;
        assert!(observed.try_recv().is_err());
        Ok::<(), anyhow::Error>(())
    })
    .await??;
    Ok(())
}
