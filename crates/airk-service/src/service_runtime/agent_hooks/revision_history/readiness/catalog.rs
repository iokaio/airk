// SPDX-License-Identifier: Apache-2.0
//! Structured release gate and owner witnesses, before rendering.

use super::{Error, ScanBudget, checked, owner_handle, safe_value};
use serde::Deserialize;
use std::collections::BTreeSet;

pub(super) const MAX_GATES: usize = 32;

#[derive(Deserialize)]
pub(super) struct Gate {
    #[serde(alias = "gate_id")]
    pub(super) id: String,
    pub(super) required: Option<bool>,
    #[serde(alias = "state")]
    status: Option<String>,
    pub(super) receipt: Option<String>,
}

pub(super) struct Document {
    pub(super) gates: Option<Vec<Gate>>,
    pub(super) owners: Vec<(u64, String)>,
}

fn validate(gates: Vec<Gate>, scan: &ScanBudget<'_>) -> Result<Vec<Gate>, Error> {
    if gates.is_empty() {
        return Err(Error::IncompleteHistory);
    }
    if gates.len() > MAX_GATES {
        return Err(Error::Limit);
    }
    let mut ids = BTreeSet::new();
    for gate in scan.iter(&gates) {
        let gate = checked(gate)?;
        if gate.id.is_empty()
            || gate.id.len() > 48
            || !gate.id.as_bytes()[0].is_ascii_alphanumeric()
            || !gate
                .id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
            || !safe_value(&gate.id)
            || !ids.insert(&gate.id)
            || (gate.required.is_none() && gate.status.is_none())
            || gate
                .status
                .as_deref()
                .is_some_and(|status| !known_status(status))
            || gate.receipt.as_deref().is_some_and(|name| {
                airk_core::agent_assist::history_receipt_selector(name).is_none()
            })
        {
            return Err(Error::Corrupt);
        }
    }
    Ok(gates)
}

fn known_status(status: &str) -> bool {
    matches!(
        status.to_ascii_lowercase().as_str(),
        "pending" | "passed" | "failed" | "unknown" | "skipped" | "blocked" | "running" | "not_run"
    )
}

fn json_gates(live: &str, scan: &ScanBudget<'_>) -> Result<Vec<Gate>, Error> {
    use serde_json::Value;
    let value: Value = serde_json::from_str(live).map_err(|_| Error::Corrupt)?;
    let mut catalog = None;
    let mut inspect = |entries: Vec<Value>| {
        if entries.is_empty() {
            return Ok(());
        }
        for entry in scan.iter(&entries) {
            let Some(entry) = checked(entry)?.as_object() else {
                return Ok(());
            };
            // A generic name and status roster is not a release gate catalog.
            let required = entry.get("required").is_some_and(Value::is_boolean);
            if !(entry.contains_key("gate_id") || (required && entry.contains_key("id"))) {
                return Ok(());
            }
        }
        if catalog.is_some() {
            return Err(Error::AmbiguousRef);
        }
        if entries.len() > MAX_GATES {
            return Err(Error::Limit);
        }
        let gates = serde_json::from_value(Value::Array(entries)).map_err(|_| Error::Corrupt)?;
        catalog = Some(validate(gates, scan)?);
        Ok(())
    };
    match value {
        Value::Array(entries) => inspect(entries)?,
        Value::Object(fields) => {
            for field in scan.iter(fields.into_values()) {
                if let Value::Array(entries) = checked(field)? {
                    inspect(entries)?;
                }
            }
        }
        _ => return Err(Error::IncompleteHistory),
    }
    catalog.ok_or(Error::IncompleteHistory)
}

