// SPDX-License-Identifier: Apache-2.0
//! Native permanent-source enforcement and resumable removal publication.
use crate::Kernel;

fn policy_observation_time() -> Result<u64> {
    Ok(u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )?)
}
use airk_core::{
    catalog_policy::SourcePolicyApplyReport,
    identity::{Incarnation, Sha256Digest},
    source_policy::SourcePolicy,
};
use airk_store::current::{
    ArtifactChange, CurrentRead,
    plain_writer::PlainResource,
    policy_capsule::{PolicyCapsule, PolicyRemovalPlan},
    postings::Lookup,
};
use anyhow::{Context, Result, ensure};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

pub use airk_store::current::source_policy::SourcePolicyReadUnavailable;

fn require_public_capture_path(path: &std::path::Path) -> Result<()> {
    let absolute = std::path::absolute(path)?;
    ensure!(
        !airk_core::source_policy::retained_agent_edit_path(
            absolute
                .to_str()
                .ok_or(airk_core::scoped_reads::ScopeReadRefused)?
        ),
        airk_core::scoped_reads::ScopeReadRefused
    );
    Ok(())
}

pub(crate) struct PolicyInputEpoch(Arc<AtomicBool>);
impl PolicyInputEpoch {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(!self.0.load(Ordering::Acquire), SourcePolicyReadUnavailable);
        Ok(())
    }
}

type RuntimeMap = std::collections::BTreeMap<PathBuf, Weak<Mutex<PolicyRuntime>>>;
static RUNTIMES: OnceLock<Mutex<RuntimeMap>> = OnceLock::new();

/// Every hosted owner shares the process-wide binding map. Its entries are
/// weak handles inserted whole, so a panic in one owner while it held the map
/// lock (for example while loading a capsule) cannot leave a half-updated
/// entry. Keep every live binding: discarding one would let a later Kernel
/// for the same directory create a second, unfenced runtime. A poisoned
/// runtime itself stays poisoned and fails closed for its own collection.
fn lock_runtimes(runtimes: &Mutex<RuntimeMap>) -> std::sync::MutexGuard<'_, RuntimeMap> {
    runtimes.lock().unwrap_or_else(|poisoned| {
        let mut map = poisoned.into_inner();
        map.retain(|_, runtime| runtime.strong_count() > 0);
        runtimes.clear_poison();
        map
    })
}

/// Forget expired policy bindings under `collection_directory` when its owner
/// exits. A binding still held by another live Kernel in this process stays,
/// so every Kernel for that directory keeps sharing one epoch witness.
pub(crate) fn release_expired_runtimes(collection_directory: &std::path::Path) {
    let Some(runtimes) = RUNTIMES.get() else {
        return;
    };
    let mut prefixes = vec![collection_directory.to_path_buf()];
    prefixes.extend(std::path::absolute(collection_directory).ok());
    prefixes.extend(collection_directory.canonicalize().ok());
    release_expired_under(&mut lock_runtimes(runtimes), &prefixes);
}

fn release_expired_under(map: &mut RuntimeMap, prefixes: &[PathBuf]) {
    map.retain(|directory, runtime| {
        runtime.strong_count() > 0 || !prefixes.iter().any(|prefix| directory.starts_with(prefix))
    });
}

pub(crate) struct PolicyRuntime {
    directory: PathBuf,
    expected: Option<Arc<SourcePolicy>>,
    authoritative: bool,
    capsule: Option<PolicyCapsule>,
    retained_policy_digest: Option<Sha256Digest>,
    required_policy_digest: Option<Sha256Digest>,
    retained_policy_unknown: bool,
    fence: Arc<AtomicBool>,
    /// See [`Kernel::set_remembered_folders`].
    pub(crate) remembered: airk_ingest::remembered_folders::RememberedFolders,
}

impl PolicyRuntime {
    pub(crate) fn shared_load(directory: PathBuf) -> Result<Arc<Mutex<Self>>> {
        // Independently opened Kernels in one process share the exact same epoch
        // witness. Cross-process native owners additionally require worker drain
        // and a fresh authoritative registry binding before admission.
        let mut existing = std::path::absolute(&directory)?;
        let mut missing = Vec::new();
        let directory = loop {
            match existing.canonicalize() {
                Ok(mut canonical) => {
                    for component in missing.into_iter().rev() {
                        canonical.push(component);
                    }
                    break canonical;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    missing.push(
                        existing
                            .file_name()
                            .context("policy path has no existing ancestor")?
                            .to_owned(),
                    );
                    ensure!(existing.pop(), "policy path has no existing ancestor");
                }
                Err(error) => return Err(error.into()),
            }
        };
        let mut runtimes = lock_runtimes(RUNTIMES.get_or_init(Default::default));
        if let Some(current) = runtimes.get(&directory).and_then(Weak::upgrade) {
            return Ok(current);
        }
        runtimes.retain(|_, runtime| runtime.strong_count() > 0);
        ensure!(
            runtimes.len() < 4096,
            "source policy runtime binding capacity exceeded"
        );
        let state = Arc::new(Mutex::new(Self::load(directory.clone())?));
        runtimes.insert(directory, Arc::downgrade(&state));
        Ok(state)
    }
    pub(crate) fn load(directory: PathBuf) -> Result<Self> {
        let capsule = PolicyCapsule::load(&directory)?;
        Ok(Self {
            directory,
            expected: capsule
                .as_ref()
                .map(|capsule| Arc::new(capsule.policy.clone())),
            authoritative: false,
            capsule,
            retained_policy_digest: None,
            required_policy_digest: None,
            retained_policy_unknown: false,
            fence: Arc::new(AtomicBool::new(false)),
            remembered: Default::default(),
        })
    }
    fn ready(&self) -> Result<Option<Arc<SourcePolicy>>> {
        match (&self.expected, &self.capsule) {
            (None, None)
                if self.retained_policy_digest.is_none()
                    && self.required_policy_digest.is_none()
                    && !self.retained_policy_unknown =>
            {
                Ok(None)
            }
            (Some(expected), Some(capsule))
                if **expected == capsule.policy
                    && capsule.application.is_some()
                    && self
                        .required_policy_digest
                        .is_none_or(|digest| capsule.policy.identity().ok() == Some(digest))
                    && self
                        .retained_policy_digest
                        .is_none_or(|digest| capsule.policy.identity().ok() == Some(digest)) =>
            {
                Ok(Some(expected.clone()))
            }
            _ => Err(SourcePolicyReadUnavailable.into()),
        }
    }
}

/// Whether `policy` excludes a folder that the policy before it did not. An
/// attempt that is repeated no longer knows, so it counts as one that does.
fn adds_followed_folder(before: Option<&PolicyCapsule>, policy: &SourcePolicy) -> bool {
    before.is_none_or(|before| {
        before.policy == *policy
            || policy.denies.iter().any(|rule| {
                airk_core::remembered_folders::follows(rule)
                    && !before
                        .policy
                        .denies
                        .iter()
                        .any(|other| other.rule_id == rule.rule_id)
            })
    })
}

/// The last scan may have found an excluded folder at another path than the one
/// it has now. Before reads open again, the files of such a folder leave the
/// index, and those of folders that are gone (Decision 210).
struct PublishedFolders<'a> {
    remembered: Option<&'a airk_ingest::remembered_folders::RememberedFolders>,
    kept: std::collections::HashMap<PathBuf, bool>,
}

impl<'a> PublishedFolders<'a> {
    fn new(
        checked: bool,
        remembered: &'a airk_ingest::remembered_folders::RememberedFolders,
    ) -> Self {
        Self {
            remembered: checked.then_some(remembered),
            kept: Default::default(),
        }
    }

    fn require_sources(&self, policy: &SourcePolicy) -> Result<()> {
        let Some(remembered) = self.remembered else {
            return Ok(());
        };
        for root in &policy.roots {
            ensure!(
                airk_ingest::may_stay(std::path::Path::new(&root.canonical_path), remembered),
                crate::service_projects::SourceUnavailable
            );
        }
        Ok(())
    }

    fn keep(&mut self, source: &airk_store::roots::SourceLocation) -> bool {
        let Some(remembered) = self.remembered else {
            return true;
        };
        let path = std::path::Path::new(&source.root).join(&source.relative_path);
        let Some(directory) = path.parent() else {
            return true;
        };
        if let Some(kept) = self.kept.get(directory) {
            return *kept;
        }
        let kept = airk_ingest::may_stay(directory, remembered);
        self.kept.insert(directory.to_path_buf(), kept);
        kept
    }
}

impl Kernel {
    pub(crate) fn source_policy_input_epoch(&self) -> Result<PolicyInputEpoch> {
        let runtime = self
            .source_policy
            .lock()
            .map_err(|_| SourcePolicyReadUnavailable)?;
        runtime.ready()?;
        Ok(PolicyInputEpoch(runtime.fence.clone()))
    }
    pub(crate) fn observe_retained_source_policy(&self) -> Result<()> {
        let required = self
            .service_collection
            .as_ref()
            .and_then(|collection| collection.required_source_policy());
        let observed = (|| -> Result<_> {
            Ok(if let Some(scope) = self.current_scope()? {
                self.store
                    .current_read(&scope)?
                    .collection_state()?
                    .and_then(|state| state.configuration.source_policy_digest)
            } else {
                None
            })
        })();
        let mut runtime = self
            .source_policy
            .lock()
            .map_err(|_| SourcePolicyReadUnavailable)?;
        if let Some(required) = required {
            runtime.required_policy_digest = Some(required.digest);
        }
        match observed {
            Ok(Some(marker)) => runtime.retained_policy_digest = Some(marker),
            Ok(None) => (),
            // Preserve diagnostics/recovery construction. Unreadable retained
            // metadata is unknown, never evidence of an empty policy. Native
            // registry absence can separately establish an empty-policy repair.
            // A diagnostic reopen in this process shares the native owner's
            // live binding. A failed retained read cannot erase that authority.
            // Confirmed retained digests still fence conflicting empty policy.
            Err(error) => {
                if let Some(authority) = error.downcast_ref::<airk_store::current::collection::RefusedPublicationAuthority>() {
                    runtime.retained_policy_digest = authority.source_policy_digest;
                    runtime.retained_policy_unknown = false;
                } else if !runtime.authoritative {
                    runtime.retained_policy_unknown = true;
                }
            }
        }
        Ok(())
    }
    /// The native worker binds this immediately after construction, before any
    /// evidence, source, rebuild or helper work. The registry supplies authority;
    /// the capsule is only a durable enforcement copy and cannot widen it.
    pub fn with_expected_source_policy(&self, expected: Option<SourcePolicy>) -> Result<Self> {
        if let Some(policy) = &expected {
            self.validate_source_policy_binding(policy)?;
        }
        let mut state = self
            .source_policy
            .lock()
            .map_err(|_| SourcePolicyReadUnavailable)?;
        state.fence.store(true, Ordering::Release);
        state.fence = Arc::new(AtomicBool::new(false));
        state.expected = expected.map(Arc::new);
        state.authoritative = true;
        if state.expected.is_none() {
            state.retained_policy_unknown = false;
        }
        Ok(self.clone())
    }

