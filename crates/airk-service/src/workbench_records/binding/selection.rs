// SPDX-License-Identifier: Apache-2.0
use airk_catalog_control::catalog_admission::{IssueTicket, NativeCatalogAdmission};
use airk_core::scoped_reads::SelectionScopeRef;
use anyhow::Result;

/// The exact selection registered by the issuer. Revocation takes the same
/// catalog lock as the final effect, including the SQLite commit.
#[derive(Clone)]
pub(crate) struct RecordingSelection {
    pub(crate) gate: NativeCatalogAdmission,
    pub(crate) ticket: IssueTicket,
    pub(crate) reference: SelectionScopeRef,
}

impl RecordingSelection {
    pub(crate) fn with_live<T>(&self, effect: impl FnOnce() -> T) -> Result<T> {
        self.gate
            .with_live_selection(self.ticket, &self.reference, effect)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn fixture(
        instance: airk_core::identity::Incarnation,
        scope_identity: airk_core::identity::Sha256Digest,
    ) -> Result<Self> {
        use airk_core::{
            identity::Incarnation, index_catalog::CatalogRevision, scoped_reads::SelectionOwnerKind,
        };
        let revision = CatalogRevision::INITIAL;
        let namespace = Incarnation::from_bytes([101; 16]);
        let gate = NativeCatalogAdmission::new(instance, namespace, revision, 1)?;
        let ticket = gate.begin_issue(namespace, revision)?;
        let reference = SelectionScopeRef {
            owner: SelectionOwnerKind::Admin,
            scope_identity,
            catalog_revision: revision,
            service_instance: instance,
            grant_nonce: Incarnation::from_bytes([102; 16]),
        };
        gate.register_selection(&reference)?;
        Ok(Self {
            gate,
            ticket,
            reference,
        })
    }
}
