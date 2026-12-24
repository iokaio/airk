// SPDX-License-Identifier: Apache-2.0
use super::super::tests::*;
use super::*;
use airk_core::{
    identity::Incarnation,
    read_attempt::{ReadAttemptBudget, ReadClock},
    storage_admin::StorageInventory,
};

fn attempt() -> ReadAttemptBudget {
    ReadAttemptBudget {
        schema: 1,
        request_id: Incarnation::from_bytes([1; 16]),
        clock: ReadClock::UnixMonotonic,
        expires_monotonic_ns: 6_000_000_000,
        remaining_ns: 5_000_000_000,
        native_retry_expires_monotonic_ns: None,
    }
}

fn subject() -> Subject {
    Subject {
        installation: Installation {
            state: InstallationState::Complete,
            airk_version: Some("1.2.3".into()),
            pair: Some(PairState::Exact),
            install_id: None,
        },
        control: Some(PathBuf::from("/state/airk")),
        shortcut: json!({"state": "none", "name": null, "path": null}),
        location: json!({"program": "/bin/airk", "data": null, "state": "/state/airk",
            "cache": null, "logs": null}),
        text: "Shortcut: none\n".into(),
    }
}

fn running_service() -> ServiceState {
    ServiceState::Running {
        health: json!({"instance": "0a", "version": "1.2.3"}),
        explicitly_stopped: false,
        pending_lifecycle: None,
    }
}

fn inventory() -> Reply {
    Ok(ControlResponse::StorageInventory {
        inventory: StorageInventory {
            schema: 1,
            locations: Vec::new(),
            not_covered: Vec::new(),
        },
    })
}

#[test]
fn a_stopped_service_is_a_finding() {
    let answer = report(
        subject(),
        ServiceState::NotRunning,
        None,
        None,
        None,
        &attempt(),
    )
    .unwrap();
    assert!(
        answer
            .text
            .contains("Shortcut: none\nInstallation: complete\nService: not running\n")
    );
    assert!(answer.text.contains("Service state: "));
    let document = data(Ok(answer));
    let mut fields: Vec<_> = document.as_object().unwrap().keys().cloned().collect();
    fields.sort();
    assert_eq!(
        fields,
        [
            "client",
            "installation",
            "location",
            "schema",
            "service",
            "shortcut",
            "storage"
        ]
    );
    assert_eq!(
        document["installation"],
        json!({"state": "complete", "airk_version": "1.2.3", "pair": "exact"})
    );
    assert_eq!(document["service"], json!({"state": "not_running"}));
    assert_eq!(document["shortcut"]["state"], "none");
    assert_eq!(document["location"]["program"], "/bin/airk");
    assert_eq!(document["client"]["version"], VERSION);
    assert!(document["client"]["path"].is_string());
    assert_eq!(
        document["storage"],
        json!({"state": "unavailable", "inventory": null})
    );
}

#[test]
fn storage_comes_from_the_running_service() {
    let native = Library::new().script(
        "storage_inventory",
        [inventory(), failure("registry_busy"), lost()],
    );
    assert_eq!(
        storage(Some(&native)).unwrap_or_default(),
        json!({"state": "available",
            "inventory": {"schema": 1, "locations": [], "not_covered": []}})
    );
    // Neither a refusal nor a broken connection hides the other findings.
    for code in ["registry_busy", "transport"] {
        assert_eq!(
            storage(Some(&native)).unwrap_or_default(),
            json!({"state": "unavailable", "inventory": null, "code": code})
        );
    }
}

/// A check that was asked for and could not be made fails the command. The
/// failure keeps every other finding.
#[test]
fn a_requested_check_needs_the_service() {
    let base = crate::contract::reads::read_base("Docs").unwrap();
    let failure = report(
        subject(),
        ServiceState::NotRunning,
        None,
        Some(&base),
        None,
        &attempt(),
    )
    .err()
    .unwrap();
    assert_eq!(failure.class, ExitClass::ServiceMissing);
    assert_eq!(failure.error.code, "service_unavailable");
    assert_eq!(failure.error.hint.as_deref(), Some("airk service start"));
    let kept = failure.data.unwrap().into_value();
    assert_eq!(kept["service"]["state"], "not_running");
    assert_eq!(kept["shortcut"]["state"], "none");
}

#[test]
fn an_unknown_folder_keeps_the_other_findings() {
    let native = Library::new().script("storage_inventory", [inventory()]);
    let base = crate::contract::reads::read_base("Nothing").unwrap();
    let failure = report(
        subject(),
        running_service(),
        Some(&native),
        Some(&base),
        None,
        &attempt(),
    )
    .err()
    .unwrap();
    assert_eq!(failure.error.code, "scope_name_unknown");
    assert_eq!(
        failure.data.unwrap().into_value()["storage"]["state"],
        "available"
    );
}

/// `--request` tells whether a reviewed change was applied.
#[test]
fn a_request_is_applied_or_not() {
    let id: RequestId = format!(
        "req_01{}0000000000000001{}{}0000000000000009{}{}",
        "0d".repeat(16),
        "33".repeat(16),
        "44".repeat(16),
        "66".repeat(16),
        "77".repeat(32)
    )
    .parse()
    .map_err(|failure: CliFailure| failure.error.message)
    .unwrap();
    let native = Library::new().script("storage_inventory", [inventory()]);
    let answer = report(
        subject(),
        running_service(),
        Some(&native),
        None,
        Some(&id),
        &attempt(),
    )
    .unwrap();
    assert!(answer.text.ends_with("Request: not applied\n"));
    assert_eq!(data(Ok(answer))["request"], json!({"receipt": null}));
}

#[test]
fn the_shortcut_row_says_what_is_proved() {
    use install_shortcut::Observation;
    for (observed, state, text) in [
        (Ok(Observation::None), "none", "Shortcut: none\n"),
        (
            Ok(Observation::NoReceipt),
            "not_recorded",
            "Shortcut: no recorded selection\n",
        ),
        (
            Err(anyhow::anyhow!("the receipt was changed")),
            "unverified",
            "Shortcut verification failed: the receipt was changed\n",
        ),
    ] {
        assert_eq!(
            shortcut(observed),
            (
                json!({"state": state, "name": null, "path": null}),
                text.to_owned()
            )
        );
    }
}

/// Malformed options are refused before any check runs.
#[test]
fn options_are_checked_first() {
    let command = |base: Option<&str>, request: Option<&str>| DoctorCommand {
        base: base.map(str::to_owned),
        request: request.map(str::to_owned),
        output: JsonOutput { json: true },
    };
    assert!(checked(command(None, None)).is_ok());
    assert_eq!(
        refusal_of(checked(command(None, Some("req_1")))),
        (ExitClass::Usage, "invalid_request_id".into())
    );
    assert_eq!(
        refusal_of(checked(command(Some(""), None))).0,
        ExitClass::Usage
    );
}
