// SPDX-License-Identifier: Apache-2.0
//! Reviewed changes: `--preview`, then `--apply <request_id>`.
//!
//! A `request_id` holds everything the apply needs, so the CLI stores
//! nothing: the request key and caller of the preview, the catalog revision it
//! was reviewed at, a digest of the change as it was typed, and digests of
//! the native request and of the service's review. The apply
//!
//! 1. refuses an ID that was made for another command or other arguments;
//! 2. returns the saved receipt when this exact request was already applied,
//!    sends it once more when it was accepted and is not finished, and refuses
//!    a receipt of any other request (`request_mismatch`);
//! 3. asks for the same review again under the same key and refuses when
//!    anything in it differs (`review_changed`);
//! 4. sends the change with the native digest of that review, which the
//!    service checks once more before it writes.
//!
//! A key belongs to one folder library and one request epoch of its service.
//! The service drops old receipts only when it starts a new epoch, so a key of
//! the present epoch without a receipt was not applied, and an older one may
//! have been.
use super::{
    super::printed::{Shell, command, line, option, unrepeatable, visible_json},
    Answer, Catalog, Native, Outcome, Pages, generated, internal, refusal, refused, shown_path,
    sizes::{Reviewed as Sized, bytes_text, files_text, left_out_rows, size_text},
    uncertain, value,
};
use crate::contract::{
    ExitClass,
    literal::{printable, quoted},
    reply::{CliError, CliFailure},
};
use airk_core::{
    catalog_fences::FenceObservation,
    catalog_management::{
        CatalogItem, CatalogKind, CatalogOperation, CatalogPreview, CatalogRequest,
        CatalogRevisionChanged, CatalogSource, ConfirmationTarget, RetainedIndex,
    },
    catalog_setup::{
        IndexSetupDraft, IndexSetupRequest, SetupExclusion, SetupStage, SetupStorageAction,
        UntrackedSetupFolder,
    },
    catalog_source_draft::{FolderTracking, SourceMutationDraftSelection, SourceMutationSelection},
    generated_files::GeneratedFilesStatus,
    group_rules::GroupRuleDraft,
    identity::{Incarnation, Sha256Digest, framed_digest},
    index_catalog::{CatalogRevision, IndexId, PathScope, ScopeAtom, SourceRootId},
    index_omissions::{LikelyFormat, LikelyOmissions},
    location_selection::Location,
    location_tree::TreeRoot,
    service::{CatalogOutcomeObservation, ControlMethod, ControlResponse, RequestKey},
    size_exclusions::{SizeCheck, SizeLimit},
    source_policy::{LeftOutFolder, PolicyChange, SourcePolicy},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::Path,
    str::FromStr,
    time::{Duration, Instant},
};

/// The review options of a changing command.
#[derive(Clone, Debug, Default, clap::Args)]
pub(in crate::cli) struct ReviewOptions {
    /// Print the proposal and its request ID. Changes nothing.
    #[arg(long, conflicts_with_all = ["apply", "confirm"])]
    pub preview: bool,
    /// Apply the proposal with this request ID, if it is still the same.
    #[arg(long, value_name = "REQUEST-ID")]
    pub apply: Option<String>,
    /// The current name, when the proposal asks for it.
    #[arg(long, value_name = "NAME", requires = "apply")]
    pub confirm: Option<String>,
}

/// What a command does with its proposal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::cli) enum Step {
    Preview,
    Apply {
        id: Box<RequestId>,
        confirm: Option<String>,
    },
    /// Show the proposal and ask at the terminal.
    Ask,
}

impl ReviewOptions {
    pub fn given(&self) -> bool {
        self.preview || self.apply.is_some()
    }

    /// Decide the step before any service contact. Without a terminal, or
    /// with `--json`, nothing may be asked.
    pub fn step(&self, can_ask: bool) -> Result<Step, CliFailure> {
        if let Some(id) = &self.apply {
            return Ok(Step::Apply {
                id: Box::new(id.parse()?),
                confirm: self.confirm.clone(),
            });
        }
        if self.preview {
            return Ok(Step::Preview);
        }
        if can_ask {
            return Ok(Step::Ask);
        }
        Err(review_required())
    }
}

pub(super) fn review_required() -> CliFailure {
    refused(
        "review_required",
        "This change needs a review. Run the command with --preview, then again with --apply and the request ID.",
    )
}

/// Which saved receipt an ID reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::cli) enum Kind {
    Catalog = 1,
    Setup = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::cli) struct RequestId {
    pub kind: Kind,
    pub key: RequestKey,
    pub caller: Incarnation,
    pub revision: CatalogRevision,
    /// The command and its arguments as typed, without the review options.
    pub change: Incarnation,
    /// The native request, which the service's receipt names as well.
    pub request: Incarnation,
    /// The service's review.
    pub review: Incarnation,
}

/// The first half of a digest: enough to tell two requests of one key apart.
pub(in crate::cli) fn short(digest: &Sha256Digest) -> Incarnation {
    let mut short = [0; 16];
    short.copy_from_slice(&digest.as_bytes()[..16]);
    Incarnation::from_bytes(short)
}

const PREFIX: &str = "req_";
/// Kind, namespace, epoch, nonce, caller, revision, change, request and
/// review.
const REQUEST_ID_BYTES: usize = 1 + 16 + 8 + 16 + 16 + 8 + 16 + 16 + 16;

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{PREFIX}{:02x}{}{:016x}{}{}{:016x}{}{}{}",
            self.kind as u8,
            self.key.namespace,
            self.key.epoch,
            self.key.nonce,
            self.caller,
            self.revision.get(),
            self.change,
            self.request,
            self.review,
        )
    }
}

impl FromStr for RequestId {
    type Err = CliFailure;

    fn from_str(text: &str) -> Result<Self, CliFailure> {
        decode(text).ok_or_else(|| {
            CliFailure::usage(
                "invalid_request_id",
                "This is not a request ID. Copy the request_id that --preview printed.",
            )
        })
    }
}

fn decode(text: &str) -> Option<RequestId> {
    let mut rest = text.strip_prefix(PREFIX)?;
    if rest.len() != 2 * REQUEST_ID_BYTES
        || !rest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return None;
    }
    let mut take = |bytes: usize| {
        let (part, tail) = rest.split_at(2 * bytes);
        rest = tail;
        part
    };
    let number = |part: &str| u64::from_str_radix(part, 16).ok();
    Some(RequestId {
        kind: match take(1) {
            "01" => Kind::Catalog,
            "02" => Kind::Setup,
            _ => return None,
        },
        key: RequestKey {
            namespace: take(16).parse().ok()?,
            epoch: number(take(8))?,
            nonce: take(16).parse().ok()?,
        },
        caller: take(16).parse().ok()?,
        revision: CatalogRevision::try_from(number(take(8))?).ok()?,
        change: take(16).parse().ok()?,
        request: take(16).parse().ok()?,
        review: take(16).parse().ok()?,
    })
}

/// One change as the user typed it. `typed` holds every argument that shapes
/// the change, so an ID never applies to a different command line.
pub(in crate::cli) struct Change {
    pub command: &'static str,
    pub typed: Value,
}

impl Change {
    fn digest(&self) -> Incarnation {
        short(&framed_digest(
            b"airk.cli/change/1",
            &[self.command.as_bytes(), self.typed.to_string().as_bytes()],
        ))
    }

