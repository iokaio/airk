// SPDX-License-Identifier: Apache-2.0
//! Fixture jobs, public commands and owner status.
use super::{Method, Response, Service, ctl, read_retry, registry};
use airk_core::{
    evidence_read::{EvidenceReadError, EvidenceReadReply, ReadContext},
    service::{JobKind, JobOutcome, JobRecord},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value};
use std::{
    path::Path,
    time::{Duration, Instant},
};

const READ_ALLOWANCE: Duration = Duration::from_secs(60);
const INDEX_ALLOWANCE: Duration = Duration::from_secs(60);
type EvidenceAnswer = Result<EvidenceReadReply, Box<EvidenceReadError>>;

/// The decoded text body of a successful tool envelope.
pub fn body(envelope: &Value) -> Result<Value> {
    ensure!(envelope["isError"] != true, "{envelope}");
    Ok(serde_json::from_str(
        envelope["content"][0]["text"]
            .as_str()
            .context("tool reply has no text content")?,
    )?)
}

/// Submit a typed owner evidence exchange for fixtures that need contexts or pages.
pub async fn owner_evidence(
    control: &Path,
    base: &str,
    operation: Value,
    context: Option<&ReadContext>,
    continuation: Option<&str>,
) -> Result<EvidenceAnswer> {
    let budget = if operation["op"] == "read" {
        airk_core::read_attempt::DOCUMENT_READ_BUDGET
    } else {
        READ_ALLOWANCE
    };
    let request = serde_json::json!({
        "base": {"kind":"named","name":base},
        "operation": operation,
        "context": context,
        "continuation": continuation,
        "usage_client": "cli",
        "read_attempt": registry::read_attempt(Instant::now() + budget)?,
    });
    let method = Method::EvidenceRead {
        request: Box::new(serde_json::from_value(request)?),
    };
    match registry::request(control, method).await? {
        Response::EvidenceRead { reply } => Ok(Ok(*reply)),
        Response::EvidenceReadFailed { error } => Ok(Err(error)),
        other => anyhow::bail!("owner evidence returned {}", serde_json::to_value(other)?),
    }
}

fn object(arguments: Value) -> Result<Map<String, Value>> {
    match arguments {
        Value::Object(arguments) => Ok(arguments),
        other => anyhow::bail!("tool arguments are not an object: {other}"),
    }
}

