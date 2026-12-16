// SPDX-License-Identifier: Apache-2.0
//! Terminal controls for the native composer draft. Preparation and Send stay with the owner.
use super::{ErrorLine, ExitClass, Incarnation, TurnDraft, id};
use airk_core::workbench_packet::{
    DEFAULT_ATTACHMENT_BYTES, EvidenceDraft, EvidenceEdit, HistoryChoice, HistoryDraft,
    HistoryEntry, MAX_ATTACHMENT_BYTES, TurnOutcome, VisibleSkill, freeze_turn,
    validate_evidence_draft,
};
use airk_core::{combined_reads::QualifiedOrigin, identity::Sha256Digest};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

pub(super) const COMMANDS: &str = "/draft <prompt> | show
/context on|off|list|budget <bytes>|add <evidence JSON>
/context pin|unpin|remove|restore|original <id>
/context trim <id> <start-byte> <end-byte> | edit <id> <text>
/history list|add <entry JSON>|keep <number>|exclude <number>|undo <number>
/skill list|show|select <name>|base on|off|set <skill JSON>|clear";

use crate::agents::skills::release_skills;

const ACTIVE_EVIDENCE_LIMIT: usize = 128;
const REMOVED_EVIDENCE_LIMIT: usize = 32;

#[derive(Clone, Default)]
pub(super) struct DraftEdits {
    pub(super) source_hashes: BTreeMap<Incarnation, (QualifiedOrigin, Sha256Digest)>,
    pub(super) screen_summaries: BTreeMap<Incarnation, String>,
    pub(super) cut_excerpt_notices: BTreeMap<Incarnation, &'static str>,
    pub(super) removed_evidence: VecDeque<EvidenceDraft>,
    pub(super) last_evicted: Option<EvidenceDraft>,
    base: bool,
    activity: Option<String>,
    previous_history: BTreeMap<usize, HistoryChoice>,
}

pub(super) enum Action {
    Display(Value),
    Changed,
    Unhandled,
}

