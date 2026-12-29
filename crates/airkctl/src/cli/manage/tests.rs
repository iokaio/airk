// SPDX-License-Identifier: Apache-2.0
//! Shared by the management command tests: a small in-memory AIRK service with
//! two folders and two groups, and the rules every management reply follows.
//! The service follows its own contract, not the commands under test. Every
//! expected document is written by hand.
use super::*;
use airk_core::{
    catalog_fences::{
        CatalogFenceProof, FenceIntent, FenceObservation, FencePlan, FenceStage, FencedReceipt,
        WorkerDrainObligation,
    },
    catalog_management::{
        CatalogOperation, CatalogPage, CatalogPreview, CatalogReceipt, CatalogRequest,
        RetainedIndex, catalog_operation_id,
    },
    catalog_policy::PolicySnapshot,
    catalog_setup::{IndexSetupDraft, IndexSetupReceipt, SetupStage},
    catalog_source_change::IndexRetirementReason,
    catalog_source_draft::{
        FolderTracking, SourceMutationDraft, SourceMutationDraftSelection, SourceMutationSelection,
    },
    generated_files::GeneratedFilesChoices,
    group_review::GroupSummary,
    group_rules::{GroupRule, RootWitness},
    identity::Sha256Digest,
    index_catalog::{
        CatalogCapabilities, DenyId, PathScope, RemovedIndexData, ScopeAtom, SourceImportState,
        SourceRootId,
    },
    location_selection::Location,
    service::{
        BrokerStatus, CatalogOutcomeObservation, JobKind, JobRecord, JobState, PROTOCOL_VERSION,
        ProjectRegistration, QueryAllowance, RequestKey, ServiceHealth,
    },
    service_configuration::{ConfigurationRequest, ProjectConfiguration},
    service_logs::LogTelemetry,
    service_watch::{WatchBackend, WatchObservation},
    size_exclusions::{SizeExclusion, SizeLimit},
    source_policy::{
        DenyReason, DenyRule, POLICY_SCHEMA, PolicyChange, SourcePolicy, SourceRoot, TrimRule,
    },
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
};

thread_local! {
    /// Whether [`can_ask`] finds a terminal.
    pub(super) static TERMINAL: Cell<Option<bool>> = const { Cell::new(None) };
}

pub(in crate::cli) const PAYMENTS: &str = "idx_01010101010101010101010101010101";
pub(in crate::cli) const DOCS: &str = "idx_02020202020202020202020202020202";
/// Both folders, whole.
pub(super) const EVERYTHING: &str = "prj_03030303030303030303030303030303";
/// Only `specs` of Docs.
pub(super) const SPECS: &str = "prj_04040404040404040404040404040404";
pub(in crate::cli) const PAYMENTS_ROOT: &str = "src_05050505050505050505050505050505";
pub(super) const DOCS_ROOT: &str = "src_06060606060606060606060606060606";
/// A second root of Docs, spelled `@shared/…`.
pub(super) const SHARED_ROOT: &str = "src_07070707070707070707070707070707";
/// The rule that takes all of Payments into Everything.
pub(super) const PAYMENTS_RULE: &str = "rule_08080808080808080808080808080808";

pub(in crate::cli) fn binding(index: &str) -> ProjectBinding {
    ProjectBinding::from_bytes([if index == PAYMENTS { 0xa1 } else { 0xa2 }; 32])
}

pub(super) fn revision(value: u64) -> CatalogRevision {
    CatalogRevision::try_from(value).unwrap()
}

fn definition(id: &str, name: &str) -> IndexDefinition {
    IndexDefinition {
        id: id.parse().unwrap(),
        name: name.into(),
        backing: ProjectRegistration {
            binding: binding(id),
            root: format!("/work/{name}"),
            data_root: format!("/airk/{name}"),
            collection: "default".into(),
        },
        definition_revision: revision(3),
        source_revision: revision(4),
        policy: None,
        tombstone: false,
        source_import: SourceImportState::Complete,
        description: None,
        index_data: None,
    }
}

/// What a removed folder left: the index it uses, and one that a move left
/// unfinished, where counting stopped early.
fn stored() -> Vec<RetainedIndex> {
    [
        ("/airk/Docs", 1, 512, true),
        ("/old/Docs", 1200, 5 * 1024 * 1024 + 512 * 1024, false),
    ]
    .map(|(data_root, files, bytes, complete)| RetainedIndex {
        data_root: data_root.into(),
        collection: "default".into(),
        files,
        bytes,
        complete,
    })
    .into()
}

fn source(id: &str, index: &str, alias: Option<&str>) -> CatalogSource {
    CatalogSource {
        id: id.parse().unwrap(),
        index_id: index.parse().unwrap(),
        canonical_path: format!("/source/{id}"),
        owner: alias.is_none(),
        enabled: true,
        aliases: alias.map(str::to_owned).into_iter().collect(),
    }
}

pub(super) fn rule(id: &str, index: &str, root: &str, path: &str, mode: RuleMode) -> GroupRule {
    GroupRule {
        id: id.to_owned().try_into().unwrap(),
        at: at(index, root, path),
        mode,
        reviewed_root: RootWitness(Sha256Digest::from_bytes([5; 32])),
        review: None,
    }
}

pub(super) fn at(index: &str, root: &str, path: &str) -> Location {
    Location {
        index_id: index.parse().unwrap(),
        source_root_id: root.parse::<SourceRootId>().unwrap(),
        path: path.into(),
    }
}

fn group(id: &str, name: &str) -> QueryProject {
    QueryProject {
        id: id.parse().unwrap(),
        name: name.into(),
        definition_revision: revision(5),
        scope_revision: revision(6),
        defaults_revision: revision(7),
        default_indexes: Vec::new(),
        group: GroupSummary::default(),
        description: None,
    }
}

pub(super) fn member(group: &str, index: &str, rules: Vec<GroupRule>) -> GroupMember {
    GroupMember {
        project_id: group.parse().unwrap(),
        index_id: index.parse().unwrap(),
        revision: revision(6),
        rules,
    }
}

