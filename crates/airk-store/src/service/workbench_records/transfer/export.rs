// SPDX-License-Identifier: Apache-2.0
//! Transfer selection over native and archived record snapshots.

mod scoped;

pub use scoped::{ExportMember, ExportRecord, ExportScope};

use super::*;
use crate::service::workbench_records::{RecordScope, rows as native};
use airk_core::{
    index_catalog::IndexId,
    workbench_records::{
        Observation,
        transfer::{MAX_BYTES, MAX_ITEMS},
    },
};
use rusqlite::params;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OmissionReason {
    CaptureExcluded,
    Expired,
    OutsideScope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Omission {
    pub key: Option<Key>,
    pub reason: OmissionReason,
}

pub struct Export {
    pub bundle: Bundle,
    pub omissions: Vec<Omission>,
    pub capture: CapturePolicy,
    pub capture_counts: CaptureCounts,
    pub unbundled_references: Vec<UnbundledReference>,
    retained_omissions: Vec<(
        RecordClass,
        Option<Capture>,
        airk_core::workbench_records::Retention,
    )>,
}

impl Export {
    pub fn receipt(&self) -> serde_json::Value {
        let citation_omissions = self.bundle.omissions().len();
        serde_json::json!({
            "status": "exported",
            "manifest": self.bundle.manifest(),
            "manifest_sha256": self.bundle.digest(),
            "capture": self.capture,
            "capture_counts": self.capture_counts,
            "omissions": self.omissions,
            "omitted_count": self.omissions.len() + citation_omissions,
            "outside_scope_count": self.outside_scope_count() + citation_omissions,
            "unbundled_references": self.unbundled_references,
        })
    }

    pub fn outside_scope_count(&self) -> usize {
        self.omissions
            .iter()
            .filter(|omission| omission.reason == OmissionReason::OutsideScope)
            .count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct UnbundledReference {
    pub from: Key,
    pub target: Key,
}

impl<A: RepositoryAdmission> RecordRepository<A> {
    pub fn export_native(
        &self,
        scope: &RecordScope,
        origin: Origin,
        classes: Vec<RecordClass>,
    ) -> Result<Export> {
        self.read_snapshot(|snapshot| {
            let mut selection = Selection::new(&snapshot, &classes)?;
            if let Some(db) = snapshot.db {
                for class in &classes {
                    let mut statement = db.prepare_cached(
                        "SELECT id,payload_json,payload_sha256 FROM wb_record WHERE index_id=?1 AND class=?2 ORDER BY id",
                    )?;
                    let mut found = statement.query(params![scope.index.to_string(), class.code()])?;
                    while let Some(candidate) = found.next()? {
                        let id: String = candidate.get(0)?;
                        let bytes: Vec<u8> = candidate.get(1)?;
                        let digest: Vec<u8> = candidate.get(2)?;
                        let row = native::decode_enumerated_record(&bytes, &digest)?;
                        ensure!(row.index_id == scope.index && row.id == id.parse()? && row.body.class() == *class,
                            "Workbench export storage key mismatch");
                        if row.is_multi_index_disposition() {
                            selection.omit_outside_scope()?;
                            continue;
                        }
                        let item = Item::from_record(origin.origin_scope, &row)?;
                        let in_scope = scope.record_body(row.index_id, &row.body).is_ok();
                        selection.offer(item, *class, row.body.capture(), row.retention, in_scope)?;
                    }
                }
                if classes.contains(&RecordClass::Activity) {
                    selection.add_events(db, scope, origin.origin_scope)?;
                }
            }
            selection.finish(classes, origin)
        })
    }

    pub fn export_archive(
        &self,
        origin_scope: Sha256Digest,
        classes: Vec<RecordClass>,
    ) -> Result<Export> {
        self.read_snapshot(|snapshot| {
            let mut selection = Selection::new(&snapshot, &classes)?;
            let (mut db, _pin) = self
                .connect_archive(false)?
                .context("archive origin missing")?;
            let tx = db.transaction()?;
            let origin = rows::origin(&tx, origin_scope)?.context("archive origin missing")?;
            rows::visit_keys(&tx, origin_scope, |key| {
                let (_, item, facts) = rows::item(&tx, key)?.context("missing archive item")?;
                if classes.contains(&facts.class) {
                    if item.is_multi_index() {
                        selection.omit_outside_scope()?;
                    } else {
                        selection.offer(item, facts.class, facts.capture, facts.retention, true)?;
                    }
                }
                Ok(())
            })?;
            selection.finish(classes, origin)
        })
    }

    /// Recheck immediately before publishing a frozen bundle. A policy change
    /// or expiry requires a fresh selection so the result explains omissions.
    pub fn check_export_delivery(&self, export: &Export) -> Result<()> {
        self.read_snapshot(|snapshot| {
            let policies = Policies::read(&snapshot)?;
            ensure!(export.capture == policies.capture, Refusal::PreviewChanged);
            ensure!(
                export
                    .bundle
                    .items()
                    .all(|(_, facts)| !facts.retention.expired_at(snapshot.now_ms)
                        && policies.admits(facts.class, facts.capture)),
                Refusal::PreviewChanged
            );
            ensure!(
                export
                    .retained_omissions
                    .iter()
                    .all(
                        |(class, capture, retention)| !retention.expired_at(snapshot.now_ms)
                            && policies.admits(*class, *capture)
                    ),
                Refusal::PreviewChanged
            );
            Ok(())
        })
    }
}

struct Selection {
    now: u64,
    policies: Policies,
    bytes: usize,
    items: Vec<Item>,
    omissions: Vec<Omission>,
    citation_omissions: Vec<transfer::OmittedItem>,
    retained_omissions: Vec<(
        RecordClass,
        Option<Capture>,
        airk_core::workbench_records::Retention,
    )>,
}

impl Selection {
    fn new(snapshot: &super::super::ReadSnapshot<'_>, classes: &[RecordClass]) -> Result<Self> {
        ensure!(transfer::valid_classes(classes), Refusal::BundleMalformed);
        Ok(Self {
            now: snapshot.now_ms,
            policies: Policies::read(snapshot)?,
            bytes: 0,
            items: Vec::new(),
            omissions: Vec::new(),
            citation_omissions: Vec::new(),
            retained_omissions: Vec::new(),
        })
    }

    fn offer(
        &mut self,
        item: Item,
        class: RecordClass,
        capture: Option<Capture>,
        retention: airk_core::workbench_records::Retention,
        in_scope: bool,
    ) -> Result<()> {
        ensure!(self.count() < MAX_ITEMS, Refusal::BundleLimit);
        let reason = if !in_scope {
            Some(OmissionReason::OutsideScope)
        } else if retention.expired_at(self.now) {
            Some(OmissionReason::Expired)
        } else if !self.policies.admits(class, capture) {
            Some(OmissionReason::CaptureExcluded)
        } else {
            None
        };
        if let Some(reason) = reason {
            self.omissions.push(Omission {
                key: (reason != OmissionReason::OutsideScope).then(|| item.key()),
                reason,
            });
        } else {
            self.bytes += item.bytes()?.len();
            ensure!(self.bytes <= MAX_BYTES, Refusal::BundleLimit);
            self.items.push(item);
        }
        Ok(())
    }

    fn omit_outside_scope(&mut self) -> Result<()> {
        ensure!(self.count() < MAX_ITEMS, Refusal::BundleLimit);
        self.omissions.push(Omission {
            key: None,
            reason: OmissionReason::OutsideScope,
        });
        Ok(())
    }

    fn add_events(
        &mut self,
        db: &Connection,
        scope: &RecordScope,
        origin: Sha256Digest,
    ) -> Result<()> {
        let mut statement = db.prepare_cached(
            "SELECT id,payload_json,payload_sha256 FROM wb_trail_event WHERE index_id=?1 ORDER BY id",
        )?;
        let mut selected = statement.query([scope.index.to_string()])?;
        while let Some(candidate) = selected.next()? {
            let id: String = candidate.get(0)?;
            let bytes: Vec<u8> = candidate.get(1)?;
            let digest: Vec<u8> = candidate.get(2)?;
            let row = native::decode_project_event(&bytes, &digest)?;
            ensure!(
                row.index_id == scope.index && row.id == id.parse()?,
                "Workbench trail export storage key mismatch"
            );
            if private_witness(&row.event) {
                continue;
            }
            if row.has_foreign_evidence() {
                self.omit_outside_scope()?;
                continue;
            }
            let in_scope = row
                .event
                .locators()
                .iter()
                .all(|loc| scope.locator(loc).is_ok());
            self.offer(
                Item::from_event(origin, &row)?,
                RecordClass::Activity,
                Some(row.capture),
                row.retention,
                in_scope,
            )?;
        }
        Ok(())
    }

    fn count(&self) -> usize {
        self.items.len() + self.omissions.len() + self.citation_omissions.len()
    }

    fn finish(self, classes: Vec<RecordClass>, origin: Origin) -> Result<Export> {
        self.finish_scoped(classes, vec![origin])
    }

    fn finish_scoped(mut self, classes: Vec<RecordClass>, origins: Vec<Origin>) -> Result<Export> {
        self.omissions.sort_by_key(|omission| omission.key);
        let bundle = Bundle::build_with_omissions(
            self.now,
            classes,
            origins,
            self.items,
            self.citation_omissions,
        )?;
        let included: std::collections::BTreeSet<_> =
            bundle.items().map(|(item, _)| item.key()).collect();
        let mut unbundled_references = Vec::new();
        for (item, facts) in bundle.items() {
            let from = item.key();
            let referenced = facts
                .references
                .iter()
                .map(|record| Key {
                    kind: Kind::Record,
                    id: record.id,
                    origin_scope: record
                        .locator
                        .as_ref()
                        .map_or(from.origin_scope, |locator| {
                            locator.origin(from.origin_scope)
                        }),
                })
                .chain(facts.witnesses.iter().map(|id| Key {
                    kind: Kind::TrailEvent,
                    id: *id,
                    ..from
                }));
            for target in referenced.filter(|target| !included.contains(target)) {
                unbundled_references.push(UnbundledReference { from, target });
            }
        }
        let mut capture_counts = CaptureCounts {
            excluded_by_capture: self
                .omissions
                .iter()
                .filter(|omission| omission.reason == OmissionReason::CaptureExcluded)
                .count(),
            ..CaptureCounts::default()
        };
        for (_, facts) in bundle.items() {
            capture_counts.count(facts.capture);
        }
        Ok(Export {
            bundle,
            omissions: self.omissions,
            capture: self.policies.capture,
            capture_counts,
            unbundled_references,
            retained_omissions: self.retained_omissions,
        })
    }
}

pub(super) fn private_witness(event: &Observation) -> bool {
    matches!(event, Observation::CaseWitness(_) | Observation::McpRead(_))
}

pub fn native_origin(
    namespace: airk_core::identity::Incarnation,
    index_id: IndexId,
    workspace: String,
    index: String,
    roots: impl IntoIterator<Item = (airk_core::index_catalog::SourceRootId, String)>,
) -> Result<Origin> {
    let origin_scope = transfer::origin_scope(namespace, index_id);
    let roots: Vec<_> = roots
        .into_iter()
        .map(|(id, name)| transfer::Root {
            root_scope: transfer::root_scope(origin_scope, id),
            name,
        })
        .collect();
    ensure!(
        transfer::valid_label(&workspace)
            && transfer::valid_label(&index)
            && roots.iter().all(|root| transfer::valid_label(&root.name)),
        Refusal::BundleMalformed
    );
    Ok(Origin {
        origin_scope,
        workspace,
        index,
        roots,
    })
}
