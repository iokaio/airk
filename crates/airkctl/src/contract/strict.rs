// SPDX-License-Identifier: Apache-2.0
//! `--strict` (read contract section 7): each operation states what it needs.
//!
//! Search, map and overview need complete coverage, current index freshness
//! and verified citations. An exact `read` or `verify` needs its own source
//! to match. A further page is not a failure. An unmet check exits 1 with
//! `strict_unmet` and keeps the permitted data. The rule is pure: the native
//! adapter supplies what the reply observed.
use super::reply::{CliError, CliFailure, NativeData};
use super::{ExitClass, reads::ReadRequest};
use airk_core::{evidence_report::CoverageState, index_freshness::IndexFreshness};

/// What a reply observed, as far as a strict check needs it. `None` means
/// the reply did not establish the fact, which never satisfies a need.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StrictObservation {
    pub coverage: Option<CoverageState>,
    /// The worst freshness of the folders the reply read.
    pub freshness: Option<IndexFreshness>,
    /// Citations returned, and how many of them were verified against their
    /// saved source.
    pub citations: u64,
    pub verified_citations: u64,
    /// Whether an exact read's or verification's own source matched.
    pub source_matches: Option<bool>,
}

/// One need a strict read did not meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrictNeed {
    CompleteCoverage,
    CurrentFreshness,
    VerifiedCitations,
    MatchingSource,
}

impl StrictNeed {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CompleteCoverage => "complete coverage",
            Self::CurrentFreshness => "current index freshness",
            Self::VerifiedCitations => "verified citations",
            Self::MatchingSource => "a matching source",
        }
    }
}

/// The needs of one operation, in the order they are reported.
pub fn needs(command: &str) -> &'static [StrictNeed] {
    match command {
        "search" | "map" | "overview" => &[
            StrictNeed::CompleteCoverage,
            StrictNeed::CurrentFreshness,
            StrictNeed::VerifiedCitations,
        ],
        _ => &[StrictNeed::MatchingSource],
    }
}

/// The needs `observation` leaves unmet for `command`.
pub fn unmet(command: &str, observation: &StrictObservation) -> Vec<StrictNeed> {
    needs(command)
        .iter()
        .copied()
        .filter(|need| match need {
            StrictNeed::CompleteCoverage => observation.coverage != Some(CoverageState::Complete),
            StrictNeed::CurrentFreshness => observation.freshness != Some(IndexFreshness::Current),
            StrictNeed::VerifiedCitations => observation.verified_citations < observation.citations,
            StrictNeed::MatchingSource => observation.source_matches != Some(true),
        })
        .collect()
}

/// Apply `--strict` to a successful reply. Without `--strict`, or with every
/// need met, the reply stands. Otherwise the command exits 1 with
/// `strict_unmet`, keeping `data`.
pub fn check(
    request: &ReadRequest,
    observation: &StrictObservation,
    data: NativeData,
) -> Result<NativeData, CliFailure> {
    if !request.controls().strict {
        return Ok(data);
    }
    let missing = unmet(request.command(), observation);
    if missing.is_empty() {
        return Ok(data);
    }
    let named: Vec<&str> = missing.iter().map(|need| need.as_str()).collect();
    Err(CliFailure::new(
        ExitClass::Refused,
        CliError::new(
            "strict_unmet",
            false,
            &format!(
                "--strict needs {}; this reply does not show it. The permitted results are kept.",
                named.join(", ")
            ),
        ),
    )
    .with_data(data))
}