pub(in crate::cli) fn job(byte: u8, index: &str, state: JobState) -> JobRecord {
    JobRecord {
        id: Sha256Digest::from_bytes([byte; 32]),
        project: binding(index),
        kind: JobKind::Index,
        state,
        fencing_generation: 1,
        attempts: 1,
        outcome: None,
        work: None,
        can_stop: None,
        retry: None,
    }
}

/// The wire form of `job`, by hand.
pub(in crate::cli) fn job_row(byte: u8, index: &str, state: &str) -> Value {
    json!({
        "id": format!("{byte:02x}").repeat(32),
        "project": if index == PAYMENTS { "a1" } else { "a2" }.repeat(32),
        "kind": "index",
        "state": state,
        "fencing_generation": 1,
        "attempts": 1,
        "outcome": null,
    })
}

pub(in crate::cli) fn failure(code: &str) -> Reply {
    Ok(ControlResponse::Failure { code: code.into() })
}

/// The connection broke after the request was sent.
pub(super) fn lost() -> Reply {
    Err(CliFailure::new(
        ExitClass::Internal,
        CliError::new("transport", false, "The connection broke."),
    ))
}

pub(in crate::cli) type Reply = Result<ControlResponse, CliFailure>;

/// A service that keeps a folder library. A scripted reply for a method comes
/// before what the library would answer.
pub(in crate::cli) struct Library {
    pub revision: Cell<u64>,
    pub indexes: RefCell<Vec<IndexDefinition>>,
    pub groups: RefCell<Vec<QueryProject>>,
    pub members: RefCell<Vec<GroupMember>>,
    pub sources: RefCell<Vec<CatalogSource>>,
    pub availability: RefCell<Vec<AgentAvailability>>,
    pub receipts: RefCell<Vec<CatalogReceipt>>,
    /// The complete result of each change that closed running reads.
    pub fenced: RefCell<Vec<FencedReceipt>>,
    pub setups: RefCell<Vec<IndexSetupReceipt>>,
    pub namespace: Cell<u8>,
    pub epoch: Cell<u64>,
    /// The connection breaks after the next apply was done.
    pub lose_next_apply: Cell<bool>,
    /// How many more applies the service accepts without finishing them.
    pub unfinished_applies: Cell<usize>,
    pub accepted: RefCell<Vec<FenceIntent>>,
    /// The exclusions of Docs.
    pub policy: RefCell<Option<SourcePolicy>>,
    /// The present run of the service.
    pub run: Cell<u8>,
    /// What the review of an exclusion says about the folder.
    pub tracking: Cell<Option<FolderTracking>>,
    /// The folders of a review that AIRK cannot follow.
    pub untracked: RefCell<Vec<Location>>,
    /// Requests that would change something, in order.
    pub changes: RefCell<Vec<Value>>,
    /// Every method name, in order.
    pub methods: RefCell<Vec<String>>,
    script: RefCell<BTreeMap<String, VecDeque<Reply>>>,
}

impl Library {
    pub fn new() -> Self {
        Self {
            revision: Cell::new(9),
            indexes: RefCell::new(vec![
                definition(PAYMENTS, "Payments"),
                definition(DOCS, "Docs"),
            ]),
            groups: RefCell::new(vec![group(EVERYTHING, "Everything"), group(SPECS, "Specs")]),
            members: RefCell::new(vec![
                member(
                    EVERYTHING,
                    PAYMENTS,
                    vec![rule(
                        PAYMENTS_RULE,
                        PAYMENTS,
                        PAYMENTS_ROOT,
                        "",
                        RuleMode::Subtree,
                    )],
                ),
                member(
                    EVERYTHING,
                    DOCS,
                    vec![
                        rule(
                            "rule_09090909090909090909090909090909",
                            DOCS,
                            DOCS_ROOT,
                            "",
                            RuleMode::Subtree,
                        ),
                        rule(
                            "rule_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
                            DOCS,
                            SHARED_ROOT,
                            "",
                            RuleMode::Subtree,
                        ),
                    ],
                ),
                member(
                    SPECS,
                    DOCS,
                    vec![rule(
                        "rule_0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b",
                        DOCS,
                        DOCS_ROOT,
                        "specs",
                        RuleMode::Subtree,
                    )],
                ),
            ]),
            sources: RefCell::new(vec![
                source(PAYMENTS_ROOT, PAYMENTS, None),
                source(DOCS_ROOT, DOCS, None),
                source(SHARED_ROOT, DOCS, Some("shared")),
            ]),
            availability: RefCell::new(vec![AgentAvailability {
                index_id: DOCS.parse().unwrap(),
                enabled: true,
                revision: revision(8),
                roots: Vec::new(),
                exclusions: Vec::new(),
                review: None,
            }]),
            receipts: RefCell::default(),
            fenced: RefCell::default(),
            setups: RefCell::default(),
            namespace: Cell::new(0x0d),
            epoch: Cell::new(1),
            lose_next_apply: Cell::new(false),
            unfinished_applies: Cell::new(0),
            accepted: RefCell::default(),
            policy: RefCell::default(),
            run: Cell::new(1),
            tracking: Cell::new(None),
            untracked: RefCell::default(),
            changes: RefCell::default(),
            methods: RefCell::default(),
            script: RefCell::default(),
        }
    }

    /// Answer the next requests for `method` with `replies`.
    pub fn script(self, method: &str, replies: impl IntoIterator<Item = Reply>) -> Self {
        self.script
            .borrow_mut()
            .entry(method.into())
            .or_default()
            .extend(replies);
        self
    }

    /// Answer one more request for `method`.
    pub fn push(&self, method: &str, reply: Reply) {
        let mut script = self.script.borrow_mut();
        script.entry(method.into()).or_default().push_back(reply);
    }

    pub fn count(&self, method: &str) -> usize {
        self.methods
            .borrow()
            .iter()
            .filter(|name| *name == method)
            .count()
    }

