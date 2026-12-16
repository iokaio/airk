// SPDX-License-Identifier: Apache-2.0
//! Terminal projection of canonical ranked Search passages.
use airk_core::{
    Hit,
    combined_reads::{
        PublicationVector, QualifiedOrigin, SelectedScopeObservation, materialize_combined_read,
    },
    workbench_packet::ExcerptLines,
};
use serde_json::Value;
use std::fmt::Write;

pub(super) fn selected_index_count(count: usize) -> String {
    let noun = if count == 1 { "index" } else { "indexes" };
    format!("{count} selected {noun}")
}

#[derive(Clone)]
pub(super) struct SearchBinding {
    pub scope: SelectedScopeObservation,
    publications: PublicationVector,
    names: std::collections::BTreeMap<String, String>,
    unavailable: std::collections::BTreeMap<String, String>,
}

impl SearchBinding {
    pub fn read(body: &Value) -> Option<Self> {
        let scope: SelectedScopeObservation =
            serde_json::from_value(body.get("selection")?.clone()).ok()?;
        let publications: PublicationVector =
            serde_json::from_value(body.get("publication_vector")?.clone()).ok()?;
        publications.validate().ok()?;
        if !publications
            .members
            .iter()
            .map(|member| member.index_id)
            .eq(scope.index_ids.iter().copied())
        {
            return None;
        }
        let names = body["members"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|member| {
                Some((
                    member["index_id"].as_str()?.to_owned(),
                    member["index_name"]
                        .as_str()
                        .filter(|name| !name.trim().is_empty())?
                        .to_owned(),
                ))
            })
            .collect();
        let mut unavailable = std::collections::BTreeMap::new();
        for member in body["members"].as_array().into_iter().flatten() {
            let Some(index) = member["index_id"].as_str() else {
                continue;
            };
            let reason = member["cutoff"].as_str().or_else(|| {
                let result = &member["result"];
                result.get("structuredContent").unwrap_or(result)["error"]["code"].as_str()
            });
            if let Some(code) = reason.filter(|code| {
                code.len() <= 96
                    && code
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            }) {
                unavailable.insert(index.to_owned(), code.replace('_', " "));
            }
        }
        Some(Self {
            scope,
            publications,
            names,
            unavailable,
        })
    }

    pub fn name(&self, index: airk_core::index_catalog::IndexId) -> String {
        self.names
            .get(&index.to_string())
            .cloned()
            .unwrap_or_else(|| {
                self.scope
                    .index_ids
                    .iter()
                    .position(|id| *id == index)
                    .map_or_else(
                        || "Folder unavailable".to_owned(),
                        |position| format!("Folder {}", position + 1),
                    )
            })
    }

    pub fn require_observed(&self) -> Result<(), super::ErrorLine> {
        if let Some(index) = self.publications.first_unobserved() {
            let id = index.to_string();
            let name = self.name(index);
            let mut message = format!("Could not confirm {name} is current. Try again.");
            if let Some(reason) = self.unavailable.get(&id) {
                let _ = write!(message, " Index observation reported {reason}.");
            }
            return Err(super::ErrorLine::new(
                super::ExitClass::Refused,
                airk_core::workbench_admission::PUBLICATION_UNVERIFIED,
                true,
                &message,
            ));
        }
        Ok(())
    }

    pub(super) fn rebind(&mut self, current: &Self) {
        self.scope = current.scope.clone();
        self.publications.authority = current.publications.authority;
    }

    pub fn verify_scope(&self, current: &Self) -> Result<(), super::ErrorLine> {
        if self.scope != current.scope
            || self.publications.authority != current.publications.authority
        {
            return Err(super::owner_error(
                "workbench_scope_changed",
                "The search scope changed. Search again.",
            ));
        }
        Ok(())
    }

