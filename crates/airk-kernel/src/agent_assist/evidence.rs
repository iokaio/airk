// SPDX-License-Identifier: Apache-2.0
//! One member of an evidence read (`airk.agent.find/2` and `read`, read
//! contract section 5). The session holds the member's authorized base; the
//! request's own selection is compiled against the same publication and only
//! narrows it.
//!
//! Evidence outside the selection never changes what a caller sees: no row,
//! count, order, bound, gap or freshness. It may cost time. A member reports
//! an exact total and a stable prefix only when its search (`search.rs`)
//! finished; the service issues a page token only then.
use super::document::{ReadForm, read_form};
use crate::{
    Kernel,
    project_profile::{ProfileSource, longest_state, overview_member},
};
use airk_core::{
    Artifact, DocumentLocation, Fact,
    agent_assist::{
        document::DocumentRequest,
        tools::{AgentToolError, AgentToolErrorCode},
    },
    evidence_read::{
        CitedFileState, CodeRead, DEFAULT_READ_LINES, EnclosingDefinition, EvidenceMember,
        EvidenceMemberPage, EvidenceMemberReply, EvidenceRefused, LineSpan,
        MAX_MEMBER_PAYLOAD_BYTES, MAX_READ_LINES, MemberOperation, MemberOutput, OUTLINE_PAGE,
        OutlineRead, ReadOutput,
    },
    evidence_reference::reference_to,
    evidence_report::{ContentStaleness, CoverageGap, EvidenceCitation},
    identity::{RevisionToken, Sha256Digest},
    in_use_files::InUseFiles,
    index_catalog::SourceRootId,
    index_freshness::FolderFreshness,
    location_selection::Location,
    location_tree::{TreeRoot, indexed_spelling as own_spelling, split},
    omitted_files::OmittedFiles,
    project_profile::CitedSource,
    read_scope::ReadAudience,
    repository_boundaries::SourceBoundaries,
    scoped_reads::{CompiledReadScope, ScopeReadRefused},
    service::ProjectBinding,
    verification::SourceCheckState,
};
use airk_ingest::remembered_folders::RememberedFolders;
use airk_store::current::{CurrentRead, postings::Lookup};
use anyhow::{Result, ensure};
use search::{Bounds, Search};
use std::{collections::BTreeSet, path::Path, sync::Arc, time::Instant};

mod cited;
#[cfg(test)]
mod fixture;
mod generated;
mod map;
mod outline;
mod oversized;
mod search;

/// Why a line read was refused as `invalid_arguments`: its first line lies
/// after the last line of the indexed file.
#[derive(Debug)]
struct PastLastLine {
    total_lines: usize,
}

impl std::fmt::Display for PastLastLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the read starts after the last of {} indexed lines",
            self.total_lines
        )
    }
}

/// A member's named gaps use at most this part of its payload, so its results
/// always have room beside them.
const NAMED_GAP_SHARE: u64 = 4;
/// What the anonymous gaps and the frame of the output add to a payload.
const PAYLOAD_FRAME_BYTES: u64 = 512;
/// The longest matched text one result carries.
const MAX_TEXT_BYTES: usize = 240;
/// Files one member checks live for an overview: two for each claim of a page
/// that shows every section.
const MAX_OVERVIEW_CHECKED_FILES: usize = 576;
/// The bytes those checks may hash.
const MAX_OVERVIEW_CHECKED_BYTES: u64 = 64 * 1024 * 1024;
/// Bytes of one live file hashed.
const MAX_FILE_CHECK_BYTES: u64 = 4 * 1024 * 1024;

/// Whether a read must stop now. Tests give one that counts its calls.
type Stopped = Arc<dyn Fn() -> bool + Send + Sync>;

fn past(deadline: Instant) -> Stopped {
    Arc::new(move || Instant::now() >= deadline)
}

/// What a search could not finish. Any cut means the member
/// has neither an exact total nor a stable prefix.
#[derive(Default)]
struct Cut {
    size: bool,
    time: bool,
}

impl Cut {
    fn any(&self) -> bool {
        self.size || self.time
    }
}

impl Kernel {
    /// One member of an evidence read under this session's frozen authority.
    pub fn scoped_evidence_member(
        &self,
        project: ProjectBinding,
        member: &EvidenceMember,
        deadline: Instant,
    ) -> Result<EvidenceMemberReply> {
        ensure!(self.scoped_read_fingerprint()?.is_some(), ScopeReadRefused);
        let selected = self.refresh_service_snapshot()?.for_scoped_read_request()?;
        if selected.current_scope()?.is_none() {
            return Ok(EvidenceMemberReply::Unpublished);
        }
        let read = selected.current_reader()?;
        let evaluated = crate::current::runtime::envelope(&read)?.token;
        match selected.evidence_member(&read, evaluated, project, member, deadline) {
            Ok(page) => Ok(EvidenceMemberReply::Page(Box::new(page))),
            Err(error) => {
                if let Some(code) = error.downcast_ref::<EvidenceRefused>() {
                    return Ok(EvidenceMemberReply::Refused {
                        code: *code,
                        evaluated,
                        total_lines: error
                            .downcast_ref::<PastLastLine>()
                            .map(|past| past.total_lines as u64),
                    });
                }
                match error
                    .downcast_ref::<AgentToolError>()
                    .map(|error| error.code)
                {
                    // Outside the selection and absent look alike.
                    Some(AgentToolErrorCode::ScopeRefused | AgentToolErrorCode::NotIndexed) => {
                        Ok(EvidenceMemberReply::Refused {
                            code: EvidenceRefused::LocationNotFound,
                            evaluated,
                            total_lines: None,
                        })
                    }
                    Some(AgentToolErrorCode::InvalidInput) => Ok(EvidenceMemberReply::Refused {
                        code: EvidenceRefused::InvalidArguments,
                        evaluated,
                        total_lines: None,
                    }),
                    Some(code) => Ok(EvidenceMemberReply::DocumentRefused {
                        code,
                        evaluated,
                        known: code != AgentToolErrorCode::UnsupportedFormat
                            || left_out(member, read.source_policy_withholds(), |root| {
                                read.omitted_files_in(root)
                            })?,
                    }),
                    None => Err(error),
                }
            }
        }
    }

