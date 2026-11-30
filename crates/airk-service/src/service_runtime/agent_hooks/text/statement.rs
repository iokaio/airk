// SPDX-License-Identifier: Apache-2.0
//! Per-line evidence from the existing reader's live fragments and literal operands.

use super::data::MAX_DATA_LINES;
use super::{OperandKind, Result, ScanBudget, TextError, TextFormat, statement_lines};
use std::{mem, ops::Range, str};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::service_runtime::agent_hooks) enum StatementKind {
    Live,
    Operand(OperandKind),
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::service_runtime::agent_hooks) struct StatementPart {
    pub(in crate::service_runtime::agent_hooks) kind: StatementKind,
    /// Zero-based byte range of this fragment's text in the original file.
    pub(in crate::service_runtime::agent_hooks) source: Range<usize>,
    /// Source range including the delimiters of a verified operand.
    pub(in crate::service_runtime::agent_hooks) syntax: Range<usize>,
    /// Byte range of the same fragment in StatementLine::text.
    pub(in crate::service_runtime::agent_hooks) view: Range<usize>,
    /// Unseen source bytes before this fragment, including any run at line start.
    pub(in crate::service_runtime::agent_hooks) gap_before: Option<Range<usize>>,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::service_runtime::agent_hooks) struct StatementLine {
    pub(in crate::service_runtime::agent_hooks) line: usize,
    /// Original live text and typed operand bodies. A space in a gap has no source range.
    pub(in crate::service_runtime::agent_hooks) text: String,
    pub(in crate::service_runtime::agent_hooks) parts: Vec<StatementPart>,
    pub(in crate::service_runtime::agent_hooks) trailing_gap: Option<Range<usize>>,
    pub(in crate::service_runtime::agent_hooks) has_hidden_gap: bool,
}

impl StatementLine {
    /// For callers whose grammar requires a complete, contiguous physical statement.
    #[allow(
        dead_code,
        reason = "Phase 6C installs the statement consumers separately"
    )]
    pub(in crate::service_runtime::agent_hooks) fn contiguous_text(&self) -> Option<&str> {
        (!self.has_hidden_gap).then_some(self.text.as_str())
    }
}

/// Strict Markdown projection for whole-line grammars. Keep verified inline
/// code delimiters. Rows with no live prose stay empty at their physical line
/// number. A hidden gap on any live row refuses the entire document.
#[allow(
    dead_code,
    reason = "Phase 6C installs the strict Markdown consumers separately"
)]
pub(in crate::service_runtime::agent_hooks) fn strict_markdown_statements(
    doc: &str,
    budget: &ScanBudget<'_>,
) -> Result<Vec<String>> {
    let mut statements = statement_lines(doc.as_bytes(), TextFormat::Markdown, budget)?
        .into_iter()
        .peekable();
    let mut lines = Vec::new();
    for physical in budget.iter(doc.lines().enumerate()) {
        let (index, _) = physical?;
        if lines.len() == MAX_DATA_LINES {
            return Err(TextError::Limit);
        }
        let mut visible = String::new();
        if statements.peek().is_some_and(|row| row.line == index + 1) {
            let row = statements.next().ok_or(TextError::Unsupported)?;
            let mut live = false;
            for part in budget.iter(&row.parts) {
                let part = part?;
                let fragment = doc.get(part.syntax.clone()).ok_or(TextError::Unsupported)?;
                live |= part.kind == StatementKind::Live && !fragment.trim().is_empty();
                budget.charge_bytes(fragment.len())?;
                visible.push_str(fragment);
            }
            if !live {
                visible.clear();
            } else if row.has_hidden_gap {
                return Err(TextError::Unsupported);
            }
        }
        lines.push(visible);
    }
    if statements.peek().is_some() {
        return Err(TextError::Unsupported);
    }
    Ok(lines)
}

#[derive(Default)]
pub(super) struct Capture {
    pub(super) lines: Vec<StatementLine>,
    parts: Vec<StatementPart>,
    text: String,
    consumed: Option<usize>,
    has_gap: bool,
}

impl Capture {
    pub(super) fn part(
        &mut self,
        bytes: &[u8],
        source: Range<usize>,
        consumed: Range<usize>,
        line_start: usize,
        kind: StatementKind,
        budget: &ScanBudget<'_>,
    ) -> Result<()> {
        let prior = self.consumed.unwrap_or(line_start);
        if !(prior <= consumed.start
            && consumed.start <= source.start
            && source.end <= consumed.end)
        {
            return Err(TextError::Unsupported);
        }
        budget.charge_matches(1)?;
        let text = str::from_utf8(bytes.get(source.clone()).ok_or(TextError::Unsupported)?)
            .map_err(|_| TextError::Encoding)?;
        budget.charge_bytes(text.len())?;
        let gap_before = (prior != consumed.start).then_some(prior..consumed.start);
        if gap_before.is_some() {
            self.has_gap = true;
            if !self.parts.is_empty() {
                self.text.push(' ');
            }
        }
        let view = self.text.len()..self.text.len() + text.len();
        self.text.push_str(text);
        self.parts.push(StatementPart {
            kind,
            source,
            syntax: consumed.clone(),
            view,
            gap_before,
        });
        self.consumed = Some(consumed.end);
        Ok(())
    }

    pub(super) fn end_line(
        &mut self,
        line: usize,
        end: usize,
        budget: &ScanBudget<'_>,
    ) -> Result<()> {
        let Some(consumed) = self.consumed.take() else {
            return Ok(());
        };
        if consumed > end {
            return Err(TextError::Unsupported);
        }
        let trailing_gap = (consumed < end).then_some(consumed..end);
        if self.lines.len() == MAX_DATA_LINES {
            return Err(TextError::Limit);
        }
        budget.charge_matches(1)?;
        self.lines.push(StatementLine {
            line,
            text: mem::take(&mut self.text),
            parts: mem::take(&mut self.parts),
            has_hidden_gap: mem::take(&mut self.has_gap) || trailing_gap.is_some(),
            trailing_gap,
        });
        Ok(())
    }
}
