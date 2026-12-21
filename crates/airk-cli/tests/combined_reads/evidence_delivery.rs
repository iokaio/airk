// SPDX-License-Identifier: Apache-2.0
//! T07 B5: what the one `EvidenceRead` executor delivers when something
//! changes after the members answered and before the first protected byte.
//!
//! The disposable I4 service parks every evidence read between the fitted
//! reply and its delivery checks (`EVIDENCE_DELIVERY_GATE_ENV`). Each case
//! reads real folders through a real worker, changes one binding while the
//! reply waits, then releases it. Expectations are the contract's: a changed
//! availability record or a lost grant leaves only the fixed, evidence-free
//! `scoped_read_unavailable`, also where a member refused instead of answering;
//! a publication that replaces the one that was read changes nothing of the
//! reply, which names the older one; a budget spent by setup is
//! `read_attempt_expired`. The fixture: group 2 holds folder 2 whole, and `wb_probe` is defined in folders
//! 0 and 2.
use super::{
    super::*,
    evidence_scenarios::{PAGES, location, publish, set_rules, tree},
};
use airk_core::{
    evidence_read::{EvidenceReadError, EvidenceReadReply, EvidenceReadRequest},
    index_catalog::CatalogRevision,
    read_scope::EvidenceBase,
};
use std::future::Future;

/// The service's delivery gate, in the fixture's private directory.
pub(super) struct Gate {
    directory: PathBuf,
}

impl Gate {
    pub(super) fn new(fixture: &Fixture) -> Result<Self> {
        let directory = fixture.owner.path().join("evidence-delivery-gate");
        fs::create_dir(&directory)?;
        Ok(Self { directory })
    }

    pub(super) fn env(&self) -> Result<(&'static str, String)> {
        Ok((
            airk_service::service_runtime::EVIDENCE_DELIVERY_GATE_ENV,
            self.directory
                .to_str()
                .context("gate directory is not UTF-8")?
                .into(),
        ))
    }

    fn parked(&self) -> bool {
        self.directory.join("parked").exists()
    }

