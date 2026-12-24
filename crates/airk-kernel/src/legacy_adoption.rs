// SPDX-License-Identifier: Apache-2.0
//! Observation of saved legacy evidence that an earlier release adopted into a
//! Current publication. Adoption itself is no longer supported; the canonical
//! `legacy-adoption` resource stays visible in status, diagnostics and search.
use airk_store::legacy_adoption::AdoptionResource;
use anyhow::{Context, Result, ensure};

#[derive(serde::Serialize)]
pub struct LegacySavedFileCompatibility {
    pub origin: airk_core::legacy_adoption::LegacySavedOrigin,
    pub profile_families_available: bool,
}

pub(crate) struct CurrentLegacyAdoption {
    pub observation: serde_json::Value,
}

/// One canonical observation for status, diagnostics and search readiness. The
/// complete original resource stays visible, including explicit old/new mapping.
pub(crate) fn current_observation(
    store: &airk_store::FileStore,
    read: &airk_store::current::CurrentRead,
) -> Result<Option<CurrentLegacyAdoption>> {
    // A plain index is always built fresh, so this resource is normally absent.
    let Some(bytes) = read.resource(store, "legacy-adoption")? else {
        return Ok(None);
    };
    ensure!(
        bytes.len() <= 2 << 20,
        "legacy adoption observation exceeds bound"
    );
    let resource: AdoptionResource = serde_json::from_slice(&bytes)?;
    let state = read
        .collection_state()?
        .context("legacy adoption configuration missing")?;
    ensure!(
        serde_json::to_vec(&resource)? == bytes
            && resource.schema == 1
            && resource.root == read.head().scope.root
            && resource.collection == read.head().scope.collection
            && resource.roots == state.configuration.roots,
        "legacy adoption observation scope differs"
    );
    let matches_current = resource.target_incarnation == read.head().scope.incarnation
        && resource.target_sequence == read.head().sequence;
    let mut observation = serde_json::to_value(&resource)?;
    observation["matches_current_publication"] = matches_current.into();
    Ok(Some(CurrentLegacyAdoption { observation }))
}
