// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::install_record::{SetupFailure, canonical};
use sha2::{Digest, Sha256};

fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}
fn identity(root: &OpenedDirectory) -> RootIdentity {
    match root.identity().unwrap() {
        ObjectIdentity::Unix { device, inode } => RootIdentity::Unix { device, inode },
        ObjectIdentity::Windows {
            volume_serial,
            file_id,
        } => RootIdentity::Windows {
            volume_serial,
            file_id: file_id.iter().map(|byte| format!("{byte:02x}")).collect(),
        },
    }
}
fn write(root: &OpenedDirectory, name: &str, bytes: &[u8]) {
    crate::private_record::write_private_at(root, name, bytes, MAX_RECOVERY_BYTES, true).unwrap();
}

#[cfg(unix)]
#[test]
fn archived_keep_survives_an_authority_device_number_change() {
    use airk_core::install_record::{Signing, setup_recovery::RootObservation};

    let temporary = tempfile::tempdir().unwrap();
    let authority_path = temporary.path().join("authority");
    crate::endpoint::prepare_root(&authority_path).unwrap();
    let authority = OpenedDirectory::open(&authority_path).unwrap();
    let history = crate::endpoint::create_root_at(&authority, OsStr::new(HISTORY)).unwrap();
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/split/i4/setup_active_2.json"
    ))
    .unwrap();
    let input = fixture["decode_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "remove_settled")
        .unwrap();
    let mut active: ActiveSetup = serde_json::from_str(input["text"].as_str().unwrap()).unwrap();
    let path = |role| temporary.path().join(role).to_str().unwrap().to_owned();
    active.operation.locations = Locations {
        program: path("program"),
        data: path("data"),
        state: path("state"),
        cache: path("cache"),
        logs: path("logs"),
    };
    active.operation.requested_by = "airkctl".into();
    active.operation_sha256 = digest(&canonical(&active.operation));
    let RootIdentity::Unix { device, inode } = identity(&authority) else {
        unreachable!()
    };
    active.authority_root = RootIdentity::Unix {
        device: device.wrapping_add(1),
        inode,
    };
    for (number, binding) in [
        &mut active.selected_roots.program,
        &mut active.selected_roots.data,
        &mut active.selected_roots.state,
        &mut active.selected_roots.cache,
        &mut active.selected_roots.logs,
    ]
    .into_iter()
    .enumerate()
    {
        binding.initial = RootObservation::Present {
            identity: RootIdentity::Unix {
                device,
                inode: inode.wrapping_add(number as u64 + 1),
            },
        };
    }
    let Target::Remove { installation } = &mut active.target else {
        unreachable!()
    };
    installation.record.installed_by.installer = Installer::Inno;
    installation.record.locations = active.operation.locations.clone();
    installation.record.signing = Signing::Linux {
        signed: false,
        integrity: "record-sha256".into(),
    };
    installation.record.executables.airkctl.path = "bin/airk".into();
    installation.record.executables.airk.path = "service/airksvc".into();
    installation.pointer.program = active.operation.locations.program.clone();
    installation.pointer.record_sha256 = digest(&canonical(&installation.record));
    active.validate().unwrap();
    let pointer = authority_path.join("current.json");
    let name = format!("{}.json", active.operation.operation_id);
    write(&history, &name, &canonical(&active));
    let keep = matching_keep(&pointer, &active.operation.locations, None)
        .unwrap()
        .unwrap();
    assert_eq!(keep.active, active);
    active.authority_root = RootIdentity::Unix {
        device,
        inode: inode.wrapping_add(6),
    };
    write(&history, &name, &canonical(&active));
    assert!(matching_keep(&pointer, &active.operation.locations, None).is_err());
}

