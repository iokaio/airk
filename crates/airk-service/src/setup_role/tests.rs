// SPDX-License-Identifier: Apache-2.0
//! Pure setup decisions against reviewed expectations:
//! `fixtures/split/i4/interruptions.json` for resume, and literal cases for
//! admission, acknowledgement and the location rules.
use super::plan::{self, Action, Mode};
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    install_record::{
        Acknowledgements, IndexDeletion, Locations, OperationKind, SETUP_OPERATION_SCHEMA,
        SETUP_RECEIPT_SCHEMA, SetupOperation, SetupOptions, SetupPhase, SetupReceipt,
    },
};
use serde_json::Value;
use std::{collections::BTreeSet, path::PathBuf};

const INTERRUPTIONS: &str = include_str!("../../../../fixtures/split/i4/interruptions.json");

fn parse<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).expect("fixture value")
}

/// A system can put every home folder behind its own link, such as
/// `/home -> var/home`. `/var/run -> /run` is such a link on every Linux host.
#[cfg(target_os = "linux")]
#[test]
fn a_home_behind_a_host_link_passes_the_first_installation_check() {
    let pointer = std::path::Path::new(
        "/var/run/lock/airk-test-absent-home/.config/airk/install-pointer/current.json",
    );
    super::refuse_retired_portable(pointer).unwrap();
}

#[test]
fn resumes_run_the_reviewed_remaining_actions() {
    let fixture: Value = serde_json::from_str(INTERRUPTIONS).unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let kind: OperationKind = parse(&case["kind"]);
        let options: SetupOptions = parse(&fixture["options"][case["options"].as_str().unwrap()]);
        let mode: Mode = parse(&case["mode"]);
        let recorded: Vec<SetupPhase> = parse(&case["recorded"]);
        let observed = plan::remaining(kind, &options, mode, &recorded);
        match case.get("refused") {
            Some(code) => assert_eq!(observed, Err(code.as_str().unwrap()), "{name}"),
            None => {
                let expected: Vec<Action> = parse(&case["expect"]);
                assert_eq!(observed, Ok(expected), "{name}");
            }
        }
    }
}

/// A host-absolute fixture home (Windows paths need a drive).
fn base() -> &'static str {
    if cfg!(windows) {
        "C:/Users/fixture"
    } else {
        "/home/fixture"
    }
}

fn locations(root: &str) -> Locations {
    let join = |leaf: &str| format!("{root}{leaf}");
    Locations {
        program: join("/Programs/AIRK"),
        data: join("/AIRK/data/indexes"),
        state: join("/AIRK/state/service"),
        cache: join("/AIRK/cache/service"),
        logs: join("/AIRK/logs/service"),
    }
}

fn operation(kind: OperationKind) -> SetupOperation {
    SetupOperation {
        schema: SETUP_OPERATION_SCHEMA.into(),
        operation_id: Incarnation::from_bytes([0x0e; 16]),
        kind,
        created_unix_ms: 1_800_000_000_000,
        expires_unix_ms: 1_800_000_600_000,
        requested_by: "inno".into(),
        acknowledgements: Acknowledgements {
            predecessor_removal: false,
            index_reset: false,
        },
        locations: locations(base()),
        payload_inventory_sha256: Sha256Digest::from_bytes([5; 32]),
        options: SetupOptions {
            login_startup: true,
            trust: None,
            start: true,
            delete_indexes: IndexDeletion::Keep,
            skip_path_alias_check: false,
        },
    }
}

#[test]
fn inno_alias_opt_out_keeps_the_upgrade_actions_and_recovery_fence() {
    use airk_core::install_record::canonical;
    let mut request = operation(OperationKind::Upgrade);
    if cfg!(windows) {
        request.locations = locations(r"C:\Users\fixture");
    }
    let old = request.options.clone();
    request.options.skip_path_alias_check = true;
    SetupOperation::decode(&canonical(&request), request.created_unix_ms).unwrap();
    for mode in [Mode::Prepare, Mode::Complete] {
        assert_eq!(
            plan::actions(request.kind, &request.options, mode),
            plan::actions(request.kind, &old, mode)
        );
    }
    assert_eq!(
        plan::remaining(
            request.kind,
            &request.options,
            Mode::Complete,
            &[SetupPhase::Locked]
        ),
        plan::remaining(request.kind, &old, Mode::Complete, &[SetupPhase::Locked])
    );
}

#[test]
fn portable_uninstall_keeps_data_and_every_purge_requires_explicit_reset_consent() {
    let mut options = operation(OperationKind::Uninstall).options;
    options.delete_indexes = IndexDeletion::Keep;
    assert!(plan::reset_admission(OperationKind::Uninstall, &options, false, false, true).is_ok());
    assert!(plan::reset_admission(OperationKind::Uninstall, &options, true, false, false).is_err());
    assert!(plan::reset_admission(OperationKind::Uninstall, &options, false, true, false).is_ok());
    assert!(
        !plan::actions(OperationKind::Uninstall, &options, Mode::Complete)
            .unwrap()
            .contains(&plan::Action::PurgeData)
    );
    options.delete_indexes = IndexDeletion::Ask;
    assert!(plan::reset_admission(OperationKind::Uninstall, &options, false, false, true).is_err());
    options.delete_indexes = IndexDeletion::Purge;
    for portable in [false, true] {
        assert!(
            plan::reset_admission(OperationKind::Uninstall, &options, false, false, portable)
                .is_err()
        );
        assert!(
            plan::reset_admission(OperationKind::Uninstall, &options, true, false, portable)
                .is_ok()
        );
    }
}

#[test]
fn acknowledged_placing_reset_purges_after_drain_and_before_any_publication() {
    let mut options = operation(OperationKind::Install).options;
    options.delete_indexes = IndexDeletion::Purge;
    assert_eq!(
        plan::actions(OperationKind::Upgrade, &options, Mode::Complete).unwrap(),
        vec![
            Action::Lock,
            Action::RetirePredecessors,
            Action::Drain,
            Action::PurgeData,
            Action::VerifyPlacement,
            Action::WriteRecord,
            Action::WritePointer,
            Action::RegisterLogin,
            Action::RetireLegacyTrust,
            Action::Start,
            Action::Close,
        ]
    );
    assert_eq!(
        plan::actions(OperationKind::Upgrade, &options, Mode::Prepare).unwrap(),
        vec![Action::Lock, Action::RetirePredecessors, Action::Drain,]
    );
}

