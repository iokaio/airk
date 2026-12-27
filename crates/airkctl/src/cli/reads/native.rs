// SPDX-License-Identifier: Apache-2.0
//! The native side of the everyday reads (read contract sections 5, 7 and 8).
//!
//! A checked request becomes one [`EvidenceReadRequest`] on the protected
//! pipe. The reply is projected once into `data`, observed for `--strict`,
//! and shown by [`super::view`].
use super::super::{VERSION, manage::Native, read_context::InvocationReadContext};
use crate::contract::{
    ErrorLine, ExitClass,
    batch::{BatchReader, BatchRequest, LineOutcome},
    reads::{
        MapArgs, OverviewArgs, REFERENCE_INVALID, ReadArgs, ReadBase, ReadRequest, ScopeRequest,
        SearchArgs, line_range, location_selector, map_target_required, sentence,
    },
    reply::{CliError, CliFailure, NativeData},
    strict::{self, StrictObservation},
};
use crate::service::ServiceControl;
use airk_core::{
    change_map::{ChangeMapRequest, ChangeSubject},
    evidence_read::{
        ErrorDetails, EvidenceOperation, EvidenceReadError, EvidenceReadReply, EvidenceReadRequest,
        EvidenceRefused, EvidenceResult, ReadContext, ReadInput, ReadOutput, SearchInput,
    },
    evidence_reference::{ReferenceOutcome, VerifyInput},
    evidence_report::{CoverageState, EvidenceCitation},
    group_rules::RuleReviewReason,
    identity::Incarnation,
    location_selection::Location,
    location_tree::RequestedLimits,
    project_profile::{CitedSource, PROFILE_PAGE, ProfileRequest},
    read_attempt::{ReadAttemptBudget, ReadClock, read_budget_for_tool},
    read_scope::EvidenceBase,
    result_page::ResultTotal,
    service::{ControlMethod, ControlResponse},
    usage::ClientFamily,
    verification::SourceCheckState,
};
use std::time::Duration;

/// The native operation of a request that [`ReadRequest::validate`] accepted.
pub(super) fn operation(request: &ReadRequest) -> Result<EvidenceOperation, CliFailure> {
    match request {
        ReadRequest::Search(args) => search(args).map(EvidenceOperation::Search),
        ReadRequest::Read(args) => read(args).map(EvidenceOperation::Read),
        ReadRequest::Overview(args) => overview(args).map(EvidenceOperation::Overview),
        ReadRequest::Map(args) => map(args).map(EvidenceOperation::Map),
        ReadRequest::Verify(args) => Ok(EvidenceOperation::Verify(VerifyInput {
            reference: args.citation.clone(),
        })),
    }
}

/// `--detail` has no native field: an overview always has its rules and
/// citations. The command line has no page size either.
fn overview(args: &OverviewArgs) -> Result<ProfileRequest, CliFailure> {
    let active_path = args
        .at
        .as_deref()
        .map(location_selector)
        .transpose()
        .map_err(|error| CliFailure::usage("invalid_location", &format!("--at: {error}.")))?;
    let request = ProfileRequest {
        component: args.component.clone(),
        active_path,
        focus: args.focus,
        brief: args.brief,
        limit: PROFILE_PAGE,
    };
    request
        .validate()
        .map_err(|error| CliFailure::usage("invalid_argument", &sentence(&error.to_string())))?;
    Ok(request)
}

fn search(args: &SearchArgs) -> Result<SearchInput, CliFailure> {
    let order = args.results.sort.unwrap_or_default();
    let limit = args.results.page_size("search") as u32;
    let detail = args.controls.detail;
    if let Some(fields) = args.expression_fields()? {
        return Ok(fields.into_search_input(order, limit, detail));
    }
    Ok(SearchInput {
        query: args.query.clone(),
        match_mode: args.match_mode.unwrap_or_default(),
        kind: args.kind,
        filters: args.results.filters()?,
        order,
        limit,
        detail,
    })
}

