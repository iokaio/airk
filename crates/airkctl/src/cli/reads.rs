// SPDX-License-Identifier: Apache-2.0
//! The five everyday reads and `batch` on the command line (read contract
//! section 7). Option types live in [`crate::contract::reads`]; this module
//! adds the command-line-only options, applies the static refusals and
//! writes `airk.cli/1`, Markdown or text.
//!
//! Each read goes to the service's one evidence read ([`native`]).
use super::{Context, Located, Selection, manage};
use crate::{
    contract::{
        ExitClass,
        batch::{self, CheckedBatch},
        literal::printable,
        reads::{
            CheckedRead, MapArgs, OverviewArgs, ReadArgs, ReadRequest, ScopeOptions, ScopeRequest,
            SearchArgs, TypedOptions, VerifyArgs, parse_select, parse_timeout, refresh_allowed,
            select_on_page,
        },
        reply::{CliError, CliFailure, CliReply, Format},
    },
    service::ServiceControl,
};
use airk_core::{
    catalog_management::{CatalogEntity, CatalogItem},
    evidence_read::{EvidenceReadReply, EvidenceReadRequest},
    evidence_report::{CoverageGap, ReadStatus, UnavailableCause},
    index_catalog::IndexId,
    location_tree::{
        LocationTreeInput, LocationTreeRequest, RequestedLimits, TREE_OPERATION, TREE_TIME_MS,
    },
    read_attempt::{READ_DELIVERY_OVERHEAD, ReadAttemptBudget},
    service::{ControlMethod, ControlResponse},
};
use native::{Attempts, Lines, Pipe, Target};
use std::{
    collections::BTreeMap,
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};

mod map;
mod native;
mod overview;
mod refresh;
mod view;
pub(super) use native::scoped;
pub(super) use view::header_with_names;

#[cfg(test)]
pub(super) mod tests;

/// Output and time options of a single read.
#[derive(Clone, Debug, Default, clap::Args)]
pub(super) struct OutputOptions {
    /// Write one airk.cli/1 JSON document to stdout.
    #[arg(long, conflicts_with = "markdown")]
    pub json: bool,
    /// Write the citation preview in Markdown.
    #[arg(long)]
    pub markdown: bool,
    /// Lower the time limit, such as 500ms, 30s or 2m (at most 120s).
    #[arg(long, value_name = "DURATION")]
    pub timeout: Option<String>,
}

impl OutputOptions {
    pub fn format(&self) -> Format {
        if self.json {
            Format::Json
        } else if self.markdown {
            Format::Markdown
        } else {
            Format::Text
        }
    }
}

#[derive(Clone, Debug, clap::Args)]
pub(super) struct SearchCommand {
    #[command(flatten)]
    pub args: SearchArgs,
    #[command(flatten)]
    pub scope: ScopeOptions,
    /// Refresh the selected whole folders and wait, then read the new publication within a minute, so that its check dates the reply. --timeout limits the wait and then the read.
    #[arg(long)]
    pub refresh: bool,
    /// Limit Markdown to these one-based positions on this page, such as 1,4.
    #[arg(long, value_name = "POSITIONS", requires = "markdown")]
    pub select: Option<String>,
    #[command(flatten)]
    pub output: OutputOptions,
}

#[derive(Clone, Debug, clap::Args)]
pub(super) struct MapCommand {
    #[command(flatten)]
    pub args: MapArgs,
    #[command(flatten)]
    pub scope: ScopeOptions,
    /// Refresh the selected whole folders and wait, then read the new publication within a minute, so that its check dates the reply. --timeout limits the wait and then the read.
    #[arg(long)]
    pub refresh: bool,
    /// Limit Markdown to these one-based positions on this page, such as 1,4.
    #[arg(long, value_name = "POSITIONS", requires = "markdown")]
    pub select: Option<String>,
    #[command(flatten)]
    pub output: OutputOptions,
}

#[derive(Clone, Debug, clap::Args)]
pub(super) struct ReadCommand {
    #[command(flatten)]
    pub args: ReadArgs,
    #[command(flatten)]
    pub scope: ScopeOptions,
    #[command(flatten)]
    pub output: OutputOptions,
}