#[test]
fn only_exact_settled_private_history_and_successful_receipt_prove_full_inventory() {
    let temporary = tempfile::tempdir().unwrap();
    let base = temporary.path().canonicalize().unwrap().join("private");
    #[cfg(windows)]
    let base = std::path::PathBuf::from(base.to_str().unwrap().trim_start_matches(r"\\?\"));
    for path in [
        &base,
        &base.join("authority"),
        &base.join("state"),
        &base.join("state/setup"),
    ] {
        crate::endpoint::prepare_root(path).unwrap();
    }
    let authority = OpenedDirectory::open(&base.join("authority")).unwrap();
    let setup = OpenedDirectory::open(&base.join("state/setup")).unwrap();
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/split/i4/setup_active_2.json"
    ))
    .unwrap();
    let row = fixture["decode_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "settled")
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(row["text"].as_str().unwrap()).unwrap();
    #[cfg(unix)]
    let value = {
        let mut value = value;
        fn unix_facts(value: &mut serde_json::Value) {
            if value.get("file_id").is_some() {
                let id = u64::from_str_radix(value["file_id"].as_str().unwrap(), 16).unwrap();
                *value = serde_json::json!({"platform":"unix","device":17,"inode":id});
                return;
            }
            match value {
                serde_json::Value::Array(rows) => {
                    for row in rows {
                        unix_facts(row)
                    }
                }
                serde_json::Value::Object(map) => {
                    for row in map.values_mut() {
                        unix_facts(row)
                    }
                }
                _ => {}
            }
        }
        unix_facts(&mut value);
        for image in ["candidate", "prior"] {
            value["target"]["publication"][image]["record"]["signing"] =
                serde_json::json!({"platform":"linux","signed":false,"integrity":"record-sha256"});
            value["target"]["publication"][image]["record"]["executables"]["airk"]["path"] =
                serde_json::json!("service/airksvc");
            value["target"]["publication"][image]["record"]["executables"]["airkctl"]["path"] =
                serde_json::json!("bin/airk");
        }
        value
    };
    let mut active: ActiveSetup = serde_json::from_value(value).unwrap();
    for (role, path) in [
        ("program", base.join("program")),
        ("data", base.join("data")),
        ("state", base.join("state")),
        ("cache", base.join("cache")),
        ("logs", base.join("logs")),
    ] {
        let text = path.to_string_lossy().into_owned();
        match role {
            "program" => active.operation.locations.program = text,
            "data" => active.operation.locations.data = text,
            "state" => active.operation.locations.state = text,
            "cache" => active.operation.locations.cache = text,
            _ => active.operation.locations.logs = text,
        }
    }
    active.operation_sha256 = digest(&canonical(&active.operation));
    active.authority_root = identity(&authority);
    let Target::Place { publication } = &mut active.target else {
        panic!("placing fixture")
    };
    publication.operation_sha256 = active.operation_sha256;
    for image in std::iter::once(&mut publication.candidate).chain(publication.prior.iter_mut()) {
        image.record.locations = active.operation.locations.clone();
        image.pointer.program = active.operation.locations.program.clone();
        image.pointer.record_sha256 = digest(&canonical(&image.record));
    }
    let image = publication.candidate.clone();
    active.validate().unwrap();
    let receipt_row = fixture["settlements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["active"] == "settled" && row["expect"] == "ok")
        .unwrap();
    let mut receipt: SetupReceipt =
        serde_json::from_str(receipt_row["receipt"].as_str().unwrap()).unwrap();
    receipt.operation_sha256 = active.operation_sha256;
    let pointer = base.join("authority/current.json");
    assert!(completed_inventory(&pointer, &image).unwrap().is_none());
    write(&authority, "active-setup.json", &canonical(&active));
    write(
        &setup,
        &format!("{}.json", active.operation.operation_id),
        &canonical(&receipt),
    );
    assert_eq!(
        completed_inventory(&pointer, &image).unwrap(),
        Some(active.operation.payload_inventory_sha256)
    );
    let history = crate::endpoint::create_root_at(&authority, OsStr::new("setup-history")).unwrap();
    write(
        &history,
        &format!("{}.json", active.operation.operation_id),
        &canonical(&active),
    );
    crate::private_record::remove_private_at(&authority, "active-setup.json", &canonical(&active))
        .unwrap();
    assert_eq!(
        completed_inventory(&pointer, &image).unwrap(),
        Some(active.operation.payload_inventory_sha256)
    );
    let mut changed = image.clone();
    changed.record.installed_by.installed_unix_ms += 1;
    changed.pointer.record_sha256 = digest(&canonical(&changed.record));
    assert!(completed_inventory(&pointer, &changed).is_err());
    receipt.failure = Some(SetupFailure {
        code: "fixture_failure".into(),
        message: "failed".into(),
        at_unix_ms: receipt.expires_unix_ms,
    });
    write(
        &setup,
        &format!("{}.json", active.operation.operation_id),
        &canonical(&receipt),
    );
    assert!(completed_inventory(&pointer, &image).is_err());

    use airk_core::install_record::{SetupPhase, SetupStep};
    let mut published = active;
    published.stage = Stage::PairPublished;
    published.operation.options.login_startup = true;
    published.operation.options.start = true;
    published.operation_sha256 = digest(&canonical(&published.operation));
    let Target::Place { publication } = &mut published.target else {
        panic!("placing fixture");
    };
    publication.operation_sha256 = published.operation_sha256;
    receipt.operation_sha256 = published.operation_sha256;
    receipt.failure.as_mut().unwrap().code = "login_startup_failed".into();
    let at = receipt.expires_unix_ms;
    receipt.steps = [
        (SetupPhase::Placed, "verified"),
        (SetupPhase::RecordWritten, "written"),
        (SetupPhase::PointerWritten, "written"),
        (SetupPhase::LoginFailed, "login_failed"),
        (SetupPhase::Started, "started"),
        (SetupPhase::Healthy, "healthy"),
        (SetupPhase::Complete, "closed"),
    ]
    .map(|(phase, outcome)| SetupStep {
        phase,
        outcome: outcome.into(),
        at_unix_ms: at,
        detail: String::new(),
    })
    .to_vec();
    write(&authority, "active-setup.json", &canonical(&published));
    crate::private_record::remove_private_at(
        &history,
        &format!("{}.json", published.operation.operation_id),
        &crate::private_record::read_private_at(
            &history,
            &format!("{}.json", published.operation.operation_id),
            MAX_RECOVERY_BYTES,
        )
        .unwrap()
        .unwrap(),
    )
    .unwrap();
    write(
        &setup,
        &format!("{}.json", published.operation.operation_id),
        &canonical(&receipt),
    );
    assert_eq!(
        completed_inventory(&pointer, &image).unwrap(),
        Some(published.operation.payload_inventory_sha256),
    );
    receipt.steps.pop();
    write(
        &setup,
        &format!("{}.json", published.operation.operation_id),
        &canonical(&receipt),
    );
    assert!(completed_inventory(&pointer, &image).is_err());
    receipt.steps.push(SetupStep {
        phase: SetupPhase::Complete,
        outcome: "closed".into(),
        at_unix_ms: at,
        detail: String::new(),
    });
    receipt.failure.as_mut().unwrap().code = "service_not_healthy".into();
    write(
        &setup,
        &format!("{}.json", published.operation.operation_id),
        &canonical(&receipt),
    );
    assert!(completed_inventory(&pointer, &image).is_err());
}

#[test]
fn settled_setups_lists_the_active_settlement_and_each_archived_one_once() {
    let temporary = tempfile::tempdir().unwrap();
    let authority_path = temporary.path().join("authority");
    crate::endpoint::prepare_root(&authority_path).unwrap();
    let authority = OpenedDirectory::open(&authority_path).unwrap();
    let pointer = authority_path.join("current.json");
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/split/i4/setup_active_2.json"
    ))
    .unwrap();
    let input = fixture["decode_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "remove_settled")
        .unwrap();
    let settled = |id: u8| {
        let mut record: ActiveSetup =
            serde_json::from_str(input["text"].as_str().unwrap()).unwrap();
        record.operation.operation_id = Incarnation::from_bytes([id; 16]);
        record
    };
    let ids = |active: Option<&ActiveSetup>| {
        let mut ids: Vec<_> = settled_setups(&pointer, active)
            .unwrap()
            .into_iter()
            .map(|record| record.operation.operation_id.as_bytes()[0])
            .collect();
        ids.sort_unstable();
        ids
    };
    let active = settled(1);
    assert_eq!(ids(None), Vec::<u8>::new(), "no history folder");
    assert_eq!(ids(Some(&active)), [1]);

    let history = crate::endpoint::create_root_at(&authority, OsStr::new(HISTORY)).unwrap();
    let name = |id: u8| format!("{}.json", Incarnation::from_bytes([id; 16]));
    let mut unfinished = settled(4);
    unfinished.stage = Stage::Prepared;
    for (file, record) in [
        (name(1), settled(1)),
        (name(2), settled(2)),
        (name(3), settled(9)),
        (name(4), unfinished),
        ("notes.json".into(), settled(5)),
    ] {
        write(&history, &file, &canonical(&record));
    }
    assert_eq!(ids(Some(&active)), [1, 2]);
    assert_eq!(ids(None), [1, 2]);
    let mut admitted = settled(6);
    admitted.stage = Stage::Admitted;
    assert_eq!(
        ids(Some(&admitted)),
        [1, 2],
        "an unfinished owner is no settlement"
    );
}
