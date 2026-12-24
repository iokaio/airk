// SPDX-License-Identifier: Apache-2.0
//! Map change (`airk.agent.related/2`): what relates to a target or to a
//! written change, each result with its role, its basis and both ends.
//!
//! The rules (`rules`) are pure and run in the service. They read one resolved
//! selection through [`rules::SelectionEvidence`]. [`Mapping`] implements that
//! seam over the answers of the folders' workers: it runs the rules, collects
//! what they asked for and do not have yet, and the service sends those
//! lookups to the workers and runs the rules again. Each worker reads its own
//! folder under its own authority (`agent_assist/evidence/map.rs`).
//!
//! Nothing is stored, no test or command runs, and text from a file is data.
mod reader;
mod rules;
#[cfg(test)]
mod rules_tests;

pub use reader::{Asked, Mapping};
pub use rules::{MapAnswer, names_path};
