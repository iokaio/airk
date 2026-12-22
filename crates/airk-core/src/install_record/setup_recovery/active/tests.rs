// SPDX-License-Identifier: Apache-2.0
use super::*;
use serde_json::Value;

const FIXTURE: &str = include_str!("../../../../../../fixtures/split/i4/setup_active_2.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).expect("independent active setup fixture")
}
fn rows<'a>(fixture: &'a Value, key: &str) -> &'a [Value] {
    let rows = fixture[key].as_array().expect("case list");
    assert!(!rows.is_empty(), "{key}: zero cases");
    rows
}
fn decode_case(case: &Value) -> Result<ActiveSetup, Refusal> {
    let operation: SetupOperation =
        serde_json::from_str(case["operation"].as_str().unwrap()).unwrap();
    ActiveSetup::decode(case["text"].as_str().unwrap().as_bytes(), &operation)
}
fn active(name: &str) -> ActiveSetup {
    let fixture = fixture();
    decode_case(
        rows(&fixture, "decode_cases")
            .iter()
            .find(|case| case["name"] == name)
            .expect("named independent case"),
    )
    .expect("valid owner")
}
fn label(result: Result<(), Refusal>) -> &'static str {
    if result.is_ok() { "ok" } else { "refused" }
}

#[test]
fn active_setup_exact_canonical_bytes_and_foreign_bindings_match_independent_cases() {
    let fixture = fixture();
    for case in rows(&fixture, "decode_cases") {
        let observed = match decode_case(case) {
            Ok(value) => {
                assert_eq!(canonical(&value), case["text"].as_str().unwrap().as_bytes());
                "ok"
            }
            Err(error) => error.code(),
        };
        assert_eq!(
            observed,
            case["expect"].as_str().unwrap(),
            "{}",
            case["name"]
        );
    }
}

#[test]
fn active_setup_interruptions_preserve_owner_and_only_allow_ordered_successors() {
    let fixture = fixture();
    for case in rows(&fixture, "transitions") {
        let before = active(case["before"].as_str().unwrap());
        let after = active(case["after"].as_str().unwrap());
        assert_eq!(
            label(after.validate_successor(&before)),
            case["expect"].as_str().unwrap(),
            "{}",
            case["name"]
        );
    }
    let before = active("prepared");
    let mut rebound = before.clone();
    rebound.sequence += 1;
    rebound.selected_roots.program_replacement = active("program_prepared")
        .selected_roots
        .program_replacement;
    assert!(
        rebound.validate().is_ok(),
        "complete claims alone do not establish transition authority"
    );
    assert!(
        rebound.validate_successor(&before).is_err(),
        "a wrapper cannot introduce staging identities after prepare"
    );
    let mut exhausted = before.clone();
    exhausted.sequence = u64::MAX;
    let mut wrapped = exhausted.clone();
    wrapped.sequence = 1;
    assert!(
        wrapped.validate_successor(&exhausted).is_err(),
        "sequence exhaustion never wraps ownership"
    );
}

#[test]
fn trim_active_cases_preserve_exact_custody_across_creation_placement_and_settlement() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/split/i4/setup_active_trim_2.json"
    ))
    .unwrap();
    let cases = rows(&fixture, "decode_cases");
    for case in cases {
        let observed = match decode_case(case) {
            Ok(value) => {
                assert_eq!(canonical(&value), case["text"].as_str().unwrap().as_bytes());
                "ok"
            }
            Err(error) => error.code(),
        };
        assert_eq!(observed, case["expect"], "{}", case["name"]);
    }
    let find = |name: &Value| {
        let case = cases.iter().find(|case| case["name"] == *name).unwrap();
        decode_case(case).unwrap()
    };
    for case in rows(&fixture, "transitions") {
        let before = find(&case["before"]);
        let after = find(&case["after"]);
        assert_eq!(
            label(after.validate_successor(&before)),
            case["expect"],
            "{case}"
        );
    }
}

