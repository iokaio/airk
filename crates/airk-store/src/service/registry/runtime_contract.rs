// SPDX-License-Identifier: Apache-2.0
//! The contracts that a stored registry needs from the runtime that opens it.
use super::ServiceRegistry;
use airk_core::index_catalog::CatalogCapabilities;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequiredCapabilities {
    pub minimum_registry_schema: u32,
    pub authority_contract: u32,
    pub policy_contract: u32,
}
#[derive(Clone, Debug)]
pub struct RuntimeContractUnsupported {
    pub required: RequiredCapabilities,
    pub supported: CatalogCapabilities,
}
impl std::fmt::Display for RuntimeContractUnsupported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "runtime_state_contract_unsupported: stored state requires registry {}, authority {}, policy {}; candidate supports {}, {}, {}; use a runtime that supports these contracts",
            self.required.minimum_registry_schema,
            self.required.authority_contract,
            self.required.policy_contract,
            self.supported.maximum_registry_schema,
            self.supported.authority_contract,
            self.supported.policy_contract
        )
    }
}
impl std::error::Error for RuntimeContractUnsupported {}
impl RequiredCapabilities {
    pub fn require_supported(&self, candidate: &CatalogCapabilities) -> Result<()> {
        if !candidate.supports(
            self.minimum_registry_schema,
            self.authority_contract,
            self.policy_contract,
        ) {
            return Err(RuntimeContractUnsupported {
                required: self.clone(),
                supported: candidate.clone(),
            }
            .into());
        }
        Ok(())
    }
}

/// Read only. A registry of another schema is refused by the open itself.
pub fn required_capabilities(control: &Path) -> Result<RequiredCapabilities> {
    required_capabilities_before(control, None)
}

/// Read the runtime contract within the caller's existing observation deadline.
pub fn required_capabilities_before(
    control: &Path,
    until: Option<std::time::Instant>,
) -> Result<RequiredCapabilities> {
    let control = control.canonicalize()?;
    if !control.join("service-1.4.sqlite3").try_exists()? {
        ensure!(
            !control.join("service-1.4.owner.json").try_exists()?,
            "runtime contract registry missing with retained owner"
        );
        return Ok(RequiredCapabilities {
            minimum_registry_schema: 0,
            authority_contract: 0,
            policy_contract: 0,
        });
    }
    let state = ServiceRegistry::with_saved_before(&control, until, None, |registry| {
        registry.catalog_state()
    })?;
    Ok(RequiredCapabilities {
        minimum_registry_schema: airk_core::index_catalog::REGISTRY_SCHEMA,
        authority_contract: state.as_ref().map_or(0, |state| state.authority_contract),
        policy_contract: state.as_ref().map_or(0, |state| state.policy_contract),
    })
}

#[cfg(test)]
mod tests;
