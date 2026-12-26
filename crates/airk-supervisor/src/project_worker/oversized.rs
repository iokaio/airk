// SPDX-License-Identifier: Apache-2.0
use airk_core::{service::WorkerIdentity, source_policy::OversizedIndex};
use airk_kernel::Kernel;
use airk_store::service::registry::ServiceRegistry;
use anyhow::Result;

/// What to leave out after the scan `job` failed because the index is over a
/// size limit (Decision 194). `None` for every other failure, if nothing helps,
/// and if AIRK already left folders out since the last complete scan.
pub(super) fn measure(
    kernel: &Kernel,
    registry: &ServiceRegistry,
    identity: &WorkerIdentity,
    job: airk_core::identity::Sha256Digest,
    failure: &anyhow::Error,
) -> Result<Option<OversizedIndex>> {
    let Some(exceeded) = airk_kernel::diagnostics::indexing_failure_code(failure)
        .and_then(|code| airk_kernel::oversized::exceeded_limit(&code))
    else {
        return Ok(None);
    };
    // Read before the measurement. The service compares it with what is
    // present when it makes the change.
    let Some(index) = registry
        .catalog_index_for_binding(identity.project)?
        .filter(|index| !index.tombstone)
    else {
        return Ok(None);
    };
    let present = registry.catalog_policy_status(index.id)?;
    let policy = kernel.source_policy_digest()?;
    if present.is_some_and(|policy| policy.size_adjustment_open)
        || index.policy.as_ref().map(|policy| policy.digest) != policy
    {
        return Ok(None);
    }
    airk_kernel::service_execution::progress_phase(
        airk_core::service_progress::WorkPhase::Discovering,
    );
    let adjustment = kernel
        .refresh_service_snapshot()?
        .folders_over_size_limits(exceeded)?;
    if adjustment.is_empty() {
        return Ok(None);
    }
    let measured = OversizedIndex {
        job,
        source_revision: index.source_revision,
        policy,
        generated_files: adjustment.generated_files,
        folders: adjustment.folders,
    };
    measured.validate()?;
    Ok(Some(measured))
}
