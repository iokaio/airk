// SPDX-License-Identifier: Apache-2.0
//! Reviewer-entered comparisons and decisions, saved through the project record owner.
use super::{Chat, Context, ErrorLine, Panels, id, owner_error, search::SearchBinding, show_value};
use airk_core::{
    identity::Incarnation,
    index_catalog::IndexId,
    workbench_packet::EvidenceOrigin,
    workbench_records::{
        Disposition, DispositionAction as Action, DispositionCitation, DispositionEvidence,
        LineRange, ProjectDispositionOutcome as Row, SourceLocator, WorkbenchId,
        reads::WorkReadClass,
    },
};
use std::fmt::Write;

#[derive(Default)]
pub(super) struct DecisionReview {
    draft: Option<Draft>,
    reopened: Option<(IndexId, WorkbenchId, Vec<WorkbenchId>)>,
    body: String,
    side: String,
    pub status: String,
}

struct Draft {
    id: WorkbenchId,
    owner: IndexId,
    binding: SearchBinding,
    revision: Incarnation,
    disposition: Disposition,
    evidence: Vec<DispositionEvidence>,
    sources: String,
    subject: String,
    first: String,
    second: String,
    basis: String,
    author: String,
    armed: bool,
}

fn labels(kind: Disposition) -> (&'static str, &'static str, &'static str) {
    match kind {
        Disposition::RequestOwnerApproval => {
            ("Recommendation", "Recommended remedy", "Alternative")
        }
        Disposition::OfferPatch => ("Offer patch", "Candidate", "Verification"),
        Disposition::HoldSignOff => ("Hold sign-off", "Reported outcome", "Observed evidence"),
        Disposition::AcceptWording => ("Wording review", "Earlier wording", "Proposed wording"),
    }
}

impl Draft {
    fn text(&self) -> String {
        let (_, first, second) = labels(self.disposition);
        let mut text = self.subject.clone();
        for (label, value) in [
            (first, &self.first),
            (second, &self.second),
            ("Basis", &self.basis),
        ] {
            if !value.is_empty() {
                let _ = write!(text, "\n\n{label}\n{value}");
            }
        }
        text
    }
}

impl DecisionReview {
    pub fn save_action(&self) -> Option<(bool, WorkbenchId)> {
        self.draft
            .as_ref()
            .filter(|d| {
                [&d.subject, &d.first, &d.second, &d.basis, &d.author]
                    .iter()
                    .all(|field| !field.is_empty())
            })
            .map(|d| (d.armed, d.id))
    }

    pub fn cancel_save(&mut self) {
        if let Some(draft) = &mut self.draft {
            draft.armed = false;
        }
        self.status = "Local review draft".into();
    }

    pub fn panels(&self, activity: Option<&super::activity::TurnActivity>) -> Panels {
        if let Some(draft) = &self.draft {
            use super::views::PanelLine;
            let mut side_lines = vec![PanelLine::text(draft.sources.trim_end())];
            if let Some(activity) = activity {
                side_lines.extend(activity.panel_lines());
            }
            let mut main_lines = Vec::new();
            if draft.disposition == Disposition::RequestOwnerApproval {
                main_lines.push(PanelLine::text(&draft.subject));
                for (badge, content) in [
                    ("Recommended", &draft.first),
                    ("Alternative", &draft.second),
                ] {
                    if !content.is_empty() {
                        main_lines.push(PanelLine::tagged(badge, content));
                    }
                }
                if !draft.basis.is_empty() {
                    main_lines.push(PanelLine::tagged("Decision pending", &draft.basis));
                    main_lines.push(PanelLine::tagged(
                        "Awaiting owner",
                        "Owner approval required",
                    ));
                }
            }
            return Panels {
                label: labels(draft.disposition).0,
                body: if main_lines.is_empty() {
                    draft.text()
                } else {
                    PanelLine::plain(&main_lines)
                },
                main_lines,
                side: Some(("Indexed sources and turn", PanelLine::plain(&side_lines))),
                side_lines,
                revision_notice: activity.and_then(|a| a.revision_notice),
                footer: Some(if draft.armed {
                    "F2 Confirm save  Esc Back  F3 Full details  F1 Actions  PgUp/PgDn"
                } else if self.save_action().is_some() {
                    "S Save decision  F2 Run  F3 Full details  F1 Actions  PgUp/PgDn"
                } else {
                    "F2 Run  F3 Full details  F1 Actions  PgUp/PgDn"
                }),
                ..Default::default()
            };
        }
        Panels {
            label: if self.status.starts_with("Indexed worksheet") {
                "Output worksheet"
            } else {
                "Local decision"
            },
            body: self.body.clone(),
            side: (!self.side.is_empty()).then(|| ("Citations and details", self.side.clone())),
            footer: Some("F2 Run  F3 Full receipt  F1 Actions  PgUp/PgDn"),
            ..Default::default()
        }
    }
}

