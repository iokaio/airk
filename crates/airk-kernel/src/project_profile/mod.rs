// SPDX-License-Identifier: Apache-2.0
//! The native project profile (`airk.profile/1`): cited claims about an
//! already-resolved selection, built on demand from its publications.
//!
//! Nothing is stored, no build runs and nothing is deployed or inferred about
//! deployment. The rules in [`rules::RULES`] read indexed paths and saved text;
//! every claim names its rule and version, cites the saved lines that support
//! it, or says why it cannot. Text from a file is data: a claim carries AIRK's
//! own vocabulary or a checked name, version, path or identifier, never a
//! sentence the file wrote, so a file cannot dictate the architecture or start
//! an action.
//!
//! A profile is made in two steps. Each folder's worker runs the rules over
//! its own member (`member`), because only that worker may read it. The
//! service then merges the members' parts into one page ([`profile_page`]):
//! it holds the resolved selection, decodes the continuation into a position,
//! encodes the next one and binds [`rule_versions`] into the token's state.
mod evidence;
mod member;
mod page;
pub mod rules;
mod scan;
#[cfg(test)]
mod tests;

pub(crate) use member::{ProfileSource, overview_member};
pub use page::{
    ProfileOutcome, ProfilePage, ProfileParts, longest_state, profile_page, reserved_checks,
};
pub use rules::{RULES, RuleSupport, rule_versions};

use airk_core::project_profile::ProfileFocus;

/// The sections a rule of this version covers, in declared order. No rule
/// looks for the others, so their totals are unknown, never zero.
const COVERED: [ProfileFocus; 7] = [
    ProfileFocus::Locations,
    ProfileFocus::Stack,
    ProfileFocus::Components,
    ProfileFocus::Dependencies,
    ProfileFocus::Tests,
    ProfileFocus::Guidance,
    ProfileFocus::Requirements,
];
