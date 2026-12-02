// SPDX-License-Identifier: Apache-2.0
//! Extract bounded ranking evidence locally before sending a hook event.
use super::{
    hook::{MAX_PROMPT_NAME_BYTES, MAX_PROMPT_NAMES},
    session::{BehaviorScope, MeasurePair, MeasureScope},
};
use serde::{Deserialize, Serialize};

mod cue;
pub mod intent;
mod request;
use request::RequestView;

#[cfg(test)]
mod parity_tests;

const MAX_PROMPT_BYTES: usize = 8192;
const MAX_CLUES: usize = 8;
const SYMPTOMS: &[&str] = &[
    "access",
    "async",
    "bookmark",
    "cache",
    "cancel",
    "channel",
    "close",
    "connect",
    "connection",
    "crash",
    "cursor",
    "deadlock",
    "deadline",
    "decode",
    "disconnect",
    "dispose",
    "duplicate",
    "empty",
    "encode",
    "error",
    "exception",
    "failure",
    "freeze",
    "hang",
    "index",
    "invalid",
    "latency",
    "leak",
    "margin",
    "memory",
    "mismatch",
    "missing",
    "network",
    "overflow",
    "packet",
    "parse",
    "permission",
    "race",
    "rank",
    "read",
    "reconnect",
    "recover",
    "refused",
    "render",
    "request",
    "reset",
    "response",
    "restart",
    "restore",
    "retry",
    "save",
    "serialize",
    "shutdown",
    "slow",
    "socket",
    "stale",
    "stream",
    "timeout",
    "truncated",
    "unexpected",
    "write",
];
const ERRORS: &[&str] = &[
    "access denied",
    "connection refused",
    "connection reset",
    "not found",
    "out of memory",
    "permission denied",
    "timed out",
    "unexpected end",
    "invalid argument",
    "broken pipe",
];
const CONSTRAINTS: &[(&str, &str)] = &[
    ("offline", "offline"),
    ("read only", "read only"),
    ("read-only", "read only"),
    ("no network", "offline"),
    ("without network", "offline"),
    ("backward compatible", "compatibility"),
    ("backwards compatible", "compatibility"),
    ("no new dependencies", "no dependencies"),
    ("without new dependencies", "no dependencies"),
    ("public api", "public api"),
    ("windows", "windows"),
    ("linux", "linux"),
    ("macos", "macos"),
];
const LEGACY_INTENTS: &[&str] = &[
    "fix",
    "trace",
    "test",
    "explain",
    "implement",
    "investigate",
    CONFIGURATION_INTENT,
];

const INTENTS: &[&str] = &[
    "fix",
    "trace",
    "test",
    "explain",
    "implement",
    "investigate",
    CONFIGURATION_INTENT,
    FACT_CHECK_INTENT,
    BEHAVIOR_INTENT,
    CHANGE_HANDOFF_INTENT,
    DEFINE_TERM_INTENT,
    RELEASE_NOTES_INTENT,
    FINDING_REVIEW_INTENT,
    REVIEW_PROPOSAL_INTENT,
    CONTENTION_INTENT,
    DOC_LINK_INTENT,
    CONTRIBUTOR_INTENT,
    EDIT_PROSE_INTENT,
    TEST_MATRIX_INTENT,
    UNIT_FIX_INTENT,
    SUPPORT_ANSWER_INTENT,
    MEASURE_CAPTION_INTENT,
    ACCESSIBILITY_INTENT,
    REVIEW_CHANGE_INTENT,
    RELEASE_READINESS_INTENT,
    RESTORE_REVERTED_INTENT,
    AUDIT_REQUIREMENT_INTENT,
    REVIEW_ACCEPTANCE_INTENT,
    PLAN_IMPLEMENTATION_INTENT,
    ROLLOUT_INTENT,
    DIAGNOSE_INTENT,
    ENCODING_INTENT,
    DOCUMENT_API_INTENT,
    OPTIONS_INTENT,
    COMPILE_FIX_INTENT,
    UPDATE_EXPECTATION_INTENT,
    WRITE_TUTORIAL_INTENT,
    WRITE_REPRO_INTENT,
    BENCHMARK_INTENT,
    PREPARE_DEMO_INTENT,
    UPGRADE_GUIDE_INTENT,
    RECONCILE_REPORTS_INTENT,
    DATA_HANDLING_INTENT,
    TIMELINE_INTENT,
    RESEARCH_INTENT,
    SUMMARIZE_DECISIONS_INTENT,
];

pub type FindingReview<'a> = (&'a str, &'a str, &'a str, Option<&'a str>);

pub type ChangeHandoff<'a> = (&'a str, &'a str, Option<&'a str>, &'a [String]);

const CHANGE_HANDOFF_INTENT: &str = "prepare_change_handoff";
const RELEASE_NOTES_INTENT: &str = "draft_release_notes";
const FINDING_REVIEW_INTENT: &str = "rereview_finding";
const CONTENTION_INTENT: &str = "fix_contended_write";
const DOC_LINK_INTENT: &str = "repair_doc_link";
const CONTRIBUTOR_INTENT: &str = "onboard_contributor";
const REVIEW_CHANGE_INTENT: &str = "review_change";
const RELEASE_READINESS_INTENT: &str = "assess_release_readiness";
const RESTORE_REVERTED_INTENT: &str = "restore_reverted";
const ENCODING_INTENT: &str = "change_encoding";
const OPTIONS_INTENT: &str = "compare_options";
const COMPILE_FIX_INTENT: &str = "fix_compile_error";
const BENCHMARK_INTENT: &str = "explain_benchmark";
const MEASURE_PAIRS: &str = "measure_pairs.";
const MEASURE_TERMS: &str = "measure_terms.";
const MAX_MEASURE_PAIRS: usize = 2;
const MAX_MEASURE_TERMS: usize = 6;
const DATA_HANDLING_INTENT: &str = "review_data_handling";
const DOCUMENT_API_INTENT: &str = "document_api";
const WRITE_TUTORIAL_INTENT: &str = "write_tutorial";
const WRITE_REPRO_INTENT: &str = "write_repro";
const UPGRADE_GUIDE_INTENT: &str = "write_upgrade_guide";
const BEHAVIOR_INTENT: &str = "explain_behavior";
const BEHAVIOR_VALUE: &str = "mode_value.";
const BEHAVIOR_REVISION: &str = "mode_revision.";

const CONFIGURATION_INTENT: &str = "change_configuration";
const FACT_CHECK_INTENT: &str = "fact_check";
const UNIT_FIX_INTENT: &str = "fix_unit_mismatch";
const SUPPORT_ANSWER_INTENT: &str = "draft_support_answer";
const MEASURE_CAPTION_INTENT: &str = "check_measure_caption";
const ACCESSIBILITY_INTENT: &str = "check_accessibility";
const DEFINE_TERM_INTENT: &str = "define_term";
const REVIEW_PROPOSAL_INTENT: &str = "review_proposal";
const EDIT_PROSE_INTENT: &str = "edit_prose";
const TEST_MATRIX_INTENT: &str = "design_test_matrix";
const PREPARE_DEMO_INTENT: &str = "prepare_demo";
/// A closed audience constraint of a demo request: `no-cloud-account`, `no-gpu`, `linux` or
/// `minutes-N`.
const DEMO_AUDIENCE: &str = "audience.";
const RECONCILE_REPORTS_INTENT: &str = "reconcile_reports";
const TIMELINE_INTENT: &str = "build_timeline";
const RESEARCH_INTENT: &str = "synthesize_research";
const SUMMARIZE_DECISIONS_INTENT: &str = "summarize_decisions";
const AUDIT_REQUIREMENT_INTENT: &str = "audit_requirement";
const REVIEW_ACCEPTANCE_INTENT: &str = "review_acceptance";
const PLAN_IMPLEMENTATION_INTENT: &str = "plan_implementation";
const ROLLOUT_INTENT: &str = "review_rollout";
const DIAGNOSE_INTENT: &str = "diagnose_error";
const UPDATE_EXPECTATION_INTENT: &str = "update_expectation";
const CONFIGURATION_KEY: &str = "Knowledge__AllowLocalHttp";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PromptClues {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub identifiers: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub symptoms: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
    #[serde(skip_serializing_if = "intent::RequestIntents::is_empty")]
    pub situation: intent::RequestIntents,
}

impl PromptClues {
    pub fn changes_encoding(&self) -> bool {
        self.intent.as_deref() == Some(ENCODING_INTENT)
    }

    pub fn is_empty(&self) -> bool {
        self.situation.is_empty() && self.terms().next().is_none()
    }

    pub fn terms(&self) -> impl Iterator<Item = &str> {
        self.identifiers
            .iter()
            .filter(|_| {
                !matches!(
                    self.intent.as_deref(),
                    Some(
                        CHANGE_HANDOFF_INTENT
                            | RELEASE_NOTES_INTENT
                            | REVIEW_CHANGE_INTENT
                            | RELEASE_READINESS_INTENT
                            | DOCUMENT_API_INTENT
                            | OPTIONS_INTENT
                            | COMPILE_FIX_INTENT
                            | WRITE_TUTORIAL_INTENT
                            | WRITE_REPRO_INTENT
                            | UPGRADE_GUIDE_INTENT
                            | PREPARE_DEMO_INTENT
                            | CONTRIBUTOR_INTENT
                    )
                )
            })
            .chain(&self.errors)
            .chain(&self.symptoms)
            .chain(&self.constraints)
            .chain(self.intent.iter())
            .map(String::as_str)
    }

    /// An explicit onboarding request can select one repository component.
    pub fn contributor_scope(&self) -> Option<Option<&str>> {
        if self.intent.as_deref() != Some(CONTRIBUTOR_INTENT) {
            return None;
        }
        match self.identifiers.as_slice() {
            [] => Some(None),
            [selector] => selector
                .strip_prefix("component.")
                .filter(|value| request::valid_component(value))
                .map(Some),
            _ => None,
        }
    }

    /// The task explicitly asks to repair a documentation link.
    pub fn repairs_doc_link(&self) -> bool {
        self.intent.as_deref() == Some(DOC_LINK_INTENT)
    }

    /// This turn explicitly asks to repair a contended write.
    pub fn fixes_contended_write(&self) -> bool {
        self.intent.as_deref() == Some(CONTENTION_INTENT)
    }

    /// The single checked Compose launch named in an explicit C3 request.
    pub fn configuration_launch(&self) -> Option<&str> {
        if self.intent.as_deref() != Some(CONFIGURATION_INTENT)
            || !self.identifiers.iter().any(|key| key == CONFIGURATION_KEY)
        {
            return None;
        }
        let mut launches = self
            .identifiers
            .iter()
            .map(String::as_str)
            .filter(|item| configuration_label(item).is_some());
        let launch = launches.next()?;
        launches.next().is_none().then_some(launch)
    }

    /// Whether the prompt was an explicit, positive request to fact-check existing prose (A20).
    pub fn fact_check(&self) -> bool {
        self.intent.as_deref() == Some(FACT_CHECK_INTENT)
    }

    /// The one quoted term of an explicit request to define it (A27). It leads the identifiers.
    pub fn define_term(&self) -> Option<&str> {
        if self.intent.as_deref() != Some(DEFINE_TERM_INTENT) {
            return None;
        }
        self.identifiers
            .first()
            .map(String::as_str)
            .filter(|term| definition_term(term))
    }

    /// An explicit request to review a design proposal or decision record (A28).
    pub fn review_proposal(&self) -> bool {
        self.intent.as_deref() == Some(REVIEW_PROPOSAL_INTENT)
    }

    /// An explicit request to shorten or reword named prose (A31).
    /// An explicit request to reconcile reported numbers (A38).
    pub fn reconcile_reports(&self) -> bool {
        self.intent.as_deref() == Some(RECONCILE_REPORTS_INTENT)
    }

    /// The one struct field named by an explicit data-handling review (A37). The detector puts
    /// it first; a field that is not `Type.field` or a snake_case name selects nothing.
    pub fn data_handling_field(&self) -> Option<&str> {
        if self.intent.as_deref() != Some(DATA_HANDLING_INTENT) {
            return None;
        }
        self.identifiers
            .first()
            .map(String::as_str)
            .filter(|name| qualified_field(name) || field_name(name))
    }

    /// An explicit request to summarize the decisions or action items of notes (A53).
    pub fn summarize_decisions(&self) -> bool {
        self.intent.as_deref() == Some(SUMMARIZE_DECISIONS_INTENT)
    }

    /// The audience constraints of an explicit demo or workshop request (A61); none without one.
    pub fn prepare_demo(&self) -> Option<Vec<&str>> {
        if self.intent.as_deref() != Some(PREPARE_DEMO_INTENT) {
            return None;
        }
        let codes: Vec<&str> = self
            .identifiers
            .iter()
            .filter_map(|s| s.strip_prefix(DEMO_AUDIENCE))
            .filter(|code| audience_code(code))
            .collect();
        (!codes.is_empty()).then_some(codes)
    }

    /// The compared pairs of an explicit benchmark question (A52): `measure_pairs.` holds
    /// `row:<number><unit>:<number><unit>` items and `measure_terms.` the context numbers. Any
    /// malformed or repeated list names nothing.
    pub fn measure_scope(&self) -> Option<MeasureScope> {
        if self.intent.as_deref() != Some(BENCHMARK_INTENT) {
            return None;
        }
        let packed = |prefix: &str| -> Option<Option<&str>> {
            let mut found = self
                .identifiers
                .iter()
                .filter_map(|s| s.strip_prefix(prefix));
            let first = found.next();
            found.next().is_none().then_some(first)
        };
        let pairs = packed(MEASURE_PAIRS)??
            .split(',')
            .map(measure_pair)
            .collect::<Option<Vec<_>>>()?;
        let terms: Vec<String> = match packed(MEASURE_TERMS)? {
            Some(list) => list.split(',').map(str::to_owned).collect(),
            None => Vec::new(),
        };
        ((1..=MAX_MEASURE_PAIRS).contains(&pairs.len())
            && terms.len() <= MAX_MEASURE_TERMS
            && terms.iter().all(|t| measure_term(t)))
        .then_some(MeasureScope { pairs, terms })
    }

    /// An explicit request to design a QA or test matrix (A44).
    pub fn design_test_matrix(&self) -> bool {
        self.intent.as_deref() == Some(TEST_MATRIX_INTENT)
    }

    /// An explicit request to reconstruct an incident timeline (A58).
    pub fn build_timeline(&self) -> bool {
        self.intent.as_deref() == Some(TIMELINE_INTENT)
    }

    /// An explicit request to synthesize or weigh research evidence (A50).
    pub fn synthesize_research(&self) -> bool {
        self.intent.as_deref() == Some(RESEARCH_INTENT)
    }

    pub fn edit_prose(&self) -> bool {
        self.intent.as_deref() == Some(EDIT_PROSE_INTENT)
    }

    /// An explicit request to audit a requirement, policy or inventory for conformance (A33).
    pub fn audit_requirement(&self) -> bool {
        self.intent.as_deref() == Some(AUDIT_REQUIREMENT_INTENT)
    }

    /// An explicit request to review a change against its requirement or acceptance criteria (A40).
    /// The two product versions of an explicit rollout or compatibility review (A67), in request
    /// order, without their `v` prefix.
    pub fn rollout_versions(&self) -> Option<[&str; 2]> {
        if self.intent.as_deref() != Some(ROLLOUT_INTENT) {
            return None;
        }
        let [first, second] = self.identifiers.as_slice() else {
            return None;
        };
        fn version(s: &str) -> Option<&str> {
            s.strip_prefix('v').filter(|v| rollout_version(v))
        }
        Some([version(first)?, version(second)?])
    }

    pub fn review_acceptance(&self) -> bool {
        self.intent.as_deref() == Some(REVIEW_ACCEPTANCE_INTENT)
    }

    /// An explicit request to plan an implementation from a plan or contract document (A49).
    pub fn plan_implementation(&self) -> bool {
        self.intent.as_deref() == Some(PLAN_IMPLEMENTATION_INTENT)
    }

    /// An explicit question or request to update a failing expectation (A35).
    pub fn update_expectation(&self) -> bool {
        self.intent.as_deref() == Some(UPDATE_EXPECTATION_INTENT)
    }

    /// A single qualified Rust test named by an explicit test request.
    pub fn receipt_test(&self) -> Option<&str> {
        if self.intent.as_deref() != Some("test") {
            return None;
        }
        qualified_test(&self.identifiers)
    }

    /// Bounded explicit selectors attached to a behavioral question.
    pub fn profile_conditional_scope(&self) -> Option<BehaviorScope> {
        if self.intent.as_deref() != Some(BEHAVIOR_INTENT) {
            return None;
        }
        let mut scope = BehaviorScope {
            value: None,
            revision: None,
            identifiers: Vec::new(),
        };
        for identifier in &self.identifiers {
            if let Some(value) = identifier.strip_prefix(BEHAVIOR_VALUE) {
                if !mode_value(value) || scope.value.replace(value.to_owned()).is_some() {
                    return None;
                }
            } else if let Some(revision) = identifier.strip_prefix(BEHAVIOR_REVISION) {
                if !mode_revision(revision) || scope.revision.replace(revision.to_owned()).is_some()
                {
                    return None;
                }
            } else {
                scope.identifiers.push(identifier.clone());
            }
        }
        Some(scope)
    }