fn map(args: &MapArgs) -> Result<ChangeMapRequest, CliFailure> {
    let subject = match (&args.target, &args.change) {
        (Some(target), _) => ChangeSubject::Target {
            target: target.clone(),
        },
        (None, Some(change)) => ChangeSubject::Change {
            change: change.clone(),
        },
        (None, None) => return Err(map_target_required()),
    };
    Ok(ChangeMapRequest {
        subject,
        focus: args.focus,
        filters: args.results.filters()?,
        order: args.results.sort.unwrap_or_default(),
        limit: args.results.page_size("map") as u32,
    })
}

fn read(args: &ReadArgs) -> Result<ReadInput, CliFailure> {
    let at = args
        .path
        .as_deref()
        .map(location_selector)
        .transpose()
        .map_err(|error| CliFailure::usage("invalid_location", &format!("path: {error}.")))?;
    let (folder, path) = match at {
        Some(at) => (at.folder, Some(at.path)),
        None => (None, None),
    };
    let number = |value: Option<u32>| value.map(|value| value as usize);
    let lines = args.lines.as_deref().map(line_range).transpose()?;
    Ok(ReadInput {
        folder,
        path,
        reference: args.reference.clone(),
        outline: args.outline,
        lines,
        section: args.section.clone(),
        slide: number(args.slide),
        block: number(args.block),
        table: number(args.table),
        row: number(args.row),
        sheet: args.sheet.clone(),
        range: args.range.clone(),
        header: args.column.clone(),
        phrase: args.phrase.clone(),
        detail: args.controls.detail,
    })
}

/// The page token of a request, which travels outside its operation.
fn continuation(request: &ReadRequest) -> Option<&str> {
    match request {
        ReadRequest::Search(args) => args.results.continuation.as_deref(),
        ReadRequest::Map(args) => args.results.continuation.as_deref(),
        ReadRequest::Read(args) => args.continuation.as_deref(),
        ReadRequest::Overview(args) => args.continuation.as_deref(),
        ReadRequest::Verify(_) => None,
    }
}

/// The base a scope names. With none, the working directory: the service uses
/// its saved default, then the only folder that covers it.
pub(super) fn base(
    command: &str,
    scope: &ScopeRequest,
    working: impl FnOnce() -> std::io::Result<std::path::PathBuf>,
) -> Result<EvidenceBase, CliFailure> {
    Ok(match &scope.base {
        Some(ReadBase::Folder(name)) => EvidenceBase::Named {
            name: format!("folder:{name}"),
        },
        Some(ReadBase::Group(name)) => EvidenceBase::Named {
            name: format!("group:{name}"),
        },
        Some(ReadBase::Name(name)) => EvidenceBase::Named { name: name.clone() },
        None => {
            let path = working()
                .ok()
                .and_then(|path| path.to_str().map(str::to_owned))
                .ok_or_else(|| {
                    CliFailure::new(
                        ExitClass::Refused,
                        CliError::new(
                            "scope_required",
                            false,
                            "The working directory cannot be read, so this read needs a folder or group.",
                        ),
                    )
                    .with_hint(&with_scope(command))
                })?;
            EvidenceBase::Workspace { path }
        }
    })
}

/// Where the original deadline of one native read comes from.
pub(super) struct Attempts {
    /// The session call this command runs in, with its own deadline.
    parent: Option<InvocationReadContext>,
}

impl Attempts {
    pub(super) fn new(parent: Option<InvocationReadContext>) -> Self {
        Self { parent }
    }