    fn evidence_member(
        &self,
        read: &Arc<CurrentRead>,
        revision: RevisionToken,
        project: ProjectBinding,
        member: &EvidenceMember,
        deadline: Instant,
    ) -> Result<EvidenceMemberPage> {
        ensure!(
            self.scoped_index_id() == Some(member.index_id)
                && member.selection.index_id == member.index_id
                // Only an agent has denials.
                && (member.audience == ReadAudience::Agent
                    || member.selection.withheld.is_empty()),
            ScopeReadRefused
        );
        // What the text alone refuses comes before any fact of the folder.
        if let MemberOperation::Search { input, .. } = &member.operation {
            input.check_terms()?;
        }
        let clock = deadline;
        let stopped = past(deadline);
        // The session names the admitted roots of this member, which may be
        // fewer than the folder has. Each must be registered with exactly the
        // aliases this publication spells, and the complete roster still
        // interprets every typed path.
        let projection = self.scoped_source_projection(project, revision)?;
        let admitted: BTreeSet<SourceRootId> = self
            .scoped_sources()
            .ok_or(ScopeReadRefused)?
            .iter()
            .map(|source| source.source_root_id)
            .collect();
        ensure!(
            projection.sources.len() == admitted.len()
                && projection.sources.iter().all(|source| {
                    admitted.contains(&source.source_root_id)
                        && member.roots.iter().any(|root| {
                            root.source_root_id == source.source_root_id
                                && root.aliases.len() == source.aliases.len()
                                && root
                                    .aliases
                                    .iter()
                                    .all(|alias| source.aliases.contains(alias))
                        })
                }),
            ScopeReadRefused
        );
        // Every typed location, exclusions included, holds a published path
        // of the authorized base before the request's exclusions apply.
        for at in member.included.iter().chain(&member.excluded) {
            ensure!(
                published(read, &member.roots, None, at, &stopped)?,
                oversized::refusal(read, member, at.source_root_id, &at.path)?
            );
        }
        if !member.repositories.is_empty() {
            let boundaries = read.source_boundaries()?;
            for at in &member.repositories {
                repository(boundaries.get(&at.source_root_id), &at.path)?;
            }
        }
        let (narrowed, uncertain) = self.scoped_narrowing(read, &member.selection)?;
        // Why a path that this read may not open is refused.
        let refused = |path: &str| -> Result<EvidenceRefused> {
            let (root, relative) =
                split(&member.roots, path).ok_or(EvidenceRefused::LocationNotFound)?;
            oversized::refusal(read, member, root.source_root_id, relative)
        };
        let mut gaps = permitted_gaps(&member.roots, uncertain, |directory| {
            read.accepts_directory(directory)
        });
        if read.reconciliation()?.is_none() {
            gaps.insert(CoverageGap::ScanIncomplete {
                index_id: member.index_id,
            });
        }
        // These answer for the whole selection.
        let discovers = matches!(
            member.operation,
            MemberOperation::Search { .. } | MemberOperation::Overview(_) | MemberOperation::Map(_)
        );
        let left_out = if discovers {
            unsupported(
                member,
                read.source_policy_withholds(),
                |path| read.accepts_path(path) && narrowed.allows_path(path),
                |root| read.omitted_files_in(root),
            )?
        } else {
            None
        };
        let oversized = if discovers {
            oversized::gap(member, &read.left_out_for_size()?, |path| {
                narrowed.allows_path(path)
            })
        } else {
            None
        };
        let older = read.examinations_are_older()?;
        let generated = if discovers {
            let left_out = generated::LeftOut {
                on: self.may_leave_out_generated_files(read)?,
                older,
                judged: &|| read.generated_files(),
            };
            generated::gap(
                member,
                &self.scoped_base()?,
                read.source_policy_withholds(),
                &left_out,
                |path| read.accepts_path(path) && narrowed.allows_path(path),
            )?
        } else {
            None
        };
        let omits = left_out.is_some() || oversized.is_some() || generated.is_some();
        gaps.extend(left_out);
        gaps.extend(oversized);
        gaps.extend(generated);
        if discovers {
            gaps.extend(files_in_use_gap(
                member,
                read.source_policy_withholds(),
                older,
                |path| read.accepts_path(path) && narrowed.allows_path(path),
                |root| read.in_use_files_in(root),
            )?);
            gaps.extend(skipped_links_gap(
                member,
                read.source_policy_withholds(),
                older,
                |path| read.accepts_path(path) && narrowed.allows_path(path),
                |root| read.skipped_links_in(root),
            )?);
        }
        let payload = match &member.operation {
            MemberOperation::Read { payload_bytes, .. }
            | MemberOperation::Outline { payload_bytes, .. } => {
                (*payload_bytes).min(MAX_MEMBER_PAYLOAD_BYTES)
            }
            _ => MAX_MEMBER_PAYLOAD_BYTES,
        };
        let mut gaps = CoverageGap::fitted(gaps, payload / NAMED_GAP_SHARE);
        // What the output may use of the payload.
        let reserved = json_bytes(&gaps)? + PAYLOAD_FRAME_BYTES;
        let left = payload.saturating_sub(reserved);
        // The stored check speaks for a finished refresh only while it is of
        // that very job and this publication. A lookup that fails proves
        // nothing, so freshness is then derived as for any other read.
        let receipt = member
            .refresh
            .filter(|refresh| refresh.publication == revision)
            .and_then(|refresh| {
                self.refresh_receipt(refresh.attempt(), revision)
                    .unwrap_or_default()
            });
        let freshness = match &receipt {
            Some(receipt) => self.freshness_after_refresh(receipt),
            None => self.read_freshness(Some(read), Some(revision), None),
        }
        .for_evidence_reply();
        let output = match &member.operation {
            MemberOperation::Search { input, depth } => {
                // What was found by then still has time to reach the caller.
                let stop = crate::location_tree::stop(Instant::now(), deadline);
                let mut search = Search::new(
                    self,
                    read,
                    member,
                    &narrowed,
                    input,
                    Bounds::service(),
                    stop,
                    past(stop),
                );
                let found = search.run(revision, *depth as usize, reserved)?;
                if search.cut.time {
                    gaps.push(CoverageGap::TimeBudget {});
                } else if search.cut.size {
                    gaps.push(CoverageGap::SizeBudget {});
                }
                MemberOutput::Search(found)
            }
            MemberOperation::Read {
                request,
                lines,
                binding,
                payload_bytes: _,
                cited,
            } => {
                let bytes = usize::try_from(left)?;
                let document = || {
                    self.document_from(read, request, *binding, bytes, deadline, &|stop| {
                        Instant::now() >= stop
                    })
                };
                ensure!(
                    read.accepts_path(&request.path) && narrowed.allows_path(&request.path),
                    refused(&request.path)?
                );
                let Some(compact) = read.artifact(&request.path)? else {
                    ensure!(cited.is_none(), EvidenceRefused::ReferenceNotFound);
                    // Inside the selection, T10 tells a format it cannot
                    // index from a path that is not indexed; both answers
                    // keep their typed codes.
                    return Err(match document() {
                        Err(error) => error,
                        Ok(_) => EvidenceRefused::LocationNotFound.into(),
                    });
                };
                ensure!(
                    member.audience != ReadAudience::Agent || payload > 0,
                    EvidenceRefused::InvalidArguments
                );
                let mut lines = *lines;
                let mut passage = None;
                if let Some(cited) = cited {
                    ensure!(
                        digest(&compact.content_hash)? == cited.content_hash,
                        EvidenceRefused::ReferenceChanged
                    );
                    passage = match &cited.location {
                        DocumentLocation::Lines { start, end } => Some((*start, *end)),
                        DocumentLocation::Mapped { .. } => {
                            Some(self.mapped_lines(read, &request.path, &cited.location)?)
                        }
                        _ => None,
                    };
                    if let Some((start, end)) = passage {
                        lines = Some(LineSpan {
                            start,
                            end: end.min(start.saturating_add(MAX_READ_LINES - 1)),
                        });
                    }
                }
                let by_lines = match read_form(&compact.language) {
                    ReadForm::Code => true,
                    ReadForm::TextDocument => lines.is_some(),
                    ReadForm::PackagedDocument => {
                        ensure!(lines.is_none(), EvidenceRefused::InvalidArguments);
                        false
                    }
                };
                MemberOutput::Read(Box::new(if by_lines {
                    ensure!(
                        request.continuation.is_none() && !selects(request),
                        EvidenceRefused::InvalidArguments
                    );
                    ReadOutput::Code(Box::new(self.line_read(
                        read,
                        revision,
                        member,
                        &request.path,
                        (lines, passage.map(|(_, end)| end)),
                        left,
                        clock,
                        &stopped,
                    )?))
                } else {
                    ReadOutput::Document(Box::new(document()?))
                }))
            }
            MemberOperation::Locate { at, files } => {
                let mut located = Vec::with_capacity(at.len());
                for place in at {
                    located.push(if *files {
                        match own_spelling(&member.roots, place) {
                            Some(path) => holds_file(read, Some(&narrowed), &path)?,
                            None => false,
                        }
                    } else {
                        published(read, &member.roots, Some(&narrowed), place, &stopped)?
                    });
                }
                MemberOutput::Located(located)
            }
            MemberOperation::Overview(ask) => {
                // What was found by then still has time to reach the caller.
                let stop = crate::location_tree::stop(Instant::now(), deadline);
                let mut budget = (MAX_OVERVIEW_CHECKED_FILES, MAX_OVERVIEW_CHECKED_BYTES);
                let remembered = self.remembered_folders();
                let (profile, cuts) = overview_member(
                    &ProfileSource {
                        read,
                        narrowed: &narrowed,
                        deadline: stop,
                        entry_names: &super::assist().map_entry_names,
                        omits,
                        max_bytes: usize::try_from(left)?,
                    },
                    member,
                    ask,
                    &mut |path| source_check(read, &remembered, path, stop, &mut budget),
                )?;
                gaps.extend(cuts);
                MemberOutput::Overview(Box::new(profile))
            }
            MemberOperation::Map(ask) => {
                // What was found by then still has time to reach the caller.
                let stop = crate::location_tree::stop(Instant::now(), deadline);
                let mut maps = map::Maps::new(
                    self,
                    read,
                    member,
                    &narrowed,
                    revision,
                    map::Bounds::service(),
                    deadline,
                    past(stop),
                );
                let answered = maps.run(ask, left)?;
                if maps.cut.time {
                    gaps.push(CoverageGap::TimeBudget {});
                } else if maps.cut.size {
                    gaps.push(CoverageGap::SizeBudget {});
                }
                MemberOutput::Map(Box::new(answered))
            }
            MemberOperation::Outline {
                path,
                start,
                count,
                payload_bytes: _,
            } => {
                ensure!(
                    read.accepts_path(path) && narrowed.allows_path(path),
                    refused(path)?
                );
                ensure!(
                    read.artifact(path)?.is_some(),
                    super::document::absent(path)
                );
                MemberOutput::Read(Box::new(ReadOutput::Outline(Box::new(self.outline_read(
                    read,
                    revision,
                    member,
                    path,
                    (*start, *count),
                    left,
                    clock,
                    &stopped,
                )?))))
            }
            MemberOperation::CitedFile { at, content_hash } => {
                MemberOutput::CitedFile(cited::state(
                    read,
                    &self.remembered_folders(),
                    member,
                    &narrowed,
                    at,
                    *content_hash,
                    clock,
                )?)
            }
            MemberOperation::Copies { content_hash } => {
                let stop = crate::location_tree::stop(Instant::now(), deadline);
                MemberOutput::Copies(cited::copies(
                    read,
                    &self.remembered_folders(),
                    member,
                    &narrowed,
                    *content_hash,
                    cited::Sought::service(),
                    clock,
                    &past(stop),
                )?)
            }
        };
        // A narrowed read reports only what the selection may know of the
        // folder, and a changed or missing file it checked means the folder
        // is not current in this reply (row 6). One file is a narrowed read,
        // and so is any read that a permanent policy restricts.
        let now = crate::unix_ms();
        let roots: Vec<SourceRootId> = member
            .roots
            .iter()
            .map(|root| root.source_root_id)
            .collect();
        // Why the folder's last attempt failed belongs to its status alone.
        let mut freshness = FolderFreshness {
            failure: None,
            ..freshness
        };
        if !discovers || !member.selection.whole_folder(&roots) || read.source_policy_withholds() {
            freshness = freshness.narrowed(now);
        }
        if output_contradicts(&output) {
            freshness = freshness.contradicted(now);
        }
        let output_in_use = match &output {
            MemberOutput::Read(read_out) => match read_out.as_ref() {
                ReadOutput::Code(code) => {
                    code.staleness == Some(ContentStaleness::FileInUse)
                        || code.verification == SourceCheckState::FileInUse
                }
                ReadOutput::Document(doc) => doc.staleness == Some(ContentStaleness::FileInUse),
                ReadOutput::Outline(outline) => {
                    outline.staleness == Some(ContentStaleness::FileInUse)
                        || outline.verification == SourceCheckState::FileInUse
                }
            },
            MemberOutput::Search(found) => {
                found
                    .verification
                    .iter()
                    .any(|source| source.check == SourceCheckState::FileInUse)
                    || found
                        .hits
                        .iter()
                        .any(|hit| hit.result.staleness == Some(ContentStaleness::FileInUse))
            }
            MemberOutput::Overview(profile) => profile
                .verification
                .iter()
                .any(|source| source.check == SourceCheckState::FileInUse),
            MemberOutput::Map(answered) => answered
                .verification
                .iter()
                .any(|source| source.check == SourceCheckState::FileInUse),
            MemberOutput::Located(_) | MemberOutput::CitedFile(_) | MemberOutput::Copies(_) => {
                false
            }
        };
        if output_in_use
            && !gaps
                .iter()
                .any(|gap| matches!(gap, CoverageGap::FilesInUse { index_id, .. } if *index_id == member.index_id))
        {
            let count = (matches!(output, MemberOutput::Read(_))
                && member.audience == ReadAudience::Owner)
                .then_some(1);
            gaps.push(CoverageGap::FilesInUse {
                index_id: member.index_id,
                files: count,
                stale_files: count,
            });
        }
        gaps.sort();
        gaps.dedup();
        // The parts were fitted one by one; this is the reply as it is sent.
        ensure!(
            !matches!(output, MemberOutput::Read(_))
                || json_bytes(&output)? + json_bytes(&gaps)? <= payload,
            EvidenceRefused::InvalidArguments
        );
        // Every result came from this one publication.
        ensure!(
            crate::current::runtime::envelope(read)?.token == revision,
            EvidenceRefused::StaleContinuation
        );
        Ok(EvidenceMemberPage {
            revision,
            freshness,
            gaps,
            output,
        })
    }

