// SPDX-License-Identifier: Apache-2.0
use super::*;

fn roster(context: &Path) -> Roster {
    Roster {
        items: vec![],
        context: context.into(),
    }
}

#[test]
fn predecessor_orphan_os_registrations_are_reported_without_an_install_root_or_name_authority() {
    let directory = airk_host::test_support::tempdir().unwrap();
    let context = directory.path().join("original-receipt");
    let mut report = roster(&context);
    windows_observations(
        &mut report,
        &json!({"tasks":["\\airksvc-11111111111111111111111111111111"],
        "uninstall":["HKCU\\Uninstall\\AIRK-old"],"path":["C:\\AIRK\\standalone\\runtime"],"complete":true}),
    );
    assert_eq!(report.items.len(), 3);
    assert_eq!(
        report
            .items
            .iter()
            .filter(|item| item.restarts_old_service)
            .count(),
        1
    );
    assert!(
        report
            .items
            .iter()
            .all(|item| item.reason.starts_with("unproven_preserved:"))
    );
    assert!(
        report
            .items
            .iter()
            .any(|item| item.item == "\\airksvc-11111111111111111111111111111111")
    );
    assert!(
        !context.exists(),
        "discovery never creates a receipt or install root"
    );
}

#[test]
fn predecessor_orphan_os_custom_executable_locations_are_disclosed_without_executing_them() {
    let mut report = roster(Path::new("receipt"));
    windows_observations(
        &mut report,
        &json!({"tasks":[{"item":"\\airksvc-11111111111111111111111111111111",
        "executables":["C:\\custom\\retired-AIRK\\runtimes\\saved\\airk.exe"]}],"uninstall":[],"path":[],"complete":true}),
    );
    assert_eq!(report.items.len(), 2);
    assert!(report.items.iter().all(|item| item.restarts_old_service));
    assert!(report.items.iter().any(|item| {
        item.item == "C:\\custom\\retired-AIRK\\runtimes\\saved\\airk.exe"
            && item
                .reason
                .contains("original captured runtime/install receipt")
    }));
}

#[test]
fn predecessor_orphan_mac_gui_candidates_preserve_orphans_and_exclude_only_verified_current_labels()
{
    let current = BTreeSet::from(["io.iokaio.airk.service.stable".to_owned()]);
    let agents = Path::new("/Users/fiction/Library/LaunchAgents");
    let mut report = roster(Path::new("receipt"));
    report.add(
        agents
            .join("airk-11111111111111111111111111111111.plist")
            .display()
            .to_string(),
        "unproven_preserved",
        "old LaunchAgent definition",
        true,
    );
    let labels = mac_candidate_labels(&report.items);
    assert_eq!(
        labels.iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "airk-11111111111111111111111111111111",
            "io.iokaio.airk.service.preview",
            "io.iokaio.airk.service.stable",
        ]
    );
    let asked = std::cell::RefCell::new(Vec::new());
    mac_label_observations(&mut report, "gui/501", &labels, &current, |target| {
        asked.borrow_mut().push(target.to_owned());
        // A whole-domain listing is larger than the 64 KiB command bound on an
        // ordinary Mac. Only a label query receives a reply here.
        assert_ne!(target, "gui/501", "the whole GUI domain was requested");
        Some(if target.ends_with("io.iokaio.airk.service.preview") {
            (
                false,
                "Bad request.\nCould not find service \"io.iokaio.airk.service.preview\" in domain for user gui: 501\n".into(),
            )
        } else {
            (true, format!("{target} = {{\n}}\n"))
        })
    });
    assert_eq!(
        *asked.borrow(),
        [
            "gui/501/airk-11111111111111111111111111111111",
            "gui/501/io.iokaio.airk.service.preview",
        ],
        "one query per candidate label, and none for the verified current label"
    );
    assert_eq!(report.items.len(), 2);
    assert!(report.items.iter().all(|item| item.restarts_old_service));
    assert!(
        report
            .items
            .iter()
            .any(|item| item.item == "airk-11111111111111111111111111111111")
    );
    assert!(
        !report
            .items
            .iter()
            .any(|item| item.item.starts_with("io.iokaio.airk.service."))
    );

    // A missing domain, an oversized reply or any other failure stays unknown.
    let mut unknown = roster(Path::new("receipt"));
    mac_label_observations(&mut unknown, "gui/99999", &labels, &current, |_| {
        Some((
            false,
            "Bad request.\nCould not find domain for user gui: 99999\n".into(),
        ))
    });
    assert_eq!(unknown.items.len(), 1);
    assert!(unknown.items[0].reason.starts_with("discovery_unknown:"));
    let mut refused = roster(Path::new("receipt"));
    mac_label_observations(&mut refused, "gui/501", &labels, &current, |_| None);
    assert!(refused.items[0].reason.starts_with("discovery_unknown:"));
}

