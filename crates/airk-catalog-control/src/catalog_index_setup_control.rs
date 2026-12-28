// SPDX-License-Identifier: Apache-2.0
//! Explicit native setup on the existing accepted metadata actor. The saved
//! operation survives waiter cancellation; source files are never modified.
use crate::{
    catalog_index_setup::{IndexSetupReviewRejected, NativeSetupReview},
    catalog_source_change_control::{SelectorKindDiffers, resolved_place, resolved_selector},
};
use airk_core::{
    catalog_setup::{
        IndexSetupDraft, IndexSetupReceipt, IndexSetupRequest, MAX_SETUP_EXCLUSIONS,
        MovedGeneratedFiles, SetupCompletion, SetupExclusion, SetupExclusionSelection,
        SetupGeneratedFiles, SetupGeneratedFilesSelection, SetupKept, SetupMove,
        SetupPolicyAdmission, SetupSource, SetupStage, canonical_setup_exclusions,
        kept_places_can_move, setup_exclusions_fit, setup_policy, setup_source_ids,
    },
    catalog_source_change::source_job_id,
    generated_files::{GeneratedFilesRefused, MAX_KEPT},
    identity::Sha256Digest,
    index_catalog::{CatalogRevision, SourceRootId, relative_path},
    service::{ControlMethod, ControlResponse, RequestKey},
    service_configuration::{ConfigurationWork, ProjectConfiguration},
};
use airk_store::service::{
    collection::{Collection, settings_digest},
    registry::{
        ServiceRegistry, SourceBoundary,
        catalog::{
            IndexNameConflict,
            setup::{IndexSetupConflict, IndexSetupReservationRejected},
        },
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
    if error.is::<SourceBoundary>() {
        return Some("index_setup_paths_overlap");
    }
    Some(match error.downcast_ref::<IndexSetupConflict>()? {
        IndexSetupConflict::StaleRevision => "catalog_revision_changed",
        IndexSetupConflict::ExistingIndex | IndexSetupConflict::ExistingRegistration => {
            "index_setup_already_registered"
        }
        IndexSetupConflict::OccupiedStorage => "index_setup_storage_occupied",
        IndexSetupConflict::RetainedStorage => "index_setup_storage_retained",
        IndexSetupConflict::MoveBusy => "index_move_busy",
    })
}

/// Pure: the refusal code of a setup draft error, when the user can act on it.
pub fn setup_refusal(error: &anyhow::Error) -> Option<&'static str> {
    if let Some(code) = apply_refusal(error) {
        return Some(code);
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

/// The source with this alias, or the primary one.
fn selected_source<'a>(
    sources: &'a [SetupSource],
    alias: Option<&String>,
) -> Result<&'a SetupSource> {
    sources
        .iter()
        .find(|source| alias.map_or(source.owner, |alias| source.aliases.contains(alias)))
        .context("setup names an unknown source")
}

/// The exclusions of a review in the spelling of their sources. Every error
/// here is one that the user can fix.
fn reviewed_exclusions(
    selected: &[SetupExclusionSelection],
    sources: &[SetupSource],
) -> Result<Vec<SetupExclusion>> {
    if selected.len() > MAX_SETUP_EXCLUSIONS {
        return Err(anyhow::anyhow!("too many setup exclusions")
            .context(IndexSetupRefused(TOO_MANY_EXCLUSIONS)));
    }
    selected
        .iter()
        .map(|exclusion| {
            let source = selected_source(sources, exclusion.root.as_ref())?;
            // A wildcard would be a literal name here. That is never what the
            // user means, so it is refused instead of matching nothing.
            ensure!(
                !exclusion.path.contains(['*', '?'])
                    && !exclusion.path.chars().any(char::is_control),
                "setup exclusion is not a literal path"
            );
            relative_path(&exclusion.path, false)?;
            Ok(SetupExclusion {
                source: source.canonical_path.clone(),
                kind: exclusion.kind,
                path: resolved_selector(
                    Path::new(&source.canonical_path),
                    exclusion.kind,
                    &exclusion.path,
                )?,
                size: None,
            })
        })
        .collect::<Result<Vec<_>>>()
        .map(canonical_setup_exclusions)
        .map_err(|error| {
            let code = if error.is::<SelectorKindDiffers>() {
                "index_setup_exclusion_kind"
            } else {
                "index_setup_exclusion_invalid"
            };
            error.context(IndexSetupRefused(code))
        })
}
const TOO_MANY_EXCLUSIONS: &str = "index_setup_too_many_exclusions";