    /// The lines of the passage that has this original locator.
    fn mapped_lines(
        &self,
        read: &CurrentRead,
        path: &str,
        location: &DocumentLocation,
    ) -> Result<(usize, usize)> {
        let artifact = self.current_artifact(read, path, false)?;
        let lines = |start: usize, end: usize| (start, end.max(start));
        let chunk = artifact
            .chunks
            .iter()
            .find(|chunk| chunk.location == *location)
            .map(|chunk| lines(chunk.start_line, chunk.end_line));
        let fact = || {
            artifact
                .facts
                .iter()
                .find(|fact| fact.location == *location)
                .map(|fact| lines(fact.start_line, fact.end_line))
        };
        chunk
            .or_else(fact)
            .ok_or_else(|| EvidenceRefused::ReferenceNotFound.into())
    }

    /// One page of the outline of one indexed file, as many entries as fit
    /// `max_bytes`, with the file's live check.
    #[allow(clippy::too_many_arguments)]
    fn outline_read(
        &self,
        read: &CurrentRead,
        revision: RevisionToken,
        member: &EvidenceMember,
        path: &str,
        (start, count): (u32, u32),
        max_bytes: u64,
        deadline: Instant,
        stopped: &Stopped,
    ) -> Result<OutlineRead> {
        let (root, relative) =
            split(&member.roots, path).ok_or(EvidenceRefused::LocationNotFound)?;
        let at = Location {
            index_id: member.index_id,
            source_root_id: root.source_root_id,
            path: relative.into(),
        };
        let artifact = self.current_artifact(read, path, false)?;
        let (entries, total) = outline::outline(
            &artifact,
            read_form(&artifact.language) != ReadForm::Code,
            &at,
            revision,
            start as usize,
            count.min(OUTLINE_PAGE) as usize,
            stopped,
        )?;
        let mut page = OutlineRead {
            path: path.to_owned(),
            language: artifact.language.clone(),
            revision,
            content_hash: digest(&artifact.content_hash)?,
            entries: Vec::new(),
            total,
            verification: longest_state()?,
            staleness: Some(ContentStaleness::FileInUse),
            at,
        };
        let mut left = max_bytes
            .checked_sub(json_bytes(&page)?)
            .ok_or(EvidenceRefused::InvalidArguments)?;
        let wanted = entries.len();
        for entry in entries {
            let size = json_bytes(&entry)? + 1;
            if size > left {
                break;
            }
            left -= size;
            page.entries.push(entry);
        }
        let state = source_check(
            read,
            &self.remembered_folders(),
            path,
            deadline,
            &mut (1, MAX_FILE_CHECK_BYTES),
        );
        page.verification = state;
        page.staleness = file_staleness(read, member, path, Some(state))?;
        // A page that shows nothing of what is there would never end.
        ensure!(
            !page.entries.is_empty() || wanted == 0,
            EvidenceRefused::InvalidArguments
        );
        Ok(page)
    }

