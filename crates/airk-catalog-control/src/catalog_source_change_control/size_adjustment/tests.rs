// SPDX-License-Identifier: Apache-2.0
use super::{
    super::tests::{apply_policy_draft_fixture, policy_registry_fixture},
    *,
};
use crate::catalog_index_setup::tests::link_directory;
use airk_core::{
    catalog_policy::SourcePolicyApplyReport,
    service::{JobKind, JobOutcome},
    size_exclusions::{OversizedFolder, SizeExclusion, SizeLimit},
    source_policy::DenyReason,
};
use airk_store::service::ProjectLease;
use std::path::PathBuf;

const CALLER: Incarnation = Incarnation::from_bytes([1; 16]);
const ENGINE: Sha256Digest = Sha256Digest::from_bytes([2; 32]);

struct Fixture {
    _owner: tempfile::TempDir,
    control: PathBuf,
    registry: ServiceRegistry,
    index: IndexDefinition,
    /// The primary and the additional source folder.
    sources: [CatalogSource; 2],
}

impl Fixture {
    fn new() -> Result<Self> {
        let (owner, control, mut registry, index, primary) = policy_registry_fixture()?;
        let page = registry.catalog_page(&CatalogPageRequest {
            kind: CatalogKind::Sources,
            index_id: Some(index.id),
            project_id: None,
            after: None,
            expected_catalog_revision: None,
            limit: 32,
            max_bytes: MAX_PAGE_BYTES,
        })?;
        let other = page
            .items
            .into_iter()
            .find_map(|item| match item {
                CatalogItem::Source(source) if !source.owner => Some(source),
                _ => None,
            })
            .context("the fixture has an additional source folder")?;
        for folder in ["data", "images"] {
            std::fs::create_dir(Path::new(&primary.canonical_path).join(folder))?;
        }
        std::fs::create_dir(Path::new(&other.canonical_path).join("data"))?;
        Ok(Self {
            _owner: owner,
            control,
            registry,
            index,
            sources: [primary, other],
        })
    }

    fn project(&self) -> ProjectBinding {
        self.index.backing.binding
    }

