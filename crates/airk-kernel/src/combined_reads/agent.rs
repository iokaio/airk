// SPDX-License-Identifier: Apache-2.0
//! Composition of authenticated agent-code replies and their original ranges.
use super::*;
use airk_core::{
    agent_assist::tools::{FindReply, LimitReached, LineRange, Live, RelatedReply},
    combined_reads::agent_evidence::{
        AGENT_EVIDENCE_SCHEMA, AgentCodeMemberRead, AgentCodeOperation, AgentContinuation,
        AgentContinuationReason, AgentCoverage, AgentCoverageReason, AgentEvidence, AgentLocation,
        AgentMemberEvidence, AgentSourceState, sanitize_agent_member_error,
    },
};

pub struct AgentMemberInput {
    pub index_id: IndexId,
    pub read: AgentCodeMemberRead,
    pub elapsed_ms: Option<u64>,
}

pub fn compose_agent(
    request: &CompositionRequest,
    operation: AgentCodeOperation,
    inputs: Vec<AgentMemberInput>,
) -> Result<CombinedReadResult> {
    let mut reads = BTreeMap::new();
    let mut members = Vec::new();
    for AgentMemberInput {
        index_id,
        read,
        elapsed_ms,
    } in inputs
    {
        let member = request
            .selection
            .member(index_id)
            .context("unselected agent member")?;
        let mut result = read.result.clone();
        let native = body(&result).0;
        let is_error = native.get("error").is_some_and(|error| !error.is_null());
        if is_error {
            result = sanitize_agent_member_error(&native["error"], &member.scope);
        }
        if !result.is_null() {
            let sources = read
                .projection
                .as_ref()
                .map(|proof| {
                    proof
                        .sources
                        .iter()
                        .map(|source| MemberSource {
                            source_root_id: source.source_root_id,
                            original_root: source.original_root.clone(),
                            primary: source.primary,
                            aliases: source.aliases.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            members.push(MemberInput {
                index_id,
                is_error,
                exhausted: false,
                result,
                sources,
                elapsed_ms,
            });
        }
        ensure!(
            reads.insert(index_id, read).is_none(),
            "duplicate agent member"
        );
    }
    compose_inner(
        request,
        members,
        false,
        None,
        Some(AgentComposition { operation, reads }),
    )
}

pub(super) struct AgentComposition {
    pub(super) operation: AgentCodeOperation,
    pub(super) reads: BTreeMap<IndexId, AgentCodeMemberRead>,
}

impl AgentComposition {
    pub(super) fn publication(
        &self,
        index: IndexId,
        result: Option<&Value>,
    ) -> Result<Option<RevisionEnvelope>> {
        let proof = self
            .reads
            .get(&index)
            .and_then(|read| read.projection.as_ref());
        if let Some(proof) = proof {
            proof.validate()?;
        }
        if let Some(body) = result.filter(|body| body.get("error").is_none()) {
            let proof = proof.context("agent member has no authenticated publication")?;
            let revision = body["revision"]
                .as_str()
                .context("agent member has no indexed revision")?;
            ensure!(
                revision.parse::<RevisionToken>()? == proof.publication.token,
                "agent revision is inconsistent"
            );
        }
        Ok(proof.map(|proof| proof.publication.clone()))
    }

    pub(super) fn records<'a>(&self, body: &'a Value) -> Result<Vec<(String, &'a Value, &'a str)>> {
        let (schema, key) = match self.operation {
            AgentCodeOperation::FindCode => ("airk.agent.find/1", "results"),
            AgentCodeOperation::RelatedCode => ("airk.agent.related/1", "locations"),
        };
        ensure!(
            body["schema"] == schema,
            "agent reply schema does not match operation"
        );
        body[key]
            .as_array()
            .context("agent result rows absent")?
            .iter()
            .enumerate()
            .map(|(i, row)| {
                Ok((
                    format!("/{key}/{i}"),
                    row,
                    row["path"].as_str().context("agent path absent")?,
                ))
            })
            .collect()
    }

    pub(super) fn project(
        &self,
        request: &CompositionRequest,
        result: &CombinedReadResult,
        sources: &[Vec<MemberSource>],
    ) -> Result<AgentEvidence> {
        use AgentCoverageReason as Reason;
        let mut members = Vec::new();
        for (offset, composed) in result.members.iter().enumerate() {
            let selected = &request.selection.members[offset];
            let publication = result.publication_vector.members[offset]
                .publication
                .as_ref();
            let roots = selected
                .scope
                .iter()
                .map(|atom| atom.source_root_id)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let (coverage, reasons, locations) = match composed.outcome {
                MemberOutcome::Failed => {
                    let reason = match body(&composed.result).0["error"]["code"].as_str() {
                        Some("member_deadline_exhausted") => Reason::Deadline,
                        _ => Reason::MemberUnavailable,
                    };
                    (AgentCoverage::Unavailable, vec![reason], Vec::new())
                }
                MemberOutcome::Unqueried => {
                    let reason = if composed.allocation.admits_read() {
                        Reason::MemberNotQueried
                    } else {
                        Reason::SharedBudgetExhausted
                    };
                    (AgentCoverage::Unqueried, vec![reason], Vec::new())
                }
                MemberOutcome::Exhausted => {
                    anyhow::bail!("agent code cannot resume an exhausted cursor")
                }
                MemberOutcome::Complete => {
                    let (body, envelope) = body(&composed.result);
                    let prefix = format!("/members/{offset}/result{envelope}");
                    let read = self
                        .reads
                        .get(&composed.index_id)
                        .context("agent member read absent")?;
                    let publication = publication.context("agent publication absent")?;
                    let location = LocationOwner {
                        member: selected,
                        sources: &sources[offset],
                        publication,
                        offset,
                        vector: &result.publication_vector.members,
                        prefix: &prefix,
                    };
                    // Decode the agent-owned fields without changing the
                    // complete member display in the delivered response.
                    let mut native = body.clone();
                    let fields = native
                        .as_object_mut()
                        .context("agent body is not an object")?;
                    if let Some(scope) = fields.remove("scope_observation") {
                        let scope: airk_core::scoped_reads::ScopeObservation =
                            serde_json::from_value(scope)?;
                        scope.validate()?;
                        ensure!(
                            read.projection
                                .as_ref()
                                .is_some_and(|proof| proof.scope_fingerprint == scope.fingerprint),
                            "member scope differs from authenticated projection"
                        );
                    }
                    if let Some(detail) = fields.remove("reply_detail") {
                        let _: airk_core::reply::ReplyDetail = serde_json::from_value(detail)?;
                    }
                    let (mut reasons, locations) = match self.operation {
                        AgentCodeOperation::FindCode => {
                            location.find(serde_json::from_value(native)?, &read.indexed_ranges)?
                        }
                        AgentCodeOperation::RelatedCode => location
                            .related(serde_json::from_value(native)?, &read.indexed_ranges)?,
                    };
                    if read.source_check_limited {
                        reasons.push(Reason::SourceCheckLimit);
                    }
                    reasons.sort_unstable();
                    let coverage = if reasons.is_empty() {
                        AgentCoverage::Complete
                    } else {
                        AgentCoverage::Partial
                    };
                    if serde_json::to_vec(body)?.len() + serde_json::to_vec(&locations)?.len()
                        > composed.allocation.max_bytes
                    {
                        return Err(CombinedReplyBudget.into());
                    }
                    (coverage, reasons, locations)
                }
            };
            members.push(AgentMemberEvidence {
                index_id: composed.index_id,
                admitted_source_root_ids: roots,
                coverage,
                reasons,
                locations,
            });
        }
        let continuation = if members
            .iter()
            .all(|member| member.coverage == AgentCoverage::Complete)
        {
            AgentContinuation::Complete
        } else {
            AgentContinuation::Unavailable {
                reason: AgentContinuationReason::IncompleteMemberCoverage,
            }
        };
        Ok(AgentEvidence {
            schema: AGENT_EVIDENCE_SCHEMA.into(),
            operation: self.operation,
            effective_budget: request.budgets,
            members,
            continuation,
        })
    }
}

struct LocationOwner<'a> {
    member: &'a ResolvedMember,
    sources: &'a [MemberSource],
    publication: &'a RevisionEnvelope,
    offset: usize,
    vector: &'a [MemberPublication],
    prefix: &'a str,
}

fn point(line: usize) -> LineRange {
    LineRange {
        start: line,
        end: line,
    }
}

impl LocationOwner<'_> {
    fn location(
        &self,
        pointer: &str,
        path: &str,
        indexed_range: LineRange,
        live: Option<(Live, LineRange)>,
    ) -> Result<AgentLocation> {
        ensure!(
            indexed_range.start > 0 && indexed_range.start <= indexed_range.end,
            "invalid indexed range"
        );
        let (source_state, live_range) = match live {
            Some((Live::Current, live)) => {
                ensure!(
                    indexed_range == live,
                    "current range differs from indexed range"
                );
                (AgentSourceState::Current, Some(live))
            }
            Some((Live::Moved, live)) => {
                ensure!(
                    live.start > 0 && live.start <= live.end,
                    "invalid live range"
                );
                (AgentSourceState::Moved, Some(live))
            }
            Some((Live::Unchecked, _)) => (AgentSourceState::Unchecked, None),
            None => (AgentSourceState::IndexedOnly, None),
        };
        Ok(AgentLocation {
            result_pointer: format!("{}{pointer}", self.prefix),
            origin: RankedOrigin::from_full(
                qualify(self.member, self.sources, path, self.publication)?,
                self.offset,
                self.vector,
            )?,
            indexed_range,
            live_range,
            source_state,
        })
    }

    fn find(
        &self,
        reply: FindReply,
        ranges: &[LineRange],
    ) -> Result<(Vec<AgentCoverageReason>, Vec<AgentLocation>)> {
        ensure!(
            ranges.len() == reply.results.len(),
            "find indexed range roster differs"
        );
        let reasons = reasons(
            reply.limit_reached,
            reply.total > reply.results.len().saturating_add(reply.dropped),
            reply.dropped,
        );
        let mut result = Vec::new();
        for (i, (row, range)) in reply.results.into_iter().zip(ranges).enumerate() {
            let pointer = format!("/results/{i}");
            result.push(self.location(
                &pointer,
                &row.path,
                *range,
                Some((row.live, row.range.unwrap_or_else(|| point(row.line)))),
            )?);
            for (j, locator) in row.first_uses.iter().enumerate() {
                let (path, line) = locator
                    .rsplit_once(':')
                    .context("invalid indexed use locator")?;
                result.push(self.location(
                    &format!("{pointer}/first_uses/{j}"),
                    path,
                    point(line.parse()?),
                    None,
                )?);
            }
            for (j, path) in row.tests.iter().enumerate() {
                result.push(self.location(
                    &format!("{pointer}/tests/{j}"),
                    path,
                    point(1),
                    None,
                )?);
            }
        }
        Ok((reasons, result))
    }

    fn related(
        &self,
        reply: RelatedReply,
        ranges: &[LineRange],
    ) -> Result<(Vec<AgentCoverageReason>, Vec<AgentLocation>)> {
        ensure!(
            ranges.len() == reply.locations.len(),
            "related indexed range roster differs"
        );
        let reasons = reasons(reply.limit_reached, reply.more > 0, reply.dropped);
        let mut result = Vec::new();
        if let Some(target) = reply.target {
            result.push(self.location("/target", &target.path, target.range, None)?);
        }
        for (i, (row, range)) in reply.locations.into_iter().zip(ranges).enumerate() {
            result.push(self.location(
                &format!("/locations/{i}"),
                &row.path,
                *range,
                Some((row.live, row.range)),
            )?);
        }
        for (i, row) in reply.tests.iter().enumerate() {
            result.push(self.location(&format!("/tests/{i}"), &row.path, point(1), None)?);
        }
        Ok((reasons, result))
    }
}

fn reasons(limit: Option<LimitReached>, count: bool, dropped: usize) -> Vec<AgentCoverageReason> {
    use AgentCoverageReason as Reason;
    let mut reasons = Vec::new();
    match limit {
        Some(LimitReached::Time) => reasons.push(Reason::Deadline),
        Some(LimitReached::Size) => reasons.push(Reason::ByteLimit),
        None if count => reasons.push(Reason::CountLimit),
        None => {}
    }
    if dropped > 0 {
        reasons.push(Reason::SourceUnconfirmed);
    }
    reasons
}