    pub fn verify(&self, current: &Self) -> Result<(), super::ErrorLine> {
        self.verify_scope(current)?;
        if self.publications.members != current.publications.members {
            current.require_observed()?;
            self.require_observed()?;
            let mut message = "An index publication changed. Search again.".to_owned();
            if let Some((previous, next)) = self
                .publications
                .members
                .iter()
                .zip(&current.publications.members)
                .find(|(a, b)| a != b)
            {
                let describe = |member: &airk_core::combined_reads::MemberPublication| {
                    member.publication.as_ref().map_or_else(
                        || "unpublished".to_owned(),
                        |p| format!("indexed version {}", p.generation),
                    )
                };
                let name = self.name(previous.index_id);
                let _ = write!(
                    message,
                    " {name}: {} to {}.",
                    describe(previous),
                    describe(next)
                );
            }
            return Err(super::owner_error(
                "workbench_search_revision_changed",
                &message,
            ));
        }
        Ok(())
    }

    pub(super) fn unverified_catalog(page: &Value) -> Option<Self> {
        let scope: SelectedScopeObservation =
            serde_json::from_value(page["selection"].clone()).ok()?;
        let observed = page["observed_unix_ms"].as_u64()?;
        let publications = PublicationVector {
            authority: serde_json::from_value(page["scope_identity"].clone()).ok()?,
            observed_from_unix_ms: observed,
            observed_to_unix_ms: observed,
            members: scope
                .index_ids
                .iter()
                .map(|id| airk_core::combined_reads::MemberPublication::unobserved(*id, None))
                .collect(),
        };
        publications.validate().ok()?;
        let names = page["items"]
            .as_array()?
            .iter()
            .filter_map(|item| {
                Some((
                    item["index_id"].as_str()?.to_owned(),
                    item["name"].as_str()?.to_owned(),
                ))
            })
            .collect();
        Some(Self {
            scope,
            publications,
            names,
            unavailable: Default::default(),
        })
    }

    pub fn authority(&self) -> airk_core::identity::Sha256Digest {
        self.publications.authority
    }

    pub fn unverified_members(
        &self,
    ) -> std::collections::BTreeSet<airk_core::index_catalog::IndexId> {
        self.publications
            .members
            .iter()
            .filter(|member| {
                member.state == airk_core::combined_reads::PublicationObservation::Unobserved
            })
            .map(|member| member.index_id)
            .collect()
    }

    pub fn published(&self) -> (usize, usize) {
        (
            self.publications
                .members
                .iter()
                .filter(|m| m.current().is_some())
                .count(),
            self.publications.members.len(),
        )
    }

    pub fn coverage(&self) -> String {
        let rich = super::terminal::color_mode();
        let (ready, total) = self.published();
        let mut out = if rich {
            format!("{ready} ready · {}\n", selected_index_count(total))
        } else {
            format!("{}\n", selected_index_count(total))
        };
        for member in &self.publications.members {
            let name = self.name(member.index_id);
            if let Some(rev) = member.current() {
                let _ = writeln!(out, "{name} · Indexed version {}", rev.generation);
            } else {
                let status = if member.state
                    == airk_core::combined_reads::PublicationObservation::Unobserved
                {
                    "Could not verify"
                } else {
                    "Unpublished"
                };
                let _ = writeln!(out, "{name} · {status}");
            }
        }
        out
    }

    pub(super) fn in_scope(&self, origin: &QualifiedOrigin) -> bool {
        origin.validate().is_ok()
            && self.scope.index_ids.contains(&origin.index_id)
            && origin
                .project_ids
                .iter()
                .all(|project| self.scope.project_ids.contains(project))
    }

    pub(super) fn includes(&self, origin: &QualifiedOrigin) -> bool {
        self.in_scope(origin)
            && self.publications.members.iter().any(|member| {
                member.index_id == origin.index_id && member.current() == Some(&origin.publication)
            })
    }
}

