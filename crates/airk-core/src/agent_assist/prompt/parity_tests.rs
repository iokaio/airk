// SPDX-License-Identifier: Apache-2.0
//! Compare switch-off prompt extraction with the reviewed pre-Bearing snapshot.
use serde::Deserialize;
use std::collections::BTreeSet;

use super::{PromptClues, PromptDetector, extract_prompt, extract_prompt_with_detectors};
use crate::agent_assist::settings::AssistSettings;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    baseline: String,
    prompts: Vec<Prompt>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prompt {
    id: String,
    prompt: String,
    expected: (Vec<String>, PromptClues),
    allowed_intent: Option<String>,
    enabled_identifiers: Option<Vec<String>>,
    enabled_control_intent: Option<String>,
}

fn fixture() -> Fixture {
    let fixture: Fixture =
        serde_json::from_str(include_str!("parity_fixture.json")).expect("valid parity fixture");
    assert_eq!(fixture.baseline, "3677cef65001965ab6905697aa0b682d0036222b");
    assert_eq!(fixture.prompts.len(), 196);
    let ids = fixture
        .prompts
        .iter()
        .map(|row| &row.id)
        .collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), fixture.prompts.len());
    fixture
}

#[test]
fn switch_off_prompt_parity() {
    let Fixture { baseline, prompts } = fixture();
    let mut mismatches = Vec::new();
    let enabled = PromptDetector::configured(&AssistSettings::default());
    assert!(enabled.is_empty());
    for row in prompts {
        let ordinary = extract_prompt(&row.prompt);
        let no_enabled = extract_prompt_with_detectors(&row.prompt, &enabled);
        if ordinary != row.expected || no_enabled != row.expected {
            mismatches.push(format!(
                "{}: {:?} != {:?}",
                row.id, no_enabled, row.expected
            ));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{baseline}\n{}",
        mismatches.join("\n")
    );
}

// Expected case labels are independent of registry ordering and its settings predicates.
fn intent(detector: PromptDetector) -> &'static str {
    match detector {
        PromptDetector::AcceptanceReview => "review_acceptance",
        PromptDetector::PlanCheck => "plan_implementation",
        PromptDetector::Rollout => "review_rollout",
        PromptDetector::ApiDeclaration => "document_api",
        PromptDetector::OptionEvidence => "compare_options",
        PromptDetector::DependencyTarget => "fix_compile_error",
        PromptDetector::ChangeHandoff => "prepare_change_handoff",
        PromptDetector::Configuration => "change_configuration",
        PromptDetector::Contention => "fix_contended_write",
        PromptDetector::DocLinkRepair => "repair_doc_link",
        PromptDetector::ContributorOnboarding => "onboard_contributor",
        PromptDetector::Definition => "define_term",
        PromptDetector::Diagnose => "diagnose_error",
        PromptDetector::Encoding => "change_encoding",
        PromptDetector::Expectation => "update_expectation",
        PromptDetector::FactCheck => "fact_check",
        PromptDetector::ProfileConditionals => "explain_behavior",
        PromptDetector::Proposal => "review_proposal",
        PromptDetector::Prose => "edit_prose",
        PromptDetector::ReleaseNotes => "draft_release_notes",
        PromptDetector::FindingReview => "rereview_finding",
        PromptDetector::UpgradeGuide => "write_upgrade_guide",
        PromptDetector::ReleaseReadiness => "assess_release_readiness",
        PromptDetector::RestoreReverted => "restore_reverted",
        PromptDetector::RequirementAudit => "audit_requirement",
        PromptDetector::ReviewChange => "review_change",
        PromptDetector::Reproduction => "write_repro",
        PromptDetector::TestReceipt => "test",
        PromptDetector::Tutorial => "write_tutorial",
        PromptDetector::UnitFix => "fix_unit_mismatch",
        PromptDetector::TestMatrix => "design_test_matrix",
        PromptDetector::Benchmark => "explain_benchmark",
        PromptDetector::DemoCheckpoints => "prepare_demo",
        PromptDetector::ReportReconciliation => "reconcile_reports",
        PromptDetector::DataHandling => "review_data_handling",
        PromptDetector::Timeline => "build_timeline",
        PromptDetector::Research => "synthesize_research",
        PromptDetector::SupportAnswer => "draft_support_answer",
        PromptDetector::SpeakerAttribution => "summarize_decisions",
        PromptDetector::MeasureCaption => "check_measure_caption",
        PromptDetector::Accessibility => "check_accessibility",
    }
}

