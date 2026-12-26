// SPDX-License-Identifier: Apache-2.0
//! Native read-only source reviews. The metadata actor revalidates these before
//! accepting the existing catalog fence; a frontend digest is never native proof.
use airk_core::{
    catalog_management::{
        CatalogEntity, CatalogItem, CatalogKind, CatalogOperation, CatalogPageRequest,
        CatalogRequest, CatalogRevisionChanged, CatalogSource, MAX_PAGE_BYTES,
        catalog_operation_id,
    },
    catalog_setup::{IndexSetupRequest, SetupExclusion, SetupSource, kept_places_can_move},
    catalog_source_change::{
        IndexRetirementReason, SourceChangePlan, SourceConfigurationSnapshot, new_source_id,
        source_job_id,
    },
    catalog_source_draft::{
        SourceMutationDraft, SourceMutationDraftSelection, SourceMutationSelection,
    },
    generated_files::{
        FolderClass, FolderPlace, GeneratedFilesChoices, GeneratedFilesRefused, KeptFolders,
        OneFolder,
    },
    identity::{Incarnation, Sha256Digest},
    index_catalog::{
        CatalogRevision, DenyId, IndexDefinition, IndexId, MAX_SOURCE_ROOTS, PathScope, ScopeAtom,
        SourceImportState, relative_path,
    },
    service::{ProjectBinding, RequestKey},
    service_configuration::{ConfigurationRequest, ProjectConfiguration, policy_fits},
    source_policy::{PolicyChange, SourcePolicy, SourceRoot, TrimRule},
};
use airk_store::{
    roots::RootConfig,
    service::{
        collection::{Collection, read_settings_digest},
        data_scope,
        registry::ServiceRegistry,
    },
};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, path::Path};

pub mod size_adjustment;

