// SPDX-License-Identifier: Apache-2.0
//! The exclusions that AIRK makes by itself after a scan failed because the
//! index was over a size limit (Decision 194). Only the metadata owner of the
//! service calls this, with what the worker of that scan measured. No request
//! of a client reaches it.
use super::*;
use airk_core::{
    generated_files::GeneratedFilesChoices,
    source_policy::{OversizedIndex, SizeRule},
};

/// The measurement no longer describes the present index, so nothing changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasurementObsolete {
    /// The folder is gone or is being removed.
    RegistrationRetired,
    /// Its exclusions or source folders changed.
    SettingsChanged,
    /// Another scan has ended since.
    NewerScan,
    /// AIRK already left folders out, and no scan has completed since.
    AlreadyAdjusted,
}
impl std::fmt::Display for MeasurementObsolete {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::RegistrationRetired => "the measured folder is no longer registered",
            Self::SettingsChanged => "the exclusions or source folders changed after the scan",
            Self::NewerScan => "another scan ended after the measured one",
            Self::AlreadyAdjusted => "folders were already left out since the last complete scan",
        })
    }
}
impl std::error::Error for MeasurementObsolete {}

/// Review the exclusions for `measured`. A change by the user wins: this
/// refuses unless the index still has the exclusions, the source folders and
/// the last scan result that the measurement belongs to.
pub fn draft_for_oversized(
    registry: &mut ServiceRegistry,
    control: &Path,
    project: ProjectBinding,
    measured: &OversizedIndex,
    key: RequestKey,
    now_ms: u64,
) -> Result<SourceMutationDraft> {
    airk_host::install_layout::validate_control_root(control)?;
    review_oversized(
        registry,
        control,
        project,
        measured,
        (crate::local_ipc::caller_identity()?, key),
        airk_host::runtime_pair::engine_identity()?,
        now_ms,
    )
}

pub(super) fn review_oversized(
    registry: &mut ServiceRegistry,
    control: &Path,
    project: ProjectBinding,
    measured: &OversizedIndex,
    (caller, key): (Incarnation, RequestKey),
    engine: Sha256Digest,
    now_ms: u64,
) -> Result<SourceMutationDraft> {
    measured.validate()?;
    ensure!(
        registry.is_registered(project)?,
        MeasurementObsolete::RegistrationRetired
    );
    let state = registry
        .catalog_state()?
        .context("Indexing catalog unavailable")?;
    let index = registry
        .catalog_index_for_binding(project)?
        .filter(|index| !index.tombstone)
        .ok_or(MeasurementObsolete::RegistrationRetired)?;
    ensure!(
        index.source_revision == measured.source_revision
            && index.policy.as_ref().map(|policy| policy.digest) == measured.policy,
        MeasurementObsolete::SettingsChanged
    );
    let latest = registry.source_freshness(project, now_ms, None)?.attempt;
    ensure!(
        latest.and_then(|attempt| attempt.job) == Some(measured.job),
        MeasurementObsolete::NewerScan
    );
    if let Some(current) = registry.catalog_policy_status(index.id)? {
        ensure!(
            !current.size_adjustment_open,
            MeasurementObsolete::AlreadyAdjusted
        );
    }
    let review = read_index_at(registry, &key, state.revision, index.id, false)?;
    let operation = catalog_operation_id(caller, &key)?;
    let rules = measured
        .folders
        .iter()
        .enumerate()
        .map(|(position, folder)| {
            let source = review
                .sources
                .iter()
                .find(|source| source.enabled && source.canonical_path == folder.source)
                .ok_or(MeasurementObsolete::SettingsChanged)?;
            let selector = policy_selector(
                source,
                &ScopeAtom {
                    source_root_id: source.id,
                    kind: PathScope::Subtree,
                    path: folder.path.clone(),
                },
            )?;
            Ok(SizeRule {
                rule_id: numbered_rule_id(operation, position)?,
                source_root_id: selector.source_root_id,
                path: selector.path,
                size: folder.size,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let change = PolicyChange::LeaveOutForSize {
        rules,
        generated_files: measured
            .generated_files
            .then(GeneratedFilesChoices::turned_on),
    };
    let operation = policy_operation(registry, control, (caller, &key), &review, change, engine)?;
    previewed(
        registry,
        CatalogRequest {
            caller,
            key,
            expected_catalog_revision: state.revision,
            operation,
        },
    )
}

#[cfg(test)]
mod tests;
