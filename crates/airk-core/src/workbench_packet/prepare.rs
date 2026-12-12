// SPDX-License-Identifier: Apache-2.0
//! Single-snapshot evidence filtering and exact-byte packing.

use super::*;
use std::collections::BTreeSet;

use serde_json::value::{RawValue, to_raw_value};

const ATTACHMENT_ENVELOPE_BYTES: usize =
    r#"{"schema":"airk.workbench.attachment/1","items":[]}"#.len();

struct Candidate {
    index: usize,
    encoded: Box<RawValue>,
    selected: bool,
}

#[derive(Default)]
struct Fit {
    count: usize,
    bytes: usize,
}

impl Fit {
    fn with(&self, row: &Candidate) -> Self {
        Self {
            count: self.count + 1,
            bytes: self.bytes + row.encoded.get().len(),
        }
    }

    fn attachment_bytes(&self) -> usize {
        if self.count == 0 {
            0
        } else {
            ATTACHMENT_ENVELOPE_BYTES + self.bytes + self.count - 1
        }
    }
}

struct EvidenceSelection {
    utf8: String,
    ids: Vec<Incarnation>,
    omissions: Vec<Omission>,
}

enum SelectionError {
    InvalidDraft,
    OversizedPins {
        ids: Vec<Incarnation>,
        required_bytes: u32,
        omissions: Vec<Omission>,
    },
}

fn refusal(reason: BlockReason) -> TurnOutcome {
    TurnOutcome::Blocked {
        reason,
        pin_ids: Vec::new(),
        required_bytes: None,
        attachment_budget_bytes: None,
        omissions: Vec::new(),
    }
}

/// The native caller holds the immutably captured draft for this click.
/// A newer revision can never be substituted for the viewed revision.
pub fn freeze_turn(
    draft: &TurnDraft,
    viewed_revision: Incarnation,
    packet_id: Incarnation,
) -> TurnResult {
    TurnResult {
        schema: ResultSchema::V1,
        outcome: prepare(draft, viewed_revision, packet_id),
    }
}

fn prepare(draft: &TurnDraft, viewed_revision: Incarnation, packet_id: Incarnation) -> TurnOutcome {
    if viewed_revision != draft.revision {
        return refusal(BlockReason::StalePreview);
    }
    if !nonzero(draft.revision) || draft.history.len() > MAX_ENTRIES {
        return refusal(BlockReason::InvalidDraft);
    }
    let cap = draft
        .attachment_budget_bytes
        .unwrap_or(DEFAULT_ATTACHMENT_BYTES);
    let mut request = TurnRequest {
        schema: RequestSchema::V1,
        packet_id,
        read_scope_id: draft.read_scope_id,
        destination: draft.destination.clone(),
        prompt: draft.prompt.clone(),
        history: draft
            .history
            .iter()
            .filter(|entry| entry.choice == HistoryChoice::Keep)
            .map(|entry| entry.entry.clone())
            .collect(),
        skill: draft.skill.clone(),
        context_enabled: draft.context_enabled,
        attachment_budget_bytes: cap,
        attachment_utf8: String::new(),
        packet_sha256: digest(&[]),
    };
    if request.validate_sections().is_err() {
        return refusal(BlockReason::InvalidDraft);
    }
    let mut selected = EvidenceSelection {
        utf8: String::new(),
        ids: Vec::new(),
        omissions: Vec::new(),
    };
    if draft.context_enabled {
        selected = match select(&draft.evidence, cap, draft.read_scope_id) {
            Ok(value) => value,
            Err(SelectionError::InvalidDraft) => return refusal(BlockReason::InvalidDraft),
            Err(SelectionError::OversizedPins {
                ids,
                required_bytes,
                omissions,
            }) => {
                return TurnOutcome::Blocked {
                    reason: BlockReason::OversizedPins,
                    pin_ids: ids,
                    required_bytes: Some(required_bytes),
                    attachment_budget_bytes: Some(cap),
                    omissions,
                };
            }
        };
    }
    request.packet_sha256 = digest(selected.utf8.as_bytes());
    request.attachment_utf8 = selected.utf8;
    if encoded_size(&request, MAX_TURN_REQUEST_JSON_BYTES).is_err() {
        return TurnOutcome::Blocked {
            reason: BlockReason::RequestTooLarge,
            pin_ids: Vec::new(),
            required_bytes: None,
            attachment_budget_bytes: Some(cap),
            omissions: selected.omissions,
        };
    }
    let receipt = PacketReceipt {
        packet_id,
        draft_revision: draft.revision,
        destination: draft.destination.clone(),
        packet_sha256: request.packet_sha256,
        attachment_bytes: request.attachment_bytes().len() as u32,
        attachment_budget_bytes: cap,
        context_enabled: draft.context_enabled,
        included_item_ids: selected.ids,
        omissions: selected.omissions,
    };
    TurnOutcome::Ready {
        request: Box::new(request),
        receipt,
    }
}