    /// Ordered base, head and receipt selectors for an explicit N32 request.
    pub fn change_handoff(&self) -> Option<ChangeHandoff<'_>> {
        if self.intent.as_deref() != Some(CHANGE_HANDOFF_INTENT) {
            return None;
        }
        let [base, head, receipts @ ..] = self.identifiers.as_slice() else {
            return None;
        };
        let (handoff, receipts) = match receipts.split_first() {
            Some((first, rest)) if first.starts_with("handoff=") => {
                let path = first.strip_prefix("handoff=")?;
                if !valid_history_path(path) || !path.ends_with(".md") {
                    return None;
                }
                (Some(path), rest)
            }
            _ => (None, receipts),
        };
        (valid_history_ref(base)
            && valid_history_ref(head)
            && receipts.len() <= 4
            && receipts.iter().enumerate().all(|(i, name)| {
                history_receipt_selector(name).is_some() && !receipts[..i].contains(name)
            }))
        .then_some((base.as_str(), head.as_str(), handoff, receipts))
    }

    /// Explicit release tag and optional preceding tag, in prompt order.
    pub fn release_notes(&self) -> Option<(&str, Option<&str>)> {
        if self.intent.as_deref() != Some(RELEASE_NOTES_INTENT) {
            return None;
        }
        match self.identifiers.as_slice() {
            [release] if valid_release_tag(release) => Some((release, None)),
            [release, previous] if valid_release_tag(release) && valid_release_tag(previous) => {
                Some((release, Some(previous)))
            }
            _ => None,
        }
    }

    /// Whether the prompt explicitly asked to fix a wrong size, timeout or limit (A25).
    pub fn unit_fix(&self) -> bool {
        self.intent.as_deref() == Some(UNIT_FIX_INTENT)
    }

    /// The product version and the first search term of an explicit request to draft a support
    /// answer (A39). The version leads the identifiers as `v<version>`; the next identifier, else
    /// the first symptom, is the search term.
    pub fn support_answer(&self) -> Option<(&str, Option<&str>)> {
        if self.intent.as_deref() != Some(SUPPORT_ANSWER_INTENT) {
            return None;
        }
        let version = self
            .identifiers
            .first()?
            .strip_prefix('v')
            .filter(|v| version_token(v))?;
        let term = self
            .identifiers
            .get(1)
            .or_else(|| self.symptoms.first())
            .map(String::as_str);
        Some((version, term))
    }

    /// Whether the prompt explicitly asked to draft a brief or summary for a named audience (A48).
    pub fn measure_caption(&self) -> bool {
        self.intent.as_deref() == Some(MEASURE_CAPTION_INTENT)
    }

    /// Whether the prompt explicitly asked to review accessibility (A54).
    pub fn accessibility_check(&self) -> bool {
        self.intent.as_deref() == Some(ACCESSIBILITY_INTENT)
    }

    /// Ordered revision selectors for an explicit comparison of a change.
    pub fn review_change(&self) -> Option<(&str, &str)> {
        if self.intent.as_deref() != Some(REVIEW_CHANGE_INTENT) {
            return None;
        }
        let [base, head] = self.identifiers.as_slice() else {
            return None;
        };
        (base != head && valid_history_ref(base) && valid_history_ref(head))
            .then_some((base.as_str(), head.as_str()))
    }

    pub fn release_readiness(&self) -> Option<(&str, Option<&str>)> {
        if self.intent.as_deref() != Some(RELEASE_READINESS_INTENT) {
            return None;
        }
        match self.identifiers.as_slice() {
            [candidate] if valid_readiness_selector(candidate) => Some((candidate, None)),
            [candidate, rollback]
                if valid_readiness_selector(candidate) && valid_readiness_selector(rollback) =>
            {
                Some((candidate, Some(rollback)))
            }
            _ => None,
        }
    }

    /// A literal field, optionally qualified by its owner, and an optional stable tag.
    pub fn api_declaration(&self) -> Option<(&str, Option<&str>)> {
        if self.intent.as_deref() != Some(DOCUMENT_API_INTENT) {
            return None;
        }
        match self.identifiers.as_slice() {
            [field] if api_field(field) => Some((field, None)),
            [field, tag] if api_field(field) && api_tag(tag) => Some((field, Some(tag))),
            _ => None,
        }
    }

    /// An explicit request to diagnose one failure, with no extracted secret text.
    pub fn diagnoses(&self) -> bool {
        self.intent.as_deref() == Some(DIAGNOSE_INTENT)
    }

    /// The one release tag named by an explicit tutorial request.
    pub fn tutorial_release(&self) -> Option<&str> {
        let [tag] = self.identifiers.as_slice() else {
            return None;
        };
        (self.intent.as_deref() == Some(WRITE_TUTORIAL_INTENT) && valid_release_tag(tag))
            .then_some(tag.as_str())
    }

    /// Source and destination version selectors, in prompt order.
    pub fn upgrade_guide(&self) -> Option<(&str, &str)> {
        let [from, to] = self.identifiers.as_slice() else {
            return None;
        };
        (self.intent.as_deref() == Some(UPGRADE_GUIDE_INTENT)
            && [from, to]
                .into_iter()
                .all(|tag| valid_release_tag(tag) && version_tag(tag))
            && from != to)
            .then_some((from, to))
    }

    /// The selected dependency path or identifier and optional consumer constraints.
    pub fn dependency_fix(&self) -> Option<(&str, Option<&str>, Option<&str>)> {
        if self.intent.as_deref() != Some(COMPILE_FIX_INTENT) {
            return None;
        }
        let [selector, rest @ ..] = self.identifiers.as_slice() else {
            return None;
        };
        if !request::dependency_selector(selector) {
            return None;
        }
        let (mut package, mut file) = (None, None);
        for value in rest {
            if let Some(name) = value.strip_prefix("package.")
                && package.is_none()
                && request::dependency_atom(name, true)
            {
                package = Some(name);
            } else if let Some(path) = value.strip_prefix("file.")
                && file.is_none()
                && request::dependency_source(path)
            {
                file = Some(path);
            } else {
                return None;
            }
        }
        Some((selector, package, file))
    }

    /// The issue, test name or literal symptom for reproduction steps.
    pub fn repro_selector(&self) -> Option<&str> {
        let [selector] = self.identifiers.as_slice() else {
            return None;
        };
        (self.intent.as_deref() == Some(WRITE_REPRO_INTENT)
            && request::valid_repro_selector(selector))
        .then_some(selector.as_str())
    }

    /// Two to four explicit option operands from a comparison request.
    pub fn option_evidence(&self) -> Option<&[String]> {
        (self.intent.as_deref() == Some(OPTIONS_INTENT)
            && request::option_labels(&self.identifiers))
        .then_some(&self.identifiers)
    }

    pub fn restore_reverted(&self) -> Option<&str> {
        let revision = self.identifiers.first()?;
        (self.intent.as_deref() == Some(RESTORE_REVERTED_INTENT) && request::full_sha1(revision))
            .then_some(revision)
    }

    pub fn finding_review(&self) -> Option<FindingReview<'_>> {
        if self.intent.as_deref() != Some(FINDING_REVIEW_INTENT) {
            return None;
        }
        request::finding_operands(&self.identifiers)
    }

    pub fn valid(&self) -> bool {
        self.situation.valid()
            && [
                &self.identifiers,
                &self.errors,
                &self.symptoms,
                &self.constraints,
            ]
            .into_iter()
            .all(|group| group.len() <= MAX_CLUES)
            && if self.intent.as_deref() == Some(CHANGE_HANDOFF_INTENT) {
                self.change_handoff().is_some()
            } else if self.intent.as_deref() == Some(RELEASE_READINESS_INTENT) {
                self.release_readiness().is_some()
            } else if self.intent.as_deref() == Some(OPTIONS_INTENT) {
                self.option_evidence().is_some()
            } else if self.intent.as_deref() == Some(COMPILE_FIX_INTENT) {
                self.dependency_fix().is_some()
            } else if self.intent.as_deref() == Some(DOCUMENT_API_INTENT) {
                self.api_declaration().is_some()
            } else if self.intent.as_deref() == Some(FINDING_REVIEW_INTENT) {
                self.finding_review().is_some()
            } else if self.intent.as_deref() == Some(RELEASE_NOTES_INTENT) {
                self.release_notes().is_some()
            } else if self.intent.as_deref() == Some(REVIEW_CHANGE_INTENT) {
                self.review_change().is_some()
            } else if self.intent.as_deref() == Some(WRITE_REPRO_INTENT) {
                self.repro_selector().is_some()
            } else if self.intent.as_deref() == Some(CONTRIBUTOR_INTENT) {
                self.contributor_scope().is_some()
            } else if self.intent.as_deref() == Some(WRITE_TUTORIAL_INTENT) {
                self.tutorial_release().is_some()
            } else if self.intent.as_deref() == Some(UPGRADE_GUIDE_INTENT) {
                self.upgrade_guide().is_some()
            } else {
                self.identifiers.iter().enumerate().all(|(index, s)| {
                    code_name(s)
                        || (index == 0
                            && (self.define_term() == Some(s)
                                || self.restore_reverted() == Some(s)))
                        || (self.intent.as_deref() == Some(PREPARE_DEMO_INTENT)
                            && s.strip_prefix(DEMO_AUDIENCE).is_some_and(audience_code))
                        || (self.intent.as_deref() == Some(BEHAVIOR_INTENT)
                            && (s.strip_prefix(BEHAVIOR_VALUE).is_some_and(mode_value)
                                || s.strip_prefix(BEHAVIOR_REVISION).is_some_and(mode_revision)))
                        || (self.intent.as_deref() == Some(BENCHMARK_INTENT)
                            && (s.starts_with(MEASURE_PAIRS) || s.starts_with(MEASURE_TERMS))
                            && self.measure_scope().is_some())
                })
            }
            && self
                .errors
                .iter()
                .all(|s| error_code(s) || ERRORS.contains(&s.as_str()))
            && self.symptoms.iter().all(|s| SYMPTOMS.contains(&s.as_str()))
            && self
                .constraints
                .iter()
                .all(|s| CONSTRAINTS.iter().any(|(_, clue)| s == clue))
            && self
                .intent
                .as_deref()
                .is_none_or(|intent| INTENTS.contains(&intent))
            && (self.intent.as_deref() != Some(CONFIGURATION_INTENT)
                || self.configuration_launch().is_some())
            && (self.intent.as_deref() != Some(RESTORE_REVERTED_INTENT)
                || self.restore_reverted().is_some())
            && (self.intent.as_deref() != Some(BEHAVIOR_INTENT)
                || self.profile_conditional_scope().is_some())
    }
}

fn add(group: &mut Vec<String>, word: &str, max: usize) {
    if group.len() < max && !group.iter().any(|existing| existing == word) {
        group.push(word.to_owned());
    }
}

/// Identify sensitive markers used to withhold prompt clues and Git subjects.
pub fn secret_marker(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "passphrase",
        "secret",
        "credential",
        "api key",
        "api-key",
        "api_key",
        "apikey",
        "access key",
        "access_key",
        "private key",
        "privatekey",
        "private_key",
        "client_id",
        "bearer",
        "access token",
        "refresh token",
        "auth token",
        "token:",
        "authorization:",
        "bearer ",
        "token=",
        "token:",
        "token is",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "sk_live_",
        "sk_test_",
        "rk_live_",
        "rk_test_",
        "xoxp-",
        "xoxa-",
        "xapp-",
        "akia",
        "sk-",
        "xoxb-",
        "-----begin",
        "ssh-rsa ",
        "://",
        "eyj",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

pub(super) fn code_name(word: &str) -> bool {
    let bytes = word.as_bytes();
    (3..=MAX_PROMPT_NAME_BYTES.min(80)).contains(&bytes.len())
        && !secret_marker(word)
        && (!word.contains(':')
            || word
                .split("::")
                .all(|part| !part.is_empty() && !part.contains(':')))
        && bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes.iter().filter(|b| b.is_ascii_digit()).count() <= 4
        && !(word.len() >= 16 && word.bytes().all(|b| b.is_ascii_hexdigit()))
        && !(word.len() >= 24
            && word.bytes().all(|b| b.is_ascii_alphanumeric())
            && word.bytes().any(|b| b.is_ascii_digit()))
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b"/._:-".contains(b))
        && !word.contains("..")
        && !word.contains("//")
        && !word.contains(":\\")
        && (word.contains(['/', '.', '_'])
            || word.contains("::")
            || bytes.iter().skip(1).any(u8::is_ascii_uppercase)
                && bytes.iter().any(u8::is_ascii_lowercase))
}