struct IndexReview {
    index: IndexDefinition,
    sources: Vec<CatalogSource>,
}
/// A native event can be discarded only after these explicit no-effect
/// observations. Other metadata/filesystem errors retain the accepted event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeMissingSourceObsolete {
    RegistrationRetired,
    EpochChanged,
    RootReturned,
}
impl std::fmt::Display for NativeMissingSourceObsolete {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::RegistrationRetired => "native missing-source registration is retired",
            Self::EpochChanged => "native missing-source observation epochs changed",
            Self::RootReturned => "native missing-source path has returned",
        })
    }
}
impl std::error::Error for NativeMissingSourceObsolete {}
fn read_index(
    registry: &mut ServiceRegistry,
    selection: &SourceMutationDraftSelection,
) -> Result<IndexReview> {
    selection
        .validate()
        .context("validate native source draft selection")?;
    read_index_at(
        registry,
        &selection.key,
        selection.expected_catalog_revision,
        selection.index_id,
        selection.change == SourceMutationSelection::RetireIndex,
    )
}
/// The index and its sources at exactly this catalog revision. A retirement
/// reads no sources.
fn read_index_at(
    registry: &mut ServiceRegistry,
    key: &RequestKey,
    expected_catalog_revision: CatalogRevision,
    index_id: IndexId,
    retires: bool,
) -> Result<IndexReview> {
    let state = registry
        .catalog_state()
        .context("read native source draft catalog state")?
        .context("Indexing catalog unavailable")?;
    ensure!(
        state.activated
            && state.authority_contract == 1
            && state.policy_contract
                <= airk_store::service::registry::catalog::SUPPORTED_POLICY_CONTRACT
            && state.namespace == key.namespace,
        "source review catalog unavailable (namespace matches {}, active {}, authority {}, policy {})",
        state.namespace == key.namespace,
        state.activated,
        state.authority_contract,
        state.policy_contract
    );
    if state.revision != expected_catalog_revision {
        return Err(anyhow::Error::new(CatalogRevisionChanged).context(format!(
            "source review catalog changed (saved revision {}, requested {})",
            state.revision.get(),
            expected_catalog_revision.get()
        )));
    }
    let (namespace, epoch) = registry
        .saved_request_epoch()
        .context("read native source draft request epoch")?;
    ensure!(
        namespace == key.namespace && epoch == key.epoch,
        "source draft request key expired (saved epoch {epoch}, requested {}, namespace matches {})",
        key.epoch,
        namespace == key.namespace
    );
    let detail = registry
        .catalog_detail(
            &CatalogEntity::Index { id: index_id },
            Some(expected_catalog_revision),
        )
        .context("read selected native source draft index")?;
    let Some(CatalogItem::Index(index)) = detail.item else {
        anyhow::bail!("selected index unavailable")
    };
    ensure!(
        detail.namespace == key.namespace
            && detail.revision == expected_catalog_revision
            && !index.tombstone,
        "source index is not ready for reviewed mutation"
    );
    ensure!(
        registry
            .get(index.backing.binding)
            .context("read active native source draft backing")?
            .registration
            == index.backing,
        "source registration binding changed"
    );
    // Retirement is also the exit from a failed or unknown source mutation.
    // Its native worker census and fence bind the immutable index backing;
    // it does not need an enabled source roster or readable RootConfig.
    if retires {
        return Ok(IndexReview {
            index,
            sources: Vec::new(),
        });
    }
    ensure!(
        index.source_import == SourceImportState::Complete,
        "source index is not ready for reviewed mutation"
    );
    let page = registry.catalog_page(&CatalogPageRequest {
        kind: CatalogKind::Sources,
        index_id: Some(index.id),
        project_id: None,
        after: None,
        expected_catalog_revision: Some(expected_catalog_revision),
        limit: 32,
        max_bytes: MAX_PAGE_BYTES,
    })?;
    ensure!(
        page.namespace == key.namespace
            && page.revision == expected_catalog_revision
            && page.continuation.is_none()
            && page.items.len() <= MAX_SOURCE_ROOTS,
        "source metadata review incomplete"
    );
    let sources = page
        .items
        .into_iter()
        .map(|item| match item {
            CatalogItem::Source(source) => Ok(source),
            _ => anyhow::bail!("source metadata kind changed"),
        })
        .collect::<Result<Vec<_>>>()?;
    catalog_snapshot(&index, &sources)?;
    Ok(IndexReview { index, sources })
}
fn catalog_snapshot(
    index: &IndexDefinition,
    sources: &[CatalogSource],
) -> Result<SourceConfigurationSnapshot> {
    let mut paths = BTreeMap::new();
    let mut aliases = BTreeMap::new();
    let mut owners = 0;
    for source in sources {
        ensure!(
            source.index_id == index.id
                && paths.insert(&source.canonical_path, source.id).is_none(),
            "source identity or path duplicated"
        );
        if !source.enabled {
            continue;
        }
        if source.owner {
            ensure!(
                source.canonical_path == index.backing.root && source.aliases.is_empty(),
                "catalog primary source changed"
            );
            owners += 1;
        } else {
            ensure!(
                source.aliases.len() == 1,
                "catalog source requires exactly one alias"
            );
            ensure!(
                aliases
                    .insert(source.aliases[0].clone(), source.canonical_path.clone())
                    .is_none(),
                "catalog source alias duplicated"
            );
        }
    }
    ensure!(owners == 1, "catalog primary source unavailable");
    let snapshot = SourceConfigurationSnapshot {
        primary_root: index.backing.root.clone(),
        aliases,
    };
    snapshot.validate()?;
    Ok(snapshot)
}
/// Native selected-collection observation only: no Kernel status, source walk,
/// extraction, index creation, configuration write or model opening.
fn inspect_configuration(
    control: &Path,
    namespace: Incarnation,
    review: &IndexReview,
    change: &SourceMutationSelection,
) -> Result<(
    ConfigurationRequest,
    SourceConfigurationSnapshot,
    SourceConfigurationSnapshot,
)> {
    let registration = &review.index.backing;
    airk_kernel::service_projects::validate_retained(registration)?;
    data_scope::check(Path::new(&registration.data_root), control, namespace)?;
    let selected = Collection::existing(
        Path::new(&registration.data_root),
        &registration.root,
        &registration.collection,
    )?
    .select()?;
    let settings = read_settings_digest(&selected.store, &registration.root)?;
    let incarnation = selected
        .store
        .service_incarnation()?
        .context("selected source collection has no incarnation")?;
    let mut roots = RootConfig::load(selected.store.directory(), &registration.root)?;
    let before = SourceConfigurationSnapshot {
        primary_root: registration.root.clone(),
        aliases: roots.roots.clone(),
    };
    ensure!(
        before == catalog_snapshot(&review.index, &review.sources)?,
        "catalog differs from actual native RootConfig"
    );
    let configuration = match change {
        SourceMutationSelection::AddRoot { alias, path } => {
            roots.add(
                alias,
                Path::new(path),
                Path::new(&registration.root),
                Path::new(&registration.data_root),
            )?;
            ProjectConfiguration::AddRoot {
                alias: alias.clone(),
                path: roots
                    .roots
                    .get(alias)
                    .context("prepared alias missing")?
                    .clone(),
            }
        }
        SourceMutationSelection::RemoveRoot { alias } => {
            roots.remove(alias)?;
            ProjectConfiguration::RemoveRoot {
                alias: alias.clone(),
            }
        }
        SourceMutationSelection::RetireIndex
        | SourceMutationSelection::TrimPath { .. }
        | SourceMutationSelection::UnblockPath { .. }
        | SourceMutationSelection::ReplaceSizeExclusions { .. }
        | SourceMutationSelection::ChooseGeneratedFiles { .. } => {
            anyhow::bail!("this mutation does not change RootConfig")
        }
    };
    airk_store::roots::validate_sources(
        Path::new(&registration.root),
        Path::new(&registration.data_root),
        &roots.roots,
    )?;
    // An additional root may neither live inside storage nor contain it. Keep
    // inherited primary-root storage rules unchanged for the immutable backing.
    let data = Path::new(&registration.data_root);
    ensure!(
        roots
            .roots
            .values()
            .all(|root| !data.starts_with(root) && !Path::new(root).starts_with(data)),
        "additional source overlaps index storage"
    );
    let after = SourceConfigurationSnapshot {
        primary_root: registration.root.clone(),
        aliases: roots.roots,
    };
    before.validate()?;
    after.validate()?;
    ensure!(
        read_settings_digest(&selected.store, &registration.root)? == settings,
        "source settings changed during native review"
    );
    let configuration = ConfigurationRequest {
        prepare: false,
        incarnation,
        settings,
        configuration,
    };
    configuration.validate()?;
    Ok((configuration, before, after))
}
fn desired_sources(
    review: &IndexReview,
    after: &SourceConfigurationSnapshot,
    operation: Incarnation,
) -> Result<Vec<SourceRoot>> {
    let mut desired = vec![(after.primary_root.clone(), true, Vec::new())];
    desired.extend(
        after
            .aliases
            .iter()
            .map(|(alias, path)| (path.clone(), false, vec![alias.clone()])),
    );
    let mut sources = Vec::with_capacity(desired.len());
    for (path, owner, aliases) in desired {
        let id = if let Some(existing) = review
            .sources
            .iter()
            .find(|source| source.canonical_path == path)
        {
            ensure!(
                existing.owner == owner,
                "existing source owner cannot be rebound"
            );
            existing.id
        } else {
            new_source_id(review.index.id, operation, &path)?
        };
        let source = SourceRoot {
            id,
            canonical_path: path,
            aliases,
            owner,
        };
        source.validate()?;
        sources.push(source);
    }
    sources.sort_by_key(|source| source.id);
    Ok(sources)
}