    /// Refuse an ID that another command or other arguments produced.
    fn owns(&self, id: &RequestId, kind: Kind) -> Result<(), CliFailure> {
        if id.kind == kind && id.change == self.digest() {
            return Ok(());
        }
        Err(refused(
            "request_mismatch",
            "This request ID belongs to another change. Use the same command and arguments that were previewed.",
        ))
    }
}

pub(super) fn mint(native: &dyn Native) -> Result<RequestKey, CliFailure> {
    let (namespace, epoch) =
        crate::journal::epoch_with(|| native.ask(ControlMethod::RequestEpoch))?;
    Ok(RequestKey {
        namespace,
        epoch,
        nonce: crate::journal::mint()?,
    })
}

pub(super) fn review_changed() -> CliFailure {
    refused(
        "review_changed",
        "The folder library changed after this preview. Nothing was changed. Preview the change again.",
    )
}

/// How the native review of an operation is obtained.
pub(in crate::cli) enum Edit {
    /// Reviewed as sent, for the caller this client chose.
    Operation(CatalogOperation),
    /// The service completes it from its own observations and names the
    /// authenticated caller.
    Source(IndexId, SourceMutationSelection),
}

struct Reviewed {
    request: CatalogRequest,
    preview: CatalogPreview,
    digest: Sha256Digest,
    tracking: Option<FolderTracking>,
    /// The folders of a change with several that AIRK cannot follow.
    untracked: Vec<Location>,
}

impl Edit {
    /// The service keeps in memory which folder such a review saw.
    fn may_exclude_a_folder(&self) -> bool {
        matches!(
            self,
            Self::Source(
                _,
                SourceMutationSelection::TrimPath { .. }
                    | SourceMutationSelection::ReplaceSizeExclusions { .. }
            )
        )
    }
}

/// The review half of a request ID. If the service keeps in memory what the
/// review saw, the ID belongs to that run of the service. To ask a restarted
/// service for the same review again would show it the folder of today, which is
/// not the one that was agreed to.
fn review_half(review: Incarnation, run: Option<Incarnation>) -> Incarnation {
    run.map_or(review, |run| {
        short(&framed_digest(
            b"airk.cli/review-of-run/1",
            &[review.as_bytes(), run.as_bytes()],
        ))
    })
}

/// The present run of the service.
fn service_run(native: &dyn Native) -> Result<Incarnation, CliFailure> {
    match native.ask(ControlMethod::Health)? {
        ControlResponse::Health { observation } => Ok(observation.instance),
        other => Err(refusal(&other)),
    }
}

/// Why the ID of an apply is not the one of its review now.
fn another_review(expected: &RequestId, now: &RequestId, of_run: bool) -> CliFailure {
    let only_the_review = RequestId {
        review: now.review,
        ..expected.clone()
    } == *now;
    if of_run && only_the_review {
        review_expired()
    } else {
        review_changed()
    }
}

fn review_expired() -> CliFailure {
    refused("change_review_expired", crate::journal::REVIEW_EXPIRED)
}

fn review(
    native: &dyn Native,
    edit: Edit,
    key: &RequestKey,
    caller: Incarnation,
    revision: CatalogRevision,
) -> Result<Reviewed, CliFailure> {
    match edit {
        Edit::Operation(operation) => {
            let request = CatalogRequest {
                caller,
                key: key.clone(),
                expected_catalog_revision: revision,
                operation,
            };
            let response = native.ask(ControlMethod::CatalogPreview {
                request: request.clone(),
            })?;
            match response {
                ControlResponse::CatalogPreview {
                    preview,
                    preview_digest,
                } if preview.operation == request.operation => Ok(Reviewed {
                    request,
                    preview,
                    digest: preview_digest,
                    tracking: None,
                    untracked: Vec::new(),
                }),
                ControlResponse::CatalogPreview { .. } => Err(review_changed()),
                other => Err(refusal(&other)),
            }
        }
        Edit::Source(index_id, change) => {
            let response = native.ask(ControlMethod::CatalogSourceMutationDraft {
                selection: SourceMutationDraftSelection {
                    key: key.clone(),
                    expected_catalog_revision: revision,
                    index_id,
                    change,
                },
            })?;
            let ControlResponse::CatalogSourceMutationDraft {
                draft,
                folder_tracking: tracking,
                untracked_folders: untracked,
            } = response
            else {
                return Err(refusal(&response));
            };
            if draft.validate().is_err()
                || draft.request.key != *key
                || draft.request.expected_catalog_revision != revision
            {
                return Err(review_changed());
            }
            Ok(Reviewed {
                request: draft.request,
                preview: draft.preview,
                digest: draft.preview_digest,
                tracking,
                untracked,
            })
        }
    }
}

/// The name a destructive change must be confirmed with. The rule is the core
/// one that Admin also applies.
fn confirmation(library: &Catalog, operation: &CatalogOperation) -> Option<String> {
    Some(match operation.confirmation_target()? {
        ConfirmationTarget::ProjectName(id) => group_name(library, id),
        ConfirmationTarget::IndexName(id) => library.name_of(id),
        ConfirmationTarget::Id(id) => id,
    })
}

fn group_name(library: &Catalog, id: airk_core::index_catalog::QueryProjectId) -> String {
    library
        .groups()
        .iter()
        .find(|group| group.id == id)
        .map_or_else(|| id.to_string(), |group| group.name.clone())
}

/// Where an interactive command shows its proposal and reads the answer.
pub(in crate::cli) struct Terminal<'a> {
    pub input: &'a mut dyn std::io::Read,
    pub output: &'a mut dyn std::io::Write,
}

impl Terminal<'_> {
    /// One complete line of at most 4 KiB, or nothing. A longer line is read
    /// to its end, so that the shell does not get the rest as a command.
    fn line(&mut self) -> std::io::Result<Option<String>> {
        const LIMIT: usize = 4096;
        let (mut line, mut byte) = (Vec::new(), [0]);
        loop {
            if self.input.read(&mut byte)? == 0 {
                return Ok(None);
            }
            if byte[0] == b'\n' {
                break;
            }
            if line.len() <= LIMIT {
                line.push(byte[0]);
            }
        }
        if line.len() > LIMIT {
            return Ok(None);
        }
        // Only the line ending: a name may begin or end with a space.
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        Ok(String::from_utf8(line).ok())
    }

    /// Say what the command does while the reader waits.
    fn says(&mut self, text: &str) -> Result<(), CliFailure> {
        write!(self.output, "{}", printable(text))
            .and_then(|()| self.output.flush())
            .map_err(|error| internal(&format!("terminal: {error}")))
    }

    /// Show `proposal` and ask. A destructive change asks for the name.
    pub fn agrees(&mut self, proposal: &str, name: Option<&str>) -> Result<(), CliFailure> {
        let question = match name {
            Some(name) => {
                let shown = quoted(name);
                let escapes = if shown == format!("\"{name}\"") {
                    ""
                } else {
                    ", with the character itself for each escape,"
                };
                format!("Type {shown}{escapes} to apply this change: ")
            }
            None => "Apply this change? [y/N] ".into(),
        };
        let answer = write!(self.output, "{}{question}", printable(proposal))
            .and_then(|()| self.output.flush())
            .and_then(|()| self.line())
            .map_err(|error| internal(&format!("terminal: {error}")))?
            .ok_or_else(|| {
                refused(
                    "review_declined",
                    "The answer was not one complete line of at most 4096 bytes. Nothing was changed.",
                )
            })?;
        let agreed = match name {
            Some(name) => answer == name,
            None => matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"),
        };
        agreed
            .then_some(())
            .ok_or_else(|| refused("review_declined", "Nothing was changed."))
    }
}