    fn key(&self, nonce: u8) -> Result<RequestKey> {
        let (namespace, epoch) = self.registry.saved_request_epoch()?;
        Ok(RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([nonce; 16]),
        })
    }

    /// Run one scan of the whole index to `outcome`.
    fn scan(&mut self, nonce: u8, outcome: JobOutcome) -> Result<Sha256Digest> {
        let project = self.project();
        let nonce = Incarnation::from_bytes([nonce; 16]);
        self.registry
            .enqueue_internal(project, CALLER, JobKind::Index, nonce)?;
        let policy = self.present()?.1;
        let mut lease = ProjectLease::acquire(&self.control, project)?;
        self.registry.admit_worker(&mut lease)?;
        let job = self.registry.claim_job(&lease)?.context("a scan waits")?;
        self.registry
            .complete_scan_at(&lease, job.id, outcome, 1_000, false, None, policy)?;
        Ok(job.id)
    }

    fn present(&self) -> Result<(CatalogRevision, Option<Sha256Digest>)> {
        let index = self
            .registry
            .catalog_index_for_binding(self.project())?
            .context("index")?;
        Ok((
            index.source_revision,
            index.policy.map(|policy| policy.digest),
        ))
    }

    /// What a worker reports after the failed scan `job`.
    fn measured(&self, job: Sha256Digest, folders: &[(usize, &str)]) -> Result<OversizedIndex> {
        let (source_revision, policy) = self.present()?;
        Ok(OversizedIndex {
            job,
            source_revision,
            policy,
            generated_files: false,
            folders: folders
                .iter()
                .map(|(source, path)| OversizedFolder {
                    source: self.sources[*source].canonical_path.clone(),
                    path: (*path).into(),
                    size: SizeExclusion {
                        limit: SizeLimit::Files,
                        allowed: 100,
                        measured: 180,
                        source_bytes: 0,
                        files: 90,
                        extracted_bytes: None,
                    },
                })
                .collect(),
        })
    }

    fn review(&mut self, measured: &OversizedIndex, nonce: u8) -> Result<SourceMutationDraft> {
        let (project, key) = (self.project(), self.key(nonce)?);
        let control = self.control.clone();
        review_oversized(
            &mut self.registry,
            &control,
            project,
            measured,
            (CALLER, key),
            ENGINE,
            2_000,
        )
    }

    /// Store the reviewed exclusions, and let the worker apply them.
    fn apply(&mut self, draft: &SourceMutationDraft) -> Result<()> {
        apply_policy_draft_fixture(&mut self.registry, draft, &self.index)?;
        let current = self
            .registry
            .catalog_policy_status(self.index.id)?
            .context("policy")?;
        let mut lease = ProjectLease::acquire(&self.control, self.project())?;
        self.registry.admit_worker(&mut lease)?;
        self.registry
            .claim_job_id(&lease, current.job)?
            .context("the exclusion job waits")?;
        let report = SourcePolicyApplyReport {
            observed_unix_ms: 1_500,
            policy_digest: current.policy.identity()?,
            operation_id: current.operation_id,
            no_index: true,
            removal_publication: None,
            removed_artifacts: 0,
            physical_cleanup_pending: false,
            reclaimed_files: 0,
            reclaimed_bytes: None,
            cleanup_error: None,
            retired_components: Vec::new(),
        };
        self.registry.record_configuration_result(
            &lease,
            current.job,
            &serde_json::to_value(&report)?,
        )?;
        self.registry.complete_job(
            &lease,
            current.job,
            JobOutcome::Succeeded { revision: None },
        )?;
        self.registry
            .catalog_record_policy_job(self.index.id, current.operation_id)?;
        Ok(())
    }

    fn select(
        &mut self,
        nonce: u8,
        change: SourceMutationSelection,
    ) -> Result<SourceMutationDraft> {
        let selection = SourceMutationDraftSelection {
            key: self.key(nonce)?,
            expected_catalog_revision: self.registry.catalog_state()?.context("catalog")?.revision,
            index_id: self.index.id,
            change,
        };
        let control = self.control.clone();
        super::super::draft_native(&mut self.registry, &control, &selection, CALLER, ENGINE)
    }

    /// (source folder, path, reason) of every exclusion, oldest first.
    fn rules(&self) -> Result<Vec<(usize, String, DenyReason)>> {
        let policy = self
            .registry
            .catalog_source_policy(self.index.id)?
            .context("policy")?;
        Ok(policy
            .denies
            .iter()
            .map(|rule| {
                let source = usize::from(rule.source_root_id == self.sources[1].id);
                (source, rule.path.clone(), rule.reason)
            })
            .collect())
    }
}

fn too_large() -> JobOutcome {
    JobOutcome::Failed {
        code: "index_capture_source_file_limit_exceeded".into(),
    }
}

fn done() -> JobOutcome {
    JobOutcome::Succeeded { revision: None }
}

fn obsolete(result: Result<SourceMutationDraft>) -> MeasurementObsolete {
    let error = result.unwrap_err();
    match error.downcast_ref::<MeasurementObsolete>() {
        Some(obsolete) => *obsolete,
        None => panic!("{error:?}"),
    }
}

/// 40 runs, each with a large `logs` folder. All of these exclusions are stored
/// with their sizes, and nothing that reads the stored receipts refuses the
/// large one.
#[test]
fn the_same_folder_in_40_runs_is_left_out_in_one_change() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let paths = (1..=40)
        .map(|run| format!("testdata/run{run:02}/logs"))
        .collect::<Vec<_>>();
    for path in &paths {
        std::fs::create_dir_all(Path::new(&fixture.sources[0].canonical_path).join(path))?;
    }
    let failed = fixture.scan(1, too_large())?;
    let folders = paths.iter().map(|path| (0, &**path)).collect::<Vec<_>>();
    let mut measured = fixture.measured(failed, &folders)?;
    for folder in &mut measured.folders {
        folder.size = SizeExclusion {
            limit: SizeLimit::SourceBytes,
            allowed: 4_294_967_296,
            measured: 9_000_000_000,
            source_bytes: 150_000_000,
            files: 900,
            extracted_bytes: None,
        };
    }
    let draft = fixture.review(&measured, 2)?;
    fixture.apply(&draft)?;
    assert_eq!(
        fixture.rules()?,
        paths
            .iter()
            .map(|path| (0, path.clone(), DenyReason::Size))
            .collect::<Vec<_>>()
    );
    Ok(())
}

