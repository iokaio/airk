// SPDX-License-Identifier: Apache-2.0
//! Agent settings (`airk.agent.settings/1`; `docs/history/campaigns/arbiter/back-to-rust.md`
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
const MAX_SECTIONS: usize = 64;
const MAX_CHANGES: usize = 512;

/// The limit a value must meet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Limit {
    Flag,
    Int(u64, u64),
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
            Limit::Int(min, max) => (min, max),
            _ => return Err("internal limit".into()),
        };
        let number = value
            .as_u64()
            .ok_or_else(|| "expected a whole number".to_owned())?;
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
        /// Every agent setting, resolved for one use.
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
pub mod workbench_permissions;

pub const LOOPBACK_DISCLOSURE: &str = "workbench.readWork.loopbackFullText";

/// Every permission key needs the owner, also one that does not exist.
const PERMISSION_KEYS: &str = "workbench.permissions.";

/// The refusal that the keys of `changes` alone decide on a route without owner
/// authority: a key that does not exist, then one that only the owner changes.
pub fn generic_key_refusal(changes: &[SettingChange]) -> Option<&'static str> {
    key_refusal(changes, is_workbench_key).map(|(code, _)| code)
}

fn key_refusal(
    changes: &[SettingChange],
    owner_only: impl Fn(&str) -> bool,
) -> Option<(&'static str, &str)> {
    let specs = specs();
    let keys = || changes.iter().map(|change| change.key.as_str());
    let unknown = |key: &&str| {
        !key.starts_with(PERMISSION_KEYS) && !specs.iter().any(|spec| spec.key == *key)
    };
    keys()
        .find(unknown)
        .map(|key| ("settings_unknown_key", key))
        .or_else(|| {
            keys()
                .find(|key| owner_only(key))
                .map(|key| ("settings_owner_required", key))
        })
}

fn is_workbench_key(key: &str) -> bool {
    key.starts_with("workbench.")
        || matches!(key, "tools.coveringTests.enabled" | "tools.related.enabled")
}

const LIVE_CHECKS: &[&str] = &["on", "sampled", "off"];

settings! {
    profile_active: String = String::new(), "profile.active", "Settings", Limit::Text(64), true,
        "The profile applied when a session names none. Empty: no profile.";

    map_entry_names: Vec<String> = words(&["main", "Program", "lib", "index", "app", "__main__", "server", "cli", "mod", "Startup"]), "map.entryNames", "Project overview", Limit::Words(64, 64), false, "File stems that mark an entry point in a project overview.";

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
}

/// Pairs that must hold together; a broken pair falls back to both defaults.
const PAIRS: &[(&str, &str)] = &[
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

/// Which settings produced a reply: the profile (empty for none) and their digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsStamp {
    pub profile: String,
    pub digest: String,
}

