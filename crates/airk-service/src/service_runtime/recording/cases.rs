// SPDX-License-Identifier: Apache-2.0
//! Dedicated case-witness role of the installed recording endpoint.
use super::{Channel, Incarnation, NativePeer, Recording, Reply, ReplyFrame};
use airk_core::{
    service::WindowLease,
    workbench_records::{CaseRefusal, CaseRunDeclaration},
};
use anyhow::Result;
use std::sync::Arc;

pub(super) struct Begin {
    pub window_id: Incarnation,
    pub lease: WindowLease,
    pub declaration: CaseRunDeclaration,
}

impl Recording {
    #[cfg(not(windows))]
    pub(super) async fn case_witness(
        self: &Arc<Self>,
        mut channel: Channel,
        request: Incarnation,
        _peer: Arc<NativePeer>,
        input: Begin,
    ) -> Result<()> {
        let Begin {
            window_id,
            lease,
            declaration,
        } = input;
        drop((window_id, lease, declaration));
        channel
            .write(&ReplyFrame::new(
                request,
                refused(CaseRefusal::CustodyUnavailable),
            ))
            .await
    }
}

fn refused(reason: CaseRefusal) -> Reply {
    Reply::CaseWitnessRefused { reason }
}

#[cfg(windows)]
mod guarded {
    use super::*;
    use crate::{
        service_runtime::{
            State,
            case_receipts::{CheckedInputs, checked_inputs, output},
            open_reads, unix_ms,
            window_plane::WindowGrant,
        },
        workbench_records::{
            RecordScope, TrailReceipt, WriteResult, bind, binding::RecordingSelection,
        },
    };
    use airk_core::{
        agent_scope::CatalogListing,
        combined_reads::ResolvedSelection,
        identity::Sha256Digest,
        workbench_records::{
            AssertionOutcome, CASE_OUTPUT_BUDGET, CASE_OUTPUT_LIMIT, CASE_TIMEOUT, CaseExpectation,
            CaseObservation, CaseSelection, CaseWitness, Observation, Status, TrailDraft, Witness,
            WitnessKind, WorkbenchId,
        },
    };
    use airk_ipc::{
        endpoint::{
            self, create_private_file_at, create_root_at, require_private_directory_handle,
            require_protected_parent_handle,
        },
        workbench_recording::{
            Frame, Request,
            case_files::{DOCUMENT, OUTPUTS, RECORDS, STAGING},
        },
    };
    use airk_process::directory::OpenedDirectory;
    use anyhow::{Context, ensure};
    use sha2::{Digest, Sha256};
    use std::{
        ffi::OsStr,
        fs::{self, File},
        io::{self, ErrorKind},
        path::Path,
        sync::atomic::Ordering,
        time::Instant,
    };

    type Refused<T> = std::result::Result<T, CaseRefusal>;
    const RESERVATION: &str = "reservation.lock";

    struct Run {
        recording: Arc<Recording>,
        _reservation: File,
        id: WorkbenchId,
        session: WorkbenchId,
        case: CaseSelection,
        begin: Begin,
        grant: WindowGrant,
        inputs: HeldInputs,
        deadline: Instant,
    }

    struct HeldInputs {
        build_path: std::path::PathBuf,
        fixture_path: std::path::PathBuf,
        build: airk_ipc::workbench_recording::case_files::PinnedInput,
        fixture: airk_ipc::workbench_recording::case_files::PinnedInput,
    }

    impl From<CheckedInputs> for HeldInputs {
        fn from(value: CheckedInputs) -> Self {
            Self {
                build_path: value.build_path,
                fixture_path: value.fixture_path,
                build: value.build,
                fixture: value.fixture,
            }
        }
    }

