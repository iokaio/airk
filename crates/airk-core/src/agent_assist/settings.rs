// SPDX-License-Identifier: Apache-2.0
//! Agent assistance settings (`airk.agent.settings/1`; `docs/arbiter/back-to-rust.md`
//! section 6.12 and question 30; contract `CONTRACT.md` decision A14).
//!
//! One JSON file in AIRK's own state folder, shaped like a VS Code settings
//! file: flat dotted keys, only values that differ from the default are
//! stored, comments and trailing commas are accepted when read. Sections
//! named `[profile:NAME]` and `[repository:PATH]` override the global values
//! for one profile or one index root. Every key has a compiled default and a
//! hard limit; a value outside its limit is reported and the default is used.
//!
//! The file is read again whenever its size or modification time changes, so
//! an edit takes effect on the next call without a restart or a rebuild.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::SystemTime;

pub const SETTINGS_SCHEMA: &str = "airk.agent.settings/1";
/// The file's name in AIRK's state folder.
pub const SETTINGS_FILE: &str = "agent-settings.json";
/// The largest settings file read or written.
pub const MAX_FILE_BYTES: usize = 256 * 1024;
/// The environment variable a hook command passes on as the session's profile.
pub const PROFILE_ENV: &str = "AIRK_ASSIST_PROFILE";
const MAX_SECTIONS: usize = 64;
const MAX_CHANGES: usize = 512;

/// The limit a value must meet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Limit {
    Flag,
    Int(u64, u64),
    IntOrZero(u64, u64),
    Float(f64, f64),
    OneOf(&'static [&'static str]),
    Text(usize),
    ReviewPattern,
    /// At most this many words, each at most the second figure in bytes.
    Words(usize, usize),
}

/// One setting as the file and the Admin page see it.
#[derive(Clone, Debug)]
pub struct Spec {
    pub key: &'static str,
    pub group: &'static str,
    pub description: &'static str,
    pub limit: Limit,
    pub default: Value,
    /// Only in the global part of the file, never in a section.
    pub global_only: bool,
}

trait SettingValue: Sized {
    fn parse(value: &Value, limit: &Limit) -> Result<Self, String>;
}

impl SettingValue for bool {
    fn parse(value: &Value, _: &Limit) -> Result<Self, String> {
        value
            .as_bool()
            .ok_or_else(|| "expected true or false".into())
    }
}

impl SettingValue for u64 {
    fn parse(value: &Value, limit: &Limit) -> Result<Self, String> {
        let (min, max) = match *limit {
            Limit::Int(min, max) | Limit::IntOrZero(min, max) => (min, max),
            _ => return Err("internal limit".into()),
        };
        let number = value
            .as_u64()
            .ok_or_else(|| "expected a whole number".to_owned())?;
        if number == 0 && matches!(limit, Limit::IntOrZero(..)) {
            return Ok(number);
        }
        if number < min || number > max {
            return Err(format!("must be from {min} to {max}"));
        }
        Ok(number)
    }
}

impl SettingValue for f64 {
    fn parse(value: &Value, limit: &Limit) -> Result<Self, String> {
        let Limit::Float(min, max) = *limit else {
            return Err("internal limit".into());
        };
        let number = value
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or_else(|| "expected a number".to_owned())?;
        if number < min || number > max {
            return Err(format!("must be from {min} to {max}"));
        }
        Ok(number)
    }
}

impl SettingValue for String {
    fn parse(value: &Value, limit: &Limit) -> Result<Self, String> {
        let text = value.as_str().ok_or_else(|| "expected text".to_owned())?;
        match *limit {
            Limit::OneOf(choices) if choices.contains(&text) => Ok(text.to_owned()),
            Limit::OneOf(choices) => Err(format!("must be one of {}", choices.join(", "))),
            Limit::Text(max) if text.len() <= max && !text.chars().any(char::is_control) => {
                Ok(text.to_owned())
            }
            Limit::Text(max) => Err(format!("at most {max} bytes, no control characters")),
            Limit::ReviewPattern => crate::changes::review::test_pattern(text)
                .map(|_| text.to_owned())
                .map_err(|error| error.to_string()),
            _ => Err("internal limit".into()),
        }
    }
}

impl SettingValue for Vec<String> {
    fn parse(value: &Value, limit: &Limit) -> Result<Self, String> {
        let Limit::Words(max_items, max_len) = *limit else {
            return Err("internal limit".into());
        };
        let items = value
            .as_array()
            .ok_or_else(|| "expected a list of words".to_owned())?;
        if items.len() > max_items {
            return Err(format!("at most {max_items} words"));
        }
        items
            .iter()
            .map(|item| {
                item.as_str()
                    .filter(|word| {
                        !word.is_empty()
                            && word.len() <= max_len
                            && !word.chars().any(|c| c.is_control() || c.is_whitespace())
                    })
                    .map(str::to_owned)
                    .ok_or_else(|| format!("each word 1 to {max_len} bytes, no spaces"))
            })
            .collect()
    }
}

