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

#[tokio::test]
async fn missing_exclusions_blocked_group_leaves_pages_saving_and_searching_available() -> Result<()>
{
    let fixture = Fixture::new(true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let id = fixture.indexes[2].to_string();
    let exclude = format!("{id}:private");
    let name = "Reading group";
    reviewed(
        &fixture,
        &[
            "group",
            "create",
            name,
            "--member",
            &id,
            "--exclude-path",
            &exclude,
        ],
    )
    .await?;
    let args = ["group", "show", name, "--json"];
    let before = common::ctl::data(&public(&fixture, &args).await?)?;
    let project: QueryProjectId = serde_json::from_value(before["group"]["id"].clone())?;
    let revision = pipe::clock(&fixture.control).await?.revision;
    let input = surface_closure::page_request(revision, project);
    let before = common::registry::request(&fixture.control, input.clone()).await?;
    let ControlResponse::CatalogPage { page: baseline, .. } = before else {
        anyhow::bail!("fixture membership page missing");
    };

    let root = Path::new(&fixture.registrations[2].root);
    fs::rename(root.join("private"), root.join("renamed"))?;
    let (listener, hold) = gate.rendezvous_at("group-exclusion").await?;
    let read = || common::registry::request(&fixture.control, input.clone());
    let (first, accepted) = tokio::join!(
        read(),
        tokio::time::timeout(Duration::from_secs(2), listener.accept())
    );
    let (blocked, _) = accepted??;
    let second = read().await?;
    for (position, response) in [first?, second].into_iter().enumerate() {
        let ControlResponse::CatalogPage { page, .. } = response else {
            anyhow::bail!("group lookup {} was refused", position + 1);
        };
        assert_eq!(serde_json::to_vec(&page)?, serde_json::to_vec(&baseline)?);
    }

    let scope = project.to_string();
    let result = gate
        .through(common::native::owner_evidence(
            &fixture.control,
            &scope,
            json!({"op":"search","input":{"query":"boundaryneedle"}}),
            None,
            None,
        ))
        .await?;
    let answer = result.map_err(|error| anyhow::anyhow!("group search refused: {error:?}"))?;
    assert_eq!(answer.status.members.len(), 1);
    reviewed(
        &fixture,
        &["group", "create", "Second reading group", "--member", &id],
    )
    .await?;
    let added = common::ctl::data(
        &public(
            &fixture,
            &["group", "show", "Second reading group", "--json"],
        )
        .await?,
    )?;
    assert_eq!(
        added["members"]
            .as_array()
            .context("saved group membership")?
            .len(),
        1
    );

    drop(hold);
    drop(blocked);
    fs::rename(root.join("renamed"), root.join("private"))?;
    fixture.assert_sources_unchanged()
}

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

    pub(super) fn allow_delivery(&self) -> Result<()> {
        fs::write(self.directory.join("release"), b"release")?;
        Ok(())
    }

    pub(super) fn arm_trace(&self) -> Result<PathBuf> {
        let path = self.directory.join("read-trace");
        fs::write(&path, b"")?;
        Ok(path)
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

    /// Let each read signal its own admission after it acquires its catalog lease.
    async fn rendezvous(&self) -> Result<(tokio::net::TcpListener, Held)> {
        self.rendezvous_at("members").await
    }

    pub(super) async fn rendezvous_at(
        &self,
        step: &str,
    ) -> Result<(tokio::net::TcpListener, Held)> {
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let marker = format!("rendezvous:{}", listener.local_addr()?.port());
        Ok((listener, self.hold_what(step, &marker)?))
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
        "read_source"
    } else {
        "search"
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
    let folders = &fixture.indexes;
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

    // Agent: compare a complete result with the fixed refusal after access changes.
    let find = json!({"query":"wb_probe","kind":"definition"});
    let open = open_selection(&[&folders[2].to_string()], &[]);
    let opened = gate
        .through(pipe_read(&fixture, open.clone(), "search", &find))
        .await?
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    assert_eq!(found_in(&opened), vec![json!(folders[2])]);
    let interrupted = gate
        .across(pipe_read(&fixture, open.clone(), "search", &find), async {
            apply(
                &fixture,
                2,
                airk_core::catalog_management::CatalogOperation::SetAgentAvailability {
                    // Folder 0 contains folder 2. Folder 1 is a separate root.
                    id: folders[1],
                    expected_revision: Some(CatalogRevision::INITIAL),
                    enabled: false,
                    exclusions: Vec::new(),
                },
            )
            .await
        })
        .await?;
    assert_eq!(tool_refusal(&interrupted), "read_interrupted");
    let interrupted = interrupted.map_err(|reply| anyhow::anyhow!("{reply}"))?;
    let error = &interrupted["structuredContent"]["error"];
    assert_eq!(error["retryable"], true, "{error}");
    assert!(error.get("details").is_none(), "{error}");
    let unavailable = gate
        .across(pipe_read(&fixture, open, "search", &find), async {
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
    let exchange = async |attempt: Value, agent: bool| -> Result<ControlResponse> {
        let method = if agent {
            ControlMethod::AgentTool {
                name: "read_source".into(),
                arguments: serde_json::from_value(json!({"path":"api/probe.rs"}))?,
                scope: None,
                workspace: None,
                usage_client: airk_core::usage::ClientFamily::Unknown,
                read_attempt: serde_json::from_value(attempt)?,
            }
        } else {
            ControlMethod::EvidenceRead {
                request: Box::new(serde_json::from_value::<EvidenceReadRequest>(json!({
                    "base": {"kind":"named","name":fixture.indexes[2]},
                    "operation": probe(),
                    "usage_client": airk_core::usage::ClientFamily::Unknown,
                    "read_attempt": attempt,
                }))?),
            }
        };
        let mut stream =
            local_ipc::connect(&local_ipc::endpoint(&fixture.control, "control")?).await?;
        local_ipc::write_message(
            &mut stream,
            &ControlRequest {
                protocol: PROTOCOL_VERSION,
                expected_instance: None,
                method,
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
    let ControlResponse::EvidenceReadFailed { error } = exchange(over.clone(), false).await? else {
        anyhow::bail!("an expired attempt was not refused in the typed form");
    };
    expired(&error);
    // Clock fields that no client of this version writes are a bad request.
    let mut malformed = attempt(Duration::from_secs(1))?;
    malformed["schema"] = json!(2);
    let ControlResponse::EvidenceReadFailed { error } = exchange(malformed.clone(), false).await?
    else {
        anyhow::bail!("a malformed attempt was not refused in the typed form");
    };
    assert_eq!(error.code, "invalid_arguments", "{error:?}");
    assert!(error.context.is_none(), "{error:?}");
    for (bad, code) in [
        (over, "read_attempt_expired"),
        (malformed, "invalid_arguments"),
        (attempt(Duration::from_secs(6))?, "invalid_arguments"),
    ] {
        let ControlResponse::ToolResult { result } = exchange(bad, true).await? else {
            anyhow::bail!("AgentTool rejected an attempt without a tool result");
        };
        assert_eq!(result["isError"], true, "{result}");
        assert_eq!(
            result["structuredContent"]["error"]["code"], code,
            "{result}"
        );
    }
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
        .through(pipe_read(&fixture, open.clone(), "search", &find))
        .await?
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;
    find["continuation"] = first["structuredContent"]["continuation"].clone();
    ensure!(find["continuation"].is_string(), "{first}");
    publish(&fixture, 2, &[("later/notes.md", "A new publication.\n")]).await?;
    let stale = gate
        .through(pipe_read(&fixture, open.clone(), "search", &find))
        .await?;
    assert_eq!(tool_refusal(&stale), "stale_continuation");
    let withdrawn = gate
        .across(pipe_read(&fixture, open, "search", &find), async {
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
    // The outer writer substitutes the agent's evidence-free refusal.
    let withdrawn = withdrawn.map_err(|refused| anyhow::anyhow!("{refused}"))?;
    assert_eq!(withdrawn["isError"], true);
    assert_eq!(
        body(&withdrawn)?,
        json!({"error":{
            "code":"scoped_read_unavailable",
            "message":"Nothing that agents may read is there. Check the path, or ask the user to check the default search location and Available to AI agents in Admin.",
            "retryable":false
        }})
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

    let scope = open_selection(&[], &[&group.to_string()]);
    let agent = async |tool, input: &Value| -> Result<Value> {
        let reply = gate
            .through(pipe_read(&fixture, scope.clone(), tool, input))
            .await?
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let result = &reply["structuredContent"];
        assert!(result.get("context").is_none(), "{result}");
        assert!(result.get("error").is_none(), "{result}");
        Ok(result.clone())
    };
    assert_eq!(
        agent("search", &find["input"]).await?["result"]["op"],
        "search"
    );
    assert_eq!(
        agent("read_source", &read["input"]).await?["result"]["op"],
        "read"
    );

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
/// it stands when the location appears before delivery. A change to another
/// group interrupts the reserved reply without revoking access to the folder.
/// An unpublished missing location still gets only the scope refusal.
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
    assert_eq!(refused(catalog)?, "read_interrupted");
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

/// A signed-in browser and the owner pipe read the same indexed publication.
#[tokio::test]
async fn browser_evidence_preserves_the_complete_native_reply() -> Result<()> {
    use bytes::Bytes;
    use http_body_util::{BodyExt, Full};
    use hyper::{Request, header};

    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    publish(
        &fixture,
        2,
        &[("docs/plan.md", "Read the whole indexed plan.\n")],
    )
    .await?;
    at_rest(&fixture, &[2]).await?;
    let endpoint = http::HttpMcpSession::start(&fixture.control, http::Scope::none())?;
    let host = format!("127.0.0.1:{}", endpoint.endpoint.url.port());
    let (mut browser, driver, cookie) =
        open_admin_browser(&fixture.control, &endpoint.endpoint, "/admin/workbench").await?;
    let base = json!({"kind":"named","name":fixture.indexes[2]});
    for operation in [
        probe(),
        json!({"op":"read","input":{"path":"docs/plan.md"}}),
    ] {
        let input = json!({"base":base,"operation":operation});
        let native = gate
            .through(ask(&fixture, input.clone(), Duration::from_secs(60)))
            .await?
            .map_err(|error| anyhow::anyhow!("native evidence refused: {error:?}"))?;
        let request = Request::post("/admin/api/v1/call/evidence.read")
            .header(header::HOST, &host)
            .header(header::ORIGIN, format!("http://{host}"))
            .header(header::COOKIE, &cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .header("sec-fetch-site", "same-origin")
            .header("x-airk-request", "1")
            .body(Full::new(Bytes::from(input.to_string())))?;
        let (status, mut observed): (u16, Value) = gate
            .through(async {
                let response = browser.send_request(request).await?;
                let status = response.status().as_u16();
                let body =
                    serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
                Ok((status, body))
            })
            .await?;
        assert_eq!(status, 200, "{observed}");
        let mut expected = json!({"schema":"airk-admin/1","ok":true,"operation":"evidence.read",
            "result":{"status":"evidence_read","reply":native}});
        // Each read timestamps its own freshness check. The reconciliation
        // timestamp, publication, coverage and all other evidence must agree.
        for envelope in [&mut expected, &mut observed] {
            let folders = envelope["result"]["reply"]["status"]["folders"]
                .as_array_mut()
                .context("folder freshness was omitted")?;
            assert_eq!(folders.len(), 1);
            for folder in folders {
                let checked = folder["checked_unix_ms"]
                    .as_u64()
                    .context("freshness check time")?;
                if let Some(reconciled) = folder.get("last_reconciled_unix_ms") {
                    let reconciled = reconciled.as_u64().context("reconciliation time")?;
                    assert!(checked >= reconciled);
                }
                folder["checked_unix_ms"] = json!("<per-read freshness check>");
            }
        }
        assert_eq!(observed, expected);
    }
    drop(browser);
    driver.await??;
    Ok(())
}

/// The live Windows service serves all four expression entry points.
pub(crate) async fn search_expression_transports(
    fixture: &Fixture,
    cli: [&Value; 2],
) -> Result<()> {
    use bytes::Bytes;
    use http_body_util::{BodyExt, Full};
    use hyper::{Request, header};

    const EXPR: &str = "'boundaryneedle' kind:text NOT type:tests";
    let index = fixture.indexes[2];
    let group = fixture.projects[2];
    let typed = json!({
        "query":"boundaryneedle", "match":"phrase", "kind":"text",
        "filters":{"exclude_categories":["tests"]},
    });

    let mut mcp = McpSession::start_scope(fixture, http::Scope::indexes([index]))?;
    let host = format!("127.0.0.1:{}", mcp.transport.endpoint.url.port());
    let (mut browser, driver, cookie) = open_admin_browser(
        &fixture.control,
        &mcp.transport.endpoint,
        "/admin/workbench",
    )
    .await?;
    let mut i2 = AgentParitySession::start(fixture)?;
    let catalog = pipe::clock(&fixture.control).await?;
    let grant = i2.call(json!({"scope_select":{"selection":{
        "namespace":catalog.namespace, "expected_catalog_revision":catalog.revision,
        "index_ids":[index], "project_ids":[group]
    }}}))?;
    assert_eq!(grant["status"], "scope", "{grant}");

    let post = |operation: &str, body: &Value| {
        Request::post(format!("/admin/api/v1/call/{operation}"))
            .header(header::HOST, &host)
            .header(header::ORIGIN, format!("http://{host}"))
            .header(header::COOKIE, &cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .header("sec-fetch-site", "same-origin")
            .header("x-airk-request", "1")
            .body(Full::new(Bytes::from(body.to_string())))
    };
    let parse = json!({"op":"parse","expr":EXPR});
    let response = browser
        .send_request(post("airk.search-expression/1", &parse)?)
        .await?;
    assert_eq!(response.status(), 200);
    let parsed: Value = serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
    let browser_fields = &parsed["result"]["reply"]["fields"];
    assert_eq!(browser_fields, &typed);

    let parsed = i2.call(json!({"control":{"method":{
        "airk.search-expression/1":{"request":parse}
    }}}))?;
    assert_eq!(parsed["status"], "search_expression", "{parsed}");
    let editor_fields = &parsed["reply"]["fields"];
    assert_eq!(editor_fields, &typed);

    let operation = |fields: &Value| {
        let mut input = fields.clone();
        input["order"] = json!("path");
        input["limit"] = json!(1);
        input["detail"] = json!(true);
        json!({"op":"search","input":input})
    };
    let mut cursors = [Value::Null, Value::Null, Value::Null];
    for (page, expected) in cli.into_iter().enumerate() {
        let mut expression = json!({"expr":EXPR,"sort":"path","limit":1,"detail":true});
        let mut options = json!({
            "query":"boundaryneedle","match":"phrase","kind":"text",
            "exclude_type":["tests"],"sort":"path","limit":1,"detail":true
        });
        if !cursors[0].is_null() {
            expression["continuation"] = cursors[0].clone();
            options["continuation"] = cursors[0].clone();
        }
        let expressed = agent_parity_body(
            &mcp.call_mcp(20 + page as u64 * 2, "search", expression)?["result"],
        )?;
        let structured =
            agent_parity_body(&mcp.call_mcp(21 + page as u64 * 2, "search", options)?["result"])?;
        assert_eq!(expressed["result"], structured["result"]);
        assert_eq!(expressed["continuation"], structured["continuation"]);
        cursors[0] = expressed["continuation"].clone();

        let mut browser_page = None;
        let mut editor_page = None;
        for (browser_input, editor_input) in [(browser_fields, editor_fields), (&typed, &typed)] {
            let input = json!({
                "base":{"kind":"named","name":"folder:combined2"},
                "operation":operation(browser_input),"continuation":cursors[1],
            });
            let response = browser.send_request(post("evidence.read", &input)?).await?;
            assert_eq!(response.status(), 200);
            let body: Value =
                serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
            assert_eq!(body["result"]["status"], "evidence_read", "{body}");
            let reply = &body["result"]["reply"];
            let item = (reply["result"].clone(), reply["continuation"].clone());
            if let Some(earlier) = &browser_page {
                assert_eq!(&item, earlier);
            } else {
                browser_page = Some(item);
            }

            let frame = i2.call(json!({"control":{"method":{"evidence_read":{"request":{
                "base":{"kind":"named","name":group},
                "operation":operation(editor_input),"continuation":cursors[2],
            }}}}}))?;
            assert_eq!(frame["response"]["status"], "evidence_read", "{frame}");
            let reply = &frame["response"]["reply"];
            let item = (reply["result"].clone(), reply["continuation"].clone());
            if let Some(earlier) = &editor_page {
                assert_eq!(&item, earlier);
            } else {
                editor_page = Some(item);
            }
        }
        let (browser_result, browser_cursor) = browser_page.context("browser page")?;
        let (editor_result, editor_cursor) = editor_page.context("editor page")?;
        cursors[1] = browser_cursor;
        cursors[2] = editor_cursor;

        for result in [&expressed["result"], &browser_result, &editor_result] {
            let output = &result["output"];
            for key in ["results", "total", "filtered", "verification"] {
                assert_eq!(
                    output.get(key),
                    expected.get(key),
                    "page {} field {key}",
                    page + 1
                );
            }
        }
        assert!(cursors.iter().all(Value::is_string));
    }
    drop(browser);
    driver.await??;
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
        async move { pipe_read(fixture, open, "read_source", &arguments).await }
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
        pipe_read(&fixture, open, "search", &query)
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

#[tokio::test]
async fn the_thirty_third_owner_evidence_read_observes_the_catalog_capacity() -> Result<()> {
    use super::agent_tools::{host, posted};

    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    // Folder 2 is nested in folder 0, whose denial would also cover it.
    let withheld = fixture.indexes[1];
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    apply(
        &fixture,
        1,
        airk_core::catalog_management::CatalogOperation::SetAgentAvailability {
            id: withheld,
            expected_revision: Some(CatalogRevision::INITIAL),
            enabled: false,
            exclusions: Vec::new(),
        },
    )
    .await?;
    let withheld = withheld.to_string();
    let (listener, _held) = gate.rendezvous().await?;
    let base = fixture.indexes[2].to_string();
    let request = json!({"op":"search","input":{"query":"wb_probe","kind":"definition","limit":1}});
    let until = tokio::time::Instant::now() + Duration::from_secs(55);
    let mut reads = tokio::task::JoinSet::new();
    for _ in 0..32 {
        let (control, base, request) = (fixture.control.clone(), base.clone(), request.clone());
        reads.spawn(async move {
            common::native::owner_evidence(&control, &base, request, None, None).await
        });
    }
    let mut admitted = Vec::new();
    for _ in 0..32 {
        let (channel, _) = tokio::time::timeout_at(until, listener.accept()).await??;
        admitted.push(channel);
    }

    let busy = capacity_refusal();
    let refusal = tokio::time::timeout_at(
        until,
        common::native::owner_evidence(&fixture.control, &base, request.clone(), None, None),
    )
    .await??
    .err()
    .context("a 33rd read acquired an owner lease")?;
    assert_eq!(serde_json::to_value(refusal)?, busy);
    let mut mcp = McpSession::start_configured(&fixture, &base)?;
    let arguments = request["input"].clone();
    let wire = mcp.request(
        2,
        "tools/call",
        json!({"name":"search","arguments":arguments}),
    )?;
    let host = host(&fixture).await?;
    let headers = [("x-airk-scope", base.as_str())];
    let (status, json_reply) =
        tokio::time::timeout_at(until, posted(&host, &headers, "search", &arguments)).await??;
    assert_eq!(status, 200);
    for (transport, reply) in [
        ("MCP", wire["result"].clone()),
        (
            "native agent pipe",
            mcp.pipe(&fixture, "search", &arguments).await?,
        ),
        ("JSON HTTP", json_reply),
    ] {
        assert_eq!(
            body(&reply)?,
            json!({"error":busy}),
            "{transport} at capacity"
        );
    }

    let (status, status_reply) = tokio::time::timeout_at(
        until,
        surface_closure::service_exchange(
            &fixture,
            &mcp.transport.endpoint,
            "indexes.status",
            json!({"index_id":fixture.indexes[2]}),
        ),
    )
    .await??;
    assert_eq!(status, 409, "{status_reply}");
    assert_eq!(
        status_reply["error"],
        json!({"code":"selection_busy","class":"refused","retryable":true,
            "retry_after_ms":25,"native":{"status":"retry","code":"selection_busy","retry_after_ms":25}}),
        "{status_reply}"
    );

    let unavailable = json!({"error": {
        "code": "scoped_read_unavailable",
        "message": "Nothing that agents may read is there. Check the path, or ask the user to check the default search location and Available to AI agents in Admin.",
        "retryable": false
    }});
    for place in ["no-such-folder-at-capacity", withheld.as_str()] {
        let mut configured = McpSession::start_configured(&fixture, place)?;
        let wire = configured.request(
            2,
            "tools/call",
            json!({"name":"search","arguments":arguments}),
        )?;
        let headers = [("x-airk-scope", place)];
        let (status, json_reply) =
            tokio::time::timeout_at(until, posted(&host, &headers, "search", &arguments)).await??;
        assert_eq!(status, 200);
        for reply in [
            wire["result"].clone(),
            configured.pipe(&fixture, "search", &arguments).await?,
            json_reply,
        ] {
            assert_eq!(body(&reply)?, unavailable);
        }
    }

    drop(admitted.pop().context("one admitted channel")?);
    let first = tokio::time::timeout_at(until, reads.join_next())
        .await?
        .context("the released read did not finish")???
        .map_err(|error| anyhow::anyhow!("admitted read refused: {error:?}"))?;
    let (control, base, request) = (fixture.control.clone(), base.clone(), request.clone());
    reads.spawn(async move {
        common::native::owner_evidence(&control, &base, request, None, None).await
    });
    let (retried, _) = tokio::time::timeout_at(until, listener.accept()).await??;
    admitted.push(retried);
    drop(admitted);
    assert_capacity_result(&fixture, &first)?;
    while let Some(reply) = tokio::time::timeout_at(until, reads.join_next()).await? {
        let reply = reply??.map_err(|error| anyhow::anyhow!("admitted read refused: {error:?}"))?;
        assert_capacity_result(&fixture, &reply)?;
        assert_eq!(reply.context, first.context);
        assert_eq!(
            serde_json::to_value(reply.result)?,
            serde_json::to_value(&first.result)?
        );
    }
    Ok(())
}

fn capacity_refusal() -> Value {
    json!({"code":"selection_busy","message":"the service is busy. Try again",
        "retryable":true,"retry_after_ms":25})
}

fn assert_capacity_result(fixture: &Fixture, reply: &EvidenceReadReply) -> Result<()> {
    assert_eq!(reply.context.publications.len(), 1);
    assert_eq!(reply.context.publications[0].index_id, fixture.indexes[2]);
    let result = serde_json::to_value(&reply.result)?;
    assert_eq!(
        result["output"]["results"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(
        result["output"]["results"][0]["at"],
        json!(location(fixture, 2, "api/probe.rs"))
    );
    assert_eq!(
        result["output"]["results"][0]["citation"]["location"],
        json!({"Lines":{"start":2,"end":2}})
    );
    Ok(())
}

#[tokio::test]
async fn sixty_four_worker_channels_get_only_admitted_evidence_or_capacity_retry() -> Result<()> {
    use airk_core::service_resources::ResourceConfiguration;
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let base = fixture.indexes[2].to_string();
    let operation =
        json!({"op":"search","input":{"query":"wb_probe","kind":"definition","limit":1}});
    let initial = gate
        .through(async {
            common::native::owner_evidence(&fixture.control, &base, operation.clone(), None, None)
                .await?
                .map_err(|error| anyhow::anyhow!("initial evidence refused: {error:?}"))
        })
        .await?;
    assert_capacity_result(&fixture, &initial)?;
    let (listener, _held) = gate.rendezvous().await?;
    let configuration = ResourceConfiguration {
        query_concurrency: 64,
        ..Default::default()
    };
    let response = crate::common::registry::request(
        &fixture.control,
        ControlMethod::ConfigureResources { configuration },
    )
    .await?;
    assert!(
        matches!(response, ControlResponse::Resources {observation,..}
        if observation.configuration.query_concurrency == 64)
    );
    let ControlResponse::Health { observation } =
        crate::common::registry::request(&fixture.control, ControlMethod::Health).await?
    else {
        anyhow::bail!("missing worker channel capacity")
    };
    assert_eq!(observation.policy.allocated.concurrent_queries, 65);
    let until = tokio::time::Instant::now() + Duration::from_secs(55);
    let start = std::sync::Arc::new(tokio::sync::Barrier::new(65));
    let mut requests = tokio::task::JoinSet::new();
    for request_id in 0..64 {
        let (control, base, operation, start) = (
            fixture.control.clone(),
            base.clone(),
            operation.clone(),
            start.clone(),
        );
        requests.spawn(async move {
            start.wait().await;
            Ok::<_, anyhow::Error>((
                request_id,
                common::native::owner_evidence(&control, &base, operation, None, None).await?,
            ))
        });
    }
    tokio::time::timeout_at(until, start.wait()).await?;
    let mut admitted = Vec::new();
    let mut refused = std::collections::BTreeSet::new();
    while admitted.len() + refused.len() < 64 {
        tokio::time::timeout_at(until, async {
            tokio::select! {
                result = listener.accept() => {
                    admitted.push(result?.0);
                    ensure!(admitted.len() <= 32, "more than 32 simultaneous reads held a lease");
                },
                result = requests.join_next(), if !requests.is_empty() => {
                    let (id, reply) = result.context("a channel was lost")???;
                    let error = reply.err().context("read replied before its admission was released")?;
                    assert_eq!(serde_json::to_value(error)?, capacity_refusal());
                    assert!(refused.insert(id));
                }
            }
            Ok::<_,anyhow::Error>(())
        }).await??;
    }
    assert_eq!(admitted.len(), 32);
    assert_eq!(refused.len(), 32);
    drop(admitted);
    let mut checked = refused.clone();
    let mut expected = None;
    while let Some(response) = tokio::time::timeout_at(until, requests.join_next()).await? {
        let (id, response) = response??;
        assert!(checked.insert(id));
        let reply =
            response.map_err(|error| anyhow::anyhow!("admitted channel refused: {error:?}"))?;
        assert_capacity_result(&fixture, &reply)?;
        let serialized = serde_json::to_value(&reply.result)?;
        let first = expected.get_or_insert((reply.context, serialized.clone()));
        assert_eq!(serialized, first.1);
    }
    assert_eq!(checked.len(), 64);

    for id in refused {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        let (reply, ()) = tokio::time::timeout_at(deadline, async {
            tokio::try_join!(
                async {
                    common::native::owner_evidence(
                        &fixture.control,
                        &base,
                        operation.clone(),
                        None,
                        None,
                    )
                    .await?
                    .map_err(|error| anyhow::anyhow!("repeat of channel {id} refused: {error:?}"))
                },
                async {
                    let (channel, _) = listener.accept().await?;
                    drop(channel);
                    Ok::<_, anyhow::Error>(())
                }
            )
        })
        .await??;
        assert_capacity_result(&fixture, &reply)?;
        let (context, result) = expected.as_ref().context("admitted report missing")?;
        assert_eq!(&reply.context, context);
        assert_eq!(&serde_json::to_value(reply.result)?, result);
    }
    Ok(())
}

async fn at_owner_tree_step<T>(
    gate: &Gate,
    step: &str,
    read: impl Future<Output = Result<T>>,
    change: impl Future<Output = Result<()>>,
) -> Result<T> {
    use super::fixture_changes::FixtureChanges;

    let mut changes = FixtureChanges::watch(&gate.directory)?;
    let hold = gate.hold(step)?;
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut read = std::pin::pin!(read);
    loop {
        tokio::select! {
            reply = &mut read => {
                reply?;
                anyhow::bail!("tree answered before reaching {step}");
            }
            changed = changes.changed(deadline) => changed?,
        }
        if hold.left().is_some() {
            break;
        }
    }
    let (reply, ()) = tokio::try_join!(read, async {
        tokio::time::timeout_at(deadline.into(), change).await??;
        drop(hold);
        Ok(())
    })?;
    Ok(reply)
}

fn owner_tree_request(fixture: &Fixture) -> Value {
    json!({
        "base": {"kind":"named","name":fixture.indexes[2]},
        "input": {"depth":2,"limit":1},
    })
}

async fn tree_sharing(fixture: &Fixture, request: u8, folder: usize) -> Result<()> {
    apply(
        fixture,
        request,
        airk_core::catalog_management::CatalogOperation::SetAgentAvailability {
            id: fixture.indexes[folder],
            expected_revision: Some(CatalogRevision::INITIAL),
            enabled: false,
            exclusions: Vec::new(),
        },
    )
    .await
}

#[tokio::test]
async fn owner_tree_survives_availability_edits_after_the_worker_answers() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let request = owner_tree_request(&fixture);
    let first = tree(&fixture, request.clone())
        .await?
        .map_err(anyhow::Error::msg)?;
    assert_eq!(first.rows[0].path, ".");
    for folder in [2, 1] {
        let before = pipe::clock(&fixture.control).await?;
        let page = at_owner_tree_step(
            &gate,
            "tree",
            tree(&fixture, request.clone()),
            tree_sharing(&fixture, 10 + folder as u8, folder),
        )
        .await?
        .map_err(anyhow::Error::msg)?;
        let after = pipe::clock(&fixture.control).await?;
        assert_eq!(before.namespace, after.namespace);
        assert!(
            after.revision > before.revision,
            "availability did not advance the fence"
        );
        assert_eq!(page, first, "availability edit in folder {folder}");
        let token = page.continuation.context("expected a continuation")?;
        let mut resumed = request.clone();
        resumed["continuation"] = json!(token);
        let next = tree(&fixture, resumed).await?.map_err(anyhow::Error::msg)?;
        assert_eq!(next.rows.len(), 1);
        assert_eq!(next.rows[0].path, "api");
        assert_ne!(next.continuation.as_deref(), Some(token.as_str()));
    }
    Ok(())
}

#[tokio::test]
async fn owner_tree_repeats_after_availability_changes_before_worker_connection() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let request = owner_tree_request(&fixture);
    let before = tree(&fixture, request.clone())
        .await?
        .map_err(anyhow::Error::msg)?;
    let interrupted = at_owner_tree_step(
        &gate,
        "setup",
        tree(&fixture, request.clone()),
        tree_sharing(&fixture, 11, 2),
    )
    .await?;
    match interrupted {
        Ok(page) => {
            eprintln!("C-TREECONNECT: setup delivered the page");
            assert_eq!(page, before);
        }
        Err(code) => {
            eprintln!("C-TREECONNECT: setup refused with {code}");
            assert_eq!(code, "catalog_revision_changed");
        }
    }
    let repeated = tree(&fixture, request).await?.map_err(anyhow::Error::msg)?;
    assert_eq!(repeated, before);
    Ok(())
}

#[tokio::test]
async fn owner_tree_ends_when_an_unrelated_off_folder_is_removed() -> Result<()> {
    use crate::permanent_trim::{apply_policy, policy_key, policy_revision};
    use airk_core::catalog_source_draft::{SourceMutationDraftSelection, SourceMutationSelection};

    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    tree_sharing(&fixture, 11, 1).await?;
    let request = owner_tree_request(&fixture);
    let control = tree(&fixture, request.clone())
        .await?
        .map_err(anyhow::Error::msg)?;
    let before = pipe::clock(&fixture.control).await?;
    let reviewed = common::registry::request(
        &fixture.control,
        ControlMethod::CatalogSourceMutationDraft {
            selection: SourceMutationDraftSelection {
                key: policy_key(&fixture, 12).await?,
                expected_catalog_revision: policy_revision(&fixture)?,
                index_id: fixture.indexes[1],
                change: SourceMutationSelection::RetireIndex,
            },
        },
    )
    .await?;
    let ControlResponse::CatalogSourceMutationDraft { draft, .. } = reviewed else {
        anyhow::bail!(
            "unrelated folder did not review for removal: {}",
            serde_json::to_string(&reviewed)?
        );
    };
    draft.validate()?;
    let refusal = at_owner_tree_step(
        &gate,
        "tree",
        tree(&fixture, request.clone()),
        apply_policy(&fixture, &draft),
    )
    .await?;
    let after = pipe::clock(&fixture.control).await?;
    assert!(
        after.revision > before.revision,
        "retirement did not advance the fence"
    );
    assert_eq!(refusal, Err("read_interrupted".into()));
    assert_eq!(tree(&fixture, request).await?, Ok(control));
    Ok(())
}

#[tokio::test]
async fn owner_tree_keeps_answered_publication_and_rejects_its_old_token() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let request = owner_tree_request(&fixture);
    let before = tree(&fixture, request.clone())
        .await?
        .map_err(anyhow::Error::msg)?;
    let delivered = at_owner_tree_step(
        &gate,
        "tree",
        tree(&fixture, request.clone()),
        publish(
            &fixture,
            2,
            &[("new-publication/record.md", "A new tree row.\n")],
        ),
    )
    .await?
    .map_err(anyhow::Error::msg)?;
    assert_eq!(delivered, before);
    let token = delivered.continuation.context("expected a continuation")?;
    let fresh = tree(&fixture, request.clone())
        .await?
        .map_err(anyhow::Error::msg)?;
    assert_ne!(fresh.continuation.as_deref(), Some(token.as_str()));
    let mut resumed = request;
    resumed["continuation"] = json!(token);
    assert_eq!(
        tree(&fixture, resumed).await?,
        Err("stale_continuation".into())
    );
    Ok(())
}

#[tokio::test]
async fn owner_tree_refuses_after_a_permanent_policy_edit() -> Result<()> {
    use crate::permanent_trim::{apply_policy, policy_draft, wait_policy};
    use airk_core::{catalog_source_draft::SourceMutationSelection, index_catalog::PathScope};

    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let request = owner_tree_request(&fixture);
    let before = tree(&fixture, request.clone())
        .await?
        .map_err(anyhow::Error::msg)?;
    let draft = policy_draft(
        &fixture,
        18,
        SourceMutationSelection::TrimPath {
            source_root_id: location(&fixture, 2, "").source_root_id,
            kind: PathScope::Subtree,
            path: "private".into(),
        },
    )
    .await?;
    let refusal = at_owner_tree_step(
        &gate,
        "tree",
        tree(&fixture, request.clone()),
        apply_policy(&fixture, &draft),
    )
    .await?;
    assert_eq!(refusal, Err("read_interrupted".into()));
    wait_policy(&fixture).await?;
    let after = tree(&fixture, request).await?.map_err(anyhow::Error::msg)?;
    assert_eq!(after.rows[0].path, before.rows[0].path);
    assert_ne!(after.continuation, before.continuation);
    Ok(())
}

fn nested_tree_fixture(child: &'static str) -> Result<Fixture> {
    Fixture::prepare_topology_with_child(
        RuntimeTopology {
            dedicated_is_indexed: false,
            count: 3,
            removed_last_parent: None,
            shared: false,
            same_source_aliases: false,
            agent_code: true,
        },
        None,
        Some(child),
    )
}

async fn save_tree_availability(
    fixture: &Fixture,
    request: u8,
    folder: usize,
    enabled: bool,
    exclusion: Option<&str>,
) -> Result<()> {
    let database = fixture.control.join("service-1.4.sqlite3");
    let revision: i64 =
        Connection::open_with_flags(database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?
            .query_row(
                "SELECT revision FROM agent_availability WHERE index_id=?1",
                [fixture.indexes[folder].to_string()],
                |row| row.get(0),
            )?;
    apply(
        fixture,
        request,
        airk_core::catalog_management::CatalogOperation::SetAgentAvailability {
            id: fixture.indexes[folder],
            expected_revision: Some(CatalogRevision::try_from(u64::try_from(revision)?)?),
            enabled,
            exclusions: exclusion
                .into_iter()
                .map(|path| location(fixture, folder, path))
                .collect(),
        },
    )
    .await
}

async fn agent_source(
    fixture: &Fixture,
    folder: usize,
    path: &str,
) -> Result<std::result::Result<Value, Value>> {
    pipe_read(
        fixture,
        open_selection(&[&fixture.indexes[folder].to_string()], &[]),
        "read_source",
        &json!({"path":path}),
    )
    .await
}

async fn source_after_catalog_change(
    fixture: &Fixture,
    folder: usize,
    path: &str,
) -> Result<std::result::Result<Value, Value>> {
    let answer = agent_source(fixture, folder, path).await?;
    if let Ok(reply) = &answer
        && reply["structuredContent"]["error"]["code"] == "catalog_revision_changed"
    {
        assert_eq!(tool_refusal(&answer), "catalog_revision_changed");
        assert_eq!(reply["structuredContent"]["error"]["retryable"], true);
        // Retiring an earlier spelling can move the catalog after publication.
        // Ask once from the current clock so this test still proves withholding.
        pipe::clock(&fixture.control).await?;
        return agent_source(fixture, folder, path).await;
    }
    Ok(answer)
}

async fn assert_drafts_withheld(fixture: &Fixture) -> Result<Vec<String>> {
    let mut unavailable = Vec::new();
    for (folder, prefix, control) in [
        (0, "guide/", "open-parent/record.md"),
        (2, "", "open-child/record.md"),
    ] {
        for name in ["Drafts", "drafts"] {
            let path = format!("{prefix}{name}/draft.md");
            let answer = source_after_catalog_change(fixture, folder, &path).await?;
            assert_eq!(
                tool_refusal(&answer),
                "scoped_read_unavailable",
                "{path}: {answer:?}"
            );
        }
        let open = source_after_catalog_change(fixture, folder, control)
            .await?
            .map_err(|value| anyhow::anyhow!("open control path {control} was refused: {value}"))?;
        if open["isError"].as_bool().unwrap_or(false) {
            let mut registry = ServiceRegistry::open_saved(&fixture.control)?;
            let availability = airk_store::service::registry::catalog::look::look_here(
                &mut registry,
                |registry| registry.agent_availability_snapshot(),
            )?;
            let permits = availability.permits(&location(fixture, folder, control));
            unavailable.push(format!(
                "folder {folder}, {control}: catalog permits={permits}, pipe={open}",
            ));
        }
    }
    Ok(unavailable)
}

fn retired_drafts_holders(fixture: &Fixture) -> Result<Vec<(String, bool)>> {
    let db = Connection::open_with_flags(
        fixture.control.join("service-1.4.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let mut statement = db.prepare(
        "SELECT holder,baseline IS NOT NULL FROM agent_availability_retired WHERE index_id=?1 AND path='guide/Drafts' ORDER BY holder",
    )?;
    let rows = statement.query_map([fixture.indexes[0].to_string()], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

async fn earlier_exclusion_spelling(toggle: bool) -> Result<()> {
    let fixture = nested_tree_fixture("guide")?;
    let _service = fixture.start().await?;
    publish(
        &fixture,
        2,
        &[
            ("Drafts/draft.md", "This source stays withheld.\n"),
            ("open-child/record.md", "Open child control.\n"),
        ],
    )
    .await?;
    publish(
        &fixture,
        0,
        &[("open-parent/record.md", "Open parent control.\n")],
    )
    .await?;
    for (folder, path) in [
        (0, "open-parent/record.md"),
        (2, "Drafts/draft.md"),
        (2, "open-child/record.md"),
    ] {
        let before = agent_source(&fixture, folder, path)
            .await?
            .map_err(|value| anyhow::anyhow!("initial read of {path} was refused: {value}"))?;
        assert!(
            !before["isError"].as_bool().unwrap_or(false),
            "initial {path}: {before}"
        );
    }
    save_tree_availability(&fixture, 21, 0, true, Some("guide/Drafts")).await?;
    let child = Path::new(&fixture.registrations[2].root);
    fs::rename(child.join("Drafts"), child.join("drafts"))?;
    assert!(
        fs::read_dir(child)?.any(|entry| entry.is_ok_and(|entry| entry.file_name() == "drafts"))
    );
    if toggle {
        save_tree_availability(&fixture, 22, 0, false, Some("guide/drafts")).await?;
    }
    save_tree_availability(&fixture, 23, 0, true, Some("guide/drafts")).await?;
    let mut unavailable = assert_drafts_withheld(&fixture).await?;
    assert_eq!(
        retired_drafts_holders(&fixture)?,
        [
            (fixture.indexes[0].to_string(), false),
            (fixture.indexes[2].to_string(), false)
        ],
    );

    for (round, path) in ["api/scan-one.md", "api/scan-two.md"]
        .into_iter()
        .enumerate()
    {
        publish(&fixture, 2, &[(path, "Child scan checkpoint.\n")]).await?;
        unavailable.extend(assert_drafts_withheld(&fixture).await?);
        publish(&fixture, 0, &[(path, "Parent scan checkpoint.\n")]).await?;
        unavailable.extend(assert_drafts_withheld(&fixture).await?);
        let held = retired_drafts_holders(&fixture)?;
        if round == 0 {
            assert_eq!(
                held,
                [
                    (fixture.indexes[0].to_string(), true),
                    (fixture.indexes[2].to_string(), true)
                ],
            );
        } else {
            assert!(
                held.is_empty(),
                "earlier spelling still has holders: {held:?}"
            );
        }
    }
    ensure!(
        unavailable.is_empty(),
        "open control reads failed: {unavailable:#?}"
    );
    Ok(())
}

#[tokio::test]
async fn agent_exclusion_keeps_earlier_ntfs_spelling_through_two_scans() -> Result<()> {
    earlier_exclusion_spelling(false).await
}

#[tokio::test]
async fn agent_exclusion_keeps_earlier_ntfs_spelling_through_off_on_and_two_scans() -> Result<()> {
    earlier_exclusion_spelling(true).await
}

#[tokio::test]
async fn agent_parent_withholds_off_child_across_a_case_only_rename_and_replacement() -> Result<()>
{
    let fixture = nested_tree_fixture("sub/c")?;
    let _service = fixture.start().await?;
    publish(
        &fixture,
        2,
        &[("notes.rs", "pub fn race_child_needle() {}\n")],
    )
    .await?;
    publish(&fixture, 0, &[("api/checkpoint.md", "Full parent scan.\n")]).await?;

    let find = || async {
        pipe_read(
            &fixture,
            open_selection(&[&fixture.indexes[0].to_string()], &[]),
            "search",
            &json!({"query":"race_child_needle","kind":"definition"}),
        )
        .await
    };
    let visible = |answer: &std::result::Result<Value, Value>| -> Result<bool> {
        let answer = answer.as_ref().map_err(|v| anyhow::anyhow!("{v}"))?;
        let rows = answer["structuredContent"]["result"]["output"]["results"]
            .as_array()
            .context("parent search results")?;
        Ok(rows.iter().any(|row| {
            row["path"]
                .as_str()
                .is_some_and(|p| p.eq_ignore_ascii_case("sub/c/notes.rs"))
        }))
    };
    assert!(visible(&find().await?)?);
    save_tree_availability(&fixture, 31, 2, false, None).await?;
    assert!(!visible(&find().await?)?);
    let parent = Path::new(&fixture.registrations[0].root);
    fs::rename(parent.join("sub"), parent.join("Sub"))?;
    assert!(!visible(&find().await?)?);
    publish(
        &fixture,
        0,
        &[("api/after-rename.md", "Scan the new spelling.\n")],
    )
    .await?;
    assert!(!visible(&find().await?)?);

    save_tree_availability(&fixture, 32, 2, true, None).await?;
    assert!(visible(&find().await?)?);
    fs::rename(parent.join("Sub/c"), parent.join("moved-child"))?;
    fs::create_dir(parent.join("Sub/C"))?;
    fs::write(
        parent.join("Sub/C/notes.rs"),
        "pub fn race_child_needle() {}\n",
    )?;
    assert!(!visible(&find().await?)?);
    for path in ["sub/c/notes.rs", "Sub/c/notes.rs", "Sub/C/notes.rs"] {
        let response = agent_source(&fixture, 0, path).await?;
        assert_eq!(tool_refusal(&response), "scoped_read_unavailable", "{path}");
    }
    Ok(())
}

async fn raw_owner_tree(
    fixture: &Fixture,
    mut request: Value,
) -> Result<airk_ipc::endpoint::Stream> {
    use airk_core::service::{ControlRequest, PROTOCOL_VERSION};

    request["read_attempt"] = json!(common::registry::read_attempt(
        Instant::now() + Duration::from_secs(60),
    )?);
    let address = airk_ipc::endpoint::endpoint(&fixture.control, "control")?;
    let mut pipe = airk_ipc::endpoint::connect(&address).await?;
    airk_ipc::endpoint::write_message(
        &mut pipe,
        &ControlRequest {
            protocol: PROTOCOL_VERSION,
            expected_instance: None,
            method: ControlMethod::LocationTree {
                request: Box::new(serde_json::from_value(request)?),
            },
        },
        Duration::from_secs(5),
    )
    .await?;
    Ok(pipe)
}

#[tokio::test]
async fn owner_tree_deadline_ends_an_outstanding_worker_answer() -> Result<()> {
    use super::fixture_changes::FixtureChanges;
    use tokio::io::AsyncReadExt;

    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let mut request = owner_tree_request(&fixture);
    request["limits"] = json!({"time_ms": 2000});
    tree(&fixture, request.clone())
        .await?
        .map_err(anyhow::Error::msg)?;

    let mut changes = FixtureChanges::watch(&gate.directory)?;
    let hold = gate.hold("tree-worker")?;
    let ceiling = Instant::now() + Duration::from_secs(3);
    let mut reader = raw_owner_tree(&fixture, request.clone()).await?;
    while hold.left().is_none() {
        changes.changed(ceiling).await?;
    }
    let mut prefix = [0; 4];
    let count = tokio::time::timeout_at(ceiling.into(), reader.read(&mut prefix))
        .await
        .context("the outstanding worker answer kept the tree pipe open past time_ms")??;
    assert_eq!(
        count, 0,
        "an expired tree wrote its frame prefix: {prefix:?}"
    );
    assert!(
        hold.hold.exists(),
        "the test released the worker response before expiry"
    );
    drop(hold);
    tree(&fixture, request).await?.map_err(anyhow::Error::msg)?;
    Ok(())
}

#[tokio::test]
async fn owner_tree_deadline_ends_delivery_when_the_pipe_reader_stops() -> Result<()> {
    use super::fixture_changes::FixtureChanges;
    use tokio::io::AsyncReadExt;

    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let long = "x".repeat(96);
    let files = (0..499)
        .map(|n| format!("{n:03}-{long}/tree.md"))
        .collect::<Vec<_>>();
    let files = files
        .iter()
        .map(|path| (path.as_str(), "# Tree\n"))
        .collect::<Vec<_>>();
    publish(&fixture, 2, &files).await?;
    let mut request = owner_tree_request(&fixture);
    request["input"]["limit"] = json!(500);
    request["limits"] = json!({"time_ms": 2000,"max_bytes": 1024 * 1024});

    let complete = tree(&fixture, request.clone())
        .await?
        .map_err(anyhow::Error::msg)?;
    assert!(serde_json::to_vec(&complete)?.len() > 128 * 1024);

    let mut changes = FixtureChanges::watch(&gate.directory)?;
    let _held = gate.hold("tree-write")?;
    let started = tokio::time::Instant::now();
    let mut reader = raw_owner_tree(&fixture, request).await?;
    let mut header = [0; 4];
    tokio::time::timeout_at(
        started + Duration::from_secs(2),
        reader.read_exact(&mut header),
    )
    .await??;
    let advertised = u32::from_be_bytes(header) as usize;
    assert!(
        advertised > 128 * 1024,
        "expected the large page header, got {advertised}"
    );

    // Read nothing until the bounded stream reports that its writer ended.
    let deadline = started + Duration::from_secs(3);
    while !gate.directory.join("tree-write-ended").exists() {
        changes.changed(deadline.into_std()).await?;
    }
    assert!(
        started.elapsed() >= Duration::from_secs(2),
        "writer ended before the tree deadline"
    );
    let mut remaining = Vec::new();
    tokio::time::timeout_at(
        started + Duration::from_secs(3),
        reader.read_to_end(&mut remaining),
    )
    .await??;
    assert!(
        remaining.len() < advertised,
        "the stalled pipe delivered all {advertised} bytes"
    );
    Ok(())
}

#[tokio::test]
async fn native_ntfs_case_only_rename_keeps_the_root_and_updates_the_tree_spelling() -> Result<()> {
    use airk_process::directory::OpenedDirectory;

    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    publish(
        &fixture,
        2,
        &[("Drafts/note.md", "Record the NTFS spelling.\n")],
    )
    .await?;
    let source = Path::new(&fixture.registrations[2].root);
    let earlier = OpenedDirectory::open(&source.join("Drafts"))?.identity()?;
    let request = |path: &str| {
        json!({
            "base":{"kind":"named","name":fixture.indexes[2]},
            "input":{"depth":2,"limit":20},
            "locations":{"include":[{"mode":"subtree","at":{"path":path}}]},
        })
    };
    let old = tree(&fixture, request("Drafts"))
        .await?
        .map_err(anyhow::Error::msg)?;
    assert_eq!(old.rows[0].path, "Drafts");
    fs::rename(source.join("Drafts"), source.join("drafts"))?;
    let later = OpenedDirectory::open(&source.join("drafts"))?.identity()?;
    assert!(earlier == later, "case-only rename replaced the directory");
    publish(
        &fixture,
        2,
        &[("drafts/after.md", "Publish the same directory again.\n")],
    )
    .await?;
    let new = tree(&fixture, request("drafts"))
        .await?
        .map_err(anyhow::Error::msg)?;
    assert_eq!(new.rows[0].path, "drafts");
    assert_eq!(new.rows[0].at.source_root_id, old.rows[0].at.source_root_id);
    assert_eq!(
        tree(&fixture, request("Drafts")).await?,
        Err("location_not_found".into())
    );
    Ok(())
}

#[tokio::test]
async fn native_setup_refuses_a_junction_and_subst_to_one_directory() -> Result<()> {
    use crate::permanent_trim::{policy_key, policy_revision};
    use airk_core::catalog_setup::IndexSetupSelection;
    use std::os::windows::process::CommandExt;

    struct Substitution(String);
    impl Drop for Substitution {
        fn drop(&mut self) {
            let _ = Command::new("subst.exe")
                .args([self.0.as_str(), "/D"])
                .creation_flags(0x0800_0000)
                .status();
        }
    }

    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let base = fixture.owner.path();
    let installation = &fixture
        .isolated_i4
        .as_ref()
        .context("private installed pair")?
        .root;
    let roles = ["program", "data", "state", "cache", "logs"];
    let paths = roles.map(|role| installation.join(role));
    let lease = airk_store::service::ServiceLease::acquire(&fixture.control)?;
    let mut registry = ServiceRegistry::open(lease.root(), Incarnation::from_bytes([1; 16]))?;
    registry.record_installed_locations(&lease, paths.each_ref().map(PathBuf::as_path))?;
    drop(registry);
    drop(lease);
    let _service = fixture.start().await?;

    let distinct = base.join("alias-control");
    fs::create_dir(&distinct)?;
    let junction = base.join("junction");
    let made = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(&junction)
        .arg(installation)
        .creation_flags(0x0800_0000)
        .output()?;
    assert!(made.status.success(), "{made:?}");
    let letter = ('J'..='Z')
        .find(|letter| !Path::new(&format!("{letter}:/")).exists())
        .context("no free drive letter for a disposable SUBST mapping")?;
    let drive = format!("{letter}:");
    let made = Command::new("subst.exe")
        .arg(&drive)
        .arg(installation)
        .creation_flags(0x0800_0000)
        .output()?;
    if !made.status.success() {
        fs::remove_dir(&junction)?;
        anyhow::bail!("could not create the fixture drive: {made:?}");
    }
    let _mapping = Substitution(drive.clone());
    let review = async |source: &Path| -> Result<ControlResponse> {
        common::registry::request(
            &fixture.control,
            ControlMethod::CatalogIndexSetupDraft {
                selection: IndexSetupSelection {
                    key: policy_key(&fixture, 42).await?,
                    expected_catalog_revision: policy_revision(&fixture)?,
                    name: "Disposable alias review".into(),
                    primary_root: source.to_str().context("source path")?.into(),
                    data_root: base
                        .join("alias-index")
                        .to_str()
                        .context("data path")?
                        .into(),
                    collection: "alias-review".into(),
                    additional_roots: Vec::new(),
                    setup_watch: false,
                    exclusions: Vec::new(),
                    generated_files: None,
                },
            },
        )
        .await
    };
    let result = async {
        let control = review(&distinct).await?;
        let ControlResponse::CatalogIndexSetupDraft { draft, .. } = control else {
            anyhow::bail!("disjoint setup control: {}", serde_json::to_string(&control)?);
        };
        for role in roles {
            for alias in [junction.join(role), PathBuf::from(format!("{drive}\\{role}"))] {
                // Keep the saved spelling distinct from the installed path
                // while the native re-review observes its directory object.
                let mut request = draft.request.clone();
                let alias_text = alias.to_str().context("source alias")?;
                request.registration = ProjectRegistration::new(
                    alias_text.into(),
                    request.registration.data_root.clone(),
                    request.registration.collection.clone(),
                )?;
                request.sources[0].canonical_path = alias_text.into();
                let error = airk_catalog_control::catalog_index_setup::review(&fixture.control, &request)
                    .err()
                    .with_context(|| format!("raw review accepted {role} through {alias:?}"))?;
                assert!(error.is::<airk_store::service::registry::SourceBoundary>(), "{role}: {error:#}");

                let overlap = review(&alias).await?;
                assert!(
                    matches!(overlap, ControlResponse::Failure { ref code } if code == "index_setup_paths_overlap"),
                    "{role}: {}",
                    serde_json::to_string(&overlap)?
                );
            }
        }
        // Change the native placement of the reviewed source before commit.
        fs::remove_dir(&distinct)?;
        let made = Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&distinct)
            .arg(&paths[0])
            .creation_flags(0x0800_0000)
            .output()?;
        assert!(made.status.success(), "{made:?}");
        let key = draft.request.key.clone();
        let caller = draft.request.caller;
        let commit = airk_cli::service_runtime::request(
            &fixture.control,
            ControlMethod::CatalogIndexSetupApply { draft },
        ).await;
        fs::remove_dir(&distinct)?;
        let commit = commit?;
        assert!(
            matches!(commit, ControlResponse::Failure { ref code } if code == "index_setup_paths_overlap"),
            "aliased source was accepted at commit or refused for another reason: {}",
            serde_json::to_string(&commit)?,
        );
        let saved = ServiceRegistry::open_saved(&fixture.control)?;
        assert!(saved.index_setup_receipt(caller, &key)?.is_none());
        Ok::<_, anyhow::Error>(())
    }.await;
    fs::remove_dir(&junction)?;
    assert!(paths.iter().all(|path| path.is_dir()));
    assert!(!base.join("alias-index").exists());
    result?;
    Ok(())
}

#[tokio::test]
async fn owner_tree_pages_through_the_pipe_at_16_kib_with_unexamined_repositories() -> Result<()> {
    use airk_core::evidence_report::CoverageGap;
    use std::collections::BTreeSet;

    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let source = Path::new(&fixture.registrations[2].root);
    for n in 0..64 {
        let marker = source.join(format!("unexamined-{n:02}-{}", "x".repeat(80)));
        fs::create_dir_all(&marker)?;
        fs::write(marker.join(".git"), "invalid repository marker\n")?;
    }
    let _service = fixture.start().await?;
    publish(&fixture, 2, &[]).await?;
    let mut request = owner_tree_request(&fixture);
    request["limits"] = json!({"max_bytes": 16 * 1024});
    let mut tokens = BTreeSet::new();
    for expected in [".", "api", "api-other", "impl", "private"] {
        let mut pipe = raw_owner_tree(&fixture, request.clone()).await?;
        let (reply, payload): (ControlResponse, _) =
            airk_ipc::endpoint::read_message_sized(&mut pipe, Duration::from_secs(5), 16 * 1024)
                .await?
                .context("owner tree closed before the first reply byte")?;
        let ControlResponse::LocationTree { reply } = reply else {
            anyhow::bail!("expected a tree page: {}", serde_json::to_string(&reply)?);
        };
        assert!(payload <= 16 * 1024);
        assert_eq!(
            reply
                .rows
                .iter()
                .map(|row| row.path.as_str())
                .collect::<Vec<_>>(),
            [expected]
        );
        assert!(
            reply
                .status
                .coverage_gaps
                .contains(&CoverageGap::SizeBudget {})
        );
        assert!(
            reply
                .status
                .coverage_gaps
                .iter()
                .any(|gap| matches!(gap, CoverageGap::RepositoryUncertain { .. }))
        );
        if expected == "private" {
            assert_eq!(reply.continuation, None);
        } else {
            let token = reply.continuation.context("page lost its continuation")?;
            assert!(
                tokens.insert(token.clone()),
                "repeated owner-tree continuation"
            );
            request["continuation"] = json!(token);
        }
    }
    Ok(())
}

fn t07_paged_text() -> String {
    (1..=1400)
        .map(|line| {
            format!("Line {line:04} records the settlement of a private synthetic fixture.\n")
        })
        .collect()
}

fn t07_document_text(page: &Value) -> Result<String> {
    page["result"]["output"]["locations"]
        .as_array()
        .with_context(|| format!("missing document locations: {page}"))?
        .iter()
        .map(|row| row["text"].as_str().context("missing excerpt text"))
        .collect::<Result<String>>()
}

#[tokio::test]
async fn t07_open_document_resumes_after_reconnect_at_16_kib() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let document = t07_paged_text();
    publish(&fixture, 2, &[("docs/t07.md", &document)]).await?;
    let selected = fixture.indexes[2].to_string();
    let scope = format!("folder:{selected}");
    let mut request = json!({"path":"docs/t07.md","max_bytes":16_384});
    let mut joined = String::new();
    let mut tokens = std::collections::BTreeSet::new();
    for page_number in 0..32 {
        let mut open = McpSession::start_configured(&fixture, &scope)?;
        let reply = open.call_mcp(2, "read_source", request.clone())?;
        let page = &reply["result"]["structuredContent"];
        if page.is_null() {
            anyhow::bail!("Open did not return structured evidence: {reply}");
        }
        assert!(
            serde_json::to_vec(page)?.len() <= 16_384,
            "page {page_number}"
        );
        let excerpt = t07_document_text(page)?;
        assert!(!excerpt.is_empty(), "page {page_number}");
        joined.push_str(&excerpt);
        assert!(document.starts_with(&joined), "page {page_number}");
        open.transport.close()?;
        match page["continuation"].as_str() {
            Some(token) => {
                assert!(tokens.insert(token.to_owned()), "repeated continuation");
                request["continuation"] = json!(token);
            }
            None => {
                ensure!(
                    page_number > 0,
                    "the first page did not require a reconnect"
                );
                assert_eq!(joined, document);
                return Ok(());
            }
        }
    }
    anyhow::bail!("the document did not finish in 32 pages")
}

#[tokio::test]
async fn t07_admin_browser_pages_the_document() -> Result<()> {
    use bytes::Bytes;
    use http_body_util::{BodyExt, Full};
    use hyper::{Request, header};
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let document = t07_paged_text();
    publish(&fixture, 2, &[("docs/t07.md", &document)]).await?;
    let endpoint = http::HttpMcpSession::start(&fixture.control, http::Scope::none())?;
    let host = format!("127.0.0.1:{}", endpoint.endpoint.url.port());
    let (mut browser, driver, cookie) =
        open_admin_browser(&fixture.control, &endpoint.endpoint, "/admin/workbench").await?;
    let mut input = json!({
        "base":{"kind":"named","name":fixture.indexes[2]},
        "operation":{"op":"read","input":{"path":"docs/t07.md"}},
        "limits":{"max_bytes":16_384},
    });
    let mut joined = String::new();
    let mut complete = false;
    for page_number in 0..32 {
        let request = Request::post("/admin/api/v1/call/evidence.read")
            .header(header::HOST, &host)
            .header(header::ORIGIN, format!("http://{host}"))
            .header(header::COOKIE, &cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .header("sec-fetch-site", "same-origin")
            .header("x-airk-request", "1")
            .body(Full::new(Bytes::from(input.to_string())))?;
        let response = browser.send_request(request).await?;
        let status = response.status();
        let envelope: Value =
            serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
        assert_eq!(status, 200, "{envelope}");
        assert_eq!(envelope["ok"], true, "{envelope}");
        let page = &envelope["result"]["reply"];
        assert!(
            serde_json::to_vec(page)?.len() <= 16_384,
            "page {page_number}"
        );
        let native = ask(&fixture, input.clone(), Duration::from_secs(5))
            .await?
            .map_err(|error| anyhow::anyhow!("native owner response: {error:?}"))?;
        assert_eq!(page["result"], serde_json::to_value(&native.result)?);
        assert_eq!(page["continuation"], json!(native.continuation));
        assert_eq!(page["context"], json!(native.context));
        joined.push_str(&t07_document_text(page)?);
        assert!(document.starts_with(&joined), "page {page_number}");
        match page["continuation"].as_str() {
            Some(token) => input["continuation"] = json!(token),
            None => {
                ensure!(page_number > 0, "Admin returned no continuation");
                complete = true;
                break;
            }
        }
    }
    drop(browser);
    driver.await??;
    assert!(complete);
    assert_eq!(joined, document);
    Ok(())
}

async fn t07_send_native(
    fixture: &Fixture,
    method: ControlMethod,
) -> Result<airk_cli::local_ipc::Stream> {
    use airk_cli::local_ipc;
    use airk_core::service::{ControlRequest, PROTOCOL_VERSION};
    let mut pipe = local_ipc::connect(&local_ipc::endpoint(&fixture.control, "control")?).await?;
    local_ipc::write_message(
        &mut pipe,
        &ControlRequest {
            protocol: PROTOCOL_VERSION,
            expected_instance: None,
            method,
        },
        Duration::from_secs(5),
    )
    .await?;
    Ok(pipe)
}

#[tokio::test]
async fn t07_native_read_cancellation_precedes_first_write() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    publish(
        &fixture,
        2,
        &[("api/t07_cancel.md", "# Native cancellation witness\n")],
    )
    .await?;
    let request = || -> Result<ControlMethod> {
        Ok(ControlMethod::EvidenceRead {
            request: Box::new(serde_json::from_value(json!({
                "base":{"kind":"named","name":fixture.indexes[2]},
                "operation":{"op":"read","input":{"path":"api/t07_cancel.md"}},
                "usage_client":"unknown",
                "read_attempt":attempt(Duration::from_secs(5))?,
            }))?),
        })
    };
    let control = gate
        .through(async {
            let mut pipe = t07_send_native(&fixture, request()?).await?;
            airk_cli::local_ipc::read_message::<_, ControlResponse>(
                &mut pipe,
                Duration::from_secs(5),
            )
            .await?
            .context("uncancelled evidence read did not return a frame")
        })
        .await?;
    let ControlResponse::EvidenceRead { reply } = control else {
        anyhow::bail!("uncancelled evidence read returned a refusal");
    };
    assert!(serde_json::to_string(&reply.result)?.contains("Native cancellation witness"));

    let trace = gate.arm_trace()?;
    let mut changes = super::fixture_changes::FixtureChanges::watch(&gate.directory)?;
    let pipe = t07_send_native(&fixture, request()?).await?;
    gate.wait_parked().await?;
    drop(pipe);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let observed = fs::read_to_string(&trace)?;
        if observed
            .lines()
            .any(|line| line == "unstarted reply closed without fallback")
        {
            let delivery = observed
                .lines()
                .find(|line| line.starts_with("delivery "))
                .context("missing outcome of the original frame")?;
            assert_eq!(
                delivery, "delivery cancelled=true started=false written=false",
                "{observed}"
            );
            eprintln!("{observed}");
            return Ok(());
        }
        changes
            .changed(deadline)
            .await
            .with_context(|| format!("no cancellation outcome: {observed}"))?;
    }
}

#[tokio::test]
async fn t07_saved_admin_first_chunk_is_suppressed_after_session_revocation() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    publish(&fixture, 2, &[("docs/t07.md", &t07_paged_text())]).await?;
    let ask_native = |method| crate::common::registry::request(&fixture.control, method);
    let deadline_ns = airk_process::monotonic::now_ns()? + 60_000_000_000;
    let ControlResponse::AdminNativeOpened { session, .. } =
        ask_native(ControlMethod::AdminNativeOpen { deadline_ns }).await?
    else {
        anyhow::bail!("native Admin session did not open");
    };
    let status_method = |request_id| -> Result<ControlMethod> {
        Ok(ControlMethod::AdminNativeCall {
            session: session.clone(),
            request_id,
            operation: "indexes.status".into(),
            body: serde_json::value::RawValue::from_string(
                json!({"index_id":fixture.indexes[2]}).to_string(),
            )?,
            deadline_ns,
        })
    };
    let probe = status_method(Incarnation::from_bytes([0x76; 16]))?;
    let ControlResponse::AdminNativeChunk { chunk } = ask_native(probe).await? else {
        anyhow::bail!("a valid native Admin call did not produce its first chunk");
    };
    assert_eq!(
        (chunk.http_status, chunk.offset, chunk.done),
        (200, 0, true)
    );
    let payload: Value = serde_json::from_slice(&chunk.data)?;
    assert_eq!(payload["ok"], true, "{payload}");

    let request_id = Incarnation::from_bytes([0x77; 16]);
    // The chunk hold is after the status reply was saved and before its first write.
    let held = gate.hold("chunk")?;
    let call = ask_native(status_method(request_id)?);
    let action = async {
        held.wait().await?;
        let acknowledgement = ask_native(ControlMethod::AdminNativeClose {
            session: session.clone(),
        })
        .await?;
        assert!(matches!(
            acknowledgement,
            ControlResponse::AdminNativeClosed {}
        ));
        drop(held);
        Ok::<_, anyhow::Error>(())
    };
    let (reply, action) = tokio::join!(call, action);
    action?;
    let error = match reply {
        Err(error) => error,
        Ok(response) => anyhow::bail!(
            "the cancelled request wrote a reply: {}",
            serde_json::to_value(response)?
        ),
    };
    assert_eq!(
        format!("{error:#}"),
        "service disconnected before control response"
    );
    Ok(())
}

#[tokio::test]
async fn t07_midframe_revocation_closes_the_native_pipe_without_a_second_byte() -> Result<()> {
    use tokio::io::AsyncReadExt;
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    publish(&fixture, 2, &PAGES).await?;
    let folder = fixture.indexes[2].to_string();
    for revoke in [false, true] {
        let held = gate.hold("frame")?;
        gate.allow_delivery()?;
        let mut pipe = t07_send_native(
            &fixture,
            ControlMethod::AgentTool {
                name: "search".into(),
                arguments: serde_json::from_value(json!({"query":"wb_page","kind":"definition"}))?,
                scope: Some(format!("folder:{folder}")),
                workspace: None,
                usage_client: airk_core::usage::ClientFamily::Unknown,
                read_attempt: serde_json::from_value(attempt(Duration::from_secs(60))?)?,
            },
        )
        .await?;
        let mut header = [255; 1];
        tokio::time::timeout(Duration::from_secs(5), pipe.read_exact(&mut header)).await??;
        held.wait().await?;
        assert_eq!(
            header,
            [0],
            "the header must start with a native frame length"
        );
        if revoke {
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
            .await?;
        }
        drop(held);
        let mut remaining = Vec::new();
        tokio::time::timeout(Duration::from_secs(5), pipe.read_to_end(&mut remaining)).await??;
        if revoke {
            assert!(
                remaining.is_empty(),
                "revoked private agent frame continued: {remaining:?}"
            );
        } else {
            let mut frame = std::io::Cursor::new([header.as_slice(), &remaining].concat());
            let reply: ControlResponse =
                airk_ipc::frame::read_frame(&mut frame)?.context("unrevoked frame missing")?;
            assert_eq!(frame.position() as usize, frame.get_ref().len());
            let ControlResponse::ToolResult { result } = reply else {
                anyhow::bail!("unrevoked frame was not an agent tool reply");
            };
            assert_eq!(found_in(&result), [json!(fixture.indexes[2])], "{result}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn t07_worker_pipe_delivers_the_512_row_long_path_prefix() -> Result<()> {
    const INNER_FRAME_LIMIT: usize = 1024 * 1024 + 64 * 1024;
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let dir = format!("{}/{}/", "long-a".repeat(13), "long-b".repeat(13));
    let names: Vec<_> = (0..512).map(|n| format!("{dir}row_{n:04}.rs")).collect();
    let files: Vec<_> = names
        .iter()
        .map(|name| (name.as_str(), "// trim_pipe_marker\n"))
        .collect();
    publish(&fixture, 2, &files).await?;
    let frame_log = gate.directory.join("member-frame-bytes");
    fs::write(&frame_log, b"")?;
    let mut request = json!({
        "base":{"kind":"named","name":fixture.indexes[2]},
        "operation":{"op":"search","input":{"query":"trim_pipe_marker","kind":"text","order":"path","limit":32}},
        "limits":{"max_bytes":1_048_576},
    });
    let started = Instant::now();
    let (pages, remainder) = names.as_chunks::<32>();
    assert!(remainder.is_empty());
    for expected in pages {
        let page = gate
            .through(ask(&fixture, request.clone(), Duration::from_secs(60)))
            .await?
            .map_err(|error| anyhow::anyhow!("worker prefix refused: {error:?}"))?;
        let body = serde_json::to_value(&page.result)?;
        let paths: Vec<_> = body["output"]["results"]
            .as_array()
            .context("worker search rows")?
            .iter()
            .map(|row| row["path"].as_str().context("missing long path"))
            .collect::<Result<_>>()?;
        assert_eq!(
            paths.len(),
            expected.len(),
            "prefix stalled at {}: {:?}",
            expected[0],
            page.status.coverage_gaps
        );
        assert_eq!(paths, expected.as_slice());
        request["continuation"] = json!(page.continuation);
    }
    assert_eq!(request["continuation"], Value::Null);
    let sizes: Vec<usize> = fs::read_to_string(&frame_log)?
        .lines()
        .map(str::parse)
        .collect::<std::result::Result<_, _>>()?;
    assert_eq!(sizes.len(), 16, "one worker response per page: {sizes:?}");
    let peak = *sizes.iter().max().context("no worker frames")?;
    assert!(
        sizes[0] < 64 * 1024,
        "first page should fit the ordinary frame: {sizes:?}"
    );
    assert!(
        (768 * 1024..=INNER_FRAME_LIMIT).contains(&peak),
        "worker frame bytes: {sizes:?}"
    );
    eprintln!(
        "worker_reply_json_bytes={sizes:?} elapsed_ms={}",
        started.elapsed().as_millis()
    );
    Ok(())
}