    fn page(&self, request: &CatalogPageRequest) -> ControlResponse {
        if request
            .expected_catalog_revision
            .is_some_and(|expected| expected.get() != self.revision.get())
        {
            return ControlResponse::Failure {
                code: "catalog_revision_changed".into(),
            };
        }
        let items: Vec<_> = match request.kind {
            CatalogKind::Indexes => (self.indexes.borrow().iter().cloned())
                .map(CatalogItem::Index)
                .collect(),
            CatalogKind::Projects => (self.groups.borrow().iter().cloned())
                .map(CatalogItem::Project)
                .collect(),
            CatalogKind::Memberships => (self.members.borrow().iter())
                .filter(|member| {
                    request.project_id.is_none_or(|id| id == member.project_id)
                        && request.index_id.is_none_or(|id| id == member.index_id)
                })
                .cloned()
                .map(CatalogItem::Membership)
                .collect(),
            CatalogKind::Availability => (self.availability.borrow().iter().cloned())
                .map(CatalogItem::Availability)
                .collect(),
            CatalogKind::Sources => (self.sources.borrow().iter())
                .filter(|source| Some(source.index_id) == request.index_id)
                .cloned()
                .map(CatalogItem::Source)
                .collect(),
            CatalogKind::Contexts => panic!("no command lists host contexts"),
        };
        ControlResponse::CatalogPage {
            page: CatalogPage {
                namespace: self.namespace(),
                revision: revision(self.revision.get()),
                items,
                continuation: None,
                missing_exclusions: None,
            },
            capabilities: CatalogCapabilities {
                maximum_registry_schema: 15,
                authority_contract: 1,
                policy_contract: 1,
                reference_refresh_contract: None,
                production_activation_enabled: true,
            },
        }
    }

    fn namespace(&self) -> Incarnation {
        Incarnation::from_bytes([self.namespace.get(); 16])
    }

    /// A key that has no receipt must be one of the present epoch.
    fn is_current(&self, key: &RequestKey) -> bool {
        key.namespace == self.namespace() && key.epoch == self.epoch.get()
    }

    /// The operation the service completes for a source change of one folder.
    fn source_change(
        &self,
        selection: &SourceMutationDraftSelection,
        operation_id: Incarnation,
    ) -> CatalogOperation {
        let indexes = self.indexes.borrow();
        let index = (indexes.iter())
            .find(|index| index.id == selection.index_id)
            .unwrap();
        match &selection.change {
            SourceMutationSelection::RetireIndex => CatalogOperation::RetireIndex {
                id: index.id,
                expected_definition_revision: index.definition_revision,
                expected_source_revision: index.source_revision,
                reason: IndexRetirementReason::Explicit,
            },
            SourceMutationSelection::TrimPath {
                source_root_id,
                kind,
                path,
            } => {
                let selector = ScopeAtom {
                    source_root_id: *source_root_id,
                    kind: *kind,
                    path: path.clone(),
                };
                let rule_id = DenyId::from_identity(selection.key.nonce);
                let change = PolicyChange::Trim {
                    rule_id,
                    selector: selector.clone(),
                };
                if let Some(changed) = self.policy_change(index, &change, operation_id) {
                    return changed;
                }
                let roots = (self.sources.borrow().iter())
                    .filter(|source| source.index_id == index.id)
                    .map(|source| SourceRoot {
                        id: source.id,
                        canonical_path: if source.owner {
                            index.backing.root.clone()
                        } else {
                            source.canonical_path.clone()
                        },
                        aliases: source.aliases.clone(),
                        owner: source.owner,
                    })
                    .collect();
                let policy = SourcePolicy {
                    schema: POLICY_SCHEMA.into(),
                    index_id: index.id,
                    owner_binding: index.backing.binding,
                    namespace: "collections-1.4".into(),
                    collection: index.backing.collection.clone(),
                    epoch: CatalogRevision::INITIAL,
                    roots,
                    positive_includes: None,
                    denies: vec![DenyRule {
                        source_root_id: selector.source_root_id,
                        kind: selector.kind,
                        path: selector.path.clone(),
                        rule_id,
                        reason: DenyReason::Trim,
                        created_epoch: CatalogRevision::INITIAL,
                        size: None,
                    }],
                    generated_files: None,
                };
                CatalogOperation::ChangeIndexPolicy {
                    id: index.id,
                    expected_source_revision: index.source_revision,
                    expected_policy_epoch: 0,
                    expected_policy_digest: None,
                    change,
                    configuration: Box::new(ConfigurationRequest {
                        prepare: false,
                        incarnation: self.namespace(),
                        settings: index.backing.binding,
                        configuration: ProjectConfiguration::ApplySourcePolicy {
                            policy: Box::new(policy),
                            operation_id,
                        },
                    }),
                    engine_identity: Sha256Digest::from_bytes([9; 32]),
                }
            }
            SourceMutationSelection::ReplaceSizeExclusions { removed, added } => {
                let added = (1..).zip(added).map(|(byte, selector)| TrimRule {
                    rule_id: DenyId::from_identity(Incarnation::from_bytes([byte; 16])),
                    selector: selector.clone(),
                });
                let change = PolicyChange::ReplaceSizeExclusions {
                    removed: removed.clone(),
                    added: added.collect(),
                };
                self.policy_change(index, &change, operation_id)
                    .expect("a replacement needs exclusions")
            }
            SourceMutationSelection::ChooseGeneratedFiles { on, kept } => {
                let change = PolicyChange::ChooseGeneratedFiles {
                    choices: GeneratedFilesChoices::new(*on, kept.clone()),
                };
                self.policy_change(index, &change, operation_id)
                    .expect("this library starts a policy only with an exclusion")
            }
            other => panic!("no command asks for {other:?}"),
        }
    }

