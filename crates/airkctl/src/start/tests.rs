// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::install_record::{OperationKind, setup_recovery::active::ActiveSetup};
use sha2::{Digest, Sha256};

const CASES: &str = include_str!("../../../../fixtures/split/i4/setup_active_2.json");

#[test]
fn successful_start_names_only_missing_folders_that_it_recreated() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let path = |name| root.join(name).to_str().unwrap().to_owned();
    let locations = airk_core::install_record::Locations {
        program: path("program"),
        state: path("state"),
        data: path("data"),
        cache: path("cache"),
        logs: path("logs"),
    };
    let state = Path::new(&locations.state);
    let cache = Path::new(&locations.cache);
    let logs = Path::new(&locations.logs);
    airk_ipc::endpoint::prepare_root(state).unwrap();
    airk_ipc::endpoint::prepare_root(logs).unwrap();
    let before = StartFolders::observe(&locations, state);
    let unrelated = StartFolders::observe(&locations, &root);
    airk_ipc::endpoint::prepare_root(cache).unwrap();

    let mut text = Vec::new();
    unrelated.report(true, &mut text);
    assert!(text.is_empty());
    before.report(true, &mut text);
    assert_eq!(
        String::from_utf8(text).unwrap(),
        format!(
            "AIRK recreated the missing cache folder: {}\n",
            cache.display()
        )
    );
}

/// An unsettled setup beside the install pointer of a private fixture folder.
fn unfinished(folder: &Path, case: &str, kind: OperationKind, requester: &str) -> ActiveSetup {
    let cases: serde_json::Value = serde_json::from_str(CASES).unwrap();
    let text = cases["decode_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == case)
        .unwrap()["text"]
        .as_str()
        .unwrap();
    let mut active: ActiveSetup = serde_json::from_str(text).unwrap();
    active.operation.kind = kind;
    active.operation.requested_by = requester.into();
    let digest = Sha256::digest(canonical(&active.operation));
    active.operation_sha256 = airk_core::identity::Sha256Digest::from_bytes(digest.into());
    let pin = airk_process::directory::OpenedDirectory::open(folder).unwrap();
    let bytes = canonical(&active);
    airk_ipc::private_record::write_private_at(
        &pin,
        "active-setup.json",
        &bytes,
        bytes.len(),
        true,
    )
    .unwrap();
    active
}

#[test]
fn a_start_that_an_unfinished_upgrade_refuses_says_what_to_do() {
    let root = tempfile::tempdir().unwrap();
    #[cfg(windows)]
    let base = root.path().to_owned();
    #[cfg(unix)]
    let base = root.path().canonicalize().unwrap();
    let folder = base.join("install-pointer");
    airk_ipc::endpoint::prepare_root(&folder).unwrap();
    let pointer = folder.join("current.json");
    let ended = "the AIRK service exited (exit code: 1) before it was ready";
    let elsewhere = base.join("another-state");
    let line = |mode, control: &Path| exited("exit code: 1", mode, Some(&pointer), control);

    assert_eq!(line(StartMode::Explicit, &elsewhere).message, ended);

    let active = unfinished(&folder, "prepared", OperationKind::Install, "inno");
    let control = PathBuf::from(&active.operation.locations.state);
    for mode in [StartMode::Explicit, StartMode::Automatic] {
        let refused = line(mode, &control);
        assert_eq!(refused.code, "service_start_failed");
        assert!(refused.message.starts_with(&format!(
            "{ended}. installation_in_progress: setup {} owns placement. An AIRK installation is not finished. If the installer is still running, wait for it to finish. Otherwise run the Windows installer you started with and use the saved AIRK folders.",
            active.operation.operation_id
        )));
        assert!(
            refused
                .message
                .contains(&active.operation.locations.program)
        );
    }
    // Files of two versions are refused before any start.
    assert_eq!(
        with_unfinished_setup("service/airksvc changed content", Some(&pointer), None).unwrap(),
        format!(
            "service/airksvc changed content. {}",
            active.start_refusal().unwrap()
        )
    );
    // Another service, a settled setup and a published candidate are not refused by it.
    assert_eq!(line(StartMode::Explicit, &elsewhere).message, ended);
    for case in ["settled", "pair_published"] {
        unfinished(&folder, case, OperationKind::Install, "inno");
        assert_eq!(line(StartMode::Explicit, &control).message, ended, "{case}");
    }
}
