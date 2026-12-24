// SPDX-License-Identifier: Apache-2.0
//! The counts of agent calls (Decision 191): kept in memory, saved in batches
//! and read for the signed-in owner.
//!
//! `evidence_read::agent::answer` counts every call after its reply is ready.
//! Counting takes a short lock on memory, opens no file and cannot fail, so no
//! state of the disk or the clock changes an answer or delays it.
use super::{State, open_reads, unix_ms};
use airk_core::{
    agent_scope::CatalogListing,
    agent_tools,
    agent_usage::{
        AgentUsage, MAX_FOLDER_ENTRIES, PERIODS, RETAINED_DAYS, UsageLoss, UsageOf, UsagePeriod,
        UsageRow, UtcDay,
    },
    catalog_management::CatalogOperation,
    catalog_source_change::IndexRetirementReason,
    index_catalog::{IndexId, RemovedIndexData},
    service::{ControlMethod, ControlResponse},
    usage::ClientFamily,
};
use airk_host::service_logs::Log;
use airk_store::service::agent_usage::{
    AgentUsageFile, Batch, CallKey, Calls, Period, Stored, UsageFault,
};
use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// A crash loses the calls since the last save, which are at most these.
pub(super) const SAVE_EVERY: Duration = Duration::from_secs(10);
/// The most counts that wait in memory for a save that keeps failing. A call
/// that finds no room is given up, and its day says so.
const MAX_WAITING: usize = 20_000;

/// The code of a read that found the file busy or could not open it.
pub(super) const UNAVAILABLE: &str = "usage_counts_unavailable";

/// Today, by the clock of this computer.
pub(super) fn today() -> UtcDay {
    UtcDay::from_unix_ms(unix_ms())
}

/// One answered call.
pub(super) struct Answered {
    pub(super) client: ClientFamily,
    pub(super) tool: String,
    /// The folders that the call used. None are known when it was refused
    /// before one was chosen.
    pub(super) folders: BTreeSet<IndexId>,
    pub(super) failed: bool,
}

/// The counts of one service.
pub(super) struct Usage {
    /// Held by one save or read at a time, and never by a call.
    file: Mutex<AgentUsageFile>,
    log: Log,
    waiting: Mutex<Waiting>,
}

#[derive(Default)]
struct Waiting {
    batch: Batch,
    /// Keys reserved by the writer until its batch commits or is put back.
    in_flight: usize,
    /// The last save failed. Its batch waits here.
    failing: bool,
    /// Another version of AIRK owns the file, so nothing is counted.
    other_version: bool,
    /// The day on which the stored counts were last compared with the catalog.
    reviewed_on: Option<UtcDay>,
}

impl Usage {
    /// `state_folder` is the private state folder of the service.
    pub(super) fn new(state_folder: PathBuf, log: Log) -> Self {
        Self {
            file: Mutex::new(AgentUsageFile::new(state_folder)),
            log,
            waiting: Mutex::default(),
        }
    }

    pub(super) fn count(&self, day: UtcDay, call: Answered) {
        let Answered {
            client,
            tool,
            folders,
            failed,
        } = call;
        let agent = match client {
            // AIRK's own surfaces read through other routes. A program that
            // takes one of their names here is one that nobody knows.
            ClientFamily::NativeScheduler | ClientFamily::Explorer | ClientFamily::Workbench => {
                ClientFamily::Unknown
            }
            client => client,
        };
        let mut waiting = self.waiting();
        if waiting.other_version {
            return;
        }
        if waiting.in_flight + waiting.batch.counted.len() + folders.len() >= MAX_WAITING {
            waiting.batch.lost.insert(day);
            return;
        }
        let one = Calls {
            calls: 1,
            failed: u64::from(failed),
        };
        // The call itself once, and once in each folder.
        for folder in folders.into_iter().map(Some).chain([None]) {
            let key = CallKey {
                day,
                agent,
                tool: tool.clone(),
                folder,
            };
            waiting.batch.counted.entry(key).or_default().add(one);
        }
    }

    /// The stored index of these folders is gone, and their counts go with it.
    /// Until the next save they stay out of every reply.
    pub(super) fn forget(&self, folders: impl IntoIterator<Item = IndexId>) {
        self.waiting().batch.purged.extend(folders);
    }

    /// Remove a purged folder before returning from the committed change.
    pub(super) fn end_folder(&self, folder: IndexId) {
        self.forget([folder]);
        self.save(today());
    }

