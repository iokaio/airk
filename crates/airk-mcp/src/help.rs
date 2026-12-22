// SPDX-License-Identifier: Apache-2.0
//! Bundled, bounded usage guidance. No filesystem, process execution or collection access.
use crate::response::ResponseArgs;
use rmcp::{
    model::{CallToolResult, ContentBlock},
    schemars,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::OnceLock};

#[cfg(test)]
mod content_cases;
mod docs;
mod topics;
const SKILLS: &str = "skills";
const INVALID_ARGUMENTS: &str = "invalid_help_arguments";
type CliCatalog = BTreeMap<String, String>;
static CLI: OnceLock<CliCatalog> = OnceLock::new();

/// `airk`'s command help (contracts C11a): generated from its parser by
/// `AIRK_WRITE_CLI_HELP=1 cargo test -p airkctl --lib help_catalog` and
/// embedded here, so a service without a parser answers `help command=…`.
fn embedded_cli_help() -> CliCatalog {
    serde_json::from_str(include_str!("help/cli_commands.json"))
        .expect("embedded airk help catalog is valid JSON")
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HelpArgs {
    /// A question in plain words, such as "how do I install the hooks?": returns the help documents that best match it.
    #[serde(default)]
    pub question: Option<String>,
    /// Omit for overview and the topic catalog; use topics to list available guidance.
    pub topic: Option<String>,
    /// Exact airk command path, e.g. service status, tools call or usage report. Never executed.
    pub command: Option<String>,
    /// Tool name in the selected catalog, such as find_code on MCP. Returns its current description and input schema. The native catalog also contains operator tools.
    pub tool: Option<String>,
    /// With topic=skills: one skill by its exact name.
    pub skill: Option<String>,
    /// guide adds the complete procedure of the skill.
    pub detail: Option<HelpDetail>,
    /// 1-based continuation line in the selected help content.
    #[serde(default = "first_line")]
    pub start_line: usize,
    /// Complete JSON payload budget, 4096..32768 bytes; default 8192.
    #[serde(default = "default_budget")]
    pub max_bytes: usize,
    #[serde(flatten)]
    pub response: ResponseArgs,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HelpDetail {
    Guide,
}
fn first_line() -> usize {
    1
}
/// `help.maxBytes` of the agent settings (decision A14); 8192 by default.
fn default_budget() -> usize {
    airk_core::agent_assist::settings::usize_of(
        airk_core::agent_assist::settings::current().help_max_bytes,
    )
}

#[derive(Clone, Copy, Serialize)]
pub(super) struct Topic {
    pub id: &'static str,
    pub title: &'static str,
    #[serde(skip)]
    pub text: &'static str,
}

fn answer(args: HelpArgs) -> Result<Value, &'static str> {
    answer_with_catalog(args, None)
}

/// The structural topics, then the help documents (`docs.md`).
fn all_topics() -> Vec<Topic> {
    let mut all: Vec<Topic> = topics::TOPICS.to_vec();
    for doc in docs::docs() {
        if !all.iter().any(|t| t.id == doc.topic.id) {
            all.push(doc.topic);
        }
    }
    all
}

/// `question=`: the documents that best match, as many as `help.documents` and the budget allow.
fn answer_question(question: &str, max_bytes: usize) -> Result<Value, &'static str> {
    let question = question.trim();
    if question.is_empty()
        || question.len() > docs::MAX_QUESTION_BYTES
        || question.chars().any(char::is_control)
    {
        return Err("invalid_help_question");
    }
    let wanted = airk_core::agent_assist::settings::usize_of(
        airk_core::agent_assist::settings::current().help_documents,
    )
    .max(1);
    let found = docs::search(question);
    let mut result = json!({"schema":1,"version":env!("CARGO_PKG_VERSION"),"source":"bundled_usage_guidance",
        "question":question,"documents":[],"more":[],"truncated":false});
    let mut taken = 0;
    for (doc, _) in &found {
        if taken == wanted {
            break;
        }
        let entry = json!({"id":doc.topic.id,"title":doc.topic.title,"text":doc.topic.text});
        result["documents"]
            .as_array_mut()
            .expect("array")
            .push(entry);
        if serde_json::to_vec(&result)
            .map_err(|_| "help_serialization_failed")?
            .len()
            > max_bytes
        {
            result["documents"].as_array_mut().expect("array").pop();
            result["truncated"] = json!(true);
            break;
        }
        taken += 1;
    }
    for (doc, _) in found.iter().skip(taken).take(5) {
        result["more"]
            .as_array_mut()
            .expect("array")
            .push(json!({"id":doc.topic.id,"title":doc.topic.title}));
    }
    if found.is_empty() {
        result["note"] = json!(
            "No help document matched. Ask in other words, or call airk_help with topic=topics for the list."
        );
    } else if taken == 0 {
        result["note"] =
            json!("The best document does not fit max_bytes; read it with topic=<id>.");
    }
    if serde_json::to_vec(&result)
        .map_err(|_| "help_serialization_failed")?
        .len()
        > max_bytes
    {
        result["more"] = json!([]);
    }
    Ok(result)
}
/// `topic=skills`: the skills of this release, or one of them, with its guide
/// when that is asked for. `missing_tools` are those that the guide names and
/// this service does not have.
fn answer_skills(args: &HelpArgs) -> Result<Value, &'static str> {
    let catalog = airk_core::skill_catalog::catalog();
    let mut result = json!({"schema":1,"version":catalog.release,"source":"bundled_usage_guidance",
        "topic":"skills"});
    // The files of a package are for its installation, which is no agent tool.
    let entry = |skill: &airk_core::skill_catalog::Skill| {
        let mut entry = serde_json::to_value(skill).map_err(|_| "help_serialization_failed")?;
        entry.as_object_mut().map(|entry| entry.remove("files"));
        Ok::<_, &'static str>(entry)
    };
    match &args.skill {
        None => {
            result["skills"] = catalog.skills.iter().map(entry).collect::<Result<_, _>>()?;
        }
        Some(name) => {
            let skill = catalog.skill(name).map_err(|refused| refused.code())?;
            result["skill"] = match args.detail {
                None => entry(skill)?,
                Some(HelpDetail::Guide) => json!({"name":skill.name,"title":skill.title,
                    "summary":skill.summary,"requirements":skill.requirements,"guide":skill.guide}),
            };
            let missing: Vec<_> = (skill.requirements.tools.iter())
                .filter(|tool| airk_core::agent_tools::names().all(|name| name != *tool))
                .collect();
            result["missing_tools"] = json!(missing);
        }
    }
    let bytes = serde_json::to_vec(&result).map_err(|_| "help_serialization_failed")?;
    if bytes.len() > args.max_bytes {
        return Err("help_reply_exceeds_budget");
    }
    Ok(result)
}
fn answer_with_catalog(
    mut args: HelpArgs,
    tools: Option<Vec<rmcp::model::Tool>>,
) -> Result<Value, &'static str> {
    if !(4096..=32768).contains(&args.max_bytes) || args.start_line == 0 {
        return Err("invalid_help_budget_or_start_line");
    }
    if args.topic.as_deref() == Some(SKILLS) {
        if args.question.is_some()
            || args.command.is_some()
            || args.tool.is_some()
            || args.start_line != 1
            || args.detail.is_some() && args.skill.is_none()
        {
            return Err("conflicting_help_selectors");
        }
        return answer_skills(&args);
    }
    if args.skill.is_some() || args.detail.is_some() {
        return Err("conflicting_help_selectors");
    }
    if let Some(question) = &args.question {
        if args.topic.is_some()
            || args.command.is_some()
            || args.tool.is_some()
            || args.start_line != 1
        {
            return Err("conflicting_help_selectors");
        }
        return answer_question(question, args.max_bytes);
    }
    if args.topic.as_ref().is_some_and(|topic| topic.len() > 80)
        || args
            .command
            .as_ref()
            .is_some_and(|command| command.len() > 160)
        || args.tool.as_ref().is_some_and(|tool| tool.len() > 128)
        || args.command.is_some() && args.tool.is_some()
    {
        return Err("invalid_help_selector");
    }
    let topic = args
        .topic
        .as_deref()
        .unwrap_or(if args.command.is_some() {
            "cli"
        } else if args.tool.is_some() {
            "tools"
        } else {
            "overview"
        })
        .to_ascii_lowercase()
        .replace('_', "-");
    let every = all_topics();
    let selected = *every
        .iter()
        .find(|entry| entry.id == topic)
        .ok_or("unknown_help_topic")?;
    let catalog = Some(CLI.get_or_init(embedded_cli_help));
    let content = if let Some(command) = &args.command {
        if args.topic.is_some() && !matches!(topic.as_str(), "cli" | "commands") {
            return Err("conflicting_help_selectors");
        }
        let words: Vec<_> = command.split_whitespace().collect();
        if words.iter().any(|word| {
            !word
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        }) {
            return Err("invalid_cli_command_path");
        }
        let name = words.strip_prefix(&["airk"]).unwrap_or(&words).join(" ");
        catalog
            .ok_or("cli_help_not_supplied_by_native_host")?
            .get(&name)
            .ok_or("unknown_cli_command")?
            .clone()
    } else if let Some(tool) = &args.tool {
        if args.topic.is_some() && !matches!(topic.as_str(), "tools" | "mcp") {
            return Err("conflicting_help_selectors");
        }
        let tools = tools.unwrap_or_else(|| {
            let mut tools = crate::agent::tools();
            tools.extend(crate::local::tools());
            tools
        });
        let tool = tools
            .iter()
            .find(|entry| entry.name == *tool)
            .or_else(|| {
                // One native/public mapping only; never recursively strip a
                // malformed or unknown tool name. The old public name of a
                // renamed tool selects nothing.
                let other = if tool.starts_with("airk_") {
                    airk_core::tool_names::public_name_of_native(tool).map(str::to_owned)
                } else {
                    airk_core::tool_names::native_name_of_public(tool)
                };
                other.and_then(|name| tools.iter().find(|entry| entry.name == name))
            })
            .ok_or("unknown_mcp_tool")?;
        let content =
            serde_json::to_string_pretty(&tool).map_err(|_| "help_serialization_failed")?;
        // Disclose the resolved catalog identity, so compatibility spellings
        // produce the same complete native help document.
        args.tool = Some(tool.name.to_string());
        content
    } else if topic == "commands" {
        let names = catalog
            .map(|commands| {
                commands
                    .keys()
                    .map(|name| {
                        if name.is_empty() {
                            "airk".into()
                        } else {
                            format!("airk {name}")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        format!("{}\n\n{name}", selected.text, name = names)
    } else {
        selected.text.into()
    };
    let lines: Vec<_> = content.lines().collect();
    if args.start_line > lines.len().max(1) {
        return Err("help_start_line_out_of_range");
    }
    let show_topics =
        args.topic.is_none() && args.command.is_none() && args.tool.is_none() || topic == "topics";
    let mut result = json!({"schema":1,"version":env!("CARGO_PKG_VERSION"),"source":"bundled_usage_guidance",
        "topic":selected.id,"title":selected.title,"command":args.command,"tool":args.tool,
        "cli_catalog_available":catalog.is_some(),"content":"","start_line":args.start_line,
        "end_line":args.start_line-1,"total_lines":lines.len(),"next_line":args.start_line,"truncated":true,
        "topics":if show_topics { serde_json::to_value(topics::TOPICS).map_err(|_| "help_serialization_failed")? } else {json!([])},
        "documents":if show_topics { json!(docs::docs().iter().map(|d| d.topic.id).collect::<Vec<_>>()) } else {json!([])}});
    let mut text = String::new();
    let mut end = args.start_line - 1;
    for line in lines.iter().skip(end) {
        let previous = text.len();
        if end >= args.start_line {
            text.push('\n');
        }
        text.push_str(line);
        result["end_line"] = json!(end + 1);
        result["next_line"] = if end + 1 < lines.len() {
            json!(end + 2)
        } else {
            Value::Null
        };
        result["truncated"] = json!(end + 1 < lines.len());
        if candidate_bytes(&result, &text).map_err(|_| "help_serialization_failed")?
            > args.max_bytes
        {
            text.truncate(previous);
            result["end_line"] = json!(end);
            result["next_line"] = json!(end + 1);
            result["truncated"] = json!(true);
            break;
        }
        end += 1;
    }
    if end < args.start_line {
        return Err("help_line_exceeds_budget");
    }
    result["content"] = Value::String(text);
    Ok(result)
}

/// Serialize the exact prospective object without cloning content or retaining wire bytes.
fn candidate_bytes(base: &Value, content: &str) -> Result<usize, serde_json::Error> {
    struct Candidate<'a> {
        base: &'a Value,
        content: &'a str,
    }
    impl Serialize for Candidate<'_> {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            use serde::ser::SerializeMap;
            let fields = self.base.as_object().expect("help reply object");
            let mut map = serializer.serialize_map(Some(fields.len()))?;
            for (key, value) in fields {
                if key == "content" {
                    map.serialize_entry(key, self.content)?;
                } else {
                    map.serialize_entry(key, value)?;
                }
            }
            map.end()
        }
    }
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_add(bytes.len())
                .ok_or_else(|| std::io::Error::other("help size overflow"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, &Candidate { base, content })?;
    Ok(counter.0)
}

pub fn reply(args: HelpArgs) -> CallToolResult {
    match answer(args) {
        Ok(value) => CallToolResult::success(vec![ContentBlock::text(value.to_string())]),
        Err(code) => error(code),
    }
}
fn refusal(code: &str) -> Value {
    let guidance = if code == "help_reply_exceeds_budget" {
        "Ask again with a larger max_bytes, up to 32768."
    } else {
        "Call airk_help with no arguments for the topic catalog; airk help --all lists every command."
    };
    json!({"schema":1,"version":env!("CARGO_PKG_VERSION"),
        "error":{"code":code},"guidance":guidance})
}
fn error(code: &str) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(refusal(code).to_string())])
}