    /// Complete lines of one indexed text file from the pinned publication,
    /// as many as fit `max_bytes` of serialized output, with the file's live
    /// check. Without room for one line the read is refused. `cited_end` is the
    /// last line of a cited passage, which may be longer than one read.
    #[allow(clippy::too_many_arguments)]
    fn line_read(
        &self,
        read: &CurrentRead,
        revision: RevisionToken,
        member: &EvidenceMember,
        path: &str,
        (lines, cited_end): (Option<LineSpan>, Option<usize>),
        max_bytes: u64,
        deadline: Instant,
        stopped: &Stopped,
    ) -> Result<CodeRead> {
        let (root, relative) =
            split(&member.roots, path).ok_or(EvidenceRefused::LocationNotFound)?;
        let asked = lines.unwrap_or(LineSpan {
            start: 1,
            end: DEFAULT_READ_LINES,
        });
        ensure!(asked.validate(), EvidenceRefused::InvalidArguments);
        let source = self.current_code_lines(read, path, asked.start..=asked.end, &|| stopped())?;
        let total_lines = source.total;
        // The indexed content is the cited one, so a passage outside it was
        // never cited.
        ensure!(
            cited_end.is_none_or(|end| end <= total_lines.max(1)),
            EvidenceRefused::ReferenceNotFound
        );
        if asked.start > total_lines.max(1) {
            // The reader may read this file, so the refusal can say how long it is.
            return Err(anyhow::Error::new(EvidenceRefused::InvalidArguments)
                .context(PastLastLine { total_lines }));
        }
        let at = Location {
            index_id: member.index_id,
            source_root_id: root.source_root_id,
            path: relative.into(),
        };
        let content_hash = digest(&source.content_hash)?;
        let native = source.lines.first().and_then(|line| line.native.clone());
        let cited = |span: LineSpan| {
            EvidenceCitation::new(
                at.clone(),
                revision,
                content_hash,
                native.clone().unwrap_or(DocumentLocation::Lines {
                    start: span.start,
                    end: span.end,
                }),
                None,
            )
        };
        let end = (cited_end.unwrap_or(asked.end))
            .min(total_lines)
            .max(asked.start);
        let widest = LineSpan {
            start: asked.start,
            end,
        };
        let mut code = CodeRead {
            citation: cited(widest)?,
            verification: longest_state()?,
            staleness: Some(ContentStaleness::FileInUse),
            at: at.clone(),
            path: path.to_owned(),
            language: source.language.clone(),
            lines: widest,
            total_lines,
            truncated: false,
            text: String::new(),
            reference: None,
        };
        code.reference = reference_to(&code.citation);
        // Neither the numbers of a shorter span nor `true` is longer than what
        // is measured here, nor is any state of the check, so what the file
        // says now changes no line. A reply without text has to fit as well.
        let mut left = max_bytes
            .checked_sub(json_bytes(&code)?)
            .ok_or(EvidenceRefused::InvalidArguments)?;
        let mut delivered = 0;
        for line in &source.lines {
            ensure!(!stopped(), "the code read ran out of time");
            // One reply has one citation, so a new native locator starts the
            // next reply.
            if line.native != native {
                break;
            }
            let joint = if delivered == 0 { "" } else { "\n" };
            let size = json_bytes(&format!("{joint}{}", line.text))? - 2;
            if size > left {
                break;
            }
            left -= size;
            code.text.push_str(joint);
            code.text.push_str(&line.text);
            delivered += 1;
        }
        ensure!(
            delivered > 0 || total_lines == 0,
            EvidenceRefused::InvalidArguments
        );
        code.lines.end = asked.start + delivered.max(1) - 1;
        code.truncated = code.lines.end < end;
        code.citation = cited(code.lines)?;
        code.reference = reference_to(&code.citation);
        let state = source_check(
            read,
            &self.remembered_folders(),
            path,
            deadline,
            &mut (1, MAX_FILE_CHECK_BYTES),
        );
        code.verification = state;
        code.staleness = file_staleness(read, member, path, Some(state))?;
        Ok(code)
    }
}