fn usage(message: &str) -> ErrorLine {
    owner_error("workbench_disposition_review", message)
}

impl Chat {
    fn start_decision(&self, args: &str) -> Result<Draft, ErrorLine> {
        let (kind, number) = args.split_once(' ').unwrap_or((args, "1"));
        let disposition = match kind {
            "approval" => Disposition::RequestOwnerApproval,
            "patch" => Disposition::OfferPatch,
            "hold" => Disposition::HoldSignOff,
            "wording" => Disposition::AcceptWording,
            _ => {
                return Err(usage(
                    "Choose approval, patch, hold or wording and an optional owning evidence number.",
                ));
            }
        };
        let binding = self.scope.search_binding()?;
        let mut evidence = Vec::new();
        let mut sources = String::new();
        let mut owner = None;
        let number: usize = number
            .parse()
            .map_err(|_| usage("Choose an owning evidence number."))?;
        for (n, item) in self
            .draft
            .evidence
            .iter()
            .enumerate()
            .filter(|(_, item)| !item.removed)
        {
            let EvidenceOrigin::Source(source) = &item.origin else {
                return Err(usage(
                    "Remove screen context before citing indexed sources in a decision.",
                ));
            };
            if !binding.in_scope(source) {
                return Err(usage(
                    "Select indexed evidence from this project before preparing this decision.",
                ));
            }
            if n + 1 == number {
                owner = Some(source.index_id);
            }
            let _ = writeln!(
                sources,
                "{} · Indexed version {}",
                source.source_relative_path, source.publication.generation
            );
            evidence.push(DispositionEvidence {
                id: item
                    .id
                    .try_into()
                    .map_err(|_| usage("Invalid evidence identifier."))?,
                excerpt: Some(
                    item.reviewed_excerpt()
                        .map_err(|_| usage("Invalid reviewed excerpt."))?
                        .to_owned(),
                ),
                locator: SourceLocator {
                    index_id: source.index_id,
                    source_root_id: source.source_root_id,
                    source_relative_path: source.source_relative_path.clone(),
                    publication: source.publication.token,
                    content_sha256: self
                        .edits
                        .source_hashes
                        .get(&item.id)
                        .filter(|(origin, _)| origin == source)
                        .map(|(_, hash)| *hash),
                    lines: item.lines.map(|r| LineRange {
                        first: r.first,
                        last: r.last,
                    }),
                },
            });
        }
        Ok(Draft {
            id: id()?
                .try_into()
                .map_err(|_| usage("Could not start a decision."))?,
            owner: owner.ok_or_else(|| usage("Choose the owning entry from /evidence."))?,
            binding,
            revision: self.draft.revision,
            disposition,
            evidence,
            sources,
            subject: String::new(),
            first: String::new(),
            second: String::new(),
            basis: String::new(),
            author: String::new(),
            armed: false,
        })
    }

    pub fn worksheet(&mut self, cx: &mut Context, args: &str) -> Result<(), ErrorLine> {
        let invalid = || {
            usage("Enter two evidence numbers followed by | expected present | expected absent.")
        };
        let mut values = args.split('|').map(str::trim);
        let indices = values
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .map(str::parse::<usize>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| invalid())?;
        let [first, second] = indices.as_slice() else {
            return Err(invalid());
        };
        let (Some(present), Some(absent)) = (values.next(), values.next()) else {
            return Err(invalid());
        };
        let scope_note = values.next().unwrap_or_default();
        if values.next().is_some() || present.is_empty() || absent.is_empty() || present == absent {
            return Err(invalid());
        }
        let binding = self.scope.search_binding()?;
        let get = |number: usize| {
            let item = number
                .checked_sub(1)
                .and_then(|n| self.draft.evidence.get(n))
                .filter(|row| !row.removed)
                .ok_or_else(invalid)?;
            let EvidenceOrigin::Source(source) = &item.origin else {
                return Err(invalid());
            };
            if !binding.in_scope(source) {
                return Err(invalid());
            }
            Ok((item, source))
        };
        let (a, left) = get(*first)?;
        let (b, right) = get(*second)?;
        if left.index_id != right.index_id
            || left.source_root_id != right.source_root_id
            || left.publication != right.publication
            || left.source_relative_path != right.source_relative_path
        {
            return Err(usage(
                "Select two indexed passages from the same output and publication.",
            ));
        }
        let evidence = [a, b];
        let found = |literal: &str| {
            evidence
                .iter()
                .any(|row| row.original_text.contains(literal))
        };
        let display = |literal, expected| {
            if found(literal) {
                if expected {
                    "Found · Passed"
                } else {
                    "Found · Failed"
                }
            } else {
                "No match in selected excerpts · Unverified"
            }
        };
        let body = format!(
            "Expected present · {present}\n{}\n\nExpected absent · {absent}\n{}",
            display(present, true),
            display(absent, false)
        );
        self.decision = DecisionReview {
            body: body.clone(),
            side: format!(
                "{} · Indexed version {}\nOnly the selected output passages were inspected.{}",
                left.source_relative_path,
                left.publication.generation,
                if scope_note.is_empty() {
                    String::new()
                } else {
                    format!("\n\nReviewer scope\n{scope_note}")
                }
            ),
            status: "Indexed worksheet · Selected output only".into(),
            ..Default::default()
        };
        show_value(
            cx,
            &mut self.retained_result,
            &serde_json::json!({"publication":left.publication,"locator":left.source_relative_path,"selected":[a.id,b.id],"observations":body,"reviewer_scope":scope_note}),
            &self.decision.panels(None).summary(),
        )
    }