    fn validate_source_policy_binding(&self, policy: &SourcePolicy) -> Result<()> {
        policy.validate()?;
        let binding = airk_core::service::ProjectRegistration::new(
            self.root_id(),
            self.data_root
                .to_str()
                .context("non-UTF-8 policy storage")?
                .into(),
            self.collection.clone(),
        )?
        .binding;
        ensure!(
            policy.owner_binding == binding
                && policy.collection == self.collection
                && policy
                    .roots
                    .iter()
                    .any(|root| root.owner && root.canonical_path == self.root_id()),
            "permanent source policy belongs to another native index"
        );
        Ok(())
    }

    pub(crate) fn source_policy_for_work(&self) -> Result<Option<Arc<SourcePolicy>>> {
        self.source_policy
            .lock()
            .map_err(|_| SourcePolicyReadUnavailable)?
            .ready()
    }

    pub(crate) fn with_rebuild_source_policy<T>(
        &self,
        legacy: bool,
        rebuild: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let runtime = self
            .source_policy
            .lock()
            .map_err(|_| SourcePolicyReadUnavailable)?;
        // A legacy store or a pending legacy disposal can hide retained policy.
        // Only a binding from the owner can authorize removal.
        ensure!(
            !legacy || runtime.authoritative,
            SourcePolicyReadUnavailable
        );
        runtime.ready()?;
        rebuild()
    }

    /// The digest of the exclusions that scans run with, if there are any.
    pub fn source_policy_digest(&self) -> Result<Option<Sha256Digest>> {
        self.source_policy_for_work()?
            .map(|policy| policy.identity())
            .transpose()
    }

    pub(crate) fn expected_policy_full_scope(&self) -> bool {
        let Ok(state) = self.source_policy.lock() else {
            return false;
        };
        let Some(policy) = state.expected.clone() else {
            return false;
        };
        drop(state);
        self.policy_observation_has_full_scope(&policy)
    }

    /// The locally persisted source-policy application report for the active
    /// capsule, even after `physical_cleanup_pending` has cleared (used to
    /// reconcile a catalog write that failed after the local capsule saved).
    pub fn applied_source_policy_report(&self) -> Result<Option<SourcePolicyApplyReport>> {
        let state = self
            .source_policy
            .lock()
            .map_err(|_| SourcePolicyReadUnavailable)?;
        let matching = match &state.expected {
            Some(expected) => state
                .capsule
                .as_ref()
                .filter(|capsule| capsule.policy == **expected),
            None => state.capsule.as_ref(),
        };
        Ok(matching.and_then(|capsule| capsule.application.clone()))
    }

    pub(crate) fn require_source_policy_scope(&self) -> Result<()> {
        let state = self
            .source_policy
            .lock()
            .map_err(|_| SourcePolicyReadUnavailable)?;
        self.require_scoped_policy_binding(state.expected.as_deref())
    }

    pub(crate) fn require_source_policy_source(&self, root: &str, path: &str) -> Result<()> {
        ensure!(
            !airk_core::source_policy::source_root_is_reserved(root)
                && !airk_core::source_policy::source_root_is_reserved(path),
            airk_core::scoped_reads::ScopeReadRefused
        );
        if let Some(policy) = self.source_policy_for_work()? {
            ensure!(
                airk_ingest::permanent_policy::allows_checked(&policy, root, path, false)?,
                SourcePolicyReadUnavailable
            );
            airk_ingest::permanent_policy::qualify_source_access(&policy, root, path)?;
        }
        Ok(())
    }

    pub(crate) fn selected_source_policy(
        &self,
        root: &str,
    ) -> Result<airk_ingest::source_scope::SelectedSourcePolicy> {
        airk_ingest::source_scope::SelectedSourcePolicy::with_source_policy(
            std::path::Path::new(root),
            &self.data_root,
            self.source_policy_for_work()?.as_deref(),
            &self.remembered_folders(),
        )
    }

    pub(crate) fn require_source_policy_input(&self, path: &std::path::Path) -> Result<()> {
        self.require_source_policy_capture_path(path)?;
        self.require_source_policy_capture_path(&path.canonicalize()?)
    }

    /// Authorize the exact spelling supplied to protected capture, without
    /// resolving it a second time and changing the path that was authorized.
    pub(crate) fn require_source_policy_capture_path(&self, path: &std::path::Path) -> Result<()> {
        require_public_capture_path(path)?;
        let Some(policy) = self.source_policy_for_work()? else {
            return Ok(());
        };
        let absolute = std::path::absolute(path)?;
        ensure!(
            airk_ingest::permanent_policy::allows_absolute_input_checked(&policy, &absolute)?,
            SourcePolicyReadUnavailable
        );
        Ok(())
    }

    pub(crate) fn attach_source_policy_read(&self, read: &Arc<CurrentRead>) -> Result<()> {
        let state = self
            .source_policy
            .lock()
            .map_err(|_| SourcePolicyReadUnavailable)?;
        let policy = state.ready()?;
        self.require_scoped_policy_binding(policy.as_deref())?;
        read.attach_source_policy_fence(state.fence.clone())?;
        if let Some(policy) = policy {
            let applied = read
                .collection_state()?
                .context(SourcePolicyReadUnavailable)?;
            ensure!(
                applied.configuration.source_policy_digest == Some(policy.identity()?),
                SourcePolicyReadUnavailable
            );
            read.attach_source_policy(
                policy,
                airk_ingest::permanent_policy::allows,
                state.fence.clone(),
            )?;
        }
        Ok(())
    }

    pub fn source_policy_status(&self) -> Result<Option<SourcePolicyApplyReport>> {
        let state = self
            .source_policy
            .lock()
            .map_err(|_| SourcePolicyReadUnavailable)?;
        if let Some(policy) = state.ready()? {
            ensure!(
                self.policy_observation_has_full_scope(&policy),
                airk_core::scoped_reads::ScopeReadRefused
            );
        }
        let mut application = state
            .capsule
            .as_ref()
            .and_then(|capsule| capsule.application.clone());
        drop(state);
        if let Some(report) = &mut application {
            airk_store::diagnostics::project_policy_application(report);
        }
        Ok(application)
    }

    /// Metadata-only observation of the selected index; selectors/source paths
    /// are deliberately absent so status cannot disclose other granted prefixes.
    pub fn source_policy_observation(&self) -> Result<Option<serde_json::Value>> {
        let state = self
            .source_policy
            .lock()
            .map_err(|_| SourcePolicyReadUnavailable)?;
        if self
            .require_scoped_policy_binding(state.expected.as_deref())
            .is_err()
        {
            return Ok(Some(
                serde_json::json!({"state":"scope_unavailable","application":null,"application_omission":{"reason":"scope_unavailable"}}),
            ));
        }
        let Some(policy) = &state.expected else {
            return Ok((state.capsule.is_some() || state.required_policy_digest.is_some() || state.retained_policy_digest.is_some() || state.retained_policy_unknown).then(||serde_json::json!({"state":"authority_mismatch","policy_digest":state.required_policy_digest.or(state.retained_policy_digest),"blocked":true,"removal_pending":true})));
        };
        let matching = state
            .capsule
            .as_ref()
            .filter(|capsule| capsule.policy == **policy);
        let report = matching.and_then(|capsule| capsule.application.as_ref());
        let blocked = report.is_none() || airk_ingest::permanent_policy::restricts(policy);
        let mut observation = serde_json::json!({"policy_digest":policy.identity()?,"policy_epoch":policy.epoch,"operation_id":matching.map(|capsule|capsule.operation_id),"blocked":blocked,"removal_pending":report.is_none()});
        if airk_ingest::permanent_policy::restricts(policy) {
            observation["control_dependencies"] =
                serde_json::to_value(airk_ingest::permanent_policy::control_dependencies())?;
        }
        if self.policy_observation_has_full_scope(policy) {
            let mut application = report.cloned();
            drop(state);
            if let Some(report) = &mut application {
                airk_store::diagnostics::project_policy_application(report);
            }
            observation["application"] = serde_json::to_value(application)?;
        } else {
            observation["application"] = serde_json::Value::Null;
            observation["application_omission"] = serde_json::json!({"reason":"selected_scope","detail":"Index-wide removal and reclamation observations require complete source scope."});
        }
        Ok(Some(observation))
    }

    /// The folders that AIRK left out because the index was over a size limit.
    /// An index status holds them, which only a reader of the whole index gets.
    pub(crate) fn left_out_for_size(
        &self,
    ) -> Result<Option<airk_core::source_policy::LeftOutForSize>> {
        Ok(self
            .source_policy_for_work()?
            .and_then(|policy| airk_core::source_policy::LeftOutForSize::of(&policy)))
    }