/// The size of a value on the wire.
fn json_bytes(value: &impl serde::Serialize) -> Result<u64> {
    struct Count(u64);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len() as u64;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    serde_json::to_writer(&mut count, value)?;
    Ok(count.0)
}

/// A roster names directories, so each name must pass the permanent policy
/// that every published path passes. The one anonymous gap stands for all the
/// names that do not.
fn permitted_gaps(
    roots: &[TreeRoot],
    uncertain: Vec<CoverageGap>,
    accepts: impl Fn(&str) -> bool,
) -> BTreeSet<CoverageGap> {
    uncertain
        .into_iter()
        .map(|gap| {
            let hidden = match &gap {
                CoverageGap::RepositoryUncertain { at } => {
                    own_spelling(roots, at).is_none_or(|spelled| {
                        !accepts(if spelled.is_empty() { "." } else { &spelled })
                    })
                }
                _ => false,
            };
            if hidden {
                CoverageGap::Restricted {}
            } else {
                gap
            }
        })
        .collect()
}

/// Files that indexing left out of this selection because of their format, as
/// the last complete scan recorded them in `roster`. A root that no scan
/// examined says nothing here: its freshness is then unknown.
///
/// The roster samples paths over the whole root, so what it holds of the
/// readable part also depends on the files a reader may not read. Where any
/// are withheld from an agent, by a denial or by the permanent policy
/// (`restricts`), the roster is not opened: the gap is always there and says
/// only that some may exist.
fn unsupported(
    member: &EvidenceMember,
    restricts: bool,
    admits: impl Fn(&str) -> bool,
    mut roster: impl FnMut(SourceRootId) -> Result<Option<OmittedFiles>>,
) -> Result<Option<CoverageGap>> {
    let selection = &member.selection;
    let gap = |files| {
        Some(CoverageGap::UnsupportedFormat {
            index_id: member.index_id,
            files,
        })
    };
    let selected = || {
        member.roots.iter().filter_map(|root| {
            let id = root.source_root_id;
            let mut arms = selection
                .arms
                .iter()
                .filter(move |arm| arm.include.at.source_root_id == id)
                .peekable();
            arms.peek().is_some().then_some((id, arms))
        })
    };
    let withheld = |id| restricts || selection.withheld.iter().any(|at| at.source_root_id == id);
    if member.audience == ReadAudience::Agent && selected().any(|(id, _)| withheld(id)) {
        return Ok(gap(None));
    }
    let mut proved = Some(0u64);
    let mut possible = false;
    for (id, mut arms) in selected() {
        let Some(files) = roster(id)? else {
            continue;
        };
        let whole = !restricts
            && !selection.exclude.iter().any(|at| at.source_root_id == id)
            && arms.any(|arm| arm.include.at.path.is_empty() && arm.include.repository.is_none());
        let count = if whole {
            Some(files.files())
        } else if files
            .formats
            .iter()
            .all(|format| format.paths.len() as u64 == format.files)
        {
            // Every file is named, so the selected ones can be counted, unless
            // one has a name that this folder's spelling cannot express.
            files
                .formats
                .iter()
                .flat_map(|format| &format.paths)
                .map(|path| {
                    let at = Location {
                        index_id: member.index_id,
                        source_root_id: id,
                        path: path.clone(),
                    };
                    own_spelling(&member.roots, &at).map(|spelled| u64::from(admits(&spelled)))
                })
                .sum()
        } else {
            None
        };
        possible |= count != Some(0);
        proved = proved
            .zip(count)
            .map(|(sum, count)| sum.saturating_add(count));
    }
    Ok(if possible { gap(proved) } else { None })
}

/// Whether this reader may be told that the last complete scan lists the exact
/// file it names as left out for its format. The read has already refused a
/// path outside what its reader may read.
///
/// The roster is a sample, so a file that an agent may not read can push out
/// one that it may. An agent is therefore told only when it reads the whole
/// folder and nothing in any root is withheld from it, by a denial or by the
/// permanent policy (`restricts`). Otherwise the roster is not opened.
fn left_out(
    member: &EvidenceMember,
    restricts: bool,
    roster: impl FnOnce(SourceRootId) -> Result<Option<OmittedFiles>>,
) -> Result<bool> {
    let path = match &member.operation {
        MemberOperation::Read {
            request,
            cited: None,
            ..
        } => &request.path,
        MemberOperation::Outline { path, .. } => path,
        _ => return Ok(false),
    };
    if member.audience == ReadAudience::Agent {
        let roots: Vec<_> = member
            .roots
            .iter()
            .map(|root| root.source_root_id)
            .collect();
        if restricts || !member.selection.whole_folder(&roots) {
            return Ok(false);
        }
    }
    let Some((root, relative)) = split(&member.roots, path) else {
        return Ok(false);
    };
    Ok(roster(root.source_root_id)?.is_some_and(|files| {
        files
            .formats
            .iter()
            .any(|format| format.paths.iter().any(|path| path == relative))
    }))
}

fn selects(request: &DocumentRequest) -> bool {
    request.section.is_some()
        || request.slide.is_some()
        || request.block.is_some()
        || request.table.is_some()
        || request.row.is_some()
        || request.sheet.is_some()
        || request.range.is_some()
        || request.header.is_some()
        || request.phrase.is_some()
}