#[derive(Clone, Debug, clap::Args)]
pub(super) struct OverviewCommand {
    #[command(flatten)]
    pub args: OverviewArgs,
    #[command(flatten)]
    pub scope: ScopeOptions,
    #[command(flatten)]
    pub output: OutputOptions,
}

#[derive(Clone, Debug, clap::Args)]
pub(super) struct VerifyCommand {
    #[command(flatten)]
    pub args: VerifyArgs,
    #[command(flatten)]
    pub scope: ScopeOptions,
    #[command(flatten)]
    pub output: OutputOptions,
}

/// `batch`: read requests from newline-delimited JSON. Output is always one
/// airk.cli/1 line per request, in input order.
#[derive(Clone, Debug, clap::Args)]
pub(super) struct BatchCommand {
    /// The request file, or - for stdin.
    #[arg(long, value_name = "FILE-OR-DASH")]
    pub input: PathBuf,
    #[command(flatten)]
    pub scope: ScopeOptions,
    /// Lower the batch's one deadline, such as 30s (at most 120s).
    #[arg(long, value_name = "DURATION")]
    pub timeout: Option<String>,
}

impl SearchCommand {
    pub fn check(self) -> Result<CheckedRead, CliFailure> {
        let page = self.args.results.page_size("search");
        let continuation = self.args.results.continuation.is_some();
        checked(
            ReadRequest::Search(self.args),
            &self.scope,
            Refresh::Allowed {
                refresh: self.refresh,
                continuation,
            },
            self.select.as_deref().map(|value| (value, page)),
            &self.output,
        )
    }
}

impl MapCommand {
    pub fn check(self) -> Result<CheckedRead, CliFailure> {
        let page = self.args.results.page_size("map");
        let continuation = self.args.results.continuation.is_some();
        checked(
            ReadRequest::Map(self.args),
            &self.scope,
            Refresh::Allowed {
                refresh: self.refresh,
                continuation,
            },
            self.select.as_deref().map(|value| (value, page)),
            &self.output,
        )
    }
}

impl ReadCommand {
    pub fn check(self) -> Result<CheckedRead, CliFailure> {
        checked(
            ReadRequest::Read(self.args),
            &self.scope,
            Refresh::NotOffered,
            None,
            &self.output,
        )
    }
}

impl OverviewCommand {
    pub fn check(self) -> Result<CheckedRead, CliFailure> {
        checked(
            ReadRequest::Overview(self.args),
            &self.scope,
            Refresh::NotOffered,
            None,
            &self.output,
        )
    }
}

impl VerifyCommand {
    pub fn check(self) -> Result<CheckedRead, CliFailure> {
        checked(
            ReadRequest::Verify(self.args),
            &self.scope,
            Refresh::NotOffered,
            None,
            &self.output,
        )
    }
}

enum Refresh {
    NotOffered,
    Allowed { refresh: bool, continuation: bool },
}

fn checked(
    request: ReadRequest,
    options: &ScopeOptions,
    refresh: Refresh,
    select: Option<(&str, usize)>,
    output: &OutputOptions,
) -> Result<CheckedRead, CliFailure> {
    request.validate()?;
    let scope = options.parse()?;
    let refresh = match refresh {
        Refresh::NotOffered => false,
        Refresh::Allowed {
            refresh,
            continuation,
        } => {
            if refresh {
                refresh_allowed(&scope, continuation)?;
            }
            refresh
        }
    };
    let select = select
        .map(|(value, page)| parse_select(value, page))
        .transpose()?;
    let timeout = output.timeout.as_deref().map(parse_timeout).transpose()?;
    Ok(CheckedRead {
        request,
        typed: TypedOptions {
            scope: options.clone(),
            timeout: output.timeout.clone(),
        },
        scope,
        refresh,
        select,
        timeout,
        format: output.format(),
    })
}