impl SettingsStamp {
    pub fn of(resolved: &Resolved) -> Self {
        Self {
            profile: resolved.profile.clone(),
            digest: resolved.digest.clone(),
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
        let owner_only = |key: &str| match authority {
            WriteAuthority::Legacy => is_workbench_key(key),
            WriteAuthority::Owner => key == LOOPBACK_DISCLOSURE || key.starts_with(PERMISSION_KEYS),
            WriteAuthority::Permission | WriteAuthority::Disclosure => false,
        };
        if let Some((code, key)) = key_refusal(&request.changes, owner_only) {
            return refuse(code, key.to_owned());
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
                        || key.starts_with(PERMISSION_KEYS)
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

    // Independently hashed compact JSON of the 74 serialized settings, in catalog order.
    const DEFAULT_SETTINGS_DIGEST: &str = "44bb419678755e51";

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
    fn gemini_permission_round_trips_with_v1_9_0_settings() {
        use workbench_permissions::{
            AgentCli, PermissionChange, PermissionLevel, PermissionUpdate,
        };

        // Handwritten from the v1.9.0 settings catalog and JSON writer.
        let fixture = concat!(
            "{\n",
            "  \"workbench.permissions.generation\": 1,\n",
            "  \"workbench.permissions.codex\": \"ask_before_editing\"\n",
            "}\n",
        );
        let (store, dir) = temp_store("gemini-v1-9-0-permissions", Some(fixture));
        let document = store.document("");
        assert!(document.exists);
        assert!(document.problems.is_empty());
        assert_eq!(std::fs::read(store.path()).unwrap(), fixture.as_bytes());
        assert_eq!(
            document
                .agent_permission_policy(AgentCli::Codex)
                .unwrap()
                .saved_level,
            Some(PermissionLevel::AskBeforeEditing)
        );
        assert_eq!(
            document
                .agent_permission_policy(AgentCli::Gemini)
                .unwrap()
                .saved_level,
            None
        );

        store
            .apply_permission(&PermissionUpdate {
                action_token: None,
                agent: AgentCli::Gemini,
                expected_revision: document.revision,
                change: PermissionChange::Save {
                    level: PermissionLevel::Automatic,
                },
            })
            .unwrap();
        let persisted: Value =
            serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
        assert_eq!(
            persisted,
            serde_json::json!({
                "workbench.permissions.generation": 2,
                "workbench.permissions.codex": "ask_before_editing",
                "workbench.permissions.gemini": "automatic",
            })
        );
        let reopened = Store::new(store.path().to_path_buf()).document("");
        assert!(reopened.problems.is_empty());
        assert_eq!(
            reopened
                .agent_permission_policy(AgentCli::Gemini)
                .unwrap()
                .saved_level,
            Some(PermissionLevel::Automatic)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn gemini_permission_review_refuses_every_level_without_a_qualified_mode() {
        use workbench_permissions::{
            AgentCli, AgentPermissionPolicy, PermissionLevel, PermissionSource,
        };

        let policy = AgentPermissionPolicy {
            agent: AgentCli::Gemini,
            settings_revision: "fixture".into(),
            saved_level: Some(PermissionLevel::FullAccess),
            full_access_acknowledged: true,
        };
        for level in [
            PermissionLevel::FullAccess,
            PermissionLevel::Automatic,
            PermissionLevel::AskBeforeEditing,
        ] {
            let review = policy.review(Some(level), &[]);
            assert_eq!(review.requested.level, level);
            assert_eq!(review.requested.source, PermissionSource::Draft);
            assert_eq!(review.effective, None, "{level:?}");
            assert!(!review.acknowledgement_required);
        }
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
    fn retired_workbench_settings_are_ignored_on_load_and_unknown_on_apply() {
        struct SettingsFixture(PathBuf);

        impl Drop for SettingsFixture {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let (store, dir) = temp_store("retired-settings", None);
        let fixture = SettingsFixture(dir);
        std::fs::write(
            fixture.0.join(SETTINGS_FILE),
            r#"{"workbench.scoring.search":false,"workbench.scoring.screenContext":true,"workbench.childLimit":3,"workbench.childLimitCautionAcceptedFor":3}"#,
        )
        .unwrap();
        let loaded = store.document("");
        assert_eq!(loaded.digest, DEFAULT_SETTINGS_DIGEST);
        assert_eq!(loaded.problems.len(), 4);
        for key in [
            "workbench.scoring.search",
            "workbench.scoring.screenContext",
            "workbench.childLimit",
            "workbench.childLimitCautionAcceptedFor",
        ] {
            assert!(
                loaded
                    .problems
                    .iter()
                    .any(|problem| { problem.key == key && problem.code == "unknown_key" })
            );
            assert!(!loaded.entries.iter().any(|entry| entry.key == key));
            let request = SettingsApply {
                expected_revision: loaded.revision.clone(),
                section: String::new(),
                changes: vec![SettingChange {
                    key: key.into(),
                    value: Some(Value::Bool(false)),
                }],
                restore_all: false,
                remove_section: false,
            };
            for refused in [store.apply(&request), store.apply_owner(&request)] {
                assert_eq!(refused.unwrap_err().0, "settings_unknown_key");
            }
        }
        assert_eq!(store.document("").revision, loaded.revision);
    }

    /// AIRK 1.9 wrote these keys for the agent hooks, their sessions and the
    /// Workbench children. AIRK 1.10 reads none of them and leaves them in the file.
    /// An ordinary change keeps their values. Restore All and the removal of a
    /// section delete them with the rest.
    #[test]
    fn a_settings_file_of_1_9_loads_and_an_ordinary_change_keeps_its_retired_keys() {
        let text = include_str!("settings/settings-1.9.json");
        let old: Map<String, Value> = serde_json::from_str(text).unwrap();
        let retired: Vec<&String> = old
            .keys()
            .filter(|key| *key != "find.defaultLimit" && !key.starts_with('['))
            .collect();
        assert_eq!(retired.len(), 116);
        let (store, dir) = temp_store("retired-1-9", Some(text));

        let loaded = store.document("");
        let unknown: Vec<&String> = loaded
            .problems
            .iter()
            .map(|problem| {
                assert_eq!(problem.code, "unknown_key", "{problem:?}");
                &problem.key
            })
            .collect();
        assert_eq!(unknown.len(), retired.len());
        assert!(retired.iter().all(|key| unknown.contains(key)));
        assert!(
            !loaded
                .entries
                .iter()
                .any(|e| old.contains_key(&e.key) && e.key != "find.defaultLimit")
        );
        assert_eq!(store.resolve(Some(""), None).settings.find_default_limit, 5);
        let profile = store.resolve(Some("hooks-quiet"), None).settings;
        assert_eq!(profile.weight_source, 0.5);
        assert_eq!(std::fs::read_to_string(store.path()).unwrap(), text);

        let change = |key: &str| SettingsApply {
            expected_revision: loaded.revision.clone(),
            section: String::new(),
            changes: vec![SettingChange {
                key: key.into(),
                value: Some(Value::from(6)),
            }],
            restore_all: false,
            remove_section: false,
        };
        for key in retired {
            for refused in [store.apply(&change(key)), store.apply_owner(&change(key))] {
                assert_eq!(refused.unwrap_err().0, "settings_unknown_key", "{key}");
            }
        }
        let written = || -> Map<String, Value> {
            serde_json::from_str(&std::fs::read_to_string(store.path()).unwrap()).unwrap()
        };
        let mut request = change("find.defaultLimit");
        request.expected_revision = store.apply(&request).unwrap().revision;
        let mut expected = old.clone();
        expected.insert("find.defaultLimit".into(), Value::from(6));
        assert_eq!(written(), expected);

        let section = "[profile:hooks-quiet]";
        request.changes.clear();
        request.remove_section = true;
        request.section = section.into();
        request.expected_revision = store.apply(&request).unwrap().revision;
        expected.remove(section);
        assert_eq!(written(), expected);

        request.remove_section = false;
        request.section = String::new();
        request.restore_all = true;
        store.apply_owner(&request).unwrap();
        assert_eq!(written(), Map::new());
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
        assert_eq!(doc.digest, "d12629835e23bd81");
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
        assert_eq!(settings.map_entry_names.len(), 10);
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
    fn comments_trailing_commas_sections_and_bad_values() {
        let (store, dir) = temp_store(
            "parse",
            Some(
                r#"{
  // VS Code style
  "find.defaultLimit": 4, /* inline */
  "tools.roleWeights.source": 9.0,
  "no.such": 1,
  "profile.active": "small",
  "[profile:small]": { "tools.roleWeights.source": 0.5, "help.documents": 7, },
  "[repository:D:\\Work\\Repo]": { "find.defaultLimit": 6 },
}"#,
            ),
        );
        let global = store.resolve(Some(""), None).settings;
        assert_eq!(global.find_default_limit, 4);
        assert_eq!(global.weight_source, 1.0, "out of range falls back");
        let active = store.resolve(None, None);
        assert_eq!(active.profile, "small");
        assert_eq!(active.settings.weight_source, 0.5);
        assert_eq!(
            active.settings.help_documents, 3,
            "global only in a section is ignored"
        );
        let repo = store.resolve(Some(""), Some("D:/Work/Repo/sub")).settings;
        assert_eq!(repo.find_default_limit, 6);
        let different_case = store.resolve(Some(""), Some("D:/work/Repo/sub")).settings;
        assert_eq!(
            different_case.find_default_limit,
            if cfg!(windows) { 6 } else { 4 }
        );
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
                    key: "find.vectorFallback".into(),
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
        assert!(entry(&one, "find.vectorFallback").stored);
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
            Some(r#"{"find.defaultLimit": 40, "find.maxLimit": 10}"#),
        );
        let settings = store.resolve(Some(""), None).settings;
        assert_eq!(
            (settings.find_default_limit, settings.find_max_limit),
            (8, 32)
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