    impl Recording {
        pub(in crate::service_runtime::recording) async fn case_witness(
            self: &Arc<Self>,
            mut channel: Channel,
            request: Incarnation,
            peer: Arc<NativePeer>,
            input: Begin,
        ) -> Result<()> {
            let deadline = Instant::now() + CASE_TIMEOUT;
            let run = match self.reserve_case(&peer, input, deadline).await {
                Ok(run) => run,
                Err(code) => {
                    return channel
                        .write(&ReplyFrame::new(request, refused(code)))
                        .await;
                }
            };
            let response = Reply::CaseWitnessReserved {
                run_id: run.id,
                session_id: run.session,
                build: run.inputs.build_path.clone(),
                fixture: run.inputs.fixture_path.clone(),
            };
            channel.write(&ReplyFrame::new(request, response)).await?;
            let mut completed: Option<(CaseObservation, u64)> = None;
            while let Ok(frame) =
                tokio::time::timeout_at(deadline.into(), channel.next_with_witness()).await
            {
                let Some((Frame::Request(request), witness)) = frame? else {
                    break;
                };
                witness.check_empty()?;
                let reply = match request.request {
                    Request::FinishCaseWitness { run_id, observed }
                        if run_id == run.id
                            && completed.is_none_or(|(original, _)| observed == original) =>
                    {
                        let at = completed.map_or_else(unix_ms, |(_, at)| at);
                        match run.finish(&peer, observed, at).await {
                            Ok(receipt) => {
                                completed = Some((observed, at));
                                Reply::CaseWitnessRecorded {
                                    run_id,
                                    saved_at_ms: receipt.saved_at_ms,
                                    retention: receipt.retention,
                                }
                            }
                            Err(reason) => refused(reason),
                        }
                    }
                    Request::CancelCaseWitness { run_id }
                        if run_id == run.id && completed.is_none() =>
                    {
                        Reply::CaseWitnessCancelled {}
                    }
                    _ => refused(CaseRefusal::OutputNotFromRun),
                };
                let accepted = matches!(reply, Reply::CaseWitnessRecorded { .. });
                channel.write(&ReplyFrame::new(request.id, reply)).await?;
                if !accepted {
                    break;
                }
            }
            Ok(())
        }

        async fn reserve_case(
            self: &Arc<Self>,
            peer: &NativePeer,
            begin: Begin,
            deadline: Instant,
        ) -> Refused<Run> {
            let state = self.state.upgrade().ok_or(CaseRefusal::Stale)?;
            let grant = current_grant(&state, &begin, peer)?;
            let (listing, resolved) = resolve(&state, &grant).await?;
            let owner = self.clone();
            let gate = state.catalog_gate.clone().ok_or(CaseRefusal::Stale)?;
            let ticket = gate
                .begin_issue(grant.selection.namespace, grant.catalog_revision)
                .map_err(|_| CaseRefusal::Stale)?;
            let selection = RecordingSelection {
                gate,
                ticket,
                reference: grant.selection_ref,
            };
            let case = begin
                .declaration
                .reviewed_case()
                .map_err(|_| CaseRefusal::AssertionsMismatch)?;
            let id = random_run()?;
            let session = random_run()?;
            tokio::task::spawn_blocking(move || {
                selection
                    .with_live(|| {
                        let repo =
                            bind(&state.control_root).map_err(|_| CaseRefusal::NoWitnessedRun)?;
                        let policy = repo
                            .read_snapshot(|snapshot| snapshot.activity_policy())
                            .map_err(|_| CaseRefusal::NoWitnessedRun)?;
                        if !policy.enabled {
                            return Err(CaseRefusal::NoWitnessedRun);
                        }
                        let inputs = checked_inputs(
                            &listing,
                            &resolved,
                            case.project_id,
                            begin.declaration.index_id,
                            &case,
                        )?;
                        if Instant::now() >= deadline {
                            return Err(CaseRefusal::Stale);
                        }
                        let reservation = reserve_output(&state.control_root, id)
                            .map_err(|_| CaseRefusal::CustodyUnavailable)?;
                        Ok((inputs.into(), reservation))
                    })
                    .map_err(|_| CaseRefusal::Stale)?
                    .map(|(inputs, reservation)| Run {
                        recording: owner,
                        _reservation: reservation,
                        id,
                        session,
                        case,
                        begin,
                        grant,
                        inputs,
                        deadline,
                    })
            })
            .await
            .map_err(|_| CaseRefusal::CustodyUnavailable)?
        }
    }