fn policy_rule_id(operation: Incarnation) -> Result<DenyId> {
    let digest =
        airk_core::identity::framed_digest(b"airk/native-trim-rule/1", &[operation.as_bytes()])
            .to_string();
    Ok(DenyId::from_identity(digest[..32].parse()?))
}

/// The identity of the rule at `position` of a change that adds several.
fn numbered_rule_id(operation: Incarnation, position: usize) -> Result<DenyId> {
    let digest = airk_core::identity::framed_digest(
        b"airk/native-numbered-rule/1",
        &[
            operation.as_bytes(),
            &u32::try_from(position)?.to_be_bytes(),
        ],
    )
    .to_string();
    Ok(DenyId::from_identity(digest[..32].parse()?))
}

/// Resolve existing components read-only before review. Missing suffixes are
/// intentional future selectors, not permission to follow a redirected parent.
/// Native policy matching supplies the platform's case equivalence separately.
fn policy_selector(source: &CatalogSource, selector: &ScopeAtom) -> Result<ScopeAtom> {
    selector.validate()?;
    ensure!(
        source.id == selector.source_root_id && source.enabled,
        "policy selector requires an enabled source identity"
    );
    let canonical = ScopeAtom {
        source_root_id: source.id,
        kind: selector.kind,
        path: resolved_selector(
            Path::new(&source.canonical_path),
            selector.kind,
            &selector.path,
        )?,
    };
    canonical.validate()?;
    Ok(canonical)
}

/// What a selector names is a directory where it says file, or the reverse.
#[derive(Debug)]
pub(crate) struct SelectorKindDiffers;
impl std::fmt::Display for SelectorKindDiffers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("policy selector kind differs from its source object")
    }
}
impl std::error::Error for SelectorKindDiffers {}