    /// The attempt of a read by `tool` with at most `allowed` time. It never
    /// outlives the session call it runs in or the tool's own ceiling.
    pub(super) fn next(
        &self,
        tool: &str,
        allowed: Option<Duration>,
    ) -> Result<ReadAttemptBudget, CliFailure> {
        let clock_failed = |error: anyhow::Error| {
            CliFailure::new(
                ExitClass::Internal,
                CliError::new("internal", false, &format!("read clock: {error}")),
            )
        };
        let ceiling = read_budget_for_tool(tool);
        let allowed = allowed.map_or(ceiling, |allowed| allowed.min(ceiling));
        let mut remaining_ns = u64::try_from(allowed.as_nanos()).unwrap_or(u64::MAX);
        let request_id: Incarnation = match &self.parent {
            Some(parent) => {
                let parent = parent.live_budget().map_err(CliFailure::from)?;
                remaining_ns = remaining_ns.min(parent.remaining_ns);
                parent.request_id
            }
            None => crate::journal::mint().map_err(CliFailure::from)?,
        };
        let now = airk_process::monotonic::now_ns().map_err(clock_failed)?;
        Ok(ReadAttemptBudget {
            schema: 1,
            request_id,
            clock: if cfg!(windows) {
                ReadClock::WindowsPerformanceCounter
            } else {
                ReadClock::UnixMonotonic
            },
            expires_monotonic_ns: now.saturating_add(remaining_ns),
            remaining_ns,
            native_retry_expires_monotonic_ns: None,
        })
    }
}

/// The time a reply needs to reach this process after the read's own limit.
const DELIVERY: Duration = airk_core::read_attempt::READ_DELIVERY_OVERHEAD;

/// The parts of a native request that a command or a batch fixes once.
pub(in crate::cli) struct Target {
    pub base: EvidenceBase,
    pub locations: airk_core::location_selection::LocationRequest,
}

/// Build one request. `timeout` is the caller's `--timeout`: it becomes the
/// read's own limit, never above the operation's ceiling, and bounds the
/// attempt. `remaining` is a batch's deadline, which bounds only the attempt,
/// because the page token binds the read's limits.
pub(super) fn request(
    read: &ReadRequest,
    target: &Target,
    attempts: &Attempts,
    timeout: Option<Duration>,
    remaining: Option<Duration>,
    context: Option<&ReadContext>,
) -> Result<EvidenceReadRequest, CliFailure> {
    let operation = operation(read)?;
    let ceiling = match operation {
        EvidenceOperation::Search(_) => airk_core::evidence_read::SEARCH_TIME_MS,
        EvidenceOperation::Read(_) => airk_core::evidence_read::READ_TIME_MS,
        EvidenceOperation::Overview(_) => airk_core::evidence_read::OVERVIEW_TIME_MS,
        EvidenceOperation::Map(_) => airk_core::evidence_read::MAP_TIME_MS,
        EvidenceOperation::Verify(_) => airk_core::evidence_read::VERIFY_TIME_MS,
    };
    let time_ms = timeout.map(|timeout| {
        u64::try_from(timeout.as_millis())
            .unwrap_or(ceiling)
            .clamp(1, ceiling)
    });
    let allowed = match (timeout, remaining) {
        (Some(timeout), None) => Some(timeout.saturating_add(DELIVERY)),
        (_, remaining) => remaining,
    };
    let read_attempt = attempts.next(operation.tool(), allowed)?;
    Ok(EvidenceReadRequest {
        base: target.base.clone(),
        locations: target.locations.clone(),
        operation,
        limits: RequestedLimits {
            time_ms,
            max_bytes: read.controls().max_bytes.map(std::num::NonZeroU64::get),
        },
        continuation: continuation(read).map(str::to_owned),
        context: context.cloned(),
        refresh: Vec::new(),
        usage_client: ClientFamily::Cli,
        read_attempt,
    })
}

/// The protected pipe of one bound service.
pub(super) trait Pipe {
    fn send(&mut self, method: ControlMethod) -> Result<ControlResponse, ErrorLine>;

    /// The same service, for the index jobs of `--refresh`.
    fn native(&self) -> &dyn Native;
}

impl Pipe for ServiceControl {
    fn send(&mut self, method: ControlMethod) -> Result<ControlResponse, ErrorLine> {
        crate::service::request(&*self, method, VERSION)
    }

    fn native(&self) -> &dyn Native {
        self
    }
}

/// A failed read and the context the service still returned with it.
pub(super) struct Refused {
    pub failure: CliFailure,
    pub context: Option<ReadContext>,
}