/// The choice about generated files with its places in the spelling of their
/// sources. `None` if it changes nothing.
fn reviewed_generated_files(
    selected: &SetupGeneratedFilesSelection,
    sources: &[SetupSource],
) -> Result<Option<SetupGeneratedFiles>> {
    ensure!(
        selected.kept.len() <= MAX_KEPT,
        GeneratedFilesRefused::TooManyPlaces
    );
    let kept = selected
        .kept
        .iter()
        .map(|kept| {
            let source = selected_source(sources, kept.root.as_ref())?;
            Ok(SetupKept {
                source: source.canonical_path.clone(),
                place: resolved_place(Path::new(&source.canonical_path), &kept.place)?,
            })
        })
        .collect::<Result<_>>()
        .map_err(|error: anyhow::Error| error.context(GeneratedFilesRefused::InvalidPlace))?;
    Ok(SetupGeneratedFiles::chosen(selected.on, kept))
}

fn require_exclusions_fit(
    request: &IndexSetupRequest,
    moved: Option<&[SourceRootId]>,
    generated_files: Option<&MovedGeneratedFiles>,
) -> Result<()> {
    let Err(error) = setup_exclusions_fit(request, moved, generated_files) else {
        if request.generated_files.is_some()
            && let Some(policy) = setup_policy(request, &setup_source_ids(request)?, None)?
            && let Some(choices) = &policy.generated_files
        {
            kept_places_can_move(request, choices)
                .map_err(|error| error.context(GeneratedFilesRefused::TooManyPlaces))?;
        }
        return Ok(());
    };
    // Without the places it says whose fault it is.
    let mut without = request.clone();
    let chosen = without.generated_files.take();
    let brought = generated_files.and_then(|moved| moved.choices.as_ref());
    let keeps = chosen.is_some_and(|chosen| !chosen.kept.is_empty())
        || brought.is_some_and(|choices| !choices.kept.is_empty());
    Err(
        if keeps && setup_exclusions_fit(&without, moved, None).is_ok() {
            error.context(GeneratedFilesRefused::TooManyPlaces)
        } else {
            error.context(IndexSetupRefused(TOO_MANY_EXCLUSIONS))
        },
    )
}

/// The job that applies the first source policy, bound to the storage that this
/// setup has just prepared.
fn policy_work(receipt: &IndexSetupReceipt) -> Result<Option<ConfigurationWork>> {
    if receipt.policy()?.is_none() {
        return Ok(None);
    }
    let registration = &receipt.request.registration;
    let selected = Collection::existing(
        Path::new(&registration.data_root),
        &registration.root,
        &registration.collection,
    )?
    .select()?;
    let incarnation = selected
        .store
        .service_incarnation()?
        .context("prepared collection has no incarnation")?;
    let settings = settings_digest(&selected.store, &registration.root)?;
    receipt
        .policy_configuration(incarnation, settings)?
        .map(|request| {
            Ok(ConfigurationWork {
                engine: airk_host::runtime_pair::engine_identity()?,
                request,
            })
        })
        .transpose()
}