impl Service {
    /// An in-process `airk` run against exactly this fixture. Public commands
    /// name their folder or group with `--in`; see [`Service::folder`].
    pub fn cli(&self) -> ctl::Ctl {
        let mut command = ctl::Ctl::new();
        command
            .with_fixture_discovery(self.fixture_discovery())
            .arg("--service-runtime-dir")
            .arg(&self.control);
        command
    }
    /// The `data` of a public read. A document that says it is retryable
    /// repeats the same command.
    pub fn ask(&self, arguments: &[&str]) -> Result<Value> {
        let mut command = self.cli();
        command.args(arguments).arg("--json");
        ctl::data(&read_retry::public_read(&command)?)
            .with_context(|| format!("airk {}", arguments.join(" ")))
    }
    /// The `data` of a public command that changes something. It runs once.
    pub fn run(&self, arguments: &[&str]) -> Result<Value> {
        let output = self.cli().args(arguments).arg("--json").output()?;
        ctl::data(&output).with_context(|| format!("airk {}", arguments.join(" ")))
    }
    /// Preview one reviewed change, then apply exactly that review. A removal
    /// also names what it removes. Returns the preview and the applied data.
    pub fn review(&self, arguments: &[&str], confirm: Option<&str>) -> Result<(Value, Value)> {
        let preview = self.run(&[arguments, &["--preview"]].concat())?;
        let request = preview["request_id"]
            .as_str()
            .context("the preview has no request_id")?;
        let mut apply = [arguments, &["--apply", request]].concat();
        if let Some(name) = confirm {
            apply.extend(["--confirm", name]);
        }
        let applied = self.run(&apply)?;
        ensure!(
            applied["request_id"] == request,
            "the applied change names another request: {applied}"
        );
        Ok((preview, applied))
    }
    /// A run of one private registration or recovery command. These keep the
    /// old options and bare documents.
    pub fn private_cli(&self) -> ctl::Ctl {
        let mut command = ctl::Ctl::new();
        command
            .with_fixture_discovery(self.fixture_discovery())
            .arg("--root")
            .arg(&self.project.root)
            .arg("--data-dir")
            .arg(&self.project.data_root)
            .args(["--collection", &self.project.collection])
            .arg("--service-runtime-dir")
            .arg(&self.control)
            .arg("--service-project")
            .arg(self.project.binding.to_string());
        command
    }
    /// The stable ID of this fixture's one folder, for `--in`.
    pub fn folder(&self) -> String {
        self.reviewed_scope().index_id.to_string()
    }
    /// The stable ID of the group that holds this fixture's folder whole.
    pub fn group(&self) -> String {
        self.reviewed_scope().project_id.to_string()
    }
    /// Index this fixture's folder now and wait until its reads are published.
    pub fn index(&self) -> Result<JobRecord> {
        let until = Instant::now() + INDEX_ALLOWANCE;
        let job = self.submit(JobKind::Index)?;
        let job = self.wait_outcome_until(job.id, until);
        ensure!(
            matches!(job.outcome, Some(JobOutcome::Succeeded { .. })),
            "native index failed: {job:?}"
        );
        self.settle_reviewed_index(until)?;
        Ok(job)
    }
    /// Accept one job without waiting for it. A busy or uncertain reply
    /// repeats the same keyed request.
    pub fn submit(&self, kind: JobKind) -> Result<JobRecord> {
        let request = Method::Enqueue {
            project: self.project.binding,
            caller: airk_kernel::service_broker::new_instance_id()?,
            key: self.key(),
            kind,
        };
        let response = self.metadata(request, Instant::now() + INDEX_ALLOWANCE);
        let Response::Job { job } = response else {
            anyhow::bail!("job not accepted: {}", serde_json::to_string(&response)?)
        };
        Ok(job)
    }
    /// A native owner request with the fixture's registered folder as its base.
    pub fn evidence(
        &self,
        operation: Value,
        context: Option<&ReadContext>,
        continuation: Option<&str>,
    ) -> Result<EvidenceAnswer> {
        super::block_on(owner_evidence(
            &self.control,
            &self.folder(),
            operation,
            context,
            continuation,
        ))
    }

    pub fn agent_result(&self, name: &str, arguments: Value) -> Result<Value> {
        let budget = airk_core::read_attempt::read_budget_for_tool(name).min(READ_ALLOWANCE);
        let method = Method::AgentTool {
            name: name.into(),
            arguments: object(arguments)?,
            scope: Some(self.folder()),
            workspace: None,
            usage_client: airk_core::usage::ClientFamily::Cli,
            read_attempt: registry::read_attempt(Instant::now() + budget)?,
        };
        match super::block_on(registry::request(&self.control, method))? {
            Response::ToolResult { result } => body(&result),
            other => anyhow::bail!("agent read returned {}", serde_json::to_value(other)?),
        }
    }

    /// Turn off background watching, so that a test's own edits and reviewed
    /// changes meet no scheduled job.
    pub fn watch_off(&self) -> Result<()> {
        let response = super::block_on(registry::request(
            &self.control,
            Method::ConfigureWatch {
                project: self.project.binding,
                enabled: false,
            },
        ))?;
        ensure!(
            matches!(&response, Response::Watch { observation, .. } if !observation.enabled),
            "watching did not stop: {}",
            serde_json::to_string(&response)?
        );
        Ok(())
    }
    /// One closed owner read under the caller's existing deadline.
    pub fn owner_status_until(&self, deadline: Instant) -> Result<Value> {
        let response = super::block_on(registry::request(
            &self.control,
            Method::IndexStatus {
                project: self.project.binding,
                read_attempt: registry::read_attempt(deadline)?,
            },
        ))?;
        let Response::ToolResult { result } = response else {
            anyhow::bail!("Index status refused: {}", serde_json::to_value(response)?);
        };
        body(&result)
    }

    /// The complete owner status once the fixture's Index is published.
    pub fn published_status(&self) -> Result<Value> {
        self.published_status_until(Instant::now() + READ_ALLOWANCE)
    }

