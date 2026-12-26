// SPDX-License-Identifier: Apache-2.0
//! `--refresh` of `search` and `map`: index the changes in every folder of the base, wait,
//! and then read (read contract section 7).
//!
//! It runs the jobs of `airk index refresh --wait`. The complete request and
//! every folder are checked before the first job is submitted. The read names
//! the finished jobs, and the service looks up their proofs. When a job fails,
//! nothing is read: the reply has the job, and names the earlier index apart,
//! as it was before the first job was submitted.
use super::super::manage::{
    self, Catalog, Native,
    index::{self, Queued, Unfinished},
};
use crate::contract::{
    ExitClass,
    reads::{ReadBase, read_base},
    reply::{CliError, CliFailure, NativeData},
};
use airk_core::{
    evidence_read::FolderRefresh,
    location_tree::{LocationTreeReply, LocationTreeRequest},
    service::{ControlMethod, ControlResponse, JobOutcome},
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// What a refresh needs besides the service.
pub(super) struct Refresh<'a> {
    /// The read that follows, `search` or `map`.
    pub command: &'static str,
    /// The folder or group of `--in`.
    pub base: Option<&'a ReadBase>,
    /// The first row of the base's folder tree. It resolves the base as the
    /// read will, and names the publications before the refresh.
    pub tree: &'a dyn Fn() -> Result<LocationTreeRequest, CliFailure>,
    /// When to stop waiting. The jobs go on.
    pub until: Option<Instant>,
}

/// The finished refresh of every folder, for the read that follows.
pub(super) struct Refreshed {
    pub folders: Vec<FolderRefresh>,
    /// The jobs, for a read that is refused after them.
    jobs: Value,
}

impl Refresh<'_> {
    pub fn run(
        &self,
        native: &dyn Native,
        pause: &mut dyn FnMut(Duration),
    ) -> Result<Refreshed, CliFailure> {
        let (resolved, seen);
        let base = match self.base {
            Some(base) => {
                seen = None;
                base
            }
            None => {
                let tree = self.look(native)?;
                resolved = working_base(self.command, &tree)?;
                seen = Some(tree);
                &resolved
            }
        };
        let folders = Catalog::read(native)?.whole_folders(native, base)?;
        // After the first submit, another folder's job may already have
        // published. A tree that cannot be read is left out.
        let earlier = seen.or_else(|| self.look(native).ok());
        let mut jobs = match index::refresh_jobs(native, &folders, Some(self.until), pause) {
            Ok(jobs) => jobs,
            Err(unfinished) => return Err(stopped(self.command, earlier.as_ref(), unfinished)),
        };
        // C1 / Fable B1: When a folder's refresh resumed a failed exclusion that
        // succeeded without a publication, queue one ordinary Index for each
        // such folder with a fresh key within the original deadline and use its
        // publication. An indexing job without a publication stays an error.
        let follow_up_indices: Vec<usize> = jobs
            .iter()
            .enumerate()
            .filter_map(|(at, queued)| {
                let is_exclusion = queued.job.work
                    == Some(airk_core::service_progress::JobWork::ApplyingExclusion)
                    || (queued.job.work.is_none()
                        && queued.job.kind == airk_core::service::JobKind::Configure);
                let no_revision = matches!(
                    queued.job.outcome,
                    Some(JobOutcome::Succeeded { revision: None })
                );
                (is_exclusion && no_revision).then_some(at)
            })
            .collect();
        if !follow_up_indices.is_empty() {
            let follow_up_folders: Vec<_> = follow_up_indices
                .iter()
                .map(|&at| folders[at].clone())
                .collect();
            match index::refresh_jobs(native, &follow_up_folders, Some(self.until), pause) {
                Ok(replacements) => {
                    for (&at, replacement) in follow_up_indices.iter().zip(replacements) {
                        jobs[at].job = replacement.job;
                        jobs[at].nonce = replacement.nonce;
                    }
                }
                Err(unfinished) => {
                    for (&at, partial) in follow_up_indices.iter().zip(unfinished.jobs) {
                        jobs[at].job = partial.job;
                        jobs[at].nonce = partial.nonce;
                    }
                    return Err(stopped(
                        self.command,
                        earlier.as_ref(),
                        Unfinished {
                            failure: unfinished.failure,
                            jobs,
                        },
                    ));
                }
            }
        }
        finished(&jobs)
    }

    fn look(&self, native: &dyn Native) -> Result<LocationTreeReply, CliFailure> {
        let request = Box::new((self.tree)()?);
        match native.ask(ControlMethod::LocationTree { request })? {
            ControlResponse::LocationTree { reply } => Ok(*reply),
            other => Err(manage::refusal(&other)),
        }
    }
}