/// Preview or apply one catalog change. `edit` builds it from the current
/// library, so an apply reviews the state as it is now. It gets the request
/// nonce, from which a new group takes its ID.
pub(in crate::cli) fn catalog(
    native: &dyn Native,
    change: &Change,
    step: Step,
    terminal: &mut Terminal,
    edit: impl FnOnce(&Catalog, Incarnation) -> Result<Edit, CliFailure>,
) -> Outcome {
    if let Step::Apply { id, .. } = &step {
        change.owns(id, Kind::Catalog)?;
        if let Some(outcome) = settled(native, id) {
            return outcome;
        }
    }
    let library = Catalog::read(native)?;
    let (key, caller) = match &step {
        Step::Apply { id, .. } if library.revision != id.revision => return Err(review_changed()),
        Step::Apply { id, .. } => (id.key.clone(), id.caller),
        Step::Preview | Step::Ask => (mint(native)?, crate::journal::mint()?),
    };
    let edit = edit(&library, key.nonce)?;
    let follows = edit.may_exclude_a_folder();
    // Before the preview and after the review of an apply, so that a restart
    // between the two calls never fits.
    let before = match step {
        Step::Preview if follows => Some(service_run(native)?),
        _ => None,
    };
    let reviewed = review(native, edit, &key, caller, library.revision)?;
    let run = match step {
        Step::Apply { .. } if follows => Some(service_run(native)?),
        _ => before,
    };
    let name = confirmation(&library, &reviewed.request.operation);
    let id = RequestId {
        kind: Kind::Catalog,
        key,
        caller: reviewed.request.caller,
        revision: library.revision,
        change: change.digest(),
        request: short(&reviewed.preview.request_digest),
        review: review_half(short(&reviewed.digest), run),
    };
    let mut described = |step: &Step| -> Result<(Option<Measured>, String), CliFailure> {
        let before = excluded_before(native, &reviewed.request.operation);
        let size =
            measured_exclusions(native, &reviewed, &library, before.as_ref(), step, terminal)?;
        let text = proposal(native, &reviewed, &library, before.as_ref(), size.as_ref())?;
        Ok((size, text))
    };
    match step {
        Step::Preview => {
            let (size, text) = described(&step)?;
            let mut document = json!({
                "request_id": id.to_string(),
                "preview": value(&reviewed.preview)?,
                "preview_digest": reviewed.digest,
                "confirm": name,
            });
            if let Some(tracking) = &reviewed.tracking {
                document["folder_tracking"] = value(tracking)?;
            }
            if !reviewed.untracked.is_empty() {
                document["untracked_folders"] = value(&reviewed.untracked)?;
            }
            if let Some(size) = &size {
                size.add_to(&mut document)?;
            }
            return Answer::new(document, text + &next(&id, name.as_deref(), Shell::host()));
        }
        Step::Apply { id: expected, .. } if *expected != id => {
            return Err(another_review(&expected, &id, run.is_some()));
        }
        Step::Apply { confirm, .. } => match &name {
            Some(name) if confirm.as_ref() != Some(name) => {
                return Err(refused(
                    "confirmation_mismatch",
                    &unconfirmed(name, Shell::host()),
                ));
            }
            _ => {}
        },
        Step::Ask => {
            let (_, text) = described(&step)?;
            terminal.agrees(&text, name.as_deref())?;
        }
    }
    let method = ControlMethod::CatalogApply {
        request: reviewed.request,
        preview_digest: reviewed.digest,
    };
    apply(native, &method, &id, APPLY_REPLAY_BUDGET)
}

/// The exclusions that a reviewed change of them starts from. None for every
/// other change, for the first exclusion of an index, and if the service does
/// not say it.
fn excluded_before(native: &dyn Native, operation: &CatalogOperation) -> Option<SourcePolicy> {
    let CatalogOperation::ChangeIndexPolicy { id, .. } = operation else {
        return None;
    };
    match native.ask(ControlMethod::CatalogPolicyStatus { index_id: *id }) {
        Ok(ControlResponse::CatalogPolicyStatus { snapshot, .. }) => {
            snapshot.map(|snapshot| snapshot.policy)
        }
        _ => None,
    }
}

/// What a look at the folder found for a review.
struct Measured {
    size: SizeCheck,
    generated: Option<GeneratedFilesStatus>,
}

impl Measured {
    /// The review itself stands without an answer, also when the call failed.
    const UNAVAILABLE: Self = Self {
        size: SizeCheck::Unavailable {},
        generated: None,
    };

    fn add_to(&self, document: &mut Value) -> Result<(), CliFailure> {
        document["size_check"] = value(&self.size)?;
        if let Some(generated) = &self.generated {
            document["generated_files"] = value(generated)?;
        }
        Ok(())
    }
}

/// Whether an index is within the limits with the change under review. That is
/// worth the wait if AIRK left folders out of it, if its last scan stopped
/// because of the size, or if the change can bring files back. Admin measures in
/// the same cases.
fn measured_exclusions(
    native: &dyn Native,
    reviewed: &Reviewed,
    library: &Catalog,
    before: Option<&SourcePolicy>,
    step: &Step,
    terminal: &mut Terminal,
) -> Result<Option<Measured>, CliFailure> {
    let CatalogOperation::ChangeIndexPolicy { id, change, .. } = &reviewed.request.operation else {
        return Ok(None);
    };
    let automatic =
        before.is_some_and(|policy| policy.denies.iter().any(|rule| rule.size.is_some()));
    if !automatic
        && !matches!(change, PolicyChange::ChooseGeneratedFiles { .. })
        && !library
            .by_id(*id)
            .is_some_and(|index| super::index::is_over_a_size_limit(native, &library.entry(index)))
    {
        return Ok(None);
    }
    if matches!(step, Step::Ask) {
        terminal.says(MEASURING)?;
    }
    let response = native.ask(ControlMethod::CatalogPolicyMeasure {
        request: reviewed.request.clone(),
        preview_digest: reviewed.digest,
    });
    Ok(Some(match response {
        Ok(ControlResponse::CatalogPolicyMeasured {
            size_check,
            generated_files,
            ..
        }) => Measured {
            size: size_check,
            generated: generated_files,
        },
        _ => Measured::UNAVAILABLE,
    }))
}

const MEASURING: &str = "Measuring the folder. This can take up to 30 seconds.\n";
const APPLY_REPLAY_BUDGET: Duration = Duration::from_secs(15);
const RESPONSE_UNKNOWN: &str = "registry_response_unknown_retry_with_key";

