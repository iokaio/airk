// SPDX-License-Identifier: Apache-2.0
//! Decision 88: the per-turn hook that records files changed in the turn's
//! write folder. The baseline is taken before vendor input and settled after
//! the process tree drains. Rows say what changed during the turn and are
//! witnessed by the host with no client, so they attribute nothing to the
//! agent. The ingest owner decides what changed.
use super::*;
use airk_core::workbench_records::{
    CoverageLimit, WorkspaceChange, WorkspaceCounts, WorkspaceCoverage, WorkspaceObserved,
    WorkspaceWindow, workspace_change_observation_id, workspace_coverage_observation_id,
};
use airk_kernel::change_witness::{Baseline, Settlement, WitnessFolder, WitnessLimits};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::SystemTime,
};

/// Where the write folder sits in the recording index.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WriteRoot {
    pub source_root_id: SourceRootId,
    /// Canonical source root directory that contains the write folder.
    pub source_root: PathBuf,
    /// Write folder relative to that root; empty for the root itself.
    pub write_folder: PathBuf,
}

/// Holds whatever resource charge admitted the background hasher until it ends.
pub type HasherAdmission = Box<dyn Send + 'static>;

/// Admission for the background hasher under the service resource preset.
pub type HasherAdmitted = Arc<dyn Fn() -> bool + Send + Sync>;

pub(super) enum Slot {
    /// The baseline walk is running. Closing now records a missing
    /// settlement, and the finished walk installs nothing.
    Baselining {
        root: SourceRootId,
        write_folder: String,
        started_ms: u64,
    },
    Active {
        root: SourceRootId,
        write_folder: String,
        baseline: Arc<Mutex<Baseline>>,
        stop: Stop,
        hasher: Option<JoinHandle<()>>,
        started_ms: u64,
    },
    Unavailable {
        root: SourceRootId,
        write_folder: String,
        started_ms: u64,
    },
    Settled,
}

/// Reserved before the baseline walk; consumed when the walk finishes.
pub(super) struct BaselineBegun {
    root: SourceRootId,
    folder: WitnessFolder,
    write_folder: String,
    started: SystemTime,
    started_ms: u64,
}

/// Stops the background hasher when its slot is settled or discarded.
pub(super) struct Stop(Arc<AtomicBool>);

impl Stop {
    fn now(&self) {
        self.0.store(true, Ordering::Release);
    }
}

impl Drop for Stop {
    fn drop(&mut self) {
        self.now();
    }
}

fn now_ms(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
        .min(airk_core::workbench_records::MAX_JSON_INTEGER)
}

fn coverage(
    root: Option<(SourceRootId, String)>,
    limits: impl IntoIterator<Item = CoverageLimit>,
    window: Option<WorkspaceWindow>,
    counts: WorkspaceCounts,
) -> Observation {
    let mut limits = limits.into_iter().collect::<Vec<_>>();
    limits.sort_unstable();
    limits.dedup();
    let (source_root_id, write_folder) = root.unzip();
    Observation::WorkspaceCoverage(Box::new(WorkspaceCoverage {
        source_root_id,
        write_folder,
        observed: WorkspaceObserved::WriteFolderOnly,
        complete: limits.is_empty(),
        limits,
        window,
        counts,
    }))
}

impl Registry {
    fn workspace_draft(
        turn: &LiveTurn,
        id: WorkbenchId,
        at_ms: u64,
        event: Observation,
    ) -> TrailDraft {
        draft(
            turn,
            Witness {
                kind: WitnessKind::WorkbenchHost,
                client: None,
                observation_id: Some(id),
            },
            Status::Observed,
            at_ms,
            None,
            Vec::new(),
            event,
            id,
        )
    }

    fn append_workspace(
        &self,
        handle: TurnHandle,
        events: Vec<(WorkbenchId, Observation)>,
        at_ms: u64,
    ) -> Result<()> {
        let mut turns = self.turns()?;
        let turn = live_turn(&mut turns, handle)?;
        for (id, event) in events {
            let draft = Self::workspace_draft(turn, id, at_ms, event);
            append(&self.repo, turn, |_| draft)?;
        }
        Ok(())
    }