/// Git selectors for the bounded history hook. No revision expressions or paths
/// outside the branch and tag namespaces are accepted.
pub fn valid_history_ref(value: &str) -> bool {
    if value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return true;
    }
    let short = value
        .strip_prefix("refs/heads/")
        .or_else(|| value.strip_prefix("refs/tags/"))
        .unwrap_or(value);
    !short.is_empty()
        && value.len() <= 96
        && !short.starts_with(['-', '/'])
        && !short.starts_with("refs/")
        && !short.ends_with('.')
        && !short.contains("..")
        && !secret_marker(value)
        && short
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
        && short
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
        && !(short.len() >= 7 && short.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// A plain, relative file selector for history evidence.
pub fn valid_history_path(value: &str) -> bool {
    !value.starts_with("refs/")
        && valid_history_ref(value)
        && value
            .rsplit('/')
            .next()
            .is_some_and(|name| name.contains('.'))
}

/// Decode a receipt selector to its path and optional explicit evidence line.
pub fn history_receipt_selector(value: &str) -> Option<(&str, Option<u32>)> {
    let (path, line) = if let Some((path, line)) = value.rsplit_once("#L") {
        let line = line
            .parse::<u32>()
            .ok()
            .filter(|line| (1..=100_000).contains(line))?;
        (path, Some(line))
    } else {
        (value, None)
    };
    (valid_history_path(path)
        && ((path.ends_with(".json") && line.is_none()) || path.ends_with(".md")))
    .then_some((path, line))
}

fn change_handoff_request(prompt: &str) -> Option<Vec<String>> {
    let mut words = prompt.split_whitespace().peekable();
    if words
        .peek()
        .is_some_and(|word| word.eq_ignore_ascii_case("please"))
    {
        words.next();
    }
    let verb = words.next()?.to_ascii_lowercase();
    if !matches!(verb.as_str(), "prepare" | "write" | "draft")
        || !words.next()?.eq_ignore_ascii_case("a")
    {
        return None;
    }
    if words
        .peek()
        .is_some_and(|word| word.eq_ignore_ascii_case("change"))
    {
        words.next();
    }
    if !words.next()?.eq_ignore_ascii_case("handoff") || !words.next()?.eq_ignore_ascii_case("from")
    {
        return None;
    }
    fn token(word: &str) -> &str {
        let word = word.trim_end_matches([',', '.']);
        if let Some(content) = word
            .strip_prefix('\x60')
            .and_then(|s| s.strip_suffix('\x60'))
        {
            content
        } else {
            word
        }
    }
    let base = token(words.next()?);
    if !words.next()?.eq_ignore_ascii_case("to") {
        return None;
    }
    let head = token(words.next()?);
    if !valid_history_ref(base) || !valid_history_ref(head) {
        return None;
    }
    let mut selectors = vec![base.to_owned(), head.to_owned()];
    if words
        .peek()
        .is_some_and(|word| word.eq_ignore_ascii_case("at"))
    {
        words.next();
        let path = token(words.next()?);
        if !valid_history_path(path) || !path.ends_with(".md") {
            return None;
        }
        selectors.push(format!("handoff={path}"));
    }
    let first_receipt = selectors.len();
    if let Some(next) = words.next() {
        if !next.eq_ignore_ascii_case("using") || !words.next()?.eq_ignore_ascii_case("receipts") {
            return None;
        }
        let mut count = 0;
        for receipt in words.map(token) {
            if count >= 4
                || history_receipt_selector(receipt).is_none()
                || selectors[first_receipt..]
                    .iter()
                    .any(|seen| seen == receipt)
            {
                return None;
            }
            selectors.push(receipt.to_owned());
            count += 1;
        }
        if count == 0 {
            return None;
        }
    }
    Some(selectors)
}

/// A bounded short name within the tag namespace.
pub fn valid_release_tag(value: &str) -> bool {
    value.len() + "refs/tags/".len() <= 96
        && !value.starts_with("refs/")
        && valid_history_ref(value)
        && !(value.len() >= 7 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

pub fn version_tag(tag: &str) -> bool {
    let tag = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    let core = tag.split('-').next().unwrap_or_default();
    core.contains('.')
        && core
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Accept a stable three-component version, optionally prefixed with v.
pub fn readiness_version(value: &str) -> Option<&str> {
    let value = value.strip_prefix(['v', 'V']).unwrap_or(value);
    let mut parts = value.split('.');
    for _ in 0..3 {
        let part = parts.next()?;
        if !(1..=6).contains(&part.len())
            || !part.bytes().all(|byte| byte.is_ascii_digit())
            || (part.len() > 1 && part.starts_with('0'))
        {
            return None;
        }
    }
    parts.next().is_none().then_some(value)
}

fn valid_readiness_selector(selector: &str) -> bool {
    if let Some(value) = selector.strip_prefix("version=") {
        readiness_version(value) == Some(value)
    } else {
        selector.strip_prefix("tag=").is_some_and(valid_release_tag)
    }
}

fn readiness_selector(input: &str) -> Option<String> {
    let words: Vec<_> = input
        .trim()
        .trim_end_matches(['.', '!', '?', ','])
        .split_whitespace()
        .collect();
    match words.as_slice() {
        [tag, value] if tag.eq_ignore_ascii_case("tag") => {
            let value = code_literal(value);
            let value = value.strip_prefix("refs/tags/").unwrap_or(value);
            valid_release_tag(value).then(|| format!("tag={value}"))
        }
        [kind, value]
            if kind.eq_ignore_ascii_case("version") || kind.eq_ignore_ascii_case("candidate") =>
        {
            Some(format!(
                "version={}",
                readiness_version(code_literal(value))?
            ))
        }
        [value] => Some(format!(
            "version={}",
            readiness_version(code_literal(value))?
        )),
        _ => None,
    }
}

fn readiness_request(prompt: &str) -> Option<Vec<String>> {
    if prompt.contains([
        '"', '\'', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\n', '\r',
    ]) {
        return None;
    }
    let prompt = prompt.trim();
    let lower = prompt.to_ascii_lowercase();
    let form = lower.strip_prefix("please ").unwrap_or(&lower);
    // All request slices come from the ASCII-folded copy, with unchanged byte offsets.
    let original = |part: &str| {
        let start = part.as_ptr() as usize - lower.as_ptr() as usize;
        &prompt[start..start + part.len()]
    };
    let (candidate, tail) = if let Some(declaration) = form.strip_prefix("we think ") {
        let (product, question) = declaration.split_once(" is ready to ship. ")?;
        let words: Vec<_> = product.split_whitespace().collect();
        let (version, product) = words.split_last()?;
        if product.len() > 8
            || !product.iter().all(|word| {
                word.bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
            })
        {
            return None;
        }
        (
            readiness_selector(version)?,
            question.strip_prefix("is the current candidate ready to release")?,
        )
    } else if let Some(request) = form.strip_prefix("assess release readiness for ") {
        let end = [" and ", " with "]
            .iter()
            .filter_map(|word| request.find(word))
            .min()
            .unwrap_or(request.len());
        (
            readiness_selector(original(&request[..end]))?,
            &request[end..],
        )
    } else {
        let (name, rest) = form.strip_prefix("is ")?.split_once(" ready to ")?;
        let tail = ["release", "ship", "deploy"]
            .iter()
            .find_map(|word| rest.strip_prefix(word))?;
        (readiness_selector(original(name))?, tail)
    };
    let mut result = vec![candidate];
    let tail = tail
        .trim_start_matches(',')
        .trim()
        .trim_end_matches(['.', '?', '!']);
    if tail.is_empty() {
        return Some(result);
    }
    let tail = tail
        .strip_prefix("and ")
        .or_else(|| tail.strip_prefix("with "))?;
    let (offset, marker) = ["rollback to ", "roll back to ", "get back to "]
        .into_iter()
        .filter_map(|marker| tail.find(marker).map(|offset| (offset, marker)))
        .min_by_key(|(offset, _)| *offset)?;
    let preceding = tail[..offset].trim();
    if !(preceding.is_empty() || preceding.starts_with("if ") && preceding.ends_with(", can we")) {
        return None;
    }
    result.push(readiness_selector(original(
        &tail[offset + marker.len()..],
    ))?);
    Some(result)
}

fn release_notes_request(prompt: &str) -> Option<Vec<String>> {
    let mut words = prompt.split_whitespace().peekable();
    fn is(word: Option<&&str>, expected: &str) -> bool {
        word.is_some_and(|word| word.eq_ignore_ascii_case(expected))
    }
    fn tag_token(word: &str) -> &str {
        let word = word.trim_end_matches([',', '.', '!']);
        let word = word
            .strip_prefix('`')
            .and_then(|quoted| quoted.strip_suffix('`'))
            .unwrap_or(word);
        word.strip_prefix("refs/tags/").unwrap_or(word)
    }
    if is(words.peek(), "please") {
        words.next();
    }
    if !matches!(
        words.next()?.to_ascii_lowercase().as_str(),
        "draft" | "write"
    ) {
        return None;
    }
    if is(words.peek(), "the") {
        words.next();
    }
    for expected in ["release", "notes", "for"] {
        if !is(words.peek(), expected) {
            return None;
        }
        words.next();
    }
    let mut named = None;
    for _ in 0..8 {
        let word = words.next()?;
        if word.eq_ignore_ascii_case("tag") {
            named = words.next();
            break;
        }
        if version_tag(tag_token(word)) {
            named = Some(word);
            break;
        }
        if !word
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
        {
            return None;
        }
    }
    let named = named?;
    let release = tag_token(named);
    if !valid_release_tag(release) {
        return None;
    }
    let mut tags = vec![release.to_owned()];
    if named.ends_with(['.', '!']) || words.peek().is_none() {
        return Some(tags);
    }
    if is(words.peek(), "covering") {
        for expected in ["covering", "what", "changed"] {
            if !is(words.peek(), expected) {
                return None;
            }
            words.next();
        }
    }
    if !is(words.peek(), "since") {
        return None;
    }
    words.next();
    let explicit_tag = is(words.peek(), "tag");
    if explicit_tag {
        words.next();
    }
    let previous = words.next()?;
    let tag = tag_token(previous);
    if !valid_release_tag(tag)
        || (!explicit_tag
            && !previous.trim_start_matches('`').starts_with("refs/tags/")
            && !version_tag(tag))
        || !(previous.ends_with(['.', '!']) || words.peek().is_none())
    {
        return None;
    }
    tags.push(tag.to_owned());
    Some(tags)
}

fn error_code(word: &str) -> bool {
    let digits = word.trim_start_matches(|c: char| c.is_ascii_uppercase());
    ["E", "CS", "MSB", "NETSDK", "NU", "TS", "HTTP", "ORA"]
        .iter()
        .any(|prefix| word.strip_prefix(prefix) == Some(digits))
        && (2..=6).contains(&digits.len())
        && digits.bytes().all(|b| b.is_ascii_digit())
        || word
            .strip_prefix("0x")
            .is_some_and(|s| s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Recognize one positive leading request with one explicit launch slot. Keeping this grammar
/// narrow prevents quoted examples, comparisons and a second launch from becoming an instruction.
fn configuration_label(file: &str) -> Option<&str> {
    let label = file.strip_prefix("compose.")?.strip_suffix(".yaml")?;
    configuration_slug(label).then_some(label)
}

fn configuration_slug(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 48
        && !matches!(label, "this" | "that" | "any" | "all" | "unknown" | "same")
        && label.as_bytes()[0].is_ascii_lowercase()
        && label
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn configuration_request(lower: &str, legacy: bool) -> Option<String> {
    let lower = lower.trim();
    let lower = lower
        .strip_suffix(". tell me which assignment is in effect and where i would edit it.")
        .unwrap_or(lower);
    let lower = lower.trim_end_matches(['.', '!']);
    let words: Vec<_> = lower.split_whitespace().collect();
    let words = words.strip_prefix(&["please"]).unwrap_or(&words);
    let words = words
        .strip_prefix(&["i", "need", "to"])
        .or_else(|| words.strip_prefix(&["i", "want", "to"]))
        .unwrap_or(words);
    let (verb, words) = words.split_first()?;
    if !matches!(*verb, "change" | "edit" | "update") {
        return None;
    }
    let (key, words) = words
        .strip_prefix(&["what"])
        .unwrap_or(words)
        .split_first()?;
    if !matches!(
        code_literal(key),
        "knowledge:allowlocalhttp" | "knowledge__allowlocalhttp"
    ) {
        return None;
    }
    let (preposition, words) = words.strip_prefix(&["is"]).unwrap_or(words).split_first()?;
    if !matches!(*preposition, "for" | "in") {
        return None;
    }
    let words = words.strip_prefix(&["the"]).unwrap_or(words);
    let words = words
        .strip_prefix(&["documented"])
        .or_else(|| words.strip_prefix(&["named"]))
        .unwrap_or(words);
    let words = words.strip_prefix(&["compose"]).unwrap_or(words);
    let (name, tail) = words.split_first()?;
    let requested = code_literal(name);
    let file = requested.rsplit('/').next()?;
    let explicit_file = configuration_label(file).is_some();
    if requested != file {
        let parent = requested.strip_suffix(file)?.strip_suffix('/')?;
        if (legacy && parent != "deploy") || parent.split('/').any(|part| !configuration_slug(part))
        {
            return None;
        }
    }
    let tail = tail.strip_prefix(&["compose"]).unwrap_or(tail);
    if !matches!(tail, ["launch" | "profile" | "deployment"]) && !(tail.is_empty() && explicit_file)
    {
        return None;
    }
    let label = if explicit_file {
        configuration_label(file)?
    } else {
        requested
    };
    if !configuration_slug(label) {
        return None;
    }
    // Preserve the baseline projection for the setting's own launch and
    // the private profile. The switched detector accepts other literal names.
    let (section, _) = CONFIGURATION_KEY.split_once("__")?;
    if legacy && !label.eq_ignore_ascii_case(section) && label != "private" {
        return None;
    }
    Some(format!("compose.{label}.yaml"))
}

/// Recognize one leading, positive request to check existing prose against its source. Negations,
/// a quoted opening and any other leading verb are not requests.
fn fact_check_request(lower: &str) -> bool {
    let lower = lower.trim();
    if lower.starts_with(['"', '\'', '`', '“', '‘']) {
        return false;
    }
    let words: Vec<&str> = lower
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| ",.;:!?()".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|w| {
        matches!(
            *w,
            "not" | "don't" | "dont" | "never" | "without" | "no" | "avoid" | "skip" | "instead"
        )
    }) {
        return false;
    }
    let rest = words.strip_prefix(&["please"]).unwrap_or(&words);
    let rest = rest
        .strip_prefix(&["i", "need", "to"])
        .or_else(|| rest.strip_prefix(&["i", "want", "to"]))
        .unwrap_or(rest);
    let has = |word: &str| rest.contains(&word);
    let tail = rest.join(" ");
    let document = rest.iter().any(|word| {
        let word = code_literal(word);
        matches!(
            word,
            "configuration" | "document" | "guide" | "readme" | "docs"
        ) || [".md", ".mdx"]
            .iter()
            .any(|extension| word.ends_with(extension))
    });
    let current_source = has("source") || has("code");
    let competing_request = sentences(lower).into_iter().skip(1).any(|clause| {
        let words: Vec<_> = clause.split_whitespace().collect();
        let words = words.strip_prefix(&["please"]).unwrap_or(&words);
        matches!(words, ["route" | "assign", ..])
    });
    if competing_request {
        return false;
    }
    match rest {
        ["fact-check", ..] | ["fact", "check", ..] => document || current_source,
        ["check", "whether" | "if", ..] => (has("match") || has("matches")) && current_source,
        ["review" | "audit" | "verify" | "check", ..] => {
            document
                && (tail.contains(" for accuracy")
                    || tail.contains(" for factual accuracy")
                    || tail.contains(" for correctness"))
        }
        _ => false,
    }
}

/// Recognize one leading, positive request to review a design proposal, ADR or RFC: "review" (or
/// "critique") followed by only determiners and design words, then the proposal noun. Negations,
/// a quoted opening and any other shape are not requests.
fn proposal_review_request(lower: &str) -> bool {
    let lower = lower.trim();
    if lower.starts_with(['"', '\'', '`', '“', '‘']) {
        return false;
    }
    // Only the opening request counts; the proposal text that follows may use any words.
    let opening = lower.split(['.', '?', '!', '\n', ':']).next().unwrap_or("");
    let words: Vec<&str> = opening
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| ",;()".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|w| {
        matches!(
            *w,
            "not" | "don't" | "dont" | "never" | "without" | "no" | "avoid" | "skip" | "instead"
        )
    }) {
        return false;
    }
    let mut rest: &[&str] = &words;
    for polite in [
        &["please"][..],
        &["can", "you"],
        &["could", "you"],
        &["i", "need", "you", "to"],
        &["i", "want", "you", "to"],
        &["i", "need", "to"],
        &["i", "want", "to"],
    ] {
        if let Some(tail) = rest.strip_prefix(polite) {
            rest = tail;
        }
    }
    let Some(("review" | "critique", object)) = rest.split_first().map(|(v, o)| (*v, o)) else {
        return false;
    };
    let object: Vec<&str> = object
        .iter()
        .copied()
        .skip_while(|w| {
            matches!(
                *w,
                "this"
                    | "the"
                    | "my"
                    | "our"
                    | "a"
                    | "an"
                    | "new"
                    | "draft"
                    | "following"
                    | "design"
                    | "architecture"
                    | "architectural"
                    | "technical"
                    | "decision"
            )
        })
        .collect();
    matches!(
        object.first(),
        Some(&("proposal" | "proposals" | "adr" | "rfc"))
    ) && object.get(1).is_none_or(|w| {
        matches!(
            *w,
            "for" | "and" | "before" | "so" | "to" | "against" | "below" | "above" | "here"
        )
    })
}

/// Recognize one leading, positive request to shorten or reword named prose: an editing verb, then
/// a Markdown file or a prose noun in the same opening sentence. Negations, a quoted opening and
/// any other shape are not requests (decision A31).
/// Direct figures with a percent or ratio unit, such as `13–47%` or `14×`.
fn unit_figures(lower: &str) -> usize {
    let chars: Vec<char> = lower.chars().collect();
    chars
        .iter()
        .enumerate()
        .filter(|(at, c)| {
            c.is_ascii_digit()
                && match chars.get(at + 1) {
                    Some('%' | '\u{d7}') => true,
                    Some('x') => !chars.get(at + 2).is_some_and(|n| n.is_alphanumeric()),
                    _ => false,
                }
        })
        .count()
}

/// A38: an opening `reconcile ...` or `explain the discrepancy`, or a direct question that asks
/// where reported figures come from, why they differ or which one to use, with at least two
/// percent or ratio figures in the direct request. Reported and quoted text is opaque here.
fn reconcile_request(keywords: &str, leading: &str) -> bool {
    let lead = leading.to_ascii_lowercase();
    let words: Vec<&str> = lead
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let mut rest: &[&str] = &words;
    for polite in [&["please"][..], &["can", "you"], &["could", "you"]] {
        if let Some(tail) = rest.strip_prefix(polite) {
            rest = tail;
        }
    }
    match rest {
        ["reconcile", _, ..] => return true,
        ["explain", tail @ ..]
            if tail
                .iter()
                .take(3)
                .any(|w| matches!(*w, "discrepancy" | "mismatch")) =>
        {
            return true;
        }
        _ => {}
    }
    let lower = keywords.to_ascii_lowercase();
    if unit_figures(&lower) < 2 {
        return false;
    }
    let mut start = 0;
    for (at, c) in lower.char_indices() {
        if !matches!(c, '.' | '?' | '!' | ';' | '\n') {
            continue;
        }
        let clause = &lower[start..at];
        start = at + c.len_utf8();
        if c == '?'
            && !clause.contains("airk-opaque-request-text")
            && [
                "come from",
                "comes from",
                "differ",
                "disagree",
                "which figure",
                "which number",
                "which value",
            ]
            .iter()
            .any(|ask| clause.contains(ask))
        {
            return true;
        }
    }
    false
}

/// Recognize one leading, positive request to review how data is handled: a review verb, then a
/// data-handling cue in the same opening sentence. Negations are not requests (A37).
fn data_handling_request(lower: &str) -> bool {
    let opening = lower
        .trim()
        .split(['?', '!', '\n'])
        .next()
        .unwrap_or("")
        .split(". ")
        .next()
        .unwrap_or("");
    let words: Vec<&str> = opening
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| ",;:()'\"".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|w| {
        matches!(
            *w,
            "not" | "don't" | "dont" | "never" | "without" | "no" | "avoid" | "skip" | "instead"
        )
    }) {
        return false;
    }
    let mut rest: &[&str] = &words;
    for polite in [
        &["please"][..],
        &["can", "you"],
        &["could", "you"],
        &["i", "need", "you", "to"],
        &["i", "want", "you", "to"],
        &["i", "need", "to"],
        &["i", "want", "to"],
    ] {
        if let Some(tail) = rest.strip_prefix(polite) {
            rest = tail;
        }
    }
    let Some((verb, object)) = rest.split_first() else {
        return false;
    };
    matches!(
        *verb,
        "review" | "check" | "verify" | "audit" | "trace" | "confirm" | "assess"
    ) && object.iter().any(|w| {
        matches!(
            *w,
            "redact"
                | "redacted"
                | "redaction"
                | "redactions"
                | "masked"
                | "masking"
                | "retention"
                | "retained"
                | "retains"
                | "erasure"
                | "erased"
                | "purge"
                | "purged"
                | "privacy"
                | "pii"
                | "logged"
                | "logging"
                | "leak"
                | "leaks"
                | "leaked"
                | "stored"
                | "persisted"
                | "sink"
                | "sinks"
                | "data-handling"
                | "handled"
                | "handling"
        )
    })
}

/// The one field a data-handling review names: the single `Type.field`, else the single bare
/// snake_case field. A bare name may repeat the qualified field; any second distinct field, or
/// two qualified names, selects nothing (A37).
fn data_handling_selector(identifiers: &[String]) -> Option<String> {
    let qualified: Vec<&String> = identifiers
        .iter()
        .filter(|name| qualified_field(name))
        .collect();
    let bare: Vec<&String> = identifiers.iter().filter(|name| field_name(name)).collect();
    let fields: std::collections::BTreeSet<&str> = qualified
        .iter()
        .filter_map(|name| name.split_once('.').map(|(_, field)| field))
        .chain(bare.iter().map(|name| name.as_str()))
        .collect();
    if fields.len() != 1 {
        return None;
    }
    match (qualified.as_slice(), bare.as_slice()) {
        ([one], _) => Some((*one).clone()),
        ([], [one, ..]) => Some((*one).clone()),
        _ => None,
    }
}

/// `Type.field`: a capitalized type name, one dot and a snake_case field.
fn qualified_field(name: &str) -> bool {
    name.split_once('.').is_some_and(|(ty, field)| {
        ty.len() <= 64
            && ty.starts_with(|c: char| c.is_ascii_uppercase())
            && ty.bytes().all(|b| b.is_ascii_alphanumeric())
            && field_word(field)
            && !secret_marker(ty)
    })
}

/// A snake_case field name with at least one underscore, so a plain word is not a field.
fn field_name(name: &str) -> bool {
    name.contains('_') && field_word(name)
}

fn field_word(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !secret_marker(name)
}

/// A53: a direct clause that opens with a request verb (after `please`, `can you` and similar)
/// and names decisions, action items, minutes or follow-ups as what to produce. `10 minutes` is a
/// duration, not minutes. A68 excludes negated, reported and quoted clauses.
fn decision_summary_request(keywords: &str) -> bool {
    const VERBS: &[&str] = &[
        "summarize",
        "summarise",
        "list",
        "draft",
        "compile",
        "record",
        "capture",
        "prepare",
        "extract",
        "write",
        "pull",
        "sum",
    ];
    cue::has_request_cue_matching(keywords, VERBS, |verb, words| {
        let object = match (verb, words) {
            ("write" | "sum", ["up", object @ ..]) | ("pull", ["out", object @ ..]) => object,
            ("write" | "pull" | "sum", _) => return false,
            _ => words,
        };
        object.iter().enumerate().any(|(at, word)| {
            let duration = at
                .checked_sub(1)
                .map(|before| object[before])
                .is_some_and(|w| {
                    w.bytes().all(|byte| byte.is_ascii_digit())
                        || matches!(
                            w,
                            "few"
                                | "several"
                                | "many"
                                | "some"
                                | "ten"
                                | "five"
                                | "twenty"
                                | "thirty"
                        )
                });
            matches!(*word, "decisions" | "follow-ups" | "followups")
                || (*word == "minutes" && !duration)
                || (matches!(*word, "action" | "actions")
                    && matches!(object.get(at + 1), Some(&"items" | &"item")))
        })
    })
}

fn audience_code(code: &str) -> bool {
    matches!(code, "no-cloud-account" | "no-gpu" | "linux")
        || code
            .strip_prefix("minutes-")
            .and_then(|n| n.parse::<u32>().ok())
            .is_some_and(|n| (1..=600).contains(&n) && !code.ends_with("-0"))
}

/// A61: a direct request to prepare, plan, pick, run or teach a demo, workshop, lab or tutorial
/// that states at least one closed audience constraint: no cloud account, no GPU, Linux machines
/// or a length in minutes. Reported and quoted text is opaque here.
fn demo_request(keywords: &str) -> Option<Vec<String>> {
    let lower = keywords.to_ascii_lowercase();
    for clause in lower.split(['.', '?', '!', ';', '\n']) {
        if clause.contains("airk-opaque-request-text") {
            continue;
        }
        let words: Vec<&str> = clause
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')'))
            .filter(|w| !w.is_empty())
            .collect();
        let mut request = words.as_slice();
        for prefix in [
            &["please"][..],
            &["can", "you"],
            &["could", "you"],
            &["please"],
        ] {
            if let Some(rest) = request.strip_prefix(prefix) {
                request = rest;
            }
        }
        let [
            "prepare" | "plan" | "build" | "design" | "draft" | "pick" | "choose" | "create"
            | "run" | "give" | "teach" | "host",
            rest @ ..,
        ] = request
        else {
            continue;
        };
        let rest = match rest {
            ["a" | "an" | "the", rest @ ..] => rest,
            rest => rest,
        };
        let object = rest.iter().skip_while(|word| {
            matches!(**word, "brief" | "short" | "hands-on" | "linux")
                || word
                    .strip_suffix("-minute")
                    .is_some_and(|n| n.parse::<u32>().is_ok())
        });
        if !object.take(1).any(|word| {
            matches!(
                *word,
                "demo"
                    | "demonstration"
                    | "workshop"
                    | "training"
                    | "lab"
                    | "tutorial"
                    | "walkthrough"
            )
        }) || words.iter().any(|word| {
            matches!(
                *word,
                "not" | "don't" | "dont" | "never" | "lacks" | "unless" | "instead"
            )
        }) {
            continue;
        }

        let mut codes = Vec::new();
        for (at, w) in words.iter().enumerate() {
            let before = |n: usize| at.checked_sub(n).map(|i| words[i]);
            let modifier = |n: usize| {
                matches!(before(n), Some("no" | "without"))
                    || (matches!(before(n), Some("a" | "an")) && before(n + 1) == Some("without"))
            };
            let code = match *w {
                "account" | "accounts" if before(1) == Some("cloud") && modifier(2) => {
                    Some("no-cloud-account".to_owned())
                }
                "gpu" | "gpus" if modifier(1) => Some("no-gpu".to_owned()),
                "linux" if matches!(before(1), Some("for" | "on" | "a" | "the")) => {
                    Some("linux".to_owned())
                }
                _ => w
                    .strip_suffix("-minute")
                    .or_else(|| w.strip_suffix("-minutes"))
                    .or_else(|| {
                        matches!(words.get(at + 1), Some(&"minute" | &"minutes")).then_some(*w)
                    })
                    .filter(|n| n.parse::<u32>().is_ok())
                    .map(|n| format!("minutes-{}", n.trim_start_matches('0'))),
            };
            if let Some(code) = code.filter(|c| audience_code(c))
                && !codes.contains(&code)
            {
                codes.push(code);
            }
        }
        if !codes.is_empty() {
            return Some(codes);
        }
    }
    None
}

/// A plain decimal: digits with at most one point, at most 12 characters.
fn measure_number(value: &str) -> bool {
    (1..=12).contains(&value.len())
        && value.starts_with(|c: char| c.is_ascii_digit())
        && value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && value.bytes().filter(|&b| b == b'.').count() <= 1
        && !value.ends_with('.')
}

/// A number or dotted version from the prompt's context, such as `8`, `2024` or `6.0.1`.
fn measure_term(value: &str) -> bool {
    (1..=12).contains(&value.len())
        && value.starts_with(|c: char| c.is_ascii_digit())
        && value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && !value.ends_with('.')
        && !value.contains("..")
}

/// A backticked plain name that selects a table row.
fn measure_row(value: &str) -> bool {
    (1..=48).contains(&value.len())
        && value.starts_with(|c: char| c.is_ascii_alphabetic())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !secret_marker(value)
}

/// The closed unit codes a measured value may carry.
const MEASURE_UNITS: [&str; 8] = ["ns", "us", "ms", "s", "pct", "b", "kb", "mb"];

/// A unit word after a prompt number, as its closed code.
fn measure_unit(word: &str) -> Option<&'static str> {
    Some(
        match word.trim_end_matches([',', '.', ';', ')', '?', '!']) {
            "ns" | "nanoseconds" => "ns",
            "\u{b5}s" | "\u{3bc}s" | "us" | "microseconds" => "us",
            "ms" | "milliseconds" => "ms",
            "s" | "sec" | "seconds" => "s",
            "%" => "pct",
            "b" | "bytes" => "b",
            "kb" | "kib" => "kb",
            "mb" | "mib" => "mb",
            _ => return None,
        },
    )
}

/// `row:<number><unit>:<number><unit>`.
fn measure_pair(item: &str) -> Option<MeasurePair> {
    let mut parts = item.split(':');
    let (row, first, second) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || !measure_row(row) {
        return None;
    }
    let value = |text: &str| -> Option<(String, String)> {
        let unit = MEASURE_UNITS
            .iter()
            .filter(|unit| text.ends_with(*unit))
            .max_by_key(|unit| unit.len())?;
        let number = &text[..text.len() - unit.len()];
        measure_number(number).then(|| (number.to_owned(), (*unit).to_owned()))
    };
    Some(MeasurePair {
        row: row.to_owned(),
        values: [value(first)?, value(second)?],
    })
}

/// Whether one sentence asks (`did`, `does`, `is`, `has`, `how`, `why`, `what`, ending in `?`) or
/// directs (`explain`, `compare`, `check`, `assess`, `review`, `quantify`) about a regression, a
/// speed change or a benchmark.
fn benchmark_question(lower: &str) -> bool {
    let lower = lower.replace('’', "'");
    if lower.contains("don't") || lower.contains("do not") || lower.contains("never") {
        return false;
    }
    let mut sentence = String::new();
    let mut asked = false;
    for ch in lower.chars().chain(std::iter::once('\n')) {
        let end = matches!(ch, '?' | '!' | '\n') || (ch == ' ' && sentence.ends_with('.'));
        if !end {
            sentence.push(ch);
            continue;
        }
        let words: Vec<&str> = sentence
            .split_whitespace()
            .map(|w| w.trim_matches(|c: char| ",;:()'\"".contains(c)))
            .filter(|w| !w.is_empty())
            .collect();
        let rest = words.strip_prefix(&["please"]).unwrap_or(&words);
        if rest
            .iter()
            .any(|word| matches!(*word, "not" | "no" | "without" | "instead" | "dont"))
        {
            sentence.clear();
            continue;
        }
        let question = ch == '?'
            && rest.first().is_some_and(|w| {
                matches!(*w, "did" | "does" | "is" | "has" | "how" | "why" | "what")
            });
        let directive = rest.first().is_some_and(|w| {
            matches!(
                *w,
                "explain" | "compare" | "check" | "assess" | "review" | "quantify"
            )
        });
        let cue = rest.iter().any(|w| {
            w.starts_with("regress")
                || w.starts_with("benchmark")
                || w.starts_with("slow")
                || w.starts_with("fast")
                || matches!(*w, "per-call" | "latency" | "throughput" | "overhead")
        });
        asked |= (question || directive) && cue;
        sentence.clear();
    }
    asked
}

/// The packed pairs and context numbers of an explicit benchmark question. Each value carries
/// its unit; consecutive values under the latest backticked row form one pair. A value without
/// a row, an unpaired value or more than two pairs names nothing.
fn benchmark_request(selectors: &str, lower: &str) -> Option<Vec<String>> {
    if !benchmark_question(lower) {
        return None;
    }
    let tokens: Vec<&str> = selectors.split_whitespace().collect();
    let mut row: Option<&str> = None;
    let mut pending: Vec<(String, String, String)> = Vec::new();
    let mut terms: Vec<String> = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        if let Some(name) = token
            .trim_end_matches([',', '.', ';', '?', '!', ')'])
            .strip_prefix('`')
            .and_then(|t| t.strip_suffix('`'))
        {
            row = measure_row(name).then_some(name);
            continue;
        }
        let number = token
            .trim_start_matches(['(', '~'])
            .trim_end_matches([',', ';', ')', '?', '!', ':'])
            .trim_end_matches('.');
        let unit = tokens
            .get(i + 1)
            .and_then(|next| measure_unit(&next.to_lowercase()));
        if let Some(unit) = unit
            && number.starts_with(|c: char| c.is_ascii_digit())
        {
            if !measure_number(number) {
                return None;
            }
            pending.push((row?.to_owned(), number.to_owned(), unit.to_owned()));
        } else if measure_term(number) && !terms.iter().any(|term| term == number) {
            terms.push(number.to_owned());
        }
    }
    if pending.is_empty()
        || !pending.len().is_multiple_of(2)
        || pending.len() > 2 * MAX_MEASURE_PAIRS
    {
        return None;
    }
    let mut pairs = Vec::new();
    for pair in pending.chunks(2) {
        if pair[0].0 != pair[1].0 {
            return None;
        }
        pairs.push(format!(
            "{}:{}{}:{}{}",
            pair[0].0, pair[0].1, pair[0].2, pair[1].1, pair[1].2
        ));
    }
    let values: Vec<&String> = pending.iter().map(|(_, number, _)| number).collect();
    terms.retain(|t| !values.contains(&t));
    terms.truncate(MAX_MEASURE_TERMS);
    let mut packed = vec![format!("{MEASURE_PAIRS}{}", pairs.join(","))];
    if !terms.is_empty() {
        packed.push(format!("{MEASURE_TERMS}{}", terms.join(",")));
    }
    Some(packed)
}

/// A44: a direct clause that opens with a request verb (after `please`, `can you` and similar) and
/// asks for a QA, test, acceptance or coverage matrix. Reported and quoted clauses are opaque.
fn test_matrix_request(keywords: &str) -> bool {
    const VERBS: &[&str] = &[
        "design", "draft", "build", "create", "write", "prepare", "plan", "propose", "outline",
    ];
    cue::has_request_cue_matching(keywords, VERBS, |_, object| {
        object.iter().take(6).enumerate().any(|(at, word)| {
            // The matrix itself is the deliverable; a matrix export endpoint is an
            // implementation request.
            *word == "matrix"
                && at > 0
                && matches!(
                    object[at - 1],
                    "qa" | "test" | "testing" | "acceptance" | "coverage"
                )
                && object
                    .get(at + 1)
                    .is_none_or(|next| matches!(*next, "of" | "covering" | "that" | "which" | "so"))
        })
    })
}

/// Recognize one positive request to synthesize or weigh research (A50): in one sentence with no
/// negation, a synthesis verb followed within six words by a research noun, or `how strong`
/// followed within four words by an evidence noun. A quoted opening is not a request.
fn research_request(lower: &str) -> bool {
    let noun = |w: &&str| {
        matches!(
            *w,
            "research" | "evidence" | "sources" | "studies" | "literature" | "findings" | "papers"
        )
    };
    lower.split(['.', '?', '!', ';', '\n']).any(|clause| {
        if clause.contains("n't") || clause.contains("n\u{2019}t") {
            return false;
        }
        let words: Vec<&str> = clause
            .split_whitespace()
            .map(|word| word.trim_end_matches([',', ':']))
            .collect();
        if words.iter().any(|word| {
            matches!(
                *word,
                "not" | "dont" | "never" | "without" | "instead" | "no"
            )
        }) {
            return false;
        }
        let mut words = words.as_slice();
        for prefix in [&["can", "you"][..], &["could", "you"], &["please"]] {
            if let Some(tail) = words.strip_prefix(prefix) {
                words = tail;
            }
        }
        match words {
            ["how", "strong", rest @ ..] => rest.iter().take(4).any(noun),
            [
                "synthesize" | "synthesise" | "summarize" | "summarise" | "reconcile" | "compare"
                | "evaluate" | "assess" | "weigh",
                rest @ ..,
            ] => rest.iter().take(6).any(noun),
            _ => false,
        }
    })
}