    /// Save what waits. After a failure it waits for the next save.
    pub(super) fn save(&self, today: UtcDay) {
        self.save_to(&self.file(), today, false);
    }

    fn save_to(&self, file: &AgentUsageFile, today: UtcDay, even_empty: bool) {
        self.save_batch(today, even_empty, |batch| file.save(today, batch));
    }

    fn save_batch(
        &self,
        today: UtcDay,
        even_empty: bool,
        write: impl FnOnce(&Batch) -> Result<(), UsageFault>,
    ) {
        let batch = {
            let mut waiting = self.waiting();
            // While something is wrong, every save looks whether it still is.
            let well = !waiting.failing && !waiting.other_version;
            if well && waiting.batch.is_empty() && !even_empty {
                return;
            }
            waiting.in_flight = waiting.batch.counted.len();
            std::mem::take(&mut waiting.batch)
        };
        let outcome = write(&batch);
        let mut waiting = self.waiting();
        waiting.in_flight = 0;
        let was_well = !waiting.failing && !waiting.other_version;
        waiting.failing = matches!(outcome, Err(UsageFault::Failed(_)));
        waiting.other_version = matches!(outcome, Err(UsageFault::OtherVersion));
        // The log has one line for the whole time that saving does not work.
        let tell = |code, detail| {
            if was_well {
                let operation = "agent_usage_save";
                self.log.try_record_service_error(operation, code, detail);
            }
        };
        match outcome {
            Ok(()) => {}
            Err(UsageFault::OtherVersion) => {
                waiting.batch = Batch::default();
                tell("usage_counts_of_another_version", String::new());
            }
            Err(UsageFault::Failed(error)) => {
                let kept = today.first_of(RETAINED_DAYS)..=today.next();
                let next = &mut waiting.batch;
                next.counted.retain(|key, _| kept.contains(&key.day));
                next.lost.extend(batch.lost);
                next.lost.retain(|day| kept.contains(day));
                for (key, calls) in batch.counted {
                    if !kept.contains(&key.day) {
                        continue;
                    }
                    let room = next.counted.len() < MAX_WAITING;
                    let day = key.day;
                    match next.counted.entry(key) {
                        Entry::Occupied(mut row) => row.get_mut().add(calls),
                        Entry::Vacant(row) if room => {
                            row.insert(calls);
                        }
                        Entry::Vacant(_) => {
                            next.lost.insert(day);
                        }
                    }
                }
                waiting.batch.purged.extend(batch.purged);
                tell("usage_counts_not_saved", format!("{error:#}"));
            }
        }
    }

    /// The counts of this moment, saved or not.
    fn look(&self, today: UtcDay) -> Result<Stored, UsageFault> {
        let file = self.file();
        // The first look of a day also ends the counts that became too old.
        let new_day = self.waiting().reviewed_on != Some(today);
        self.save_to(&file, today, new_day);
        let mut stored = match file.read(today) {
            Err(UsageFault::OtherVersion) => Stored {
                incomplete: Some(UsageLoss::OtherVersion),
                ..Stored::empty(today)
            },
            read => read?,
        };
        let waiting = self.waiting();
        stored.include(&waiting.batch.counted, today);
        let kept = |folder: &Option<IndexId>| {
            folder.is_none_or(|folder| !waiting.batch.purged.contains(&folder))
        };
        for period in &mut stored.periods {
            period.retain(|(_, _, folder), _| kept(folder));
        }
        if waiting.failing {
            stored.incomplete = Some(UsageLoss::NotSaved);
        }
        Ok(stored)
    }