/// Each rule belongs to the source folder that holds the folder, an exclusion of
/// the user stays, and no client can send the same change.
#[test]
fn oversized_folders_become_exclusions_of_their_own_source_folder() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let by_user = SourceMutationSelection::TrimPath {
        source_root_id: fixture.sources[0].id,
        kind: PathScope::Exact,
        path: "original.txt".into(),
    };
    let draft = fixture.select(40, by_user)?;
    fixture.apply(&draft)?;
    let job = fixture.scan(41, too_large())?;
    let measured = fixture.measured(job, &[(0, "data"), (1, "data")])?;
    let draft = fixture.review(&measured, 42)?;
    let refused = review_request_native(
        &mut fixture.registry,
        &fixture.control,
        &draft.request,
        Some(draft.preview_digest),
        CALLER,
        ENGINE,
    );
    let refused = refused.unwrap_err().to_string();
    assert!(refused.contains("only the service"), "{refused}");
    fixture.apply(&draft)?;
    assert_eq!(
        fixture.rules()?,
        [
            (0, "original.txt".to_owned(), DenyReason::Trim),
            (0, "data".to_owned(), DenyReason::Size),
            (1, "data".to_owned(), DenyReason::Size),
        ]
    );
    let policy = fixture
        .registry
        .catalog_source_policy(fixture.index.id)?
        .context("policy")?;
    assert_eq!(policy.denies[1].size, Some(measured.folders[0].size));
    Ok(())
}

/// What the user hid from agents is another record. It stays as it was, also
/// when AIRK leaves out the folder around it, and so does its revision.
#[test]
fn what_agents_may_not_read_stays_hidden_from_them() -> Result<()> {
    use airk_core::{
        catalog_fences::{FencePlan, FencePreparation},
        catalog_management::CatalogEntity,
        location_selection::Location,
    };
    let mut fixture = Fixture::new()?;
    let inner = Path::new(&fixture.sources[0].canonical_path).join("data/private");
    std::fs::create_dir(inner)?;
    let index_id = fixture.index.id;
    let hidden = Location {
        index_id,
        source_root_id: fixture.sources[0].id,
        path: "data/private".into(),
    };
    let record = |fixture: &mut Fixture| {
        let entity = CatalogEntity::Availability { index_id };
        let detail = fixture.registry.catalog_detail(&entity, None)?;
        match detail.item {
            Some(CatalogItem::Availability(record)) => Ok(record),
            _ => anyhow::bail!("nothing says what agents may read"),
        }
    };
    let before = record(&mut fixture).ok().map(|record| record.revision);
    let hide = CatalogRequest {
        caller: CALLER,
        key: fixture.key(60)?,
        expected_catalog_revision: fixture
            .registry
            .catalog_state()?
            .context("catalog")?
            .revision,
        operation: CatalogOperation::SetAgentAvailability {
            id: index_id,
            expected_revision: before,
            enabled: false,
            exclusions: vec![hidden.clone()],
        },
    };
    let review = fixture.registry.catalog_preview(&hide)?.identity()?;
    let plan = FencePlan::new(Incarnation::from_bytes([87; 16]), 1, vec![])?;
    let FencePreparation::Prepared(intent) = fixture
        .registry
        .catalog_prepare_fence(&hide, review, &plan)?
    else {
        anyhow::bail!("a new change was expected");
    };
    fixture.registry.catalog_record_fence_confirmations(
        CALLER,
        &hide.key,
        intent.prepared_digest,
        &[],
    )?;
    fixture
        .registry
        .catalog_apply_fenced(&hide, review, intent.prepared_digest)?;
    let before = record(&mut fixture)?;
    assert_eq!(before.exclusions.len(), 1);
    assert_eq!(before.exclusions[0].at, hidden);

    let job = fixture.scan(61, too_large())?;
    let measured = fixture.measured(job, &[(0, "data")])?;
    let draft = fixture.review(&measured, 62)?;
    fixture.apply(&draft)?;
    assert_eq!(fixture.rules()?, [(0, "data".to_owned(), DenyReason::Size)]);
    assert_eq!(record(&mut fixture)?, before);
    Ok(())
}

