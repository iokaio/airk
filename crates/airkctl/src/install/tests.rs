// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::install_record::canonical;
use serde_json::{Value, json};

const CASES: &str = include_str!("../../../../fixtures/split/i4/i4_records_2.json");

#[test]
fn fixture_discovery_is_thread_local_and_restores_nested_panic() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let witness = calls.clone();
    assert!(FIXTURE_DISCOVERY.with_borrow(Option::is_none));
    with_fixture_discovery(
        move || {
            witness.fetch_add(1, Ordering::SeqCst);
            Discovery::NotFound
        },
        || {
            assert!(matches!(discover(), Discovery::NotFound));
            let panic = std::panic::catch_unwind(|| {
                with_fixture_discovery(
                    || Discovery::Unverified {
                        code: "fixture_inner".into(),
                        message: "known nested witness".into(),
                    },
                    || {
                        assert!(
                            matches!(discover(), Discovery::Unverified {code, ..} if code == "fixture_inner")
                        );
                        panic!("fixture unwind");
                    },
                )
            });
            assert!(panic.is_err());
            assert!(matches!(discover(), Discovery::NotFound));
            std::thread::spawn(|| assert!(FIXTURE_DISCOVERY.with_borrow(Option::is_none)))
                .join()
                .unwrap();
        },
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(FIXTURE_DISCOVERY.with_borrow(Option::is_none));
}

fn case(group: &str, name: &str) -> Value {
    let cases: Value = serde_json::from_str(CASES).unwrap();
    let text = cases[group]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap()["text"]
        .as_str()
        .unwrap()
        .to_owned();
    serde_json::from_str(&text).unwrap()
}