fn words(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

macro_rules! settings {
    ($( $(#[$attr:meta])* $field:ident : $ty:ty = $default:expr, $key:literal, $group:literal, $limit:expr, $global:literal, $doc:literal; )*) => {
        /// Every agent assistance setting, resolved for one use.
        #[derive(Clone, Debug, PartialEq, Serialize)]
        pub struct AssistSettings {
            $( $(#[$attr])* pub $field: $ty, )*
        }

        impl Default for AssistSettings {
            fn default() -> Self {
                Self { $( $field: $default, )* }
            }
        }

        /// The catalog of settings, in display order.
        pub fn specs() -> Vec<Spec> {
            vec![ $( Spec {
                key: $key,
                group: $group,
                description: $doc,
                limit: $limit,
                default: serde_json::to_value::<$ty>($default).expect("setting default"),
                global_only: $global,
            }, )* ]
        }

        impl AssistSettings {
            /// Set one key; `Ok(false)` when the key is unknown.
            fn set(&mut self, key: &str, value: &Value) -> Result<bool, String> {
                match key {
                    $( $key => {
                        self.$field = <$ty as SettingValue>::parse(value, &$limit)?;
                        Ok(true)
                    } )*
                    _ => Ok(false),
                }
            }

            /// The value of one key.
            pub fn get(&self, key: &str) -> Option<Value> {
                match key {
                    $( $key => serde_json::to_value(&self.$field).ok(), )*
                    _ => None,
                }
            }
        }
    };
}

const WORKBENCH_CAPTURES: &[&str] = &["outline", "full_text"];
const WORKBENCH_RETENTIONS: &[&str] = &["days_90", "until_removed"];
mod workbench_children;
pub mod workbench_permissions;

pub use workbench_children::WorkbenchChildPolicy;

const CHILD_LIMIT: &str = "workbench.childLimit";
const CHILD_CAUTION: &str = "workbench.childLimitCautionAcceptedFor";
pub const LOOPBACK_DISCLOSURE: &str = "workbench.readWork.loopbackFullText";

pub fn is_workbench_key(key: &str) -> bool {
    key.starts_with("workbench.")
        || matches!(
            key,
            "tools.map.enabled" | "tools.coveringTests.enabled" | "tools.related.enabled"
        )
}

fn child_caution_matches(limit: u64, accepted_for: u64) -> bool {
    accepted_for == if limit <= 4 { 0 } else { limit }
}

const TRACE_LEVELS: &[&str] = &["off", "summary", "full"];
const RELATED_TOOLS: &[&str] = &["readAndSearch", "read", "search"];
const WORDING: &[&str] = &["terse", "full"];
const PATH_STYLES: &[&str] = &["plain", "wikiLink"];
const QUERY_SOURCES: &[&str] = &["change", "name", "definition"];
const INSTRUCTIONS: &[&str] = &["default", "code", "tests", "trace"];
const ORDERS: &[&str] = &["replace", "blend"];
const LIVE_CHECKS: &[&str] = &["on", "sampled", "off"];

fn failure_link_off(value: &str) -> bool {
    value == "off"
}

settings! {
    profile_active: String = String::new(), "profile.active", "Settings", Limit::Text(64), true,
        "The profile applied when a session names none. Empty: no profile.";
    trace_level: String = "off".to_owned(), "trace.level", "Settings", Limit::OneOf(TRACE_LEVELS), true,
        "Hook trace log in AIRK's state folder: off; summary (event, decision, reason, time, bytes); full (also the text added).";
    trace_label: String = String::new(), "trace.label", "Settings", Limit::Text(128), false,
        "A free-text label stamped on every trace record and reply receipt, such as an experiment name.";

    hooks_session_start: bool = true, "hooks.events.sessionStart", "Hooks", Limit::Flag, false, "Answer the session-start event.";
    hooks_subagent_start: bool = true, "hooks.events.subagentStart", "Hooks", Limit::Flag, false, "Answer the sub-agent start event.";
    hooks_user_prompt: bool = true, "hooks.events.userPromptSubmit", "Hooks", Limit::Flag, false, "Answer the prompt event (records the prompt's names when hooks.prompt.useNames is on).";
    hooks_pre_tool: bool = true, "hooks.events.preToolUse", "Hooks", Limit::Flag, false, "Answer the before-tool event (starts lookups when hooks.prefetch is on).";
    hooks_post_tool: bool = true, "hooks.events.postToolUse", "Hooks", Limit::Flag, false, "Answer the after-tool event.";
    hooks_pre_compact: bool = true, "hooks.events.preCompact", "Hooks", Limit::Flag, false, "Answer the before-compaction event.";
    hooks_session_end: bool = true, "hooks.events.sessionEnd", "Hooks", Limit::Flag, false, "Answer the session-end event.";

    timeout_session_start: u64 = 5, "hooks.timeoutSeconds.sessionStart", "Hook timeouts", Limit::Int(1, 600), true, "Seconds the client waits for the session-start hook; written into the client's configuration by install or repair.";
    timeout_subagent_start: u64 = 5, "hooks.timeoutSeconds.subagentStart", "Hook timeouts", Limit::Int(1, 600), true, "Seconds for the sub-agent start hook.";
    timeout_user_prompt: u64 = 3, "hooks.timeoutSeconds.userPromptSubmit", "Hook timeouts", Limit::Int(1, 600), true, "Seconds for the prompt hook.";
    timeout_pre_tool: u64 = 3, "hooks.timeoutSeconds.preToolUse", "Hook timeouts", Limit::Int(1, 600), true, "Seconds for the before-tool hook.";
    timeout_post_tool: u64 = 10, "hooks.timeoutSeconds.postToolUse", "Hook timeouts", Limit::Int(1, 600), true, "Seconds for the after-tool hook.";
    timeout_pre_compact: u64 = 3, "hooks.timeoutSeconds.preCompact", "Hook timeouts", Limit::Int(1, 600), true, "Seconds for the before-compaction hook.";
    timeout_session_end: u64 = 3, "hooks.timeoutSeconds.sessionEnd", "Hook timeouts", Limit::Int(1, 600), true, "Seconds for the session-end hook.";

    deadline_start_ms: u64 = 5_000, "hooks.deadlineMs.start", "Hook deadlines", Limit::Int(50, 60_000), false, "Session or sub-agent start: an addition not ready by then is dropped.";
    deadline_after_tool_ms: u64 = 3_000, "hooks.deadlineMs.afterTool", "Hook deadlines", Limit::Int(50, 60_000), false, "After a tool, without the model.";
    deadline_after_tool_model_ms: u64 = 8_000, "hooks.deadlineMs.afterToolWithModel", "Hook deadlines", Limit::Int(50, 60_000), false, "After a tool, when the local model reranks.";

    fact_map: bool = true, "hooks.facts.map", "Hook facts", Limit::Flag, false, "Add the session map at session start.";
    fact_subagent_map: bool = true, "hooks.facts.subagentMap", "Hook facts", Limit::Flag, false, "Add the focused map at sub-agent start.";
    fact_covering: bool = true, "hooks.facts.coveringTests", "Hook facts", Limit::Flag, false, "Offer covering tests after reads and edits.";
    fact_related: bool = true, "hooks.facts.related", "Hook facts", Limit::Flag, false, "Add related locations after reads or searches on tracing work.";
    fact_generated_owner: bool = false, "hooks.facts.generatedOwner", "Hook facts", Limit::Flag, false, "After a read of a generated file whose Python generator returns an output map naming it, say which maintained files own a change to it.";
    fact_configuration_overrides: bool = false, "hooks.facts.configurationOverrides", "Hook facts", Limit::Flag, false, "After a verified read for an explicit named Compose launch, identify the effective Knowledge:AllowLocalHttp assignment or state the condition on its configured value.";
    fact_diagnostic_branches: bool = false, "hooks.facts.diagnosticBranches", "Hook facts", Limit::Flag, false, "After a completed search or read for an explicit diagnosis, name the reachable branches that raise one shared message and the observation that distinguishes them, without choosing a cause from the message.";
    fact_claim_sources: bool = false, "hooks.facts.claimSources", "Hook facts", Limit::Flag, false, "After an explicit fact-check request and a read of prose, name the source line that contradicts a stated default or version, keeping the claim's qualifiers.";
    fact_command_receipts: bool = false, "hooks.facts.commandReceipts", "Hook facts", Limit::Flag, true, "Offer an attributable Cargo invocation summary for an explicitly named test. Candidate revision needs independent evidence.";
    #[serde(skip_serializing_if = "failure_link_off")]
    failure_link: String = "off".to_owned(), "hooks.facts.failureLink", "Hook facts", Limit::OneOf(&["off", "shadow", "on"]), true, "Verify and trace links from reported test failures to same-session edits. Shadow records admission without showing the fact.";
    fact_term_definitions: bool = false, "hooks.facts.termDefinitions", "Hook facts", Limit::Flag, false, "After an explicit request to define a quoted term and a read of a Markdown document, list where the document and up to six other indexed Markdown files define it, with each site's status marker.";
    fact_proposal_decisions: bool = false, "hooks.facts.proposalDecisions", "Hook facts", Limit::Flag, false, "After an explicit request to review a design proposal and a read of a Markdown document, list up to six cited decisions with their status, superseding records and exceptions, and the implementation that an accepted invariant names.";
    fact_prose_invariants: bool = false, "hooks.facts.proseInvariants", "Hook facts", Limit::Flag, false, "After an explicit request to shorten or reword prose and a read of a Markdown span, list the defined terms, exception clauses, placeholders and normative keywords inside the span, so a rewrite keeps them.";
    fact_test_matrix: bool = false, "hooks.facts.testMatrix", "Hook facts", Limit::Flag, false, "After an explicit QA or test matrix request and a read of one Markdown table of named dimensions, list each stated combination with the Rust tests named for both values, by line reference, or say that no inspected test is named for it.";
    fact_demo_checkpoints: bool = false, "hooks.facts.demoCheckpoints", "Hook facts", Limit::Flag, false, "After an explicit demo or workshop request with an audience constraint and a read of a Markdown doc, list its prerequisites, install version pins and learner-visible outcome lines, and prerequisites that conflict with the constraint, by line reference only.";
    fact_speaker_attribution: bool = false, "hooks.facts.speakerAttribution", "Hook facts", Limit::Flag, false, "After an explicit request to summarize decisions or action items and a read of Markdown or text notes, cite who spoke at each line; report a decision only with an explicit decision cue and a first-person commitment only with its named speaker and one valid stated date.";
    fact_report_reconciliation: bool = false, "hooks.facts.reportReconciliation", "Hook facts", Limit::Flag, false, "After an explicit request to reconcile reported numbers and reads of two Markdown or SVG sources in one turn, pair percent and ratio claims with the same metric, unit and direction: say when they agree at the coarser precision with the same stated scope, otherwise cite both values and their qualifiers.";
    fact_expectation_sources: bool = false, "hooks.facts.expectationSources", "Hook facts", Limit::Flag, false, "After an explicit request to update a failing expectation and a read of the test file, cite the function under test and the independent docs, schemas or fixtures that contain the expected values, apart from same-source evidence.";

    fact_profile_conditionals: bool = false, "hooks.facts.profileConditionals", "Hook facts", Limit::Flag, false, "Explain a verified profile-dependent behavior after an eligible completed read, retaining conditions for unobserved launches.";

    fact_change_handoff: bool = false, "hooks.facts.changeHandoff", "Hook facts", Limit::Flag, false, "After a verified read for an explicit change handoff, cite the committed range and classify named receipts.";
    fact_finding_review: bool = false, "hooks.facts.findingReview", "Hook facts", Limit::Flag, false, "Re-review a named finding witness against two verified commits and separately report comparable witness outcomes.";
    fact_release_notes: bool = false, "hooks.facts.releaseNotes", "Hook facts", Limit::Flag, false, "After a verified release-document read for an explicit release-notes request, report the tagged history and changelog consistency.";
    fact_reverted_change: bool = false, "hooks.facts.revertedChange", "Hook facts", Limit::Flag, false, "After a verified read for an explicit commit restore, show a proved revert and current prerequisites.";
    fact_release_readiness: bool = false, "hooks.facts.releaseReadiness", "Hook facts", Limit::Flag, false, "After a verified release-evidence read, identify the candidate, compare gate receipts and list unpaired migrations.";
    fact_release_parameters: bool = false, "hooks.facts.releaseParameters", "Hook facts", Limit::Flag, false, "After a tutorial request naming a tag and a matching guide and entry read, compare literal parser declarations at that tag and HEAD.";
    fact_upgrade_path: bool = false, "hooks.facts.upgradePath", "Hook facts", Limit::Flag, false, "After an explicit upgrade-guide request and verified guide read, cite the peeled tag path, added migrations and recovery points.";
    fact_caller_regressions: bool = false, "hooks.facts.callerRegressions", "Hook facts", Limit::Flag, false, "After an explicit base/head review and a verified source read, cite a changed conditional or constant and unchanged direct callers.";
    fact_doc_links: bool = false, "hooks.facts.docLinks", "Hook facts", Limit::Flag, false, "Cite an unresolved local Markdown fragment from a verified documentation link read.";
    fact_repro_steps: bool = false, "hooks.facts.reproSteps", "Hook facts", Limit::Flag, false, "For an explicit reproduction request, cite a verified test recipe and its attributable session result when one exists.";

    fact_contributor_pins: bool = false, "hooks.facts.contributorPins", "Hook facts", Limit::Flag, false, "Compare documented contributor setup with verified tool pins and literal CI steps.";
    fact_contention_siblings: bool = false, "hooks.facts.contentionSiblings", "Hook facts", Limit::Flag, false, "Cite a same-key Rust SQL writer and concurrency witness after an eligible read before editing.";
    fact_persisted_formats: bool = false, "hooks.facts.persistedFormats", "Hook facts", Limit::Flag, false, "After an explicit encoding change and verified codec read, cite the old-format decoder, golden fixtures and compatibility policy.";
    fact_measure_denominators: bool = false, "hooks.facts.measureDenominators", "Hook facts", Limit::Flag, false, "After an explicit question comparing measured values and a read of the Markdown table that records them, give each pair's cells, difference and whether unit, denominator, period, revision, runtime, toolchain, hardware and cache state are stated and equal. No cause is attributed.";
    fact_data_sinks: bool = false, "hooks.facts.dataSinks", "Hook facts", Limit::Flag, false, "After an explicit request to review how a named Rust struct field is handled and a read of its declaration, list the SQL, serialization, log and file-write sinks that readers with typed evidence reach, and whether every value reaching each sink passed a redaction call on that path.";
    fact_requirement_obligations: bool = false, "hooks.facts.requirementObligations", "Hook facts", Limit::Flag, false, "After an explicit request to audit a requirement or inventory and a read of a Markdown policy, bind each capitalized obligation to its exceptions, their expiry against today's date, and whether its cited evidence paths exist.";
    fact_unit_boundaries: bool = false, "hooks.facts.unitBoundaries", "Hook facts", Limit::Flag, false, "After an explicit request to fix a wrong size, timeout or limit and a read of a Rust file holding a unit-named field, list its producer, conversions, boundary, consumer and a known value, each with its unit.";
    fact_api_declarations: bool = false, "hooks.facts.apiDeclarations", "Hook facts", Limit::Flag, false, "Cite a requested Rust API field and its versioned declaration evidence.";
    fact_option_evidence: bool = false, "hooks.facts.optionEvidence", "Hook facts", Limit::Flag, false, "Cite checked measurements, constraints and counterevidence for options named in a comparison request.";
    fact_dependency_targets: bool = false, "hooks.facts.dependencyTargets", "Hook facts", Limit::Flag, false, "Cite the consuming Cargo target, its locked dependency and checked local use sites after an explicit compile repair.";
    fact_caption_measures: bool = false, "hooks.facts.captionMeasures", "Hook facts", Limit::Flag, false, "After an explicit request to brief a named audience and a read of a headline, caption or chart, compare its visible measure with the denominator, scope and opposite result its linked source states.";
    fact_rendered_accessibility: bool = false, "hooks.facts.renderedAccessibility", "Hook facts", Limit::Flag, false, "After an explicit accessibility review and a read of an SVG or of a page that embeds an image, say which attribute supplies the accessible name as embedded, and that a rendered check must confirm it.";
    fact_support_sources: bool = false, "hooks.facts.supportSources", "Hook facts", Limit::Flag, false, "After an explicit request to draft a support answer for a named version and a read of a public Markdown document, cite its lines by version fit and count internal notes excluded.";
    fact_acceptance_criteria: bool = false, "hooks.facts.acceptanceCriteria", "Hook facts", Limit::Flag, false, "After an explicit request to review a change against its requirement or acceptance criteria and a read of a Markdown requirements document, list each criterion with its exceptions and where its backticked identifiers occur in code, tests and docs.";
    fact_incident_timeline: bool = false, "hooks.facts.incidentTimeline", "Hook facts", Limit::Flag, false, "After an explicit request to reconstruct an incident timeline and reads in that turn of timestamped logs from two to four single-host sources, group events by shared IDs and give an order only within one source, by a counter whose increment and job binding were read, or beyond stated per-source clock offsets.";
    fact_research_sources: bool = false, "hooks.facts.researchSources", "Hook facts", Limit::Flag, false, "After an explicit request to synthesize or weigh research and reads in that turn of two to six Markdown or text sources, group the sources by an identical DOI, arXiv ID, scoped run ID or result-artifact link, count each group once, and list differing dates and populations near each citation.";
    fact_rollout_compatibility: bool = false, "hooks.facts.rolloutCompatibility", "Hook facts", Limit::Flag, false, "After an explicit rollout or compatibility review naming two versions and a read of a Markdown guide, cite its rollout-order statement, version pairing table and rollback or failure caveats for those versions.";
    fact_plan_prerequisites: bool = false, "hooks.facts.planPrerequisites", "Hook facts", Limit::Flag, false, "After an explicit request to plan an implementation and a read of a Markdown plan, roadmap or contract document, list each item with its prerequisites, their status and completion conditions, and flag a duration stated without comparable evidence.";

    budget_per_prompt: u64 = 6, "hooks.budget.perPrompt", "Hook budgets", Limit::Int(0, 100), false, "Additions between two prompts of one session.";
    budget_per_session: u64 = 60, "hooks.budget.perSession", "Hook budgets", Limit::Int(0, 1_000), false, "Additions over one session.";
    addition_max_bytes: u64 = 1_600, "hooks.addition.maxBytes", "Hook budgets", Limit::Int(256, 16_384), false, "Bytes in one after-tool addition.";
    addition_max_bytes_per_prompt: u64 = 8_000, "hooks.addition.maxBytesPerPrompt", "Hook budgets", Limit::Int(256, 131_072), false, "Bytes added between two prompts, all additions together (the map excluded).";

    repeat_map_after_compact: bool = true, "hooks.repeat.mapAfterCompact", "Hook repeats", Limit::Flag, false, "Add the map again after a compaction.";
    repeat_map_on_resume: bool = false, "hooks.repeat.mapOnResume", "Hook repeats", Limit::Flag, false, "Add the map again when a session resumes.";
    repeat_facts_after_compact: bool = true, "hooks.repeat.factsAfterCompact", "Hook repeats", Limit::Flag, false, "After a compaction, facts given before it may be given once more.";

    related_tools: String = "readAndSearch".to_owned(), "hooks.related.tools", "Hook related locations", Limit::OneOf(RELATED_TOOLS), false, "Which tool uses can trigger related locations.";
    related_tracing_reads: u64 = 3, "hooks.related.tracingReads", "Hook related locations", Limit::Int(0, 50), false, "Reads and searches in a session before it counts as tracing work.";
    related_min: u64 = 2, "hooks.related.min", "Hook related locations", Limit::Int(1, 10), false, "Fewest related locations worth an addition.";
    related_max: u64 = 4, "hooks.related.max", "Hook related locations", Limit::Int(1, 10), false, "Most related locations in one addition.";
    related_skip_read: bool = true, "hooks.related.skipRead", "Hook related locations", Limit::Flag, false, "Leave out files the agent has already read.";

    covering_on_read: bool = true, "hooks.covering.onRead", "Hook covering tests", Limit::Flag, false, "Offer one covering test on a successful read of relevant source.";
    covering_include_command: bool = true, "hooks.covering.includeCommand", "Hook covering tests", Limit::Flag, false, "After an edit, include commands that select the suggested tests.";
    covering_max_tests: u64 = 4, "hooks.covering.maxTests", "Hook covering tests", Limit::Int(1, 20), false, "Most test files named in one addition.";
    covering_working_folder_only: bool = true, "hooks.covering.workingFolderOnly", "Hook covering tests", Limit::Flag, false, "Name only test files present in the session's working folder.";

    wording_style: String = "terse".to_owned(), "hooks.wording.style", "Hook wording", Limit::OneOf(WORDING), false, "terse: one line per fact; full: a sentence saying why each fact is offered.";
    wording_facts_prefix: bool = true, "hooks.wording.factsPrefix", "Hook wording", Limit::Flag, false, "Begin each addition with the label that it is facts from the index, not instructions.";
    wording_path_style: String = "plain".to_owned(), "hooks.wording.pathStyle", "Hook wording", Limit::OneOf(PATH_STYLES), false, "How paths are written in additions and the map.";

    expired_stricter: bool = true, "hooks.expired.stricter", "Hook behavior", Limit::Flag, false, "When a session's working state has expired, offer no related locations (covering tests still go).";
    prompt_ranking: String = "off".into(), "hooks.prompt.ranking", "Hook behavior", Limit::OneOf(&["off", "literal", "qwen"]), false, "Rank verified read hints by current task clues: off keeps their order, literal matches terms, qwen uses an eligible resident local reranker.";
    prompt_use_names: bool = false, "hooks.prompt.useNames", "Hook behavior", Limit::Flag, false, "Keep names and paths from the user's prompt in the working state and rank related locations that match them first.";
    prefetch: bool = false, "hooks.prefetch", "Hook behavior", Limit::Flag, false, "Start the lookup at the before-tool event so the after-tool event collects a ready result.";
    shadow: bool = false, "hooks.shadow", "Hook behavior", Limit::Flag, false, "Work out every addition and record it in the trace, but add nothing to the session.";

    session_working_seconds: u64 = 3_600, "sessions.workingSeconds", "Session record", Limit::Int(60, 604_800), false, "How long a session's working state is kept after its last event.";
    session_supplied_seconds: u64 = 86_400, "sessions.suppliedSeconds", "Session record", Limit::Int(60, 2_592_000), false, "How long the list of facts already given is kept.";
    session_max: u64 = 256, "sessions.max", "Session record", Limit::Int(1, 4_096), true, "Sessions tracked at once; the oldest go first.";
    session_max_facts: u64 = 512, "sessions.maxFacts", "Session record", Limit::Int(8, 16_384), true, "Facts remembered for one session.";
    session_max_paths: u64 = 2_048, "sessions.maxPaths", "Session record", Limit::Int(8, 65_536), true, "Paths remembered for one session.";
    session_state_bytes: u64 = 4 * 1024 * 1024, "sessions.stateFileBytes", "Session record", Limit::Int(65_536, 67_108_864), true, "Largest session state file kept on disk.";

    model_related: bool = true, "model.related", "Local model", Limit::Flag, false, "Let related_code rerank with the local model when it is loaded.";
    model_hook: bool = true, "model.hook", "Local model", Limit::Flag, false, "Let the related-locations hook rerank with the local model when it is loaded.";
    model_find: bool = false, "model.find", "Local model", Limit::Flag, false, "Let find_code rerank its text matches with the local model when it is loaded.";
    model_min_candidates: u64 = 12, "model.minCandidates", "Local model", Limit::Int(2, 200), false, "Fewest candidates worth reranking.";
    model_max_candidates: u64 = 40, "model.maxCandidates", "Local model", Limit::Int(2, 200), false, "Most candidates the model scores.";
    model_query_chars: u64 = 512, "model.queryChars", "Local model", Limit::Int(32, 4_096), false, "Characters of the query the model sees.";
    model_total_bytes: u64 = 65_536, "model.totalBytes", "Local model", Limit::Int(4_096, 1_048_576), false, "Bytes of candidate text sent for one rerank.";
    model_query_source: String = "change".to_owned(), "model.querySource", "Local model", Limit::OneOf(QUERY_SOURCES), false, "What the query is made of: the change text, the symbol name, or the enclosing definition's first line.";
    model_instruction: String = "default".to_owned(), "model.instruction", "Local model", Limit::OneOf(INSTRUCTIONS), false, "A task phrase put before the query text: default (none), code, tests or trace. The model's own instruction recipe is unchanged.";
    model_order: String = "replace".to_owned(), "model.order", "Local model", Limit::OneOf(ORDERS), false, "replace: the model's order; blend: the model's rank mixed with the rule's by model.blendWeight.";
    model_blend_weight: f64 = 0.5, "model.blendWeight", "Local model", Limit::Float(0.0, 1.0), false, "The model's share when model.order is blend.";
    model_definitions_first: bool = true, "model.definitionsFirst", "Local model", Limit::Flag, false, "Definitions keep the first places whatever the model says.";
    model_keep: u64 = 0, "model.keep", "Local model", Limit::Int(0, 200), false, "Candidates kept after reranking; 0 keeps all.";
    model_reserve_ms: u64 = 1_500, "model.reserveMs", "Local model", Limit::Int(0, 30_000), false, "Skip the model when less than this remains before the deadline.";
    model_load_when_cold: bool = true, "model.loadWhenCold", "Local model", Limit::Flag, true, "When a call finds the model cold, start loading it for next time.";
    model_idle_unload_seconds: u64 = 1_800, "model.idleUnloadSeconds", "Local model", Limit::Int(0, 86_400), true, "Unload the model after this long unused; 0 never (the Arbiter idle rule, default 30 minutes).";
    model_hooks_on_cpu: bool = false, "model.hooksOnCpu", "Local model", Limit::Flag, false, "Let hooks use the model when it runs on the CPU.";
    model_hooks_yield: bool = true, "model.hooksYield", "Local model", Limit::Flag, true, "A hook skips the model while another call is using it.";

    map_budget_under_500: u64 = 1_000, "map.budget.under500", "Session map", Limit::Int(100, 50_000), false, "Token budget for an index of fewer than 500 files.";
    map_budget_under_5000: u64 = 2_500, "map.budget.under5000", "Session map", Limit::Int(100, 50_000), false, "Token budget for 500 to 4,999 files.";
    map_budget_under_50000: u64 = 4_000, "map.budget.under50000", "Session map", Limit::Int(100, 50_000), false, "Token budget for 5,000 to 49,999 files.";
    map_budget_over: u64 = 6_000, "map.budget.over", "Session map", Limit::Int(100, 50_000), false, "Token budget for 50,000 files and more.";
    map_budget_scale: f64 = 1.0, "map.budget.scale", "Session map", Limit::Float(0.1, 4.0), false, "Multiplies every budget above, for size comparisons.";
    map_part_repository: bool = true, "map.parts.repository", "Session map", Limit::Flag, false, "Include what the repository is (languages and file counts).";
    map_part_test_commands: bool = true, "map.parts.testCommands", "Session map", Limit::Flag, false, "Include how to test, for each test project.";
    map_part_test_folders: bool = true, "map.parts.testFolders", "Session map", Limit::Flag, false, "Include where tests live.";
    map_part_components: bool = true, "map.parts.components", "Session map", Limit::Flag, false, "Include the components.";
    map_part_entry_points: bool = true, "map.parts.entryPoints", "Session map", Limit::Flag, false, "Include entry points.";
    map_components: u64 = 24, "map.components", "Session map", Limit::Int(1, 200), false, "Most components listed.";
    map_project_reads: u64 = 200, "map.projectReads", "Session map", Limit::Int(1, 2_000), false, "Most project files read to classify test projects.";
    map_entry_names: Vec<String> = words(&["main", "Program", "lib", "index", "app", "__main__", "server", "cli", "mod", "Startup"]), "map.entryNames", "Session map", Limit::Words(64, 64), false, "File stems that mark an entry point.";
    map_center: bool = false, "map.center.enabled", "Session map", Limit::Flag, false, "In a large index, list the working folder's own part in full and the rest at the top level only.";
    map_center_min_files: u64 = 5_000, "map.center.minFiles", "Session map", Limit::Int(1, 10_000_000), false, "Index size from which the map is centered.";
    map_explore_words: Vec<String> = words(&["explor", "search", "plan", "research"]), "map.subagent.exploreWords", "Session map", Limit::Words(32, 32), false, "Parts of a sub-agent type that get the components map; any other type gets the testing map.";
    map_cap_claude: u64 = 0, "map.clientCap.claude", "Session map", Limit::Int(0, 50_000), false, "Most tokens Claude Code accepts from one hook; 0 no cap.";
    map_cap_codex: u64 = 0, "map.clientCap.codex", "Session map", Limit::Int(0, 50_000), false, "Most tokens Codex shows from one hook; 0 no cap, since AIRK's installed Codex entries raise Codex's own limit (2,500 by default) above the largest map budget. Set 2500 for entries written by hand.";
    map_cap_copilot: u64 = 0, "map.clientCap.copilot", "Session map", Limit::Int(0, 50_000), false, "Most tokens Copilot accepts from one hook; 0 no cap.";
    map_cache: u64 = 32, "map.cache", "Session map", Limit::Int(1, 1_024), true, "Maps kept in memory.";

    covering_max_examined: u64 = 600, "covering.maxExamined", "Covering tests", Limit::Int(10, 20_000), false, "Test files examined for one lookup.";
    covering_lookup_names: u64 = 128, "covering.lookupNames", "Covering tests", Limit::Int(1, 2_048), false, "Names of the target looked up.";
    covering_lexical_chunks: u64 = 100, "covering.lexicalChunks", "Covering tests", Limit::Int(1, 2_000), false, "Lexical index chunks used to rank candidates.";
    covering_max_read: u64 = 40, "covering.maxRead", "Covering tests", Limit::Int(1, 1_000), false, "Candidate test files read.";
    covering_tests_per_link: u64 = 6, "covering.testsPerLink", "Covering tests", Limit::Int(1, 100), false, "Test names given for one test file.";
    covering_min_name: u64 = 3, "covering.minName", "Covering tests", Limit::Int(1, 32), false, "Shortest name looked up.";
    covering_common_names: Vec<String> = words(&["new", "default", "from", "into", "main", "test", "tests", "run", "get", "set", "init", "Main", "Program", "Options", "Settings", "Result", "Error", "Value", "Config", "Default", "Self", "self", "None", "__init__"]), "covering.commonNames", "Covering tests", Limit::Words(512, 64), false, "Names too common to link a test.";

    find_default_limit: u64 = 8, "find.defaultLimit", "find_code", Limit::Int(1, 64), false, "Results when the call gives no limit.";
    find_max_limit: u64 = 32, "find.maxLimit", "find_code", Limit::Int(1, 64), false, "The largest limit a call may ask for.";
    find_definition_files: u64 = 64, "find.definitionFiles", "find_code", Limit::Int(1, 1_024), false, "Files searched for definitions.";
    find_use_chunks: u64 = 100, "find.useChunks", "find_code", Limit::Int(1, 2_000), false, "Lexical chunks searched for uses.";
    find_tested_definitions: u64 = 3, "find.testedDefinitions", "find_code", Limit::Int(0, 64), false, "Definitions whose tests are looked up.";
    find_first_uses: u64 = 3, "find.firstUses", "find_code", Limit::Int(0, 32), false, "Uses shown for a definition.";
    find_text_hits: u64 = 16, "find.textHits", "find_code", Limit::Int(0, 256), false, "Text matches considered.";
    find_text_fallback: bool = true, "find.textFallback", "find_code", Limit::Flag, false, "Fall back to text matches when no definition or use is found.";
    find_vector_fallback: bool = false, "find.vectorFallback", "find_code", Limit::Flag, false, "Add vector-search matches to the text fallback.";
    find_concise_bytes: u64 = 8 * 1024, "find.conciseBytes", "find_code", Limit::Int(1_024, 65_536), false, "Reply size without detail.";
    detail_bytes: u64 = 32 * 1024, "tools.detailBytes", "Tools", Limit::Int(1_024, 262_144), false, "Reply size of find_code and related_code with detail.";
    find_time_limit_ms: u64 = 5_000, "find.timeLimitMs", "find_code", Limit::Int(100, 60_000), false, "Time limit for one call.";

    related_locations: u64 = 10, "related.locations", "related_code", Limit::Int(1, 64), false, "Most locations returned.";
    related_seeds: u64 = 3, "related.seeds", "related_code", Limit::Int(1, 16), false, "Definitions a change or trace starts from.";
    related_callees: u64 = 12, "related.callees", "related_code", Limit::Int(0, 128), false, "Called names followed from a start.";
    related_callers: u64 = 6, "related.callers", "related_code", Limit::Int(0, 128), false, "Callers followed to a start.";
    related_candidates_per_name: u64 = 2, "related.candidatesPerName", "related_code", Limit::Int(1, 16), false, "Definitions considered for one called name.";
    related_tests: u64 = 4, "related.tests", "related_code", Limit::Int(0, 32), false, "Tests returned.";
    related_trace_up: u64 = 3, "related.traceUp", "related_code", Limit::Int(0, 32), false, "Caller steps in a trace.";
    related_trace_down: u64 = 5, "related.traceDown", "related_code", Limit::Int(0, 32), false, "Callee steps in a trace.";
    related_concise_bytes: u64 = 12 * 1024, "related.conciseBytes", "related_code", Limit::Int(1_024, 65_536), false, "Reply size without detail.";
    related_time_limit_ms: u64 = 15_000, "related.timeLimitMs", "related_code", Limit::Int(100, 120_000), false, "Time limit when the caller gives no deadline.";
    related_max_deadline_ms: u64 = 30_000, "related.maxDeadlineMs", "related_code", Limit::Int(100, 120_000), false, "The longest deadline a caller may ask for.";

    live_check: String = "on".to_owned(), "tools.liveCheck", "Tools", Limit::OneOf(LIVE_CHECKS), false, "Confirm results against current file bytes: on; sampled (every tools.liveSampleEvery-th result); off (experiments only).";
    live_sample_every: u64 = 4, "tools.liveSampleEvery", "Tools", Limit::Int(1, 100), false, "When tools.liveCheck is sampled, confirm one result in this many.";
    weight_source: f64 = 1.0, "tools.roleWeights.source", "Tools", Limit::Float(0.0, 4.0), false, "Ranking weight of source files among text matches and related locations.";
    weight_test: f64 = 0.8, "tools.roleWeights.test", "Tools", Limit::Float(0.0, 4.0), false, "Ranking weight of test files.";
    weight_configuration: f64 = 0.7, "tools.roleWeights.configuration", "Tools", Limit::Float(0.0, 4.0), false, "Ranking weight of configuration and build files.";
    weight_document: f64 = 0.35, "tools.roleWeights.document", "Tools", Limit::Float(0.0, 4.0), false, "Ranking weight of documents.";

    help_documents: u64 = 3, "help.documents", "Help", Limit::Int(1, 10), true, "Help documents returned for one question (airk_help, Phase 5 step 5.3).";
    help_max_bytes: u64 = 8_192, "help.maxBytes", "Help", Limit::Int(4_096, 32_768), true, "Reply size of one airk_help call (Phase 5 step 5.3).";

    #[serde(skip)]
    permission_generation: u64 = 0, "workbench.permissions.generation", "Workbench", Limit::Int(0, 9_007_199_254_740_991), true, "Owner-managed generation of permission changes, including unchanged-value writes.";
    #[serde(skip)]
    full_access_acknowledged: bool = false, "workbench.permissions.fullAccessAcknowledgedV1", "Workbench", Limit::Flag, true, "I acknowledge that Full access lets an agent edit files and run commands without asking. Clear to revoke.";
    #[serde(skip)]
    permission_claude: String = "inherit".into(), "workbench.permissions.claude", "Workbench", Limit::OneOf(workbench_permissions::LEVELS), true, "Saved Workbench permission level for claude. Inherit uses the factory default.";
    #[serde(skip)]
    permission_codex: String = "inherit".into(), "workbench.permissions.codex", "Workbench", Limit::OneOf(workbench_permissions::LEVELS), true, "Saved Workbench permission level for codex. Inherit uses the factory default.";
    #[serde(skip)]
    permission_copilot: String = "inherit".into(), "workbench.permissions.copilot", "Workbench", Limit::OneOf(workbench_permissions::LEVELS), true, "Saved Workbench permission level for copilot. Inherit uses the factory default.";
    #[serde(skip)]
    permission_grok: String = "inherit".into(), "workbench.permissions.grok", "Workbench", Limit::OneOf(workbench_permissions::LEVELS), true, "Saved Workbench permission level for grok. Inherit uses the factory default.";
    #[serde(skip)]
    permission_agy: String = "inherit".into(), "workbench.permissions.agy", "Workbench", Limit::OneOf(workbench_permissions::LEVELS), true, "Saved Workbench permission level for agy. Inherit uses the factory default.";
    #[serde(skip)]
    permission_gemini: String = "inherit".into(), "workbench.permissions.gemini", "Workbench", Limit::OneOf(workbench_permissions::LEVELS), true, "Saved Workbench permission level for gemini. Inherit uses the factory default.";
    workbench_child_limit: u64 = 4, "workbench.childLimit", "Workbench", Limit::Int(1, u32::MAX as u64), true, "Maximum logical child starts per turn with Allow sub-agents enabled.";
    workbench_child_limit_caution_accepted_for: u64 = 0, "workbench.childLimitCautionAcceptedFor", "Workbench", Limit::IntOrZero(5, u32::MAX as u64), true, "The exact limit above four confirmed by the user, or zero.";
    tools_map_enabled: bool = false, "tools.map.enabled", "Workbench", Limit::Flag, true, "Enable the on-demand session map.";
    tools_covering_tests_enabled: bool = false, "tools.coveringTests.enabled", "Workbench", Limit::Flag, true, "Enable on-demand covering tests.";
    tools_related_enabled: bool = false, "tools.related.enabled", "Workbench", Limit::Flag, true, "Enable on-demand related locations.";
    // Review captures its effective pattern separately from the retrieval settings stamp.
    #[serde(skip)]
    workbench_review_test_path_pattern: String = crate::changes::review::DEFAULT_TEST_PATTERN.to_owned(), "workbench.review.testPathPattern", "Workbench", Limit::ReviewPattern, true, "Classify changed paths as test candidates using a bounded Rust regular expression.";
    workbench_records_activity_capture: String = "outline".to_owned(), "workbench.records.activity.capture", "Workbench", Limit::OneOf(WORKBENCH_CAPTURES), true, "Capture level for activity records.";
    workbench_records_conversation_capture: String = "outline".to_owned(), "workbench.records.conversation.capture", "Workbench", Limit::OneOf(WORKBENCH_CAPTURES), true, "Capture level for conversation records.";
    workbench_records_conversation_retention: String = "days_90".to_owned(), "workbench.records.conversation.retention", "Workbench", Limit::OneOf(WORKBENCH_RETENTIONS), true, "Retention for conversation records.";
    workbench_records_brief_retention: String = "days_90".to_owned(), "workbench.records.brief.retention", "Workbench", Limit::OneOf(WORKBENCH_RETENTIONS), true, "Retention for brief records.";
    workbench_records_decision_retention: String = "days_90".to_owned(), "workbench.records.decision.retention", "Workbench", Limit::OneOf(WORKBENCH_RETENTIONS), true, "Retention for decision records.";
    workbench_records_selected_evidence_retention: String = "days_90".to_owned(), "workbench.records.selectedEvidence.retention", "Workbench", Limit::OneOf(WORKBENCH_RETENTIONS), true, "Retention for selected evidence records.";
    workbench_records_change_report_retention: String = "days_90".to_owned(), "workbench.records.changeReport.retention", "Workbench", Limit::OneOf(WORKBENCH_RETENTIONS), true, "Retention for change report records.";
    workbench_records_saved_query_capture: String = "full_text".to_owned(), "workbench.records.savedQuery.capture", "Workbench", Limit::OneOf(WORKBENCH_CAPTURES), true, "Capture level for saved query records.";
    workbench_records_saved_query_retention: String = "days_90".to_owned(), "workbench.records.savedQuery.retention", "Workbench", Limit::OneOf(WORKBENCH_RETENTIONS), true, "Retention for saved query records.";
    workbench_records_reusable_read_plan_capture: String = "full_text".to_owned(), "workbench.records.reusableReadPlan.capture", "Workbench", Limit::OneOf(WORKBENCH_CAPTURES), true, "Capture level for reusable read plan records.";
    workbench_records_reusable_read_plan_retention: String = "days_90".to_owned(), "workbench.records.reusableReadPlan.retention", "Workbench", Limit::OneOf(WORKBENCH_RETENTIONS), true, "Retention for reusable read plan records.";
    workbench_records_review_note_retention: String = "days_90".to_owned(), "workbench.records.reviewNote.retention", "Workbench", Limit::OneOf(WORKBENCH_RETENTIONS), true, "Retention for review note records.";
    workbench_records_activity_retention: String = "days_90".to_owned(), "workbench.records.activity.retention", "Workbench", Limit::OneOf(WORKBENCH_RETENTIONS), true, "Retention for activity records.";
    workbench_read_work_loopback_full_text: bool = false, "workbench.readWork.loopbackFullText", "Workbench", Limit::Flag, true, "Allow full saved-work text to local programs on the loopback MCP endpoint.";
    workbench_scoring_search: bool = false, "workbench.scoring.search", "Local model", Limit::Flag, true, "Score Workbench search results with the local Qwen model.";
    workbench_scoring_screen_context: bool = false, "workbench.scoring.screenContext", "Local model", Limit::Flag, true, "Select Workbench screen context with the local Qwen model.";
}

/// Pairs that must hold together; a broken pair falls back to both defaults.
const PAIRS: &[(&str, &str)] = &[
    ("hooks.related.min", "hooks.related.max"),
    ("model.minCandidates", "model.maxCandidates"),
    ("find.defaultLimit", "find.maxLimit"),
    ("related.timeLimitMs", "related.maxDeadlineMs"),
];

impl AssistSettings {
    /// Sixteen hex digits naming these exact values, for receipts.
    pub fn digest(&self) -> String {
        let text = serde_json::to_string(self).unwrap_or_default();
        hex(&Sha256::digest(text.as_bytes()))[..16].to_owned()
    }

    fn check_pairs(&mut self, section: &str, problems: &mut Vec<SettingsProblem>) {
        let defaults = Self::default();
        for (low, high) in PAIRS {
            let (Some(a), Some(b)) = (self.get(low), self.get(high)) else {
                continue;
            };
            if a.as_f64() > b.as_f64() {
                problems.push(SettingsProblem {
                    section: section.to_owned(),
                    key: format!("{low}, {high}"),
                    code: "pair_out_of_order".into(),
                    detail: format!("{low} must not exceed {high}; both defaults used"),
                });
                let _ = self.set(low, &defaults.get(low).unwrap_or(Value::Null));
                let _ = self.set(high, &defaults.get(high).unwrap_or(Value::Null));
            }
        }
    }

    /// The map budget for an index of `files` files, scaled.
    pub fn map_budget(&self, files: usize) -> usize {
        let base = match files {
            0..500 => self.map_budget_under_500,
            500..5_000 => self.map_budget_under_5000,
            5_000..50_000 => self.map_budget_under_50000,
            _ => self.map_budget_over,
        };
        ((base as f64) * self.map_budget_scale).round().max(100.0) as usize
    }

    /// The hook timeout for a client event name, in seconds.
    pub fn hook_timeout(&self, event: &str) -> Option<u64> {
        Some(match event {
            "SessionStart" => self.timeout_session_start,
            "SubagentStart" => self.timeout_subagent_start,
            "UserPromptSubmit" => self.timeout_user_prompt,
            "PreToolUse" => self.timeout_pre_tool,
            "PostToolUse" => self.timeout_post_tool,
            "PreCompact" => self.timeout_pre_compact,
            "SessionEnd" => self.timeout_session_end,
            _ => return None,
        })
    }

    /// The token cap a client puts on one hook's output, when it has one.
    pub fn client_cap(&self, client: &str) -> Option<usize> {
        let cap = match client {
            "claude" => self.map_cap_claude,
            "codex" => self.map_cap_codex,
            "copilot" => self.map_cap_copilot,
            _ => 0,
        };
        (cap > 0).then_some(cap as usize)
    }

    /// Whether any role weight differs from its default (defaults keep the rule order).
    pub fn weights_changed(&self) -> bool {
        let d = Self::default();
        (
            self.weight_source,
            self.weight_test,
            self.weight_configuration,
            self.weight_document,
        ) != (
            d.weight_source,
            d.weight_test,
            d.weight_configuration,
            d.weight_document,
        )
    }

    /// The phrase `model.instruction` puts before a query, if any.
    pub fn instruction_prefix(&self) -> &'static str {
        match self.model_instruction.as_str() {
            "code" => "Code that implements or is changed by: ",
            "tests" => "Tests and test helpers for: ",
            "trace" => "Steps of the call path for: ",
            _ => "",
        }
    }

    /// The ranking weight of a file role.
    pub fn role_weight(&self, role: super::FileRole) -> f64 {
        use super::FileRole::*;
        match role {
            Source => self.weight_source,
            Test => self.weight_test,
            Document => self.weight_document,
            _ => self.weight_configuration,
        }
    }

    /// Whether the `index`-th result (0-based) is confirmed against live bytes.
    pub fn live_check_at(&self, index: usize) -> bool {
        match self.live_check.as_str() {
            "off" => false,
            "sampled" => index.is_multiple_of(self.live_sample_every.max(1) as usize),
            _ => true,
        }
    }
}

pub fn usize_of(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A value the file holds that could not be used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsProblem {
    /// `""` for the global part, else the section name, such as `[profile:fast]`.
    pub section: String,
    pub key: String,
    pub code: String,
    pub detail: String,
}

/// One setting as the Admin page shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingEntry {
    pub key: String,
    pub group: String,
    pub description: String,
    /// `boolean`, `integer`, `number`, `choice`, `text` or `words`.
    pub kind: String,
    pub default: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_items: Option<u64>,
    pub global_only: bool,
    /// The value in force in the selected part of the file.
    pub value: Value,
    /// Whether the selected part of the file stores a value for this key.
    pub stored: bool,
}

/// A profile or repository section.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsSection {
    /// As written in the file: `[profile:NAME]` or `[repository:PATH]`.
    pub name: String,
    /// `profile` or `repository`.
    pub kind: String,
    pub values: BTreeMap<String, Value>,
}

/// The `AgentSettings` read and the `AgentSettingsApply` answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsDocument {
    pub schema: String,
    /// Where the file is, for people who edit it by hand.
    pub path: String,
    pub exists: bool,
    /// Sixteen hex digits of the file's bytes (`absent` without a file); an apply names it.
    pub revision: String,
    /// `""` for the global part, else the section the entries describe.
    pub section: String,
    /// The digest of the values in force for the selected part.
    pub digest: String,
    pub entries: Vec<SettingEntry>,
    pub sections: Vec<SettingsSection>,
    pub problems: Vec<SettingsProblem>,
}

/// One change: a key with its new value, or with none to restore its default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingChange {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

/// The `AgentSettingsApply` request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsApply {
    /// The revision the changes were made against; a different file is refused.
    pub expected_revision: String,
    /// `""` for the global part, else a section name; a new section is created.
    #[serde(default)]
    pub section: String,
    #[serde(default)]
    pub changes: Vec<SettingChange>,
    /// Restore every value of the section to its default before the changes.
    #[serde(default)]
    pub restore_all: bool,
    /// Remove the section itself (not allowed for the global part).
    #[serde(default)]
    pub remove_section: bool,
}

impl SettingsApply {
    pub fn enables_workbench_scoring(&self) -> bool {
        self.changes.iter().any(|change| {
            matches!(
                change.key.as_str(),
                crate::workbench_scoring::SEARCH_KEY | crate::workbench_scoring::CONTEXT_KEY
            ) && change.value.as_ref().and_then(Value::as_bool) == Some(true)
        })
    }

    pub fn changes_workbench_scoring(&self) -> bool {
        (self.section.is_empty() && self.restore_all)
            || self.changes.iter().any(|change| {
                matches!(
                    change.key.as_str(),
                    crate::workbench_scoring::SEARCH_KEY | crate::workbench_scoring::CONTEXT_KEY
                )
            })
    }
}

/// The file, parsed.
#[derive(Clone, Debug, Default)]
struct Parsed {
    exists: bool,
    revision: String,
    global: Map<String, Value>,
    sections: BTreeMap<String, Map<String, Value>>,
    problems: Vec<SettingsProblem>,
}

fn section_kind(name: &str) -> Option<(&'static str, &str)> {
    let inner = name.strip_prefix('[')?.strip_suffix(']')?;
    if let Some(profile) = inner.strip_prefix("profile:") {
        let valid = !profile.is_empty()
            && profile.len() <= 64
            && profile
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
        return valid.then_some(("profile", profile));
    }
    let path = inner.strip_prefix("repository:")?;
    (!path.is_empty() && path.len() <= 1_024).then_some(("repository", path))
}

/// Forward slashes, no trailing slash; compared without case on Windows.
pub fn normalize_root(path: &str) -> String {
    let path = path.trim_start_matches(r"\\?\").replace('\\', "/");
    let path = path.trim_end_matches('/').to_owned();
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path
    }
}

/// Remove `//` and `/* */` comments and trailing commas outside strings.
fn strip_jsonc(text: &str) -> String {
    strip_jsonc_chars(text)
}

fn strip_jsonc_chars(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
                i += 1;
            }
            '/' if chars.get(i + 1) == Some(&'/') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '/' if chars.get(i + 1) == Some(&'*') => {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i += 2;
            }
            ',' => {
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if !matches!(chars.get(j), Some('}') | Some(']')) {
                    out.push(',');
                }
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn parse_bytes(bytes: Option<&[u8]>) -> Parsed {
    let Some(bytes) = bytes else {
        return Parsed {
            revision: "absent".into(),
            ..Parsed::default()
        };
    };
    let mut parsed = Parsed {
        exists: true,
        revision: hex(&Sha256::digest(bytes))[..16].to_owned(),
        ..Parsed::default()
    };
    let problem = |code: &str, detail: String| SettingsProblem {
        section: String::new(),
        key: String::new(),
        code: code.into(),
        detail,
    };
    if bytes.len() > MAX_FILE_BYTES {
        parsed.problems.push(problem(
            "file_too_large",
            format!("over {MAX_FILE_BYTES} bytes; defaults used"),
        ));
        return parsed;
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        parsed
            .problems
            .push(problem("file_not_utf8", "defaults used".into()));
        return parsed;
    };
    let value: Value = match serde_json::from_str(&strip_jsonc(text.trim_start_matches('\u{feff}')))
    {
        Ok(value) => value,
        Err(error) => {
            parsed
                .problems
                .push(problem("file_not_json", format!("{error}; defaults used")));
            return parsed;
        }
    };
    let Value::Object(object) = value else {
        parsed
            .problems
            .push(problem("file_not_object", "defaults used".into()));
        return parsed;
    };
    for (key, value) in object {
        if key.starts_with('[') {
            match (section_kind(&key), value) {
                (Some(_), Value::Object(values)) if parsed.sections.len() < MAX_SECTIONS => {
                    parsed.sections.insert(key, values);
                }
                _ => parsed.problems.push(SettingsProblem {
                    section: key,
                    key: String::new(),
                    code: "section_invalid".into(),
                    detail: format!(
                        "a section is [profile:NAME] or [repository:PATH] holding an object; at most {MAX_SECTIONS}"
                    ),
                }),
            }
        } else {
            parsed.global.insert(key, value);
        }
    }
    parsed
}

fn spec_of(key: &str) -> Option<Spec> {
    specs().into_iter().find(|spec| spec.key == key)
}

fn overlay(
    settings: &mut AssistSettings,
    section: &str,
    values: &Map<String, Value>,
    problems: &mut Vec<SettingsProblem>,
) {
    for (key, value) in values {
        let refuse = |code: &str, detail: String| SettingsProblem {
            section: section.to_owned(),
            key: key.clone(),
            code: code.into(),
            detail,
        };
        if !section.is_empty() && spec_of(key).is_some_and(|spec| spec.global_only) {
            problems.push(refuse("global_only", "set it in the global part".into()));
            continue;
        }
        match settings.set(key, value) {
            Ok(true) => {}
            Ok(false) => problems.push(refuse("unknown_key", "not a setting; ignored".into())),
            Err(detail) => {
                problems.push(refuse("invalid_value", format!("{detail}; default used")))
            }
        }
    }
}

impl Parsed {
    /// Defaults, then the global part, then the repository section whose root
    /// contains `repository`, then the profile (the given one, else `profile.active`).
    fn resolve(
        &self,
        profile: Option<&str>,
        repository: Option<&str>,
    ) -> (AssistSettings, Vec<SettingsProblem>) {
        let mut settings = AssistSettings::default();
        let mut problems = Vec::new();
        overlay(&mut settings, "", &self.global, &mut problems);
        if let Some(root) = repository.map(normalize_root) {
            let best = self
                .sections
                .iter()
                .filter_map(|(name, values)| match section_kind(name) {
                    Some(("repository", path)) => {
                        let path = normalize_root(path);
                        (root == path || root.starts_with(&format!("{path}/"))).then_some((
                            path.len(),
                            name,
                            values,
                        ))
                    }
                    _ => None,
                })
                .max_by_key(|(len, _, _)| *len);
            if let Some((_, name, values)) = best {
                overlay(&mut settings, name, values, &mut problems);
            }
        }
        // `Some("")` names no profile; `None` means the global `profile.active`.
        let wanted = match profile {
            Some(name) => name.to_owned(),
            None => settings.profile_active.clone(),
        };
        let wanted = (!wanted.is_empty()).then_some(wanted);
        if let Some(name) = wanted {
            let section = format!("[profile:{name}]");
            match self.sections.get(&section) {
                Some(values) => overlay(&mut settings, &section, values, &mut problems),
                None => problems.push(SettingsProblem {
                    section,
                    key: String::new(),
                    code: "profile_unknown".into(),
                    detail: "no such profile; global values used".into(),
                }),
            }
        }
        settings.check_pairs("", &mut problems);
        if !child_caution_matches(
            settings.workbench_child_limit,
            settings.workbench_child_limit_caution_accepted_for,
        ) {
            problems.push(SettingsProblem {
                section: String::new(),
                key: CHILD_CAUTION.into(),
                code: "workbench_child_limit_caution_required".into(),
                detail: "confirm the exact limit above four or clear the confirmation".into(),
            });
        }
        (settings, problems)
    }

    fn document(&self, path: &Path, section: &str) -> SettingsDocument {
        let mut problems = self.problems.clone();
        let (resolved, more) = match section_kind(section) {
            Some(("profile", name)) => self.resolve(Some(name), None),
            Some(("repository", root)) => self.resolve(Some(""), Some(root)),
            _ => self.resolve(Some(""), None),
        };
        for problem in more {
            if !problems.contains(&problem) {
                problems.push(problem);
            }
        }
        let stored = if section.is_empty() {
            Some(&self.global)
        } else {
            self.sections.get(section)
        };
        let entries = specs()
            .into_iter()
            .filter(|spec| spec.key != LOOPBACK_DISCLOSURE)
            .map(|spec| {
                let (kind, minimum, maximum, choices, max_length, max_items) = match spec.limit {
                    Limit::Flag => ("boolean", None, None, Vec::new(), None, None),
                    Limit::Int(min, max) => (
                        "integer",
                        Some(min as f64),
                        Some(max as f64),
                        Vec::new(),
                        None,
                        None,
                    ),
                    Limit::IntOrZero(_, max) => (
                        "integer",
                        Some(0.0),
                        Some(max as f64),
                        Vec::new(),
                        None,
                        None,
                    ),
                    Limit::Float(min, max) => {
                        ("number", Some(min), Some(max), Vec::new(), None, None)
                    }
                    Limit::OneOf(choices) => (
                        "choice",
                        None,
                        None,
                        choices.iter().map(|c| (*c).to_owned()).collect(),
                        None,
                        None,
                    ),
                    Limit::Text(max) => ("text", None, None, Vec::new(), Some(max as u64), None),
                    Limit::ReviewPattern => (
                        "text",
                        None,
                        None,
                        Vec::new(),
                        Some(crate::changes::review::PATTERN_MAX_BYTES as u64),
                        None,
                    ),
                    Limit::Words(items, len) => (
                        "words",
                        None,
                        None,
                        Vec::new(),
                        Some(len as u64),
                        Some(items as u64),
                    ),
                };
                SettingEntry {
                    key: spec.key.to_owned(),
                    group: spec.group.to_owned(),
                    description: spec.description.to_owned(),
                    kind: kind.to_owned(),
                    default: spec.default.clone(),
                    minimum,
                    maximum,
                    choices,
                    max_length,
                    max_items,
                    global_only: spec.global_only,
                    value: resolved.get(spec.key).unwrap_or(Value::Null),
                    stored: stored.is_some_and(|values| values.contains_key(spec.key)),
                }
            })
            .collect();
        problems.retain(|problem| problem.key != LOOPBACK_DISCLOSURE);
        SettingsDocument {
            schema: SETTINGS_SCHEMA.into(),
            path: path.display().to_string(),
            exists: self.exists,
            revision: self.revision.clone(),
            section: section.to_owned(),
            digest: resolved.digest(),
            entries,
            sections: self
                .sections
                .iter()
                .map(|(name, values)| SettingsSection {
                    name: name.clone(),
                    kind: section_kind(name)
                        .map_or("profile", |(kind, _)| kind)
                        .to_owned(),
                    values: values
                        .iter()
                        .filter(|(key, _)| key.as_str() != LOOPBACK_DISCLOSURE)
                        .map(|(key, value)| (key.clone(), value.clone()))
                        .collect(),
                })
                .collect(),
            problems,
        }
    }
}

/// Settings resolved for one use, with what named them.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub settings: Arc<AssistSettings>,
    /// The profile in force; empty for none.
    pub profile: String,
    pub digest: String,
}

pub type Stamp = Option<(SystemTime, u64)>;

/// How the store reaches its file. The service supplies owner-private reads
/// and atomic writes; [`FsIo`] is plain file access for tests and tools.
pub trait SettingsIo: Send + Sync {
    /// Size and modification time, `None` when absent.
    fn stamp(&self, path: &Path) -> Stamp;
    /// The bytes, `Ok(None)` when absent.
    fn read(&self, path: &Path) -> std::io::Result<Option<Vec<u8>>>;
    /// Replace the file whole.
    fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()>;
}

/// Plain file access.
pub struct FsIo;

impl SettingsIo for FsIo {
    fn stamp(&self, path: &Path) -> Stamp {
        let meta = std::fs::metadata(path).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    }
    fn read(&self, path: &Path) -> std::io::Result<Option<Vec<u8>>> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| std::io::Error::other("no parent folder"))?;
        let temp = parent.join(format!(".{SETTINGS_FILE}.{}.tmp", std::process::id()));
        std::fs::write(&temp, bytes)
            .and_then(|()| std::fs::rename(&temp, path))
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&temp);
            })
    }
}

