// SPDX-License-Identifier: Apache-2.0
//! Resolve one document inside the frozen selection before requesting text.
use super::*;
use airk_core::agent_assist::{
    document::{DocumentRequest, NATIVE_TOOL, document_error, seal_continuation},
    tools::AgentToolErrorCode::{self, *},
};
use airk_mcp::read_attempt::ReadAttemptContext;

fn refusal(code: AgentToolErrorCode) -> Value {
    native_envelope(document_error(code).body())
}

fn call_refusal(error: &anyhow::Error, context: &ReadAttemptContext) -> Value {
    if Instant::now() < context.deadline()
        && let Some(refusal) = error.downcast_ref::<airk_core::readiness::IncompatibleIndex>()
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

/// Take the index selector off a request that goes to the member it names. The member
/// binds every other selector. The frontend holds this one to the selector that the
/// continuation was delivered under, ID or name exactly as the caller sent it.
fn take_selector(request: &mut DocumentRequest) -> Option<String> {
    let selector = request.index.take();
    if let Some(token) = &mut request.continuation
        && let Some(own) = seal_continuation(token, selector.as_deref())
    {
        *token = own;
    }
    selector
}

/// Seal the caller's selector into the continuation the member returned.
fn bind_selector(mut result: Value, selector: Option<&str>) -> Value {
    if selector.is_none() || result_failed(&result) {
        return result;
    }
    let mut body = canonical_body(&result);
    let sealed = body["continuation"]
        .as_str()
        .and_then(|token| seal_continuation(token, selector));
    if let Some(sealed) = sealed {
        body["continuation"] = sealed.into();
        result = native_envelope(body);
    }
    result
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
    use airk_core::readiness::IncompatibleIndex;
    let mut found = None;
    let mut admissible = None;
    for member in members {
        let result = match probe(member).await {
            Ok(result) => result,
            Err(error)
                if Instant::now() < context.deadline() && error.is::<IncompatibleIndex>() =>
            {
                continue;
            }
            Err(error) => return Err(call_refusal(&error, context)),
        };
        let body = canonical_body(&result);
        if result_failed(&result) {
            match body["error"]["code"].as_str() {
                Some("scoped_read_unavailable" | "scope_refused") => continue,
                Some(IncompatibleIndex::CODE)
                    if IncompatibleIndex::matches_receipt(&body["error"]) =>
                {
                    continue;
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

        let selector = take_selector(&mut request);
        let member = if let Some(index) = &selector {
            let id = index.parse::<IndexId>().ok();
            let mut matching = before.members.iter().filter(|member| {
                id.map_or(member.index.name == *index, |id| member.index.id == id)
            });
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
            Ok(result) => bind_selector(result, selector.as_deref()),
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

    /// Follow one continuation from the member's reply to the caller and back.
    #[test]
    fn a_continuation_returns_to_the_member_only_under_the_selector_it_was_sent_with() {
        let own = format!("airk-doc2:{}:7:0", "3c".repeat(32));
        let id = "idx_01010101010101010101010101010101";
        let request = |index: Option<&str>, token: Option<&str>| -> DocumentRequest {
            serde_json::from_value(json!({
                "path": "payments/requirements.xlsx",
                "index": index,
                "sheet": "Payouts",
                "header": "Status",
                "continuation": token,
            }))
            .unwrap()
        };
        for sent in [None, Some("Payments"), Some(id)] {
            let mut first = request(sent, None);
            let selector = take_selector(&mut first);
            assert_eq!(selector.as_deref(), sent);
            assert!(first.index.is_none() && first.continuation.is_none());

            let reply = native_envelope(json!({"outcome": "ambiguous", "continuation": own}));
            let delivered = bind_selector(reply, selector.as_deref());
            let body = canonical_body(&delivered);
            assert_eq!(body["outcome"], "ambiguous");
            assert_eq!(
                serde_json::from_str::<Value>(delivered["content"][0]["text"].as_str().unwrap())
                    .unwrap(),
                body,
                "both forms of the reply carry the same token"
            );
            let token = body["continuation"].as_str().unwrap();
            for repeated in [
                None,
                Some("Payments"),
                Some(id),
                Some("payments"),
                Some("Other"),
            ] {
                let mut next = request(repeated, Some(token));
                take_selector(&mut next);
                let forwarded = next.continuation.unwrap();
                assert_eq!(
                    forwarded == own,
                    repeated == sent,
                    "sent {sent:?}, repeated {repeated:?}"
                );
                // A wrong selector stays well formed, so the member calls it stale.
                assert!(forwarded.starts_with("airk-doc2:") && forwarded.ends_with(":7:0"));
            }
        }
        // A complete reply, a refusal and a malformed token pass through unchanged.
        let complete = native_envelope(json!({"outcome": "found"}));
        assert_eq!(bind_selector(complete.clone(), Some("Payments")), complete);
        let refused = refusal(Stale);
        assert_eq!(bind_selector(refused.clone(), Some("Payments")), refused);
        let mut malformed = request(Some("Payments"), Some("airk-doc2:short:7:0"));
        take_selector(&mut malformed);
        assert_eq!(
            malformed.continuation.as_deref(),
            Some("airk-doc2:short:7:0")
        );
    }

    #[tokio::test]
    async fn document_probe_skips_previous_engine_members_on_either_side_of_the_owner() {
        use airk_core::readiness::IncompatibleIndex;
        let context = ReadAttemptContext::new(
            Instant::now() + std::time::Duration::from_secs(5),
            tokio_util::sync::CancellationToken::new(),
        );
        let path = "sample.md";
        let probe = |member: &&str| {
            std::future::ready(match *member {
                "old" => Ok(native_envelope(IncompatibleIndex.receipt())),
                "old-transport" => Err(anyhow::Error::new(IncompatibleIndex)),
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
