// SPDX-License-Identifier: Apache-2.0
//! Shared selection for complete and partially scoped Workbench snapshots.

use super::*;
use airk_core::{
    identity::Incarnation,
    index_catalog::ScopeAtom,
    workbench_records::{
        RecordBody, SourceLocator, TrailEvent, WorkRecord, WorkbenchId, payload_digest,
    },
};
use serde::Deserialize;
use transfer::{CitationOmission, OmittedCitation, OmittedItem};

#[derive(Clone, Debug)]
pub struct ExportMember {
    pub index: IndexId,
    pub origin: Origin,
    pub scope: Vec<ScopeAtom>,
}

#[derive(Clone, Debug)]
pub struct ExportScope {
    pub namespace: Incarnation,
    pub members: Vec<ExportMember>,
}

impl ExportScope {
    fn member(&self, index: IndexId) -> Option<&ExportMember> {
        self.members.iter().find(|member| member.index == index)
    }

    fn allows(&self, locator: &SourceLocator) -> bool {
        self.member(locator.index_id).is_some_and(|member| {
            member.scope.iter().any(|atom| {
                atom.matches_canonical(locator.source_root_id, &locator.source_relative_path)
            })
        })
    }

    fn allows_portable(&self, owner: Sha256Digest, locator: &PortableLocator) -> bool {
        let origin = locator.origin(owner);
        self.members
            .iter()
            .find(|member| member.origin.origin_scope == origin)
            .is_some_and(|member| {
                member.scope.iter().any(|atom| {
                    transfer::root_scope(origin, atom.source_root_id) == locator.root_scope
                        && atom
                            .matches_canonical(atom.source_root_id, &locator.source_relative_path)
                })
            })
    }

    fn origins(&self) -> Vec<Origin> {
        self.members
            .iter()
            .map(|member| member.origin.clone())
            .collect()
    }

    fn prepare(
        &self,
        identity: (IndexId, Kind, WorkbenchId),
        class: RecordClass,
        locators: &[&SourceLocator],
        may_omit_citations: bool,
        encode: impl FnOnce() -> Result<Item, Refusal>,
    ) -> Result<Prepared> {
        let (index, kind, id) = identity;
        let member = self.member(index).context(Refusal::PreviewChanged)?;
        if locators.iter().all(|locator| self.allows(locator)) {
            return Ok(Prepared::Item(encode()?));
        }
        if !may_omit_citations {
            return Ok(Prepared::Outside);
        }
        let citations = locators
            .iter()
            .enumerate()
            .map(|(ordinal, locator)| {
                if self.allows(locator) {
                    OmittedCitation::Admitted {
                        ordinal,
                        locator: PortableLocator::project(self.namespace, locator),
                    }
                } else {
                    OmittedCitation::Withheld {
                        ordinal,
                        reason: CitationOmission::OutsideScope,
                    }
                }
            })
            .collect();
        Ok(Prepared::Partial(OmittedItem {
            origin_scope: member.origin.origin_scope,
            kind,
            class,
            id,
            citations,
        }))
    }

    fn record(&self, db: &Connection, row: &mut WorkRecord) -> Result<Prepared> {
        retain_portable_witnesses(db, row)?;
        let mut locators: Vec<_> = row
            .body
            .references()
            .into_iter()
            .filter_map(|reference| reference.locator.as_ref())
            .collect();
        if let RecordBody::SelectedEvidence { source, .. } = &row.body {
            locators.push(source);
        }
        self.prepare(
            (row.index_id, Kind::Record, row.id),
            row.body.class(),
            &locators,
            matches!(
                &row.body,
                RecordBody::ReviewNote {
                    disposition: Some(_),
                    ..
                }
            ),
            || Item::from_project_record(self.namespace, row),
        )
    }