/// The cells of a worksheet row that hold the match, as one cell or one
/// range within that row, when the indexed row records their addresses.
fn worksheet_cells(
    artifact: &Artifact,
    location: &DocumentLocation,
    holds: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let DocumentLocation::WorksheetRow { .. } = location else {
        return None;
    };
    let table = artifact
        .facts
        .iter()
        .filter(|fact| fact.location == *location)
        .find_map(|fact| fact.document.as_ref()?.table.as_ref())?;
    let matched: Vec<_> = table
        .cells
        .iter()
        .filter(|cell| holds(&cell.value))
        .filter_map(|cell| Some((cell.column, cell.address.as_deref()?)))
        .collect();
    let first = matched.iter().min_by_key(|(column, _)| *column)?;
    let last = matched.iter().max_by_key(|(column, _)| *column)?;
    Some(if first.0 == last.0 {
        first.1.to_owned()
    } else {
        format!("{}:{}", first.1, last.1)
    })
}

/// Whether a live check in this output found an indexed file changed or gone.
fn output_contradicts(output: &MemberOutput) -> bool {
    let changed = |state: SourceCheckState| {
        matches!(
            state,
            SourceCheckState::Mismatch
                | SourceCheckState::Missing
                | SourceCheckState::ChangedDuringCheck
        )
    };
    let any = |sources: &[CitedSource]| sources.iter().any(|source| changed(source.check));
    match output {
        MemberOutput::Search(found) => any(&found.verification),
        MemberOutput::Map(answered) => any(&answered.verification),
        MemberOutput::Read(read) => match read.as_ref() {
            ReadOutput::Code(code) => changed(code.verification),
            // A document whose saved source does not match is refused.
            ReadOutput::Document(_) => false,
            ReadOutput::Outline(outline) => changed(outline.verification),
        },
        MemberOutput::Located(_) => false,
        MemberOutput::Overview(profile) => any(&profile.verification),
        MemberOutput::CitedFile(state) => {
            matches!(state, CitedFileState::Changed | CitedFileState::Gone)
        }
        MemberOutput::Copies(found) => found.contradicted,
    }
}

/// Files that another program held during the last complete scan, for this
/// selection. When anything is withheld from an agent (by a denial or by the
/// permanent policy), only listed names that the agent may see are checked; a
/// cut list is never a signal, and no count is disclosed. An `older` list comes
/// from a scan with other exclusions. It shows only that such files may exist, so
/// its names are checked against the present ones and it gives no count.
fn files_in_use_gap(
    member: &EvidenceMember,
    restricts: bool,
    older: bool,
    admits: impl Fn(&str) -> bool,
    mut roster: impl FnMut(SourceRootId) -> Result<Option<InUseFiles>>,
) -> Result<Option<CoverageGap>> {
    let selection = &member.selection;
    let selected = || {
        member.roots.iter().filter_map(|root| {
            let id = root.source_root_id;
            let mut arms = selection
                .arms
                .iter()
                .filter(move |arm| arm.include.at.source_root_id == id)
                .peekable();
            arms.peek().is_some().then_some((id, arms))
        })
    };
    let withheld = |id| restricts || selection.withheld.iter().any(|at| at.source_root_id == id);
    if member.audience == ReadAudience::Agent && selected().any(|(id, _)| withheld(id)) {
        for (id, _) in selected() {
            let Some(files) = roster(id)? else {
                continue;
            };
            if files.entries.iter().any(|entry| {
                let at = Location {
                    index_id: member.index_id,
                    source_root_id: id,
                    path: entry.path.clone(),
                };
                own_spelling(&member.roots, &at).is_some_and(|spelled| admits(&spelled))
            }) {
                return Ok(Some(CoverageGap::FilesInUse {
                    index_id: member.index_id,
                    files: None,
                    stale_files: None,
                }));
            }
        }
        return Ok(None);
    }
    let mut proved_files = Some(0u64);
    let mut proved_stale = Some(0u64);
    let mut possible = false;
    for (id, mut arms) in selected() {
        let Some(files) = roster(id)? else {
            continue;
        };
        if files.total() == 0 {
            continue;
        }
        let whole = !restricts
            && !older
            && !selection.exclude.iter().any(|at| at.source_root_id == id)
            && arms.any(|arm| arm.include.at.path.is_empty() && arm.include.repository.is_none());
        let counts = if whole {
            Some((files.total(), files.stale))
        } else if !files.is_truncated() {
            let mut total = 0u64;
            let mut stale = 0u64;
            let mut exact = true;
            for entry in &files.entries {
                let at = Location {
                    index_id: member.index_id,
                    source_root_id: id,
                    path: entry.path.clone(),
                };
                match own_spelling(&member.roots, &at) {
                    Some(spelled) if admits(&spelled) => {
                        total = total.saturating_add(1);
                        if entry.stale {
                            stale = stale.saturating_add(1);
                        }
                    }
                    Some(_) => {}
                    None => {
                        exact = false;
                        break;
                    }
                }
            }
            exact.then_some((total, stale))
        } else {
            None
        };
        possible |= counts.is_none_or(|(total, _)| total > 0);
        let counts = counts.filter(|(total, _)| !older || *total == 0);
        proved_files = proved_files
            .zip(counts)
            .map(|(sum, (total, _))| sum.saturating_add(total));
        proved_stale = proved_stale
            .zip(counts)
            .map(|(sum, (_, stale))| sum.saturating_add(stale));
    }
    Ok(if possible {
        let files = proved_files.filter(|n| *n > 0);
        Some(CoverageGap::FilesInUse {
            index_id: member.index_id,
            files,
            stale_files: files.and(proved_stale),
        })
    } else {
        None
    })
}

