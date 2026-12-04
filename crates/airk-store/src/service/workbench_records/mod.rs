// SPDX-License-Identifier: Apache-2.0
//! Native Workbench persistence. The service supplies installation and scope admission.

mod case_decision;
mod database;
mod disposition;
mod publication;
mod read;
mod recipe;
mod report;
mod rows;
mod trail_management;
pub mod transfer;

pub use case_decision::CaseDecision;
pub use database::UnsupportedStoreVersion;
pub use disposition::{
    CheckProjectCitation, CitationUnavailable, DispositionScope, ProjectCitation,
    ReopenedProjectDisposition,
};
pub use publication::DispositionPublication;
pub use read::{ReadSnapshot, TRAIL_SCAN_LIMIT};
pub use recipe::RecipeRemoval;
pub use report::{LinkStatus, ReopenedChangeReport, ReportLink, ReportWitness};

use crate::store_fs::SetupDirectory;
use airk_core::{
    index_catalog::{IndexId, SourceRootId},
    workbench_records::{
        Capture, RecordBody, RecordClass, RecordDraft, RecordReference, Retention, RetentionMode,
        SourceLocator, TrailDraft, TrailEvent, WorkRecord, WorkbenchId,
    },
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, TransactionBehavior};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs::File,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug)]
pub struct RecordScope {
    index: IndexId,
    roots: BTreeSet<SourceRootId>,
}

impl RecordScope {
    /// The service caller has already admitted this index and its selected roots.
    pub fn new(index: IndexId, roots: impl IntoIterator<Item = SourceRootId>) -> Self {
        Self {
            index,
            roots: roots.into_iter().collect(),
        }
    }

    fn locator(&self, location: &SourceLocator) -> Result<()> {
        ensure!(
            location.index_id == self.index && self.roots.contains(&location.source_root_id),
            "Workbench source locator outside admitted scope"
        );
        Ok(())
    }

    fn record(&self, draft: &RecordDraft) -> Result<()> {
        self.record_body(draft.index_id, &draft.body)
    }