    /// A change of the exclusions that this library holds, if it holds any.
    fn policy_change(
        &self,
        index: &IndexDefinition,
        change: &PolicyChange,
        operation_id: Incarnation,
    ) -> Option<CatalogOperation> {
        let policy = self.policy.borrow();
        let policy = policy.as_ref()?;
        let digest = policy.identity().unwrap();
        let after = policy.preview_change(digest, change.clone()).unwrap().after;
        Some(CatalogOperation::ChangeIndexPolicy {
            id: index.id,
            expected_source_revision: index.source_revision,
            expected_policy_epoch: policy.epoch.get(),
            expected_policy_digest: Some(digest),
            change: change.clone(),
            configuration: Box::new(ConfigurationRequest {
                prepare: false,
                incarnation: self.namespace(),
                settings: index.backing.binding,
                configuration: ProjectConfiguration::ApplySourcePolicy {
                    policy: Box::new(after),
                    operation_id,
                },
            }),
            engine_identity: Sha256Digest::from_bytes([9; 32]),
        })
    }

    /// Give Docs these folders that AIRK left out for size: source root, path
    /// and gibibytes. Each held 1,000 files.
    pub fn left_out_for_size(self, folders: &[(&str, &str, u64)]) -> Self {
        let root = |id: &str, alias: Option<&str>| SourceRoot {
            id: id.parse().unwrap(),
            canonical_path: format!("/source/{id}"),
            aliases: alias.map(str::to_owned).into_iter().collect(),
            owner: alias.is_none(),
        };
        let denies = (0x60..)
            .zip(folders)
            .map(|(byte, (root, path, gibibytes))| DenyRule {
                source_root_id: root.parse().unwrap(),
                kind: PathScope::Subtree,
                path: (*path).into(),
                rule_id: DenyId::from_identity(Incarnation::from_bytes([byte; 16])),
                reason: DenyReason::Size,
                created_epoch: CatalogRevision::INITIAL,
                size: Some(SizeExclusion {
                    limit: SizeLimit::SourceBytes,
                    allowed: 4 << 30,
                    measured: 9 << 30,
                    source_bytes: gibibytes << 30,
                    files: 1000,
                    extracted_bytes: None,
                }),
            })
            .collect();
        let policy = SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: DOCS.parse().unwrap(),
            owner_binding: binding(DOCS),
            namespace: "collections-1.4".into(),
            collection: "default".into(),
            epoch: revision(2),
            roots: vec![root(DOCS_ROOT, None), root(SHARED_ROOT, Some("shared"))],
            positive_includes: None,
            denies,
            generated_files: None,
        };
        policy.validate().unwrap();
        self.policy.replace(Some(policy));
        self
    }

    fn intent(request: &CatalogRequest) -> FenceIntent {
        let mut plan = FencePlan::new(Incarnation::from_bytes([10; 16]), 1, Vec::new()).unwrap();
        if let CatalogOperation::RetireIndex { id, .. }
        | CatalogOperation::ChangeIndexPolicy { id, .. } = &request.operation
        {
            plan = plan
                .with_worker_obligation(WorkerDrainObligation {
                    index_id: *id,
                    backing: binding(&id.to_string()),
                    workers: Vec::new(),
                    providers: Vec::new(),
                })
                .unwrap();
        }
        let mut intent = FenceIntent {
            schema: 1,
            operation_id: catalog_operation_id(request.caller, &request.key).unwrap(),
            request: request.clone(),
            preview_digest: Self::preview(request).identity().unwrap(),
            prepared_digest: Sha256Digest::from_bytes([11; 32]),
            plan,
            stage: FenceStage::Fenced,
            confirmations: Vec::new(),
            worker_confirmations: Vec::new(),
        };
        intent.prepared_digest = intent.identity().unwrap();
        intent
    }

    /// Whether this apply is accepted and stays unfinished.
    fn stays_unfinished(&self) -> bool {
        let left = self.unfinished_applies.get();
        self.unfinished_applies.set(left.saturating_sub(1));
        left > 0
    }

    fn fenced_receipt(request: &CatalogRequest, metadata: &CatalogReceipt) -> FencedReceipt {
        let intent = Self::intent(request);
        let fenced = FencedReceipt {
            request: request.clone(),
            metadata: metadata.clone(),
            preview_digest: intent.preview_digest,
            prepared_digest: intent.prepared_digest,
            proof: CatalogFenceProof::from_intent(&intent).unwrap(),
        };
        fenced.validate().unwrap();
        fenced
    }

    /// The first result of a request. A second one finds it and changes
    /// nothing.
    fn applied(&self, request: &CatalogRequest) -> ControlResponse {
        if self.stays_unfinished() {
            let intent = Self::intent(request);
            self.accepted.borrow_mut().push(intent.clone());
            return ControlResponse::CatalogOutcomeUnknown {
                code: "catalog_apply_outcome_unknown".into(),
                caller: request.caller,
                key: request.key.clone(),
                request_digest: request.identity().unwrap(),
                observation: Some(CatalogOutcomeObservation::AuthorityFence {
                    fence: Box::new(FenceObservation::Pending(intent)),
                }),
            };
        }
        if self.receipt_of(request.caller, &request.key).0.is_none() {
            let receipt = CatalogReceipt {
                schema: 1,
                operation_id: catalog_operation_id(request.caller, &request.key).unwrap(),
                caller: request.caller,
                key: request.key.clone(),
                request_digest: request.identity().unwrap(),
                catalog_revision: request.expected_catalog_revision.next().unwrap(),
                authority_fence_required: request.operation.requires_authority_fence(),
            };
            if receipt.authority_fence_required {
                let fenced = Self::fenced_receipt(request, &receipt);
                self.fenced.borrow_mut().push(fenced);
            }
            self.receipts.borrow_mut().push(receipt);
            let left = match &request.operation {
                CatalogOperation::RetireIndex { id, .. } => Some((*id, RemovedIndexData::Retained)),
                CatalogOperation::PurgeIndex { id, .. } => Some((*id, RemovedIndexData::Purging)),
                _ => None,
            };
            let mut indexes = self.indexes.borrow_mut();
            for index in indexes.iter_mut() {
                if let Some((_, left)) = left.filter(|(id, _)| *id == index.id) {
                    index.tombstone = true;
                    index.index_data = Some(left);
                }
            }
            self.revision.set(self.revision.get() + 1);
        }
        let (receipt, fenced_receipt) = self.receipt_of(request.caller, &request.key);
        ControlResponse::CatalogApplied {
            receipt: receipt.unwrap(),
            fenced_receipt,
        }
    }

    fn receipt_of(
        &self,
        caller: Incarnation,
        key: &RequestKey,
    ) -> (Option<CatalogReceipt>, Option<FencedReceipt>) {
        let owns = |receipt: &CatalogReceipt| receipt.caller == caller && receipt.key == *key;
        (
            (self.receipts.borrow().iter())
                .find(|receipt| owns(receipt))
                .cloned(),
            (self.fenced.borrow().iter())
                .find(|fenced| owns(&fenced.metadata))
                .cloned(),
        )
    }

    fn added(&self, draft: &IndexSetupDraft) -> ControlResponse {
        let request = draft.request.clone();
        let unfinished = self.stays_unfinished();
        let receipt = IndexSetupReceipt {
            schema: 1,
            operation_id: catalog_operation_id(request.caller, &request.key).unwrap(),
            request_digest: request.identity().unwrap(),
            index_id: DOCS.parse().unwrap(),
            source_ids: vec![DOCS_ROOT.parse().unwrap()],
            stage: if unfinished {
                SetupStage::Reserved
            } else {
                SetupStage::Ready
            },
            catalog_revision: request.expected_catalog_revision.next().unwrap(),
            source_revision: revision(1),
            preparation: None,
            completion: None,
            legacy_adoption: None,
            generated_files: None,
            request,
        };
        let mut setups = self.setups.borrow_mut();
        setups.retain(|saved| saved.operation_id != receipt.operation_id);
        setups.push(receipt.clone());
        if !unfinished {
            return ControlResponse::CatalogIndexSetupApplied { receipt };
        }
        ControlResponse::CatalogOutcomeUnknown {
            code: "catalog_index_setup_outcome_unknown".into(),
            caller: receipt.request.caller,
            key: receipt.request.key.clone(),
            request_digest: receipt.request_digest,
            observation: Some(CatalogOutcomeObservation::IndexSetup {
                receipt: Box::new(receipt),
            }),
        }
    }

    fn preview(request: &CatalogRequest) -> CatalogPreview {
        CatalogPreview {
            request_digest: request.identity().unwrap(),
            catalog_revision: request.expected_catalog_revision,
            next_revision: request.expected_catalog_revision.next().unwrap(),
            operation: request.operation.clone(),
            before: Vec::new(),
            after: Vec::new(),
            authority_fence_required: request.operation.requires_authority_fence(),
            file_data_changes: request.operation.changes_derived_files(),
            source_policy_impact: None,
            availability_impact: None,
            retained_index: match request.operation {
                CatalogOperation::PurgeIndex { .. } => stored(),
                _ => Vec::new(),
            },
        }
    }

    fn health(&self) -> ControlResponse {
        let instance = Incarnation::from_bytes([self.run.get(); 16]);
        ControlResponse::Health {
            observation: Box::new(ServiceHealth {
                catalog_clock: None,
                storage_formats: None,
                build: None,
                build_error: None,
                logs: LogTelemetry {
                    available: false,
                    dropped_records: 0,
                    write_failures: 0,
                },
                previous_exit: None,
                version: "test".into(),
                protocol: PROTOCOL_VERSION,
                instance,
                process_id: 1,
                executable_sha256: "0".repeat(64),
                runtime_sha256: None,
                user: "test".into(),
                uptime_ms: 0,
                policy: BrokerStatus {
                    service: instance,
                    accepting: true,
                    projects: 0,
                    draining_projects: 0,
                    pending_connections: 0,
                    allocated: QueryAllowance {
                        concurrent_queries: 0,
                        response_bytes: 0,
                    },
                    active_queries: 0,
                    reserved_response_bytes: 0,
                },
            }),
        }
    }

    fn answer(&self, method: ControlMethod) -> ControlResponse {
        match method {
            ControlMethod::CatalogPage { request } => self.page(&request),
            // A tree that no test scripted cannot be read.
            ControlMethod::LocationTree { .. } => ControlResponse::Failure {
                code: "scoped_read_unavailable".into(),
            },
            ControlMethod::Health => self.health(),
            ControlMethod::RequestEpoch => ControlResponse::RequestEpoch {
                namespace: self.namespace(),
                epoch: self.epoch.get(),
            },
            ControlMethod::CatalogPreview { request } => {
                let preview = Self::preview(&request);
                ControlResponse::CatalogPreview {
                    preview_digest: preview.identity().unwrap(),
                    preview,
                }
            }
            ControlMethod::CatalogApply {
                request,
                preview_digest,
            } => {
                assert_eq!(
                    preview_digest,
                    Self::preview(&request).identity().unwrap(),
                    "an apply names the review the service made"
                );
                self.applied(&request)
            }
            ControlMethod::CatalogSourceMutationDraft { selection } => {
                // The service names the caller it authenticated.
                let caller = Incarnation::from_bytes([0x44; 16]);
                let operation_id = catalog_operation_id(caller, &selection.key).unwrap();
                let request = CatalogRequest {
                    caller,
                    key: selection.key.clone(),
                    expected_catalog_revision: selection.expected_catalog_revision,
                    operation: self.source_change(&selection, operation_id),
                };
                let preview = Self::preview(&request);
                let draft = SourceMutationDraft {
                    preview_digest: preview.identity().unwrap(),
                    preview,
                    request,
                };
                ControlResponse::CatalogSourceMutationDraft {
                    draft,
                    folder_tracking: self.tracking.get(),
                    untracked_folders: self.untracked.borrow().clone(),
                }
            }
            // Both lookups refuse a key that has no receipt and is not one of
            // the present epoch, each with its own general code.
            ControlMethod::CatalogReceipt { caller, key } => {
                let (receipt, fenced) = self.receipt_of(caller, &key);
                let accepted = (self.accepted.borrow().iter())
                    .find(|intent| intent.request.caller == caller && intent.request.key == key)
                    .cloned();
                if receipt.is_none() && accepted.is_none() && !self.is_current(&key) {
                    return ControlResponse::Failure {
                        code: "catalog_receipt_outcome_unknown".into(),
                    };
                }
                ControlResponse::CatalogReceipt {
                    receipt,
                    fence: (fenced.map(FenceObservation::Applied))
                        .or(accepted.map(FenceObservation::Pending)),
                }
            }
            ControlMethod::CatalogIndexSetupReceipt { caller, key } => {
                let receipt = (self.setups.borrow().iter())
                    .find(|saved| saved.request.caller == caller && saved.request.key == key)
                    .cloned();
                if key.namespace != self.namespace() || receipt.is_none() && !self.is_current(&key)
                {
                    return ControlResponse::Failure {
                        code: "invalid_registry_request".into(),
                    };
                }
                ControlResponse::CatalogIndexSetupReceipt { receipt }
            }
            ControlMethod::CatalogIndexSetupApply { draft } => self.added(&draft),
            ControlMethod::CatalogPolicyStatus { index_id } => {
                let policy = self.policy.borrow().clone();
                ControlResponse::CatalogPolicyStatus {
                    index_id,
                    snapshot: policy.map(|policy| PolicySnapshot {
                        schema: 1,
                        operation_id: Incarnation::from_bytes([0x71; 16]),
                        policy,
                        job: Sha256Digest::from_bytes([0x72; 32]),
                        application: None,
                        application_job: None,
                        last_error: None,
                        size_adjustment_open: false,
                        remembered: Vec::new(),
                    }),
                    job: None,
                }
            }
            other => panic!(
                "unexpected request {}",
                serde_json::to_value(&other).unwrap()
            ),
        }
    }
}