    pub fn decision(&mut self, cx: &mut Context, args: &str) -> Result<(), ErrorLine> {
        let (verb, rest) = args.split_once(' ').unwrap_or((args, ""));
        if verb == "new" {
            let draft = self.start_decision(rest)?;
            self.decision = DecisionReview {
                status: "Local review draft".into(),
                draft: Some(draft),
                ..Default::default()
            };
        } else if verb == "reopen" {
            let (index, id) = self.reopen_address(
                rest,
                WorkReadClass::ReviewNote,
                "That row is not a review note. Choose a number labeled Review note on the current Records page.",
            )?;
            self.decision = Default::default();
            let result = self.disposition(index, id, Action::Reopen)?;
            if !matches!(&result, Row::Found {id:found,..} if *found==id)
                && !matches!(&result, Row::Missing | Row::Expired | Row::RecordingOff)
            {
                return Err(usage("The receipt does not identify this saved decision."));
            }
            self.decision.apply(index, id, &result);
            return show_value(
                cx,
                &mut self.retained_result,
                &result,
                &self.decision.panels(None).summary(),
            );
        } else if matches!(verb, "note" | "citation") {
            let (index, id, citations) = self
                .decision
                .reopened
                .as_ref()
                .ok_or_else(|| usage("Reopen a decision before reading its details."))?;
            let record_id = if verb == "note" {
                if !rest.is_empty() {
                    return Err(usage("Use /review note to read the reopened decision."));
                }
                *id
            } else {
                let n: usize = rest
                    .parse()
                    .map_err(|_| usage("Choose an available citation number."))?;
                *n.checked_sub(1)
                    .and_then(|i| citations.get(i))
                    .ok_or_else(|| usage("Choose an available citation number."))?
            };
            let result = self.disposition(*index, *id, Action::ReadDetail { record_id })?;
            self.decision.body = match &result {
                Row::NoteDetail { id, text } if verb == "note" && *id == record_id => text.clone(),
                Row::EvidenceDetail {
                    id,
                    locator,
                    excerpt,
                    snapshot_status,
                    ..
                } if verb == "citation" && *id == record_id => format!(
                    "{}\n{}",
                    citation_label(locator, *snapshot_status),
                    excerpt.as_deref().unwrap_or("Excerpt unavailable")
                ),
                Row::Expired | Row::Missing | Row::RecordingOff => "Detail unavailable".into(),
                _ => {
                    return Err(usage(
                        "The returned detail does not identify the selected record.",
                    ));
                }
            };
            return show_value(
                cx,
                &mut self.retained_result,
                &result,
                &self.decision.panels(None).summary(),
            );
        }
        let draft = self
            .decision
            .draft
            .as_mut()
            .ok_or_else(|| usage("Start with /review new or reopen an existing decision."))?;
        match verb {
            "new" | "" => {}
            "subject" | "first" | "second" | "basis" | "author" if !rest.trim().is_empty() => {
                draft.armed = false;
                let field = match verb {
                    "subject" => &mut draft.subject,
                    "first" => &mut draft.first,
                    "second" => &mut draft.second,
                    "basis" => &mut draft.basis,
                    _ => &mut draft.author,
                };
                *field = rest.trim().to_owned();
                self.decision.status = "Local review draft".into();
            }
            "save" if rest.is_empty() => {
                if [
                    &draft.subject,
                    &draft.first,
                    &draft.second,
                    &draft.basis,
                    &draft.author,
                ]
                .iter()
                .any(|value| value.is_empty())
                {
                    return Err(usage(
                        "Enter the subject, first, second, basis and author fields before saving.",
                    ));
                }
                draft.binding.verify_scope(&self.scope.search_binding()?)?;
                draft.armed = true;
                self.decision.status = format!(
                    "{} in {} · {} · Recorded by {}\nF2 confirms this save. Esc returns to the draft.",
                    match draft.disposition {
                        Disposition::RequestOwnerApproval => "Save recommendation",
                        Disposition::OfferPatch => "Offer patch",
                        Disposition::HoldSignOff => "Save hold decision",
                        Disposition::AcceptWording => "Accept wording",
                    },
                    draft.binding.name(draft.owner),
                    citation_count(draft.evidence.len()),
                    draft.author
                );
            }
            "confirm" if draft.armed && (rest.is_empty() || rest == draft.id.to_string()) => {
                if self.draft.revision != draft.revision {
                    return Err(usage(
                        "The evidence draft changed. Prepare the decision again.",
                    ));
                }
                draft.binding.verify_scope(&self.scope.search_binding()?)?;
                draft.armed = false;
                let (index, id) = (draft.owner, draft.id);
                let action = Action::Save {
                    disposition: draft.disposition,
                    author: draft.author.clone(),
                    text: draft.text(),
                    evidence: draft.evidence.clone(),
                };
                let result = self.disposition(index, id, action)?;
                if matches!(&result, Row::Saved { id: saved, .. } if *saved == id) {
                    self.decision.apply(index, id, &result);
                } else if matches!(&result, Row::RecordingOff) {
                    self.decision.status = "Recording off · Decision draft retained".into();
                } else {
                    return Err(usage(
                        "Save could not be confirmed. The reviewed draft is still available.",
                    ));
                }
                return show_value(
                    cx,
                    &mut self.retained_result,
                    &result,
                    &self.decision.panels(None).summary(),
                );
            }
            _ => {
                return Err(usage(
                    "Use /review new, subject, first, second, basis, author, save, confirm or reopen.",
                ));
            }
        }
        let value = serde_json::json!({"decision_id":draft.id,"index_id":draft.owner,"disposition":draft.disposition,
            "text":draft.text(),"author":draft.author,"citations":draft.evidence,"status":self.decision.status});
        show_value(
            cx,
            &mut self.retained_result,
            &value,
            &self.decision.panels(None).summary(),
        )
    }
}