#[test]
fn predecessor_orphan_mac_loaded_label_without_a_definition_is_discovered() {
    // The old identifier is known only from a retained receipt. No LaunchAgent
    // definition exists for it, and launchd still has the job loaded.
    let mut report = roster(Path::new("receipt"));
    report.add(
        "/Users/fiction/Library/Application Support/AIRK/launcher/airksvc-22222222222222222222222222222222.json",
        "unproven_preserved",
        "saved service definition",
        true,
    );
    let labels = mac_candidate_labels(&report.items);
    assert!(labels.contains("airksvc-22222222222222222222222222222222"));
    mac_label_observations(
        &mut report,
        "gui/501",
        &labels,
        &BTreeSet::new(),
        |target| {
            Some(
                if target == "gui/501/airksvc-22222222222222222222222222222222" {
                    (true, format!("{target} = {{\n}}\n"))
                } else {
                    let label = target.rsplit('/').next().unwrap();
                    (
                        false,
                        format!(
                            "Bad request.\nCould not find service \"{label}\" in domain for user gui: 501\n"
                        ),
                    )
                },
            )
        },
    );
    assert!(report.items.iter().any(|item| {
        item.item == "airksvc-22222222222222222222222222222222"
            && item.restarts_old_service
            && item.reason.contains("GUI-domain launchd candidate")
    }));
}

#[test]
fn predecessor_orphan_mac_listing_that_fits_adds_a_label_nothing_else_names() {
    let mut report = roster(Path::new("receipt"));
    let mut labels = mac_candidate_labels(&report.items);
    assert!(!labels.contains("airk-33333333333333333333333333333333"));
    mac_listed_labels(
        &mut labels,
        Some(
            "services = {\n com.example.other = {\n }\n airk-33333333333333333333333333333333 = {\n }\n}",
        ),
    );
    assert_eq!(labels.len(), 3, "only AIRK labels join the channel labels");
    mac_label_observations(
        &mut report,
        "gui/501",
        &labels,
        &BTreeSet::new(),
        |target| {
            Some(
                if target.ends_with("airk-33333333333333333333333333333333") {
                    (true, format!("{target} = {{\n}}\n"))
                } else {
                    let label = target.rsplit('/').next().unwrap();
                    (
                        false,
                        format!("Could not find service \"{label}\" in domain for user gui: 501\n"),
                    )
                },
            )
        },
    );
    assert_eq!(report.items.len(), 1);
    assert_eq!(
        report.items[0].item,
        "airk-33333333333333333333333333333333"
    );
}

#[test]
fn predecessor_orphan_mac_oversized_listing_falls_back_to_label_queries_without_an_unknown() {
    let mut report = roster(Path::new("receipt"));
    let mut labels = mac_candidate_labels(&report.items);
    let named = labels.clone();
    // The bounded command refused the oversized listing, so there is no text.
    mac_listed_labels(&mut labels, None);
    assert_eq!(labels, named);
    mac_label_observations(
        &mut report,
        "gui/501",
        &labels,
        &BTreeSet::new(),
        |target| {
            let label = target.rsplit('/').next().unwrap();
            Some((
                false,
                format!("Could not find service \"{label}\" in domain for user gui: 501\n"),
            ))
        },
    );
    assert!(
        report.items.is_empty(),
        "an unavailable listing alone is not an unknown discovery"
    );
}

#[test]
fn predecessor_orphan_unknown_native_observations_never_become_absence() {
    let mut report = roster(Path::new("receipt"));
    windows_observations(&mut report, &json!({"tasks":[],"complete":false}));
    assert!(
        report
            .items
            .iter()
            .any(|item| item.item == "uninstall registration"
                && item.reason.starts_with("discovery_unknown:"))
    );
    assert!(
        report
            .items
            .iter()
            .any(|item| item.restarts_old_service && item.reason.starts_with("discovery_unknown:"))
    );
    assert!(
        report
            .items
            .iter()
            .all(|item| !item.reason.contains("removed"))
    );
}

