// SPDX-License-Identifier: Apache-2.0
//! Every language the indexer lists has a test-run catalog entry, even if the entry is "no test
//! convention known" (`docs/history/campaigns/arbiter/back-to-rust.md` section 6.10). A language added to the
//! registry without one fails here; "none" is an answer AIRK can give, silence is not.
use airk_core::agent_assist::test_catalog;
use airk_ingest::adapters::registry::AdapterRegistry;
use std::collections::BTreeSet;

#[test]
fn every_registered_language_has_a_test_catalog_entry() {
    let catalog = test_catalog::catalog();
    let languages: BTreeSet<String> = AdapterRegistry::baseline()
        .descriptors()
        .map(|descriptor| descriptor.profile.language.clone())
        .collect();
    assert!(
        languages.len() > 90,
        "the registry lists {} languages",
        languages.len()
    );
    let missing: Vec<&String> = languages
        .iter()
        .filter(|language| catalog.entry_for(language).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "languages without a test catalog entry: {missing:?}"
    );
}

#[test]
fn the_catalog_names_no_language_the_registry_does_not_list() {
    let languages: BTreeSet<String> = AdapterRegistry::baseline()
        .descriptors()
        .map(|descriptor| descriptor.profile.language.clone())
        .collect();
    let stale: Vec<&str> = test_catalog::catalog()
        .languages()
        .into_iter()
        .filter(|language| !languages.contains(*language))
        .collect();
    assert!(
        stale.is_empty(),
        "catalog languages the registry does not list: {stale:?}"
    );
}