/// Whatever happened after the scan wins over its measurement.
#[test]
fn a_measurement_of_an_earlier_state_changes_nothing() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let job = fixture.scan(41, too_large())?;
    let measured = fixture.measured(job, &[(0, "data")])?;
    fixture.review(&measured, 42)?;

    let mut other_sources = measured.clone();
    other_sources.source_revision = other_sources.source_revision.next()?;
    assert_eq!(
        obsolete(fixture.review(&other_sources, 43)),
        MeasurementObsolete::SettingsChanged
    );
    fixture.scan(44, too_large())?;
    assert_eq!(
        obsolete(fixture.review(&measured, 45)),
        MeasurementObsolete::NewerScan
    );
    let job = fixture.scan(46, too_large())?;
    let measured = fixture.measured(job, &[(0, "data")])?;
    let by_user = SourceMutationSelection::TrimPath {
        source_root_id: fixture.sources[0].id,
        kind: PathScope::Subtree,
        path: "images".into(),
    };
    let draft = fixture.select(47, by_user)?;
    fixture.apply(&draft)?;
    assert_eq!(
        obsolete(fixture.review(&measured, 48)),
        MeasurementObsolete::SettingsChanged
    );
    assert_eq!(
        fixture.rules()?,
        [(0, "images".to_owned(), DenyReason::Trim)]
    );
    Ok(())
}

/// After one adjustment, only a complete scan allows the next. A subfolder that
/// was renamed in between is then left out once under its new name.
#[test]
fn one_adjustment_needs_one_complete_scan_before_the_next() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let job = fixture.scan(41, too_large())?;
    let measured = fixture.measured(job, &[(0, "data")])?;
    let draft = fixture.review(&measured, 42)?;
    fixture.apply(&draft)?;
    let root = PathBuf::from(&fixture.sources[0].canonical_path);
    std::fs::rename(root.join("data"), root.join("renamed"))?;
    let job = fixture.scan(43, too_large())?;
    let measured = fixture.measured(job, &[(0, "renamed")])?;
    assert_eq!(
        obsolete(fixture.review(&measured, 44)),
        MeasurementObsolete::AlreadyAdjusted
    );
    fixture.scan(45, done())?;
    let job = fixture.scan(46, too_large())?;
    let measured = fixture.measured(job, &[(0, "renamed")])?;
    let draft = fixture.review(&measured, 47)?;
    fixture.apply(&draft)?;
    assert_eq!(
        fixture.rules()?,
        [
            (0, "data".to_owned(), DenyReason::Size),
            (0, "renamed".to_owned(), DenyReason::Size),
        ]
    );
    let job = fixture.scan(48, too_large())?;
    let measured = fixture.measured(job, &[(0, "images")])?;
    assert_eq!(
        obsolete(fixture.review(&measured, 49)),
        MeasurementObsolete::AlreadyAdjusted
    );
    Ok(())
}

/// More rules than one exclusion job can hold change nothing at all.
#[test]
fn rules_that_do_not_fit_one_job_are_refused_as_a_whole() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let job = fixture.scan(41, too_large())?;
    let names = (0..64)
        .map(|index| format!("{index:02}{}", "n".repeat(100)))
        .collect::<Vec<_>>();
    let folders = names
        .iter()
        .map(|name| (0, name.as_str()))
        .collect::<Vec<_>>();
    let measured = fixture.measured(job, &folders)?;
    let refused = fixture.review(&measured, 42).unwrap_err();
    assert!(!refused.is::<MeasurementObsolete>(), "{refused:?}");
    assert!(
        fixture
            .registry
            .catalog_source_policy(fixture.index.id)?
            .is_none()
    );
    let few = fixture.measured(job, &folders[..8])?;
    fixture.review(&few, 43)?;
    Ok(())
}