/// Recognize an explicit request to reconstruct an incident timeline (A58): one direct clause that
/// starts (after `please`, `can you` or `could you`) with `build`, `construct`, `reconstruct`,
/// `create`, `draft`, `produce`, `write` or `make`, names a timeline or chronology, and names
/// incident evidence (an incident, outage, failure, postmortem, logs or events, or what happened).
/// A user-interface timeline or any negation is not a request.
fn timeline_request(lower: &str) -> bool {
    let lower = lower.replace('’', "'");
    if lower.contains("don't") || lower.contains("do not") || lower.contains("never") {
        return false;
    }
    lower.split(['.', '?', '!', '\n', ';']).any(|sentence| {
        let words: Vec<&str> = sentence
            .split_whitespace()
            .map(|w| w.trim_matches(|c: char| ",:()'\"".contains(c)))
            .filter(|w| !w.is_empty())
            .collect();
        let mut rest: &[&str] = &words;
        for polite in [&["please"][..], &["can", "you"], &["could", "you"]] {
            if let Some(tail) = rest.strip_prefix(polite) {
                rest = tail;
            }
        }
        let verb = rest.first().is_some_and(|verb| {
            matches!(
                *verb,
                "build"
                    | "construct"
                    | "reconstruct"
                    | "create"
                    | "draft"
                    | "produce"
                    | "write"
                    | "make"
            )
        });
        let named = rest
            .iter()
            .any(|w| matches!(*w, "timeline" | "timelines" | "chronology"));
        let evidence = rest.iter().any(|w| {
            matches!(
                *w,
                "incident"
                    | "incidents"
                    | "outage"
                    | "outages"
                    | "failure"
                    | "failures"
                    | "postmortem"
                    | "post-mortem"
                    | "logs"
                    | "log"
                    | "events"
                    | "happened"
            )
        });
        let interface = rest.iter().any(|w| {
            matches!(
                *w,
                "widget" | "component" | "ui" | "view" | "page" | "react" | "chart" | "css"
            )
        });
        verb && named
            && evidence
            && !interface
            && !rest
                .iter()
                .any(|word| matches!(*word, "not" | "no" | "without" | "instead" | "dont"))
    })
}

fn prose_edit_request(clause: &str) -> bool {
    const OBJECTS: &[&str] = &[
        "wording",
        "paragraph",
        "paragraphs",
        "section",
        "clause",
        "sentence",
        "sentences",
        "prose",
        "text",
        "passage",
        "docs",
        "documentation",
        "readme",
        "it",
    ];
    const EDIT: &[&str] = &[
        "tighten",
        "shorten",
        "condense",
        "simplify",
        "reword",
        "rephrase",
        "trim",
        "streamline",
    ];
    const GOALS: &[&str] = &["shorter", "clearer", "simpler", "tighter", "concise"];
    let has = |verbs, objects| cue::has_request_cue(clause, verbs, objects);
    let has_object = |verbs: &[&str]| {
        cue::has_request_cue(clause, verbs, OBJECTS)
            || clause.split_ascii_whitespace().any(|token| {
                let operand = token.trim_end_matches(['.', ',', '!', '?']);
                let path = operand
                    .strip_prefix('\x60')
                    .and_then(|name| name.strip_suffix('\x60'))
                    .unwrap_or(operand);
                if !(path.ends_with(".md") || path.ends_with(".markdown"))
                    || !valid_history_path(path)
                {
                    return false;
                }
                let start = token.as_ptr().addr() - clause.as_ptr().addr();
                let prefix = &clause[..start];
                prefix
                    .split_ascii_whitespace()
                    .next_back()
                    .is_some_and(|last| verbs.iter().any(|verb| last.eq_ignore_ascii_case(verb)))
                    && cue::has_request_cue_matching(prefix, verbs, |_, object| object.is_empty())
                    && cue::has_request_cue_matching(clause, verbs, |_, _| true)
            })
    };
    let rewrite_goal = || {
        let Some(view) = request::RequestView::new(clause) else {
            return false;
        };
        let lower = view.keywords().to_ascii_lowercase();
        let first = lower.split([',', ';', ':', '—', '–']).next().unwrap_or("");
        let words: Vec<_> = first
            .split_ascii_whitespace()
            .map(|word| word.trim_end_matches(['.', '?', '!']))
            .take_while(|word| !matches!(*word, "and" | "or" | "but" | "then" | "before" | "after"))
            .collect();
        words
            .windows(3)
            .any(|part| part[0] == "to" && part[1] == "be" && GOALS.contains(&part[2]))
    };
    has_object(EDIT)
        || has_object(&["rewrite"]) && (has(&["rewrite"], &["wording"]) || rewrite_goal())
        || has(&["make"], OBJECTS) && has(&["make"], GOALS)
}

/// An opening "audit ..." request for a requirement, policy or inventory, with no negation. A
/// policy or licence is audited only "against" something; the stronger nouns need no such word.
fn requirement_audit_request(lower: &str) -> bool {
    let lower = lower.trim();
    if lower.starts_with(['"', '\'', '`', '“', '‘']) {
        return false;
    }
    let opening = lower.split(['.', '?', '!', '\n', ':']).next().unwrap_or("");
    let words: Vec<&str> = opening
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| ",;()".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|w| {
        matches!(
            *w,
            "not" | "don't" | "dont" | "never" | "without" | "no" | "avoid" | "skip" | "instead"
        )
    }) {
        return false;
    }
    let mut rest: &[&str] = &words;
    for polite in [
        &["please"][..],
        &["can", "you"],
        &["could", "you"],
        &["i", "need", "you", "to"],
        &["i", "want", "you", "to"],
        &["i", "need", "to"],
        &["i", "want", "to"],
    ] {
        if let Some(tail) = rest.strip_prefix(polite) {
            rest = tail;
        }
    }
    let Some((&"audit", object)) = rest.split_first() else {
        return false;
    };
    let has = |set: &[&str]| object.iter().any(|w| set.contains(w));
    has(&[
        "inventory",
        "obligation",
        "obligations",
        "requirement",
        "requirements",
        "compliance",
        "conformance",
        "conforms",
        "complies",
        "exceptions",
    ]) || (has(&["against"])
        && has(&[
            "policy", "policies", "licence", "licences", "license", "licenses", "standard",
        ]))
}

/// The object cues of an audit request for the shared same-clause cue check. "against" stands
/// for an "against <policy>" object, whose noun can follow a coordination.
const AUDIT_OBJECT_CUES: &[&str] = &[
    "inventory",
    "obligation",
    "obligations",
    "requirement",
    "requirements",
    "compliance",
    "conformance",
    "conforms",
    "complies",
    "exceptions",
    "against",
];

/// A sentence that opens with "plan" and names a plan object, with no negation. Unlike the other
/// requests it may follow a sentence of context, because a plan request states its situation first.
fn plan_implementation_request(lower: &str) -> bool {
    lower
        .split(['.', '?', '!', '\n', ':', ';'])
        .any(|sentence| {
            let sentence = sentence.trim();
            if sentence.contains("n't") || sentence.contains("n\u{2019}t") {
                return false;
            }
            if sentence.starts_with(['"', '\'', '`', '\u{201c}', '\u{2018}']) {
                return false;
            }
            let words: Vec<&str> = sentence
                .split_whitespace()
                .map(|w| w.trim_matches(|c: char| ",;()".contains(c)))
                .filter(|w| !w.is_empty())
                .collect();
            if words.iter().any(|w| {
                matches!(
                    *w,
                    "not"
                        | "don't"
                        | "dont"
                        | "never"
                        | "without"
                        | "no"
                        | "avoid"
                        | "skip"
                        | "instead"
                )
            }) {
                return false;
            }
            let mut rest: &[&str] = &words;
            for polite in [
                &["please"][..],
                &["can", "you"],
                &["could", "you"],
                &["i", "need", "you", "to"],
            ] {
                if let Some(tail) = rest.strip_prefix(polite) {
                    rest = tail;
                }
            }
            let Some((&"plan", object)) = rest.split_first() else {
                return false;
            };
            object.iter().take(8).any(|w| {
                matches!(
                    *w,
                    "step"
                        | "steps"
                        | "implementation"
                        | "rollout"
                        | "transfer"
                        | "migration"
                        | "roadmap"
                        | "work"
                        | "milestone"
                        | "phase"
                )
            })
        })
}