    /// Take the baseline for an admitted edit turn. `policy` is the recording
    /// index's permanent source policy, or None when it could not be read;
    /// the trail then records that no baseline was taken, because the
    /// witness never observes without the indexer's exclusions. The hasher
    /// starts only with an `admission` from the service resource owner, and
    /// it hashes only while `admitted` says the preset allows background work.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn workspace_baseline(
        &self,
        handle: TurnHandle,
        process: Incarnation,
        policy: Option<Option<airk_core::source_policy::SourcePolicy>>,
        data_dir: Option<PathBuf>,
        admission: Option<HasherAdmission>,
        admitted: HasherAdmitted,
        limits: WitnessLimits,
    ) -> Result<bool> {
        let Some(begun) = self.begin_workspace_baseline(handle, process, data_dir)? else {
            return Ok(false);
        };
        let taken = policy.map(|policy| {
            Baseline::take(
                WitnessFolder {
                    policy,
                    ..begun.folder.clone()
                },
                limits,
                begun.started,
            )
        });
        self.finish_workspace_baseline(handle, begun, taken, admission, admitted)
    }

    /// Reserve the turn's witness slot before the walk. Returns None when no
    /// walk is needed (recording off, or the write folder is outside the
    /// project, which records its coverage here).
    pub(super) fn begin_workspace_baseline(
        &self,
        handle: TurnHandle,
        process: Incarnation,
        data_dir: Option<PathBuf>,
    ) -> Result<Option<BaselineBegun>> {
        let (outside, write_root) = {
            let mut turns = self.turns()?;
            let turn = live_turn(&mut turns, handle)?;
            ensure!(
                turn.binding.process_owner == process,
                "recording process differs"
            );
            if !turn.recording_on_at_admission {
                return Ok(None);
            }
            (
                turn.binding.write_folder_outside_project,
                turn.binding.write_root.clone(),
            )
        };
        let started = SystemTime::now();
        let started_ms = now_ms(started);
        let session = handle.session();
        let write_root = match (outside, write_root) {
            (false, Some(write_root)) => Some(write_root),
            (false, None) => bail!("write folder root unresolved"),
            (true, _) => None,
        };
        let folder = write_root.as_ref().map(|write_root| WitnessFolder {
            source_root: write_root.source_root.clone(),
            write_folder: write_root.write_folder.clone(),
            data_dir,
            policy: None,
        });
        let write_folder = folder
            .as_ref()
            .map(WitnessFolder::write_folder_text)
            .transpose()?;
        {
            let mut slots = self
                .workspace
                .lock()
                .map_err(|_| anyhow::anyhow!("workspace witness"))?;
            ensure!(
                !slots.contains_key(&session),
                "workspace baseline already taken"
            );
            slots.insert(
                session,
                match (&write_root, &write_folder) {
                    (Some(root), Some(folder)) => Slot::Baselining {
                        root: root.source_root_id,
                        write_folder: folder.clone(),
                        started_ms,
                    },
                    _ => Slot::Settled,
                },
            );
        }
        let (Some(write_root), Some(folder), Some(write_folder)) =
            (write_root, folder, write_folder)
        else {
            let id = workspace_coverage_observation_id(session)?;
            self.append_workspace(
                handle,
                vec![(
                    id,
                    coverage(
                        None,
                        [CoverageLimit::WriteFolderOutsideProject],
                        None,
                        WorkspaceCounts::default(),
                    ),
                )],
                started_ms,
            )?;
            return Ok(None);
        };
        Ok(Some(BaselineBegun {
            root: write_root.source_root_id,
            folder,
            write_folder,
            started,
            started_ms,
        }))
    }

    /// Install the finished baseline, but only while its slot is still
    /// `Baselining`. A registration closed or settled during the walk keeps
    /// its recorded outcome, and no hasher starts.
    pub(super) fn finish_workspace_baseline(
        &self,
        handle: TurnHandle,
        begun: BaselineBegun,
        taken: Option<Result<Baseline>>,
        admission: Option<HasherAdmission>,
        admitted: HasherAdmitted,
    ) -> Result<bool> {
        let BaselineBegun {
            root,
            write_folder,
            started_ms,
            ..
        } = begun;
        let mut slots = self
            .workspace
            .lock()
            .map_err(|_| anyhow::anyhow!("workspace witness"))?;
        let Some(slot) = slots.get_mut(&handle.session()) else {
            return Ok(false);
        };
        if !matches!(slot, Slot::Baselining { .. }) {
            return Ok(false);
        }
        let Some(Ok(baseline)) = taken else {
            *slot = Slot::Unavailable {
                root,
                write_folder,
                started_ms,
            };
            return Ok(false);
        };
        let baseline = Arc::new(Mutex::new(baseline));
        let stop = Arc::new(AtomicBool::new(false));
        let hasher = admission.map(|admission| {
            let baseline = baseline.clone();
            let stop = stop.clone();
            std::thread::spawn(move || {
                let _admission = admission;
                airk_process::background_thread::lower_current_thread();
                let _ = Baseline::hash_in_background(&baseline, &stop, &*admitted);
            })
        });
        *slot = Slot::Active {
            root,
            write_folder,
            baseline,
            stop: Stop(stop),
            hasher,
            started_ms,
        };
        Ok(true)
    }

    fn take_slot(&self, session: WorkbenchId) -> Result<Option<Slot>> {
        let mut slots = self
            .workspace
            .lock()
            .map_err(|_| anyhow::anyhow!("workspace witness"))?;
        Ok(match slots.get_mut(&session) {
            Some(slot) if !matches!(slot, Slot::Settled) => {
                Some(std::mem::replace(slot, Slot::Settled))
            }
            _ => None,
        })
    }

    /// Settle after the process tree drained (`confirmed`) or after drain
    /// could not be confirmed. Records one row per change and the coverage.
    pub(crate) fn workspace_settle(&self, handle: TurnHandle, confirmed: bool) -> Result<()> {
        let Some(slot) = self.take_slot(handle.session())? else {
            return Ok(());
        };
        let settled_at = SystemTime::now();
        let mut extra = Vec::new();
        if !confirmed {
            extra.push(CoverageLimit::DrainUnconfirmed);
        }
        let (root, write_folder, started_ms, settlement) = match slot {
            Slot::Active {
                root,
                write_folder,
                baseline,
                stop,
                hasher,
                started_ms,
            } => {
                stop.now();
                if let Some(hasher) = hasher {
                    let _ = hasher.join();
                }
                let settled = baseline
                    .lock()
                    .map_err(|_| anyhow::anyhow!("workspace baseline"))?
                    .settle();
                match settled {
                    Ok(settlement) => (root, write_folder, started_ms, Some(settlement)),
                    Err(_) => {
                        extra.push(CoverageLimit::SettlementMissing);
                        (root, write_folder, started_ms, None)
                    }
                }
            }
            Slot::Unavailable {
                root,
                write_folder,
                started_ms,
            }
            | Slot::Baselining {
                root,
                write_folder,
                started_ms,
            } => {
                extra.push(CoverageLimit::BaselineUnavailable);
                (root, write_folder, started_ms, None)
            }
            Slot::Settled => return Ok(()),
        };
        let settled_ms = now_ms(settled_at).max(started_ms);
        let events = workspace_events(
            handle.session(),
            root,
            write_folder,
            WorkspaceWindow {
                baseline_started_ms: started_ms,
                settled_ms: Some(settled_ms),
            },
            settlement.as_ref(),
            extra,
        )?;
        self.append_workspace(handle, events, settled_ms)
    }

    /// The registration is closing without a settlement: stop the hasher and
    /// record that the change list is missing.
    pub(super) fn workspace_abandon(&self, handle: TurnHandle) -> Result<()> {
        let Some(slot) = self.take_slot(handle.session())? else {
            return Ok(());
        };
        let (root, write_folder, started_ms) = match slot {
            Slot::Active {
                root,
                write_folder,
                stop,
                hasher,
                started_ms,
                ..
            } => {
                stop.now();
                if let Some(hasher) = hasher {
                    let _ = hasher.join();
                }
                (root, write_folder, started_ms)
            }
            // Closing during the baseline walk: the finished walk will find
            // its slot settled and install no hasher.
            Slot::Unavailable {
                root,
                write_folder,
                started_ms,
            }
            | Slot::Baselining {
                root,
                write_folder,
                started_ms,
            } => (root, write_folder, started_ms),
            Slot::Settled => return Ok(()),
        };
        let events = workspace_events(
            handle.session(),
            root,
            write_folder,
            WorkspaceWindow {
                baseline_started_ms: started_ms,
                settled_ms: None,
            },
            None,
            vec![CoverageLimit::SettlementMissing],
        )?;
        self.append_workspace(handle, events, now_ms(SystemTime::now()).max(started_ms))
    }
}

