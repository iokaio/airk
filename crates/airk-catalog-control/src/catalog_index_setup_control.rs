// SPDX-License-Identifier: Apache-2.0
//! Explicit native setup on the existing accepted metadata actor. The saved
//! operation survives waiter cancellation; source files are never modified.
use crate::catalog_index_setup::{IndexSetupReviewRejected, NativeSetupReview};
use airk_core::identity::Sha256Digest;
use airk_core::{
    catalog_setup::{IndexSetupDraft, IndexSetupRequest, SetupCompletion, SetupSource, SetupStage},
    service::{ControlMethod, ControlResponse},
};
use airk_store::service::registry::{
    ServiceRegistry, SourceBoundary,
    catalog::{
        IndexNameConflict,
        setup::{IndexSetupConflict, IndexSetupReservationRejected},
    },
};
use anyhow::{Context, Result, ensure};
use std::path::Path;

/// Why a setup review refused its inputs, as a failure code (the service
/// answers `Failure { code }` with it instead of the generic
/// `invalid_registry_request`). Attached as context, so the original error
/// chain stays for diagnosis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexSetupRefused(pub &'static str);
impl std::fmt::Display for IndexSetupRefused {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str(self.0)
    }
}

fn apply_refusal(error: &anyhow::Error) -> Option<&'static str> {
    Some(match error.downcast_ref::<IndexSetupConflict>()? {
        IndexSetupConflict::StaleRevision => "catalog_revision_changed",
        IndexSetupConflict::ExistingIndex | IndexSetupConflict::ExistingRegistration => {
            "index_setup_already_registered"
        }
        IndexSetupConflict::OccupiedStorage => "index_setup_storage_occupied",
    })
}

/// Pure: the refusal code of a setup draft error, when the user can act on it.
pub fn setup_refusal(error: &anyhow::Error) -> Option<&'static str> {
    if let Some(code) = apply_refusal(error) {
        return Some(code);
    }
    if error.is::<SourceBoundary>() {
        return Some("index_setup_paths_overlap");
    }
    if error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound)
    }) {
        return Some("index_setup_path_missing");
    }
    let text = format!("{error:#}");
    [
        // The most specific causes first: the first match wins.
        ("alias namespace", "index_setup_alias_unavailable"),
        ("must already exist", "index_setup_path_missing"),
        ("overlaps", "index_setup_paths_overlap"),
        ("must be disjoint", "index_setup_paths_overlap"),
        ("roots overlap", "index_setup_paths_overlap"),
        ("occupied", "index_setup_storage_occupied"),
        (
            "foreign service collection binding",
            "index_setup_storage_occupied",
        ),
        (
            "collection storage is already registered",
            "index_setup_storage_occupied",
        ),
        ("redirected", "index_setup_path_redirected"),
        ("linked", "index_setup_path_redirected"),
        ("must be a directory", "index_setup_path_not_a_folder"),
        ("plain directory", "index_setup_path_not_a_folder"),
        (
            "additional source is not a directory",
            "index_setup_path_not_a_folder",
        ),
    ]
    .into_iter()
    .find(|(needle, _)| text.contains(needle))
    .map(|(_, code)| code)
}

fn refused(error: anyhow::Error) -> anyhow::Error {
    match setup_refusal(&error) {
        Some(code) => error.context(IndexSetupRefused(code)),
        None => error,
    }
}

