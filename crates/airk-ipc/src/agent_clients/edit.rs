// SPDX-License-Identifier: Apache-2.0
//! Pure edits of recognized AIRK entries (U110): `connect` inserts the HTTPS
//! entry with only the endpoint URL and the configured scope;
//! `repair` points a recognized HTTPS entry at the live endpoint and strips
//! its legacy credential fields (`Authorization`, `headersHelper`,
//! `http_headers_helper`, `bearer_token_env_var`) and, for VS Code, the
//! credential input nothing references any more; `remove` deletes a
//! recognized entry and, for VS Code, that input (agentConfig.ts
//! `syncVscodeHttpInput`). Anything AIRK did not provably write is refused, so
//! other servers, comments, disabled states and tool/approval policies are
//! never rewritten.
use super::jsonc::{self, Kind, Out};
use super::recognize::{self, Declaration, MAX_BYTES, Parser, Recognized};
use super::{Agent, Scope, toml};
use airk_core::identity::Incarnation;
use serde_json::Value;
use std::collections::HashSet;

/// The header an older AIRK wrote. No reader is left, so an edit removes it.
const RETIRED_MODE: &str = "X-AIRK-Response-Mode";
/// The configured scope of the connection: one index set or index, by id or
/// name (user decision, 27 November 2026). The service resolves it per call.
pub const SCOPE: &str = "X-AIRK-Scope";
/// The longest configured scope, in UTF-8 bytes (the service's own bound).
pub const MAX_SCOPE_BYTES: usize = 256;

/// A configured scope the service will accept in its header: 1 to 256 UTF-8
/// bytes, printable, without surrounding spaces.
pub fn valid_scope(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_SCOPE_BYTES
        && name.trim() == name
        && !name.chars().any(char::is_control)
}
/// The VS Code command the extension registered to resolve legacy inputs.
const VSCODE_COMMAND: &str = "airk.httpCredential";

/// One server declaration in one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub container_path: Vec<String>,
    pub server_key: String,
}

fn input_id(id: Incarnation) -> String {
    format!("airkToken_{id}")
}

fn text(value: &str) -> Out {
    Out::Str(value.to_string())
}

fn object(fields: Vec<(&str, Out)>) -> Out {
    Out::Obj(
        fields
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

/// The legacy credential input the extension wrote for connection `id`.
fn input(id: Incarnation) -> Out {
    object(vec![
        ("id", Out::Str(input_id(id))),
        ("type", text("command")),
        ("command", text(VSCODE_COMMAND)),
        (
            "args",
            object(vec![("connection_id", Out::Str(id.to_string()))]),
        ),
    ])
}

fn unverified(agent: Agent) -> String {
    format!("http_client_compatibility_unverified: {}", agent.name())
}

/// Only the current `http://` form is ever written (local trust plan C).
fn checked(url: &str) -> Result<(), String> {
    if recognize::current_url(url) {
        Ok(())
    } else {
        Err(format!("invalid AIRK HTTP endpoint {url:?}"))
    }
}

/// The U110 JSON server fields: the endpoint URL, no `Authorization` and no
/// `headersHelper`.
fn json_fields(agent: Agent, url: &str) -> Result<Out, String> {
    Ok(object(match agent {
        Agent::Claude | Agent::Copilot => vec![("type", text("http")), ("url", text(url))],
        // The Copilot CLI offers no tool of a server without this list.
        Agent::CopilotCli => vec![
            ("type", text("http")),
            ("url", text(url)),
            ("tools", Out::Raw(serde_json::json!(["*"]))),
        ],
        Agent::Antigravity => vec![("serverUrl", text(url))],
        other => return Err(unverified(other)),
    }))
}

fn bounded(result: String) -> Result<String, String> {
    if result.len() > MAX_BYTES {
        return Err("Updated configuration would exceed 1 MiB.".into());
    }
    Ok(result)
}

fn find<'a>(rows: &'a [Declaration], target: &Target) -> Option<&'a Declaration> {
    rows.iter()
        .find(|row| row.container == target.container_path && row.server_key == target.server_key)
}

/// Whether the Codex entry at `target` asks for less than
/// `CODEX_TOOL_TIMEOUT_SEC` (or nothing, Codex's 60 s default), so `agents
/// repair` raises it even when the entry is otherwise healthy.
pub fn codex_timeout_short(agent: Agent, source: &str, target: &Target) -> bool {
    if agent != Agent::Codex {
        return false;
    }
    let Ok(rows) = recognize::declarations(Parser::of(agent), source) else {
        return false;
    };
    find(&rows, target).is_some_and(|row| {
        row.fields
            .get("tool_timeout_sec")
            .and_then(Value::as_f64)
            .is_none_or(|seconds| seconds < super::CODEX_TOOL_TIMEOUT_SEC as f64)
    })
}

