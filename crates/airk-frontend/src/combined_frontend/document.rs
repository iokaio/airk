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

/// Resolve an unspecified index among the members that can serve a document.
async fn locate_document_member<'a, T, F>(
    members: &'a [T],
    path: &str,
    context: &ReadAttemptContext,
    mut probe: impl FnMut(&'a T) -> F,
) -> std::result::Result<&'a T, Value>
where
    F: std::future::Future<Output = Result<Value>>,
{
    use airk_core::readiness::VectorEngineReindexRequired;
    let mut found = None;
    let mut admissible = None;
    for member in members {
        let result = match probe(member).await {
            Ok(result) => result,
            Err(error)
                if Instant::now() < context.deadline()
                    && error.is::<VectorEngineReindexRequired>() =>
            {
                continue;
            }
            Err(error) => return Err(call_refusal(&error, context)),
        };
        let body = canonical_body(&result);
        if result_failed(&result) {
            match body["error"]["code"].as_str() {
                Some("scoped_read_unavailable" | "scope_refused") => continue,
                Some(VectorEngineReindexRequired::CODE) => {
                    let valid = serde_json::from_value::<VectorEngineReindexRequired>(
                        body["error"].clone(),
                    )
                    .is_ok_and(|refusal| refusal.validate().is_ok());
                    if valid {
                        continue;
                    }
                }
                _ => {}
            }
            return Err(refusal(IndexUnavailable));
        }
        admissible = Some(member);
        if body.pointer("/read/resolved_path").and_then(Value::as_str) == Some(path)
            && found.replace(member).is_some()
        {
            return Err(refusal(OriginatingIndexRequired));
        }
    }
    found.or(admissible).ok_or_else(|| refusal(ScopeRefused))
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
            let probe = |member| {
                self.document_member_call(
                    member,
                    "airk_file_info",
                    json!({"path": request.path, "response_mode": "full"}),
                    context,
                )
            };
            match locate_document_member(&before.members, &request.path, context, probe).await {
                Ok(member) => member,
                Err(result) => return Ok(result),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn document_probe_skips_previous_engine_members_on_either_side_of_the_owner() {
        use airk_core::readiness::VectorEngineReindexRequired;
        let token = "airk-r1:79bfd9a098a3b500afde39b3d79a0305:4:614df4ccbc98515c1da95b5e37b49c9dc4d7aaf44cecea857b0b9aefdeffc476".parse().unwrap();
        let old = VectorEngineReindexRequired::new("local".into(), token, None);
        let context = ReadAttemptContext::new(
            Instant::now() + std::time::Duration::from_secs(5),
            tokio_util::sync::CancellationToken::new(),
        );
        let path = "sample.md";
        let probe = |member: &&str| {
            std::future::ready(match *member {
                "old" => Ok(native_envelope(old.receipt())),
                "old-transport" => Err(anyhow::Error::new(old.clone())),
                "current" => Ok(native_envelope(json!({"read":{"resolved_path":path}}))),
                _ => Ok(refusal(ScopeRefused)),
            })
        };
        for members in [
            ["old", "current", "old-transport"],
            ["old-transport", "old", "current"],
        ] {
            assert_eq!(
                locate_document_member(&members, path, &context, probe)
                    .await
                    .unwrap(),
                &"current"
            );
        }
        let denied = locate_document_member(&["old", "outside"], path, &context, probe)
            .await
            .unwrap_err();
        assert_eq!(canonical_body(&denied)["error"]["code"], "scope_refused");
        let ambiguous =
            locate_document_member(&["current", "old", "current"], path, &context, probe)
                .await
                .unwrap_err();
        assert_eq!(
            canonical_body(&ambiguous)["error"]["code"],
            "originating_index_required"
        );
    }
}