/// Whether a skipped link entry's stored in-folder indexed target is also
/// admitted by this reader's selection without any excluded or withheld subtree
/// underneath it. In every case of doubt, returns `false` so the link stays in
/// the gap. An `older` list proves a file at most: which files a folder still
/// has below the present exclusions is not known before the next complete scan,
/// and the missing gap would tell an agent that some are there.
fn skipped_link_target_covered(
    entry: &airk_core::skipped_links::SkippedLinkEntry,
    id: SourceRootId,
    member: &EvidenceMember,
    whole: bool,
    older: bool,
    admits: &impl Fn(&str) -> bool,
) -> bool {
    use airk_core::skipped_links::SkippedLinkKind;

    let Some(target) = entry.indexed_target.as_deref() else {
        return false;
    };
    if older && entry.kind != SkippedLinkKind::File {
        return false;
    }
    if whole {
        return true;
    }
    let selection = &member.selection;
    // A target pointing to the source root itself is covered only when the
    // whole root is selected as an unrestricted subtree (handled by `whole`).
    if target.is_empty() {
        return false;
    }
    let target_at = Location {
        index_id: member.index_id,
        source_root_id: id,
        path: target.to_owned(),
    };
    let Some(spelled) = own_spelling(&member.roots, &target_at) else {
        return false;
    };
    if !admits(&spelled) {
        return false;
    }
    // Reject if any excluded or withheld path lies at or below `target` (keeps
    // folder targets from acting as an existence oracle for withheld subtrees).
    // Saved exclusions use exact matching; denials use `withholds`, which also
    // matches alternate spellings (as in `location_resolution.rs`).
    let prefix = format!("{target}/");
    if selection
        .exclude
        .iter()
        .filter(|at| at.source_root_id == id)
        .any(|at| at.path == target || at.path.starts_with(&prefix))
        || selection
            .withheld
            .iter()
            .any(|denied| airk_core::agent_availability::withholds(&target_at, denied))
    {
        return false;
    }
    // If the link could point to a folder, require a subtree arm covering
    // `target` so a repository-bounded arm that stops at nested repos stays
    // conservative.
    if entry.kind != SkippedLinkKind::File {
        let covered_by_subtree = selection.arms.iter().any(|arm| {
            arm.include.at.source_root_id == id
                && arm.include.repository.is_none()
                && (arm.include.at.path.is_empty()
                    || arm.include.at.path == target
                    || target.starts_with(&format!("{}/", arm.include.at.path)))
        });
        if !covered_by_subtree {
            return false;
        }
    }
    true
}

/// Symbolic links and Windows junctions skipped during the last complete scan,
/// for this selection. A link whose stored `indexed_target` is admitted by this
/// reader's selection is left out of the gap. When anything is withheld from an
/// agent (by a denial or by the permanent policy), only listed names that the
/// agent may see are checked; a cut list is never a signal, and no count is
/// disclosed. An `older` list is used as in [`files_in_use_gap`]: only a link
/// to a file that the present exclusions still admit is left out of the gap.
fn skipped_links_gap(
    member: &EvidenceMember,
    restricts: bool,
    older: bool,
    admits: impl Fn(&str) -> bool,
    mut roster: impl FnMut(SourceRootId) -> Result<Option<airk_core::skipped_links::SkippedLinks>>,
) -> Result<Option<CoverageGap>> {
    use airk_core::skipped_links::SkippedLinkKind;

    let selection = &member.selection;
    let selected = || {
        member.roots.iter().filter_map(|root| {
            let id = root.source_root_id;
            let mut arms = selection
                .arms
                .iter()
                .filter(move |arm| arm.include.at.source_root_id == id)
                .peekable();
            arms.peek().is_some().then_some((id, arms))
        })
    };
    let withheld = |id| restricts || selection.withheld.iter().any(|at| at.source_root_id == id);
    if member.audience == ReadAudience::Agent && selected().any(|(id, _)| withheld(id)) {
        for (id, _) in selected() {
            let Some(skipped) = roster(id)? else {
                continue;
            };
            if skipped.entries.iter().any(|entry| {
                let at = Location {
                    index_id: member.index_id,
                    source_root_id: id,
                    path: entry.path.clone(),
                };
                own_spelling(&member.roots, &at).is_some_and(|spelled| admits(&spelled))
                    && !skipped_link_target_covered(entry, id, member, false, older, &admits)
            }) {
                return Ok(Some(CoverageGap::SkippedLinks {
                    index_id: member.index_id,
                    links: None,
                    directories: None,
                }));
            }
        }
        return Ok(None);
    }
    let mut proved_links = Some(0u64);
    let mut proved_dirs = Some(0u64);
    let mut possible = false;
    for (id, mut arms) in selected() {
        let Some(skipped) = roster(id)? else {
            continue;
        };
        if skipped.total() == 0 {
            continue;
        }
        let whole = !restricts
            && !older
            && !selection.exclude.iter().any(|at| at.source_root_id == id)
            && !selection.withheld.iter().any(|at| at.source_root_id == id)
            && arms.any(|arm| arm.include.at.path.is_empty() && arm.include.repository.is_none());
        let counts = if !skipped.is_truncated() {
            let mut total = 0u64;
            let mut dirs = 0u64;
            let mut exact = true;
            for entry in &skipped.entries {
                let in_selection = if whole {
                    true
                } else {
                    let at = Location {
                        index_id: member.index_id,
                        source_root_id: id,
                        path: entry.path.clone(),
                    };
                    match own_spelling(&member.roots, &at) {
                        Some(spelled) => admits(&spelled),
                        None => {
                            exact = false;
                            break;
                        }
                    }
                };
                if in_selection
                    && !skipped_link_target_covered(entry, id, member, whole, older, &admits)
                {
                    total = total.saturating_add(1);
                    if entry.kind == SkippedLinkKind::Directory {
                        dirs = dirs.saturating_add(1);
                    }
                }
            }
            exact.then_some((total, dirs))
        } else if whole {
            // Unnamed links beyond the stored sample have no proven in-folder
            // target and always stay in the gap; subtract only listed entries
            // proven covered inside this root.
            let mut covered_total = 0u64;
            let mut covered_dirs = 0u64;
            for entry in &skipped.entries {
                if skipped_link_target_covered(entry, id, member, true, older, &admits) {
                    covered_total = covered_total.saturating_add(1);
                    if entry.kind == SkippedLinkKind::Directory {
                        covered_dirs = covered_dirs.saturating_add(1);
                    }
                }
            }
            Some((
                skipped.total().saturating_sub(covered_total),
                skipped.directories.saturating_sub(covered_dirs),
            ))
        } else {
            None
        };
        possible |= counts.is_none_or(|(total, _)| total > 0);
        let counts = counts.filter(|(total, _)| !older || *total == 0);
        proved_links = proved_links
            .zip(counts)
            .map(|(sum, (total, _))| sum.saturating_add(total));
        proved_dirs = proved_dirs
            .zip(counts)
            .map(|(sum, (_, dirs))| sum.saturating_add(dirs));
    }
    Ok(if possible {
        let links = proved_links.filter(|n| *n > 0);
        let directories = links.and(proved_dirs).filter(|n| *n > 0);
        Some(CoverageGap::SkippedLinks {
            index_id: member.index_id,
            links,
            directories,
        })
    } else {
        None
    })
}