/// The user replaces an automatic exclusion in one step. An exclusion of the
/// user cannot be taken back that way.
#[test]
fn a_replacement_is_reviewed_like_every_other_exclusion() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let job = fixture.scan(41, too_large())?;
    let measured = fixture.measured(job, &[(0, "data")])?;
    let draft = fixture.review(&measured, 42)?;
    fixture.apply(&draft)?;
    fixture.scan(43, done())?;
    let raw = Path::new(&fixture.sources[0].canonical_path).join("data/raw");
    std::fs::create_dir(raw)?;
    let atom = |path: &str| ScopeAtom {
        source_root_id: fixture.sources[0].id,
        kind: PathScope::Subtree,
        path: path.into(),
    };
    let added = vec![atom("data/raw"), atom("images")];
    let policy = fixture
        .registry
        .catalog_source_policy(fixture.index.id)?
        .context("policy")?;
    let replace =
        |removed, added| SourceMutationSelection::ReplaceSizeExclusions { removed, added };
    let taken_back = vec![policy.denies[0].rule_id];
    let missing = replace(taken_back.clone(), vec![]);
    assert!(fixture.select(44, missing).is_err());
    let draft = fixture.select(45, replace(taken_back, added.clone()))?;
    let again = review_request_native(
        &mut fixture.registry,
        &fixture.control,
        &draft.request,
        Some(draft.preview_digest),
        CALLER,
        ENGINE,
    )?;
    assert_eq!(again, draft);
    fixture.apply(&draft)?;
    assert_eq!(
        fixture.rules()?,
        [
            (0, "data/raw".to_owned(), DenyReason::Trim),
            (0, "images".to_owned(), DenyReason::Trim),
        ]
    );
    fixture.scan(46, done())?;
    let policy = fixture
        .registry
        .catalog_source_policy(fixture.index.id)?
        .context("policy")?;
    let by_user = replace(vec![policy.denies[0].rule_id], vec![added[1].clone()]);
    assert!(fixture.select(47, by_user).is_err());
    Ok(())
}