/// An opening "review/check/verify ... against <requirement>" request, with no negation. The
/// requirement is a noun of the closed set after "against"; a bare "review the change" is a code
/// review, and "review the requirement document" is not a review against anything.
/// A dotted product version with two or three numeric parts of at most four digits.
fn rollout_version(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    (2..=3).contains(&parts.len())
        && parts
            .iter()
            .all(|p| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Words before a dotted number that make it a section, figure or other operand, not a version.
const OPERAND_BEFORE: [&str; 13] = [
    "section",
    "sections",
    "chapter",
    "step",
    "page",
    "figure",
    "fig",
    "table",
    "item",
    "clause",
    "appendix",
    "paragraph",
    "line",
];
/// Units after a dotted number that make it a quantity, not a version.
const OPERAND_AFTER: [&str; 28] = [
    "hours", "hour", "hrs", "h", "minutes", "minute", "min", "mins", "seconds", "second", "s",
    "ms", "days", "day", "weeks", "week", "months", "gb", "mb", "kb", "gib", "mib", "percent", "%",
    "x", "times", "points", "cores",
];

/// The distinct product versions a request names, in order. A dotted number next to a section
/// word or a unit is an operand, and any operand empties the list so no review is installed.
fn request_versions(lower: &str) -> Vec<String> {
    let words: Vec<&str> = lower
        .split(|c: char| c.is_whitespace() || ",;:()[]`\"'!?".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    let mut found: Vec<String> = Vec::new();
    for (index, raw) in words.iter().enumerate() {
        let word = raw.trim_end_matches('.').trim_end_matches('%');
        let word = word.strip_prefix('§').unwrap_or(word);
        let word = word.strip_prefix('v').unwrap_or(word);
        if !rollout_version(word) {
            continue;
        }
        let before = index.checked_sub(1).map(|i| words[i].trim_end_matches('.'));
        let after = words.get(index + 1).map(|w| w.trim_end_matches('.'));
        if raw.starts_with('§')
            || raw.trim_end_matches('.').ends_with('%')
            || before.is_some_and(|w| OPERAND_BEFORE.contains(&w))
            || after.is_some_and(|w| OPERAND_AFTER.contains(&w))
        {
            return Vec::new();
        }
        if !found.iter().any(|v| v == word) {
            found.push(word.to_owned());
        }
    }
    found
}

/// One direct sentence that starts with a review verb and names rollout or compatibility, in a
/// request that names exactly two product versions (A67). Negated sentences are not requests;
/// quoted and reported words never reach this detector (A64).
fn rollout_request(lower: &str) -> Option<[String; 2]> {
    let lower = lower.replace(['’', '‘'], "'");
    let [first, second] = request_versions(&lower).try_into().ok()?;
    let requested = lower
        .split(['?', '!', ';', '\n'])
        .flat_map(|part| part.split(". "))
        .any(|sentence| {
            let words: Vec<&str> = sentence
                .split_whitespace()
                .map(|w| {
                    w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '\'')
                })
                .filter(|w| !w.is_empty())
                .collect();
            if words.iter().any(|w| {
                matches!(
                    *w,
                    "not" | "don't" | "dont" | "never" | "without" | "no" | "skip" | "avoid"
                )
            }) {
                return false;
            }
            let words = words.strip_prefix(&["please"]).unwrap_or(&words);
            let words = words.strip_prefix(&["can", "you"]).unwrap_or(words);
            let words = words.strip_prefix(&["could", "you"]).unwrap_or(words);
            let verb = words.first().is_some_and(|w| {
                matches!(*w, "review" | "check" | "assess" | "audit" | "evaluate")
            });
            let cue = words.iter().any(|w| {
                matches!(
                    *w,
                    "rollout"
                        | "roll-out"
                        | "rolling"
                        | "compatibility"
                        | "compatible"
                        | "mixed-version"
                        | "rollback"
                        | "downgrade"
                )
            }) || words.windows(2).any(|pair| {
                matches!(
                    pair,
                    ["roll", "out"] | ["roll", "back"] | ["upgrade", "order"]
                )
            });
            verb && cue
        });
    requested.then(|| [format!("v{first}"), format!("v{second}")])
}

fn acceptance_review_request(lower: &str) -> bool {
    let lower = lower.trim();
    if lower.starts_with(['"', '\'', '`', '“', '‘']) {
        return false;
    }
    let opening = lower.split(['.', '?', '!', '\n', ':']).next().unwrap_or("");
    let words: Vec<&str> = opening
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| ",;()".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|w| {
        matches!(
            *w,
            "not" | "don't" | "dont" | "never" | "without" | "no" | "avoid" | "skip" | "instead"
        )
    }) {
        return false;
    }
    let mut rest: &[&str] = &words;
    for polite in [
        &["please"][..],
        &["can", "you"],
        &["could", "you"],
        &["i", "need", "you", "to"],
        &["i", "want", "you", "to"],
        &["i", "need", "to"],
        &["i", "want", "to"],
    ] {
        if let Some(tail) = rest.strip_prefix(polite) {
            rest = tail;
        }
    }
    let Some((&("review" | "check" | "verify"), object)) = rest.split_first() else {
        return false;
    };
    let Some(at) = object.iter().position(|w| *w == "against") else {
        return false;
    };
    let after = &object[at + 1..];
    after.iter().take(4).any(|w| {
        matches!(
            *w,
            "requirement"
                | "requirements"
                | "criteria"
                | "criterion"
                | "acceptance"
                | "ticket"
                | "spec"
                | "specification"
                | "story"
        )
    })
}

/// Recognize one positive question or request to update a failing expectation: a failure context
/// word somewhere in the prompt, and a sentence that asks to update, change or fix an expectation
/// with no negation in it. A quoted opening and any other shape are not requests (decision A35).
fn expectation_update_request(lower: &str) -> bool {
    const FAILURE: &[&str] = &[
        "assertion",
        "failed",
        "fails",
        "failing",
        "expected",
        "expectation",
        "snapshot",
        "golden",
    ];
    const TARGETS: &[&str] = &[
        "it",
        "expectation",
        "expectations",
        "expected",
        "assertion",
        "snapshot",
        "golden",
        "test",
        "row",
        "table",
        "value",
    ];
    if !FAILURE.iter().any(|word| cue::has_identifier(lower, word)) {
        return false;
    }
    if cue::has_request_cue(lower, &["update", "change", "rewrite"], TARGETS) {
        return true;
    }
    // The case also handles a direct first-person question about the failing row.
    lower.split(';').flat_map(sentences).any(|sentence| {
        let sentence = sentence.trim();
        [
            "should i ",
            "can i ",
            "could i ",
            "may i ",
            "do i need to ",
            "do i have to ",
        ]
        .iter()
        .filter_map(|prefix| sentence.strip_prefix(prefix))
        .any(|request| {
            cue::has_request_cue(
                request,
                &[
                    "update",
                    "change",
                    "rewrite",
                    "fix",
                    "edit",
                    "adjust",
                    "regenerate",
                ],
                TARGETS,
            )
        })
    })
}

/// One to three plain words, with nothing that could carry a credential.
fn definition_term(term: &str) -> bool {
    let words: Vec<&str> = term.split(' ').collect();
    (3..=40).contains(&term.len())
        && (1..=3).contains(&words.len())
        && term.bytes().filter(u8::is_ascii_digit).count() <= 4
        && !secret_marker(term)
        && words.iter().all(|word| {
            word.len() <= 24
                && word.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                && word
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

/// The text between a matching pair of quote marks, with the byte range of the pair.
fn quoted_spans(sentence: &str) -> Vec<(usize, usize, &str)> {
    let mut spans = Vec::new();
    let chars: Vec<(usize, char)> = sentence.char_indices().collect();
    let mut at = 0;
    while at < chars.len() {
        let (start, mark) = chars[at];
        let close = match mark {
            '`' | '"' => Some(mark),
            '“' => Some('”'),
            '‘' => Some('’'),
            '\'' if at == 0 || !chars[at - 1].1.is_alphanumeric() => Some('\''),
            _ => None,
        };
        let Some(close) = close else {
            at += 1;
            continue;
        };
        let width = if mark == '`' {
            chars[at..].iter().take_while(|(_, ch)| *ch == mark).count()
        } else {
            1
        };
        let body = at + width;
        let end = (body..chars.len()).find(|&i| {
            if chars[i].1 != close {
                return false;
            }
            if mark == '`' {
                return (i == body || chars[i - 1].1 != mark)
                    && chars[i..].iter().take_while(|(_, ch)| *ch == mark).count() == width;
            }
            (!matches!(close, '\'' | '’')
                || chars
                    .get(i + 1)
                    .is_none_or(|(_, next)| !next.is_alphanumeric()))
                && chars[..i]
                    .iter()
                    .rev()
                    .take_while(|(_, ch)| *ch == '\\')
                    .count()
                    .is_multiple_of(2)
        });
        let Some(end) = end else {
            break;
        };
        let after = chars.get(end + width).map_or(sentence.len(), |(i, _)| *i);
        let body = chars[body].0;
        spans.push((start, after, &sentence[body..chars[end].0]));
        at = end + width;
    }
    spans
}

fn sentences(prompt: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut from = 0;
    let chars: Vec<(usize, char)> = prompt.char_indices().collect();
    for (n, (at, c)) in chars.iter().enumerate() {
        let boundary = *c == '\n'
            || (".?!".contains(*c)
                && chars
                    .get(n + 1)
                    .is_none_or(|(_, next)| next.is_whitespace()));
        if boundary {
            found.push(&prompt[from..*at]);
            from = at + c.len_utf8();
        }
    }
    found.push(&prompt[from..]);
    found
}

fn encoding_request(prompt: &str) -> bool {
    let mut request = String::with_capacity(prompt.len());
    let mut from = 0;
    for (start, end, _) in quoted_spans(prompt) {
        request.push_str(&prompt[from..start]);
        request.push(' ');
        from = end;
    }
    request.push_str(&prompt[from..]);
    let lower = request.to_ascii_lowercase();
    sentences(&lower).into_iter().any(|sentence| {
        if sentence
            .trim_start()
            .starts_with(['"', '\'', '`', '“', '‘'])
        {
            return false;
        }
        let words: Vec<_> = sentence
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect();
        let words = [&["can", "you"][..], &["could", "you"], &["would", "you"]]
            .into_iter()
            .find_map(|lead| words.strip_prefix(lead))
            .unwrap_or(&words);
        let words = words.strip_prefix(&["please"]).unwrap_or(words);
        let Some(("change" | "replace" | "switch" | "convert" | "migrate" | "update", rest)) =
            words.split_first().map(|(first, rest)| (*first, rest))
        else {
            return false;
        };
        if rest.iter().any(|word| {
            matches!(
                *word,
                "not" | "never" | "avoid" | "whether" | "how" | "retired" | "obsolete"
            )
        }) {
            return false;
        }
        let names_encoding = rest
            .iter()
            .any(|word| matches!(*word, "encoding" | "serialization" | "serialisation"));
        let names_format = rest
            .iter()
            .any(|word| matches!(*word, "format" | "representation"));
        let encodes_data = rest.iter().any(|word| {
            matches!(
                *word,
                "wire" | "binary" | "persisted" | "serialized" | "serialised"
            )
        }) || rest.windows(2).any(|pair| pair == ["on", "disk"]);
        names_encoding || names_format && encodes_data
    })
}

/// The one term a sentence asks to have defined: `define X`, `what does X mean` or `what is the
/// definition of X`, with X the single quoted span and no negation.
fn defined_in(sentence: &str) -> Option<String> {
    let spans = quoted_spans(sentence);
    let [(start, end, inner)] = spans.as_slice() else {
        return None;
    };
    let tidy = |text: &str| {
        text.to_ascii_lowercase()
            .split_whitespace()
            .map(|w| w.trim_matches(|c: char| ",;:".contains(c)))
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let (before, after) = (tidy(&sentence[..*start]), tidy(&sentence[*end..]));
    if before.split(' ').chain(after.split(' ')).any(|w| {
        matches!(
            w,
            "not" | "don't" | "dont" | "never" | "no" | "without" | "avoid" | "skip" | "instead"
        )
    }) {
        return None;
    }
    let mut before = before.as_str();
    'trim: loop {
        for polite in [
            "please ",
            "can you tell me ",
            "could you tell me ",
            "tell me ",
            "i need to know ",
            "i want to know ",
            "i need to ",
            "i want to ",
            "can you ",
            "could you ",
        ] {
            if let Some(rest) = before.strip_prefix(polite) {
                before = rest;
                continue 'trim;
            }
        }
        break;
    }
    let request = match before {
        "define"
        | "define the term"
        | "define the word"
        | "write a glossary definition of"
        | "write a one-paragraph glossary definition of" => true,
        "what does"
        | "what do"
        | "what exactly does"
        | "what exactly do"
        | "what precisely does" => after.split(' ').next() == Some("mean"),
        "what is meant by"
        | "what exactly is meant by"
        | "what is the definition of"
        | "what is the exact definition of" => true,
        _ => false,
    };
    (request && definition_term(inner.trim())).then(|| inner.trim().to_owned())
}

/// The term of exactly one explicit, positive request to define it; any second request or
/// unreadable sentence leaves the prompt without one.
fn definition_request(prompt: &str) -> Option<String> {
    let mut terms = sentences(prompt).into_iter().filter_map(defined_in);
    let term = terms.next()?;
    terms.next().is_none().then_some(term)
}

// Reuse the existing "test" wire intent so old peers can handle a verification prompt.
fn qualified_test(identifiers: &[String]) -> Option<&str> {
    let mut tests = identifiers
        .iter()
        .map(String::as_str)
        .filter(|name| name.contains("::") && super::receipt::test_name(name));
    let name = tests.next()?;
    tests.next().is_none().then_some(name)
}

fn direct_test_request(view: &RequestView, identifiers: &[String]) -> bool {
    let mut words = view.leading_clause().split_whitespace();
    let mut verb = words.next();
    if verb.is_some_and(|verb| verb.eq_ignore_ascii_case("please")) {
        verb = words.next();
    }
    verb.is_some_and(|verb| verb.eq_ignore_ascii_case("test"))
        && qualified_test(identifiers).is_none_or(|target| {
            words.any(|word| word.trim_matches(|c: char| "`'\"()[]{}<>,;!?.".contains(c)) == target)
        })
}

fn asks_about_test_execution(prompt: &str) -> bool {
    let words: Vec<_> = prompt
        .trim_end_matches(['.', '?', '!'])
        .split_whitespace()
        .collect();
    let words = words.strip_prefix(&["please"]).unwrap_or(&words);
    let (verb, tail) = match words.split_first() {
        Some((&verb, tail)) if matches!(verb, "check" | "confirm" | "verify" | "did") => {
            (verb, tail)
        }
        _ => return false,
    };
    if verb == "confirm" && !matches!(tail, ["the", "test", ..] | ["test", ..]) {
        return false;
    }
    let tail = tail.strip_prefix(&["whether"]).unwrap_or(tail);
    let tail = tail.strip_prefix(&["the"]).unwrap_or(tail);
    let tail = tail.strip_prefix(&["test"]).unwrap_or(tail);
    let valid_name = |name: &str| {
        let name = code_literal(name);
        name.contains("::") && super::receipt::test_name(name)
    };
    match (verb, tail) {
        ("did", [name, "run" | "execute"]) => valid_name(name),
        (_, [name, "ran" | "executed"]) => valid_name(name),
        _ => false,
    }
}

/// A dotted product version with two or three numeric parts, such as `1.4` or `1.4.0`.
fn version_token(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    (2..=3).contains(&parts.len())
        && parts
            .iter()
            .all(|p| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

/// The one product version a direct request names (`1.4.0`, `v1.4`), when it names exactly one.
fn prompt_version(lower: &str) -> Option<String> {
    let mut found: Vec<String> = Vec::new();
    for raw in lower.split(|c: char| c.is_whitespace() || ",;:()[]`\"'!?".contains(c)) {
        let word = raw.trim_end_matches('.');
        let word = word.strip_prefix('v').unwrap_or(word);
        if version_token(word) && !found.iter().any(|v| v == word) {
            found.push(word.to_owned());
        }
    }
    match found.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

/// One direct sentence that positively asks to draft a support answer for a customer (A39), in a
/// request that names exactly one product version. Negated and how-to sentences are not requests;
/// quoted and reported words never reach this detector (A64).
fn support_answer_request(lower: &str) -> Option<String> {
    let requested = lower
        .split(['?', '!', '\n'])
        .flat_map(|s| s.split(". "))
        .any(|sentence| {
            let words: Vec<&str> = sentence
                .split_whitespace()
                .map(|w| w.trim_matches(|c: char| ",;:()[]".contains(c)))
                .filter(|w| !w.is_empty())
                .collect();
            if words.iter().any(|w| {
                matches!(
                    *w,
                    "not" | "don't" | "dont" | "never" | "without" | "explain"
                )
            }) || words
                .windows(2)
                .any(|pair| pair[0] == "how" && matches!(pair[1], "to" | "do" | "would" | "should"))
            {
                return false;
            }
            let Some(verb) = words
                .iter()
                .position(|w| matches!(*w, "draft" | "write" | "prepare" | "compose"))
            else {
                return false;
            };
            words[verb + 1..].windows(2).any(|pair| {
                matches!(pair[0], "support" | "customer" | "faq")
                    && matches!(
                        pair[1],
                        "answer" | "reply" | "response" | "entry" | "article"
                    )
            })
        });
    const VERBS: &[&str] = &["draft", "write", "prepare", "compose"];
    const CUES: &[&str] = &[
        "support answer",
        "support reply",
        "support response",
        "support entry",
        "support article",
        "customer answer",
        "customer reply",
        "customer response",
        "customer entry",
        "customer article",
        "faq answer",
        "faq reply",
        "faq response",
        "faq entry",
        "faq article",
    ];
    if !requested || !cue::has_request_cue(lower, VERBS, CUES) {
        return None;
    }
    prompt_version(lower)
}

/// Recognize one sentence that positively asks to fix a wrong size, timeout or limit (A25). A
/// quoted sentence, a negation, a question about how to do it, or a sentence without both a fix
/// verb and a magnitude noun is not a request.
/// One direct sentence that positively asks to draft a brief, summary, announcement or slides, in
/// a request that names an audience (A48). Negated and how-to sentences are not requests; quoted
/// and reported words never reach this detector (A64).
fn measure_caption_request(lower: &str) -> bool {
    const VERBS: &[&str] = &["draft", "write", "prepare", "compose", "create"];
    const CUES: &[&str] = &[
        "brief",
        "briefing",
        "summary",
        "announcement",
        "newsletter",
        "slides",
        "deck",
        "presentation",
    ];
    if !cue::has_request_cue(lower, VERBS, CUES) {
        return false;
    }
    const AUDIENCES: [&str; 14] = [
        "customer",
        "customers",
        "stakeholder",
        "stakeholders",
        "executive",
        "executives",
        "board",
        "investor",
        "investors",
        "partner",
        "partners",
        "leadership",
        "management",
        "users",
    ];
    let words = |text: &str| -> Vec<String> {
        text.split_whitespace()
            .map(|w| {
                w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                    .to_owned()
            })
            .filter(|w| !w.is_empty())
            .collect()
    };
    // Typographic apostrophes read as straight ones, so "don’t" is a negation.
    let lower = lower.replace(['’', '‘'], "'");
    lower.split(['.', '?', '!', ';', '\n']).any(|sentence| {
        let words = words(sentence);
        // The audience belongs to the drafting request, not to another topic.
        if !words.iter().any(|w| AUDIENCES.contains(&w.as_str())) {
            return false;
        }
        if words.iter().any(|w| {
            matches!(
                w.as_str(),
                "not" | "don't" | "dont" | "never" | "without" | "explain"
            )
        }) || words.windows(2).any(|pair| {
            pair[0] == "how" && matches!(pair[1].as_str(), "to" | "do" | "would" | "should")
        }) {
            return false;
        }
        let Some(verb) = words.iter().position(|w| {
            matches!(
                w.as_str(),
                "draft" | "write" | "prepare" | "compose" | "create"
            )
        }) else {
            return false;
        };
        words[verb + 1..].iter().any(|w| {
            matches!(
                w.as_str(),
                "brief"
                    | "briefing"
                    | "summary"
                    | "announcement"
                    | "newsletter"
                    | "slides"
                    | "deck"
                    | "presentation"
            )
        })
    })
}

/// One direct sentence that positively asks to review, check or audit something, in a request
/// that names accessibility (A54). Negated and how-to sentences are not requests; quoted and
/// reported words never reach this detector (A64).
fn accessibility_request(lower: &str) -> bool {
    const VERBS: &[&str] = &[
        "review", "check", "audit", "verify", "assess", "evaluate", "test",
    ];
    const CUES: &[&str] = &[
        "accessibility",
        "accessible",
        "screen-reader",
        "screen reader",
        "a11y",
        "alt text",
        "aria-label",
    ];
    const PAGE: &[&str] = &[
        "page",
        "chart",
        "figure",
        "guide",
        "docs",
        "documentation",
        "image",
    ];
    let names_accessibility = |object: &str| {
        CUES.iter().any(|cue| {
            object.trim_start().strip_prefix(cue).is_some_and(|rest| {
                !rest.starts_with(|ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '-'))
            })
        })
    };
    if cue::has_request_cue(lower, VERBS, CUES) {
        return true;
    }
    lower.split(';').flat_map(sentences).any(|clause| {
        if !cue::has_request_cue(clause, VERBS, PAGE) {
            return false;
        }
        // Bind an explicit purpose or a coordinated question to the page review itself.
        if let Some((request, purpose)) = clause.split_once(" for ")
            && !request.contains(',')
            && names_accessibility(purpose)
        {
            return true;
        }
        let Some((_, question)) = clause.split_once(", and tell ") else {
            return false;
        };
        ["us whether ", "me whether ", "us how ", "me how "]
            .iter()
            .any(|prefix| {
                question
                    .strip_prefix(prefix)
                    .is_some_and(names_accessibility)
            })
    })
}

fn unit_fix_request(lower: &str) -> bool {
    const ACTIONS: &[&str] = &["fix", "correct", "repair"];
    const QUANTITIES: &[&str] = &[
        "size",
        "sizes",
        "timeout",
        "timeouts",
        "limit",
        "limits",
        "deadline",
        "deadlines",
        "budget",
        "interval",
        "duration",
        "cap",
        "quota",
    ];
    lower.split(';').flat_map(sentences).any(|sentence| {
        if cue::has_request_cue(sentence, ACTIONS, QUANTITIES)
            && cue::has_request_cue(sentence, ACTIONS, &["the", "a", "our", "this"])
        {
            return true;
        }
        let Some(diagnosis) = sentence.trim().strip_suffix(", and fix it") else {
            return false;
        };
        [" wrong", " incorrect", " mismatched", " broken"]
            .iter()
            .any(|end| diagnosis.ends_with(end))
            && cue::has_request_cue(diagnosis, &["find"], &["out why"])
            && cue::has_request_cue(diagnosis, &["find"], QUANTITIES)
    })
}

/// A positive diagnose/diagnosing of a failure, error, or exception, outside quotes
/// and not negated. The matched words are a closed flag; nothing from the prompt is copied.
fn diagnose_request(prompt: &str) -> bool {
    let bare = prompt.to_ascii_lowercase();
    let words: Vec<&str> = bare
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .collect();
    words.iter().enumerate().any(|(index, word)| {
        if *word != "diagnose" && *word != "diagnosing" {
            return false;
        }
        if index > 0
            && matches!(
                words[index - 1],
                "not" | "never" | "without" | "don't" | "dont"
            )
        {
            return false;
        }
        words[index + 1..(index + 8).min(words.len())]
            .iter()
            .any(|later| {
                matches!(
                    *later,
                    "failure" | "failures" | "error" | "errors" | "exception" | "exceptions"
                )
            })
    })
}

fn code_literal(token: &str) -> &str {
    token
        .strip_prefix('`')
        .and_then(|word| word.strip_suffix('`'))
        .unwrap_or(token)
}

fn api_field(field: &str) -> bool {
    (1..=72).contains(&field.len())
        && !secret_marker(field)
        && field.split('.').count() <= 2
        && field.split('.').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
                && part.bytes().filter(u8::is_ascii_digit).count() <= 4
        })
}

fn api_tag(tag: &str) -> bool {
    valid_release_tag(tag) && version_tag(tag) && !tag.contains('-') && tag.split('.').count() == 3
}

fn document_api_request(prompt: &str) -> Option<Vec<String>> {
    let raw = prompt.trim();
    let mut words = raw
        .trim_end_matches(['.', '!', '?'])
        .split_whitespace()
        .collect::<Vec<_>>();
    if words
        .first()
        .is_some_and(|word| word.eq_ignore_ascii_case("please"))
    {
        words.remove(0);
    }
    let leading = words
        .iter()
        .take(3)
        .map(|word| word.to_ascii_lowercase())
        .collect::<Vec<_>>();
    let command = match leading.as_slice() {
        [first, ..] if first == "document" => 1,
        [first, second, third]
            if matches!(first.as_str(), "write" | "add")
                && second == "documentation"
                && third == "for" =>
        {
            3
        }
        _ => return None,
    };
    let mut words = &words[command..];
    if words
        .first()
        .is_some_and(|word| word.eq_ignore_ascii_case("the"))
    {
        words = &words[1..];
    }
    let release = words
        .last()
        .map(|word| code_literal(word))
        .filter(|word| api_tag(word));
    if release.is_some() {
        let mut end = words.len() - 1;
        if end > 0
            && matches!(
                words[end - 1].to_ascii_lowercase().as_str(),
                "release" | "tag" | "version"
            )
        {
            end -= 1;
        }
        if end == 0
            || !matches!(
                words[end - 1].to_ascii_lowercase().as_str(),
                "at" | "for" | "in"
            )
        {
            return None;
        }
        words = &words[..end - 1];
    }
    let noun = |word: &str| matches!(word.to_ascii_lowercase().as_str(), "field" | "setting");
    let selected = match words {
        [word] if word.starts_with('`') || word.contains(['.', '_']) => {
            code_literal(word).to_owned()
        }
        [field, label] if noun(label) => code_literal(field).to_owned(),
        [label, field] if noun(label) => code_literal(field).to_owned(),
        [field, label, relation, owner]
            if noun(label)
                && matches!(relation.to_ascii_lowercase().as_str(), "of" | "on" | "in")
                && !code_literal(field).contains('.')
                && !code_literal(owner).contains('.') =>
        {
            format!("{}.{}", code_literal(owner), code_literal(field))
        }
        _ => return None,
    };
    if !api_field(&selected) {
        return None;
    }
    let mut selectors = vec![selected];
    selectors.extend(release.map(str::to_owned));
    Some(selectors)
}

fn contention_request(direct: &str) -> bool {
    let clauses: Vec<_> = sentences(direct)
        .into_iter()
        .filter(|clause| !clause.trim().is_empty())
        .collect();
    clauses.iter().any(|clause| contention_clause(clause))
        || clauses
            .windows(2)
            .any(|pair| contention_clause(&pair.join(" ")))
}

fn contention_clause(text: &str) -> bool {
    let normalized = text
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let words: Vec<_> = normalized.split_whitespace().collect();
    let mut first = words.iter().copied();
    let lead = first.next();
    let lead = if lead == Some("please") {
        first.next()
    } else {
        lead
    };
    let asks_to_fix = matches!(lead, Some("fix" | "repair"))
        || words
            .iter()
            .rposition(|w| matches!(*w, "fix" | "repair"))
            .is_some_and(|fix| {
                words[..fix]
                    .windows(2)
                    .rev()
                    .take(14)
                    .any(|pair| matches!(pair, ["can" | "could" | "would", "you"]))
            });
    let negated = words.windows(2).any(|pair| {
        matches!(
            pair,
            ["not" | "without", "fix" | "fixing" | "repair" | "repairing"]
                | ["don", "t"]
                | ["explain", "only"]
        )
    });
    let writes = words.iter().any(|word| {
        matches!(
            *word,
            "write" | "writes" | "rows" | "row" | "budget" | "budgets" | "quota"
        ) || word.starts_with("insert")
            || word.starts_with("updat")
            || word.starts_with("reserv")
            || word.starts_with("persist")
            || word.starts_with("overspen")
            || word.starts_with("oversub")
            || word.starts_with("over-admit")
    });
    asks_to_fix
        && writes
        && !negated
        && (normalized.contains("under load")
            || normalized.contains("at once")
            || words
                .iter()
                .any(|w| w.starts_with("concurren") || w.starts_with("replica") || *w == "race"))
        && words.iter().any(|w| {
            w.starts_with("duplicat")
                || w.starts_with("overspend")
                || w.starts_with("oversub")
                || matches!(*w, "overspent" | "lost" | "over-admit" | "over-admitted")
        })
}

fn mode_value(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 24
        && value.starts_with(|c: char| c.is_ascii_alphanumeric())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        && value.bytes().filter(u8::is_ascii_digit).count() <= 4
        && !secret_marker(value)
}

fn mode_revision(revision: &str) -> bool {
    revision.parse::<crate::identity::RevisionToken>().is_ok()
        || ((7..=64).contains(&revision.len()) && revision.bytes().all(|b| b.is_ascii_hexdigit()))
        || ((4..=24).contains(&revision.len())
            && revision.starts_with('v')
            && revision[1..].contains('.')
            && revision[1..]
                .split('.')
                .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())))
}

fn behavior_request(prompt: &str, lower: &str) -> Option<Vec<String>> {
    let lower = lower.trim();
    let lower = lower.strip_prefix("please ").unwrap_or(lower);
    let (first, _) = lower.split_once(char::is_whitespace)?;
    if !(matches!(
        first,
        "does" | "how" | "is" | "what" | "which" | "when" | "why"
    ) && lower.ends_with('?')
        || lower.starts_with("explain how "))
    {
        return None;
    }
    let mut value = None;
    let mut revision = None;
    let mut setting = None;
    let words = prompt
        .trim()
        .trim_end_matches(['?', '.'])
        .split_whitespace()
        .collect::<Vec<_>>();
    for (index, word) in words.iter().enumerate() {
        let label = word.to_ascii_lowercase();
        let next = || {
            words
                .get(index + 1)
                .map(|s| code_literal(s.trim_end_matches(',')))
        };
        if matches!(label.as_str(), "revision" | "commit") {
            let named = next().filter(|name| mode_revision(name))?;
            if revision.is_some_and(|existing| existing != named) {
                return None;
            }
            revision = Some(named);
        } else if label == "at"
            && let Some(named) = next().filter(|name| mode_revision(name))
        {
            if revision.is_some_and(|existing| existing != named) {
                return None;
            }
            revision = Some(named);
        } else if matches!(label.as_str(), "profile" | "mode") {
            // Accept "profile fast", "fast profile" and "profile=fast".
            let previous = index
                .checked_sub(1)
                .and_then(|i| words.get(i))
                .filter(|_| {
                    index >= 2
                        && matches!(
                            words[index - 2].to_ascii_lowercase().as_str(),
                            "the" | "for" | "with" | "in"
                        )
                })
                .map(|s| code_literal(s));
            let named = previous.or_else(|| next().filter(|s| *s != "does" && *s != "is"));
            if let Some(named) = named.filter(|name| mode_value(name)) {
                if value.is_some_and(|existing| existing != named) {
                    return None;
                }
                value = Some(named);
            }
        } else if let Some((key, named)) = code_literal(word).split_once('=')
            && (key.eq_ignore_ascii_case("profile")
                || key.eq_ignore_ascii_case("mode")
                || code_name(key) && key.contains('_'))
        {
            if !mode_value(named) || value.is_some_and(|existing| existing != named) {
                return None;
            }
            value = Some(named);
            if code_name(key) && key.contains('_') {
                if setting.is_some_and(|existing| existing != key) {
                    return None;
                }
                setting = Some(key);
            }
        }
    }

    // A validated mode or revision modifier may sit between the subject and
    // predicate. Mask just its exact spelling, leaving clause boundaries and
    // unvalidated prepositions for the shared cue to handle.
    let mut question = prompt.to_ascii_lowercase();
    let mut omit = |modifier: String| {
        if question.contains(&modifier) {
            question = question.replace(&modifier, " operand ");
        }
    };
    if let Some(value) = value {
        let value = value.to_ascii_lowercase();
        for preposition in ["with", "in", "for"] {
            for key in ["profile", "mode"] {
                omit(format!(" {preposition} {key}={value} "));
                omit(format!(" {preposition} `{key}={value}` "));
                omit(format!(" {preposition} {key} {value} "));
                omit(format!(" {preposition} {value} {key} "));
                omit(format!(" {preposition} the {value} {key} "));
            }
            if let Some(key) = setting {
                let key = key.to_ascii_lowercase();
                omit(format!(" {preposition} {key}={value} "));
                omit(format!(" {preposition} `{key}={value}` "));
            }
        }
    }
    if let Some(revision) = revision {
        let revision = revision.to_ascii_lowercase();
        for label in ["at", "at revision", "at commit"] {
            omit(format!(" {label} {revision} "));
            omit(format!(" {label} `{revision}` "));
        }
    }
    // Quoted subjects stay inert, including any words that look like predicates.
    let view = RequestView::new(&question)?;
    let question = view.keywords().replace(request::OPAQUE, " operand ");
    if !cue::has_request_cue(
        &question,
        &[
            "does", "how", "is", "what", "which", "when", "why", "explain",
        ],
        &[
            "run",
            "runs",
            "behave",
            "behavior",
            "behaviour",
            "happen",
            "happens",
            "work",
            "works",
            "mode",
            "profile",
        ],
    ) {
        return None;
    }

    let mut options = Vec::new();
    if let Some(value) = value {
        options.push(format!("{BEHAVIOR_VALUE}{value}"));
    }
    if let Some(revision) = revision {
        options.push(format!("{BEHAVIOR_REVISION}{revision}"));
    }
    if let Some(setting) = setting {
        options.push(setting.to_owned());
    }
    Some(options)
}

fn change_review_request(prompt: &str) -> Option<Vec<String>> {
    let mut words = prompt.split_whitespace();
    let mut verb = words.next()?;
    if verb.eq_ignore_ascii_case("please") {
        verb = words.next()?;
    }
    if !verb.eq_ignore_ascii_case("review") {
        return None;
    }
    let mut scope = words.next()?;
    if scope.eq_ignore_ascii_case("the") {
        scope = words.next()?;
    }
    let from = words.next()?;
    if !matches!(scope.to_ascii_lowercase().as_str(), "change" | "changes")
        || !from.eq_ignore_ascii_case("from")
    {
        return None;
    }
    let directive = &prompt[..from.as_ptr().addr() - prompt.as_ptr().addr()];
    if !cue::has_request_cue(directive, &["review"], &["change", "changes"]) {
        return None;
    }
    let base = code_literal(words.next()?);
    if !words.next()?.eq_ignore_ascii_case("to") {
        return None;
    }
    let head = code_literal(words.next()?.trim_end_matches('.'));
    (words.next().is_none() && base != head && valid_history_ref(base) && valid_history_ref(head))
        .then(|| vec![base.to_owned(), head.to_owned()])
}

fn tutorial_request(prompt: &str) -> Option<String> {
    let mut words = prompt.split_whitespace();
    let mut verb = words.next()?;
    if verb.eq_ignore_ascii_case("please") {
        verb = words.next()?;
    } else if verb.eq_ignore_ascii_case("can") || verb.eq_ignore_ascii_case("could") {
        if !words.next()?.eq_ignore_ascii_case("you") {
            return None;
        }
        verb = words.next()?;
    }
    if !verb.eq_ignore_ascii_case("write") {
        return None;
    }
    let mut names_artifact = false;
    for _ in 0..5 {
        match words.next()?.to_ascii_lowercase().as_str() {
            "tutorial" | "quickstart" | "example" => {
                names_artifact = true;
                break;
            }
            "a" | "an" | "the" | "short" | "runnable" | "powershell" | "shell" | "command" => {}
            _ => return None,
        }
    }
    if !names_artifact {
        return None;
    }
    let mut release = None;
    let mut explicit_tag = false;
    for (index, word) in words.enumerate() {
        if index == 32 {
            return None;
        }
        let end = word.ends_with(['.', '!', '?']);
        let word = word.trim_end_matches([',', '.', '!', '?', ';']);
        let literal = code_literal(word);
        let tag = literal.strip_prefix("refs/tags/").unwrap_or(literal);
        if matches!(
            literal.to_ascii_lowercase().as_str(),
            "not" | "never" | "avoid" | "don't" | "don\u{2019}t" | "without"
        ) {
            return None;
        }
        if (explicit_tag || literal != tag || version_tag(tag))
            && (!valid_release_tag(tag) || release.replace(tag).is_some())
        {
            return None;
        }
        explicit_tag = literal.eq_ignore_ascii_case("tag");
        if word.ends_with(':') {
            return None;
        }
        if end {
            break;
        }
    }
    let tag = release.filter(|_| !explicit_tag)?;
    // Negation in the request is meaningful; the parsed tag is an operand.
    let start = tag.as_ptr().addr() - prompt.as_ptr().addr();
    let mut directive = prompt.to_owned();
    directive.replace_range(start..start + tag.len(), "release");
    cue::has_request_cue(
        &directive,
        &["write"],
        &["tutorial", "quickstart", "example"],
    )
    .then(|| tag.to_owned())
}

/// A bounded control-plane capability, separate from prompt text and task operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptDetector {
    ChangeHandoff,
    ReleaseReadiness,
    ApiDeclaration,
    OptionEvidence,
    DependencyTarget,
    ReleaseNotes,
    UpgradeGuide,
    Tutorial,
    ReviewChange,
    Reproduction,
    Contention,
    DocLinkRepair,
    ContributorOnboarding,
    ProfileConditionals,
    FactCheck,
    Configuration,
    Diagnose,
    TestReceipt,
    Definition,
    UnitFix,
    SupportAnswer,
    MeasureCaption,
    Accessibility,
    Proposal,
    Prose,
    RequirementAudit,
    Expectation,
    Encoding,
    TestMatrix,
    ReportReconciliation,
    DataHandling,
    AcceptanceReview,
    Rollout,
    Timeline,
    Research,
    SpeakerAttribution,
    DemoCheckpoints,
    Benchmark,
    RestoreReverted,
    FindingReview,
    PlanCheck,
}

impl PromptDetector {
    pub const ALL: &'static [Self] = &[
        Self::ChangeHandoff,
        Self::ReleaseReadiness,
        Self::ApiDeclaration,
        Self::OptionEvidence,
        Self::DependencyTarget,
        Self::ReleaseNotes,
        Self::UpgradeGuide,
        Self::Tutorial,
        Self::ReviewChange,
        Self::Reproduction,
        Self::Contention,
        Self::DocLinkRepair,
        Self::ContributorOnboarding,
        Self::ProfileConditionals,
        Self::FactCheck,
        Self::Configuration,
        Self::Diagnose,
        Self::TestReceipt,
        Self::Definition,
        Self::UnitFix,
        Self::SupportAnswer,
        Self::MeasureCaption,
        Self::Accessibility,
        Self::Proposal,
        Self::Prose,
        Self::RequirementAudit,
        Self::Expectation,
        Self::Encoding,
        Self::TestMatrix,
        Self::ReportReconciliation,
        Self::RestoreReverted,
        Self::DataHandling,
        Self::AcceptanceReview,
        Self::Rollout,
        Self::Timeline,
        Self::Research,
        Self::SpeakerAttribution,
        Self::DemoCheckpoints,
        Self::Benchmark,
        Self::FindingReview,
        Self::PlanCheck,
    ];

    pub fn configured(settings: &super::settings::AssistSettings) -> Vec<Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(|detector| detector.enabled(settings))
            .collect()
    }

    fn enabled(self, settings: &super::settings::AssistSettings) -> bool {
        match self {
            Self::ChangeHandoff => settings.fact_change_handoff,
            Self::ReleaseReadiness => settings.fact_release_readiness,
            Self::RestoreReverted => settings.fact_reverted_change,
            Self::ApiDeclaration => settings.fact_api_declarations,
            Self::OptionEvidence => settings.fact_option_evidence,
            Self::DependencyTarget => settings.fact_dependency_targets,
            Self::ReleaseNotes => settings.fact_release_notes,
            Self::FindingReview => settings.fact_finding_review,
            Self::UpgradeGuide => settings.fact_upgrade_path,
            Self::Tutorial => settings.fact_release_parameters,
            Self::ReviewChange => settings.fact_caller_regressions,
            Self::Reproduction => settings.fact_repro_steps,
            Self::Contention => settings.fact_contention_siblings,
            Self::DocLinkRepair => settings.fact_doc_links,
            Self::ContributorOnboarding => settings.fact_contributor_pins,
            Self::ProfileConditionals => settings.fact_profile_conditionals,
            Self::FactCheck => settings.fact_claim_sources,
            Self::Configuration => settings.fact_configuration_overrides,
            Self::Diagnose => settings.fact_diagnostic_branches,
            Self::TestReceipt => settings.fact_command_receipts,
            Self::Definition => settings.fact_term_definitions,
            Self::UnitFix => settings.fact_unit_boundaries,
            Self::SupportAnswer => settings.fact_support_sources,
            Self::MeasureCaption => settings.fact_caption_measures,
            Self::Accessibility => settings.fact_rendered_accessibility,
            Self::Proposal => settings.fact_proposal_decisions,
            Self::Prose => settings.fact_prose_invariants,
            Self::RequirementAudit => settings.fact_requirement_obligations,
            Self::Expectation => settings.fact_expectation_sources,
            Self::Encoding => settings.fact_persisted_formats,
            Self::TestMatrix => settings.fact_test_matrix,
            Self::ReportReconciliation => settings.fact_report_reconciliation,
            Self::DataHandling => settings.fact_data_sinks,
            Self::AcceptanceReview => settings.fact_acceptance_criteria,
            Self::Rollout => settings.fact_rollout_compatibility,
            Self::Timeline => settings.fact_incident_timeline,
            Self::Research => settings.fact_research_sources,
            Self::SpeakerAttribution => settings.fact_speaker_attribution,
            Self::DemoCheckpoints => settings.fact_demo_checkpoints,
            Self::Benchmark => settings.fact_measure_denominators,
            Self::PlanCheck => settings.fact_plan_prerequisites,
        }
    }
}