#[derive(Default)]
pub(super) struct SearchPage {
    pub scoring: Option<airk_core::workbench_scoring::SearchScoring>,
    pub binding: Option<SearchBinding>,
    pub query: String,
    pub coverage: String,
    pub coverage_notice: String,
    pub coverage_members: Vec<(std::ops::Range<usize>, airk_core::index_catalog::IndexId)>,
    pub setup_targets: Vec<airk_core::index_catalog::IndexId>,
    pub partial: bool,
    pub truncated: bool,
    pub cursor: Option<String>,
    pub passages: Vec<Passage>,
}

pub(super) struct Passage {
    pub index_name: String,
    pub origin: QualifiedOrigin,
    pub hit: Hit,
}

impl Passage {
    pub(super) fn line_range(&self) -> Option<ExcerptLines> {
        let first = u32::try_from(self.hit.citation.start_line).ok()?;
        let last = u32::try_from(self.hit.citation.end_line).ok()?;
        (first > 0 && last >= first).then_some(ExcerptLines { first, last })
    }

    pub(super) fn omitted_edges(&self, attached: ExcerptLines) -> Option<&'static str> {
        let excerpt = self.line_range()?;
        match (attached.first > excerpt.first, attached.last < excerpt.last) {
            (true, true) => Some("First and last excerpt lines omitted"),
            (true, false) => Some("First excerpt line omitted"),
            (false, true) => Some("Last excerpt line omitted"),
            (false, false) => None,
        }
    }

    /// The text as it is. Only a read of complete lines proves that its first
    /// and last line are whole.
    pub(super) fn evidence(
        &self,
        id: airk_core::identity::Incarnation,
    ) -> airk_core::workbench_packet::EvidenceDraft {
        self.draft_item(
            id,
            self.line_range(),
            airk_core::workbench_packet::EvidenceEdit::Original,
        )
    }

    /// The part of the text that is known to be whole lines, marked as trimmed.
    pub(super) fn complete_lines(
        &self,
        id: airk_core::identity::Incarnation,
    ) -> Result<airk_core::workbench_packet::EvidenceDraft, super::ErrorLine> {
        let text = &self.hit.text;
        // A native focused snippet or an indexed passage can cut either edge.
        // Only the lines bracketed by newlines are known to be complete.
        let complete = || {
            let source = self.line_range()?;
            let start = text.find('\n')? + 1;
            let end = text.rfind('\n')? + 1;
            let whole = text.get(start..end)?;
            let count = u32::try_from(whole.bytes().filter(|byte| *byte == b'\n').count()).ok()?;
            let first = source.first.checked_add(1)?;
            let last = first.checked_add(count.checked_sub(1)?)?;
            (last <= source.last).then_some((
                Some(ExcerptLines { first, last }),
                airk_core::workbench_packet::EvidenceEdit::Trim { start, end },
            ))
        };
        let (lines, edit) = complete().ok_or_else(|| super::owner_error(
            "workbench_excerpt_has_no_complete_lines",
            "This cut excerpt contains no complete source lines. Open the document and select lines to attach.",
        ))?;
        Ok(self.draft_item(id, lines, edit))
    }

    fn draft_item(
        &self,
        id: airk_core::identity::Incarnation,
        lines: Option<ExcerptLines>,
        edit: airk_core::workbench_packet::EvidenceEdit,
    ) -> airk_core::workbench_packet::EvidenceDraft {
        airk_core::workbench_packet::EvidenceDraft {
            id,
            origin: self.origin.clone().into(),
            original_text: self.hit.text.clone(),
            lines,
            edit,
            removed: false,
            pinned: false,
        }
    }
}

impl SearchPage {
    pub fn invalidate(&mut self) {
        let query = std::mem::take(&mut self.query);
        *self = Self {
            query,
            ..Self::default()
        };
    }

