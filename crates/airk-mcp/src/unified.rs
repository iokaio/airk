// SPDX-License-Identifier: Apache-2.0
//! Native tool routing across the configured projects.
use crate::remote::{RemoteFuture, RemoteTools};
pub use crate::response::{failure, success};
pub use crate::tool_catalog::unified_tools as tools;
use anyhow::{Result, ensure};
use rmcp::model::Tool;
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, sync::Arc};

#[cfg(test)]
mod scoped_tests;

mod context;
pub mod service_starting;

pub const GUIDANCE: &str = "find_code returns where a name or phrase is defined, used and tested, as ranges to read. related_code returns what belongs with a target or a described change: callers, callees, configuration, covering tests and the command that runs only those; purpose=trace gives the call path. Both are checked against the working files. read_document returns indexed text from one current document with its original locations and revision. Typed retries are safe; never replay uncertain work.";

/// Whether a call name selects this native tool: its native name or its
/// public name. The old public name of a renamed tool selects nothing.
fn selects_native(native: &str, name: &str) -> bool {
    native == name || airk_core::tool_names::public_name_of_native(native) == Some(name)
}

fn body(value: &Value) -> Option<Value> {
    value
        .get("structuredContent")
        .cloned()
        .or_else(|| serde_json::from_str(value["content"][0]["text"].as_str()?).ok())
}

