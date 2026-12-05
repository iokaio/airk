// SPDX-License-Identifier: Apache-2.0
//! Actual service/RPC workers and scoped evidence transports. Component-format
//! setup is inherited from the existing fixture; this is not installer evidence.
use super::permanent_trim::{
    policy_key as key, policy_revision as revision, policy_rpc_cli as rpc_cli,
};
use super::*;
use airk_core::{
    catalog_split::{
        SplitFinalizationProgress, SplitRecoveryAction, SplitRecoveryOutcome, SplitRecoveryRequest,
        SplitRunState, SplitSnapshot, SplitStage,
    },
    catalog_split_draft::{
        SplitCapacitySelection, SplitDraft, SplitDraftSelection, SplitMembershipSelection,
        SplitProjectSelection,
    },
    index_catalog::{PathScope, ScopeAtom},
};

#[path = "split_metrics.rs"]
mod metrics;

#[cfg(feature = "local-inference")]
fn scope_refusal(reply: &Value, window: &pipe::Window) -> Result<()> {
    ensure!(
        reply["isError"] == true,
        "old authority delivered successful evidence: {reply}"
    );
    let refused = body(reply)?;
    ensure!(
        matches!(
            refused["error"]["code"].as_str(),
            Some("combined_scope_unavailable" | "combined_scope_expired")
        ) && refused["error"]["retryable"] == false
            && refused["error"]["query_replay_safe"] == false
            && refused["requested_scope"]["confirmed"] == false
            && refused["requested_scope"]["selection"]
                == json!({"window_scope_selection":window.selection,
                    "scope_identity":window.scope_identity}),
        "old authority failed for an unexpected reason: {refused}"
    );
    Ok(())
}

async fn state(f: &Fixture, operation: Incarnation) -> Result<SplitSnapshot> {
    let response = airk_cli::service_runtime::request(
        &f.control,
        ControlMethod::CatalogSplitStatus {
            operation_id: operation,
        },
    )
    .await?;
    let ControlResponse::CatalogSplitStatus {
        snapshot: Some(snapshot),
        ..
    } = response
    else {
        anyhow::bail!(
            "native split status omitted exact intent: {}",
            serde_json::to_string(&response)?
        );
    };
    snapshot.validate()?;
    Ok(*snapshot)
}

#[cfg(feature = "local-inference")]
fn semantic_positive_body(reply: &Value, index: IndexId, label: &str) -> Result<Value> {
    airk_core::index_catalog::encoded_size(reply, 3 * airk_core::MAX_RESPONSE_BYTES + 4096)?;
    ensure!(
        reply.is_object()
            && reply
                .get("isError")
                .is_none_or(|flag| flag == &json!(false)),
        "{label} outer error flag; complete bounded reply: {reply}"
    );
    let value = body(reply)?;
    let members = value["members"]
        .as_array()
        .with_context(|| format!("{label} members absent: {reply}"))?;
    ensure!(
        members.len() == 1
            && members[0]["index_id"] == json!(index)
            && members[0]["outcome"] == "complete"
            && members[0]["is_error"] == false,
        "{label} exact positive member changed: {reply}"
    );
    Ok(value)
}

/// U110: one tokenless MCP read, compared in full with the same open read
/// through the pipe. An `index_ids` argument names the call's scope (MCP
/// takes it as the selector); otherwise the session's scope applies. A
/// combined session's `project_ids` has no open equivalent and is dropped.
#[cfg(feature = "local-inference")]
async fn open_mcp_read(
    f: &Fixture,
    label: &str,
    mcp: &mut McpSession,
    id: u64,
    tool: &str,
    args: &Value,
) -> Result<Value> {
    let mut args = args.clone();
    let fields = args.as_object_mut().context("object arguments")?;
    fields.remove("project_ids");
    let named = fields.get("index_ids").cloned();
    let scope = match named.as_ref() {
        // A one-index open read takes the single-index backend, which has no
        // member availability (combined selectors are refused there).
        Some(ids) if ids.as_array().is_some_and(|ids| ids.len() == 1) => {
            fields.remove("member_availability");
            http::Scope::indexes(
                ids.as_array()
                    .into_iter()
                    .flatten()
                    .map(|id| id.as_str().map(str::to_owned).context("index id"))
                    .collect::<Result<Vec<_>>>()?,
            )
        }
        Some(ids) => http::Scope::indexes(
            ids.as_array()
                .context("index_ids is not an array")?
                .iter()
                .map(|id| id.as_str().map(str::to_owned).context("index id"))
                .collect::<Result<Vec<_>>>()?,
        ),
        None => mcp.transport.scope.clone(),
    };
    let wire = mcp.call(id, tool, args.clone())?;
    ensure!(
        wire.get("error").is_none(),
        "{label}: MCP RPC failed: {wire}"
    );
    if let Some(fields) = args.as_object_mut() {
        fields.remove("index_ids");
    }
    let piped = pipe_read(f, scope.open_selection(), tool, &args)
        .await?
        .map_err(|refused| anyhow::anyhow!("{label}: open pipe read refused: {refused}"))?;
    assert_parity(label, &body(&piped)?, &body(&wire["result"])?)?;
    Ok(wire)
}

async fn draft(f: &Fixture, nonce: u8) -> Result<SplitDraft> {
    draft_with_readiness(f, nonce, false).await
}
async fn draft_with_readiness(
    f: &Fixture,
    nonce: u8,
    require_semantic_ready: bool,
) -> Result<SplitDraft> {
    draft_with_readiness_at_root(f, nonce, false, require_semantic_ready).await
}
async fn draft_with_readiness_at_root(
    f: &Fixture,
    nonce: u8,
    shared: bool,
    require_semantic_ready: bool,
) -> Result<SplitDraft> {
    let method = ControlMethod::CatalogSplitSourceState {
        index_id: f.indexes[2],
        expected_catalog_revision: revision(f)?,
    };
    let response = airk_cli::service_runtime::request(&f.control, method.clone()).await?;
    ensure!(
        rpc_cli(f, method).await? == serde_json::to_value(&response)?,
        "CLI split source review reduced canonical result"
    );
    let ControlResponse::CatalogSplitSourceState { state, .. } = response else {
        anyhow::bail!(
            "native split source review unavailable: {}",
            serde_json::to_string(&response)?
        );
    };
    let primary = state
        .policy
        .roots
        .iter()
        .find(|root| root.owner)
        .context("original source absent")?;
    let selection = SplitDraftSelection {
        key: key(f, nonce).await?,
        expected_catalog_revision: state.catalog_revision,
        index_id: f.indexes[2],
        selectors: vec![ScopeAtom {
            source_root_id: primary.id,
            kind: PathScope::Subtree,
            path: "api".into(),
        }],
        destination_name: "Process split destination".into(),
        destination_data_root: if shared {
            f.registrations[2].data_root.clone()
        } else {
            f.owner
                .path()
                .join(format!("split-data-{nonce}"))
                .to_str()
                .context("UTF8 destination")?
                .into()
        },
        destination_collection: format!("split{nonce}"),
        projects: state
            .affected_projects
            .iter()
            .map(|project| SplitProjectSelection {
                project_id: project.project_id,
                retain_original: true,
                membership: SplitMembershipSelection::PreserveReviewedScope,
            })
            .collect(),
        capacity: SplitCapacitySelection {
            destination_growth: 256 << 20,
            destination_temporary: 256 << 20,
            original_rewrite: 128 << 20,
            cleanup_allowance: 64 << 20,
        },
        require_semantic_ready,
        destination_watch_enabled: false,
    };
    let method = ControlMethod::CatalogSplitDraft {
        selection: Box::new(selection.clone()),
    };
    let response = airk_cli::service_runtime::request(&f.control, method.clone()).await?;
    ensure!(
        rpc_cli(f, method).await? == serde_json::to_value(&response)?,
        "CLI split draft reduced canonical result"
    );
    let ControlResponse::CatalogSplitDraft { draft } = response else {
        anyhow::bail!(
            "native split draft refused: {}",
            serde_json::to_string(&response)?
        );
    };
    draft.validate()?;
    let mut stale = selection.clone();
    stale.expected_catalog_revision = stale.expected_catalog_revision.next()?;
    let response = airk_cli::service_runtime::request(
        &f.control,
        ControlMethod::CatalogSplitDraft {
            selection: Box::new(stale),
        },
    )
    .await?;
    ensure!(
        !matches!(response, ControlResponse::CatalogSplitDraft { .. }),
        "stale review admitted"
    );
    let mut invalid = selection;
    invalid.selectors[0].path = "../escape".into();
    let response = airk_cli::service_runtime::request(
        &f.control,
        ControlMethod::CatalogSplitDraft {
            selection: Box::new(invalid),
        },
    )
    .await?;
    ensure!(
        !matches!(response, ControlResponse::CatalogSplitDraft { .. }),
        "escaping selector admitted"
    );
    ensure!(
        Path::new(&draft.request.destination_registration.data_root).exists() == shared
            && !Path::new(&draft.request.destination_registration.data_root)
                .join("collections-1.4")
                .join(&draft.request.destination_registration.collection)
                .exists(),
        "read-only review allocated destination or changed root presence"
    );
    Ok(*draft)
}

