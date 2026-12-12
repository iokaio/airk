// SPDX-License-Identifier: Apache-2.0
//! Exact portable Workbench bundle encoding and validation.

pub mod owner;
mod payload;
mod v3;

pub use v3::{CitationOmission, OmittedCitation, OmittedItem};

use super::{
    Capture, MAX_EVENT_BYTES, MAX_JSON_INTEGER, MAX_RECORD_BYTES, RecordClass, Retention,
    SourceLocator, TrailEvent, WorkRecord, WorkbenchId, payload_digest, strict_json,
};
use crate::{
    identity::{Incarnation, Sha256Digest, framed_digest},
    index_catalog::{IndexId, SourceRootId, encoded_size},
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const SCHEMA: &str = "airk.workbench.transfer/3";
const MAX_CITATIONS: usize = 64;
pub const MAX_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_ITEMS: usize = 512;
const MAX_ROOTS: usize = 2048;
pub const MULTI_INDEX_EXPORT_MESSAGE: &str = "This item cites evidence in another index. Portable download is unavailable. Reopen it in its project to inspect the evidence.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    BundleLimit,
    BundleUnrecognized,
    UnsupportedBundleVersion,
    UnsupportedBundleV1,
    UnsupportedArchiveVersion,
    UnsupportedPayloadVersion,
    BundleMalformed,
    ManifestMismatch,
    DuplicateIdentity,
    PreviewChanged,
    DestinationProjectRequired,
    MultiIndexExportUnavailable,
}

impl Refusal {
    pub const fn diagnostic(self) -> &'static str {
        match self {
            Self::UnsupportedBundleV1 => {
                "unsupported_bundle_version: airk.workbench.transfer/1 is unsupported; supported format: airk.workbench.transfer/3"
            }
            Self::UnsupportedBundleVersion => {
                "unsupported_bundle_version: supported format: airk.workbench.transfer/3"
            }
            Self::UnsupportedArchiveVersion => {
                "unsupported_archive_version: supported format: airk.workbench.import-store/4. Preserve the earlier archive and import the original v3 bundle into a fresh archive."
            }
            other => other.code(),
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::BundleLimit => "bundle_limit",
            Self::BundleUnrecognized => "bundle_unrecognized",
            Self::UnsupportedBundleV1 | Self::UnsupportedBundleVersion => {
                "unsupported_bundle_version"
            }
            Self::UnsupportedArchiveVersion => "unsupported_archive_version",
            Self::UnsupportedPayloadVersion => "unsupported_payload_version",
            Self::BundleMalformed => "bundle_malformed",
            Self::ManifestMismatch => "manifest_mismatch",
            Self::DuplicateIdentity => "duplicate_identity",
            Self::PreviewChanged => "preview_changed",
            Self::DestinationProjectRequired => "destination_project_required",
            Self::MultiIndexExportUnavailable => "multi_index_export_unavailable",
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.diagnostic())
    }
}

impl std::error::Error for Refusal {}
type Checked<T> = Result<T, Refusal>;
impl From<serde_json::Error> for Refusal {
    fn from(_: serde_json::Error) -> Self {
        Self::BundleMalformed
    }
}
impl From<super::FormatRefusal> for Refusal {
    fn from(error: super::FormatRefusal) -> Self {
        match error {
            super::FormatRefusal::UnknownVersion => Self::UnsupportedPayloadVersion,
            _ => Self::BundleMalformed,
        }
    }
}

fn require(condition: bool, refusal: Refusal) -> Checked<()> {
    condition.then_some(()).ok_or(refusal)
}

pub fn raw_digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}

pub fn origin_scope(namespace: Incarnation, index: IndexId) -> Sha256Digest {
    framed_digest(
        b"airk.workbench.transfer-origin/1",
        &[namespace.as_bytes(), index.identity().as_bytes()],
    )
}

pub fn root_scope(origin: Sha256Digest, root: SourceRootId) -> Sha256Digest {
    framed_digest(
        b"airk.workbench.transfer-root/1",
        &[origin.as_bytes(), root.identity().as_bytes()],
    )
}

pub fn valid_label(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.trim() == s
        && !matches!(s, "." | "..")
        && !s
            .chars()
            .any(|c| matches!(c, '/' | '\\' | ':') || c.is_control())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Record,
    TrailEvent,
}