impl Native for Library {
    fn ask_until(&self, method: ControlMethod, _: Option<Instant>) -> Reply {
        let body = serde_json::to_value(&method).unwrap();
        let name = match &body {
            Value::String(name) => name.clone(),
            Value::Object(body) => body.keys().next().unwrap().clone(),
            other => panic!("unexpected method {other}"),
        };
        self.methods.borrow_mut().push(name.clone());
        if !matches!(
            name.as_str(),
            "catalog_page"
                | "request_epoch"
                | "health"
                | "catalog_preview"
                | "catalog_receipt"
                | "catalog_source_mutation_draft"
                | "catalog_index_setup_receipt"
                | "catalog_index_move_draft"
                | "catalog_index_setup_measure"
                | "catalog_policy_status"
                | "catalog_policy_measure"
        ) {
            self.changes.borrow_mut().push(body);
        }
        // The service refuses a larger page of a plan, scripted here or not.
        if let ControlMethod::PlanItems { limit, .. } = &method {
            assert!((1..=32).contains(limit), "a plan page of {limit}");
        }
        let scripted = self
            .script
            .borrow_mut()
            .get_mut(&name)
            .and_then(VecDeque::pop_front);
        let applies = matches!(name.as_str(), "catalog_apply" | "catalog_index_setup_apply");
        let answer = scripted.unwrap_or_else(|| Ok(self.answer(method)));
        if applies && self.lose_next_apply.replace(false) {
            return lost();
        }
        answer
    }
}

