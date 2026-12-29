// SPDX-License-Identifier: Apache-2.0
//! What a look at the folders under review adds to the replies about them: the
//! files that indexing would probably leave out, and whether the folders are
//! within the size limits. A look starts after the registry accepted the
//! request and holds no registry lock. It can fail or end early without any
//! effect on the draft.
use airk_core::{
    catalog_management::{CatalogEntity, CatalogItem, CatalogOperation, CatalogRequest},
    catalog_setup::IndexSetupRequest,
    index_catalog::CatalogRevision,
    index_omissions::LikelyOmissions,
    service::{ControlMethod, ControlResponse},
    service_configuration::ProjectConfiguration,
    source_policy::SourcePolicy,
};
use airk_kernel::{
    remembered_folders::{self, RememberedFolders},
    setup_preview::{likely_omissions, size_check, size_check_with},
};
use airk_store::service::registry::ServiceRegistry;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::Semaphore;

/// The longest that a draft waits for its counts.
const WAIT: Duration = Duration::from_secs(3);
/// The entry-loop budget of all folders together, counted from the start of the
/// first. Resolving a folder and reading its identity are not cut short by it;
/// `WAIT` bounds the reply in every case.
const WALK: Duration = Duration::from_millis(2500);
/// Directory entries per source folder.
const ENTRIES: usize = 100_000;
/// A walk can outlast its reply on a file system that does not answer. It keeps
/// its place until it ends, so that such walks cannot pile up.
static WALKS: Semaphore = Semaphore::const_new(2);

/// The time of one measurement. It ends with what it has by then.
const MEASURE: Duration = Duration::from_secs(25);
/// The longest that its reply waits, also if the file system does not answer.
const MEASURE_WAIT: Duration = Duration::from_secs(27);
/// Measurements have places of their own, so that a long one never keeps a
/// draft from its counts.
static MEASUREMENTS: Semaphore = Semaphore::const_new(2);

/// Ends the walk when nobody waits for it any longer.
struct Waiting(Arc<AtomicBool>);

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Add the counts to the draft of a new folder. Every other response passes
/// unchanged, also the draft of an index that moves with its sources.
pub(super) async fn attach(mut response: ControlResponse) -> ControlResponse {
    if let ControlResponse::CatalogIndexSetupDraft {
        draft,
        likely_omitted,
        ..
    } = &mut response
        && draft.request.moves.is_none()
    {
        let request = draft.request.clone();
        let walk = move |abandoned: &AtomicBool| {
            likely_omissions(&request, ENTRIES, WALK, &|| {
                abandoned.load(Ordering::Acquire)
            })
        };
        *likely_omitted = Some(
            within(&WALKS, WAIT, walk)
                .await
                .unwrap_or(LikelyOmissions::Unavailable {}),
        );
    }
    response
}

/// Measure the folders of `request` once the registry accepted it. Any other
/// response passes unchanged. The measurement ends when its caller goes away.
pub(super) async fn measure(
    mut response: ControlResponse,
    request: IndexSetupRequest,
) -> ControlResponse {
    if let ControlResponse::CatalogIndexSetupMeasured {
        size_check: answer,
        generated_files,
        ..
    } = &mut response
    {
        let look = move |abandoned: &AtomicBool| {
            size_check(&request, MEASURE, &|| abandoned.load(Ordering::Acquire))
        };
        if let Some(looked) = within(&MEASUREMENTS, MEASURE_WAIT, look).await {
            (*answer, *generated_files) = (looked.size, looked.generated_files);
        }
    }
    response
}

/// The exclusions as they would be after the reviewed change, and the catalog
/// revision of that review.
pub(super) fn reviewed_policy(request: &CatalogRequest) -> Option<(SourcePolicy, CatalogRevision)> {
    let CatalogOperation::ChangeIndexPolicy { configuration, .. } = &request.operation else {
        return None;
    };
    let ProjectConfiguration::ApplySourcePolicy { policy, .. } = &configuration.configuration
    else {
        return None;
    };
    Some((policy.as_ref().clone(), request.expected_catalog_revision))
}

/// Measure the index of `policy` once the registry accepted its review. Any
/// other response passes unchanged. `ask` finds the storage of the index, which
/// holds its limits.
pub(super) async fn measure_policy<F>(
    mut response: ControlResponse,
    policy: Option<(SourcePolicy, CatalogRevision)>,
    control: std::path::PathBuf,
    ask: impl FnOnce(ControlMethod) -> F,
) -> ControlResponse
where
    F: std::future::Future<Output = ControlResponse>,
{
    let (
        ControlResponse::CatalogPolicyMeasured {
            size_check,
            generated_files,
            ..
        },
        Some((policy, revision)),
    ) = (&mut response, policy)
    else {
        return response;
    };
    let found = ask(ControlMethod::CatalogDetail {
        entity: CatalogEntity::Index {
            id: policy.index_id,
        },
        expected_catalog_revision: Some(revision),
    })
    .await;
    if let ControlResponse::CatalogDetail { detail, .. } = found
        && let Some(CatalogItem::Index(index)) = detail.item
    {
        let look = move |abandoned: &AtomicBool| {
            // Without them the folders count as unknown, and nothing is measured.
            let saved = ServiceRegistry::open_saved(&control)
                .and_then(|registry| registry.remembered_folders(index.backing.binding));
            let remembered = match saved {
                Ok(saved) => remembered_folders::known(Some(&policy), &saved),
                Err(_) => RememberedFolders::unknown(),
            };
            size_check_with(&index.backing, &policy, remembered, MEASURE, &|| {
                abandoned.load(Ordering::Acquire)
            })
        };
        if let Some(looked) = within(&MEASUREMENTS, MEASURE_WAIT, look).await {
            (*size_check, *generated_files) = (looked.size, looked.generated_files);
        }
    }
    response
}

/// The walk's answer if it finds a place and comes in time. A walk that does
/// not end keeps its permit.
async fn within<T: Send + 'static>(
    walks: &'static Semaphore,
    wait: Duration,
    walk: impl FnOnce(&AtomicBool) -> T + Send + 'static,
) -> Option<T> {
    let permit = walks.try_acquire().ok()?;
    let waiting = Waiting(Arc::default());
    let abandoned = waiting.0.clone();
    let walk = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        walk(&abandoned)
    });
    tokio::time::timeout(wait, walk).await.ok()?.ok()
}

#[cfg(test)]
mod tests;
