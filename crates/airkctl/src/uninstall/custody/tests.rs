// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::install_record::inno_handoff::{HANDOFF_SCHEMA, ORIGINAL_OPERATION};
use serde_json::json;

struct Fixture {
    _owner: tempfile::TempDir,
    program: PathBuf,
    verified: Verified,
    handoff: InnoHandoff,
}
fn hash(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}
fn write(root: &Path, name: &str, bytes: &[u8]) {
    airk_ipc::private_record::write_private(root, name, bytes, 64 * 1024, true).unwrap();
}
fn fixture() -> Fixture {
    let owner = tempfile::tempdir().unwrap();
    let program = owner.path().canonicalize().unwrap().join("program");
    #[cfg(windows)]
    let program = PathBuf::from(program.to_str().unwrap().trim_start_matches(r"\\?\"));
    airk_ipc::endpoint::prepare_root(&program).unwrap();
    let mut verified = crate::uninstall::tests::verified();
    verified.pointer.program = program.to_string_lossy().into();
    verified.record.locations.program = verified.pointer.program.clone();
    verified.pointer.record_sha256 = hash(&canonical(&verified.record));
    let exe = b"inert uninstaller";
    let data = b"finalized script data";
    write(&program, "unins000.exe", exe);
    write(&program, "unins000.dat", data);
    let handoff = InnoHandoff {
        schema: HANDOFF_SCHEMA.into(),
        install_id: verified.record.install_id,
        operation_id: verified.record.installed_by.operation_id,
        version: verified.record.version.clone(),
        capability: ORIGINAL_OPERATION.into(),
        uninstaller: Executable {
            path: "unins000.exe".into(),
            sha256: hash(exe),
            bytes: exe.len() as u64,
        },
        data: Executable {
            path: "unins000.dat".into(),
            sha256: hash(data),
            bytes: data.len() as u64,
        },
    };
    write(&program, HANDOFF_FILE, &canonical(&handoff));
    Fixture {
        _owner: owner,
        program,
        verified,
        handoff,
    }
}
fn image(f: &Fixture) -> InstallationImage {
    InstallationImage {
        pointer: f.verified.pointer.clone(),
        record: f.verified.record.clone(),
    }
}

#[test]
fn only_the_unique_bound_exe_and_finalized_dat_pass_native_handoff_selection() {
    let f = fixture();
    let observed = std::cell::RefCell::new(Vec::new());
    let selected = inno(&f.program, &image(&f), |_, paths| {
        observed
            .borrow_mut()
            .extend(paths.iter().map(|path| path.to_path_buf()));
        Ok(())
    })
    .unwrap();
    assert_eq!(selected.path, f.program.join("unins000.exe"));
    assert_eq!(*observed.borrow(), vec![f.program.join("unins000.exe")]);
}

#[cfg(windows)]
#[test]
fn original_pair_can_be_probed_for_delete_sharing_before_cli_launch() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_GENERIC_READ, FILE_SHARE_DELETE, FILE_SHARE_READ,
    };
    let f = fixture();
    let selected = inno(&f.program, &image(&f), |_, _| Ok(())).unwrap();
    let path = selected.path.clone();
    let preflight = || {
        OpenOptions::new()
            .access_mode(DELETE | FILE_GENERIC_READ)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .open(&path)
    };
    assert_eq!(preflight().unwrap_err().raw_os_error(), Some(32));
    drop(selected);
    assert!(preflight().is_ok());
}

#[test]
fn changed_dat_or_duplicate_uninstaller_refuses_before_signature_or_launch() {
    let f = fixture();
    write(&f.program, "unins000.dat", b"changed script bytes");
    assert!(
        inno(&f.program, &image(&f), |_, _| panic!(
            "changed DAT must refuse before signature/launch"
        ))
        .is_err()
    );
    write(&f.program, "unins000.dat", b"finalized script data");
    write(&f.program, "unins001.exe", b"second inert uninstaller");
    assert!(
        inno(&f.program, &image(&f), |_, _| panic!(
            "ambiguity must refuse before signature/launch"
        ))
        .is_err()
    );
}

#[test]
fn missing_legacy_receipt_or_foreign_i4_operation_refuses_handoff() {
    let f = fixture();
    std::fs::remove_file(f.program.join(HANDOFF_FILE)).unwrap();
    assert!(inno(&f.program, &image(&f), |_, _| Ok(())).is_err());
    let mut handoff = f.handoff.clone();
    handoff.operation_id = Incarnation::from_bytes([0x44; 16]);
    write(&f.program, HANDOFF_FILE, &canonical(&handoff));
    assert!(inno(&f.program, &image(&f), |_, _| Ok(())).is_err());
}

fn recovery_fixture() -> (Fixture, serde_json::Map<String, serde_json::Value>) {
    let mut f = fixture();
    let mut files = serde_json::Map::new();
    for (role, bytes) in [
        ("airk", b"inert native setup".as_slice()),
        ("airkctl", b"inert CLI".as_slice()),
    ] {
        let relative = if role == "airk" {
            f.verified.record.executables.airk.path.clone()
        } else {
            f.verified.record.executables.airkctl.path.clone()
        };
        let parent = f.program.join(&relative).parent().unwrap().to_owned();
        airk_ipc::endpoint::prepare_root(&parent).unwrap();
        write(
            &parent,
            Path::new(&relative).file_name().unwrap().to_str().unwrap(),
            bytes,
        );
        let executable = if role == "airk" {
            &mut f.verified.record.executables.airk
        } else {
            &mut f.verified.record.executables.airkctl
        };
        executable.sha256 = hash(bytes);
        executable.bytes = bytes.len() as u64;
        files.insert(
            relative.clone(),
            json!({"sha256":hash(bytes),"bytes":bytes.len()}),
        );
    }
    f.verified.pointer.record_sha256 = hash(&canonical(&f.verified.record));
    (f, files)
}