    /// Wait until a read is parked, by its own deadline.
    async fn wait_parked(&self) -> Result<()> {
        let until = Instant::now() + Duration::from_secs(60);
        while !self.parked() {
            ensure!(
                Instant::now() < until,
                "no evidence read parked at the gate"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Ok(())
    }

    /// Run `read` to the gate, apply `change` while it is parked, release it
    /// and return what it delivered.
    pub(super) async fn across<T: serde::Serialize>(
        &self,
        read: impl Future<Output = Result<T>>,
        change: impl Future<Output = Result<()>>,
    ) -> Result<T> {
        let mut read = std::pin::pin!(read);
        tokio::select! {
            parked = self.wait_parked() => parked?,
            ended = &mut read => anyhow::bail!(
                "the read ended before the gate: {}",
                serde_json::to_string(&ended?)?
            ),
        }
        let (delivered, ()) = tokio::try_join!(read, async {
            change.await?;
            fs::write(self.directory.join("release"), b"release")?;
            Ok(())
        })?;
        Ok(delivered)
    }

    /// Hold each read that starts now at `step`, until the guard goes.
    pub(super) fn hold(&self, step: &str) -> Result<Held> {
        self.hold_what(step, "hold")
    }

    /// Hold each question of a map for this folder, until the guard goes.
    pub(super) fn hold_folder(&self, folder: IndexId) -> Result<Held> {
        self.hold_what("member", &folder.to_string())
    }

    fn hold_what(&self, step: &str, what: &str) -> Result<Held> {
        let hold = self.directory.join(format!("hold-{step}"));
        fs::write(&hold, what)?;
        Ok(Held {
            hold,
            reached: self.directory.join(step),
        })
    }

    /// Run `read` to `step`, apply `change` while it is held there, let it go
    /// on and return what it delivered.
    async fn at<T>(
        &self,
        step: &str,
        read: impl Future<Output = Result<T>>,
        change: impl Future<Output = Result<()>>,
    ) -> Result<T> {
        let held = self.hold(step)?;
        let (delivered, ()) = tokio::try_join!(read, async {
            held.wait().await?;
            change.await?;
            drop(held);
            Ok(())
        })?;
        Ok(delivered)
    }

    /// A read with nothing changed at the gate.
    pub(super) async fn through<T: serde::Serialize>(
        &self,
        read: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        self.across(read, async { Ok(()) }).await
    }
}

pub(super) struct Held {
    hold: PathBuf,
    reached: PathBuf,
}

impl Held {
    /// The time that its own deadline left the read that reached the hold.
    fn left(&self) -> Option<Duration> {
        let left = fs::read_to_string(&self.reached).ok()?;
        left.parse().ok().map(Duration::from_millis)
    }

    /// Wait until a read is held, by its own deadline.
    pub(super) async fn wait(&self) -> Result<Duration> {
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(left) = self.left() {
                return Ok(left);
            }
            ensure!(
                Instant::now() < until,
                "no read reached {}",
                self.hold.display()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.reached);
        let _ = fs::remove_file(&self.hold);
    }
}

/// One native `EvidenceRead` over the protected pipe, as the owner.
pub(super) async fn evidence(
    fixture: &Fixture,
    base: EvidenceBase,
    operation: Value,
    budget: Duration,
) -> Result<std::result::Result<EvidenceReadReply, EvidenceReadError>> {
    ask(
        fixture,
        json!({"base": base, "operation": operation}),
        budget,
    )
    .await
}

/// [`evidence`] with every other request field written out. A document read is
/// refused a longer attempt than its own, so no caller asks for one.
pub(super) async fn ask(
    fixture: &Fixture,
    mut request: Value,
    budget: Duration,
) -> Result<std::result::Result<EvidenceReadReply, EvidenceReadError>> {
    request["usage_client"] = json!(airk_core::usage::ClientFamily::Unknown);
    let tool = if request["operation"]["op"] == "read" {
        "read_document"
    } else {
        "find_code"
    };
    let longest = airk_core::read_attempt::read_budget_for_tool(tool);
    request["read_attempt"] = attempt(budget.min(longest))?;
    match crate::common::registry::request(
        &fixture.control,
        ControlMethod::EvidenceRead {
            request: Box::new(serde_json::from_value::<EvidenceReadRequest>(request)?),
        },
    )
    .await?
    {
        ControlResponse::EvidenceRead { reply } => Ok(Ok(*reply)),
        ControlResponse::EvidenceReadFailed { error } => Ok(Err(*error)),
        other => anyhow::bail!(
            "unexpected evidence response: {}",
            serde_json::to_value(&other)?
        ),
    }
}

/// The deadline of one call that starts now.
pub(super) fn attempt(budget: Duration) -> Result<Value> {
    let context = airk_mcp::read_attempt::ReadAttemptContext::new(
        std::time::Instant::now() + budget,
        Default::default(),
    );
    Ok(serde_json::to_value(airk_host::read_attempt::encode(
        &context,
        Incarnation::from_bytes([0x5b; 16]),
    )?)?)
}

fn probe() -> Value {
    json!({"op":"search","input":{"query":"wb_probe","kind":"definition"}})
}

/// The code of a tool reply's refusal, in the tool or the transport shape,
/// after checking that it carries no evidence.
fn tool_refusal(answer: &std::result::Result<Value, Value>) -> String {
    match answer {
        Ok(reply) => {
            assert_eq!(reply["isError"], true, "{reply}");
            let body = &reply["structuredContent"];
            assert!(body.get("result").is_none(), "{reply}");
            assert!(body.get("status").is_none(), "{reply}");
            body["error"]["code"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        }
        Err(refused) => refusal_code(refused),
    }
}

fn found_in(reply: &Value) -> Vec<Value> {
    reply["structuredContent"]["status"]["members"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|member| member["index_id"].clone())
        .collect()
}

/// Apply one catalog operation through the owner's preview and apply. Each
/// operation of a test needs its own `request` number.
pub(super) async fn apply(
    fixture: &Fixture,
    request: u8,
    operation: airk_core::catalog_management::CatalogOperation,
) -> Result<()> {
    use airk_core::{catalog_management::CatalogRequest, service::RequestKey};
    let clock = pipe::clock(&fixture.control).await?;
    let ControlResponse::RequestEpoch { namespace, epoch } =
        crate::common::registry::request(&fixture.control, ControlMethod::RequestEpoch).await?
    else {
        anyhow::bail!("fixture request epoch unavailable")
    };
    let request = CatalogRequest {
        caller: Incarnation::from_bytes([0x5c; 16]),
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([request; 16]),
        },
        expected_catalog_revision: clock.revision,
        operation,
    };
    let previewed = crate::common::registry::request(
        &fixture.control,
        ControlMethod::CatalogPreview {
            request: request.clone(),
        },
    )
    .await?;
    let ControlResponse::CatalogPreview { preview_digest, .. } = previewed else {
        anyhow::bail!(
            "catalog operation did not preview: {}",
            serde_json::to_value(&previewed)?
        )
    };
    let applied = crate::common::registry::request(
        &fixture.control,
        ControlMethod::CatalogApply {
            request,
            preview_digest,
        },
    )
    .await?;
    ensure!(
        matches!(applied, ControlResponse::CatalogApplied { .. }),
        "catalog operation was not applied: {}",
        serde_json::to_value(&applied)?
    );
    Ok(())
}

/// B5: a batch that is published between the member's answer and delivery leaves
/// the reply whole, and it names the publication that was read. A window grant
/// released, or an availability record changed, at the same moment leaves only
/// the fixed refusal.
#[tokio::test]
async fn a_waiting_answer_survives_a_new_publication_and_not_the_loss_of_access() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let (folders, groups) = (&fixture.indexes, &fixture.projects);
    let folder2 = EvidenceBase::Named {
        name: folders[2].to_string(),
    };
    let long = Duration::from_secs(60);

    // Owner over the pipe: unchanged, then the folder's next batch.
    let unchanged = gate
        .through(evidence(&fixture, folder2.clone(), probe(), long))
        .await?
        .map_err(|error| anyhow::anyhow!("unchanged read refused: {error:?}"))?;
    let publications = &unchanged.context.publications;
    assert_eq!(publications.len(), 1, "{publications:?}");
    assert_eq!(publications[0].index_id, folders[2]);
    let moved = gate
        .across(evidence(&fixture, folder2.clone(), probe(), long), async {
            let path = Path::new(&fixture.registrations[2].root).join("api/probe.rs");
            let mut edited = fs::read(&path)?;
            edited.extend_from_slice(b"\n// A new publication while the reply waits.\n");
            fs::write(&path, edited)?;
            fixture_pause(&fixture, 2, false).await?;
            fixture_job(&fixture, 2, airk_core::service::JobKind::Index).await?;
            fixture_pause(&fixture, 2, true).await
        })
        .await?
        .map_err(|error| anyhow::anyhow!("a published batch refused the answer: {error:?}"))?;
    assert_eq!(moved.context, unchanged.context);
    assert_eq!(
        serde_json::to_value(&moved.result)?,
        serde_json::to_value(&unchanged.result)?
    );
    let after = gate
        .through(evidence(&fixture, folder2.clone(), probe(), long))
        .await?
        .map_err(|error| anyhow::anyhow!("read after the move refused: {error:?}"))?;
    assert_ne!(
        after.context.publications, unchanged.context.publications,
        "the next read names the new publication"
    );

    // Window: unchanged, then the grant is released while the reply waits.
    let find = json!({"query":"wb_probe","kind":"definition"});
    let window = pipe::open_window(
        &fixture.control,
        "delivery gate",
        vec![folders[0], folders[2]],
        vec![groups[0], groups[2]],
    )
    .await?;
    let read = gate
        .through(find_via(&fixture, window.tool_selection(), find.clone()))
        .await?
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    assert_eq!(found_in(&read), vec![json!(folders[0]), json!(folders[2])]);
    let released = gate
        .across(
            find_via(&fixture, window.tool_selection(), find.clone()),
            async {
                ensure!(matches!(
                    crate::common::registry::request_for_instance(
                        &fixture.control,
                        ControlMethod::WindowScopeRelease {
                            window_id: window.window_id,
                            lease: window.lease.clone(),
                        },
                        window.service_instance,
                    )
                    .await?,
                    ControlResponse::WindowScopeReleased {}
                ));
                Ok(())
            },
        )
        .await?;
    assert_eq!(tool_refusal(&released), "scoped_read_unavailable");

    // Agent (open route): unchanged, then folder 2's availability record.
    let open = open_selection(&[&folders[2].to_string()], &[]);
    let opened = gate
        .through(pipe_read(&fixture, open.clone(), "find_code", &find))
        .await?
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    assert_eq!(found_in(&opened), vec![json!(folders[2])]);
    let unavailable = gate
        .across(pipe_read(&fixture, open, "find_code", &find), async {
            apply(
                &fixture,
                1,
                airk_core::catalog_management::CatalogOperation::SetAgentAvailability {
                    id: folders[2],
                    expected_revision: Some(CatalogRevision::INITIAL),
                    enabled: false,
                    exclusions: Vec::new(),
                },
            )
            .await
        })
        .await?;
    assert_eq!(tool_refusal(&unavailable), "scoped_read_unavailable");
    assert!(!gate.parked(), "every parked read was released");
    Ok(())
}

/// The typed, retryable expiry and nothing about any evidence.
fn expired(error: &EvidenceReadError) {
    assert_eq!(error.code, "read_attempt_expired", "{error:?}");
    assert!(error.retryable, "{error:?}");
    assert_eq!(error.retry_after_ms, None, "{error:?}");
    assert!(
        error.details.is_none() && error.context.is_none(),
        "{error:?}"
    );
}

/// The read's own limit ends it while its scope is set up, long before the
/// call's attempt would, and it never reaches delivery. The next read is whole.
#[tokio::test]
async fn a_read_held_in_setup_ends_at_its_own_time_limit() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let request = |time_ms: u64| {
        json!({
            "base": {"kind":"named","name":fixture.indexes[2]},
            "operation": probe(),
            "limits": {"time_ms":time_ms},
        })
    };
    let attempt = Duration::from_secs(60);
    let held = gate.hold("setup")?;
    let started = Instant::now();
    let error = ask(&fixture, request(10_000), attempt)
        .await?
        .err()
        .context("a read held in its setup was answered")?;
    expired(&error);
    let elapsed = started.elapsed();
    assert!(
        held.left().is_some(),
        "the read ended before its setup was held"
    );
    assert!(
        (Duration::from_secs(10)..attempt).contains(&elapsed),
        "the read ended after {elapsed:?}"
    );
    assert!(!gate.parked(), "an expired read reached delivery");
    drop(held);
    let whole = gate
        .through(ask(&fixture, request(30_000), attempt))
        .await?
        .map_err(|error| anyhow::anyhow!("the next read was refused: {error:?}"))?;
    assert_eq!(whole.context.publications.len(), 1);
    Ok(())
}

