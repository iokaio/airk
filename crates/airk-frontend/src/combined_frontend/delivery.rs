// SPDX-License-Identifier: Apache-2.0
//! Verify the observed scope and attach its native delivery receipt.
use super::*;

/// The in-process final delivery of a selection or open read: the catalog
/// path's `validate_delivery` (the same snapshot, still authorized at exactly
/// the selection's revision), then the gate's receipt under the live nonce.
pub(super) async fn deliver_in_process<S: Session>(
    session: &S,
    control: &Path,
    selection_ref: &SelectionScopeRef,
    namespace: Incarnation,
    issue: &SelectionIssue,
    delivery: Delivery<'_>,
) -> Result<CombinedDeliveryReceipt> {
    let Delivery {
        selected,
        scope_identity,
        result_digest,
        deadline,
    } = delivery;
    let current = tokio::time::timeout_at(
        tokio::time::Instant::from_std(deadline),
        session.snapshot(control, selected),
    )
    .await??;
    let revision = selection_ref.catalog_revision;
    ensure!(
        current.identity == scope_identity && current.revision == revision,
        ScopeReadRefused
    );
    let receipt = issue(selection_ref, scope_identity, result_digest)?;
    ensure!(
        receipt.schema == 1
            && receipt.service_instance == selection_ref.service_instance
            && receipt.namespace == namespace
            && receipt.catalog_revision == revision
            && receipt.scope_identity == scope_identity
            && receipt.result_digest == result_digest,
        ScopeReadRefused
    );
    Ok(receipt)
}

impl<S: Session> Backend<S> {
    pub(super) async fn finalize(
        &self,
        selected: &QuerySelection,
        scope_identity: Sha256Digest,
        result: Value,
        deadline: Instant,
    ) -> Result<Value> {
        self.finalize_budget(
            selected,
            scope_identity,
            result,
            deadline,
            ReplyBudget::Read,
        )
        .await
    }

    pub(super) async fn finalize_budget(
        &self,
        selected: &QuerySelection,
        scope_identity: Sha256Digest,
        result: Value,
        deadline: Instant,
        budget: ReplyBudget,
    ) -> Result<Value> {
        ensure!(
            !self.closed.load(std::sync::atomic::Ordering::Acquire),
            ScopeReadRefused
        );
        let was_error = result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut body = canonical_body(&result);
        let result_digest = framed_digest(
            b"airk/combined-delivery-result/1",
            &[&serde_json::to_vec(&body)?],
        );
        let receipt = self
            .selection
            .deliver(
                &self.control,
                &self.service_instance,
                Delivery {
                    selected,
                    scope_identity,
                    result_digest,
                    deadline,
                },
            )
            .await?;
        ensure!(
            !self.closed.load(std::sync::atomic::Ordering::Acquire),
            ScopeReadRefused
        );
        body["delivery_observation"] =
            json!({"receipt":receipt,"digest_basis":"canonical_body_without_delivery_observation"});
        let mut result = native_envelope(body);
        if was_error || result_failed(&result) {
            result["isError"] = true.into();
        }
        check_public_reply_budget(&result, budget)?;
        Ok(result)
    }
}
