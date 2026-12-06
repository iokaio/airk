// SPDX-License-Identifier: Apache-2.0
//! Transfer admission and file delivery for the direct I1 owner channel.

mod browser;
mod disposition;
mod locator;
mod project;
mod recipe;

pub(super) use browser::{BROWSER_DETAIL, BROWSER_PREVIEW, browser_read};
pub(super) use disposition::project_disposition;
pub(super) use recipe::browser_recipe;

use super::{State, open_reads};
use crate::workbench_records::{Lookup, RecordScope, WriteResult, bind, reads::Scope};
use airk_core::{
    agent_scope::CatalogListing,
    identity::{Incarnation, framed_digest},
    index_catalog::CatalogRevision,
    service::{ControlResponse, MAX_TOOLS_CALL_RESPONSE_BYTES},
    workbench_records::{
        MAX_RECORD_BYTES, RecordBody, RecordClass, RecordDraft, require_unique_json_keys,
        trail_management::{TrailRemovalPlan, TrailRemovalRefusal},
        transfer::{
            Bundle, MAX_BYTES, Refusal,
            owner::{ExportSource, NativeScope, Request},
        },
    },
};
use airk_process::directory::OpenedDirectory;
use airk_store::service::workbench_records::transfer::{ReviewBinding, native_origin};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, VecDeque},
    ffi::OsStr,
    io::{Read, Write},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const REVIEW_LIMIT: usize = 64;
const REVIEW_LIFETIME: Duration = Duration::from_secs(1800);

#[derive(Default)]
pub(super) struct Reviews(Mutex<VecDeque<Review>>);

struct Review {
    id: Incarnation,
    at: Instant,
    binding: ReviewTarget,
}

#[derive(Clone)]
enum ReviewTarget {
    Import(ReviewBinding),
    Trail {
        scope: NativeScope,
        namespace: Incarnation,
        revision: CatalogRevision,
        plan: TrailRemovalPlan,
    },
}

impl Reviews {
    fn issue(&self, binding: ReviewTarget) -> Result<Incarnation> {
        let id = super::new_instance_id()?;
        let mut saved = self
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("transfer review unavailable"))?;
        if saved.len() == REVIEW_LIMIT {
            saved.pop_front();
        }
        saved.push_back(Review {
            id,
            at: Instant::now(),
            binding,
        });
        Ok(id)
    }

    fn get(&self, id: Incarnation) -> Result<ReviewTarget> {
        let saved = self
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("transfer review unavailable"))?;
        let review = saved
            .iter()
            .find(|review| review.id == id && review.at.elapsed() < REVIEW_LIFETIME)
            .ok_or(Refusal::PreviewChanged)?;
        Ok(review.binding.clone())
    }
}

pub(super) async fn respond(state: Arc<State>, request: Request) -> ControlResponse {
    if let Request::ProjectTransfer { scope, request } = request {
        return owner_response(project::respond(&state, scope, *request).await);
    }
    if let Request::ProjectDisposition {
        project,
        request,
        window,
    } = request
    {
        return match project_disposition(&state, project, *request, window).await {
            Ok(result) => ControlResponse::WorkbenchRecords { result },
            Err(code) => ControlResponse::Failure { code: code.into() },
        };
    }
    let listing = if request.native_scope().is_some() {
        match open_reads::listing(&state, true).await {
            Ok(listing) => Some(listing),
            Err(_) if matches!(request, Request::ReopenImport { .. }) => None,
            Err(code) => return ControlResponse::Failure { code: code.into() },
        }
    } else {
        None
    };
    owner_response(run_with_resolution(state, listing, request).await)
}