impl From<CliFailure> for Refused {
    fn from(failure: CliFailure) -> Self {
        Self {
            failure,
            context: None,
        }
    }
}

/// Send one request and take only the answer to it.
pub(super) fn ask(
    pipe: &mut dyn Pipe,
    request: EvidenceReadRequest,
) -> Result<EvidenceReadReply, Refused> {
    let asked = request.operation.name();
    let expires = request.read_attempt.expires_monotonic_ns;
    match pipe.send(ControlMethod::EvidenceRead {
        request: Box::new(request),
    }) {
        Ok(ControlResponse::EvidenceRead { reply }) => {
            let answered = match &reply.result {
                EvidenceResult::Search(_) => "search",
                EvidenceResult::Read(_) => "read",
                EvidenceResult::Overview(_) => "overview",
                EvidenceResult::Map(_) => "map",
                EvidenceResult::Verify(_) => "verify",
            };
            if answered != asked {
                return Err(CliFailure::new(
                    ExitClass::Internal,
                    CliError::new(
                        "invalid_native_reply",
                        false,
                        &format!("The service answered a {asked} request with a {answered} reply."),
                    ),
                )
                .into());
            }
            Ok(*reply)
        }
        Ok(ControlResponse::EvidenceReadFailed { error }) => Err(refused(*error)),
        Ok(other) => Err(CliFailure::from(crate::service::refusal(&other)).into()),
        // The pipe gives up at the attempt's own deadline.
        Err(_) if airk_process::monotonic::now_ns().is_ok_and(|now| now >= expires) => {
            Err(refused(EvidenceRefused::ReadAttemptExpired.error()))
        }
        Err(mut line) => {
            if line.code == "service_channel_disconnected" {
                line.message = "The read was interrupted. Run a new read.".into();
            }
            Err(CliFailure::from(line).into())
        }
    }
}

/// Check a request here as the service will, before anything is started for it.
pub(super) fn checked(request: &EvidenceReadRequest) -> Result<(), CliFailure> {
    match request.check() {
        Ok(_) => Ok(()),
        Err(code) => Err(refused(code.error()).failure),
    }
}

/// A service refusal under its own stable code. Only a request the caller
/// must rewrite exits 2; anything the service decided about its state or the
/// caller's access exits 1.
fn refused(error: EvidenceReadError) -> Refused {
    let class = match EvidenceRefused::from_code(&error.code) {
        Some(
            EvidenceRefused::LocationMalformed
            | EvidenceRefused::InvalidArguments
            | EvidenceRefused::ReferenceInvalid
            | EvidenceRefused::RecipeFilterUnsupported,
        ) => ExitClass::Usage,
        _ if error.code == "invalid_input" => ExitClass::Usage,
        _ => ExitClass::Refused,
    };
    let mut message = sentence(&error.message);
    let mut hint = None;
    match &error.details {
        Some(ErrorDetails::Candidates { names }) if !names.is_empty() => {
            message.push_str(&format!(" It could be in: {}.", names.join(", ")));
            hint = Some(format!("Qualify the path as {}:<path>.", names[0]));
        }
        Some(ErrorDetails::Rules { rules }) => {
            let mut needs: Vec<_> = rules
                .iter()
                .take(SHOWN_REVIEWS)
                .map(|rule| format!("{} ({})", rule.id, review_text(rule.review)))
                .collect();
            if rules.len() > SHOWN_REVIEWS {
                needs.push(format!("and {} more", rules.len() - SHOWN_REVIEWS));
            }
            message.push_str(&format!(" To review: {}.", needs.join(", ")));
            hint = Some("airk group show <group>".to_owned());
        }
        Some(ErrorDetails::Changed { what }) => {
            message.push_str(match what {
                airk_core::evidence_read::ChangedBinding::Scope => " The selection changed.",
                airk_core::evidence_read::ChangedBinding::Publication => {
                    " A folder was indexed again."
                }
            });
        }
        _ => {}
    }
    let hint = hint.or_else(|| {
        match EvidenceRefused::from_code(&error.code)? {
            EvidenceRefused::ScopeNameUnknown => Some("airk folder list"),
            EvidenceRefused::ScopeNameAmbiguous => Some(
                "Write folder:<name> or group:<name>, or use the stable ID from airk folder list.",
            ),
            EvidenceRefused::RepositoryNotFound | EvidenceRefused::RepositoryUnresolved => {
                Some("airk folder tree --in <folder> --repos-only")
            }
            EvidenceRefused::LocationNotFound => Some("airk folder tree --in <folder>"),
            EvidenceRefused::LeftOutForSize => Some("airk index status --in <folder>"),
            EvidenceRefused::ContinuationMismatch => {
                Some("Repeat the first request unchanged, with --continue added.")
            }
            EvidenceRefused::StaleContinuation | EvidenceRefused::ContinuationInvalid => {
                Some("Send the request again without --continue.")
            }
            EvidenceRefused::ReferenceInvalid => Some(REFERENCE_INVALID),
            EvidenceRefused::ReferenceChanged => Some("airk verify <citation>"),
            EvidenceRefused::ReferenceNotFound => {
                Some("Name the folder or group that holds the cited file with --in.")
            }
            _ => None,
        }
        .map(str::to_owned)
    });
    let mut failure = CliFailure::new(class, CliError::new(&error.code, error.retryable, &message));
    failure.error.retry_after_ms = error.retry_after_ms;
    if let Some(hint) = hint {
        failure = failure.with_hint(&hint);
    }
    Refused {
        failure,
        context: error.context,
    }
}

