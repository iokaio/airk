// SPDX-License-Identifier: Apache-2.0
//! Private ownership fence spanning prepare, wrapper placement and completion.
//! Pure claims/transition checks only: adapters must prove the live facts.
use super::super::{
    IndexDeletion, Locations, OperationKind, Refusal, SetupOperation, SetupPhase, SetupReceipt,
    Signing, canonical, decode,
};
use super::{
    InstallationImage, MAX_RECOVERY_BYTES, PublicationReceipt, RetainedRoots, RootIdentity,
    RootObservation, sha256,
};
use crate::identity::{Incarnation, Sha256Digest};
use serde::{Deserialize, Serialize};

pub const ACTIVE_SCHEMA: &str = "airk-active-setup/1";
/// Existing canonical I4 bytes carried by a private removal admission caller.
pub const EXPECTED_POINTER_FILE: &str = "expected-current.json";
pub const EXPECTED_RECORD_FILE: &str = "expected-install-record.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Admitted,
    Prepared,
    PairPublished,
    RemovalApplied,
    Settled,
}

/// A native-created object first bound in private staging before publication
/// at an initially absent root. The role and nonce determine its staging name;
/// no receipt-supplied arbitrary artifact path is accepted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreatedRoot {
    pub identity: RootIdentity,
    pub parent: RootIdentity,
    pub nonce: Incarnation,
}

fn same_volume(a: &RootIdentity, b: &RootIdentity) -> bool {
    match (a, b) {
        (
            RootIdentity::Windows {
                volume_serial: a, ..
            },
            RootIdentity::Windows {
                volume_serial: b, ..
            },
        ) => a == b,
        (RootIdentity::Unix { device: a, .. }, RootIdentity::Unix { device: b, .. }) => a == b,
        _ => false,
    }
}

fn check_identity(identity: &RootIdentity, windows: bool) -> Result<(), Refusal> {
    identity.validate()?;
    if matches!(identity, RootIdentity::Windows { .. }) != windows {
        return Err(Refusal::Malformed);
    }
    Ok(())
}