fn owner_response(outcome: Result<Value>) -> ControlResponse {
    match outcome {
        Ok(result) => ControlResponse::WorkbenchRecords { result },
        Err(error) => ControlResponse::Failure {
            code: if let Some(refusal) = error.downcast_ref::<TrailRemovalRefusal>() {
                refusal.code().into()
            } else {
                error.downcast_ref::<Refusal>().map_or_else(
                    || {
                        if let Some(refusal) =
                            error.downcast_ref::<airk_core::workbench_records::FormatRefusal>()
                        {
                            refusal.code().into()
                        } else if matches!(
                            error.to_string().as_str(),
                            "identity_conflict" | "record_removed"
                        ) {
                            error.to_string()
                        } else {
                            "workbench_records_request_failed".into()
                        }
                    },
                    ToString::to_string,
                )
            },
        },
    }
}

async fn run_with_resolution(
    state: Arc<State>,
    listing: Option<CatalogListing>,
    request: Request,
) -> Result<Value> {
    let mapping = match &request {
        Request::ReopenImport {
            key,
            mapping: Some(mapping),
        } => Some((*key, mapping.clone())),
        _ => None,
    };
    let owner = state.clone();
    let catalog = if mapping.is_some() {
        None
    } else {
        listing.clone()
    };
    let mut result =
        tokio::task::spawn_blocking(move || run(&owner, catalog.as_ref(), request)).await??;
    if let (Some((key, mapping)), Some(listing)) = (mapping, listing.as_ref()) {
        let mut resolved = result.clone();
        if locator::resolve(&state, listing, mapping, &mut resolved)
            .await
            .is_ok()
        {
            result = resolved;
        }
        let repo = bind(&state.control_root)?;
        match repo.reopen_import(key)? {
            Lookup::Missing => return Ok(json!({"status":"missing"})),
            Lookup::Expired => return Ok(json!({"status":"expired"})),
            Lookup::Found(_) => {}
        }
        airk_core::index_catalog::encoded_size(&result, MAX_TOOLS_CALL_RESPONSE_BYTES - 256)
            .map_err(|_| Refusal::BundleLimit)?;
    }
    Ok(result)
}