    /// Only an exact registry-admitted Configure job calls this operation. The
    /// caller has drained old workers and closed all ordinary read delivery.
    /// Persist the deny before publication, and never read or change source files.
    pub fn apply_source_policy(
        &self,
        policy: &SourcePolicy,
        operation_id: Incarnation,
    ) -> Result<SourcePolicyApplyReport> {
        self.require_unrestricted_read()?;
        self.validate_source_policy_binding(policy)?;
        crate::service_execution::progress_activity(Some(
            airk_core::service_progress::WorkActivity::ApplyingExclusion,
        ));
        crate::service_execution::progress_phase(airk_core::service_progress::WorkPhase::Preparing);
        crate::service_execution::checkpoint()?;
        let mut selected = self.clone();
        // The caller's selection, if there is one, remains an external
        // reader. The write phase holds only its own replacement and writer
        // leases after Collection releases its shared selection.
        selected.service_selection = None;
        selected.request_publication = None;
        let capsule = if let Some(collection) = &self.service_collection {
            collection.with_selected_writer(|store, writer| {
                selected.store = self.inherit_shared_models(store.clone())?;
                selected.publish_source_policy(policy, operation_id, writer)
            })?
        } else {
            let writer = selected.store.lock()?;
            selected.publish_source_policy(policy, operation_id, &writer)?
        };
        // Maintenance takes its own replacement and writer leases.
        selected.finish_source_policy_cleanup(capsule)
    }

    #[cfg(test)]
    pub(crate) fn on_test_removal_batch() {
        tests::run_removal_batch_hook();
    }

    #[cfg(test)]
    pub(crate) fn on_test_payload_batch() {
        tests::run_payload_batch_hook();
    }

    fn publish_source_policy(
        &self,
        policy: &SourcePolicy,
        operation_id: Incarnation,
        writer: &airk_store::WriterLock,
    ) -> Result<PolicyCapsule> {
        if let Some(scope) = self.current_scope()? {
            crate::current::recover_current(&self.store, &self.collection_quota()?, &scope)?;
        }
        let quota = self.collection_quota()?;
        let reservation = self.publication_reservation_with_limit(64 << 20)?;
        let remembered = self.remembered_folders();
        let mut folders_checked = false;
        let mut capsule = {
            let mut state = self
                .source_policy
                .lock()
                .map_err(|_| SourcePolicyReadUnavailable)?;
            if remembered.any() {
                folders_checked = adds_followed_folder(state.capsule.as_ref(), policy);
            }
            if state.authoritative {
                ensure!(
                    state.expected.as_deref() == Some(policy),
                    "policy configuration differs from admitted native authority"
                );
            }
            if let Some(current) = &state.capsule {
                ensure!(
                    current.policy.index_id == policy.index_id
                        && current.policy.epoch <= policy.epoch,
                    "policy update would replace identity or regress its epoch"
                );
                if current.policy.epoch == policy.epoch {
                    ensure!(
                        current.policy == *policy && current.operation_id == operation_id,
                        "policy epoch belongs to another operation"
                    );
                }
            }
            let capsule = match &state.capsule {
                Some(current)
                    if current.policy == *policy && current.operation_id == operation_id =>
                {
                    current.clone()
                }
                _ => PolicyCapsule {
                    schema: 1,
                    policy: policy.clone(),
                    operation_id,
                    application: None,
                    planned_removal: None,
                },
            };
            state.fence.store(true, Ordering::Release);
            state.fence = Arc::new(AtomicBool::new(false));
            state.expected = Some(Arc::new(policy.clone()));
            // Charge metadata before replacing its durable entry. A failed save
            // leaves this process unavailable; registry admission remains denied.
            reservation.charge(airk_core::source_policy::MAX_POLICY_BYTES as u64 + 32768)?;
            if let Some(collection) = &self.service_collection {
                collection.retain_source_policy_with_quota(policy, &quota)?;
                state.required_policy_digest = Some(policy.identity()?);
            }
            capsule.save(&state.directory)?;
            state.capsule = Some(capsule.clone());
            capsule
        };
        let restricts = airk_ingest::permanent_policy::restricts(policy);
        if capsule.application.is_some() && restricts && self.current_scope()?.is_some() {
            // Also fence replay of a receipt left by an older owner.
            self.store
                .with_current_reader_exclusion(writer, || Ok(()))?;
        }
        if capsule.application.is_none() {
            for rule in &policy.denies {
                let root = policy
                    .roots
                    .iter()
                    .find(|root| root.id == rule.source_root_id)
                    .context("policy root missing")?;
                airk_ingest::permanent_policy::qualify(
                    policy,
                    &root.canonical_path,
                    &rule.path,
                    rule.kind == airk_core::index_catalog::PathScope::Subtree,
                )?;
            }
            let scope = self.current_scope()?;
            let mut removed_artifacts = 0;
            let removal_publication = if let Some(scope) = scope {
                let read = self.store.current_build_read(&scope, writer)?;
                let state = read
                    .collection_state()?
                    .context("policy removal requires applied collection metadata")?;
                let paths = read.lookup_paths(Lookup::Files, "", None, 100_000)?;
                ensure!(
                    paths.next_after.is_none() && paths.paths.len() as u64 == state.counts.files,
                    "policy removal inventory exceeds its complete proof budget"
                );
                if state.configuration.source_policy_digest == Some(policy.identity()?) {
                    let plan = capsule
                        .planned_removal
                        .as_ref()
                        .context("policy publication has no saved native removal plan")?;
                    let current = crate::current::runtime::revision(read.token()?);
                    ensure!(
                        current.incarnation == plan.base.incarnation
                            && current.generation > plan.base.generation,
                        "policy removal publication does not advance its saved base"
                    );
                    for path in &paths.paths {
                        let source = airk_store::roots::source_location(
                            &self.root_id(),
                            &state.configuration.roots,
                            path,
                        )?;
                        ensure!(
                            airk_ingest::permanent_policy::allows_checked(
                                policy,
                                &source.root,
                                &source.relative_path,
                                false
                            )?,
                            "policy removal publication still retains denied evidence"
                        );
                    }
                    // A crash can occur after publication and before saving the
                    // application receipt. Reuse its exact planned accounting.
                    removed_artifacts = plan.removed_artifacts;
                    drop(read);
                    if restricts || removed_artifacts > 0 {
                        self.store
                            .with_current_reader_exclusion(writer, || Ok(()))?;
                    }
                    Some(current)
                } else {
                    let base = crate::current::runtime::revision(read.token()?);
                    if let Some(plan) = &capsule.planned_removal {
                        ensure!(
                            plan.base == base,
                            "policy removal base changed before publication"
                        );
                    }
                    let mut changes = Vec::new();
                    let mut folders = PublishedFolders::new(folders_checked, &remembered);
                    folders.require_sources(policy)?;
                    for (checked, path) in paths.paths.into_iter().enumerate() {
                        if checked % 256 == 0 {
                            crate::service_execution::checkpoint()?;
                        }
                        let source = airk_store::roots::source_location(
                            &self.root_id(),
                            &state.configuration.roots,
                            &path,
                        )?;
                        if !airk_ingest::permanent_policy::allows_checked(
                            policy,
                            &source.root,
                            &source.relative_path,
                            false,
                        )? || !folders.keep(&source)
                        {
                            changes.push(ArtifactChange::Delete(path));
                        }
                    }
                    // A source folder that went away meanwhile kept nothing.
                    folders.require_sources(policy)?;
                    removed_artifacts = changes.len() as u64;
                    crate::service_execution::progress_total_files(Some(removed_artifacts));
                    let mut retired_components = Vec::new();
                    if read.resource_reference("analysis")?.is_some() {
                        retired_components.push("analysis".into());
                    }
                    if let Some(plan) = &capsule.planned_removal {
                        ensure!(
                            // Folders can move between two attempts. Nothing was
                            // published from the earlier plan yet.
                            (plan.removed_artifacts == removed_artifacts || folders_checked)
                                && plan.retired_components == retired_components,
                            "policy removal plan changed before publication"
                        );
                    }
                    capsule.planned_removal = Some(PolicyRemovalPlan {
                        base,
                        removed_artifacts,
                        retired_components,
                    });
                    {
                        let mut runtime = self
                            .source_policy
                            .lock()
                            .map_err(|_| SourcePolicyReadUnavailable)?;
                        capsule.save(&runtime.directory)?;
                        runtime.capsule = Some(capsule.clone());
                    }
                    let mut configuration = state.configuration;
                    configuration.source_policy_digest = Some(policy.identity()?);
                    // Imported analysis can retain cross-file references.
                    let mut resources = vec![PlainResource {
                        key: "analysis".into(),
                        body: None,
                    }];
                    if let Some(change) = crate::current::progress::trim_work_resource(
                        &read,
                        &self.store,
                        state
                            .counts
                            .files
                            .checked_sub(removed_artifacts)
                            .context("policy file count underflow")?,
                    )? {
                        resources.push(change);
                    }
                    drop(read);
                    let publish = || {
                        let mut on_progress =
                            |event: airk_store::index::BatchProgress| -> Result<()> {
                                crate::service_execution::checkpoint()?;
                                match event {
                                    airk_store::index::BatchProgress::FilesRemoved(delta) => {
                                        crate::service_execution::progress_prepared(delta);
                                        #[cfg(test)]
                                        Self::on_test_removal_batch();
                                    }
                                    airk_store::index::BatchProgress::PayloadsChecked(delta) => {
                                        crate::service_execution::progress_phase(
                                            airk_core::service_progress::WorkPhase::Retiring,
                                        );
                                        crate::service_execution::progress_verified(delta);
                                        #[cfg(test)]
                                        Self::on_test_payload_batch();
                                    }
                                }
                                crate::service_execution::checkpoint()?;
                                Ok(())
                            };
                        crate::current::CurrentUpdater {
                            store: &self.store,
                            quota: &quota,
                            scope: &scope,
                            writer,
                            reservation: &reservation,
                            configuration: Some(&configuration),
                        }
                        .apply_with_resources_progress(
                            &changes,
                            resources,
                            &mut on_progress,
                        )
                    };
                    let committed = if restricts || removed_artifacts > 0 {
                        self.store.with_current_reader_exclusion(writer, publish)?
                    } else {
                        publish()?
                    };
                    Some(crate::current::runtime::revision(committed.commit.token))
                }
            } else {
                None
            };
            capsule.application = Some(SourcePolicyApplyReport {
                observed_unix_ms: policy_observation_time()?,
                policy_digest: policy.identity()?,
                operation_id,
                no_index: removal_publication.is_none(),
                removal_publication,
                removed_artifacts,
                physical_cleanup_pending: true,
                reclaimed_files: 0,
                reclaimed_bytes: Some(0),
                cleanup_error: None,
                retired_components: capsule
                    .planned_removal
                    .as_ref()
                    .map_or_else(Vec::new, |plan| plan.retired_components.clone()),
            });
            let mut state = self
                .source_policy
                .lock()
                .map_err(|_| SourcePolicyReadUnavailable)?;
            capsule.save(&state.directory)?;
            state.capsule = Some(capsule.clone());
            if !capsule
                .application
                .as_ref()
                .is_some_and(|report| report.no_index)
            {
                state.retained_policy_digest = Some(policy.identity()?);
            }
            state.retained_policy_unknown = false;
        }
        Ok(capsule)
    }