    fn file(&self) -> MutexGuard<'_, AgentUsageFile> {
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The folder whose stored index this method purges.
pub(super) fn purged(method: &ControlMethod) -> Option<IndexId> {
    match method {
        ControlMethod::CatalogApply { request, .. } => match request.operation {
            CatalogOperation::PurgeIndex { id, .. }
            | CatalogOperation::RetireIndex {
                id,
                reason: IndexRetirementReason::ConfirmedMissingSource { .. },
                ..
            } => Some(id),
            _ => None,
        },
        _ => None,
    }
}

/// A committed CatalogApply retires the counts before the reply can be sent.
pub(super) async fn management_reply<Fut: Future<Output = ControlResponse>>(
    usage: &Arc<Usage>,
    method: ControlMethod,
    dispatch: impl FnOnce(ControlMethod) -> Fut,
) -> ControlResponse {
    let folder = purged(&method);
    let response = dispatch(method).await;
    if let (Some(folder), ControlResponse::CatalogApplied { .. }) = (folder, &response) {
        let usage = usage.clone();
        let _ = tokio::task::spawn_blocking(move || usage.end_folder(folder)).await;
    }
    response
}

pub(super) fn retirement_hook(usage: Arc<Usage>) -> impl Fn(IndexId) + Send + Sync {
    move |folder| usage.end_folder(folder)
}

/// The save of the service's clock. The first one of a day also ends the counts
/// of folders whose stored index went without a purge that was seen here.
pub(super) async fn tick(state: Arc<State>) {
    let today = today();
    if state.usage.waiting().reviewed_on == Some(today) {
        let usage = state.usage.clone();
        let _ = tokio::task::spawn_blocking(move || usage.save(today)).await;
    } else {
        let _ = read(&state).await;
    }
}

/// The page's read. The catalog is read after the counts, so it knows every
/// folder that they name.
pub(super) async fn read(state: &State) -> Result<AgentUsage, &'static str> {
    let today = today();
    let usage = state.usage.clone();
    let stored = tokio::task::spawn_blocking(move || usage.look(today))
        .await
        .map_err(|_| UNAVAILABLE)?
        .map_err(|_| UNAVAILABLE)?;
    let listing = open_reads::listing(state, false).await?;
    let (reply, gone) = reply(stored, &stored_folders(&listing), today);
    state.usage.forget(gone);
    state.usage.waiting().reviewed_on = Some(today);
    Ok(reply)
}

/// The folders with a stored index, and whether each was removed.
fn stored_folders(listing: &CatalogListing) -> BTreeMap<IndexId, bool> {
    listing
        .indexes
        .iter()
        .filter(|index| !index.tombstone || index.index_data == Some(RemovedIndexData::Retained))
        .map(|index| (index.id, index.tombstone))
        .collect()
}

/// The reply, and the folders of `stored` that have no stored index any more.
fn reply(
    stored: Stored,
    folders: &BTreeMap<IndexId, bool>,
    today: UtcDay,
) -> (AgentUsage, BTreeSet<IndexId>) {
    let gone = stored
        .periods
        .iter()
        .flat_map(|period| period.keys())
        .filter_map(|(_, _, folder)| *folder)
        .filter(|folder| !folders.contains_key(folder))
        .collect();
    let periods = PERIODS
        .into_iter()
        .zip(stored.periods)
        .map(|(days, period)| period_reply(days, period, folders))
        .collect();
    let reply = AgentUsage {
        first_day: stored.first_day,
        last_day: today,
        incomplete: stored.incomplete,
        tools: agent_tools::names().map(str::to_owned).collect(),
        periods,
    };
    (reply, gone)
}

fn period_reply(days: u32, mut period: Period, folders: &BTreeMap<IndexId, bool>) -> UsagePeriod {
    period.retain(|(_, _, folder), _| folder.is_none_or(|folder| folders.contains_key(&folder)));
    let mut busiest = BTreeMap::<(ClientFamily, IndexId), u64>::new();
    for ((agent, _, folder), calls) in &period {
        if let Some(folder) = folder {
            *busiest.entry((*agent, *folder)).or_default() += calls.calls;
        }
    }
    let left_out = busiest.len().saturating_sub(MAX_FOLDER_ENTRIES);
    if left_out > 0 {
        let mut order: Vec<_> = busiest.into_iter().collect();
        order.sort_by_key(|(entry, calls)| (*calls, *entry));
        let least: BTreeSet<_> = order
            .iter()
            .take(left_out)
            .map(|(entry, _)| *entry)
            .collect();
        period.retain(|(agent, _, folder), _| {
            folder.is_none_or(|folder| !least.contains(&(*agent, folder)))
        });
    }
    UsagePeriod {
        days,
        rows: period
            .into_iter()
            .map(|((agent, tool, folder), calls)| UsageRow {
                agent,
                tool,
                of: folder.map_or(UsageOf::Agent {}, |index_id| UsageOf::Folder {
                    index_id,
                    removed: folders.get(&index_id).copied().unwrap_or(false),
                }),
                calls: calls.calls,
                failed: calls.failed,
            })
            .collect(),
        folders_left_out: left_out as u64,
    }
}

#[cfg(test)]
mod tests;
