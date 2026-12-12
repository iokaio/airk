// SPDX-License-Identifier: Apache-2.0
//! Admission of a plain publication to the retired private reader.

use super::*;
use std::sync::Arc;

#[test]
fn plain_read_stays_strict_and_cannot_mint_a_private_owner_session() -> Result<()> {
    use crate::service::collection::integrity::native_owner::NativeBoundaryUnavailable;

    let (_temp, collection, mut registry, bound, lease, store, scope) =
        native_layout_fixture(true, initialize)?;
    let lease = Arc::new(lease);
    let worker = airk_core::service::WorkerIdentity {
        service: registry.incarnation()?,
        worker: Incarnation::from_bytes([171; 16]),
        project: lease.identity().0,
        fencing_generation: lease.identity().1.context("worker epoch missing")?,
    };
    let read = store.current_read(&scope)?;
    let token = read.token()?;
    assert!(!read.private_query_eligible()?);
    let error = collection
        .arm_native_owner(&mut registry, lease.clone(), &bound, worker)
        .err()
        .context("plain publication minted a native owner session")?;
    assert!(error.is::<NativeBoundaryUnavailable>(), "{error:#}");
    assert!(registry.recorded_integrity_damage(&lease)?.is_empty());
    assert_eq!(read.token()?, token);
    let fresh = store.current_read(&scope)?;
    assert!(!fresh.private_query_eligible()?);
    assert_eq!(fresh.token()?, token);
    Ok(())
}
