// SPDX-License-Identifier: Apache-2.0
//! Facts for coding agents and the people beside them: which tests cover a
//! piece of code and how to run only those (`docs/arbiter/back-to-rust.md`
//! section 6.10, capabilities 1 and 2). This module owns the shared shapes:
//! the compiled test-run catalog ([`test_catalog`]) and the reply of the
//! `covering_tests` read (`airk.agent.tests/1`). The lookup itself is the
//! kernel's (`airk-kernel/src/agent_assist/`). Contract:
//! `src/agent_assist/CONTRACT.md`.
use serde::{Deserialize, Serialize};

pub mod hook;
mod prompt;
pub use prompt::{
    history_receipt_selector, readiness_version, secret_marker, valid_history_path,
    valid_history_ref, valid_release_tag, version_tag,
};
pub mod document;
pub mod locate;
pub mod map;
pub mod receipt;
pub mod session;
pub mod settings;
pub mod test_catalog;
pub mod tools;

#[cfg(test)]
mod tests;

/// Reply schema of the `covering_tests` read.
pub const TESTS_SCHEMA: &str = "airk.agent.tests/1";

/// The most test files a reply names; the rest are counted, never silently dropped.
pub const MAX_LINKS: usize = 8;

/// What the code under test is: a file, optionally narrowed to one symbol it defines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestsTarget {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

/// The role a path plays, from the catalog's conventions and the file's language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    Source,
    Test,
    Configuration,
    Build,
    Document,
}

/// What a link between code and a test rests on, strongest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkEvidence {
    /// A test definition's own range names a symbol the target defines.
    Reference,
    /// The test file names the target's symbols outside any test definition the index knows.
    Mention,
    /// The test file's name pairs with the target's by the language's convention.
    Naming,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

/// An indexed target symbol on a particular line of an enclosing definition in the linked file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestWitness {
    pub test: String,
    pub symbol: String,
    pub line: usize,
}

/// A qualified call from an attributed test to a particular indexed source member.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifiedReference {
    pub test: String,
    pub symbol: String,
    pub line: usize,
    pub source_start: usize,
    pub source_end: usize,
}

/// One test file that covers the target, with the names it uses and the tests inside it that use them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestLink {
    pub path: String,
    pub evidence: LinkEvidence,
    pub confidence: Confidence,
    /// Target symbols the test file uses, sorted.
    pub uses: Vec<String>,
    /// Test definitions (functions, methods, classes) whose ranges use them, in file order; bounded.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
    /// Hook evidence for checking whether a returned line already showed this particular relationship.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub witnesses: Vec<TestWitness>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verified_references: Vec<VerifiedReference>,
    /// SHA-256 of the indexed test file for each hook link, including links without line witnesses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    /// The framework the catalog recognized in the file, when one was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<String>,
}

/// How far a command can be trusted (section 6.10, "Three levels of trust").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandTrust {
    /// Run on a real project of this ecosystem by the catalog's verification.
    Verified,
    /// From the catalog, and the repository has the project file the command needs.
    Consistent,
    /// From the catalog alone.
    Catalog,
}

/// A command that runs only the linked tests of one project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestCommand {
    pub command: String,
    pub trust: CommandTrust,
    /// Exact xUnit method selected by a hook command, unique within its one selected file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// The runner selects this one test file directly, for a file-level hook relationship.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole_file: bool,
    /// The project file the command runs, when the ecosystem has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The linked test files this command selects.
    pub selects: Vec<String>,
    /// Preconditions the repository states for these tests; never assumed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preconditions: Vec<String>,
}

/// One canonical, verified hook candidate; text and prompt clues never enter the audit record.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RankedHookCandidate {
    pub path: String,
    pub test: String,
    pub symbol: String,
    pub line: usize,
    pub test_hash: String,
}

/// A complete, measured resident Focus run over precisely these source-backed candidates.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HookRanking {
    pub candidates: Vec<RankedHookCandidate>,
    pub ranked: Vec<usize>,
    pub identity: crate::arbiter::FocusIdentity,
    pub input_digest: crate::identity::Sha256Digest,
    pub native_original_order: Vec<crate::identity::Sha256Digest>,
    pub native_ranked_order: Vec<crate::identity::Sha256Digest>,
    pub inference_us: u64,
    pub publication: String,
    pub scope: crate::arbiter::ScopeBinding,
}

/// The `covering_tests` reply (`airk.agent.tests/1`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoveringTests {
    pub schema: String,
    pub target: TestsTarget,
    /// Indexed source digest for a hook to verify a source-read observation in the working copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_publication: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_ranking: Option<HookRanking>,
    pub role: FileRole,
    pub language: String,
    /// Catalog entry of the target's language.
    pub catalog_entry: String,
    /// Symbols of the target that links were sought for.
    pub symbols: Vec<String>,
    pub links: Vec<TestLink>,
    /// Further test files that also link; counted so a cut is visible.
    pub more_links: usize,
    pub commands: Vec<TestCommand>,
    /// Why there are no links, or no command; absent when both exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Test files examined, and whether the examination stopped at its bound.
    pub examined: usize,
    pub examination_truncated: bool,
    /// The settings that produced the reply (decision A14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<hook::SettingsStamp>,
}