/// The user keeps places, takes them back and turns the rule off. Each review
/// names the whole choice, and only a new place is looked up on the disk.
#[test]
fn a_choice_about_generated_files_is_reviewed_and_takes_size_exclusions_back() -> Result<()> {
    use airk_core::generated_files::{FolderPlace, GeneratedFilesRefused, KeptFolders};
    let mut fixture = Fixture::new()?;
    let job = fixture.scan(41, too_large())?;
    let measured = fixture.measured(job, &[(0, "data"), (1, "data")])?;
    let draft = fixture.review(&measured, 42)?;
    fixture.apply(&draft)?;
    fixture.scan(43, done())?;
    let (primary, other) = (fixture.sources[0].clone(), fixture.sources[1].clone());
    std::fs::create_dir(Path::new(&primary.canonical_path).join("data/logs"))?;
    std::fs::write(Path::new(&primary.canonical_path).join("notes"), "notes")?;
    let linked = Path::new(&primary.canonical_path).join("linked");
    link_directory(&linked, &Path::new(&primary.canonical_path).join("data"))?;
    let choose = |on, kept: &[KeptFolders]| SourceMutationSelection::ChooseGeneratedFiles {
        on,
        kept: kept.to_vec(),
    };
    let folder = |source: &CatalogSource, path: &str| FolderPlace::folder(path).in_root(source.id);
    let unknown = airk_core::index_catalog::SourceRootId::from_identity(CALLER);
    let (invalid, many) = (
        GeneratedFilesRefused::InvalidPlace,
        GeneratedFilesRefused::TooManyPlaces,
    );
    let long = "n".repeat(240);
    for (refusal, kept) in [
        (invalid, vec![folder(&primary, "notes")]),
        (invalid, vec![folder(&primary, "")]),
        (invalid, vec![FolderPlace::folder("logs").in_root(unknown)]),
        (invalid, vec![folder(&primary, "linked")]),
        (invalid, vec![folder(&primary, "linked/logs")]),
        (
            invalid,
            vec![FolderPlace::class("linked", "logs").in_root(primary.id)],
        ),
        (invalid, vec![folder(&primary, "data/lo\ngs")]),
        // One job could carry these, but not the receipt of a later move.
        (
            many,
            (0..64)
                .map(|at| folder(&primary, &format!("{at:02}{}", "n".repeat(148))))
                .collect(),
        ),
        (
            many,
            (0..64)
                .map(|at| folder(&primary, &format!("{at:02}{long}")))
                .collect(),
        ),
    ] {
        let refused = fixture.select(44, choose(true, &kept)).unwrap_err();
        let found = refused.downcast_ref::<GeneratedFilesRefused>().copied();
        assert_eq!(found, Some(refusal), "{refused:#}");
    }

    let logs = folder(&primary, "data/logs");
    let class = FolderPlace::class("", "logs").in_root(other.id);
    // Windows finds a folder in any spelling, and it is stored in its own.
    let typed = if cfg!(windows) {
        folder(&primary, "DATA/Logs")
    } else {
        logs.clone()
    };
    let draft = fixture.select(45, choose(true, &[class.clone(), typed]))?;
    let again = review_request_native(
        &mut fixture.registry,
        &fixture.control,
        &draft.request,
        Some(draft.preview_digest),
        CALLER,
        ENGINE,
    )?;
    assert_eq!(again, draft);
    fixture.apply(&draft)?;
    // The exclusion of `data` in the primary folder holds the kept folder. A class
    // of `logs` in every subfolder of the other one meets `data` there.
    assert_eq!(fixture.rules()?, []);
    let policy = fixture.registry.catalog_source_policy(fixture.index.id)?;
    let choices = policy.and_then(|policy| policy.generated_files);
    assert!(choices.context("choices")?.kept.contains(&logs));
    fixture.scan(46, done())?;

    // A kept folder can turn into something else later, and stays kept.
    let path = Path::new(&primary.canonical_path).join("data/logs");
    std::fs::remove_dir(&path)?;
    std::fs::write(&path, "a file now")?;
    let draft = fixture.select(47, choose(false, std::slice::from_ref(&logs)))?;
    fixture.apply(&draft)?;
    let policy = fixture.registry.catalog_source_policy(fixture.index.id)?;
    let choices = policy.and_then(|policy| policy.generated_files);
    let choices = choices.context("choices")?;
    assert_eq!((choices.on, choices.kept), (false, vec![logs]));
    fixture.scan(48, done())?;
    let same = fixture.registry.catalog_source_policy(fixture.index.id)?;
    let kept = same
        .and_then(|policy| policy.generated_files)
        .context("choices")?
        .kept;
    assert!(fixture.select(49, choose(false, &kept)).is_err());
    Ok(())
}

/// Two windows start from the same choice. Only the first one is saved, because
/// the second one would replace it as a whole.
#[test]
fn a_second_choice_from_the_same_state_never_replaces_the_first() -> Result<()> {
    use airk_core::{
        catalog_management::CatalogRevisionChanged,
        generated_files::{FolderPlace, GeneratedFilesChoices},
    };
    let mut fixture = Fixture::new()?;
    let root = fixture.sources[0].id;
    let keep = |path: &str| SourceMutationSelection::ChooseGeneratedFiles {
        on: true,
        kept: vec![FolderPlace::folder(path).in_root(root)],
    };
    let seen = fixture.registry.catalog_state()?.context("catalog")?;
    let first = fixture.select(41, keep("data"))?;
    let second = fixture.select(42, keep("images"))?;
    fixture.apply(&first)?;
    assert!(
        apply_policy_draft_fixture(&mut fixture.registry, &second, &fixture.index).is_err(),
        "a review of an earlier state is saved"
    );
    // The same for a review that starts only now, but from what was seen before.
    let selection = SourceMutationDraftSelection {
        key: fixture.key(43)?,
        expected_catalog_revision: seen.revision,
        index_id: fixture.index.id,
        change: keep("images"),
    };
    let control = fixture.control.clone();
    let stale =
        super::super::draft_native(&mut fixture.registry, &control, &selection, CALLER, ENGINE);
    assert!(stale.unwrap_err().is::<CatalogRevisionChanged>());
    let policy = fixture.registry.catalog_source_policy(fixture.index.id)?;
    let kept = vec![FolderPlace::folder("data").in_root(root)];
    assert_eq!(
        policy.and_then(|policy| policy.generated_files),
        Some(GeneratedFilesChoices::new(true, kept))
    );
    Ok(())
}

