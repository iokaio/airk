// SPDX-License-Identifier: Apache-2.0
//! Typed confirmation of destructive admin calls (contracts §4.3b, U98).
//!
//! What must be typed is the shared core rule
//! (`CatalogOperation::confirmation_target`, `plan_confirmation_text`), so
//! the admin pages and `airk` cannot disagree. The current display name
//! is read through the same canonical handlers as every other read; the
//! browser's text must equal it exactly before anything is sent. The native
//! digest check still decides whether the reviewed draft is current.
use super::Dispatch;
use airk_core::{
    catalog_management::{
        CatalogEntity, CatalogItem, CatalogRevisionChanged, ConfirmationTarget,
        plan_confirmation_text,
    },
    index_catalog::CatalogRevision,
    service::{ControlMethod, ControlResponse},
};
use airk_endpoint::admin_contract::{AdminCode, Confirmation, MAX_CONFIRM_TEXT_BYTES};

/// Why the call was not sent: a refusal of this plane, or the answer of the
/// native read that the confirmation depends on.
pub(super) enum Refused {
    Admin(AdminCode),
    Native(Box<ControlResponse>),
}
impl From<AdminCode> for Refused {
    fn from(code: AdminCode) -> Self {
        Self::Admin(code)
    }
}

/// The current display name of a catalog entity at `revision`.
async fn entity_name(
    dispatch: &Dispatch,
    entity: CatalogEntity,
    revision: CatalogRevision,
) -> Result<String, Refused> {
    let response = dispatch(ControlMethod::CatalogDetail {
        entity: entity.clone(),
        expected_catalog_revision: Some(revision),
    })
    .await
    .map_err(|_| AdminCode::AdminInternal)?;
    let detail = match response {
        ControlResponse::CatalogDetail { detail, .. } => detail,
        // The reviewed catalog is gone. The typed name may well be right, so the
        // page is told what happened and can prepare the review again.
        ControlResponse::Failure { ref code } if code == CatalogRevisionChanged::CODE => {
            return Err(Refused::Native(Box::new(response)));
        }
        // A retired target leaves nothing to confirm against.
        _ => return Err(AdminCode::AdminConfirmationMismatch.into()),
    };
    match (entity, detail.item) {
        (CatalogEntity::Project { id }, Some(CatalogItem::Project(project)))
            if project.id == id =>
        {
            Ok(project.name)
        }
        (CatalogEntity::Index { id }, Some(CatalogItem::Index(index))) if index.id == id => {
            Ok(index.name)
        }
        _ => Err(AdminCode::AdminConfirmationMismatch.into()),
    }
}

/// The text `rule` requires for `method`, or `None` when it needs none.
async fn expected(
    dispatch: &Dispatch,
    rule: Confirmation,
    method: &ControlMethod,
) -> Result<Option<String>, Refused> {
    match (rule, method) {
        (Confirmation::CatalogTarget, ControlMethod::CatalogApply { request, .. }) => {
            let revision = request.expected_catalog_revision;
            match request.operation.confirmation_target() {
                None => Ok(None),
                Some(ConfirmationTarget::Id(id)) => Ok(Some(id)),
                Some(ConfirmationTarget::ProjectName(id)) => {
                    entity_name(dispatch, CatalogEntity::Project { id }, revision)
                        .await
                        .map(Some)
                }
                Some(ConfirmationTarget::IndexName(id)) => {
                    entity_name(dispatch, CatalogEntity::Index { id }, revision)
                        .await
                        .map(Some)
                }
            }
        }
        (Confirmation::PlanId, ControlMethod::PlanExecute { id, .. }) => {
            Ok(Some(plan_confirmation_text(id)))
        }
        // U100: the location's path as the service's inventory lists it now.
        (Confirmation::StorageTarget, ControlMethod::StoragePurge { kind, .. }) => {
            let response = dispatch(ControlMethod::StorageInventory {})
                .await
                .map_err(|_| AdminCode::AdminInternal)?;
            let ControlResponse::StorageInventory { inventory } = response else {
                return Err(AdminCode::AdminConfirmationMismatch.into());
            };
            inventory
                .locations
                .into_iter()
                .find(|location| location.kind == *kind)
                .map(|location| Some(location.path))
                .ok_or(AdminCode::AdminConfirmationMismatch.into())
        }
        _ => Err(AdminCode::AdminMalformedRequest.into()),
    }
}

/// Refuse the call unless `text` equals the target's current name.
pub(super) async fn check(
    dispatch: &Dispatch,
    rule: Confirmation,
    method: &ControlMethod,
    text: Option<&str>,
) -> Result<(), Refused> {
    if text.is_some_and(|text| text.len() > MAX_CONFIRM_TEXT_BYTES) {
        return Err(AdminCode::AdminMalformedRequest.into());
    }
    match expected(dispatch, rule, method).await? {
        None => Ok(()),
        Some(name) if text == Some(name.as_str()) => Ok(()),
        Some(_) => Err(AdminCode::AdminConfirmationMismatch.into()),
    }
}
