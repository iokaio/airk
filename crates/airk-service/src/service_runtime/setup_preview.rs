// SPDX-License-Identifier: Apache-2.0
//! The files that indexing would probably leave out of a folder under review,
//! added to the draft after the registry made it. The walk opens no document and
//! holds no registry lock. It can fail or end early without any effect on the
//! draft.
use airk_core::{index_omissions::LikelyOmissions, service::ControlResponse};
use airk_kernel::setup_preview::{WalkLimits, likely_omissions};
use std::{
    path::PathBuf,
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
        let roots = draft
            .request
            .sources
            .iter()
            .map(|source| PathBuf::from(&source.canonical_path))
            .collect::<Vec<_>>();
        let data = PathBuf::from(&draft.request.registration.data_root);
        let walk = move |abandoned: &AtomicBool| {
            let limits = WalkLimits {
                entries: ENTRIES,
                duration: WALK,
            };
            likely_omissions(&roots, &data, limits, &|| abandoned.load(Ordering::Acquire))
        };
        *likely_omitted = Some(within(&WALKS, WAIT, walk).await);
    }
    response
}

/// The walk's answer if it comes in time. A walk that does not end keeps its
/// permit.
async fn within(
    walks: &'static Semaphore,
    wait: Duration,
    walk: impl FnOnce(&AtomicBool) -> LikelyOmissions + Send + 'static,
) -> LikelyOmissions {
    let Ok(permit) = walks.try_acquire() else {
        return LikelyOmissions::Unavailable {};
    };
    let waiting = Waiting(Arc::default());
    let abandoned = waiting.0.clone();
    let walk = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        walk(&abandoned)
    });
    match tokio::time::timeout(wait, walk).await {
        Ok(Ok(likely)) => likely,
        _ => LikelyOmissions::Unavailable {},
    }
}

#[cfg(test)]
mod tests;