    /// Record the outcome of an already-executed shared maintenance pass into a
    /// pending source-policy receipt without running a second maintenance pass
    /// (S9). Returns `None` when no local cleanup is pending.
    pub fn record_pending_source_policy_cleanup(
        &self,
        removed_files: u64,
        pending: bool,
    ) -> Result<Option<SourcePolicyApplyReport>> {
        let mut capsule = {
            let state = self
                .source_policy
                .lock()
                .map_err(|_| SourcePolicyReadUnavailable)?;
            let Some(capsule) = state.capsule.as_ref().filter(|capsule| {
                capsule
                    .application
                    .as_ref()
                    .is_some_and(|report| report.physical_cleanup_pending)
            }) else {
                return Ok(None);
            };
            capsule.clone()
        };
        let report = capsule
            .application
            .as_mut()
            .expect("saved policy removal receipt");
        if removed_files > 0 {
            crate::service_execution::progress_verified(removed_files);
        }
        report.reclaimed_files = report
            .reclaimed_files
            .checked_add(removed_files)
            .context("policy reclaimed-file count overflow")?;
        report.physical_cleanup_pending = pending;
        report.cleanup_error = None;
        let report = report.clone();
        let mut state = self
            .source_policy
            .lock()
            .map_err(|_| SourcePolicyReadUnavailable)?;
        capsule.save(&state.directory)?;
        state.capsule = Some(capsule);
        Ok(Some(report))
    }

    /// Finish pending physical object cleanup left after a previous
    /// `apply_source_policy` run (for example during an automatic `Maintain` job).
    pub fn finish_pending_source_policy_cleanup(&self) -> Result<Option<SourcePolicyApplyReport>> {
        let capsule = {
            let state = self
                .source_policy
                .lock()
                .map_err(|_| SourcePolicyReadUnavailable)?;
            state
                .capsule
                .as_ref()
                .filter(|capsule| {
                    capsule
                        .application
                        .as_ref()
                        .is_some_and(|report| report.physical_cleanup_pending)
                })
                .cloned()
        };
        let Some(capsule) = capsule else {
            return Ok(None);
        };
        Ok(Some(self.finish_source_policy_cleanup(capsule)?))
    }

    fn finish_source_policy_cleanup(
        &self,
        mut capsule: PolicyCapsule,
    ) -> Result<SourcePolicyApplyReport> {
        let report = capsule
            .application
            .as_mut()
            .expect("saved policy removal receipt");
        if report.physical_cleanup_pending {
            crate::service_execution::progress_phase(
                airk_core::service_progress::WorkPhase::Retiring,
            );
            let cleanup = if report.no_index {
                if self.service_collection.is_some() {
                    self.retire_service_incarnations().map(|cleanup| {
                        (u64::from(cleanup.removed_files), None, cleanup.pending > 0)
                    })
                } else {
                    Ok((0, Some(0), false))
                }
            } else if self.service_collection.is_some() {
                self.maintain_service_collection().map(|cleanup| {
                    (
                        u64::from(cleanup.removed_files),
                        None,
                        cleanup.pending > 0 || cleanup.pending_objects,
                    )
                })
            } else {
                self.maintain_current().map(|cleanup| {
                    (
                        cleanup.removed_files as u64,
                        Some(cleanup.removed_bytes),
                        cleanup.pending,
                    )
                })
            };
            match cleanup {
                Ok((files, bytes, pending)) => {
                    if files > 0 {
                        crate::service_execution::progress_verified(files);
                    }
                    report.reclaimed_files = report
                        .reclaimed_files
                        .checked_add(files)
                        .context("policy reclaimed-file count overflow")?;
                    report.reclaimed_bytes = report
                        .reclaimed_bytes
                        .zip(bytes)
                        .map(|(previous, bytes)| {
                            previous
                                .checked_add(bytes)
                                .context("policy reclaimed-byte count overflow")
                        })
                        .transpose()?;
                    report.physical_cleanup_pending = pending;
                    report.cleanup_error = None;
                }
                Err(error) => {
                    report.physical_cleanup_pending = true;
                    report.cleanup_error = Some(crate::diagnostics::index_maintenance_error(error));
                }
            }
            report.observed_unix_ms = policy_observation_time()?.max(report.observed_unix_ms);
            let mut state = self
                .source_policy
                .lock()
                .map_err(|_| SourcePolicyReadUnavailable)?;
            capsule.save(&state.directory)?;
            state.capsule = Some(capsule.clone());
        }
        let report = capsule
            .application
            .context("policy application receipt missing")?;
        report.validate()?;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{
        index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
        source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourceRoot},
    };

    #[test]
    fn retained_archive_gates_apply_without_permanent_source_policy() -> Result<()> {
        let (_owner, kernel, _unused_policy) = fixture(false)?;
        assert!(kernel.source_policy_for_work()?.is_none());
        let archive = kernel.root().join(".AiRk/agent-edits/v1/old");
        std::fs::create_dir_all(&archive)?;
        let displaced = archive.join("config.json");
        std::fs::write(&displaced, b"private")?;
        assert!(
            kernel
                .require_source_policy_capture_path(&displaced)
                .is_err()
        );
        assert!(
            kernel
                .require_source_policy_source(archive.to_str().unwrap(), "config.json")
                .is_err()
        );
        assert!(
            kernel
                .require_source_policy_source(
                    &kernel.root_id(),
                    ".airk/agent-edits/v1/old/config.json"
                )
                .is_err()
        );
        assert!(
            kernel
                .require_source_policy_capture_path(&kernel.root().join("public.rs"))
                .is_ok()
        );
        assert_eq!(std::fs::read(&displaced)?, b"private");
        Ok(())
    }

    fn fixture(
        index: bool,
    ) -> Result<(airk_ipc::test_support::PrivateTempDir, Kernel, SourcePolicy)> {
        policy_fixture(index, false)
    }