fn run(state: &State, listing: Option<&CatalogListing>, request: Request) -> Result<Value> {
    let repo = bind(&state.control_root)?;
    let destination = framed_digest(
        b"airk.workbench.transfer-review/1",
        &[state.instance.as_bytes()],
    );
    let gate = state.catalog_gate.as_ref();
    let ticket = listing
        .map(|listing| {
            gate.context("Workbench catalog unavailable")?.begin_issue(
                listing.namespace,
                listing.revision.context("Workbench catalog unavailable")?,
            )
        })
        .transpose()?;
    let live = || {
        if let Some(ticket) = ticket {
            gate.context("Workbench catalog unavailable")?
                .check_issue(ticket)?;
        }
        Ok::<_, anyhow::Error>(())
    };
    let result = match request {
        Request::PreviewImport { input, classes } => {
            let bundle = read_bundle(&input)?;
            ensure!(!bundle.is_v3(), Refusal::DestinationProjectRequired);
            preview_bundle(state, &repo, &bundle, classes, destination)?
        }
        Request::ApplyImport { input, review } => {
            let bundle = read_bundle(&input)?;
            ensure!(!bundle.is_v3(), Refusal::DestinationProjectRequired);
            apply_bundle(state, &repo, &bundle, review, destination)?
        }
        Request::Export {
            source,
            mut classes,
            output,
        } => {
            classes.sort_by_key(|class| class.code());
            let export = match source {
                ExportSource::Archive { origin_scope } => {
                    repo.export_archive(origin_scope, classes)?
                }
                ExportSource::Native { scope, workspace } => {
                    let listing = listing.context("Workbench catalog unavailable")?;
                    let scope = project::whole_index(listing, scope, &workspace)?;
                    repo.export_scoped(&scope, classes, None)?
                }
            };
            let bytes = export.bundle.encode()?;
            let (parent, leaf) = bundle_path(&output)?;
            let result = export_receipt(&export);
            require_response_bound(&result)?;
            publish_bundle(&parent, leaf, &bytes, |stage| {
                let publish = || {
                    repo.check_export_delivery(&export)?;
                    parent.publish_file(stage, leaf, false)
                };
                if let Some(ticket) = ticket {
                    gate.context("Workbench catalog unavailable")?
                        .with_issue(ticket, publish)??;
                } else {
                    publish()?;
                }
                Ok(())
            })?;
            return Ok(result);
        }
        Request::ReopenImport { key, mapping } => match repo.reopen_import(key)? {
            Lookup::Found(item) => {
                ensure!(
                    mapping.is_none() || !item.item.is_multi_index(),
                    Refusal::DestinationProjectRequired
                );
                json!({"status":"found","result":item})
            }
            Lookup::Expired => json!({"status":"expired"}),
            Lookup::Missing => json!({"status":"missing"}),
        },
        Request::RemoveImport { key } => {
            let removed = repo.remove_import(key)?;
            json!({"status":if removed {"removed"} else {"missing"}})
        }
        Request::Recipe { scope, request } => {
            let (scope, definition, _) =
                admit_scope(listing.context("Workbench catalog unavailable")?, scope)?;
            let operation = || recipe::run(&repo, &scope, definition.id, request);
            let result = gate.context("Workbench catalog unavailable")?.with_issue(
                ticket.context("Workbench catalog issue unavailable")?,
                operation,
            )??;
            require_response_bound(&result)?;
            return Ok(result);
        }
        Request::SaveReport { scope, id, input } => {
            let (scope, definition, _) =
                admit_scope(listing.context("Workbench catalog unavailable")?, scope)?;
            let bytes = read_bounded(&input, MAX_RECORD_BYTES)?;
            require_unique_json_keys(&bytes)?;
            let body = serde_json::from_slice::<RecordBody>(&bytes)?;
            ensure!(
                body.class() == RecordClass::ChangeReport,
                "expected change report"
            );
            let saved = gate.context("Workbench catalog unavailable")?.with_issue(
                ticket.context("Workbench catalog issue unavailable")?,
                || {
                    repo.save_record(
                        &scope,
                        RecordDraft {
                            id,
                            index_id: definition.id,
                            body,
                        },
                    )
                },
            )??;
            match saved {
                WriteResult::RecordingOff => json!({"status":"recording_off"}),
                WriteResult::Accepted(receipt) => json!({"status":"saved","id":receipt.id,
                    "saved_at_ms":receipt.saved_at_ms,"retention":receipt.retention}),
            }
        }
        Request::TrailSessions { scope, query } => {
            let listing = listing.context("Workbench catalog unavailable")?;
            let (_, definition, roots) = admit_scope(listing, scope)?;
            let scope = Scope {
                instance: state.instance,
                identity: destination,
                index: definition.id,
                roots: roots.into_iter().map(|(id, _)| id).collect(),
                current: None,
                list_project: None,
                trail_members: Default::default(),
                exact_mcp_session: false,
            };
            serde_json::to_value(state.workbench_reads.catalog_trail_sessions(
                &state.control_root,
                &scope,
                query,
                gate.context("Workbench catalog unavailable")?,
                ticket.context("Workbench catalog issue unavailable")?,
                &|| Ok(()),
            )?)?
        }
        Request::PreviewTrailRemoval {
            mut scope,
            session_id,
        } => {
            let listing = listing.context("Workbench catalog unavailable")?;
            scope.roots.sort_unstable();
            let (admitted, definition, _) = admit_scope(listing, scope.clone())
                .map_err(|_| TrailRemovalRefusal::OutsideScope)?;
            let plan = repo.preview_trail_removal(&admitted, session_id)?;
            let review = state.record_transfer_reviews.issue(ReviewTarget::Trail {
                scope,
                namespace: listing.namespace,
                revision: listing.revision.context("Workbench catalog unavailable")?,
                plan: plan.clone(),
            })?;
            json!({"status":"previewed","class":"activity","index_id":definition.id,"review":review,"plan":plan})
        }
        Request::ApplyTrailRemoval {
            mut scope,
            session_id,
            review,
        } => {
            let listing = listing.context("Workbench catalog unavailable")?;
            scope.roots.sort_unstable();
            let reviewed = state
                .record_transfer_reviews
                .get(review)
                .map_err(|_| TrailRemovalRefusal::PreviewChanged)?;
            let ReviewTarget::Trail {
                scope: selected,
                namespace,
                revision,
                plan,
            } = reviewed
            else {
                return Err(TrailRemovalRefusal::PreviewChanged.into());
            };
            ensure!(
                scope == selected
                    && session_id == plan.session_id
                    && listing.namespace == namespace
                    && listing.revision == Some(revision),
                TrailRemovalRefusal::PreviewChanged,
            );
            let (admitted, definition, _) =
                admit_scope(listing, scope).map_err(|_| TrailRemovalRefusal::OutsideScope)?;
            let gate = gate.ok_or(TrailRemovalRefusal::OutsideScope)?;
            let ticket = ticket.ok_or(TrailRemovalRefusal::OutsideScope)?;
            let removed = repo.apply_trail_removal(&admitted, &plan, |remove| {
                gate.with_issue(ticket, remove)
                    .map_err(|_| TrailRemovalRefusal::PreviewChanged)?
            })?;
            return Ok(
                json!({"status":"applied","class":"activity","index_id":definition.id,
                "review":review,"session_id":plan.session_id,"removed":removed}),
            );
        }
        Request::ProjectDisposition { .. } | Request::ProjectTransfer { .. } => {
            anyhow::bail!("project disposition requires live admission")
        }
        Request::ReopenReport { scope, id } => {
            let (scope, _, _) =
                admit_scope(listing.context("Workbench catalog unavailable")?, scope)?;
            match repo.reopen_report(&scope, id)? {
                Lookup::Found(report) => json!({"status":"found","result":report}),
                Lookup::Expired => json!({"status":"expired"}),
                Lookup::Missing => json!({"status":"missing"}),
            }
        }
    };
    live()?;
    require_response_bound(&result)?;
    Ok(result)
}

