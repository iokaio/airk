// SPDX-License-Identifier: Apache-2.0
//! Selected-session catalog. The native owner resolves and checks authority.
use crate::tool_catalog::combined_tool;
pub use crate::tool_catalog::limit_per_index_schema;
pub use airk_core::combined_reads::query_scope::{QueryScopeArgs, QueryScopeView};
use rmcp::model::Tool;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Deserialize, Serialize)]
#[serde(transparent)]
pub struct QueryScopeParameters(pub QueryScopeArgs);
impl rmcp::schemars::JsonSchema for QueryScopeParameters {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "QueryScopeArgs".into()
    }
    fn json_schema(_: &mut rmcp::schemars::SchemaGenerator) -> rmcp::schemars::Schema {
        serde_json::from_value(airk_core::combined_reads::query_scope::schema())
            .expect("static query_scope schema")
    }
}

pub fn query_scope_tool(name: &str) -> Tool {
    serde_json::from_value(json!({
        "name":name,
        "description":"Discover only the connection's reviewed Project/index grant. Projects, indexes and sources have bounded pages and revision-bound continuations. recommendations returns bounded metadata-only advice and catalog-checked scope instructions, with optional explicit selection/situation and no cursor or limit. Legacy connections report configuration_required. Never enumerates the machine library, queries evidence or opens sources.",
        "inputSchema":airk_core::combined_reads::query_scope::schema(),
        "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}
    })).expect("static query_scope catalog")
}

/// Same native handler catalog with selectors resolved by the combined owner.
pub fn catalog() -> Vec<Tool> {
    let mut tools: Vec<_> = crate::local::tools()
        .into_iter()
        .map(|tool| {
            if tool.name == "airk_query_scope" {
                tool
            } else {
                combined_tool(tool)
            }
        })
        .collect();
    tools.sort_by(|a, b| a.name.cmp(&b.name));
    tools
}

/// Unified public aliases preserve each native input schema exactly.
pub fn public_catalog() -> Vec<Tool> {
    let native = crate::local::tools();
    let mut tools: Vec<_> = crate::unified::tools()
        .into_iter()
        .map(|mut tool| {
            if tool.name == "query_scope" {
                Arc::make_mut(&mut tool.input_schema)
                    .get_mut("properties")
                    .and_then(Value::as_object_mut)
                    .expect("query scope properties")
                    .remove("project");
            }
            if tool.name != "query_scope"
                && native.iter().any(|entry| {
                    airk_core::tool_names::public_name_of_native(&entry.name)
                        == Some(tool.name.as_ref())
                })
            {
                combined_tool(tool)
            } else {
                tool
            }
        })
        .collect();
    if !tools.iter().any(|tool| tool.name == "query_scope") {
        tools.push(query_scope_tool("query_scope"));
    }
    tools.sort_by(|a, b| a.name.cmp(&b.name));
    tools
}

/// A legacy connection cannot infer a reviewed Project scope from its binding.
pub fn legacy_discovery(arguments: Value) -> Value {
    let result = serde_json::from_value::<QueryScopeArgs>(arguments)
        .map_err(anyhow::Error::from)
        .and_then(|args| airk_core::combined_reads::query_scope::legacy_body(&args));
    match result {
        Ok(body) => crate::unified::success(body),
        Err(_) => crate::unified::failure(
            "INVALID_SCHEMA",
            "Invalid query_scope selectors, cursor or pagination budget.",
        ),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidAgentCodeArguments;

impl InvalidAgentCodeArguments {
    pub const CODE: &str = "invalid_native_arguments";
}

impl std::fmt::Display for InvalidAgentCodeArguments {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(Self::CODE)
    }
}

impl std::error::Error for InvalidAgentCodeArguments {}

/// 1 to `max` bytes of text once trimmed, with no NUL.
fn present(text: &str, max: usize) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty() && trimmed.len() <= max && !trimmed.contains('\0')
}