    fn policy_fixture(
        index: bool,
        service: bool,
    ) -> Result<(airk_ipc::test_support::PrivateTempDir, Kernel, SourcePolicy)> {
        let owner = airk_ipc::test_support::PrivateTempDir::outside_checkout()?;
        let root = owner.path().join("source");
        let data = owner.path().join("data");
        std::fs::create_dir_all(root.join("blocked"))?;
        std::fs::create_dir(&data)?;
        std::fs::write(
            root.join("blocked/private.rs"),
            "pub struct PrivateFixture;\n",
        )?;
        std::fs::write(root.join("public.rs"), "pub struct PublicFixture;\n")?;
        let kernel = if service {
            Kernel::open_service_collection(&root, Some(data), "default")?
        } else {
            Kernel::open(&root, Some(data))?
        };
        kernel.configure_vectors(false)?;
        if index {
            kernel.index()?;
        }
        let source = SourceRootId::from_identity(Incarnation::from_bytes([1; 16]));
        let binding = airk_core::service::ProjectRegistration::new(
            kernel.root_id(),
            kernel.data_root.to_str().unwrap().into(),
            kernel.collection.clone(),
        )?
        .binding;
        let policy = SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
            owner_binding: binding,
            namespace: "collections-1.4".into(),
            collection: kernel.collection.clone(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id: source,
                canonical_path: kernel.root_id(),
                aliases: vec![],
                owner: true,
            }],
            positive_includes: None,
            denies: vec![DenyRule {
                source_root_id: source,
                kind: PathScope::Subtree,
                path: "blocked".into(),
                rule_id: DenyId::from_identity(Incarnation::from_bytes([1; 16])),
                reason: DenyReason::Trim,
                created_epoch: CatalogRevision::INITIAL,
                size: None,
            }],
            generated_files: None,
        };
        Ok((owner, kernel, policy))
    }

    fn detached_runtime(directory: &str) -> Arc<Mutex<PolicyRuntime>> {
        Arc::new(Mutex::new(PolicyRuntime {
            directory: directory.into(),
            expected: None,
            authoritative: false,
            capsule: None,
            retained_policy_digest: None,
            required_policy_digest: None,
            retained_policy_unknown: false,
            fence: Arc::new(AtomicBool::new(false)),
            remembered: airk_ingest::remembered_folders::RememberedFolders::none(),
        }))
    }

    #[test]
    fn poisoned_runtime_map_keeps_live_bindings_and_release_drops_only_expired() {
        let live = detached_runtime("data/one/incarnations/1");
        let sibling = detached_runtime("data/one-two");
        let map = Mutex::new(RuntimeMap::from([
            ("data/one/incarnations/1".into(), Arc::downgrade(&live)),
            ("data/one/incarnations/2".into(), Weak::new()),
            ("data/one-two".into(), Arc::downgrade(&sibling)),
        ]));
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = map.lock().unwrap();
            panic!("owner panicked while holding the shared policy binding map");
        }));
        assert!(panicked.is_err() && map.is_poisoned());
        {
            let recovered = lock_runtimes(&map);
            let binding = recovered[std::path::Path::new("data/one/incarnations/1")]
                .upgrade()
                .expect("live binding survives poison recovery");
            assert!(Arc::ptr_eq(&binding, &live), "no second runtime");
            assert_eq!(recovered.len(), 2);
        }
        assert!(!map.is_poisoned());
        let mut map = map.into_inner().unwrap();
        map.insert("data/one/incarnations/3".into(), Weak::new());
        map.insert("data/two".into(), Weak::new());
        drop(sibling);
        release_expired_under(&mut map, &[PathBuf::from("data/one")]);
        let kept: Vec<_> = map.keys().cloned().collect();
        assert_eq!(
            kept,
            [
                PathBuf::from("data/one/incarnations/1"),
                PathBuf::from("data/one-two"),
                PathBuf::from("data/two"),
            ]
        );
    }

    #[test]
    fn legacy_rebuild_requires_binding_to_the_retained_nonempty_policy() -> Result<()> {
        if !airk_ipc::test_support::enter_isolated_source_test() {
            return Ok(());
        }
        let (_owner, kernel, policy) = fixture(true)?;
        kernel.apply_source_policy(&policy, Incarnation::from_bytes([31; 16]))?;
        let root = kernel.root.clone();
        let data = kernel.data_root.clone();
        let store = kernel.store.clone();
        let scope = kernel.current_scope()?.context("fixture scope missing")?;
        let policy_path = store.directory().join("source-policy.json");
        let saved_policy = std::fs::read(&policy_path)?;
        drop(kernel);

        std::fs::remove_file(store.directory().join("index.sqlite3"))?;
        let legacy = store.directory().join("current.sqlite3");
        let database = rusqlite::Connection::open(&legacy)?;
        database.execute("CREATE TABLE retained_policy(body BLOB NOT NULL)", [])?;
        database.execute("INSERT INTO retained_policy VALUES(?1)", [&saved_policy])?;
        drop(database);
        let previous = std::fs::read(&legacy)?;

        let rebuilt = Kernel::open_collection_for_diagnostics(&root, Some(data), "default")?;
        assert!(
            store
                .current_read(&scope)
                .err()
                .is_some_and(|error| error.is::<airk_store::index::IncompatibleIndex>())
        );
        assert!(
            rebuilt
                .prepare_full_rebuild()
                .unwrap_err()
                .is::<SourcePolicyReadUnavailable>()
        );
        let wrong_authority = rebuilt.with_expected_source_policy(None)?;
        assert!(
            wrong_authority
                .prepare_full_rebuild()
                .unwrap_err()
                .is::<SourcePolicyReadUnavailable>()
        );
        assert_eq!(std::fs::read(&legacy)?, previous);
        assert_eq!(std::fs::read(&policy_path)?, saved_policy);
        let rebuilt = rebuilt.with_expected_source_policy(Some(policy))?;
        assert!(rebuilt.prepare_full_rebuild()?);
        assert!(!legacy.exists());
        rebuilt.reindex()?;
        assert_eq!(rebuilt.list_files("", 10, 8192)?.paths, ["public.rs"]);
        assert_eq!(std::fs::read(&policy_path)?, saved_policy);
        assert_eq!(
            std::fs::read_to_string(root.join("blocked/private.rs"))?,
            "pub struct PrivateFixture;\n"
        );
        Ok(())
    }

    #[test]
    fn interrupted_legacy_rebuild_refuses_a_capsule_without_owner_authority() -> Result<()> {
        if !airk_ipc::test_support::enter_isolated_source_test() {
            return Ok(());
        }
        let (_owner, kernel, policy) = fixture(true)?;
        kernel.apply_source_policy(&policy, Incarnation::from_bytes([32; 16]))?;
        let root = kernel.root.clone();
        let data = kernel.data_root.clone();
        let directory = kernel.store.directory().to_owned();
        let scope = kernel.current_scope()?.context("fixture scope missing")?;
        let capsule = directory.join("source-policy.json");
        let capsule_bytes = std::fs::read(&capsule)?;
        drop(kernel);

        let compatible =
            Kernel::open_collection_for_diagnostics(&root, Some(data.clone()), "default")?;
        assert!(
            !compatible.prepare_full_rebuild()?,
            "compatible index stays available"
        );
        drop(compatible);

        std::fs::remove_file(directory.join("index.sqlite3"))?;
        std::fs::remove_file(directory.join("current-owner.json"))?;
        assert!(!directory.join("current.sqlite3").exists());
        let marker = directory.join("fts5-rebuild.json");
        let marker_bytes = format!(
            r#"{{"version":1,"scope":{}}}"#,
            serde_json::to_string(&scope)?
        );
        std::fs::write(&marker, &marker_bytes)?;
        let remaining = directory.join("current-resources").join("retained-copy");
        std::fs::create_dir_all(remaining.parent().expect("fixture resource parent"))?;
        std::fs::write(&remaining, b"remaining derived fixture bytes")?;

        let reopened = Kernel::open_collection_for_diagnostics(&root, Some(data), "default")?;
        assert_eq!(reopened.source_policy_for_work()?.as_deref(), Some(&policy));
        assert!(!reopened.source_policy.lock().unwrap().authoritative);
        let refusal = reopened.prepare_full_rebuild().unwrap_err();
        assert!(refusal.is::<SourcePolicyReadUnavailable>(), "{refusal:#}");
        assert_eq!(std::fs::read(&marker)?, marker_bytes.as_bytes());
        assert_eq!(
            std::fs::read(&remaining)?,
            b"remaining derived fixture bytes"
        );
        assert_eq!(std::fs::read(&capsule)?, capsule_bytes);

        let bound = reopened.with_expected_source_policy(Some(policy))?;
        assert!(bound.prepare_full_rebuild()?);
        assert!(!marker.exists());
        assert!(!remaining.exists());
        assert_eq!(std::fs::read(&capsule)?, capsule_bytes);
        Ok(())
    }

    #[test]
    fn collection_release_forgets_expired_bindings_and_keeps_live_ones() -> Result<()> {
        let data = crate::unlinked_tempdir()?;
        let live_directory = data.path().join("collections-1.4").join("live");
        let gone_directory = data.path().join("collections-1.4").join("gone");
        std::fs::create_dir_all(&live_directory)?;
        std::fs::create_dir_all(&gone_directory)?;
        let live = PolicyRuntime::shared_load(live_directory.clone())?;
        drop(PolicyRuntime::shared_load(gone_directory.clone())?);
        crate::release_collection_caches(data.path(), "gone");
        crate::release_collection_caches(data.path(), "live");
        let again = PolicyRuntime::shared_load(live_directory.clone())?;
        assert!(
            Arc::ptr_eq(&live, &again),
            "a live binding is never replaced"
        );
        let map = lock_runtimes(RUNTIMES.get().context("runtime map initialized")?);
        assert!(!map.contains_key(&gone_directory.canonicalize()?));
        assert!(
            map.get(&live_directory.canonicalize()?)
                .and_then(Weak::upgrade)
                .is_some_and(|runtime| Arc::ptr_eq(&runtime, &live))
        );
        Ok(())
    }

    #[test]
    fn first_policy_admission_fences_independently_opened_kernels_and_retained_readers()
    -> Result<()> {
        let (_owner, kernel, policy) = fixture(true)?;
        let independent = Kernel::open(&kernel.root, Some(kernel.data_root.clone()))?;
        let retained = independent.current_reader()?;
        let before = std::fs::read(kernel.root.join("blocked/private.rs"))?;
        kernel.with_expected_source_policy(Some(policy.clone()))?;
        assert!(
            retained
                .token()
                .unwrap_err()
                .is::<SourcePolicyReadUnavailable>()
        );
        assert!(
            independent
                .list_files("", 10, 8192)
                .err()
                .context("pending policy unexpectedly returned files")?
                .is::<SourcePolicyReadUnavailable>()
        );
        let pending = kernel.status_summary()?;
        assert_eq!(pending["index_state"], "unavailable");
        assert_eq!(pending["source_policy"]["removal_pending"], true);
        assert!(pending["publication"].is_null());
        let operation = Incarnation::from_bytes([8; 16]);
        // Revocation prevents delivery but does not release an independently
        // held request gate. Native admission drains its owners; this library
        // fixture must release its retained reader before publication resumes.
        let blocked = kernel.apply_source_policy(&policy, operation).unwrap_err();
        assert!(
            matches!(
                blocked.downcast_ref::<airk_store::current::CurrentGateContention>(),
                Some(airk_store::current::CurrentGateContention::Readers)
            ),
            "{blocked:#}"
        );
        assert!(retained.token().is_err());
        drop(retained);
        let report = kernel.apply_source_policy(&policy, operation)?;
        assert_eq!(report.removed_artifacts, 1);
        assert_eq!(
            independent.list_files("", 10, 8192)?.paths,
            vec!["public.rs"]
        );
        assert_eq!(
            std::fs::read(kernel.root.join("blocked/private.rs"))?,
            before
        );
        assert_eq!(
            kernel
                .apply_source_policy(&policy, operation)?
                .removal_publication,
            report.removal_publication
        );
        Ok(())
    }

    #[test]
    fn restrictive_policy_cannot_succeed_with_a_snapshot_that_retains_denied_content() -> Result<()>
    {
        if !airk_ipc::test_support::enter_isolated_source_test() {
            return Ok(());
        }
        let (_owner, kernel, policy) = fixture(true)?;
        let scope = kernel.current_scope()?.context("fixture scope missing")?;
        let retained = kernel.store.current_read(&scope)?;
        assert!(retained.artifact("blocked/private.rs")?.is_some());

        kernel.with_expected_source_policy(Some(policy.clone()))?;
        let operation = Incarnation::from_bytes([18; 16]);
        let blocked = kernel.apply_source_policy(&policy, operation).unwrap_err();
        assert!(matches!(
            blocked.downcast_ref::<airk_store::current::CurrentGateContention>(),
            Some(airk_store::current::CurrentGateContention::Readers)
        ));
        assert!(retained.artifact("blocked/private.rs")?.is_some());
        drop(retained);

        let applied = kernel.apply_source_policy(&policy, operation)?;
        assert_eq!(applied.removed_artifacts, 1);
        let retained_after = kernel.store.current_read(&scope)?;
        assert!(retained_after.artifact("blocked/private.rs")?.is_none());
        assert!(retained_after.artifact("public.rs")?.is_some());
        assert_eq!(kernel.list_files("", 10, 8192)?.paths, ["public.rs"]);
        Ok(())
    }

    fn lose_policy_application_receipt(kernel: &Kernel) -> Result<()> {
        let mut runtime = kernel.source_policy.lock().unwrap();
        let mut capsule = runtime.capsule.clone().unwrap();
        assert!(capsule.planned_removal.is_some());
        capsule.application = None;
        // Isolated original fixture fault: reproduce the durable pending
        // capsule left when a process exits after publication before its receipt.
        std::fs::write(
            runtime.directory.join("source-policy.json"),
            serde_json::to_vec(&capsule)?,
        )?;
        runtime.capsule = Some(capsule);
        drop(runtime);
        Ok(())
    }

    #[test]
    fn service_policy_apply_and_both_replays_wait_for_external_slot_readers() -> Result<()> {
        if !airk_ipc::test_support::enter_isolated_source_test() {
            return Ok(());
        }
        use airk_core::service_configuration::{ConfigurationRequest, ProjectConfiguration};
        use airk_store::current::CurrentGateContention;

        let (_owner, kernel, policy) = policy_fixture(true, true)?;
        let operation_id = Incarnation::from_bytes([23; 16]);
        let collection = kernel.service_collection.as_ref().unwrap();
        let apply = || -> Result<SourcePolicyApplyReport> {
            let observed = kernel.inspect_service(policy.owner_binding)?;
            let request = ConfigurationRequest {
                prepare: false,
                incarnation: observed.incarnation,
                settings: observed
                    .settings_digest
                    .context("fixture settings missing")?,
                configuration: ProjectConfiguration::ApplySourcePolicy {
                    policy: Box::new(policy.clone()),
                    operation_id,
                },
            };
            let result = kernel.configure_service_project(policy.owner_binding, &request)?;
            Ok(serde_json::from_value(result)?)
        };
        let apply_with_reader = |has_private_content: bool| -> Result<SourcePolicyApplyReport> {
            let external = collection.select()?;
            let scope = external
                .store
                .current_scope(&kernel.root_id(), &kernel.collection)?
                .context("fixture scope missing")?;
            let held = external.store.current_read(&scope)?;
            let before = held.token()?;
            assert_eq!(
                held.artifact("blocked/private.rs")?.is_some(),
                has_private_content
            );

            let error = apply().unwrap_err();
            assert!(
                matches!(
                    error.downcast_ref::<CurrentGateContention>(),
                    Some(CurrentGateContention::Readers)
                ),
                "{error:#}"
            );
            assert!(
                matches!(
                    error.downcast_ref::<std::fs::TryLockError>(),
                    Some(std::fs::TryLockError::WouldBlock)
                ),
                "{error:#}"
            );
            assert_eq!(held.token()?, before);
            assert_eq!(
                held.artifact("blocked/private.rs")?.is_some(),
                has_private_content
            );
            drop(held);
            drop(external);

            let report = apply()?;
            assert_eq!(report.removed_artifacts, 1);
            let fresh = kernel.refresh_service_snapshot()?.current_reader()?;
            assert!(
                fresh
                    .artifact("blocked/private.rs")
                    .unwrap_err()
                    .is::<airk_core::scoped_reads::ScopeReadRefused>()
            );
            assert!(fresh.artifact("public.rs")?.is_some());
            let error = kernel
                .read_file("blocked/private.rs", 1, 1, 4096)
                .unwrap_err();
            assert!(
                error.is::<airk_core::scoped_reads::ScopeReadRefused>(),
                "{error:#}"
            );
            Ok(report)
        };

        let live = apply_with_reader(true)?;
        lose_policy_application_receipt(&kernel)?;
        let recovered = apply_with_reader(false)?;
        assert_eq!(recovered.removal_publication, live.removal_publication);
        let replayed = apply_with_reader(false)?;
        assert_eq!(replayed.removal_publication, live.removal_publication);
        assert_eq!(
            std::fs::read(kernel.root.join("blocked/private.rs"))?,
            b"pub struct PrivateFixture;\n"
        );
        Ok(())
    }

    #[test]
    fn publication_before_receipt_crash_recovers_exact_planned_removal_accounting() -> Result<()> {
        if !airk_ipc::test_support::enter_isolated_source_test() {
            return Ok(());
        }
        let (_owner, kernel, policy) = fixture(true)?;
        let operation = Incarnation::from_bytes([9; 16]);
        let report = kernel.apply_source_policy(&policy, operation)?;
        lose_policy_application_receipt(&kernel)?;
        assert!(kernel.current_reader().is_err());
        let recovered = kernel.apply_source_policy(&policy, operation)?;
        assert_eq!(recovered.removed_artifacts, report.removed_artifacts);
        assert_eq!(recovered.removal_publication, report.removal_publication);
        assert_eq!(kernel.status()?.files, 1);
        Ok(())
    }

    #[test]
    fn unblocked_empty_policy_observation_keeps_pending_and_active_restrictions_distinct()
    -> Result<()> {
        let (_owner, kernel, policy) = fixture(false)?;
        kernel.apply_source_policy(&policy, Incarnation::from_bytes([12; 16]))?;
        assert_eq!(
            kernel.source_policy_observation()?.unwrap()["blocked"],
            true
        );
        let unblocked = policy
            .preview_change(
                policy.identity()?,
                airk_core::source_policy::PolicyChange::Unblock {
                    rule_id: policy.denies[0].rule_id,
                },
            )?
            .after;
        kernel.with_expected_source_policy(Some(unblocked.clone()))?;
        let pending = kernel.source_policy_observation()?.unwrap();
        assert_eq!(pending["blocked"], true);
        assert_eq!(pending["removal_pending"], true);
        kernel.apply_source_policy(&unblocked, Incarnation::from_bytes([13; 16]))?;
        let applied = kernel.source_policy_observation()?.unwrap();
        assert_eq!(applied["blocked"], false);
        assert_eq!(applied["removal_pending"], false);
        assert_eq!(applied["policy_epoch"], serde_json::json!(unblocked.epoch));
        assert!(applied["application"].is_object());
        Ok(())
    }

    #[test]
    fn no_index_policy_and_rebuild_keep_the_same_source_deny() -> Result<()> {
        let (_owner, kernel, policy) = fixture(false)?;
        let report = kernel.apply_source_policy(&policy, Incarnation::from_bytes([10; 16]))?;
        assert!(report.no_index);
        assert_eq!(report.removed_artifacts, 0);
        assert!(report.removal_publication.is_none());
        kernel.index()?;
        assert_eq!(kernel.list_files("", 10, 8192)?.paths, vec!["public.rs"]);
        std::fs::write(
            kernel.root.join("blocked/future.rs"),
            "pub struct FuturePrivate;\n",
        )?;
        std::fs::write(kernel.root.join(".airkignore"), "!blocked/**\n")?;
        kernel.reindex()?;
        let files = kernel.list_files("", 10, 8192)?.paths;
        assert!(!files.iter().any(|path| path.starts_with("blocked/")));
        assert!(
            kernel
                .require_source_policy_input(&kernel.root.join("blocked/private.rs"))
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn missing_capsule_after_restart_never_becomes_an_empty_policy() -> Result<()> {
        let (_owner, kernel, policy) = fixture(true)?;
        kernel.apply_source_policy(&policy, Incarnation::from_bytes([11; 16]))?;
        let root = kernel.root.clone();
        let data = kernel.data_root.clone();
        let capsule = kernel
            .source_policy
            .lock()
            .unwrap()
            .directory
            .join("source-policy.json");
        drop(kernel);
        std::fs::remove_file(capsule)?;
        let reopened = Kernel::open(&root, Some(data.clone()))?;
        assert!(
            reopened.index().is_err(),
            "missing enforcement metadata must not re-admit source capture"
        );
        assert!(reopened.reindex().is_err());
        assert!(
            reopened
                .prepare_full_rebuild()
                .unwrap_err()
                .is::<SourcePolicyReadUnavailable>()
        );
        let status = reopened.status_summary()?;
        assert_eq!(status["index_state"], "unavailable");
        assert_eq!(status["index_error"]["code"], "source_policy_unavailable");
        assert!(reopened.list_files("", 10, 8192).is_err());
        assert!(root.join("blocked/private.rs").is_file());
        let owner = reopened.store.directory().join("current-owner.json");
        let mut obsolete: serde_json::Value = serde_json::from_slice(&std::fs::read(&owner)?)?;
        obsolete["version"] = serde_json::json!(120);
        let bytes = serde_json::to_vec(&obsolete)?;
        std::fs::write(&owner, &bytes)?;
        drop(reopened);
        let diagnostics = Kernel::open_collection_for_diagnostics(&root, Some(data), "default")?;
        assert!(
            diagnostics
                .prepare_full_rebuild()
                .unwrap_err()
                .is::<SourcePolicyReadUnavailable>()
        );
        assert_eq!(
            std::fs::read(&owner)?,
            bytes,
            "unknown policy must not lose its retained marker through reset preparation"
        );
        Ok(())
    }

    thread_local! {
        static REMOVAL_BATCH_HOOK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
            const { std::cell::RefCell::new(None) };
        static PAYLOAD_BATCH_HOOK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
            const { std::cell::RefCell::new(None) };
    }

    pub(super) fn run_removal_batch_hook() {
        if let Some(hook) = REMOVAL_BATCH_HOOK.with(|slot| slot.borrow_mut().take()) {
            hook();
        }
    }

    pub(super) fn run_payload_batch_hook() {
        if let Some(hook) = PAYLOAD_BATCH_HOOK.with(|slot| slot.borrow_mut().take()) {
            hook();
        }
    }

    #[test]
    fn canceled_exclusion_mid_removal_rolls_back_keeps_exclusion_recorded_hides_files_and_applies_on_retry()
    -> Result<()> {
        let (_owner, kernel, policy) = fixture(false)?;
        // Create 40 files under `blocked/` (> REMOVE_PROGRESS_BATCH = 32) so
        // on_removed fires mid-transaction inside SQLite before commit.
        for ordinal in 0..40 {
            std::fs::write(
                kernel
                    .root()
                    .join(format!("blocked/secret_{ordinal:03}.rs")),
                format!("pub fn secret_{ordinal}() -> u32 {{ {ordinal} }}\n"),
            )?;
        }
        kernel.index()?;
        let root = kernel.root.clone();
        let data = kernel.data_root.clone();
        let binding = airk_core::service::ProjectRegistration::new(
            kernel.root_id(),
            data.to_str().unwrap().into(),
            kernel.collection.clone(),
        )?
        .binding;
        let identity = airk_core::service::WorkerIdentity {
            service: Incarnation::from_bytes([1; 16]),
            worker: Incarnation::from_bytes([2; 16]),
            project: binding,
            fencing_generation: 1,
        };
        let grant = airk_core::service_resources::WorkAllowance {
            id: Incarnation::from_bytes([3; 16]),
            identity,
            job: Sha256Digest::from_bytes([4; 32]),
            extraction_threads: 1,
            inference_threads: 1,
            working_memory_bytes: 768 << 20,
            background_io_bytes_per_second: 8 << 20,
            ttl_ms: 300_000,
        };
        let scope = crate::service_execution::ExecutionScope::new();
        scope.install(&data, identity)?;
        let _bound = scope.bind_thread();
        crate::service_execution::activate(&grant)?;

        let op_id = Incarnation::from_bytes([77; 16]);
        let drain_scope = scope.clone();
        REMOVAL_BATCH_HOOK.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move || {
                // Mid-removal: prepared_changes rose while committed_changes is still 0.
                let mid = crate::service_execution::progress().expect("progress active");
                assert_eq!(
                    mid.activity,
                    Some(airk_core::service_progress::WorkActivity::ApplyingExclusion)
                );
                assert_eq!(mid.phase, airk_core::service_progress::WorkPhase::Preparing);
                assert!(mid.prepared_changes >= 32, "{mid:?}");
                assert_eq!(mid.committed_changes, 0, "{mid:?}");
                assert_eq!(mid.total_files, Some(41));
                drain_scope.drain();
            }));
        });

        let aborted = crate::service_execution::run(grant.clone(), || {
            kernel.apply_source_policy(&policy, op_id)
        });
        assert!(
            aborted
                .as_ref()
                .is_err_and(|error| error.is::<crate::service_execution::Draining>()
                    || error
                        .chain()
                        .any(|cause| cause.is::<crate::service_execution::Draining>())),
            "expected Draining rollback mid-exclusion, got {aborted:?}"
        );
        // committed_changes never rose because the transaction rolled back.
        let after_abort = crate::service_execution::progress().expect("progress active");
        assert!(after_abort.prepared_changes >= 32);
        assert_eq!(after_abort.committed_changes, 0);
        drop(_bound);
        drop(kernel);

        // Reopen the store from disk: the exclusion stayed recorded, and every
        // read refuses so excluded files stay completely hidden.
        let reopened = Kernel::open(&root, Some(data.clone()))?;
        assert!(reopened.list_files("", 100, 65_536).is_err());
        let status = reopened.status_summary()?;
        assert_eq!(status["index_state"], "unavailable");
        assert_eq!(status["index_error"]["code"], "source_policy_unavailable");

        // Applying the same recorded exclusion on retry succeeds cleanly and
        // permanently removes every blocked file while keeping public.rs.
        let applied = reopened.apply_source_policy(&policy, op_id)?;
        assert_eq!(applied.removed_artifacts, 41);
        drop(reopened);

        let after = Kernel::open(&root, Some(data))?;
        let remaining = after.list_files("", 100, 65_536)?.paths;
        assert_eq!(remaining, vec!["public.rs".to_owned()]);
        Ok(())
    }

    #[test]
    fn canceled_exclusion_mid_payload_reclamation_rolls_back_and_does_not_recount_files()
    -> Result<()> {
        let (_owner, kernel, policy) = fixture(false)?;
        for ordinal in 0..40 {
            std::fs::write(
                kernel
                    .root()
                    .join(format!("blocked/secret_{ordinal:03}.rs")),
                format!("pub fn secret_payload_{ordinal}() -> u32 {{ {ordinal} }}\n"),
            )?;
        }
        kernel.index()?;
        let root = kernel.root.clone();
        let data = kernel.data_root.clone();
        let binding = airk_core::service::ProjectRegistration::new(
            kernel.root_id(),
            data.to_str().unwrap().into(),
            kernel.collection.clone(),
        )?
        .binding;
        let identity = airk_core::service::WorkerIdentity {
            service: Incarnation::from_bytes([11; 16]),
            worker: Incarnation::from_bytes([12; 16]),
            project: binding,
            fencing_generation: 1,
        };
        let grant = airk_core::service_resources::WorkAllowance {
            id: Incarnation::from_bytes([13; 16]),
            identity,
            job: Sha256Digest::from_bytes([14; 32]),
            extraction_threads: 1,
            inference_threads: 1,
            working_memory_bytes: 768 << 20,
            background_io_bytes_per_second: 8 << 20,
            ttl_ms: 300_000,
        };
        let scope = crate::service_execution::ExecutionScope::new();
        scope.install(&data, identity)?;
        let _bound = scope.bind_thread();
        crate::service_execution::activate(&grant)?;

        let op_id = Incarnation::from_bytes([78; 16]);
        let drain_scope = scope.clone();
        let saw_payload_hook = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let saw_flag = saw_payload_hook.clone();
        PAYLOAD_BATCH_HOOK.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move || {
                saw_flag.store(true, Ordering::SeqCst);
                let mid = crate::service_execution::progress().expect("progress active");
                assert_eq!(
                    mid.activity,
                    Some(airk_core::service_progress::WorkActivity::ApplyingExclusion)
                );
                assert_eq!(mid.phase, airk_core::service_progress::WorkPhase::Retiring);
                // Excluded file count must stay at 41 — never raised a second time by payload reclamation.
                assert_eq!(mid.prepared_changes, 41, "{mid:?}");
                assert_eq!(mid.committed_changes, 0, "{mid:?}");
                assert!(mid.verified_objects >= 32, "{mid:?}");
                drain_scope.drain();
            }));
        });

        let aborted = crate::service_execution::run(grant.clone(), || {
            kernel.apply_source_policy(&policy, op_id)
        });
        assert!(
            saw_payload_hook.load(Ordering::SeqCst),
            "expected payload reclamation callback to fire"
        );
        assert!(
            aborted
                .as_ref()
                .is_err_and(|error| error.is::<crate::service_execution::Draining>()
                    || error
                        .chain()
                        .any(|cause| cause.is::<crate::service_execution::Draining>())),
            "expected Draining rollback mid-payload-reclamation, got {aborted:?}"
        );
        let after_abort = crate::service_execution::progress().expect("progress active");
        assert_eq!(after_abort.prepared_changes, 41);
        assert_eq!(after_abort.committed_changes, 0);
        drop(_bound);
        drop(kernel);

        let reopened = Kernel::open(&root, Some(data.clone()))?;
        assert!(reopened.list_files("", 100, 65_536).is_err());
        let applied = reopened.apply_source_policy(&policy, op_id)?;
        assert_eq!(applied.removed_artifacts, 41);
        drop(reopened);

        let after = Kernel::open(&root, Some(data))?;
        assert_eq!(
            after.list_files("", 100, 65_536)?.paths,
            vec!["public.rs".to_owned()]
        );
        Ok(())
    }

    #[test]
    fn b5_work_stalled_before_payload_checkpoint_rolls_back_and_retries_same_job_until_exhaustion()
    -> Result<()> {
        let (_owner, kernel, policy) = fixture(false)?;
        for ordinal in 0..40 {
            std::fs::write(
                kernel.root().join(format!("blocked/stall_{ordinal:03}.rs")),
                format!("pub fn stall_payload_{ordinal}() -> u32 {{ {ordinal} }}\n"),
            )?;
        }
        kernel.index()?;
        let root = kernel.root.clone();
        let data = kernel.data_root.clone();
        let binding = airk_core::service::ProjectRegistration::new(
            kernel.root_id(),
            data.to_str().unwrap().into(),
            kernel.collection.clone(),
        )?
        .binding;
        let identity = airk_core::service::WorkerIdentity {
            service: Incarnation::from_bytes([111; 16]),
            worker: Incarnation::from_bytes([112; 16]),
            project: binding,
            fencing_generation: 1,
        };
        let grant = airk_core::service_resources::WorkAllowance {
            id: Incarnation::from_bytes([113; 16]),
            identity,
            job: Sha256Digest::from_bytes([114; 32]),
            extraction_threads: 1,
            inference_threads: 1,
            working_memory_bytes: 768 << 20,
            background_io_bytes_per_second: 8 << 20,
            ttl_ms: 300_000,
        };
        let scope = crate::service_execution::ExecutionScope::new();
        scope.install(&data, identity)?;
        let _bound = scope.bind_thread();
        crate::service_execution::activate(&grant)?;

        let op_id = Incarnation::from_bytes([115; 16]);
        let stall_scope = scope.clone();
        let saw_payload_hook = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let saw_flag = saw_payload_hook.clone();
        PAYLOAD_BATCH_HOOK.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move || {
                saw_flag.store(true, Ordering::SeqCst);
                // Inject cooperative watchdog stall right before the payload checkpoint.
                stall_scope.mark_stalled_for_test();
            }));
        });

        let stalled = crate::service_execution::run(grant.clone(), || {
            kernel.apply_source_policy(&policy, op_id)
        });
        assert!(saw_payload_hook.load(Ordering::SeqCst));
        assert!(
            stalled.as_ref().is_err_and(|error| error
                .is::<crate::service_execution::WorkStalled>()
                || error
                    .chain()
                    .any(|cause| cause.is::<crate::service_execution::WorkStalled>())),
            "B5: expected WorkStalled at payload checkpoint, got {stalled:?}"
        );
        // Full rollback: blocked files remain in the index and no policy application was saved.
        drop(_bound);
        drop(kernel);
        let reopened = Kernel::open(&root, Some(data.clone()))?;
        assert!(reopened.list_files("", 100, 65_536).is_err());
        assert!(reopened.applied_source_policy_report()?.is_none());
        // Retry without stall succeeds cleanly and removes all 41 excluded files.
        let applied = reopened.apply_source_policy(&policy, op_id)?;
        assert_eq!(applied.removed_artifacts, 41);
        drop(reopened);
        let after = Kernel::open(&root, Some(data))?;
        assert_eq!(
            after.list_files("", 100, 65_536)?.paths,
            vec!["public.rs".to_owned()]
        );
        Ok(())
    }

    #[test]
    fn status_summary_reports_running_exclusion_job_while_reads_refused_and_paused_and_redacts_restricted()
    -> Result<()> {
        let (_owner, kernel, policy) = policy_fixture(false, true)?;
        for ordinal in 0..40 {
            std::fs::write(
                kernel
                    .root()
                    .join(format!("blocked/secret_{ordinal:03}.rs")),
                format!("pub fn secret_s3_{ordinal}() -> u32 {{ {ordinal} }}\n"),
            )?;
        }
        kernel.index()?;
        let data = kernel.data_root.clone();
        let binding = airk_core::service::ProjectRegistration::new(
            kernel.root_id(),
            data.to_str().unwrap().into(),
            kernel.collection.clone(),
        )?
        .binding;
        let identity = airk_core::service::WorkerIdentity {
            service: Incarnation::from_bytes([21; 16]),
            worker: Incarnation::from_bytes([22; 16]),
            project: binding,
            fencing_generation: 1,
        };
        let mut kernel = kernel
            .with_expected_source_policy(Some(policy.clone()))?
            .with_service_freshness(identity, Arc::new(|| None))?;
        kernel.freeze_service_freshness_clock(std::time::Instant::now());
        let job_id = Sha256Digest::from_bytes([24; 32]);
        let grant = airk_core::service_resources::WorkAllowance {
            id: Incarnation::from_bytes([23; 16]),
            identity,
            job: job_id,
            extraction_threads: 1,
            inference_threads: 1,
            working_memory_bytes: 768 << 20,
            background_io_bytes_per_second: 8 << 20,
            ttl_ms: 300_000,
        };
        let running_job = airk_core::index_freshness::RefreshJob {
            job_id,
            kind: Some(airk_core::service::JobKind::Configure),
            work: Some(airk_core::service_progress::JobWork::ApplyingExclusion),
            phase: Some(airk_core::service_progress::WorkPhase::Preparing),
            activity: Some(airk_core::service_progress::WorkActivity::ApplyingExclusion),
            unit: Some(airk_core::service_progress::ProgressUnit::ExcludedFilesRemoved),
            can_stop: Some(false),
            retry: Some(airk_core::service_progress::JobRetry::Automatic),
            processed: 32,
            total: Some(41),
            elapsed_ms: Some(42_000),
            unpaused_idle_ms: Some(1_500),
            stalled: false,
        };
        let make_obs = move |paused: bool| airk_core::index_freshness::SourceObservation {
            observed_unix_ms: 1_700_000_042_000,
            watch: airk_core::index_freshness::WatchEvidence::Off,
            configuration_epoch: 1,
            reading: None,
            pending: false,
            paused,
            active: Some(running_job),
            attempt: None,
        };
        kernel.observe_service_freshness(identity, Some(make_obs(false)))?;

        // Build a full-folder scoped reader and a path-restricted scoped reader sharing the
        // exact same live source_policy and service_freshness state.
        let policy_digest = policy.identity()?;
        let mut authority = crate::scoped_reads::tests::fixture(&kernel.root_id());
        authority.index_id = policy.index_id;
        authority.backing = binding;
        authority.policy_epoch = policy.epoch.get();
        authority.policy_digest = Some(policy_digest);
        authority.sources[0].source_root_id = policy.roots[0].id;
        authority.arms[0].1.include.at.index_id = policy.index_id;
        authority.arms[0].1.include.at.source_root_id = policy.roots[0].id;
        let full_reader = kernel.with_selection_reads(authority.clone())?;
        authority.arms[0].1.include.at.path = "public.rs".into();
        let restricted_reader = kernel.with_selection_reads(authority)?;

        let scope = crate::service_execution::ExecutionScope::new();
        scope.install(&data, identity)?;
        let _bound = scope.bind_thread();
        crate::service_execution::activate(&grant)?;

        let op_id = Incarnation::from_bytes([79; 16]);
        let kernel_for_hook = kernel.clone();
        let full_for_hook = full_reader.clone();
        let restricted_for_hook = restricted_reader.clone();
        let checked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let checked_flag = checked.clone();
        let drain_scope = scope.clone();
        REMOVAL_BATCH_HOOK.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move || {
                checked_flag.store(true, Ordering::SeqCst);
                // Unpaused: full-folder status names the running exclusion job while reads stay refused.
                let status = full_for_hook.status_summary().expect("full status");
                assert_eq!(status["index_state"], "unavailable");
                assert_eq!(status["index_error"]["code"], "source_policy_unavailable");
                assert!(
                    full_for_hook.list_files("", 100, 65_536).is_err(),
                    "reads must stay refused while exclusion applies"
                );
                assert_eq!(
                    status["freshness"]["job"]["job_id"],
                    serde_json::json!(job_id),
                    "S3: full-folder status must name running exclusion job: {status}"
                );
                assert_eq!(status["freshness"]["job"]["activity"], "applying_exclusion");
                assert_eq!(status["freshness"]["job"]["elapsed_ms"], 42_000);

                // Paused: full-folder status STILL names the running exclusion job.
                kernel_for_hook
                    .observe_service_freshness(identity, Some(make_obs(true)))
                    .expect("observe paused");
                let paused_status = full_for_hook.status_summary().expect("paused status");
                assert_eq!(paused_status["index_state"], "unavailable");
                assert_eq!(
                    paused_status["freshness"]["job"]["job_id"],
                    serde_json::json!(job_id),
                    "S3: paused status must still name running exclusion job: {paused_status}"
                );

                // Restricted caller: job is redacted (no whole-folder leak) and reads stay refused.
                let restricted_status = restricted_for_hook
                    .status_summary()
                    .expect("restricted status");
                assert_eq!(restricted_status["index_state"], "unavailable");
                assert_eq!(restricted_status["freshness"]["describes"], "selection");
                assert!(
                    restricted_status["freshness"].get("job").is_none()
                        || restricted_status["freshness"]["job"].is_null(),
                    "S3: restricted caller must not receive job details: {restricted_status}"
                );
                assert!(restricted_for_hook.list_files("", 100, 65_536).is_err());

                drain_scope.drain();
            }));
        });

        let _ = crate::service_execution::run(grant, || kernel.apply_source_policy(&policy, op_id));
        assert!(checked.load(Ordering::SeqCst), "hook must have executed");
        Ok(())
    }

    #[test]
    fn shared_maintenance_pass_credits_policy_receipt_and_clean_local_report_persists() -> Result<()>
    {
        let (_owner, kernel, policy) = policy_fixture(true, true)?;
        let op_id = Incarnation::from_bytes([80; 16]);
        // Pin the first incarnation, then rebuild onto a new incarnation so a
        // retired incarnation stays pinned when ApplySourcePolicy runs.
        let held = kernel.refresh_service_snapshot()?;
        kernel.rebuild_service(Sha256Digest::from_bytes([81; 32]))?;
        let kernel = kernel.with_expected_source_policy(Some(policy.clone()))?;
        let applied = kernel.apply_source_policy(&policy, op_id)?;
        assert_eq!(applied.removed_artifacts, 1);
        assert!(
            applied.physical_cleanup_pending,
            "pinned retired incarnation must keep physical cleanup pending"
        );
        let initial_reclaimed = applied.reclaimed_files;
        drop(held);

        // Single maintenance pass reclaims the released incarnation; credit it
        // once to the policy receipt (S9) without running a second pass.
        let report = kernel.maintain_service_collection()?;
        assert!(
            report.removed_files > 0,
            "releasing pinned incarnation must reclaim files in the single maintenance pass"
        );
        let pending = report.pending > 0 || report.pending_objects;
        let updated = kernel
            .record_pending_source_policy_cleanup(u64::from(report.removed_files), pending)?
            .expect("pending policy cleanup receipt");
        assert_eq!(
            updated.reclaimed_files,
            initial_reclaimed + u64::from(report.removed_files)
        );
        assert_eq!(updated.physical_cleanup_pending, pending);
        assert!(updated.cleanup_error.is_none());

        // Subsequent call sees no pending local cleanup, while applied_source_policy_report
        // retains the clean local receipt for catalog replay (S8).
        if !pending {
            assert!(
                kernel
                    .record_pending_source_policy_cleanup(0, false)?
                    .is_none()
            );
            let saved = kernel
                .applied_source_policy_report()?
                .expect("clean local report available for catalog replay");
            assert!(!saved.physical_cleanup_pending);
            assert_eq!(saved.reclaimed_files, updated.reclaimed_files);
        }
        Ok(())
    }
}
