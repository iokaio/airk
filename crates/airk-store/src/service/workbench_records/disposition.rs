// SPDX-License-Identifier: Apache-2.0
//! Project-admitted disposition citations. Other records keep their single-index scope.
use super::*;
use airk_core::workbench_records::SnapshotStatus;

/// The service checks the current project, source predicate and publication on
/// the existing live scope. The callback runs inside the record transaction.
pub type CheckProjectCitation<'a> =
    dyn Fn(&SourceLocator) -> std::result::Result<(), CitationUnavailable> + 'a;

pub use airk_core::workbench_records::CitationRefusal as CitationUnavailable;

#[derive(Clone, Copy)]
pub enum DispositionScope<'a> {
    Index(&'a RecordScope),
    Project {
        owner: &'a RecordScope,
        check: &'a CheckProjectCitation<'a>,
    },
}

impl<'a> From<&'a RecordScope> for DispositionScope<'a> {
    fn from(scope: &'a RecordScope) -> Self {
        Self::Index(scope)
    }
}

impl DispositionScope<'_> {
    pub(super) fn owner(&self) -> &RecordScope {
        match self {
            Self::Index(scope) | Self::Project { owner: scope, .. } => scope,
        }
    }

    pub(super) fn evidence(&self, item: &RecordDraft) -> Result<RecordScope> {
        let RecordBody::SelectedEvidence { source, .. } = &item.body else {
            bail!("expected selected evidence")
        };
        ensure!(
            item.index_id == source.index_id,
            "evidence record and locator index mismatch"
        );
        match self {
            Self::Index(scope) => {
                scope.record(item)?;
                Ok((*scope).clone())
            }
            Self::Project { check, .. } => {
                snapshot_status(check(source))?;
                Ok(RecordScope::new(source.index_id, [source.source_root_id]))
            }
        }
    }

    pub(super) fn note(&self, db: &Connection, id: WorkbenchId) -> Result<Option<WorkRecord>> {
        match self {
            Self::Index(scope) => rows::record(db, scope.index, id),
            Self::Project { owner, .. } => rows::project_disposition(db, owner.index, id),
        }
    }

    pub(super) fn save_note(
        &self,
        db: &Connection,
        note: RecordDraft,
        policy: ClassPolicy,
        now: u64,
    ) -> Result<WorkRecord> {
        match self {
            Self::Index(scope) => save_one(db, scope, note, policy, now),
            Self::Project { owner, .. } => {
                ensure!(note.index_id == owner.index, "foreign disposition owner");
                let row = WorkRecord::stamp_project_disposition(note, now, policy.retention)?;
                rows::insert_record(db, &row)?;
                Ok(row)
            }
        }
    }
}

fn snapshot_status(
    checked: std::result::Result<(), CitationUnavailable>,
) -> std::result::Result<SnapshotStatus, CitationUnavailable> {
    checked
        .map(|()| SnapshotStatus::Current)
        .or_else(|reason| reason.snapshot_status().ok_or(reason))
}

/// Unavailable citations expose only the note's opaque reference and a reason.
#[derive(Debug, PartialEq, Eq)]
pub enum ProjectCitation {
    Available(Box<WorkRecord>, SnapshotStatus),
    Unavailable {
        id: WorkbenchId,
        reason: CitationUnavailable,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReopenedProjectDisposition {
    /// References are projected through citations below, after admission.
    pub note: WorkRecord,
    pub citations: Vec<ProjectCitation>,
}

impl<A: RepositoryAdmission> RecordRepository<A> {
    pub fn reopen_project_disposition(
        &self,
        owner: &RecordScope,
        id: WorkbenchId,
        check: &CheckProjectCitation<'_>,
    ) -> Result<Lookup<ReopenedProjectDisposition>> {
        let Some((mut db, _pin)) = self.connect(false)? else {
            return Ok(Lookup::Missing);
        };
        let tx = db.transaction()?;
        let now = (self.clock)()?;
        let mut note = match lookup(rows::project_disposition(&tx, owner.index, id)?, now) {
            Lookup::Found(row) => row,
            Lookup::Expired => return Ok(Lookup::Expired),
            Lookup::Missing => return Ok(Lookup::Missing),
        };
        let RecordBody::ReviewNote {
            references,
            disposition: Some(_),
            ..
        } = &mut note.body
        else {
            bail!("expected a disposition")
        };
        let mut citations = Vec::with_capacity(references.len());
        for reference in std::mem::take(references) {
            let locator = reference
                .locator
                .context("missing project disposition locator")?;
            let evidence = match snapshot_status(check(&locator)) {
                Err(reason) => ProjectCitation::Unavailable {
                    id: reference.id,
                    reason,
                },
                Ok(status) => match lookup(rows::record(&tx, locator.index_id, reference.id)?, now)
                {
                    Lookup::Found(row) => {
                        ensure!(
                            matches!(&row.body,RecordBody::SelectedEvidence { source, .. } if source == &locator),
                            "disposition locator mismatch"
                        );
                        ProjectCitation::Available(Box::new(row), status)
                    }
                    Lookup::Expired => ProjectCitation::Unavailable {
                        id: reference.id,
                        reason: CitationUnavailable::Expired,
                    },
                    Lookup::Missing => ProjectCitation::Unavailable {
                        id: reference.id,
                        reason: CitationUnavailable::Missing,
                    },
                },
            };
            citations.push(evidence);
        }
        tx.commit()?;
        Ok(Lookup::Found(ReopenedProjectDisposition {
            note,
            citations,
        }))
    }
}
