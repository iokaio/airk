// SPDX-License-Identifier: Apache-2.0
//! Canonical case qualification over pinned source and retained output bytes.
use crate::workbench_records::{Lookup, RecordRepository, RecordScope};
#[cfg(windows)]
use airk_core::workbench_records::CASE_BUILD_LIMIT;
use airk_core::{
    agent_scope::CatalogListing,
    catalog_management::CatalogSource,
    combined_reads::ResolvedSelection,
    identity::Sha256Digest,
    index_catalog::{IndexDefinition, IndexId, QueryProjectId, SourceRootId, relative_path},
    workbench_records::{
        AssertionOutcome, CASE_FIXTURE_LIMIT, CASE_OUTPUT_LIMIT, CaseRefusal, CaseSelection,
        CaseWitness, Observation, SnapshotStatus, TrailEvent, WorkbenchId,
    },
};
use airk_ipc::{
    endpoint::require_private_metadata_handle,
    workbench_recording::case_files::{DOCUMENT, PinnedInput, bounded_bytes, open_run_dir},
};
use airk_store::service::workbench_records::{CitationUnavailable, DispositionPublication};
use sha2::{Digest, Sha256};
#[cfg(windows)]
use std::path::PathBuf;
use std::{ffi::OsStr, path::Path};

#[cfg(windows)]
pub(super) struct CheckedInputs {
    pub build_path: PathBuf,
    pub fixture_path: PathBuf,
    pub build: PinnedInput,
    pub fixture: PinnedInput,
    _publication: DispositionPublication,
}

fn source<'a>(
    listing: &'a CatalogListing,
    resolved: &ResolvedSelection,
    project: QueryProjectId,
    index: IndexId,
    root: SourceRootId,
    path: &str,
) -> Result<&'a CatalogSource, CaseRefusal> {
    relative_path(path, false).map_err(|_| CaseRefusal::OutOfScope)?;
    let member = resolved.member(index).ok_or(CaseRefusal::OutOfScope)?;
    if !member
        .projects_for(root, path)
        .map_err(|_| CaseRefusal::OutOfScope)?
        .contains(&project)
    {
        return Err(CaseRefusal::OutOfScope);
    }
    listing
        .sources
        .iter()
        .find(|source| source.id == root && source.index_id == index && source.enabled)
        .ok_or(CaseRefusal::OutOfScope)
}

fn index_definition(
    listing: &CatalogListing,
    index: IndexId,
) -> Result<&IndexDefinition, CaseRefusal> {
    listing
        .indexes
        .iter()
        .find(|item| item.id == index && !item.tombstone)
        .ok_or(CaseRefusal::OutOfScope)
}

fn scoped_sources<'a>(
    listing: &'a CatalogListing,
    resolved: &ResolvedSelection,
    project: QueryProjectId,
    index: IndexId,
    case: &CaseSelection,
) -> Result<(&'a CatalogSource, &'a CatalogSource), CaseRefusal> {
    if case.project_id != project || case.fixture.index_id != index {
        return Err(CaseRefusal::OutOfScope);
    }
    let build_root = source(
        listing,
        resolved,
        project,
        index,
        case.build.source_root_id,
        &case.build.relative_path,
    )?;
    let fixture_root = source(
        listing,
        resolved,
        project,
        index,
        case.fixture.source_root_id,
        &case.fixture.source_relative_path,
    )?;
    Ok((build_root, fixture_root))
}

#[cfg(windows)]
pub(super) fn checked_inputs(
    listing: &CatalogListing,
    resolved: &ResolvedSelection,
    project: QueryProjectId,
    index: IndexId,
    case: &CaseSelection,
) -> Result<CheckedInputs, CaseRefusal> {
    let (build_root, fixture_root) = scoped_sources(listing, resolved, project, index, case)?;
    if !cfg!(windows) {
        return Err(CaseRefusal::CustodyUnavailable);
    }
    let build_path = Path::new(&build_root.canonical_path).join(&case.build.relative_path);
    let build = PinnedInput::open(&build_path, true).map_err(|error| match not_found(&error) {
        true => CaseRefusal::BuildMismatch,
        false => CaseRefusal::CustodyUnavailable,
    })?;
    if build
        .sha256(CASE_BUILD_LIMIT)
        .map_err(|_| CaseRefusal::CustodyUnavailable)?
        != case.build.artifact_sha256
    {
        return Err(CaseRefusal::BuildMismatch);
    }
    let fixture_path =
        Path::new(&fixture_root.canonical_path).join(&case.fixture.source_relative_path);
    let fixture =
        PinnedInput::open(&fixture_path, false).map_err(|error| match not_found(&error) {
            true => CaseRefusal::FixtureChanged,
            false => CaseRefusal::CustodyUnavailable,
        })?;
    if Some(
        fixture
            .sha256(CASE_FIXTURE_LIMIT)
            .map_err(|_| CaseRefusal::CustodyUnavailable)?,
    ) != case.fixture.content_sha256
    {
        return Err(CaseRefusal::FixtureChanged);
    }
    let backing = &index_definition(listing, index)?.backing;
    let publication = DispositionPublication::open(backing).map_err(|_| CaseRefusal::Stale)?;
    let virtual_path = if fixture_root.owner {
        case.fixture.source_relative_path.clone()
    } else {
        let alias = fixture_root
            .aliases
            .first()
            .ok_or(CaseRefusal::OutOfScope)?;
        format!("@{alias}/{}", case.fixture.source_relative_path)
    };
    let status = publication
        .check(&virtual_path, &fixture_root.canonical_path, &case.fixture)
        .map_err(|reason| match reason {
            CitationUnavailable::OutOfScope => CaseRefusal::OutOfScope,
            CitationUnavailable::Missing => CaseRefusal::FixtureChanged,
            _ => CaseRefusal::Stale,
        })?;
    if status != SnapshotStatus::Current {
        return Err(CaseRefusal::Stale);
    }
    Ok(CheckedInputs {
        build_path,
        fixture_path,
        build,
        fixture,
        _publication: publication,
    })
}