fn retain_fixture(f: &Fixture, files: serde_json::Map<String, serde_json::Value>) -> PathBuf {
    let bytes = serde_json::to_vec(&json!({"schema":"airk-service-payload/1", "version":f.verified.record.version,
        "channel":f.verified.record.channel,"target":f.verified.record.target,
        "executables":{"airkctl":f.verified.record.executables.airkctl.path,"airk":f.verified.record.executables.airk.path},
        "files":files,"admin_assets":f.verified.record.admin_assets,"signing":f.verified.record.signing})).unwrap();
    airk_ipc::private_record::write_private(
        &f.program,
        INVENTORY_FILE,
        &bytes,
        MAX_INVENTORY_BYTES,
        true,
    )
    .unwrap();
    let (raw, inventory) = super::inventory(&f.program, &f.verified).unwrap();
    let folder = f
        ._owner
        .path()
        .canonicalize()
        .unwrap()
        .join("private-recovery");
    airk_ipc::endpoint::prepare_root(&folder).unwrap();
    let recovery = retain(
        &f.program,
        &folder,
        &f.verified,
        &raw,
        &inventory,
        |_, images| {
            assert_eq!(
                images,
                [
                    folder
                        .join("recovery-program")
                        .join(&f.verified.record.executables.airkctl.path)
                        .as_path(),
                    folder
                        .join("recovery-program")
                        .join(&f.verified.record.executables.airk.path)
                        .as_path(),
                ]
            );
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(std::fs::read(folder.join(INVENTORY_FILE)).unwrap(), bytes);
    recovery
}

#[test]
fn retained_runtime_keeps_approved_dependencies_and_excludes_foreign_files() {
    let (f, mut files) = recovery_fixture();
    let dependency = b"inert native dependency";
    let parent = f.program.join("lib");
    airk_ipc::endpoint::prepare_root(&parent).unwrap();
    write(&parent, "dependency.bin", dependency);
    files.insert(
        "lib/dependency.bin".into(),
        json!({"sha256":hash(dependency),"bytes":dependency.len()}),
    );
    write(&f.program, "foreign.txt", b"unowned file remains");
    let recovery = retain_fixture(&f, files);
    assert_eq!(
        std::fs::read(recovery.join("lib/dependency.bin")).unwrap(),
        dependency
    );
    assert!(!recovery.join("foreign.txt").exists());
    assert_eq!(
        std::fs::read(f.program.join("foreign.txt")).unwrap(),
        b"unowned file remains"
    );
}

#[test]
fn distinct_recovery_directories_sync_deepest_first_with_root_last() {
    let files = [
        "root-file",
        "lib/a",
        "lib/nested/a",
        "lib/nested/b",
        "lib/nested/deeper/c",
        "bin/airk",
        "models/section/data",
    ];
    assert_eq!(
        recovery_sync_order(files.into_iter()),
        [
            "lib/nested/deeper",
            "models/section",
            "lib/nested",
            "models",
            "lib",
            "bin",
            ""
        ]
    );
}

#[cfg(unix)]
#[test]
fn recovery_retains_many_files_under_a_low_descriptor_limit() {
    const CHILD: &str = "AIRK_TEST_UNINSTALL_CUSTODY_LIMIT_CHILD";
    const COMPLETED: &str = "bounded recovery copy completed";
    if std::env::var_os(CHILD).is_none() {
        let case = format!(
            "{}::recovery_retains_many_files_under_a_low_descriptor_limit",
            module_path!().split_once("::").unwrap().1,
        );
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &case, "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains(COMPLETED),
            "child status {}\n{}\n{}",
            output.status,
            stdout,
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    // This test re-executes itself so the process-wide limit change is isolated.
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: limit is valid writable storage for getrlimit's output.
    assert_eq!(
        unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) },
        0
    );
    limit.rlim_cur = limit.rlim_cur.min(128);
    // SAFETY: limit is initialized and no field raises the inherited limit.
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) }, 0);

    let (f, mut files) = recovery_fixture();
    let payload = b"tracked recovery data";
    let entry = json!({"sha256":hash(payload),"bytes":payload.len()});
    for group in 0..300 {
        let directory = format!("lib/group-{group}/shared");
        let parent = f.program.join(&directory);
        airk_ipc::endpoint::prepare_root(&parent).unwrap();
        for index in 0..4 {
            let name = format!("file-{index}.bin");
            write(&parent, &name, payload);
            files.insert(format!("{directory}/{name}"), entry.clone());
        }
    }
    assert_eq!(files.len(), 1202);
    let approved: Vec<_> = files.keys().cloned().collect();
    let recovery = retain_fixture(&f, files);
    for relative in approved {
        assert!(recovery.join(relative).is_file());
    }
    assert_eq!(
        std::fs::read(recovery.join("lib/group-299/shared/file-3.bin")).unwrap(),
        payload
    );
    println!("{COMPLETED} at soft limit {}", limit.rlim_cur);
}