/// An attempt that was over when it arrived is the same typed refusal, written
/// by the service itself. The raw exchange keeps the client's own deadline out.
#[tokio::test]
async fn an_attempt_that_arrives_expired_is_the_services_typed_refusal() -> Result<()> {
    use airk_cli::local_ipc;
    use airk_core::service::{ControlRequest, PROTOCOL_VERSION};
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let exchange = async |attempt: Value| -> Result<ControlResponse> {
        let mut stream =
            local_ipc::connect(&local_ipc::endpoint(&fixture.control, "control")?).await?;
        local_ipc::write_message(
            &mut stream,
            &ControlRequest {
                protocol: PROTOCOL_VERSION,
                expected_instance: None,
                method: ControlMethod::EvidenceRead {
                    request: Box::new(serde_json::from_value::<EvidenceReadRequest>(json!({
                        "base": {"kind":"named","name":fixture.indexes[2]},
                        "operation": probe(),
                        "usage_client": airk_core::usage::ClientFamily::Unknown,
                        "read_attempt": attempt,
                    }))?),
                },
            },
            Duration::from_secs(10),
        )
        .await?;
        local_ipc::read_message(&mut stream, Duration::from_secs(10))
            .await?
            .context("the service closed the pipe without a reply")
    };
    let mut over = attempt(Duration::from_secs(1))?;
    over["expires_monotonic_ns"] = json!(1);
    over["remaining_ns"] = json!(1);
    let ControlResponse::EvidenceReadFailed { error } = exchange(over).await? else {
        anyhow::bail!("an expired attempt was not refused in the typed form");
    };
    expired(&error);
    // Clock fields that no client of this version writes are a bad request.
    let mut malformed = attempt(Duration::from_secs(1))?;
    malformed["schema"] = json!(2);
    let ControlResponse::EvidenceReadFailed { error } = exchange(malformed).await? else {
        anyhow::bail!("a malformed attempt was not refused in the typed form");
    };
    assert_eq!(error.code, "invalid_arguments", "{error:?}");
    assert!(error.context.is_none(), "{error:?}");
    assert!(!gate.parked(), "a refused attempt reached delivery");
    Ok(())
}

/// A refusal is decided from evidence too. One that a member gave describes the
/// published tree that it examined and names that publication, also when the
/// location appears before delivery. The loss of the agent's access replaces it
/// with the fixed refusal.
#[tokio::test]
async fn a_refusal_describes_the_publication_it_was_decided_from() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    publish(&fixture, 2, &PAGES).await?;
    let long = Duration::from_secs(60);
    let absent = json!({
        "base": {"kind":"named","name":fixture.indexes[2]},
        "locations": {"include":[{"mode":"subtree","at":{"path":"later"}}]},
        "operation": {"op":"search","input":{"query":"wb_later","kind":"definition"}},
    });
    let refused = gate
        .through(ask(&fixture, absent.clone(), long))
        .await?
        .err()
        .context("a missing location was read")?;
    assert_eq!(refused.code, "location_not_found", "{refused:?}");
    let context = refused.context.context("the refusal names its context")?;
    assert_eq!(context.publications.len(), 1);
    assert_eq!(context.publications[0].index_id, fixture.indexes[2]);
    assert!(context.publications[0].revision.is_some());
    // The location appears while the refusal waits.
    let overtaken = gate
        .across(ask(&fixture, absent.clone(), long), async {
            publish(
                &fixture,
                2,
                &[("later/new.rs", "pub fn wb_later() -> i32 { 1 }\n")],
            )
            .await
        })
        .await?;
    let overtaken = overtaken
        .err()
        .context("a missing location was read from its publication")?;
    assert_eq!(overtaken.code, "location_not_found", "{overtaken:?}");
    assert_eq!(overtaken.context, Some(context));
    gate.through(ask(&fixture, absent, long))
        .await?
        .map_err(|error| anyhow::anyhow!("the new location was refused: {error:?}"))?;

    // An agent's page token of an earlier publication: stale while the folder
    // is available, and nothing at all once it is not.
    let open = open_selection(&[&fixture.indexes[2].to_string()], &[]);
    let mut find = json!({"query":"wb_page","kind":"definition","limit":1});
    let first = gate
        .through(pipe_read(&fixture, open.clone(), "find_code", &find))
        .await?
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;
    find["continuation"] = first["structuredContent"]["continuation"].clone();
    ensure!(find["continuation"].is_string(), "{first}");
    publish(&fixture, 2, &[("later/notes.md", "A new publication.\n")]).await?;
    let stale = gate
        .through(pipe_read(&fixture, open.clone(), "find_code", &find))
        .await?;
    assert_eq!(tool_refusal(&stale), "stale_continuation");
    let withdrawn = gate
        .across(pipe_read(&fixture, open, "find_code", &find), async {
            apply(
                &fixture,
                1,
                airk_core::catalog_management::CatalogOperation::SetAgentAvailability {
                    id: fixture.indexes[2],
                    expected_revision: Some(CatalogRevision::INITIAL),
                    enabled: false,
                    exclusions: Vec::new(),
                },
            )
            .await
        })
        .await?;
    // The agent's lease ended with the change, so the outer writer refuses, in
    // the pipe's own form and with nothing beside the code.
    assert_eq!(
        withdrawn.err().context("a tool reply outlived its lease")?,
        json!({"status":"failure","code":"scoped_read_unavailable"})
    );
    Ok(())
}