/// A refresh that did not finish. Once a job exists, the reply keeps every job,
/// and the status that the index had before the refresh is a separate member.
/// It is no result of the read.
fn stopped(
    command: &str,
    earlier: Option<&LocationTreeReply>,
    unfinished: Unfinished<'_>,
) -> CliFailure {
    let Unfinished { mut failure, jobs } = unfinished;
    if jobs.is_empty() {
        return failure;
    }
    let mut data = match rows(&jobs) {
        Ok(jobs) => json!({"refresh": jobs}),
        Err(fault) => return fault,
    };
    if let Some(tree) = earlier
        && !tree.status.members.is_empty()
        && let Ok(status) = serde_json::to_value(&tree.status)
    {
        data["earlier"] = status;
    }
    let done = if command == "map" {
        "mapped"
    } else {
        "searched"
    };
    failure.error.message.push_str(&format!(
        " Nothing was {done}. To {command} the index as it is, run the command without --refresh.",
    ));
    keep(failure, data)
}

impl Refreshed {
    /// Say what was already done when the read itself is refused.
    pub fn refused(&self, mut failure: CliFailure) -> CliFailure {
        (failure.error.message).push_str(" The folders were refreshed before this read.");
        if failure.data.is_some() {
            return failure;
        }
        keep(failure, json!({"refresh": self.jobs}))
    }
}

fn keep(failure: CliFailure, data: Value) -> CliFailure {
    match NativeData::document(data) {
        Ok(data) => failure.with_data(data),
        Err(fault) => fault,
    }
}

/// The one folder or group that a read from this working directory uses. A
/// saved default of several has no name that a refresh could take.
fn working_base(command: &str, tree: &LocationTreeReply) -> Result<ReadBase, CliFailure> {
    let scope = &tree.status.scope;
    if scope.starts_with("folder:") || scope.starts_with("group:") {
        return read_base(scope);
    }
    Err(CliFailure::usage(
        "refresh_refused",
        "The default scope of this directory combines several folders or groups. --refresh covers one folder or one group, so name it with --in.",
    )
    .with_hint(&format!(
        "airk {command} <{}> --in <folder-or-group> --refresh",
        if command == "map" { "target" } else { "query" }
    )))
}

fn rows(jobs: &[Queued<'_>]) -> Result<Value, CliFailure> {
    Ok(json!({"folders": index::rows(jobs)?}))
}

/// Each job's own identity, attempt and publication, in the order the
/// service requires.
fn finished(jobs: &[Queued<'_>]) -> Result<Refreshed, CliFailure> {
    let mut folders = Vec::with_capacity(jobs.len());
    for Queued { folder, job, .. } in jobs {
        let Some(JobOutcome::Succeeded {
            revision: Some(publication),
        }) = &job.outcome
        else {
            return Err(CliFailure::new(
                ExitClass::Internal,
                CliError::new(
                    "invalid_native_reply",
                    false,
                    &format!(
                        "The refresh of {:?} reported success without its publication.",
                        folder.name
                    ),
                ),
            ));
        };
        folders.push(FolderRefresh {
            index_id: folder.id,
            job_id: job.id,
            attempt: job.attempts,
            publication: *publication,
        });
    }
    folders.sort_unstable_by_key(|folder| folder.index_id);
    Ok(Refreshed {
        folders,
        jobs: rows(jobs)?,
    })
}