#[test]
fn active_setup_competing_prepares_never_take_over_on_expiry_or_process_loss() {
    let owner = active("prepared");
    owner.admit_same_operation(&owner.operation).unwrap();
    let after_expiry = owner.operation.expires_unix_ms + 1;
    let mut competing = owner.operation.clone();
    competing.operation_id = Incarnation::from_bytes([0xee; 16]);
    competing.created_unix_ms = after_expiry;
    competing.expires_unix_ms = after_expiry + 60_000;
    assert!(SetupOperation::decode(&canonical(&competing), after_expiry).is_ok());
    assert!(
        owner.admit_same_operation(&competing).is_err(),
        "a valid newer request cannot own an unsettled placement"
    );
    let mut changed = owner.operation.clone();
    changed.payload_inventory_sha256 = Sha256Digest::from_bytes([0xee; 32]);
    assert!(owner.admit_same_operation(&changed).is_err());
    assert!(
        ActiveSetup::decode(&canonical(&owner), &owner.operation).is_ok(),
        "same exact operation resumes against its original admission"
    );
}

#[test]
fn active_setup_live_roots_refuse_replacements_and_require_prebound_displaced_program_proof() {
    let fixture = fixture();
    for case in rows(&fixture, "live_cases") {
        let owner = active(case["active"].as_str().unwrap());
        let authority: RootIdentity = serde_json::from_value(case["authority"].clone()).unwrap();
        let selected: RootSnapshot = serde_json::from_value(case["selected"].clone()).unwrap();
        let prior: Option<RootSnapshot> = serde_json::from_value(case["prior"].clone()).unwrap();
        let displaced: Option<RootObservation> =
            serde_json::from_value(case["displaced_program"].clone()).unwrap();
        assert_eq!(
            label(owner.validate_live_roots(
                &authority,
                &selected,
                prior.as_ref(),
                displaced.as_ref()
            )),
            case["expect"].as_str().unwrap(),
            "{}",
            case["name"]
        );
    }
}

#[test]
fn saved_unix_root_keeps_its_inode_across_device_renumbering() {
    let saved = RootIdentity::Unix {
        device: 2112,
        inode: 17,
    };
    let remounted = RootIdentity::Unix {
        device: 2128,
        inode: 17,
    };
    let replaced = RootIdentity::Unix {
        device: 2128,
        inode: 18,
    };
    assert!(saved.matches_live(&remounted));
    assert!(!saved.matches_live(&replaced));
    assert_ne!(canonical(&saved), canonical(&remounted));
}

#[test]
fn active_setup_startup_and_os_manager_eligibility_require_the_published_exact_candidate() {
    let owner = active("pair_published");
    let Target::Place { publication } = &owner.target else {
        panic!("fixture places a pair")
    };
    let install = publication.candidate.record.install_id;
    let main = publication.candidate.record.executables.airk.sha256;
    for name in [
        "admitted",
        "prepared",
        "remove_prepared",
        "remove_removal_applied",
        "settled",
    ] {
        assert!(
            !active(name).candidate_start_allowed(install, main),
            "{name} must not authorize startup"
        );
    }
    assert!(owner.candidate_start_allowed(install, main));
    assert!(!owner.candidate_start_allowed(Incarnation::from_bytes([0xee; 16]), main));
    assert!(!owner.candidate_start_allowed(install, Sha256Digest::from_bytes([0xee; 32])));
}

#[test]
fn unfinished_windows_guidance_names_the_original_installer_and_folders() {
    let owner = active("prepared");
    let text = owner.unfinished_guidance();
    assert!(
        text.contains("run the Windows installer you started with"),
        "{text}"
    );
    assert!(text.contains(&owner.operation.locations.program), "{text}");
    assert!(text.contains(&owner.operation.locations.logs), "{text}");
}

#[test]
fn unfinished_windows_removal_and_start_refusal_point_to_setup_for_recovery() {
    let mut owner = active("remove_removal_applied");
    owner.operation.requested_by = "inno".into();
    for message in [owner.unfinished_guidance(), owner.start_refusal().unwrap()] {
        assert!(message.contains("open Windows Setup for the verified recovery command"));
        assert!(
            !message.contains("run the AIRK uninstaller again"),
            "{message}"
        );
    }
}

#[test]
fn unfinished_cli_guidance_names_the_portable_client() {
    let mut owner = active("remove_removal_applied");
    owner.operation.requested_by = "airkctl".into();
    let text = owner.unfinished_guidance();
    assert!(
        text.contains("portable AIRK archive") && text.contains("airk service uninstall --yes"),
        "{text}"
    );
}