/// The rules that a refusal names. `airk group show` lists all of them.
const SHOWN_REVIEWS: usize = 5;

/// Why a rule of a group needs its owner.
const fn review_text(reason: RuleReviewReason) -> &'static str {
    match reason {
        RuleReviewReason::LocationMissing => "the directory was missing when checked",
        RuleReviewReason::RootReplaced => {
            "the folder was deleted, moved or replaced, or cannot be reached"
        }
        RuleReviewReason::BoundaryLost => "the directory is no longer a repository",
        RuleReviewReason::BoundaryUncertain => {
            "AIRK does not know yet whether the directory is a repository"
        }
        RuleReviewReason::FolderRemoved => "the folder was removed from AIRK",
    }
}

/// `command` as it is written with its scope.
pub(super) fn with_scope(command: &str) -> String {
    let value = match command {
        "search" => " <query>",
        "read" => " <path>",
        "map" => " <target>",
        "verify" => " <citation>",
        "batch" => " --input <file>",
        _ => "",
    };
    format!("airk {command}{value} --in <folder-or-group>")
}

/// A failure of `command`: when the service asks for a scope, the hint shows
/// how the command that was used names one.
pub(in crate::cli) fn scoped(failure: CliFailure, command: &str) -> CliFailure {
    if failure.error.code != EvidenceRefused::ScopeRequired.code() {
        return failure;
    }
    failure.with_hint(&format!(
        "{}, or save a default with airk group default --workspace <path> --in <folder-or-group>",
        with_scope(command)
    ))
}

/// The reply's `data`: the status, the operation's own output and the page
/// token at one level. The read context is left out.
pub(super) fn data(reply: &EvidenceReadReply) -> Result<NativeData, CliFailure> {
    let output = match &reply.result {
        EvidenceResult::Search(output) => serde_json::to_value(output),
        EvidenceResult::Read(output) => serde_json::to_value(output),
        EvidenceResult::Overview(output) => serde_json::to_value(output),
        EvidenceResult::Map(output) => serde_json::to_value(output),
        EvidenceResult::Verify(output) => serde_json::to_value(output),
    }
    .map_err(|error| {
        CliFailure::new(
            ExitClass::Internal,
            CliError::new(
                "invalid_native_reply",
                false,
                &format!("The service's reply could not be encoded: {error}."),
            ),
        )
    })?;
    NativeData::project(&reply.status, output, reply.continuation.as_deref())
}