pub fn execute(
    registry: &mut ServiceRegistry,
    control: &Path,
    method: &ControlMethod,
) -> Result<Option<ControlResponse>> {
    let ControlMethod::CatalogIndexSetupApply { draft } = method else {
        return execute_inner(registry, control, method);
    };
    draft.validate()?;
    ensure!(
        draft.request.caller == crate::local_ipc::caller_identity()?,
        "foreign setup caller"
    );
    let request_digest = draft.request.identity()?;
    match apply(registry, control, draft, request_digest) {
        Ok(response) => Ok(Some(response)),
        Err(failure) => {
            let saved = registry.index_setup_receipt(draft.request.caller, &draft.request.key);
            // A failed lookup or commit can hide an accepted operation. A
            // refusal needs a recognized pre-commit failure and confirmed absence.
            if let (ApplyFailure::BeforeReservation(error), Ok(None)) = (failure, &saved) {
                if error.is::<IndexNameConflict>() {
                    return Err(error);
                }
                if let Some(code) = apply_refusal(&error) {
                    return Err(error.context(IndexSetupRefused(code)));
                }
            }
            let observation = saved
                .ok()
                .flatten()
                .filter(|receipt| {
                    receipt.request == draft.request && receipt.request_digest == request_digest
                })
                .map(
                    |receipt| airk_core::service::CatalogOutcomeObservation::IndexSetup {
                        receipt: Box::new(receipt),
                    },
                );
            Ok(Some(ControlResponse::CatalogOutcomeUnknown {
                code: "catalog_index_setup_outcome_unknown".into(),
                caller: draft.request.caller,
                key: draft.request.key.clone(),
                request_digest,
                observation,
            }))
        }
    }
}

enum ApplyFailure {
    BeforeReservation(anyhow::Error),
    Uncertain,
}

impl From<anyhow::Error> for ApplyFailure {
    fn from(_: anyhow::Error) -> Self {
        Self::Uncertain
    }
}

fn apply(
    registry: &mut ServiceRegistry,
    control: &Path,
    draft: &IndexSetupDraft,
    request_digest: Sha256Digest,
) -> std::result::Result<ControlResponse, ApplyFailure> {
    let request = &draft.request;
    let caller = request.caller;
    let review = match registry.index_setup_receipt(caller, &request.key)? {
        Some(saved) => {
            if saved.request != *request || saved.request_digest != request_digest {
                return Err(ApplyFailure::Uncertain);
            }
            if saved.stage == SetupStage::Ready {
                return Ok(ControlResponse::CatalogIndexSetupApplied { receipt: saved });
            }
            // Exact accepted retries revalidate owned partial state. The
            // operation may already have changed the reviewed storage.
            crate::catalog_index_setup::review(control, request)?
        }
        None => review_and_reserve(registry, control, draft)?,
    };

    let prepared =
        crate::catalog_index_setup::prepare(registry, control, review)?.record(registry)?;
    let state = registry
        .catalog_state()?
        .context("setup catalog disappeared")?;
    let completion = SetupCompletion {
        legacy_adoption: None,
        prepared_digest: prepared
            .preparation
            .as_ref()
            .context("native preparation missing")?
            .digest,
        expected_catalog_revision: state.revision,
        expected_source_revision: prepared.source_revision,
    };
    Ok(ControlResponse::CatalogIndexSetupApplied {
        // U103: the new index is readable through its own index set.
        receipt: registry.complete_index_setup_with_index_set(
            caller,
            &request.key,
            request_digest,
            &completion,
        )?,
    })
}

fn review_and_reserve(
    registry: &mut ServiceRegistry,
    control: &Path,
    draft: &IndexSetupDraft,
) -> std::result::Result<NativeSetupReview, ApplyFailure> {
    let review = crate::catalog_index_setup::review(control, &draft.request).map_err(|error| {
        if error.is::<IndexSetupReviewRejected>() {
            ApplyFailure::BeforeReservation(error)
        } else {
            ApplyFailure::Uncertain
        }
    })?;
    let review_digest = review
        .review_digest()
        .map_err(ApplyFailure::BeforeReservation)?;
    if review_digest != draft.review_digest || review.storage_action() != draft.storage_action {
        return Err(ApplyFailure::BeforeReservation(anyhow::anyhow!(
            "setup filesystem review changed; review again before applying"
        )));
    }
    registry
        .reserve_index_setup(&draft.request)
        .map_err(|error| {
            if error.is::<IndexSetupReservationRejected>() {
                ApplyFailure::BeforeReservation(error)
            } else {
                ApplyFailure::Uncertain
            }
        })?;
    Ok(review)
}