    pub fn read(query: &str, body: &Value) -> Option<Self> {
        let materialized = materialize_combined_read(body).ok()?;
        let binding = SearchBinding::read(&materialized)?;
        let passages = materialized["ranking"]
            .as_array()?
            .iter()
            .filter_map(|row| {
                hit_member(row["result_pointer"].as_str()?).map(|member| (row, member))
            })
            .map(|(row, member)| {
                let pointer = row["result_pointer"].as_str()?;
                let origin: QualifiedOrigin = serde_json::from_value(row["origin"].clone()).ok()?;
                let selected = materialized.get("members")?.get(member)?;
                if !binding.includes(&origin)
                    || selected["index_id"].as_str()? != origin.index_id.to_string()
                    || selected["outcome"] != "complete"
                    || selected["is_error"] == true
                {
                    return None;
                }
                let hit: Hit =
                    serde_json::from_value(materialized.pointer(pointer)?.clone()).ok()?;
                let path = &hit.citation.path;
                if *path != origin.source_relative_path
                    && !path
                        .strip_prefix('@')
                        .and_then(|p| p.split_once('/'))
                        .is_some_and(|(_, relative)| relative == origin.source_relative_path)
                {
                    return None;
                }
                if !matches_recorded_source(selected, pointer, &origin, &hit) {
                    return None;
                }
                let index_name = binding.name(origin.index_id);
                Some(Passage {
                    index_name,
                    origin,
                    hit,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let mut coverage = String::new();
        let mut coverage_notices = Vec::new();
        let mut setup_targets = Vec::new();
        let mut coverage_members = Vec::new();
        if body["partial"] == true {
            coverage.push_str("Partial coverage\n");
        }
        if body["truncated"] == true {
            coverage.push_str("Results truncated\n");
        }
        let rich = super::terminal::color_mode();
        for member in materialized["members"].as_array()? {
            let index = member["index_id"].as_str()?.parse().ok()?;
            let name = binding.name(index);
            let outcome = member["outcome"].as_str().unwrap_or("unknown");
            let result = &member["result"];
            let result = result.get("structuredContent").unwrap_or(result);
            let refusal = result.get("error");
            let mut reasons = Vec::new();
            if member["is_error"] != true {
                if let Some(reason) = semantic_coverage_reason(result) {
                    reasons.push(reason);
                }
                if result["discovery_readiness"]["state"]
                    .as_str()
                    .is_some_and(|state| state != "ready")
                {
                    reasons.push("some of its files are not indexed yet");
                }
            }
            if !reasons.is_empty() {
                coverage_notices.push(format!("{name}: {}.", reasons.join(" and ")));
            }
            let error = refusal
                .and_then(|reason| reason.get("code"))
                .and_then(Value::as_str);
            let observation = binding
                .publications
                .members
                .iter()
                .find(|m| member["index_id"].as_str() == Some(m.index_id.to_string().as_str()));
            let state = if observation.is_some_and(|m| {
                m.state == airk_core::combined_reads::PublicationObservation::Unobserved
            }) {
                "could not verify"
            } else if observation.is_some_and(|m| {
                m.state == airk_core::combined_reads::PublicationObservation::Unpublished
            }) {
                "unpublished"
            } else if member["is_error"] == true {
                "unavailable"
            } else if !reasons.is_empty() && matches!(outcome, "complete" | "exhausted") {
                "partial"
            } else {
                outcome
            };
            let rev = binding
                .publications
                .members
                .iter()
                .find(|published| {
                    member["index_id"].as_str() == Some(published.index_id.to_string().as_str())
                })
                .and_then(|published| published.current())
                .filter(|_| rich)
                .map(|publication| format!(" · Indexed version {}", publication.generation))
                .unwrap_or_default();
            let start = coverage.len();
            let _ = writeln!(coverage, "{name}{rev} · {}", state.replace('_', " "));
            coverage_members.push((start..coverage.len(), observation?.index_id));
            if let Some(code) = error {
                let _ = writeln!(coverage, "{}", code.replace('_', " "));
            }
            if member["is_error"] == true
                && error == Some("read_failed")
                && refusal.and_then(|reason| reason["message"].as_str())
                    == Some("workspace is not indexed; run airk index first")
                && let Some(index) = binding.publications.members.iter().find(|m| {
                    m.state == airk_core::combined_reads::PublicationObservation::Unpublished
                        && member["index_id"].as_str() == Some(m.index_id.to_string().as_str())
                })
            {
                setup_targets.push(index.index_id);
                let _ = writeln!(
                    coverage,
                    "Opens index management for {name}\n/index-setup {}",
                    setup_targets.len()
                );
            }
        }
        if let Some(reason) = body["continuation_unavailable"].as_str() {
            let _ = writeln!(
                coverage,
                "Continuation unavailable: {}",
                reason.replace('_', " ")
            );
        }
        Some(Self {
            coverage,
            coverage_notice: coverage_notices.join(" "),
            setup_targets,
            coverage_members,
            partial: body["partial"] == true
                || !coverage_notices.is_empty()
                || materialized["members"]
                    .as_array()?
                    .iter()
                    .any(|m| m["is_error"] == true || m["outcome"] != "complete"),
            truncated: body["truncated"] == true,
            binding: Some(binding),
            scoring: None,
            query: query.to_owned(),
            cursor: body["cursor"].as_str().map(str::to_owned),
            passages,
        })
    }

    pub fn coverage_with(
        &self,
        unverified: &std::collections::BTreeSet<airk_core::index_catalog::IndexId>,
    ) -> String {
        let mut coverage = self.coverage.clone();
        if let Some(binding) = &self.binding {
            for (range, index) in self.coverage_members.iter().rev() {
                if unverified.contains(index) {
                    coverage.replace_range(
                        range.clone(),
                        &format!("{} · could not verify\n", binding.name(*index)),
                    );
                }
            }
        }
        coverage
    }

    pub fn passage(&self, number: &str) -> Option<&Passage> {
        self.displayed_passage(number.parse::<usize>().ok()?.checked_sub(1)?)
    }

    pub(super) fn displayed_passage(&self, offset: usize) -> Option<&Passage> {
        self.display_positions()
            .get(offset)
            .and_then(|position| self.passages.get(*position))
    }

    pub fn with_scoring(mut self, result: &Value) -> Option<Self> {
        use airk_core::workbench_scoring::{GteRoute, SearchScoring};
        let Some(observation) = SearchScoring::from_tool_result(result) else {
            return Some(self);
        };
        let scope = match &observation {
            SearchScoring::Ordinary { scope, .. } => scope,
            SearchScoring::Scored {
                scope,
                scored,
                ordinary_count,
                eligible_count,
                ..
            } => {
                let ranks: std::collections::BTreeSet<_> =
                    scored.iter().map(|row| row.ordinary_rank).collect();
                if *ordinary_count != self.passages.len()
                    || scored.is_empty()
                    || *eligible_count != (*ordinary_count).min(GteRoute::MAX_PAIRS)
                    || scored.len() > *eligible_count
                    || !ranks.into_iter().eq(1..=scored.len())
                    || scored.iter().any(|row| !(0.0..=1.0).contains(&row.score))
                    || scored.windows(2).any(|pair| pair[0].score < pair[1].score)
                {
                    return None;
                }
                scope
            }
        };
        if scope != &self.binding.as_ref()?.scope.selection {
            return None;
        }
        self.scoring = Some(observation);
        Some(self)
    }

    pub fn display_positions(&self) -> Vec<usize> {
        if let Some(airk_core::workbench_scoring::SearchScoring::Scored { scored, .. }) =
            &self.scoring
        {
            return scored
                .iter()
                .map(|row| row.ordinary_rank - 1)
                .chain(scored.len()..self.passages.len())
                .collect();
        }
        (0..self.passages.len()).collect()
    }

    pub fn summary(&self) -> String {
        let mut output = String::new();
        if !self.coverage_notice.is_empty() {
            let _ = writeln!(output, "{}", self.coverage_notice);
        }
        if let Some(scoring) = &self.scoring {
            let _ = writeln!(
                output,
                "{}",
                super::super::super::scoring_order_text(scoring, true)
            );
        }
        for (offset, index) in self.display_positions().into_iter().enumerate() {
            let entry = &self.passages[index];
            let _ = writeln!(
                output,
                "{}  {}:{}–{}  ·  {}{}",
                offset + 1,
                entry.origin.source_relative_path,
                entry.hit.citation.start_line,
                entry.hit.citation.end_line,
                entry.index_name,
                if entry.hit.truncated {
                    " (excerpt truncated)"
                } else {
                    ""
                },
            );
        }
        if self.passages.is_empty() {
            output.push_str("No selectable passages were returned.");
        } else {
            output.push_str(
                "\n/excerpt <number> opens a passage. /evidence add <number> attaches it.",
            );
        }
        if self.cursor.is_some() {
            output.push_str("\n/more continues this query using its native cursor.");
        }
        output
    }
}

fn semantic_coverage_reason(result: &Value) -> Option<&'static str> {
    let execution = &result["execution"];
    let state = result["semantic_readiness"]["state"].as_str();
    match (execution["incomplete_reason"].as_str(), state) {
        (_, Some("disabled")) => None,
        (Some("semantic_upgrade_pending"), _) => Some("its meaning-based search needs an update"),
        (Some("helper_unavailable"), _) => Some("meaning-based search could not run"),
        (_, Some("failed")) => Some("its meaning-based search could not be built"),
        (Some("semantic_coverage_incomplete"), _) | (_, Some("pending" | "partial")) => {
            Some("its meaning-based search is not finished yet")
        }
        _ if execution["incomplete"] == true => Some("its meaning-based search was incomplete"),
        _ => None,
    }
}

/// When the originating reply includes a verification reference for this exact
/// citation, its recorded locator and hash must agree with the ranked hit.
fn matches_recorded_source(
    member: &Value,
    pointer: &str,
    origin: &QualifiedOrigin,
    hit: &Hit,
) -> bool {
    let result = &member["result"];
    let proof = &result.get("structuredContent").unwrap_or(result)["source_verification"];
    let (Some(references), Some(sources)) =
        (proof["references"].as_array(), proof["sources"].as_array())
    else {
        return true;
    };
    let Some((_, number)) = pointer.rsplit_once("/hits/") else {
        return false;
    };
    let citation = format!("/hits/{number}/citation");
    let root = origin.source_root_id.to_string();
    references
        .iter()
        .filter(|r| r["result_pointer"] == citation)
        .all(|r| {
            sources
                .iter()
                .filter(|s| s["id"].is_string() && s["id"] == r["source_id"])
                .all(|s| {
                    s["path"].as_str().is_none_or(|p| p == hit.citation.path)
                        && s["source_relative_path"]
                            .as_str()
                            .is_none_or(|p| p == origin.source_relative_path)
                        && s["source_root_id"].as_str().is_none_or(|id| id == root)
                        && s["expected_hash"]
                            .as_str()
                            .is_none_or(|hash| hash == hit.citation.content_hash)
                })
        })
}

fn hit_member(pointer: &str) -> Option<usize> {
    let (member, result) = pointer.strip_prefix("/members/")?.split_once("/result/")?;
    let hit = result
        .strip_prefix("hits/")
        .or_else(|| result.strip_prefix("structuredContent/hits/"))?;
    hit.parse::<usize>().ok()?;
    member.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ranked_member_hit_pointers_select_passages() {
        assert_eq!(hit_member("/members/0/result/hits/3"), Some(0));
        assert_eq!(
            hit_member("/members/12/result/structuredContent/hits/5"),
            Some(12)
        );
        assert_eq!(
            hit_member("/members/1/result/structuredContent/results/3"),
            None
        );
        assert_eq!(hit_member("/members/1/result/hits/0/text"), None);
        assert_eq!(hit_member("/ranking/0/origin"), None);
    }
}