    impl Run {
        async fn finish(
            &self,
            peer: &NativePeer,
            observed: CaseObservation,
            observed_at_ms: u64,
        ) -> Refused<TrailReceipt> {
            let state = self.recording.state.upgrade().ok_or(CaseRefusal::Stale)?;
            let current = current_grant(&state, &self.begin, peer)?;
            if current.selection_ref != self.grant.selection_ref || Instant::now() >= self.deadline
            {
                return Err(CaseRefusal::Stale);
            }
            if observed.build_sha256 != self.case.build.artifact_sha256 {
                return Err(CaseRefusal::BuildMismatch);
            }
            if Some(observed.fixture_sha256) != self.case.fixture.content_sha256 {
                return Err(CaseRefusal::FixtureChanged);
            }
            let (listing, resolved) = resolve(&state, &current).await?;
            let gate = state.catalog_gate.clone().ok_or(CaseRefusal::Stale)?;
            let ticket = gate
                .begin_issue(current.selection.namespace, current.catalog_revision)
                .map_err(|_| CaseRefusal::Stale)?;
            let selection = RecordingSelection {
                gate,
                ticket,
                reference: current.selection_ref,
            };
            let index = self.begin.declaration.index_id;
            let case = self.case.clone();
            let checks = self.begin.declaration.assertions.clone();
            let run = self.id;
            let session = self.session;
            let deadline = self.deadline;
            let original = (
                self.inputs.build.object_identity(),
                self.inputs.fixture.object_identity(),
            );
            tokio::task::spawn_blocking(move || {
                selection
                    .with_live(|| {
                        let held =
                            checked_inputs(&listing, &resolved, case.project_id, index, &case)?;
                        let expected_build =
                            original.0.map_err(|_| CaseRefusal::CustodyUnavailable)?;
                        let expected_fixture =
                            original.1.map_err(|_| CaseRefusal::CustodyUnavailable)?;
                        if held
                            .build
                            .object_identity()
                            .map_err(|_| CaseRefusal::CustodyUnavailable)?
                            != expected_build
                        {
                            return Err(CaseRefusal::BuildMismatch);
                        }
                        if held
                            .fixture
                            .object_identity()
                            .map_err(|_| CaseRefusal::CustodyUnavailable)?
                            != expected_fixture
                        {
                            return Err(CaseRefusal::FixtureChanged);
                        }
                        let output = output(&state.control_root, run)?;
                        if Sha256Digest::from_bytes(Sha256::digest(&output.bytes).into())
                            != observed.output_sha256
                        {
                            return Err(CaseRefusal::OutputNotFromRun);
                        }
                        let found = airk_kernel::extraction::docx_main_text_matches(
                            &output.bytes,
                            checks.each_ref().map(|check| check.literal.as_str()),
                        )
                        .map_err(|_| CaseRefusal::OutputNotFromRun)?;
                        let outcomes = std::array::from_fn(|ordinal| {
                            if found[ordinal]
                                == (checks[ordinal].expect == CaseExpectation::Present)
                            {
                                AssertionOutcome::Passed
                            } else {
                                AssertionOutcome::Failed
                            }
                        });
                        let member = resolved.member(index).ok_or(CaseRefusal::OutOfScope)?;
                        let owner = RecordScope::new(
                            index,
                            member.scope.iter().map(|atom| atom.source_root_id),
                        );
                        let witness = CaseWitness::new(run, case, observed.output_sha256, outcomes)
                            .map_err(|_| CaseRefusal::OutputNotFromRun)?;
                        let repo =
                            bind(&state.control_root).map_err(|_| CaseRefusal::NoWitnessedRun)?;
                        if Instant::now() >= deadline || state.draining.load(Ordering::Acquire) {
                            return Err(CaseRefusal::Stale);
                        }
                        let saved = repo
                            .append_case(
                                &owner,
                                TrailDraft {
                                    id: run,
                                    index_id: index,
                                    session_id: session,
                                    turn_id: None,
                                    observed_at_ms,
                                    witness: Witness {
                                        kind: WitnessKind::WorkbenchHost,
                                        client: None,
                                        observation_id: Some(run),
                                    },
                                    status: Status::Observed,
                                    publication: Some(witness.fixture.publication),
                                    gaps: Vec::new(),
                                    event: Observation::CaseWitness(Box::new(witness)),
                                },
                            )
                            .map_err(|_| CaseRefusal::NoWitnessedRun)?;
                        match saved {
                            WriteResult::Accepted(receipt) => Ok(receipt),
                            WriteResult::RecordingOff => Err(CaseRefusal::NoWitnessedRun),
                        }
                    })
                    .map_err(|_| CaseRefusal::Stale)?
            })
            .await
            .map_err(|_| CaseRefusal::CustodyUnavailable)?
        }
    }