/// Exclusions can take the room of a move after the places were kept. Taking one
/// of the places back must work then too.
#[test]
fn a_list_of_kept_places_can_always_become_shorter() -> Result<()> {
    use airk_core::generated_files::{FolderPlace, GeneratedFilesChoices};
    let mut fixture = Fixture::new()?;
    let root = fixture.sources[0].id;
    let kept = (0..64).map(|at| FolderPlace::folder(format!("{at:02}{}", "n".repeat(170))));
    let mut choices = GeneratedFilesChoices::new(true, kept.map(|own| own.in_root(root)).collect());
    let selection = SourceMutationDraftSelection {
        key: fixture.key(41)?,
        expected_catalog_revision: fixture
            .registry
            .catalog_state()?
            .context("catalog")?
            .revision,
        index_id: fixture.index.id,
        change: SourceMutationSelection::RetireIndex,
    };
    let mut review = super::super::read_index(&mut fixture.registry, &selection)?;
    review.sources = fixture.sources.to_vec();
    let policy = |choices: &GeneratedFilesChoices| {
        let roots = fixture.sources.iter().map(|source| SourceRoot {
            id: source.id,
            canonical_path: source.canonical_path.clone(),
            aliases: source.aliases.clone(),
            owner: source.owner,
        });
        let change = PolicyChange::ChooseGeneratedFiles {
            choices: choices.clone(),
        };
        SourcePolicy::initial(&review.index, roots.collect(), &change)
    };
    let saved = policy(&choices)?;
    let room = |before, choices: &GeneratedFilesChoices| {
        super::super::leave_room_for_a_move(&review, before, &saved, choices)
    };
    assert!(room(None, &choices).is_err());
    choices.kept.pop();
    room(Some(&saved), &choices)?;
    Ok(())
}

/// An index of an earlier version over a limit gets the rule for generated files
/// and the exclusions that are still needed in one change. A choice that the user
/// made after the scan wins, and so do the source folders of the index.
#[test]
fn an_index_over_a_limit_turns_the_rule_for_generated_files_on() -> Result<()> {
    use airk_core::generated_files::GeneratedFilesChoices;
    for folders in [vec![], vec![(1, "data")]] {
        let mut fixture = Fixture::new()?;
        let job = fixture.scan(41, too_large())?;
        let mut measured = fixture.measured(job, &folders)?;
        measured.generated_files = true;
        let draft = fixture.review(&measured, 42)?;
        fixture.apply(&draft)?;
        let status = fixture.registry.catalog_policy_status(fixture.index.id)?;
        let status = status.context("policy")?;
        assert!(status.size_adjustment_open);
        assert_eq!(
            status.policy.generated_files,
            Some(GeneratedFilesChoices {
                rule: 1,
                on: true,
                kept: vec![]
            })
        );
        assert_eq!(fixture.rules()?.len(), folders.len());

        // The next failed scan changes nothing before a complete one.
        let job = fixture.scan(43, too_large())?;
        let again = fixture.measured(job, &[(0, "images")])?;
        assert_eq!(
            obsolete(fixture.review(&again, 44)),
            MeasurementObsolete::AlreadyAdjusted
        );
        assert_eq!(
            obsolete(fixture.review(&measured, 45)),
            MeasurementObsolete::SettingsChanged
        );
        let leave = SourceMutationSelection::RemoveRoot {
            alias: fixture.sources[1].aliases[0].clone(),
        };
        let refused = fixture.select(46, leave).unwrap_err();
        assert!(
            refused
                .is::<airk_store::service::registry::catalog::source_change::SourceFoldersFixed>(),
            "{refused:#}"
        );
        fixture.scan(47, done())?;
        let job = fixture.scan(48, too_large())?;
        let mut measured = fixture.measured(job, &[(0, "images")])?;
        measured.generated_files = true;
        let refused = format!("{:#}", fixture.review(&measured, 49).unwrap_err());
        assert!(refused.contains("already chose"), "{refused}");
    }
    Ok(())
}