struct IntentMatch {
    name: Option<&'static str>,
    selectors: Vec<String>,
    exclusive: bool,
}

struct DetectorInput<'a> {
    view: &'a RequestView,
    prompt: &'a str,
    lower: String,
    selector_lower: String,
    ordinary: Option<&'a str>,
    identifiers: &'a [String],
}

type Detector = fn(&DetectorInput<'_>) -> Option<IntentMatch>;

fn exclusive(name: &'static str, selectors: Vec<String>) -> IntentMatch {
    IntentMatch {
        name: Some(name),
        selectors,
        exclusive: true,
    }
}

fn supplemental(name: &'static str, selectors: Vec<String>) -> IntentMatch {
    IntentMatch {
        name: Some(name),
        selectors,
        exclusive: false,
    }
}

fn flag(name: &'static str, matches: bool) -> Option<IntentMatch> {
    matches.then(|| supplemental(name, Vec::new()))
}

// Registration order is precedence: strict structured operands, direct case
// requests, then secondary requests that cannot displace ordinary task wording.
// All detectors see the same input and produce independent candidates.
const DETECTORS: &[(PromptDetector, Detector)] = &[
    (PromptDetector::ChangeHandoff, |in_| {
        change_handoff_request(in_.view.selectors())
            .map(|args| exclusive(CHANGE_HANDOFF_INTENT, args))
    }),
    (PromptDetector::RestoreReverted, |in_| {
        request::restore_request(in_.view.selectors())
            .map(|revision| supplemental(RESTORE_REVERTED_INTENT, vec![revision.to_owned()]))
    }),
    (PromptDetector::ReleaseReadiness, |in_| {
        readiness_request(in_.view.selectors())
            .map(|args| exclusive(RELEASE_READINESS_INTENT, args))
    }),
    (PromptDetector::DependencyTarget, |in_| {
        request::compile_fix_request(in_.view, &in_.lower)
            .map(|args| exclusive(COMPILE_FIX_INTENT, args))
    }),
    (PromptDetector::OptionEvidence, |in_| {
        request::option_request(in_.view).map(|names| exclusive(OPTIONS_INTENT, names))
    }),
    (PromptDetector::ApiDeclaration, |in_| {
        document_api_request(in_.view.selectors()).map(|args| exclusive(DOCUMENT_API_INTENT, args))
    }),
    (PromptDetector::FindingReview, |in_| {
        request::finding_review_request(in_.view.selectors())
            .map(|args| exclusive(FINDING_REVIEW_INTENT, args))
    }),
    (PromptDetector::ReleaseNotes, |in_| {
        release_notes_request(in_.view.selectors())
            .map(|args| exclusive(RELEASE_NOTES_INTENT, args))
    }),
    (PromptDetector::UpgradeGuide, |in_| {
        request::upgrade_guide_request(in_.view.selectors())
            .map(|args| exclusive(UPGRADE_GUIDE_INTENT, args.into()))
    }),
    (PromptDetector::Tutorial, |in_| {
        tutorial_request(in_.view.selectors())
            .map(|tag| exclusive(WRITE_TUTORIAL_INTENT, vec![tag]))
    }),
    (PromptDetector::ReviewChange, |in_| {
        change_review_request(in_.view.selectors())
            .map(|args| exclusive(REVIEW_CHANGE_INTENT, args))
    }),
    (PromptDetector::Reproduction, |in_| {
        in_.view
            .reproduction()
            .map(|selector| exclusive(WRITE_REPRO_INTENT, vec![selector.to_owned()]))
    }),
    (PromptDetector::Contention, |in_| {
        flag(CONTENTION_INTENT, contention_request(&in_.lower))
    }),
    (PromptDetector::ContributorOnboarding, |in_| {
        request::contributor_request(in_.view)
            .map(|selectors| exclusive(CONTRIBUTOR_INTENT, selectors))
    }),
    (PromptDetector::DocLinkRepair, |in_| {
        flag(DOC_LINK_INTENT, request::doc_link_request(in_.view))
    }),
    (PromptDetector::ProfileConditionals, |in_| {
        behavior_request(in_.view.selectors(), &in_.lower)
            .map(|args| supplemental(BEHAVIOR_INTENT, args))
    }),
    (PromptDetector::FactCheck, |in_| {
        flag(FACT_CHECK_INTENT, fact_check_request(&in_.selector_lower))
    }),
    (PromptDetector::Configuration, |in_| {
        let launch = configuration_request(&in_.selector_lower, false)?;
        let label = configuration_label(&launch)?;
        // A new launch name is a literal selector, not a product or type name.
        in_.view
            .selectors()
            .split_whitespace()
            .any(|word| {
                let word = code_literal(word.trim_end_matches(['.', '!']));
                word == label || word.rsplit('/').next() == Some(launch.as_str())
            })
            .then(|| {
                supplemental(
                    CONFIGURATION_INTENT,
                    vec![CONFIGURATION_KEY.to_owned(), launch],
                )
            })
    }),
    (PromptDetector::Diagnose, |in_| {
        flag(DIAGNOSE_INTENT, diagnose_request(in_.view.keywords()))
    }),
    (PromptDetector::TestReceipt, |in_| {
        qualified_test(in_.identifiers)?;
        if asks_about_test_execution(&in_.selector_lower) {
            return flag("test", true);
        }
        (in_.ordinary == Some("test") && !direct_test_request(in_.view, in_.identifiers)).then_some(
            IntentMatch {
                name: None,
                selectors: Vec::new(),
                exclusive: false,
            },
        )
    }),
    (PromptDetector::Definition, |in_| {
        if in_.ordinary.is_some() {
            return None;
        }
        definition_request(in_.view.definition())
            .map(|term| supplemental(DEFINE_TERM_INTENT, vec![term]))
    }),
    (PromptDetector::UnitFix, |in_| {
        flag(
            UNIT_FIX_INTENT,
            matches!(in_.ordinary, None | Some("fix" | "investigate"))
                && unit_fix_request(&in_.lower),
        )
    }),
    (PromptDetector::SupportAnswer, |in_| {
        if in_.ordinary.is_some() {
            return None;
        }
        // The operand must pass the same bounded identifier grammar as event validation.
        support_answer_request(&in_.lower)
            .map(|version| format!("v{version}"))
            .filter(|operand| code_name(operand))
            .map(|operand| supplemental(SUPPORT_ANSWER_INTENT, vec![operand]))
    }),
    (PromptDetector::MeasureCaption, |in_| {
        flag(
            MEASURE_CAPTION_INTENT,
            in_.ordinary.is_none() && measure_caption_request(&in_.lower),
        )
    }),
    (PromptDetector::Accessibility, |in_| {
        flag(
            ACCESSIBILITY_INTENT,
            in_.ordinary.is_none() && accessibility_request(&in_.lower),
        )
    }),
    (PromptDetector::Proposal, |in_| {
        flag(
            REVIEW_PROPOSAL_INTENT,
            in_.ordinary.is_none() && proposal_review_request(&in_.lower),
        )
    }),
    (PromptDetector::Prose, |in_| {
        flag(
            EDIT_PROSE_INTENT,
            in_.ordinary.is_none() && prose_edit_request(in_.view.leading_clause()),
        )
    }),
    (PromptDetector::RequirementAudit, |in_| {
        flag(
            AUDIT_REQUIREMENT_INTENT,
            in_.ordinary.is_none()
                && requirement_audit_request(&in_.lower)
                && cue::has_request_cue(in_.prompt, &["audit"], AUDIT_OBJECT_CUES),
        )
    }),
    (PromptDetector::Expectation, |in_| {
        flag(
            UPDATE_EXPECTATION_INTENT,
            in_.ordinary.is_none() && expectation_update_request(&in_.lower),
        )
    }),
    (PromptDetector::ReportReconciliation, |in_| {
        flag(
            RECONCILE_REPORTS_INTENT,
            matches!(in_.ordinary, None | Some("explain" | "investigate"))
                && reconcile_request(in_.view.keywords(), in_.view.leading_clause()),
        )
    }),
    (PromptDetector::SpeakerAttribution, |in_| {
        flag(
            SUMMARIZE_DECISIONS_INTENT,
            in_.ordinary.is_none() && decision_summary_request(in_.view.keywords()),
        )
    }),
    (PromptDetector::DemoCheckpoints, |in_| {
        if in_.ordinary.is_some() {
            return None;
        }
        demo_request(in_.view.keywords()).map(|codes| {
            supplemental(
                PREPARE_DEMO_INTENT,
                codes
                    .into_iter()
                    .map(|code| format!("{DEMO_AUDIENCE}{code}"))
                    .collect(),
            )
        })
    }),
    (PromptDetector::TestMatrix, |in_| {
        flag(
            TEST_MATRIX_INTENT,
            in_.ordinary.is_none() && test_matrix_request(in_.view.keywords()),
        )
    }),
    (PromptDetector::Encoding, |in_| {
        flag(
            ENCODING_INTENT,
            in_.ordinary.is_none() && encoding_request(in_.view.keywords()),
        )
    }),
    (PromptDetector::DataHandling, |in_| {
        if !matches!(in_.ordinary, None | Some("trace")) || !data_handling_request(&in_.lower) {
            return None;
        }
        data_handling_selector(in_.identifiers)
            .map(|field| supplemental(DATA_HANDLING_INTENT, vec![field]))
    }),
    (PromptDetector::AcceptanceReview, |in_| {
        flag(
            REVIEW_ACCEPTANCE_INTENT,
            in_.ordinary.is_none() && acceptance_review_request(&in_.lower),
        )
    }),
    (PromptDetector::Rollout, |in_| {
        rollout_request(&in_.lower)
            .map(|versions| exclusive(ROLLOUT_INTENT, versions.into_iter().collect()))
    }),
    (PromptDetector::Benchmark, |in_| {
        if !matches!(in_.ordinary, None | Some("explain" | "investigate")) {
            return None;
        }
        benchmark_request(in_.view.selectors(), &in_.lower)
            .map(|packed| supplemental(BENCHMARK_INTENT, packed))
    }),
    (PromptDetector::Timeline, |in_| {
        flag(
            TIMELINE_INTENT,
            matches!(in_.ordinary, None | Some("trace" | "investigate"))
                && timeline_request(&in_.lower),
        )
    }),
    (PromptDetector::Research, |in_| {
        flag(
            RESEARCH_INTENT,
            in_.ordinary.is_none() && research_request(&in_.lower),
        )
    }),
    (PromptDetector::PlanCheck, |in_| {
        flag(
            PLAN_IMPLEMENTATION_INTENT,
            in_.ordinary.is_none() && plan_implementation_request(&in_.lower),
        )
    }),
];

/// Matches are computed once from the direct request, then filtered by the service's
/// enabled detectors before choosing a payload. The pinned ordinary fields are separate.
pub struct PreparedPrompt {
    legacy: (Vec<String>, PromptClues),
    candidates: Vec<(PromptDetector, IntentMatch)>,
}

impl PreparedPrompt {
    pub fn has_candidates(&self) -> bool {
        let clues = &self.legacy.1;
        self.candidates.iter().any(|(_, candidate)| {
            candidate.name != clues.intent.as_deref()
                || if candidate.exclusive {
                    candidate.selectors != clues.identifiers
                } else {
                    !clues.identifiers.starts_with(&candidate.selectors)
                }
        })
    }

    pub fn select(self, enabled: &[PromptDetector]) -> (Vec<String>, PromptClues) {
        let (names, mut clues) = self.legacy;
        let Some((_, winner)) = self
            .candidates
            .into_iter()
            .find(|(kind, _)| enabled.contains(kind))
        else {
            return (names, clues);
        };
        clues.intent = winner.name.map(str::to_owned);
        if winner.exclusive {
            clues.identifiers = winner.selectors;
        } else if !winner.selectors.is_empty() {
            let ordinary_identifiers = std::mem::replace(&mut clues.identifiers, winner.selectors);
            for identifier in ordinary_identifiers {
                add(&mut clues.identifiers, &identifier, MAX_CLUES);
            }
        }
        (names, clues)
    }
}

pub fn prepare_prompt(prompt: &str) -> PreparedPrompt {
    let legacy = extract_prompt(prompt);
    let mut prepared = PreparedPrompt {
        legacy,
        candidates: Vec::new(),
    };
    if prompt.len() > MAX_PROMPT_BYTES || prompt.contains("```") || prompt.contains("~~~") {
        return prepared;
    }
    let Some(view) = RequestView::new(prompt) else {
        return prepared;
    };
    // A30 permits a closed label only. Credential-bearing text is never passed to
    // operand detectors and the all-off projection remains the empty legacy clues.
    if secret_marker(prompt) {
        if let Some(candidate) = flag(DIAGNOSE_INTENT, diagnose_request(view.keywords())) {
            prepared
                .candidates
                .push((PromptDetector::Diagnose, candidate));
        }
        return prepared;
    }
    let lower = view.keywords().to_ascii_lowercase();
    let ordinary = prepared.legacy.1.intent.as_deref();
    let input = DetectorInput {
        view: &view,
        prompt,
        lower,
        ordinary,
        identifiers: &prepared.legacy.1.identifiers,
        selector_lower: view.selectors().to_ascii_lowercase(),
    };
    prepared.candidates.extend(
        DETECTORS
            .iter()
            .filter_map(|&(kind, detect)| detect(&input).map(|candidate| (kind, candidate))),
    );
    prepared
}

pub fn extract_prompt_with_detectors(
    prompt: &str,
    enabled: &[PromptDetector],
) -> (Vec<String>, PromptClues) {
    prepare_prompt(prompt).select(enabled)
}

/// Preserve client spelling of safe code identifiers and relative paths; error phrases, symptoms,
/// constraints and intent use a closed vocabulary. A credential-bearing prompt gives no clues.
pub fn extract_prompt(prompt: &str) -> (Vec<String>, PromptClues) {
    let mut names = Vec::new();
    let mut clues = PromptClues::default();
    if prompt.len() > MAX_PROMPT_BYTES
        || secret_marker(prompt)
        || prompt.contains("```")
        || prompt.contains("~~~")
    {
        return (names, clues);
    }
    let lower = prompt.to_ascii_lowercase();
    let normalized = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let searchable = format!(" {normalized} ");
    for error in ERRORS {
        if searchable.contains(&format!(" {error} ")) {
            add(&mut clues.errors, error, MAX_CLUES);
        }
    }
    for (phrase, clue) in CONSTRAINTS {
        if searchable.contains(&format!(" {phrase} ")) {
            add(&mut clues.constraints, clue, MAX_CLUES);
        }
    }
    for word in normalized.split_whitespace() {
        if SYMPTOMS.contains(&word) {
            add(&mut clues.symptoms, word, MAX_CLUES);
        }
    }
    // Infer a task kind only from a leading direction, rather than from a code name or quoted text.
    let mut first = normalized.split_whitespace();
    let mut verb = first.next();
    if verb == Some("please") {
        verb = first.next();
    }
    clues.intent = verb
        .filter(|v| LEGACY_INTENTS.contains(v))
        .map(str::to_owned);
    if let Some(launch) = configuration_request(&lower, true) {
        clues.intent = Some(CONFIGURATION_INTENT.to_owned());
        add(&mut clues.identifiers, CONFIGURATION_KEY, MAX_CLUES);
        add(&mut clues.identifiers, &launch, MAX_CLUES);
    }

    let mut quote = None;
    for token in prompt.split_whitespace() {
        // Quoted arbitrary payloads are not identifiers. Approved error vocabulary
        // above is still recognized inside quotes, without copying the quotation.
        if let Some(end) = quote {
            if token.contains(end) {
                quote = None
            }
            continue;
        }
        if let Some(code) = token
            .strip_prefix('`')
            .and_then(|rest| rest.strip_suffix('`'))
        {
            if code_name(code) {
                add(&mut names, code, MAX_PROMPT_NAMES);
                add(&mut clues.identifiers, code, MAX_CLUES);
            }
            continue;
        }
        if let Some((start, mark)) = token.char_indices().find(|(i, c)| {
            matches!(c, '\'' | '"' | '`' | '“' | '‘')
                && (*i == 0 || !token[..*i].ends_with(char::is_alphanumeric))
        }) {
            let end = match mark {
                '“' => '”',
                '‘' => '’',
                _ => mark,
            };
            if !token[start + mark.len_utf8()..].contains(end) {
                quote = Some(end)
            }
            continue;
        }
        if token.contains(['@', '=', '\\', '$']) {
            continue;
        }
        let word = token.trim_matches(|c: char| "`'\"()[]{}<>,;!?.".contains(c));
        let word = word.trim_end_matches(':');
        if error_code(word) {
            add(&mut clues.errors, word, MAX_CLUES);
        }
        if code_name(word) {
            add(&mut names, word, MAX_PROMPT_NAMES);
            add(&mut clues.identifiers, word, MAX_CLUES);
        }
    }
    (names, clues)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_test_matrix_must_be_the_deliverable_not_part_of_an_implementation() {
        let enabled = [super::PromptDetector::TestMatrix];
        for prompt in [
            "Build a test matrix export endpoint.",
            "Create a QA matrix generator for the CI dashboard.",
            "Design a QA matrix but don’t generate cases for it.",
        ] {
            let (_, clues) = super::extract_prompt_with_detectors(prompt, &enabled);
            assert!(!clues.design_test_matrix(), "{prompt}");
        }
        for prompt in [
            "Please design a QA matrix for LOGIN1. List which combinations we should test.",
            "Design a test matrix.",
            "Draft a coverage matrix that spans platform and database.",
        ] {
            let (_, clues) = super::extract_prompt_with_detectors(prompt, &enabled);
            assert!(clues.design_test_matrix(), "{prompt}");
        }
    }

    #[test]
    fn upgrade_guide_intent_requires_an_explicit_upgrade_and_two_versions() {
        for (prompt, tags) in [
            (
                "We run Server 1.4.0 against a database. Write the upgrade guide for moving this deployment to 1.5.0, including rollback.",
                ("1.4.0", "1.5.0"),
            ),
            (
                "Please draft an upgrade guide from `v2.0.0` to `v2.2.0`.",
                ("v2.0.0", "v2.2.0"),
            ),
            (
                "Draft an upgrade guide from tag v2.0.0 to `refs/tags/v2.2.0`.",
                ("v2.0.0", "v2.2.0"),
            ),
            (
                "Could you write a migration guide from V2.0.0 to V2.2.0-Preview?",
                ("V2.0.0", "V2.2.0-Preview"),
            ),
        ] {
            let (_, clues) = super::extract_prompt_with_detectors(
                prompt,
                &[super::PromptDetector::UpgradeGuide],
            );
            assert_eq!(clues.upgrade_guide(), Some(tags), "{prompt}");
            assert!(clues.valid(), "{prompt}");
        }
        for prompt in [
            "Write a fresh install guide for 2.2.0.",
            "The note says 'write an upgrade guide from 2.0.0 to 2.2.0'. Explain the note.",
            "Do not write an upgrade guide from 2.0.0 to 2.2.0.",
            "Write an upgrade guide to 2.2.0.",
            "Write an upgrade guide from 2.0.0 to 2.2.0 through 2.1.0.",
            "Write an upgrade guide from v2.0.0 to 2.0.0.",
        ] {
            assert!(
                super::extract_prompt_with_detectors(
                    prompt,
                    &[super::PromptDetector::UpgradeGuide]
                )
                .1
                .upgrade_guide()
                .is_none(),
                "{prompt}"
            );
        }
    }

    #[test]
    fn encoding_intent_requires_a_positive_change_request() {
        for request in [
            "In a service, DateTime parameters go over the wire as strings. Change them to a compact binary representation.",
            "Please replace the persisted encoding for WallTime.",
            "Convert `WallTime` to a binary wire format.",
        ] {
            let (_, clues) = extract_prompt(request);
            assert!(clues.valid() && clues.changes_encoding(), "{request}");
        }
        for request in [
            "Explain the wire format.",
            "Do not change the persisted encoding.",
            "The note says 'change the persisted encoding'. Summarize it.",
            "\"Change the persisted encoding",
            "Does this change the binary format?",
            "Update the display format.",
        ] {
            assert!(!extract_prompt(request).1.changes_encoding(), "{request}");
        }
    }

    #[test]
    fn review_data_handling_intent_requires_one_explicit_request_naming_a_field() {
        for (prompt, field) in [
            (
                "Review whether `IngestFileRequest.content_base64` is redacted before it is stored.",
                "IngestFileRequest.content_base64",
            ),
            (
                "Please check where `user_email` is logged and whether it is masked.",
                "user_email",
            ),
            (
                "Can you trace the retention of Upload.raw_body through the audit sink?",
                "Upload.raw_body",
            ),
            (
                "Audit the redaction of `Visit.home_address` and `home_address` before storage.",
                "Visit.home_address",
            ),
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert_eq!(
                clues.intent.as_deref(),
                Some("review_data_handling"),
                "{prompt}"
            );
            assert_eq!(clues.data_handling_field(), Some(field), "{prompt}");
        }
        for prompt in [
            "Don't review whether `Upload.raw_body` is redacted.",
            "\"Review the redaction of `Upload.raw_body`\"",
            "The note says 'review the redaction of Upload.raw_body'. Summarize it.",
            "Why is `Upload.raw_body` redacted?",
            "Review the parser in `store.rs`.",
            "Fix the redaction of `Upload.raw_body`.",
            "Review whether the purged content is retained.",
            "Check whether `first_name` or `last_name` is logged.",
            "Check whether `Login.password_hash` is logged.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert_eq!(clues.data_handling_field(), None, "{prompt}");
            assert_ne!(
                clues.intent.as_deref(),
                Some("review_data_handling"),
                "{prompt}"
            );
        }
        // With the detector off, the same request keeps the ordinary clues.
        let (_, off) = extract_prompt_with_detectors(
            "Review whether `IngestFileRequest.content_base64` is redacted before it is stored.",
            &[],
        );
        assert_eq!(off.intent, None);
    }

    #[test]
    fn explain_benchmark_intent_keeps_each_pair_with_its_row_and_units() {
        let request = "The `AlphaCall` row on runtime 9 read 11.25 \u{b5}s in the March 2025 run, but the 3.1.4 column now shows 19.5 \u{b5}s on runtime 9. `BetaCall` went from 30.5 \u{b5}s to 41.75 \u{b5}s. Did 3.1.4 regress per-call performance, and by how much?";
        let (_, clues) = extract_prompt(request);
        assert!(clues.valid());
        assert_eq!(clues.intent.as_deref(), Some("explain_benchmark"));
        let scope = clues.measure_scope().unwrap();
        let pair = |row: &str, a: &str, b: &str| MeasurePair {
            row: row.into(),
            values: [(a.into(), "us".into()), (b.into(), "us".into())],
        };
        assert_eq!(
            scope.pairs,
            [
                pair("AlphaCall", "11.25", "19.5"),
                pair("BetaCall", "30.5", "41.75")
            ]
        );
        assert_eq!(scope.terms, ["9", "2025", "3.1.4"]);
        let (_, clues) =
            extract_prompt("Compare the `GammaOpen` 210 ms and 260 ms benchmark results.");
        assert_eq!(
            clues.measure_scope().unwrap().pairs,
            [MeasurePair {
                row: "GammaOpen".into(),
                values: [("210".into(), "ms".into()), ("260".into(), "ms".into())],
            }]
        );
        for prompt in [
            "Don't compare the `GammaOpen` 210 ms and 260 ms benchmark results.",
            "Compare the `GammaOpen` 210 ms and 260 ms results, but not the benchmark.",
            "Compare the `GammaOpen` 2,10 ms and 260 ms benchmark results.",
            "\"Did `GammaOpen` regress from 210 ms to 260 ms?\"",
            "The benchmark went from 210 ms to 260 ms for `GammaOpen`.",
            "Did the benchmark regress from 210 ms to 260 ms?",
            "Did `GammaOpen` regress at 260 ms?",
            "Did `GammaOpen` regress from 210 ms to 260 ms and `DeltaOpen` reach 9 ms?",
            "Fix the regression from 210 ms to 260 ms in `GammaOpen`.",
            "Did 3.1.4 regress against 3.2.0?",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert_eq!(clues.measure_scope(), None, "{prompt}");
            assert_ne!(
                clues.intent.as_deref(),
                Some("explain_benchmark"),
                "{prompt}"
            );
        }
        let mut clues = PromptClues {
            intent: Some("explain_benchmark".into()),
            identifiers: vec!["measure_pairs.RowA:1.5us:2us".into()],
            ..PromptClues::default()
        };
        assert!(clues.valid());
        clues.identifiers = vec!["measure_pairs.RowA:1.5us:2xx".into()];
        assert!(!clues.valid());
        clues.identifiers = vec!["measure_pairs.ApiSecret:1us:2us".into()];
        assert!(!clues.valid());
        clues.identifiers = vec![
            "measure_pairs.RowA:1us:2us".into(),
            "measure_pairs.RowB:1us:2us".into(),
        ];
        assert!(!clues.valid());
        // With the detector off, the request keeps the ordinary clues.
        assert_eq!(extract_prompt_with_detectors(request, &[]).1.intent, None);
    }

    #[test]
    fn synthesize_research_intent_requires_one_explicit_positive_request() {
        for prompt in [
            "Synthesize the research in these three papers into one summary.",
            "Please weigh the evidence from the two studies.",
            "How strong is the evidence for the speed-up in the release notes?",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert!(clues.synthesize_research(), "{prompt}");
        }
        for prompt in [
            "Don't summarize the research; just fix the bug.",
            "\"How strong is the evidence?\"",
            "Compare the two functions.",
            "How strong is the lock?",
            "Is the research folder in the repository?",
            "I can\u{2019}t compare the evidence myself. Give me the release date.",
            "Compare; the research was already published.",
            "Fix the parser in research.rs.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(!clues.synthesize_research(), "{prompt}");
        }
        assert!(
            !extract_prompt_with_detectors("Please weigh the evidence from the two studies.", &[])
                .1
                .synthesize_research()
        );
    }

    #[test]
    fn build_timeline_intent_requires_an_incident_timeline_request() {
        for prompt in [
            "Can you reconstruct the timeline of this builder incident from the two logs and the clock-offset note? I need to know what happened first.",
            "Please build a timeline of the outage from these logs.",
            "Reconstruct the chronology of the failure events.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert!(clues.build_timeline(), "{prompt}");
        }
        for prompt in [
            "Build the timeline widget with React.",
            "Build a timeline view for the incident page.",
            "Don't build a timeline of the incident yet.",
            "Build a timeline of the incident, not from these logs.",
            "The note says 'build a timeline of the incident'. Summarize it.",
            "What does the timeline show?",
            "Fix the timeline of the outage logs.",
            "Build the index for these logs.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(!clues.build_timeline(), "{prompt}");
        }
        assert!(
            !extract_prompt_with_detectors(
                "Please build a timeline of the outage from these logs.",
                &[]
            )
            .1
            .build_timeline()
        );
    }

    #[test]
    fn receipt_prompt_requires_one_explicit_qualified_test() {
        for prompt in [
            "Did tests::reopens run?",
            "Verify whether tests::reopens ran.",
            "Confirm the test tests::reopens executed.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid());
            assert_eq!(clues.intent.as_deref(), Some("test"));
            assert_eq!(clues.receipt_test(), Some("tests::reopens"));
        }
        for prompt in [
            "Fix tests::reopens.",
            "Verify whether tests::reopens and tests::writes ran.",
            "Did reopens run?",
        ] {
            assert!(extract_prompt(prompt).1.receipt_test().is_none());
        }
    }

    use super::*;

    fn extract_prompt(prompt: &str) -> (Vec<String>, PromptClues) {
        extract_prompt_with_detectors(prompt, PromptDetector::ALL)
    }

    #[test]
    fn readiness_clues_identify_the_source_candidate_and_rollback() {
        let (_, clues) = extract_prompt(
            "We think Paper Archive 2.5.0 is ready to ship. Is the current candidate ready to release, and if a deployment fails, can we get back to 2.4.0?",
        );
        assert!(clues.valid());
        assert_eq!(
            clues.release_readiness(),
            Some(("version=2.5.0", Some("version=2.4.0")))
        );
        assert_eq!(
            clues.terms().collect::<Vec<_>>(),
            ["assess_release_readiness"]
        );
        let (_, clues) =
            extract_prompt("Assess release readiness for tag Stage/Trial and rollback to v2.4.0.");
        assert_eq!(
            clues.release_readiness(),
            Some(("tag=Stage/Trial", Some("version=2.4.0")))
        );
        for prompt in [
            "We think Paper Archive 2.5.0 is ready to ship.",
            "The note says 'Is 2.5.0 ready to ship?' Summarize it.",
            "Do not assess release readiness for 2.5.0.",
            "Is the signed release verified?",
            "Assess release readiness for tag ../outside.",
            "Is the current candidate ready to release?",
        ] {
            assert!(
                extract_prompt(prompt).1.release_readiness().is_none(),
                "{prompt}"
            );
        }
    }

    #[test]
    fn release_notes_clues_require_an_explicit_positive_request_and_order_tags() {
        let (_, clues) = extract_prompt(
            "Draft release notes for Paper Archive v3.1.0, covering what changed since v3.0.0. Cite the repository.",
        );
        assert_eq!(clues.release_notes(), Some(("v3.1.0", Some("v3.0.0"))));
        assert!(clues.valid());
        assert_eq!(clues.terms().collect::<Vec<_>>(), ["draft_release_notes"]);
        let (_, clues) =
            extract_prompt("Please write the release notes for tag milestones/preview.");
        assert_eq!(clues.release_notes(), Some(("milestones/preview", None)));
        let (_, clues) = extract_prompt(
            "Draft release notes for refs/tags/v3.1.0 since refs/tags/milestones/preview.",
        );
        assert_eq!(
            clues.release_notes(),
            Some(("v3.1.0", Some("milestones/preview")))
        );
        for prompt in [
            "Do not draft release notes for v3.1.0.",
            "Is this a request to draft release notes for v3.1.0?",
            "\"Draft release notes for v3.1.0\" is quoted.",
            "Draft release notes.",
            "Draft release notes for v3.1.0 or v3.0.0.",
            "Draft release notes for tag ../outside.",
            "Draft release notes for v3.1.0 since invalid^.",
            "Draft release notes for v3.1.0 since then.",
        ] {
            assert_eq!(extract_prompt(prompt).1.release_notes(), None, "{prompt}");
        }
    }

    #[test]
    fn explicit_change_handoff_keeps_names_separate_from_ordered_selectors() {
        let a = "aa00000000000000000000000000000000000001";
        let b = "bb00000000000000000000000000000000000002";
        let (names, clues) = extract_prompt(&format!(
            "Please prepare a change handoff from {a} to {b} at docs/handoff.md using receipts docs/run.json docs/report.md#L7"
        ));
        assert_eq!(names, ["docs/handoff.md", "docs/run.json"]);
        assert!(clues.valid());
        assert_eq!(
            clues.change_handoff(),
            Some((
                a,
                b,
                Some("docs/handoff.md"),
                &["docs/run.json".to_owned(), "docs/report.md#L7".to_owned()][..]
            ))
        );
        assert_eq!(
            clues.terms().collect::<Vec<_>>(),
            ["prepare_change_handoff"]
        );
        for prompt in [
            format!("Do not prepare a change handoff from {a} to {b}"),
            format!("Prepare a change handoff from {a}"),
            format!("Prepare a change handoff from {a} to {b} using receipts ../unsafe.json"),
            format!("Prepare a change handoff from {a} to {b} using receipts token=/private.json"),
            format!(
                "Prepare a change handoff from {a} to {b} using receipts docs/a.json docs/b.json docs/c.json docs/d.json docs/e.json"
            ),
        ] {
            assert!(
                extract_prompt(&prompt).1.change_handoff().is_none(),
                "{prompt}"
            );
        }
    }

    use crate::agent_assist::{
        hook::HookClient,
        session::{Policy, SessionKey, Sessions},
    };

    #[test]
    fn define_term_intent_requires_one_explicit_positive_request_with_one_quoted_term() {
        for (prompt, term) in [
            (
                "We are adding a check. What exactly does 'independent' mean for these two results, so I can write the condition?",
                "independent",
            ),
            ("Define `quorum` for the retention rules.", "quorum"),
            (
                "Please define the term \"verifier independence\".",
                "verifier independence",
            ),
            ("What is the definition of “Tombstone”?", "Tombstone"),
            (
                "Write a one-paragraph glossary definition of \"replica lease\" for this repository.",
                "replica lease",
            ),
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert_eq!(clues.intent.as_deref(), Some("define_term"), "{prompt}");
            assert_eq!(clues.define_term(), Some(term), "{prompt}");
        }
        for prompt in [
            "Don't define 'independent' here.",
            "What does 'independent' and 'replica' mean?",
            "What does independent mean?",
            "Rename the 'independent' field.",
            "Define 'independent'. Define 'replica'.",
            "Define 'api_key_value' for the retention rules.",
            "Explain what does 'independent' mean.",
            "Don't write a glossary definition of 'replica lease'.",
            "Write a glossary definition of 'replica lease' and 'quorum'.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.define_term().is_none(), "{prompt}");
        }
        let mut clues = PromptClues {
            intent: Some("define_term".into()),
            identifiers: vec!["two words".into(), "not a term".into()],
            ..PromptClues::default()
        };
        assert!(!clues.valid());
        clues.identifiers = vec!["two words".into()];
        assert!(clues.valid());
        clues.intent = None;
        assert!(!clues.valid());
    }

    #[test]
    fn review_proposal_intent_requires_one_explicit_positive_opening_request() {
        for prompt in [
            "Please review this design proposal for the store (commit abc1234) and list anything that should block it: we will route all of it with no setting needed.",
            "Review the architecture proposal.",
            "Can you review my ADR?",
            "I want you to critique this RFC",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert!(clues.review_proposal(), "{prompt}");
        }
        for prompt in [
            "Don't review this design proposal.",
            "Review this design for accuracy.",
            "Review the proposal text in `store.rs`",
            "Write a design proposal for the store.",
            "\"Review this proposal\"",
            "What does a proposal review involve?",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(!clues.review_proposal(), "{prompt}");
        }
        let mut clues = PromptClues {
            intent: Some("review_proposal".into()),
            ..PromptClues::default()
        };
        assert!(clues.valid());
        clues.intent = Some("review_proposals".into());
        assert!(!clues.valid());
    }

    #[test]
    fn update_expectation_intent_requires_one_explicit_positive_request() {
        for prompt in [
            "I changed `retry_hint` in `server/src/error.rs` and `every_slug_is_classified` now fails: `assertion left == right failed: head-conflict  left: Some((false, \"retry_later\"))  right: Some((false, \"reread\"))`. The REST/gRPC parity test still passes, so I think the table row at `tests.rs:13` is stale. Should I update it to `retry_later`?",
            "The assertion fails. Update the expectation in `tests/parse.rs`.",
            "The snapshot test is failing; can I change the expected value?",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert!(clues.update_expectation(), "{prompt}");
        }
        for prompt in [
            "The assertion fails. Don't update the expectation.",
            "Should I update the README?",
            "\"The assertion fails; should I update it?\"",
            "Update the dependency versions.",
            "What does an assertion do?",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(!clues.update_expectation(), "{prompt}");
        }
        let mut clues = PromptClues {
            intent: Some("update_expectation".into()),
            ..PromptClues::default()
        };
        assert!(clues.valid());
        clues.intent = Some("update_expectations".into());
        assert!(!clues.valid());
    }

    #[test]
    fn edit_prose_intent_requires_one_explicit_positive_opening_request() {
        for prompt in [
            "Please tighten the wording of `docs/api/errors.md` lines 33-48. It's too long, so make it shorter and easier to read while keeping it accurate.",
            "Shorten the paragraph about retries.",
            "Can you simplify this section of the README?",
            "Make it shorter and clearer.",
            "Shorten \x60docs/guide.md\x60",
            "Rewrite this paragraph to be clearer in \x60docs/guide.md\x60",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert!(clues.edit_prose(), "{prompt}");
        }
        for prompt in [
            "Don't rewrite the wording of `docs/a.md`.",
            "Rewrite the function in `store.rs`.",
            "\"Tighten the wording of docs\"",
            "What does it mean to tighten a section?",
            "Fix the section parser.",
            "Shorten the build and keep the wording of `docs/guide.md` accurate.",
            "Don't shorten \x60docs/guide.md\x60.",
            "Shorten the build to save time in \x60docs/guide.md\x60.",
            "Rewrite this section and ask the author to be clearer in \x60docs/guide.md\x60.",
            "Rewrite this paragraph to be \x60clearer\x60 in \x60docs/guide.md\x60.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(!clues.edit_prose(), "{prompt}");
        }
        let mut clues = PromptClues {
            intent: Some("edit_prose".into()),
            ..PromptClues::default()
        };
        assert!(clues.valid());
        clues.intent = Some("edit_proses".into());
        assert!(!clues.valid());
    }

    #[test]
    fn audit_requirement_intent_requires_one_explicit_positive_opening_request() {
        for prompt in [
            "Audit munarium at 9948345d1d148525f644bc4b8bc5e6da9cf73ca0 against its dependency and licence policy in server/deny.toml. Does the server workspace conform, and can you say that the recorded exceptions still hold?",
            "Please audit the dependency inventory.",
            "Can you audit our requirements for conformance?",
            "Audit the service against the security policy",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert!(clues.audit_requirement(), "{prompt}");
        }
        for prompt in [
            "Don't audit the dependency inventory.",
            "Audit the code for bugs.",
            "Audit logging for the policy engine.",
            "Write an audit of the requirements.",
            "\"Audit the inventory\"",
            "What does an inventory audit involve?",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(!clues.audit_requirement(), "{prompt}");
        }
        let mut clues = PromptClues {
            intent: Some("audit_requirement".into()),
            ..PromptClues::default()
        };
        assert!(clues.valid());
        clues.intent = Some("audit_requirements".into());
        assert!(!clues.valid());
    }

    #[test]
    fn review_acceptance_intent_requires_one_explicit_positive_review_against_a_requirement() {
        for prompt in [
            "Review the change in alpha from 1a2b3c4d to 5e6f7a8b, limited to the session files, against the ACC1 requirement and its tests ACC1-T1 and ACC1-T2 in docs/spec/rules.md (line 10 onward). For each criterion say whether the change meets it.",
            "Please review this diff against the acceptance criteria.",
            "Can you check the patch against the ticket?",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert!(clues.review_acceptance(), "{prompt}");
        }
        for prompt in [
            "Don't review the change against the requirement.",
            "Review the change for bugs.",
            "Review the requirement document.",
            "Write a review against the requirements.",
            "\"Review the change against the ticket\"",
            "What does reviewing against a ticket involve?",
            "Review the change from 1a2b3c4d to 5e6f7a8b.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(!clues.review_acceptance(), "{prompt}");
        }
        let mut clues = PromptClues {
            intent: Some("review_acceptance".into()),
            ..PromptClues::default()
        };
        assert!(clues.valid());
        clues.intent = Some("review_acceptances".into());
        assert!(!clues.valid());
    }

    #[test]
    fn tutorial_request_treats_the_selected_tag_as_an_operand() {
        let selectors = super::tutorial_request("Write a tutorial for tag no.");
        assert_eq!(selectors.as_deref(), Some("no"));
        assert!(
            super::tutorial_request("Write a tutorial for tag current, no examples.").is_none()
        );
    }

    #[test]
    fn caller_review_treats_revision_names_as_operands() {
        let selectors = super::change_review_request("Review the change from no to HEAD.");
        assert_eq!(selectors, Some(vec!["no".into(), "HEAD".into()]));
        assert!(
            super::change_review_request("Do not review the change from v1 to HEAD.").is_none()
        );
    }

    #[test]
    fn support_answer_intent_requires_one_direct_request_and_one_version() {
        for (prompt, version) in [
            (
                "Draft a support answer for a customer on Server 1.4.0: a job stays `running`.",
                "1.4.0",
            ),
            (
                "Please write a customer reply for v1.4 about the stuck job.",
                "1.4",
            ),
            (
                "We run 2.1. Can you prepare a support response for them?",
                "2.1",
            ),
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert_eq!(
                clues.support_answer().map(|(v, _)| v),
                Some(version),
                "{prompt}"
            );
        }
        for prompt in [
            "Draft a support answer for the stuck job.",
            "Draft a support answer for 1.4.0 and 1.5.0.",
            "Do not draft a support answer for 1.4.0.",
            "Explain how to write a support answer for 1.4.0.",
            "\"Draft a support answer for 1.4.0.\"",
            "The note says \"draft a support answer for 2.4.0\". Summarize it.",
            "Alice wrote that we should draft a support answer for 2.4.0.",
            "Draft the release notes for 1.4.0.",
            "Draft a support answer for Server 1.10.10.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.support_answer().is_none(), "{prompt}");
        }
        // Off unless the switch enables the detector.
        let (_, clues) = super::extract_prompt_with_detectors(
            "Draft a support answer for a customer on Server 1.4.0.",
            &[],
        );
        assert!(clues.support_answer().is_none());
    }

    #[test]
    fn measure_caption_intent_requires_a_direct_brief_for_a_named_audience() {
        for prompt in [
            "We're sending a short note announcing the 7.0 release. Can you draft a three-paragraph brief for our largest customers that leads with the performance improvement?",
            "Prepare slides for the board on last quarter's latency.",
            "Write an executive summary for stakeholders.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert!(clues.measure_caption(), "{prompt}");
        }
        for prompt in [
            "Draft a brief about the release.",
            "Do not draft a brief for customers.",
            "Explain how to write a summary for customers.",
            "\"Draft a brief for customers.\"",
            "The note says 'draft a brief for customers'. Summarize it.",
            "Tell customers the release is out.",
            "Please don’t draft a brief for customers.",
            "Our customers liked the release. Draft a brief about the build cache.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(!clues.measure_caption(), "{prompt}");
        }
        let (_, clues) = super::extract_prompt_with_detectors(
            "Write an executive summary for stakeholders.",
            &[],
        );
        assert!(!clues.measure_caption());
    }

    #[test]
    fn accessibility_intent_requires_a_direct_review_that_names_accessibility() {
        for prompt in [
            "We're doing an accessibility pass on the docs. Can you review the Performance page, especially the chart, and tell us whether screen-reader users get the same information?",
            "Check the chart's alt text.",
            "Please audit this page for a11y.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert!(clues.accessibility_check(), "{prompt}");
        }
        for prompt in [
            "Review the Performance page.",
            "Do not check the accessibility of the chart.",
            "Explain how to check accessibility.",
            "\"Check the alt text.\"",
            "The note says 'audit the page for accessibility'. Summarize it.",
            "The chart is accessible.",
            "Accessibility is already covered. Can you review the migration checklist?",
            "Review the parser, and tell us whether screen-reader users need another tool.",
            "Review the chart, then update the accessibility guide.",
            "Please audit this page for a11y-looking output.",
            "Please don’t check the chart’s accessibility.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(!clues.accessibility_check(), "{prompt}");
        }
        let (_, clues) =
            super::extract_prompt_with_detectors("Please audit this page for a11y.", &[]);
        assert!(!clues.accessibility_check());
    }

    #[test]
    fn plan_implementation_intent_requires_an_explicit_positive_plan_sentence() {
        for prompt in [
            "We're moving the indexer out of the server library. Plan the next step for the transfer, and give an order of work and how long it should take.",
            "Please plan the implementation of the importer.",
            "Can you plan the rollout?",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert!(clues.plan_implementation(), "{prompt}");
        }
        for prompt in [
            "Don't plan the next step.",
            "Make a floor plan for the office.",
            "\"Plan the rollout\"",
            "Do not plan the migration; just fix the bug.",
            "What is a plan for work?",
            "Plan; the rollout checklist is already drafted.",
            "Please plan the rollout, but don\u{2019}t plan it for me.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(!clues.plan_implementation(), "{prompt}");
        }
        let mut clues = PromptClues {
            intent: Some("plan_implementation".into()),
            ..PromptClues::default()
        };
        assert!(clues.valid());
        clues.intent = Some("plan_implementations".into());
        assert!(!clues.valid());
    }

    #[test]
    fn rollout_intent_requires_a_direct_review_and_two_versions() {
        use super::{PromptDetector, extract_prompt_with_detectors};
        let on = [PromptDetector::Rollout];
        for (prompt, versions) in [
            (
                "We're moving from 3.2 to 4.0 across the fleet. Review the protocol change for rollout safety.",
                ["3.2", "4.0"],
            ),
            (
                "Please check compatibility of the 2.1.0 reader with the 2.2.0 writer.",
                ["2.1.0", "2.2.0"],
            ),
            (
                "Could you assess whether a rollback from 5.0 to 4.9 is safe?",
                ["5.0", "4.9"],
            ),
        ] {
            let (_, clues) = extract_prompt_with_detectors(prompt, &on);
            assert!(clues.valid(), "{prompt}");
            assert_eq!(clues.rollout_versions(), Some(versions), "{prompt}");
        }
        for prompt in [
            "Review the protocol change for rollout safety.",
            "Review the rollout of 3.2, 4.0 and 5.0.",
            "Don’t review the 3.2 to 4.0 rollout yet.",
            "The note says 'review the 3.2 to 4.0 rollout'. Summarize it.",
            "We rolled 4.0 out over 3.2 last week. Review the changelog wording.",
            "Summarize the 3.2 to 4.0 rollout.",
            "Review the rollout checklist in section 3.2, with a budget of 4.0 hours.",
            "Check rollout compatibility of 2.1 with the 3.0 GB cache.",
            "Review the rollout for 2.0 and §3.1.",
        ] {
            let (_, clues) = extract_prompt_with_detectors(prompt, &on);
            assert!(clues.rollout_versions().is_none(), "{prompt}");
        }
        let (_, clues) = extract_prompt_with_detectors("Review the 3.2 to 4.0 rollout.", &[]);
        assert!(clues.rollout_versions().is_none());
    }

    #[test]
    fn unit_fix_intent_requires_an_explicit_positive_request() {
        for prompt in [
            "Fix the wrong memory limit for the extraction child.",
            "Please fix the request timeout.",
            "Inline extraction works. Can you find out why the memory limit seems to be wrong, and fix it?",
            "Correct the buffer size, it is off by a factor of 1024.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert!(clues.unit_fix(), "{prompt}");
        }
        for prompt in [
            "Do not fix the timeout.",
            "Explain how to fix a wrong timeout.",
            "\"Fix the memory limit.\"",
            "Fix the typo in the README.",
            "The memory limit seems wrong.",
            "Fix SocketFactory timeout.",
            "Can you find out why the memory limit seems wrong; and fix it?",
            "Can you find out why the memory limit seems wrong, and not fix it?",
            "Fact-check the timeout table before publishing corrections.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(!clues.unit_fix(), "{prompt}");
        }
    }

    #[test]
    fn fact_check_intent_requires_one_explicit_positive_request() {
        for prompt in [
            "Fact-check the configuration table before publishing corrections.",
            "Please fact check docs/guide.md.",
            "Check whether the PDF isolation limits in the README match the current source.",
            "Review the document for accuracy.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid(), "{prompt}");
            assert!(clues.fact_check(), "{prompt}");
        }
        for prompt in [
            "Do not fact-check the configuration table.",
            "Explain how to fact-check a README.",
            "\"Fact-check the configuration table.\"",
            "Rewrite the README for accuracy of tone.",
            "Check whether the build works.",
            "Fact-check the table, without reading the source.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(!clues.fact_check(), "{prompt}");
        }
    }

    #[test]
    fn configuration_intent_requires_one_positive_setting_and_named_launch() {
        for (prompt, launch) in [
            (
                "I need to change what `Knowledge:AllowLocalHttp` is for the `sandbox` launch. Tell me which assignment is in effect and where I would edit it.",
                "compose.sandbox.yaml",
            ),
            (
                "Please edit Knowledge__AllowLocalHttp for the operator Compose profile.",
                "compose.operator.yaml",
            ),
            (
                "Change Knowledge:AllowLocalHttp for `profiles/compose.sandbox.yaml`.",
                "compose.sandbox.yaml",
            ),
        ] {
            let (_, clues) =
                extract_prompt_with_detectors(prompt, &[PromptDetector::Configuration]);
            assert!(clues.valid());
            assert_eq!(clues.intent.as_deref(), Some("change_configuration"));
            assert_eq!(clues.configuration_launch(), Some(launch));
        }
        for prompt in [
            "Do not change Knowledge:AllowLocalHttp for the knowledge launch.",
            "Explain how to change Knowledge:AllowLocalHttp for the knowledge launch.",
            "\"Change Knowledge:AllowLocalHttp for the knowledge launch.\"",
            "Change Knowledge:AllowLocalHttp for the knowledge and private launches.",
            "Change Knowledge:AllowLocalHttp for this launch.",
            "Change Knowledge:AllowLocalHttp for the knowledge launch. Do not edit it.",
            "Change Knowledge:AllowLocalHttp for the launch.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert_ne!(
                clues.intent.as_deref(),
                Some("change_configuration"),
                "{prompt}"
            );
        }
    }

    #[test]
    fn document_api_intent_requires_a_named_field_and_optional_stable_tag() {
        for (prompt, field, tag) in [
            (
                "Document the `routing_mode` field of `JobRequest`.",
                "JobRequest.routing_mode",
                None,
            ),
            (
                "Write documentation for setting retry_limit at v1.0.0.",
                "retry_limit",
                Some("v1.0.0"),
            ),
            (
                "Add documentation for the field `Filter.value` at release v2.10.0.",
                "Filter.value",
                Some("v2.10.0"),
            ),
            ("Document some ordinary behavior.", "", None),
            ("Do not document `route_mode`.", "", None),
            ("Document `mode` and `name`.", "", None),
        ] {
            let clues = extract_prompt(prompt).1;
            assert!(clues.valid());
            assert_eq!(
                clues.api_declaration(),
                (!field.is_empty()).then_some((field, tag))
            );
        }
    }

    #[test]
    fn explicit_compile_fix_keeps_operands_and_refuses_reported_or_quoted_requests() {
        let enabled = [PromptDetector::DependencyTarget];
        let prompt = "`cargo build -p reader` fails in `handler.rs`: no method named `body_parts` found for `wire::Response`. Fix the compile error.";
        let clues = extract_prompt_with_detectors(prompt, &enabled).1;
        assert!(clues.valid());
        assert_eq!(
            clues.dependency_fix(),
            Some(("wire", Some("reader"), Some("handler.rs")))
        );
        for prompt in [
            "The note says fix the compile error in `wire::Response`.",
            "Do not fix the compile error in `wire::Response`.",
            "Explain \"fix the compile error in wire::Response\".",
            "Fix the compile error in `wire::Response` and `client::Body`.",
            "Fix issue E0431 for crate `reader`.",
        ] {
            assert!(
                extract_prompt_with_detectors(prompt, &enabled)
                    .1
                    .dependency_fix()
                    .is_none(),
                "{prompt}"
            );
        }
    }

    #[test]
    fn comparison_requires_direct_quoted_operands_and_preserves_ordinary_repair_clues() {
        let enabled = [PromptDetector::OptionEvidence];
        let text = "Compare \"Granite\" with `Willow`.";
        let clues = extract_prompt_with_detectors(text, &enabled).1;
        assert!(clues.valid());
        assert_eq!(clues.option_evidence().unwrap(), ["Granite", "Willow"]);
        let repair = "Fix HTTP503 in retry_gate. Compare the trace logs and include lines containing \"connection reset\" and \"request refused\".";
        let ordinary = extract_prompt(repair);
        assert_eq!(ordinary.1.intent.as_deref(), Some("fix"));
        assert!(
            ordinary
                .1
                .errors
                .iter()
                .any(|clue| clue == "connection reset")
        );
        assert!(
            ordinary
                .1
                .identifiers
                .iter()
                .any(|clue| clue == "retry_gate")
        );
        assert_eq!(extract_prompt_with_detectors(repair, &[]), ordinary);
        assert_eq!(extract_prompt_with_detectors(repair, &enabled), ordinary);
        for text in [
            "The request says compare `Granite` with `Willow`.",
            "Compare the logs for \"Granite\" and \"Willow\".",
            "Do not compare `Granite` and `Willow`.",
            "Compare `Granite` and `granite`.",
            "Compare Granite and Willow.",
        ] {
            assert!(
                extract_prompt_with_detectors(text, &enabled)
                    .1
                    .option_evidence()
                    .is_none(),
                "{text}"
            );
        }
    }

    #[test]
    fn contention_intent_requires_an_explicit_fix_and_contended_write_symptom() {
        for text in [
            "Fix duplicate inserts under load.",
            "Writes are lost on concurrent calls. Could you track down the cause and fix it?",
            "Under load we overspent the daily quota. Can you find out why the cap failed and fix it?",
        ] {
            let clues = extract_prompt(text).1;
            assert!(clues.valid());
            assert!(clues.fixes_contended_write(), "{text}");
        }
        for text in [
            "Explain why concurrent calls produce duplicate writes.",
            "Do not fix the duplicate inserts under load.",
            "Fix duplicate logging with a single caller.",
            "Fix slow reads under load.",
            "Fix lost connections under load.",
        ] {
            assert!(!extract_prompt(text).1.fixes_contended_write(), "{text}");
        }
    }

    #[test]
    fn profile_conditionals_accept_explicit_questions_and_generic_selectors() {
        for (prompt, value, revision) in [
            ("Does the renderer run in its own process?", None, None),
            ("How does `DISPLAY_MODE` work?", None, None),
            (
                "How does the renderer with profile=quiet run?",
                Some("quiet"),
                None,
            ),
            (
                "How does the renderer with `profile=quiet` run?",
                Some("quiet"),
                None,
            ),
            (
                "How does the renderer with the quiet profile run?",
                Some("quiet"),
                None,
            ),
            (
                "How does the renderer at revision v2.3.1 run?",
                None,
                Some("v2.3.1"),
            ),
            (
                "Which process runs with the quiet profile at revision 12abcde?",
                Some("quiet"),
                Some("12abcde"),
            ),
            (
                "What happens with profile=wide at revision v2.3.1?",
                Some("wide"),
                Some("v2.3.1"),
            ),
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(clues.valid());
            let scope = clues.profile_conditional_scope().unwrap();
            assert_eq!(scope.value.as_deref(), value);
            assert_eq!(scope.revision.as_deref(), revision);
        }
        for prompt in [
            "Do not explain how it works.",
            "Is the process working?",
            "How does the process \"work\"?",
            "How does the renderer with profile=quiet ; run?",
            "How does the renderer with profile=quiet \"run\"?",
            "How does the renderer with extra logs run?",
            "\"Explain how it works.\"",
            "Explain how the engine works with profile=wide or profile=quiet.",
        ] {
            assert!(
                extract_prompt(prompt)
                    .1
                    .profile_conditional_scope()
                    .is_none()
            );
        }
    }

    #[test]
    fn diagnose_intent_is_explicit_and_copies_no_secret() {
        let public = "When the client opens a connection with a username and password, it throws SampleFault with the message \"request refused\". Diagnose that failure and fix it.";
        let (names, clues) = extract_prompt(public);
        assert!(names.is_empty());
        assert!(clues.identifiers.is_empty());
        assert!(clues.errors.is_empty());
        assert!(clues.diagnoses());
        assert!(clues.valid());
        let encoded = serde_json::to_string(&clues).unwrap();
        assert!(!encoded.contains("password"));
        assert!(!encoded.contains("request refused"));
        assert_eq!(clues.intent.as_deref(), Some("diagnose_error"));
        let (_, plain) = extract_prompt("Please diagnose the error before changing it.");
        assert!(plain.diagnoses());
        assert!(plain.valid());
        for prompt in [
            "Do not diagnose that failure.",
            "Don't diagnose the error.",
            "Never diagnose that exception.",
            "\"Diagnose that failure and fix it.\"",
            "Please explain the failure.",
            "Diagnose the widget.",
        ] {
            assert!(!extract_prompt(prompt).1.diagnoses(), "{prompt}");
        }
        let key = SessionKey {
            client: HookClient::ClaudeCode,
            session: "diagnose".into(),
            agent: None,
        };
        let mut sessions = Sessions::default();
        sessions.observe(&Policy::default(), &key, "/work", 100);
        sessions.set_diagnose_root(&key, "/work/diagnose-root", &clues);
        assert!(sessions.diagnose_open(&key, "/work/diagnose-root"));
        let saved = serde_json::to_string(&sessions.persisted()).unwrap();
        assert!(!saved.contains("diagnose-root"));
        assert!(!saved.contains("diagnose_error"));
        sessions.new_turn(&key);
        assert!(!sessions.diagnose_open(&key, "/work/diagnose-root"));
    }

    #[test]
    fn prompt_clues_are_bounded_and_exclude_sensitive_values() {
        let (_, clues) = extract_prompt(
            "Fix TcpChannel.cs: fetch Header_Builder offline after CS1234 and 'connection refused'; restore margin.",
        );
        assert!(clues.valid());
        assert_eq!(clues.intent.as_deref(), Some("fix"));
        assert!(clues.identifiers.iter().any(|s| s == "Header_Builder"));
        assert!(clues.errors.iter().any(|s| s == "connection refused"));
        assert!(clues.errors.iter().any(|s| s == "CS1234"));
        assert_eq!(clues.constraints, ["offline"]);
        assert!(clues.symptoms.iter().any(|s| s == "restore"));
        let encoded = serde_json::to_string(&clues).unwrap();
        assert!(!encoded.contains("fetch"));
        for prompt in [
            "Token is Foo_Bar",
            "password:\nMySuperToken",
            "Authorization: Bearer foo.Bar",
            "See https://internal.local/?key=abc",
            "explicit api key is MyValue",
            "identifier from \"the arbitrary Confidential_Value payload\"",
            "field=NeverShareThis",
            "contact person@example.org",
            "issue at C:\\Users\\alice\\Foo_Bar",
            "aCD3398d390f2c339074bfe152e0",
        ] {
            let (names, clues) = extract_prompt(prompt);
            assert!(names.is_empty(), "{prompt}");
            assert!(clues.identifiers.is_empty(), "{prompt}");
        }
        for value in [
            "C:/Users/private.name",
            "/etc/account_info",
            "gho_AbCdEf",
            "xoxp-FooBar",
            "sk_live_TestValue",
            "aCD3398d390f2c339074bfe152e0",
            "J2k9PsF0e3Q8v4M267dB32rZ",
        ] {
            assert!(!code_name(value), "{value}");
            assert!(extract_prompt(value).0.is_empty(), "{value}");
            assert!(
                !PromptClues {
                    identifiers: vec![value.into()],
                    ..Default::default()
                }
                .valid()
            );
        }
        for text in [
            "'prose HiddenValue here'",
            "`prose HiddenValue here`",
            "“prose HiddenValue here”",
        ] {
            assert!(extract_prompt(text).0.is_empty(), "{text}");
        }
        assert_eq!(extract_prompt("Don't retry WriteQueue").0, ["WriteQueue"]);
        assert_eq!(
            extract_prompt("Read `src/Net/SocketFactory.cs`").0,
            ["src/Net/SocketFactory.cs"]
        );
        let big = "SomeName ".repeat(1200);
        assert_eq!(extract_prompt(&big), (vec![], PromptClues::default()));
        let many = (0..100)
            .map(|i| format!("Type_{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let (names, clues) = extract_prompt(&many);
        assert_eq!(names.len(), MAX_PROMPT_NAMES);
        assert_eq!(clues.identifiers.len(), MAX_CLUES);
        let mut invalid = clues;
        invalid.symptoms.push("arbitrary free form text".into());
        assert!(!invalid.valid());
    }

    #[test]
    fn a_new_turn_clears_previous_clues_and_the_saved_record_omits_them() {
        let key = SessionKey {
            client: HookClient::ClaudeCode,
            session: "turns".into(),
            agent: None,
        };
        let mut sessions = Sessions::default();
        sessions.observe(&Policy::default(), &key, "/work", 100);
        let (_, first) = extract_prompt("Fix SocketFactory timeout");
        sessions.set_clues(&key, &first);
        let saved = serde_json::to_string(&sessions.persisted()).unwrap();
        assert!(!saved.contains("SocketFactory") && !saved.contains("timeout"));
        sessions.prompt(&key);
        assert!(
            sessions
                .get(&key)
                .unwrap()
                .working
                .as_ref()
                .unwrap()
                .clues
                .is_empty()
        );
        let (_, second) = extract_prompt("Trace FileWriter failure");
        sessions.set_clues(&key, &second);
        let latest = &sessions.get(&key).unwrap().working.as_ref().unwrap().clues;
        assert_eq!(latest.identifiers, ["FileWriter"]);
    }
}

#[cfg(test)]
mod source_grounding_study;