/// Send an accepted or reviewed change. The service finishes a change that it
/// accepted only when it gets the identical request again, for example an
/// exclusion that waits for a worker to stop. So the CLI repeats it for
/// `budget`, which changes nothing a second time.
fn apply(native: &dyn Native, method: &ControlMethod, id: &RequestId, budget: Duration) -> Outcome {
    let response = replay_unknown_apply(
        |until| native.ask_until(method.clone(), until),
        Instant::now() + budget,
        Instant::now,
        std::thread::sleep,
    )
    .map_err(|failure| lost(failure, id))?;
    match &response {
        ControlResponse::CatalogApplied {
            receipt,
            fenced_receipt,
        } => {
            let mut document = json!({"request_id": id.to_string(), "receipt": value(receipt)?});
            if let Some(fenced) = fenced_receipt {
                document["fenced_receipt"] = value(fenced)?;
            }
            Answer::new(document, "Applied.")
        }
        ControlResponse::CatalogIndexSetupApplied { receipt } => Answer::new(
            json!({"request_id": id.to_string(), "receipt": value(receipt)?}),
            match &receipt.request.moves {
                None => format!(
                    "Added {} ({}). Indexing starts in the background.\nCheck it with: airk index status --in {}",
                    receipt.request.name, receipt.index_id, receipt.index_id
                ),
                Some(_) => format!(
                    "The index of {} ({}) moves to {}. AIRK builds it there in the background. The old index stays until the new one is ready.\nCheck it with: airk index status --in {}",
                    receipt.request.name,
                    receipt.index_id,
                    shown_path(&receipt.request.registration.data_root),
                    receipt.index_id
                ),
            },
        ),
        ControlResponse::CatalogOutcomeUnknown {
            observation: Some(accepted),
            ..
        } if unfinished(accepted) => Err(pending(id)),
        other => Err(lost(refusal(other), id)),
    }
}

/// Whether the service holds this change as accepted and not finished.
fn unfinished(accepted: &CatalogOutcomeObservation) -> bool {
    match accepted {
        CatalogOutcomeObservation::AuthorityFence { fence } => {
            matches!(**fence, FenceObservation::Pending(_))
        }
        CatalogOutcomeObservation::IndexSetup { receipt } => receipt.stage != SetupStage::Ready,
    }
}

fn pending(id: &RequestId) -> CliFailure {
    let mut failure = CliFailure::new(
        ExitClass::OutcomeUnknown,
        CliError::new(
            "change_pending",
            true,
            "The service accepted this change and has not finished it. To finish it, run the same command with --apply and the request ID.",
        ),
    )
    .with_hint(&format!("airk doctor --request {id}"));
    failure.error.request_id = Some(id.to_string());
    failure
}

/// Replays the identical keyed apply while only its outcome is unknown. The
/// first send is unbounded. A replay starts only while the clock reads before
/// `deadline`, checked again after each pause, and its own wait ends at
/// `deadline`. A replay that ends in error once the deadline has passed leaves
/// the outcome unknown, so the last unknown answer is returned.
fn replay_unknown_apply<E>(
    mut send: impl FnMut(Option<Instant>) -> Result<ControlResponse, E>,
    deadline: Instant,
    mut clock: impl FnMut() -> Instant,
    mut pause: impl FnMut(Duration),
) -> Result<ControlResponse, E> {
    const PAUSE: Duration = Duration::from_millis(200);
    let unknown = |response: &ControlResponse| match response {
        ControlResponse::Failure { code } => code == RESPONSE_UNKNOWN,
        ControlResponse::CatalogOutcomeUnknown { .. } => true,
        _ => false,
    };
    let mut response = send(None)?;
    while unknown(&response) && clock() + PAUSE < deadline {
        pause(PAUSE);
        if clock() >= deadline {
            break;
        }
        match send(Some(deadline)) {
            Ok(next) => response = next,
            Err(_) if clock() >= deadline => break,
            Err(error) => return Err(error),
        }
    }
    Ok(response)
}

/// Name the request in a failure whose change may have been applied.
fn lost(mut failure: CliFailure, id: &RequestId) -> CliFailure {
    if failure.error.code == RESPONSE_UNKNOWN {
        failure.class = ExitClass::OutcomeUnknown;
        failure.error.message =
            "The service did not confirm whether the change was applied.".into();
    }
    let mut failure = uncertain(failure, &format!("airk doctor --request {id}"));
    if failure.class == ExitClass::OutcomeUnknown {
        failure.error.request_id = Some(id.to_string());
    }
    failure
}

/// The outcome of a request that the service accepted before: the first answer
/// when it was applied, and otherwise that of finishing it now. Nothing when it
/// was not accepted.
fn settled(native: &dyn Native, id: &RequestId) -> Option<Outcome> {
    let saved = match receipt(native, id) {
        Ok(saved) => saved,
        Err(failure) => return Some(Err(failure)),
    };
    if let Some(method) = &saved.unfinished {
        return Some(apply(native, method, id, APPLY_REPLAY_BUDGET));
    }
    (saved.state() == State::Applied).then(|| {
        let mut document = saved.document;
        document["request_id"] = json!(id.to_string());
        Answer::new(document, "Already applied.")
    })
}

/// What became of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::cli) enum State {
    Applied,
    Running,
    NotApplied,
}

/// What the service saved for a request: `receipt`, null when it was not
/// applied, the `fenced_receipt` of a change that closed running reads, and
/// the `fence` of a change that is not finished. The receipt of a new folder
/// names its own `stage`.
pub(in crate::cli) struct Saved {
    pub document: Value,
    /// The accepted request that finishes the change when it is sent again.
    unfinished: Option<ControlMethod>,
}

impl Saved {
    pub fn state(&self) -> State {
        if self.unfinished.is_some() {
            State::Running
        } else if self.document["receipt"].is_null() {
            State::NotApplied
        } else {
            State::Applied
        }
    }
}

/// The codes with which the service answers a lookup that finds no receipt
/// for a key of an earlier epoch.
const NO_READABLE_RECEIPT: [&str; 2] = [
    "catalog_receipt_outcome_unknown",
    "invalid_registry_request",
];

/// Read what the service saved for `id`. A receipt of any other request, an ID
/// of another folder library and an expired ID without a receipt are refused.
pub(in crate::cli) fn receipt(native: &dyn Native, id: &RequestId) -> Result<Saved, CliFailure> {
    let (namespace, epoch) =
        crate::journal::epoch_with(|| native.ask(ControlMethod::RequestEpoch))?;
    if namespace != id.key.namespace {
        return Err(refused(
            "review_changed",
            "This request ID belongs to another folder library. Nothing was changed. Preview the change again.",
        ));
    }
    let expired = id.key.epoch < epoch;
    let (caller, key) = (id.caller, id.key.clone());
    let response = native.ask(match id.kind {
        Kind::Catalog => ControlMethod::CatalogReceipt { caller, key },
        Kind::Setup => ControlMethod::CatalogIndexSetupReceipt { caller, key },
    })?;
    let owned = |digest: &Sha256Digest| {
        if short(digest) == id.request {
            return Ok(());
        }
        Err(refused(
            "request_mismatch",
            "The service saved another request under this ID. Copy the request_id that --preview printed, or preview the change again.",
        ))
    };
    let mut unfinished = None;
    let document = match &response {
        ControlResponse::CatalogReceipt { receipt, fence } => {
            if let Some(receipt) = receipt {
                owned(&receipt.request_digest)?;
            }
            let mut saved = json!({"receipt": value(receipt)?});
            match fence {
                Some(FenceObservation::Applied(fenced)) => {
                    owned(&fenced.metadata.request_digest)?;
                    saved["receipt"] = value(&fenced.metadata)?;
                    saved["fenced_receipt"] = value(fenced)?;
                }
                Some(FenceObservation::Pending(intent)) => {
                    let digest = intent.request.identity();
                    owned(&digest.map_err(|error| internal(&error.to_string()))?)?;
                    saved["fence"] = value(fence)?;
                    unfinished = Some(ControlMethod::CatalogApply {
                        request: intent.request.clone(),
                        preview_digest: intent.preview_digest,
                    });
                }
                None => {}
            }
            saved
        }
        ControlResponse::CatalogReceiptUnprepared { request_digest, .. } => {
            owned(request_digest)?;
            json!({"receipt": null})
        }
        ControlResponse::CatalogIndexSetupReceipt { receipt } => {
            if let Some(receipt) = receipt {
                owned(&receipt.request_digest)?;
                if receipt.stage != SetupStage::Ready {
                    // The service matches a retry by its request. It checked
                    // the reviewed storage when it accepted the first one.
                    let draft = IndexSetupDraft::new(
                        receipt.request.clone(),
                        SetupStorageAction::ResumeReservedStorageClaim,
                        receipt.request_digest,
                    )
                    .map_err(|error| internal(&error.to_string()))?;
                    unfinished = Some(ControlMethod::CatalogIndexSetupApply { draft });
                }
            }
            json!({"receipt": value(receipt)?})
        }
        ControlResponse::Failure { code }
            if expired && NO_READABLE_RECEIPT.contains(&code.as_str()) =>
        {
            json!({"receipt": null})
        }
        other => return Err(refusal(other)),
    };
    let saved = Saved {
        document,
        unfinished,
    };
    if expired && saved.state() == State::NotApplied {
        return Err(refused(
            "request_epoch_expired",
            "This request ID has expired, and AIRK has no saved result for it any more. The change may have been applied before. Look at the folder library, then preview the change again if you still need it.",
        )
        .with_hint("airk folder list"));
    }
    Ok(saved)
}