#[test]
fn portable_windows_cleanup_is_native_and_inno_keeps_its_wrapper_owner() {
    use airk_core::install_record::Installer;
    assert!(plan::removes_owned_program(
        plan::Host::Windows,
        Installer::Portable
    ));
    assert!(!plan::removes_owned_program(
        plan::Host::Windows,
        Installer::Inno
    ));
    assert!(plan::removes_owned_program(
        plan::Host::Linux,
        Installer::InstallSh
    ));
    assert!(plan::removes_owned_program(
        plan::Host::Macos,
        Installer::Dmg
    ));
}

fn receipt(operation_sha256: Sha256Digest, closed: bool) -> SetupReceipt {
    SetupReceipt {
        schema: SETUP_RECEIPT_SCHEMA.into(),
        operation_id: Incarnation::from_bytes([0x0e; 16]),
        operation_sha256,
        kind: OperationKind::Install,
        expires_unix_ms: 1_800_000_600_000,
        steps: Vec::new(),
        retired: Vec::new(),
        leftovers: Vec::new(),
        failure: None,
        closed,
    }
}

#[test]
fn a_receipt_admits_only_its_own_open_operation() {
    let bytes = Sha256Digest::from_bytes([1; 32]);
    let install = operation(OperationKind::Install);
    assert_eq!(
        plan::admit_resume(&receipt(bytes, false), &install, bytes),
        Ok(())
    );
    assert_eq!(
        plan::admit_resume(&receipt(bytes, true), &install, bytes),
        Err("setup_operation_consumed")
    );
    assert_eq!(
        plan::admit_resume(
            &receipt(bytes, false),
            &install,
            Sha256Digest::from_bytes([2; 32])
        ),
        Err("setup_operation_changed")
    );
    assert_eq!(
        plan::admit_resume(
            &receipt(bytes, false),
            &operation(OperationKind::Repair),
            bytes
        ),
        Err("setup_operation_changed")
    );
}

#[test]
fn predecessors_need_both_acknowledgements() {
    let mut install = operation(OperationKind::Install);
    assert_eq!(plan::acknowledged(&install, 0), Ok(()));
    assert_eq!(
        plan::acknowledged(&install, 1),
        Err("predecessor_acknowledgement_required")
    );
    install.acknowledgements.predecessor_removal = true;
    assert_eq!(
        plan::acknowledged(&install, 1),
        Err("predecessor_acknowledgement_required")
    );
    install.acknowledgements.index_reset = true;
    assert_eq!(plan::acknowledged(&install, 2), Ok(()));
}

#[test]
fn chosen_locations_may_not_nest_or_overlap_earlier_roots() {
    let base = base();
    let good = locations(base);
    let earlier = vec![
        PathBuf::from(format!("{base}/AIRK/service-1.4")),
        PathBuf::from(format!("{base}/AIRK/state/service-1.4")),
    ];
    assert_eq!(
        plan::location_conflicts(&good, &earlier, false),
        Vec::<String>::new()
    );

    let mut nested = good.clone();
    nested.cache = format!("{base}/AIRK/data/indexes/cache");
    let problems = plan::location_conflicts(&nested, &earlier, false);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("data location") && problems[0].contains("cache location"));

    let mut inside = good.clone();
    inside.data = format!("{base}/AIRK/service-1.4/indexes");
    assert_eq!(plan::location_conflicts(&inside, &earlier, false).len(), 1);

    let mut containing = good.clone();
    containing.logs = format!("{base}/AIRK/state");
    // It contains the earlier state root and the chosen state location.
    assert_eq!(
        plan::location_conflicts(&containing, &earlier, false).len(),
        2
    );

    let mut top = good.clone();
    top.program = "/home".into();
    assert!(!plan::location_conflicts(&top, &[], false).is_empty());

    let mut relative = good;
    relative.state = "state/service".into();
    assert!(!plan::location_conflicts(&relative, &[], false).is_empty());
}

#[test]
fn windows_comparison_ignores_case() {
    let base = base();
    let mut chosen = locations(base);
    chosen.data = format!("{}/airk/SERVICE-1.4", base.to_uppercase());
    let earlier = vec![PathBuf::from(format!("{base}/AIRK/service-1.4"))];
    assert_eq!(plan::location_conflicts(&chosen, &earlier, true).len(), 1);
    assert!(plan::location_conflicts(&chosen, &earlier, false).is_empty());
}