/// What a resumed read names is compared with what each member answered from.
/// A publication that moves before any member is opened leaves only that change:
/// neither a page nor a refusal that was decided from the new publication.
#[tokio::test]
async fn a_publication_that_moves_before_its_member_opens_refuses_the_named_context() -> Result<()>
{
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let long = Duration::from_secs(60);
    let plan = [("docs/plan.md", "# Plan\n\nSettle on Friday.\n")];
    publish(&fixture, 2, &PAGES).await?;
    publish(&fixture, 2, &plan).await?;
    let folder = json!({"kind":"named","name":fixture.indexes[2]});
    let found = |answer: std::result::Result<EvidenceReadReply, EvidenceReadError>| {
        answer.map_err(|error| anyhow::anyhow!("a read was refused: {error:?}"))
    };
    // Each operation once, then again with the context that it answered in.
    // The last two are refused by their member once the paths are gone.
    let search = json!({
        "base": folder,
        "operation": {"op":"search","input":{"query":"wb_page","kind":"definition","limit":32}},
    });
    let located = json!({
        "base": folder,
        "locations": {"include":[{"mode":"subtree","at":{"path":"svc"}}]},
        "operation": {"op":"search","input":{"query":"wb_page","kind":"definition"}},
    });
    let document = json!({
        "base": folder,
        "operation": {"op":"read","input":{"path":"docs/plan.md"}},
    });
    let named = async |request: &Value| -> Result<(Value, EvidenceReadReply)> {
        let first = found(gate.through(ask(&fixture, request.clone(), long)).await?)?;
        let mut again = request.clone();
        again["context"] = serde_json::to_value(&first.context)?;
        Ok((again, first))
    };
    let resumed = async |request: &Value, change| {
        gate.through(gate.at("members", ask(&fixture, request.clone(), long), change))
            .await
    };
    let (fixture, root) = (&fixture, Path::new(&fixture.registrations[2].root));
    for (request, removed) in [
        (search, None),
        (located, Some("svc/page_c.rs")),
        (document, Some("docs/plan.md")),
    ] {
        let (again, first) = named(&request).await?;
        // The control: the hold itself changes nothing.
        let nothing: std::pin::Pin<Box<dyn Future<Output = Result<()>>>> =
            Box::pin(async { Ok(()) });
        let same = found(resumed(&again, nothing).await?)?;
        assert_eq!(
            serde_json::to_value(&same.result)?,
            serde_json::to_value(&first.result)?,
            "{request}"
        );
        assert_eq!(same.context, first.context, "{request}");

        let change: std::pin::Pin<Box<dyn Future<Output = Result<()>>>> = Box::pin(async move {
            if let Some(path) = removed {
                fs::remove_file(root.join(path))?;
            }
            publish(
                fixture,
                2,
                &[(
                    "api/moved.rs",
                    &format!(
                        "pub fn wb_moved() -> usize {{ {} }}\n",
                        removed.map_or(0, str::len)
                    ),
                )],
            )
            .await
        });
        let error = resumed(&again, change)
            .await?
            .err()
            .with_context(|| format!("a moved publication answered {request}"))?;
        assert_eq!(error.code, "read_context_changed", "{request}: {error:?}");
        assert_eq!(
            serde_json::to_value(&error.details)?,
            json!({"kind":"changed","what":"publication"}),
            "{request}"
        );
        // It names what is published now, which the next read answers in.
        let now = error.context.context("the refusal names its context")?;
        assert_eq!(now.scope, first.context.scope, "{request}");
        assert_eq!(now.publications.len(), 1, "{request}");
        assert_ne!(now.publications, first.context.publications, "{request}");
        assert!(now.publications[0].revision.is_some(), "{request}");
    }
    Ok(())
}

/// A folder that had no publication in the named context and has its first one
/// now is a change, while the read runs and before it.
#[tokio::test]
async fn a_first_publication_refuses_the_context_that_had_none() -> Result<()> {
    // Folder 1 is registered and never indexed.
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let long = Duration::from_secs(60);
    let mut request = json!({
        "base": {"kind":"named","name":fixture.projects[0]},
        "operation": probe(),
    });
    let first = gate
        .through(ask(&fixture, request.clone(), long))
        .await?
        .map_err(|error| anyhow::anyhow!("the first read was refused: {error:?}"))?;
    let unread: Vec<_> = first
        .context
        .publications
        .iter()
        .filter(|publication| publication.revision.is_none())
        .map(|publication| publication.index_id)
        .collect();
    assert_eq!(unread, [fixture.indexes[1]]);
    request["context"] = serde_json::to_value(&first.context)?;
    // Still unread: the same context answers again.
    let same = gate
        .through(ask(&fixture, request.clone(), long))
        .await?
        .map_err(|error| anyhow::anyhow!("an unchanged context was refused: {error:?}"))?;
    assert_eq!(same.context, first.context);
    let read = gate.at("members", ask(&fixture, request.clone(), long), async {
        publish(
            &fixture,
            1,
            &[("api/first.rs", "pub fn wb_first() -> i32 { 1 }\n")],
        )
        .await
    });
    let during = gate.through(read).await?;
    let after = gate.through(ask(&fixture, request, long)).await?;
    for answer in [during, after] {
        let error = answer
            .err()
            .context("a first publication was not noticed")?;
        assert_eq!(error.code, "read_context_changed", "{error:?}");
        let context = error.context.context("the refusal names its context")?;
        assert!(
            context
                .publications
                .iter()
                .all(|publication| publication.revision.is_some()),
            "{context:?}"
        );
    }
    Ok(())
}