pub(super) fn visible_lines<'a>(
    input: &'a str,
    scan: &ScanBudget<'_>,
) -> Result<Vec<(u64, &'a str)>, Error> {
    let mut fence = None;
    let mut in_comment = false;
    let mut lines = Vec::new();
    for item in scan.iter(input.lines().enumerate()) {
        let (index, source) = checked(item)?;
        if index >= 16_384 {
            return Err(Error::Limit);
        }
        let line = source.trim_start_matches(' ');
        let indent = source.len() - line.len();
        if in_comment {
            in_comment = !line.contains("-->");
            continue;
        }
        if let Some((mark, width)) = fence {
            let run = line.bytes().take_while(|&byte| byte == mark).count();
            if indent <= 3 && run >= width && line[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if indent > 3 || line.starts_with(['\t', '>']) {
            continue;
        }
        if let Some(mark @ (b'\x60' | b'~')) = line.bytes().next() {
            let run = line.bytes().take_while(|&byte| byte == mark).count();
            if run >= 3 {
                fence = Some((mark, run));
                continue;
            }
        }
        if let Some((_, comment)) = line.split_once("<!--") {
            in_comment = !comment.contains("-->");
            continue;
        }
        if line.starts_with('<') {
            return Err(Error::Corrupt);
        }
        if indent == 0 {
            lines.push((index as u64 + 1, line.trim_end()));
        }
    }
    Ok(lines)
}

fn heading(line: &str) -> Option<(usize, String)> {
    let level = line.bytes().take_while(|&byte| byte == b'#').count();
    let name = &line[level..];
    ((1..=6).contains(&level) && (name.is_empty() || name.starts_with([' ', '\t'])))
        .then(|| (level, name.trim().to_ascii_lowercase()))
}

fn cells(line: &str) -> Option<Vec<&str>> {
    if !line.contains('|') {
        return None;
    }
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    Some(line.split('|').map(str::trim).collect())
}

pub(super) fn inline_value(value: &str) -> &str {
    value
        .strip_prefix('\x60')
        .and_then(|value| value.strip_suffix('\x60'))
        .unwrap_or(value)
}

fn column(header: &[&str], names: &[&str]) -> Result<Option<usize>, Error> {
    let mut matches = header.iter().enumerate().filter_map(|(index, value)| {
        names
            .iter()
            .any(|name| value.eq_ignore_ascii_case(name))
            .then_some(index)
    });
    let first = matches.next();
    if matches.next().is_some() {
        return Err(Error::AmbiguousRef);
    }
    Ok(first)
}

fn table(rows: &[(u64, &str)], scan: &ScanBudget<'_>) -> Result<Option<Vec<Gate>>, Error> {
    let Some((&(line, header), remaining)) = rows.split_first() else {
        return Ok(None);
    };
    let Some(header) = cells(header) else {
        return Ok(None);
    };
    let Some((&(divider_line, divider), body)) = remaining.split_first() else {
        return Ok(None);
    };
    let Some(divider) = cells(divider) else {
        return Ok(None);
    };
    let Some(id) = column(&header, &["gate id", "gate_id", "id"])? else {
        return Ok(None);
    };
    let required = column(&header, &["required"])?;
    let status = column(&header, &["status", "state"])?;
    if required.is_none() && status.is_none() {
        return Ok(None);
    }
    if !divider.iter().all(|cell| {
        let dashes = cell.trim_matches(':');
        dashes.len() >= 3 && dashes.bytes().all(|byte| byte == b'-')
    }) {
        return Ok(None);
    }
    if divider_line != line + 1 || divider.len() != header.len() || header.len() > 12 {
        return Err(Error::Corrupt);
    }
    let receipt = column(&header, &["receipt"])?;
    let mut gates = Vec::new();
    let mut previous = divider_line;
    for item in scan.iter(body) {
        let &(line, row) = checked(item)?;
        if line != previous + 1 {
            break;
        }
        let Some(row) = cells(row) else { break };
        previous = line;
        if gates.len() >= MAX_GATES {
            return Err(Error::Limit);
        }
        if row.len() != header.len() {
            return Err(Error::Corrupt);
        }
        let required = match required.map(|column| row[column].to_ascii_lowercase()) {
            None => None,
            Some(value) => match value.as_str() {
                "true" | "yes" => Some(true),
                "false" | "no" => Some(false),
                "" | "-" => None,
                _ => return Err(Error::Corrupt),
            },
        };
        let field = |column: Option<usize>| {
            column
                .map(|column| inline_value(row[column]))
                .filter(|name| !matches!(*name, "" | "-"))
                .map(str::to_owned)
        };
        gates.push(Gate {
            id: inline_value(row[id]).to_owned(),
            required,
            status: field(status),
            receipt: field(receipt),
        });
    }
    Ok(Some(validate(gates, scan)?))
}

pub(super) fn document(live: &str, scan: &ScanBudget<'_>) -> Result<Document, Error> {
    if live.trim_start().starts_with(['[', '{']) {
        return Ok(Document {
            gates: Some(json_gates(live, scan)?),
            owners: Vec::new(),
        });
    }

    let lines = visible_lines(live, scan)?;
    let mut eligible = false;
    let mut release_section = false;
    let mut archived_level = None;
    let mut result = Document {
        gates: None,
        owners: Vec::new(),
    };
    for item in scan.iter(lines.iter().enumerate()) {
        let (index, &(line, content)) = checked(item)?;
        if let Some((level, name)) = heading(content) {
            if archived_level.is_some_and(|old| level <= old) {
                archived_level = None;
            }
            if name.split_ascii_whitespace().next().is_some_and(|first| {
                matches!(
                    first,
                    "archive" | "archived" | "old" | "historical" | "retired"
                )
            }) {
                archived_level = Some(archived_level.map_or(level, |old| old.min(level)));
            }
            let release = matches!(
                name.as_str(),
                "release checklist" | "release gates" | "gate catalog"
            );
            release_section = release && archived_level.is_none();
            eligible |= archived_level.is_none()
                && (release
                    || matches!(
                        name.as_str(),
                        "migrations" | "schema migrations" | "rollback plan"
                    ));
            continue;
        }
        if !release_section {
            continue;
        }
        if let Some(gates) = table(&lines[index..], scan)?
            && result.gates.replace(gates).is_some()
        {
            return Err(Error::AmbiguousRef);
        }
        let content = content.strip_prefix("- ").unwrap_or(content);
        if let Some((label, owner)) = content.split_once(':')
            && label.eq_ignore_ascii_case("release owner")
            && let Some(handle) = owner_handle(inline_value(owner.trim()))
        {
            result.owners.push((line, handle.to_owned()));
        }
    }
    if !eligible && result.gates.is_none() {
        return Err(Error::IncompleteHistory);
    }
    Ok(result)
}
