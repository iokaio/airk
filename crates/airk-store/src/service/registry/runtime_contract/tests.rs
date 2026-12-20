// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service::registry::catalog;
use airk_core::identity::Incarnation;

#[test]
fn a_stored_registry_needs_its_exact_schema_and_the_contracts_of_its_catalog() -> Result<()> {
    let root = tempfile::tempdir()?;
    let none = RequiredCapabilities {
        minimum_registry_schema: 0,
        authority_contract: 0,
        policy_contract: 0,
    };
    assert_eq!(required_capabilities(root.path())?, none);
    assert_eq!(std::fs::read_dir(root.path())?.count(), 0, "a read only");
    let registry = ServiceRegistry::open(root.path(), Incarnation::from_bytes([1; 16]))?;
    assert_eq!(
        required_capabilities(root.path())?,
        RequiredCapabilities {
            minimum_registry_schema: 14,
            ..none.clone()
        }
    );
    catalog::fixture::admit(&registry.connection, true, 1)?;
    let required = required_capabilities(root.path())?;
    assert_eq!(
        required,
        RequiredCapabilities {
            minimum_registry_schema: 14,
            authority_contract: 1,
            policy_contract: 0,
        }
    );
    required.require_supported(&catalog::capabilities())?;
    let mut predecessor = catalog::capabilities();
    predecessor.maximum_registry_schema = 13;
    assert!(
        required
            .require_supported(&predecessor)
            .unwrap_err()
            .is::<RuntimeContractUnsupported>()
    );
    drop(registry);
    std::fs::remove_file(root.path().join("service-1.4.sqlite3"))?;
    assert!(required_capabilities(root.path()).is_err());
    Ok(())
}