fn enable_one(detector: PromptDetector) -> Vec<PromptDetector> {
    let mut settings = AssistSettings::default();
    match detector {
        PromptDetector::AcceptanceReview => settings.fact_acceptance_criteria = true,
        PromptDetector::PlanCheck => settings.fact_plan_prerequisites = true,
        PromptDetector::Rollout => settings.fact_rollout_compatibility = true,
        PromptDetector::ApiDeclaration => settings.fact_api_declarations = true,
        PromptDetector::OptionEvidence => settings.fact_option_evidence = true,
        PromptDetector::DependencyTarget => settings.fact_dependency_targets = true,
        PromptDetector::ChangeHandoff => settings.fact_change_handoff = true,
        PromptDetector::Configuration => settings.fact_configuration_overrides = true,
        PromptDetector::Contention => settings.fact_contention_siblings = true,
        PromptDetector::DocLinkRepair => settings.fact_doc_links = true,
        PromptDetector::ContributorOnboarding => settings.fact_contributor_pins = true,
        PromptDetector::Definition => settings.fact_term_definitions = true,
        PromptDetector::Diagnose => settings.fact_diagnostic_branches = true,
        PromptDetector::Encoding => settings.fact_persisted_formats = true,
        PromptDetector::Expectation => settings.fact_expectation_sources = true,
        PromptDetector::FactCheck => settings.fact_claim_sources = true,
        PromptDetector::ProfileConditionals => settings.fact_profile_conditionals = true,
        PromptDetector::Proposal => settings.fact_proposal_decisions = true,
        PromptDetector::Prose => settings.fact_prose_invariants = true,
        PromptDetector::ReleaseNotes => settings.fact_release_notes = true,
        PromptDetector::FindingReview => settings.fact_finding_review = true,
        PromptDetector::UpgradeGuide => settings.fact_upgrade_path = true,
        PromptDetector::ReleaseReadiness => settings.fact_release_readiness = true,
        PromptDetector::RestoreReverted => settings.fact_reverted_change = true,
        PromptDetector::RequirementAudit => settings.fact_requirement_obligations = true,
        PromptDetector::ReviewChange => settings.fact_caller_regressions = true,
        PromptDetector::Reproduction => settings.fact_repro_steps = true,
        PromptDetector::TestReceipt => settings.fact_command_receipts = true,
        PromptDetector::Tutorial => settings.fact_release_parameters = true,
        PromptDetector::UnitFix => settings.fact_unit_boundaries = true,
        PromptDetector::TestMatrix => settings.fact_test_matrix = true,
        PromptDetector::Benchmark => settings.fact_measure_denominators = true,
        PromptDetector::DemoCheckpoints => settings.fact_demo_checkpoints = true,
        PromptDetector::ReportReconciliation => settings.fact_report_reconciliation = true,
        PromptDetector::DataHandling => settings.fact_data_sinks = true,
        PromptDetector::Timeline => settings.fact_incident_timeline = true,
        PromptDetector::Research => settings.fact_research_sources = true,
        PromptDetector::SupportAnswer => settings.fact_support_sources = true,
        PromptDetector::SpeakerAttribution => settings.fact_speaker_attribution = true,
        PromptDetector::MeasureCaption => settings.fact_caption_measures = true,
        PromptDetector::Accessibility => settings.fact_rendered_accessibility = true,
    }
    let enabled = PromptDetector::configured(&settings);
    assert_eq!(enabled, [detector]);
    enabled
}

#[test]
fn one_switch_enriches_only_its_reviewed_requests() {
    let mut mismatches = Vec::new();
    let modes: Vec<_> = PromptDetector::ALL
        .iter()
        .copied()
        .map(|kind| (kind, enable_one(kind)))
        .collect();
    for row in fixture().prompts {
        if row.allowed_intent.is_some() {
            assert!(
                row.id.ends_with("/positive")
                    || row.id.starts_with("prompt-tests/") && row.id.contains("-positive-"),
                "{}",
                row.id
            );
        }
        if row.enabled_control_intent.is_some() {
            assert_eq!(row.id, "bearing/N1/unchanged-default/silence_control");
        }
        for (detector, enabled) in &modes {
            let mut expected = row.expected.clone();
            if row
                .allowed_intent
                .as_deref()
                .or(row.enabled_control_intent.as_deref())
                == Some(intent(*detector))
            {
                expected.1.intent = Some(intent(*detector).to_owned());
                if let Some(identifiers) = &row.enabled_identifiers {
                    expected.1.identifiers = identifiers.clone();
                }
            }
            let actual = extract_prompt_with_detectors(&row.prompt, enabled);
            if actual != expected || !actual.1.valid() {
                mismatches.push(format!(
                    "{} {detector:?}: {actual:?} != {expected:?}",
                    row.id
                ));
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
fn demo_request_refuses_unbound_and_negated_audiences() {
    for prompt in [
        "Plan a workshop. Not everyone lacks a cloud account.",
        "Prepare lunch for the workshop on Linux.",
        "Prepare the room. Workshop on Linux.",
        "Do not prepare a workshop for Linux.",
    ] {
        assert_eq!(super::demo_request(prompt), None, "{prompt}");
    }
    assert_eq!(
        super::demo_request("Prepare a workshop for Linux without a cloud account."),
        Some(vec!["linux".to_owned(), "no-cloud-account".to_owned()]),
    );
}