/// Write a failure in the requested format and return its exit code.
pub(super) fn fail(cx: &mut Context, command: &str, format: Format, failure: &CliFailure) -> u8 {
    let written = match format {
        Format::Json => failure.reply(command).write(cx.io.stdout),
        Format::Text | Format::Markdown => {
            let mut text = format!("{}: {}\n", super::CLI_NAME, failure.error.message);
            if let Some(hint) = &failure.error.hint {
                text.push_str(&format!("Try: {hint}\n"));
            }
            cx.io
                .stderr
                .write_all(printable(&text).as_bytes())
                .and_then(|()| cx.io.stderr.flush())
        }
    };
    match written {
        Ok(()) => failure.class.code(),
        Err(_) => ExitClass::Internal.code(),
    }
}

/// Run one of the five reads.
pub(super) fn run_read(
    cx: &mut Context,
    selection: &Selection,
    command: &'static str,
    checked: Result<CheckedRead, CliFailure>,
    format: Format,
) -> u8 {
    // Index work goes to the installed service, as `airk index refresh` does.
    let changes = checked.as_ref().is_ok_and(|read| read.refresh);
    run_read_on(cx, selection, command, checked, format, || {
        if changes {
            manage::connect(selection)
        } else {
            admitted(selection)
        }
    })
}

/// [`run_read`] against the service that `connect` finds. It connects only
/// after every check that needs no service.
fn run_read_on<P: Pipe>(
    cx: &mut Context,
    selection: &Selection,
    command: &'static str,
    checked: Result<CheckedRead, CliFailure>,
    format: Format,
    connect: impl FnOnce() -> Result<P, CliFailure>,
) -> u8 {
    let served = checked.and_then(|read| {
        // A request the native read would refuse stops before any service contact.
        native::operation(&read.request)?;
        let target = target(cx, command, &read.scope)?;
        let mut pipe = connect()?;
        let reply =
            serve(cx, &read, &target, &mut pipe).map_err(|failure| scoped(failure, command))?;
        let folder_names = if read.format == Format::Json {
            BTreeMap::new()
        } else {
            policy_folder_names(|| pipe.native(), &reply.status)
        };
        Ok((read, reply, folder_names))
    });
    match served {
        Ok((read, reply, folder_names)) => present(cx, selection, &read, &reply, &folder_names),
        Err(failure) => fail(cx, command, format, &failure),
    }
}

/// The one native answer to a single read, after its refresh if it asks for
/// one. The read's time starts when the refresh has finished.
fn serve(
    cx: &Context,
    read: &CheckedRead,
    target: &Target,
    pipe: &mut dyn Pipe,
) -> Result<EvidenceReadReply, CliFailure> {
    let attempts = Attempts::new(cx.io.read_attempt.clone());
    let request = || native::request(&read.request, target, &attempts, read.timeout, None, None);
    if !read.refresh {
        return native::ask(pipe, request()?).map_err(|refused| refused.failure);
    }
    native::checked(&request()?)?;
    let row = LocationTreeInput {
        limit: 1,
        ..LocationTreeInput::default()
    };
    let refreshed = refresh::Refresh {
        command: read.request.command(),
        base: read.scope.base.as_ref(),
        tree: &|| {
            tree_request(
                cx,
                read.request.command(),
                &read.scope,
                row.clone(),
                None,
                None,
            )
        },
        until: refresh_ends(cx, read.timeout)?,
    }
    .run(pipe.native(), &mut std::thread::sleep)?;
    let request = EvidenceReadRequest {
        refresh: refreshed.folders.clone(),
        ..request()?
    };
    native::ask(pipe, request).map_err(|refused| refreshed.refused(refused.failure))
}

/// When to stop waiting for a refresh: after `--timeout`, and never later
/// than the session call that this command runs in.
fn refresh_ends(cx: &Context, timeout: Option<Duration>) -> Result<Option<Instant>, CliFailure> {
    let now = Instant::now();
    let call = match &cx.io.read_attempt {
        Some(call) => Some(Duration::from_nanos(call.live_budget()?.remaining_ns)),
        None => None,
    };
    Ok(timeout.into_iter().chain(call).min().map(|left| now + left))
}