/// The closed `find_code` arguments, which the service's evidence executor
/// translates into one search. Its reply is always the full one, with the
/// whole status, so a response control passes only when that reply already
/// satisfies it: `response_mode: full`, `reply_detail: rich` and
/// `include_status: true`. Any other value is refused rather than ignored.
pub fn find_code_arguments(
    args: &serde_json::Map<String, Value>,
) -> Result<airk_core::agent_assist::tools::FindRequest, InvalidAgentCodeArguments> {
    use airk_core::agent_assist::tools::{FindRequest, MAX_QUERY_BYTES};
    let parsed: crate::FindCodeArgs = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|_| InvalidAgentCodeArguments)?;
    let accepted = full_reply(&parsed.response, args)
        && present(&parsed.query, MAX_QUERY_BYTES)
        && parsed.path.as_deref().is_none_or(|path| {
            path.is_empty() || airk_core::index_catalog::relative_path(path, false).is_ok()
        })
        && parsed.limit.is_none_or(|limit| (1..=100).contains(&limit));
    if !accepted {
        return Err(InvalidAgentCodeArguments);
    }
    Ok(FindRequest {
        query: parsed.query,
        kind: parsed.kind,
        path: parsed.path,
        limit: parsed.limit,
        detail: parsed.detail,
    })
}

/// The closed `related_code` arguments, which the service's evidence executor
/// runs as one map, and the time that they allow it. The response controls
/// follow the rule of [`find_code_arguments`].
pub fn related_code_arguments(
    args: &serde_json::Map<String, Value>,
) -> Result<(airk_core::change_map::ChangeMapRequest, Option<u64>), InvalidAgentCodeArguments> {
    use airk_core::{
        agent_assist::tools::Purpose,
        change_map::{ChangeMapRequest, ChangeSubject},
        project_profile::RelationshipFocus,
        result_page::{MAP_PAGE, ResultFilters, ResultOrder},
    };
    let parsed: crate::RelatedCodeArgs = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|_| InvalidAgentCodeArguments)?;
    let subject = match (parsed.target, parsed.change) {
        (Some(target), None) => ChangeSubject::Target { target },
        (None, Some(change)) => ChangeSubject::Change { change },
        _ => return Err(InvalidAgentCodeArguments),
    };
    if !full_reply(&parsed.response, args) || parsed.deadline_ms == Some(0) {
        return Err(InvalidAgentCodeArguments);
    }
    let request = ChangeMapRequest {
        subject,
        focus: (parsed.purpose == Some(Purpose::Trace)).then_some(RelationshipFocus::Trace),
        filters: ResultFilters::default(),
        order: ResultOrder::default(),
        limit: parsed.limit.unwrap_or(MAP_PAGE as u32),
    };
    // Decoding checks the form of a map, so the request goes through it.
    let request = serde_json::to_value(request)
        .and_then(serde_json::from_value)
        .map_err(|_| InvalidAgentCodeArguments)?;
    Ok((request, parsed.deadline_ms))
}

/// Whether the one full reply already satisfies the response controls.
fn full_reply(response: &crate::ResponseArgs, args: &serde_json::Map<String, Value>) -> bool {
    matches!(
        response.response_mode,
        None | Some(crate::response::ResponseMode::Full)
    ) && matches!(
        response.reply_detail,
        None | Some(airk_core::reply::ReplyDetail::Rich)
    ) && args.get("include_status") != Some(&Value::Bool(false))
}

/// Parse the same closed native handler inputs before admitting any member.
/// The caller removes only combined controls; native cursors/validators retain
/// their native owner checks when the actual handler executes.
pub fn validate_native_arguments(
    tool: &str,
    args: &serde_json::Map<String, Value>,
) -> anyhow::Result<()> {
    validate_arguments(tool, args, false)
}

/// Window callers can combine the local agent reads over one member.
pub fn validate_window_arguments(
    tool: &str,
    args: &serde_json::Map<String, Value>,
) -> anyhow::Result<()> {
    validate_arguments(tool, args, true)
}