fn export_receipt(export: &airk_store::service::workbench_records::transfer::Export) -> Value {
    json!({"status":"exported","manifest":export.bundle.manifest(),
        "manifest_sha256":export.bundle.digest(),"capture":export.capture,"capture_counts":export.capture_counts,
        "omissions":export.omissions,"omitted_count":export.omissions.len() + export.bundle.omissions().len(),
        "outside_scope_count":export.outside_scope_count() + export.bundle.omissions().len(),
        "unbundled_references":export.unbundled_references})
}

fn preview_bundle(
    state: &State,
    repo: &crate::workbench_records::RecordRepository,
    bundle: &Bundle,
    mut classes: Vec<RecordClass>,
    destination: airk_core::identity::Sha256Digest,
) -> Result<Value> {
    classes.sort_by_key(|class| class.code());
    let binding = ReviewBinding::new(bundle, classes, destination)?;
    let plan = repo.preview_import(bundle, &binding, destination)?;
    let review = state
        .record_transfer_reviews
        .issue(ReviewTarget::Import(binding.clone()))?;
    Ok(
        json!({"status":"previewed","review":review,"manifest_sha256":binding.manifest_sha256,
        "classes":binding.classes,"plan":plan}),
    )
}

fn apply_bundle(
    state: &State,
    repo: &crate::workbench_records::RecordRepository,
    bundle: &Bundle,
    review: Incarnation,
    destination: airk_core::identity::Sha256Digest,
) -> Result<Value> {
    let ReviewTarget::Import(binding) = state.record_transfer_reviews.get(review)? else {
        return Err(Refusal::PreviewChanged.into());
    };
    let applied = repo.apply_import(bundle, &binding, destination)?;
    Ok(json!({"status":"applied","manifest_sha256":bundle.digest(),"result":applied}))
}

