// SPDX-License-Identifier: Apache-2.0
//! Verify the observed scope and attach its native delivery receipt.
use super::*;

/// Recheck the admitted revision, pending fence and every applied policy.
pub(super) async fn check_delivery_scope(
    control: &Path,
    scope: &DeliveryScope,
    deadline: Instant,
) -> Result<()> {
    let root = control.to_path_buf();
    let scope = scope.clone();
    tokio::time::timeout_at(
        deadline.into(),
        tokio::task::spawn_blocking(move || {
            let until = deadline.min(Instant::now() + Duration::from_secs(2));
            let mut registry = ServiceRegistry::open_saved_before(&root, Some(until))?;
            airk_catalog_control::catalog_authority::CatalogReadPlan::new(
                &mut registry,
                scope.namespace,
                scope.selection,
            )
            .check_delivery(&scope.policies)
        }),
    )
    .await??
}

pub(super) async fn deliver_in_process(
    control: &Path,
    selection_ref: &SelectionScopeRef,
    namespace: Incarnation,
    issue: &SelectionIssue,
    delivery: Delivery<'_>,
) -> Result<CombinedDeliveryReceipt> {
    let Delivery {
        scope,
        result_digest,
        deadline,
    } = delivery;
    ensure!(
        scope.selection == *selection_ref && scope.namespace == namespace,
        ScopeReadRefused
    );
    check_delivery_scope(control, scope, deadline).await?;
    let scope_identity = scope.identity;
    let revision = selection_ref.catalog_revision;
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
        scope: &DeliveryScope,
        result: Value,
        deadline: Instant,
    ) -> Result<Value> {
        self.finalize_budget(scope, result, deadline, ReplyBudget::Read)
            .await
    }

    pub(super) async fn finalize_budget(
        &self,
        scope: &DeliveryScope,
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
                    scope,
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