fn not_found(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound)
    })
}

pub(super) fn read_run(
    repo: &RecordRepository,
    owner: &RecordScope,
    run: WorkbenchId,
) -> Result<(TrailEvent, CaseWitness), CaseRefusal> {
    let Lookup::Found(row) = repo
        .read_event(owner, run)
        .map_err(|_| CaseRefusal::OutputNotFromRun)?
    else {
        return Err(CaseRefusal::NoWitnessedRun);
    };
    let Observation::CaseWitness(witness) = &row.event else {
        return Err(CaseRefusal::NoWitnessedRun);
    };
    Ok((row.clone(), witness.as_ref().clone()))
}

pub(super) struct Qualification<'a> {
    pub control: &'a Path,
    pub listing: &'a CatalogListing,
    pub resolved: &'a ResolvedSelection,
    pub project: QueryProjectId,
    pub index: IndexId,
}

impl Qualification<'_> {
    pub fn admit(&self, case: &CaseSelection) -> Result<(), CaseRefusal> {
        scoped_sources(self.listing, self.resolved, self.project, self.index, case).map(drop)
    }

    pub fn check(
        &self,
        run: WorkbenchId,
        witness: &CaseWitness,
        requested: &CaseSelection,
    ) -> Result<QualifiedCase, CaseRefusal> {
        let witnessed = witness.selection();
        self.admit(&witnessed)?;
        if witness.build != requested.build {
            return Err(CaseRefusal::BuildMismatch);
        }
        if witness.fixture.source_root_id != requested.fixture.source_root_id
            || witness.fixture.source_relative_path != requested.fixture.source_relative_path
            || witness.fixture.content_sha256 != requested.fixture.content_sha256
        {
            return Err(CaseRefusal::FixtureChanged);
        }
        if witness.fixture.publication != requested.fixture.publication {
            return Err(CaseRefusal::Stale);
        }
        if witness.fixture.lines != requested.fixture.lines {
            return Err(CaseRefusal::FixtureChanged);
        }
        if witness.format != requested.format {
            return Err(CaseRefusal::FormatMismatch);
        }
        if witnessed.assertions != requested.assertions {
            return Err(CaseRefusal::AssertionsMismatch);
        }
        witness
            .validate(run, self.index)
            .map_err(|_| CaseRefusal::OutputNotFromRun)?;
        let output = output(self.control, run)?;
        if Sha256Digest::from_bytes(Sha256::digest(&output.bytes).into())
            != witness.output.content_sha256
        {
            return Err(CaseRefusal::OutputNotFromRun);
        }
        if witness
            .assertions
            .iter()
            .any(|a| a.outcome != AssertionOutcome::Passed)
        {
            return Err(CaseRefusal::AssertionFailed);
        }
        Ok(QualifiedCase {
            fixture_status: self.fixture_status(&witnessed)?,
            _output: output,
        })
    }

    fn fixture_status(&self, case: &CaseSelection) -> Result<SnapshotStatus, CaseRefusal> {
        let (_, root) =
            scoped_sources(self.listing, self.resolved, self.project, self.index, case)?;
        let path = Path::new(&root.canonical_path).join(&case.fixture.source_relative_path);
        let file = match PinnedInput::open(&path, false) {
            Ok(file) => file,
            Err(error) if not_found(&error) => return Ok(SnapshotStatus::Changed),
            Err(_) => return Ok(SnapshotStatus::CouldNotVerify),
        };
        match file.sha256(CASE_FIXTURE_LIMIT) {
            Ok(digest) if Some(digest) == case.fixture.content_sha256 => {}
            Ok(_) => return Ok(SnapshotStatus::Changed),
            Err(_) => return Ok(SnapshotStatus::CouldNotVerify),
        }
        let backing = &index_definition(self.listing, self.index)?.backing;
        let (root, virtual_path) =
            DispositionPublication::locate(backing, std::iter::once(root), &case.fixture)
                .map_err(|_| CaseRefusal::OutOfScope)?;
        let Ok(publication) = DispositionPublication::open(backing) else {
            return Ok(SnapshotStatus::CouldNotVerify);
        };
        match publication.check(&virtual_path, root, &case.fixture) {
            Ok(status) => Ok(status),
            Err(CitationUnavailable::OutOfScope) => Err(CaseRefusal::OutOfScope),
            Err(_) => Ok(SnapshotStatus::CouldNotVerify),
        }
    }
}

pub(super) struct QualifiedCase {
    fixture_status: SnapshotStatus,
    _output: HeldOutput,
}

impl QualifiedCase {
    pub fn fixture_warning(&self) -> Option<SnapshotStatus> {
        (self.fixture_status != SnapshotStatus::Current).then_some(self.fixture_status)
    }
}

pub(super) struct HeldOutput {
    _directory: airk_process::directory::OpenedDirectory,
    _file: std::fs::File,
    pub bytes: Vec<u8>,
}

pub(super) fn output(control: &Path, run: WorkbenchId) -> Result<HeldOutput, CaseRefusal> {
    let result = (|| -> anyhow::Result<_> {
        let directory = open_run_dir(control, run)?;
        let file = directory.open_regular_file(OsStr::new(DOCUMENT))?;
        require_private_metadata_handle(&file)?;
        let bytes = bounded_bytes(&file, CASE_OUTPUT_LIMIT)?;
        Ok(HeldOutput {
            _directory: directory,
            _file: file,
            bytes,
        })
    })();
    result.map_err(|_| CaseRefusal::OutputNotFromRun)
}