impl DraftEdits {
    pub(super) fn evidence<'a>(
        &'a self,
        draft: &'a TurnDraft,
    ) -> impl Iterator<Item = &'a EvidenceDraft> {
        draft.evidence.iter().chain(&self.removed_evidence)
    }

    pub(super) fn require_evidence_room(draft: &TurnDraft) -> Result<(), ErrorLine> {
        if draft.evidence.len() >= ACTIVE_EVIDENCE_LIMIT {
            return Err(ErrorLine::new(
                ExitClass::Refused,
                "workbench_draft_full",
                false,
                "The draft can hold 128 active items. Remove another evidence item first.",
            ));
        }
        Ok(())
    }

    fn discard_metadata(&mut self, key: Incarnation) {
        self.source_hashes.remove(&key);
        self.screen_summaries.remove(&key);
        self.cut_excerpt_notices.remove(&key);
    }

    pub(super) fn keep_removed(&mut self, mut item: EvidenceDraft) {
        item.removed = true;
        if self.removed_evidence.len() == REMOVED_EVIDENCE_LIMIT
            && let Some(oldest) = self.removed_evidence.pop_front()
        {
            self.discard_metadata(oldest.id);
            self.last_evicted = Some(oldest);
        }
        self.removed_evidence.push_back(item);
    }

    pub(super) fn forget_removed(&mut self) {
        while let Some(item) = self.removed_evidence.pop_front() {
            self.discard_metadata(item.id);
        }
    }

    pub(super) fn change_evidence(
        &mut self,
        draft: &mut TurnDraft,
        key: Incarnation,
        action: &str,
        text: &str,
    ) -> Result<(), ErrorLine> {
        let active = draft.evidence.iter().position(|item| item.id == key);
        let removed = self.removed_evidence.iter().position(|item| item.id == key);
        match (action, text, active, removed) {
            ("remove", "", Some(index), _) => {
                self.keep_removed(draft.evidence.remove(index));
                return Ok(());
            }
            ("restore", "", _, Some(index)) => {
                Self::require_evidence_room(draft)?;
                let mut item = self
                    .removed_evidence
                    .remove(index)
                    .expect("position exists");
                item.removed = false;
                draft.evidence.push(item);
                return Ok(());
            }
            ("remove", "", None, Some(_)) | ("restore", "", Some(_), None) => return Ok(()),
            ("forget", "", Some(index), _) => {
                draft.evidence.remove(index);
                self.discard_metadata(key);
                return Ok(());
            }
            ("forget", "", _, Some(index)) => {
                self.removed_evidence.remove(index);
                self.discard_metadata(key);
                return Ok(());
            }
            _ => {}
        }
        let item = active
            .map(|index| &mut draft.evidence[index])
            .or_else(|| removed.and_then(|index| self.removed_evidence.get_mut(index)))
            .ok_or_else(|| refusal("The selected evidence item is unavailable."))?;
        let mut proposed = item.clone();
        match (action, text) {
            ("pin" | "unpin", "") => proposed.pinned = action == "pin",
            ("original", "") => proposed.edit = EvidenceEdit::Original,
            ("edit", text) => proposed.edit = EvidenceEdit::Replace(text.into()),
            ("trim", text) => {
                let (start, end) = word(text);
                let (Ok(start), Ok(end)) = (start.parse(), end.parse()) else {
                    return Err(refusal("Use two original UTF-8 byte offsets for a trim."));
                };
                proposed.edit = EvidenceEdit::Trim { start, end };
            }
            _ => return Err(refusal("Choose an evidence action from /help commands.")),
        }
        validate_evidence_draft(&proposed)
            .map_err(|_| refusal("The evidence edit or trim is invalid."))?;
        *item = proposed;
        Ok(())
    }

    pub(super) fn apply(
        &mut self,
        draft: &mut TurnDraft,
        verb: &str,
        arg: &str,
    ) -> Result<Action, ErrorLine> {
        match (verb, arg) {
            ("/draft", "show") => return Ok(Action::Display(json!(draft))),
            ("/context", "list") => {
                return Ok(Action::Display(json!(
                    self.evidence(draft).collect::<Vec<_>>()
                )));
            }
            ("/history", "list") => return Ok(Action::Display(json!(draft.history))),
            ("/skill", "show") => return Ok(Action::Display(json!(draft.skill))),
            ("/skill", "list") => {
                let (base, activities) = release_skills();
                return Ok(Action::Display(
                    json!({"base":base,"activities":activities}),
                ));
            }
            ("/draft" | "/context" | "/history" | "/skill", _) => {}
            (verb, _) if verb.starts_with('/') => return Ok(Action::Unhandled),
            _ => {}
        }

        let mut proposed = draft.clone();
        let mut edits = self.clone();
        match verb {
            "/context" => edits.context(&mut proposed, arg)?,
            "/history" => edits.history(&mut proposed, arg)?,
            "/skill" => edits.skill(&mut proposed, arg)?,
            _ => proposed.prompt = arg.to_owned(),
        }
        proposed.revision = id()?;
        if matches!(
            freeze_turn(&proposed, proposed.revision, proposed.revision).outcome,
            TurnOutcome::Blocked {
                reason: airk_core::workbench_packet::BlockReason::InvalidDraft,
                ..
            }
        ) {
            return Err(refusal("The edit is outside the native draft bounds."));
        }
        *draft = proposed;
        *self = edits;
        Ok(Action::Changed)
    }

    fn history(&mut self, draft: &mut TurnDraft, arg: &str) -> Result<(), ErrorLine> {
        let (action, value) = word(arg);
        if action == "add" {
            if draft.history.len() >= 128 {
                return Err(refusal("The draft already holds 128 history entries."));
            }
            let entry: HistoryEntry = parse(value)?;
            draft.history.push(HistoryDraft {
                entry,
                choice: HistoryChoice::Keep,
            });
            return Ok(());
        }
        let index = value
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .ok_or_else(|| refusal("Use the one-based history entry number."))?;
        let entry = draft
            .history
            .get_mut(index)
            .ok_or_else(|| refusal("The selected history entry is unavailable."))?;
        let choice = match action {
            "keep" => HistoryChoice::Keep,
            "exclude" => HistoryChoice::Exclude,
            "undo" => self
                .previous_history
                .remove(&index)
                .ok_or_else(|| refusal("The selected entry has no choice to undo."))?,
            _ => return Err(refusal("Choose history keep, exclude or undo.")),
        };
        if action != "undo" && choice != entry.choice {
            self.previous_history.insert(index, entry.choice);
        }
        entry.choice = choice;
        Ok(())
    }

    fn skill(&mut self, draft: &mut TurnDraft, arg: &str) -> Result<(), ErrorLine> {
        let (action, value) = word(arg);
        match (action, value) {
            ("clear", "") => {
                self.base = false;
                self.activity = None;
                draft.skill = None;
                return Ok(());
            }
            ("set", value) => {
                self.base = false;
                self.activity = None;
                draft.skill = Some(parse(value)?);
                return Ok(());
            }
            ("base", "on" | "off") => self.base = value == "on",
            ("select", value) => self.activity = (!value.is_empty()).then(|| value.to_owned()),
            _ => {
                return Err(refusal(
                    "Choose a release skill, base instruction, or explicit skill.",
                ));
            }
        }
        let (base, activities) = release_skills();
        let activity = self
            .activity
            .as_deref()
            .map(|name| {
                activities
                    .into_iter()
                    .find(|row| row.name == name)
                    .ok_or_else(|| refusal("Unknown release skill. Use /skill list."))
            })
            .transpose()?;
        let name = activity
            .as_ref()
            .map_or("Base instruction", |row| row.name.as_str());
        let text = [
            self.base.then_some(base),
            activity.as_ref().map(|row| row.text.as_str()),
        ]
        .into_iter()
        .flatten()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
        draft.skill = (!text.is_empty()).then(|| VisibleSkill {
            name: name.into(),
            text,
        });
        Ok(())
    }

    fn context(&mut self, draft: &mut TurnDraft, arg: &str) -> Result<(), ErrorLine> {
        let (action, rest) = word(arg);
        match (action, rest) {
            ("on" | "off", "") => draft.context_enabled = action == "on",
            ("budget", rest) => {
                let bytes = rest
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (DEFAULT_ATTACHMENT_BYTES..=MAX_ATTACHMENT_BYTES).contains(n))
                    .ok_or_else(|| {
                        refusal("Use a context budget from 4096 through 32768 bytes.")
                    })?;
                draft.attachment_budget_bytes = Some(bytes);
            }
            ("add", rest) => {
                let item: EvidenceDraft = parse(rest)?;
                if self.evidence(draft).any(|row| row.id == item.id) {
                    return Err(refusal("The evidence ID already exists."));
                }
                validate_evidence_draft(&item)
                    .map_err(|_| refusal("The evidence origin or excerpt is invalid."))?;
                if item.removed {
                    self.keep_removed(item);
                } else {
                    Self::require_evidence_room(draft)?;
                    draft.evidence.push(item);
                }
            }
            (action, rest) => {
                let (key, text) = word(rest);
                let key: Incarnation = key
                    .parse()
                    .map_err(|_| refusal("Use an evidence ID from /context list."))?;
                self.change_evidence(draft, key, action, text)?;
            }
        }
        Ok(())
    }
}

fn word(text: &str) -> (&str, &str) {
    text.split_once(' ').unwrap_or((text, ""))
}

fn parse<T: DeserializeOwned>(text: &str) -> Result<T, ErrorLine> {
    serde_json::from_str(text)
        .map_err(|_| refusal("Expected the native JSON fields for this draft action."))
}

fn refusal(message: &str) -> ErrorLine {
    ErrorLine::new(ExitClass::Refused, "invalid_draft", false, message)
}
