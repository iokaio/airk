// SPDX-License-Identifier: Apache-2.0
//! Live confirmation of a location before it is sent (capability 7;
//! `airk-core/src/agent_assist/CONTRACT.md` decision A10). Read-only, inside
//! the registered source roots, bounded by bytes and the caller's deadline.
use super::*;
use airk_core::{
    agent_assist::tools::{LineRange, Live},
    identity::Sha256Digest,
    verification::SourceCheckState,
};
use std::{collections::HashMap, path::Path, time::Instant};

/// Bytes of one live file read to re-locate a changed location.
const MAX_LIVE_BYTES: usize = 4 * 1024 * 1024;

enum FileState {
    /// The working file is the indexed one.
    Same,
    /// The working file differs; its lines, to re-locate in.
    Changed(Vec<String>),
    /// Missing, unreadable or past the deadline: nothing in it is confirmed.
    Unconfirmed,
}

/// One request's live view: each file is checked once.
pub(super) struct LiveFiles {
    files: HashMap<String, FileState>,
    deadline: Instant,
    remaining: Option<(usize, u64)>,
    limited: bool,
}

impl LiveFiles {
    pub(super) fn new(
        deadline: Instant,
        allocation: Option<airk_core::combined_reads::MemberAllocation>,
    ) -> Self {
        Self {
            files: HashMap::new(),
            deadline: allocation.map_or(deadline, |allocation| {
                deadline.min(
                    Instant::now()
                        + std::time::Duration::from_millis(allocation.verification_deadline_ms),
                )
            }),
            remaining: allocation.map(|allocation| {
                (
                    allocation.verification_max_sources,
                    allocation.verification_max_bytes,
                )
            }),
            limited: false,
        }
    }

    pub(super) fn limited(&self) -> bool {
        self.limited
    }

    /// Cited files whose live bytes differ from the indexed ones, or are gone, sorted.
    pub(super) fn changed(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .files
            .iter()
            .filter(|(_, state)| !matches!(state, FileState::Same))
            .map(|(path, _)| path.clone())
            .collect();
        out.sort();
        out
    }

    /// The location as it stands in the working folder, or `None` when it cannot be confirmed.
    /// `first_line` is the indexed text of the range's first line; `name` the definition's name.
    pub(super) fn confirm(
        &mut self,
        read: &CurrentRead,
        path: &str,
        range: LineRange,
        first_line: Option<&str>,
        name: Option<&str>,
    ) -> Option<(LineRange, Live)> {
        if !self.files.contains_key(path) {
            let state = self.observe(read, path);
            self.files.insert(path.to_owned(), state);
        }
        match self.files.get(path)? {
            FileState::Same => Some((range, Live::Current)),
            FileState::Unconfirmed => None,
            FileState::Changed(lines) => {
                relocate(lines, range, first_line, name).map(|range| (range, Live::Moved))
            }
        }
    }

    fn observe(&mut self, read: &CurrentRead, path: &str) -> FileState {
        let mut attempt = || -> Result<FileState> {
            let hash_limit = if let Some((sources, bytes)) = self.remaining.as_mut() {
                if *sources == 0 || *bytes == 0 || Instant::now() >= self.deadline {
                    self.limited = true;
                    return Ok(FileState::Unconfirmed);
                }
                *sources -= 1;
                (*bytes).min(MAX_LIVE_BYTES as u64)
            } else {
                MAX_LIVE_BYTES as u64
            };
            let compact = read.artifact(path)?.context("indexed file not found")?;
            let expected: Sha256Digest = compact.content_hash.parse()?;
            let state = read
                .collection_state()?
                .context("current configuration missing")?;
            let location = airk_store::roots::source_location(
                &read.head().scope.root,
                &state.configuration.roots,
                path,
            )?;
            let root = Path::new(&location.root);
            let relative = Path::new(&location.relative_path);
            let check = airk_ingest::verify_saved_source(
                root,
                relative,
                expected,
                hash_limit,
                self.deadline,
                &|| false,
            );
            if let Some((_, bytes)) = self.remaining.as_mut() {
                *bytes = bytes.saturating_sub(check.bytes_read);
                self.limited |= check.state == SourceCheckState::BudgetExhausted;
            }
            Ok(match check.state {
                SourceCheckState::Matched => FileState::Same,
                SourceCheckState::Mismatch | SourceCheckState::ChangedDuringCheck => {
                    let limit = if let Some((_, bytes)) = self.remaining.as_mut() {
                        if *bytes < 2 || Instant::now() >= self.deadline {
                            self.limited = true;
                            return Ok(FileState::Unconfirmed);
                        }
                        // Reserve the EOF probe as well as the reread. On error
                        // the reader cannot report the number of bytes consumed.
                        let reserve = (*bytes).min(MAX_LIVE_BYTES as u64 + 1);
                        *bytes -= reserve;
                        (reserve - 1) as usize
                    } else {
                        MAX_LIVE_BYTES
                    };
                    let bytes = airk_ingest::read_live_source(root, relative, limit)?;
                    if self.remaining.is_some() && Instant::now() >= self.deadline {
                        self.limited = true;
                        return Ok(FileState::Unconfirmed);
                    }
                    FileState::Changed(
                        String::from_utf8_lossy(&bytes)
                            .lines()
                            .map(str::to_owned)
                            .collect(),
                    )
                }
                _ => FileState::Unconfirmed,
            })
        };
        attempt().unwrap_or(FileState::Unconfirmed)
    }
}

/// Find a changed location again: the indexed first line, else the name, nearest the indexed line.
fn relocate(
    lines: &[String],
    range: LineRange,
    first_line: Option<&str>,
    name: Option<&str>,
) -> Option<LineRange> {
    let nearest = |matches: &dyn Fn(&str) -> bool| -> Option<usize> {
        lines
            .iter()
            .enumerate()
            .filter(|(_, line)| matches(line))
            .map(|(index, _)| index + 1)
            .min_by_key(|line| (line.abs_diff(range.start), *line))
    };
    let start = first_line
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .and_then(|text| nearest(&|line: &str| line.trim() == text))
        .or_else(|| {
            name.and_then(|name| nearest(&|line: &str| identifiers(line).any(|word| word == name)))
        })?;
    let span = range.end.saturating_sub(range.start);
    Some(LineRange {
        start,
        end: (start + span).min(lines.len().max(start)),
    })
}

#[cfg(test)]
mod tests {
    use super::relocate;
    use airk_core::agent_assist::tools::LineRange;

    #[test]
    fn a_changed_location_is_found_by_its_first_line_then_its_name_or_dropped() {
        let lines: Vec<String> = ["// added", "// added", "fn build() {", "  one()", "}"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let range = LineRange { start: 1, end: 3 };
        assert_eq!(
            relocate(&lines, range, Some("fn build() {"), Some("build")),
            Some(LineRange { start: 3, end: 5 })
        );
        assert_eq!(
            relocate(&lines, range, Some("pub fn build() {"), Some("build")),
            Some(LineRange { start: 3, end: 5 }),
            "by name when the first line was rewritten"
        );
        assert_eq!(
            relocate(&lines, range, Some("fn gone() {"), Some("gone")),
            None
        );
    }
}
