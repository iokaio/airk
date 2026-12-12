// SPDX-License-Identifier: Apache-2.0
//! Canonical Workbench review over an already admitted evidence backend.

use super::{call_with_context, require_envelope, require_live};
pub(super) use airk_core::changes::review::OPERATION;
use airk_core::{
    changes::review::{RESULT_SCHEMA, Request, View, test_pattern},
    index_catalog::encoded_size,
    service::MAX_TOOLS_CALL_RESPONSE_BYTES,
};
use airk_mcp::{
    read_attempt::ReadAttemptContext,
    remote::RemoteTools,
    response::ResponseMode,
    unified::{failure, success},
};
use anyhow::Result;
use serde_json::{Map, Value, json};

const RESPONSE_BUDGET: usize = MAX_TOOLS_CALL_RESPONSE_BYTES - 256;

pub(super) async fn review(
    backend: &dyn RemoteTools,
    mut arguments: Map<String, Value>,
    context: ReadAttemptContext,
) -> Result<Value> {
    if let Some(mode) = arguments.remove("response_mode")
        && mode != "full"
    {
        return Ok(failure(
            "invalid_review_input",
            "Review requires full response mode.",
        ));
    }
    let page = match serde_json::from_value::<Request>(Value::Object(arguments))
        .map_err(anyhow::Error::from)
        .and_then(Request::page)
    {
        Ok(page) => page,
        Err(error) => return Ok(failure("invalid_review_input", &error.to_string())),
    };
    let pattern = context.review_test_path_pattern();
    let classifier = test_pattern(&pattern)?;
    let mut files = Vec::with_capacity(page.files.len());
    let mut receipt_bytes = 0;
    for file in page.files {
        let path = &file.path;
        let is_test = classifier.is_match(path);
        let mut reads = Vec::new();
        for target in file.original_path.iter().chain(std::iter::once(path)) {
            reads.push(read(backend, &context, "file_info", json!({"path": target})).await?);
            if page.view == View::Impact {
                reads.push(
                    read(
                        backend,
                        &context,
                        "related_code",
                        json!({
                            "target": target, "purpose": "change", "detail": true
                        }),
                    )
                    .await?,
                );
            }
            if page.view != View::Changes && !classifier.is_match(target) {
                reads.push(
                    read(backend, &context, "covering_tests", json!({"path": target})).await?,
                );
            }
        }
        let Ok(bytes) = encoded_size(&reads, RESPONSE_BUDGET - receipt_bytes) else {
            return Ok(reply_budget_refusal());
        };
        receipt_bytes += bytes;
        files.push(json!({
            "path": path, "change": file, "test_candidate": is_test, "reads": reads,
        }));
    }
    let read_errors = files.iter().any(|file| {
        file["reads"]
            .as_array()
            .is_some_and(|reads| reads.iter().any(|read| read["response"]["isError"] == true))
    });
    let body = json!({
        "schema": RESULT_SCHEMA,
        "input_source": page.source,
        "dirty_buffers": if page.source == "editor_git" { "editor_observation" } else { "unavailable" },
        "candidate_basis": "static_candidates",
        "tests_executed": 0,
        "test_path_pattern": pattern,
        "view": page.view,
        "offset": page.offset,
        "total": page.total,
        "next_offset": page.next_offset,
        "truncated": page.next_offset.is_some(),
        "read_errors": read_errors,
        "files": files,
    });
    Ok(review_reply(body))
}

fn review_reply(body: Value) -> Value {
    let envelope = success(body);
    if encoded_size(&envelope, RESPONSE_BUDGET).is_err() {
        return reply_budget_refusal();
    }
    envelope
}

fn reply_budget_refusal() -> Value {
    failure(
        "review_reply_budget",
        "The retained review exceeds its reply budget. Narrow the changed-file set.",
    )
}

async fn read(
    backend: &dyn RemoteTools,
    context: &ReadAttemptContext,
    tool: &str,
    arguments: Value,
) -> Result<Value> {
    require_live(context)?;
    let arguments = arguments
        .as_object()
        .expect("review tool arguments")
        .clone();
    let response = call_with_context(
        backend,
        tool.into(),
        arguments.clone(),
        ResponseMode::Full,
        context.clone(),
    )
    .await?;
    require_envelope(&response)?;
    Ok(
        json!({"request": {"tool": tool, "arguments": arguments, "response_mode": "full"}, "response": response}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_enforces_the_final_mirrored_response_budget() {
        let oversized = json!({"receipt":"x".repeat(2 * 1024 * 1024)});
        assert!(encoded_size(&oversized, 3 * 1024 * 1024).is_ok());
        assert!(encoded_size(&success(oversized.clone()), RESPONSE_BUDGET).is_err());
        let refusal = review_reply(oversized);
        assert_eq!(
            refusal["structuredContent"]["error"]["code"],
            "review_reply_budget"
        );
        assert!(encoded_size(&refusal, RESPONSE_BUDGET).is_ok());
        let small = json!({"receipt":"bounded"});
        assert_eq!(review_reply(small.clone()), success(small));
    }
}