/// A bare path is resolved by asking each folder that could hold it, and the
/// read is bound to the folder that it reads. A search names both folders; the
/// read that goes on with its context ignores the other one, whatever that
/// folder publishes, and is refused once its own folder has moved.
#[tokio::test]
async fn a_read_is_bound_to_the_folder_that_it_reads() -> Result<()> {
    // The two folders of group 0, both read whole.
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let long = Duration::from_secs(60);
    let [one, two, ..] = fixture.indexes[..] else {
        anyhow::bail!("two fixture folders")
    };
    let pair = "pub fn wb_pair() -> i32 { 1 }\n";
    publish(
        &fixture,
        0,
        &[("api/first.md", "First.\n"), ("api/a.rs", pair)],
    )
    .await?;
    publish(
        &fixture,
        1,
        &[("api/second.md", "Second.\n"), ("api/b.rs", pair)],
    )
    .await?;
    let group = fixture.projects[0];
    let find = json!({"op":"search","input":{"query":"wb_pair","kind":"definition"}});
    let read = json!({"op":"read","input":{"path":"api/second.md"}});
    let owned = async |operation: &Value, context: Option<&Value>| -> Result<_> {
        let mut request = json!({
            "base": {"kind":"named","name":group},
            "operation": operation,
        });
        if let Some(context) = context {
            request["context"] = context.clone();
        }
        Ok(match gate.through(ask(&fixture, request, long)).await? {
            Ok(reply) => Ok(serde_json::to_value(&reply.context)?),
            Err(error) => Err(error.code),
        })
    };
    let named = |context: &Value| -> Vec<Value> {
        context["publications"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|publication| publication["index_id"].clone())
            .collect()
    };
    let changed = Err("read_context_changed".to_owned());
    let mut both = vec![json!(one), json!(two)];
    both.sort_by_key(ToString::to_string);
    let searched = owned(&find, None).await?.map_err(anyhow::Error::msg)?;
    assert_eq!(named(&searched), both);
    let first = owned(&read, Some(&searched))
        .await?
        .map_err(anyhow::Error::msg)?;
    assert_eq!(named(&first), [json!(two)]);
    // A search that goes on from the read binds the other folder now.
    assert_eq!(owned(&find, Some(&first)).await?, Ok(searched.clone()));
    publish(&fixture, 0, &[("api/first.md", "First again.\n")]).await?;
    assert_eq!(owned(&read, Some(&searched)).await?, Ok(first.clone()));
    assert_eq!(owned(&find, Some(&searched)).await?, changed);
    // A name that neither folder holds is about no folder, so its absence is the
    // answer. The same name in one folder is about that one.
    let absent = json!({"op":"read","input":{"path":"api/none.md"}});
    let named_absent = json!({"op":"read","input":{"folder":two,"path":"api/none.md"}});
    let missing = Err("location_not_found".to_owned());
    let now = owned(&find, None).await?.map_err(anyhow::Error::msg)?;
    assert_eq!(owned(&absent, Some(&now)).await?, missing);
    assert_eq!(owned(&named_absent, Some(&now)).await?, missing);
    publish(&fixture, 1, &[("api/second.md", "Second again.\n")]).await?;
    assert_eq!(owned(&read, Some(&searched)).await?, changed);
    assert_eq!(owned(&absent, Some(&now)).await?, missing);
    assert_eq!(owned(&named_absent, Some(&now)).await?, changed);

    // An agent's Find carries the context. Its Read tool has none, and answers
    // in the same places.
    let agent = async |tool: &str, arguments: Value| -> Result<_> {
        let open = open_selection(&[], &[&group.to_string()]);
        let reply = gate
            .through(pipe_read(&fixture, open, tool, &arguments))
            .await?
            .map_err(|refused| anyhow::anyhow!("{refused}"))?;
        let body = &reply["structuredContent"];
        Ok(match body["error"]["code"].as_str() {
            Some(code) => Err(code.to_owned()),
            None => Ok(body["context"].clone()),
        })
    };
    let find_from = |context: &Value| {
        let mut arguments = find["input"].clone();
        arguments["context"] = context.clone();
        agent("find_code", arguments)
    };
    let read_now = || agent("read_document", read["input"].clone());
    let searched = agent("find_code", find["input"].clone())
        .await?
        .map_err(anyhow::Error::msg)?;
    assert_eq!(named(&searched), both);
    assert!(read_now().await?.is_ok());
    // Folder 2 alone, as a reply that named only it would leave the caller.
    let mut own = searched.clone();
    if let Some(publications) = own["publications"].as_array_mut() {
        publications.retain(|publication| publication["index_id"] == json!(two));
    }
    assert_eq!(named(&own), [json!(two)]);
    assert_eq!(find_from(&own).await?, Ok(searched.clone()));
    publish(&fixture, 0, &[("api/first.md", "First, third time.\n")]).await?;
    assert!(read_now().await?.is_ok());
    assert_eq!(find_from(&searched).await?, changed);
    assert!(find_from(&own).await?.is_ok());
    publish(&fixture, 1, &[("api/second.md", "Second, third time.\n")]).await?;
    assert_eq!(find_from(&own).await?, changed);

    // Folder 0 publishes before delivery: the page and the refusal both stand
    // for what was asked.
    let bare = |path: &str| {
        json!({
            "base": {"kind":"named","name":group},
            "operation": {"op":"read","input":{"path":path}},
        })
    };
    let page = gate
        .across(ask(&fixture, bare("api/second.md"), long), async {
            publish(&fixture, 0, &[("api/first.md", "One.\n")]).await
        })
        .await?;
    page.map_err(|error| anyhow::anyhow!("a unique path was refused: {error:?}"))?;
    let missing = gate
        .across(ask(&fixture, bare("api/third.md"), long), async {
            publish(&fixture, 0, &[("api/third.md", "Three.\n")]).await
        })
        .await?
        .err()
        .context("a missing path was read")?;
    assert_eq!(missing.code, "location_not_found", "{missing:?}");

    // In both folders now, so the caller has to say which.
    publish(&fixture, 0, &[("api/second.md", "The other one.\n")]).await?;
    let ambiguous = gate
        .through(ask(&fixture, bare("api/second.md"), long))
        .await?
        .err()
        .context("an ambiguous path was read")?;
    assert_eq!(ambiguous.code, "location_folder_required", "{ambiguous:?}");
    Ok(())
}

/// The folder tree's refusal describes the published tree that was examined, so
/// it stands when the location appears before delivery. A change of the catalog
/// leaves only the fixed refusal, and so does a location that is missing where
/// nothing is published, because its first publication may bring it.
#[tokio::test]
async fn a_folder_trees_refusal_describes_the_tree_that_it_examined() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let absent = json!({
        "base": {"kind":"named","name":fixture.indexes[2]},
        "locations": {"include":[{"mode":"subtree","at":{"path":"later"}}]},
        "input": {"depth":2,"limit":100},
    });
    let refused = |answer: std::result::Result<_, String>| -> Result<String> {
        answer.err().context("a tree was delivered")
    };
    let fixed = "scoped_read_unavailable";
    let unchanged = gate
        .at("tree", tree(&fixture, absent.clone()), async { Ok(()) })
        .await?;
    assert_eq!(refused(unchanged)?, "location_not_found");
    let catalog = gate
        .at("tree", tree(&fixture, absent.clone()), async {
            set_rules(
                &fixture,
                1,
                2,
                &[(2, "", airk_core::group_rules::RuleMode::Subtree)],
            )
            .await
        })
        .await?;
    assert_eq!(refused(catalog)?, fixed);
    let appeared = gate
        .at("tree", tree(&fixture, absent.clone()), async {
            publish(&fixture, 2, &[("later/new.md", "It is here now.\n")]).await
        })
        .await?;
    assert_eq!(refused(appeared)?, "location_not_found");
    tree(&fixture, absent)
        .await?
        .map_err(|code| anyhow::anyhow!("the new location was refused: {code}"))?;
    // Folder 1 had no publication when it answered.
    let first = json!({
        "base": {"kind":"named","name":fixture.indexes[1]},
        "locations": {"include":[{"mode":"subtree","at":{"path":"api"}}]},
        "input": {"depth":2,"limit":100},
    });
    let published = gate
        .at("tree", tree(&fixture, first.clone()), async {
            publish(&fixture, 1, &[("api/first.md", "The first one.\n")]).await
        })
        .await?;
    assert_eq!(refused(published)?, fixed);
    tree(&fixture, first)
        .await?
        .map_err(|code| anyhow::anyhow!("the first publication was refused: {code}"))?;
    Ok(())
}