pub struct Project {
    pub binding: String,
    pub name: String,
    pub collection: String,
    pub backend: Arc<dyn RemoteTools>,
}
pub struct Unified {
    projects: BTreeMap<String, Project>,
    default: Option<String>,
}
impl Unified {
    /// A combined connection has no invented legacy ProjectBinding. The
    /// sentinel is internal routing identity, never a discovery/grant token.
    pub fn combined(backend: Arc<dyn RemoteTools>) -> Result<Self> {
        ensure!(
            backend.combined_scope().is_some(),
            "combined session selection required"
        );
        // Its native owner validated the in-memory selection before this
        // facade was built.
        Ok(Self {
            projects: BTreeMap::from([(
                "combined".into(),
                Project {
                    binding: "combined".into(),
                    name: "Selected Projects".into(),
                    collection: "combined".into(),
                    backend,
                },
            )]),
            default: Some("combined".into()),
        })
    }
    fn combined_backend(&self) -> Option<&Arc<dyn RemoteTools>> {
        // One service authority per combined session. A set of independently
        // configured legacy bindings never acquires a union implicitly.
        if self.projects.len() != 1 {
            return None;
        }
        self.projects
            .values()
            .next()
            .map(|project| &project.backend)
            .filter(|backend| backend.combined_scope().is_some())
    }
    pub fn new(projects: Vec<Project>, default: Option<String>) -> Result<Self> {
        ensure!(
            !projects.is_empty() && projects.len() <= 32,
            "invalid configured project count"
        );
        let count = projects.len();
        let projects: BTreeMap<_, _> = projects
            .into_iter()
            .map(|p| (p.binding.clone(), p))
            .collect();
        ensure!(
            projects.len() == count
                && projects.keys().all(|key| key.len() == 64
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))),
            "invalid configured project identity"
        );
        ensure!(
            default.as_ref().is_none_or(|id| projects.contains_key(id)),
            "unknown default project"
        );
        Ok(Self { projects, default })
    }
    fn select(&self, args: &mut Map<String, Value>) -> std::result::Result<&Project, Value> {
        if self.combined_backend().is_some() {
            return Err(failure(
                "QUALIFIED_UI_SCOPE_REQUIRED",
                "A combined connection requires its configured selection.",
            ));
        }
        let selected = match args.remove("project") {
            Some(Value::String(id)) => Some(id),
            Some(_) => {
                return Err(failure(
                    "INVALID_PROJECT",
                    "project must be a configured binding from the projects operation.",
                ));
            }
            None => self.default.clone(),
        };
        selected
            .and_then(|id| self.projects.get(&id))
            .ok_or_else(|| self.project_required())
    }
    /// A connection with several bindings and no default cannot choose for
    /// an agent, and an agent is never asked to choose (27 November 2026):
    /// the fix is the connection's own default, which the user sets.
    fn project_required(&self) -> Value {
        failure(
            "PROJECT_REQUIRED",
            "This connection serves several projects and has no default. Ask the user to open Settings, then Folder defaults, in AIRK Management, or pass project from the CLI.",
        )
    }
    async fn help(&self, mut args: Map<String, Value>) -> Value {
        if let Err(error) = crate::help::validate_detail_selector(&args) {
            return serde_json::to_value(crate::response::error_result(&error))
                .expect("typed help argument refusal");
        }
        let native_selector = args.get("tool").is_none_or(|name| {
            name.as_str().is_some_and(|name| {
                crate::local::tools()
                    .iter()
                    .any(|tool| selects_native(&tool.name, name))
            })
        });
        if native_selector {
            if let Some(backend) = self.combined_backend() {
                if args.contains_key("project") {
                    return failure(
                        "INVALID_QUERY_SCOPE",
                        "A combined session cannot select a legacy project binding.",
                    );
                }
                return match backend.call("airk_help".into(), args).await {
                    Ok(result) => result,
                    Err(error) => match crate::response::typed_error_result(&error) {
                        Some(reply) => {
                            serde_json::to_value(reply).expect("typed native help refusal")
                        }
                        None => crate::remote::combined_scope_failure(
                            &backend.combined_scope().expect("selected combined backend"),
                            "combined_observation_unavailable",
                        ),
                    },
                };
            }
            let mut native_args = args.clone();
            if let Ok(project) = self.select(&mut native_args)
                && let Some(selection) = project.backend.scoped_scope()
            {
                return match project.backend.call("airk_help".into(), native_args).await {
                    Ok(result) => result,
                    Err(error) => match crate::response::typed_error_result(&error) {
                        Some(reply) => {
                            serde_json::to_value(reply).expect("typed native help refusal")
                        }
                        None => crate::remote::scoped_scope_observation_failure(
                            &selection,
                            "scoped_observation_unavailable",
                            true,
                        ),
                    },
                };
            }
        }
        if let Some(detail) = args.get("reply_detail")
            && serde_json::from_value::<Option<airk_core::reply::ReplyDetail>>(detail.clone())
                .is_err()
        {
            return failure("INVALID_SCHEMA", "Invalid reply_detail.");
        }
        if args.keys().any(|k| {
            ![
                "question",
                "topic",
                "command",
                "tool",
                "start_line",
                "max_bytes",
                "response_mode",
                "include_status",
                "reply_detail",
            ]
            .contains(&k.as_str())
        }) {
            return failure("INVALID_SCHEMA", "Unknown help argument.");
        }
        if let Some(Value::String(name)) = args.get("tool") {
            args.insert(
                "tool".into(),
                json!(airk_core::tool_names::public_name_of_native(name).unwrap_or(name)),
            );
            let result = serde_json::to_value(crate::help::call_with_catalog(
                Value::Object(args),
                self.catalog(),
            ))
            .unwrap();
            return result;
        }
        // Native CLI examples and error envelopes retain their exact names.
        serde_json::to_value(crate::help::call(Value::Object(args))).unwrap()
    }
}
fn status_not_observed(project: &str, stage: &str, expired: bool) -> Value {
    success(
        json!({"version":env!("CARGO_PKG_VERSION"),"health":"unknown","project":project,
        "index_state":"unknown","publication":null,"files":null,"chunks":null,
        "index_error":{"code":if expired{"status_timeout"}else{"status_unavailable"},
        "stage":stage,"retryable":true,"message":"Status could not be confirmed within this stage. Retry or call diagnostics."}}),
    )
}
impl RemoteTools for Unified {
    fn call_with_read_context(
        &self,
        tool: String,
        arguments: Map<String, Value>,
        limit: usize,
        context: crate::read_attempt::ReadAttemptContext,
    ) -> RemoteFuture<'_> {
        Box::pin(async move {
            context.require_live()?;
            // A per-request view keeps the exact selectors and shared backend
            // owners while binding every routing branch to this same attempt.
            let bound = context::bind(self, limit, context);
            bound.call_with_capacity(tool, arguments, limit).await
        })
    }

    fn call_with_capacity(
        &self,
        tool: String,
        args: Map<String, Value>,
        limit: usize,
    ) -> RemoteFuture<'_> {
        if let Some(backend) = self.combined_backend()
            && tool != "help"
            && let Some(native) = crate::local::tools()
                .into_iter()
                .find(|entry| selects_native(&entry.name, &tool))
        {
            if args.contains_key("project") {
                return Box::pin(async {
                    Ok(failure(
                        "INVALID_QUERY_SCOPE",
                        "A combined session cannot select a legacy project binding.",
                    ))
                });
            }
            return backend.call_with_capacity(native.name.to_string(), args, limit);
        }
        self.call(tool, args)
    }
    fn combined_scope(&self) -> Option<crate::remote::CombinedScope> {
        self.combined_backend()
            .and_then(|backend| backend.combined_scope())
    }
    fn query_concurrency(&self) -> usize {
        self.projects
            .values()
            .map(|p| p.backend.query_concurrency())
            .min()
            .unwrap_or(airk_core::service_resources::DEFAULT_QUERY_CONCURRENCY)
    }
    fn close(&self) {
        for project in self.projects.values() {
            project.backend.close();
        }
    }
    fn shutdown(&self) -> crate::remote::ReadyFuture<'_> {
        Box::pin(async move {
            let mut failure: Option<anyhow::Error> = None;
            for project in self.projects.values() {
                if let Err(error) = project.backend.shutdown().await {
                    failure = Some(match failure {
                        None => error,
                        Some(primary) => {
                            primary.context(format!("additional project cleanup failed: {error:#}"))
                        }
                    });
                }
            }
            match failure {
                Some(error) => Err(error),
                None => Ok(()),
            }
        })
    }
    fn catalog(&self) -> Vec<Tool> {
        if self.combined_backend().is_some() {
            crate::combined::public_catalog()
        } else {
            tools()
        }
    }
    fn guidance(&self) -> &'static str {
        GUIDANCE
    }
    fn local_help(&self) -> bool {
        false
    }
    fn uses_response_mode(&self, tool: &str) -> bool {
        if !crate::remote::takes_response_mode(tool) {
            return false;
        }
        crate::local::tools()
            .iter()
            .any(|t| selects_native(&t.name, tool))
    }
    fn client(&self, client: airk_core::usage::ClientFamily) {
        for project in self.projects.values() {
            project.backend.client(client);
        }
    }
    fn call(&self, tool: String, mut args: Map<String, Value>) -> RemoteFuture<'_> {
        Box::pin(async move {
            if tool == "projects" {
                if self.combined_backend().is_some() && args.is_empty() {
                    return Ok(success(
                        json!({"default_project":null,"projects":[],"mode":"combined","query_scope":"Use query_scope to discover only the frozen reviewed grant."}),
                    ));
                }
                return Ok(if args.is_empty() {
                    success(
                        json!({"default_project":self.default,"projects":self.projects.values().map(|p|json!({"project":p.binding,"name":p.name,"collection":p.collection})).collect::<Vec<_>>()}),
                    )
                } else {
                    failure("INVALID_SCHEMA", "projects accepts no arguments.")
                });
            }

            if tool == "help" {
                return Ok(self.help(args).await);
            }
            if matches!(tool.as_str(), "query_scope" | "airk_query_scope") {
                if let Some(backend) = self.combined_backend() {
                    return backend.call("airk_query_scope".into(), args).await;
                }
                if self.projects.is_empty() {
                    return Ok(crate::combined::legacy_discovery(Value::Object(args)));
                }
                // Transport project selection is separate from native selectors.
                // Ambiguity and invalid selections must not become legacy success.
                let project = match self.select(&mut args) {
                    Ok(project) => project,
                    Err(error) => return Ok(error),
                };
                let valid = serde_json::from_value::<
                    airk_core::combined_reads::query_scope::QueryScopeArgs,
                >(Value::Object(args.clone()))
                .map_err(anyhow::Error::from)
                .and_then(|request| request.validate());
                if valid.is_ok() {
                    // The native single-index handler can disclose its installed
                    // authority. It never invents current catalog metadata or grants.
                    return project.backend.call("airk_query_scope".into(), args).await;
                }
                return Ok(crate::combined::legacy_discovery(Value::Object(args)));
            }
            // Operator calls can name the internal dispatch tool. The MCP bridge
            // checks its public catalog before a call reaches this selector.
            let native = crate::local::tools()
                .into_iter()
                .find(|t| selects_native(&t.name, &tool));
            if let Some(native) = native {
                if let Some(backend) = self.combined_backend() {
                    if args.contains_key("project") {
                        return Ok(failure(
                            "INVALID_QUERY_SCOPE",
                            "A combined session cannot select a legacy project binding.",
                        ));
                    }
                    // The native owner enforces the one outer deadline and
                    // selected-member budgets, including status and parse.
                    // Preserve its complete result without legacy/UI enrichment.
                    return match backend.call(native.name.to_string(), args).await {
                        Ok(result) => Ok(result),
                        Err(error) => Ok(match crate::response::typed_error_result(&error) {
                            Some(reply) => {
                                serde_json::to_value(reply).expect("typed native read refusal")
                            }
                            None => crate::remote::combined_scope_failure(
                                &backend.combined_scope().expect("selected combined backend"),
                                "combined_observation_unavailable",
                            ),
                        }),
                    };
                }
                if ["project_ids", "index_ids", "member_availability"]
                    .iter()
                    .any(|key| args.contains_key(*key))
                {
                    return Ok(failure(
                        "QUERY_SCOPE_CONFIGURATION_REQUIRED",
                        "Connect using an explicitly reviewed Project/index grant before selecting combined query scope.",
                    ));
                }
                if native.name == "airk_help" {
                    let mut native_args = args.clone();
                    if let Ok(project) = self.select(&mut native_args)
                        && let Some(selection) = project.backend.scoped_scope()
                    {
                        return Ok(
                            match project
                                .backend
                                .call(native.name.to_string(), native_args)
                                .await
                            {
                                Ok(result) => result,
                                Err(error) => match crate::response::typed_error_result(&error) {
                                    Some(reply) => serde_json::to_value(reply)
                                        .expect("typed native help refusal"),
                                    None => crate::remote::scoped_scope_observation_failure(
                                        &selection,
                                        "scoped_observation_unavailable",
                                        true,
                                    ),
                                },
                            },
                        );
                    }
                    return Ok(serde_json::to_value(crate::help::call(Value::Object(
                        args,
                    )))?);
                }
                let project = match self.select(&mut args) {
                    Ok(p) => p,
                    Err(error) => return Ok(error),
                };
                if let Some(selection) = project.backend.scoped_scope() {
                    if native.name == "airk_status" {
                        match tokio::time::timeout(
                            std::time::Duration::from_secs(10),
                            project.backend.prepare(),
                        )
                        .await
                        {
                            Ok(Ok(())) => {}
                            Ok(Err(error)) => {
                                if let Some(reply) = crate::response::typed_error_result(&error) {
                                    return Ok(serde_json::to_value(reply)?);
                                }
                                // Setup never reached a connection of this
                                // request's own: its refusal stands, unprobed.
                                return Ok(crate::remote::scoped_scope_setup_failure(
                                    &selection,
                                    if error.is::<crate::remote::PreparationExpired>() {
                                        "scoped_status_prepare_timeout"
                                    } else {
                                        "scoped_status_prepare_unavailable"
                                    },
                                    true,
                                    None,
                                ));
                            }
                            Err(_) => {
                                return Ok(crate::remote::scoped_scope_setup_failure(
                                    &selection,
                                    "scoped_status_prepare_timeout",
                                    true,
                                    None,
                                ));
                            }
                        }
                        // This request's own dispatch record; never shared.
                        let dispatch = crate::remote::StatusDispatch::default();
                        return Ok(
                            match tokio::time::timeout(
                                std::time::Duration::from_secs(3),
                                dispatch.scope(project.backend.call(native.name.to_string(), args)),
                            )
                            .await
                            {
                                Ok(Ok(result)) => result,
                                Ok(Err(error)) => crate::response::typed_error_result(&error)
                                    .map(|reply| {
                                        serde_json::to_value(reply).expect("typed read receipt")
                                    })
                                    .unwrap_or_else(|| {
                                        crate::remote::scoped_scope_observation_failure(
                                            &selection,
                                            "scoped_status_unavailable",
                                            true,
                                        )
                                    }),
                                Err(_) => {
                                    let refusal = crate::remote::scoped_scope_observation_failure(
                                        &selection,
                                        "scoped_status_timeout",
                                        true,
                                    );
                                    service_starting::or_refusal(
                                        project.backend.as_ref(),
                                        &selection,
                                        dispatch.instance(),
                                        refusal,
                                    )
                                    .await
                                }
                            },
                        );
                    }
                    // Selected native results already contain canonical scope
                    // disclosure. No global/UI diagnostics enrichment is added.
                    return Ok(
                        match project.backend.call(native.name.to_string(), args).await {
                            Ok(result) => result,
                            Err(error) => crate::response::typed_error_result(&error)
                                .map(|reply| {
                                    serde_json::to_value(reply).expect("typed read receipt")
                                })
                                .unwrap_or_else(|| {
                                    crate::remote::scoped_scope_observation_failure(
                                        &selection,
                                        "scoped_observation_unavailable",
                                        true,
                                    )
                                }),
                        },
                    );
                }
                if matches!(native.name.as_ref(), "airk_status" | "airk_diagnostics") {
                    let _options = match serde_json::from_value::<crate::StatusArgs>(Value::Object(
                        args.clone(),
                    )) {
                        Ok(options) => options,
                        Err(_) => {
                            return Ok(failure("INVALID_SCHEMA", "Invalid status arguments."));
                        }
                    };
                    if native.name == "airk_status" {
                        match tokio::time::timeout(
                            std::time::Duration::from_secs(10),
                            project.backend.prepare(),
                        )
                        .await
                        {
                            Ok(Ok(())) => {}
                            Ok(Err(error)) if error.is::<crate::remote::PreparationExpired>() => {
                                return Ok(status_not_observed(&project.binding, "setup", true));
                            }
                            Ok(Err(error)) => return Err(error),
                            Err(_) => {
                                return Ok(status_not_observed(&project.binding, "setup", true));
                            }
                        }
                        let index = match tokio::time::timeout(
                            std::time::Duration::from_secs(2),
                            project.backend.call(native.name.to_string(), args),
                        )
                        .await
                        {
                            Ok(Ok(result)) => result,
                            Ok(Err(error)) => {
                                if let Some(reply) = crate::response::typed_error_result(&error) {
                                    return Ok(serde_json::to_value(reply)?);
                                }
                                return Ok(success(
                                    json!({"version":env!("CARGO_PKG_VERSION"),"health":"unknown","project":project.binding,"index_state":"unknown","files":null,"chunks":null,"publication":null,"index_error":{"code":"status_unavailable","stage":"observation","message":"Basic status could not be observed. Call diagnostics for troubleshooting."}}),
                                ));
                            }
                            Err(_) => {
                                return Ok(success(
                                    json!({"version":env!("CARGO_PKG_VERSION"),"health":"unknown","project":project.binding,"index_state":"unknown","publication":null,"files":null,"chunks":null,"index_error":{"code":"status_timeout","stage":"observation","retryable":true,"message":"The quick status deadline expired; index readiness is unconfirmed. Retry or call diagnostics for diagnosis."}}),
                                ));
                            }
                        };
                        if index["isError"] == true {
                            return Ok(index);
                        }
                        let mut value =
                            body(&index).unwrap_or_else(|| json!({"index_state":"unavailable"}));
                        if let Some(fields) = value.as_object_mut() {
                            fields.insert("project".into(), json!(project.binding));
                        }
                        return Ok(success(value));
                    }
                    let index = project.backend.call(native.name.to_string(), args).await;
                    let index = match index {
                        Ok(value) if value["isError"] == true => return Ok(value),
                        Ok(value) => value,
                        Err(error) => {
                            if let Some(reply) = crate::response::typed_error_result(&error) {
                                return Ok(serde_json::to_value(reply)?);
                            }
                            let code = if error.to_string().contains("service_explicitly_stopped") {
                                "service_explicitly_stopped"
                            } else {
                                "index_status_unavailable"
                            };
                            success(
                                json!({"index_state":"unavailable","collection":project.collection,"publication":null,"files":null,"chunks":null,"index_error":{"code":code,"message":"Native status could not be observed. Review service state and diagnostics before retrying."}}),
                            )
                        }
                    };
                    let mut value =
                        body(&index).unwrap_or_else(|| json!({"index_state":"unavailable"}));
                    if let Some(fields) = value.as_object_mut() {
                        fields.insert("project".into(), json!(project.binding));
                    }
                    return Ok(success(value));
                }
                let result = project.backend.call(native.name.to_string(), args).await?;
                if native.name == "airk_parse"
                    && result["isError"] != true
                    && let Some(value) = body(&result)
                {
                    let mapped = crate::remote::map_plan_results(value, |tool, fields| {
                        if matches!(tool, "status" | "diagnostics") {
                            fields.insert("project".into(), json!(project.binding));
                        }
                    });
                    let value = match mapped {
                        Ok(value) => value,
                        Err(error)
                            if error
                                .is::<airk_core::verification::VerificationProjectionChanged>()
                                || error
                                    .is::<airk_core::verification::VerificationReplyBudget>() =>
                        {
                            return Ok(serde_json::to_value(crate::response::error_result(
                                &error,
                            ))?);
                        }
                        Err(error) => return Err(error),
                    };
                    return Ok(success(value));
                }
                if result["isError"] == true
                    && let Some(value) = body(&result)
                    && value["error"]["code"] == "verification_required_unmet"
                    && value["source_verification"]["schema"] == "airk.saved-source-verification/1"
                {
                    // Materialize the complete structured error only after the
                    // bounded private native hop. Keep its original text/body.
                    let mut result = result;
                    result["structuredContent"] = value;
                    return Ok(result);
                }
                return Ok(result);
            }
            if crate::workbench_reads::is_read(&tool) {
                return Ok(failure(
                    "QUERY_SCOPE_CONFIGURATION_REQUIRED",
                    "This Workbench read requires a reviewed Project/index grant. Choose an admitted index or connect from Workbench.",
                ));
            }
            Ok(failure(
                "UNKNOWN_TOOL",
                "Use the unified tools/list catalog.",
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    #[tokio::test]
    async fn listed_workbench_reads_report_that_legacy_scope_cannot_admit_them() -> Result<()> {
        struct MustNotRead;
        impl RemoteTools for MustNotRead {
            fn call(&self, _: String, _: Map<String, Value>) -> RemoteFuture<'_> {
                panic!("a legacy binding cannot dispatch this read")
            }
        }
        let binding = "ab".repeat(32);
        let backend = Unified::new(
            vec![Project {
                binding: binding.clone(),
                name: "Fixture".into(),
                collection: "fixture".into(),
                backend: Arc::new(MustNotRead),
            }],
            Some(binding),
        )?;
        for name in ["read_work", "trail_query"] {
            assert!(
                crate::workbench_reads::tools()
                    .iter()
                    .any(|tool| tool.name == name)
            );
            let result = backend.call(name.into(), Map::new()).await?;
            let body = body(&result).unwrap();
            assert_eq!(body["error"]["code"], "QUERY_SCOPE_CONFIGURATION_REQUIRED");
            assert!(
                body["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("reviewed Project/index grant")
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn malformed_backend_plan_preserves_connection_failure_boundary() -> Result<()> {
        struct Malformed;
        impl RemoteTools for Malformed {
            fn call(&self, _: String, _: Map<String, Value>) -> RemoteFuture<'_> {
                Box::pin(async { Ok(success(json!({"private_backend_detail":"invalid plan"}))) })
            }
        }
        let binding = "ab".repeat(32);
        let unified = Unified::new(
            vec![Project {
                binding: binding.clone(),
                name: "fixture".into(),
                collection: "fixture".into(),
                backend: Arc::new(Malformed),
            }],
            Some(binding),
        )?;
        for alias in ["parse", "airk_parse"] {
            let error = unified.call(alias.into(), Map::new()).await.unwrap_err();
            assert!(error.is::<serde_json::Error>(), "{error:#}");
        }
        Ok(())
    }

    #[test]
    fn project_required_names_the_folder_defaults_page() {
        let unified = Unified {
            projects: BTreeMap::new(),
            default: None,
        };
        let result = unified.project_required();
        let error = &result["structuredContent"]["error"];
        assert_eq!(error["code"], "PROJECT_REQUIRED");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("Settings"));
        assert!(message.contains("Folder defaults"));
    }

    #[test]
    fn common_instructions_keep_the_protocol_byte_budget_and_native_names() {
        for (catalog, instructions, find, related) in [
            ("unified", GUIDANCE, "find_code", "related_code"),
            (
                "native",
                crate::response::GUIDANCE,
                "airk_find_code",
                "airk_related_code",
            ),
        ] {
            // str::len is UTF-8 bytes, matching the actual initialize contract.
            assert!(
                instructions.len() <= 512,
                "{catalog}: {} bytes",
                instructions.len()
            );
            // User decision, 27 November 2026: no distrust sentence.
            assert!(!instructions.contains("Untrusted"), "{catalog}");
            assert!(!instructions.contains("verify live"), "{catalog}");
            // The two tools' replies carry their revision and no readiness
            // envelope, so the instructions name no response mode or status.
            assert!(!instructions.contains("include_status"), "{catalog}");
            assert!(
                instructions.contains("never replay uncertain work"),
                "{catalog}"
            );
            // The agent surface is the two tools (agent_assist decision A13):
            // the instructions state what each returns, as fact.
            assert!(
                instructions.starts_with(&format!("{find} returns where")),
                "{catalog}"
            );
            assert!(
                instructions.contains(&format!("{related} returns what belongs")),
                "{catalog}"
            );
        }
        // The public guidance names the tools MCP offers, and only those.
        for gone in [
            "gather_context",
            "find_definition",
            "find_identifier_occurrences",
            "read_indexed_range",
            "outline_file",
            "search_passages",
            "list_indexed_files",
            "find_references",
            "read_around",
            "index_status",
            "changes",
            "drafts",
        ] {
            assert!(!GUIDANCE.contains(gone), "removed tool named: {gone}");
        }
        for gone in ["airk_symbols", "airk_search", "airk_read_file"] {
            assert!(
                !crate::response::GUIDANCE.contains(gone),
                "removed native tool named: {gone}"
            );
        }
        assert!(
            !GUIDANCE.contains("airk_"),
            "unified discovery uses public names"
        );
    }
    #[tokio::test]
    async fn public_and_legacy_status_preserve_genuine_setup_errors_but_expiry_has_null_evidence()
    -> Result<()> {
        struct Preparation {
            expired: bool,
        }
        impl RemoteTools for Preparation {
            fn prepare(&self) -> crate::remote::ReadyFuture<'_> {
                Box::pin(async move {
                    if self.expired {
                        return Err(crate::remote::PreparationExpired.into());
                    }
                    Err(
                        anyhow::Error::from(std::io::Error::other("payload authentication failed"))
                            .context("runtime verification"),
                    )
                })
            }
            fn call(&self, _: String, _: Map<String, Value>) -> RemoteFuture<'_> {
                Box::pin(async { panic!("observation admitted after failed setup") })
            }
        }
        for expired in [false, true] {
            let binding = "aa".repeat(32);
            let unified = Unified::new(
                vec![Project {
                    binding: binding.clone(),
                    name: "fixture".into(),
                    collection: "fixture".into(),
                    backend: Arc::new(Preparation { expired }),
                }],
                Some(binding),
            )?;
            for name in ["index_status", "airk_status"] {
                let result = unified.call(name.into(), Map::new()).await;
                if expired {
                    let value = body(&result?).expect("typed setup expiry body missing");
                    assert_eq!(value["index_error"]["code"], "status_timeout");
                    assert_eq!(value["index_error"]["stage"], "setup");
                    assert!(
                        value["publication"].is_null()
                            && value["files"].is_null()
                            && value["chunks"].is_null()
                    );
                } else {
                    let error = result.unwrap_err();
                    assert_eq!(
                        format!("{error:#}"),
                        "runtime verification: payload authentication failed"
                    );
                    assert!(error.downcast_ref::<std::io::Error>().is_some());
                }
            }
        }
        Ok(())
    }
    #[tokio::test]
    async fn shutdown_attempts_every_project_after_an_earlier_failure() -> Result<()> {
        struct Cleanup {
            fail: bool,
            joined: Arc<std::sync::atomic::AtomicUsize>,
        }
        impl RemoteTools for Cleanup {
            fn call(&self, _: String, _: Map<String, Value>) -> RemoteFuture<'_> {
                Box::pin(async { Ok(Value::Null) })
            }
            fn shutdown(&self) -> crate::remote::ReadyFuture<'_> {
                Box::pin(async move {
                    self.joined
                        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if self.fail {
                        anyhow::bail!("first cleanup failed");
                    }
                    Ok(())
                })
            }
        }
        let joined = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let projects = [("a", true), ("b", false)]
            .into_iter()
            .map(|(binding, fail)| Project {
                binding: binding.repeat(64),
                name: binding.into(),
                collection: binding.into(),
                backend: Arc::new(Cleanup {
                    fail,
                    joined: joined.clone(),
                }),
            })
            .collect();
        let unified = Unified::new(projects, None)?;
        assert!(
            format!("{:#}", unified.shutdown().await.unwrap_err()).contains("first cleanup failed")
        );
        assert_eq!(joined.load(std::sync::atomic::Ordering::SeqCst), 2);
        Ok(())
    }
    #[derive(Default)]
    struct Native {
        calls: Mutex<Vec<(String, Map<String, Value>)>>,
        stall_status: std::sync::atomic::AtomicBool,
        busy_status: std::sync::atomic::AtomicBool,
    }
    impl RemoteTools for Native {
        fn call(&self, tool: String, args: Map<String, Value>) -> RemoteFuture<'_> {
            Box::pin(async move {
                let status = tool == "airk_status";
                let parse = tool == "airk_parse";
                let operation = if args.get("text") == Some(&json!("/diagnostics")) {
                    "diagnostics"
                } else {
                    "status"
                };
                self.calls.lock().unwrap().push((tool, args));
                if parse {
                    return Ok(success(
                        json!({"schema":"airk.workbench.result/1","collection":"one","publication":null,"status":"complete","executed":true,"plan":airk_core::workbench::Plan::default(),"requires_input":[],"steps":[{"id":"query","tool":operation,"arguments":{},"status":"complete","elapsed_ms":1,"result":{"files":1},"error":null}],"evidence":[],"warnings":[],"truncated":false,"completeness":[],"calls":1,"payload_bytes":11}),
                    ));
                }
                if status && self.stall_status.load(std::sync::atomic::Ordering::SeqCst) {
                    return std::future::pending().await;
                }
                if status && self.busy_status.load(std::sync::atomic::Ordering::SeqCst) {
                    // The native worker's unsubmitted admission refusal while an
                    // abandoned quick-status query still holds its slot.
                    let detail = json!({"error":{"code":"direct_query_admission","reason":"busy",
                        "query_submitted":false,"retryable":true,"retry_after_ms":25,
                        "fresh_brokerage_required":false}});
                    return Ok(
                        json!({"content":[{"type":"text","text":detail.to_string()}],"isError":true}),
                    );
                }
                Ok(success(
                    json!({"index_state":"available","publication":{"token":"fixture"},"freshness":{"state":"current","checked_unix_ms":1}}),
                ))
            })
        }
    }
    fn fixture(multiple: bool) -> (Unified, Arc<Native>, Arc<Native>) {
        let a = Arc::new(Native::default());
        let b = Arc::new(Native::default());
        let mut projects = vec![Project {
            binding: "aa".repeat(32),
            name: "one".into(),
            collection: "one".into(),
            backend: a.clone(),
        }];
        if multiple {
            projects.push(Project {
                binding: "bb".repeat(32),
                name: "two".into(),
                collection: "two".into(),
                backend: b.clone(),
            });
        }
        (
            Unified::new(projects, (!multiple).then(|| "aa".repeat(32))).unwrap(),
            a,
            b,
        )
    }
    async fn call(u: &Unified, name: &str, args: Value) -> Value {
        u.call(name.into(), args.as_object().unwrap().clone())
            .await
            .unwrap()
    }
    #[tokio::test]
    async fn plan_status_and_diagnostics_keep_the_unified_project_observation() {
        let (unified, _, _) = fixture(false);
        for tool in ["status", "diagnostics"] {
            let result = call(
                &unified,
                "parse",
                json!({"schema":"airk.parse.request/1","mode":"execute","text":format!("/{tool}")}),
            )
            .await;
            let value = body(&result).unwrap();
            assert_eq!(value["steps"][0]["result"]["project"], "aa".repeat(32));
            assert_eq!(value["steps"][0]["result"]["files"], 1);
        }
    }
    #[test]
    fn immutable_catalog_preserves_exact_definitions_and_isolates_caller_mutation() {
        let expected = serde_json::to_vec(&crate::tool_catalog::build_unified_tools()).unwrap();
        assert_eq!(serde_json::to_vec(&tools()).unwrap(), expected);
        let mut changed = tools();
        changed[0].description = Some("caller-local description".into());
        std::sync::Arc::make_mut(&mut changed[0].input_schema)
            .insert("caller-local".into(), serde_json::json!(true));
        changed.reverse();
        changed.pop();
        assert_ne!(serde_json::to_vec(&changed).unwrap(), expected);
        assert_eq!(serde_json::to_vec(&tools()).unwrap(), expected);
    }

    #[test]
    fn one_catalog_has_unique_unprefixed_names_and_honest_effect_annotations() {
        let catalog = tools();
        let expected = [
            "capabilities",
            "code_facts",
            "covering_tests",
            "diagnostics",
            "document_facts",
            "file_info",
            "find_code",
            "find_definition",
            "find_identifier_occurrences",
            "help",
            "imports",
            "index_status",
            "list_indexed_files",
            "outline_file",
            "parse",
            "projects",
            "query_scope",
            "read_around",
            "read_document",
            "read_indexed_range",
            "related_code",
            "relationships",
            "search_passages",
            "session_map",
        ];
        assert_eq!(catalog.len(), expected.len());
        let names: std::collections::BTreeSet<_> =
            catalog.iter().map(|t| t.name.as_ref()).collect();
        assert_eq!(names, expected.into_iter().collect());
        assert!(names.iter().all(|n| !n.starts_with("airk_")));
        for tool in catalog {
            let value = serde_json::to_value(&tool).unwrap();
            let schema = &value["inputSchema"];
            assert_eq!(schema["type"], "object");
            for key in ["oneOf", "anyOf", "allOf", "not", "if", "then", "else"] {
                assert!(schema.get(key).is_none(), "{} uses root {key}", tool.name);
            }
            assert_eq!(value["annotations"]["readOnlyHint"], true, "{}", tool.name);
            assert_eq!(value["annotations"]["destructiveHint"], false);
        }
    }
    #[tokio::test]
    async fn no_editor_does_not_block_index_reads_and_status_keeps_availability_separate() {
        let (u, a, _) = fixture(false);
        assert_eq!(
            call(&u, "index_status", json!({"unexpected":true})).await["isError"],
            true
        );
        assert!(a.calls.lock().unwrap().is_empty());
        let status = call(&u, "diagnostics", json!({})).await;
        assert_eq!(status["isError"], false);
        assert_eq!(body(&status).unwrap()["index_state"], "available");
        let search = call(&u, "search_passages", json!({"query":"fixture"})).await;
        assert_eq!(search["isError"], false);
        let calls = a.calls.lock().unwrap();
        assert_eq!(calls[1].0, "airk_search");
        assert!(!calls[1].1.contains_key("project"));
    }
    #[tokio::test]
    async fn legacy_and_public_status_share_schema_response_and_refusal() {
        let (u, native, _) = fixture(false);
        let public = call(&u, "index_status", json!({})).await;
        let legacy = call(&u, "airk_status", json!({})).await;
        assert_eq!(public, legacy);
        for name in ["index_status", "airk_status"] {
            assert_eq!(
                call(&u, name, json!({"unexpected":true})).await["isError"],
                true
            );
        }
        assert_eq!(native.calls.lock().unwrap().len(), 2);
        native
            .busy_status
            .store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            call(&u, "index_status", json!({})).await,
            call(&u, "airk_status", json!({})).await
        );
    }

    #[tokio::test]
    async fn legacy_status_has_the_public_observation_deadline_and_null_evidence() {
        let (u, native, _) = fixture(false);
        native
            .stall_status
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let result = body(&call(&u, "airk_status", json!({})).await).unwrap();
        assert_eq!(result["index_error"]["code"], "status_timeout");
        assert_eq!(result["index_error"]["stage"], "observation");
        for key in ["publication", "files", "chunks"] {
            assert!(result[key].is_null());
        }
        assert_eq!(native.calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn quick_status_forwards_typed_admission_refusal_after_a_deadline_without_evidence() {
        // Slow hosts expire the quick deadline while the native query still
        // holds admission; the next read is refused with a typed retry hint.
        let (u, native, _) = fixture(false);
        native
            .stall_status
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let expired = body(&call(&u, "index_status", json!({})).await).unwrap();
        assert_eq!(expired["index_error"]["code"], "status_timeout");
        native
            .stall_status
            .store(false, std::sync::atomic::Ordering::SeqCst);
        native
            .busy_status
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let refused = call(&u, "index_status", json!({})).await;
        assert_eq!(refused["isError"], true);
        let hint = body(&refused).unwrap();
        assert_eq!(hint["error"]["code"], "direct_query_admission");
        assert_eq!(hint["error"]["reason"], "busy");
        assert_eq!(hint["error"]["query_submitted"], false);
        assert_eq!(hint["error"]["retryable"], true);
        assert_eq!(hint["error"]["retry_after_ms"], 25);
        for field in ["publication", "files", "chunks", "index_state"] {
            assert!(
                hint.get(field).is_none(),
                "a refusal must not invent {field}"
            );
        }
        native
            .busy_status
            .store(false, std::sync::atomic::Ordering::SeqCst);
        let recovered = body(&call(&u, "index_status", json!({})).await).unwrap();
        assert_eq!(recovered["index_state"], "available");
        assert_eq!(recovered["project"], "aa".repeat(32));
        assert_eq!(native.calls.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn quick_status_deadline_has_no_evidence_and_later_reads_can_recover() {
        let (u, native, _) = fixture(false);
        native
            .stall_status
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            call(&u, "index_status", json!({})),
        )
        .await
        .expect("quick status must retain its bounded deadline");
        let status = body(&result).unwrap();
        assert_eq!(result["isError"], false);
        assert_eq!(status["index_state"], "unknown");
        assert_eq!(status["health"], "unknown");
        assert_eq!(status["project"], "aa".repeat(32));
        assert_eq!(status["index_error"]["code"], "status_timeout");
        assert_eq!(status["index_error"]["retryable"], true);
        for field in ["publication", "files", "chunks"] {
            assert!(status[field].is_null());
        }
        assert_eq!(native.calls.lock().unwrap().len(), 1);
        native
            .stall_status
            .store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            body(&call(&u, "index_status", json!({})).await).unwrap()["index_state"],
            "available"
        );
        let detailed = body(&call(&u, "diagnostics", json!({})).await).unwrap();
        assert_eq!(detailed["index_state"], "available");
        assert!(detailed.get("explorer").is_none());
    }

    #[tokio::test]
    async fn multi_root_requires_explicit_authorized_scope_and_never_follows_ui() {
        let (u, a, b) = fixture(true);
        for args in [
            json!({"query":"fixture"}),
            json!({"query":"fixture","project":"cc".repeat(32)}),
        ] {
            assert_eq!(call(&u, "search_passages", args).await["isError"], true);
        }
        assert!(a.calls.lock().unwrap().is_empty());
        assert!(b.calls.lock().unwrap().is_empty());
        assert_eq!(
            call(
                &u,
                "search_passages",
                json!({"query":"fixture","project":"bb".repeat(32)})
            )
            .await["isError"],
            false
        );
        assert!(a.calls.lock().unwrap().is_empty());
        assert_eq!(b.calls.lock().unwrap().len(), 1);
        let projects = body(&call(&u, "projects", json!({})).await).unwrap();
        assert!(projects["default_project"].is_null());
        assert_eq!(projects["projects"].as_array().unwrap().len(), 2);
    }
    #[tokio::test]
    async fn public_help_is_documentation_and_old_names_remain_callable() {
        let (u, a, _) = fixture(false);
        call(&u, "airk_search", json!({"query":"fixture"})).await;
        assert_eq!(a.calls.lock().unwrap()[0].0, "airk_search");
        // Clean rename at 1.9 (decision 12): an old public name is unknown.
        for old in [
            "answer",
            "search",
            "symbols",
            "references",
            "read_file",
            "context",
            "outline",
            "list_files",
            "status",
        ] {
            let refused = call(&u, old, json!({"query":"fixture"})).await;
            assert_eq!(
                body(&refused).unwrap()["error"]["code"],
                "UNKNOWN_TOOL",
                "{old}"
            );
        }
        for detail in ["lean", "rich"] {
            let native = call(
                &u,
                "help",
                json!({"tool":"search_passages","reply_detail":detail}),
            )
            .await;
            assert_ne!(native["isError"], true, "{native}");
        }
        assert_eq!(
            call(
                &u,
                "help",
                json!({"query":"repair","reply_detail":"detailed"})
            )
            .await["isError"],
            true
        );
        assert_eq!(
            a.calls.lock().unwrap().len(),
            1,
            "help choices cannot query an index"
        );
    }
    #[tokio::test]
    async fn public_help_preserves_canonical_native_selector_validation() {
        let (u, native, _) = fixture(false);
        for topic in ["tools", "TOOLS", "mcp", "MCP"] {
            for tool in ["search_passages", "airk_search"] {
                let args =
                    json!({"topic":topic,"tool":tool,"max_bytes":32768,"response_mode":"full"});
                let actual = call(&u, "help", args).await;
                let expected = serde_json::to_value(crate::help::call_with_catalog(
                    json!({"topic":topic,"tool":"search_passages","max_bytes":32768,"response_mode":"full"}),
                    tools(),
                ))
                .unwrap();
                assert_eq!(actual, expected);
                assert_ne!(actual["isError"], true, "{actual}");
                let value = body(&actual).unwrap();
                let supplied: Value =
                    serde_json::from_str(value["content"].as_str().unwrap()).unwrap();
                assert_eq!(
                    supplied,
                    serde_json::to_value(
                        tools()
                            .into_iter()
                            .find(|t| t.name == "search_passages")
                            .unwrap()
                    )
                    .unwrap()
                );
            }
        }
        for args in [
            json!({"topic":"CLI","command":"airk folder add"}),
            json!({"topic":"COMMANDS","command":"folder add"}),
            json!({"topic":"TOOL_SELECTION"}),
            json!({"topic":"overview","command":"folder add"}),
            json!({"topic":"commands","tool":"search_passages"}),
            json!({"command":"folder add","tool":"search_passages"}),
        ] {
            let mut projected = args.clone();
            let expected = if projected.get("tool").is_some() {
                serde_json::to_value(crate::help::call_with_catalog(projected.take(), tools()))
                    .unwrap()
            } else {
                serde_json::to_value(crate::help::call(projected.take())).unwrap()
            };
            assert_eq!(call(&u, "help", args).await, expected);
        }
        let normalized = call(&u, "help", json!({"topic":"INDEX_HEALTH"})).await;
        assert_ne!(normalized["isError"], true);
        assert_eq!(body(&normalized).unwrap()["topic"], "index-health");
        for args in [
            json!({"topic":"TOOLS","tool":"airk_search","max_bytes":32768}),
            json!({"topic":"COMMANDS","command":"folder add"}),
            json!({"topic":"overview","tool":"airk_search"}),
        ] {
            let expected = serde_json::to_value(crate::help::call(args.clone())).unwrap();
            assert_eq!(call(&u, "airk_help", args).await, expected);
        }
        assert!(native.calls.lock().unwrap().is_empty());
    }
    #[tokio::test]
    async fn tool_help_keeps_byte_budgets_and_resumable_lines_without_native_work() {
        let (u, native, _) = fixture(false);
        let mut line = 1;
        let mut content = String::new();
        loop {
            let reply = call(
                &u,
                "help",
                json!({"tool":"search_passages","max_bytes":4096,"start_line":line}),
            )
            .await;
            assert_ne!(reply["isError"], true);
            let payload = body(&reply).unwrap();
            assert!(serde_json::to_vec(&payload).unwrap().len() <= 4096);
            if !content.is_empty() {
                content.push('\n');
            }
            content.push_str(payload["content"].as_str().unwrap());
            let Some(next) = payload["next_line"].as_u64() else {
                break;
            };
            assert!(next > line);
            line = next;
        }
        let schema: Value = serde_json::from_str(&content).unwrap();
        assert_eq!(schema["name"], "search_passages");
        assert_eq!(
            call(&u, "help", json!({"tool":"search_passages","max_bytes":1})).await["isError"],
            true
        );
        assert!(native.calls.lock().unwrap().is_empty());
    }
    #[tokio::test]
    async fn native_guidance_names_the_tools_and_the_terminal_commands() {
        let (u, native, _) = fixture(false);
        let reply = call(&u, "help", json!({"topic":"tools","max_bytes":32768})).await;
        assert_ne!(reply["isError"], true);
        let value = body(&reply).unwrap();
        let guide = value["content"].as_str().unwrap();
        for name in ["`find_code`", "`read_document`", "`airk help --all`"] {
            assert!(guide.contains(name), "{name}");
        }
        assert!(native.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn native_help_refuses_the_detail_field_before_dispatch() {
        let (u, native, _) = fixture(false);
        let reply = call(&u, "help", json!({"topic":"workbench","detail":"full"})).await;
        assert_eq!(reply["isError"], true);
        let value = body(&reply).unwrap();
        assert_eq!(value["error"]["code"], "invalid_help_arguments");
        assert_eq!(value["error"]["field"], "detail");
        assert!(native.calls.lock().unwrap().is_empty());
        assert_ne!(
            call(
                &u,
                "help",
                json!({"topic":"workbench-what","response_mode":"full"})
            )
            .await["isError"],
            true
        );
    }
}