fn require_response_bound(result: &Value) -> Result<()> {
    airk_core::index_catalog::encoded_size(result, MAX_TOOLS_CALL_RESPONSE_BYTES - 256)
        .map_err(|_| Refusal::BundleLimit)?;
    Ok(())
}

fn publish_bundle(
    parent: &OpenedDirectory,
    leaf: &OsStr,
    bytes: &[u8],
    deliver: impl FnOnce(&OsStr) -> Result<()>,
) -> Result<()> {
    airk_ipc::endpoint::require_protected_parent_handle(parent.as_file())?;
    airk_process::directory::validate_child_name(leaf)?;
    let nonce = super::new_instance_id()?;
    let staged = format!(".airk-transfer-{nonce}.tmp");
    let stage = OsStr::new(&staged);
    let mut file = airk_ipc::endpoint::create_private_file_at(parent, stage)?;
    let prepared = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let published = prepared.map_err(Into::into).and_then(|()| deliver(stage));
    if published.is_err() {
        // The staging name is exclusive and under the still-pinned parent.
        // A publication failure cannot overwrite the caller's destination.
        match parent.unlink_file(stage) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    published?;
    parent.sync_all()?;
    Ok(())
}

type ScopeAdmission<'a> = (
    RecordScope,
    &'a airk_core::index_catalog::IndexDefinition,
    Vec<(airk_core::index_catalog::SourceRootId, String)>,
);

fn admit_scope(listing: &CatalogListing, request: NativeScope) -> Result<ScopeAdmission<'_>> {
    let index = listing
        .indexes
        .iter()
        .find(|index| index.id == request.index_id && !index.tombstone)
        .context("Workbench index unavailable")?;
    let explicit: BTreeSet<_> = request.roots.iter().copied().collect();
    ensure!(
        explicit.len() == request.roots.len(),
        "duplicate Workbench source roots"
    );
    let roots: Vec<_> = listing
        .sources
        .iter()
        .filter(|root| root.enabled && root.index_id == index.id)
        .filter(|root| explicit.is_empty() || explicit.contains(&root.id))
        .map(|root| {
            let name = Path::new(&root.canonical_path)
                .file_name()
                .and_then(OsStr::to_str)
                .filter(|name| airk_core::workbench_records::transfer::valid_label(name))
                .map_or_else(|| root.id.to_string(), str::to_owned);
            (root.id, name)
        })
        .collect();
    ensure!(
        explicit.is_empty() || explicit.len() == roots.len(),
        "Workbench source scope unavailable"
    );
    Ok((
        RecordScope::new(index.id, roots.iter().map(|(root, _)| *root)),
        index,
        roots,
    ))
}

fn bundle_path(path: &Path) -> Result<(OpenedDirectory, &OsStr)> {
    ensure!(
        path.is_absolute(),
        "expected an explicitly named absolute transfer path"
    );
    let leaf = path.file_name().context("expected transfer file")?;
    let parent = path.parent().context("expected transfer directory")?;
    Ok((OpenedDirectory::open(parent)?, leaf))
}

fn read_bounded(path: &Path, maximum: usize) -> Result<Vec<u8>> {
    let (parent, leaf) = bundle_path(path)?;
    let file = parent.open_regular_file(leaf)?;
    ensure!(
        file.metadata()?.len() <= maximum as u64,
        Refusal::BundleLimit
    );
    let mut bytes = Vec::new();
    file.take(maximum as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= maximum, Refusal::BundleLimit);
    Ok(bytes)
}

fn read_bundle(path: &Path) -> Result<Bundle> {
    Ok(Bundle::decode(&read_bounded(path, MAX_BYTES)?)?)
}

#[cfg(test)]
mod tests;