fn present(observed: &RootObservation) -> Option<&RootIdentity> {
    match observed {
        RootObservation::Absent => None,
        RootObservation::Present { identity } => Some(identity),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootBinding {
    pub initial: RootObservation,
    pub created: Option<CreatedRoot>,
}

impl RootBinding {
    fn validate(&self, windows: bool) -> Result<(), Refusal> {
        if let Some(identity) = present(&self.initial) {
            check_identity(identity, windows)?;
        }
        if let Some(created) = &self.created {
            check_identity(&created.identity, windows)?;
            check_identity(&created.parent, windows)?;
            if present(&self.initial).is_some()
                || created.identity == created.parent
                || !same_volume(&created.identity, &created.parent)
                || created.nonce.as_bytes().iter().all(|byte| *byte == 0)
            {
                return Err(Refusal::Malformed);
            }
        }
        Ok(())
    }
    fn expected(&self) -> Option<&RootIdentity> {
        present(&self.initial).or_else(|| self.created.as_ref().map(|created| &created.identity))
    }
    fn follows(&self, prior: &Self) -> bool {
        self.initial == prior.initial && (self.created == prior.created || prior.created.is_none())
    }
}

/// A directory-root replacement is distinct from changing files inside the
/// same program directory. Both the original and native-owned staged root are
/// bound before wrapper placement, and the original must remain preserved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramReplacement {
    pub original: RootIdentity,
    pub staged: CreatedRoot,
    pub payload_inventory_sha256: Sha256Digest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootBindings {
    pub program: RootBinding,
    pub data: RootBinding,
    pub state: RootBinding,
    pub cache: RootBinding,
    pub logs: RootBinding,
    pub program_replacement: Option<ProgramReplacement>,
}

impl RootBindings {
    fn rows(&self) -> [&RootBinding; 5] {
        [
            &self.program,
            &self.data,
            &self.state,
            &self.cache,
            &self.logs,
        ]
    }
    fn validate(&self, windows: bool, inventory: Sha256Digest) -> Result<(), Refusal> {
        let mut identities = Vec::new();
        for binding in self.rows() {
            binding.validate(windows)?;
            if let Some(identity) = binding.expected() {
                if identities.contains(&identity) {
                    return Err(Refusal::Malformed);
                }
                identities.push(identity);
            }
        }
        if let Some(replacement) = &self.program_replacement {
            let staged = RootBinding {
                initial: RootObservation::Absent,
                created: Some(replacement.staged.clone()),
            };
            staged.validate(windows)?;
            if Some(&replacement.original) != self.program.expected()
                || identities.contains(&&replacement.staged.identity)
                || !same_volume(&replacement.original, &replacement.staged.identity)
                || replacement.payload_inventory_sha256 != inventory
            {
                return Err(Refusal::Malformed);
            }
        }
        Ok(())
    }
    fn follows(&self, prior: &Self) -> bool {
        self.rows()
            .iter()
            .zip(prior.rows())
            .all(|(next, old)| next.follows(old))
            && (self.program_replacement == prior.program_replacement
                || prior.program_replacement.is_none())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootSnapshot {
    pub program: RootObservation,
    pub retained: RetainedRoots,
}

impl RootSnapshot {
    fn rows(&self) -> [&RootObservation; 5] {
        [
            &self.program,
            &self.retained.data,
            &self.retained.state,
            &self.retained.cache,
            &self.retained.logs,
        ]
    }
    fn validate(&self, windows: bool) -> Result<(), Refusal> {
        self.retained.validate(windows)?;
        if let Some(identity) = present(&self.program) {
            check_identity(identity, windows)?;
            if self.rows()[1..]
                .iter()
                .any(|root| present(root) == Some(identity))
            {
                return Err(Refusal::Malformed);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    Place {
        publication: Box<PublicationReceipt>,
    },
    Remove {
        installation: Box<InstallationImage>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActiveSetup {
    pub schema: String,
    pub sequence: u64,
    pub operation_sha256: Sha256Digest,
    pub operation: SetupOperation,
    pub admitted_unix_ms: u64,
    pub authority_root: RootIdentity,
    pub target: Target,
    pub selected_roots: RootBindings,
    pub prior_roots: Option<RootSnapshot>,
    pub stage: Stage,
}

fn locations(locations: &Locations) -> [&str; 5] {
    [
        &locations.program,
        &locations.data,
        &locations.state,
        &locations.cache,
        &locations.logs,
    ]
}

impl ActiveSetup {
    pub fn decode(bytes: &[u8], operation: &SetupOperation) -> Result<Self, Refusal> {
        let active: Self = decode(bytes, MAX_RECOVERY_BYTES, ACTIVE_SCHEMA, |r: &Self| {
            &r.schema
        })?;
        active.validate()?;
        active.admit_same_operation(operation)?;
        Ok(active)
    }
    pub fn admit_same_operation(&self, operation: &SetupOperation) -> Result<(), Refusal> {
        if &self.operation != operation || self.operation_sha256 != sha256(&canonical(operation)) {
            return Err(Refusal::Malformed);
        }
        Ok(())
    }
    pub fn validate(&self) -> Result<(), Refusal> {
        self.validate_with(InstallationImage::validate)
    }

    /// Validate only settled custody for an original Windows Inno retirement.
    pub fn validate_inno_predecessor(&self) -> Result<(), Refusal> {
        if self.stage != Stage::Settled {
            return Err(Refusal::Malformed);
        }
        self.validate_with(InstallationImage::validate_inno_predecessor)
    }

    fn validate_with(
        &self,
        validate_image: fn(&InstallationImage) -> Result<(), Refusal>,
    ) -> Result<(), Refusal> {
        if self.schema != ACTIVE_SCHEMA {
            return Err(Refusal::UnknownSchema);
        }
        SetupOperation::decode(&canonical(&self.operation), self.admitted_unix_ms)?;
        self.admit_same_operation(&self.operation)?;
        if self.sequence == 0 {
            return Err(Refusal::Malformed);
        }
        let (image, prior) = match &self.target {
            Target::Place { publication } => {
                publication.validate_for_with(&self.operation, validate_image)?;
                if self.stage == Stage::RemovalApplied {
                    return Err(Refusal::Malformed);
                }
                (&publication.candidate, publication.prior.as_ref())
            }
            Target::Remove { installation } => {
                validate_image(installation)?;
                if !matches!(
                    self.operation.kind,
                    OperationKind::Uninstall | OperationKind::Purge
                ) || installation.record.locations != self.operation.locations
                    || self.stage == Stage::PairPublished
                {
                    return Err(Refusal::Malformed);
                }
                (installation.as_ref(), None)
            }
        };
        let windows = matches!(image.record.signing, Signing::Windows { .. });
        check_identity(&self.authority_root, windows)?;
        self.selected_roots
            .validate(windows, self.operation.payload_inventory_sha256)?;
        match (prior, &self.prior_roots) {
            (Some(prior), Some(roots)) => {
                roots.validate(windows)?;
                if roots
                    .rows()
                    .iter()
                    .any(|root| present(root) == Some(&self.authority_root))
                {
                    return Err(Refusal::Malformed);
                }
                for ((old_path, new_path), (old_root, selected)) in
                    locations(&prior.record.locations)
                        .iter()
                        .zip(locations(&self.operation.locations))
                        .zip(roots.rows().iter().zip(self.selected_roots.rows()))
                {
                    if *old_path == new_path && *old_root != &selected.initial {
                        return Err(Refusal::Malformed);
                    }
                }
            }
            (None, None) => {}
            _ => return Err(Refusal::Malformed),
        }
        if self
            .selected_roots
            .rows()
            .iter()
            .any(|root| root.expected() == Some(&self.authority_root))
        {
            return Err(Refusal::Malformed);
        }
        if self.stage != Stage::Admitted
            && (self.selected_roots.program.expected().is_none()
                || self.selected_roots.state.expected().is_none()
                || matches!(self.target, Target::Place { .. })
                    && self
                        .selected_roots
                        .rows()
                        .iter()
                        .any(|root| root.expected().is_none()))
        {
            return Err(Refusal::Malformed);
        }
        if (self.operation.kind == OperationKind::Purge
            || self.operation.options.delete_indexes == IndexDeletion::Purge)
            && !self.operation.acknowledgements.index_reset
        {
            return Err(Refusal::Malformed);
        }
        if matches!(self.target, Target::Remove { .. })
            && self.selected_roots.program_replacement.is_some()
        {
            return Err(Refusal::Malformed);
        }
        Ok(())
    }
    /// A transition cannot change owner, prior snapshots, admitted operation or
    /// an already-bound root. New creation/staging identities bind only before
    /// Prepare releases the native lock to the wrapper.
    pub fn validate_successor(&self, previous: &Self) -> Result<(), Refusal> {
        self.validate()?;
        previous.validate()?;
        let stage_ok = self.stage == previous.stage && self.stage != Stage::Settled
            || matches!(
                (previous.stage, self.stage),
                (Stage::Admitted, Stage::Prepared)
                    | (Stage::Prepared, Stage::PairPublished)
                    | (Stage::Prepared, Stage::RemovalApplied)
                    | (Stage::PairPublished, Stage::Settled)
                    | (Stage::RemovalApplied, Stage::Settled)
            );
        if previous.sequence.checked_add(1) != Some(self.sequence)
            || !stage_ok
            || self.operation != previous.operation
            || self.operation_sha256 != previous.operation_sha256
            || self.admitted_unix_ms != previous.admitted_unix_ms
            || self.authority_root != previous.authority_root
            || self.target != previous.target
            || self.prior_roots != previous.prior_roots
            || !self.selected_roots.follows(&previous.selected_roots)
            || previous.stage != Stage::Admitted && self.selected_roots != previous.selected_roots
        {
            return Err(Refusal::Malformed);
        }
        Ok(())
    }
    /// Project the kept installation from its settled owner. The caller must
    /// still prove removal completion and the live custody of all four roots.
    pub fn kept_installation(&self) -> Option<super::RetainedInstallation> {
        let Target::Remove { installation } = &self.target else {
            return None;
        };
        if self.stage != Stage::Settled
            || self.operation.kind != OperationKind::Uninstall
            || self.operation.options.delete_indexes != IndexDeletion::Keep
        {
            return None;
        }
        Some(super::RetainedInstallation {
            schema: super::RETAINED_SCHEMA.into(),
            operation_sha256: self.operation_sha256,
            operation: self.operation.clone(),
            installation: (**installation).clone(),
            roots: RetainedRoots {
                data: self.selected_roots.data.initial.clone(),
                state: self.selected_roots.state.initial.clone(),
                cache: self.selected_roots.cache.initial.clone(),
                logs: self.selected_roots.logs.initial.clone(),
            },
        })
    }

    /// Human-readable scope of the admitted request. These are the retained
    /// choices, even if a retry presents different folders or options.
    pub fn saved_scope(&self) -> String {
        use crate::install_record::IndexDeletion;
        let folders = &self.operation.locations;
        let choice = match self.operation.options.delete_indexes {
            IndexDeletion::Keep => "Keep my indexes and settings",
            IndexDeletion::Purge => "Remove everything",
            IndexDeletion::Ask => "Confirm before deleting",
        };
        format!(
            "Saved deletion choice: {choice}. Saved folders: program {}, data {}, state {}, cache {}, logs {}.",
            folders.program, folders.data, folders.state, folders.cache, folders.logs
        )
    }

    /// Identifies legacy portable Setup metadata without authorizing any effects.
    pub fn is_portable_registration(&self) -> bool {
        use crate::install_record::Installer;

        match &self.target {
            Target::Place { publication } => {
                publication.candidate.record.installed_by.installer == Installer::Portable
                    || publication.prior.as_ref().is_some_and(|prior| {
                        prior.record.installed_by.installer == Installer::Portable
                    })
            }
            Target::Remove { installation } => {
                self.stage != Stage::Settled
                    && installation.record.installed_by.installer == Installer::Portable
            }
        }
    }

    /// What is unfinished, and the next step that is true for the installer or
    /// command that started it. The record cannot show whether that one still
    /// runs, so the step starts with waiting. Shared by the service and its client.
    pub fn unfinished_guidance(&self) -> String {
        use crate::install_record::IndexDeletion;
        if self.is_portable_registration() || self.operation.requested_by == "airkctl-portable" {
            return "This portable registration is retired. Open the current managed AIRK installer for instructions on preserving the old registration.".into();
        }
        let (what, next) = match (self.operation.kind, self.operation.requested_by.as_str()) {
            (OperationKind::Uninstall | OperationKind::Purge, "airkctl") => (
                "uninstall",
                if self.operation.options.delete_indexes == IndexDeletion::Purge {
                    "If the uninstaller is still running, wait for it to finish. Otherwise run airk service uninstall --yes --purge-indexes to continue the saved removal. If the installed airk is gone, use the airk in the portable AIRK archive for your platform."
                } else {
                    "If the uninstaller is still running, wait for it to finish. Otherwise run airk service uninstall --yes to continue the saved removal. If the installed airk is gone, use the airk in the portable AIRK archive for your platform."
                },
            ),
            (OperationKind::Uninstall | OperationKind::Purge, "inno") => (
                "uninstall",
                "If the uninstaller is still running, wait for it to finish. Otherwise open Windows Setup for the verified recovery command.",
            ),
            (OperationKind::Uninstall | OperationKind::Purge, _) => (
                "uninstall",
                "If the uninstaller is still running, wait for it to finish. Otherwise run the AIRK uninstaller again to continue the saved removal.",
            ),
            (kind, requester) => (
                match kind {
                    OperationKind::Repair => "repair",
                    OperationKind::Upgrade => "upgrade",
                    _ => "installation",
                },
                match (kind, requester) {
                    (OperationKind::Repair | OperationKind::Upgrade, "install-sh" | "dmg") => {
                        "If the installer is still running, wait for it to finish. Otherwise run the same installer again and follow the command it prints."
                    }
                    (_, "install-sh" | "dmg") => {
                        "If the installer is still running, wait for it to finish. Otherwise run the same installer again and follow the recovery message."
                    }
                    (_, "inno") => {
                        "If the installer is still running, wait for it to finish. Otherwise run the Windows installer you started with and use the saved AIRK folders."
                    }
                    _ => {
                        "If the installer is still running, wait for it to finish. Otherwise run the same installer again."
                    }
                },
            ),
        };
        let guidance = format!("An AIRK {what} is not finished. {next}");
        if what == "uninstall" || self.operation.requested_by == "inno" {
            return format!("{guidance} {}", self.saved_scope());
        }
        guidance
    }

    /// Why an ordinary start is refused. A published candidate that setup may start
    /// is decided by [`Self::candidate_start_allowed`].
    pub fn start_refusal(&self) -> Option<String> {
        let refused = match self.stage {
            Stage::Settled => false,
            Stage::PairPublished => !self.operation.options.start,
            Stage::Admitted | Stage::Prepared | Stage::RemovalApplied => true,
        };
        refused.then(|| {
            format!(
                "installation_in_progress: setup {} owns placement. {}",
                self.operation.operation_id,
                self.unfinished_guidance()
            )
        })
    }

    /// Expiry never releases the logical placement fence. Only the bound
    /// candidate may be considered for startup, after full pair publication;
    /// adapters must still prove actual images, root continuity and admission.
    pub fn candidate_start_allowed(
        &self,
        install_id: Incarnation,
        main_sha256: Sha256Digest,
    ) -> bool {
        self.validate().is_ok()
            && self.stage == Stage::PairPublished
            && self.operation.options.start
            && matches!(&self.target, Target::Place { publication } if publication.candidate.record.install_id == install_id && publication.candidate.record.executables.airk.sha256 == main_sha256)
    }
    pub fn validate_live_roots(
        &self,
        authority: &RootIdentity,
        selected: &RootSnapshot,
        prior: Option<&RootSnapshot>,
        displaced_program: Option<&RootObservation>,
    ) -> Result<(), Refusal> {
        self.validate()?;
        self.check_live_roots(authority, selected, prior, displaced_program)
    }

    /// Same root binding checks, scoped to verified settled predecessor custody.
    pub fn validate_inno_predecessor_roots(
        &self,
        authority: &RootIdentity,
        selected: &RootSnapshot,
        prior: Option<&RootSnapshot>,
    ) -> Result<(), Refusal> {
        self.validate_inno_predecessor()?;
        self.check_live_roots(authority, selected, prior, None)
    }

    fn check_live_roots(
        &self,
        authority: &RootIdentity,
        selected: &RootSnapshot,
        prior: Option<&RootSnapshot>,
        displaced_program: Option<&RootObservation>,
    ) -> Result<(), Refusal> {
        if !self.authority_root.matches_live(authority) {
            return Err(Refusal::Malformed);
        }
        for (index, (binding, observed)) in self
            .selected_roots
            .rows()
            .iter()
            .zip(selected.rows())
            .enumerate()
        {
            let expected =
                if index == 0 && matches!(self.stage, Stage::PairPublished | Stage::Settled) {
                    self.selected_roots
                        .program_replacement
                        .as_ref()
                        .map(|r| &r.staged.identity)
                        .or_else(|| binding.expected())
                } else {
                    binding.expected()
                };
            let original = present(&binding.initial);
            let allowed_prepared_program = index == 0
                && self.stage == Stage::Prepared
                && self
                    .selected_roots
                    .program_replacement
                    .as_ref()
                    .is_some_and(|r| {
                        present(observed).is_some_and(|live| r.staged.identity.matches_live(live))
                    });
            let allowed_initial_absence =
                self.stage == Stage::Admitted && original.is_none() && present(observed).is_none();
            let removed_root = matches!(self.target, Target::Remove { .. })
                && (self.stage == Stage::Settled
                    || (index == 0 && self.stage == Stage::RemovalApplied))
                && present(observed).is_none();
            let replaceable_root = index >= 3
                && self.stage == Stage::Settled
                && matches!(self.target, Target::Place { .. });
            let same_root = match (expected, present(observed)) {
                (Some(expected), Some(live)) => expected.matches_live(live),
                (None, None) => true,
                _ => false,
            };
            if !same_root
                && !allowed_prepared_program
                && !allowed_initial_absence
                && !removed_root
                && !replaceable_root
            {
                return Err(Refusal::Malformed);
            }
        }
        match &self.selected_roots.program_replacement {
            Some(replacement)
                if present(&selected.program)
                    .is_some_and(|live| replacement.staged.identity.matches_live(live)) =>
            {
                if !displaced_program
                    .and_then(present)
                    .is_some_and(|live| replacement.original.matches_live(live))
                {
                    return Err(Refusal::Malformed);
                }
            }
            _ if displaced_program.is_some() => return Err(Refusal::Malformed),
            _ => {}
        }
        match (&self.target, &self.prior_roots, prior) {
            (Target::Place { publication }, Some(expected), Some(observed)) => {
                let image = publication.prior.as_ref().ok_or(Refusal::Malformed)?;
                for (((old_path, new_path), old), (live, selected)) in
                    locations(&image.record.locations)
                        .iter()
                        .zip(locations(&self.operation.locations))
                        .zip(expected.rows())
                        .zip(observed.rows().iter().zip(selected.rows()))
                {
                    if (*old_path == new_path && !selected.matches_live(live))
                        || (*old_path != new_path && !old.matches_live(live))
                    {
                        return Err(Refusal::Malformed);
                    }
                }
            }
            (_, None, None) => {}
            _ => return Err(Refusal::Malformed),
        }
        Ok(())
    }
    /// A terminal tag alone never frees the fence. Native consumers also prove
    /// the full current pair/removal and rooted filesystem state before clearing.
    pub fn validate_settlement(&self, receipt: &SetupReceipt) -> Result<(), Refusal> {
        self.validate()?;
        self.check_completion(receipt, false)
    }

    /// A completion receipt can reach disk before its owner advances to
    /// Settled. Prior releases also left a published placement unsettled
    /// when the only failure was login registration.
    pub fn validate_completion(&self, receipt: &SetupReceipt) -> Result<(), Refusal> {
        self.validate()?;
        self.check_completion(receipt, true)
    }

    /// Recover a published install after startup or finalization failed.
    /// This proves the publication phases, and cannot authorize startup.
    pub fn validate_failed_publication(&self, receipt: &SetupReceipt) -> Result<(), Refusal> {
        if self.stage != Stage::PairPublished || receipt.failure.is_none() {
            return Err(Refusal::Malformed);
        }
        SetupReceipt::decode(&canonical(receipt))?;
        let mut published = receipt.clone();
        published.failure = None;
        self.validate_completion(&published)
    }

    /// An open receipt can still bind an already published pair. The native
    /// owner must verify the actual pair before a later operation can use it.
    pub fn validate_interrupted_publication(&self, receipt: &SetupReceipt) -> Result<(), Refusal> {
        self.validate()?;
        SetupReceipt::decode(&canonical(receipt))?;
        if self.stage != Stage::PairPublished
            || receipt.closed
            || receipt.operation_id != self.operation.operation_id
            || receipt.operation_sha256 != self.operation_sha256
            || receipt.kind != self.operation.kind
            || receipt.expires_unix_ms != self.operation.expires_unix_ms
        {
            return Err(Refusal::Malformed);
        }
        let mut steps = receipt.steps.iter();
        if !steps.any(|step| step.phase == SetupPhase::RecordWritten && step.outcome == "written")
            || !steps
                .any(|step| step.phase == SetupPhase::PointerWritten && step.outcome == "written")
        {
            return Err(Refusal::Malformed);
        }
        Ok(())
    }

    pub fn validate_inno_predecessor_settlement(
        &self,
        receipt: &SetupReceipt,
    ) -> Result<(), Refusal> {
        self.validate_inno_predecessor()?;
        self.check_completion(receipt, false)
    }

    fn check_completion(
        &self,
        receipt: &SetupReceipt,
        allow_published: bool,
    ) -> Result<(), Refusal> {
        SetupReceipt::decode(&canonical(receipt))?;
        let login_only = matches!(self.target, Target::Place { .. })
            && receipt
                .failure
                .as_ref()
                .is_some_and(|failure| failure.code == "login_startup_failed");
        let stage_completed = self.stage == Stage::Settled
            || allow_published
                && matches!(self.stage, Stage::PairPublished | Stage::RemovalApplied);
        if !stage_completed
            || receipt.operation_id != self.operation.operation_id
            || receipt.operation_sha256 != self.operation_sha256
            || receipt.kind != self.operation.kind
            || receipt.expires_unix_ms != self.operation.expires_unix_ms
            || !receipt.closed
            || receipt.failure.is_some() && !login_only
        {
            return Err(Refusal::Malformed);
        }
        let complete = receipt
            .steps
            .iter()
            .position(|step| step.phase == SetupPhase::Complete && step.outcome == "closed")
            .ok_or(Refusal::Malformed)?;
        let phases = match self.target {
            Target::Place { .. } => (
                SetupPhase::RecordWritten,
                "written",
                SetupPhase::PointerWritten,
                "written",
            ),
            Target::Remove { .. } => (
                SetupPhase::PointerRemoved,
                "removed",
                SetupPhase::RecordRemoved,
                "removed",
            ),
        };
        let first = receipt
            .steps
            .iter()
            .position(|step| {
                step.phase == phases.0
                    && (step.outcome == phases.1
                        || phases.1 == "removed" && step.outcome == "absent")
            })
            .ok_or(Refusal::Malformed)?;
        let second = receipt
            .steps
            .iter()
            .position(|step| {
                step.phase == phases.2
                    && (step.outcome == phases.3
                        || phases.3 == "removed" && step.outcome == "absent")
            })
            .ok_or(Refusal::Malformed)?;
        if first >= second || second >= complete || complete + 1 != receipt.steps.len() {
            return Err(Refusal::Malformed);
        }
        if login_only {
            let after_publication = &receipt.steps[second + 1..complete];
            let login = after_publication
                .iter()
                .position(|step| step.phase == SetupPhase::LoginFailed)
                .ok_or(Refusal::Malformed)?;
            if !receipt.steps[..first]
                .iter()
                .any(|step| step.phase == SetupPhase::Placed && step.outcome == "verified")
                || !matches!(
                    after_publication[login].outcome.as_str(),
                    "login_failed" | "login_consent_required"
                )
                || receipt.steps.iter().enumerate().any(|(index, step)| {
                    index != second + 1 + login
                        && (step.outcome == "failed"
                            || matches!(
                                step.phase,
                                SetupPhase::LoginFailed | SetupPhase::LoginRegistered
                            ))
                })
            {
                return Err(Refusal::Malformed);
            }
            if self.operation.options.start && !receipt.stays_stopped() {
                let started = after_publication[login + 1..]
                    .iter()
                    .position(|step| step.phase == SetupPhase::Started && step.outcome == "started")
                    .ok_or(Refusal::Malformed)?;
                if !after_publication[login + started + 2..]
                    .iter()
                    .any(|step| step.phase == SetupPhase::Healthy && step.outcome == "healthy")
                {
                    return Err(Refusal::Malformed);
                }
            }
        }
        let purged = receipt
            .steps
            .iter()
            .position(|step| step.phase == SetupPhase::DataPurged && step.outcome == "purged");
        let expects_purge = self.operation.kind == OperationKind::Purge
            || self.operation.options.delete_indexes == IndexDeletion::Purge;
        let purge_order_wrong = purged.is_some_and(|position| {
            position >= complete
                || match self.target {
                    Target::Place { .. } => position >= first,
                    Target::Remove { .. } => position <= second,
                }
        });
        if expects_purge != purged.is_some() || purge_order_wrong {
            return Err(Refusal::Malformed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