/// A window's Find and Read have one deadline from their admission to the last
/// byte: the operation's own. One that spends it before its grant is resolved is
/// the typed expiry, while the client still waits for the reply.
#[tokio::test]
async fn a_windows_admission_counts_towards_its_operations_time_limit() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let window = pipe::open_window(
        &fixture.control,
        "one deadline",
        vec![fixture.indexes[2]],
        vec![fixture.projects[2]],
    )
    .await?;
    // Find: 120 s, and not the 125 s that its transport may take. The scope's
    // setup has what the admission left of it, and not a new allowance.
    let admission = gate.hold("window")?;
    let setup = gate.hold("setup")?;
    let find = json!({"query":"wb_probe","kind":"definition"});
    let read = gate.through(find_via(&fixture, window.tool_selection(), find));
    let (read, ()) = tokio::try_join!(read, async {
        let left = admission.wait().await?;
        assert!(left <= Duration::from_secs(120), "{left:?}");
        drop(admission);
        assert!(setup.wait().await? <= left);
        drop(setup);
        Ok(())
    })?;
    read.map_err(|refused| anyhow::anyhow!("{refused}"))?;

    // Read: 5 s, all of it spent in the admission.
    let admission = gate.hold("window")?;
    let started = Instant::now();
    let response = crate::common::registry::request(
        &fixture.control,
        ControlMethod::ToolsCall {
            tool: "read_document".into(),
            arguments: json!({"path":"docs/plan.md"})
                .as_object()
                .cloned()
                .unwrap_or_default(),
            selection: window.tool_selection(),
            response_mode: airk_core::service::ToolResponseMode::Full,
            usage_client: airk_core::usage::ClientFamily::Unknown,
            read_attempt: None,
        },
    )
    .await?;
    let elapsed = started.elapsed();
    assert!(admission.left().is_some(), "the read was never held");
    assert!(elapsed >= Duration::from_secs(5), "{elapsed:?}");
    let ControlResponse::ToolResult { result } = response else {
        anyhow::bail!("an expired read was not refused in the tool's form");
    };
    let error: EvidenceReadError =
        serde_json::from_value(result["structuredContent"]["error"].clone())?;
    expired(&error);
    assert_eq!(result["isError"], true, "{result}");
    assert!(!gate.parked(), "an expired read reached delivery");
    Ok(())
}

/// One native Admin session over the protected pipe, with a grant of folder 2.
struct Admin<'a> {
    fixture: &'a Fixture,
    session: airk_core::native_admin::NativeAdminSessionSecret,
}

impl<'a> Admin<'a> {
    /// What each call allows: far beyond the 5 seconds of a Read.
    const ALLOWED: Duration = Duration::from_secs(60);

    fn deadline() -> Result<u64> {
        airk_process::monotonic::now_ns()?
            .checked_add(u64::try_from(Self::ALLOWED.as_nanos())?)
            .context("Admin deadline")
    }

    /// One request that waits as long as its call allows, as the Admin client
    /// does.
    async fn request(&self, method: ControlMethod) -> Result<ControlResponse> {
        airk_ipc::control::request_once_before(
            &self.fixture.control,
            method,
            env!("CARGO_PKG_VERSION"),
            None,
            tokio::time::Instant::now() + Self::ALLOWED,
        )
        .await
    }

    async fn open(fixture: &'a Fixture) -> Result<Self> {
        let opened = crate::common::registry::request(
            &fixture.control,
            ControlMethod::AdminNativeOpen {
                deadline_ns: Self::deadline()?,
            },
        )
        .await?;
        let ControlResponse::AdminNativeOpened { session, .. } = opened else {
            anyhow::bail!("no native Admin session");
        };
        let admin = Self { fixture, session };
        let ControlResponse::Health { observation } =
            crate::common::registry::request(&fixture.control, ControlMethod::Health).await?
        else {
            anyhow::bail!("fixture health unavailable");
        };
        let clock = observation.catalog_clock.context("fixture catalog clock")?;
        let selection = json!({"namespace":clock.namespace,
            "expected_catalog_revision":clock.revision,
            "index_ids":[fixture.indexes[2]],"project_ids":[fixture.projects[2]]});
        let grant = json!({"admin_scope_grant":{"selection":selection}});
        let granted = admin.call(1, "search.select_scope", grant).await?;
        let granted: Value = serde_json::from_slice(&granted.data)?;
        ensure!(
            granted["result"]["status"] == "admin_scope_granted",
            "{granted}"
        );
        Ok(admin)
    }

    fn id(id: u8) -> airk_core::identity::Incarnation {
        airk_core::identity::Incarnation::from_bytes([id; 16])
    }

    /// The first chunk of an operation's reply, as the client receives it.
    async fn call(
        &self,
        id: u8,
        operation: &str,
        body: Value,
    ) -> Result<airk_core::native_admin::NativeAdminChunk> {
        let method = ControlMethod::AdminNativeCall {
            session: self.session.clone(),
            request_id: Self::id(id),
            operation: operation.into(),
            body: serde_json::value::RawValue::from_string(body.to_string())?,
            deadline_ns: Self::deadline()?,
        };
        match self.request(method).await? {
            ControlResponse::AdminNativeChunk { chunk } => {
                chunk.validate()?;
                Ok(chunk)
            }
            other => anyhow::bail!("Admin refused: {}", serde_json::to_string(&other)?),
        }
    }

    async fn read_plan(&self, id: u8) -> Result<airk_core::native_admin::NativeAdminChunk> {
        let body = json!({"tools_call":{"tool":"read_document",
            "arguments":{"path":"docs/plan.md","detail":true},"selection":"admin",
            "response_mode":"full","usage_client":"unknown"}});
        self.call(id, "search.call", body).await
    }

