// SPDX-License-Identifier: Apache-2.0
//! Complete bounded index-setup wire contracts. These describe native metadata
//! operations; syntax, IDs and reported digests never establish filesystem proof.
use crate::{
    catalog_management::{MAX_RECEIPT_BYTES, catalog_operation_id},
    generated_files::{FolderPlace, GeneratedFilesChoices, GeneratedFilesDefault, RULE},
    identity::{Incarnation, Sha256Digest, framed_digest},
    index_catalog::{
        CatalogRevision, DenyId, IndexId, MAX_SOURCE_ROOTS, PathScope, SourceRootId, encoded_size,
        label, relative_path,
    },
    service_configuration::{ConfigurationRequest, ProjectConfiguration},
    service_records::{ProjectBinding, ProjectRegistration, RequestKey},
    size_exclusions::SizeExclusion,
    source_policy::{
        DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot, validate_root_path,
    },
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// User choices for native review. Canonical bindings and index/source IDs are
/// assigned by the native service, never inferred by an Explorer form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexSetupSelection {
    pub key: RequestKey,
    pub expected_catalog_revision: CatalogRevision,
    pub name: String,
    pub primary_root: String,
    pub data_root: String,
    pub collection: String,
    pub additional_roots: Vec<SetupAdditionalRoot>,
    pub setup_watch: bool,
    /// Parts of the sources that are never indexed. Left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclusions: Vec<SetupExclusionSelection>,
    /// What the user chose about generated files. Left out without a choice: a
    /// new index then leaves them all out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_files: Option<SetupGeneratedFilesSelection>,
}

/// Whether a new index leaves generated files out, and what it keeps of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupGeneratedFilesSelection {
    pub on: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<SetupKeptSelection>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupKeptSelection {
    /// The alias of an additional root, or null for the primary root.
    pub root: Option<String>,
    pub place: FolderPlace,
}

/// The exclusions of one setup.
pub const MAX_SETUP_EXCLUSIONS: usize = 64;

/// One path that the user excludes. It names one file or one directory with
/// everything in it. It is literal: no wildcard has a meaning.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupExclusionSelection {
    /// The alias of an additional root, or null for the primary root.
    pub root: Option<String>,
    pub kind: PathScope,
    /// Relative to that root, with `/` between its parts.
    pub path: String,
}

/// The user's choice of another storage folder for the index of one folder. The
/// service takes the sources, the name, the exclusions and watching from the
/// index as it is, and answers with an ordinary setup draft.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexMoveSelection {
    pub key: RequestKey,
    pub expected_catalog_revision: CatalogRevision,
    pub index_id: IndexId,
    pub data_root: String,
}
impl IndexMoveSelection {
    pub fn validate(&self) -> Result<()> {
        validate_root_path(&self.data_root)?;
        ensure!(
            self.data_root.len() <= 4096 && !self.data_root.chars().any(char::is_control),
            "invalid setup path"
        );
        Ok(())
    }
}

/// The index that a setup moves, at the revisions that were reviewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupMove {
    pub index_id: IndexId,
    /// The registration of its present storage.
    pub from: ProjectBinding,
    pub definition_revision: CatalogRevision,
    pub source_revision: CatalogRevision,
}