    fn record_body(&self, index_id: IndexId, body: &RecordBody) -> Result<()> {
        ensure!(index_id == self.index, "foreign Workbench record scope");
        if let RecordBody::SelectedEvidence { source, .. } = body {
            self.locator(source)?;
        }
        body.references()
            .into_iter()
            .filter_map(|reference| reference.locator.as_ref())
            .try_for_each(|locator| self.locator(locator))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassPolicy {
    pub enabled: bool,
    pub retention: RetentionMode,
    pub capture: Option<Capture>,
}

impl ClassPolicy {
    pub fn default_for(class: RecordClass) -> Self {
        Self {
            enabled: true,
            retention: RetentionMode::Days90,
            capture: class.default_capture(),
        }
    }
}

/// One owner-settings snapshot for new record capture and retention.
#[derive(Clone, Copy)]
pub struct RecordSettings {
    pub conversation_capture: Capture,
    pub activity_capture: Capture,
    pub conversation_retention: RetentionMode,
    pub brief_retention: RetentionMode,
    pub decision_retention: RetentionMode,
    pub selected_evidence_retention: RetentionMode,
    pub change_report_retention: RetentionMode,
    pub review_note_retention: RetentionMode,
    pub saved_query_capture: Capture,
    pub saved_query_retention: RetentionMode,
    pub reusable_read_plan_capture: Capture,
    pub reusable_read_plan_retention: RetentionMode,
    pub activity_retention: RetentionMode,
}

impl RecordSettings {
    fn apply(self, class: RecordClass, policy: ClassPolicy) -> ClassPolicy {
        let retention = match class {
            RecordClass::Conversation => self.conversation_retention,
            RecordClass::Brief => self.brief_retention,
            RecordClass::Decision => self.decision_retention,
            RecordClass::SelectedEvidence => self.selected_evidence_retention,
            RecordClass::ChangeReport => self.change_report_retention,
            RecordClass::ReviewNote => self.review_note_retention,
            RecordClass::Activity => self.activity_retention,
            RecordClass::SavedQuery => self.saved_query_retention,
            RecordClass::ReusableReadPlan => self.reusable_read_plan_retention,
        };
        let capture = match class {
            RecordClass::Conversation => Some(self.conversation_capture),
            RecordClass::Activity => Some(self.activity_capture),
            RecordClass::SavedQuery => Some(self.saved_query_capture),
            RecordClass::ReusableReadPlan => Some(self.reusable_read_plan_capture),
            _ => None,
        };
        ClassPolicy {
            retention,
            capture,
            ..policy
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum WriteResult<T> {
    RecordingOff,
    Accepted(T),
}

#[derive(Debug, PartialEq, Eq)]
pub struct TrailReceipt {
    pub id: WorkbenchId,
    pub sequence: u64,
    pub saved_at_ms: u64,
    pub retention: Retention,
    pub capture: Capture,
}

impl From<&TrailEvent> for TrailReceipt {
    fn from(event: &TrailEvent) -> Self {
        Self {
            id: event.id,
            sequence: event.sequence,
            saved_at_ms: event.saved_at_ms,
            retention: event.retention,
            capture: event.capture,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct RecordReceipt {
    pub id: WorkbenchId,
    pub saved_at_ms: u64,
    pub retention: Retention,
    pub capture: Option<Capture>,
}

impl From<&WorkRecord> for RecordReceipt {
    fn from(row: &WorkRecord) -> Self {
        Self {
            id: row.id,
            saved_at_ms: row.saved_at_ms,
            retention: row.retention,
            capture: row.body.capture(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct DispositionReceipt {
    pub record: RecordReceipt,
    pub evidence: Vec<RecordReference>,
    pub evidence_omitted: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Lookup<T> {
    Found(T),
    Expired,
    Missing,
}

trait HasRetention {
    fn retention(&self) -> Retention;
}
impl HasRetention for WorkRecord {
    fn retention(&self) -> Retention {
        self.retention
    }
}
impl HasRetention for TrailEvent {
    fn retention(&self) -> Retention {
        self.retention
    }
}

fn lookup<T: HasRetention>(row: Option<T>, now: u64) -> Lookup<T> {
    match row {
        None => Lookup::Missing,
        Some(row) if row.retention().expired_at(now) => Lookup::Expired,
        Some(row) => Lookup::Found(row),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReopenedEvidence {
    pub reference: RecordReference,
    pub result: Lookup<WorkRecord>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReopenedDisposition {
    pub record: WorkRecord,
    pub evidence: Vec<ReopenedEvidence>,
}

/// Native custody supplied by the service for its already admitted installation.
/// Neither method receives a path or name from a Workbench caller.
pub trait RepositoryAdmission {
    /// Pin the named Workbench child. Readers must preserve absence.
    fn open_directory(&self, name: &OsStr, create: bool) -> Result<Option<File>>;

    /// Apply the service's owner-private regular-file policy before SQLite
    /// opens the fixed database or its owned rollback journal.
    fn require_private_file(&self, path: &Path) -> Result<()>;

    /// The resident service supplies this independently of DB class enablement.
    fn record_settings(&self) -> Option<RecordSettings> {
        None
    }
}

pub struct RecordRepository<A> {
    control_path: PathBuf,
    admission: A,
    clock: fn() -> Result<u64>,
}

fn wall_clock() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

impl<A: RepositoryAdmission> RecordRepository<A> {
    /// Bind to the same existing admitted control directory as the custody adapter.
    pub fn bind(control: &Path, admission: A) -> Result<Self> {
        ensure!(
            control.is_absolute(),
            "Workbench control path must be absolute"
        );
        Ok(Self {
            control_path: control.to_owned(),
            admission,
            clock: wall_clock,
        })
    }

    fn connect(&self, write: bool) -> Result<Option<(Connection, SetupDirectory)>> {
        database::open(&self.control_path, &self.admission, write)
    }

    fn write<T>(&self, apply: impl FnOnce(&Connection, u64) -> Result<T>) -> Result<T> {
        let (mut db, _pin) = self
            .connect(true)?
            .context("Workbench store was not opened")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = apply(&tx, (self.clock)()?)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn set_policy(&self, class: RecordClass, policy: ClassPolicy) -> Result<()> {
        ensure!(
            ClassPolicy::default_for(class).capture.is_some() == policy.capture.is_some(),
            "Workbench capture policy does not apply to this record class"
        );
        self.write(|db, _| rows::set_policy(db, class, policy))
    }

    pub fn append(
        &self,
        scope: &RecordScope,
        input: TrailDraft,
    ) -> Result<WriteResult<TrailReceipt>> {
        self.append_project_event(scope, input, |source| scope.locator(source))
    }

    /// The owner controls session storage. Each located event also needs its
    /// own index, root and publication admitted for this click.
    pub fn append_project_event(
        &self,
        scope: &RecordScope,
        input: TrailDraft,
        check: impl Fn(&SourceLocator) -> Result<()>,
    ) -> Result<WriteResult<TrailReceipt>> {
        self.append_at_capture(scope, |_| input, check)
    }

    /// Prepare a witnessed draft only after the transaction admits its recording level.
    pub fn append_at_capture(
        &self,
        scope: &RecordScope,
        prepare: impl FnOnce(Capture) -> TrailDraft,
        check: impl Fn(&SourceLocator) -> Result<()>,
    ) -> Result<WriteResult<TrailReceipt>> {
        self.append_admitted(
            scope,
            |capture| {
                let input = prepare(capture);
                ensure!(
                    !matches!(
                        input.event,
                        airk_core::workbench_records::Observation::CaseWitness(_)
                    ),
                    "case witnesses require native case admission",
                );
                Ok(input)
            },
            check,
        )
    }

    pub fn append_case(
        &self,
        scope: &RecordScope,
        input: TrailDraft,
    ) -> Result<WriteResult<TrailReceipt>> {
        let airk_core::workbench_records::Observation::CaseWitness(case) = &input.event else {
            bail!("expected a case witness");
        };
        ensure!(
            scope.roots.contains(&case.build.source_root_id),
            "case build is outside the admitted roots"
        );
        self.append_admitted(scope, |_| Ok(input), |source| scope.locator(source))
    }

    fn append_admitted(
        &self,
        scope: &RecordScope,
        prepare: impl FnOnce(Capture) -> Result<TrailDraft>,
        check: impl Fn(&SourceLocator) -> Result<()>,
    ) -> Result<WriteResult<TrailReceipt>> {
        self.write(|db, now| {
            let policy =
                effective_policy(db, RecordClass::Activity, self.admission.record_settings())?;
            if !policy.enabled {
                return Ok(WriteResult::RecordingOff);
            }
            let capture = policy.capture.context("missing Activity capture policy")?;
            let input = prepare(capture)?;
            ensure!(
                scope.index == input.index_id,
                "foreign Workbench trail scope"
            );
            let mut evidence_index = scope.index;
            if let Some(location) = input.event.locator() {
                check(location)?;
                evidence_index = location.index_id;
            }
            input.validate_evidence(capture, evidence_index)?;
            if let Some(original) = rows::project_event(db, scope.index, input.id)? {
                if let Some(location) = original.event.locator() {
                    check(location)?;
                }
                ensure!(
                    original.matches_evidence_retry(input, capture, evidence_index)?,
                    "Workbench event ID conflict"
                );
                return Ok(WriteResult::Accepted((&original).into()));
            }
            let sequence = rows::next_sequence(db, scope.index, input.session_id)?;
            let event = TrailEvent::stamp_for_evidence(
                input,
                sequence,
                now,
                capture,
                policy.retention,
                evidence_index,
            )?;
            rows::insert_event(db, &event)?;
            Ok(WriteResult::Accepted((&event).into()))
        })
    }

    pub fn save_record(
        &self,
        scope: &RecordScope,
        input: RecordDraft,
    ) -> Result<WriteResult<RecordReceipt>> {
        self.write(|db, now| {
            let policy =
                effective_policy(db, input.body.class(), self.admission.record_settings())?;
            if !policy.enabled {
                return Ok(WriteResult::RecordingOff);
            }
            if input.body.class().is_recipe() {
                recipe::require_available(db, scope, input.id)?;
            }
            let record = save_one(db, scope, input, policy, now)?;
            Ok(WriteResult::Accepted((&record).into()))
        })
    }

    pub fn read_record(&self, scope: &RecordScope, id: WorkbenchId) -> Result<Lookup<WorkRecord>> {
        let Some((db, _pin)) = self.connect(false)? else {
            return Ok(Lookup::Missing);
        };
        Ok(lookup(rows::record(&db, scope.index, id)?, (self.clock)()?))
    }

    pub fn read_event(&self, scope: &RecordScope, id: WorkbenchId) -> Result<Lookup<TrailEvent>> {
        let Some((db, _pin)) = self.connect(false)? else {
            return Ok(Lookup::Missing);
        };
        Ok(lookup(rows::event(&db, scope.index, id)?, (self.clock)()?))
    }

    pub fn case_output_live(&self, id: WorkbenchId) -> Result<bool> {
        let Some((db, _pin)) = self.connect(false)? else {
            return Ok(false);
        };
        let mut statement = db.prepare("SELECT index_id FROM wb_trail_event WHERE id=?1")?;
        let mut indexes = statement.query([id.to_string()])?;
        let now = (self.clock)()?;
        while let Some(index) = indexes.next()? {
            let index: String = index.get(0)?;
            if rows::event(&db, index.parse()?, id)?.is_some_and(|event| {
                matches!(
                    event.event,
                    airk_core::workbench_records::Observation::CaseWitness(_)
                ) && !event.retention.expired_at(now)
            }) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Save one disposition and its selected evidence in a single transaction.
    pub fn save_disposition<'a>(
        &self,
        scope: impl Into<DispositionScope<'a>>,
        mut note: RecordDraft,
        evidence: Vec<RecordDraft>,
    ) -> Result<WriteResult<DispositionReceipt>> {
        let scope = scope.into();
        self.write(|db, now| {
            let admitted_evidence = evidence
                .iter()
                .map(|item| scope.evidence(item))
                .collect::<Result<Vec<_>>>()?;
            let settings = self.admission.record_settings();
            let policy = effective_policy(db, RecordClass::ReviewNote, settings)?;
            if !policy.enabled {
                return Ok(WriteResult::RecordingOff);
            }
            scope.owner().record(&note)?;
            let supplied_evidence = !evidence.is_empty();
            let RecordBody::ReviewNote {
                disposition: Some(_),
                references,
                ..
            } = &mut note.body
            else {
                bail!("expected a Workbench disposition");
            };
            ensure!(
                references.is_empty(),
                "disposition references are assigned by the service"
            );
            let evidence_policy = effective_policy(db, RecordClass::SelectedEvidence, settings)?;
            if let Some(original) = scope.note(db, note.id)? {
                let retained = disposition_references(&original)?.to_vec();
                if !retained.is_empty() {
                    ensure!(
                        evidence
                            .iter()
                            .map(|item| item.id)
                            .eq(retained.iter().map(|r| r.id)),
                        "Workbench disposition evidence ID conflict"
                    );
                    for ((item, reference), admitted) in
                        evidence.into_iter().zip(&retained).zip(&admitted_evidence)
                    {
                        validate_reference_draft(admitted, &item, reference)?;
                        if evidence_policy.enabled
                            && let Some(saved) = rows::record(db, item.index_id, item.id)?
                        {
                            ensure!(
                                saved.matches_retry(item, None),
                                "Workbench evidence ID conflict"
                            );
                        }
                    }
                }
                *references = retained.clone();
                ensure!(
                    original.matches_retry(note, None),
                    "Workbench disposition ID conflict"
                );
                return Ok(WriteResult::Accepted(disposition_receipt(
                    &original,
                    retained,
                    supplied_evidence,
                )));
            }

            if evidence_policy.enabled {
                let mut distinct = BTreeSet::new();
                for (item, admitted) in evidence.into_iter().zip(admitted_evidence) {
                    ensure!(
                        item.id != note.id && distinct.insert(item.id),
                        "duplicate disposition record ID"
                    );
                    let RecordBody::SelectedEvidence { source, .. } = &item.body else {
                        bail!("expected selected evidence");
                    };
                    let reference = RecordReference {
                        class: RecordClass::SelectedEvidence,
                        id: item.id,
                        locator: Some(source.clone()),
                    };
                    save_one(db, &admitted, item, evidence_policy, now)?;
                    references.push(reference);
                }
            }
            let retained = references.clone();
            let note = scope.save_note(db, note, policy, now)?;
            Ok(WriteResult::Accepted(disposition_receipt(
                &note,
                retained,
                supplied_evidence,
            )))
        })
    }

    /// Read the disposition and each evidence outcome in one SQLite snapshot.
    pub fn reopen_disposition(
        &self,
        scope: &RecordScope,
        id: WorkbenchId,
    ) -> Result<Lookup<ReopenedDisposition>> {
        let Some((mut db, _pin)) = self.connect(false)? else {
            return Ok(Lookup::Missing);
        };
        let tx = db.transaction()?;
        let now = (self.clock)()?;
        let record = match lookup(rows::record(&tx, scope.index, id)?, now) {
            Lookup::Found(record) => record,
            Lookup::Expired => return Ok(Lookup::Expired),
            Lookup::Missing => return Ok(Lookup::Missing),
        };
        let mut evidence = Vec::new();
        for reference in disposition_references(&record)? {
            let payload = rows::record(&tx, scope.index, reference.id)?;
            if let Some(row) = &payload {
                ensure!(
                    matches!(&row.body, RecordBody::SelectedEvidence { source, .. } if Some(source) == reference.locator.as_ref()),
                    "Workbench disposition locator mismatch"
                );
            }
            evidence.push(ReopenedEvidence {
                reference: reference.clone(),
                result: lookup(payload, now),
            });
        }
        tx.commit()?;
        Ok(Lookup::Found(ReopenedDisposition { record, evidence }))
    }
}

fn effective_policy(
    db: &Connection,
    class: RecordClass,
    settings: Option<RecordSettings>,
) -> Result<ClassPolicy> {
    let row = rows::policy(db, class)?;
    Ok(settings.map_or(row, |settings| settings.apply(class, row)))
}

fn save_one(
    db: &Connection,
    scope: &RecordScope,
    input: RecordDraft,
    policy: ClassPolicy,
    now: u64,
) -> Result<WorkRecord> {
    scope.record(&input)?;
    // Activity capture belongs to trail events. Record bodies that carry
    // capture use the policy for their own class.
    let capture = input.body.capture().and(policy.capture);
    if let Some(original) = rows::record(db, scope.index, input.id)? {
        ensure!(
            original.matches_retry(input, capture),
            "Workbench record ID conflict"
        );
        return Ok(original);
    }
    if input.body.class() == RecordClass::ChangeReport {
        report::admit(db, scope, &input.body, now)?;
    }
    let row = WorkRecord::stamp(input, now, policy.retention, capture)?;
    rows::insert_record(db, &row)?;
    Ok(row)
}

fn validate_reference_draft(
    scope: &RecordScope,
    draft: &RecordDraft,
    reference: &RecordReference,
) -> Result<()> {
    scope.record(draft)?;
    ensure!(
        matches!(&draft.body, RecordBody::SelectedEvidence { source, .. } if Some(source) == reference.locator.as_ref()),
        "Workbench disposition locator conflict"
    );
    Ok(())
}

fn disposition_references(row: &WorkRecord) -> Result<&[RecordReference]> {
    let RecordBody::ReviewNote {
        disposition: Some(_),
        references,
        ..
    } = &row.body
    else {
        bail!("expected a stored Workbench disposition");
    };
    ensure!(
        references
            .iter()
            .all(|r| r.class == RecordClass::SelectedEvidence && r.locator.is_some()),
        "invalid Workbench disposition references"
    );
    Ok(references)
}

fn disposition_receipt(
    row: &WorkRecord,
    evidence: Vec<RecordReference>,
    supplied: bool,
) -> DispositionReceipt {
    DispositionReceipt {
        record: row.into(),
        evidence_omitted: supplied && evidence.is_empty(),
        evidence,
    }
}

#[cfg(test)]
mod tests;
