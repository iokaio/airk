// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    install_record::{Acknowledgements, IndexDeletion, SETUP_OPERATION_SCHEMA, SetupOptions},
};

#[test]
#[ignore = "prepares a fresh checked parent for the private Windows portable journey"]
fn prepare_portable_fixture_journey_root() -> Result<()> {
    let parent = PathBuf::from(
        std::env::var_os("AIRK_TEST_PORTABLE_I4_PARENT")
            .context("set AIRK_TEST_PORTABLE_I4_PARENT to a checked private directory")?,
    );
    let (parent, parent_pin) = user_folders::validate_i4_fixture_root(&parent, private_directory)?;
    let leaf = OsStr::new("portable-i4");
    let root_pin = endpoint::create_root_at(&parent_pin, leaf)?;
    let root = parent.join(leaf);
    mark(&root)?;
    for name in ["install-pointer", "program", "recovery", "driver", "source"] {
        endpoint::create_root_at(&root_pin, OsStr::new(name))?;
    }
    println!("{}", root.display());
    Ok(())
}

fn private_root() -> Result<(tempfile::TempDir, PathBuf)> {
    let temporary = tempfile::tempdir()?;
    let root = temporary.path().join("portable-i4");
    endpoint::create_root(&root)?;
    Ok((temporary, root))
}

#[test]
fn portable_fixture_marker_refuses_a_different_directory_identity() -> Result<()> {
    let (_first, first_root) = private_root()?;
    mark(&first_root)?;
    let first = Fixture::open(&first_root)?;
    first.read_marker()?;

    let (_second, second_root) = private_root()?;
    let second = Fixture::open(&second_root)?;
    private_record::write_private_at(&second.pin, MARKER, &first.marker()?, MARKER_LIMIT, false)?;
    assert!(
        second
            .read_marker()
            .unwrap_err()
            .to_string()
            .contains("does not bind")
    );
    Ok(())
}

#[test]
fn portable_fixture_refuses_login_and_foreign_state_before_any_state_lookup() -> Result<()> {
    let (_temporary, root) = private_root()?;
    let fixture = Fixture::open(&root)?;
    let id = Incarnation::from_bytes([7; 16]);
    let path = root
        .join("install-pointer/operations")
        .join(id.to_string())
        .join("operation.json");
    let locations = fixture.locations();
    assert_eq!(
        locations.state,
        format!("{}\\state\\control", root.display())
    );
    let mut operation = SetupOperation {
        schema: SETUP_OPERATION_SCHEMA.into(),
        operation_id: id,
        kind: OperationKind::Install,
        created_unix_ms: 1000,
        expires_unix_ms: 5000,
        requested_by: "airkctl-portable".into(),
        acknowledgements: Acknowledgements {
            predecessor_removal: false,
            index_reset: false,
        },
        locations,
        payload_inventory_sha256: Sha256Digest::from_bytes([8; 32]),
        options: SetupOptions {
            login_startup: false,
            start: false,
            trust: None,
            delete_indexes: IndexDeletion::Keep,
            skip_path_alias_check: false,
        },
    };
    fixture.require_operation(&path, &operation)?;
    operation.options.login_startup = true;
    assert!(
        fixture
            .require_operation(&path, &operation)
            .unwrap_err()
            .to_string()
            .contains("refuses login startup")
    );
    operation.options.login_startup = false;
    operation.locations.state = root.join("foreign/not-created").display().to_string();
    assert!(
        fixture
            .require_operation(&path, &operation)
            .unwrap_err()
            .to_string()
            .contains("refuses locations")
    );
    assert!(
        fixture
            .pin_operation(&root.join("outside/operation.json"))
            .unwrap_err()
            .to_string()
            .contains("refuses this operation path")
    );
    assert!(!fixture.control().exists());
    Ok(())
}

#[test]
fn portable_fixture_refuses_a_non_directory_source_before_any_catalog_read() -> Result<()> {
    let (_temporary, root) = private_root()?;
    let fixture = Fixture::open(&root)?;
    private_record::write_private(&root, "source", b"unexpected leaf", 64, false)?;
    let error = fixture.require_private_subroots().unwrap_err();
    assert!(
        error.to_string().contains("portable I4 fixture location"),
        "{error:#}"
    );
    Ok(())
}

#[test]
fn portable_fixture_unsigned_client_and_service_fail_production_signature_policy() -> Result<()> {
    let (_temporary, root) = private_root()?;
    let fixture = Fixture::open(&root)?;
    let program = fixture.program();
    endpoint::create_root(&program)?;
    let runtime = program.join("runtime");
    endpoint::create_root(&runtime)?;
    for name in ["airk.exe", "airksvc.exe"] {
        private_record::write_private(&runtime, name, b"MZ unsigned test bytes", 64, false)?;
    }
    let refused = fixture
        .require_client(&runtime.join("airk.exe"), false, &program)
        .unwrap_err();
    assert!(refused.to_string().contains("signature"), "{refused:#}");
    let wrong = fixture
        .require_client(&root.join("unowned.exe"), false, &program)
        .unwrap_err();
    assert!(
        wrong.to_string().contains("caller executable differs"),
        "{wrong:#}"
    );
    Ok(())
}
