// SPDX-License-Identifier: Apache-2.0
//! Fixture work and native tool reads that do not depend on the CLI.
//!
//! A test whose subject is a service operation or a native tool calls it over
//! the protected pipe. A test whose subject is the command line uses
//! [`Service::cli`] and the public commands. The native tools stay until T15
//! replaces them; `EvidenceRead` tests send that request themselves.
use super::{Method, Response, Service, ctl, pipe, read_retry, registry};
use airk_core::service::{JobKind, JobOutcome, JobRecord};
use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value};
use std::{
    path::Path,
    time::{Duration, Instant},
};

const READ_ALLOWANCE: Duration = Duration::from_secs(60);
const INDEX_ALLOWANCE: Duration = Duration::from_secs(60);

/// The decoded text body of a successful tool envelope.
pub fn body(envelope: &Value) -> Result<Value> {
    ensure!(envelope["isError"] != true, "{envelope}");
    Ok(serde_json::from_str(
        envelope["content"][0]["text"]
            .as_str()
            .context("tool reply has no text content")?,
    )?)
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
    /// One native tool reply as the service sent it. Explicitly retryable
    /// refusals repeat the unchanged read. A refusal before a tool result is
    /// an error that carries the complete native response.
    pub fn tool(&self, name: &str, arguments: Value) -> Result<Value> {
        self.tool_until(name, arguments, Instant::now() + READ_ALLOWANCE)
    }
    /// The decoded body of a tool reply that must succeed.
    pub fn read_tool(&self, name: &str, arguments: Value) -> Result<Value> {
        body(&self.tool(name, arguments)?)
    }
    /// The typed `error` of a tool read that must be refused, for the caller to
    /// compare with literal values. A reply that is no tool result, such as a
    /// lost pipe or a service failure, is an error here and never a refusal.
    /// Arguments of the wrong shape are refused in plain text: `{"text": …}`.
    pub fn refused_tool(&self, name: &str, arguments: Value) -> Result<Value> {
        let envelope = self.tool(name, arguments)?;
        ensure!(
            envelope["isError"] == true,
            "{name} was not refused: {envelope}"
        );
        let text = envelope["content"][0]["text"]
            .as_str()
            .context("a refusal has no text")?;
        let Ok(body) = serde_json::from_str::<Value>(text) else {
            return Ok(serde_json::json!({ "text": text }));
        };
        ensure!(
            ["content", "facts", "hits", "items", "results"]
                .iter()
                .all(|evidence| body.get(evidence).is_none()),
            "the refusal of {name} carries evidence: {body}"
        );
        ensure!(body["error"].is_object(), "{name} refused untyped: {body}");
        Ok(body["error"].clone())
    }
    /// One open read that names this fixture's folder, the native route that
    /// an HTTPS client without a token takes.
    pub fn open_tool(&self, name: &str, arguments: Value) -> Result<Value> {
        self.open_tool_until(name, arguments, Instant::now() + READ_ALLOWANCE)
    }
    pub fn open_tool_until(&self, name: &str, arguments: Value, until: Instant) -> Result<Value> {
        let arguments = object(arguments)?;
        let tools = self.open_tools();
        super::block_on(async move {
            read_retry::backend(tools.as_ref(), name, &arguments, until, |_| {}).await
        })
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
    pub fn tool_until(&self, name: &str, arguments: Value, until: Instant) -> Result<Value> {
        let arguments = object(arguments)?;
        if self.reviewed.is_some() {
            // The reviewed scope is read through this fixture's window
            // selection over its Index and Project.
            let window = self.window()?;
            let tools = pipe::PipeTools::window(&self.control, window.clone());
            return super::block_on(async move {
                read_retry::backend_for_selection(
                    tools.as_ref(),
                    name,
                    &arguments,
                    &window.selection,
                    &window.source(),
                    until,
                    |_| {},
                )
                .await
            });
        }
        let tools = pipe::PipeTools::project(&self.control, self.project.binding);
        super::block_on(async move {
            read_retry::backend(tools.as_ref(), name, &arguments, until, |_| {}).await
        })
    }
    /// The complete diagnostic status once the fixture's Index is published.
    pub fn published_status(&self) -> Result<Value> {
        let project = self.project.binding.to_string();
        let deadline = Instant::now() + READ_ALLOWANCE;
        loop {
            let value =
                body(&self.tool_until("airk_diagnostics", serde_json::json!({}), deadline)?)?;
            ensure!(
                Instant::now() < deadline,
                "publication observation deadline exhausted"
            );
            if !read_retry::publication_pending(&value, &self.project.collection, &project)? {
                return Ok(value);
            }
            ensure!(
                Instant::now() + Duration::from_millis(25) < deadline,
                "published status unavailable at deadline; cause unknown: {}",
                read_retry::status_summary(&value)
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