    /// The rest of a reply whose first chunk arrived, as the tool result.
    async fn finish(
        &self,
        id: u8,
        first: airk_core::native_admin::NativeAdminChunk,
    ) -> Result<Value> {
        let (mut bytes, mut done) = (first.data, first.done);
        while !done {
            let ControlResponse::AdminNativeChunk { chunk } =
                self.next(id, bytes.len() as u64).await?
            else {
                anyhow::bail!("the started reply ended");
            };
            chunk.validate()?;
            bytes.extend_from_slice(&chunk.data);
            done = chunk.done;
        }
        let mut reply: Value = serde_json::from_slice(&bytes)?;
        Ok(reply["result"]["result"].take())
    }

    /// The next chunk of a reply, or whatever ended it.
    async fn next(&self, id: u8, offset: u64) -> Result<ControlResponse> {
        self.request(ControlMethod::AdminNativeRead {
            session: self.session.clone(),
            request_id: Self::id(id),
            offset,
        })
        .await
    }
}

/// A Read through native Admin ends at its own 5 seconds, although its Admin
/// call has a minute. Before the first byte the client gets the typed expiry in
/// the Admin reply; a reply that has started stops, and nothing replaces it.
#[tokio::test]
async fn an_admin_read_ends_at_its_own_limit_as_its_expiry_or_not_at_all() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let long: String = (1..=12_000)
        .map(|line| format!("Line {line} of the \"settlement plan\".\n"))
        .collect();
    publish(&fixture, 2, &[("docs/plan.md", &long)]).await?;
    let admin = Admin::open(&fixture).await?;

    let held = gate.hold("chunk")?;
    let expiry = gate.through(admin.read_plan(2)).await?;
    let left = held.left().context("the first chunk was never held")?;
    assert!(left <= Duration::from_secs(5), "{left:?}");
    drop(held);
    assert!(expiry.done, "an expiry is one whole reply");
    let reply: Value = serde_json::from_slice(&expiry.data)?;
    let result = &reply["result"]["result"];
    assert_eq!(result["isError"], true, "{reply}");
    let body = &result["structuredContent"];
    expired(&serde_json::from_value(body["error"].clone())?);
    assert_eq!(body.as_object().map(|body| body.len()), Some(1), "{reply}");
    assert!(!reply.to_string().contains("settlement"), "{reply}");

    // The same Read, started in time and then held at its second chunk. The
    // detailed reply carries its text twice, which one chunk does not hold.
    let first = gate.through(admin.read_plan(3)).await?;
    assert!(
        !first.done,
        "the reply needs a second chunk: {}",
        String::from_utf8_lossy(&first.data)
    );
    let held = gate.hold("chunk")?;
    let next = admin.next(3, first.data.len() as u64).await;
    assert!(held.left().is_some(), "the second chunk was never held");
    drop(held);
    assert!(next.is_err(), "a stopped reply was replaced");
    // Its place is free, and the next call is answered.
    let again = gate.through(admin.read_plan(4)).await?;
    assert_eq!((again.http_status, again.done), (200, false));
    Ok(())
}

/// The writer lock of one folder's index, taken as a scan takes it.
fn writer(fixture: &Fixture, folder: usize) -> Result<airk_store::WriterLock> {
    let project = &fixture.registrations[folder];
    airk_store::service::collection::Collection::existing(
        Path::new(&project.data_root),
        &project.root,
        &project.collection,
    )?
    .selected_store()?
    .lock()
}

/// While a writer holds an index that has a complete publication, Find, Read
/// and the folder tree answer from it, the first time and with its context.
#[tokio::test]
async fn reads_answer_from_the_publication_while_a_writer_holds_the_index() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    publish(&fixture, 2, &PAGES).await?;
    publish(&fixture, 2, &[("docs/plan.md", "Settle on Friday.\n")]).await?;
    let long = Duration::from_secs(60);
    let base = json!({"kind":"named","name":fixture.indexes[2]});
    let find = json!({"base": base, "operation": probe()});
    let read = json!({
        "base": base,
        "operation": {"op":"read","input":{"path":"docs/plan.md"}},
    });
    let answered = async |request: &Value| {
        gate.through(ask(&fixture, request.clone(), long))
            .await?
            .map_err(|error| anyhow::anyhow!("{request} was refused: {error:?}"))
    };
    let published = answered(&find).await?.context;
    let held = writer(&fixture, 2)?;
    ensure!(writer(&fixture, 2).is_err(), "the index has no writer");
    for request in [&find, &read] {
        assert_eq!(answered(request).await?.context, published, "{request}");
        let mut again = request.clone();
        again["context"] = serde_json::to_value(&published)?;
        assert_eq!(answered(&again).await?.context, published, "{again}");
    }
    let shown = tree(
        &fixture,
        json!({"base": base, "input": {"depth":2,"limit":100}}),
    )
    .await?
    .map_err(|code| anyhow::anyhow!("the tree was refused: {code}"))?;
    let members: Vec<_> = shown
        .status
        .members
        .iter()
        .map(|member| (member.index_id, Some(member.revision)))
        .collect();
    assert_eq!(
        members,
        [(fixture.indexes[2], published.publications[0].revision)]
    );
    drop(held);
    Ok(())
}

/// Two replies of one folder are written at the same time, and a scan of it
/// starts and publishes between their writes, so it got its writer lock. Both
/// replies arrive whole and name the publication that they were read from. A
/// change of the catalog at the same moment ends a started reply.
#[tokio::test]
async fn started_replies_arrive_whole_while_a_scan_publishes() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    // Long signatures, so that one Find needs more than one 64 KiB chunk.
    let inputs: String = (0..48)
        .map(|n| format!("settlement_argument_{n}: Vec<Option<String>>, "))
        .collect();
    let many: String = (0..32)
        .map(|n| format!("pub mod m{n} {{ pub fn wb_many({inputs}) {{}} }}\n"))
        .collect();
    publish(&fixture, 2, &[("api/many.rs", &many)]).await?;
    let before = gate
        .through(ask(
            &fixture,
            json!({"base":{"kind":"named","name":fixture.indexes[2]},"operation":probe()}),
            Duration::from_secs(60),
        ))
        .await?
        .map_err(|error| anyhow::anyhow!("the fixture read was refused: {error:?}"))?;
    let read = json!(before.context.publications);
    let admin = Admin::open(&fixture).await?;
    let find = json!({"tools_call":{"tool":"find_code",
        "arguments":{"query":"wb_many","kind":"definition","limit":32,"detail":true},
        "selection":"admin","response_mode":"full","usage_client":"unknown"}});
    let started = async |id: u8| -> Result<airk_core::native_admin::NativeAdminChunk> {
        let first = gate
            .through(admin.call(id, "search.call", find.clone()))
            .await?;
        ensure!(
            !first.done,
            "the reply needs a second chunk: {}",
            String::from_utf8_lossy(&first.data)
        );
        Ok(first)
    };
    let (one, two) = (started(2).await?, started(3).await?);
    publish(
        &fixture,
        2,
        &[("api/late.rs", "pub fn wb_many() -> i32 { 1 }\n")],
    )
    .await?;
    let mut whole = Vec::new();
    for (id, first) in [(2, one), (3, two)] {
        let mut result = admin.finish(id, first).await?;
        assert_ne!(result["isError"], true, "{result}");
        whole.push(result["structuredContent"].take());
    }
    for body in &whole {
        assert_eq!(body["context"]["publications"], read);
        assert_eq!(body["result"], whole[0]["result"]);
        assert!(!body["result"].to_string().contains("api/late.rs"));
    }

    let third = started(4).await?;
    set_rules(
        &fixture,
        1,
        2,
        &[(2, "", airk_core::group_rules::RuleMode::Subtree)],
    )
    .await?;
    let next = admin.next(4, third.data.len() as u64).await;
    ensure!(
        !matches!(next, Ok(ControlResponse::AdminNativeChunk { .. })),
        "a reply went on after its access was lost"
    );
    Ok(())
}