impl Kind {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Record => "record",
            Self::TrailEvent => "trail_event",
        }
    }
    pub const fn limit(self) -> usize {
        match self {
            Self::Record => MAX_RECORD_BYTES,
            Self::TrailEvent => MAX_EVENT_BYTES,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    pub origin_scope: Sha256Digest,
    pub kind: Kind,
    pub id: WorkbenchId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Root {
    pub root_scope: Sha256Digest,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub origin_scope: Sha256Digest,
    pub workspace: String,
    pub index: String,
    pub roots: Vec<Root>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub origin_scope: Sha256Digest,
    pub kind: Kind,
    pub class: RecordClass,
    pub id: WorkbenchId,
    pub bytes: usize,
    pub sha256: Sha256Digest,
}

impl Entry {
    pub fn key(&self) -> Key {
        Key {
            origin_scope: self.origin_scope,
            kind: self.kind,
            id: self.id,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub exported_at_ms: u64,
    pub classes: Vec<RecordClass>,
    pub origins: Vec<Origin>,
    pub entries: Vec<Entry>,
    omissions: Vec<OmittedItem>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Encoding {
    MultiIndex,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    origin_scope: Sha256Digest,
    kind: Kind,
    id: WorkbenchId,
    source_schema: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    encoding: Option<Encoding>,
    payload: Box<RawValue>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireBundle {
    schema: String,
    manifest: Manifest,
    manifest_sha256: Sha256Digest,
    items: Vec<Item>,
}

/// A bundle that has passed canonical encoding, size, integrity and payload validation.
pub struct Bundle {
    wire: WireBundle,
    facts: Vec<ItemFacts>,
}

#[derive(Clone, Debug)]
pub struct ItemFacts {
    pub class: RecordClass,
    pub capture: Option<Capture>,
    pub saved_at_ms: u64,
    pub retention: Retention,
    pub locators: Vec<PortableLocator>,
    pub references: Vec<PortableReference>,
    pub witnesses: Vec<WorkbenchId>,
    pub witness: Option<WitnessFacts>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortableLocator {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_scope: Option<Sha256Digest>,
    pub root_scope: Sha256Digest,
    pub publication: crate::identity::RevisionToken,
    pub source_relative_path: String,
    #[serde(deserialize_with = "super::nullable")]
    pub content_sha256: Option<Sha256Digest>,
    #[serde(deserialize_with = "super::nullable")]
    pub lines: Option<super::LineRange>,
}

impl PortableLocator {
    fn from_native(
        origin_scope: Option<Sha256Digest>,
        root_scope: Sha256Digest,
        native: &SourceLocator,
    ) -> Self {
        Self {
            origin_scope,
            root_scope,
            publication: native.publication,
            source_relative_path: native.source_relative_path.clone(),
            content_sha256: native.content_sha256,
            lines: native.lines,
        }
    }

    pub fn project(namespace: Incarnation, native: &SourceLocator) -> Self {
        let origin = origin_scope(namespace, native.index_id);
        Self::from_native(
            Some(origin),
            root_scope(origin, native.source_root_id),
            native,
        )
    }

    pub fn origin(&self, owner: Sha256Digest) -> Sha256Digest {
        self.origin_scope.unwrap_or(owner)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WitnessVerification {
    LocalAdmitted,
    ImportedUnverified,
}

impl Item {
    pub fn key(&self) -> Key {
        Key {
            origin_scope: self.origin_scope,
            kind: self.kind,
            id: self.id,
        }
    }

    pub fn payload(&self) -> &RawValue {
        &self.payload
    }

    pub fn bytes(&self) -> Checked<Vec<u8>> {
        encoded_size(self, self.kind.limit()).map_err(|_| Refusal::BundleLimit)?;
        Ok(serde_json::to_vec(self)?)
    }

    pub fn from_record(origin: Sha256Digest, row: &WorkRecord) -> Checked<Self> {
        Self::from_native(origin, Kind::Record, row.id, super::RECORD_SCHEMA, row)
    }

    pub fn from_event(origin: Sha256Digest, row: &TrailEvent) -> Checked<Self> {
        require(
            !row.has_foreign_evidence(),
            Refusal::MultiIndexExportUnavailable,
        )?;
        require(row.is_portable(), Refusal::UnsupportedPayloadVersion)?;
        Self::from_native(origin, Kind::TrailEvent, row.id, row.schema(), row)
    }

    fn from_native(
        origin: Sha256Digest,
        kind: Kind,
        id: WorkbenchId,
        schema: &str,
        row: &impl Serialize,
    ) -> Checked<Self> {
        Self::encode_native(origin, kind, id, schema, row, None)
    }

    pub fn from_project_record(namespace: Incarnation, row: &WorkRecord) -> Checked<Self> {
        let owner = origin_scope(namespace, row.index_id);
        if !row.is_multi_index_disposition() {
            return Self::from_record(owner, row);
        }
        Self::encode_native(
            owner,
            Kind::Record,
            row.id,
            super::RECORD_SCHEMA,
            row,
            Some(namespace),
        )
    }

    pub fn from_project_event(namespace: Incarnation, row: &TrailEvent) -> Checked<Self> {
        let owner = origin_scope(namespace, row.index_id);
        if !row.has_foreign_evidence() {
            return Self::from_event(owner, row);
        }
        require(
            row.schema() == super::TRAIL_SCHEMA,
            Refusal::UnsupportedPayloadVersion,
        )?;
        Self::encode_native(
            owner,
            Kind::TrailEvent,
            row.id,
            super::TRAIL_SCHEMA,
            row,
            Some(namespace),
        )
    }

    fn encode_native(
        origin: Sha256Digest,
        kind: Kind,
        id: WorkbenchId,
        schema: &str,
        row: &impl Serialize,
        namespace: Option<Incarnation>,
    ) -> Checked<Self> {
        let payload = payload::from_native(
            &serde_json::to_string(row)?,
            kind,
            |locator| {
                Ok(namespace.map_or_else(
                    || {
                        PortableLocator::from_native(
                            None,
                            root_scope(origin, locator.source_root_id),
                            locator,
                        )
                    },
                    |namespace| PortableLocator::project(namespace, locator),
                ))
            },
            // Decision 88 rows are never foreign evidence; their root belongs
            // to the owning origin.
            |root| {
                require(namespace.is_none(), Refusal::BundleMalformed)?;
                Ok(root_scope(origin, root))
            },
        )?;
        Ok(Self {
            origin_scope: origin,
            kind,
            id,
            source_schema: schema.into(),
            encoding: namespace.map(|_| Encoding::MultiIndex),
            payload,
        })
    }

    pub fn is_multi_index(&self) -> bool {
        self.encoding.is_some()
    }

    fn inspect(&self) -> Checked<ItemFacts> {
        payload::inspect(self)
    }

    pub fn decode_stored(bytes: &[u8]) -> Checked<(Self, ItemFacts)> {
        require(bytes.len() <= MAX_RECORD_BYTES, Refusal::BundleLimit)?;
        check_depth(bytes)?;
        strict_json::require_unique_keys(bytes)?;
        let item: Self = serde_json::from_slice(bytes)?;
        require(item.bytes()? == bytes, Refusal::BundleMalformed)?;
        let facts = item.inspect()?;
        Ok((item, facts))
    }
}

impl Bundle {
    pub fn decode(bytes: &[u8]) -> Checked<Self> {
        require(bytes.len() <= MAX_BYTES, Refusal::BundleLimit)?;
        check_depth(bytes)?;
        #[derive(Deserialize)]
        struct Header {
            schema: String,
        }
        if let Err(super::FormatRefusal::DuplicateKey) = strict_json::require_unique_keys(bytes) {
            return Err(Refusal::BundleMalformed);
        }
        let header: Header =
            serde_json::from_slice(bytes).map_err(|_| Refusal::BundleUnrecognized)?;
        if header.schema != SCHEMA {
            return Err(if header.schema == "airk.workbench.transfer/1" {
                Refusal::UnsupportedBundleV1
            } else if header.schema.starts_with("airk.workbench.transfer/") {
                Refusal::UnsupportedBundleVersion
            } else {
                Refusal::BundleUnrecognized
            });
        }
        let wire: WireBundle = serde_json::from_slice(bytes)?;
        Self::validate(&wire)?;
        let expected = serde_json::to_vec(&wire)?;
        require(
            bytes.strip_suffix(b"\n").unwrap_or(bytes) == expected,
            Refusal::BundleMalformed,
        )?;
        let facts = Self::inspect(&wire)?;
        Ok(Self { wire, facts })
    }

    pub fn build(
        exported_at_ms: u64,
        classes: Vec<RecordClass>,
        origins: Vec<Origin>,
        items: Vec<Item>,
    ) -> Checked<Self> {
        Self::build_with_omissions(exported_at_ms, classes, origins, items, Vec::new())
    }

    pub fn build_with_omissions(
        exported_at_ms: u64,
        mut classes: Vec<RecordClass>,
        origins: Vec<Origin>,
        mut items: Vec<Item>,
        mut omissions: Vec<OmittedItem>,
    ) -> Checked<Self> {
        require(
            items.len().saturating_add(omissions.len()) <= MAX_ITEMS && origins.len() <= MAX_ITEMS,
            Refusal::BundleLimit,
        )?;
        classes.sort_by_key(|class| class.code());
        items.sort_by_key(Item::key);
        omissions.sort_by_key(OmittedItem::key);
        let mut origins: BTreeMap<_, _> = origins
            .into_iter()
            .map(|origin| (origin.origin_scope, origin))
            .collect();
        let mut used = BTreeMap::<_, BTreeSet<_>>::new();
        let mut entries = Vec::with_capacity(items.len());
        for item in &items {
            let facts = item.inspect()?;
            v3::mark_used(&mut used, item.origin_scope, &facts.locators);
            let bytes = item.bytes()?;
            entries.push(Entry {
                origin_scope: item.origin_scope,
                kind: item.kind,
                class: facts.class,
                id: item.id,
                bytes: bytes.len(),
                sha256: raw_digest(&bytes),
            });
        }
        for omission in &omissions {
            omission.mark_used(&mut used)?;
        }
        origins.retain(|key, origin| {
            let Some(roots) = used.get(key) else {
                return false;
            };
            origin.roots.retain(|root| roots.contains(&root.root_scope));
            origin.roots.sort_by_key(|root| root.root_scope);
            true
        });
        let manifest = Manifest {
            exported_at_ms,
            classes,
            origins: origins.into_values().collect(),
            entries,
            omissions,
        };
        let manifest_sha256 = payload_digest(SCHEMA, &serde_json::to_vec(&manifest)?);
        let wire = WireBundle {
            schema: SCHEMA.into(),
            manifest,
            manifest_sha256,
            items,
        };
        encoded_size(&wire, MAX_BYTES).map_err(|_| Refusal::BundleLimit)?;
        Self::validate(&wire)?;
        let facts = Self::inspect(&wire)?;
        Ok(Self { wire, facts })
    }

    fn validate(wire: &WireBundle) -> Checked<()> {
        let manifest = &wire.manifest;
        let omissions = &manifest.omissions;
        require(
            wire.items.len().saturating_add(omissions.len()) <= MAX_ITEMS
                && manifest.entries.len() <= MAX_ITEMS
                && manifest.origins.len() <= MAX_ITEMS
                && manifest
                    .origins
                    .iter()
                    .map(|origin| origin.roots.len())
                    .sum::<usize>()
                    <= MAX_ROOTS,
            Refusal::BundleLimit,
        )?;
        require(
            manifest.exported_at_ms <= MAX_JSON_INTEGER && valid_classes(&manifest.classes),
            Refusal::BundleMalformed,
        )?;
        require(
            manifest.entries.len() == wire.items.len(),
            Refusal::ManifestMismatch,
        )?;
        for (entry, item) in manifest.entries.iter().zip(&wire.items) {
            let bytes = item.bytes()?;
            require(
                entry.key() == item.key()
                    && manifest.classes.contains(&entry.class)
                    && entry.bytes == bytes.len()
                    && entry.sha256 == raw_digest(&bytes),
                Refusal::ManifestMismatch,
            )?;
        }
        let mut distinct = BTreeSet::new();
        require(
            wire.items
                .iter()
                .map(Item::key)
                .chain(omissions.iter().map(OmittedItem::key))
                .all(|key| distinct.insert(key)),
            Refusal::DuplicateIdentity,
        )?;
        for pair in wire.items.windows(2) {
            require(pair[0].key() < pair[1].key(), Refusal::BundleMalformed)?;
        }
        require(
            omissions
                .windows(2)
                .all(|pair| pair[0].key() < pair[1].key())
                && omissions
                    .iter()
                    .all(|entry| manifest.classes.contains(&entry.class)),
            Refusal::BundleMalformed,
        )?;
        require(
            wire.manifest_sha256 == payload_digest(&wire.schema, &serde_json::to_vec(manifest)?),
            Refusal::ManifestMismatch,
        )
    }

    fn inspect(wire: &WireBundle) -> Checked<Vec<ItemFacts>> {
        let mut roots = BTreeMap::new();
        let mut previous = None;
        for origin in &wire.manifest.origins {
            require(
                previous.is_none_or(|key| key < origin.origin_scope)
                    && valid_label(&origin.workspace)
                    && valid_label(&origin.index),
                Refusal::BundleMalformed,
            )?;
            previous = Some(origin.origin_scope);
            require(
                origin
                    .roots
                    .windows(2)
                    .all(|pair| pair[0].root_scope < pair[1].root_scope)
                    && origin.roots.iter().all(|root| valid_label(&root.name)),
                Refusal::BundleMalformed,
            )?;
            roots.insert(
                origin.origin_scope,
                origin.roots.iter().map(|root| root.root_scope).collect(),
            );
        }
        let mut used = BTreeMap::<_, BTreeSet<_>>::new();
        let facts = wire
            .items
            .iter()
            .zip(&wire.manifest.entries)
            .map(|(item, entry)| {
                let facts = item.inspect()?;
                require(facts.class == entry.class, Refusal::ManifestMismatch)?;
                require(
                    facts.saved_at_ms <= wire.manifest.exported_at_ms,
                    Refusal::BundleMalformed,
                )?;
                v3::mark_used(&mut used, item.origin_scope, &facts.locators);
                Ok(facts)
            })
            .collect::<Checked<Vec<_>>>()?;
        for omission in &wire.manifest.omissions {
            omission.mark_used(&mut used)?;
        }
        require(used == roots, Refusal::ManifestMismatch)?;
        Ok(facts)
    }

    pub fn schema(&self) -> &str {
        &self.wire.schema
    }
    pub fn manifest(&self) -> &Manifest {
        &self.wire.manifest
    }
    pub fn omissions(&self) -> &[OmittedItem] {
        &self.wire.manifest.omissions
    }
    pub fn digest(&self) -> Sha256Digest {
        self.wire.manifest_sha256
    }
    pub fn items(&self) -> impl Iterator<Item = (&Item, &ItemFacts)> {
        self.wire.items.iter().zip(&self.facts)
    }
    pub fn encode(&self) -> Checked<Vec<u8>> {
        Ok(serde_json::to_vec(&self.wire)?)
    }
}

pub fn valid_classes(classes: &[RecordClass]) -> bool {
    !classes.is_empty()
        && classes
            .windows(2)
            .all(|pair| pair[0].code() < pair[1].code())
}

fn check_depth(bytes: &[u8]) -> Checked<()> {
    let (mut quoted, mut escaped, mut depth) = (false, false, 0u32);
    for &byte in bytes {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
            continue;
        }
        match byte {
            b'"' => quoted = true,
            b'{' | b'[' => {
                depth += 1;
                require(depth <= 32, Refusal::BundleLimit)?;
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct PortableReference {
    pub class: RecordClass,
    pub id: WorkbenchId,
    pub locator: Option<PortableLocator>,
}

#[derive(Clone, Debug)]
pub struct WitnessFacts {
    pub status: super::Status,
    pub witness: super::Witness,
    pub termination: Option<crate::agent_assist::receipt::Termination>,
    pub output: Option<super::AssertionOutcome>,
}

impl WitnessFacts {
    pub fn from_event(row: &TrailEvent) -> Self {
        Self {
            status: row.status,
            witness: row.witness.clone(),
            termination: match &row.event {
                super::Observation::CommandExit { termination, .. } => Some(*termination),
                _ => None,
            },
            output: match row.event {
                super::Observation::OutputAssertion { outcome, .. } => Some(outcome),
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests;
