// SPDX-License-Identifier: Apache-2.0
//! Resolve one document inside the frozen selection before requesting text.
use super::*;
use airk_core::agent_assist::{
    document::{DocumentRequest, NATIVE_TOOL, document_error},
    tools::AgentToolErrorCode::{self, *},
};
use airk_mcp::read_attempt::ReadAttemptContext;

fn refusal(code: AgentToolErrorCode) -> Value {
    native_envelope(document_error(code).body())
}

fn call_refusal(error: &anyhow::Error, context: &ReadAttemptContext) -> Value {
    if Instant::now() < context.deadline()
        && let Some(refusal) =
            error.downcast_ref::<airk_core::readiness::VectorEngineReindexRequired>()
    {
        return native_envelope(refusal.receipt());
    }
    refusal(if Instant::now() >= context.deadline() {
        SourceUnverified
    } else if error.is::<ScopeReadRefused>() {
        ScopeRefused
    } else {
        IndexUnavailable
    })
}

impl<S: Session> Backend<S> {
    pub(super) async fn execute_document(
        &self,
        args: Map<String, Value>,
        before: Snapshot<S::Authority, S::Child>,
        context: &ReadAttemptContext,
    ) -> Result<Value> {
        let Ok(mut request) = serde_json::from_value::<DocumentRequest>(Value::Object(args)) else {
            return Ok(refusal(InvalidInput));
        };
        if request.validate().is_err() {
            return Ok(refusal(InvalidInput));
        }

        let member = if let Some(index) = request.index.take() {
            let id = index.parse::<IndexId>().ok();
            let mut matching = before
                .members
                .iter()
                .filter(|member| id.map_or(member.index.name == index, |id| member.index.id == id));
            match (matching.next(), matching.next()) {
                (Some(member), None) => member,
                (Some(_), Some(_)) => return Ok(refusal(OriginatingIndexRequired)),
                _ => return Ok(refusal(ScopeRefused)),
            }
        } else if let [member] = before.members.as_slice() {
            member
        } else {
            let mut found = None;
            let mut admissible = None;
            for member in &before.members {
                let probe = match self
                    .document_member_call(
                        member,
                        "airk_file_info",
                        json!({"path": request.path, "response_mode": "full"}),
                        context,
                    )
                    .await
                {
                    Ok(result) => result,
                    Err(error) => return Ok(call_refusal(&error, context)),
                };
                let body = canonical_body(&probe);
                if result_failed(&probe) {
                    if matches!(
                        body["error"]["code"].as_str(),
                        Some("scoped_read_unavailable" | "scope_refused")
                    ) {
                        continue;
                    }
                    if body["error"]["code"]
                        == airk_core::readiness::VectorEngineReindexRequired::CODE
                    {
                        let refusal: airk_core::readiness::VectorEngineReindexRequired =
                            serde_json::from_value(body["error"].clone())?;
                        refusal.validate()?;
                        return self
                            .finalize(
                                &before.delivery,
                                native_envelope(refusal.receipt()),
                                context.deadline(),
                            )
                            .await;
                    }
                    return Ok(refusal(IndexUnavailable));
                }
                admissible = Some(member);
                if body.pointer("/read/resolved_path").and_then(Value::as_str)
                    == Some(request.path.as_str())
                    && found.replace(member).is_some()
                {
                    return Ok(refusal(OriginatingIndexRequired));
                }
            }
            match found.or(admissible) {
                Some(member) => member,
                None => return Ok(refusal(ScopeRefused)),
            }
        };
        let result = match self
            .document_member_call(member, NATIVE_TOOL, serde_json::to_value(request)?, context)
            .await
        {
            Ok(result) => result,
            Err(error) => return Ok(call_refusal(&error, context)),
        };
        // Delivery rechecks the admitted catalog and live grant within the original deadline.
        match self
            .finalize(&before.delivery, result, context.deadline())
            .await
        {
            Ok(result) => Ok(result),
            Err(error) => Ok(call_refusal(&error, context)),
        }
    }

    async fn document_member_call(
        &self,
        member: &Member<S::Authority, S::Child>,
        tool: &str,
        args: Value,
        context: &ReadAttemptContext,
    ) -> Result<Value> {
        let child = self.child(member)?;
        tokio::time::timeout_at(
            context.deadline().into(),
            child.call_with_read_context(
                tool.into(),
                args.as_object()
                    .context("document tool arguments must be an object")?
                    .clone(),
                1,
                context.clone().with_member_capture(
                    airk_mcp::read_attempt::MemberReadCapture::new(
                        member.index.id,
                        member.index.backing.binding,
                        member.authority.member_fingerprint()?,
                        false,
                    ),
                ),
            ),
        )
        .await?
    }
}