async fn submit_split(f: &Fixture, draft: &SplitDraft) -> Result<Incarnation> {
    // Submit mutation once. Observe immutable exact-key receipt on uncertainty.
    let response = airk_cli::service_runtime::request(
        &f.control,
        ControlMethod::CatalogSplitApply {
            draft: Box::new(draft.clone()),
        },
    )
    .await?;
    ensure!(
        matches!(
            response,
            ControlResponse::CatalogSplitAccepted { .. }
                | ControlResponse::CatalogOutcomeUnknown { .. }
        ),
        "native split apply refused: {}",
        serde_json::to_string(&response)?
    );
    draft.request.operation_id()
}

async fn require_split_acceptance(
    f: &Fixture,
    draft: &SplitDraft,
    operation: Incarnation,
) -> Result<()> {
    let response = airk_cli::service_runtime::request(
        &f.control,
        ControlMethod::CatalogSplitReceipt {
            caller: draft.request.caller,
            key: draft.request.key.clone(),
        },
    )
    .await?;
    ensure!(
        matches!(response, ControlResponse::CatalogSplitReceipt { snapshot: Some(ref snapshot), .. }
        if snapshot.receipt.operation_id == operation && snapshot.request == draft.request),
        "exact acceptance receipt missing"
    );
    Ok(())
}

async fn accept(f: &Fixture, draft: &SplitDraft) -> Result<Incarnation> {
    let operation = submit_split(f, draft).await?;
    require_split_acceptance(f, draft, operation).await?;
    Ok(operation)
}