#[test]
fn predecessor_orphan_bounded_disclosure_preserves_restart_risks_and_explicit_omissions() {
    let context = Path::new("original/setup-receipt.json");
    let mut items = Vec::new();
    for n in 0..airk_core::install_record::MAX_SETUP_LEFTOVERS {
        retain_bounded(
            &mut items,
            Leftover {
                item: format!("cache-{n:04}"),
                reason: "unproven_preserved: cache".into(),
                restarts_old_service: false,
            },
            context,
        );
    }
    retain_bounded(
        &mut items,
        Leftover {
            item: "orphan login task".into(),
            reason: "unproven_preserved: may restart old image".into(),
            restarts_old_service: true,
        },
        context,
    );
    assert_eq!(items.len(), airk_core::install_record::MAX_SETUP_LEFTOVERS);
    assert_eq!(items[0].item, "orphan login task");
    let marker = items.iter().find(|item| item.reason == OMITTED).unwrap();
    assert_eq!(marker.item, context.display().to_string());
    assert!(marker.restarts_old_service);
    assert!(marker.reason.contains("at least one"));
    assert!(marker.reason.contains("incomplete"));
    for n in 0..20 {
        retain_bounded(
            &mut items,
            Leftover {
                item: format!("more-{n}"),
                reason: "unproven_preserved".into(),
                restarts_old_service: false,
            },
            context,
        );
    }
    assert_eq!(items.len(), airk_core::install_record::MAX_SETUP_LEFTOVERS);
    assert_eq!(
        items.iter().filter(|item| item.reason == OMITTED).count(),
        1
    );
    assert!(items.iter().any(|item| item.item == "orphan login task"));
}

#[test]
fn predecessor_orphan_receipts_and_caches_are_preserved_and_enumeration_is_bounded() {
    let directory = airk_host::test_support::tempdir().unwrap();
    let anchor = directory.path().join("private");
    airk_ipc::endpoint::prepare_root(&anchor).unwrap();
    #[cfg(windows)]
    {
        // Record the inherited-parent observation separately. TempDir ACLs
        // depend on the host and cannot qualify the bounded-enumeration fixture.
        let mut refused = roster(&anchor.join("refused-context.json"));
        refused.directory(&anchor, "unprotected parent probe", false, |_| true);
        eprintln!(
            "actual inherited-parent directory observation: {:?}",
            refused.items
        );
    }
    // Both the receipt's parent and the directory observation's parent need
    // native protection. A private leaf alone does not qualify its parent.
    let root = anchor.join("receipts");
    airk_ipc::endpoint::prepare_root(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let receipt = root.join("shell-original.json");
    let bytes = b"original opaque ownership receipt\n";
    std::fs::write(&receipt, bytes).unwrap();
    let mut report = roster(&root.join("original-setup.json"));
    report.candidate(&receipt, "original shell receipt", false);
    assert_eq!(std::fs::read(&receipt).unwrap(), bytes);
    assert_eq!(report.items.len(), 1);
    assert!(report.items[0].reason.starts_with("unproven_preserved:"));
    for n in 0..=MAX_ENTRIES {
        std::fs::write(root.join(format!("airk-{n:032x}.json")), b"fixture").unwrap();
    }
    report.directory(&root, "legacy receipt directory", true, |name| {
        name.starts_with("airk-")
    });
    assert!(
        report
            .items
            .iter()
            .any(|item| item.reason.contains("additional candidates are unknown")),
        "actual bounded directory observations: {:?}",
        report.items
    );
    assert_eq!(std::fs::read(receipt).unwrap(), bytes);
}

#[cfg(unix)]
#[test]
fn predecessor_orphan_links_are_refused_without_reading_or_modifying_targets() {
    let directory = airk_host::test_support::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let target = root.join("source");
    std::fs::write(&target, b"source bytes").unwrap();
    let link = root.join("receipt.json");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let mut report = roster(&root.join("original-setup.json"));
    report.candidate(&link, "receipt", true);
    assert_eq!(report.items.len(), 1);
    assert!(report.items[0].reason.starts_with("inspection_refused:"));
    assert_eq!(std::fs::read(target).unwrap(), b"source bytes");
    assert!(
        std::fs::symlink_metadata(link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn predecessor_orphan_native_name_selection_excludes_current_split_tasks() {
    for name in [
        "airk-11111111111111111111111111111111",
        "airksvc-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.service",
        "airk-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA.plist",
    ] {
        assert!(old_id(name), "{name}");
    }
    for name in [
        "airk-service-11111111111111111111111111111111",
        "airkctl",
        "airk-unrelated",
        "someone-else.service",
    ] {
        assert!(!old_id(name), "{name}");
    }
}