/// The scope's base and locations for `command`. A session window holds its own
/// scope, so a read there names its scope instead of taking the working
/// directory's.
pub(super) fn target(
    cx: &Context,
    command: &str,
    scope: &ScopeRequest,
) -> Result<Target, CliFailure> {
    if scope.base.is_none() && cx.io.window_scope {
        return Err(CliFailure::new(
            ExitClass::Refused,
            CliError::new(
                "scope_required",
                false,
                "A read in this window names its folder or group with --in.",
            ),
        )
        .with_hint(&native::with_scope(command)));
    }
    Ok(Target {
        base: native::base(command, scope, std::env::current_dir)?,
        locations: scope.locations.clone(),
    })
}

/// The read attempt of one native tool call that a management command makes.
pub(super) fn attempt(cx: &Context, tool: &str) -> Result<ReadAttemptBudget, CliFailure> {
    Attempts::new(cx.io.read_attempt.clone()).next(tool, None)
}

/// The attempt of a tool call that a review of a change makes. Like the review
/// itself it is no part of a session's read, so only the ceiling of the tool holds.
pub(super) fn own_attempt(tool: &str) -> Result<ReadAttemptBudget, CliFailure> {
    Attempts::new(None).next(tool, None)
}

/// One page of `folder tree` over the scope a read would use. `command` is
/// the one that asks for it.
pub(super) fn tree_request(
    cx: &Context,
    command: &str,
    scope: &ScopeRequest,
    input: LocationTreeInput,
    timeout: Option<Duration>,
    continuation: Option<String>,
) -> Result<LocationTreeRequest, CliFailure> {
    let target = target(cx, command, scope)?;
    let time_ms = timeout.map(|timeout| {
        u64::try_from(timeout.as_millis())
            .unwrap_or(TREE_TIME_MS)
            .clamp(1, TREE_TIME_MS)
    });
    Ok(LocationTreeRequest {
        base: target.base,
        locations: target.locations,
        input,
        limits: RequestedLimits {
            time_ms,
            max_bytes: None,
        },
        continuation,
        read_attempt: Attempts::new(cx.io.read_attempt.clone()).next(
            TREE_OPERATION,
            timeout.map(|timeout| timeout.saturating_add(READ_DELIVERY_OVERHEAD)),
        )?,
    })
}

/// The command's service, started first when it is down.
fn admitted(selection: &Selection) -> Result<ServiceControl, CliFailure> {
    Located::of(selection)
        .and_then(Located::admitted)
        .map_err(CliFailure::from)
}

/// The owner's current catalog names for folders absent from the read roster.
pub(super) fn policy_folder_names<'a>(
    native: impl Fn() -> &'a dyn manage::Native,
    status: &ReadStatus,
) -> BTreeMap<IndexId, String> {
    status
        .coverage_gaps
        .iter()
        .filter_map(|gap| {
            let CoverageGap::MemberUnavailable {
                index_id,
                cause: Some(UnavailableCause::PolicyApplying),
            } = gap
            else {
                return None;
            };
            let ControlResponse::CatalogDetail { detail, .. } = native()
                .ask(ControlMethod::CatalogDetail {
                    entity: CatalogEntity::Index { id: *index_id },
                    expected_catalog_revision: None,
                })
                .ok()?
            else {
                return None;
            };
            let Some(CatalogItem::Index(index)) = detail.item else {
                return None;
            };
            (index.id == *index_id && !index.tombstone).then_some((*index_id, index.name))
        })
        .collect()
}

