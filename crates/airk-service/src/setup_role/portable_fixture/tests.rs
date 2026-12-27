// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::setup_role::CliAliasSelection;

fn request(mode: SetupMode) -> SetupRequest {
    SetupRequest {
        operation: "C:/not-an-admitted-fixture/no-operation.json".into(),
        mode,
        wrapper_script: None,
        wrapper_silent: false,
        confirm_settings_reset: false,
        cli_alias: None,
        cli_alias_search_path: None,
        managed_placement: None,
        wait_until: None,
    }
}

#[test]
fn portable_fixture_refuses_registry_before_lookup() {
    assert!(
        check_setup_request(&request(SetupMode::WrapperLease))
            .unwrap_err()
            .to_string()
            .contains("refuses registry")
    );
}

#[test]
fn portable_fixture_refuses_path_before_lookup() {
    let mut request = request(SetupMode::AliasProbe);
    request.cli_alias = Some(CliAliasSelection::Auto);
    request.cli_alias_search_path = Some("C:/outside-fixture/bin".into());
    assert!(
        check_setup_request(&request)
            .unwrap_err()
            .to_string()
            .contains("refuses PATH")
    );
}

#[test]
fn portable_fixture_refuses_uninstall_registration_before_lookup() {
    assert!(
        check_setup_request(&request(SetupMode::SealInno))
            .unwrap_err()
            .to_string()
            .contains("refuses uninstall registration")
    );
}

#[test]
fn portable_fixture_admits_only_native_portable_phase_selectors() -> Result<()> {
    for mode in [
        SetupMode::Plan,
        SetupMode::Complete,
        SetupMode::AdmitRemoval,
    ] {
        check_setup_request(&request(mode))?;
    }
    Ok(())
}