pub(super) fn watch(enabled: bool) -> WatchObservation {
    WatchObservation {
        enabled,
        requested_revision: 2,
        completed_revision: 2,
        automatic_retries_exhausted: false,
        automatic_retry_canceled: false,
        configuration_observed: true,
        configured_roots: 1,
        native_roots: 1,
        backend: WatchBackend::Native,
        failure: None,
        observed_unix_ms: Some(10),
        last_reconciled_unix_ms: Some(11),
        traversal: None,
        traversal_observed_unix_ms: None,
    }
}

#[test]
fn a_stored_path_is_shown_as_people_write_it() {
    for (stored, shown) in [
        (r"\\?\C:\code\docs", r"C:\code\docs"),
        (r"\\?\C:\", r"C:\"),
        (r"\\?\UNC\server\share\docs", r"\\server\share\docs"),
        (r"\\?\unc\server\share\docs", r"\\server\share\docs"),
        (
            r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\docs",
            r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\docs",
        ),
        (r"C:\code", r"C:\code"),
        ("/source/docs", "/source/docs"),
    ] {
        assert_eq!(shown_path(stored), shown);
    }
}

/// The document of a successful answer.
pub(super) fn data(outcome: Outcome) -> Value {
    match outcome {
        Ok(answer) => answer.data.into_value(),
        Err(failure) => panic!("refused: {} {}", failure.error.code, failure.error.message),
    }
}

#[test]
fn folder_add_and_index_refresh_expose_epoch_refusals_without_replaying() {
    for (code, message, retryable) in [
        (
            "invalid_registry_request",
            "invalid_registry_request",
            false,
        ),
        (
            "registry_busy",
            "AIRK is already handling other work. Wait for the current work to finish, then try again.",
            true,
        ),
    ] {
        for command in ["folder add", "index refresh"] {
            for json in [false, true] {
                let native = Library::new().script("request_epoch", [failure(code)]);
                let outcome = if command == "folder add" {
                    review::setup(
                        &native,
                        &review::Change {
                            command: "folder add",
                            typed: json!({"path": "/work/New", "name": "New"}),
                        },
                        review::Step::Preview,
                        &mut review::Terminal {
                            input: &mut std::io::empty(),
                            output: &mut std::io::sink(),
                        },
                        |_, _| panic!("an epoch refusal must stop before a setup draft"),
                    )
                } else {
                    let folders = folders_of(&native, "Docs");
                    index::refresh(&native, &folders, None, &mut |_| panic!("must not wait"))
                };
                let methods = native.methods.borrow();
                assert_eq!(methods.last().map(String::as_str), Some("request_epoch"));
                assert_eq!(
                    methods
                        .iter()
                        .filter(|method| *method == "request_epoch")
                        .count(),
                    1,
                    "{command}: {methods:?}"
                );
                assert!(native.changes.borrow().is_empty(), "{command}");
                let mut stdout = Vec::new();
                let mut stderr = Vec::new();
                let mut io = crate::cli::Io {
                    read_attempt: None,
                    stdin: &mut std::io::empty(),
                    stdout: &mut stdout,
                    stderr: &mut stderr,
                    full_responses: false,
                    window_scope: false,
                };
                let mut context = Context {
                    output: crate::cli::Output::Text,
                    native_owner: true,
                    io: &mut io,
                };
                assert_eq!(
                    finish(&mut context, command, JsonOutput { json }, outcome),
                    1
                );
                if json {
                    assert!(stderr.is_empty());
                    let reply: Value = serde_json::from_slice(&stdout).unwrap();
                    assert_eq!(reply["command"], command);
                    assert_eq!(reply["error"]["code"], code);
                    assert_eq!(reply["error"]["message"], message);
                    assert_eq!(reply["error"]["retryable"], retryable);
                    assert!(reply["error"].get("retry_after_ms").is_none());
                } else {
                    assert!(stdout.is_empty());
                    assert_eq!(
                        String::from_utf8(stderr).unwrap(),
                        format!("airk: {message}\n")
                    );
                }
            }
        }
    }
}

/// The exit class and code of a refusal.
pub(super) fn refusal_of<T>(outcome: Result<T, CliFailure>) -> (ExitClass, String) {
    match outcome {
        Ok(_) => panic!("expected a refusal"),
        Err(failure) => (failure.class, failure.error.code),
    }
}

pub(super) fn written(command: &str, json: bool, outcome: Outcome) -> (u8, String, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut io = super::super::Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: false,
    };
    let mut cx = Context {
        output: super::super::Output::Text,
        native_owner: true,
        io: &mut io,
    };
    let code = finish(&mut cx, command, JsonOutput { json }, outcome);
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

/// One command writes one document or one text, and a failure keeps its data.
#[test]
fn each_answer_is_one_document_or_one_text() {
    let answer = || Answer::new(json!({"job": {"id": "j1"}}), "j1  running");
    assert_eq!(
        written("job show", true, answer()),
        (
            0,
            "{\"schema\":\"airk.cli/1\",\"ok\":true,\"command\":\"job show\",\"data\":{\"job\":{\"id\":\"j1\"}}}\n"
                .into(),
            String::new()
        )
    );
    assert_eq!(
        written("job show", false, answer()),
        (0, "j1  running\n".into(), String::new())
    );
    let failed = || {
        Err(refused("job_failed", "The job failed.")
            .with_data(NativeData::document(json!({"job": {"id": "j1"}})).unwrap())
            .with_hint("airk service logs"))
    };
    let (code, stdout, stderr) = written("job show", true, failed());
    assert_eq!((code, stderr.as_str()), (1, ""));
    assert_eq!(
        serde_json::from_str::<Value>(&stdout).unwrap(),
        json!({"schema": "airk.cli/1", "ok": false, "command": "job show",
            "data": {"job": {"id": "j1"}},
            "error": {"code": "job_failed", "retryable": false, "message": "The job failed.",
                "hint": "airk service logs"}})
    );
    assert_eq!(
        written("job show", false, failed()),
        (
            1,
            String::new(),
            "airk: The job failed.\nTry: airk service logs\n".into()
        )
    );
}

/// A management text, a message and a proposal pass the same guard as a read.
#[test]
fn no_management_text_steers_the_terminal() {
    let text = "Docs\u{1b}[2K\u{202e}  on\n\tnext\n";
    let shown = "Docs\\u{1b}[2K\\u{202e}  on\n\tnext\n";
    assert_eq!(
        written("job show", false, Answer::new(json!({"name": text}), text)),
        (0, shown.into(), String::new())
    );
    let (_, stdout, _) = written("job show", true, Answer::new(json!({"name": text}), text));
    assert_eq!(
        serde_json::from_str::<Value>(&stdout).unwrap()["data"]["name"],
        text
    );
    assert_eq!(
        written("job show", false, Err(refused("x", "No \u{1b}[2K."))),
        (1, String::new(), "airk: No \\u{1b}[2K.\n".into())
    );
    let mut proposal = Vec::new();
    let _ = review::Terminal {
        input: &mut std::io::empty(),
        output: &mut proposal,
    }
    .agrees(text, None);
    assert_eq!(
        String::from_utf8(proposal).unwrap(),
        format!("{shown}Apply this change? [y/N] ")
    );
}

#[test]
fn a_name_means_one_folder_or_group() {
    let native = Library::new();
    let library = Catalog::read(&native).unwrap();
    let base = |text: &str| crate::contract::reads::read_base(text).unwrap();
    for (text, expected) in [
        ("Payments", PAYMENTS),
        ("payments", PAYMENTS),
        (PAYMENTS, PAYMENTS),
        ("folder:Docs", DOCS),
        ("Everything", EVERYTHING),
        ("group:Specs", SPECS),
        (SPECS, SPECS),
    ] {
        let id = match library.scope(&base(text)) {
            Ok(Scope::Folder(folder)) => folder.id.to_string(),
            Ok(Scope::Group(group)) => group.id.to_string(),
            Err(failure) => panic!("{text}: {}", failure.error.message),
        };
        assert_eq!(id, expected, "{text}");
    }
    for unknown in ["Nothing", "folder:Everything", "group:Payments"] {
        assert_eq!(
            refusal_of(library.scope(&base(unknown))),
            (ExitClass::Refused, "scope_name_unknown".into()),
            "{unknown}"
        );
    }
    // The same name for a folder and a group, then for two folders.
    native.groups.borrow_mut()[0].name = "Payments".into();
    let library = Catalog::read(&native).unwrap();
    assert_eq!(
        refusal_of(library.scope(&base("Payments"))).1,
        "scope_name_ambiguous"
    );
    assert!(library.scope(&base("folder:Payments")).is_ok());
    assert!(library.scope(&base("group:Payments")).is_ok());
    native.indexes.borrow_mut()[1].name = "PAYMENTS".into();
    let library = Catalog::read(&native).unwrap();
    assert!(library.folder("Payments").is_ok(), "an exact name wins");
    assert_eq!(
        refusal_of(library.folder("payments")).1,
        "scope_name_ambiguous"
    );
}

#[test]
fn a_removed_folder_is_not_listed_or_found() {
    let native = Library::new();
    native.indexes.borrow_mut()[0].tombstone = true;
    let library = Catalog::read(&native).unwrap();
    assert_eq!(library.folders().count(), 1);
    assert_eq!(
        refusal_of(library.folder("Payments")).1,
        "scope_name_unknown"
    );
    assert_eq!(refusal_of(library.folder(PAYMENTS)).1, "scope_name_unknown");
}

/// Index work covers complete folders. A group that takes only a part of one
/// is refused, and names it.
#[test]
fn a_group_expands_to_whole_folders_or_is_refused() {
    let expand = |native: &Library, text: &str| {
        let base = crate::contract::reads::read_base(text).unwrap();
        Catalog::read(native)
            .unwrap()
            .whole_folders(native, &base)
            .map(|folders| {
                folders
                    .into_iter()
                    .map(|folder| folder.name)
                    .collect::<Vec<_>>()
            })
    };
    let native = Library::new();
    assert_eq!(expand(&native, "Everything").unwrap(), ["Payments", "Docs"]);
    assert_eq!(expand(&native, "Docs").unwrap(), ["Docs"]);
    let partial = expand(&native, "Specs").unwrap_err();
    assert_eq!(partial.error.code, "partial_group");
    assert!(partial.error.message.contains("only parts of Docs"));
    let check = format!("airk index status --in {DOCS}");
    assert_eq!(partial.error.hint, Some(check), "an ID needs no quoting");

    // Each of these leaves a part of Docs out.
    let docs = |rules: Vec<GroupRule>| {
        let native = Library::new();
        native.members.borrow_mut()[1].rules = rules;
        refusal_of(expand(&native, "Everything")).1
    };
    let whole = |id: &str, root: &str| rule(id, DOCS, root, "", RuleMode::Subtree);
    let (first, second, third) = (
        "rule_09090909090909090909090909090909",
        "rule_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
        "rule_0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c",
    );
    assert_eq!(
        docs(vec![whole(first, DOCS_ROOT)]),
        "partial_group",
        "one root"
    );
    assert_eq!(
        docs(vec![
            whole(first, DOCS_ROOT),
            whole(second, SHARED_ROOT),
            rule(third, DOCS, DOCS_ROOT, "old", RuleMode::Exclude),
        ]),
        "partial_group",
        "an exclusion"
    );
    assert_eq!(
        docs(vec![
            rule(first, DOCS, DOCS_ROOT, "", RuleMode::Repository),
            whole(second, SHARED_ROOT),
        ]),
        "partial_group",
        "a repository rule leaves nested repositories out"
    );
    // A root that is off holds nothing to index.
    let native = Library::new();
    native.sources.borrow_mut()[2].enabled = false;
    native.members.borrow_mut()[1].rules = vec![whole(first, DOCS_ROOT)];
    assert_eq!(expand(&native, "Everything").unwrap(), ["Payments", "Docs"]);

    let native = Library::new();
    native.members.borrow_mut().clear();
    assert_eq!(
        refusal_of(expand(&native, "Everything")).1,
        "selection_empty"
    );
}

/// All pages of one read come from one revision, and a cursor must advance.
#[test]
fn a_library_that_changes_between_pages_is_refused() {
    let native = Library::new();
    let first = Catalog::read(&native).unwrap();
    native.revision.set(10);
    assert_eq!(
        refusal_of(first.whole_folders(
            &native,
            &crate::contract::reads::read_base("Everything").unwrap()
        ))
        .1,
        "catalog_revision_changed"
    );
    let endless = || {
        let ControlResponse::CatalogPage {
            mut page,
            capabilities,
        } = Library::new().page(&CatalogPageRequest {
            kind: CatalogKind::Indexes,
            index_id: None,
            project_id: None,
            after: None,
            expected_catalog_revision: None,
            limit: 1,
            max_bytes: 1024,
        })
        else {
            panic!("a page")
        };
        page.continuation = Some(CatalogCursor {
            kind: CatalogKind::Indexes,
            namespace: page.namespace,
            revision: page.revision,
            after: PAYMENTS.into(),
            index_id: None,
            project_id: None,
        });
        Ok(ControlResponse::CatalogPage { page, capabilities })
    };
    let native = Library::new().script("catalog_page", [endless(), endless(), endless()]);
    assert_eq!(
        refusal_of(Catalog::read(&native)).1,
        "catalog_revision_changed"
    );
    assert_eq!(native.count("catalog_page"), 2);
}

/// A lost answer to a change exits 6 and names the read that settles it. A
/// definite refusal does not.
#[test]
fn only_a_lost_change_has_an_unknown_outcome() {
    let ask = || ControlMethod::LifecycleStatus;
    let native = Library::new().script(
        "lifecycle_status",
        [lost(), failure("registry_busy"), lost()],
    );
    let failure = native.change(ask(), "airk service status").err().unwrap();
    assert_eq!(failure.class, ExitClass::OutcomeUnknown);
    assert_eq!(failure.error.code, "service_request_outcome_unknown");
    assert_eq!(failure.error.hint.as_deref(), Some("airk service status"));
    assert!(!failure.error.retryable);
    let busy = refusal(&native.change(ask(), "airk service status").unwrap());
    assert_eq!(
        (busy.class, busy.error.code.as_str(), busy.error.retryable),
        (ExitClass::Refused, "registry_busy", true)
    );
    let read = native.ask(ask()).err().unwrap();
    assert_eq!(read.class, ExitClass::Internal);
}

/// The whole folders that `text` names.
pub(super) fn folders_of(native: &Library, text: &str) -> Vec<Folder> {
    let base = crate::contract::reads::read_base(text).unwrap();
    Catalog::read(native)
        .unwrap()
        .whole_folders(native, &base)
        .unwrap()
}