/// What an index that moves takes along of its rule for generated files. The
/// service reads it from the index in the transaction that reserves the move, so
/// no request names it and no reply asks the user to confirm it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MovedGeneratedFiles {
    /// The default in its present storage. Left out if AIRK only suggests to
    /// leave generated files out of this index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<GeneratedFilesDefault>,
    /// What the user chose, as the source policy holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choices: Option<GeneratedFilesChoices>,
}
impl MovedGeneratedFiles {
    /// `None` if there is nothing to take along.
    pub fn of(
        default: Option<GeneratedFilesDefault>,
        choices: Option<GeneratedFilesChoices>,
    ) -> Option<Self> {
        (default.is_some() || choices.is_some()).then_some(Self { default, choices })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupAdditionalRoot {
    pub alias: String,
    pub path: String,
}

impl IndexSetupSelection {
    /// The shape of the request. The service reports the exclusions itself,
    /// each with its own refusal.
    pub fn validate(&self) -> Result<()> {
        label(&self.name)?;
        ensure!(
            self.additional_roots.len() < MAX_SOURCE_ROOTS,
            "too many setup roots"
        );
        for path in std::iter::once(&self.primary_root)
            .chain(std::iter::once(&self.data_root))
            .chain(self.additional_roots.iter().map(|root| &root.path))
        {
            validate_root_path(path)?;
            ensure!(
                path.len() <= 4096 && !path.chars().any(char::is_control),
                "invalid setup path"
            );
        }
        ensure!(
            !self.collection.is_empty() && self.collection.len() <= 255,
            "invalid setup collection"
        );
        encoded_size(self, MAX_RECEIPT_BYTES)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupStorageAction {
    CreateMissingLeaf,
    ClaimExistingEmptyStorage,
    ReuseOwnedStorage,
    ResumeReservedStorageClaim,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexSetupDraft {
    pub schema: u32,
    pub request: IndexSetupRequest,
    pub storage_action: SetupStorageAction,
    pub review_digest: Sha256Digest,
}
impl IndexSetupDraft {
    pub fn new(
        request: IndexSetupRequest,
        storage_action: SetupStorageAction,
        review_digest: Sha256Digest,
    ) -> Result<Self> {
        request.validate()?;
        let draft = Self {
            schema: 1,
            request,
            storage_action,
            review_digest,
        };
        encoded_size(&draft, MAX_RECEIPT_BYTES)?;
        Ok(draft)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.schema == 1, "unsupported setup review schema");
        self.request.validate()?;
        encoded_size(self, MAX_RECEIPT_BYTES)?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupSource {
    pub canonical_path: String,
    pub aliases: Vec<String>,
    pub owner: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexSetupRequest {
    pub caller: Incarnation,
    pub key: RequestKey,
    pub expected_catalog_revision: CatalogRevision,
    pub name: String,
    pub registration: ProjectRegistration,
    /// Planned canonical metadata, not evidence of filesystem preparation.
    pub sources: Vec<SetupSource>,
    pub setup_watch: bool,
    /// Sorted by source, path and kind, without repeats. Left out when empty,
    /// so that the identity of a request without exclusions stays the same.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclusions: Vec<SetupExclusion>,
    /// Present when an existing index gets this storage. Left out for a new
    /// folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moves: Option<SetupMove>,
    /// The reviewed choice about generated files. Left out if a new index leaves
    /// them all out, so that such a request keeps its identity, and for an index
    /// that moves, which takes its own choice along.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_files: Option<SetupGeneratedFiles>,
}

/// The choice with the rule that the user saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupGeneratedFiles {
    pub rule: u32,
    pub on: bool,
    /// Sorted, without repeats.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<SetupKept>,
}

/// A place that a new index keeps, in the spelling of its source.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupKept {
    /// The canonical path of the source.
    pub source: String,
    pub place: FolderPlace,
}

impl SetupGeneratedFiles {
    /// `None` if the user chose nothing else than AIRK does by itself.
    pub fn chosen(on: bool, mut kept: Vec<SetupKept>) -> Option<Self> {
        kept.sort();
        kept.dedup();
        (!on || !kept.is_empty()).then_some(Self {
            rule: RULE,
            on,
            kept,
        })
    }

    /// The choices that the source policy starts with. `id` finds a source folder
    /// by its canonical path.
    fn choices(&self, id: impl Fn(&str) -> Option<SourceRootId>) -> Result<GeneratedFilesChoices> {
        let mut kept = self
            .kept
            .iter()
            .map(|kept| {
                let root = id(&kept.source).context("a kept folder names an unknown source")?;
                Ok(kept.place.clone().in_root(root))
            })
            .collect::<Result<Vec<_>>>()?;
        kept.sort();
        let choices = GeneratedFilesChoices {
            rule: self.rule,
            on: self.on,
            kept,
        };
        choices.validate()?;
        Ok(choices)
    }

    fn validate(&self, sources: &[SetupSource]) -> Result<()> {
        ensure!(
            !self.on || !self.kept.is_empty(),
            "a choice about generated files changes nothing"
        );
        ensure!(
            self.kept.windows(2).all(|pair| pair[0] < pair[1]),
            "kept folders are not in their canonical order"
        );
        // The IDs only tell the sources apart here.
        self.choices(|path| {
            let position = sources
                .iter()
                .position(|source| source.canonical_path == path)?;
            Some(SourceRootId::from_identity(Incarnation::from_bytes(
                [u8::try_from(position).ok()?; 16],
            )))
        })?;
        Ok(())
    }
}

/// A reviewed exclusion in the spelling of its source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupExclusion {
    /// The canonical path of the source.
    pub source: String,
    pub kind: PathScope,
    pub path: String,
    /// The exclusion is one that AIRK made for the size of the folder. Only an
    /// index that moves brings it along; no other request can set it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<SizeExclusion>,
}

/// A folder that a new index excludes and that AIRK cannot follow to another
/// name (Decision 210). It repeats the source and the path of its exclusion in
/// the reviewed request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UntrackedSetupFolder {
    /// The canonical path of the source.
    pub source: String,
    pub path: String,
}

impl SetupExclusion {
    fn order(&self) -> (&str, &str, PathScope) {
        (&self.source, &self.path, self.kind)
    }
}

/// The one stored form of a set of exclusions.
pub fn canonical_setup_exclusions(mut exclusions: Vec<SetupExclusion>) -> Vec<SetupExclusion> {
    exclusions.sort_by(|a, b| a.order().cmp(&b.order()));
    exclusions.dedup();
    exclusions
}

fn validate_setup_exclusions(sources: &[SetupSource], exclusions: &[SetupExclusion]) -> Result<()> {
    ensure!(
        exclusions.len() <= MAX_SETUP_EXCLUSIONS,
        "too many setup exclusions"
    );
    ensure!(
        exclusions
            .windows(2)
            .all(|pair| pair[0].order() < pair[1].order()),
        "setup exclusions are not in their canonical order"
    );
    for exclusion in exclusions {
        relative_path(&exclusion.path, false)?;
        ensure!(
            sources
                .iter()
                .any(|source| source.canonical_path == exclusion.source),
            "setup exclusion names an unknown source"
        );
    }
    Ok(())
}

pub fn validate_setup_sources(
    registration: &ProjectRegistration,
    sources: &[SetupSource],
) -> Result<()> {
    ensure!(
        !sources.is_empty() && sources.len() <= MAX_SOURCE_ROOTS,
        "invalid setup source capacity"
    );
    let mut paths = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    let mut owners = 0;
    for source in sources {
        validate_root_path(&source.canonical_path)?;
        ensure!(
            source.canonical_path.len() <= 4096
                && !source.canonical_path.chars().any(char::is_control)
                && paths.insert(&source.canonical_path),
            "invalid or duplicate setup source path"
        );
        ensure!(
            source.owner == (source.canonical_path == registration.root),
            "setup source owner disagrees with registration"
        );
        owners += usize::from(source.owner);
        ensure!(
            if source.owner {
                source.aliases.is_empty()
            } else {
                source.aliases.len() == 1
            },
            "native setup requires no primary alias and exactly one alias per additional root"
        );
        for alias in &source.aliases {
            ensure!(
                !alias.is_empty()
                    && alias.len() <= 64
                    && alias
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
                    && aliases.insert(alias),
                "invalid or duplicate setup source alias"
            );
        }
    }
    ensure!(
        owners == 1 && aliases.len() <= 16,
        "setup requires one primary root and bounded aliases"
    );
    Ok(())
}

pub fn canonical_setup_sources(sources: &[SetupSource]) -> Result<Vec<SetupSource>> {
    ensure!(
        sources.len() <= MAX_SOURCE_ROOTS
            && sources.iter().all(|source| source.aliases.len() <= 16),
        "setup source canonicalization capacity exceeded"
    );
    encoded_size(&sources, MAX_RECEIPT_BYTES)?;
    let mut sources = sources.to_vec();
    for source in &mut sources {
        source.aliases.sort();
    }
    sources.sort_by(|a, b| a.canonical_path.cmp(&b.canonical_path));
    Ok(sources)
}

impl IndexSetupRequest {
    pub fn validate(&self) -> Result<()> {
        self.registration.validate()?;
        validate_root_path(&self.registration.root)?;
        validate_root_path(&self.registration.data_root)?;
        label(&self.name)?;
        ensure!(
            self.key.epoch <= i64::MAX as u64,
            "invalid setup request epoch"
        );
        validate_setup_sources(&self.registration, &self.sources)?;
        validate_setup_exclusions(&self.sources, &self.exclusions)?;
        ensure!(
            self.moves.is_some()
                || self
                    .exclusions
                    .iter()
                    .all(|exclusion| exclusion.size.is_none()),
            "only an index that moves brings size exclusions along"
        );
        if let Some(chosen) = &self.generated_files {
            ensure!(
                self.moves.is_none(),
                "an index that moves keeps its choice about generated files"
            );
            chosen.validate(&self.sources)?;
        }
        ensure!(
            self.moves
                .is_none_or(|moves| moves.from != self.registration.binding),
            "an index moves to other storage"
        );
        encoded_size(self, MAX_RECEIPT_BYTES)?;
        Ok(())
    }
    pub fn identity(&self) -> Result<Sha256Digest> {
        self.validate()?;
        Ok(framed_digest(
            b"airk/catalog-index-setup-request/1",
            &[&serde_json::to_vec(self)?],
        ))
    }
    /// The source revision that the setup starts from.
    pub fn starting_source_revision(&self) -> CatalogRevision {
        self.moves
            .map_or(CatalogRevision::INITIAL, |moves| moves.source_revision)
    }
}

fn identity(domain: &[u8], parts: &[&[u8]]) -> Result<Incarnation> {
    framed_digest(domain, parts).to_string()[..32].parse()
}
pub fn setup_index_id(request: &IndexSetupRequest) -> Result<IndexId> {
    request.validate()?;
    if let Some(moves) = request.moves {
        return Ok(moves.index_id);
    }
    Ok(IndexId::from_identity(identity(
        b"airk/catalog-index-setup-identity/1",
        &[
            request.key.namespace.as_bytes(),
            catalog_operation_id(request.caller, &request.key)?.as_bytes(),
        ],
    )?))
}
/// The source IDs of a new folder. A move keeps the IDs that its index has, so
/// only the registry knows them.
pub fn setup_source_ids(request: &IndexSetupRequest) -> Result<Vec<SourceRootId>> {
    request.validate()?;
    ensure!(request.moves.is_none(), "a move keeps its source IDs");
    let index = setup_index_id(request)?.to_string();
    request
        .sources
        .iter()
        .map(|source| {
            Ok(SourceRootId::from_identity(identity(
                b"airk/catalog-index-setup-source/1",
                &[index.as_bytes(), source.canonical_path.as_bytes()],
            )?))
        })
        .collect()
}

/// The source policy that a setup starts with, if it has exclusions or a choice
/// about generated files. `choices` are those of the index that it moves. The
/// service writes
/// it in the transaction that completes the setup, so no index job can read an
/// excluded file first. `ids` are the source IDs of the receipt, in the order of
/// the request's sources.
pub fn setup_policy(
    request: &IndexSetupRequest,
    ids: &[SourceRootId],
    choices: Option<&GeneratedFilesChoices>,
) -> Result<Option<SourcePolicy>> {
    request.validate()?;
    ensure!(
        ids.len() == request.sources.len(),
        "setup source IDs differ"
    );
    let chosen = request
        .generated_files
        .as_ref()
        .map(|chosen| {
            chosen.choices(|path| {
                let mut sources = request.sources.iter().zip(ids);
                sources.find_map(|(source, id)| (source.canonical_path == path).then_some(*id))
            })
        })
        .transpose()?;
    ensure!(
        chosen.is_none() || choices.is_none(),
        "two choices about generated files"
    );
    let choices = chosen.or_else(|| choices.cloned());
    if request.exclusions.is_empty() && choices.is_none() {
        return Ok(None);
    }
    let index = setup_index_id(request)?;
    let mut roots = request
        .sources
        .iter()
        .zip(ids)
        .map(|(source, id)| SourceRoot {
            id: *id,
            canonical_path: source.canonical_path.clone(),
            aliases: source.aliases.clone(),
            owner: source.owner,
        })
        .collect::<Vec<_>>();
    roots.sort_by_key(|root| root.id);
    let denies = request
        .exclusions
        .iter()
        .map(|exclusion| {
            let source_root_id = roots
                .iter()
                .find(|root| root.canonical_path == exclusion.source)
                .context("setup exclusion names an unknown source")?
                .id;
            Ok(DenyRule {
                source_root_id,
                kind: exclusion.kind,
                path: exclusion.path.clone(),
                rule_id: DenyId::from_identity(identity(
                    b"airk/catalog-index-setup-exclusion/1",
                    &[
                        index.to_string().as_bytes(),
                        source_root_id.to_string().as_bytes(),
                        &serde_json::to_vec(&exclusion.kind)?,
                        exclusion.path.as_bytes(),
                    ],
                )?),
                reason: if exclusion.size.is_some() {
                    DenyReason::Size
                } else {
                    DenyReason::Trim
                },
                created_epoch: CatalogRevision::INITIAL,
                size: exclusion.size,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let policy = SourcePolicy {
        schema: POLICY_SCHEMA.into(),
        index_id: index,
        owner_binding: request.registration.binding,
        namespace: "collections-1.4".into(),
        collection: request.registration.collection.clone(),
        epoch: CatalogRevision::INITIAL,
        roots,
        positive_includes: None,
        denies,
        generated_files: choices,
    };
    policy.validate()?;
    Ok(Some(policy))
}

/// The one job that applies the first policy. None without one. It fails when
/// the policy is larger than a job may be.
pub fn setup_policy_configuration(
    request: &IndexSetupRequest,
    ids: &[SourceRootId],
    choices: Option<&GeneratedFilesChoices>,
    incarnation: Incarnation,
    settings: Sha256Digest,
) -> Result<Option<ConfigurationRequest>> {
    let Some(policy) = setup_policy(request, ids, choices)? else {
        return Ok(None);
    };
    let configuration = ConfigurationRequest {
        prepare: false,
        incarnation,
        settings,
        configuration: ProjectConfiguration::ApplySourcePolicy {
            policy: Box::new(policy),
            operation_id: catalog_operation_id(request.caller, &request.key)?,
        },
    };
    configuration.validate()?;
    Ok(Some(configuration))
}

/// The policy job and the largest receipt have fixed budgets. Long paths can
/// use them up with fewer exclusions than the count allows. `moved` are the
/// source IDs that an index keeps when it moves, and `generated_files` is what
/// it takes along.
pub fn setup_exclusions_fit(
    request: &IndexSetupRequest,
    moved: Option<&[SourceRootId]>,
    generated_files: Option<&MovedGeneratedFiles>,
) -> Result<()> {
    let choices = generated_files.and_then(|moved| moved.choices.as_ref());
    if request.exclusions.is_empty() && request.generated_files.is_none() && choices.is_none() {
        return Ok(());
    }
    encoded_size(&(request, choices), MAX_RECEIPT_BYTES - 2048)?;
    let ids = moved.map_or_else(|| setup_source_ids(request), |ids| Ok(ids.to_vec()))?;
    setup_policy_configuration(
        request,
        &ids,
        choices,
        Incarnation::from_bytes([255; 16]),
        Sha256Digest::from_bytes([255; 32]),
    )?;
    Ok(())
}

/// So many bytes a later storage path can take beyond the present one.
const LONGER_STORAGE: usize = 1024;

/// An index that can be saved can also move. The receipt of a move names the
/// sources, the exclusions and the kept places of the index, so places that a
/// job could still carry can be too many for it. `request` has the sources and
/// the exclusions of the index. It is not the fault of the places if the index
/// could not move without them either.
pub fn kept_places_can_move(
    request: &IndexSetupRequest,
    choices: &GeneratedFilesChoices,
) -> Result<()> {
    let mut moved = request.clone();
    moved.generated_files = None;
    moved.moves = Some(SetupMove {
        index_id: IndexId::from_identity(Incarnation::from_bytes([255; 16])),
        from: request.registration.binding,
        definition_revision: request.expected_catalog_revision,
        source_revision: request.expected_catalog_revision,
    });
    let fits = |choices: Option<&GeneratedFilesChoices>| {
        encoded_size(
            &(&moved, choices),
            MAX_RECEIPT_BYTES - 2048 - LONGER_STORAGE,
        )
    };
    match fits(Some(choices)) {
        Err(error) if fits(None).is_ok() => Err(error),
        _ => Ok(()),
    }
}

/// What a completed setup records about its source policy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupPolicyAdmission {
    pub job: Sha256Digest,
    pub policy_digest: Sha256Digest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupPreparationReview {
    pub expected_catalog_revision: CatalogRevision,
    pub expected_source_revision: CatalogRevision,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparationEvidence {
    pub digest: Sha256Digest,
    pub storage_identity: Sha256Digest,
    pub source_configuration_digest: Sha256Digest,
    pub review: SetupPreparationReview,
    /// Native saved-evidence intent. Ordinary setup cannot complete this
    /// reservation or enqueue its background work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_adoption: Option<Sha256Digest>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupStage {
    Reserved,
    Prepared,
    Ready,
}
impl SetupStage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reserved => "reserved",
            Self::Prepared => "prepared",
            Self::Ready => "ready",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupCompletion {
    pub prepared_digest: Sha256Digest,
    pub expected_catalog_revision: CatalogRevision,
    pub expected_source_revision: CatalogRevision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_adoption: Option<crate::catalog_legacy_adoption::LegacyAdoptionPublication>,
    /// The first source policy. Left out without exclusions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclusions: Option<SetupPolicyAdmission>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexSetupReceipt {
    pub schema: u32,
    pub operation_id: Incarnation,
    pub request: IndexSetupRequest,
    pub request_digest: Sha256Digest,
    pub index_id: IndexId,
    /// Same order as request.sources. Native identity never comes from the UI.
    pub source_ids: Vec<SourceRootId>,
    pub stage: SetupStage,
    pub catalog_revision: CatalogRevision,
    pub source_revision: CatalogRevision,
    pub preparation: Option<PreparationEvidence>,
    pub completion: Option<SetupCompletion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_adoption: Option<Sha256Digest>,
    /// Only an index that moves has this, and only if there is something.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_files: Option<MovedGeneratedFiles>,
}
impl IndexSetupReceipt {
    /// What the user of an index that moves chose about generated files.
    pub fn generated_files_choices(&self) -> Option<&GeneratedFilesChoices> {
        self.generated_files.as_ref()?.choices.as_ref()
    }
    /// The first source policy of this setup.
    pub fn policy(&self) -> Result<Option<SourcePolicy>> {
        setup_policy(
            &self.request,
            &self.source_ids,
            self.generated_files_choices(),
        )
    }
    /// The job that applies it.
    pub fn policy_configuration(
        &self,
        incarnation: Incarnation,
        settings: Sha256Digest,
    ) -> Result<Option<ConfigurationRequest>> {
        setup_policy_configuration(
            &self.request,
            &self.source_ids,
            self.generated_files_choices(),
            incarnation,
            settings,
        )
    }
    pub fn validate(&self) -> Result<()> {
        self.request.validate()?;
        ensure!(
            self.schema == 1
                && self.request.identity()? == self.request_digest
                && catalog_operation_id(self.request.caller, &self.request.key)?
                    == self.operation_id
                && setup_index_id(&self.request)? == self.index_id
                && if self.request.moves.is_none() {
                    setup_source_ids(&self.request)? == self.source_ids
                } else {
                    self.source_ids.len() == self.request.sources.len()
                        && self.source_ids.iter().collect::<BTreeSet<_>>().len()
                            == self.source_ids.len()
                },
            "setup receipt identity conflict"
        );
        let starting_revision = self.request.starting_source_revision();
        ensure!(
            match self.stage {
                SetupStage::Reserved => self.preparation.is_none() && self.completion.is_none(),
                SetupStage::Prepared => self.preparation.is_some() && self.completion.is_none(),
                SetupStage::Ready => self
                    .preparation
                    .as_ref()
                    .zip(self.completion.as_ref())
                    .is_some_and(|(prepared, completion)| prepared.digest
                        == completion.prepared_digest
                        && completion.expected_source_revision == starting_revision),
            },
            "invalid setup receipt stage"
        );
        ensure!(
            (self.request.exclusions.is_empty()
                && self.request.generated_files.is_none()
                && self.request.moves.is_none())
                || self.legacy_adoption.is_none(),
            "a legacy adoption cannot add exclusions, choose about generated files or move an index"
        );
        if let Some(moved) = &self.generated_files {
            ensure!(
                self.request.moves.is_some()
                    && *moved
                        != MovedGeneratedFiles {
                            default: None,
                            choices: None
                        },
                "only an index that moves brings its rule for generated files along"
            );
            ensure!(
                moved
                    .default
                    .is_none_or(|default| default == GeneratedFilesDefault::ON),
                "unsupported setting for generated files"
            );
            if let Some(choices) = &moved.choices {
                choices.validate()?;
            }
        }
        if let Some(completion) = &self.completion {
            ensure!(
                completion
                    .exclusions
                    .as_ref()
                    .map(|admission| admission.policy_digest)
                    == self.policy()?.map(|policy| policy.identity()).transpose()?,
                "setup completion changed the reviewed exclusions"
            );
        }
        let expected_revision = if let Some(completion) = &self.completion {
            completion.expected_catalog_revision.next()?
        } else {
            self.request.expected_catalog_revision.next()?
        };
        ensure!(
            self.catalog_revision == expected_revision
                && self.source_revision
                    == if self.stage == SetupStage::Ready {
                        starting_revision.next()?
                    } else {
                        starting_revision
                    },
            "invalid setup receipt revision"
        );
        if let Some(prepared) = &self.preparation {
            ensure!(
                prepared.legacy_adoption == self.legacy_adoption,
                "native preparation changed reserved adoption intent"
            );
            ensure!(
                prepared.review.expected_source_revision == starting_revision
                    && prepared.review.expected_catalog_revision
                        >= self.request.expected_catalog_revision.next()?,
                "invalid native preparation review revision"
            );
            if let Some(completion) = &self.completion {
                ensure!(
                    prepared.legacy_adoption
                        == completion
                            .legacy_adoption
                            .as_ref()
                            .map(|publication| publication.plan_digest),
                    "setup completion changed adoption intent"
                );
                if let Some(publication) = &completion.legacy_adoption {
                    publication.validate()?;
                }
                ensure!(
                    completion.expected_catalog_revision
                        >= prepared.review.expected_catalog_revision,
                    "setup completion precedes native preparation review"
                );
            }
        }
        encoded_size(self, MAX_RECEIPT_BYTES)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Result<IndexSetupRequest> {
        Ok(IndexSetupRequest {
            caller: Incarnation::from_bytes([1; 16]),
            key: RequestKey {
                namespace: Incarnation::from_bytes([2; 16]),
                epoch: 0,
                nonce: Incarnation::from_bytes([3; 16]),
            },
            expected_catalog_revision: CatalogRevision::INITIAL,
            name: "Native setup".into(),
            registration: ProjectRegistration::new(
                "/source".into(),
                "/data".into(),
                "fixture".into(),
            )?,
            sources: vec![SetupSource {
                canonical_path: "/source".into(),
                aliases: vec![],
                owner: true,
            }],
            setup_watch: false,
            exclusions: vec![],
            moves: None,
            generated_files: None,
        })
    }

    #[test]
    fn complete_wire_receipt_round_trip_preserves_request_identity_and_source_ids() -> Result<()> {
        let request = request()?;
        let receipt = IndexSetupReceipt {
            legacy_adoption: None,
            generated_files: None,
            schema: 1,
            operation_id: catalog_operation_id(request.caller, &request.key)?,
            request_digest: request.identity()?,
            index_id: setup_index_id(&request)?,
            source_ids: setup_source_ids(&request)?,
            request: request.clone(),
            stage: SetupStage::Reserved,
            catalog_revision: CatalogRevision::INITIAL.next()?,
            source_revision: CatalogRevision::INITIAL,
            preparation: None,
            completion: None,
        };
        receipt.validate()?;
        #[derive(Serialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum UnboxedObservation<'a> {
            IndexSetup { receipt: &'a IndexSetupReceipt },
        }
        let observation = crate::service::CatalogOutcomeObservation::IndexSetup {
            receipt: Box::new(receipt.clone()),
        };
        let original = serde_json::to_vec(&UnboxedObservation::IndexSetup { receipt: &receipt })?;
        assert_eq!(serde_json::to_vec(&observation)?, original);
        assert_eq!(
            serde_json::from_slice::<crate::service::CatalogOutcomeObservation>(&original)?,
            observation
        );
        let encoded = serde_json::to_value(&receipt)?;
        assert_eq!(encoded["stage"], "reserved");
        assert_eq!(encoded["request"]["setup_watch"], false);
        assert_eq!(
            serde_json::from_value::<IndexSetupReceipt>(encoded.clone())?,
            receipt
        );
        let mut unknown = encoded;
        unknown["prepared_by_frontend"] = serde_json::json!(true);
        assert!(serde_json::from_value::<IndexSetupReceipt>(unknown).is_err());
        let mut changed = request;
        changed.name = "Changed review".into();
        assert_ne!(changed.identity()?, receipt.request_digest);
        // Native operation allocation stays stable; the body digest detects reuse.
        assert_eq!(setup_index_id(&changed)?, receipt.index_id);
        changed.key.namespace = Incarnation::from_bytes([4; 16]);
        assert_ne!(setup_index_id(&changed)?, receipt.index_id);
        Ok(())
    }

    /// The digests come from a separate implementation of the documented framing.
    #[test]
    fn exclusions_are_left_out_when_absent_and_part_of_the_identity_when_present() -> Result<()> {
        let plain = request()?;
        assert_eq!(
            plain.identity()?.to_string(),
            "a218c202192b80043c5a06d893dd4f07ed9181ecdc3cf18698ad6c8bf193a17a"
        );
        let encoded = serde_json::to_value(&plain)?;
        assert!(encoded.get("exclusions").is_none());
        assert_eq!(
            setup_policy(&plain, &setup_source_ids(&plain)?, None)?,
            None
        );

        let mut encoded = encoded;
        encoded["exclusions"] = serde_json::json!([
            {"source": "/source", "kind": "exact", "path": "docs/drafts/plan.md"},
            {"source": "/source", "kind": "subtree", "path": "target"},
        ]);
        let request: IndexSetupRequest = serde_json::from_value(encoded.clone())?;
        assert_eq!(
            request.identity()?.to_string(),
            "72c18d722c9861d90f196bd76669db84a58214043b78d823c61fb3d9139be662"
        );
        assert_eq!(serde_json::to_value(&request)?, encoded);
        let policy =
            setup_policy(&request, &setup_source_ids(&request)?, None)?.context("policy")?;
        assert_eq!(
            policy.identity()?.to_string(),
            "cb475b4efbdf987b4e13fc8dbc6797b92c5956e89173e1c480a0e6869035fa99"
        );
        assert_eq!(policy.epoch, CatalogRevision::INITIAL);
        let source = policy.roots[0].id;
        for (path, allowed) in [
            ("src/main.rs", true),
            ("docs/drafts/plan.md", false),
            ("docs/drafts/other.md", true),
            ("target/debug/out.rs", false),
            ("targets.rs", true),
        ] {
            assert_eq!(policy.allows_canonical(source, path), allowed, "{path}");
        }
        Ok(())
    }

    /// The request without a choice is the one of the test above, with its digest.
    #[test]
    fn a_choice_about_generated_files_is_part_of_the_request_and_starts_the_policy() -> Result<()> {
        let plain = request()?;
        assert!(
            serde_json::to_value(&plain)?
                .get("generated_files")
                .is_none()
        );
        assert_eq!(SetupGeneratedFiles::chosen(true, vec![]), None);
        let kept = |source: &str, place: FolderPlace| SetupKept {
            source: source.into(),
            place,
        };
        let mut encoded = serde_json::to_value(&plain)?;
        encoded["sources"] = serde_json::json!([
            {"canonical_path": "/other", "aliases": ["docs"], "owner": false},
            {"canonical_path": "/source", "aliases": [], "owner": true},
        ]);
        encoded["generated_files"] = serde_json::json!({"rule": 1, "on": true, "kept": [
            {"source": "/other", "place": {"path": "logs"}},
            {"source": "/source", "place": {"parent": "runs", "name": "logs"}},
        ]});
        let request: IndexSetupRequest = serde_json::from_value(encoded.clone())?;
        assert_eq!(serde_json::to_value(&request)?, encoded);
        assert_ne!(request.identity()?, plain.identity()?);
        let ids = setup_source_ids(&request)?;
        let policy = setup_policy(&request, &ids, None)?.context("policy")?;
        let choices = policy.generated_files.as_ref().context("choices")?;
        assert!(choices.on && policy.denies.is_empty());
        for (place, id) in [
            (FolderPlace::folder("logs"), ids[0]),
            (FolderPlace::class("runs", "logs"), ids[1]),
        ] {
            assert!(choices.kept.contains(&place.in_root(id)));
        }
        setup_exclusions_fit(&request, None, None)?;

        // The rule can start switched off.
        let mut off = plain.clone();
        off.generated_files = SetupGeneratedFiles::chosen(false, vec![]);
        let policy = setup_policy(&off, &setup_source_ids(&off)?, None)?.context("policy")?;
        assert!(!policy.generated_files.context("choices")?.on);

        let place = || FolderPlace::folder("logs");
        let refused = [
            SetupGeneratedFiles {
                rule: 1,
                on: true,
                kept: vec![],
            },
            SetupGeneratedFiles {
                rule: 2,
                on: false,
                kept: vec![],
            },
            SetupGeneratedFiles {
                rule: 1,
                on: true,
                kept: vec![kept("/unknown", place())],
            },
            SetupGeneratedFiles {
                rule: 1,
                on: true,
                kept: vec![kept("/source", place()), kept("/source", place())],
            },
            SetupGeneratedFiles {
                rule: 1,
                on: true,
                kept: vec![kept("/source", FolderPlace::folder("../logs"))],
            },
        ];
        for chosen in refused {
            let mut request = plain.clone();
            request.generated_files = Some(chosen);
            assert!(request.validate().is_err(), "{:?}", request.generated_files);
        }
        // An index that moves takes its own choice along.
        let mut moves = off.clone();
        moves.moves = Some(SetupMove {
            index_id: format!("idx_{}", "0a".repeat(16)).parse()?,
            from: "b66451fb4ee71359f31d4a5423edff733a4e7aae2c1d011f5bd5ea7905af4fbb".parse()?,
            definition_revision: CatalogRevision::INITIAL,
            source_revision: CatalogRevision::INITIAL,
        });
        moves.registration =
            ProjectRegistration::new("/source".into(), "/other".into(), "fixture".into())?;
        assert!(moves.validate().is_err());
        moves.generated_files = None;
        moves.validate()?;
        Ok(())
    }

    /// 64 places that a setup and a job can carry, but not a move with a longer
    /// storage path. Exclusions that leave no room by themselves are another case.
    #[test]
    fn kept_places_leave_room_for_a_later_move() -> Result<()> {
        let mut request = request()?;
        let mut keep = |length: usize| {
            let kept = (0..64).map(|at| SetupKept {
                source: "/source".into(),
                place: FolderPlace::folder(format!("{at:02}{}", "n".repeat(length - 2))),
            });
            request.generated_files = SetupGeneratedFiles::chosen(true, kept.collect());
            let ids = setup_source_ids(&request)?;
            setup_exclusions_fit(&request, None, None)?;
            let policy = setup_policy(&request, &ids, None)?.context("policy")?;
            let choices = policy.generated_files.context("choices")?;
            anyhow::Ok((request.clone(), choices))
        };
        let (large, choices) = keep(165)?;
        assert!(kept_places_can_move(&large, &choices).is_err());
        let (mut small, choices) = keep(120)?;
        kept_places_can_move(&small, &choices)?;
        small.exclusions = (0..64)
            .map(|at| SetupExclusion {
                source: "/source".into(),
                kind: PathScope::Subtree,
                path: format!("{at:02}{}", "x".repeat(200)),
                size: None,
            })
            .collect();
        kept_places_can_move(&small, &choices)?;
        Ok(())
    }

    /// The digests come from a separate implementation of the documented framing.
    #[test]
    fn a_move_names_the_index_that_it_keeps_and_is_left_out_of_a_new_folder() -> Result<()> {
        let plain = request()?;
        assert!(serde_json::to_value(&plain)?.get("moves").is_none());

        let mut encoded = serde_json::to_value(&plain)?;
        encoded["registration"] = serde_json::json!({
            "binding": "0593372784d1a9005c0bab74f34270c93931735d871ac9820c20dbdf4e00ccae",
            "root": "/source", "data_root": "/other", "collection": "fixture",
        });
        encoded["moves"] = serde_json::json!({
            "index_id": format!("idx_{}", "0a".repeat(16)),
            "from": "b66451fb4ee71359f31d4a5423edff733a4e7aae2c1d011f5bd5ea7905af4fbb",
            "definition_revision": 4,
            "source_revision": 6,
        });
        let request: IndexSetupRequest = serde_json::from_value(encoded.clone())?;
        assert_eq!(
            request.identity()?.to_string(),
            "dcffee98271e14563870cfaeffaf6e875b256698b7454a97b07c9da897acc7e2"
        );
        assert_eq!(serde_json::to_value(&request)?, encoded);

        encoded["exclusions"] =
            serde_json::json!([{"source": "/source", "kind": "subtree", "path": "target"}]);
        let request: IndexSetupRequest = serde_json::from_value(encoded)?;
        assert_eq!(
            request.identity()?.to_string(),
            "18e861dff5e37eaf7f185f8199cfe73f10c69aede18c52a03c2883e23cce5a50"
        );
        // The index and its source keep their IDs, and so does the policy.
        let index: IndexId = format!("idx_{}", "0a".repeat(16)).parse()?;
        let source: SourceRootId = format!("src_{}", "0b".repeat(16)).parse()?;
        assert_eq!(setup_index_id(&request)?, index);
        assert!(setup_source_ids(&request).is_err());
        let policy = setup_policy(&request, &[source], None)?.context("policy")?;
        assert_eq!((policy.index_id, policy.roots[0].id), (index, source));
        assert_eq!(policy.owner_binding, request.registration.binding);
        assert!(
            policy.denies[0]
                .rule_id
                .to_string()
                .ends_with("b55f51d220746c88530fb1b6bbd38882")
        );

        let mut same = request.clone();
        same.registration = plain.registration.clone();
        assert!(same.validate().is_err());
        Ok(())
    }

    #[test]
    fn the_receipt_of_a_move_continues_the_revisions_of_its_index() -> Result<()> {
        let revision = |value: u64| CatalogRevision::try_from(value);
        let source: SourceRootId = format!("src_{}", "0b".repeat(16)).parse()?;
        let mut request = request()?;
        request.expected_catalog_revision = revision(12)?;
        request.moves = Some(SetupMove {
            index_id: format!("idx_{}", "0a".repeat(16)).parse()?,
            from: request.registration.binding,
            definition_revision: revision(4)?,
            source_revision: revision(6)?,
        });
        request.registration =
            ProjectRegistration::new("/source".into(), "/other".into(), "fixture".into())?;
        let digest = Sha256Digest::from_bytes([7; 32]);
        let receipt = IndexSetupReceipt {
            schema: 1,
            operation_id: catalog_operation_id(request.caller, &request.key)?,
            request_digest: request.identity()?,
            index_id: setup_index_id(&request)?,
            source_ids: vec![source],
            request,
            stage: SetupStage::Ready,
            catalog_revision: revision(14)?,
            source_revision: revision(7)?,
            preparation: Some(PreparationEvidence {
                digest,
                storage_identity: digest,
                source_configuration_digest: digest,
                review: SetupPreparationReview {
                    expected_catalog_revision: revision(13)?,
                    expected_source_revision: revision(6)?,
                },
                legacy_adoption: None,
            }),
            completion: Some(SetupCompletion {
                prepared_digest: digest,
                expected_catalog_revision: revision(13)?,
                expected_source_revision: revision(6)?,
                legacy_adoption: None,
                exclusions: None,
            }),
            legacy_adoption: None,
            generated_files: None,
        };
        receipt.validate()?;
        let changes: [fn(&mut IndexSetupReceipt); 4] = [
            |receipt| receipt.source_revision = CatalogRevision::INITIAL,
            |receipt| receipt.source_ids.clear(),
            |receipt| {
                receipt
                    .completion
                    .as_mut()
                    .unwrap()
                    .expected_source_revision = CatalogRevision::INITIAL
            },
            |receipt| receipt.request.moves = None,
        ];
        for change in changes {
            let mut changed = receipt.clone();
            change(&mut changed);
            assert!(changed.validate().is_err());
        }
        Ok(())
    }

    #[test]
    fn stored_exclusions_have_one_order_and_name_a_known_source() -> Result<()> {
        let rule = |source: &str, kind, path: &str| SetupExclusion {
            source: source.into(),
            kind,
            path: path.into(),
            size: None,
        };
        let reviewed = canonical_setup_exclusions(vec![
            rule("/source", PathScope::Subtree, "target"),
            rule("/source", PathScope::Exact, "a.txt"),
            rule("/source", PathScope::Subtree, "target"),
        ]);
        assert_eq!(
            reviewed,
            [
                rule("/source", PathScope::Exact, "a.txt"),
                rule("/source", PathScope::Subtree, "target"),
            ]
        );
        let with = |exclusions| -> Result<IndexSetupRequest> {
            Ok(IndexSetupRequest {
                exclusions,
                ..request()?
            })
        };
        with(reviewed.clone())?.validate()?;
        for refused in [
            vec![reviewed[1].clone(), reviewed[0].clone()],
            vec![reviewed[0].clone(), reviewed[0].clone()],
            vec![rule("/elsewhere", PathScope::Subtree, "target")],
            vec![rule("/source", PathScope::Subtree, "")],
            vec![rule("/source", PathScope::Subtree, "../secret")],
            vec![rule("/source", PathScope::Subtree, "/etc")],
            (0..65)
                .map(|n| rule("/source", PathScope::Exact, &format!("{n:03}")))
                .collect(),
        ] {
            assert!(with(refused.clone())?.validate().is_err(), "{refused:?}");
        }
        Ok(())
    }

    #[test]
    fn a_selection_reads_the_wire_example_and_leaves_out_an_empty_list() -> Result<()> {
        let mut wire = serde_json::json!({
            "key": {"namespace": "02".repeat(16), "epoch": 0, "nonce": "03".repeat(16)},
            "expected_catalog_revision": 1,
            "name": "Exporter",
            "primary_root": "/source",
            "data_root": "/data",
            "collection": "exporter",
            "additional_roots": [{"alias": "docs", "path": "/docs"}],
            "setup_watch": true,
        });
        let plain: IndexSetupSelection = serde_json::from_value(wire.clone())?;
        assert_eq!(serde_json::to_value(&plain)?, wire);
        wire["exclusions"] = serde_json::json!([
            {"root": null, "kind": "subtree", "path": "target"},
            {"root": "docs", "kind": "exact", "path": "drafts/plan.md"},
        ]);
        let selection: IndexSetupSelection = serde_json::from_value(wire.clone())?;
        assert_eq!(serde_json::to_value(&selection)?, wire);
        assert_eq!(selection.exclusions[1].root.as_deref(), Some("docs"));
        Ok(())
    }

    #[test]
    fn source_identity_survives_source_order_without_merging_distinct_paths() -> Result<()> {
        let mut request = request()?;
        request.sources.push(SetupSource {
            canonical_path: "/support".into(),
            aliases: vec!["support".into()],
            owner: false,
        });
        let mut ids = setup_source_ids(&request)?;
        let canonical = canonical_setup_sources(&request.sources)?;
        request.sources.reverse();
        ids.reverse();
        assert_eq!(setup_source_ids(&request)?, ids);
        assert_eq!(canonical_setup_sources(&request.sources)?, canonical);
        request.sources[0].canonical_path = "/support-other".into();
        assert_ne!(setup_source_ids(&request)?[0], ids[0]);
        request.sources[0].aliases.push("extra".into());
        assert!(request.validate().is_err());
        assert!(setup_source_ids(&request).is_err());
        Ok(())
    }

    #[test]
    fn normal_setup_refuses_alias_shapes_the_native_pipeline_cannot_publish() -> Result<()> {
        let mut primary_alias = request()?;
        primary_alias.sources[0]
            .aliases
            .push("primary_alias".into());
        assert!(primary_alias.validate().is_err());
        let mut multiple_aliases = request()?;
        multiple_aliases.sources.push(SetupSource {
            canonical_path: "/support".into(),
            aliases: vec!["first".into(), "second".into()],
            owner: false,
        });
        assert!(multiple_aliases.validate().is_err());
        multiple_aliases.sources[1].aliases.clear();
        assert!(multiple_aliases.validate().is_err());
        // Historical imported catalog metadata retains its representation. Its
        // effective scope is separately validated; this is not new setup admission.
        let imported = crate::source_policy::SourceRoot {
            id: SourceRootId::from_identity(Incarnation::from_bytes([9; 16])),
            canonical_path: "/source".into(),
            owner: true,
            aliases: vec!["legacy_a".into(), "legacy_b".into()],
        };
        imported.validate()?;
        Ok(())
    }
}
