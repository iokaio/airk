// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_catalog_control::catalog_admission::MAX_AGENT_SELECTIONS;
use airk_core::{
    identity::Sha256Digest,
    index_catalog::{CatalogRevision, IndexDefinition, IndexId, SourceImportState},
    service::ProjectRegistration,
};

fn id(byte: u8) -> Incarnation {
    Incarnation::from_bytes([byte; 16])
}

/// One folder, "Payments".
fn listing() -> CatalogListing {
    let revision = CatalogRevision::INITIAL;
    CatalogListing {
        namespace: id(8),
        revision: Some(revision),
        indexes: vec![IndexDefinition {
            id: IndexId::from_identity(id(1)),
            name: "Payments".into(),
            backing: ProjectRegistration::new(
                "/w/payments".into(),
                "/w/payments-data".into(),
                "main".into(),
            )
            .unwrap(),
            definition_revision: revision,
            source_revision: revision,
            policy: None,
            tombstone: false,
            source_import: SourceImportState::Complete,
            description: None,
        }],
        projects: Vec::new(),
        memberships: Vec::new(),
        sources: Vec::new(),
    }
}

/// Find names a folder before anything has asked whether the agent may read it.
/// When no lease is left, a folder that exists is refused exactly like a name
/// that does not, so the full plane tells no one which names resolve.
#[test]
fn a_full_lease_plane_does_not_tell_a_known_name_from_an_unknown_one() {
    let mut nonce = 0u128;
    let mut plane = agent_plane::AgentPlane::new(
        id(9),
        Box::new(|| 1_000),
        Box::new(move || {
            nonce += 1;
            Incarnation::from_bytes(nonce.to_be_bytes())
        }),
        Box::new(|_| Ok(())),
    );
    let listing = listing();
    let asked = |plane: &mut agent_plane::AgentPlane, name: &str| {
        let names = [name.to_owned()];
        let named = agent_scope::named_scope(
            &listing,
            agent_scope::Requested::Named {
                indexes: &names,
                sets: &[],
            },
        );
        let mut leased = None;
        let answer = leased_base(&listing, named, |identity, revision| {
            let (lease, _) = plane.lease(id(200), identity, revision);
            leased = Some(lease.as_ref().err().copied());
            lease.map_err(|_| AGENT_SELECTION_CAPACITY)
        });
        (
            answer
                .map(|(base, _)| base.index_ids)
                .map_err(super::super::evidence_read::agent_refusal),
            leased,
        )
    };
    // With room, the name resolves and gets its lease.
    let (healthy, leased) = asked(&mut plane, "Payments");
    assert_eq!(healthy.unwrap(), [listing_folder()]);
    assert_eq!(leased, Some(None));
    drop(plane.close());
    for n in 0..MAX_AGENT_SELECTIONS {
        let connection = Incarnation::from_bytes((n as u128 + 1).to_be_bytes());
        let scope = Sha256Digest::from_bytes([7; 32]);
        plane
            .lease(connection, scope, CatalogRevision::INITIAL)
            .0
            .unwrap();
    }
    let (known, leased) = asked(&mut plane, "Payments");
    // The known name did reach the full plane.
    assert_eq!(leased, Some(Some(agent_plane::LeaseRefused::Capacity)));
    let (unknown, leased) = asked(&mut plane, "Nowhere");
    assert_eq!(leased, None);
    let (known, unknown) = (known.unwrap_err(), unknown.unwrap_err());
    assert_eq!(known, unknown);
    assert_eq!(
        known["structuredContent"]["error"]["code"],
        "scoped_read_unavailable"
    );
}

fn listing_folder() -> IndexId {
    IndexId::from_identity(id(1))
}