    pub fn published_status_until(&self, deadline: Instant) -> Result<Value> {
        let project = self.project.binding;
        loop {
            let value = self.owner_status_until(deadline)?;
            ensure!(
                Instant::now() < deadline,
                "publication observation deadline exhausted"
            );
            if value["index_state"] == "available" {
                ensure!(
                    value["schema"] == "airk.index.status/3"
                        && value["collection"] == self.project.collection
                        && value["publication"]["token"]
                            .as_str()
                            .is_some_and(|token| token.starts_with("airk-r1:"))
                        && value["files"].is_u64(),
                    "invalid owner status: {value}"
                );
                if self.reviewed.is_some() {
                    ensure!(
                        value["scope_observation"]["members"][0]["index_id"] == self.folder(),
                        "foreign owner status: {value}"
                    );
                } else {
                    ensure!(
                        value["project"] == project.to_string(),
                        "foreign owner status: {value}"
                    );
                }
                return Ok(value);
            }
            ensure!(
                matches!(
                    value["index_state"].as_str(),
                    Some("unavailable" | "unknown")
                ) && matches!(
                    value["index_error"]["code"].as_str(),
                    Some(
                        "index_status_unavailable"
                            | "index_worker_unavailable"
                            | "service_starting"
                    )
                ) && ["publication", "files", "chunks"]
                    .iter()
                    .all(|key| value.get(key) == Some(&Value::Null)),
                "invalid pending owner status: {value}"
            );
            let Response::Health { observation } = self.metadata(Method::Health, deadline) else {
                anyhow::bail!("owner health is unavailable")
            };
            let worker = self.metadata(Method::Worker { project }, deadline);
            ensure!(
                observation.policy.accepting
                    && matches!(&worker, Response::Worker {
                        project: observed, automatic_start_blocked: false, identity, ..
                    } if *observed == project && identity.is_none_or(|id|
                        id.project == project && id.service == observation.instance)),
                "unhealthy or foreign status observation: {}",
                serde_json::to_value(&worker)?
            );
            ensure!(
                Instant::now() + Duration::from_millis(25) < deadline,
                "published status unavailable at deadline: {value}"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    /// One stored configuration document, as the service reads it.
    pub fn settings(&self, view: &str) -> Result<Value> {
        self.settings_document(airk_core::native_reads::NativeRead::Settings {
            view: serde_json::from_value(view.into())?,
            cursor: None,
            max_bytes: 20 << 10,
        })
    }

    /// The configuration a file would give, without applying it.
    pub fn preview_settings(&self, view: &str, file: &Path) -> Result<Value> {
        let path = std::path::absolute(file)?;
        self.settings_document(airk_core::native_reads::NativeRead::ValidateSettingsFile {
            view: serde_json::from_value(view.into())?,
            path: path
                .to_str()
                .context("fixture settings input path is not UTF-8")?
                .to_owned(),
            cursor: None,
            max_bytes: 20 << 10,
        })
    }

    fn settings_document(&self, request: airk_core::native_reads::NativeRead) -> Result<Value> {
        // This test process uses the fixture owner pipe. The frontend preflight
        // would refuse its foreign executable before issuing the native read.
        use airk_core::{native_reads::NativeRead, usage_page};

        let client = airk_core::usage::ClientFamily::Cli;
        let deadline = Instant::now() + READ_ALLOWANCE;
        let mut document = Value::Null;
        let mut expected = None;
        let mut seen = std::collections::BTreeSet::new();
        let mut request = request;
        for _ in 0..256 {
            let response = self.request_until(
                Method::NativeRead {
                    project: self.project.binding,
                    request: request.clone(),
                    usage_client: client,
                },
                deadline,
            )?;
            let result = match response {
                Response::NativeRead { result } => result,
                Response::Failure { code } if code == "native_administrative_legacy" => {
                    super::block_on(async {
                        let mut connection = airk_frontend::project_client::Connection::connect_as(
                            &self.control,
                            self.project.binding,
                            client,
                        )
                        .await?;
                        connection.read_native(request.clone()).await
                    })?
                }
                refused => anyhow::bail!(
                    "fixture settings read refused: {}",
                    serde_json::to_string(&refused)?
                ),
            };
            let page: usage_page::Page = serde_json::from_value(
                airk_frontend::usage_client::require_native_success(result)?,
            )?;
            let identity = (page.digest, page.total_items);
            ensure!(
                expected.get_or_insert_with(|| identity.clone()) == &identity
                    && page.total_items <= 4096
                    && !page.items.is_empty(),
                "fixture settings page changed or exceeded its bound",
            );
            for record in page.items {
                ensure!(
                    seen.insert(serde_json::to_string(&record.path)?),
                    "duplicate settings record"
                );
                usage_page::assemble(&mut document, record)?;
            }
            ensure!(
                seen.len() <= page.total_items,
                "fixture settings records exceeded the declared count"
            );
            if page.cursor.is_none() {
                use sha2::{Digest, Sha256};
                ensure!(
                    seen.len() == page.total_items
                        && identity.0
                            == format!("{:x}", Sha256::digest(serde_json::to_vec(&document)?))
                        && document["project"] == serde_json::to_value(self.project.binding)?,
                    "fixture settings reply has incomplete or crossed scope",
                );
                return document
                    .get_mut("value")
                    .map(Value::take)
                    .context("fixture settings document missing");
            }
            match &mut request {
                NativeRead::Settings { cursor, .. }
                | NativeRead::ValidateSettingsFile { cursor, .. } => {
                    *cursor = page.cursor;
                }
                _ => anyhow::bail!("fixture settings cannot paginate this native read"),
            }
        }
        anyhow::bail!("fixture settings exceeded the page bound")
    }

    /// Submit one configuration draft and return its job once it has an
    /// outcome, failed or not. An error means the draft was never accepted.
    pub fn try_configure(&self, draft: &Value) -> Result<JobRecord> {
        self.job(JobKind::Inspect);
        let prepared = ctl::Ctl::new()
            .args(["service", "prepare-configuration", "--runtime-dir"])
            .arg(&self.control)
            .arg("--service-project")
            .arg(self.project.binding.to_string())
            .input(serde_json::to_vec(draft)?)
            .output()?;
        ensure!(
            prepared.status.success(),
            "configuration was not prepared: {}",
            String::from_utf8_lossy(&prepared.stderr)
        );
        let request = Method::ConfigureProject {
            project: self.project.binding,
            caller: airk_kernel::service_broker::new_instance_id()?,
            key: self.key(),
            request: Box::new(serde_json::from_slice(&prepared.stdout)?),
        };
        let response = self.metadata(request, Instant::now() + INDEX_ALLOWANCE);
        let Response::Job { job } = response else {
            anyhow::bail!(
                "configuration not accepted: {}",
                serde_json::to_string(&response)?
            )
        };
        Ok(self.wait_outcome(job.id))
    }
    /// Pause or resume this fixture's folder through the native operation.
    pub fn pause(&self, paused: bool) -> Result<Response> {
        let response = super::block_on(registry::request(
            &self.control,
            Method::Pause {
                project: self.project.binding,
                paused,
            },
        ))?;
        ensure!(
            matches!(&response, Response::Registered { project } if project.paused == paused),
            "pause state did not change: {}",
            serde_json::to_string(&response)?
        );
        Ok(response)
    }
}

/// Drops the time at which one read derived its freshness report, the only
/// part of that report that two equivalent reads may date differently. For
/// `current` the field names the reconciliation, so there it stays.
pub fn drop_freshness_time(freshness: &mut Value) -> serde_json::Result<()> {
    use airk_core::index_freshness::{FolderFreshness, IndexFreshness};
    let typed: FolderFreshness = serde_json::from_value(freshness.clone())?;
    if typed.state != IndexFreshness::Current
        && let Some(fields) = freshness.as_object_mut()
    {
        fields.remove("checked_unix_ms");
    }
    Ok(())
}

/// [`drop_freshness_time`] for a reply that may carry a report. Another shape
/// under that name stays as it is.
pub fn drop_freshness_report_time(reply: &mut serde_json::Map<String, Value>) {
    if let Some(freshness) = reply.get_mut("freshness") {
        let _ = drop_freshness_time(freshness);
    }
}

// A refresh that is larger than the regular 64 MiB writer cache after LZ4.
// Distinct ASCII lines avoid reducing the fixture to a tiny repeated payload.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub fn write_spill_corpus(source: &Path) -> Result<()> {
    let mut sequence = 1u64;
    let mut bytes = vec![0; 2 << 20];
    for file in 0..40 {
        for line in bytes.as_chunks_mut::<2048>().0 {
            let (newline, text) = line.split_last_mut().context("fixture line")?;
            for unit in text {
                sequence ^= sequence << 13;
                sequence ^= sequence >> 7;
                sequence ^= sequence << 17;
                *unit = b'a' + ((sequence >> 32) % 26) as u8;
            }
            *newline = b'\n';
        }
        std::fs::write(source.join(format!("new-{file:02}.txt")), &bytes)?;
    }
    Ok(())
}