/// What the completed setup records about that job.
fn policy_admission(
    request: &IndexSetupRequest,
    work: &ConfigurationWork,
) -> Result<SetupPolicyAdmission> {
    let ProjectConfiguration::ApplySourcePolicy { policy, .. } = &work.request.configuration else {
        anyhow::bail!("a setup policy needs a policy job");
    };
    Ok(SetupPolicyAdmission {
        job: source_job_id(request.registration.binding, request.caller, &request.key)?,
        policy_digest: policy.identity()?,
    })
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
    let policy = policy_work(&prepared)?;
    let completion = SetupCompletion {
        legacy_adoption: None,
        exclusions: policy
            .as_ref()
            .map(|work| policy_admission(request, work))
            .transpose()?,
        prepared_digest: prepared
            .preparation
            .as_ref()
            .context("native preparation missing")?
            .digest,
        expected_catalog_revision: state.revision,
        expected_source_revision: prepared.source_revision,
    };
    Ok(ControlResponse::CatalogIndexSetupApplied {
        receipt: registry.complete_index_setup(
            caller,
            &request.key,
            request_digest,
            &completion,
            policy.as_ref(),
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

fn require_revision(
    registry: &ServiceRegistry,
    key: &RequestKey,
    expected: CatalogRevision,
) -> Result<()> {
    let state = registry
        .catalog_state()?
        .context("Indexing catalog is unavailable")?;
    ensure!(
        state.namespace == key.namespace,
        "setup review catalog changed"
    );
    ensure!(
        state.revision == expected,
        airk_core::catalog_management::CatalogRevisionChanged
    );
    Ok(())
}

fn draft(
    registry: &ServiceRegistry,
    control: &Path,
    request: IndexSetupRequest,
) -> Result<ControlResponse> {
    let review = crate::catalog_index_setup::review_in_registry(control, &request, registry)
        .map_err(refused)?;
    Ok(ControlResponse::CatalogIndexSetupDraft {
        likely_omitted: None,
        untracked_folders: Vec::new(),
        request_digest: request.identity()?,
        draft: IndexSetupDraft::new(request, review.storage_action(), review.review_digest()?)?,
    })
}

fn execute_inner(
    registry: &mut ServiceRegistry,
    control: &Path,
    method: &ControlMethod,
) -> Result<Option<ControlResponse>> {
    let caller = match method {
        ControlMethod::CatalogIndexSetupDraft { .. }
        | ControlMethod::CatalogIndexMoveDraft { .. }
        | ControlMethod::CatalogIndexSetupMeasure { .. }
        | ControlMethod::CatalogIndexSetupReceipt { .. } => crate::local_ipc::caller_identity()?,
        _ => return Ok(None),
    };
    Ok(Some(match method {
        ControlMethod::CatalogIndexSetupDraft { selection } => {
            // The count comes first: a long list can also exceed the byte
            // budget of the whole selection.
            if selection.exclusions.len() > MAX_SETUP_EXCLUSIONS {
                reviewed_exclusions(&selection.exclusions, &[])?;
            }
            if let Err(error) = selection.validate() {
                let mut without = selection.clone();
                without.generated_files = None;
                return Err(if without.validate().is_ok() {
                    error.context(GeneratedFilesRefused::TooManyPlaces)
                } else {
                    error
                });
            }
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
            let exclusions = reviewed_exclusions(&selection.exclusions, &sources)?;
            let generated_files = selection
                .generated_files
                .as_ref()
                .map(|chosen| reviewed_generated_files(chosen, &sources))
                .transpose()?
                .flatten();
            let request = IndexSetupRequest {
                caller,
                key: selection.key.clone(),
                expected_catalog_revision: selection.expected_catalog_revision,
                name: selection.name.clone(),
                registration,
                sources,
                setup_watch: selection.setup_watch,
                exclusions,
                moves: None,
                generated_files,
            };
            require_exclusions_fit(&request, None, None)?;
            require_revision(
                registry,
                &selection.key,
                selection.expected_catalog_revision,
            )?;
            draft(registry, control, request)?
        }
        ControlMethod::CatalogIndexMoveDraft { selection } => {
            selection.validate()?;
            require_revision(
                registry,
                &selection.key,
                selection.expected_catalog_revision,
            )?;
            let index = registry
                .movable_index(selection.index_id)
                .map_err(refused)?;
            let registration = airk_host::service_registration::prepare(
                Path::new(&index.registration.root),
                Path::new(&selection.data_root),
                &index.registration.collection,
            )
            .map_err(refused)?;
            if registration == index.registration {
                return Err(anyhow::anyhow!("the index is already stored there")
                    .context(IndexSetupRefused("index_move_same_storage")));
            }
            let request = IndexSetupRequest {
                caller,
                key: selection.key.clone(),
                expected_catalog_revision: selection.expected_catalog_revision,
                name: index.name,
                registration,
                sources: index.sources,
                setup_watch: index.watch,
                exclusions: index.exclusions,
                moves: Some(SetupMove {
                    index_id: selection.index_id,
                    from: index.registration.binding,
                    definition_revision: index.definition_revision,
                    source_revision: index.source_revision,
                }),
                generated_files: None,
            };
            let generated_files = index.generated_files.as_ref();
            require_exclusions_fit(&request, Some(&index.source_ids), generated_files)?;
            draft(registry, control, request)?
        }
        // This decides only whether the folders may be measured. The service
        // measures them afterwards, without the registry.
        ControlMethod::CatalogIndexSetupMeasure { draft } => {
            draft.validate()?;
            let request = &draft.request;
            ensure!(request.caller == caller, "foreign setup caller");
            ensure!(
                request.moves.is_none(),
                "an index that moves keeps its folders"
            );
            let review = crate::catalog_index_setup::review_in_registry(control, request, registry)
                .map_err(refused)?;
            ensure!(
                review.review_digest()? == draft.review_digest,
                "setup filesystem review changed; review again before measuring"
            );
            ControlResponse::CatalogIndexSetupMeasured {
                request_digest: request.identity()?,
                size_check: airk_core::size_exclusions::SizeCheck::Unavailable {},
                generated_files: None,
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