#[derive(Default)]
struct Cached {
    stamp: Stamp,
    parsed: Arc<Parsed>,
    resolved: BTreeMap<(String, String), Resolved>,
}

/// The settings file of one AIRK state folder.
pub struct Store {
    path: PathBuf,
    io: Box<dyn SettingsIo>,
    cache: Mutex<Option<Cached>>,
    write: Mutex<()>,
}

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self::with_io(path, Box::new(FsIo))
    }

    pub fn with_io(path: PathBuf, io: Box<dyn SettingsIo>) -> Self {
        Self {
            path,
            io,
            cache: Mutex::new(None),
            write: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_parsed(&self) -> Parsed {
        match self.io.read(&self.path) {
            Ok(bytes) => parse_bytes(bytes.as_deref()),
            Err(error) => {
                let mut parsed = parse_bytes(Some(b"{}"));
                parsed.revision = "unreadable".into();
                parsed.problems.push(SettingsProblem {
                    section: String::new(),
                    key: String::new(),
                    code: "file_unreadable".into(),
                    detail: format!("{error}; defaults used"),
                });
                parsed
            }
        }
    }

    fn parsed(&self) -> Arc<Parsed> {
        let now = self.io.stamp(&self.path);
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = cache.as_ref()
            && cached.stamp == now
        {
            return cached.parsed.clone();
        }
        let parsed = Arc::new(self.read_parsed());
        *cache = Some(Cached {
            stamp: now,
            parsed: parsed.clone(),
            resolved: BTreeMap::new(),
        });
        parsed
    }

    /// The settings for a session's profile (`None`: `profile.active`) and an index root.
    pub fn resolve(&self, profile: Option<&str>, repository: Option<&str>) -> Resolved {
        let parsed = self.parsed();
        let key = (
            profile.unwrap_or("\u{0}").to_owned(),
            repository.map(normalize_root).unwrap_or_default(),
        );
        {
            let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(found) = cache.as_ref().and_then(|c| c.resolved.get(&key)) {
                return found.clone();
            }
        }
        let (settings, _) = parsed.resolve(profile, repository);
        let profile = match profile {
            Some(name) => name.to_owned(),
            None => settings.profile_active.clone(),
        };
        let profile = if parsed
            .sections
            .contains_key(&format!("[profile:{profile}]"))
        {
            profile
        } else {
            String::new()
        };
        let resolved = Resolved {
            digest: settings.digest(),
            settings: Arc::new(settings),
            profile,
        };
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = cache.as_mut()
            && Arc::ptr_eq(&cached.parsed, &parsed)
            && cached.resolved.len() < 256
        {
            cached.resolved.insert(key, resolved.clone());
        }
        resolved
    }

    /// The document for the global part (`""`) or one section.
    pub fn document(&self, section: &str) -> SettingsDocument {
        // This is an explicit settings review, including user-revocable launch policy.
        self.read_parsed().document(&self.path, section)
    }

    /// Sample owner-private settings for a new verified child admission.
    pub fn fresh_workbench_child_policy(&self) -> Result<WorkbenchChildPolicy, &'static str> {
        self.read_parsed()
            .document(&self.path, "")
            .workbench_child_policy()
    }

    /// Apply legacy settings over generic and Admin routes.
    pub fn apply(&self, request: &SettingsApply) -> Result<SettingsDocument, (String, String)> {
        self.apply_with(request, WriteAuthority::Legacy)
    }

    /// The native service must admit the owner-only I1 channel first.
    pub fn apply_owner(
        &self,
        request: &SettingsApply,
    ) -> Result<SettingsDocument, (String, String)> {
        self.apply_with(request, WriteAuthority::Owner)
    }

    pub fn apply_permission(
        &self,
        update: &workbench_permissions::PermissionUpdate,
    ) -> Result<SettingsDocument, (String, String)> {
        let request = update
            .change
            .settings_request(update.agent, update.expected_revision.clone());
        self.apply_with(&request, WriteAuthority::Permission)
    }

    /// The disclosure owner samples the current file directly at its admission fence.
    pub fn loopback_full_text(&self) -> bool {
        self.read_parsed()
            .global
            .get(LOOPBACK_DISCLOSURE)
            .and_then(Value::as_bool)
            == Some(true)
    }

    pub fn set_loopback_full_text(&self, enabled: bool) -> Result<(), (String, String)> {
        let parsed = self.read_parsed();
        if parsed
            .global
            .get(LOOPBACK_DISCLOSURE)
            .and_then(Value::as_bool)
            .unwrap_or(false)
            == enabled
        {
            return Ok(());
        }
        self.apply_with(
            &SettingsApply {
                expected_revision: parsed.revision,
                section: String::new(),
                changes: vec![SettingChange {
                    key: LOOPBACK_DISCLOSURE.into(),
                    value: Some(Value::Bool(enabled)),
                }],
                restore_all: false,
                remove_section: false,
            },
            WriteAuthority::Disclosure,
        )?;
        Ok(())
    }

    fn apply_with(
        &self,
        request: &SettingsApply,
        authority: WriteAuthority,
    ) -> Result<SettingsDocument, (String, String)> {
        let refuse = |code: &str, detail: String| Err((code.to_owned(), detail));
        if let Some(change) = request.changes.iter().find(|change| {
            (authority == WriteAuthority::Legacy && is_workbench_key(&change.key))
                || (authority == WriteAuthority::Owner
                    && (change.key == LOOPBACK_DISCLOSURE
                        || change.key.starts_with("workbench.permissions.")))
        }) {
            return refuse("settings_owner_required", change.key.clone());
        }
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        // Read fresh, not from the cache, so the revision check sees the file as it is.
        let parsed = self.read_parsed();
        if request.expected_revision != parsed.revision {
            return refuse(
                "settings_revision_changed",
                format!("the file changed (now {}); read it again", parsed.revision),
            );
        }
        if parsed.exists && parsed.problems.iter().any(|p| p.code.starts_with("file_")) {
            return refuse(
                "settings_file_unreadable",
                "the file cannot be read as settings; fix or remove it by hand first".into(),
            );
        }
        if request.changes.len() > MAX_CHANGES {
            return refuse(
                "settings_too_many_changes",
                format!("at most {MAX_CHANGES}"),
            );
        }
        let section = request.section.as_str();
        if !section.is_empty() && section_kind(section).is_none() {
            return refuse(
                "settings_section_invalid",
                "a section is [profile:NAME] (letters, digits, . _ -) or [repository:PATH]".into(),
            );
        }
        let mut global = parsed.global.clone();
        if authority == WriteAuthority::Permission {
            const KEY: &str = "workbench.permissions.generation";
            let prior = global.get(KEY).and_then(Value::as_u64).unwrap_or(0);
            if prior >= 9_007_199_254_740_991 || parsed.problems.iter().any(|p| p.key == KEY) {
                return refuse("settings_permission_generation_unavailable", KEY.into());
            }
            global.insert(KEY.into(), (prior + 1).into());
        }
        let mut sections = parsed.sections.clone();
        if request.remove_section {
            if section.is_empty() {
                return refuse(
                    "settings_section_invalid",
                    "the global part cannot be removed".into(),
                );
            }
            sections.remove(section);
        } else {
            if !section.is_empty()
                && !sections.contains_key(section)
                && sections.len() >= MAX_SECTIONS
            {
                return refuse(
                    "settings_too_many_sections",
                    format!("at most {MAX_SECTIONS}"),
                );
            }
            let values = if section.is_empty() {
                &mut global
            } else {
                sections.entry(section.to_owned()).or_default()
            };
            if request.restore_all {
                values.retain(|key, _| {
                    key == LOOPBACK_DISCLOSURE
                        || key.starts_with("workbench.permissions.")
                        || (authority == WriteAuthority::Legacy && is_workbench_key(key))
                });
            }
            for change in &request.changes {
                let Some(spec) = spec_of(&change.key) else {
                    return refuse("settings_unknown_key", change.key.clone());
                };
                if !section.is_empty() && spec.global_only {
                    return refuse("settings_global_only", change.key.clone());
                }
                match &change.value {
                    None => {
                        values.remove(&change.key);
                    }
                    Some(value) => {
                        let mut probe = AssistSettings::default();
                        if let Err(detail) = probe.set(&change.key, value) {
                            return refuse(
                                "settings_invalid_value",
                                format!("{}: {detail}", change.key),
                            );
                        }
                        if *value == spec.default {
                            values.remove(&change.key);
                        } else {
                            values.insert(change.key.clone(), value.clone());
                        }
                    }
                }
            }
        }
        if authority == WriteAuthority::Owner
            && section.is_empty()
            && (request.restore_all
                || request
                    .changes
                    .iter()
                    .any(|change| matches!(change.key.as_str(), CHILD_LIMIT | CHILD_CAUTION)))
        {
            let limit = global.get(CHILD_LIMIT).and_then(Value::as_u64).unwrap_or(4);
            let accepted_for = global
                .get(CHILD_CAUTION)
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let previous_limit = parsed
                .global
                .get(CHILD_LIMIT)
                .and_then(Value::as_u64)
                .unwrap_or(4);
            let explicit_pair = [CHILD_LIMIT, CHILD_CAUTION].iter().all(|key| {
                request
                    .changes
                    .iter()
                    .any(|change| change.key == *key && change.value.is_some())
            });
            if !child_caution_matches(limit, accepted_for)
                || (limit > 4 && limit != previous_limit && !explicit_pair)
            {
                return refuse(
                    "workbench_child_limit_caution_required",
                    CHILD_CAUTION.into(),
                );
            }
        }
        let text = render(&global, &sections);
        if text.len() > MAX_FILE_BYTES {
            return refuse("settings_too_large", format!("over {MAX_FILE_BYTES} bytes"));
        }
        self.io
            .write(&self.path, text.as_bytes())
            .map_err(|error| ("settings_write_failed".to_owned(), error.to_string()))?;
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Ok(self.document(section))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WriteAuthority {
    Legacy,
    Owner,
    Permission,
    Disclosure,
}

/// Global keys in catalog order, then sections by name; two-space indent.
fn render(global: &Map<String, Value>, sections: &BTreeMap<String, Map<String, Value>>) -> String {
    let order: Vec<&'static str> = specs().iter().map(|spec| spec.key).collect();
    let sorted = |values: &Map<String, Value>| {
        let mut out = Map::new();
        for key in &order {
            if let Some(value) = values.get(*key) {
                out.insert((*key).to_owned(), value.clone());
            }
        }
        for (key, value) in values {
            if !out.contains_key(key) {
                out.insert(key.clone(), value.clone());
            }
        }
        out
    };
    let mut top = sorted(global);
    for (name, values) in sections {
        if !values.is_empty() {
            top.insert(name.clone(), Value::Object(sorted(values)));
        }
    }
    serde_json::to_string_pretty(&Value::Object(top)).unwrap_or_else(|_| "{}".into()) + "\n"
}

fn installed() -> &'static RwLock<Option<Arc<Store>>> {
    static STORE: OnceLock<RwLock<Option<Arc<Store>>>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(None))
}