impl DecisionReview {
    fn apply(&mut self, index: IndexId, id: WorkbenchId, result: &Row) {
        self.draft = None;
        self.body.clear();
        self.side.clear();
        self.reopened = None;
        self.status = match result {
            Row::Saved {
                id: found,
                evidence,
                evidence_omitted,
                ..
            } if *found == id => {
                self.body = "Decision saved. Open Records to find it again.".into();
                for locator in evidence.iter().filter_map(|item| item.locator.as_ref()) {
                    let _ = writeln!(self.side, "{}", citation_location(locator));
                }
                if self.side.is_empty() && !evidence.is_empty() {
                    self.body.push_str("\nThe receipt includes a citation count. Open the saved decision for citation locations.");
                }
                format!(
                    "Saved · {}{}",
                    citation_count(evidence.len()),
                    if *evidence_omitted {
                        " · Evidence omitted"
                    } else {
                        ""
                    }
                )
            }
            Row::Found {
                id: found,
                author,
                disposition,
                citations,
                ..
            } if *found == id => {
                self.body = format!(
                    "{}\nRecorded by {author}\nOpen the saved note with /review note.",
                    labels(*disposition).0
                );
                let mut available = Vec::new();
                for citation in citations {
                    match citation {
                        DispositionCitation::Available {
                            id,
                            locator,
                            snapshot_status,
                        } => {
                            available.push(*id);
                            let _ = writeln!(
                                self.side,
                                "{}  {}",
                                available.len(),
                                citation_label(locator, *snapshot_status)
                            );
                        }
                        DispositionCitation::Unavailable { reason, .. } => {
                            let _ = writeln!(
                                self.side,
                                "Unavailable · {}",
                                reason
                                    .code()
                                    .trim_start_matches("workbench_disposition_")
                                    .replace('_', " ")
                            );
                        }
                    }
                }
                self.reopened = Some((index, id, available));
                format!("Reopened · {}", citation_count(citations.len()))
            }
            Row::RecordingOff => "Recording off · No decision saved".into(),
            Row::Missing => "Decision missing".into(),
            Row::Expired => "Decision expired".into(),
            _ => "Decision unavailable".into(),
        }
    }
}

fn citation_count(count: usize) -> String {
    let label = if count == 1 { "citation" } else { "citations" };
    format!("{count} {label}")
}

fn citation_location(locator: &SourceLocator) -> String {
    let path = &locator.source_relative_path;
    match locator.lines {
        Some(lines) if lines.first == lines.last => format!("{path}:{}", lines.first),
        Some(lines) => format!("{path}:{}–{}", lines.first, lines.last),
        None => path.clone(),
    }
}

fn citation_label(
    locator: &SourceLocator,
    status: airk_core::workbench_records::SnapshotStatus,
) -> String {
    match crate::cli::case::snapshot_notice(status) {
        Some(notice) => format!("{} · {notice}", citation_location(locator)),
        None => citation_location(locator),
    }
}