/// The setup that one command asks the service to review.
pub(in crate::cli) struct SetupChange {
    pub method: ControlMethod,
    /// AIRK chooses the storage: the installation's data folder, or a folder
    /// of the collection's name inside it.
    pub automatic_collection: bool,
    /// The storage that the index of an existing folder leaves.
    pub from: Option<String>,
}

/// Draft free default storage. All attempts are read-only at the original
/// revision. The index of a removed folder is the person's to purge, so that
/// refusal stays.
///
/// The first choice is the installation's data folder with the suggested
/// collection. Where the same folder already has that collection there, the
/// collection gets a number. Where the service calls the storage occupied, the
/// index gets a folder of the collection's name inside the data folder, which
/// is the place that Management chooses: the data folder holds other files,
/// as it does when Management keeps each index in a folder of its own there,
/// or another folder's index has the collection. Later choices stay inside
/// the data folder and carry the number in the folder and in the collection.
fn draft_default_collection(
    native: &dyn Native,
    mut selection: airk_core::catalog_setup::IndexSetupSelection,
) -> Result<ControlResponse, CliFailure> {
    const ATTEMPTS: u8 = 8;
    let suggested = selection.collection.clone();
    let shared = selection.data_root.clone();
    let (mut number, mut own_folder) = (1_u8, false);
    for attempt in 1..=ATTEMPTS {
        if number != 1 {
            let suffix = format!("-{number}");
            // Collection suggestions contain only ASCII.
            let prefix = &suggested[..suggested.len().min(64 - suffix.len())];
            selection.collection = format!("{}{suffix}", prefix.trim_end_matches('-'));
        }
        if own_folder {
            selection.data_root = Path::new(&shared)
                .join(&selection.collection)
                .to_str()
                .ok_or_else(|| internal("default index storage"))?
                .to_owned();
        }
        let result = native.ask(ControlMethod::CatalogIndexSetupDraft {
            selection: selection.clone(),
        })?;
        match &result {
            ControlResponse::Failure { code }
                if code == "index_setup_storage_occupied" && !own_folder =>
            {
                own_folder = true;
            }
            ControlResponse::Failure { code }
                if matches!(
                    code.as_str(),
                    "index_setup_already_registered" | "index_setup_storage_occupied"
                ) =>
            {
                number += 1;
            }
            _ => return Ok(result),
        }
        if attempt == ATTEMPTS {
            let mut failure = refusal(&result);
            failure.error.message = "AIRK could not find free storage for this name. Choose a different --name, or name a storage folder with --storage.".into();
            return Err(failure);
        }
    }
    unreachable!("the last storage attempt always returns a result")
}

/// Preview or apply a new folder, or new storage for an existing one.
pub(in crate::cli) fn setup(
    native: &dyn Native,
    change: &Change,
    step: Step,
    terminal: &mut Terminal,
    select: impl FnOnce(RequestKey, CatalogRevision) -> Result<SetupChange, CliFailure>,
) -> Outcome {
    let applying = matches!(step, Step::Apply { .. });
    let (key, revision, existing) = match &step {
        Step::Apply { id, .. } => {
            change.owns(id, Kind::Setup)?;
            if let Some(outcome) = settled(native, id) {
                return outcome;
            }
            (id.key.clone(), id.revision, Vec::new())
        }
        Step::Preview | Step::Ask => {
            let mut pages = Pages::new(native);
            let rows = pages.all(CatalogKind::Indexes, None)?;
            let revision = pages.revision.ok_or_else(review_changed)?;
            let mut existing: Vec<(String, String)> = rows
                .into_iter()
                .filter_map(|item| match item {
                    CatalogItem::Index(index) if !index.tombstone => {
                        Some((index.name, index.backing.root))
                    }
                    _ => None,
                })
                .collect();
            existing.sort_by(|a, b| a.0.cmp(&b.0));
            (mint(native)?, revision, existing)
        }
    };
    let SetupChange {
        method,
        from,
        automatic_collection,
    } = select(key.clone(), revision)?;
    let from = from.as_deref();
    let follows = matches!(
        &method,
        ControlMethod::CatalogIndexSetupDraft { selection } if !selection.exclusions.is_empty()
    );
    let before = match step {
        Step::Preview if follows => Some(service_run(native)?),
        _ => None,
    };
    let suggested = match &method {
        ControlMethod::CatalogIndexSetupDraft { selection } if automatic_collection => {
            Some(selection.collection.clone())
        }
        _ => None,
    };
    let response = match method {
        ControlMethod::CatalogIndexSetupDraft { selection } if automatic_collection => {
            draft_default_collection(native, selection)?
        }
        method => native.ask(method)?,
    };
    let ControlResponse::CatalogIndexSetupDraft {
        draft,
        request_digest,
        likely_omitted,
        untracked_folders: untracked,
    } = &response
    else {
        let failure = refusal(&response);
        return Err(
            if applying && failure.error.code == CatalogRevisionChanged::CODE {
                review_changed()
            } else {
                failure
            },
        );
    };
    let run = match step {
        Step::Apply { .. } if follows => Some(service_run(native)?),
        _ => before,
    };
    let id = RequestId {
        kind: Kind::Setup,
        key,
        caller: draft.request.caller,
        revision,
        change: change.digest(),
        request: short(request_digest),
        review: review_half(
            short(&framed_digest(
                b"airk.cli/setup-review/1",
                &[value(draft)?.to_string().as_bytes()],
            )),
            run,
        ),
    };
    let mut proposal = || -> Result<(Option<Measured>, String), CliFailure> {
        let size = measured(native, draft, &step, terminal)?;
        let text = setup_proposal(
            draft,
            SetupLocation {
                from,
                suggested: suggested.as_deref(),
            },
            &existing,
            untracked,
            likely_omitted.as_ref(),
            size.as_ref(),
            Shell::host(),
        );
        Ok((size, text))
    };
    match step {
        Step::Preview => {
            let (size, text) = proposal()?;
            let mut document = json!({
                "request_id": id.to_string(),
                "draft": value(draft)?,
                "request_digest": request_digest,
            });
            if let Some(omitted) = likely_omitted {
                document["likely_omitted"] = value(omitted)?;
            }
            if !untracked.is_empty() {
                document["untracked_folders"] = value(untracked)?;
            }
            if let Some(size) = &size {
                size.add_to(&mut document)?;
            }
            return Answer::new(document, text + &next(&id, None, Shell::host()));
        }
        Step::Apply { id: expected, .. } if *expected != id => {
            return Err(another_review(&expected, &id, run.is_some()));
        }
        Step::Apply { .. } => {}
        Step::Ask => {
            let (_, text) = proposal()?;
            terminal.agrees(&text, None)?;
        }
    }
    let method = ControlMethod::CatalogIndexSetupApply {
        draft: draft.clone(),
    };
    apply(native, &method, &id, APPLY_REPLAY_BUDGET)
}