/// Make `store` the process's settings (the service, at start).
pub fn install(store: Arc<Store>) {
    *installed().write().unwrap_or_else(|e| e.into_inner()) = Some(store);
}

/// The process's settings store, when one is installed.
pub fn store() -> Option<Arc<Store>> {
    installed()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// The settings in force for a profile and an index root; compiled defaults
/// when no store is installed (tests, offline tools).
pub fn resolve(profile: Option<&str>, repository: Option<&str>) -> Resolved {
    match store() {
        Some(store) => store.resolve(profile, repository),
        None => {
            let settings = AssistSettings::default();
            Resolved {
                digest: settings.digest(),
                settings: Arc::new(settings),
                profile: String::new(),
            }
        }
    }
}

/// The global settings in force.
pub fn current() -> Arc<AssistSettings> {
    resolve(None, None).settings
}

#[cfg(test)]
mod tests {
    use super::*;

    // Independently hashed compact A14 JSON, including the four saved-query and read-plan defaults.
    const DEFAULT_SETTINGS_DIGEST: &str = "94572941f3149cf3";

    #[test]
    fn workbench_child_policy_rechecks_private_read_with_unchanged_stamp() {
        use std::sync::atomic::{AtomicBool, Ordering};
        struct ChangingAccess(Arc<AtomicBool>);
        impl SettingsIo for ChangingAccess {
            fn stamp(&self, _: &Path) -> Stamp {
                Some((SystemTime::UNIX_EPOCH, 0))
            }
            fn read(&self, _: &Path) -> std::io::Result<Option<Vec<u8>>> {
                if self.0.load(Ordering::Acquire) {
                    Ok(None)
                } else {
                    Err(std::io::ErrorKind::PermissionDenied.into())
                }
            }
            fn write(&self, _: &Path, _: &[u8]) -> std::io::Result<()> {
                unreachable!("admission does not write settings")
            }
        }
        let allowed = Arc::new(AtomicBool::new(true));
        let store = Store::with_io(
            PathBuf::from("fixture"),
            Box::new(ChangingAccess(allowed.clone())),
        );
        assert_eq!(
            store
                .document("")
                .workbench_child_policy()
                .unwrap()
                .child_limit,
            4
        );
        allowed.store(false, Ordering::Release);
        assert_eq!(
            store.fresh_workbench_child_policy(),
            Err("workbench_settings_unavailable")
        );
    }

    #[test]
    fn workbench_settings_impact_pattern_refusal_preserves_revision_and_retrieval_digest() {
        let (store, dir) = temp_store("workbench-review", None);
        let before = store.document("");
        let mut change = SettingsApply {
            expected_revision: before.revision.clone(),
            section: String::new(),
            changes: vec![SettingChange {
                key: "workbench.review.testPathPattern".into(),
                value: Some(Value::from("[")),
            }],
            restore_all: false,
            remove_section: false,
        };
        assert_eq!(
            store.apply_owner(&change).unwrap_err().0,
            "settings_invalid_value"
        );
        assert_eq!(store.document("").revision, before.revision);
        change.changes[0].value = Some(Value::from(r"_spec\.ts$"));
        assert_eq!(
            store.apply(&change).unwrap_err().0,
            "settings_owner_required"
        );
        let accepted = store.apply_owner(&change).unwrap();
        assert_ne!(accepted.revision, before.revision);
        assert_eq!(accepted.digest, before.digest);
        let stored = accepted
            .entries
            .iter()
            .find(|entry| entry.key == change.changes[0].key)
            .unwrap();
        assert_eq!(stored.value, serde_json::json!(r"_spec\.ts$"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn workbench_permissions_require_owner_revision_and_preserve_agent_choices() {
        use workbench_permissions::{
            AgentCli, PermissionChange, PermissionLevel, PermissionSource,
        };
        let (store, dir) = temp_store("permission-preferences", None);
        let agent = AgentCli::Copilot;
        let first = store.document("");
        let policy = first.agent_permission_policy(agent).unwrap();
        assert_eq!(policy.requested(None).source, PermissionSource::Factory);
        assert_eq!(policy.requested(None).level, PermissionLevel::FullAccess);
        assert!(!policy.full_access_acknowledged);
        let save = PermissionChange::Save {
            level: PermissionLevel::AskBeforeEditing,
        }
        .settings_request(agent, first.revision.clone());
        assert_eq!(store.apply(&save).unwrap_err().0, "settings_owner_required");
        assert_eq!(
            store.apply_owner(&save).unwrap_err().0,
            "settings_owner_required"
        );
        let saved = store
            .apply_permission(&workbench_permissions::PermissionUpdate {
                action_token: None,
                agent,
                expected_revision: first.revision.clone(),
                change: PermissionChange::Save {
                    level: PermissionLevel::AskBeforeEditing,
                },
            })
            .unwrap();
        let policy = saved.agent_permission_policy(agent).unwrap();
        assert_eq!(policy.requested(None).source, PermissionSource::Saved);
        assert_eq!(
            policy.requested(None).level,
            PermissionLevel::AskBeforeEditing
        );
        assert_eq!(
            policy.requested(Some(PermissionLevel::Automatic)).source,
            PermissionSource::Draft
        );
        assert_eq!(
            saved
                .agent_permission_policy(AgentCli::Claude)
                .unwrap()
                .saved_level,
            None
        );
        let ack =
            PermissionChange::AcknowledgeFullAccess.settings_request(agent, saved.revision.clone());
        assert_eq!(store.apply(&ack).unwrap_err().0, "settings_owner_required");
        assert_eq!(
            store.apply_owner(&ack).unwrap_err().0,
            "settings_owner_required"
        );
        let update = workbench_permissions::PermissionUpdate {
            action_token: None,
            agent,
            expected_revision: saved.revision,
            change: PermissionChange::AcknowledgeFullAccess,
        };
        let acknowledged = store.apply_permission(&update).unwrap();
        assert_eq!(acknowledged.digest, first.digest);
        assert_ne!(acknowledged.revision, first.revision);
        assert!(
            acknowledged
                .agent_permission_policy(agent)
                .unwrap()
                .full_access_acknowledged
        );
        assert_eq!(
            store.apply_permission(&update).unwrap_err().0,
            "settings_revision_changed"
        );
        let revoked = store
            .apply_permission(&workbench_permissions::PermissionUpdate {
                action_token: None,
                agent,
                change: PermissionChange::RevokeFullAccess,
                expected_revision: acknowledged.revision,
            })
            .unwrap();
        assert!(
            !revoked
                .agent_permission_policy(agent)
                .unwrap()
                .full_access_acknowledged
        );
        let restored = store
            .apply_owner(&SettingsApply {
                section: String::new(),
                changes: vec![],
                restore_all: true,
                remove_section: false,
                expected_revision: revoked.revision,
            })
            .unwrap();
        assert_eq!(
            restored.agent_permission_policy(agent).unwrap().saved_level,
            Some(PermissionLevel::AskBeforeEditing)
        );
        let cleared = store
            .apply_permission(&workbench_permissions::PermissionUpdate {
                action_token: None,
                agent,
                expected_revision: restored.revision,
                change: PermissionChange::Clear,
            })
            .unwrap();
        assert_eq!(
            cleared.agent_permission_policy(agent).unwrap().saved_level,
            None
        );
        assert_eq!(cleared.digest, first.digest);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn workbench_permission_fallback_cannot_increase_access() {
        use workbench_permissions::PermissionLevel::{AskBeforeEditing, Automatic, FullAccess};
        assert_eq!(
            FullAccess.nearest_supported(&[AskBeforeEditing, Automatic]),
            Some(Automatic)
        );
        assert_eq!(
            Automatic.nearest_supported(&[AskBeforeEditing]),
            Some(AskBeforeEditing)
        );
        assert_eq!(
            AskBeforeEditing.nearest_supported(&[FullAccess, Automatic]),
            None
        );
        assert_eq!(FullAccess.nearest_supported(&[]), None);
    }

    #[test]
    fn workbench_settings_require_owner_and_validate_caution_atomically() {
        let (store, dir) = temp_store("workbench-owner", None);
        let first = store.document("");
        assert_eq!(first.digest, DEFAULT_SETTINGS_DIGEST);
        let policy = first.workbench_child_policy().unwrap();
        assert_eq!(policy.initial_child_count, 0);
        assert_eq!(policy.child_limit, 4);
        assert_eq!(policy.caution_accepted_for, 0);
        let change = |key: &str, value| SettingChange {
            key: key.into(),
            value: Some(value),
        };
        let mut request = SettingsApply {
            expected_revision: first.revision,
            section: String::new(),
            changes: vec![change(CHILD_LIMIT, Value::from(8))],
            restore_all: false,
            remove_section: false,
        };
        assert_eq!(
            store.apply(&request).unwrap_err().0,
            "settings_owner_required"
        );
        assert_eq!(
            store.apply_owner(&request).unwrap_err().0,
            "workbench_child_limit_caution_required"
        );
        assert_eq!(store.document("").revision, "absent");
        request.changes.push(change(CHILD_CAUTION, Value::from(3)));
        assert_eq!(
            store.apply_owner(&request).unwrap_err().0,
            "settings_invalid_value"
        );
        request.changes[1] = change(CHILD_CAUTION, Value::from(8));
        let raised = store.apply_owner(&request).unwrap();
        assert_eq!(raised.digest, "1fa3b639b005fa54");
        let policy = raised.workbench_child_policy().unwrap();
        assert_eq!(policy.settings_revision, raised.revision);
        assert_eq!(policy.child_limit, 8);
        assert_eq!(policy.caution_accepted_for, 8);
        let mut unchecked = raised.clone();
        unchecked
            .entries
            .iter_mut()
            .find(|entry| entry.key == CHILD_CAUTION)
            .unwrap()
            .value = Value::from(0);
        assert_eq!(
            unchecked.workbench_child_policy(),
            Err("workbench_child_limit_caution_required")
        );
        assert_eq!(
            store.apply_owner(&request).unwrap_err().0,
            "settings_revision_changed"
        );
        request.expected_revision = raised.revision;
        request.changes.clear();
        request.restore_all = true;
        assert_eq!(store.apply(&request).unwrap().digest, raised.digest);
        request.expected_revision = store.document("").revision;
        request.section = "[profile:fixture]".into();
        request.changes.push(change(CHILD_LIMIT, Value::from(3)));
        assert_eq!(
            store.apply_owner(&request).unwrap_err().0,
            "settings_global_only"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn workbench_scoring_settings_enter_the_resolved_digest() {
        use crate::workbench_scoring::{CONTEXT_KEY, SEARCH_KEY};

        let (store, dir) = temp_store("workbench-scoring-digest", None);
        let initial = store.document("");
        assert_eq!(initial.digest, DEFAULT_SETTINGS_DIGEST);
        assert_eq!(initial.revision, "absent");
        let mut request = SettingsApply {
            expected_revision: initial.revision,
            section: String::new(),
            changes: Vec::new(),
            restore_all: false,
            remove_section: false,
        };
        // Independent compact UTF-8 JSON vectors in A14 declaration order.
        for (search, context, digest) in [
            (false, false, DEFAULT_SETTINGS_DIGEST),
            (true, false, "2216906e38b8b89b"),
            (false, true, "551b2e818e76dc5c"),
            (true, true, "d0d8bac37cdc20a0"),
        ] {
            request.changes = [(SEARCH_KEY, search), (CONTEXT_KEY, context)]
                .into_iter()
                .map(|(key, value)| SettingChange {
                    key: key.into(),
                    value: Some(Value::Bool(value)),
                })
                .collect();
            assert_eq!(
                store.apply(&request).unwrap_err().0,
                "settings_owner_required"
            );
            let applied = store.apply_owner(&request).unwrap();
            assert_eq!(applied.digest, digest);
            assert_ne!(applied.revision, request.expected_revision);
            request.expected_revision = applied.revision;
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn workbench_settings_disclosure_uses_only_the_dedicated_write() {
        let (store, dir) = temp_store("workbench-disclosure", None);
        assert!(!store.loopback_full_text());
        let mut request = SettingsApply {
            expected_revision: "absent".into(),
            section: String::new(),
            changes: vec![SettingChange {
                key: LOOPBACK_DISCLOSURE.into(),
                value: Some(Value::Bool(true)),
            }],
            restore_all: false,
            remove_section: false,
        };
        assert_eq!(
            store.apply_owner(&request).unwrap_err().0,
            "settings_owner_required"
        );
        store.set_loopback_full_text(true).unwrap();
        assert!(store.loopback_full_text());
        let doc = store.document("");
        assert_eq!(doc.digest, "bde7a13dc4fc4a6d");
        assert!(
            doc.entries
                .iter()
                .all(|entry| entry.key != LOOPBACK_DISCLOSURE)
        );
        request.expected_revision = doc.revision;
        request.changes.clear();
        request.restore_all = true;
        store.apply(&request).unwrap();
        assert!(store.loopback_full_text());
        store.set_loopback_full_text(false).unwrap();
        assert!(!store.loopback_full_text());
        assert_eq!(store.document("").digest, DEFAULT_SETTINGS_DIGEST);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn option_evidence_defaults_off_and_enters_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_option_evidence);
        // Hash the ordered compact JSON outside the crate. Omitting just
        // "fact_option_evidence" reproduces the parent default 31c39256052bbdf5.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        assert!(
            settings
                .set("hooks.facts.optionEvidence", &Value::Bool(true))
                .unwrap()
        );
        assert!(settings.fact_option_evidence);
        assert_eq!(settings.digest(), "79e7f2a7608fbe9f");
    }

    #[test]
    fn research_sources_is_default_off_and_enters_the_digest() {
        let (store, dir) = temp_store(
            "research-sources",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.researchSources": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_research_sources);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_research_sources);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the 167 ordered defaults serialized as compact JSON, with `"fact_research_sources":false` immediately after
        // `"fact_incident_timeline":false`, hash with SHA-256 outside the crate to
        // e1b3e52e8b6e4529 (without the field the same reconstruction reproduces
        // f26109a75076017b); true gives b8dbf32b50fc0976.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "aa7d8f9bea9c56f7");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn incident_timeline_is_default_off_and_enters_the_digest() {
        let (store, dir) = temp_store(
            "incident-timeline",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.incidentTimeline": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_incident_timeline);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_incident_timeline);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the 166 ordered defaults serialized as compact JSON, with `"fact_incident_timeline":false` immediately after
        // `"fact_acceptance_criteria":false`, hash with SHA-256 outside the crate to
        // e1b3e52e8b6e4529 (without the field the same reconstruction reproduces
        // 48f723a42f6b7886); true gives e5ed994307ffbe00.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "5ec7456faa51a2d3");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_matrix_is_default_off_and_enters_the_digest() {
        let (store, dir) = temp_store(
            "test-matrix",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.testMatrix": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_test_matrix);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_test_matrix);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the default serialization with
        // `"fact_test_matrix":false` immediately after `"fact_prose_invariants":false`
        // hashes with SHA-256 outside the crate to e1b3e52e8b6e4529 (without the field it
        // reproduces e9c6ebfbb80e68f0); true gives 61fd97927096d7b1.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "49d3f367dfee9777");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn repro_steps_default_off_and_enter_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_repro_steps);
        // Independently reconstructed and hashed the ordered JSON with SHA-256.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_repro_steps = true;
        assert_eq!(settings.digest(), "c9b74bb347c68312");
    }

    #[test]
    fn dependency_targets_default_off_and_enter_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_dependency_targets);
        // Insert "fact_dependency_targets":false after "fact_api_declarations"
        // in ordered compact JSON and hash with SHA-256 outside the crate.
        // Omitting only the new field reproduces 91307ff3c1f6976f.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        assert!(
            settings
                .set("hooks.facts.dependencyTargets", &Value::Bool(true))
                .unwrap()
        );
        assert!(settings.fact_dependency_targets);
        assert_eq!(settings.digest(), "83b0b9aa6ea611cc");
    }

    #[test]
    fn measure_denominators_are_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "measure-denominators",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.measureDenominators": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_measure_denominators);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_measure_denominators);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the 150 ordered defaults reconstructed from the settings
        // macro source as compact JSON, with `"fact_measure_denominators":false` immediately
        // after `"fact_persisted_formats":false`, hash with SHA-256 outside the crate to
        // e1b3e52e8b6e4529 (without the field the same reconstruction reproduces
        // 85f4ee3c2ec9b089); true gives fea0b84c66b54a08.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "680fb7ef52ad2575");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn doc_links_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "doc-links",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.docLinks": true } }"#),
        );
        let base = store.resolve(None, None).settings;
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(!base.fact_doc_links);
        assert!(enabled.fact_doc_links);
        // Compact settings JSON in declaration order, hashed independently with SHA-256.
        assert_eq!(base.digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "0e5ce219b6ed0484");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn demo_checkpoints_are_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "demo-checkpoints",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.demoCheckpoints": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_demo_checkpoints);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_demo_checkpoints);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the default serialization with
        // `"fact_demo_checkpoints":false` immediately after `"fact_prose_invariants":false`
        // hashes with SHA-256 outside the crate to e1b3e52e8b6e4529 (without the field it
        // reproduces 317108038187ea55); true gives 0f04475c008fdd8e.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "6c5d090b36463d0e");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rendered_accessibility_defaults_off_and_enters_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_rendered_accessibility);
        // The ordered default serialization at dd9c8d1e hashes to 64d0a6c82168e8de. Insert
        // "fact_rendered_accessibility":false after "fact_caption_measures" and take the first 16
        // hex digits of Python hashlib.sha256 over the compact JSON; true gives 5ee8135dfacf8a8b.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_rendered_accessibility = true;
        assert_eq!(settings.digest(), "2c593e899005e159");
    }

    #[test]
    fn caption_measures_default_off_and_enter_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_caption_measures);
        // The ordered default serialization at d19cbdd9 hashes to 877d653b106e1713. Insert
        // "fact_caption_measures":false after "fact_api_declarations" and take the first 16 hex
        // digits of Python hashlib.sha256 over the compact JSON; true gives 099c8356088f97c7.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_caption_measures = true;
        assert_eq!(settings.digest(), "c4d2404a82227ce7");
    }

    #[test]
    fn release_parameters_default_off_and_enter_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_release_parameters);
        // Independently reconstructed the ordered settings JSON and hashed it with SHA-256.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_release_parameters = true;
        assert_eq!(settings.digest(), "80ec9b4c46ca6672");
    }

    #[test]
    fn speaker_attribution_is_default_off_and_enters_the_digest() {
        let (store, dir) = temp_store(
            "speaker-attribution",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.speakerAttribution": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_speaker_attribution);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_speaker_attribution);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the default serialization with
        // `"fact_speaker_attribution":false` immediately after `"fact_prose_invariants":false`
        // hashes with SHA-256 outside the crate to e1b3e52e8b6e4529 (without the field it
        // reproduces 3c020c67fc7f3c8b); true gives c0755f28862c31da.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "1daf2ecd36f50b57");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn contributor_pins_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "contributor-pins",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.contributorPins": true } }"#),
        );
        let baseline = store.resolve(None, None).settings;
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(!baseline.fact_contributor_pins);
        assert!(enabled.fact_contributor_pins);
        // Inserted the default false field in the ordered settings JSON and hashed it
        // outside the crate using SHA-256, then repeated with that field enabled.
        assert_eq!(baseline.digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "72de6eca548628d4");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn support_sources_default_off_and_enter_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_support_sources);
        // The ordered default serialization at 738e2ad9 hashes to 893144c9cb6838a2. Insert
        // "fact_support_sources":false after "fact_api_declarations" and take the first 16 hex
        // digits of Python hashlib.sha256 over the compact JSON; true gives 6c535a86ad4f1d68.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_support_sources = true;
        assert_eq!(settings.digest(), "b317f78c5f476ca5");
    }

    #[test]
    fn acceptance_criteria_default_off_and_enter_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_acceptance_criteria);
        // The default compact JSON hashed outside the crate with Python hashlib.sha256, with
        // `"fact_acceptance_criteria":false` last among the facts, then the same text with only
        // that value changed to true.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_acceptance_criteria = true;
        assert_eq!(settings.digest(), "0c35d587a227fb43");
    }

    #[test]
    fn data_sinks_are_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "data-sinks",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.dataSinks": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_data_sinks);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_data_sinks);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the 150 ordered defaults reconstructed from the settings
        // macro source as compact JSON, with `"fact_data_sinks":false` immediately after
        // `"fact_persisted_formats":false`, hash with SHA-256 outside the crate to
        // e1b3e52e8b6e4529 (without the field the same reconstruction reproduces
        // 568c31725934b541); true gives cf7c69045c9c5bb7.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "259aba365cdbe21b");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn report_reconciliation_is_default_off_and_enters_the_digest() {
        let (store, dir) = temp_store(
            "report-reconciliation",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.reportReconciliation": true } }"#),
        );
        assert!(
            !store
                .resolve(None, None)
                .settings
                .fact_report_reconciliation
        );
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_report_reconciliation);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the default serialization with
        // `"fact_report_reconciliation":false` immediately after `"fact_prose_invariants":false`
        // hashes with SHA-256 outside the crate to e1b3e52e8b6e4529 (without the field it
        // reproduces 5f8a1b3454b09ab8); true gives 936001345bde6dd2.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "effdc48918319a8b");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn temp_store(name: &str, text: Option<&str>) -> (Store, PathBuf) {
        let dir = std::env::temp_dir().join(format!("airk-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(SETTINGS_FILE);
        if let Some(text) = text {
            std::fs::write(&path, text).unwrap();
        }
        (Store::new(path), dir)
    }

    #[test]
    fn defaults_are_the_built_values_and_every_default_meets_its_limit() {
        let settings = AssistSettings::default();
        assert_eq!(settings.find_default_limit, 8);
        assert_eq!(settings.related_time_limit_ms, 15_000);
        assert_eq!(settings.session_supplied_seconds, 86_400);
        assert_eq!(settings.map_budget(10), 1_000);
        assert_eq!(settings.map_budget(8_250), 4_000);
        for spec in specs() {
            let mut probe = AssistSettings::default();
            assert_eq!(probe.set(spec.key, &spec.default), Ok(true), "{}", spec.key);
        }
        let keys: Vec<_> = specs().iter().map(|s| s.key).collect();
        let mut unique = keys.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), keys.len());
    }

    #[test]
    fn read_covering_default_is_compatible_with_older_settings_and_profile_overrides() {
        let (store, dir) = temp_store(
            "read-covering",
            Some(
                r#"{
                "hooks.covering.includeCommand": false,
                "[profile:edit-only]": { "hooks.covering.onRead": false },
                "[profile:no-cover]": { "hooks.facts.coveringTests": false }
            }"#,
            ),
        );
        let baseline = store.resolve(None, None).settings;
        assert!(baseline.fact_covering && baseline.covering_on_read);
        assert!(!baseline.covering_include_command);
        let edit = store.resolve(Some("edit-only"), None).settings;
        assert!(edit.fact_covering);
        assert!(!edit.covering_on_read);
        let none = store.resolve(Some("no-cover"), None).settings;
        assert!(!none.fact_covering);
        assert!(none.covering_on_read);
        assert!(store.document("").problems.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn generated_owner_hints_default_off_switch_on_per_profile_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "generated-owner",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.generatedOwner": true } }"#),
        );
        let baseline = store.resolve(None, None).settings;
        assert!(!baseline.fact_generated_owner);
        let bearing = store.resolve(Some("bearing"), None).settings;
        assert!(bearing.fact_generated_owner);
        assert!(store.document("").problems.is_empty());
        // This profile changes only the generated-owner flag from the default vector.
        assert_eq!(bearing.digest(), "85a79fa79264b2df");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn change_handoff_defaults_off_and_enters_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_change_handoff);
        // Independently encoded the ordered default settings as compact JSON
        // and hashed them with Python hashlib.sha256.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_change_handoff = true;
        assert_eq!(settings.digest(), "2e9f7777d452d7d7");
    }

    #[test]
    fn release_notes_defaults_off_and_enters_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_release_notes);
        // Ordered compact JSON with the new field directly after change handoff,
        // hashed independently with Python hashlib.sha256 and cut to 16 hex digits.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_release_notes = true;
        assert_eq!(settings.digest(), "4a15c9c541dde882");
        settings.fact_change_handoff = true;
        assert_eq!(settings.digest(), "9d5471f954cca74e");
    }

    #[test]
    fn upgrade_path_defaults_off_and_enters_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_upgrade_path);
        // Independently hash compact JSON in settings declaration order.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_upgrade_path = true;
        assert_eq!(settings.digest(), "c8c87f8c93943777");
    }

    #[test]
    fn release_readiness_defaults_off_and_enters_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_release_readiness);
        // Independently hashed compact JSON of the ordered base catalog with
        // the new field immediately after release notes.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_release_readiness = true;
        assert_eq!(settings.digest(), "d9b3ce91185486fd");
    }

    #[test]
    fn configuration_override_hints_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "configuration-overrides",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.configurationOverrides": true } }"#),
        );
        assert!(
            !store
                .resolve(None, None)
                .settings
                .fact_configuration_overrides
        );
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_configuration_overrides);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the default serialization with, in declaration order,
        // `\"fact_configuration_overrides\":false,`, `\"fact_claim_sources\":false,` and
        // `\"fact_command_receipts\":false,` and `\"fact_profile_conditionals\":false,` after
        // `\"fact_generated_owner\":false,`, hashed with
        // SHA-256 outside the crate and cut to 16 hex digits. Using true in the C3 field gives
        // a20f5f8dee302ce2.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "8b22f0657794aabb");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn claim_source_checks_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "claim-sources",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.claimSources": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_claim_sources);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_claim_sources);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the default serialization with
        // `"fact_claim_sources":false,` immediately after
        // `"fact_configuration_overrides":false,`, hashed with Python hashlib.sha256 and cut
        // to 16 hex digits (without the new field it reproduces c261bcd38887257f).
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "953159917fbf2070");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn command_receipts_are_global_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "command-receipts",
            Some(r#"{ "hooks.facts.commandReceipts": true }"#),
        );
        let baseline = AssistSettings::default();
        let enabled = store.resolve(None, None).settings;
        assert!(!baseline.fact_command_receipts);
        assert!(enabled.fact_command_receipts);
        assert!(spec_of("hooks.facts.commandReceipts").unwrap().global_only);
        // In declaration order, the boolean follows fact_claim_sources.
        // Independently hashed as compact JSON using SHA-256, first 16 hex digits.
        assert_eq!(baseline.digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "224772cbd6c09dab");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn failure_link_has_three_modes_and_preserves_the_off_digest() {
        let mut settings = AssistSettings::default();
        assert_eq!(settings.failure_link, "off");
        assert!(spec_of("hooks.facts.failureLink").unwrap().global_only);
        let off = settings.digest();
        assert_eq!(off, DEFAULT_SETTINGS_DIGEST);
        settings
            .set("hooks.facts.failureLink", &serde_json::json!("shadow"))
            .unwrap();
        let shadow = settings.digest();
        assert_ne!(shadow, off);
        settings
            .set("hooks.facts.failureLink", &serde_json::json!("on"))
            .unwrap();
        assert_ne!(settings.digest(), shadow);
        assert!(
            settings
                .set("hooks.facts.failureLink", &serde_json::json!("enabled"))
                .is_err()
        );
    }

    #[test]
    fn profile_conditional_hints_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "profile-conditionals",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.profileConditionals": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_profile_conditionals);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_profile_conditionals);
        assert!(store.document("").problems.is_empty());
        // Independently serialized the 3677cef6 defaults (c261bcd38887257f),
        // inserted `"fact_profile_conditionals":false,` after
        // `"fact_configuration_overrides":false,` and hashed the compact JSON
        // with Python hashlib.sha256, taking its first 16 hex digits.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "36f66ecf4e805af3");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn term_definitions_are_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "term-definitions",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.termDefinitions": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_term_definitions);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_term_definitions);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the merged default serialization with
        // `"fact_term_definitions":false` immediately after `"fact_command_receipts":false`
        // hashes with SHA-256 outside the crate to e1b3e52e8b6e4529 once N6 and N12 add their switches after it; true gives 3871ed210cd45a7b.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "7004f12eb5f85abf");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn proposal_decisions_are_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "proposal-decisions",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.proposalDecisions": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_proposal_decisions);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_proposal_decisions);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the default serialization with
        // `"fact_proposal_decisions":false` immediately after `"fact_term_definitions":false`
        // hashes with SHA-256 outside the crate to e1b3e52e8b6e4529. Enabling only this switch gives ccd86fb5dd2ac89b.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "88453c7ab2505de9");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn contention_sibling_hints_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "contention-siblings",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.contentionSiblings": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_contention_siblings);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_contention_siblings);
        assert!(store.document("").problems.is_empty());
        // Reconstructed the 138 ordered defaults from 8709e96b as compact JSON (48f7bb3fbfb0b2cd).
        // Inserted "fact_contention_siblings":false after "fact_release_notes"
        // and took the first 16 hex digits of Python hashlib.sha256 over those bytes.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "71f27ad49a79d5b3");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn diagnostic_branches_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "diagnostic-branches",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.diagnosticBranches": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_diagnostic_branches);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_diagnostic_branches);
        assert!(!enabled.fact_generated_owner);
        assert!(!enabled.fact_configuration_overrides);
        assert!(store.document("").problems.is_empty());
        // `"fact_diagnostic_branches":false,` immediately after
        // `"fact_configuration_overrides":false,`, hashed outside the crate.
        // Removing that field reproduces 8ec7a74ff85c53fc.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "0db86ebded36b886");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn requirement_obligations_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "requirement-obligations",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.requirementObligations": true } }"#),
        );
        assert!(
            !store
                .resolve(None, None)
                .settings
                .fact_requirement_obligations
        );
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_requirement_obligations);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the default serialization with
        // `"fact_requirement_obligations":false` immediately after
        // `"fact_contention_siblings":false` hashes with SHA-256 outside the crate to
        // e1b3e52e8b6e4529 in the merged catalog. Enabling only this switch gives
        // 1e9e82742537900b.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "a5f53f3efc9a1179");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn prose_invariants_are_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "prose-invariants",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.proseInvariants": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_prose_invariants);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_prose_invariants);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the default serialization with
        // `"fact_prose_invariants":false` immediately after `"fact_proposal_decisions":false`
        // hashes with SHA-256 outside the crate to e1b3e52e8b6e4529. Enabling only this switch gives 45570d4b8e29b68a.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "a4ec5adc0881751b");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unit_boundary_facts_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "unit-boundaries",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.unitBoundaries": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_unit_boundaries);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_unit_boundaries);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the merged default serialization with
        // `"fact_unit_boundaries":false,` immediately after `"fact_contention_siblings":false,`,
        // hashed with Python hashlib.sha256 outside the crate and cut to 16 hex digits.
        // The original A25 removal check gave 7feacdfebefe3dc7. Every other pin in this module
        // was re-pinned from the same serialization with its own switches set to true.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "90b9fd2969cdfddb");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn api_declaration_hints_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "api-declarations",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.apiDeclarations": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_api_declarations);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_api_declarations);
        assert!(store.document("").problems.is_empty());
        // The 142 ordered defaults at 1e43e0be hash to 58e266d3e74f3f1e.
        // Insert "fact_api_declarations":false after "fact_unit_boundaries",
        // then take the first 16 hex digits of Python hashlib.sha256 over compact JSON.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "eba408c449afe6ac");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn caller_regressions_default_off_and_enter_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_caller_regressions);
        // Compact default JSON in declaration order, hashed independently.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_caller_regressions = true;
        assert_eq!(settings.digest(), "ddf7113a38cf1409");
    }

    #[test]
    fn expectation_sources_are_default_off_and_enter_the_digest() {
        let (store, dir) = temp_store(
            "expectation-sources",
            Some(r#"{ "[profile:bearing]": { "hooks.facts.expectationSources": true } }"#),
        );
        assert!(!store.resolve(None, None).settings.fact_expectation_sources);
        let enabled = store.resolve(Some("bearing"), None).settings;
        assert!(enabled.fact_expectation_sources);
        assert!(store.document("").problems.is_empty());
        // Recorded independently: the default serialization with
        // `"fact_expectation_sources":false` immediately after `"fact_prose_invariants":false`
        // hashes with SHA-256 outside the crate to e1b3e52e8b6e4529 in the merged catalog. Enabling only this switch gives
        // d06d492b449df03f.
        assert_eq!(AssistSettings::default().digest(), DEFAULT_SETTINGS_DIGEST);
        assert_eq!(enabled.digest(), "2e714ec028e6e580");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn prompt_ranking_resolves_repository_and_profile_overrides_without_use_names() {
        let (store, dir) = temp_store(
            "rank-repo",
            Some(
                r#"{
            "[repository:D:/work/on]": {"hooks.prompt.ranking":"literal"},
            "[repository:D:/work/off]": {"hooks.prompt.ranking":"off"},
            "[profile:local]": {"hooks.prompt.ranking":"qwen"}
        }"#,
            ),
        );
        let repo = store.resolve(None, Some("D:/work/on/src")).settings;
        assert_eq!(repo.prompt_ranking, "literal");
        assert!(!repo.prompt_use_names);
        assert_eq!(store.resolve(None, None).settings.prompt_ranking, "off");
        assert_eq!(
            store
                .resolve(Some("local"), Some("D:/work/off"))
                .settings
                .prompt_ranking,
            "qwen"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn comments_trailing_commas_sections_and_bad_values() {
        let (store, dir) = temp_store(
            "parse",
            Some(
                r#"{
  // VS Code style
  "find.defaultLimit": 4, /* inline */
  "map.budget.scale": 9.0,
  "no.such": 1,
  "profile.active": "small",
  "[profile:small]": { "map.budget.scale": 0.5, "sessions.max": 3, },
  "[repository:D:\\Work\\Repo]": { "find.defaultLimit": 6 },
}"#,
            ),
        );
        let global = store.resolve(Some(""), None).settings;
        assert_eq!(global.find_default_limit, 4);
        assert_eq!(global.map_budget_scale, 1.0, "out of range falls back");
        let active = store.resolve(None, None);
        assert_eq!(active.profile, "small");
        assert_eq!(active.settings.map_budget_scale, 0.5);
        assert_eq!(
            active.settings.session_max, 256,
            "global only in a section is ignored"
        );
        let repo = store.resolve(Some(""), Some("D:/Work/Repo/sub")).settings;
        assert_eq!(repo.find_default_limit, if cfg!(windows) { 6 } else { 4 });
        let codes: Vec<_> = store
            .document("")
            .problems
            .into_iter()
            .map(|p| p.code)
            .collect();
        assert!(codes.contains(&"invalid_value".to_owned()), "{codes:?}");
        assert!(codes.contains(&"unknown_key".to_owned()), "{codes:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn apply_restores_one_value_or_all_and_checks_the_revision() {
        let (store, dir) = temp_store("apply", None);
        let first = store.document("");
        assert_eq!(first.revision, "absent");
        let set = SettingsApply {
            expected_revision: first.revision.clone(),
            section: String::new(),
            changes: vec![
                SettingChange {
                    key: "find.defaultLimit".into(),
                    value: Some(Value::from(5)),
                },
                SettingChange {
                    key: "hooks.shadow".into(),
                    value: Some(Value::from(true)),
                },
            ],
            restore_all: false,
            remove_section: false,
        };
        let after = store.apply(&set).unwrap();
        assert!(after.exists);
        assert_eq!(store.resolve(Some(""), None).settings.find_default_limit, 5);
        assert_eq!(
            store.apply(&set).unwrap_err().0,
            "settings_revision_changed"
        );
        let one = store
            .apply(&SettingsApply {
                expected_revision: after.revision.clone(),
                changes: vec![SettingChange {
                    key: "find.defaultLimit".into(),
                    value: None,
                }],
                ..set.clone()
            })
            .unwrap();
        let entry = |doc: &SettingsDocument, key: &str| {
            doc.entries.iter().find(|e| e.key == key).unwrap().clone()
        };
        assert!(!entry(&one, "find.defaultLimit").stored);
        assert!(entry(&one, "hooks.shadow").stored);
        let all = store
            .apply(&SettingsApply {
                expected_revision: one.revision.clone(),
                changes: Vec::new(),
                restore_all: true,
                ..set.clone()
            })
            .unwrap();
        assert!(
            all.entries
                .iter()
                .all(|e| !e.stored && e.value == e.default)
        );
        let bad = store.apply(&SettingsApply {
            expected_revision: all.revision.clone(),
            changes: vec![SettingChange {
                key: "find.defaultLimit".into(),
                value: Some(Value::from(500)),
            }],
            ..set
        });
        assert_eq!(bad.unwrap_err().0, "settings_invalid_value");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_broken_pair_falls_back_to_both_defaults() {
        let (store, dir) = temp_store(
            "pair",
            Some(r#"{"hooks.related.min": 8, "hooks.related.max": 3}"#),
        );
        let settings = store.resolve(Some(""), None).settings;
        assert_eq!((settings.related_min, settings.related_max), (2, 4));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn persisted_formats_defaults_off_and_enters_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_persisted_formats);
        // Compact field-ordered JSON hashed independently with Python hashlib.sha256.
        // Removing fact_persisted_formats reproduces the preceding default serialization.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_persisted_formats = true;
        assert_eq!(settings.digest(), "1fe4c36efdd2e3c8");
    }
    #[test]
    fn reverted_change_defaults_off_and_enters_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_reverted_change);
        // Ordered compact JSON of the settings macro defaults, hashed outside AIRK.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_reverted_change = true;
        assert_eq!(settings.digest(), "4b99e00782eab4c2");
    }

    #[test]
    fn finding_review_defaults_off_and_enters_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_finding_review);
        // Ordered compact JSON of the settings macro defaults, hashed outside AIRK.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_finding_review = true;
        assert_eq!(settings.digest(), "fd715d8f5b16d249");
    }

    #[test]
    fn plan_prerequisites_default_off_and_enter_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_plan_prerequisites);
        // Default compact JSON with `"fact_plan_prerequisites":false` last among the facts,
        // hashed outside the crate with Python hashlib.sha256, then the same text with only
        // that value changed to true.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_plan_prerequisites = true;
        assert_eq!(settings.digest(), "edb268d94758617c");
    }

    #[test]
    fn rollout_compatibility_defaults_off_and_enters_the_digest() {
        let mut settings = AssistSettings::default();
        assert!(!settings.fact_rollout_compatibility);
        // The field follows "fact_research_sources". Hash the ordered compact JSON with
        // SHA-256 and compare the first 16 hex digits with the switch off and on.
        assert_eq!(settings.digest(), DEFAULT_SETTINGS_DIGEST);
        settings.fact_rollout_compatibility = true;
        assert_eq!(settings.digest(), "f07597c47bb3c5f5");
    }
}