/// The recognized declaration at `target`, or a refusal.
fn owned(
    agent: Agent,
    scope: Scope,
    source: &str,
    target: &Target,
) -> Result<(Declaration, Recognized), String> {
    let rows = recognize::declarations(Parser::of(agent), source)?;
    let key = &target.server_key;
    let row = find(&rows, target)
        .ok_or_else(|| format!("No server {key} in {}.", target.container_path.join(".")))?;
    if scope == Scope::Project && row.container != [agent.container()] {
        return Err(format!(
            "AIRK edits project servers only under {}.",
            agent.container()
        ));
    }
    let recognized = recognize::recognize(agent, scope, row, &[], false).ok_or_else(|| {
        format!(
            "The server {key} is not an entry AIRK wrote; nothing was changed. Review it manually."
        )
    })?;
    Ok((row.clone(), recognized))
}

/// The header `name` as the declaration's own header table spells it.
fn header(row: &Declaration, table: &str, name: &str) -> Vec<Vec<String>> {
    row.fields
        .get(table)
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|headers| headers.keys())
        .filter(|key| key.eq_ignore_ascii_case(name))
        .map(|key| vec![table.to_string(), key.clone()])
        .collect()
}

/// Write the HTTPS entry `server_key` for the endpoint `url` into the
/// agent's top-level container. `source` is `None` for an absent file. An
/// existing recognized entry is repaired in place; any other entry with that
/// key is refused.
#[cfg(test)]
pub fn connect(
    agent: Agent,
    scope: Scope,
    source: Option<&str>,
    server_key: &str,
    url: &str,
) -> Result<String, String> {
    connect_scoped(agent, scope, source, server_key, url, None)
}

/// [`connect`] with the connection's configured scope, written as its
/// `X-AIRK-Scope` header.
pub fn connect_scoped(
    agent: Agent,
    scope: Scope,
    source: Option<&str>,
    server_key: &str,
    url: &str,
    configured_scope: Option<&str>,
) -> Result<String, String> {
    if !agent.connectable() {
        return Err(unverified(agent));
    }
    if configured_scope.is_some_and(|name| !valid_scope(name)) {
        return Err(format!(
            "A scope is one index set or index name of 1 to {MAX_SCOPE_BYTES} bytes, without surrounding spaces."
        ));
    }
    if !recognize::airk_key(server_key) {
        return Err(format!(
            "AIRK server keys start with airk; {server_key:?} is not one."
        ));
    }
    checked(url)?;
    let target = Target {
        container_path: vec![agent.container().to_string()],
        server_key: server_key.to_string(),
    };
    let parser = Parser::of(agent);
    let empty = if parser == Parser::Codex { "" } else { "{}\n" };
    // An editor may leave an empty file behind. It holds nothing to keep.
    let source = source
        .filter(|text| parser == Parser::Codex || !text.trim().is_empty())
        .unwrap_or(empty);
    let rows = recognize::declarations(parser, source)?;
    let result = if find(&rows, &target).is_some() {
        repair(agent, scope, source, &target, url)?
    } else if parser == Parser::Codex {
        let timeout = (agent == Agent::Codex).then_some(super::CODEX_TOOL_TIMEOUT_SEC);
        toml::append_server(source, server_key, url, timeout)
    } else {
        let fields = json_fields(agent, url)?;
        jsonc::insert_member(source, &target.container_path, server_key, &fields)?
    };
    let Some(name) = configured_scope else {
        return bounded(result);
    };
    // Set (or replace) the connection's scope header in the entry just
    // written; an entry connected without --scope keeps any it has.
    let table = recognize::header_table(agent);
    let rows = recognize::declarations(parser, &result)?;
    let present = find(&rows, &target).map(|row| header(row, table, SCOPE));
    let spelled = match present.as_deref() {
        None | Some([]) => SCOPE.to_string(),
        Some([only]) => only[1].clone(),
        Some(_) => {
            return Err(format!(
                "The AIRK entry has several {SCOPE} headers; review it manually."
            ));
        }
    };
    let result = if parser == Parser::Codex {
        toml::set_string(&result, server_key, Some(table), &spelled, name)?
    } else {
        let path: Vec<String> = target
            .container_path
            .iter()
            .cloned()
            .chain([server_key.to_string(), table.into(), spelled])
            .collect();
        jsonc::set_string(&result, &path, name)?
    };
    bounded(result)
}