fn validate_arguments(
    tool: &str,
    args: &serde_json::Map<String, Value>,
    window: bool,
) -> anyhow::Result<()> {
    use anyhow::{Context, ensure};
    let name = tool.strip_prefix("airk_").unwrap_or(tool);
    let catalog = crate::local::tools();
    let definition = catalog
        .iter()
        .find(|entry| entry.name.strip_prefix("airk_") == Some(name))
        .context("unknown native read")?;
    let properties = definition.input_schema["properties"]
        .as_object()
        .context("native tool has no object input")?;
    ensure!(
        args.keys().all(|key| properties.contains_key(key)
            // Not advertised, but a saved recipe may hold it: refused by name.
            || key == "exclude_path_prefix" && matches!(name, "search" | "references")),
        "unknown native read argument"
    );
    let value = Value::Object(args.clone());
    macro_rules! typed {
        ($kind:ty) => {
            serde_json::from_value::<$kind>(value.clone())?
        };
    }
    macro_rules! evidence {
        ($args:ident) => {{
            $args.verification.controls().resolve()?;
        }};
    }
    macro_rules! facts {
        ($args:ident) => {{
            evidence!($args);
            airk_core::validate_budget($args.limit, $args.max_bytes)?;
            airk_core::reply::ReplyDetail::compact($args.response.reply_detail, $args.compact)?;
        }};
    }
    match name {
        "search" => {
            let args = typed!(crate::SearchArgs);
            args.node.validate()?;
            evidence!(args);
            airk_core::result_page::ResultFilters::from_recipe(
                args.language,
                args.evidence_kind.map(Into::into),
                args.exclude_path_prefix.is_some(),
            )?;
            airk_core::SearchQuery {
                text: args.query,
                path_prefix: args.path_prefix,
                limit: args.limit.unwrap_or(10),
                max_bytes: args.max_bytes,
            }
            .validate()?;
        }
        "symbols" | "imports" => {
            let args = typed!(crate::FactArgs);
            facts!(args);
        }
        "code_facts" => {
            let args = typed!(crate::CodeFactArgs);
            facts!(args);
        }
        "document_facts" => {
            let args = typed!(crate::DocumentFactArgs);
            facts!(args);
        }
        "outline" => {
            let args = typed!(crate::OutlineArgs);
            facts!(args);
            args.evidence.options()?;
        }
        "file_info" => {
            let args = typed!(crate::PathArgs);
            evidence!(args);
            args.evidence.options()?;
        }
        "read_file" => {
            let args = typed!(crate::ReadArgs);
            evidence!(args);
            args.evidence.options()?;
            airk_core::validate_budget(1, args.max_bytes)?;
            ensure!(
                args.start_line > 0 && args.end_line >= args.start_line,
                "invalid line range"
            );
        }
        "context" => {
            let args = typed!(crate::ContextArgs);
            evidence!(args);
            args.evidence.options()?;
            airk_core::validate_budget(1, args.max_bytes)?;
            ensure!(args.line > 0, "invalid context line");
        }
        "list_files" => {
            let args = typed!(crate::ListArgs);
            evidence!(args);
            airk_core::validate_budget(args.limit, args.max_bytes)?;
        }
        "references" => {
            let args = typed!(crate::ReferenceArgs);
            evidence!(args);
            airk_core::validate_budget(args.limit, args.max_bytes)?;
            airk_core::result_page::ResultFilters::from_recipe(
                args.language,
                args.evidence_kind.map(Into::into),
                args.exclude_path_prefix.is_some(),
            )?;
        }
        "relationships" => {
            let args = typed!(crate::RelationshipArgs);
            evidence!(args);
            airk_core::validate_budget(args.limit, args.max_bytes)?;
            ensure!(
                !args.symbol.is_empty() && args.symbol.len() <= 4096,
                "invalid relationship symbol"
            );
            ensure!(
                matches!(args.direction.as_str(), "incoming" | "outgoing"),
                "invalid relationship direction"
            );
            ensure!(
                (1..=3).contains(&args.hops),
                "relationship hops must be1..3"
            );
        }
        "read_document" => typed!(airk_core::agent_assist::document::DocumentRequest).validate()?,
        "find_code" => {
            find_code_arguments(args)?;
        }
        "related_code" => {
            related_code_arguments(args)?;
        }
        "covering_tests" if window => {
            typed!(crate::CoveringTestsArgs);
        }
        "status" | "diagnostics" => {
            typed!(crate::StatusArgs);
        }
        "capabilities" => {
            typed!(crate::CapabilitiesArgs);
        }
        "help" => {
            let args = typed!(crate::help::HelpArgs);
            ensure!(
                (4096..=32768).contains(&args.max_bytes) && args.start_line > 0,
                "invalid help budget"
            );
        }
        "query_scope" => {
            let args = typed!(QueryScopeArgs);
            args.validate()?;
        }
        "parse" => {
            typed!(crate::ParseArgs);
        }
        _ => anyhow::bail!("unknown native read"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The old Related arguments become one map. A subject that is missing,
    /// doubled or blank, a cursor of version 1 and every private or weaker
    /// control are refused with one code.
    #[test]
    fn related_arguments_become_one_map_or_are_refused() {
        let map = |args: Value| related_code_arguments(args.as_object().unwrap());
        let (request, time_ms) = map(json!({"target":"src/csv.rs:12"})).unwrap();
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            json!({"subject":{"kind":"target","target":"src/csv.rs:12"}, "focus":null,
                "filters":{}, "order":"best", "limit":4})
        );
        assert_eq!(time_ms, None);
        let (request, time_ms) = map(json!({"change":"rename it", "purpose":"trace", "limit":9,
            "deadline_ms":250, "detail":true, "response_mode":"full"}))
        .unwrap();
        assert_eq!(
            serde_json::to_value(&request).unwrap()["subject"],
            json!({"kind":"change","change":"rename it"})
        );
        assert_eq!(
            serde_json::to_value(&request).unwrap()["focus"],
            json!("trace")
        );
        assert_eq!((request.limit, time_ms), (9, Some(250)));
        for refused in [
            json!({}),
            json!({"target":"a","change":"b"}),
            json!({"target":" "}),
            json!({"target":"a","cursor":"c"}),
            json!({"target":"a","limit":0}),
            json!({"target":"a","limit":33}),
            json!({"target":"a","deadline_ms":0}),
            json!({"target":"a","response_mode":"compact"}),
            json!({"target":"a","include_status":false}),
            json!({"target":"a","assist_hook":true}),
        ] {
            let refusal = map(refused.clone()).expect_err(&refused.to_string());
            assert_eq!(refusal.to_string(), "invalid_native_arguments");
        }
    }

    /// The old Find arguments pass only when the one full reply already
    /// satisfies them. A weaker projection, a retired hook flag and a literal
    /// path exclusion are refused, never dropped.
    #[test]
    fn find_accepts_only_the_controls_its_full_reply_satisfies() {
        for accepted in [
            json!({"query":"payout"}),
            json!({"query":"payout","response_mode":null,"reply_detail":null}),
            json!({"query":"payout","response_mode":"full"}),
            json!({"query":"payout","reply_detail":"rich"}),
            json!({"query":"payout","include_status":true,"detail":true}),
        ] {
            find_code_arguments(accepted.as_object().unwrap())
                .unwrap_or_else(|_| panic!("{accepted}"));
        }
        for refused in [
            json!({"query":"payout","response_mode":"terse"}),
            json!({"query":"payout","response_mode":"FULL"}),
            json!({"query":"payout","reply_detail":"lean"}),
            json!({"query":"payout","reply_detail":7}),
            json!({"query":"payout","include_status":false}),
            json!({"query":"payout","include_status":"true"}),
            json!({"query":"payout","assist_hook":false}),
            json!({"query":"payout","assist_profile":"quiet"}),
            json!({"query":"payout","exclude_path_prefix":"docs"}),
        ] {
            assert!(
                find_code_arguments(refused.as_object().unwrap()).is_err(),
                "{refused}"
            );
        }
    }

    #[test]
    fn local_agent_read_admission_preserves_the_open_read_contract() {
        let (tool, args) = ("airk_covering_tests", json!({"path":"src/lib.rs"}));
        let args = args.as_object().unwrap();
        validate_window_arguments(tool, args).unwrap();
        assert!(validate_native_arguments(tool, args).is_err());
    }

    #[test]
    fn native_admission_validation_uses_the_closed_handler_inputs() {
        for (tool, args) in [
            (
                "airk_search",
                json!({"query":"saved policy","mode":"lexical"}),
            ),
            ("airk_status", json!({"response_mode":"full"})),
            ("airk_query_scope", json!({"view":"projects"})),
            (
                "airk_symbols",
                json!({"name":"Policy","reply_detail":"rich","compact":false}),
            ),
            (
                "airk_read_file",
                json!({"path":"policy.md","start_line":1,"end_line":1}),
            ),
        ] {
            validate_native_arguments(tool, args.as_object().unwrap()).unwrap();
        }
        for (tool, args) in [
            ("airk_search", json!({})),
            ("airk_search", json!({"query":"x","mode":"unknown"})),
            ("airk_search", json!({"query":"x","mode":"vector"})),
            ("airk_search", json!({"query":"x","mode":"hybrid"})),
            ("airk_search", json!({"query":"x","limit":0})),
            (
                "airk_search",
                json!({"query":"x","mode":"lexical","semantic":true}),
            ),
            (
                "airk_search",
                json!({"query":"x","verification":"off","verification_max_sources":1}),
            ),
            ("airk_search", json!({"query":"x","extra":false})),
            (
                "airk_symbols",
                json!({"reply_detail":"rich","compact":true}),
            ),
            (
                "airk_read_file",
                json!({"path":"a","start_line":0,"end_line":1}),
            ),
            ("airk_file_info", json!({"path":"a","revision":"wrong"})),
            ("airk_status", json!({"query":"not a status argument"})),
            (
                "airk_query_scope",
                json!({"view":"projects","project_ids":[]}),
            ),
            ("airk_query_scope", json!({"view":"projects","cursor":null})),
        ] {
            assert!(
                validate_native_arguments(tool, args.as_object().unwrap()).is_err(),
                "{tool}: {args}"
            );
        }
    }
    #[test]
    fn scope_discovery_requires_exact_view_inputs_and_utf8_cursor_bound() {
        for valid in [
            json!({"view":"projects"}),
            json!({"view":"indexes","project_id":format!("prj_{}","01".repeat(16))}),
            json!({"view":"sources","project_id":format!("prj_{}","01".repeat(16)),"index_id":format!("idx_{}","02".repeat(16))}),
        ] {
            let args: QueryScopeArgs = serde_json::from_value(valid).unwrap();
            args.validate().unwrap();
        }
        for invalid in [
            json!({"view":"indexes"}),
            json!({"view":"sources"}),
            json!({"view":"projects","index_id":format!("idx_{}","02".repeat(16))}),
            json!({"view":"projects","limit":0}),
            json!({"view":"projects","max_bytes":65537}),
            json!({"view":"projects","cursor":"é".repeat(16385)}),
            json!({"view":"projects","extra":true}),
            json!({"view":"projects","limit":null}),
            json!({"view":"projects","cursor":null}),
            json!({"view":"projects","project_id":null}),
        ] {
            assert!(match serde_json::from_value::<QueryScopeArgs>(invalid) {
                Err(_) => true,
                Ok(args) => args.validate().is_err(),
            });
        }
    }
    #[test]
    fn legacy_discovery_does_not_invent_scope_or_publication() {
        let reply = legacy_discovery(json!({"view":"projects"}));
        assert_eq!(reply["isError"], false);
        assert_eq!(
            reply["structuredContent"]["status"],
            "configuration_required"
        );
        assert!(reply["structuredContent"].get("publication").is_none());
        assert_eq!(reply["structuredContent"]["projects"], json!([]));
    }
    #[tokio::test]
    async fn native_and_parse_legacy_discovery_share_the_pure_metadata_body() -> anyhow::Result<()>
    {
        let directory = tempfile::tempdir()?;
        let source = directory.path().join("source");
        std::fs::create_dir(&source)?;
        std::fs::write(
            source.join("untouched.txt"),
            "Original metadata-only fixture\n",
        )?;
        let kernel = airk_kernel::Kernel::open(&source, Some(directory.path().join("data")))?;
        let mut tools = crate::local::LocalTools::new(kernel).await?;
        let args = json!({"view":"projects"});
        let expected = legacy_discovery(args.clone())["structuredContent"].clone();
        let reply = tools
            .call("airk_query_scope".into(), args.as_object().unwrap().clone())
            .await?;
        assert_ne!(reply.is_error, Some(true), "{reply:?}");
        let direct: Value = serde_json::from_str(&reply.content[0].as_text().unwrap().text)?;
        assert_eq!(direct, expected);
        let reply=tools.call("airk_parse".into(),json!({"schema":"airk.parse.request/1","mode":"execute","plan":{"steps":[{"id":"scope","tool":"query_scope","args":{"view":"projects"}}]},"response_mode":"full"}).as_object().unwrap().clone()).await?;
        assert_ne!(reply.is_error, Some(true), "{reply:?}");
        let plan: Value = serde_json::from_str(&reply.content[0].as_text().unwrap().text)?;
        assert_eq!(plan["steps"][0]["status"], "complete", "{plan}");
        assert_eq!(plan["steps"][0]["result"], expected);
        assert!(plan.get("source_verification").is_none(), "{plan}");
        assert_eq!(
            std::fs::read_to_string(source.join("untouched.txt"))?,
            "Original metadata-only fixture\n"
        );
        tools.close().await?;
        Ok(())
    }
    #[test]
    fn combined_native_and_public_selector_catalogs_agree() {
        let public = public_catalog();
        for native in catalog() {
            let public_name = airk_core::tool_names::public_name_of_native(&native.name).unwrap();
            let public = public.iter().find(|tool| tool.name == public_name).unwrap();
            for key in if public_name == "query_scope" {
                vec![
                    "view",
                    "project_id",
                    "index_id",
                    "cursor",
                    "limit",
                    "max_bytes",
                ]
            } else {
                vec![
                    "project_ids",
                    "index_ids",
                    "member_availability",
                    "origin_publication",
                ]
            } {
                assert_eq!(
                    native.input_schema["properties"][key], public.input_schema["properties"][key],
                    "{public_name}.{key}"
                );
            }
            assert!(public.input_schema["properties"].get("project").is_none());
            if public_name == "query_scope" {
                assert_eq!(
                    Value::Object((*native.input_schema).clone())["properties"],
                    airk_core::combined_reads::query_scope::schema()["properties"]
                );
                assert_eq!(native.input_schema["additionalProperties"], false);
            }
            if public_name != "query_scope" {
                assert_eq!(
                    native.input_schema.get("dependentRequired"),
                    public.input_schema.get("dependentRequired")
                );
                assert_eq!(
                    native.input_schema["dependentRequired"]["index_ids"],
                    json!(["project_ids"])
                );
                assert_eq!(
                    native.input_schema["dependentRequired"]["member_availability"],
                    json!(["project_ids"])
                );
            }
        }
    }
}

#[cfg(test)]
mod limit_per_index_tests {
    use super::*;

    /// U107: exactly the combined read tools that take `limit` offer
    /// `limit_per_index`, in the native-name and the public catalogs.
    #[test]
    fn limit_per_index_follows_limit_in_both_combined_catalogs() {
        for catalog in [catalog(), public_catalog()] {
            let mut offered = 0;
            for tool in &catalog {
                let properties = tool.input_schema["properties"].as_object();
                let has = |key: &str| properties.is_some_and(|map| map.contains_key(key));
                let combined_read = has("member_availability");
                assert_eq!(
                    has("limit_per_index"),
                    combined_read && has("limit"),
                    "{}",
                    tool.name
                );
                offered += usize::from(has("limit_per_index"));
            }
            assert!(offered > 0);
        }
        let search = public_catalog()
            .into_iter()
            .find(|tool| tool.name == "search_passages")
            .unwrap();
        assert_eq!(
            search.input_schema["properties"]["limit_per_index"],
            limit_per_index_schema()
        );
    }
}