fn execute_inner(
    registry: &mut ServiceRegistry,
    control: &Path,
    method: &ControlMethod,
) -> Result<Option<ControlResponse>> {
    let caller = match method {
        ControlMethod::CatalogIndexSetupDraft { .. }
        | ControlMethod::CatalogIndexSetupReceipt { .. } => crate::local_ipc::caller_identity()?,
        _ => return Ok(None),
    };
    Ok(Some(match method {
        ControlMethod::CatalogIndexSetupDraft { selection } => {
            selection.validate()?;
            let registration = airk_host::service_registration::prepare(
                Path::new(&selection.primary_root),
                Path::new(&selection.data_root),
                &selection.collection,
            )
            .map_err(refused)?;
            let mut sources = vec![SetupSource {
                canonical_path: registration.root.clone(),
                aliases: Vec::new(),
                owner: true,
            }];
            for root in &selection.additional_roots {
                let path = Path::new(&root.path)
                    .canonicalize()
                    .map_err(|error| refused(error.into()))?;
                if !path.is_dir() {
                    return Err(refused(anyhow::anyhow!(
                        "additional source is not a directory"
                    )));
                }
                sources.push(SetupSource {
                    canonical_path: path
                        .to_str()
                        .context("source path is not UTF-8")?
                        .to_owned(),
                    aliases: vec![root.alias.clone()],
                    owner: false,
                });
            }
            let request = IndexSetupRequest {
                caller,
                key: selection.key.clone(),
                expected_catalog_revision: selection.expected_catalog_revision,
                name: selection.name.clone(),
                registration,
                sources,
                setup_watch: selection.setup_watch,
            };
            let state = registry
                .catalog_state()?
                .context("Indexing catalog is unavailable")?;
            ensure!(
                state.namespace == request.key.namespace,
                "setup review catalog changed"
            );
            ensure!(
                state.revision == request.expected_catalog_revision,
                airk_core::catalog_management::CatalogRevisionChanged
            );
            let review =
                crate::catalog_index_setup::review_in_registry(control, &request, registry)
                    .map_err(refused)?;
            ControlResponse::CatalogIndexSetupDraft {
                likely_omitted: None,
                request_digest: request.identity()?,
                draft: IndexSetupDraft::new(
                    request,
                    review.storage_action(),
                    review.review_digest()?,
                )?,
            }
        }
        ControlMethod::CatalogIndexSetupReceipt {
            caller: requested,
            key,
        } => {
            ensure!(*requested == caller, "foreign setup caller");
            ControlResponse::CatalogIndexSetupReceipt {
                receipt: registry.index_setup_receipt(caller, key)?,
            }
        }
        _ => unreachable!("setup method was classified before native work"),
    }))
}

#[cfg(test)]
mod refusal_tests {
    use super::*;

    #[test]
    fn setup_review_errors_name_what_the_user_can_fix() {
        let missing = anyhow::Error::from(std::io::Error::from(std::io::ErrorKind::NotFound))
            .context("pin custom storage parent");
        assert_eq!(setup_refusal(&missing), Some("index_setup_path_missing"));
        for (message, code) in [
            (
                "service sources and planned storage must be disjoint",
                "index_setup_paths_overlap",
            ),
            (
                "native setup source overlaps private storage",
                "index_setup_paths_overlap",
            ),
            (
                "index storage overlaps service control",
                "index_setup_paths_overlap",
            ),
            (
                "custom index storage is occupied without matching native ownership",
                "index_setup_storage_occupied",
            ),
            (
                "native setup destination redirected",
                "index_setup_path_redirected",
            ),
            (
                "service source must be a directory",
                "index_setup_path_not_a_folder",
            ),
            (
                "native source alias namespace is occupied or unavailable",
                "index_setup_alias_unavailable",
            ),
        ] {
            assert_eq!(
                setup_refusal(&anyhow::anyhow!(message)),
                Some(code),
                "{message}"
            );
        }
        assert_eq!(
            setup_refusal(&anyhow::anyhow!("native setup catalog changed")),
            None
        );
        let wrapped = refused(anyhow::anyhow!("native setup destination redirected"));
        assert_eq!(
            wrapped.downcast_ref::<IndexSetupRefused>(),
            Some(&IndexSetupRefused("index_setup_path_redirected"))
        );
        assert!(format!("{wrapped:#}").contains("destination redirected"));
    }
}