#[test]
fn a_program_folder_holds_only_listed_and_owned_files() {
    let listed: BTreeSet<String> = ["bin/airk.exe", "service/airk.exe", "notices/LICENSE"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let entries: Vec<String> = [
        "bin/airk.exe",
        "install-record.json",
        "notices/LICENSE",
        "payload-inventory.json",
        "service/airk.exe",
        "unins000.dat",
        "unins000.exe",
        "unins01.exe",
        "uninsXYZ.exe",
        "readme.txt",
        "service/airk-old.exe",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(
        plan::foreign_program_entries(&entries, &listed),
        vec![
            "unins01.exe".to_owned(),
            "uninsXYZ.exe".to_owned(),
            "readme.txt".to_owned(),
            "service/airk-old.exe".to_owned(),
        ]
    );
}

#[test]
fn program_relative_paths_stay_inside() {
    for good in [
        "bin/airk.exe",
        "service/airk.exe",
        "notices/inno-setup/LICENSE.txt",
    ] {
        assert!(plan::relative_inside(good), "{good}");
    }
    for bad in [
        "",
        "/bin/airk",
        "../airk.exe",
        "bin/../x",
        "bin\\airk.exe",
        "C:/x",
        "bin//x",
        "./x",
    ] {
        assert!(!plan::relative_inside(bad), "{bad}");
    }
    assert_eq!(
        plan::program_file(&PathBuf::from("/opt/airk"), "service/airk"),
        PathBuf::from("/opt/airk").join("service").join("airk")
    );
}

#[test]
fn this_airk_pairs_with_airkctls_i2_contract() {
    assert_eq!(super::I2_CONTRACT, airkctl::contract::I2_CONTRACT);
}

#[test]
fn the_unix_installers_link_receipt_is_owned_program_content() {
    let listed: BTreeSet<String> = ["bin/airk", "service/airk"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let entries = vec!["airkctl-link-owner.txt".to_owned(), "bin/airk".to_owned()];
    assert!(plan::foreign_program_entries(&entries, &listed).is_empty());
}

#[test]
fn only_macos_and_linux_removals_delete_program_files() {
    assert!(!plan::removes_program_files(plan::Host::Windows));
    assert!(plan::removes_program_files(plan::Host::Linux));
    assert!(plan::removes_program_files(plan::Host::Macos));
}

#[test]
fn a_link_receipt_owns_only_a_local_bin_link_to_this_airkctl() {
    let base = base();
    let airkctl = PathBuf::from(format!("{base}/.local/lib/airk-service/bin/airk"));
    let link = format!("{base}/.local/bin/airk");
    let receipt = |link: &str, target: &str| format!("airk-airkctl-link/1\n{link}\n{target}\n");
    let target = airkctl.display().to_string();
    assert_eq!(
        plan::owned_link(&receipt(&link, &target), &airkctl),
        Ok(PathBuf::from(&link))
    );
    assert_eq!(
        plan::owned_link(&receipt(&link, "/elsewhere/bin/airk"), &airkctl),
        Err("link_receipt_foreign")
    );
    for bad in [
        receipt("relative/.local/bin/airk", &target),
        receipt(&format!("{base}/.local/bin/other"), &target),
        receipt(&format!("{base}/x/../.local/bin/airk"), &target),
        format!("airk-airkctl-link/2\n{link}\n{target}\n"),
        format!("airk-airkctl-link/1\n{link}\n{target}"),
        format!("airk-airkctl-link/1\n{link}\n{target}\nextra\n"),
        String::new(),
    ] {
        assert_eq!(
            plan::owned_link(&bad, &airkctl),
            Err("link_receipt_malformed"),
            "{bad:?}"
        );
    }
}

#[test]
fn a_link_is_removed_only_while_it_points_at_this_airkctl() {
    use plan::{LinkAction, LinkObservation};
    let airkctl = PathBuf::from(format!("{}/program/bin/airk", base()));
    assert_eq!(
        plan::link_action(&LinkObservation::Link(airkctl.clone()), &airkctl),
        LinkAction::Remove
    );
    assert_eq!(
        plan::link_action(&LinkObservation::Absent, &airkctl),
        LinkAction::AlreadyGone
    );
    assert!(matches!(
        plan::link_action(
            &LinkObservation::Link(PathBuf::from("/usr/bin/airk")),
            &airkctl
        ),
        LinkAction::Leave(_)
    ));
    assert!(matches!(
        plan::link_action(&LinkObservation::Other, &airkctl),
        LinkAction::Leave(_)
    ));
}

#[test]
fn program_removal_deletes_the_running_airk_last_and_folders_deepest_first() {
    let listed: BTreeSet<String> = [
        "AIRK.app/Contents/Info.plist",
        "AIRK.app/Contents/MacOS/airk",
        "AIRK.app/Contents/MacOS/airksvc",
        "notices/LICENSE",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let order = plan::program_removal(&listed, "AIRK.app/Contents/MacOS/airksvc");
    assert_eq!(
        order,
        vec![
            "AIRK.app/Contents/Info.plist".to_owned(),
            "AIRK.app/Contents/MacOS/airk".to_owned(),
            "notices/LICENSE".to_owned(),
            "payload-inventory.json".to_owned(),
            "AIRK.app/Contents/MacOS/airksvc".to_owned(),
        ]
    );
    assert_eq!(
        plan::program_folders(&order),
        vec![
            "AIRK.app/Contents/MacOS".to_owned(),
            "AIRK.app/Contents".to_owned(),
            "AIRK.app".to_owned(),
            "notices".to_owned(),
        ]
    );
}

#[cfg(windows)]
#[test]
fn a_location_parent_may_be_readable_by_others_but_an_existing_location_may_not()
-> anyhow::Result<()> {
    let temporary = airk_host::test_support::tempdir()?;
    let parent = temporary.path().join("parent");
    airk_ipc::endpoint::prepare_root(&parent)?;
    let status = std::process::Command::new("icacls")
        .arg(&parent)
        .args(["/grant", "*S-1-5-32-545:(OI)(CI)(RX)", "/q"])
        .status()?;
    assert!(status.success());
    super::files::safe_parent(&parent)?;
    let refusal = format!("{:#}", super::files::owned_folder(&parent).unwrap_err());
    assert!(
        refusal.contains("choose a folder that does not exist yet"),
        "{refusal}"
    );
    super::in_place_journey::installed_location_projection_refuses_readable_output(&parent)
}

#[test]
fn a_leftover_is_reported_to_the_installer_and_nothing_else_is() {
    use super::{Leftover, leftovers::leftover_notice};
    use std::path::Path;

    let report = Path::new("fixture/leftovers.txt");
    assert_eq!(leftover_notice(&[], report), None);
    let notice = leftover_notice(
        &[
            Leftover {
                item: r"C:\Users\fixture\AppData\Local\AIRK\runtime".into(),
                reason: "captured runtime manager command differs from its installation".into(),
                restarts_old_service: true,
            },
            Leftover {
                item: "stale trust".into(),
                reason: "not found".into(),
                restarts_old_service: false,
            },
        ],
        report,
    )
    .expect("a notice");
    assert_eq!(
        notice,
        concat!(
            "Earlier AIRK programs, registrations, or possible restart risks\n",
            "  - C:\\Users\\fixture\\AppData\\Local\\AIRK\\runtime (possible old-service restart) — captured runtime manager command differs from its installation\n",
            "Files kept in place and other setup observations\n",
            "  - Other setup observations in the report: 1.\n",
            "Summary only. Full details: fixture/leftovers.txt\n",
        )
    );
}

#[test]
fn receipts_share_one_safe_folder_summary_and_keep_all_report_rows() -> anyhow::Result<()> {
    use super::{Leftover, leftovers};

    let temporary = airk_host::test_support::tempdir()?;
    // Setup writes only below a private folder, whatever the temporary folder allows.
    let folder = temporary.path().join("private");
    airk_ipc::endpoint::prepare_root(&folder)?;
    let directory = folder.join("launcher").join("extension-uninstall");
    let report_path = folder.join("leftovers.txt");
    let items: Vec<_> = (1..=26)
        .map(|i| Leftover {
            item: directory.join(format!("{i:064x}.json")).display().to_string(),
            reason: format!(
                "unproven_preserved: original extension PATH/shell retirement receipt number {i}; preserved, no cleanup was authorized by this observation"
            ),
            restarts_old_service: false,
        })
        .collect();
    leftovers::publish(&folder, &items, &folder.join("receipt.json"))?;
    let summary = std::fs::read_to_string(folder.join("leftovers-summary.txt"))?;
    assert_eq!(
        summary,
        format!(
            "Files kept in place and other setup observations\n  - 26 items in {} — kept for their original owner and safe to leave.\nSummary only. Full details: {}\n",
            directory.display(),
            report_path.display()
        )
    );
    assert!(!summary.contains("may still be running"));

    let full = std::fs::read_to_string(report_path)?;
    let rows: Vec<_> = full.lines().collect();
    assert_eq!(rows.len(), 52);
    for (i, pair) in (1..=26).zip(rows.as_chunks::<2>().0) {
        assert_eq!(
            pair[0],
            format!(
                "{}: unproven_preserved: original extension PATH/shell retirement receipt number {i}; preserved, no cleanup was authorized by this observation",
                directory.join(format!("{i:064x}.json")).display()
            )
        );
        assert_eq!(pair[1], "  restarts_old_service: false");
    }
    Ok(())
}

#[test]
fn unavailable_leftover_outputs_point_to_the_surviving_record() -> anyhow::Result<()> {
    use super::{Leftover, leftovers};

    let directory = airk_host::test_support::tempdir()?;
    let folder = &directory.path().join("private");
    airk_ipc::endpoint::prepare_root(folder)?;
    let receipt = folder.join("receipt.json");
    let report = folder.join("leftovers.txt");
    let summary = folder.join("leftovers-summary.txt");
    let rows = [Leftover {
        item: "startup registration".to_string(),
        reason: "ownership unproven".to_string(),
        restarts_old_service: true,
    }];

    std::fs::create_dir(&report)?;
    leftovers::publish(folder, &rows, &receipt)?;
    let fallback = std::fs::read_to_string(&summary)?;
    assert!(fallback.starts_with("AIRK could not write leftovers.txt.\n"));
    assert!(fallback.contains(&format!("Full details: {}", receipt.display())));

    std::fs::remove_file(&summary)?;
    std::fs::remove_dir(&report)?;
    std::fs::create_dir(&summary)?;
    let error = leftovers::publish(folder, &rows, &receipt).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("setup_leftover_notice_unavailable:")
    );
    assert!(
        error
            .to_string()
            .contains(&format!("Full details: {}", report.display()))
    );
    assert!(std::fs::read_to_string(&report)?.contains("startup registration: ownership unproven"));

    std::fs::remove_file(&report)?;
    std::fs::create_dir(&report)?;
    let error = leftovers::publish(folder, &rows, &receipt).unwrap_err();
    assert!(
        error
            .to_string()
            .contains(&format!("Full details: {}", receipt.display()))
    );
    Ok(())
}

#[test]
fn setup_notice_caps_running_items_and_multiline_details_before_other_groups() {
    use super::{Leftover, leftovers::leftover_notice};

    let root = std::env::current_dir().unwrap();
    let mut items = vec![
        Leftover {
            item: root.join("data.previous").display().to_string(),
            reason: "set_aside: renamed original data".into(),
            restarts_old_service: false,
        },
        Leftover {
            item: root.join("cache/copy.json").display().to_string(),
            reason: "unproven_preserved: saved cache".into(),
            restarts_old_service: false,
        },
        Leftover {
            item: "editor airk.exe".into(),
            reason: "unproven_preserved: old editor CLI copy; retained".into(),
            restarts_old_service: false,
        },
    ];
    items.extend((1..=6).map(|i| Leftover {
        item: format!("startup registration {i}"),
        reason: format!("unproven_preserved: {}\nforged line", "界".repeat(200)),
        restarts_old_service: true,
    }));
    let notice = leftover_notice(&items, &root.join("leftovers.txt")).unwrap();
    let lines: Vec<_> = notice.lines().collect();
    assert_eq!(
        lines[0],
        "Earlier AIRK programs, registrations, or possible restart risks"
    );
    for (index, line) in lines.iter().skip(1).take(5).enumerate() {
        let i = index + 1;
        assert!(line.starts_with(&format!(
            "  - startup registration {i} (possible old-service restart)"
        )));
        assert!(line.ends_with('…'));
    }
    assert_eq!(lines[6], "  - and 2 more");
    assert!(lines[7].starts_with("Setup recovered"));
    assert!(lines[9].starts_with("Files kept"));
    assert!(!notice.contains("forged line"));
    assert!(lines.len() <= 19 && notice.chars().count() <= 3_400);

    let explicit = leftover_notice(&items[..3], &root.join("leftovers.txt")).unwrap();
    assert!(explicit.lines().nth(1).unwrap().contains("editor airk.exe"));
    assert!(!explicit.contains("possible old-service restart"));
}

#[test]
fn only_a_pre_split_extensions_native_airk_blocks_setup() {
    for path in [
        r"C:\Users\fixture\.vscode\extensions\iokaio.airk-1.8.23\native\runtime\airk.exe",
        r"C:\Users\fixture\.vscode-insiders\extensions\IOKAIO.AIRK-1.7.4-win32-x64\native\airk.exe",
        "/home/fixture/.vscode-server/extensions/iokaio.airk-1.8.23/native/runtime/airk",
        "/Users/fixture/.cursor/extensions/iokaio.airk-1.8.20-darwin-arm64/native/runtime/airk",
    ] {
        assert!(
            plan::pre_split_extension_image(std::path::Path::new(path)),
            "{path}"
        );
    }
    for path in [
        r"C:\Users\fixture\AppData\Local\AIRK Service\program\service\airk.exe",
        r"C:\Users\fixture\AppData\Local\AIRK\runtime\runtimes\ab\airk.exe",
        r"C:\Users\fixture\.vscode\extensions\iokaio.airk-1.8.24\native\runtime\airksvc.exe",
        r"C:\Users\fixture\.vscode\extensions\other.airk-1.0.0\airk.exe",
        r"C:\Users\fixture\extensions-old\iokaio.airk-1.8.23\airk.exe",
    ] {
        assert!(
            !plan::pre_split_extension_image(std::path::Path::new(path)),
            "{path}"
        );
    }
}

/// The record step makes the data and cache locations exist (a fresh install,
/// or a reinstall after "delete data", has neither); the index setup review
/// needs the data folder. Repeating it is harmless.
#[test]
fn the_record_step_creates_missing_data_and_cache_locations() -> anyhow::Result<()> {
    let temporary = airk_host::test_support::tempdir()?;
    // Create a fresh native-private fixture parent. Recreated children must
    // inherit this policy, never the host's unrelated temporary-directory ACL.
    let owner = temporary.path().join("owner");
    airk_ipc::endpoint::prepare_root(&owner)?;
    let base = owner.canonicalize()?;
    let text = |path: PathBuf| path.to_str().unwrap().to_owned();
    let locations = airk_core::install_record::Locations {
        program: text(base.join("program")),
        data: text(base.join("data").join("indexes")),
        state: text(base.join("state").join("service")),
        cache: text(base.join("cache").join("service")),
        logs: text(base.join("logs").join("service")),
    };
    super::files::prepare_locations(&locations)?;
    for location in [&locations.data, &locations.cache] {
        assert!(std::path::Path::new(location).is_dir(), "{location}");
    }
    super::files::prepare_locations(&locations)?;
    // An existing cache folder made by something else, with the folder's
    // inherited permissions, is held to the preflight's rule only.
    std::fs::remove_dir(&locations.cache)?;
    std::fs::create_dir(&locations.cache)?;
    super::files::prepare_locations(&locations)?;
    Ok(())
}

#[test]
fn unbound_legacy_inventory_cannot_add_foreign_cleanup_targets() {
    use airk_core::install_record::{InstallRecord, payload_inventory::PayloadInventory};
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/split/i4/i4_records_2.json"
    ))
    .unwrap();
    let record: InstallRecord =
        serde_json::from_str(cases["records"][0]["text"].as_str().unwrap()).unwrap();
    let inventory:PayloadInventory=serde_json::from_value(serde_json::json!({
        "schema":"airk-service-payload/1","version":"1.9.0","channel":"stable","target":"x86_64-pc-windows-msvc",
        "executables":{"airk":record.executables.airk.path,"airkctl":record.executables.airkctl.path},"files":{
            (record.executables.airk.path.clone()):{"sha256":record.executables.airk.sha256,"bytes":record.executables.airk.bytes},
            (record.executables.airkctl.path.clone()):{"sha256":record.executables.airkctl.sha256,"bytes":record.executables.airkctl.bytes},
            "foreign-source.txt":{"sha256":"44".repeat(32),"bytes":123}},"admin_assets":record.admin_assets,"signing":record.signing,
    })).unwrap();
    let selected = plan::cleanup_candidates(
        &inventory,
        &record,
        Sha256Digest::from_bytes([5; 32]),
        false,
    );
    assert_eq!(selected.len(), 2);
    assert_eq!(
        selected[0],
        (
            record.executables.airkctl.path.clone(),
            record.executables.airkctl.sha256,
            Some(record.executables.airkctl.bytes)
        )
    );
    assert_eq!(
        selected[1],
        (
            record.executables.airk.path.clone(),
            record.executables.airk.sha256,
            Some(record.executables.airk.bytes)
        )
    );
    assert!(
        !selected
            .iter()
            .any(|(name, _, _)| name == "foreign-source.txt" || name == "payload-inventory.json")
    );
}

#[test]
fn only_recognizable_unowned_airk_folders_are_set_aside_and_nothing_is_deleted()
-> anyhow::Result<()> {
    let names = |list: &[&str]| list.iter().map(|name| name.to_string()).collect::<Vec<_>>();
    // Real 1.8.202 layouts (data/state/logs) and an AIRK program folder.
    assert!(plan::recognizably_airk(
        "state",
        &names(&["setup", "http-1", "service-1.4.owner.json"]),
        &[]
    ));
    assert!(plan::recognizably_airk(
        "state",
        &names(&["index-catalog-genesis.json"]),
        &[]
    ));
    assert!(plan::recognizably_airk(
        "data",
        &names(&["airk"]),
        &names(&["collections-1.4", "service-data-1.4.owner.json"])
    ));
    assert!(plan::recognizably_airk(
        "logs",
        &names(&["logs-1.4", "logs-1.4.owner.json"]),
        &[]
    ));
    assert!(plan::recognizably_airk(
        "program",
        &names(&["bin", "service", "payload-inventory.json"]),
        &[]
    ));
    // Ordinary user folders, or AIRK-looking names in the wrong role, keep refusing.
    assert!(!plan::recognizably_airk(
        "state",
        &names(&["notes.txt", "setup"]),
        &[]
    ));
    assert!(!plan::recognizably_airk(
        "data",
        &names(&["airk"]),
        &names(&["photos"])
    ));
    assert!(!plan::recognizably_airk(
        "logs",
        &names(&["service-1.4.owner.json"]),
        &[]
    ));
    assert!(!plan::recognizably_airk("cache", &names(&["big.iso"]), &[]));
    assert!(!plan::recognizably_airk(
        "program",
        &names(&["readme.md"]),
        &[]
    ));
    assert!(!plan::recognizably_airk(
        "state",
        &names(&[".owner.json"]),
        &[]
    ));

    let temporary = airk_host::test_support::tempdir()?;
    let logs = temporary.path().join("logs");
    std::fs::create_dir_all(logs.join("logs-1.4"))?;
    std::fs::write(logs.join("logs-1.4.owner.json"), b"{}")?;
    assert!(super::files::recognizably_airk("logs", &logs)?);
    // 2026-11-15T23:58:20Z
    let moved = super::files::set_aside(&logs, 1_794_787_100_000)?;
    assert_eq!(moved.file_name().unwrap(), "logs.previous-20261115-235820");
    assert!(!logs.exists());
    assert!(moved.join("logs-1.4.owner.json").is_file());
    std::fs::create_dir_all(logs.join("logs-1.4"))?;
    let again = super::files::set_aside(&logs, 1_794_787_100_000)?;
    assert_eq!(
        again.file_name().unwrap(),
        "logs.previous-20261115-235820-1"
    );
    Ok(())
}

#[test]
fn rk_launcher_quotes_shell_data_and_keeps_canonical_argv() {
    let target = PathBuf::from(format!("{}/A'B\n$HOME `x`/airk", base()));
    let bytes = super::shortcuts::posix_launcher(&target).unwrap();
    let expected = format!(
        "#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\nexec '{}/A'\\''B\n$HOME `x`/airk' \"$@\"\n",
        base()
    );
    assert_eq!(bytes, expected.as_bytes());
    assert!(super::shortcuts::posix_launcher(std::path::Path::new("relative/airk")).is_err());
    assert!(
        super::shortcuts::posix_launcher(&PathBuf::from(format!("{}/bad\0/airk", base()))).is_err()
    );
}

#[test]
fn rk_receipt_requires_exact_installation_path_target_and_bytes() {
    use super::shortcuts;
    let home = PathBuf::from(base());
    let target = home.join(if cfg!(windows) {
        "program/bin/airk.exe"
    } else {
        "program/bin/airk"
    });
    let expected =
        shortcuts::expected(&home, &target, Incarnation::from_bytes([7; 16]), "rk").unwrap();
    let good = serde_json::to_vec(&expected).unwrap();
    assert!(shortcuts::validate(&good, &expected).is_ok());
    assert_eq!(shortcuts::RECEIPT, "cli-alias-owner.json");
    let original: Value = serde_json::from_slice(&good).unwrap();
    for (key, value) in [
        ("schema", Value::from("airk-airkctl-link/1")),
        ("install_id", Value::from("08".repeat(16))),
        (
            "launcher_path",
            Value::from(format!("{}/.local/bin/other", base())),
        ),
        ("target", Value::from(format!("{}/other/airk", base()))),
        ("launcher_sha256", Value::from("00".repeat(32))),
        ("unexpected", Value::from(true)),
    ] {
        let mut changed = original.clone();
        changed[key] = value;
        assert!(
            shortcuts::validate(&serde_json::to_vec(&changed).unwrap(), &expected).is_err(),
            "{key}"
        );
    }
    assert!(shortcuts::validate(b"{}", &expected).is_err());
}

#[cfg(unix)]
mod rk_filesystem {
    use super::*;
    use airk_process::directory::OpenedDirectory;
    use std::{fs, os::unix::fs::PermissionsExt, path::Path};

    fn executable(path: &Path, bytes: &[u8]) {
        fs::write(path, bytes).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn rk_recovers_receipt_staged_and_published_failures_without_replacing_foreign_files() {
        for fail_at in ["receipt", "staged", "published"] {
            let temporary = airk_host::test_support::tempdir().unwrap();
            let home = temporary.path();
            let program_path = home.join("program");
            fs::create_dir(&program_path).unwrap();
            let program = OpenedDirectory::open(&program_path).unwrap();
            let id = Incarnation::from_bytes([4; 16]);
            let target = program_path.join("airk");
            let stopped =
                super::super::shortcuts::install(&program, home, &target, id, "rk", |stage| {
                    anyhow::ensure!(stage != fail_at, "injected failure");
                    Ok(())
                });
            assert!(stopped.is_err());
            assert!(program_path.join(super::super::shortcuts::RECEIPT).exists());
            super::super::shortcuts::install(&program, home, &target, id, "rk", |_| Ok(()))
                .unwrap();
            assert_eq!(
                fs::read(home.join(".local/bin/rk")).unwrap(),
                super::super::shortcuts::launcher(&target).unwrap()
            );
            super::super::shortcuts::remove(&program, home, &target, id).unwrap();
            assert!(!home.join(".local/bin/rk").exists());
            assert!(!program_path.join(super::super::shortcuts::RECEIPT).exists());
            assert!(home.join(".local/bin").is_dir());
        }
    }

    #[test]
    fn rk_preserves_unowned_identical_launcher_and_staging_collisions() {
        for leaf in [
            "rk".to_owned(),
            format!(
                ".airk-cli-alias-{}-rk.part",
                Incarnation::from_bytes([5; 16])
            ),
        ] {
            let temporary = airk_host::test_support::tempdir().unwrap();
            let home = temporary.path();
            let program_path = home.join("program");
            fs::create_dir(&program_path).unwrap();
            fs::create_dir_all(home.join(".local/bin")).unwrap();
            let target = program_path.join("airk");
            let body = super::super::shortcuts::launcher(&target).unwrap();
            let occupied = home.join(".local/bin").join(&leaf);
            executable(&occupied, &body);
            let program = OpenedDirectory::open(&program_path).unwrap();
            assert!(
                super::super::shortcuts::install(
                    &program,
                    home,
                    &target,
                    Incarnation::from_bytes([5; 16]),
                    "rk",
                    |_| Ok(())
                )
                .is_err()
            );
            assert_eq!(fs::read(occupied).unwrap(), body);
            assert!(!program_path.join(super::super::shortcuts::RECEIPT).exists());
        }
    }

    #[test]
    fn rk_preserves_modified_wrapper_receipt_and_symlink_parent() {
        let temporary = airk_host::test_support::tempdir().unwrap();
        let home = temporary.path();
        let program_path = home.join("program");
        fs::create_dir(&program_path).unwrap();
        let target = program_path.join("airk");
        let id = Incarnation::from_bytes([6; 16]);
        let program = OpenedDirectory::open(&program_path).unwrap();
        super::super::shortcuts::install(&program, home, &target, id, "rk", |_| Ok(())).unwrap();
        let shortcut = home.join(".local/bin/rk");
        executable(&shortcut, b"changed");
        assert!(super::super::shortcuts::remove(&program, home, &target, id).is_err());
        assert_eq!(fs::read(&shortcut).unwrap(), b"changed");
        executable(
            &shortcut,
            &super::super::shortcuts::launcher(&target).unwrap(),
        );
        fs::write(program_path.join(super::super::shortcuts::RECEIPT), b"{}").unwrap();
        assert!(super::super::shortcuts::remove(&program, home, &target, id).is_err());
        assert!(shortcut.exists());
        let other = airk_host::test_support::tempdir().unwrap();
        fs::create_dir(other.path().join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(other.path().join("elsewhere"), other.path().join(".local"))
            .unwrap();
        assert!(
            super::super::shortcuts::install(&program, other.path(), &target, id, "rk", |_| Ok(()))
                .is_err()
        );
        assert!(!other.path().join("elsewhere/bin").exists());
    }

    #[test]
    fn rk_exec_forwards_empty_unicode_arguments_stdin_exit_and_pid() {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let temporary = airk_host::test_support::tempdir().unwrap();
        let home = temporary.path();
        let program_path = home.join("program's space");
        fs::create_dir(&program_path).unwrap();
        let target = program_path.join("airk");
        executable(&target, b"#!/bin/sh\nprintf '%s\\n' \"$$\" \"$0\"\nfor arg do printf '<%s>\\n' \"$arg\"; done\n/bin/cat\nexit 7\n");
        let program = OpenedDirectory::open(&program_path).unwrap();
        super::super::shortcuts::install(
            &program,
            home,
            &target,
            Incarnation::from_bytes([8; 16]),
            "rk",
            |_| Ok(()),
        )
        .unwrap();
        let mut child = Command::new(home.join(".local/bin/rk"))
            .args(["", "two words", "雪", "*;$HOME"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"input body\n")
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert_eq!(result.status.code(), Some(7));
        assert_eq!(
            String::from_utf8(result.stdout).unwrap(),
            format!(
                "{pid}\n{}\n<>\n<two words>\n<雪>\n<*;$HOME>\ninput body\n",
                target.display()
            )
        );
    }
}

#[test]
fn windows_inno_native_shortcut_cleanup_is_independent_of_static_payload_removal() {
    use airk_core::install_record::Installer;
    assert!(!plan::removes_owned_program(
        plan::Host::Windows,
        Installer::Inno
    ));
    assert!(plan::removes_owned_shortcuts(Installer::Inno));
    assert!(plan::removes_owned_shortcuts(Installer::Dmg));
    assert!(plan::removes_owned_shortcuts(Installer::InstallSh));
    assert!(!plan::removes_owned_shortcuts(Installer::Portable));
}

#[cfg(unix)]
#[test]
fn owned_alias_repairs_modified_bytes_but_refuses_changed_stage() {
    use airk_process::directory::OpenedDirectory;
    use std::{fs, os::unix::fs::PermissionsExt};
    let temp = airk_host::test_support::tempdir().unwrap();
    let program_path = temp.path().join("program");
    fs::create_dir(&program_path).unwrap();
    let program = OpenedDirectory::open(&program_path).unwrap();
    let target = program_path.join("airk");
    let id = Incarnation::from_bytes([3; 16]);
    super::shortcuts::install(&program, temp.path(), &target, id, "rk", |_| Ok(())).unwrap();
    let alias = temp.path().join(".local/bin/rk");
    fs::write(&alias, b"modified owned passthrough").unwrap();
    super::shortcuts::install(&program, temp.path(), &target, id, "rk", |_| Ok(())).unwrap();
    assert_eq!(
        fs::read(&alias).unwrap(),
        super::shortcuts::launcher(&target).unwrap()
    );
    fs::write(&alias, b"original destination").unwrap();
    let stage = temp
        .path()
        .join(".local/bin")
        .join(format!(".airk-cli-alias-{id}-rk.part"));
    let result = super::shortcuts::install(&program, temp.path(), &target, id, "rk", |at| {
        if at == "staged" {
            fs::write(&stage, b"changed stage")?;
        }
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&alias).unwrap(), b"original destination");
    assert_eq!(fs::read(&stage).unwrap(), b"changed stage");
    assert_eq!(
        fs::metadata(&alias).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

#[test]
fn pre_split_extension_comm_requires_an_expected_exec_time_name() {
    let unrelated = b"service-daemonx";
    assert_eq!(unrelated.len(), 15);
    assert!(!plan::pre_split_extension_comm(unrelated));
    for expected in ["airk", "airk.exe", "AIRK.EXE"] {
        let bytes = expected.as_bytes();
        assert!(plan::pre_split_extension_comm(
            &bytes[..bytes.len().min(15)]
        ));
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[tokio::test]
#[ignore = "run explicitly against the live desktop with a free install pointer"]
async fn live_linux_setup_plan_observes_desktop_processes() -> anyhow::Result<()> {
    use super::{SetupMode, SetupRequest, files, own_image, run, system_clock};
    use airk_core::install_record::canonical;
    use serde_json::json;

    let pointer = files::pointer_path()?;
    anyhow::ensure!(
        !pointer.try_exists()?,
        "live setup plan requires an unused install pointer"
    );
    let workspace = airk_host::test_support::tempdir()?;
    let root = workspace.path().canonicalize()?;
    let (image, digest) = own_image()?;
    let bytes = image.metadata()?.len();
    let inventory = serde_json::to_vec(&json!({
        "schema": "airk-service-payload/1",
        "version": env!("CARGO_PKG_VERSION"),
        "channel": "stable",
        "target": "x86_64-unknown-linux-gnu",
        "executables": {"airk": "service/airksvc", "airkctl": "bin/airk"},
        "files": {
            "service/airksvc": {"sha256": digest, "bytes": bytes},
            "bin/airk": {"sha256": digest, "bytes": bytes},
        },
        "admin_assets": {"bundle_sha256": digest, "inventory_sha256": digest},
        "signing": {"platform": "linux", "signed": false, "integrity": "record-sha256"},
    }))?;
    let mut op = operation(OperationKind::Install);
    op.created_unix_ms = system_clock();
    op.expires_unix_ms = op.created_unix_ms + 600_000;
    op.locations = locations(root.to_str().expect("UTF-8 fixture path"));
    op.requested_by = "install-sh".into();
    op.options.login_startup = false;
    op.options.start = false;
    op.payload_inventory_sha256 = files::digest_bytes(&inventory);
    files::write_owner_file(&root, "payload-inventory.json", &inventory)?;
    files::write_owner_file(&root, "operation.json", &canonical(&op))?;

    run(SetupRequest {
        operation: root.join("operation.json"),
        mode: SetupMode::Plan,
        wrapper_script: None,
        wrapper_silent: true,
        confirm_settings_reset: false,
        cli_alias: None,
        cli_alias_search_path: None,
        managed_placement: None,
        wait_until: None,
    })
    .await?;
    let plan: Value = serde_json::from_slice(&std::fs::read(root.join("plan.json"))?)?;
    println!("{}", serde_json::to_string(&plan)?);
    assert_eq!(plan["blockers"], json!([]));
    assert_eq!(plan["location_problems"], json!([]));
    assert!(!pointer.try_exists()?);
    Ok(())
}

#[cfg(unix)]
mod unix_reinstall {
    use super::*;
    use crate::setup_role::{Setup, effects::program_files, files, plan::Host, system_clock};
    use airk_process::directory::OpenedDirectory;
    use anyhow::Result;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
        path::Path,
    };

    fn install(root: &Path) -> Result<Setup> {
        let digest = files::digest_bytes(b"old");
        let bytes = serde_json::to_vec(&serde_json::json!({
            "schema":"airk-service-payload/1", "version":env!("CARGO_PKG_VERSION"),
            "channel":"stable", "target":"x86_64-unknown-linux-gnu",
            "executables":{"airk":"service/airksvc","airkctl":"bin/airk"},
            "files":{"service/airksvc":{"sha256":digest,"bytes":3},"bin/airk":{"sha256":digest,"bytes":3}},
            "admin_assets":{"bundle_sha256":digest,"inventory_sha256":digest},
            "signing":{"platform":"linux","signed":false,"integrity":"record-sha256"}
        }))?;
        let mut op = operation(OperationKind::Install);
        op.requested_by = "install-sh".into();
        op.locations = locations(root.to_str().unwrap());
        op.payload_inventory_sha256 = files::digest_bytes(&bytes);
        Ok(Setup {
            inventory: files::PayloadInventory::decode(&bytes, op.payload_inventory_sha256)?,
            operation_path: root.join("operation-request.json"),
            mode: Mode::Prepare,
            operation: op,
            existing: None,
            receipt: receipt(digest, false),
            clock: system_clock,
            host: Host::Linux,
            readiness: None,
            owner: None,
            purge_control: None,
            purged_data_root: None,
            takeover: None,
        })
    }

    #[test]
    fn removal_leaves_directories_for_the_next_installation() -> Result<()> {
        let temp = airk_host::test_support::tempdir()?;
        let mut setup = install(&temp.path().canonicalize()?)?;
        let program = PathBuf::from(&setup.operation.locations.program);
        let old = "notices/earlier/dependency/license";
        fs::create_dir_all(program.join("notices/earlier/dependency"))?;
        fs::create_dir_all(program.join("bin"))?;
        let root = OpenedDirectory::open(&program)?;
        for name in [old, "bin/airk"] {
            fs::write(program.join(name), b"old")?;
            assert_eq!(
                program_files::remove(&root, name, files::digest_bytes(b"old"), Some(3))?,
                program_files::Removal::Removed
            );
        }
        assert!(program.join("bin").is_dir());
        let problems = setup.location_problems()?;
        assert!(problems.is_empty(), "{problems:?}");
        setup.host = Host::Macos;
        setup.operation.requested_by = "dmg".into();
        assert!(setup.location_problems()?.is_empty());
        assert!(program.join("notices/earlier/dependency").is_dir());
        // A previous directory must never receive a candidate file as a child.
        fs::create_dir(program.join("bin/airk"))?;
        assert!(!setup.location_problems()?.is_empty());
        Ok(())
    }

    #[test]
    fn reject_a_file_link_or_writable_folder_in_a_retained_tree() -> Result<()> {
        let temp = airk_host::test_support::tempdir()?;
        let setup = install(&temp.path().canonicalize()?)?;
        let leaf = Path::new(&setup.operation.locations.program).join("notices/old/deep");
        fs::create_dir_all(&leaf)?;
        let entry = leaf.join("entry");
        let refused = || !setup.location_problems().unwrap().is_empty();
        fs::write(&entry, b"other")?;
        assert!(refused());
        assert_eq!(fs::read(&entry)?, b"other");
        fs::remove_file(&entry)?;
        symlink(&leaf, &entry)?;
        assert!(refused());
        assert_eq!(fs::read_link(&entry)?, leaf);
        fs::remove_file(&entry)?;
        fs::set_permissions(&leaf, fs::Permissions::from_mode(0o720))?;
        assert!(refused());
        Ok(())
    }
}

#[test]
fn trim_storage_defaults_and_suffixes_follow_decision_179() {
    let account = PathBuf::from(base());
    let defaults = |host| plan::managed_bases(host, &account, [None, None, None]);
    assert_eq!(
        defaults(plan::Host::Windows),
        [
            account.join("AIRK Service"),
            account.join("AIRK Service"),
            account.join("AIRK Service"),
            account.join("AIRK Service"),
        ]
    );
    assert_eq!(
        defaults(plan::Host::Macos),
        [
            account.join("Library/Application Support/AIRK"),
            account.join("Library/Application Support/AIRK"),
            account.join("Library/Caches/AIRK"),
            account.join("Library/Logs/AIRK"),
        ]
    );
    let custom = account.join("custom data");
    assert_eq!(
        plan::managed_bases(
            plan::Host::Linux,
            &account,
            [
                Some(custom.clone()),
                Some(PathBuf::from("relative")),
                Some(PathBuf::new()),
            ]
        ),
        [
            custom.join("airk"),
            account.join(".local/state/airk"),
            account.join(".cache/airk"),
            account.join(".local/state/airk"),
        ]
    );
    let id = Incarnation::from_bytes([0xab; 16]);
    for (index, expected) in [
        "trim/abababababababababababababababab/state-3/data/indexes",
        "trim/abababababababababababababababab/state-3/state/service",
        "trim/abababababababababababababababab/state-3/cache/service",
        "trim/abababababababababababababababab/state-3/logs/service",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            plan::managed_storage_suffix(id, index),
            PathBuf::from(expected)
        );
    }
}

#[test]
fn trim_replacement_rejects_equal_and_nested_predecessor_storage() -> anyhow::Result<()> {
    let scratch = airk_host::test_support::tempdir()?;
    let path = |name: &str| scratch.path().join(name).to_string_lossy().into_owned();
    let prior = Locations {
        program: path("program"),
        data: path("previous/data/indexes"),
        state: path("previous/state/service"),
        cache: path("previous/cache/service"),
        logs: path("previous/logs/service"),
    };
    let mut selected = Locations {
        program: prior.program.clone(),
        data: path("fresh/data/indexes"),
        state: path("fresh/state/service"),
        cache: path("fresh/cache/service"),
        logs: path("fresh/logs/service"),
    };
    assert!(super::in_place::managed_location_problems(&selected, Some(&prior))?.is_empty());
    for overlap in [
        prior.data.clone(),
        path("previous/data/indexes/nested"),
        path("previous/data"),
    ] {
        selected.data = overlap;
        let problems = super::in_place::managed_location_problems(&selected, Some(&prior))?;
        assert_eq!(problems.len(), 1);
        assert!(problems[0].starts_with("predecessor_location_overlap: data location"));
    }

    // AIRK 1.9.201 kept its folders beside the generation folder, not in it.
    let generation = |parent: &str| Locations {
        program: prior.program.clone(),
        data: path(&format!("{parent}/data/indexes")),
        state: path(&format!("{parent}/state/service")),
        cache: path(&format!("{parent}/cache/service")),
        logs: path(&format!("{parent}/logs/service")),
    };
    let generation_2 = generation("trim/id");
    let generation_3 = generation("trim/id/state-3");
    assert!(
        super::in_place::managed_location_problems(&generation_3, Some(&generation_2))?.is_empty()
    );
    let mut enclosing = generation_2.clone();
    enclosing.data = path("trim/id");
    let problems = super::in_place::managed_location_problems(&generation_3, Some(&enclosing))?;
    for role in ["data", "state", "cache", "logs"] {
        let expected = format!("predecessor_location_overlap: {role} location");
        assert!(
            problems
                .iter()
                .any(|problem| problem.starts_with(&expected)),
            "{role}: {problems:?}"
        );
    }
    Ok(())
}

#[test]
fn fresh_install_id_matches_the_retained_i4_digest_vector() {
    let operation = Incarnation::from_bytes([0x0e; 16]);
    assert_eq!(
        plan::fresh_install_id(operation).to_string(),
        "50f73cff9b207cfe2e80e6c17013d9ad"
    );
}

#[test]
fn sign_in_startup_is_recognized_from_the_admitted_role() {
    for (role, expected) in [
        ("service-login", true),
        ("service-login-current", true),
        ("service-detached", false),
        ("foreground", false),
    ] {
        assert_eq!(
            super::started_by_login(
                ["__airk_role", role]
                    .into_iter()
                    .map(std::ffi::OsString::from)
            ),
            expected
        );
    }
}