/// Point a recognized HTTPS entry at the endpoint `url` and strip its legacy
/// credential fields (U110) and the retired response-mode header. Other fields
/// stay.
pub fn repair(
    agent: Agent,
    scope: Scope,
    source: &str,
    target: &Target,
    url: &str,
) -> Result<String, String> {
    if !agent.connectable() {
        return Err(unverified(agent));
    }
    checked(url)?;
    let (row, recognized) = owned(agent, scope, source, target)?;
    let Recognized::Https { id, stale, .. } = recognized else {
        return Err(
            "Retired stdio AIRK entries are not repaired; remove the entry and connect again."
                .into(),
        );
    };
    let retired = header(&row, recognize::header_table(agent), RETIRED_MODE);
    let result = if Parser::of(agent) == Parser::Codex {
        if target.container_path != ["mcp_servers"] {
            return Err("AIRK edits Codex servers only in the top-level mcp_servers table.".into());
        }
        let key = &target.server_key;
        let mut result = toml::set_string(source, key, None, "url", url)?;
        for field in stale.iter().chain(&retired) {
            result = match field.as_slice() {
                [name] => toml::remove_field(&result, key, None, name)?,
                [table, name] => toml::remove_field(&result, key, Some(table.as_str()), name)?,
                _ => return Err("Unexpected AIRK credential field; review it manually.".into()),
            };
        }
        // Raise Codex's default to the general read transport ceiling.
        // Keep a longer timeout chosen by the user.
        if codex_timeout_short(agent, &result, target) {
            result = toml::set_integer(
                &result,
                key,
                "tool_timeout_sec",
                super::CODEX_TOOL_TIMEOUT_SEC,
            )?;
        }
        result
    } else {
        let mut server = target.container_path.clone();
        server.push(target.server_key.clone());
        let at = |fields: &[&str]| -> Vec<String> {
            server
                .iter()
                .cloned()
                .chain(fields.iter().map(|f| f.to_string()))
                .collect()
        };
        let (field, others) = recognize::url_fields(agent)
            .split_first()
            .ok_or("This client has no field for an endpoint.")?;
        let mut result = jsonc::set_string(source, &at(&[field]), url)?;
        for other in others
            .iter()
            .filter(|other| row.fields.contains_key(**other))
        {
            result = jsonc::remove_member(&result, &server, other)?;
        }
        for field in stale.iter().chain(&retired) {
            let (name, parent) = field
                .split_last()
                .ok_or("Unexpected AIRK credential field; review it manually.")?;
            let parent: Vec<String> = server.iter().chain(parent).cloned().collect();
            result = jsonc::remove_member(&result, &parent, name)?;
        }
        match id {
            Some(id) if agent == Agent::Copilot => drop_input(&result, id)?,
            _ => result,
        }
    };
    bounded(result)
}

/// Delete a recognized entry (HTTPS or retired stdio) and, for VS Code, its
/// legacy credential input once nothing references it.
pub fn remove(agent: Agent, scope: Scope, source: &str, target: &Target) -> Result<String, String> {
    let (_, recognized) = owned(agent, scope, source, target)?;
    if Parser::of(agent) == Parser::Codex {
        if target.container_path != ["mcp_servers"] {
            return Err("AIRK edits Codex servers only in the top-level mcp_servers table.".into());
        }
        return toml::remove_server(source, &target.server_key);
    }
    let result = jsonc::remove_member(source, &target.container_path, &target.server_key)?;
    match recognized {
        Recognized::Https { id: Some(id), .. } if agent == Agent::Copilot => {
            drop_input(&result, id)
        }
        _ => Ok(result),
    }
}

fn references(value: &Value, marker: &str) -> usize {
    match value {
        Value::String(text) => text.matches(marker).count(),
        Value::Array(items) => items.iter().map(|item| references(item, marker)).sum(),
        Value::Object(map) => map
            .iter()
            .map(|(key, item)| key.matches(marker).count() + references(item, marker))
            .sum(),
        _ => 0,
    }
}

/// `syncCredentialInput` for removal: drop the legacy input `airkToken_<id>`
/// once nothing references it. An ambiguous or conflicting `inputs` array is
/// refused.
fn drop_input(source: &str, id: Incarnation) -> Result<String, String> {
    let tree = jsonc::parse(source)?;
    let inputs_path = ["inputs".to_string()];
    let items = match tree.at(&inputs_path) {
        None => &[][..],
        Some(node) => match &node.kind {
            Kind::Array(items) => &items[..],
            _ => {
                return Err(
                    "VS Code inputs must be an array; existing configuration preserved.".into(),
                );
            }
        },
    };
    let wanted_id = input_id(id);
    let mut seen = HashSet::new();
    let mut existing = None;
    for (index, item) in items.iter().enumerate() {
        let value = item.value();
        let Some(name) = value
            .get("id")
            .and_then(Value::as_str)
            .filter(|_| value.is_object())
        else {
            return Err("Ambiguous VS Code inputs; existing configuration preserved.".into());
        };
        if !seen.insert(name.to_string()) {
            return Err("Ambiguous VS Code inputs; existing configuration preserved.".into());
        }
        if name == wanted_id {
            existing = Some((index, value.clone()));
        }
    }
    if let Some((_, value)) = &existing
        && *value != input(id).to_value()
    {
        return Err("Conflicting AIRK credential input; existing configuration preserved.".into());
    }
    let count = references(&tree.value(), &format!("${{input:{wanted_id}}}"));
    match existing {
        Some((index, _)) if count == 0 => jsonc::remove_element(source, &inputs_path, index),
        _ => Ok(source.to_string()),
    }
}