/// The tool result of one Help call of an agent.
pub struct AgentAnswer {
    pub result: Value,
    /// Whether the arguments were valid. An accepted call can still be refused.
    pub accepted: bool,
}

/// The `airk_help` tool of an agent. It reads no folder and no setting of one.
pub fn agent_answer(arguments: serde_json::Map<String, Value>) -> AgentAnswer {
    if let Err(error) = airk_core::agent_tools::accept(airk_core::agent_tools::HELP, &arguments) {
        return AgentAnswer {
            result: crate::response::evidence_failure(&error),
            accepted: false,
        };
    }
    let answer = serde_json::from_value(Value::Object(arguments))
        .map_err(|_| INVALID_ARGUMENTS)
        .and_then(|args| answer_with_catalog(args, Some(crate::agent::tools())));
    match answer {
        Ok(value) => AgentAnswer {
            result: crate::response::success(value),
            accepted: true,
        },
        Err(code) => {
            let body = refusal(code);
            AgentAnswer {
                result: json!({"content":[{"type":"text","text":body.to_string()}],
                    "structuredContent":body,"isError":true}),
                accepted: !matches!(
                    code,
                    INVALID_ARGUMENTS
                        | "invalid_help_budget_or_start_line"
                        | "invalid_help_question"
                        | "conflicting_help_selectors"
                        | "invalid_help_selector"
                        | "invalid_cli_command_path"
                        | "skill_name_invalid"
                ),
            }
        }
    }
}
/// Native Help returns bounded full content and rejects a detail selector.
/// This validation is shared by public unified dispatch and native CLI help.
pub(crate) fn validate_detail_selector(
    arguments: &serde_json::Map<String, Value>,
) -> anyhow::Result<()> {
    if arguments.contains_key("detail") {
        return Err(airk_core::read_arguments::ReadArgumentError::new(
            INVALID_ARGUMENTS,
            "detail",
            "omit detail for native Help, which returns full bounded content",
        )
        .into());
    }
    Ok(())
}
fn detail_selector_refusal(arguments: &Value) -> Option<CallToolResult> {
    let arguments = arguments.as_object()?;
    validate_detail_selector(arguments)
        .err()
        .map(|error| crate::response::error_result(&error))
}
pub fn call(arguments: Value) -> CallToolResult {
    if let Some(refusal) = detail_selector_refusal(&arguments) {
        return refusal;
    }
    match serde_json::from_value(arguments) {
        Ok(args) => reply(args),
        Err(_) => error(INVALID_ARGUMENTS),
    }
}