    fn current_grant(state: &State, begin: &Begin, peer: &NativePeer) -> Refused<WindowGrant> {
        if state.draining.load(Ordering::Acquire) || !endpoint::peer_image_is_current(peer) {
            return Err(CaseRefusal::Stale);
        }
        let grant = state
            .windows
            .lock()
            .map_err(|_| CaseRefusal::Stale)?
            .recording_scope(begin.window_id, &begin.lease, peer)
            .ok_or(CaseRefusal::Stale)?;
        let declaration = &begin.declaration;
        if grant.selection != declaration.selection
            || !grant
                .selection
                .project_ids
                .contains(&declaration.project_id)
        {
            return Err(CaseRefusal::Stale);
        }
        Ok(grant)
    }

    async fn resolve(
        state: &Arc<State>,
        grant: &WindowGrant,
    ) -> Refused<(CatalogListing, ResolvedSelection)> {
        let listing = open_reads::listing(state, true)
            .await
            .map_err(|_| CaseRefusal::Stale)?;
        if listing.namespace != grant.selection.namespace
            || listing.revision != Some(grant.catalog_revision)
        {
            return Err(CaseRefusal::Stale);
        }
        let control = state.control_root.clone();
        let grant = grant.clone();
        let resolved = tokio::task::spawn_blocking(move || {
            airk_frontend::combined_frontend::observe_selection(
                &control,
                &grant.selection_ref,
                &grant.selection,
            )
        })
        .await
        .map_err(|_| CaseRefusal::Stale)?
        .map_err(|_| CaseRefusal::Stale)?;
        Ok((listing, resolved))
    }

    fn random_run() -> Refused<WorkbenchId> {
        super::super::fresh()
            .and_then(|value| Ok(value.try_into()?))
            .map_err(|_| CaseRefusal::CustodyUnavailable)
    }

    // Call under the existing catalog admission fence. The open private
    // reservation marker belongs to one authenticated connection.
    fn reserve_output(control: &Path, run: WorkbenchId) -> Result<File> {
        let root = OpenedDirectory::open(control)?;
        require_protected_parent_handle(root.as_file())?;
        let records = private_child(&root, RECORDS)?;
        let outputs = private_child(&records, OUTPUTS)?;
        let repo = bind(control)?;
        let directory = control.join(RECORDS).join(OUTPUTS);
        let mut retained = 0;
        for (ordinal, entry) in fs::read_dir(directory)?.enumerate() {
            ensure!(ordinal < 128, "case output census exceeded its bound");
            let entry = entry?;
            let name = entry.file_name();
            let id: WorkbenchId = name
                .to_str()
                .context("case output name unavailable")?
                .parse()?;
            if repo.case_output_live(id)? || remove_orphan(&outputs, &name).is_err() {
                retained += 1;
            }
        }
        ensure!(
            retained < CASE_OUTPUT_BUDGET / CASE_OUTPUT_LIMIT,
            "case output budget is full"
        );
        let directory = create_root_at(&outputs, OsStr::new(&run.to_string()))?;
        create_private_file_at(&directory, OsStr::new(RESERVATION))
    }

    fn private_child(parent: &OpenedDirectory, name: &str) -> Result<OpenedDirectory> {
        let name = OsStr::new(name);
        let child = match parent.open_child(name) {
            Ok(child) => child,
            Err(error) if error.kind() == ErrorKind::NotFound => create_root_at(parent, name)
                .or_else(|error| parent.open_child(name).map_err(|_| error))?,
            Err(error) => return Err(error.into()),
        };
        require_private_directory_handle(child.as_file())?;
        Ok(child)
    }

    fn remove_orphan(parent: &OpenedDirectory, name: &OsStr) -> Result<()> {
        let run = parent.open_child(name)?;
        require_private_directory_handle(run.as_file())?;
        let identity = run.identity()?;
        // An active reservation denies deletion of its marker. In that case
        // cleanup leaves the staging and final output untouched.
        for known in [RESERVATION, STAGING, DOCUMENT] {
            if let Err(error) = run.remove_file_if(OsStr::new(known), |file, proof| {
                endpoint::require_private_pending_metadata_handle(file, proof)
                    .map_err(|error| io::Error::other(error.to_string()))?;
                Ok(true)
            }) && error.kind() != ErrorKind::NotFound
            {
                return Err(error.into());
            }
        }
        drop(run);
        parent.remove_child_if_matches(name, identity)?;
        Ok(())
    }
}