/// With several folders, the review names the ones that AIRK cannot follow: each
/// in its own source folder, in the order of the change. With one folder it says
/// that in `tracking`, whatever files are beside it.
#[test]
fn a_replacement_names_the_folders_that_airk_cannot_follow() -> Result<()> {
    use crate::reviewed_folders::{FolderReview, ReviewedFolders};
    use airk_core::{catalog_source_draft::FolderTracking, location_selection::Location};
    let mut fixture = Fixture::new()?;
    let job = fixture.scan(41, too_large())?;
    let measured = fixture.measured(job, &[(0, "data"), (1, "data")])?;
    let draft = fixture.review(&measured, 42)?;
    fixture.apply(&draft)?;
    fixture.scan(43, done())?;
    let sources = fixture.sources.clone();
    let on = |source: usize| Path::new(&sources[source].canonical_path);
    std::fs::create_dir(on(1).join("images"))?;
    std::fs::create_dir(on(0).join("data/raw"))?;
    std::fs::write(on(0).join("notes"), "notes")?;
    let atom = |source: usize, kind, path: &str| ScopeAtom {
        source_root_id: sources[source].id,
        kind,
        path: path.into(),
    };
    let policy = fixture
        .registry
        .catalog_source_policy(fixture.index.id)?
        .context("policy")?;
    // `data` of the other source folder stays left out for its size.
    let own = |rule: &&airk_core::source_policy::DenyRule| rule.source_root_id == sources[0].id;
    let removed = vec![policy.denies.iter().find(own).context("a rule")?.rule_id];
    let mut replace = |nonce, added: Vec<ScopeAtom>| {
        let removed = removed.clone();
        fixture.select(
            nonce,
            SourceMutationSelection::ReplaceSizeExclusions { removed, added },
        )
    };
    let many = replace(
        44,
        vec![
            atom(1, PathScope::Subtree, "images"),
            atom(0, PathScope::Subtree, "later"),
            atom(0, PathScope::Exact, "notes"),
            atom(0, PathScope::Subtree, "images"),
            atom(0, PathScope::Subtree, "data/raw"),
        ],
    )?;
    let few = replace(
        45,
        vec![
            atom(0, PathScope::Exact, "notes"),
            atom(0, PathScope::Subtree, "images"),
        ],
    )?;
    let at = |source: usize, path: &str| Location {
        index_id: many
            .request
            .operation
            .followed_folders()
            .unwrap()
            .0
            .index_id,
        source_root_id: sources[source].id,
        path: path.into(),
    };
    for (elsewhere, untracked, tracking) in [
        (vec![], vec![], FolderTracking::Tracked),
        (
            vec![(1, "images"), (0, "later"), (0, "notes"), (1, "data")],
            vec![at(1, "images")],
            FolderTracking::Tracked,
        ),
        (
            vec![(0, "images"), (1, "images")],
            vec![at(1, "images"), at(0, "images")],
            FolderTracking::NoCreationTime,
        ),
    ] {
        let reviews = ReviewedFolders::default();
        for (source, path) in elsewhere {
            reviews.put_elsewhere(&sources[source].canonical_path, path);
        }
        let expected = FolderReview {
            tracking: None,
            untracked,
        };
        assert_eq!(reviews.review(&many.request)?, expected);
        assert_eq!(reviews.review(&many.request)?, expected);
        let expected = FolderReview {
            tracking: Some(tracking),
            untracked: vec![],
        };
        assert_eq!(reviews.review(&few.request)?, expected);
    }
    Ok(())
}