    fn event(&self, row: &TrailEvent) -> Result<Prepared> {
        let locators: Vec<_> = row.event.locators().iter().collect();
        self.prepare(
            (row.index_id, Kind::TrailEvent, row.id),
            RecordClass::Activity,
            &locators,
            true,
            || Item::from_project_event(self.namespace, row),
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportRecord {
    pub index_id: IndexId,
    pub class: RecordClass,
    pub id: WorkbenchId,
    pub snapshot: Sha256Digest,
    pub kind: Kind,
}

enum Prepared {
    Item(Item),
    Partial(OmittedItem),
    Outside,
}

impl Prepared {
    fn snapshot(&self, schema: &str, native_bytes: &[u8]) -> Result<Sha256Digest> {
        match self {
            Self::Item(_) => Ok(payload_digest(schema, native_bytes)),
            Self::Partial(omitted) => Ok(payload_digest(
                "airk.workbench.transfer-omission-preview/3",
                &serde_json::to_vec(omitted)?,
            )),
            Self::Outside => Err(Refusal::PreviewChanged.into()),
        }
    }
}

impl<A: RepositoryAdmission> RecordRepository<A> {
    pub fn export_scoped(
        &self,
        scope: &ExportScope,
        classes: Vec<RecordClass>,
        record: Option<ExportRecord>,
    ) -> Result<Export> {
        self.read_snapshot(|snapshot| {
            let mut selection = Selection::new(&snapshot, &classes)?;
            if let Some(record) = record {
                ensure!(classes.as_slice() == [record.class] && scope.member(record.index_id).is_some(), Refusal::PreviewChanged);
                let db = snapshot.db.context(Refusal::PreviewChanged)?;
                selection.add_scoped_detail(db, scope, record)?;
            } else if let Some(db) = snapshot.db {
                for member in &scope.members {
                    for class in &classes {
                        let mut statement = db.prepare_cached(
                            "SELECT id,payload_json,payload_sha256 FROM wb_record WHERE index_id=?1 AND class=?2 ORDER BY id",
                        )?;
                        let mut found = statement.query(params![member.index.to_string(), class.code()])?;
                        while let Some(candidate) = found.next()? {
                            let id: String = candidate.get(0)?;
                            let bytes: Vec<u8> = candidate.get(1)?;
                            let digest: Vec<u8> = candidate.get(2)?;
                            let mut row = native::decode_enumerated_record(&bytes, &digest)?;
                            ensure!(row.index_id == member.index && row.id == id.parse()? && row.body.class() == *class,
                                "Workbench export storage key mismatch");
                            selection.offer_prepared(scope.record(db, &mut row)?, *class, row.body.capture(), row.retention)?;
                        }
                    }
                    if classes.contains(&RecordClass::Activity) {
                        selection.add_scoped_events(db, scope, member.index)?;
                    }
                }
            }
            selection.finish_scoped(classes, scope.origins())
        })
    }

    pub fn export_scoped_archive(
        &self,
        scope: &ExportScope,
        origin: Sha256Digest,
        classes: Vec<RecordClass>,
    ) -> Result<Export> {
        ensure!(
            scope
                .members
                .iter()
                .any(|member| member.origin.origin_scope == origin),
            Refusal::PreviewChanged
        );
        self.read_snapshot(|snapshot| {
            let mut selection = Selection::new(&snapshot, &classes)?;
            let (mut db, _pin) = self
                .connect_archive(false)?
                .context(Refusal::PreviewChanged)?;
            let tx = db.transaction()?;
            let owner = rows::origin(&tx, origin)?.context(Refusal::PreviewChanged)?;
            let mut origins = BTreeMap::from([(origin, owner)]);
            rows::visit_keys(&tx, origin, |key| {
                let (_, item, facts) = rows::item(&tx, key)?.context("missing archive item")?;
                if !classes.contains(&facts.class) {
                    return Ok(());
                }
                for cited in rows::cited_origins(&tx, origin, &facts)? {
                    origins.entry(cited.origin_scope).or_insert(cited);
                }
                let permitted = |locator: &PortableLocator| scope.allows_portable(origin, locator);
                let prepared = if facts.locators.iter().all(permitted) {
                    Prepared::Item(item)
                } else if item.is_multi_index() {
                    let citations = facts
                        .locators
                        .iter()
                        .enumerate()
                        .map(|(ordinal, locator)| {
                            if permitted(locator) {
                                OmittedCitation::Admitted {
                                    ordinal,
                                    locator: locator.clone(),
                                }
                            } else {
                                OmittedCitation::Withheld {
                                    ordinal,
                                    reason: CitationOmission::OutsideScope,
                                }
                            }
                        })
                        .collect();
                    Prepared::Partial(OmittedItem {
                        origin_scope: origin,
                        kind: key.kind,
                        class: facts.class,
                        id: key.id,
                        citations,
                    })
                } else {
                    Prepared::Outside
                };
                selection.offer_prepared(prepared, facts.class, facts.capture, facts.retention)
            })?;
            selection.finish_scoped(classes, origins.into_values().collect())
        })
    }

    pub fn preview_scoped_exports(
        &self,
        scope: &ExportScope,
        class: RecordClass,
    ) -> Result<Vec<RecordSummary>> {
        self.read_snapshot(|snapshot| {
            let Some(db) = snapshot.db else { return Ok(Vec::new()) };
            let policies = Policies::read(&snapshot)?;
            let mut summaries = Vec::new();
            for member in &scope.members {
                if class == RecordClass::Activity {
                    visit_events(db, member.index, |row, bytes| {
                        if row.retention.expired_at(snapshot.now_ms) || !policies.admits(class, Some(row.capture))
                            || private_witness(&row.event) {
                            return Ok(());
                        }
                        summaries.push(scoped_summary(
                            scope.event(&row)?, row.index_id, row.id, class,
                            row.schema(), bytes, None,
                        )?);
                        ensure!(summaries.len() <= MAX_ITEMS, Refusal::BundleLimit);
                        Ok(())
                    })?;
                }
                let mut stmt = db.prepare_cached(
                    "SELECT id,payload_json,payload_sha256 FROM wb_record WHERE index_id=?1 AND class=?2 ORDER BY id",
                )?;
                let mut rows = stmt.query(params![member.index.to_string(), class.code()])?;
                while let Some(row) = rows.next()? {
                    let id: String = row.get(0)?;
                    let bytes: Vec<u8> = row.get(1)?;
                    let digest: Vec<u8> = row.get(2)?;
                    let mut row = native::decode_enumerated_record(&bytes, &digest)?;
                    ensure!(row.index_id == member.index && row.id == id.parse()? && row.body.class() == class, "Workbench preview storage key mismatch");
                    if row.retention.expired_at(snapshot.now_ms) || !policies.admits(class, row.body.capture()) {
                        continue;
                    }
                    let prepared = scope.record(db, &mut row)?;
                    if matches!(prepared, Prepared::Outside) {
                        continue;
                    }
                    summaries.push(scoped_summary(
                        prepared, row.index_id, row.id, class,
                        airk_core::workbench_records::RECORD_SCHEMA,
                        &serde_json::to_vec(&row)?, Some(&row.body),
                    )?);
                    ensure!(summaries.len() <= MAX_ITEMS, Refusal::BundleLimit);
                }
            }
            Ok(summaries)
        })
    }
}

fn scoped_summary(
    prepared: Prepared,
    index: IndexId,
    id: WorkbenchId,
    class: RecordClass,
    schema: &str,
    bytes: &[u8],
    body: Option<&RecordBody>,
) -> Result<RecordSummary> {
    let snapshot = prepared.snapshot(schema, bytes)?;
    let (title, decision_owner, source, citations) = match (&prepared, body) {
        (Prepared::Item(_), Some(body)) => {
            let (title, owner, source) = super::super::browser::summary_fields(body);
            (
                title,
                owner,
                source,
                body.references().into_iter().cloned().collect(),
            )
        }
        _ => (
            if class == RecordClass::Activity {
                "Activity"
            } else {
                "Review note"
            },
            None,
            None,
            Vec::new(),
        ),
    };
    Ok(RecordSummary {
        id,
        class,
        title: title.into(),
        status: "retained",
        decision_owner,
        citations,
        source,
        snapshot,
        index_id: Some(index),
        kind: Some(if body.is_some() {
            Kind::Record
        } else {
            Kind::TrailEvent
        }),
        citation_omission: match prepared {
            Prepared::Partial(omitted) => Some(omitted),
            _ => None,
        },
    })
}

impl Selection {
    fn offer_prepared(
        &mut self,
        prepared: Prepared,
        class: RecordClass,
        capture: Option<Capture>,
        retention: airk_core::workbench_records::Retention,
    ) -> Result<()> {
        match prepared {
            Prepared::Item(item) => self.offer(item, class, capture, retention, true),
            Prepared::Partial(omitted)
                if !retention.expired_at(self.now) && self.policies.admits(class, capture) =>
            {
                ensure!(self.count() < MAX_ITEMS, Refusal::BundleLimit);
                self.citation_omissions.push(omitted);
                self.retained_omissions.push((class, capture, retention));
                Ok(())
            }
            Prepared::Partial(_) => Ok(()),
            Prepared::Outside => self.omit_outside_scope(),
        }
    }

    fn add_scoped_detail(
        &mut self,
        db: &Connection,
        scope: &ExportScope,
        record: ExportRecord,
    ) -> Result<()> {
        let ExportRecord {
            index_id,
            class,
            id,
            snapshot,
            kind,
        } = record;
        if kind == Kind::TrailEvent {
            ensure!(class == RecordClass::Activity, Refusal::PreviewChanged);
            let row = native::project_event(db, index_id, id)?.context(Refusal::PreviewChanged)?;
            ensure!(!private_witness(&row.event), Refusal::PreviewChanged);
            let prepared = scope.event(&row)?;
            ensure!(
                !row.retention.expired_at(self.now)
                    && self.policies.admits(class, Some(row.capture))
                    && prepared.snapshot(row.schema(), &serde_json::to_vec(&row)?)? == snapshot,
                Refusal::PreviewChanged
            );
            return self.offer_prepared(prepared, class, Some(row.capture), row.retention);
        }
        let mut row =
            native::enumerated_record(db, index_id, id)?.context(Refusal::PreviewChanged)?;
        let prepared = scope.record(db, &mut row)?;
        ensure!(
            row.body.class() == class
                && !row.retention.expired_at(self.now)
                && self.policies.admits(class, row.body.capture())
                && prepared.snapshot(
                    airk_core::workbench_records::RECORD_SCHEMA,
                    &serde_json::to_vec(&row)?
                )? == snapshot,
            Refusal::PreviewChanged
        );
        self.offer_prepared(prepared, class, row.body.capture(), row.retention)
    }

    fn add_scoped_events(
        &mut self,
        db: &Connection,
        scope: &ExportScope,
        index: IndexId,
    ) -> Result<()> {
        visit_events(db, index, |row, _| {
            if private_witness(&row.event) {
                return Ok(());
            }
            self.offer_prepared(
                scope.event(&row)?,
                RecordClass::Activity,
                Some(row.capture),
                row.retention,
            )
        })
    }
}

pub(in crate::service::workbench_records::transfer) fn retain_portable_witnesses(
    db: &Connection,
    row: &mut WorkRecord,
) -> Result<()> {
    let (RecordBody::Activity { witnesses, .. } | RecordBody::SelectedEvidence { witnesses, .. }) =
        &mut row.body
    else {
        return Ok(());
    };
    // A missing target may have been a private witness removed from the trail.
    for reference in std::mem::take(witnesses) {
        if native::project_event(db, row.index_id, reference.event_id)?
            .is_some_and(|event| event.is_portable())
        {
            witnesses.push(reference);
        }
    }
    Ok(())
}

fn visit_events(
    db: &Connection,
    index: IndexId,
    mut visit: impl FnMut(TrailEvent, &[u8]) -> Result<()>,
) -> Result<()> {
    let mut stmt = db.prepare_cached(
        "SELECT id,payload_json,payload_sha256 FROM wb_trail_event WHERE index_id=?1 ORDER BY id",
    )?;
    let mut rows = stmt.query([index.to_string()])?;
    while let Some(candidate) = rows.next()? {
        let id: String = candidate.get(0)?;
        let bytes: Vec<u8> = candidate.get(1)?;
        let digest: Vec<u8> = candidate.get(2)?;
        let row = native::decode_project_event(&bytes, &digest)?;
        ensure!(
            row.index_id == index && row.id == id.parse()?,
            "Workbench trail export storage key mismatch"
        );
        visit(row, &bytes)?;
    }
    Ok(())
}
