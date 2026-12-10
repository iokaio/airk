// SPDX-License-Identifier: Apache-2.0
//! Private archive for explicitly imported Workbench snapshots.

mod browser;
mod export;
mod rows;

pub use browser::RecordSummary;
pub use export::{
    Export, ExportMember, ExportRecord, ExportScope, Omission, OmissionReason, UnbundledReference,
    native_origin,
};

use super::{
    ClassPolicy, LinkStatus, Lookup, RecordRepository, ReportLink, RepositoryAdmission, database,
    report,
};
use airk_core::{
    identity::Sha256Digest,
    workbench_records::{
        Capture, RecordClass,
        transfer::{
            self, Bundle, Item, ItemFacts, Key, Kind, Origin, PortableLocator, Refusal,
            WitnessVerification,
        },
    },
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const FORMAT: database::StoreFormat = database::StoreFormat {
    database: "imports.sqlite3",
    marker: "wb_import_format",
    version: "airk.workbench.import-store/4",
    marker_query: "SELECT version FROM wb_import_format WHERE singleton=1",
    schema: include_str!("recipes-schema.sql"),
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    ClassNotSelected,
    Removed,
    Expired,
    RecordingOff,
    CaptureRefused,
    AlreadyImported,
    IdentityConflict,
    Imported,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ItemOutcome {
    pub key: Key,
    pub class: RecordClass,
    pub capture: Option<Capture>,
    pub expires_at_ms: Option<u64>,
    pub locators: usize,
    pub outcome: Outcome,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ImportReview {
    pub capture: CapturePolicy,
    pub capture_counts: CaptureCounts,
    pub incoming_origins: Vec<Origin>,
    pub retained_origins: Vec<Origin>,
    pub items: Vec<ItemOutcome>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub citation_omissions: Vec<transfer::OmittedItem>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CaptureCounts {
    pub outline: usize,
    pub full_text: usize,
    pub excluded_by_capture: usize,
}

impl CaptureCounts {
    fn count(&mut self, capture: Option<Capture>) {
        match capture {
            Some(Capture::Outline) => self.outline += 1,
            Some(Capture::FullText) => self.full_text += 1,
            None => {}
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CapturePolicy {
    pub conversation: Capture,
    pub activity: Capture,
    pub saved_query: Capture,
    pub reusable_read_plan: Capture,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewBinding {
    pub manifest_sha256: Sha256Digest,
    pub classes: Vec<RecordClass>,
    pub destination: Sha256Digest,
}

impl ReviewBinding {
    pub fn new(
        bundle: &Bundle,
        classes: Vec<RecordClass>,
        destination: Sha256Digest,
    ) -> Result<Self> {
        let binding = Self {
            manifest_sha256: bundle.digest(),
            classes,
            destination,
        };
        binding.validate(bundle, destination)?;
        Ok(binding)
    }

    fn validate(&self, bundle: &Bundle, destination: Sha256Digest) -> Result<()> {
        ensure!(
            self.manifest_sha256 == bundle.digest()
                && self.destination == destination
                && transfer::valid_classes(&self.classes)
                && self
                    .classes
                    .iter()
                    .all(|class| bundle.manifest().classes.contains(class)),
            Refusal::PreviewChanged,
        );
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct ReopenedItem {
    pub item: Item,
    pub origin: Origin,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cited_origins: Vec<Origin>,
    pub locators: Vec<LocatorRead>,
    pub witness_verification: Option<WitnessVerification>,
    pub references: Vec<ReportLink>,
}

#[derive(Debug, Serialize)]
pub struct LocatorRead {
    pub locator: PortableLocator,
    pub resolution: LocatorResolution,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LocatorResolution {
    Unresolved {
        source_reason: UnresolvedReason,
    },
    ExactRevision {
        destination_revision: airk_core::identity::RevisionToken,
    },
    MatchingBytes {
        destination_revision: airk_core::identity::RevisionToken,
    },
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnresolvedReason {
    IndexAbsent,
    IndexUnavailableInScope,
    IndexedReadUnavailable,
    RootMissing,
    AmbiguousMapping,
    FileMissing,
    MissingHash,
    HashMismatch,
}

#[derive(Clone, Copy)]
struct Policies {
    rows: [ClassPolicy; 9],
    capture: CapturePolicy,
}

impl Policies {
    const CLASSES: [RecordClass; 9] = RecordClass::ALL;

    fn read(snapshot: &super::ReadSnapshot<'_>) -> Result<Self> {
        let mut rows = Self::CLASSES.map(ClassPolicy::default_for);
        for (row, class) in rows.iter_mut().zip(Self::CLASSES) {
            *row = snapshot.class_policy(class)?;
        }
        Ok(Self {
            rows,
            capture: CapturePolicy {
                conversation: rows[0].capture.context("no Conversation capture")?,
                activity: rows[6].capture.context("no Activity capture")?,
                saved_query: rows[7].capture.context("no Saved query capture")?,
                reusable_read_plan: rows[8].capture.context("no Reusable read plan capture")?,
            },
        })
    }

    fn class(self, class: RecordClass) -> ClassPolicy {
        self.rows[Self::CLASSES
            .iter()
            .position(|item| *item == class)
            .expect("all record classes")]
    }

    fn admits(self, class: RecordClass, capture: Option<Capture>) -> bool {
        capture != Some(Capture::FullText) || self.class(class).capture == Some(Capture::FullText)
    }
}

impl<A: RepositoryAdmission> RecordRepository<A> {
    fn connect_archive(
        &self,
        create: bool,
    ) -> Result<Option<(Connection, crate::store_fs::SetupDirectory)>> {
        database::open_format(&self.control_path, &self.admission, create, FORMAT).map_err(
            |error| {
                if error.is::<database::UnsupportedStoreVersion>() {
                    error.context(Refusal::UnsupportedArchiveVersion)
                } else {
                    error
                }
            },
        )
    }

    pub fn preview_import(
        &self,
        bundle: &Bundle,
        review: &ReviewBinding,
        destination: Sha256Digest,
    ) -> Result<ImportReview> {
        review.validate(bundle, destination)?;
        self.read_snapshot(|snapshot| {
            let policies = Policies::read(&snapshot)?;
            let Some((mut archive, _pin)) = self.connect_archive(false)? else {
                return classify(None, bundle, review, policies, snapshot.now_ms);
            };
            let tx = archive.transaction()?;
            classify(Some(&tx), bundle, review, policies, snapshot.now_ms)
        })
    }

    pub fn apply_import(
        &self,
        bundle: &Bundle,
        review: &ReviewBinding,
        destination: Sha256Digest,
    ) -> Result<ImportReview> {
        self.apply_import_with(bundle, review, destination, || Ok(()))
    }

    fn apply_import_with(
        &self,
        bundle: &Bundle,
        review: &ReviewBinding,
        destination: Sha256Digest,
        mut after_insert: impl FnMut() -> Result<()>,
    ) -> Result<ImportReview> {
        review.validate(bundle, destination)?;
        self.read_snapshot(|snapshot| {
            let policies = Policies::read(&snapshot)?;
            let existing = self.connect_archive(false)?;
            let (mut archive, _pin) = match existing {
                Some(existing) => existing,
                None => {
                    let preview = classify(None, bundle, review, policies, snapshot.now_ms)?;
                    if !preview
                        .items
                        .iter()
                        .any(|item| item.outcome == Outcome::Imported)
                    {
                        return Ok(preview);
                    }
                    self.connect_archive(true)?
                        .context("Workbench archive was not opened")?
                }
            };
            let tx = archive.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let plan = classify(Some(&tx), bundle, review, policies, (self.clock)()?)?;
            // A conflict anywhere refuses the whole apply, including earlier eligible rows.
            ensure!(
                !plan
                    .items
                    .iter()
                    .any(|item| item.outcome == Outcome::IdentityConflict),
                "identity_conflict"
            );
            let origins: BTreeMap<_, _> = bundle
                .manifest()
                .origins
                .iter()
                .map(|origin| (origin.origin_scope, origin))
                .collect();
            for ((item, facts), entry) in bundle.items().zip(&plan.items) {
                if entry.outcome == Outcome::Imported {
                    rows::insert(&tx, bundle.schema(), &origins, item, facts)?;
                    after_insert()?;
                }
            }
            tx.commit()?;
            Ok(plan)
        })
    }

    pub fn reopen_import(&self, key: Key) -> Result<Lookup<ReopenedItem>> {
        self.read_snapshot(|snapshot| {
            let policies = Policies::read(&snapshot)?;
            let Some((mut db, _pin)) = self.connect_archive(false)? else {
                return Ok(Lookup::Missing);
            };
            let tx = db.transaction()?;
            let Some((origin, item, facts)) = rows::item(&tx, key)? else {
                return Ok(Lookup::Missing);
            };
            if facts.retention.expired_at(snapshot.now_ms) {
                return Ok(Lookup::Expired);
            }
            if !policies.admits(facts.class, facts.capture) {
                return Ok(Lookup::Missing);
            }
            let references = if facts.class == RecordClass::ChangeReport || item.is_multi_index() {
                imported_links(&tx, key, &facts, policies, snapshot.now_ms)?
            } else {
                Vec::new()
            };
            let cited_origins = rows::cited_origins(&tx, key.origin_scope, &facts)?;
            let locators = facts
                .locators
                .into_iter()
                .map(|locator| LocatorRead {
                    locator,
                    resolution: LocatorResolution::Unresolved {
                        source_reason: UnresolvedReason::IndexAbsent,
                    },
                })
                .collect();
            Ok(Lookup::Found(ReopenedItem {
                cited_origins,
                item,
                origin,
                locators,
                references,
                witness_verification: (key.kind == Kind::TrailEvent)
                    .then_some(WitnessVerification::ImportedUnverified),
            }))
        })
    }

    pub fn remove_import(&self, key: Key) -> Result<bool> {
        let Some((mut db, _pin)) = self.connect_archive(false)? else {
            return Ok(false);
        };
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let removed = rows::remove(&tx, key)?;
        tx.commit()?;
        Ok(removed)
    }
}

fn imported_links(
    db: &Connection,
    key: Key,
    facts: &ItemFacts,
    policies: Policies,
    now: u64,
) -> Result<Vec<ReportLink>> {
    facts
        .references
        .iter()
        .map(|reference| {
            let target = Key {
                id: reference.id,
                kind: Kind::Record,
                origin_scope: reference
                    .locator
                    .as_ref()
                    .map_or(key.origin_scope, |locator| locator.origin(key.origin_scope)),
            };
            let empty = |status| ReportLink {
                status,
                witnesses: Vec::new(),
            };
            if rows::removed(db, target)? {
                return Ok(empty(LinkStatus::Removed));
            }
            let Some((_, _, facts)) = rows::item(db, target)? else {
                return Ok(empty(LinkStatus::Missing));
            };
            if facts.class != reference.class
                || reference.locator.as_ref().is_some_and(|locator| {
                    let mut expected = locator.clone();
                    expected.origin_scope = None;
                    facts.locators.first() != Some(&expected)
                })
                || !policies.admits(facts.class, facts.capture)
            {
                return Ok(empty(LinkStatus::Missing));
            }
            if facts.retention.expired_at(now) {
                return Ok(empty(LinkStatus::Expired));
            }
            let mut witnesses = Vec::new();
            for id in facts.witnesses {
                let witness = Key {
                    id,
                    kind: Kind::TrailEvent,
                    ..target
                };
                if let Some((_, _, event)) = rows::item(db, witness)?
                    && !event.retention.expired_at(now)
                    && policies.admits(event.class, event.capture)
                    && let Some(observation) = event.witness
                {
                    witnesses.push(report::witness_facts(
                        id,
                        observation,
                        WitnessVerification::ImportedUnverified,
                    ));
                }
            }
            Ok(ReportLink {
                status: LinkStatus::Found,
                witnesses,
            })
        })
        .collect()
}

fn classify(
    db: Option<&Connection>,
    bundle: &Bundle,
    review: &ReviewBinding,
    policies: Policies,
    now: u64,
) -> Result<ImportReview> {
    let incoming_origins = bundle.manifest().origins.clone();
    let mut retained_origins = Vec::new();
    if let Some(db) = db {
        for origin in &incoming_origins {
            if let Some(retained) = rows::origin(db, origin.origin_scope)? {
                retained_origins.push(retained);
            }
        }
    }
    let items: Vec<ItemOutcome> = bundle
        .items()
        .map(|(item, facts)| {
            let key = item.key();
            let outcome = if !review.classes.contains(&facts.class) {
                Outcome::ClassNotSelected
            } else if db.map_or(Ok(false), |db| rows::removed(db, key))? {
                Outcome::Removed
            } else if facts.retention.expired_at(now) {
                Outcome::Expired
            } else if !policies.class(facts.class).enabled {
                Outcome::RecordingOff
            } else if !policies.admits(facts.class, facts.capture) {
                Outcome::CaptureRefused
            } else if let Some((_, retained, _)) = db.map_or(Ok(None), |db| rows::item(db, key))? {
                if retained.bytes()? == item.bytes()? {
                    Outcome::AlreadyImported
                } else {
                    Outcome::IdentityConflict
                }
            } else {
                Outcome::Imported
            };
            Ok(ItemOutcome {
                key,
                class: facts.class,
                capture: facts.capture,
                expires_at_ms: facts.retention.expires_at_ms,
                locators: facts.locators.len(),
                outcome,
            })
        })
        .collect::<Result<_>>()?;
    let mut capture_counts = CaptureCounts::default();
    for item in &items {
        if item.outcome == Outcome::CaptureRefused {
            capture_counts.excluded_by_capture += 1;
        } else if matches!(item.outcome, Outcome::Imported | Outcome::AlreadyImported) {
            capture_counts.count(item.capture);
        }
    }
    Ok(ImportReview {
        capture: policies.capture,
        capture_counts,
        incoming_origins,
        retained_origins,
        items,
        citation_omissions: bundle
            .omissions()
            .iter()
            .filter(|entry| review.classes.contains(&entry.class))
            .cloned()
            .collect(),
    })
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_v3;