/// Write a delivered reply. A strict failure still writes the permitted data:
/// in JSON inside the one envelope, otherwise on stdout before its message.
fn present(
    cx: &mut Context,
    selection: &Selection,
    read: &CheckedRead,
    reply: &EvidenceReadReply,
    folder_names: &BTreeMap<IndexId, String>,
) -> u8 {
    let command = read.request.command();
    if let Some(positions) = &read.select
        && let Err(failure) = select_on_page(positions, view::returned(reply))
    {
        return fail(cx, command, read.format, &failure);
    }
    let judged = native::judged(&read.request, reply);
    let text = match read.format {
        Format::Json => {
            return match judged {
                Ok(data) => {
                    let written = CliReply::success(command, data).write(cx.io.stdout);
                    super::written(cx, written)
                }
                Err(failure) => fail(cx, command, read.format, &failure),
            };
        }
        Format::Markdown => view::markdown(selection, read, reply, folder_names),
        Format::Text => view::text(selection, read, reply, folder_names),
    };
    let written = cx.io.stdout.write_all(text.as_bytes());
    let code = super::written(cx, written);
    match judged {
        Err(failure) if code == 0 => fail(cx, command, read.format, &failure),
        _ => code,
    }
}

/// Run `batch`: check the whole input before any read, then answer each line
/// in order. A reply that cannot be written ends the batch with exit 8.
pub(super) fn run_batch(cx: &mut Context, selection: &Selection, command: BatchCommand) -> u8 {
    let prepared = check_batch(cx, &command).and_then(|batch| {
        let target = target(cx, "batch", &batch.scope)?;
        let pipe = admitted(selection)?;
        Ok((batch, target, pipe))
    });
    let (batch, target, mut pipe) = match prepared {
        Ok(prepared) => prepared,
        Err(failure) => return fail(cx, "batch", Format::Json, &failure),
    };
    let attempts = Attempts::new(cx.io.read_attempt.clone());
    answer_lines(cx.io.stdout, &batch, target, attempts, &mut pipe)
}

/// Answer checked lines from one pipe and return the batch's exit code.
fn answer_lines(
    out: &mut dyn Write,
    batch: &CheckedBatch,
    target: Target,
    attempts: Attempts,
    pipe: &mut dyn Pipe,
) -> u8 {
    let mut reader = Lines {
        pipe,
        target,
        attempts,
    };
    match batch::run(
        &batch.requests,
        &mut reader,
        &mut Instant::now,
        batch.expires,
        out,
    ) {
        Ok(summary) => summary.class.code(),
        Err(_) => ExitClass::Internal.code(),
    }
}

/// Check the whole batch. Its one deadline starts here, before intake.
pub(super) fn check_batch(
    cx: &mut Context,
    command: &BatchCommand,
) -> Result<CheckedBatch, CliFailure> {
    let started = Instant::now();
    let scope = command.scope.parse()?;
    let timeout = command.timeout.as_deref().map(parse_timeout).transpose()?;
    let expires = started + batch::deadline(timeout)?;
    let input = if command.input == std::path::Path::new("-") {
        batch::read_input(cx.io.stdin, expires, &mut Instant::now)?
    } else {
        // The open happens on the intake thread, under the same deadline.
        let path = command.input.clone();
        batch::read_opened_input(move || std::fs::File::open(path), expires)?
    };
    let requests = batch::parse(&input)?;
    Ok(CheckedBatch {
        requests,
        scope,
        expires,
    })
}

/// The batch limits, in `airk batch --help` and the generated references.
pub(super) const BATCH_LIMITS: &str = "\
Limits:
  At most 64 requests, 64 KiB per line (without its line ending) and 1 MiB of input in total.
  At most 8 MiB of output, including room for one closing line per unfinished ID.
  One deadline of 120 seconds for the whole batch, from reading the input to the last reply;
  --timeout can only shorten it. A request without a delivered reply by then closes with
  batch_stopped and reason deadline.
  Input from a file, including opening it, stops waiting at the deadline. Input from stdin
  (--input -) is checked against the deadline each time a read returns, so standard input
  that stays open and stops sending blocks the batch until its next byte or end of input,
  before or after the first byte.

Each line is {\"id\": \"<1 to 64 bytes>\", \"command\": \"<overview|search|map|read|verify>\", \"args\": {...}}.
Output is always one airk.cli/1 JSON line per request, in input order; a whole-batch refusal is
one document without an id. Exit 0 when every request succeeded, 1 otherwise, 2 for an invalid batch.";
