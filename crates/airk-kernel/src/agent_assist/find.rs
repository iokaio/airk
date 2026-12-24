// SPDX-License-Identifier: Apache-2.0
//! What the agent reads look up by name in the index: definitions, their
//! enclosing ranges and where a name is used. Find itself is one member of an
//! evidence read (`evidence.rs`).
use super::*;
use airk_core::{Artifact, Fact};
use std::collections::HashMap;

// Bounds are settings (decision A14; `airk-core/src/agent_assist/settings.rs`).
use airk_core::agent_assist::settings::usize_of;

/// Files read for the definitions of one name.
pub(super) fn max_definition_files() -> usize {
    usize_of(assist().find_definition_files)
}
/// Artifacts loaded once a request, and the stored bytes they may use.
pub(super) struct Artifacts {
    /// Each with the bytes that were reserved for it.
    loaded: HashMap<String, (Artifact, u64)>,
    left: u64,
}

impl Artifacts {
    /// Retain files of at most `bytes` stored extraction together.
    pub(super) fn within(bytes: u64) -> Self {
        Self {
            loaded: HashMap::new(),
            left: bytes,
        }
    }

    /// Load `path` when its stored extraction still fits, which is settled
    /// before any of it is read. False leaves everything as it was.
    pub(super) fn reserve(
        &mut self,
        kernel: &Kernel,
        read: &CurrentRead,
        path: &str,
    ) -> Result<bool> {
        if self.loaded.contains_key(path) {
            return Ok(true);
        }
        let bytes = read
            .artifact(path)?
            .context("indexed file not found")?
            .retained
            .map_or(0, |retained| retained.object_bytes as u64);
        let Some(left) = self.left.checked_sub(bytes) else {
            return Ok(false);
        };
        let artifact = kernel.current_artifact(read, path, false)?;
        self.loaded.insert(path.to_owned(), (artifact, bytes));
        self.left = left;
        Ok(true)
    }

    /// Give up a file that turned out not to be needed, and its bytes.
    pub(super) fn release(&mut self, path: &str) {
        if let Some((_, bytes)) = self.loaded.remove(path) {
            self.left += bytes;
        }
    }

    /// A file that this request already loaded.
    pub(super) fn loaded(&self, path: &str) -> Result<&Artifact> {
        let (artifact, _) = self.loaded.get(path).context("the file was not loaded")?;
        Ok(artifact)
    }
}

/// The innermost indexed definition whose range holds `line`.
pub(super) fn enclosing(artifact: &Artifact, line: usize) -> Option<&Fact> {
    artifact
        .facts
        .iter()
        .filter(|fact| {
            fact.kind == "definition" && fact.start_line <= line && line <= fact.end_line
        })
        .min_by_key(|fact| (fact.end_line - fact.start_line, fact.start_line))
}

/// The indexed text of one line, when a chunk holds it.
pub(super) fn line_text(artifact: &Artifact, line: usize) -> Option<&str> {
    artifact
        .chunks
        .iter()
        .find(|chunk| chunk.start_line <= line && line <= chunk.end_line)
        .and_then(|chunk| chunk.text.lines().nth(line - chunk.start_line))
}