/// Whether the folder under review is within the size limits. An index that
/// moves keeps its folders, so its review has no answer to this.
fn measured(
    native: &dyn Native,
    draft: &IndexSetupDraft,
    step: &Step,
    terminal: &mut Terminal,
) -> Result<Option<Measured>, CliFailure> {
    if draft.request.moves.is_some() {
        return Ok(None);
    }
    if matches!(step, Step::Ask) {
        terminal.says(MEASURING)?;
    }
    let response = native.ask(ControlMethod::CatalogIndexSetupMeasure {
        draft: draft.clone(),
    });
    Ok(Some(match response {
        Ok(ControlResponse::CatalogIndexSetupMeasured {
            size_check,
            generated_files,
            ..
        }) => Measured {
            size: size_check,
            generated: generated_files,
        },
        _ => Measured::UNAVAILABLE,
    }))
}

/// What an apply without the exact name says.
fn unconfirmed(name: &str, shell: Shell) -> String {
    match line(&option("--confirm", name), shell) {
        Ok(words) => format!("To apply this change, add {words}."),
        Err(reason) => format!(
            "To apply this change, run the command without --apply and type the name when it asks. With --apply, {}",
            unrepeatable(reason, &visible_json(&json!({"confirm": name}).to_string()))
        ),
    }
}

