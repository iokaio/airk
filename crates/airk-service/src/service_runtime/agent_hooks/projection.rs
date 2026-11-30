// SPDX-License-Identifier: Apache-2.0
//! Assemble case-specific syntax from checked text and typed operand spans.

use super::budget::ScanBudget;
use super::text::{OperandSpan, StructuralSpans};

/// Preserve physical line numbers and keep any two fragments separated by inert bytes
/// from joining into a new token. The caller chooses how to encode each typed operand.
pub(super) fn assemble<'s>(
    spans: &StructuralSpans<'s>,
    scan: &ScanBudget<'_>,
    mut operand: impl FnMut(&OperandSpan<'s>) -> Option<String>,
) -> Option<String> {
    let mut source = String::new();
    let mut line = 1;
    let mut prior_end = None;
    let mut live = spans.live.iter().peekable();
    let mut values = spans.operands.iter().peekable();
    while live.peek().is_some() || values.peek().is_some() {
        scan.charge_matches(1).ok()?;
        let take_operand = values.peek().is_some_and(|value| {
            live.peek()
                .is_none_or(|span| value.text.as_ptr().addr() < span.text.as_ptr().addr())
        });
        let (next, original, transformed) = if take_operand {
            let value = values.next()?;
            (value.line, value.text, Some(operand(value)?))
        } else {
            let span = live.next()?;
            if span.text.contains(['\u{2}', '\u{3}']) {
                return None;
            }
            (span.line, span.text, None)
        };
        if next < line {
            return None;
        }
        for missing in scan.iter(line..next) {
            missing.ok()?;
            source.push('\n');
        }
        let start = original.as_ptr().addr();
        if line == next && prior_end.is_some_and(|end| end != start) {
            source.push(' ');
        }
        let fragment = transformed.as_deref().unwrap_or(original);
        if fragment.contains('\n') {
            return None;
        }
        scan.charge_bytes(fragment.len()).ok()?;
        source.push_str(fragment);
        line = next;
        prior_end = Some(start + original.len());
    }
    Some(source)
}