#[test]
fn unfinished_cli_guidance_reports_original_deletion_choice_and_folders() {
    let mut owner = active("remove_removal_applied");
    owner.operation.requested_by = "airkctl".into();
    owner.operation.options.delete_indexes = crate::install_record::IndexDeletion::Purge;
    let text = owner.unfinished_guidance();
    for expected in [
        "Remove everything",
        owner.operation.locations.data.as_str(),
        owner.operation.locations.state.as_str(),
    ] {
        assert!(text.contains(expected), "{expected} missing from {text}");
    }
}

#[test]
fn an_unfinished_setup_names_what_is_unfinished_and_a_next_step_that_is_true_for_it() {
    for (name, kind, requester, expected) in [
        (
            "prepared",
            OperationKind::Upgrade,
            "install-sh",
            "An AIRK upgrade is not finished. If the installer is still running, wait for it to finish. Otherwise run the same installer again and follow the command it prints.",
        ),
        (
            "admitted",
            OperationKind::Repair,
            "dmg",
            "An AIRK repair is not finished. If the installer is still running, wait for it to finish. Otherwise run the same installer again and follow the command it prints.",
        ),
        (
            "prepared",
            OperationKind::Upgrade,
            "inno",
            "An AIRK upgrade is not finished. If the installer is still running, wait for it to finish. Otherwise run the Windows installer you started with and use the saved AIRK folders.",
        ),
        (
            "prepared",
            OperationKind::Install,
            "install-sh",
            "An AIRK installation is not finished. If the installer is still running, wait for it to finish. Otherwise run the same installer again and follow the recovery message.",
        ),
        (
            "prepared",
            OperationKind::Install,
            "airkctl-portable",
            "This portable registration is retired. Open the current managed AIRK installer for instructions on preserving the old registration.",
        ),
        (
            "remove_prepared",
            OperationKind::Uninstall,
            "airkctl",
            "An AIRK uninstall is not finished. If the uninstaller is still running, wait for it to finish. Otherwise run airk service uninstall --yes to continue the saved removal. If the installed airk is gone, use the airk in the portable AIRK archive for your platform.",
        ),
    ] {
        let mut owner = active(name);
        owner.operation.kind = kind;
        owner.operation.requested_by = requester.into();
        let message = owner.start_refusal().unwrap();
        assert!(
            message.starts_with(&format!(
                "installation_in_progress: setup {} owns placement. {expected}",
                owner.operation.operation_id
            )),
            "{message}"
        );
    }
    assert_eq!(active("settled").start_refusal(), None);
    let mut published = active("pair_published");
    published.operation.options.start = true;
    assert_eq!(published.start_refusal(), None);
    published.operation.options.start = false;
    assert!(published.start_refusal().is_some());
}

#[test]
fn active_setup_settlement_requires_ordered_successful_matching_terminal_receipts() {
    let fixture = fixture();
    for case in rows(&fixture, "settlements") {
        let owner = active(case["active"].as_str().unwrap());
        let receipt: SetupReceipt =
            serde_json::from_str(case["receipt"].as_str().unwrap()).unwrap();
        assert_eq!(
            label(owner.validate_settlement(&receipt)),
            case["expect"].as_str().unwrap(),
            "{}",
            case["name"]
        );
    }
}

#[test]
fn active_setup_decoders_refuse_oversize_noncanonical_and_unknown_schema() {
    let owner = active("admitted");
    assert_eq!(
        ActiveSetup::decode(&vec![b' '; MAX_RECOVERY_BYTES + 1], &owner.operation).unwrap_err(),
        Refusal::Oversize
    );
    let mut bytes = canonical(&owner);
    bytes.pop();
    assert_eq!(
        ActiveSetup::decode(&bytes, &owner.operation).unwrap_err(),
        Refusal::NonCanonical
    );
    let mut unknown = owner.clone();
    unknown.schema = "airk-active-setup/2".into();
    assert_eq!(
        ActiveSetup::decode(&canonical(&unknown), &owner.operation).unwrap_err(),
        Refusal::UnknownSchema
    );
}