/// Scan one folder and publish it, without the job of the service that saves
/// afterwards what the folder's groups and agents need reviewed.
async fn scan(fixture: &Fixture, folder: usize) -> Result<()> {
    let project = fixture.registrations[folder].clone();
    tokio::task::spawn_blocking(move || {
        airk_kernel::Kernel::open_service_collection(
            Path::new(&project.root),
            Some(PathBuf::from(&project.data_root)),
            &project.collection,
        )?
        .index()
        .map(drop)
    })
    .await?
}

/// An agent hears of an unsupported format only while it may read the whole
/// folder. A waiting refusal of that kind gives way when access changes, and
/// once something is withheld the file is refused like one that does not exist.
#[tokio::test]
async fn an_agents_format_refusal_ends_with_its_access_to_the_whole_folder() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    publish(
        &fixture,
        2,
        &[
            ("open/report.pdf", "%PDF-1.4\n"),
            ("private/plan.md", "# Plan\n"),
        ],
    )
    .await?;
    let read = |path: &str| {
        let open = open_selection(&[&fixture.indexes[2].to_string()], &[]);
        let arguments = json!({ "path": path });
        let fixture = &fixture;
        async move { pipe_read(fixture, open, "read_document", &arguments).await }
    };
    let named = gate.through(read("open/report.pdf")).await?;
    assert_eq!(tool_refusal(&named), "unsupported_format");
    let withheld = gate
        .across(read("open/report.pdf"), async {
            apply(
                &fixture,
                1,
                airk_core::catalog_management::CatalogOperation::SetAgentAvailability {
                    id: fixture.indexes[2],
                    expected_revision: Some(CatalogRevision::INITIAL),
                    enabled: true,
                    exclusions: vec![location(&fixture, 2, "private")],
                },
            )
            .await
        })
        .await?;
    assert_eq!(tool_refusal(&withheld), "scoped_read_unavailable");
    // These carry no evidence, so they never reach the gate.
    let after = read("open/report.pdf").await?;
    let absent = read("open/absent.pdf").await?;
    assert_eq!(tool_refusal(&after), "scoped_read_unavailable");
    assert_eq!(after, absent);
    let error = after
        .as_ref()
        .ok()
        .and_then(|reply| reply["structuredContent"]["error"].as_object())
        .context("a typed refusal")?;
    let mut keys: Vec<_> = error.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["code", "message", "retryable"]);
    Ok(())
}

/// An agent's answer waits for delivery. A scan that publishes with the same
/// access leaves it whole. When the directory that the owner excluded is
/// renamed, the agent may read nothing of the folder until that is reviewed,
/// and a waiting answer is refused although the review is not saved yet and the
/// policy's own fence has not moved.
#[tokio::test]
async fn a_renamed_exclusion_refuses_a_waiting_answer_before_its_review_is_saved() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let page = "pub fn wb_page() -> i32 { 1 }\n";
    publish(
        &fixture,
        2,
        &[("open/page.rs", page), ("private/page.rs", page)],
    )
    .await?;
    apply(
        &fixture,
        1,
        airk_core::catalog_management::CatalogOperation::SetAgentAvailability {
            id: fixture.indexes[2],
            expected_revision: Some(CatalogRevision::INITIAL),
            enabled: true,
            exclusions: vec![location(&fixture, 2, "private")],
        },
    )
    .await?;
    let query = json!({"query":"wb_page","kind":"definition"});
    let find = || {
        let open = open_selection(&[&fixture.indexes[2].to_string()], &[]);
        pipe_read(&fixture, open, "find_code", &query)
    };
    let policy = || -> Result<_> {
        let mut saved =
            airk_store::service::registry::ServiceRegistry::open_saved(&fixture.control)?;
        airk_store::service::registry::catalog::look::look_here(&mut saved, |saved| {
            saved.agent_availability_snapshot()
        })
    };
    let first = gate
        .through(find())
        .await?
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;
    let found = &first["structuredContent"];
    assert_eq!(
        found["result"]["output"]["total"],
        json!({"kind":"exact","count":1}),
        "{first}"
    );
    let same = gate
        .across(find(), publish(&fixture, 2, &[("open/later.rs", page)]))
        .await?
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;
    let body = &same["structuredContent"];
    assert_eq!(body["context"], found["context"], "{same}");
    assert_eq!(body["result"], found["result"], "{same}");

    let admitted = policy()?;
    let renamed = gate
        .across(find(), async {
            let root = Path::new(&fixture.registrations[2].root);
            fs::rename(root.join("private"), root.join("hidden"))?;
            scan(&fixture, 2).await
        })
        .await?;
    let shown = gate
        .through(evidence(
            &fixture,
            EvidenceBase::Named {
                name: fixture.indexes[2].to_string(),
            },
            json!({"op":"search","input":{"query":"wb_page","kind":"definition","order":"path"}}),
            Duration::from_secs(60),
        ))
        .await?
        .map_err(|error| anyhow::anyhow!("the owner's read was refused: {error:?}"))?;
    let shown = serde_json::to_string(&shown.result)?;
    assert!(
        shown.contains("hidden/page.rs"),
        "the scan published: {shown}"
    );
    let now = policy()?;
    assert_eq!(now.revision, admitted.revision, "the review was saved");
    assert!(admitted.folder(fixture.indexes[2]).is_some());
    assert!(now.folder(fixture.indexes[2]).is_none());
    assert_eq!(tool_refusal(&renamed), "scoped_read_unavailable");
    Ok(())
}