/// Write an owner-private file; its folder was created owner-only (the
/// temporary folder may grant other accounts access, which the reader refuses).
pub(crate) fn private(path: &Path, bytes: &[u8]) {
    std::fs::write(path, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A complete owner-private installation built from the reviewed valid cases.
pub(crate) struct Fixture {
    _owner: tempfile::TempDir,
    pub(crate) pointer: PathBuf,
    pub(crate) program: PathBuf,
}

fn fixture(signing: Value) -> Fixture {
    fixture_with_client(signing, "1.9.0", b"ctl image")
}

#[cfg(windows)]
pub(crate) fn managed_windows_fixture(version: &str, client: &[u8]) -> Fixture {
    fixture_with_client(windows_signing(), version, client)
}

fn fixture_with_client(signing: Value, version: &str, client: &[u8]) -> Fixture {
    let owner = tempfile::tempdir().unwrap();
    let root = owner.path().canonicalize().unwrap();
    // The core accepts `/…` or `X:\…` locations, not Windows verbatim paths.
    let root = PathBuf::from(root.to_str().unwrap().trim_start_matches(r"\\?\"));
    let program = root.join("program");
    let pointer = root
        .join("AIRK")
        .join("install-pointer")
        .join("current.json");
    for folder in [
        program.clone(),
        program.join("bin"),
        program.join("service"),
        root.join("AIRK"),
        root.join("AIRK").join("install-pointer"),
    ] {
        airk_ipc::endpoint::prepare_root(&folder).unwrap();
    }
    let mut record = case("records", "valid record");
    let paths = match signing["platform"].as_str() {
        Some("linux") => Some(("service/airksvc", "bin/airk")),
        Some("macos") => Some((
            "AIRK.app/Contents/MacOS/airksvc",
            "AIRK.app/Contents/MacOS/airk",
        )),
        _ => None,
    };
    if let Some((service, client)) = paths {
        record["executables"]["airk"]["path"] = json!(service);
        record["executables"]["airkctl"]["path"] = json!(client);
        for image in [service, client] {
            airk_ipc::endpoint::prepare_root(program.join(image).parent().unwrap()).unwrap();
        }
    }
    for (name, content) in [("airkctl", client), ("airk", b"service image")] {
        let path = record["executables"][name]["path"]
            .as_str()
            .unwrap()
            .to_owned();
        private(&program.join(&path), content);
        record["executables"][name]["sha256"] = json!(hex(content));
        record["executables"][name]["bytes"] = json!(content.len());
    }
    for (name, leaf) in [
        ("data", "data"),
        ("state", "state"),
        ("cache", "cache"),
        ("logs", "logs"),
    ] {
        record["locations"][name] = json!(root.join(leaf).to_str().unwrap());
    }
    record["locations"]["program"] = json!(program.to_str().unwrap());
    record["version"] = json!(version);
    record["signing"] = signing;
    let record: InstallRecord = serde_json::from_value(record).unwrap();
    let record_bytes = canonical(&record);
    private(&program.join("install-record.json"), &record_bytes);
    let mut value = case("pointers", "valid pointer");
    value["program"] = json!(program.to_str().unwrap());
    value["version"] = json!(version);
    value["record_sha256"] = json!(hex(&record_bytes));
    let value: InstallPointer = serde_json::from_value(value).unwrap();
    private(&pointer, &canonical(&value));
    Fixture {
        _owner: owner,
        pointer,
        program,
    }
}

pub(crate) fn portable_registration_fixture() -> Fixture {
    #[cfg(windows)]
    let fixture = fixture(windows_signing());
    #[cfg(unix)]
    let fixture = fixture(json!({"platform":"linux","signed":false,"integrity":"record-sha256"}));
    let record_path = fixture.program.join("install-record.json");
    let mut record: InstallRecord =
        serde_json::from_slice(&std::fs::read(&record_path).unwrap()).unwrap();
    record.installed_by.installer = airk_core::install_record::Installer::Portable;
    let (service, client) = record.signing.portable_executables();
    record.executables.airk.path = service.into();
    record.executables.airkctl.path = client.into();
    let record_bytes = canonical(&record);
    private(&record_path, &record_bytes);

    let mut pointer = InstallPointer::decode(&std::fs::read(&fixture.pointer).unwrap()).unwrap();
    pointer.record_sha256 = hex(&record_bytes).parse().unwrap();
    private(&fixture.pointer, &canonical(&pointer));
    fixture
}

/// An installation whose finished setup is on record, with every program file
/// in place. `service` is the program that a removal starts.
pub(crate) fn finished_fixture(service: &[u8]) -> Fixture {
    finished_fixture_with(service, &[])
}

/// As [`finished_fixture`], with more program files. Names use `/`.
pub(crate) fn finished_fixture_with(service: &[u8], more: &[(&str, &[u8])]) -> Fixture {
    use airk_core::install_record::{
        SetupReceipt,
        inno_handoff::{HANDOFF_FILE, HANDOFF_SCHEMA, InnoHandoff, ORIGINAL_OPERATION},
        setup_recovery::active::{ActiveSetup, Target},
    };
    use airk_process::directory::OpenedDirectory;

    let signing = if cfg!(windows) {
        windows_signing()
    } else {
        json!({"platform":"linux","signed":false,"integrity":"record-sha256"})
    };
    let fixture = fixture(signing);
    let program = &fixture.program;
    let record_path = program.join("install-record.json");
    let mut record: InstallRecord =
        serde_json::from_slice(&std::fs::read(&record_path).unwrap()).unwrap();
    // The fixture's setup and its receipt name one operation.
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/split/i4/setup_active_2.json"
    ))
    .unwrap();
    let row = |group: &str, key: &str, name: &str| {
        cases[group]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row[key] == name && row["expect"] == "ok")
            .unwrap()
            .clone()
    };
    let text = row("decode_cases", "name", "settled")["text"].clone();
    let mut active: Value = serde_json::from_str(text.as_str().unwrap()).unwrap();
    record.installed_by = serde_json::from_value(
        active["target"]["publication"]["candidate"]["record"]["installed_by"].clone(),
    )
    .unwrap();

    let airk = program.join(&record.executables.airk.path);
    private(&airk, service);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&airk, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    record.executables.airk.sha256 = hex(service).parse().unwrap();
    record.executables.airk.bytes = service.len() as u64;
    private(&program.join("THIRD-PARTY-NOTICES"), b"notices");
    for (relative, bytes) in more {
        let mut file = program.clone();
        for part in relative.split('/') {
            if !file.exists() {
                airk_ipc::endpoint::prepare_root(&file).unwrap();
            }
            file.push(part);
        }
        private(&file, bytes);
    }
    let listed = |relative: &str| {
        let bytes = std::fs::read(program.join(relative)).unwrap();
        json!({"sha256": hex(&bytes), "bytes": bytes.len()})
    };
    let executables = &record.executables;
    let mut files = serde_json::Map::new();
    for relative in [
        executables.airk.path.as_str(),
        executables.airkctl.path.as_str(),
        "THIRD-PARTY-NOTICES",
    ]
    .into_iter()
    .chain(more.iter().map(|(relative, _)| *relative))
    {
        files.insert(relative.into(), listed(relative));
    }
    let inventory = serde_json::to_vec(&json!({
        "schema": "airk-service-payload/1", "version": record.version, "channel": record.channel,
        "target": record.target, "files": files, "admin_assets": record.admin_assets,
        "signing": record.signing,
        "executables": {"airkctl": executables.airkctl.path, "airk": executables.airk.path},
    }))
    .unwrap();
    private(&program.join("payload-inventory.json"), &inventory);

    let record_bytes = canonical(&record);
    private(&record_path, &record_bytes);
    let mut pointer = InstallPointer::decode(&std::fs::read(&fixture.pointer).unwrap()).unwrap();
    pointer.record_sha256 = hex(&record_bytes).parse().unwrap();
    private(&fixture.pointer, &canonical(&pointer));

    if cfg!(windows) {
        let part = |name: &str, bytes: &[u8]| {
            private(&program.join(name), bytes);
            json!({"path": name, "sha256": hex(bytes), "bytes": bytes.len()})
        };
        let handoff: InnoHandoff = serde_json::from_value(json!({
            "schema": HANDOFF_SCHEMA, "install_id": record.install_id,
            "operation_id": record.installed_by.operation_id, "version": record.version,
            "capability": ORIGINAL_OPERATION,
            "uninstaller": part("unins000.exe", b"inert uninstaller"),
            "data": part("unins000.dat", b"finalized script data"),
        }))
        .unwrap();
        private(&program.join(HANDOFF_FILE), &canonical(&handoff));
    }

    // Each identity in the case is replaced by one of this platform.
    let authority = fixture.pointer.parent().unwrap();
    let identity =
        serde_json::to_value(root_identity(&OpenedDirectory::open(authority).unwrap())).unwrap();
    native_identities(&mut active, &identity);
    active["operation"]["locations"] = json!(record.locations);
    active["operation"]["payload_inventory_sha256"] = json!(hex(&inventory));
    let operation = serde_json::from_value::<airk_core::install_record::SetupOperation>(
        active["operation"].clone(),
    )
    .unwrap();
    let operation_sha256 = hex(&canonical(&operation));
    active["operation_sha256"] = json!(operation_sha256);
    let publication = &mut active["target"]["publication"];
    publication["operation_sha256"] = json!(operation_sha256);
    publication["payload_inventory_sha256"] = json!(hex(&inventory));
    for image in ["prior", "candidate"] {
        publication[image] = json!({"pointer": pointer, "record": record});
    }
    let active: ActiveSetup = serde_json::from_value(active).unwrap();
    active.validate().unwrap();
    assert!(matches!(active.target, Target::Place { .. }));
    private(&authority.join("active-setup.json"), &canonical(&active));

    let text = row("settlements", "active", "settled")["receipt"].clone();
    let mut receipt: SetupReceipt = serde_json::from_str(text.as_str().unwrap()).unwrap();
    receipt.operation_sha256 = active.operation_sha256;
    let state = PathBuf::from(&record.locations.state);
    airk_ipc::endpoint::prepare_root(&state).unwrap();
    airk_ipc::endpoint::prepare_root(&state.join("setup")).unwrap();
    private(
        &state
            .join("setup")
            .join(format!("{}.json", receipt.operation_id)),
        &canonical(&receipt),
    );
    fixture
}

fn root_identity(
    folder: &airk_process::directory::OpenedDirectory,
) -> airk_core::install_record::setup_recovery::RootIdentity {
    use airk_core::install_record::setup_recovery::RootIdentity;
    use airk_process::directory::ObjectIdentity;
    match folder.identity().unwrap() {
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

/// Give the case's folders identities of this platform. The authority gets its
/// real one, and the others stay distinct from it and from each other.
fn native_identities(value: &mut Value, authority: &Value) {
    if let Some(id) = value.get("file_id").and_then(Value::as_str) {
        let id = u64::from_str_radix(id, 16).unwrap();
        *value = if id == 0xff {
            authority.clone()
        } else if cfg!(windows) {
            let mut other = authority.clone();
            other["file_id"] = json!(format!("{id:032x}"));
            other
        } else {
            let mut other = authority.clone();
            other["inode"] = json!(authority["inode"].as_u64().unwrap().wrapping_add(id));
            other
        };
        return;
    }
    match value {
        Value::Array(rows) => rows
            .iter_mut()
            .for_each(|row| native_identities(row, authority)),
        Value::Object(map) => map
            .values_mut()
            .for_each(|row| native_identities(row, authority)),
        _ => {}
    }
}

/// Save the historical removal operation with identities from the private fixture.
pub(crate) fn write_portable_removal_journal(fixture: &Fixture, applied: bool) -> PathBuf {
    use airk_core::install_record::setup_recovery::{
        RootObservation,
        active::{ActiveSetup, Stage, Target},
    };
    use airk_process::directory::OpenedDirectory;

    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/split/i4/setup_active_2.json"
    ))
    .unwrap();
    let row = cases["decode_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "remove_prepared")
        .unwrap();
    let mut active: ActiveSetup = serde_json::from_str(row["text"].as_str().unwrap()).unwrap();
    let installation = airk_ipc::install_reader::read_metadata(&fixture.pointer)
        .unwrap()
        .unwrap();
    active.operation.requested_by = "airkctl".into();
    active.operation.locations = installation.record.locations.clone();
    active.operation_sha256 = hex(&canonical(&active.operation)).parse().unwrap();

    let identity = |path: &Path| root_identity(&OpenedDirectory::open(path).unwrap());
    active.authority_root = identity(fixture.pointer.parent().unwrap());
    let locations = &active.operation.locations;
    for (binding, path) in [
        (&mut active.selected_roots.program, &locations.program),
        (&mut active.selected_roots.data, &locations.data),
        (&mut active.selected_roots.state, &locations.state),
        (&mut active.selected_roots.cache, &locations.cache),
        (&mut active.selected_roots.logs, &locations.logs),
    ] {
        let path = Path::new(path);
        airk_ipc::endpoint::prepare_root(path).unwrap();
        binding.initial = RootObservation::Present {
            identity: identity(path),
        };
    }
    active.target = Target::Remove {
        installation: Box::new(installation),
    };
    if applied {
        active.stage = Stage::RemovalApplied;
        active.sequence += 1;
        std::fs::remove_file(&fixture.pointer).unwrap();
    }
    active.validate().unwrap();
    let journal = fixture.pointer.with_file_name("active-setup.json");
    private(&journal, &canonical(&active));
    journal
}

fn windows_signing() -> Value {
    case("records", "valid record")["signing"].clone()
}

pub(crate) fn accept(_: &Signing, _: &[&Path]) -> Result<(), (String, String)> {
    Ok(())
}

fn code(discovery: Discovery) -> String {
    match discovery {
        Discovery::Unverified { code, .. } => code,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_missing_pointer_is_not_found() {
    let owner = tempfile::tempdir().unwrap();
    let path = owner.path().join("AIRK/install-pointer/current.json");
    assert!(matches!(read(&path, accept), Discovery::NotFound));
}

#[test]
fn metadata_only_repair_observation_never_marks_a_damaged_pair_verified() {
    let installed = fixture(windows_signing());
    std::fs::write(installed.program.join("bin/airk.exe"), b"damaged CLI").unwrap();
    let image = airk_ipc::install_reader::read_metadata(&installed.pointer)
        .unwrap()
        .unwrap();
    image.validate().unwrap();
    assert!(matches!(
        read(&installed.pointer, accept),
        Discovery::Unverified { .. }
    ));
    assert_eq!(image.pointer.program, installed.program.to_string_lossy());
}

/// The metadata reader refuses everything the full reader refuses, except
/// content of the recorded size.
#[test]
fn the_metadata_reader_accepts_only_changed_content_of_the_recorded_size() {
    type Change = fn(&Fixture);
    let cases: [(&str, Change, Option<&str>, Option<&str>); 7] = [
        ("unchanged", |_| {}, None, None),
        (
            "service image, same size",
            |installed| {
                private(
                    &installed.program.join("service/airksvc.exe"),
                    b"SERVICE IMAGE",
                );
            },
            None,
            Some("installation_unverified"),
        ),
        (
            "client image, same size",
            |installed| private(&installed.program.join("bin/airk.exe"), b"CTL IMAGE"),
            None,
            Some("installation_unverified"),
        ),
        (
            "service image, other size",
            |installed| {
                private(
                    &installed.program.join("service/airksvc.exe"),
                    b"service image 2",
                );
            },
            Some("installation_unverified"),
            Some("installation_unverified"),
        ),
        (
            "missing client image",
            |installed| std::fs::remove_file(installed.program.join("bin/airk.exe")).unwrap(),
            Some("installation_unverified"),
            Some("installation_unverified"),
        ),
        (
            "service image replaced by a folder",
            |installed| {
                let path = installed.program.join("service/airksvc.exe");
                std::fs::remove_file(&path).unwrap();
                std::fs::create_dir(path).unwrap();
            },
            Some("installation_unverified"),
            Some("installation_unverified"),
        ),
        (
            "changed record",
            |installed| {
                let path = installed.program.join("install-record.json");
                let mut record = std::fs::read(&path).unwrap();
                record.push(b' ');
                private(&path, &record);
            },
            Some("install_record_digest_mismatch"),
            Some("install_record_digest_mismatch"),
        ),
    ];
    for (name, change, metadata, full) in cases {
        let installed = fixture(windows_signing());
        change(&installed);
        let observed = match read_recorded(&installed.pointer) {
            RecordedDiscovery::Recorded(recorded) => {
                assert_eq!(recorded.version(), "1.9.0", "{name}");
                None
            }
            RecordedDiscovery::Unverified { code, .. } => Some(code),
            RecordedDiscovery::NotFound => panic!("{name}: the pointer exists"),
        };
        assert_eq!(observed.as_deref(), metadata, "{name}: metadata");
        let observed = match read(&installed.pointer, accept) {
            Discovery::Verified(_) => None,
            Discovery::Unverified { code, .. } => Some(code),
            Discovery::NotFound => panic!("{name}: the pointer exists"),
        };
        assert_eq!(observed.as_deref(), full, "{name}: full");
    }
    let owner = tempfile::tempdir().unwrap();
    assert!(matches!(
        read_recorded(&owner.path().join("AIRK/install-pointer/current.json")),
        RecordedDiscovery::NotFound
    ));
}

/// A folder link: a Windows junction or a Unix symbolic link.
fn link_folder(link: &Path, target: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // A junction needs no privilege, so this case can never be skipped.
        let made = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .creation_flags(0x0800_0000)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// A link that leads to the recorded bytes is still refused: the images must be
/// plain single-named files in plain folders, from the program folder down.
#[test]
fn both_readers_refuse_a_linked_folder_or_image() {
    type Change = fn(&Fixture, &Path);
    let cases: [(&str, Change, bool); 4] = [
        (
            "the folder moved out and back, no link",
            |installed, elsewhere| {
                let folder = installed.program.join("service");
                std::fs::rename(&folder, elsewhere).unwrap();
                std::fs::rename(elsewhere, &folder).unwrap();
            },
            true,
        ),
        (
            "linked program folder",
            |installed, elsewhere| {
                std::fs::rename(&installed.program, elsewhere).unwrap();
                link_folder(&installed.program, elsewhere);
                assert_eq!(
                    std::fs::read(installed.program.join("service/airksvc.exe")).unwrap(),
                    b"service image"
                );
            },
            false,
        ),
        (
            "linked service folder",
            |installed, elsewhere| {
                let folder = installed.program.join("service");
                std::fs::rename(&folder, elsewhere).unwrap();
                link_folder(&folder, elsewhere);
                assert_eq!(
                    std::fs::read(folder.join("airksvc.exe")).unwrap(),
                    b"service image"
                );
            },
            false,
        ),
        (
            "service image with a second name",
            |installed, elsewhere| {
                std::fs::hard_link(installed.program.join("service/airksvc.exe"), elsewhere)
                    .unwrap();
            },
            false,
        ),
    ];
    for (name, change, accepted) in cases {
        let installed = fixture(windows_signing());
        let elsewhere = installed.program.parent().unwrap().join("elsewhere");
        change(&installed, &elsewhere);
        let metadata = match read_recorded(&installed.pointer) {
            RecordedDiscovery::Recorded(_) => None,
            RecordedDiscovery::Unverified { code, .. } => Some(code),
            RecordedDiscovery::NotFound => panic!("{name}: the pointer exists"),
        };
        let full = match read(&installed.pointer, accept) {
            Discovery::Verified(_) => None,
            Discovery::Unverified { code, .. } => Some(code),
            Discovery::NotFound => panic!("{name}: the pointer exists"),
        };
        let expected = (!accepted).then_some("installation_unverified");
        assert_eq!(metadata.as_deref(), expected, "{name}: metadata");
        assert_eq!(full.as_deref(), expected, "{name}: full");
    }
}

/// A home or profile folder can be a link. The pointer and the record keep
/// naming paths through it, and both readers find the installation there.
#[test]
fn both_readers_accept_a_link_above_the_program_folder() {
    let installed = fixture(windows_signing());
    let home = installed.program.parent().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let moved = elsewhere.path().join("home");
    std::fs::rename(home, &moved).unwrap();
    link_folder(home, &moved);
    assert!(
        std::fs::symlink_metadata(home)
            .unwrap()
            .file_type()
            .is_symlink()
    );

    match read_recorded(&installed.pointer) {
        RecordedDiscovery::Recorded(recorded) => {
            assert_eq!(recorded.version(), "1.9.0");
            assert_eq!(recorded.data(), home.join("data"));
        }
        other => panic!("expected a recorded installation, got {other:?}"),
    }
    match read(&installed.pointer, accept) {
        Discovery::Verified(verified) => {
            assert_eq!(verified.airk, installed.program.join("service/airksvc.exe"));
            assert_eq!(verified.airkctl, installed.program.join("bin/airk.exe"));
        }
        other => panic!("expected a verified installation, got {other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn both_readers_refuse_an_image_that_is_a_symbolic_link() {
    let installed = fixture(windows_signing());
    let image = installed.program.join("service/airksvc.exe");
    let target = installed.program.join("service/target");
    std::fs::rename(&image, &target).unwrap();
    std::os::unix::fs::symlink(&target, &image).unwrap();
    assert!(matches!(
        read_recorded(&installed.pointer),
        RecordedDiscovery::Unverified { code, .. } if code == "installation_unverified"
    ));
    assert_eq!(
        code(read(&installed.pointer, accept)),
        "installation_unverified"
    );
}

#[test]
fn a_complete_installation_verifies_its_pair() {
    let installed = fixture(windows_signing());
    let verified = match read(&installed.pointer, accept) {
        Discovery::Verified(verified) => verified,
        other => panic!("expected a verified installation, got {other:?}"),
    };
    assert_eq!(verified.airk, installed.program.join("service/airksvc.exe"));
    assert_eq!(verified.airkctl, installed.program.join("bin/airk.exe"));
    assert_eq!(verified.record.version, "1.9.0");
}

#[test]
fn unsigned_images_are_refused_and_linux_rests_on_the_digest() {
    // The fixture images are not signed: a record naming the C10 Windows
    // identity is refused by Authenticode on Windows and as another
    // platform's record elsewhere.
    let installed = fixture(windows_signing());
    let expected = if cfg!(windows) {
        "signature_unverified"
    } else {
        "signing_platform_mismatch"
    };
    assert_eq!(code(read(&installed.pointer, platform_signature)), expected);
    let linux =
        fixture(json!({"platform": "linux", "signed": false, "integrity": "record-sha256"}));
    let outcome = read(&linux.pointer, platform_signature);
    if cfg!(all(unix, not(target_os = "macos"))) {
        assert!(matches!(outcome, Discovery::Verified(_)));
    } else {
        assert_eq!(code(outcome), "signing_platform_mismatch");
    }
}

#[test]
fn a_record_naming_another_signing_identity_is_refused() {
    let mut signing = windows_signing();
    signing["publisher"] = json!("CN=Someone Else, O=Someone Else, C=US");
    let installed = fixture(signing);
    let expected = if cfg!(windows) {
        "signing_identity_mismatch"
    } else {
        "signing_platform_mismatch"
    };
    assert_eq!(code(read(&installed.pointer, platform_signature)), expected);
    let macos = fixture(json!({"platform": "macos", "team_id": "ZZZZZ99999"}));
    let expected = if cfg!(target_os = "macos") {
        "signing_identity_mismatch"
    } else {
        "signing_platform_mismatch"
    };
    assert_eq!(code(read(&macos.pointer, platform_signature)), expected);
}

#[test]
fn the_signature_check_sees_both_verified_images() {
    let installed = fixture(windows_signing());
    let seen = std::cell::RefCell::new(Vec::new());
    let outcome = read(&installed.pointer, |_: &Signing, executables: &[&Path]| {
        seen.borrow_mut()
            .extend(executables.iter().map(|path| path.to_path_buf()));
        Ok(())
    });
    assert!(matches!(outcome, Discovery::Verified(_)));
    assert_eq!(
        seen.into_inner(),
        vec![
            installed.program.join("bin/airk.exe"),
            installed.program.join("service/airksvc.exe"),
        ]
    );
}

/// Both images stay open while their signatures are checked. Windows then lets
/// others read them, and refuses to write, rename, delete or replace them.
#[cfg(windows)]
#[test]
fn both_images_stay_as_hashed_until_the_signature_check_ends() {
    let installed = fixture(windows_signing());
    let root = installed.program.parent().unwrap();
    let (spare, moved) = (root.join("spare"), root.join("moved"));
    std::fs::write(&spare, b"SERVICE IMAGE").unwrap();
    let attempts = |image: &Path| {
        [
            std::fs::OpenOptions::new().write(true).open(image).is_ok(),
            std::fs::rename(image, &moved).is_ok(),
            std::fs::rename(&spare, image).is_ok(),
            std::fs::remove_file(image).is_ok(),
        ]
    };
    let checked = std::cell::Cell::new(0);
    let outcome = read(&installed.pointer, |_: &Signing, images: &[&Path]| {
        for image in images {
            assert_eq!(attempts(image), [false; 4], "{}", image.display());
            let content: &[u8] = match image.file_name().unwrap().to_str().unwrap() {
                "airk.exe" => b"ctl image",
                _ => b"service image",
            };
            assert_eq!(std::fs::read(image).unwrap(), content);
            checked.set(checked.get() + 1);
        }
        Ok(())
    });
    assert!(matches!(outcome, Discovery::Verified(_)));
    assert_eq!(checked.get(), 2);
    // The check has ended, so the same steps succeed again.
    let image = installed.program.join("service/airksvc.exe");
    assert!(std::fs::OpenOptions::new().write(true).open(&image).is_ok());
    std::fs::rename(&image, &moved).unwrap();
    std::fs::rename(&spare, &image).unwrap();
    std::fs::remove_file(&image).unwrap();
}

#[test]
fn a_changed_executable_is_refused() {
    let installed = fixture(windows_signing());
    let airk = installed.program.join("service/airksvc.exe");
    private(&airk, b"service imagX");
    assert_eq!(
        code(read(&installed.pointer, accept)),
        "installation_unverified"
    );
    private(&airk, b"service image and more");
    assert_eq!(
        code(read(&installed.pointer, accept)),
        "installation_unverified"
    );
}

#[test]
fn a_record_changed_after_its_pointer_is_refused() {
    let installed = fixture(windows_signing());
    let path = installed.program.join("install-record.json");
    let mut bytes = std::fs::read(&path).unwrap();
    let last = bytes.len() - 2;
    bytes[last] = b' ';
    private(&path, &bytes);
    assert_eq!(
        code(read(&installed.pointer, accept)),
        "install_record_digest_mismatch"
    );
}

#[test]
fn an_oversize_pointer_is_refused_before_decoding() {
    let installed = fixture(windows_signing());
    private(&installed.pointer, &vec![b' '; MAX_POINTER_BYTES + 1]);
    assert_eq!(
        code(read(&installed.pointer, accept)),
        "installation_unverified"
    );
}

#[cfg(unix)]
#[test]
fn a_shared_or_linked_pointer_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let installed = fixture(windows_signing());
    std::fs::set_permissions(&installed.pointer, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        code(read(&installed.pointer, accept)),
        "installation_unverified"
    );
    std::fs::set_permissions(&installed.pointer, std::fs::Permissions::from_mode(0o600)).unwrap();
    let link = installed.pointer.with_file_name("link.json");
    std::os::unix::fs::symlink(&installed.pointer, &link).unwrap();
    assert_eq!(code(read(&link, accept)), "installation_unverified");
}

#[test]
fn the_pointer_path_is_fixed_per_user() {
    let path = pointer_path().unwrap();
    assert!(path.is_absolute());
    assert!(path.ends_with(Path::new("install-pointer").join("current.json")));
}
