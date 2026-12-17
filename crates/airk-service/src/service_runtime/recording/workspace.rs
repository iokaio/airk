// SPDX-License-Identifier: Apache-2.0
//! Decision 88 routes on the authenticated recording stream. Snapshot work
//! runs on blocking threads so the connection's other requests keep moving.
use super::*;
use airk_kernel::change_witness::WitnessLimits;

/// Memory charged to the service resource owner for one background hasher:
/// line hashes for 2,000,000 lines plus one bounded file read.
const HASHER_RESERVATION_BYTES: u64 = 48 << 20;

impl LiveConnection {
    fn bound_handle(
        &self,
        binding: wire::HostActivityBinding,
    ) -> Result<(TurnHandle, IndexId), Code> {
        let turns = self
            .owner
            .turns
            .lock()
            .map_err(|_| Code::RecordingCapacity)?;
        let turn = turns
            .get(&binding.session_id)
            .filter(|turn| turn.admits_activity(self.connection, binding))
            .ok_or(Code::RecordingBindingMismatch)?;
        Ok((turn.handle, turn.recording_index))
    }

    pub(super) async fn workspace_baseline(
        &self,
        peer: &Arc<NativePeer>,
        binding: wire::HostActivityBinding,
    ) -> Reply {
        if !peer.is_live() || !self.witness.live() {
            return Code::RecordingPeerUnverified.into();
        }
        let (handle, index) = match self.bound_handle(binding) {
            Ok(bound) => bound,
            Err(code) => return code.into(),
        };
        let Some(state) = self.owner.state.upgrade() else {
            return Code::RecordingPeerUnverified.into();
        };
        // The background hasher runs inside the same optional-compute
        // admission that native scoring uses. A refusal leaves its files
        // with the budget reason; the baseline itself still runs.
        let admission = state
            .supervisor
            .reserve_optional(HASHER_RESERVATION_BYTES)
            .await
            .ok()
            .map(
                |reservation| -> crate::workbench_records::binding::HasherAdmission {
                    Box::new(reservation)
                },
            );
        // The hasher hashes only while the service preset admits background
        // work, the same resource owner that admits indexing.
        let admitted = state.supervisor.background_admission();
        let owner = self.owner.clone();
        let control = state.control_root.clone();
        let process = binding.process_owner_id;
        let observed = tokio::task::spawn_blocking(move || {
            // The witness never observes without the indexer's exclusions.
            let policy = airk_store::service::registry::ServiceRegistry::with_saved_before(
                &control,
                Some(Instant::now() + Duration::from_secs(1)),
                None,
                |registry| registry.catalog_source_policy(index),
            )
            .ok();
            owner.registry.workspace_baseline(
                handle,
                process,
                policy,
                Some(control),
                admission,
                admitted,
                WitnessLimits::default(),
            )
        })
        .await;
        match observed {
            Ok(Ok(observed)) => Reply::WorkspaceBaselineTaken { observed },
            _ => Code::RecordingBindingMismatch.into(),
        }
    }

    pub(super) async fn workspace_settle(
        &self,
        peer: &Arc<NativePeer>,
        binding: wire::HostActivityBinding,
        observation: wire::TimedHostActivity,
    ) -> Reply {
        if !peer.is_live() || !self.witness.live() {
            return Code::RecordingPeerUnverified.into();
        }
        let handle = match self.bound_handle(binding) {
            Ok((handle, _)) => handle,
            Err(code) => return code.into(),
        };
        let owner = self.owner.clone();
        let process = binding.process_owner_id;
        let settled = tokio::task::spawn_blocking(move || {
            owner
                .registry
                .append_process_activity(handle, process, observation, None)
        })
        .await;
        match settled {
            Ok(Ok(capture)) => Reply::HostActivityAccepted { capture },
            _ => Code::RecordingBindingMismatch.into(),
        }
    }
}