/// Public composition supplies its catalog while retaining the same byte/line contract.
pub fn call_with_catalog(arguments: Value, tools: Vec<rmcp::model::Tool>) -> CallToolResult {
    if let Some(refusal) = detail_selector_refusal(&arguments) {
        return refusal;
    }
    match serde_json::from_value(arguments) {
        Ok(args) => match answer_with_catalog(args, Some(tools)) {
            Ok(value) => CallToolResult::success(vec![ContentBlock::text(value.to_string())]),
            Err(code) => error(code),
        },
        Err(_) => error(INVALID_ARGUMENTS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(value: Value) -> HelpArgs {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn help_shows_the_definition_of_every_agent_tool() {
        for name in [
            "project_overview",
            "search",
            "read_source",
            "map_change",
            "related_code",
            "airk_help",
        ] {
            let reply = answer(args(json!({"tool": name, "max_bytes": 32768}))).unwrap();
            assert_eq!(reply["tool"], name);
            let shown: Value = serde_json::from_str(reply["content"].as_str().unwrap()).unwrap();
            assert_eq!(
                &shown,
                airk_core::agent_tools::definition(name).unwrap(),
                "{name}"
            );
        }
    }
    #[test]
    fn the_pages_of_a_long_definition_join_into_it() {
        let mut long = crate::agent::tools().remove(0);
        long.name = "long_fixture".into();
        let lines: Vec<_> = (0..400).map(|line| format!("line {line}")).collect();
        std::sync::Arc::make_mut(&mut long.input_schema).insert("lines".into(), json!(lines));
        let expected = serde_json::to_string_pretty(&long).unwrap();
        let (mut start, mut pages) = (1, Vec::new());
        while pages.len() < 32 {
            let page = answer_with_catalog(
                args(json!({"tool":"long_fixture","max_bytes":4096,"start_line":start})),
                Some(vec![long.clone()]),
            )
            .unwrap();
            assert!(serde_json::to_vec(&page).unwrap().len() <= 4096);
            assert_eq!(page["start_line"], start);
            let end = page["end_line"].as_u64().unwrap();
            assert!(end >= start, "{page}");
            pages.push(page["content"].as_str().unwrap().to_owned());
            if page["truncated"] == false {
                assert!(page["next_line"].is_null(), "{page}");
                assert_eq!(page["total_lines"], end);
                break;
            }
            assert_eq!(page["next_line"], end + 1);
            start = end + 1;
        }
        assert!(pages.len() > 1);
        assert_eq!(pages.join("\n"), expected);
    }
    #[test]
    fn tool_aliases_resolve_known_catalog_entries_with_exact_match_precedence() {
        let native = crate::local::tools()
            .into_iter()
            .find(|t| t.name == "airk_search")
            .unwrap();
        let mut public = native.clone();
        public.name = "search_passages".into();
        public.description = Some("Explicit public catalog entry".into());
        for catalog in [vec![native.clone()], vec![public.clone()]] {
            let exact = catalog[0].name.to_string();
            let expected = answer_with_catalog(
                args(json!({"tool":exact,"max_bytes":32768})),
                Some(catalog.clone()),
            )
            .unwrap();
            for name in ["search_passages", "airk_search"] {
                assert_eq!(
                    answer_with_catalog(
                        args(json!({"tool":name,"max_bytes":32768})),
                        Some(catalog.clone())
                    )
                    .unwrap(),
                    expected
                );
            }
            // The old public name of a renamed tool is not callable at 1.9.
            for name in ["search", "airk_airk_search", "unknown", "airk_unknown"] {
                assert_eq!(
                    answer_with_catalog(args(json!({"tool":name})), Some(catalog.clone()))
                        .unwrap_err(),
                    "unknown_mcp_tool"
                );
            }
        }
        let catalog = vec![native.clone(), public.clone()];
        for selected in [native, public] {
            let result = answer_with_catalog(
                args(json!({"tool":selected.name,"max_bytes":32768})),
                Some(catalog.clone()),
            )
            .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(result["content"].as_str().unwrap()).unwrap(),
                serde_json::to_value(selected).unwrap()
            );
        }
    }
    #[test]
    fn supplied_tool_catalog_remains_request_local_and_unknown_names_still_fail() {
        let mut supplied = crate::local::tools().remove(0);
        supplied.name = "request_local_fixture".into();
        supplied.description = Some("Original caller-specific description".into());
        std::sync::Arc::make_mut(&mut supplied.input_schema)
            .insert("fixture_root".into(), json!("fictional-root"));
        let expected = serde_json::to_string_pretty(&supplied).unwrap();
        let result = answer_with_catalog(
            args(json!({"tool":"request_local_fixture","max_bytes":32768})),
            Some(vec![supplied]),
        )
        .unwrap();
        assert_eq!(result["content"], expected);
        assert_eq!(
            answer(args(json!({"tool":"request_local_fixture"}))).unwrap_err(),
            "unknown_mcp_tool"
        );
    }

    #[test]
    fn candidate_size_matches_complete_reply_serialization_at_escape_and_digit_boundaries() {
        let texts = [
            "",
            "plain",
            r#"quotes" and slash\"#,
            "é中😀",
            "line\nnext\tcolumn",
        ];
        for end in [1usize, 9, 10, 99, 100, 999, 1000] {
            for next in [Value::Null, json!(end + 1)] {
                let base = json!({"content":"", "end_line":end, "next_line":next,
                    "truncated":!next.is_null(), "title":"é中", "start_line":1,
                    "command":null,"tool":"airk_status","topics":[{"id":"fixture"}]});
                for text in texts {
                    let mut actual = base.clone();
                    actual["content"] = Value::String(text.into());
                    assert_eq!(
                        candidate_bytes(&base, text).unwrap(),
                        serde_json::to_vec(&actual).unwrap().len()
                    );
                    assert_eq!(
                        base["content"], "",
                        "sizing cannot mutate the candidate template"
                    );
                }
                let controls: String = (0u8..=31).map(char::from).collect();
                let mut actual = base.clone();
                actual["content"] = Value::String(controls.clone());
                assert_eq!(
                    candidate_bytes(&base, &controls).unwrap(),
                    serde_json::to_vec(&actual).unwrap().len()
                );
            }
        }
    }

    #[test]
    fn every_topic_is_bounded_and_can_be_read_without_a_collection() {
        assert!(all_topics().len() >= 25);
        assert!(
            serde_json::to_vec(&answer(args(json!({"topic":"topics","max_bytes":4096}))).unwrap())
                .unwrap()
                .len()
                <= 4096
        );
        // The catalog of skills is one page, which fits the default budget.
        for topic in all_topics().iter().filter(|topic| topic.id != SKILLS) {
            let value = answer(args(json!({"topic":topic.id,"max_bytes":4096}))).unwrap();
            assert!(serde_json::to_vec(&value).unwrap().len() <= 4096);
            assert!(!value["content"].as_str().unwrap().is_empty());
        }
        let catalog = answer(args(json!({}))).unwrap();
        assert!(catalog["topics"].as_array().unwrap().len() >= 6);
        assert!(catalog["documents"].as_array().unwrap().len() >= 25);
    }
    /// An agent without a folder and with the default budget reads every guide.
    #[test]
    fn an_agent_gets_every_guide_whole() {
        let ask = |arguments: Value| {
            let Value::Object(arguments) = arguments else {
                panic!("an argument object");
            };
            agent_answer(arguments).result
        };
        let listed = ask(json!({"topic":"skills"}));
        let skills = listed["structuredContent"]["skills"].as_array().unwrap();
        assert_eq!(skills.len(), 11);
        for skill in skills {
            assert!(skill.get("files").is_none() && skill.get("guide").is_none());
            let one = ask(json!({"topic":"skills","skill":skill["name"],"detail":"guide"}));
            assert_eq!(one["isError"], false, "{one}");
            let body = &one["structuredContent"];
            assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
            assert_eq!(body["skill"]["name"], skill["name"]);
            assert_eq!(body["skill"]["requirements"], skill["requirements"]);
            assert!(body["skill"]["guide"].as_str().unwrap().len() > 1_000);
            assert!(one["content"][0]["text"].as_str().unwrap().len() <= 8_192);
        }
        for (name, code) in [
            ("airk-no-such-skill", "skill_name_unknown"),
            ("../airk-plan", "skill_name_invalid"),
        ] {
            let refused = ask(json!({"topic":"skills","skill":name}));
            assert_eq!(refused["structuredContent"]["error"]["code"], code);
        }
        let tight = ask(json!({"topic":"skills","max_bytes":4096}));
        assert_eq!(
            tight["structuredContent"]["guidance"],
            "Ask again with a larger max_bytes, up to 32768."
        );
    }
    /// The owner's counts leave out a call whose arguments were not valid.
    #[test]
    fn help_says_whether_the_arguments_were_accepted() {
        for (arguments, accepted, failed) in [
            (json!({}), true, false),
            (
                json!({"topic":"skills","skill":"airk-no-such-skill"}),
                true,
                true,
            ),
            (json!({"topic":"no-such-topic"}), true, true),
            (
                json!({"topic":"skills","skill":"../airk-plan"}),
                false,
                true,
            ),
            (json!({"topics":"cli"}), false, true),
            (json!({"max_bytes":"many"}), false, true),
            (json!({"max_bytes":0}), false, true),
            (json!({"start_line":0}), false, true),
            (json!({"question":""}), false, true),
            (json!({"detail":"guide"}), false, true),
            (json!({"topic":"skills","command":"search"}), false, true),
            (json!({"command":"search","tool":"search"}), false, true),
            (json!({"topic":"a".repeat(81)}), false, true),
            (json!({"command":"search!"}), false, true),
        ] {
            let answer = agent_answer(arguments.as_object().unwrap().clone());
            assert_eq!(
                (answer.accepted, answer.result["isError"] == true),
                (accepted, failed),
                "{arguments}"
            );
        }
    }
    /// The published arguments of the agent tool are the accepted ones.
    #[test]
    fn every_published_help_argument_is_accepted_and_used() {
        let ask = |arguments: &Value| agent_answer(arguments.as_object().unwrap().clone()).result;
        let calls = [
            (
                "question",
                json!({}),
                json!({"question":"how do I connect codex"}),
            ),
            ("topic", json!({}), json!({"topic":"cli"})),
            ("command", json!({}), json!({"command":"search"})),
            ("tool", json!({}), json!({"tool":"search"})),
            (
                "skill",
                json!({"topic":"skills","max_bytes":32_768}),
                json!({"topic":"skills","max_bytes":32_768,"skill":"airk-plan"}),
            ),
            (
                "detail",
                json!({"topic":"skills","skill":"airk-plan"}),
                json!({"topic":"skills","skill":"airk-plan","detail":"guide"}),
            ),
            (
                "start_line",
                json!({"tool":"search"}),
                json!({"tool":"search","start_line":3}),
            ),
            (
                "max_bytes",
                json!({"topic":"skills","max_bytes":4096}),
                json!({"topic":"skills","max_bytes":32_768}),
            ),
        ];
        let published = airk_core::agent_tools::definition("airk_help").unwrap();
        let mut published: Vec<_> = published["inputSchema"]["properties"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        published.sort_unstable();
        let mut tested = calls.each_ref().map(|(name, ..)| *name);
        tested.sort_unstable();
        assert_eq!(published, tested);
        for (name, without, with) in &calls {
            let (without, with) = (ask(without), ask(with));
            assert_eq!(with["isError"], false, "{name}: {with}");
            assert_ne!(without, with, "{name}");
        }
        // The native Help also takes a response mode, which no agent is told of.
        let refused = ask(&json!({"response_mode":"full"}));
        assert_eq!(
            refused["structuredContent"]["error"]["code"], "invalid_arguments",
            "{refused}"
        );
    }
    #[test]
    fn a_plain_question_finds_the_documents_that_answer_it() {
        // Literal expectations: the words people use, not the ids.
        for (question, expected) in [
            ("which folders can my agent read", "sharing"),
            ("where is my data stored", "privacy"),
            ("my agent shows no tools", "ts-agent-no-tools"),
            ("the service is not running", "ts-service-down"),
            ("how do I connect codex", "agents"),
        ] {
            let value = answer(args(json!({"question": question}))).unwrap();
            let ids: Vec<&str> = value["documents"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| d["id"].as_str().unwrap())
                .collect();
            assert!(ids.contains(&expected), "{question}: {ids:?}");
            assert!(ids.len() <= 3);
            assert!(serde_json::to_vec(&value).unwrap().len() <= 8192);
        }
        let none = answer(args(json!({"question": "zzzz qqqq"}))).unwrap();
        assert!(none["documents"].as_array().unwrap().is_empty() && none["note"].is_string());
        assert_eq!(
            answer(args(json!({"question": "hooks", "topic": "overview"}))),
            Err("conflicting_help_selectors")
        );
        assert_eq!(
            answer(args(json!({"question": " "}))),
            Err("invalid_help_question")
        );
        let read = answer(args(json!({"topic": "groups"}))).unwrap();
        assert!(
            read["content"]
                .as_str()
                .unwrap()
                .starts_with("A group is a name for a set of folders")
        );
    }
    #[test]
    fn tool_help_uses_live_schema_and_rejects_unknown_or_unsafe_selectors() {
        let value = answer(args(json!({"tool":"airk_status"}))).unwrap();
        assert!(
            value["content"]
                .as_str()
                .unwrap()
                .contains("Returns the index publication, index freshness, discovery readiness")
        );
        for value in [
            json!({"topic":"made-up"}),
            json!({"command":"runtime; whoami"}),
            json!({"tool":"made-up"}),
            json!({"tool":"airk_status","command":"status"}),
            json!({"start_line":0}),
            json!({"max_bytes":32769}),
        ] {
            assert!(answer(args(value)).is_err());
        }
        assert!(call(json!({"unknown":true})).is_error.unwrap_or(false));
    }

    #[test]
    fn long_tool_help_continues_without_losing_or_repeating_lines() {
        let tool = crate::local::tools()
            .into_iter()
            .find(|tool| tool.name == "airk_code_facts")
            .unwrap();
        let expected = serde_json::to_string_pretty(&tool).unwrap();
        let mut line = 1;
        let mut pages = Vec::new();
        loop {
            let value = answer(args(
                json!({"tool":"airk_code_facts","max_bytes":4096,"start_line":line}),
            ))
            .unwrap();
            assert!(serde_json::to_vec(&value).unwrap().len() <= 4096);
            pages.push(value["content"].as_str().unwrap().to_owned());
            match value["next_line"].as_u64() {
                Some(next) => {
                    assert!(next as usize > line);
                    line = next as usize;
                }
                None => break,
            }
        }
        assert_eq!(pages.join("\n"), expected);
    }
}