// Explicit local raw-failure export for this synthetic owned fixture only.
// Stream/filter exact retained child IDs without allocating the complete log.
fn split_raw_failures(f: &Fixture, snapshot: &SplitSnapshot) -> Value {
    const LIMIT: usize = 65536;
    struct Filter {
        ids: Vec<String>,
        line: Vec<u8>,
        records: std::collections::VecDeque<Vec<u8>>,
        bytes: usize,
        oversized: bool,
        truncated: bool,
    }
    impl std::io::Write for Filter {
        fn write(&mut self, input: &[u8]) -> std::io::Result<usize> {
            for byte in input {
                if *byte == b'\n' {
                    if !self.oversized
                        && let Ok(value) = serde_json::from_slice::<Value>(&self.line)
                        && value
                            .pointer("/failure/job")
                            .and_then(Value::as_str)
                            .is_some_and(|job| self.ids.iter().any(|id| id == job))
                    {
                        self.line.push(b'\n');
                        while self.bytes + self.line.len() > LIMIT {
                            if let Some(old) = self.records.pop_front() {
                                self.bytes -= old.len();
                                self.truncated = true;
                            } else {
                                break;
                            }
                        }
                        self.bytes += self.line.len();
                        self.records.push_back(std::mem::take(&mut self.line));
                    }
                    self.line.clear();
                    self.oversized = false;
                } else if !self.oversized {
                    if self.line.len() < LIMIT - 1 {
                        self.line.push(*byte);
                    } else {
                        self.line.clear();
                        self.oversized = true;
                        self.truncated = true;
                    }
                }
            }
            Ok(input.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut output = Filter {
        ids: snapshot
            .receipt
            .jobs
            .iter()
            .rev()
            .take(8)
            .map(|child| child.job.to_string())
            .collect(),
        line: Vec::new(),
        records: std::collections::VecDeque::new(),
        bytes: 0,
        oversized: false,
        truncated: false,
    };
    let exported = airk_cli::service_logs::export_raw_to(&f.control, &mut output);
    let retained: Vec<u8> = output.records.into_iter().flatten().collect();
    json!({"exact_child_ids":output.ids,"retained_bytes":retained.len(),
        "truncated":output.truncated,"raw_jsonl":String::from_utf8_lossy(&retained),
        "export_error":exported.err().map(|error|format!("{error:#}"))})
}

// Bounded read-only native queue/settings evidence, captured before fixture Drop.
// This does not replay a job, recover a journal, or inspect source document bytes.
fn stalled_native_diagnostics(f: &Fixture, snapshot: &SplitSnapshot) -> String {
    let observe = || -> Result<Value> {
        let registry = ServiceRegistry::open_saved(&f.control)?;
        let sql = Connection::open_with_flags(
            f.control.join("service-1.4.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        sql.busy_timeout(Duration::from_secs(2))?;
        let native = registry.catalog_split_state(snapshot.receipt.operation_id)?;
        // Retained split children can already be Failed/Canceled when the
        // coordinator latches attention; pending-only SQL would hide the cause.
        // Observe at most eight exact accepted child IDs, without retry/mutation.
        let mut split_children = Vec::new();
        for child in snapshot.receipt.jobs.iter().rev().take(8) {
            let work = registry.configuration_work(child.job)?;
            split_children.push(json!({
                "reference": child,
                "job": registry.job(child.job)?,
                "configuration_operation": work.as_ref()
                    .map(|work| serde_json::to_value(&work.request.configuration))
                    .transpose()?.and_then(|value| value.get("operation").cloned()),
                "saved_result": registry.configuration_result(child.job)?,
            }));
        }
        let mut participants = Vec::new();
        for registration in [
            &snapshot.request.original_registration,
            &snapshot.request.destination_registration,
        ] {
            let mut statement = sql.prepare("SELECT id FROM service_jobs WHERE project=?1 AND state IN('pending','running') ORDER BY seq LIMIT 9")?;
            let ids = statement
                .query_map([registration.binding.to_string()], |row| {
                    row.get::<_, String>(0)
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut jobs = Vec::new();
            for id in ids.iter().take(8) {
                let id: Sha256Digest = id.parse()?;
                let work = registry.configuration_work(id)?;
                jobs.push(json!({"job":registry.job(id)?,
                    "configuration_operation":work.as_ref().map(|work| serde_json::to_value(&work.request.configuration)).transpose()?
                        .and_then(|value| value.get("operation").cloned()),
                    "runs_while_paused":registry.job_runs_while_paused(id)?}));
            }
            participants.push(json!({"binding":registration.binding,"jobs":jobs,"truncated":ids.len()>8,
                "registered":registry.get(registration.binding).map(|row| json!({"paused":row.paused})).unwrap_or_else(|error|json!({"error":format!("{error:#}")})),
                "pending_gate":registry.pending_job_gate(registration.binding).map(|value|json!(value)).unwrap_or_else(|error|json!({"error":format!("{error:#}")}))}));
        }
        let witness_preparation = if snapshot.receipt.stage == SplitStage::DestinationValidated
            && !snapshot.receipt.jobs.iter().any(|job| {
                job.purpose == airk_core::catalog_split::SplitJobPurpose::OriginalWitness
            }) {
            let registration = &snapshot.request.original_registration;
            let prepared = airk_store::service::collection::Collection::existing(
                Path::new(&registration.data_root),
                &registration.root,
                &registration.collection,
            )
            .and_then(|collection| {
                collection.split_work_configuration(
                    &native,
                    airk_core::catalog_split::SplitJobPurpose::OriginalWitness,
                )
            });
            match prepared {
                Ok(work) => {
                    json!({"metadata_preparation":"available","incarnation":work.incarnation,"settings":work.settings})
                }
                Err(error) => {
                    json!({"metadata_preparation":"refused","error":format!("{error:#}")})
                }
            }
        } else {
            Value::Null
        };
        Ok(
            json!({"operation":snapshot.receipt.operation_id,"stage":snapshot.receipt.stage,
            "receipt_digest":snapshot.receipt_digest,"participants":participants,
            "split_children":split_children,"split_children_truncated":snapshot.receipt.jobs.len()>8,
            "witness_preparation":witness_preparation}),
        )
    };
    let metadata =
        observe().unwrap_or_else(|error| json!({"diagnostic_error":format!("{error:#}")}));
    let log = (|| -> Result<String> {
        use std::io::{Read, Seek, SeekFrom};
        let mut file = fs::File::open(f.owner.path().join("service.log"))?;
        let bytes = file.metadata()?.len().min(65536);
        file.seek(SeekFrom::End(-(bytes as i64)))?;
        let mut tail = Vec::with_capacity(bytes as usize);
        file.take(bytes).read_to_end(&mut tail)?;
        Ok(String::from_utf8_lossy(&tail).into_owned())
    })()
    .unwrap_or_else(|error| format!("service log unavailable: {error:#}"));
    json!({"native":metadata,"service_log_tail":log,
        "private_fixture_raw_failures":split_raw_failures(f, snapshot)})
    .to_string()
}

#[cfg(all(windows, feature = "local-inference"))]
struct InterruptedFunding {
    resumed_revision: u64,
    terminal_digest: airk_core::identity::Sha256Digest,
    releases: std::collections::BTreeMap<String, airk_core::identity::Sha256Digest>,
}

#[cfg(all(windows, feature = "local-inference"))]
async fn interrupt_plain_funding_acknowledgment(
    f: &Fixture,
    draft: &SplitDraft,
    service: OwnedProcess,
    mut observer: airk_ipc::endpoint::Listener,
    ordinary: &super::permanent_trim::deleted_source_recovery::SharedSplitCredit,
    deadline: Instant,
) -> Result<(OwnedProcess, InterruptedFunding)> {
    use super::permanent_trim::deleted_source_recovery::{
        require_no_split_funding_parent, split_funding_parent, stop_split_service,
    };
    use airk_core::catalog_split::{
        SplitRecoveryAction, SplitRecoveryOutcome, SplitRecoveryRequest,
    };
    use airk_ipc::endpoint;
    use airk_store::quota::Quota;
    use std::os::windows::fs::OpenOptionsExt;

    let operation = draft.request.operation_id()?;
    let root = Path::new(&f.registrations[2].data_root);
    let parent = split_funding_parent(root, operation);
    let quota = Quota::open_service(root)?;
    let (mut stream, peer) =
        tokio::time::timeout_at(deadline.into(), observer.accept_attested()).await??;
    ensure!(
        peer.pid() == service.child.id(),
        "split observer connected to a different service process"
    );
    let limit = 128;
    let remaining = || deadline.saturating_duration_since(Instant::now());
    let selected = endpoint::read_message_limited(&mut stream, remaining(), limit).await?;
    ensure!(
        selected == Some(operation),
        "fixture paused a different split"
    );
    let hold = fs::OpenOptions::new()
        .read(true)
        .share_mode(1 | 2)
        .open(&parent)
        .context("hold the exact released plain split parent against unlink")?;
    let funding = quota.observe_funding(operation)?;
    ensure!(
        funding.complete && !funding.release_acknowledged && funding.children.is_empty(),
        "released plain funding still has children or was already acknowledged"
    );
    endpoint::write_message_limited(&mut stream, &true, remaining(), limit).await?;
    let completed_turn = endpoint::read_message_limited(&mut stream, remaining(), limit).await?;
    ensure!(
        completed_turn == Some(true),
        "fixture did not finish the split turn"
    );
    tokio::time::timeout_at(
        deadline.into(),
        require_split_acceptance(f, draft, operation),
    )
    .await??;
    let interrupted = tokio::time::timeout_at(deadline.into(), state(f, operation)).await??;
    ensure!(
        interrupted.receipt.stage == SplitStage::Complete
            && interrupted.receipt.cleanup_attention.is_none()
            && interrupted.receipt.funding_release_receipts.len() == 1
            && interrupted
                .finalization
                .as_ref()
                .is_some_and(|finalization| {
                    finalization.progress == SplitFinalizationProgress::Acknowledging
                        && finalization.funding_acknowledged.is_empty()
                        && finalization.attention.as_deref() == Some("filesystem_error_32")
                }),
        "plain cutover did not reach the held parent sharing refusal: {}",
        serde_json::to_string(&interrupted)?
    );
    ordinary.require_original_record()?;

    // Wait for the private owner to stop while the handle still blocks unlink.
    // The quota owner then completes the physical step without updating the
    // catalog, leaving the durable gap between unlink and acknowledgment.
    tokio::time::timeout_at(deadline.into(), stop_split_service(f, service)).await??;
    let registry = ServiceRegistry::open_saved(&f.control)?;
    ensure!(
        registry.catalog_split_status(operation)?.as_ref() == Some(&interrupted)
            && quota.observe_funding(operation)? == funding,
        "interruption changed the terminal split or the held funding parent"
    );
    drop(hold);
    let permit = registry.catalog_split_funding_terminal(operation)?;
    ensure!(
        Quota::acknowledge_service_funding(root, operation, &permit)?,
        "the original released parent did not settle exactly once"
    );
    require_no_split_funding_parent(&parent)?;
    ensure!(
        registry.catalog_split_status(operation)?.as_ref() == Some(&interrupted),
        "physical parent settlement rewrote the saved catalog receipt"
    );
    ordinary.require_original_record()?;
    drop(registry);

    let service = f.start().await?;
    let interrupted_revision = interrupted
        .finalization
        .as_ref()
        .context("interrupted plain split lost finalization")?
        .revision;
    let request = SplitRecoveryRequest {
        caller: interrupted.request.caller,
        key: key(f, 133).await?,
        operation_id: operation,
        request_digest: interrupted.receipt.request_digest,
        expected_receipt_digest: interrupted.receipt_digest,
        expected_finalization_revision: Some(interrupted_revision),
        action: SplitRecoveryAction::Resume,
    };
    let response = airk_cli::service_runtime::request(
        &f.control,
        ControlMethod::CatalogSplitRecover {
            request: Box::new(request.clone()),
        },
    )
    .await?;
    let ControlResponse::CatalogSplitRecovered { receipt, .. } = response else {
        anyhow::bail!(
            "reopened plain split refused exact acknowledgment resume: {}",
            serde_json::to_string(&response)?
        );
    };
    let SplitRecoveryOutcome::FinalizationAccepted {
        terminal_receipt_digest,
        finalization_revision,
        ..
    } = receipt.outcome
    else {
        anyhow::bail!("reopened plain split did not accept exact finalization");
    };
    ensure!(
        receipt.request == request
            && terminal_receipt_digest == interrupted.receipt_digest
            && finalization_revision == interrupted_revision + 1,
        "reopened plain split changed its committed cutover or resumed more than once"
    );
    Ok((
        service,
        InterruptedFunding {
            resumed_revision: finalization_revision,
            terminal_digest: interrupted.receipt_digest,
            releases: interrupted.receipt.funding_release_receipts,
        },
    ))
}

async fn terminal(
    f: &Fixture,
    operation: Incarnation,
    canceled: bool,
    capture: &mut Option<metrics::Capture>,
    service: &mut OwnedProcess,
    deadline: Instant,
) -> Result<SplitSnapshot> {
    let mut pause_checked_witness = None;
    loop {
        let snapshot = state(f, operation).await?;
        if let Some(witness) =
            snapshot.receipt.jobs.iter().rev().find(|job| {
                job.purpose == airk_core::catalog_split::SplitJobPurpose::OriginalWitness
            })
            && pause_checked_witness != Some(witness.job)
        {
            let registry = ServiceRegistry::open_saved(&f.control)?;
            ensure!(
                registry.job_runs_while_paused(witness.job)?,
                "actual claimed witness would receive paused=true from native controls"
            );
            let progress = airk_cli::service_runtime::request(
                &f.control,
                ControlMethod::Progress {
                    project: snapshot.request.original_registration.binding,
                },
            )
            .await?;
            ensure!(
                matches!(
                    &progress,
                    ControlResponse::Progress {
                        project_paused: Some(true),
                        ..
                    }
                ),
                "explicit witness altered desired original Pause: {}",
                serde_json::to_string(&progress)?
            );
            if let ControlResponse::Progress {
                pending_job: Some(job),
                pending_paused,
                ..
            } = &progress
                && job.id == witness.job
            {
                ensure!(
                    *pending_paused == Some(false),
                    "native Progress marks exact witness paused: {}",
                    serde_json::to_string(&progress)?
                );
            }
            pause_checked_witness = Some(witness.job);
        }
        if let Some(observer) = capture.as_mut() {
            observer.observe(f, service, &snapshot).await?;
        }
        if matches!(snapshot.receipt.state, SplitRunState::NeedsAttention { .. }) {
            // Registry completion precedes the supervisor's one-second status
            // observation and asynchronous private log drain. Retain that
            // failure before fixture Drop; this never retries the native job.
            let diagnostic_deadline = Instant::now() + Duration::from_secs(3);
            while split_raw_failures(f, &snapshot)["retained_bytes"] == 0
                && Instant::now() < diagnostic_deadline
            {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        ensure!(
            !matches!(snapshot.receipt.state, SplitRunState::NeedsAttention { .. })
                && snapshot.receipt.cleanup_attention.is_none()
                && snapshot
                    .finalization
                    .as_ref()
                    .is_none_or(|finalization| finalization.attention.is_none()),
            "native split needs attention: {}; diagnostics:{}",
            serde_json::to_string(&snapshot)?,
            stalled_native_diagnostics(f, &snapshot)
        );
        if snapshot.finalization.as_ref().is_some_and(|finalization| {
            finalization.progress == SplitFinalizationProgress::Complete
        }) {
            ensure!(
                if canceled {
                    matches!(
                        snapshot.receipt.state,
                        SplitRunState::CanceledBeforeFence {
                            cleanup_pending: false
                        }
                    )
                } else {
                    snapshot.receipt.stage == SplitStage::Complete
                },
                "native terminal disposition differs"
            );
            // This fixture has actual native publications. Unlike Store-only
            // receipt fixtures it can exercise the complete checkpoint reader.
            let checkpoint = loop {
                let control = f.control.clone();
                match tokio::task::spawn_blocking(move || {
                    airk_store::service::registry::checkpoint::snapshot(&control)
                })
                .await
                .context("completed split checkpoint reader failed")?
                {
                    Ok(checkpoint) => break checkpoint,
                    Err(error)
                        if airk_store::service::registry::checkpoint::is_read_contention(
                            &error,
                        ) && Instant::now() < deadline =>
                    {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    Err(error) => return Err(error.context("completed native split checkpoint")),
                }
            };
            let evidence = save_replies(
                "completed native split checkpoint",
                &json!({"operation":operation,"split":snapshot,
                    "checkpoint_digest":checkpoint.digest()?,"checkpoint":checkpoint}),
            )?;
            ensure!(
                checkpoint.complete
                    && checkpoint.control == f.control.canonicalize()?
                    && !checkpoint.publications.is_empty()
                    && !checkpoint
                        .unfinished
                        .iter()
                        .any(|work| work.kind.starts_with("catalog_split_final_")),
                "completed split retained active finalization work; complete evidence: {}",
                evidence.display()
            );
            return Ok(snapshot);
        }
        if Instant::now() >= deadline {
            let mut progress = Vec::new();
            for registration in [
                &snapshot.request.original_registration,
                &snapshot.request.destination_registration,
            ] {
                progress.push(
                    match airk_cli::service_runtime::request(
                        &f.control,
                        ControlMethod::Progress {
                            project: registration.binding,
                        },
                    )
                    .await
                    {
                        Ok(value) => serde_json::to_value(value)?,
                        Err(error) => json!({"error":format!("{error:#}")}),
                    },
                );
            }
            anyhow::bail!(
                "native split deadline exceeded: {};progress:{};bounded native diagnostics:{}",
                serde_json::to_string(&snapshot)?,
                json!(progress),
                stalled_native_diagnostics(f, &snapshot)
            );
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Read the original and the split destination after cutover: a fresh window
/// over Project 2 and both Indexes, granted at the current revision when the
/// read starts.
#[cfg(feature = "local-inference")]
fn fresh_grant(f: &mut Fixture, snapshot: &SplitSnapshot) {
    f.session.index_ids = Some(vec![f.indexes[2], snapshot.request.destination.index_id]);
}

#[cfg(feature = "local-inference")]
pub(super) async fn pause_quiescent_original(f: &Fixture, index: usize) -> Result<()> {
    let project = f.registrations[index].binding;
    let sql = Connection::open_with_flags(
        f.control.join("service-1.4.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    sql.busy_timeout(Duration::from_secs(2))?;
    // Progress deliberately reports bounded cached work plus pending jobs. This
    // one read-only SQL statement observes actual Pending/Running and pause in
    // the same metadata snapshot, including a job claimed between observations.
    let counts = || -> Result<(bool, u32, u32)> {
        Ok(sql.query_row("SELECT p.paused,coalesce(sum(j.state='pending'),0),coalesce(sum(j.state='running'),0) FROM projects p LEFT JOIN service_jobs j ON j.project=p.binding AND j.state IN('pending','running') WHERE p.binding=?1 GROUP BY p.paused",
            [project.to_string()],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?)))?)
    };
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut observations = Vec::new();
    for attempt in 0..4 {
        ensure!(
            Instant::now() < deadline,
            "shared90s quiescence budget expired before next explicit attempt: {}",
            json!(observations)
        );
        // These are explicit desired-state changes with observed acknowledgments,
        // never replay of a job mutation or cancellation of ordinary native work.
        fixture_pause(f, index, false).await?;
        let starting =
            airk_cli::service_runtime::request(&f.control, ControlMethod::Progress { project })
                .await?;
        eprintln!(
            "split quiescence attempt {} unpaused: {}",
            attempt + 1,
            serde_json::to_string(&starting)?
        );
        observations.push(serde_json::to_value(starting)?);
        loop {
            let (paused, pending, running) = counts()?;
            ensure!(
                !paused,
                "fixture original pause changed unexpectedly during native drain"
            );
            if pending == 0 && running == 0 {
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "native ordinary-work drain exceeded shared90s budget;attempt:{};pending:{};running:{};observations:{};service:{}",
                attempt + 1,
                pending,
                running,
                json!(observations),
                fs::read_to_string(f.owner.path().join("service.log")).unwrap_or_default()
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let before =
            airk_cli::service_runtime::request(&f.control, ControlMethod::Progress { project })
                .await?;
        fixture_pause(f, index, true).await?;
        let after =
            airk_cli::service_runtime::request(&f.control, ControlMethod::Progress { project })
                .await?;
        let actual = counts()?;
        eprintln!(
            "split quiescence attempt {} pause+recheck atomic={:?};before:{};after:{}",
            attempt + 1,
            actual,
            serde_json::to_string(&before)?,
            serde_json::to_string(&after)?
        );
        observations.push(json!({"atomic":actual,"before":before,"after":after}));
        if actual == (true, 0, 0) && Instant::now() < deadline {
            return Ok(());
        }
        ensure!(
            Instant::now() < deadline,
            "pause raced actual ordinary work and shared90s drain budget expired: {}",
            json!(observations)
        );
        // A real native admission raced Pause. Preserve it, explicitly unpause
        // on the next bounded attempt and let its ordinary owner finish.
    }
    anyhow::bail!(
        "four explicit drain/Pause observations could not establish actual idle ownership: {}",
        json!(observations)
    )
}

#[cfg(feature = "local-inference")]
#[tokio::test]
async fn split_actual_service_provider_cutover_retains_complete_rpc_cli_mcp_evidence() -> Result<()>
{
    provider_cutover(false).await
}
#[cfg(feature = "local-inference")]
#[tokio::test]
async fn split_semantic_ready_destination_has_real_paid_vectors_and_complete_transports()
-> Result<()> {
    provider_cutover(true).await
}
#[cfg(feature = "local-inference")]
#[tokio::test]
async fn post_p14_completed_plain_shared_root_destination_retires_without_changing_original()
-> Result<()> {
    provider_cutover_with_retirement(true, false, false).await
}
#[cfg(all(windows, feature = "local-inference"))]
#[tokio::test]
async fn post_p14_interrupted_plain_funding_acknowledgment_settles_once_after_reopen() -> Result<()>
{
    provider_cutover_with_retirement(true, true, false).await
}
#[cfg(feature = "local-inference")]
async fn provider_cutover(require_semantic_ready: bool) -> Result<()> {
    provider_cutover_with_retirement(false, false, require_semantic_ready).await
}
#[cfg(feature = "local-inference")]
async fn provider_cutover_with_retirement(
    shared: bool,
    interrupt_acknowledgment: bool,
    require_semantic_ready: bool,
) -> Result<()> {
    let mut f = Fixture::with_inference()?;
    f.session.project_ids = vec![f.projects[2]];
    f.session.index_ids = Some(vec![f.indexes[2]]);
    let registration = f.registrations[2].clone();
    let ordinary_credit = shared
        .then(|| {
            super::permanent_trim::deleted_source_recovery::SharedSplitCredit::retain(&registration)
        })
        .transpose()?;
    airk_kernel::Kernel::open_service_collection(
        &registration.root,
        Some(registration.data_root.clone().into()),
        &registration.collection,
    )?
    .configure_vectors(true)?;
    let model = f.owner.path().join("split-model");
    fs::create_dir(&model)?;
    fs::write(
        model.join("vocabulary.json"),
        br#"{"boundaryneedle":[1.0,0.0],"original":[0.0,1.0]}"#,
    )?;
    fs::write(
        model.join("model.json"),
        serde_json::to_vec(&json!({"schema":1,"name":"original-process-split-fixture",
        "license":"Apache-2.0","dimensions":2,"sha256":airk_cli::runtime_pair::digest_file(&model.join("vocabulary.json"))?}))?,
    )?;
    #[cfg(windows)]
    let observer = if interrupt_acknowledgment {
        use airk_ipc::endpoint::{Listener, endpoint};
        Some(Listener::bind(&endpoint(&f.control, "split-ack-fixture")?)?)
    } else {
        None
    };
    #[cfg(windows)]
    let mut _service = if observer.is_some() {
        f.start_with_env(&[("AIRK_TEST_SPLIT_ACK_FIXTURE", "1".into())])
            .await?
    } else {
        f.start().await?
    };
    #[cfg(not(windows))]
    let mut _service = f.start().await?;
    fixture_pause(&f, 2, false).await?;
    fixture_install_model(&f, 2, &model).await?;
    fixture_job(&f, 2, airk_core::service::JobKind::Index)
        .await
        .context("index the original before split cutover")?;
    fixture_job(&f, 2, airk_core::service::JobKind::Vectors)
        .await
        .context("publish the original vectors before split cutover")?;
    pause_quiescent_original(&f, 2).await?;
    // New lifecycle scenario has no historical complete-workload cost claim.
    let mut capture = if shared {
        None
    } else {
        metrics::Capture::start(&mut f, &mut _service, "complete").await?
    };
    let old = f.resolve(&f.session).await?;
    let old_window = f.session_window().await?;
    let mut old_mcp = McpSession::start(&f)?;
    let vector = json!({"query":"boundaryneedle","mode":"vector","limit":8,"max_bytes":8192,"verification":"off","response_mode":"full"});
    let warm = native_read(old.as_ref(), "airk_search", &vector).await?;
    ensure!(
        warm["isError"] != true
            && !body(&warm)?["ranking"]
                .as_array()
                .context("vector ranking absent")?
                .is_empty(),
        "actual native provider did not serve original: {warm}"
    );
    let warm_mcp = open_mcp_read(
        &f,
        "pre-split actual provider open pipe/MCP",
        &mut old_mcp,
        10,
        "airk_search",
        &vector,
    )
    .await?;
    ensure!(
        warm_mcp["result"]["isError"] != true,
        "warm MCP provider refused: {warm_mcp}"
    );
    let ControlResponse::Worker {
        identity: Some(warmed_worker),
        restarting: false,
        ..
    } = airk_cli::service_runtime::request(
        &f.control,
        ControlMethod::Worker {
            project: registration.binding,
        },
    )
    .await?
    else {
        anyhow::bail!("warmed original worker identity missing");
    };
    let ControlResponse::EmbeddingStatus {
        available: true,
        process_id: None,
        loads: 1..,
        provider: Some(warmed_provider),
        ..
    } = airk_cli::service_runtime::request(&f.control, ControlMethod::EmbeddingStatus).await?
    else {
        anyhow::bail!("warmed in-process provider identity missing");
    };
    warmed_provider.validate()?;
    let ControlResponse::Health {
        observation: warmed_health,
    } = airk_cli::service_runtime::request(&f.control, ControlMethod::Health).await?
    else {
        anyhow::bail!("warmed service image identity missing");
    };
    ensure!(
        warmed_worker.project == registration.binding
            && warmed_worker.service == warmed_health.instance
            && warmed_provider.kind == airk_core::inference_provider::ProviderKind::InProcess
            && warmed_provider.admission_open
            && warmed_provider.failure.is_none()
            && warmed_provider.provider.service_instance == warmed_health.instance
            && warmed_provider.provider.approved_execution_sha256
                == warmed_health.executable_sha256.parse()?,
        "warmed provider crossed original worker/service/image identity"
    );
    // The original tiny custom model prewarms a real provider. Semantic-ready
    // destination work deliberately uses the production paired default model,
    // not an unreviewed test model injection or inherited custom-model claim.
    let helper_before = if require_semantic_ready {
        ensure!(
            airk_store::service::model_files::ServiceModelFiles::default_reference(
                &f.control,
                &airk_cli::bundled_assets::default_plan()?,
            )?
            .is_none(),
            "cold semantic split fixture already has an installed default model"
        );
        Some(airk_cli::service_runtime::request(&f.control, ControlMethod::EmbeddingStatus).await?)
    } else {
        None
    };
    let reviewed = draft_with_readiness_at_root(&f, 131, shared, require_semantic_ready).await?;
    ensure!(
        reviewed.request.require_semantic_ready == require_semantic_ready,
        "native draft lost requested readiness"
    );
    if let Some(observer) = capture.as_mut() {
        observer.destination(&f, &reviewed)?;
    }
    // The registry may reach the gate before another control request can
    // run. Read the exact acceptance receipt after releasing that turn.
    let operation = if interrupt_acknowledgment {
        submit_split(&f, &reviewed).await?
    } else {
        accept(&f, &reviewed).await?
    };
    let deadline = Instant::now() + Duration::from_secs(180);
    #[cfg(windows)]
    let interrupted = if let Some(observer) = observer {
        let ordinary = ordinary_credit
            .as_ref()
            .context("missing seeded ordinary credit")?;
        let (reopened, witness) = interrupt_plain_funding_acknowledgment(
            &f, &reviewed, _service, observer, ordinary, deadline,
        )
        .await?;
        _service = reopened;
        Some(witness)
    } else {
        None
    };
    #[cfg(not(windows))]
    ensure!(
        !interrupt_acknowledgment,
        "parent-unlink interruption requires Windows"
    );
    let complete = terminal(&f, operation, false, &mut capture, &mut _service, deadline).await?;
    #[cfg(windows)]
    if let Some(interrupted) = interrupted {
        let finalization = complete
            .finalization
            .as_ref()
            .context("reopened plain split has no finalization proof")?;
        ensure!(
            complete.receipt_digest == interrupted.terminal_digest
                && complete.receipt.funding_release_receipts == interrupted.releases
                && finalization.revision == interrupted.resumed_revision + 2
                && finalization.funding_acknowledged.len() == 1
                && finalization
                    .funding_acknowledged
                    .iter()
                    .eq(interrupted.releases.values()),
            "reopened plain split did not record one exact acknowledgment and completion"
        );
    }
    ensure!(
        ServiceRegistry::open_saved(&f.control)?
            .get(f.registrations[2].binding)?
            .paused,
        "native split changed the original user's Pause setting"
    );
    if require_semantic_ready {
        let build = complete
            .receipt
            .jobs
            .iter()
            .find(|job| job.purpose == airk_core::catalog_split::SplitJobPurpose::DestinationBuild)
            .context("native semantic destination job absent")?;
        let method = ControlMethod::ConfigurationResult { id: build.job };
        let response = airk_cli::service_runtime::request(&f.control, method.clone()).await?;
        ensure!(
            rpc_cli(&f, method).await? == serde_json::to_value(&response)?,
            "CLI reduced actual semantic build result"
        );
        let ControlResponse::Configuration {
            job,
            result: Some(result),
        } = response
        else {
            anyhow::bail!("actual semantic build result missing");
        };
        ensure!(
            job.id == build.job
                && job.project == complete.request.destination_registration.binding
                && job.state == airk_core::service::JobState::Succeeded,
            "semantic result belongs to wrong/unfinished native job"
        );
        let actual: airk_core::catalog_split::SplitJobResult = serde_json::from_value(result)?;
        ensure!(
            actual.operation_id == operation
                && actual.request_digest == complete.receipt.request_digest
                && actual.purpose == airk_core::catalog_split::SplitJobPurpose::DestinationBuild
                && actual.semantic_ready
                && actual.selected_sources > 0
                && actual.publication.is_some()
                && actual.publication == complete.receipt.destination_publication,
            "native semantic destination never qualified actual ready publication: {actual:?}"
        );
        actual.validate_for(&complete.request, &complete.plan)?;
        // Observe only the exact destination's saved descriptor; no model open,
        // source pass or inference is needed to compare opaque asset identities.
        {
            let registration = &complete.request.destination_registration;
            let selected = airk_store::service::collection::Collection::existing(
                Path::new(&registration.data_root),
                &registration.root,
                &registration.collection,
            )?
            .select()?;
            let scope = selected
                .store
                .current_scope(&registration.root, &registration.collection)?
                .context("semantic destination current scope absent")?;
            let read = selected.store.current_read(&scope)?;
            let token = read.token()?;
            let publication = airk_core::identity::RevisionToken {
                incarnation: token.incarnation,
                generation: token.sequence,
                revision: token.digest,
            };
            ensure!(
                Some(publication) == actual.publication,
                "saved model descriptor does not belong to the accepted semantic destination publication"
            );
            let model = read
                .collection_state()?
                .context("semantic destination config absent")?
                .configuration
                .model
                .context("ready destination model descriptor absent")?;
            model.validate()?;
            let expected = airk_cli::bundled_assets::default_plan()?;
            ensure!(
                model.local_set() == expected.local_set(),
                "semantic destination saved model assets/pipeline differ from the paired default; actual={model:?};expected={expected:?}"
            );
        }
        let helper_after =
            airk_cli::service_runtime::request(&f.control, ControlMethod::EmbeddingStatus).await?;
        ensure!(
            matches!(
                &helper_after,
                ControlResponse::EmbeddingStatus {
                    available: true,
                    process_id: None,
                    provider: Some(airk_core::inference_provider::ProviderStatus {
                        kind: airk_core::inference_provider::ProviderKind::InProcess,
                        ..
                    }),
                    worker: Some(_),
                    loads: 1..,
                    ..
                }
            ),
            "in-process provider not observed; before={};after={}",
            serde_json::to_string(&helper_before)?,
            serde_json::to_string(&helper_after)?
        );
        // Loads/forwards are observations, not guessed exact inference counts.
    }
    let removal = complete
        .receipt
        .jobs
        .iter()
        .find(|job| job.purpose == airk_core::catalog_split::SplitJobPurpose::OriginalRemoval)
        .context("real original removal child absent")?;
    let response = airk_cli::service_runtime::request(
        &f.control,
        ControlMethod::CatalogReceipt {
            caller: removal.caller,
            key: removal.key.clone(),
        },
    )
    .await?;
    let ControlResponse::CatalogReceipt {
        fence: Some(airk_core::catalog_fences::FenceObservation::Applied(fence)),
        ..
    } = response
    else {
        anyhow::bail!(
            "native original fence receipt absent: {}",
            serde_json::to_string(&response)?
        );
    };
    fence.validate()?;
    let obligation = fence
        .proof
        .worker_obligation
        .as_ref()
        .context("real original worker census absent")?;
    ensure!(
        obligation.backing == registration.binding
            && obligation.workers.contains(&warmed_worker)
            && obligation
                .providers
                .iter()
                .any(|provider| provider.worker == warmed_worker
                    && matches!(&provider.history,
            airk_core::catalog_fences::WorkerProviderHistory::InProcess { generations,.. }
                if generations.contains(&warmed_provider.provider.provider_generation))),
        "real provider-bearing original worker was not captured by native cutover: {obligation:?}"
    );
    ensure!(
        complete.receipt.funding_release_receipts.len() == if shared { 1 } else { 2 }
            && complete
                .finalization
                .as_ref()
                .context("native finalization absent")?
                .funding_acknowledged
                .len()
                == if shared { 1 } else { 2 },
        "actual native roots were not acknowledged"
    );
    // A restarted owner has no old window to renew. Without a restart the
    // restrictive cutover revokes the old selection on the same owner.
    if interrupt_acknowledgment {
        let response = airk_cli::service_runtime::request(
            &f.control,
            ControlMethod::ToolsCall {
                tool: "airk_search".into(),
                selection: old_window.tool_selection(),
                arguments: vector
                    .as_object()
                    .context("split search arguments")?
                    .clone(),
                response_mode: airk_core::service::ToolResponseMode::Full,
                usage_client: airk_core::usage::ClientFamily::Unknown,
                read_attempt: None,
            },
        )
        .await?;
        ensure!(
            matches!(&response, ControlResponse::Failure { code } if code == "window_unknown"),
            "reopened split owner accepted an old window or returned a different refusal: {}",
            serde_json::to_string(&response)?
        );
    } else if let Some(old_reply) =
        old_authority_reply(old.as_ref(), "airk_search", &vector).await?
    {
        scope_refusal(&old_reply, &old_window)?;
    }
    old.close();
    old.shutdown().await?;
    drop(old_mcp);
    for method in [
        ControlMethod::CatalogSplitStatus {
            operation_id: operation,
        },
        ControlMethod::CatalogSplitReceipt {
            caller: reviewed.request.caller,
            key: reviewed.request.key.clone(),
        },
        ControlMethod::CatalogSplitRecoveryReceipt {
            operation_id: operation,
            caller: reviewed.request.caller,
            key: key(&f, 132).await?,
        },
    ] {
        let response = airk_cli::service_runtime::request(&f.control, method.clone()).await?;
        ensure!(
            rpc_cli(&f, method).await? == serde_json::to_value(response)?,
            "actual CLI management result lost fields"
        );
    }
    fresh_grant(&mut f, &complete);
    let backend = f.resolve(&f.session).await?;
    let mut mcp = McpSession::start(&f)?;
    if require_semantic_ready {
        let destination = complete.request.destination.index_id;
        let args = json!({"query":"boundaryneedle","mode":"vector","limit":8,"max_bytes":16384,"verification":"off","response_mode":"full","project_ids":[f.projects[2]],"index_ids":[destination],"member_availability":"require"});
        let native = native_read(backend.as_ref(), "airk_search", &args).await?;
        let cli = f.cli("airk_search", &args).await?;
        let wire = open_mcp_read(
            &f,
            "actual paid semantic destination open pipe/MCP",
            &mut mcp,
            19,
            "airk_search",
            &args,
        )
        .await?;
        let result = semantic_positive_body(&native, destination, "semantic destination native")?;
        let cli_result = semantic_positive_body(&cli, destination, "semantic destination CLI")?;
        // U110: the destination named alone is a single-index open read: its
        // body is the index's own result, not a combined member wrapper.
        ensure!(
            wire["result"]["isError"] != true,
            "semantic destination MCP refused: {wire}"
        );
        let mcp_result = body(&wire["result"])?;
        let ranking = result["ranking"]
            .as_array()
            .context("semantic destination ranking absent")?;
        ensure!(
            !ranking.is_empty(),
            "ready destination produced no actual vector evidence"
        );
        for row in ranking {
            let origin = airk_core::combined_reads::materialize_ranked_origin(&result, row)?;
            ensure!(
                origin.index_id == destination
                    && origin.project_ids == vec![f.projects[2]]
                    && origin.source_relative_path.starts_with("api/"),
                "semantic destination origin/scope changed"
            );
        }
        assert_parity("actual paid semantic destination CLI", &result, &cli_result)?;
        ensure!(
            mcp_result["hits"]
                .as_array()
                .is_some_and(|hits| !hits.is_empty()),
            "ready destination produced no MCP vector evidence: {mcp_result}"
        );
    }
    for (tool, args) in [
        (
            "airk_list_files",
            json!({"prefix":"","limit":16,"max_bytes":16384,"response_mode":"full"}),
        ),
        ("airk_status", json!({"response_mode":"full"})),
        (
            "airk_search",
            json!({"query":"boundaryneedle","mode":"lexical","limit":16,"max_bytes":16384,"verification":"off","response_mode":"full"}),
        ),
    ] {
        let native = native_read(backend.as_ref(), tool, &args).await?;
        ensure!(
            native["isError"] != true,
            "post-split evidence refused: {native}"
        );
        let cli = f.cli(tool, &args).await?;
        let mcp_reply = open_mcp_read(
            &f,
            &format!("post-split {tool} open pipe/MCP"),
            &mut mcp,
            20,
            tool,
            &args,
        )
        .await?;
        ensure!(
            cli["isError"] != true && mcp_reply["result"]["isError"] != true,
            "parity transport returned an error instead of evidence: CLI={cli};MCP={mcp_reply}"
        );
        let native_body = body(&native)?;
        let members = native_body["members"]
            .as_array()
            .context("native member census absent")?;
        let ids = members
            .iter()
            .map(|member| serde_json::from_value::<IndexId>(member["index_id"].clone()))
            .collect::<std::result::Result<std::collections::BTreeSet<_>, _>>()?;
        ensure!(
            members.len() == 2
                && ids
                    == std::collections::BTreeSet::from([
                        f.indexes[2],
                        complete.request.destination.index_id
                    ]),
            "native combined result omitted/added a selected member"
        );
        assert_parity("post-split full CLI", &body(&native)?, &body(&cli)?)?;
        if tool == "airk_list_files" {
            let body = body(&native)?;
            let mut partition = std::collections::BTreeMap::new();
            for member in body["members"]
                .as_array()
                .context("combined member census absent")?
            {
                let result = member_body(&body, member)?;
                let paths = result["paths"].as_array().context("native paths absent")?;
                let index: IndexId = serde_json::from_value(member["index_id"].clone())?;
                ensure!(
                    result["truncated"] == false,
                    "native partition census truncated"
                );
                partition.insert(
                    index,
                    paths
                        .iter()
                        .map(|path| path.as_str().context("nontext path").map(str::to_owned))
                        .collect::<Result<std::collections::BTreeSet<_>>>()?,
                );
                let destination =
                    result["collection"] == complete.request.destination_registration.collection;
                ensure!(
                    paths.len() == if destination { 1 } else { 3 }
                        && paths.iter().all(|path| path
                            .as_str()
                            .is_some_and(|path| path.starts_with("api/") == destination)),
                    "independent native partition returned wrong files: {result}"
                );
            }
            let original = &partition[&f.indexes[2]];
            let destination = &partition[&complete.request.destination.index_id];
            ensure!(
                original.len() == 3
                    && destination.len() == 1
                    && original.is_disjoint(destination)
                    && original
                        .union(destination)
                        .cloned()
                        .collect::<std::collections::BTreeSet<_>>()
                        == std::collections::BTreeSet::from([
                            "api/policy.md".into(),
                            "impl/policy.md".into(),
                            "private/policy.md".into(),
                            "api-other/policy.md".into()
                        ]),
                "actual partition lost or duplicated an original path"
            );
        }
        if tool == "airk_search" {
            let result = body(&native)?;
            let ranking = result["ranking"]
                .as_array()
                .context("native ranking absent")?;
            ensure!(
                !ranking.is_empty(),
                "native split search returned no evidence"
            );
            for ranked in ranking {
                let origin = airk_core::combined_reads::materialize_ranked_origin(&result, ranked)?;
                let destination = origin.index_id == complete.request.destination.index_id;
                let source = SourceRootId::from_identity(Incarnation::from_bytes([52; 16]));
                let expected = if destination {
                    *complete
                        .request
                        .destination
                        .source_ids
                        .get(&source)
                        .context("destination source remap absent")?
                } else {
                    source
                };
                ensure!(
                    origin.source_root_id == expected
                        && origin.project_ids == vec![f.projects[2]]
                        && origin.source_relative_path.starts_with("api/") == destination,
                    "native split origin changed original location or selected Project"
                );
            }
        }
    }
    for (index, path) in [
        (f.indexes[2], "impl/policy.md"),
        (complete.request.destination.index_id, "api/policy.md"),
    ] {
        let args = json!({"path":path,"project_ids":[f.projects[2]],"index_ids":[index],"verification":"off","response_mode":"full"});
        let native = native_read(backend.as_ref(), "airk_file_info", &args).await?;
        let cli = f.cli("airk_file_info", &args).await?;
        let reply = open_mcp_read(
            &f,
            "split source location open pipe/MCP",
            &mut mcp,
            21,
            "airk_file_info",
            &args,
        )
        .await?;
        ensure!(
            native["isError"] != true
                && cli["isError"] != true
                && reply["result"]["isError"] != true,
            "native source-location proof refused for {index}/{path}: native={native};CLI={cli};MCP={reply}"
        );
        let result = body(&native)?;
        let members = result["members"]
            .as_array()
            .context("file info members absent")?;
        ensure!(
            members.len() == 1 && members[0]["index_id"] == json!(index),
            "file-info scope changed"
        );
        let member = member_body(&result, &members[0])?;
        ensure!(
            member["source"]["root"] == f.registrations[2].root
                && member["source"]["relative_path"] == path
                && member["read"]["original_root"] == f.registrations[2].root
                && member["path"] == path,
            "split changed exported original native source coordinates: {member}"
        );
        assert_parity("split source location CLI", &result, &body(&cli)?)?;
    }
    backend.close();
    backend.shutdown().await?;
    drop(mcp);
    f.assert_sources_unchanged()?;
    if let Some(observer) = capture.take() {
        observer.finish(&f, &mut _service, &complete).await?;
    }
    if let Some(ordinary_credit) = ordinary_credit {
        let mut service = Some(_service);
        super::permanent_trim::deleted_source_recovery::retire_completed_destination(
            &mut f,
            &mut service,
            &complete,
            &ordinary_credit,
        )
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn split_actual_service_cancel_has_exact_receipt_without_affecting_healthy_index()
-> Result<()> {
    let mut f = Fixture::new(true)?;
    let mut _service = f.start().await?;
    let mut capture = metrics::Capture::start(&mut f, &mut _service, "cancel").await?;
    let reviewed = draft(&f, 141).await?;
    if let Some(observer) = capture.as_mut() {
        observer.destination(&f, &reviewed)?;
    }
    // This actual exclusive owner exists before the destination registration.
    // Native worker startup acquires this lease before admitting/claiming work.
    // Shared protected setup needs the same real owner, so it remains reserved
    // metadata until this test releases its lease after exact cancellation ACK.
    let held_destination = ProjectLease::acquire(
        &f.control,
        reviewed.request.destination_registration.binding,
    )?;
    let operation = accept(&f, &reviewed).await?;
    let deadline = Instant::now() + Duration::from_secs(90);
    let snapshot = loop {
        let snapshot = state(&f, operation).await?;
        if let Some(observer) = capture.as_mut() {
            observer.observe(&f, &mut _service, &snapshot).await?;
        }
        ensure!(
            !matches!(snapshot.receipt.state, SplitRunState::NeedsAttention { .. }),
            "split preparation needs attention under actual held owner: {}",
            serde_json::to_string(&snapshot)?
        );
        // Shared protected setup also owns this exact ProjectLease. Thus the
        // truthful stable cancellation milestone is Accepted after reservation,
        // before any physical destination, funding or worker job exists.
        if snapshot.receipt.stage == SplitStage::Accepted && snapshot.receipt.revision.get() > 1 {
            ensure!(
                snapshot.receipt.destination_storage.is_none()
                    && snapshot.receipt.capacity_receipt.is_none()
                    && snapshot.receipt.funding_receipts.is_empty()
                    && snapshot.receipt.jobs.is_empty(),
                "held setup owner did not preserve metadata-only cancellation boundary"
            );
            let mut registry = ServiceRegistry::open_saved(&f.control)?;
            let detail = registry.catalog_detail(
                &airk_core::catalog_management::CatalogEntity::Index {
                    id: snapshot.request.destination.index_id,
                },
                None,
            )?;
            ensure!(
                detail.item.is_some(),
                "destination reservation not retained"
            );
            break snapshot;
        }
        ensure!(
            snapshot.receipt.stage == SplitStage::Accepted && Instant::now() < deadline,
            "real held-owner Accepted reservation not reached: {}; bounded native diagnostics:{}",
            serde_json::to_string(&snapshot)?,
            stalled_native_diagnostics(&f, &snapshot)
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    };
    let request = SplitRecoveryRequest {
        caller: reviewed.request.caller,
        key: key(&f, 142).await?,
        operation_id: operation,
        request_digest: snapshot.receipt.request_digest,
        expected_receipt_digest: snapshot.receipt_digest,
        expected_finalization_revision: None,
        action: SplitRecoveryAction::Cancel,
    };
    let response: ControlResponse = serde_json::from_value(
        rpc_cli(
            &f,
            ControlMethod::CatalogSplitRecover {
                request: Box::new(request.clone()),
            },
        )
        .await?,
    )?;
    let ControlResponse::CatalogSplitRecovered { receipt, .. } = response else {
        anyhow::bail!(
            "native cancellation refused: {}",
            serde_json::to_string(&response)?
        );
    };
    ensure!(
        matches!(
            receipt.outcome,
            SplitRecoveryOutcome::CancelBeforeFenceAccepted { .. }
        ),
        "cancel did not retain accepted cleanup"
    );
    drop(held_destination);
    let completed_cancel = terminal(
        &f,
        operation,
        true,
        &mut capture,
        &mut _service,
        Instant::now() + Duration::from_secs(180),
    )
    .await?;
    let response = airk_cli::service_runtime::request(
        &f.control,
        ControlMethod::CatalogSplitRecoveryReceipt {
            operation_id: operation,
            caller: request.caller,
            key: request.key,
        },
    )
    .await?;
    ensure!(
        matches!(response, ControlResponse::CatalogSplitRecoveryReceipt { receipt: Some(ref saved), .. } if **saved == *receipt),
        "native immutable cancellation acknowledgment changed during cleanup"
    );
    let backend = f.resolve(&f.session).await?;
    let healthy = native_read(backend.as_ref(),"airk_search",&json!({"query":"boundaryneedle","mode":"lexical","limit":8,"max_bytes":8192,"verification":"off"})).await?;
    ensure!(
        healthy["isError"] != true,
        "unrelated healthy indexes were poisoned by split cancellation"
    );
    backend.close();
    backend.shutdown().await?;
    f.assert_sources_unchanged()?;
    if let Some(observer) = capture.take() {
        observer
            .finish(&f, &mut _service, &completed_cancel)
            .await?;
    }
    Ok(())
}