/// How to apply a previewed change. The question at the terminal takes a name
/// that no command line can carry.
fn next(id: &RequestId, confirm: Option<&str>, shell: Shell) -> String {
    let id = id.to_string();
    let mut words = option("--apply", &id);
    let mut request = json!({"apply": id});
    if let Some(name) = confirm {
        words.extend(option("--confirm", name));
        request["confirm"] = name.into();
    }
    match line(&words, shell) {
        Ok(words) => {
            format!("Nothing was changed. To apply it, run the same command with:\n  {words}\n")
        }
        Err(reason) => format!(
            "Nothing was changed. To apply it, run the same command without --preview and type the name when it asks.\nWith --apply, {}\n",
            unrepeatable(reason, &visible_json(&request.to_string()))
        ),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PathRootKind {
    Drive,
    Unc,
    Posix,
    Other,
}

fn path_root_kind(path: &str) -> PathRootKind {
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        PathRootKind::Drive
    } else if path.starts_with(r"\\") || path.starts_with("//") {
        PathRootKind::Unc
    } else if path.starts_with('/') {
        PathRootKind::Posix
    } else {
        PathRootKind::Other
    }
}

fn split_path(value: &str, windows: bool) -> Vec<&str> {
    value
        .split(|c| c == '/' || (windows && c == '\\'))
        .filter(|part| !part.is_empty())
        .collect()
}

/// Relative depth of `path` below `root`: `Some(0)` for the same folder,
/// `Some(n > 0)` when `path` is inside `root`, `None` when elsewhere.
/// Compares service-resolved paths without folding case.
fn depth_below(root: &str, path: &str) -> Option<usize> {
    let (a, b) = (shown_path(root), shown_path(path));
    let kind = path_root_kind(&a);
    if kind != path_root_kind(&b) || kind == PathRootKind::Other {
        return None;
    }
    let windows = matches!(kind, PathRootKind::Drive | PathRootKind::Unc);
    let (base, whole) = (split_path(&a, windows), split_path(&b, windows));
    whole.starts_with(&base).then(|| whole.len() - base.len())
}

fn join_names(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

fn setup_overlap_note(root: &str, existing: &[(String, String)]) -> Option<String> {
    let (mut same, mut parents, mut inside) = (Vec::new(), Vec::new(), Vec::new());
    for (name, path) in existing {
        match depth_below(path, root) {
            Some(0) => same.push(name.as_str()),
            Some(_) => parents.push(name.as_str()),
            None => {
                if depth_below(root, path).is_some() {
                    inside.push(name.as_str());
                }
            }
        }
    }
    let mut parts = Vec::new();
    if !same.is_empty() {
        parts.push(format!(
            "This folder is already added as {}.",
            join_names(&same)
        ));
    }
    if !parents.is_empty() {
        let verb = if parents.len() == 1 { "is" } else { "are" };
        parts.push(format!(
            "This folder is inside {}, which {verb} already added.",
            join_names(&parents)
        ));
    }
    if !inside.is_empty() {
        let verb = if inside.len() == 1 { "is" } else { "are" };
        parts.push(format!(
            "This folder contains {}, which {verb} already added.",
            join_names(&inside)
        ));
    }
    (!parts.is_empty()).then(|| format!("{} You can still add it.", parts.join(" ")))
}

fn format_likely_omitted(omitted: &LikelyOmissions) -> String {
    match omitted {
        LikelyOmissions::Unavailable {} => "AIRK could not check this before indexing.".into(),
        LikelyOmissions::Complete {
            files,
            formats,
            truncated,
            skipped_links,
        }
        | LikelyOmissions::Partial {
            files,
            formats,
            truncated,
            skipped_links,
        } => {
            let partial = matches!(omitted, LikelyOmissions::Partial { .. });
            let link_note = if *skipped_links == 0 {
                String::new()
            } else if partial {
                if *skipped_links == 1 {
                    " AIRK does not follow links and will skip at least 1.".into()
                } else {
                    format!(
                        " AIRK does not follow links and will skip at least {skipped_links} of them."
                    )
                }
            } else if *skipped_links == 1 {
                " AIRK does not follow links and will skip 1.".into()
            } else {
                format!(" AIRK does not follow links and will skip {skipped_links} of them.")
            };
            if *files == 0 {
                let base = if partial {
                    "None found by name so far. AIRK did not look through everything, and it checks the contents while it indexes."
                } else {
                    "None found by name. AIRK checks the contents while it indexes."
                };
                return format!("{base}{link_note}");
            }
            let mut named: Vec<String> = formats
                .iter()
                .map(|LikelyFormat { extension, files }| {
                    if extension.is_empty() {
                        format!("{files} other")
                    } else {
                        format!("{files} .{extension}")
                    }
                })
                .collect();
            if *truncated {
                named.push("and other formats".into());
            }
            let prefix = if partial { "At least" } else { "About" };
            let file_word = if *files == 1 { "file" } else { "files" };
            let partial_note = if partial {
                " AIRK did not look through everything."
            } else {
                ""
            };
            format!(
                "{prefix} {files} {file_word} ({}). This is judged from file names, so the number can change.{partial_note}{link_note}",
                named.join(", ")
            )
        }
    }
}

/// Said of each excluded folder that AIRK cannot follow, before the change is sent.
const CANNOT_TRACK: &str =
    "AIRK can’t track this folder if you rename or move it. If you do, exclude its new path.";

/// A path in a list with one entry on each line. The terminal keeps line breaks,
/// so a name with one could look like another entry.
fn one_line(path: &str) -> String {
    path.replace('\n', "\\u{a}")
}

/// An exclusion of a new index. That of another source folder names its alias.
fn spell_setup(request: &IndexSetupRequest, exclusion: &SetupExclusion) -> String {
    let other = request
        .sources
        .iter()
        .find(|source| !source.owner && source.canonical_path == exclusion.source);
    match other.and_then(|source| source.aliases.first()) {
        Some(alias) => format!("@{alias}/{}", exclusion.path),
        None => exclusion.path.clone(),
    }
}

#[derive(Default)]
struct SetupLocation<'a> {
    from: Option<&'a str>,
    suggested: Option<&'a str>,
}

fn setup_proposal(
    draft: &IndexSetupDraft,
    location: SetupLocation<'_>,
    existing: &[(String, String)],
    untracked: &[UntrackedSetupFolder],
    likely_omitted: Option<&LikelyOmissions>,
    measured: Option<&Measured>,
    shell: Shell,
) -> String {
    let SetupLocation { from, suggested } = location;
    let request = &draft.request;
    let to = shown_path(&request.registration.data_root);
    if let Some(from) = from {
        return format!(
            "Move the index of folder {}\n  From: {}\n  To: {to}\n  AIRK builds the index again there. Until it is ready, searches and the Workbench cannot read the folder.\n  AIRK then deletes the old index.\n  Limits that were set only for this folder return to the default.\n  Your files stay.\n",
            request.name,
            shown_path(from),
        );
    }
    let mut text = format!(
        "Add folder {}\n  Path: {}\n  Storage: {to}\n{}  Watching: {}\n",
        request.name,
        shown_path(&request.registration.root),
        suggested
            .filter(|suggested| *suggested != request.registration.collection)
            .map_or_else(String::new, |taken| {
                format!(
                    "  Storage name: {}, because {taken} is already in use\n",
                    request.registration.collection
                )
            }),
        if request.setup_watch { "on" } else { "off" },
    );
    for exclusion in &request.exclusions {
        text.push_str(&format!(
            "  Left out: {}{}\n",
            one_line(&spell_setup(request, exclusion)),
            match exclusion.kind {
                PathScope::Exact => "",
                PathScope::Subtree => " and everything below it",
            }
        ));
        if exclusion.kind == PathScope::Subtree
            && (untracked.iter())
                .any(|folder| folder.source == exclusion.source && folder.path == exclusion.path)
        {
            text.push_str(&format!("    {CANNOT_TRACK}\n"));
        }
    }
    if let Some(omitted) = likely_omitted {
        text.push_str(&format!(
            "  Likely left out: {}\n",
            format_likely_omitted(omitted)
        ));
    }
    if let Some(note) = setup_overlap_note(&request.registration.root, existing) {
        text.push_str(&format!("  Note: {note}\n"));
    }
    let generated = measured.and_then(|measured| measured.generated.as_ref());
    if let Some(generated) = generated {
        text.push_str(&generated::setup_text(generated, shell));
    } else if let Some(chosen) = &request.generated_files {
        text.push_str(&generated::unmeasured_text(chosen));
    }
    if let Some(measured) = measured {
        text.push_str(&size_text(&measured.size, &Sized::NewFolder(shell)));
    }
    text
}

/// One stored index and its size. A count that stopped early is a lower bound.
pub(super) fn stored_text(kept: &RetainedIndex) -> String {
    format!(
        "{} ({}{} in {})",
        shown_path(&kept.data_root),
        if kept.complete { "" } else { "at least " },
        bytes_text(kept.bytes),
        files_text(kept.files),
    )
}

/// The source roots of the folders that a proposal names.
struct Places(BTreeMap<SourceRootId, CatalogSource>);

impl Places {
    fn read(
        native: &dyn Native,
        library: &Catalog,
        folders: impl IntoIterator<Item = IndexId>,
    ) -> Result<Self, CliFailure> {
        let mut pages = Pages::at(native, library.revision);
        let mut roots = BTreeMap::new();
        for folder in folders.into_iter().collect::<BTreeSet<_>>() {
            for source in pages.sources(folder)? {
                roots.insert(source.id, source);
            }
        }
        Ok(Self(roots))
    }

    /// A path as the index spells it: `.`, `docs` or `@shared/docs`.
    fn spell(&self, root: SourceRootId, path: &str) -> String {
        let aliases = match self.0.get(&root) {
            Some(source) if source.owner => Vec::new(),
            Some(source) => source.aliases.clone(),
            None => vec![root.to_string()],
        };
        TreeRoot {
            source_root_id: root,
            aliases,
        }
        .spell(path)
    }

    /// The directory on disk of a source root.
    fn directory(&self, root: SourceRootId) -> String {
        self.0.get(&root).map_or_else(
            || root.to_string(),
            |source| shown_path(&source.canonical_path),
        )
    }

    /// A folder of a size check. It names its source folder by the path.
    fn spell_measured(&self, source: &str, path: &str) -> String {
        self.0
            .values()
            .find(|root| root.canonical_path == source)
            .map_or_else(|| path.to_owned(), |root| self.spell(root.id, path))
    }

    /// What an exclusion takes away, one line for each path, and below it the
    /// warning for a folder that AIRK cannot follow.
    fn left_out<'a>(
        &self,
        atoms: impl IntoIterator<Item = &'a ScopeAtom>,
        untracked: &[Location],
    ) -> String {
        let mut text = String::new();
        for atom in atoms {
            let path = one_line(&self.spell(atom.source_root_id, &atom.path));
            text.push_str(&match atom.kind {
                PathScope::Exact => format!("    {path}\n"),
                PathScope::Subtree => format!("    {path} and everything below it\n"),
            });
            if atom.kind == PathScope::Subtree
                && untracked.iter().any(|folder| {
                    folder.source_root_id == atom.source_root_id && folder.path == atom.path
                })
            {
                text.push_str(&format!("      {CANNOT_TRACK}\n"));
            }
        }
        text
    }

    fn rules(&self, library: &Catalog, rules: &[GroupRuleDraft]) -> String {
        rules
            .iter()
            .map(|rule| {
                format!(
                    "  {} {}:{}\n",
                    rule.mode.as_str(),
                    library.name_of(rule.at.index_id),
                    self.spell(rule.at.source_root_id, &rule.at.path)
                )
            })
            .collect()
    }

    /// Every withheld location also withholds what is below it.
    fn withheld(&self, exclusions: &[Location]) -> String {
        exclusions
            .iter()
            .map(|at| {
                format!(
                    "  Withheld: {} and everything below it, in {}\n",
                    self.spell(at.source_root_id, &at.path),
                    self.directory(at.source_root_id)
                )
            })
            .collect()
    }
}