/// What `--strict` needs to know about a reply. Every cited result counts as
/// one citation, and so does a file result whose source was checked.
pub(super) fn observe(reply: &EvidenceReadReply) -> StrictObservation {
    let mut observation = StrictObservation {
        coverage: Some(reply.status.coverage),
        freshness: reply.status.index_freshness,
        ..StrictObservation::default()
    };
    match &reply.result {
        EvidenceResult::Search(output) => {
            for result in &output.results {
                let checked = output.verification.iter().any(|file| file.at == result.at);
                if result.citation.is_some() || checked {
                    observation.cites(&result.at, &output.verification);
                }
            }
        }
        // A document is delivered after its live source matched the indexed
        // bytes, or with `staleness` when the live file is held in use.
        EvidenceResult::Read(output) => {
            observation.source_matches = Some(match output.as_ref() {
                ReadOutput::Code(code) => code.verification == SourceCheckState::Matched,
                ReadOutput::Document(doc) => doc.staleness.is_none(),
                ReadOutput::Outline(outline) => outline.verification == SourceCheckState::Matched,
            });
        }
        // The page states once for each cited file whether it matched. A
        // file that it does not state was not checked.
        EvidenceResult::Overview(output) => {
            let cited = output
                .claims
                .iter()
                .flat_map(|claim| claim.citations.iter().chain(&claim.counterevidence))
                .chain(
                    output
                        .candidates
                        .iter()
                        .map(|candidate| &candidate.citation),
                );
            for citation in cited {
                observation.cites(&citation.at, &output.verification);
            }
        }
        EvidenceResult::Map(output) => {
            for EvidenceCitation { at, .. } in (output.relationships.iter())
                .flat_map(|row| row.citations.iter().chain(&row.target_citations))
            {
                observation.cites(at, &output.verification);
            }
            // A map that abstained or was cut names no complete set, also when
            // every folder answered.
            if !matches!(output.total, ResultTotal::Exact { .. }) {
                observation.coverage = Some(CoverageState::Partial);
            }
        }
        EvidenceResult::Verify(output) => {
            observation.source_matches = Some(output.outcome == ReferenceOutcome::Matched);
        }
    }
    observation
}

impl StrictObservation {
    /// Count one citation of a file. A file without a check was not checked.
    fn cites(&mut self, at: &Location, checks: &[CitedSource]) {
        self.citations += 1;
        self.verified_citations += u64::from(
            (checks.iter()).any(|file| file.at == *at && file.check == SourceCheckState::Matched),
        );
    }
}

/// The reply's data after `--strict`.
pub(super) fn judged(
    request: &ReadRequest,
    reply: &EvidenceReadReply,
) -> Result<NativeData, CliFailure> {
    strict::check(request, &observe(reply), data(reply)?)
}

/// The native reads of one batch: one scope, one service, one context.
pub(super) struct Lines<'a> {
    pub pipe: &'a mut dyn Pipe,
    pub target: Target,
    pub attempts: Attempts,
}

impl BatchReader for Lines<'_> {
    type Context = ReadContext;

    fn add(kept: &mut ReadContext, later: ReadContext) {
        // One batch has one scope. A context of another scope is no part of it.
        if kept.scope != later.scope {
            return;
        }
        for folder in later.publications {
            if let Err(position) = kept
                .publications
                .binary_search_by_key(&folder.index_id, |known| known.index_id)
            {
                kept.publications.insert(position, folder);
            }
        }
    }

    fn read(
        &mut self,
        line: &BatchRequest,
        context: Option<&ReadContext>,
        remaining: Duration,
    ) -> LineOutcome<ReadContext> {
        let answer = request(
            &line.request,
            &self.target,
            &self.attempts,
            None,
            Some(remaining),
            context,
        )
        .map_err(Refused::from)
        .and_then(|request| ask(self.pipe, request));
        match answer {
            Ok(reply) => LineOutcome {
                reply: judged(&line.request, &reply),
                context: Some(reply.context),
            },
            Err(refused) => LineOutcome {
                reply: Err(scoped(refused.failure, "batch")),
                context: refused.context,
            },
        }
    }
}
