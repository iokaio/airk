// SPDX-License-Identifier: Apache-2.0
//! Terminal controls for the native composer draft. Preparation and Send stay with the owner.
use super::{Context, ErrorLine, ExitClass, Incarnation, TurnDraft, id};
use crate::cli::{Output, json_line, print_json};
use airk_core::workbench_packet::{
    DEFAULT_ATTACHMENT_BYTES, EvidenceDraft, EvidenceEdit, HistoryChoice, HistoryDraft,
    HistoryEntry, MAX_ATTACHMENT_BYTES, TurnOutcome, VisibleSkill, freeze_turn,
    validate_evidence_draft,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) const COMMANDS: &str = "/draft <prompt> | show
/context on|off|list|budget <bytes>|add <evidence JSON>
/context pin|unpin|remove|restore|original <id>
/context trim <id> <start-byte> <end-byte> | edit <id> <text>
/history list|add <entry JSON>|keep <number>|exclude <number>|undo <number>
/skill list|show|select <name>|base on|off|set <skill JSON>|clear";

const HELP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../airk-mcp/src/help/docs.md"
));

#[derive(Clone, Default)]
pub(super) struct DraftEdits {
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
    pub(super) fn apply(
        &mut self,
        draft: &mut TurnDraft,
        verb: &str,
        arg: &str,
    ) -> Result<Action, ErrorLine> {
        match (verb, arg) {
            ("/draft", "show") => return Ok(Action::Display(json!(draft))),
            ("/context", "list") => return Ok(Action::Display(json!(draft.evidence))),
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
            "/context" => context(&mut proposed, arg)?,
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
}

fn context(draft: &mut TurnDraft, arg: &str) -> Result<(), ErrorLine> {
    let (action, rest) = word(arg);
    match (action, rest) {
        ("on" | "off", "") => draft.context_enabled = action == "on",
        ("budget", rest) => {
            let bytes = rest
                .parse::<u32>()
                .ok()
                .filter(|n| (DEFAULT_ATTACHMENT_BYTES..=MAX_ATTACHMENT_BYTES).contains(n))
                .ok_or_else(|| refusal("Use a context budget from 4096 through 32768 bytes."))?;
            draft.attachment_budget_bytes = Some(bytes);
        }
        ("add", rest) => {
            let item: EvidenceDraft = parse(rest)?;
            if draft.evidence.len() >= 128 || draft.evidence.iter().any(|row| row.id == item.id) {
                return Err(refusal(
                    "Context is full or the evidence ID already exists.",
                ));
            }
            validate_evidence_draft(&item)
                .map_err(|_| refusal("The evidence origin or excerpt is invalid."))?;
            draft.evidence.push(item);
        }
        (action, rest) => {
            let (key, text) = word(rest);
            let key: Incarnation = key
                .parse()
                .map_err(|_| refusal("Use an evidence ID from /context list."))?;
            let item = draft
                .evidence
                .iter_mut()
                .find(|item| item.id == key)
                .ok_or_else(|| refusal("The selected evidence item is unavailable."))?;
            match (action, text) {
                ("pin" | "unpin", "") => item.pinned = action == "pin",
                ("remove" | "restore", "") => item.removed = action == "remove",
                ("original", "") => item.edit = EvidenceEdit::Original,
                ("edit", text) => item.edit = EvidenceEdit::Replace(text.into()),
                ("trim", text) => {
                    let (start, end) = word(text);
                    let (Ok(start), Ok(end)) = (start.parse(), end.parse()) else {
                        return Err(refusal("Use two original UTF-8 byte offsets for a trim."));
                    };
                    item.edit = EvidenceEdit::Trim { start, end };
                }
                _ => return Err(refusal("Choose a context action from /help.")),
            }
            validate_evidence_draft(item)
                .map_err(|_| refusal("The evidence edit or trim is invalid."))?;
        }
    }
    Ok(())
}

fn word(text: &str) -> (&str, &str) {
    text.split_once(' ').unwrap_or((text, ""))
}

fn release_skills() -> (&'static str, Vec<VisibleSkill>) {
    let mut base = "";
    let mut activities = Vec::new();
    let mut topic_skills = Vec::new();
    for topic in HELP.split("\n## ").skip(1) {
        let Some((topic, body)) = topic.split_once('\n') else {
            continue;
        };
        if !topic.starts_with("workbench-") {
            continue;
        }
        for section in body.split("\n### ").skip(1) {
            let Some((heading, content)) = section.split_once('\n') else {
                continue;
            };
            let Some(text) = content.lines().find(|line| !line.trim().is_empty()) else {
                continue;
            };
            match (topic, heading) {
                ("workbench-instructions", "Inspect the base instruction") => base = text,
                ("workbench-activity-skills", name) => activities.push(VisibleSkill {
                    name: name.into(),
                    text: text.into(),
                }),
                (_, "Activity instruction") => {
                    let name = topic["workbench-".len()..].replace('-', " ");
                    let mut chars = name.chars();
                    if let Some(initial) = chars.next() {
                        topic_skills.push(VisibleSkill {
                            name: format!("{}{}", initial.to_ascii_uppercase(), chars.as_str()),
                            text: text.into(),
                        });
                    }
                }
                _ => {}
            }
        }
    }
    activities.extend(topic_skills);
    (base, activities)
}

fn parse<T: DeserializeOwned>(text: &str) -> Result<T, ErrorLine> {
    serde_json::from_str(text)
        .map_err(|_| refusal("Expected the native JSON fields for this draft action."))
}

fn refusal(message: &str) -> ErrorLine {
    ErrorLine::new(ExitClass::Refused, "invalid_draft", false, message)
}

pub(super) fn display(cx: &mut Context, value: &Value) -> u8 {
    match cx.output {
        Output::Text => print_json(cx, value),
        Output::Json => json_line(cx, value),
    }
}