/// The change in words, from the operation the service reviewed.
fn proposal(
    native: &dyn Native,
    reviewed: &Reviewed,
    library: &Catalog,
    before: Option<&SourcePolicy>,
    measured: Option<&Measured>,
) -> Result<String, CliFailure> {
    let Reviewed {
        preview,
        tracking,
        untracked,
        ..
    } = reviewed;
    let places = |folders: Vec<IndexId>| Places::read(native, library, folders);
    let of_rules =
        |rules: &[GroupRuleDraft]| places(rules.iter().map(|rule| rule.at.index_id).collect());
    let mut text = match &preview.operation {
        CatalogOperation::CreateGroup { name, rules, .. } => {
            format!(
                "Create group {name}\n{}",
                of_rules(rules)?.rules(library, rules)
            )
        }
        CatalogOperation::SetGroupRules { id, rules, .. } => format!(
            "Change group {} to\n{}",
            group_name(library, *id),
            of_rules(rules)?.rules(library, rules)
        ),
        CatalogOperation::RenameProject { id, name, .. } => {
            format!("Rename group {} to {name}\n", group_name(library, *id))
        }
        CatalogOperation::DeleteProject { id, .. } => format!(
            "Remove group {}. Its folders stay in the library.\n",
            group_name(library, *id)
        ),
        CatalogOperation::RenameIndex { id, name, .. } => {
            format!("Rename folder {} to {name}\n", library.name_of(*id))
        }
        CatalogOperation::RetireIndex { id, .. } => format!(
            "Remove folder {} from the library. AIRK stops indexing and searching it.\n  Your files stay.\n  The stored index stays on disk until you delete it with airk index purge.\n",
            library.name_of(*id)
        ),
        CatalogOperation::PurgeIndex { id, .. } => {
            let mut text = format!(
                "Delete the index and the usage counts of the removed folder {}\n",
                library.name_of(*id)
            );
            for kept in &preview.retained_index {
                text.push_str(&format!("  Stored in: {}\n", stored_text(kept)));
            }
            text + "  Your files stay. To search the folder again, add it, and AIRK builds a new index.\n"
        }
        CatalogOperation::ChangeIndexPolicy {
            id,
            change: PolicyChange::Trim { selector, .. },
            ..
        } => {
            let places = places(vec![*id])?;
            let (what, reach) = match selector.kind {
                PathScope::Exact => ("one file", "this file only"),
                PathScope::Subtree => ("a directory", "this directory and everything below it"),
            };
            let path = places.spell(selector.source_root_id, &selector.path);
            let mut text = format!(
                "Leave {what} out of folder {} and delete what AIRK indexed there. Your files stay.\n  Source root: {}\n  Path: {path} ({reach})\n",
                library.name_of(*id),
                places.directory(selector.source_root_id),
            );
            if let Some(before) = before {
                text.push_str(&already_left_out(
                    before,
                    *id,
                    selector,
                    &path,
                    Shell::host(),
                ));
            }
            text.push_str(&after_a_rename(
                selector.kind,
                *tracking,
                &library.name_of(*id),
            ));
            text
        }
        CatalogOperation::ChangeIndexPolicy {
            id,
            change: PolicyChange::ReplaceSizeExclusions { removed, added },
            ..
        } => {
            let taken: Vec<_> = before
                .into_iter()
                .flat_map(|policy| {
                    (policy.denies.iter())
                        .filter(|rule| removed.contains(&rule.rule_id))
                        .filter_map(|rule| LeftOutFolder::of(policy, rule))
                })
                .collect();
            let mut text = format!(
                "Choose what to leave out of folder {}, instead of what AIRK chose because of its size. Your files stay.\n  Indexed again:\n{}  Left out instead:\n{}  AIRK then updates the index.\n",
                library.name_of(*id),
                left_out_rows(&taken),
                places(vec![*id])?.left_out(added.iter().map(|rule| &rule.selector), untracked),
            );
            if taken
                .iter()
                .any(|folder| folder.limit == SizeLimit::ExtractedBytes)
            {
                text.push_str(
                    "  AIRK chose them because of the extracted text. Only the update shows whether the rest is within that limit.\n",
                );
            }
            // The service tells about the only folder, whatever files are with it.
            let mut folders = added
                .iter()
                .map(|rule| rule.selector.kind)
                .filter(|kind| *kind == PathScope::Subtree);
            let kind = match (folders.next(), folders.next(), &added[..]) {
                (Some(folder), None, _) => Some(folder),
                (None, _, [file]) => Some(file.selector.kind),
                _ => None,
            };
            if let Some(kind) = kind {
                text.push_str(&after_a_rename(kind, *tracking, &library.name_of(*id)));
            }
            text
        }
        CatalogOperation::ChangeIndexPolicy {
            id,
            change: PolicyChange::ChooseGeneratedFiles { choices },
            ..
        } => {
            let places = places(vec![*id])?;
            generated::choice_text(
                &library.name_of(*id),
                before,
                choices,
                measured.and_then(|measured| measured.generated.as_ref()),
                &|root, path| places.spell(root, path),
            )
        }
        CatalogOperation::SetAgentAvailability {
            id,
            enabled,
            exclusions,
            ..
        } => format!(
            "Turn MCP access {} for folder {}\n{}",
            if *enabled { "on" } else { "off" },
            library.name_of(*id),
            places(vec![*id])?.withheld(exclusions)
        ),
        _ => "Change the folder library\n".into(),
    };
    if preview.authority_fence_required {
        text.push_str("  Reads that are running may stop.\n");
    }
    if let (Some(measured), CatalogOperation::ChangeIndexPolicy { id, .. }) =
        (measured, &preview.operation)
    {
        let places = places(vec![*id])?;
        text.push_str(&size_text(
            &measured.size,
            &Sized::Index(&|folder| places.spell_measured(&folder.source, &folder.path)),
        ));
    }
    Ok(text)
}

/// What a rename means for one new exclusion in the indexed folder `name`.
fn after_a_rename(kind: PathScope, tracking: Option<FolderTracking>, name: &str) -> String {
    let text = match (kind, tracking) {
        (PathScope::Exact, _) => {
            "If you rename this file, AIRK may index it again. Exclude its new path.".into()
        }
        (PathScope::Subtree, Some(FolderTracking::Tracked)) => {
            format!("If you rename this folder or move it inside {name}, it stays excluded.")
        }
        (PathScope::Subtree, Some(FolderTracking::NotThere)) => {
            "This folder doesn’t exist yet. AIRK excludes this path and will remember the folder when it first finds it here.".into()
        }
        (PathScope::Subtree, Some(FolderTracking::NoCreationTime)) => {
            CANNOT_TRACK.into()
        }
        (PathScope::Subtree, None) => return String::new(),
    };
    format!("  {text}\n")
}

/// A path below a folder that AIRK left out for its size is not in the index.
/// Leaving only the path out needs a replacement.
fn already_left_out(
    policy: &SourcePolicy,
    index: IndexId,
    selector: &ScopeAtom,
    path: &str,
    shell: Shell,
) -> String {
    let Some(over) = policy
        .size_exclusion_over(selector)
        .filter(|rule| rule.path != selector.path)
        .and_then(|rule| LeftOutFolder::of(policy, rule))
    else {
        return String::new();
    };
    let path = match selector.kind {
        PathScope::Exact => path.to_owned(),
        PathScope::Subtree => format!("{path}/"),
    };
    let mut words = vec!["folder".into(), "edit".into(), index.to_string().into()];
    words.extend(option(
        "--replace-size-exclusion",
        format!("{}/", over.path),
    ));
    words.extend(option("--exclude", path));
    words.push("--preview".into());
    let mut text = format!(
        "  Note: AIRK already leaves out {}/ because of the size of the folder, so this changes nothing in the index now.\n",
        over.path
    );
    if let Ok(command) = command(&words, shell) {
        text.push_str(&format!(
            "  To leave out only your path instead: {command}\n"
        ));
    }
    text
}

#[cfg(test)]
mod tests;