/// The path of a selector in the spelling of its source.
pub(crate) fn resolved_selector(root: &Path, kind: PathScope, selector: &str) -> Result<String> {
    ensure!(
        selector.split('/').count() <= 256,
        "policy selector exceeds native component review budget"
    );
    let canonical_root = root
        .canonicalize()
        .context("policy source root is unavailable")?;
    let same_root = canonical_root == root;
    #[cfg(windows)]
    let same_root = same_root
        || match (canonical_root.to_str(), root.to_str()) {
            (Some(canonical), Some(saved)) => {
                canonical.strip_prefix(r"\\?\").unwrap_or(canonical)
                    == saved.strip_prefix(r"\\?\").unwrap_or(saved)
            }
            _ => false,
        };
    ensure!(same_root, "policy source root binding changed");
    let mut path = canonical_root.clone();
    let mut missing = false;
    for component in selector
        .split('/')
        .filter(|component| !component.is_empty())
    {
        path.push(component);
        if !missing {
            match std::fs::symlink_metadata(&path) {
                Ok(metadata) => {
                    ensure!(
                        !metadata.file_type().is_symlink(),
                        "policy selector crosses a link"
                    );
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        ensure!(
                            metadata.file_attributes() & 0x400 == 0,
                            "policy selector crosses a reparse point"
                        );
                    }
                    path = path.canonicalize()?;
                    ensure!(
                        path.starts_with(&canonical_root),
                        "policy selector escapes its source root"
                    );
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => missing = true,
                Err(error) => return Err(error.into()),
            }
        }
    }
    if !missing {
        let metadata = std::fs::symlink_metadata(&path)?;
        ensure!(
            match kind {
                PathScope::Exact => metadata.is_file(),
                PathScope::Subtree => metadata.is_dir(),
            },
            SelectorKindDiffers
        );
    }
    let relative = path
        .strip_prefix(&canonical_root)
        .context("policy selector source binding changed")?;
    relative
        .components()
        .map(|part| {
            part.as_os_str()
                .to_str()
                .context("non-UTF-8 policy selector is unsupported")
        })
        .collect::<Result<Vec<_>>>()
        .map(|parts| parts.join("/"))
}

/// The index must still be able to move with the places that the user adds. A
/// list without a new place is never too long.
fn leave_room_for_a_move(
    review: &IndexReview,
    before: Option<&SourcePolicy>,
    after: &SourcePolicy,
    choices: &GeneratedFilesChoices,
) -> Result<()> {
    let saved = before.and_then(|policy| policy.generated_files.as_ref());
    let saved = saved.map_or(&[][..], |saved| &saved.kept);
    if choices.kept.iter().all(|kept| saved.contains(kept)) {
        return Ok(());
    }
    let exclusions = after
        .denies
        .iter()
        .map(|rule| {
            let source = review
                .sources
                .iter()
                .find(|source| source.id == rule.source_root_id)
                .context("an exclusion names an unknown source")?;
            Ok(SetupExclusion {
                source: source.canonical_path.clone(),
                kind: rule.kind,
                path: rule.path.clone(),
                size: rule.size,
            })
        })
        .collect::<Result<_>>()?;
    // Only the size of this request counts.
    let any = Incarnation::from_bytes([255; 16]);
    let request = IndexSetupRequest {
        caller: any,
        key: RequestKey {
            namespace: any,
            epoch: 1,
            nonce: any,
        },
        expected_catalog_revision: review.index.source_revision,
        name: review.index.name.clone(),
        registration: review.index.backing.clone(),
        sources: review
            .sources
            .iter()
            .map(|source| SetupSource {
                canonical_path: source.canonical_path.clone(),
                aliases: source.aliases.clone(),
                owner: source.owner,
            })
            .collect(),
        setup_watch: false,
        exclusions,
        moves: None,
        generated_files: None,
    };
    kept_places_can_move(&request, choices)
}

fn inspect_policy_configuration(
    registry: &ServiceRegistry,
    control: &Path,
    namespace: Incarnation,
    review: &IndexReview,
    change: &PolicyChange,
    operation_id: Incarnation,
) -> Result<ConfigurationRequest> {
    let registration = &review.index.backing;
    airk_kernel::service_projects::validate_retained(registration)?;
    data_scope::check(Path::new(&registration.data_root), control, namespace)?;
    let selected = Collection::existing(
        Path::new(&registration.data_root),
        &registration.root,
        &registration.collection,
    )?
    .select()?;
    let settings = read_settings_digest(&selected.store, &registration.root)?;
    let incarnation = selected
        .store
        .service_incarnation()?
        .context("selected policy collection has no incarnation")?;
    let configured = RootConfig::load(selected.store.directory(), &registration.root)?;
    ensure!(
        SourceConfigurationSnapshot {
            primary_root: registration.root.clone(),
            aliases: configured.roots
        } == catalog_snapshot(&review.index, &review.sources)?,
        "catalog differs from actual native RootConfig"
    );
    let before = registry.catalog_source_policy(review.index.id)?;
    let after = if let Some(policy) = &before {
        policy
            .preview_change(policy.identity()?, change.clone())?
            .after
    } else {
        let roots = review
            .sources
            .iter()
            .filter(|source| source.enabled)
            .map(|source| SourceRoot {
                id: source.id,
                canonical_path: source.canonical_path.clone(),
                aliases: source.aliases.clone(),
                owner: source.owner,
            })
            .collect();
        SourcePolicy::initial(&review.index, roots, change)?
    };
    if let PolicyChange::ChooseGeneratedFiles { choices } = change {
        policy_fits(after.clone())
            .and_then(|()| leave_room_for_a_move(review, before.as_ref(), &after, choices))
            .map_err(|error| error.context(GeneratedFilesRefused::TooManyPlaces))?;
    }
    let request = ConfigurationRequest {
        prepare: false,
        incarnation,
        settings,
        configuration: ProjectConfiguration::ApplySourcePolicy {
            policy: Box::new(after),
            operation_id,
        },
    };
    request.validate()?;
    ensure!(
        read_settings_digest(&selected.store, &registration.root)? == settings,
        "source settings changed during native policy review"
    );
    Ok(request)
}

/// The operation that applies `change` to the exclusions of the reviewed index.
fn policy_operation(
    registry: &ServiceRegistry,
    control: &Path,
    (caller, key): (Incarnation, &RequestKey),
    review: &IndexReview,
    change: PolicyChange,
    engine: Sha256Digest,
) -> Result<CatalogOperation> {
    let configuration = inspect_policy_configuration(
        registry,
        control,
        key.namespace,
        review,
        &change,
        catalog_operation_id(caller, key)?,
    )
    .context("native exclusion configuration review")?;
    let policy = review.index.policy.as_ref();
    Ok(CatalogOperation::ChangeIndexPolicy {
        id: review.index.id,
        expected_source_revision: review.index.source_revision,
        expected_policy_epoch: policy.map_or(0, |policy| policy.epoch.get()),
        expected_policy_digest: policy.map(|policy| policy.digest),
        change,
        configuration: Box::new(configuration),
        engine_identity: engine,
    })
}

/// The selector in the spelling of its source on disk.
fn reviewed_selector(review: &IndexReview, selector: &ScopeAtom) -> Result<ScopeAtom> {
    let source = review
        .sources
        .iter()
        .find(|source| source.id == selector.source_root_id)
        .context("selected policy source is unavailable")?;
    policy_selector(source, selector).context("native trim selector review")
}

/// The policy change that a client may ask for. `None` for a change of the
/// source folders themselves.
fn selected_policy_change(
    review: &IndexReview,
    before: Option<&SourcePolicy>,
    change: &SourceMutationSelection,
    operation: Incarnation,
) -> Result<Option<PolicyChange>> {
    Ok(Some(match change {
        SourceMutationSelection::TrimPath {
            source_root_id,
            kind,
            path,
        } => PolicyChange::Trim {
            rule_id: policy_rule_id(operation)?,
            selector: reviewed_selector(
                review,
                &ScopeAtom {
                    source_root_id: *source_root_id,
                    kind: *kind,
                    path: path.clone(),
                },
            )?,
        },
        SourceMutationSelection::UnblockPath { rule_id } => {
            PolicyChange::Unblock { rule_id: *rule_id }
        }
        SourceMutationSelection::ReplaceSizeExclusions { removed, added } => {
            PolicyChange::ReplaceSizeExclusions {
                removed: removed.clone(),
                added: added
                    .iter()
                    .enumerate()
                    .map(|(position, selector)| {
                        Ok(TrimRule {
                            rule_id: numbered_rule_id(operation, position)?,
                            selector: reviewed_selector(review, selector)?,
                        })
                    })
                    .collect::<Result<_>>()?,
            }
        }
        SourceMutationSelection::ChooseGeneratedFiles { on, kept } => {
            PolicyChange::ChooseGeneratedFiles {
                choices: chosen_generated_files(review, before, *on, kept)?,
            }
        }
        SourceMutationSelection::AddRoot { .. }
        | SourceMutationSelection::RemoveRoot { .. }
        | SourceMutationSelection::RetireIndex => return Ok(None),
    }))
}

/// The choices as the policy stores them. A place that the user keeps already
/// stays as it is, also if its folder is gone now.
fn chosen_generated_files(
    review: &IndexReview,
    before: Option<&SourcePolicy>,
    on: bool,
    kept: &[KeptFolders],
) -> Result<GeneratedFilesChoices> {
    let saved = before.and_then(|policy| policy.generated_files.as_ref());
    let saved = saved.map_or(&[][..], |saved| &saved.kept);
    let kept = kept
        .iter()
        .map(|kept| {
            if saved.contains(kept) {
                return Ok(kept.clone());
            }
            let source = review
                .sources
                .iter()
                .find(|source| source.id == kept.root() && source.enabled)
                .context("a kept folder names a source folder that is not in use")?;
            let place = resolved_place(Path::new(&source.canonical_path), &kept.place())?;
            Ok(place.in_root(kept.root()))
        })
        .collect::<Result<_>>()
        .map_err(|error: anyhow::Error| error.context(GeneratedFilesRefused::InvalidPlace))?;
    Ok(GeneratedFilesChoices::new(on, kept))
}

/// A place that the user keeps, in the spelling of its source. The name of a
/// class is literal, because each of its folders can be missing.
pub(crate) fn resolved_place(root: &Path, place: &FolderPlace) -> Result<FolderPlace> {
    let literal = |text: &str| {
        ensure!(
            !text.contains(['*', '?']) && !text.chars().any(char::is_control),
            "a kept folder is not a literal path"
        );
        Ok(())
    };
    let folder = |path: &str| resolved_selector(root, PathScope::Subtree, path);
    Ok(match place {
        FolderPlace::Folder(OneFolder { path }) => {
            literal(path)?;
            relative_path(path, false)?;
            FolderPlace::folder(folder(path)?)
        }
        FolderPlace::Class(FolderClass { parent, name }) => {
            literal(parent)?;
            literal(name)?;
            relative_path(parent, true)?;
            relative_path(name, false)?;
            ensure!(!name.contains('/'), "a class of folders has one name");
            FolderPlace::class(folder(parent)?, name)
        }
    })
}

pub fn draft(
    registry: &mut ServiceRegistry,
    control: &Path,
    selection: &SourceMutationDraftSelection,
) -> Result<SourceMutationDraft> {
    airk_host::install_layout::validate_control_root(control)
        .context("native source draft control root")?;
    let caller = crate::local_ipc::caller_identity().context("native source draft caller")?;
    let engine =
        airk_host::runtime_pair::engine_identity().context("native source draft engine")?;
    draft_native(registry, control, selection, caller, engine)
}
fn draft_native(
    registry: &mut ServiceRegistry,
    control: &Path,
    selection: &SourceMutationDraftSelection,
    caller: Incarnation,
    engine: Sha256Digest,
) -> Result<SourceMutationDraft> {
    let review = read_index(registry, selection).context("native source draft index review")?;
    let operation_id = catalog_operation_id(caller, &selection.key)?;
    let before = registry.catalog_source_policy(review.index.id)?;
    let policy_change =
        selected_policy_change(&review, before.as_ref(), &selection.change, operation_id)?;
    let operation = match (&selection.change, policy_change) {
        (_, Some(change)) => policy_operation(
            registry,
            control,
            (caller, &selection.key),
            &review,
            change,
            engine,
        )?,
        (SourceMutationSelection::RetireIndex, None) => CatalogOperation::RetireIndex {
            id: review.index.id,
            expected_definition_revision: review.index.definition_revision,
            expected_source_revision: review.index.source_revision,
            reason: IndexRetirementReason::Explicit,
        },
        (change, None) => {
            let (configuration, before, after) =
                inspect_configuration(control, selection.key.namespace, &review, change)?;
            let plan = SourceChangePlan {
                registration: review.index.backing.clone(),
                engine_identity: engine,
                job: source_job_id(review.index.backing.binding, caller, &selection.key)?,
                configuration,
                before,
                sources: desired_sources(&review, &after, operation_id)?,
                after,
            };
            plan.validate()?;
            CatalogOperation::BeginIndexSourceChange {
                id: review.index.id,
                expected_source_revision: review.index.source_revision,
                plan: Box::new(plan),
            }
        }
    };
    let request = CatalogRequest {
        caller,
        key: selection.key.clone(),
        expected_catalog_revision: selection.expected_catalog_revision,
        operation,
    };
    previewed(registry, request)
}
/// The complete review of `request` in the present catalog.
fn previewed(
    registry: &mut ServiceRegistry,
    request: CatalogRequest,
) -> Result<SourceMutationDraft> {
    let preview = registry
        .catalog_preview(&request)
        .context("canonical native source draft preview")?;
    let preview_digest = preview.identity()?;
    let draft = SourceMutationDraft {
        request,
        preview,
        preview_digest,
    };
    draft.validate()?;
    Ok(draft)
}
/// Invoke for FIRST admission of generic SourceBegin/ExplicitRetire preview/apply.
/// Exact saved pending/terminal replay must be resolved before this call, because
/// accepted effects legitimately change the native before-state. Missing-source
/// retirement observations cannot arrive through this public-request path.
pub fn review_request(
    registry: &mut ServiceRegistry,
    control: &Path,
    request: &CatalogRequest,
    expected_preview: Option<Sha256Digest>,
) -> Result<SourceMutationDraft> {
    airk_host::install_layout::validate_control_root(control)?;
    review_request_native(
        registry,
        control,
        request,
        expected_preview,
        crate::local_ipc::caller_identity()?,
        airk_host::runtime_pair::engine_identity()?,
    )
}
fn review_request_native(
    registry: &mut ServiceRegistry,
    control: &Path,
    request: &CatalogRequest,
    expected_preview: Option<Sha256Digest>,
    caller: Incarnation,
    engine: Sha256Digest,
) -> Result<SourceMutationDraft> {
    request.validate()?;
    ensure!(request.caller == caller, "foreign source draft caller");
    let (index_id, change) = match &request.operation {
        CatalogOperation::ChangeIndexPolicy {
            id,
            change,
            engine_identity,
            ..
        } => {
            ensure!(
                *engine_identity == engine,
                "policy draft runtime engine changed"
            );
            let selection = match change {
                PolicyChange::Trim { selector, .. } => SourceMutationSelection::TrimPath {
                    source_root_id: selector.source_root_id,
                    kind: selector.kind,
                    path: selector.path.clone(),
                },
                PolicyChange::Unblock { rule_id } => {
                    SourceMutationSelection::UnblockPath { rule_id: *rule_id }
                }
                PolicyChange::ReplaceSizeExclusions { removed, added } => {
                    SourceMutationSelection::ReplaceSizeExclusions {
                        removed: removed.clone(),
                        added: added.iter().map(|rule| rule.selector.clone()).collect(),
                    }
                }
                PolicyChange::LeaveOutForSize { .. } => {
                    anyhow::bail!("only the service leaves folders out for their size")
                }
                PolicyChange::ChooseGeneratedFiles { choices } => {
                    SourceMutationSelection::ChooseGeneratedFiles {
                        on: choices.on,
                        kept: choices.kept.clone(),
                    }
                }
            };
            (*id, selection)
        }
        CatalogOperation::BeginIndexSourceChange { id, plan, .. } => {
            ensure!(
                plan.engine_identity == engine,
                "source draft runtime engine changed"
            );
            let change = match &plan.configuration.configuration {
                ProjectConfiguration::AddRoot { alias, path } => SourceMutationSelection::AddRoot {
                    alias: alias.clone(),
                    path: path.clone(),
                },
                ProjectConfiguration::RemoveRoot { alias } => SourceMutationSelection::RemoveRoot {
                    alias: alias.clone(),
                },
                _ => anyhow::bail!("source begin requires a native root-change review"),
            };
            (*id, change)
        }
        CatalogOperation::RetireIndex {
            id,
            reason: IndexRetirementReason::Explicit,
            ..
        } => (*id, SourceMutationSelection::RetireIndex),
        _ => anyhow::bail!("source request requires the native event or completion owner"),
    };
    let draft = draft_native(
        registry,
        control,
        &SourceMutationDraftSelection {
            key: request.key.clone(),
            expected_catalog_revision: request.expected_catalog_revision,
            index_id,
            change,
        },
        caller,
        engine,
    )?;
    ensure!(
        draft.request == *request
            && expected_preview.is_none_or(|digest| digest == draft.preview_digest),
        "actual native source review changed"
    );
    Ok(draft)
}

fn require_missing_with_plain_parent(root: &Path) -> Result<()> {
    ensure!(
        root.is_absolute(),
        "native missing source requires an absolute saved path"
    );
    let missing = || -> Result<()> {
        match std::fs::symlink_metadata(root) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Ok(_) => Err(NativeMissingSourceObsolete::RootReturned.into()),
            Err(error) => Err(error.into()),
        }
    };
    missing()?;
    let mut parent = root.parent();
    for _ in 0..256 {
        let path = parent.context("missing source has no verified existing parent")?;
        match std::fs::symlink_metadata(path) {
            Ok(metadata) => {
                ensure!(
                    metadata.is_dir()
                        && !metadata.file_type().is_symlink()
                        && path.canonicalize()? == path,
                    "missing source parent is redirected or unavailable"
                );
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    ensure!(
                        metadata.file_attributes() & 0x400 == 0,
                        "missing source parent is redirected"
                    );
                }
                return missing();
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => parent = path.parent(),
            Err(error) => return Err(error.into()),
        }
    }
    anyhow::bail!("missing source parent observation exceeds bound")
}
/// Native watcher evidence only. Wire callers cannot construct or deserialize
/// this event; the accepted metadata owner rechecks its current catalog binding.
pub struct NativeMissingSourceEvent {
    project: ProjectBinding,
    registration_epoch: u64,
    configuration_epoch: u64,
}
impl NativeMissingSourceEvent {
    pub fn binding(&self) -> ProjectBinding {
        self.project
    }
    pub fn registration_epoch(&self) -> u64 {
        self.registration_epoch
    }
    pub fn configuration_epoch(&self) -> u64 {
        self.configuration_epoch
    }
    pub fn observed(
        registry: &ServiceRegistry,
        project: ProjectBinding,
        registration_epoch: u64,
        configuration_epoch: u64,
    ) -> Result<Option<Self>> {
        if !registry.is_registered(project)? {
            return Ok(None);
        }
        let current = registry.watch(project)?;
        if current.project.fencing_generation != registration_epoch
            || current.configuration_epoch != configuration_epoch
            || !current.observation.enabled
        {
            return Ok(None);
        }
        match std::fs::symlink_metadata(&current.project.registration.root) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Some(Self {
                project,
                registration_epoch,
                configuration_epoch,
            })),
            Ok(_) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}

/// Private metadata-actor entry only. The event has no wire constructor: only
/// SourceSupervisor's validated native observation can produce it. This fresh
/// check admits the original native retirement decision, not a promise that a
/// missing path cannot subsequently reappear. Accepted retries use saved intent.
pub fn draft_missing_from_event(
    registry: &mut ServiceRegistry,
    control: &Path,
    selection: &SourceMutationDraftSelection,
    event: &NativeMissingSourceEvent,
) -> Result<SourceMutationDraft> {
    airk_host::install_layout::validate_control_root(control)?;
    ensure!(
        selection.change == SourceMutationSelection::RetireIndex,
        "native missing event requires index retirement"
    );
    ensure!(
        registry.is_registered(event.binding())?,
        NativeMissingSourceObsolete::RegistrationRetired
    );
    let review = read_index(registry, selection)?;
    ensure!(
        review.index.backing.binding == event.binding(),
        "native missing event belongs to another index backing"
    );
    let watch = registry.watch(event.binding())?;
    ensure!(
        watch.project.registration == review.index.backing
            && watch.project.fencing_generation == event.registration_epoch()
            && watch.configuration_epoch == event.configuration_epoch()
            && watch.observation.enabled,
        NativeMissingSourceObsolete::EpochChanged
    );
    require_missing_with_plain_parent(Path::new(&review.index.backing.root))?;
    let request = CatalogRequest {
        caller: crate::local_ipc::caller_identity()?,
        key: selection.key.clone(),
        expected_catalog_revision: selection.expected_catalog_revision,
        operation: CatalogOperation::RetireIndex {
            id: review.index.id,
            expected_definition_revision: review.index.definition_revision,
            expected_source_revision: review.index.source_revision,
            reason: IndexRetirementReason::ConfirmedMissingSource {
                registration_epoch: event.registration_epoch(),
                configuration_epoch: event.configuration_epoch(),
            },
        },
    };
    previewed(registry, request)
}

#[cfg(test)]
mod tests;