/// Change rows in path order, then the single coverage row.
fn workspace_events(
    session: WorkbenchId,
    root: SourceRootId,
    write_folder: String,
    window: WorkspaceWindow,
    settlement: Option<&Settlement>,
    extra: Vec<CoverageLimit>,
) -> Result<Vec<(WorkbenchId, Observation)>> {
    let mut events = Vec::new();
    let mut counts = WorkspaceCounts::default();
    let mut limits = extra;
    if let Some(settlement) = settlement {
        for change in &settlement.changes {
            events.push((
                workspace_change_observation_id(session, root, &change.path, change.change)?,
                Observation::WorkspaceChange(Box::new(WorkspaceChange {
                    source_root_id: root,
                    path: change.path.clone(),
                    change: change.change,
                    sensitive: change.sensitive,
                    before_sha256: change.before_sha256,
                    before_unavailable: change.before_unavailable,
                    after_sha256: change.after_sha256,
                    lines: change.lines,
                })),
            ));
        }
        counts = WorkspaceCounts {
            added: settlement.added,
            modified: settlement.modified,
            removed: settlement.removed,
            listed: u32::try_from(settlement.changes.len()).unwrap_or(u32::MAX),
            unlisted: settlement.unlisted,
            compared: settlement.compared,
            ignored: settlement.ignored,
            unreadable: settlement.unreadable,
            links_not_followed: settlement.links_not_followed,
        };
        limits.extend(settlement.limits.iter().copied());
    }
    events.push((
        workspace_coverage_observation_id(session)?,
        coverage(Some((root, write_folder)), limits, Some(window), counts),
    ));
    Ok(events)
}

#[cfg(test)]
mod tests;
