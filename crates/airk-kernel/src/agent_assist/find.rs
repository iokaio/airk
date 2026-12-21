// SPDX-License-Identifier: Apache-2.0
//! What the agent reads look up by name in the index: definitions, their
//! enclosing ranges and where a name is used. Find itself is one member of an
//! evidence read (`evidence.rs`).
use super::*;
use airk_core::{
    Artifact, Fact,
    agent_assist::tools::{AgentToolError, LineRange},
};
use std::collections::HashMap;

// Bounds are settings (decision A14; `airk-core/src/agent_assist/settings.rs`).
use airk_core::agent_assist::settings::usize_of;

/// Files read for the definitions of one name.
pub(super) fn max_definition_files() -> usize {
    usize_of(assist().find_definition_files)
}
/// Lexical chunks examined for the uses of one name.
fn use_chunks() -> usize {
    usize_of(assist().find_use_chunks)
}
/// Reply size with detail.
pub(super) fn detail_bytes() -> usize {
    usize_of(assist().detail_bytes)
}

/// Artifacts loaded once a request, and the stored bytes they may use.
pub(super) struct Artifacts {
    /// Each with the bytes that were reserved for it.
    loaded: HashMap<String, (Artifact, u64)>,
    left: u64,
}

impl Default for Artifacts {
    fn default() -> Self {
        Self::within(u64::MAX)
    }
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

    pub(super) fn get(
        &mut self,
        kernel: &Kernel,
        read: &CurrentRead,
        path: &str,
    ) -> Result<&Artifact> {
        if !self.loaded.contains_key(path) {
            let artifact = kernel.current_artifact(read, path, false)?;
            self.loaded.insert(path.to_owned(), (artifact, 0));
        }
        self.loaded(path)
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

pub(super) fn range_of(fact: &Fact) -> LineRange {
    LineRange {
        start: fact.start_line,
        end: fact.end_line.max(fact.start_line),
    }
}

pub(super) fn revision(read: &CurrentRead) -> Result<String> {
    Ok(crate::current::runtime::envelope(read)?.token.to_string())
}

/// The reader of the current publication, or the typed "unavailable" error.
pub(super) fn reader(kernel: &Kernel) -> Result<std::sync::Arc<CurrentRead>> {
    kernel
        .current_reader()
        .map_err(|error| AgentToolError::unavailable(format!("{error:#}")))
}

/// A collection-relative path prefix: no absolute path, backslash, `..` or NUL.
pub(super) fn valid_relative(path: &str) -> bool {
    path.len() <= 4096
        && !path.starts_with('/')
        && !path.contains(['\\', ':', '\0'])
        && !path.split('/').any(|part| part == "..")
}

/// Paths a posting names under `prefix`, at most `cap`.
pub(super) fn paths_under(
    read: &CurrentRead,
    lookup: Lookup<'_>,
    prefix: &str,
    cap: usize,
) -> Result<(Vec<String>, bool)> {
    let mut paths = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let page = read.lookup_paths(lookup, prefix, after.as_deref(), 512)?;
        paths.extend(page.paths);
        if paths.len() >= cap {
            paths.truncate(cap);
            return Ok((paths, page.next_after.is_some()));
        }
        match page.next_after {
            Some(next) => after = Some(next),
            None => return Ok((paths, false)),
        }
    }
}

/// Where the lexical index finds `name` written, as (path, line), outside its own definitions.
pub(super) fn use_sites(
    kernel: &Kernel,
    read: &CurrentRead,
    artifacts: &mut Artifacts,
    name: &str,
    prefix: Option<&str>,
    deadline: CodeDeadline,
) -> Result<(Vec<(String, usize)>, bool)> {
    let query = SearchQuery {
        text: name.to_owned(),
        path_prefix: prefix.map(str::to_owned),
        limit: use_chunks(),
        max_bytes: 65_536,
    };
    let page = read.lexical_reference_page(&query, None, false, true, None)?;
    let mut cut = page.values.len() >= use_chunks() || page.incomplete;
    let mut sites = BTreeSet::new();
    for candidate in page.values {
        if deadline.expired() {
            cut = true;
            break;
        }
        let citation = candidate.citation;
        let artifact = artifacts.get(kernel, read, &citation.path)?;
        for chunk in &artifact.chunks {
            if chunk.end_line < citation.start_line || chunk.start_line > citation.end_line {
                continue;
            }
            for (offset, text) in chunk.text.lines().enumerate() {
                let line = chunk.start_line + offset;
                if !(citation.start_line..=citation.end_line).contains(&line)
                    || !identifiers(text).any(|word| word == name)
                {
                    continue;
                }
                let own = artifact.facts.iter().any(|fact| {
                    fact.kind == "definition" && fact.name == name && fact.start_line == line
                });
                if !own {
                    sites.insert((citation.path.clone(), line));
                }
            }
        }
    }
    Ok((sites.into_iter().collect(), cut))
}
