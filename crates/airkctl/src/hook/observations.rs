// SPDX-License-Identifier: Apache-2.0
//! Keep only paths and returned line bounds. Request arguments (including read limits and
//! search roots) cannot establish what the model saw.
use airk_core::agent_assist::hook::{
    EvidenceSource, HookClient, HookEventKind, MAX_EVENT_PATHS, MAX_OBSERVED_LINES, Observation,
    ToolEvidence, ToolKind, line_sha256,
};
use serde_json::Value;

mod indexed;
pub(super) use indexed::{cli_kind, indexed_kind};

fn push(out: &mut Vec<Observation>, path: &str, first_line: Option<u32>, line_sha256: Vec<String>) {
    let last_line = first_line.and_then(|start| {
        start.checked_add(u32::try_from(line_sha256.len()).ok()?.checked_sub(1)?)
    });
    let item = Observation {
        path: path.to_owned(),
        first_line,
        last_line,
        line_sha256,
    };
    if out.len() < MAX_EVENT_PATHS && item.valid() && !out.contains(&item) {
        out.push(item);
    }
}

/// rg content mode prefixes matching lines with path:line:. Skip unnumbered results,
/// count mode and context separators, rather than guessing where the displayed text belongs.
fn grep_lines(out: &mut Vec<Observation>, content: &str) {
    for row in content.lines() {
        let mut boundaries = row.match_indices(':').map(|(at, _)| at);
        let Some(mut before) = boundaries.next() else {
            continue;
        };
        // A drive prefix is part of the path.
        if before == 1
            && row.as_bytes()[0].is_ascii_alphabetic()
            && row
                .as_bytes()
                .get(2)
                .is_some_and(|c| matches!(c, b'\\' | b'/'))
        {
            let Some(next) = boundaries.next() else {
                continue;
            };
            before = next;
        }
        let Some(after) = boundaries.next() else {
            continue;
        };
        let digits = &row[before + 1..after];
        if !digits.is_empty()
            && digits.bytes().all(|c| c.is_ascii_digit())
            && let Ok(line) = digits.parse::<u32>()
        {
            push(
                out,
                &row[..before],
                Some(line),
                vec![line_sha256(&row[after + 1..])],
            );
        }
        if out.len() == MAX_EVENT_PATHS {
            break;
        }
    }
}

fn claude(tool: &str, response: &Value, out: &mut Vec<Observation>) {
    match tool {
        "Read" if response["type"] == "text" => {
            let file = &response["file"];
            let (Some(path), Some(text), Some(start), Some(count), Some(total)) = (
                file["filePath"].as_str(),
                file["content"].as_str(),
                file["startLine"].as_u64(),
                file["numLines"].as_u64(),
                file["totalLines"].as_u64(),
            ) else {
                return;
            };
            if text.is_empty() || start == 0 || count == 0 {
                return;
            }
            let Some(last) = start.checked_add(count - 1) else {
                return;
            };
            let lines = text.split('\n');
            let shown = lines.clone().count() as u64;
            if last > total || count > shown {
                return;
            }
            // Claude counts a cursor line after the final newline when a Read reaches EOF.
            // It has no on-disk span. Keep physical blank lines and partial-read bounds.
            let eof_cursor = last == total && count == shown && text.ends_with('\n');
            let physical = count - u64::from(eof_cursor);
            if let Ok(first) = u32::try_from(start) {
                let hashes = lines
                    .take((physical as usize).min(MAX_OBSERVED_LINES))
                    .map(line_sha256)
                    .collect();
                push(out, path, Some(first), hashes);
            }
        }
        "Grep" if response["mode"] == "content" => {
            if let Some(text) = response["content"].as_str() {
                grep_lines(out, text);
            }
        }
        "Glob" | "Grep" if tool == "Glob" || response["mode"] == "files_with_matches" => {
            if let Some(files) = response["filenames"].as_array() {
                for file in files.iter().filter_map(Value::as_str).take(MAX_EVENT_PATHS) {
                    push(out, file, None, Vec::new());
                }
            }
        }
        _ => {}
    }
}

fn copilot(input: &Value, out: &mut Vec<Observation>) {
    let response = &input["toolResult"];
    let args = &input["toolArgs"];
    if response["resultType"] != "success" {
        return;
    }
    let Some(text) = response["textResultForLlm"]
        .as_str()
        .filter(|v| !v.is_empty())
    else {
        return;
    };
    match input["toolName"].as_str() {
        // The observed CLI returns unnumbered raw text, so no range is proven.
        Some("view") => {
            if let Some(path) = args["path"].as_str() {
                push(out, path, None, Vec::new());
            }
        }
        Some("glob") | Some("rg")
            if input["toolName"] == "glob" || args["output_mode"] == "files_with_matches" =>
        {
            for path in text.lines().take(MAX_EVENT_PATHS) {
                if path.starts_with("./")
                    || path.starts_with(".\\")
                    || std::path::Path::new(path).is_absolute()
                {
                    push(out, path, None, Vec::new());
                }
            }
        }
        Some("rg") if args["output_mode"] == "content" => grep_lines(out, text),
        _ => {}
    }
}

fn returned(client: HookClient, event: &HookEventKind, input: &Value) -> Vec<Observation> {
    let mut out = Vec::new();
    if input.get("is_error") == Some(&Value::Bool(true))
        || input.get("error").is_some()
        || !matches!(
            event,
            HookEventKind::PostToolUse {
                tool: ToolKind::Read | ToolKind::Search,
                ..
            }
        )
    {
        return out;
    }
    if client == HookClient::Copilot && input.get("toolResult").is_some() {
        copilot(input, &mut out);
    } else if client != HookClient::Codex
        && let Some(response) = input.get("tool_response")
        && response.get("error").is_none()
        && response.get("is_error") != Some(&Value::Bool(true))
    {
        claude(
            input["tool_name"].as_str().unwrap_or(""),
            response,
            &mut out,
        );
    }
    out
}

pub(super) fn capture(
    client: HookClient,
    event: &HookEventKind,
    input: &Value,
) -> (Vec<Observation>, Option<ToolEvidence>) {
    let native = returned(client, event, input);
    if native.is_empty() {
        return (native, indexed::capture(client, event, input));
    }
    let source = match (
        client,
        input["tool_name"]
            .as_str()
            .or_else(|| input["toolName"].as_str()),
    ) {
        (HookClient::ClaudeCode, Some("Read")) => Some(EvidenceSource::ClaudeRead),
        (_, Some("Grep" | "grep" | "rg")) => Some(if native[0].first_line.is_some() {
            EvidenceSource::GrepLines
        } else {
            EvidenceSource::GrepFiles
        }),
        (_, Some("Glob" | "glob")) => Some(EvidenceSource::Glob),
        _ => None,
    };
    (
        native,
        source.map(|source| ToolEvidence {
            source,
            indexed: Vec::new(),
        }),
    )
}