/// Whether indexed content for `path` may be out of date because another
/// program held the file during the last scan or the live check.
///
/// - A live `FileInUse` check always marks staleness.
/// - A live `Matched` check proves the indexed bytes match right now, so it
///   clears staleness even if the file is still in the stored list (F7-B2-6).
/// - For restricted agents (any withheld subtree or permanent source policy),
///   only a listed held name in the stored roster counts — never the truncated
///   `!has_file_stat` fallback, which could disclose hidden holds (A1).
pub(super) fn file_staleness(
    read: &CurrentRead,
    member: &EvidenceMember,
    path: &str,
    live_check: Option<SourceCheckState>,
) -> Result<Option<ContentStaleness>> {
    match live_check {
        Some(SourceCheckState::FileInUse) => return Ok(Some(ContentStaleness::FileInUse)),
        Some(SourceCheckState::Matched) => return Ok(None),
        _ => {}
    }
    let Some((root, relative)) = split(&member.roots, path) else {
        return Ok(None);
    };
    let Some(in_use) = read.in_use_files_in(root.source_root_id)? else {
        return Ok(None);
    };
    let restricted = member.audience == ReadAudience::Agent
        && (read.source_policy_withholds()
            || member
                .selection
                .withheld
                .iter()
                .any(|at| at.source_root_id == root.source_root_id));
    let stale = match in_use.entry(relative) {
        Some(entry) => entry.stale,
        None => {
            !restricted && in_use.is_truncated() && in_use.stale > 0 && !read.has_file_stat(path)?
        }
    };
    Ok(stale.then_some(ContentStaleness::FileInUse))
}

/// One live check of an indexed file, within the page's budget. A file the
/// budget or deadline does not reach is `budget_exhausted`, never a pass.
fn source_check(
    read: &CurrentRead,
    remembered: &RememberedFolders,
    path: &str,
    deadline: Instant,
    budget: &mut (usize, u64),
) -> SourceCheckState {
    if budget.0 == 0 || budget.1 == 0 || Instant::now() >= deadline {
        return SourceCheckState::BudgetExhausted;
    }
    budget.0 -= 1;
    let mut attempt = || -> Result<SourceCheckState> {
        let compact = read
            .artifact(path)?
            .ok_or(EvidenceRefused::LocationNotFound)?;
        let expected: Sha256Digest = digest(&compact.content_hash)?;
        let state = read.collection_state()?.ok_or(ScopeReadRefused)?;
        let location = airk_store::roots::source_location(
            &read.head().scope.root,
            &state.configuration.roots,
            path,
        )?;
        let check = airk_ingest::verify_saved_source(
            Path::new(&location.root),
            Path::new(&location.relative_path),
            remembered,
            expected,
            budget.1.min(MAX_FILE_CHECK_BYTES),
            deadline,
            &|| false,
        );
        budget.1 = budget.1.saturating_sub(check.bytes_read);
        Ok(check.state)
    };
    attempt().unwrap_or(SourceCheckState::Unreadable)
}

fn in_root(roots: &[TreeRoot], spelled: &str, id: SourceRootId) -> bool {
    split(roots, spelled).is_some_and(|(root, _)| root.source_root_id == id)
}

/// Whether one definition holds another. Their bytes say it, and where a
/// producer gives none, their lines do unless both have the same.
fn encloses(outer: &Fact, inner: &Fact) -> bool {
    let bytes = |fact: &Fact| {
        let span = fact.code.as_ref()?.span.as_ref()?;
        Some((span.start_byte, span.end_byte))
    };
    let ((from, to), (start, end)) = match (bytes(outer), bytes(inner)) {
        (Some(outer), Some(inner)) => (outer, inner),
        _ => (
            (outer.start_line, outer.end_line),
            (inner.start_line, inner.end_line),
        ),
    };
    from <= start && end <= to && (from, to) != (start, end)
}

/// A published file inside this session's authorized base and, when given, a
/// selection inside it.
fn holds_file(
    read: &CurrentRead,
    selection: Option<&CompiledReadScope>,
    path: &str,
) -> Result<bool> {
    Ok(!path.is_empty()
        && read.accepts_path(path)
        && selection.is_none_or(|scope| scope.allows_path(path))
        && read.artifact(path)?.is_some())
}

/// A published file, or a directory of the same root that holds one, through
/// this session's authorized base and, when given, a selection inside it.
fn published(
    read: &CurrentRead,
    roots: &[TreeRoot],
    selection: Option<&CompiledReadScope>,
    at: &Location,
    stopped: &Stopped,
) -> Result<bool> {
    let Some(path) = own_spelling(roots, at) else {
        return Ok(false);
    };
    if holds_file(read, selection, &path)? {
        return Ok(true);
    }
    let directory = match path.as_str() {
        "" => String::new(),
        path => format!("{path}/"),
    };
    let stopped = stopped.clone();
    // The primary root's own files are mixed with those of the extra roots.
    let none = read.walk_paths(
        Lookup::Files,
        &directory,
        move || stopped(),
        |path, _| {
            Ok(!(in_root(roots, path, at.source_root_id)
                && selection.is_none_or(|scope| scope.allows_path(path))))
        },
    )?;
    Ok(!none)
}

/// A requested repository arm needs a settled repository at exactly `path`.
fn repository(boundaries: Option<&SourceBoundaries>, path: &str) -> Result<()> {
    let boundaries = boundaries.ok_or(EvidenceRefused::RepositoryUnresolved)?;
    let inside = |outer: &str| {
        outer.is_empty()
            || path == outer
            || path
                .strip_prefix(outer)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    ensure!(
        boundaries.unlocalized.is_none() && !boundaries.gaps.iter().any(|gap| inside(&gap.path)),
        EvidenceRefused::RepositoryUnresolved
    );
    ensure!(
        boundaries
            .repositories
            .iter()
            .any(|repository| repository.path == path),
        EvidenceRefused::RepositoryNotFound
    );
    Ok(())
}

fn definition_of(fact: &Fact, detail: bool) -> EnclosingDefinition {
    EnclosingDefinition {
        name: fact.name.clone(),
        start_line: u32::try_from(fact.start_line).unwrap_or(u32::MAX),
        end_line: u32::try_from(fact.end_line.max(fact.start_line)).unwrap_or(u32::MAX),
        syntax_kind: detail.then(|| fact.syntax_kind.clone()),
        signature: detail
            .then(|| fact.code.as_ref().and_then(|code| code.signature.clone()))
            .flatten(),
    }
}

fn bounded(text: &str) -> String {
    let text = text.trim();
    let mut end = text.len().min(MAX_TEXT_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// Lower case with runs of white space as one space, for a phrase match.
fn folded(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// `query` occurs in `text` with no identifier character directly before or
/// after it, so `ID-12` does not match inside `ID-123`.
fn exact_in(text: &str, query: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(query).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + query.len()..].chars().next();
        !before.is_some_and(word) && !after.is_some_and(word)
    })
}

fn digest(hash: &str) -> Result<Sha256Digest> {
    hash.strip_prefix("sha256:").unwrap_or(hash).parse()
}

#[cfg(test)]
mod tests;
