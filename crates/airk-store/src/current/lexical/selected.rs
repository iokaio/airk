// SPDX-License-Identifier: Apache-2.0
//! Lexical matches and their ranking statistics from the selected evidence
//! only (read contract, section 2, "Ranking statistics", and row 16).
//!
//! Eligibility is decided once per file, before any term is looked up. Every
//! later pass tests a match's row against the units of the admitted files, so
//! a match outside the selection costs one lookup in memory: it is never
//! joined, sorted, counted, kept or ranked, and it changes no bound.
use super::{CurrentLexicalCandidate, candidate, query_terms, token};
use crate::{current::CurrentRead, index::IndexReader};
use airk_core::lexical::MAX_QUERY_TERMS;
use anyhow::{Result, ensure};
use std::collections::HashMap;

/// Whether one read may use a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileEligibility {
    /// Outside what the read selects. Nothing about it is reported.
    Outside,
    /// Selected, and left out by the result filters.
    Filtered,
    Admitted,
}

const PAGE_BITS: i64 = 4096;
const WORDS: usize = PAGE_BITS as usize / 64;

/// The rows of a set of citation units. A page covers 4,096 consecutive rows,
/// so a set costs bits and stays small when the rows are sparse.
#[derive(Default)]
struct Units {
    pages: HashMap<i64, Box<[u64; WORDS]>>,
}

impl Units {
    fn place(row: i64) -> (i64, usize, u64) {
        let bit = row.rem_euclid(PAGE_BITS) as usize;
        (row.div_euclid(PAGE_BITS), bit / 64, 1 << (bit % 64))
    }

    fn insert(&mut self, row: i64) {
        let (page, word, bit) = Self::place(row);
        self.pages
            .entry(page)
            .or_insert_with(|| Box::new([0; WORDS]))[word] |= bit;
    }

    fn contains(&self, row: i64) -> bool {
        let (page, word, bit) = Self::place(row);
        self.pages
            .get(&page)
            .is_some_and(|page| page[word] & bit != 0)
    }
}

/// The citation units that one read may use, and those that its result filters
/// left out.
#[derive(Default)]
pub struct SelectedCorpus {
    admitted: Units,
    filtered: Units,
    /// Admitted units.
    pub chunks: u64,
    /// The lengths of all admitted units together. A unit's length is the
    /// number of distinct terms that the lexical index holds for it.
    pub length: u64,
}

/// One unit that holds every query term.
#[derive(Clone, Debug)]
pub struct SelectedMatch {
    pub candidate: CurrentLexicalCandidate,
    pub length: u64,
}

/// The matches of one query in a corpus.
#[derive(Clone, Debug, Default)]
pub struct SelectedMatches {
    /// Admitted units that hold every query term, in index order.
    pub matches: Vec<SelectedMatch>,
    /// Every such unit is in `matches`.
    pub complete: bool,
    /// Units that hold every query term and that the result filters left out,
    /// up to their own bound. They never affect `matches` or `complete`.
    pub filtered: Vec<CurrentLexicalCandidate>,
    /// Each distinct query term and the admitted units that hold it, when the
    /// caller asked for statistics.
    pub term_chunks: Vec<(String, u64)>,
}

/// How much of a query's matches to keep.
#[derive(Clone, Copy, Debug)]
pub struct MatchBounds {
    pub matches: usize,
    pub filtered: usize,
}

impl CurrentRead {
    /// Decide each file of this publication once. `classify` receives a path
    /// that this reader's scope and source policy admit, and its language. It
    /// runs while the index is held, so it must not reenter this reader.
    /// `stopped` ends the work early with an error, also inside SQLite.
    pub fn selected_corpus(
        &self,
        classify: &mut dyn FnMut(&str, &str) -> FileEligibility,
        stopped: impl Fn() -> bool + Clone + Send + 'static,
    ) -> Result<SelectedCorpus> {
        let mut corpus = SelectedCorpus::default();
        self.interruptible(stopped, |index| {
            index.each_file(|file, path, language| {
                if !self.accepts_path(path) {
                    return Ok(());
                }
                let admitted = match classify(path, language) {
                    FileEligibility::Outside => return Ok(()),
                    FileEligibility::Filtered => false,
                    FileEligibility::Admitted => true,
                };
                index.file_units(file, |row, length| {
                    if admitted {
                        corpus.admitted.insert(row);
                        corpus.chunks += 1;
                        corpus.length = corpus.length.saturating_add(length);
                    } else {
                        corpus.filtered.insert(row);
                    }
                    Ok(())
                })
            })
        })?;
        self.token()?;
        Ok(corpus)
    }

    /// The units of `corpus` that hold every term of `text`, and with
    /// `statistics` how many of its units hold each term. A query with more
    /// than [`MAX_QUERY_TERMS`] terms is refused before any
    /// lookup.
    pub fn selected_matches(
        &self,
        corpus: &SelectedCorpus,
        text: &str,
        statistics: bool,
        bounds: MatchBounds,
        stopped: impl Fn() -> bool + Clone + Send + 'static,
    ) -> Result<SelectedMatches> {
        let wanted = query_terms(text);
        ensure!(
            (1..=MAX_QUERY_TERMS).contains(&wanted.len()) && bounds.matches > 0,
            "a selected lexical query is out of range"
        );
        let mut found = SelectedMatches {
            complete: true,
            ..SelectedMatches::default()
        };
        self.interruptible(stopped, |index| {
            for term in airk_core::lexical::terms(text)
                .iter()
                .filter(|_| statistics)
            {
                let mut holding = 0u64;
                index.units_holding(&[token(term)], |row| {
                    holding += u64::from(corpus.admitted.contains(row));
                    Ok(true)
                })?;
                found.term_chunks.push((term.clone(), holding));
            }
            index.units_holding(&wanted, |row| {
                if corpus.admitted.contains(row) {
                    if found.matches.len() == bounds.matches {
                        found.complete = false;
                        return Ok(false);
                    }
                    let (hit, length) = index.unit(row)?;
                    found.matches.push(SelectedMatch {
                        candidate: candidate(hit)?,
                        length,
                    });
                } else if found.filtered.len() < bounds.filtered && corpus.filtered.contains(row) {
                    found.filtered.push(candidate(index.unit(row)?.0)?);
                }
                Ok(true)
            })
        })?;
        self.token()?;
        Ok(found)
    }

    pub(in crate::current) fn interruptible<T>(
        &self,
        stopped: impl Fn() -> bool + Clone + Send + 'static,
        work: impl FnOnce(&IndexReader) -> Result<T>,
    ) -> Result<T> {
        // SQLite asks every few thousand steps; a row that needs few of them
        // is still followed by the caller's own work.
        ensure!(!stopped(), "the read ran out of time");
        self.with_index(|index| index.interruptible(stopped, work))
    }
}