fn select(
    items: &[EvidenceDraft],
    cap: u32,
    scope: Sha256Digest,
) -> std::result::Result<EvidenceSelection, SelectionError> {
    let mut candidates = Vec::new();
    let mut omissions = vec![None; items.len()];
    let mut ids = BTreeSet::new();
    if items.len() > MAX_ENTRIES {
        return Err(SelectionError::InvalidDraft);
    }
    for (index, item) in items.iter().enumerate() {
        if !nonzero(item.id) || !ids.insert(item.id) {
            return Err(SelectionError::InvalidDraft);
        }
        if item.removed {
            omissions[index] = Some(omission(item.id, OmissionReason::UserRemoved, None));
            continue;
        }
        let evidence = material(item, Some(scope)).map_err(|_| SelectionError::InvalidDraft)?;
        if let Some(rule) = secrets::detect(evidence.origin, evidence.text) {
            omissions[index] = Some(omission(
                item.id,
                OmissionReason::SecretRedaction,
                Some(rule),
            ));
            continue;
        }
        let encoded = to_raw_value(&evidence).map_err(|_| SelectionError::InvalidDraft)?;
        candidates.push(Candidate {
            index,
            encoded,
            selected: item.pinned,
        });
    }

    let mut fit = candidates
        .iter()
        .filter(|candidate| candidate.selected)
        .fold(Fit::default(), |fit, row| fit.with(row));
    if fit.attachment_bytes() > cap as usize {
        return Err(SelectionError::OversizedPins {
            ids: candidates
                .iter()
                .filter(|row| row.selected)
                .map(|row| items[row.index].id)
                .collect(),
            required_bytes: fit.attachment_bytes() as u32,
            omissions: omissions.into_iter().flatten().collect(),
        });
    }
    for row in candidates
        .iter_mut()
        .filter(|candidate| !candidate.selected)
    {
        let next = fit.with(row);
        if next.attachment_bytes() <= cap as usize {
            row.selected = true;
            fit = next;
        } else {
            omissions[row.index] =
                Some(omission(items[row.index].id, OmissionReason::Budget, None));
        }
    }

    let (ids, items) = candidates
        .into_iter()
        .filter(|row| row.selected)
        .map(|row| (items[row.index].id, row.encoded))
        .unzip();
    let attachment = Attachment {
        schema: AttachmentSchema::V1,
        items,
    };
    Ok(EvidenceSelection {
        utf8: attachment
            .compact()
            .map_err(|_| SelectionError::InvalidDraft)?,
        ids,
        omissions: omissions.into_iter().flatten().collect(),
    })
}

/// Check a candidate with the same origin, byte and trim rules as packet preparation.
pub fn validate_evidence_draft(item: &EvidenceDraft) -> Result<()> {
    ensure!(nonzero(item.id), "evidence item identity is missing");
    material(item, None).map(|_| ())
}

impl EvidenceDraft {
    /// The selected excerpt after the same validation and edits used by a prepared attachment.
    pub fn reviewed_excerpt(&self) -> Result<&str> {
        Ok(material(self, None)?.text)
    }
}

fn material(
    item: &EvidenceDraft,
    scope: Option<Sha256Digest>,
) -> Result<AttachmentItem<&EvidenceOrigin, &str>> {
    validate_origin(&item.origin, item.lines, scope)?;
    let original = &item.original_text;
    ensure!(
        original.len() <= MAX_ITEM_TEXT_BYTES,
        "evidence original too large"
    );
    let (text, state): (&str, ExcerptState) = match &item.edit {
        EvidenceEdit::Original => (original, ExcerptState::Original),
        EvidenceEdit::Replace(replacement) => (replacement, ExcerptState::Edited),
        EvidenceEdit::Trim { start, end } => {
            ensure!(
                start < end && !inside_crlf(original, *start) && !inside_crlf(original, *end),
                "invalid evidence trim boundary"
            );
            let text = original
                .get(*start..*end)
                .ok_or_else(|| anyhow::anyhow!("invalid evidence UTF-8 trim"))?;
            (text, ExcerptState::Trimmed)
        }
    };
    ensure!(
        text.len() <= MAX_ITEM_TEXT_BYTES,
        "evidence replacement too large"
    );
    Ok(AttachmentItem {
        origin: &item.origin,
        lines: item.lines,
        state,
        text,
    })
}

fn inside_crlf(text: &str, at: usize) -> bool {
    text.as_bytes().get(at) == Some(&b'\n') && at > 0 && text.as_bytes().get(at - 1) == Some(&b'\r')
}

fn omission(
    item_id: Incarnation,
    reason: OmissionReason,
    secret_rule: Option<SecretRule>,
) -> Omission {
    Omission {
        item_id,
        reason,
        secret_rule,
    }
}
