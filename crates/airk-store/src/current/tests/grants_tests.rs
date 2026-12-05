// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::quota::CurrentGrantScope;

fn grants(quota: &Quota, writer: &crate::WriterLock) -> Result<Vec<CurrentGrantScope>> {
    let mut scopes = quota
        .current_grants(writer)?
        .into_iter()
        .map(|grant| grant.scope().clone())
        .collect::<Vec<_>>();
    scopes.sort_by_key(|scope| (scope.incarnation, scope.transaction));
    Ok(scopes)
}

#[test]
fn orphan_cleanup_validates_foreign_incarnations_before_releasing_any_grant() -> Result<()> {
    let fixture = Fixture::new()?;
    let writer = fixture.store.lock()?;
    let current = fixture
        .store
        .current_write(&writer, &fixture.quota, &fixture.scope, CAPACITY)?;
    for id in 10..18 {
        fixture.quota.reserve_current(
            &writer,
            CurrentGrantScope {
                collection: fixture.scope.collection.clone(),
                incarnation: fixture.scope.incarnation,
                transaction: Sha256Digest::from_bytes([id; 32]),
            },
            4096,
        )?;
    }
    fixture.quota.reserve_current(
        &writer,
        CurrentGrantScope {
            collection: fixture.scope.collection.clone(),
            incarnation: Incarnation::from_bytes([93; 16]),
            transaction: Sha256Digest::from_bytes([94; 32]),
        },
        4096,
    )?;
    let before = grants(&fixture.quota, &writer)?;
    let error = current.release_orphan_grants().unwrap_err();
    assert!(
        error
            .to_string()
            .contains("foreign current recovery capacity grant")
    );
    assert_eq!(grants(&fixture.quota, &writer)?, before);
    assert_eq!(current.head()?, fixture.head);
    assert!(current.pending()?.is_none());
    Ok(())
}

#[test]
fn orphan_cleanup_never_releases_another_collections_allowance() -> Result<()> {
    let fixture = Fixture::new()?;
    let other = FileStore::new(fixture.quota.root().join("collections-1.2/other"));
    let other_writer = other.lock()?;
    let other_scope = CurrentGrantScope {
        collection: "other".into(),
        incarnation: Incarnation::from_bytes([93; 16]),
        transaction: Sha256Digest::from_bytes([94; 32]),
    };
    fixture
        .quota
        .reserve_current(&other_writer, other_scope.clone(), 4096)?;
    let writer = fixture.store.lock()?;
    let current = fixture
        .store
        .current_write(&writer, &fixture.quota, &fixture.scope, CAPACITY)?;
    fixture.quota.reserve_current(
        &writer,
        CurrentGrantScope {
            collection: fixture.scope.collection.clone(),
            incarnation: fixture.scope.incarnation,
            transaction: Sha256Digest::from_bytes([95; 32]),
        },
        4096,
    )?;
    assert_eq!(current.release_orphan_grants()?, 1);
    assert!(grants(&fixture.quota, &writer)?.is_empty());
    assert_eq!(grants(&fixture.quota, &other_writer)?, [other_scope]);
    Ok(())
}
