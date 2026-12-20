// SPDX-License-Identifier: Apache-2.0
//! Opaque original admission custody retained beyond local result construction.
use super::*;
use airk_catalog_control::catalog_admission::{IssueTicket, NativeCatalogAdmission};
use airk_core::{
    identity::{RevisionToken, Sha256Digest, framed_digest},
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
};
use airk_mcp::read_attempt::{ReadAttemptContext, ReadSourceDeliveryGuard, ReadSourceGuardKind};
use std::{sync::OnceLock, task::Poll};

/// The publication of a folder's index, held so that no writer can replace it.
/// Its custody is taken after the page and before the first byte, outside the
/// catalog gate, and kept until the delivery guard is dropped after the last
/// byte. The catalog gate is taken only while it is already held, never the
/// other way round.
pub(super) trait PublicationCustody: Send + Sync {
    /// The held publication, `None` before the first one.
    fn publication(&self) -> Option<RevisionToken>;
}
impl PublicationCustody for airk_store::service::collection::HeldPublication {
    fn publication(&self) -> Option<RevisionToken> {
        self.token()
    }
}

/// The publication a page was read from, and its custody. The page is
/// transmitted only when the held publication is the one it was read from:
/// no writer can publish while the custody lives, so it stays current from
/// the check before the first write to the last byte. Each write also checks
/// the read deadline; a deadline that passes ends the reply.
pub(super) struct PublicationPin {
    pub revision: RevisionToken,
    pub custody: Box<dyn PublicationCustody>,
    pub deadline: std::time::Instant,
}
impl PublicationPin {
    fn holds(&self) -> std::io::Result<()> {
        let lost = |reason| std::io::Error::new(std::io::ErrorKind::PermissionDenied, reason);
        if std::time::Instant::now() >= self.deadline {
            return Err(lost("the read deadline passed"));
        }
        if self.custody.publication() != Some(self.revision) {
            return Err(lost("the publication of the page changed"));
        }
        Ok(())
    }
}

pub(super) struct SourceDelivery {
    gate: NativeCatalogAdmission,
    issue: IssueTicket,
    selection: Option<SelectionScopeRef>,
    identity: Sha256Digest,
    /// Set once, after the page exists. Until then a refusal is guarded by the
    /// issue and the selection alone.
    publication: OnceLock<PublicationPin>,
}
impl SourceDelivery {
    /// Bind the delivery to the publication that the page was read from and
    /// its custody. A publication that moved since the page refuses here, so
    /// nothing of the page is transmitted.
    pub(super) fn pin(&self, pin: PublicationPin) -> Result<()> {
        pin.holds()?;
        self.publication
            .set(pin)
            .map_err(|_| anyhow::anyhow!("the page publication is already pinned"))
    }
}
impl ReadSourceDeliveryGuard for SourceDelivery {
    fn kind(&self) -> ReadSourceGuardKind {
        if self.selection.is_some() {
            ReadSourceGuardKind::Selection
        } else {
            ReadSourceGuardKind::Epoch
        }
    }
    fn identity(&self) -> Sha256Digest {
        self.identity
    }
    fn check(&self) -> std::io::Result<()> {
        let issue = match &self.selection {
            Some(selection) if selection.owner == SelectionOwnerKind::Admin => {
                self.gate.check_owner_issue(self.issue)
            }
            _ => self.gate.check_issue(self.issue),
        };
        issue.map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "native original source issue revoked",
            )
        })?;
        self.publication.get().map_or(Ok(()), PublicationPin::holds)
    }
    fn poll(
        &self,
        effect: &mut dyn FnMut() -> Poll<std::io::Result<usize>>,
    ) -> Poll<std::io::Result<usize>> {
        // The held publication cannot move during the write; this refuses a
        // page whose deadline passed. It reads no storage.
        if let Some(Err(error)) = self.publication.get().map(PublicationPin::holds) {
            return Poll::Ready(Err(error));
        }
        // The owner's custody survives an edit of agent availability alone.
        let result = match &self.selection {
            Some(selection) if selection.owner == SelectionOwnerKind::Admin => self
                .gate
                .with_owner_selection(self.issue, selection, effect),
            Some(selection) => self.gate.with_live_selection(self.issue, selection, effect),
            None => self.gate.with_issue(self.issue, effect),
        };
        result.unwrap_or_else(|_| {
            Poll::Ready(Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "native original source selection revoked",
            )))
        })
    }
}
pub(super) fn retain_selection(
    state: &Arc<State>,
    context: &ReadAttemptContext,
    selection: SelectionScopeRef,
) -> Result<()> {
    retain(state, context, selection).map(drop)
}

/// As [`retain_selection`], and return the guard so that the read can pin the
/// publication of its page later.
pub(super) fn retain(
    state: &Arc<State>,
    context: &ReadAttemptContext,
    selection: SelectionScopeRef,
) -> Result<Arc<SourceDelivery>> {
    let gate = state
        .catalog_gate
        .as_ref()
        .context("native source admission unavailable")?;
    let clock = gate
        .catalog_clock()
        .context("native source clock unavailable")?;
    ensure!(
        selection.service_instance == state.instance,
        "foreign native source selection service"
    );
    let issue = gate.capture_current_issue(clock.namespace, selection.catalog_revision)?;
    gate.with_live_selection(issue, &selection, || ())?;
    let identity = framed_digest(
        b"airk.native-read-delivery-selection/1",
        &[&serde_json::to_vec(&selection)?],
    );
    let guard = Arc::new(SourceDelivery {
        gate: gate.clone(),
        issue,
        selection: Some(selection),
        identity,
        publication: OnceLock::new(),
    });
    context.retain_source_delivery_guard(guard.clone())?;
    Ok(guard)
}
#[cfg(test)]
mod tests;
