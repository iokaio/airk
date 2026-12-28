// SPDX-License-Identifier: Apache-2.0
#[cfg(windows)]
use super::*;

/// Stopped Mac setups keep their stages in the program folder. These cases use
/// real owner, history and receipt records. Only the signature check is the
/// existing adapter of the private Mac fixture.
#[cfg(target_os = "macos")]
mod settled_stages {
    use super::super::*;
    use airk_core::install_record::{
        IndexDeletion, OperationKind, setup_recovery::InstallationImage,
    };
    use std::{
        collections::BTreeMap,
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };
    use transaction::tests::{Fixture, fixture, write};

    const SERVICE: &str = "AIRK.app/Contents/MacOS/airksvc";
    const CLIENT: &str = "AIRK.app/Contents/MacOS/airk";
    const NOTICE: &str = "notices/about.txt";
    const EARLIER: &str = "1.10.3";
    const STOP_RESULT: &[u8] = b"AIRK Service stays stopped, as you chose.";
    /// How a setup left the service, as its receipt records it.
    type Service = (SetupPhase, &'static str);
    const STOPPED: Service = (SetupPhase::Started, "stays_stopped");
    const HEALTHY: Service = (SetupPhase::Healthy, "healthy");

    struct Installation {
        fixture: Fixture,
        installed: InstallationImage,
        program: PathBuf,
    }

    fn package(version: &str) -> [(&'static str, Vec<u8>); 3] {
        [
            (SERVICE, format!("service {version}").into_bytes()),
            (CLIENT, format!("client {version}").into_bytes()),
            (NOTICE, format!("notice {version}").into_bytes()),
        ]
    }

    fn inventory(record: &InstallRecord, version: &str) -> Result<Vec<u8>> {
        let files: serde_json::Map<_, _> = package(version)
            .into_iter()
            .map(|(name, bytes)| {
                let entry = json!({"sha256": files::digest_bytes(&bytes), "bytes": bytes.len()});
                (name.to_owned(), entry)
            })
            .collect();
        Ok(serde_json::to_vec(&json!({
            "schema": "airk-service-payload/1",
            "version": version,
            "channel": record.channel,
            "target": record.target,
            "executables": {"airk": SERVICE, "airkctl": CLIENT},
            "admin_assets": record.admin_assets,
            "signing": record.signing,
            "files": files,
        }))?)
    }

    fn put(path: &Path, bytes: &[u8]) -> Result<()> {
        airk_ipc::endpoint::prepare_root(path.parent().context("fixture parent missing")?)?;
        write(path, bytes)
    }

    fn flip(path: &Path) -> Result<()> {
        let mut bytes = fs::read(path)?;
        bytes[0] ^= 1;
        write(path, &bytes)
    }

    /// Every entry below `folder`, without following a link.
    fn tree(folder: &Path) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
        let mut found = BTreeMap::new();
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            let kind = path.symlink_metadata()?.file_type();
            if kind.is_dir() {
                found.extend(tree(&path)?);
                found.insert(path, b"folder".to_vec());
            } else if kind.is_symlink() {
                found.insert(path, b"link".to_vec());
            } else {
                let bytes = fs::read(&path)?;
                found.insert(path, bytes);
            }
        }
        Ok(found)
    }

    impl Installation {
        fn new() -> Result<Self> {
            let fixture = fixture(false)?;
            let mut installed = fixture.original.clone();
            let record = &mut installed.record;
            record.installed_by.installer = Installer::Dmg;
            record.install_id = plan::fresh_install_id(Incarnation::from_bytes([0x41; 16]));
            record.contracts.state = STATE_CONTRACT.into();
            record.signing = Signing::Macos {
                team_id: "ABCDE12345".into(),
            };
            record.executables.airk.path = SERVICE.into();
            record.executables.airkctl.path = CLIENT.into();
            installed.pointer.install_id = record.install_id;
            let program = PathBuf::from(&record.locations.program);
            let mut installation = Self {
                fixture,
                installed,
                program,
            };
            installation.settle(OperationKind::Install, 0x41, EARLIER, HEALTHY)?;
            Ok(installation)
        }

        fn current(&self) -> Installed {
            Installed {
                pointer: self.installed.pointer.clone(),
                record: self.installed.record.clone(),
            }
        }

        fn state(&self) -> &Path {
            Path::new(&self.installed.record.locations.state)
        }

        fn history(&self, operation: Incarnation) -> PathBuf {
            self.fixture
                .pointer
                .with_file_name("setup-history")
                .join(format!("{operation}.json"))
        }

        fn prior_inventory(&self, operation: Incarnation) -> PathBuf {
            self.state()
                .join("setup/prior-inventories")
                .join(format!("{operation}.json"))
        }

        fn receipt(&self, operation: Incarnation) -> PathBuf {
            self.state().join("setup").join(format!("{operation}.json"))
        }

        /// Settle one setup and archive its owner.
        fn settle(
            &mut self,
            kind: OperationKind,
            id: u8,
            version: &str,
            service: Service,
        ) -> Result<SetupOperation> {
            let mut operation = self.fixture.operation.clone();
            operation.kind = kind;
            operation.requested_by = "dmg".into();
            operation.operation_id = Incarnation::from_bytes([id; 16]);
            operation.payload_inventory_sha256 =
                files::digest_bytes(&inventory(&self.installed.record, version)?);
            operation.options.start = false;
            operation.options.login_startup = false;
            operation.options.trust = None;
            operation.options.delete_indexes = IndexDeletion::Keep;
            let prior = (kind != OperationKind::Install).then(|| self.current());
            let mut next = self.installed.clone();
            next.record.version = version.into();
            next.record.installed_by.operation_id = operation.operation_id;
            next.pointer.version = version.into();
            next.pointer.record_sha256 = files::digest_bytes(&canonical(&next.record));
            let owner = transaction::Owner::admit(
                &self.fixture.pointer,
                &operation,
                operation.created_unix_ms,
                prior.as_ref(),
                Some(next.clone()),
                None,
                None,
            )?;
            files::write_receipt(
                &owner.pinned_root("state")?.context("fixture state root")?,
                &SetupReceipt {
                    schema: SETUP_RECEIPT_SCHEMA.into(),
                    operation_id: operation.operation_id,
                    operation_sha256: owner.active.operation_sha256,
                    kind,
                    expires_unix_ms: operation.expires_unix_ms,
                    retired: Vec::new(),
                    leftovers: vec![Leftover {
                        item: self
                            .program
                            .join(stage_name(&operation))
                            .join("placement/AIRK.app")
                            .display()
                            .to_string(),
                        reason: "AIRK kept the previous app because the replacement service was not started.".into(),
                        restarts_old_service: false,
                    }],
                    closed: true,
                    failure: None,
                    steps: [
                        (SetupPhase::RecordWritten, "written"),
                        (SetupPhase::PointerWritten, "written"),
                        service,
                        (SetupPhase::Complete, "closed"),
                    ]
                    .map(|(phase, outcome)| SetupStep {
                        phase,
                        outcome: outcome.into(),
                        at_unix_ms: operation.created_unix_ms,
                        detail: String::new(),
                    })
                    .into(),
                },
            )?;
            if let Some(prior) = prior {
                put(
                    &self.prior_inventory(operation.operation_id),
                    &inventory(&prior.record, &prior.record.version)?,
                )?;
            }
            let mut active = owner.active.clone();
            let authority = owner.authority().clone();
            drop(owner);
            active.stage = Stage::Settled;
            active.sequence = 4;
            let bytes = canonical(&active);
            write(
                &self
                    .fixture
                    .pointer
                    .with_file_name(transaction::ACTIVE_FILE),
                &bytes,
            )?;
            transaction::archive_settled(&authority, &active, &bytes)?;
            self.installed = next;
            Ok(operation)
        }

        /// The stage that a stopped setup leaves, with the app that it put in
        /// the placement folder. A direct recovery writes its reports there.
        fn stage(
            &self,
            operation: &SetupOperation,
            placed: Option<&str>,
            direct: bool,
        ) -> Result<PathBuf> {
            let stage = self.program.join(stage_name(operation));
            for (name, bytes) in package(VERSION) {
                put(&stage.join(PAYLOAD).join(name), &bytes)?;
            }
            airk_ipc::endpoint::prepare_root(&stage.join(PLACEMENT))?;
            if let Some(version) = placed {
                for (name, bytes) in package(version) {
                    if inside_app(name) {
                        put(&stage.join(PLACEMENT).join(name), &bytes)?;
                    }
                }
            }
            put(&stage.join(REQUEST), &canonical(operation))?;
            put(
                &stage.join(INVENTORY_FILE),
                &inventory(&self.installed.record, VERSION)?,
            )?;
            if direct {
                let receipt = files::read_receipt(self.state(), &operation.operation_id)?
                    .context("fixture receipt")?;
                let path = self.receipt(operation.operation_id);
                leftovers::publish(&stage, &receipt.leftovers, &path)?;
                if receipt.stays_stopped() {
                    put(&stage.join("stays-stopped.txt"), STOP_RESULT)?;
                }
            }
            Ok(stage)
        }

        /// A stopped upgrade whose placement folder holds the earlier app.
        fn upgraded() -> Result<(Self, SetupOperation, PathBuf)> {
            let mut installation = Self::new()?;
            let operation = installation.settle(OperationKind::Upgrade, 0x42, VERSION, STOPPED)?;
            let stage = installation.stage(&operation, Some(EARLIER), true)?;
            Ok((installation, operation, stage))
        }

        /// The same stage just after a removal renamed it.
        fn renamed() -> Result<(Self, PathBuf)> {
            let (installation, _, stage) = Self::upgraded()?;
            let partial = stage.with_extension(PARTIAL);
            fs::rename(&stage, &partial)?;
            Ok((installation, partial))
        }

        fn removal(&self, installed: &Installed) -> Result<transaction::Owner> {
            let mut operation = self.fixture.operation.clone();
            operation.kind = OperationKind::Uninstall;
            operation.requested_by = "airkctl".into();
            operation.operation_id = Incarnation::from_bytes([0x51; 16]);
            operation.options.start = false;
            operation.options.login_startup = false;
            operation.options.trust = None;
            operation.options.delete_indexes = IndexDeletion::Keep;
            let mut owner = transaction::Owner::admit(
                &self.fixture.pointer,
                &operation,
                operation.created_unix_ms,
                Some(installed),
                None,
                None,
                None,
            )?;
            owner.advance(Stage::Prepared)?;
            owner.advance(Stage::RemovalApplied)?;
            Ok(owner)
        }

        fn retire(&self, owner: &transaction::Owner, host: Host) -> Result<Vec<(PathBuf, String)>> {
            let program = owner.pinned_root("program")?.context("fixture program")?;
            Ok(unix_removal_journey::with_pointer(
                &self.fixture.pointer,
                || retire_settled_stages(owner, &program, host),
            ))
        }

        /// The removal of `installed` keeps `entry` and reports it once.
        fn require_kept(&self, installed: &Installed, entry: &Path, case: &str) -> Result<()> {
            let before = tree(&self.program)?;
            let kept = self.retire(&self.removal(installed)?, Host::Macos)?;
            assert_eq!(kept.len(), 1, "{case}: {kept:?}");
            assert_eq!(kept[0].0, entry, "{case}");
            assert!(
                kept[0].1.starts_with(
                    "AIRK kept this staging entry because it could not verify ownership."
                ),
                "{case}: {}",
                kept[0].1
            );
            assert_eq!(tree(&self.program)?, before, "{case}");
            Ok(())
        }
    }

    #[test]
    fn a_removal_retires_every_finished_stage_and_leaves_a_reusable_folder() -> Result<()> {
        let (mut installation, upgrade, older) = Installation::upgraded()?;
        let report = fs::read_to_string(older.join("leftovers.txt"))?;
        assert_eq!(
            report,
            format!(
                "{}: AIRK kept the previous app because the replacement service was not started.\n  restarts_old_service: false\n",
                older.join("placement/AIRK.app").display()
            )
        );
        // The installed app already matched, so its new copy stayed. The setup
        // ran from the installer's own folder, so the stage has no reports.
        let repair = installation.settle(OperationKind::Repair, 0x43, VERSION, STOPPED)?;
        let copied = installation.stage(&repair, Some(VERSION), false)?;
        // Somebody moved the displaced app away.
        let moved = installation.settle(OperationKind::Repair, 0x44, VERSION, STOPPED)?;
        let moved = installation.stage(&moved, None, false)?;
        // A healthy direct recovery kept only its request and reports.
        let reported = installation.settle(OperationKind::Repair, 0x45, VERSION, HEALTHY)?;
        let reported = installation.stage(&reported, None, true)?;
        fs::remove_dir_all(reported.join(PAYLOAD))?;
        fs::remove_dir(reported.join(PLACEMENT))?;
        let unrelated = installation.history(Incarnation::from_bytes([0x46; 16]));
        write(&unrelated, b"damaged")?;
        let stages = [older, copied, moved, reported];

        let owner = installation.removal(&installation.current())?;
        assert!(installation.retire(&owner, Host::Linux)?.is_empty());
        assert!(stages.iter().all(|stage| stage.is_dir()));
        let kept = installation.retire(&owner, Host::Macos)?;
        assert!(kept.is_empty(), "{kept:?}");
        let record = installation.program.join(RECORD_FILE);
        assert_eq!(
            tree(&installation.program)?.into_keys().collect::<Vec<_>>(),
            std::slice::from_ref(&record)
        );
        fs::remove_file(record)?;
        let raw = inventory(&installation.installed.record, VERSION)?;
        let package = PayloadInventory::decode(&raw, files::digest_bytes(&raw))?;
        assert!(files::reusable_unix_program(
            &installation.program,
            &package
        ));
        assert!(installation.history(upgrade.operation_id).is_file());
        assert!(files::read_receipt(installation.state(), &upgrade.operation_id)?.is_some());
        assert_eq!(fs::read(unrelated)?, b"damaged");
        Ok(())
    }

    #[test]
    fn a_removal_keeps_a_stage_that_it_cannot_prove() -> Result<()> {
        type Change = fn(&Installation, &SetupOperation, &Path) -> Result<()>;
        let cases: [(&str, Change); 21] = [
            ("changed package file", |_, _, stage| {
                flip(&stage.join(PAYLOAD).join(NOTICE))
            }),
            ("missing package file", |_, _, stage| {
                Ok(fs::remove_file(stage.join(PAYLOAD).join(NOTICE))?)
            }),
            ("missing package beside the earlier app", |_, _, stage| {
                Ok(fs::remove_dir_all(stage.join(PAYLOAD))?)
            }),
            ("missing package of a stopped setup", |_, _, stage| {
                fs::remove_dir_all(stage.join(PAYLOAD))?;
                Ok(fs::remove_dir_all(stage.join(PLACEMENT))?)
            }),
            ("unknown file", |_, _, stage| {
                write(&stage.join("note.txt"), b"mine")
            }),
            ("unknown folder", |_, _, stage| {
                airk_ipc::endpoint::prepare_root(&stage.join(PAYLOAD).join("mine"))
            }),
            ("changed earlier app", |_, _, stage| {
                flip(&stage.join(PLACEMENT).join(SERVICE))
            }),
            ("unknown file in the earlier app", |_, _, stage| {
                write(&stage.join(PLACEMENT).join(APP).join("note.txt"), b"mine")
            }),
            ("second name", |installation, _, stage| {
                Ok(fs::hard_link(
                    stage.join(PAYLOAD).join(NOTICE),
                    installation.fixture.pointer.with_file_name("second-name"),
                )?)
            }),
            ("link", |installation, _, stage| {
                Ok(symlink(
                    installation.state(),
                    stage.join(PLACEMENT).join("link"),
                )?)
            }),
            ("folder that others can change", |_, _, stage| {
                Ok(fs::set_permissions(
                    stage.join(PAYLOAD).join("notices"),
                    fs::Permissions::from_mode(0o777),
                )?)
            }),
            ("another request", |_, operation, stage| {
                let mut other = operation.clone();
                other.expires_unix_ms -= 1;
                write(&stage.join(REQUEST), &canonical(&other))
            }),
            ("no setup history", |installation, operation, _| {
                Ok(fs::remove_file(
                    installation.history(operation.operation_id),
                )?)
            }),
            ("unfinished setup", |installation, operation, _| {
                let history = installation.history(operation.operation_id);
                let mut active: ActiveSetup = serde_json::from_slice(&fs::read(&history)?)?;
                active.stage = Stage::PairPublished;
                write(&history, &canonical(&active))
            }),
            (
                "earlier app without its package",
                |installation, operation, _| {
                    Ok(fs::remove_file(
                        installation.prior_inventory(operation.operation_id),
                    )?)
                },
            ),
            ("changed report", |_, _, stage| {
                flip(&stage.join("leftovers.txt"))
            }),
            ("changed summary", |_, _, stage| {
                write(&stage.join("leftovers-summary.txt"), b"my notes")
            }),
            ("changed stop result", |_, _, stage| {
                write(&stage.join("stays-stopped.txt"), b"my notes")
            }),
            ("error file", |_, _, stage| {
                write(&stage.join("error.txt"), b"setup failed")
            }),
            ("reports without a receipt", |installation, operation, _| {
                Ok(fs::remove_file(
                    installation.receipt(operation.operation_id),
                )?)
            }),
            ("damaged receipt", |installation, operation, _| {
                write(&installation.receipt(operation.operation_id), b"damaged")
            }),
        ];
        for (case, change) in cases {
            let (installation, operation, stage) = Installation::upgraded()?;
            change(&installation, &operation, &stage)?;
            installation.require_kept(&installation.current(), &stage, case)?;
        }

        // The stop result belongs only to a setup that kept the service stopped.
        let mut installation = Installation::new()?;
        let healthy = installation.settle(OperationKind::Repair, 0x42, VERSION, HEALTHY)?;
        let stage = installation.stage(&healthy, None, true)?;
        write(&stage.join("stays-stopped.txt"), STOP_RESULT)?;
        installation.require_kept(&installation.current(), &stage, "unexpected stop result")?;

        let (installation, _, stage) = Installation::upgraded()?;
        let mut other = installation.current();
        other.record.install_id = Incarnation::from_bytes([0x61; 16]);
        other.pointer.install_id = other.record.install_id;
        other.pointer.record_sha256 = files::digest_bytes(&canonical(&other.record));
        installation.require_kept(&other, &stage, "another installation")?;

        let installation = Installation::new()?;
        let folder = installation.program.join(format!("{STAGE_PREFIX}mine"));
        put(&folder.join("note.txt"), b"mine")?;
        installation.require_kept(&installation.current(), &folder, "unrelated folder")
    }

    /// A settings reset can move the receipt away. Without reports, the settled
    /// history record is enough. A receipt that cannot be read is not absent.
    #[test]
    fn a_removal_tells_an_absent_receipt_from_an_unreadable_one() -> Result<()> {
        for absent in [true, false] {
            let mut installation = Installation::new()?;
            let repair = installation.settle(OperationKind::Repair, 0x42, VERSION, STOPPED)?;
            let stage = installation.stage(&repair, None, false)?;
            let owner = installation.removal(&installation.current())?;
            let before = tree(&installation.program)?;
            let kept = if absent {
                fs::remove_file(installation.receipt(repair.operation_id))?;
                installation.retire(&owner, Host::Macos)?
            } else {
                fs::set_permissions(installation.state(), fs::Permissions::from_mode(0o000))?;
                let kept = installation.retire(&owner, Host::Macos);
                fs::set_permissions(installation.state(), fs::Permissions::from_mode(0o700))?;
                kept?
            };
            if absent {
                assert!(kept.is_empty(), "{kept:?}");
                assert!(!stage.exists());
            } else {
                assert_eq!(kept.len(), 1, "{kept:?}");
                assert_eq!(kept[0].0, stage);
                assert_eq!(tree(&installation.program)?, before);
            }
        }
        Ok(())
    }

    /// The deletion removes these in this order, then the folders, the
    /// inventory and the request.
    const DELETED: [&str; 8] = [
        "leftovers-summary.txt",
        "leftovers.txt",
        "payload/AIRK.app/Contents/MacOS/airk",
        "payload/AIRK.app/Contents/MacOS/airksvc",
        "payload/notices/about.txt",
        "placement/AIRK.app/Contents/MacOS/airk",
        "placement/AIRK.app/Contents/MacOS/airksvc",
        "stays-stopped.txt",
    ];

    #[test]
    fn a_removal_resumes_an_interrupted_stage_deletion() -> Result<()> {
        for removed in 0..=DELETED.len() + 3 {
            let (installation, partial) = Installation::renamed()?;
            for name in DELETED.iter().take(removed) {
                fs::remove_file(partial.join(name))?;
            }
            if removed > DELETED.len() {
                fs::remove_dir_all(partial.join(PAYLOAD))?;
                fs::remove_dir_all(partial.join(PLACEMENT))?;
            }
            if removed > DELETED.len() + 1 {
                fs::remove_file(partial.join(INVENTORY_FILE))?;
            }
            if removed > DELETED.len() + 2 {
                fs::remove_file(partial.join(REQUEST))?;
            }
            let owner = installation.removal(&installation.current())?;
            let kept = installation.retire(&owner, Host::Macos)?;
            assert!(kept.is_empty(), "{removed}: {kept:?}");
            assert!(!partial.exists(), "{removed}");
        }
        Ok(())
    }

    #[test]
    fn a_removal_keeps_a_partial_stage_that_its_deletion_did_not_leave() -> Result<()> {
        type Change = fn(&Installation, &Path) -> Result<()>;
        let cases: [(&str, Change); 9] = [
            ("changed package file", |_, partial| {
                flip(&partial.join(PAYLOAD).join(NOTICE))
            }),
            ("changed earlier app", |_, partial| {
                flip(&partial.join(PLACEMENT).join(SERVICE))
            }),
            ("changed report", |_, partial| {
                flip(&partial.join("leftovers.txt"))
            }),
            ("changed summary", |_, partial| {
                flip(&partial.join("leftovers-summary.txt"))
            }),
            ("changed stop result", |_, partial| {
                flip(&partial.join("stays-stopped.txt"))
            }),
            ("error file", |_, partial| {
                write(&partial.join("error.txt"), b"setup failed")
            }),
            ("reports without a receipt", |installation, _| {
                let id = Incarnation::from_bytes([0x42; 16]);
                Ok(fs::remove_file(installation.receipt(id))?)
            }),
            ("file missing out of order", |_, partial| {
                Ok(fs::remove_file(partial.join(PAYLOAD).join(NOTICE))?)
            }),
            // Staging copies the app first and uses the same name.
            ("interrupted staging", |_, partial| {
                for name in [DELETED[0], DELETED[1], DELETED[4], DELETED[7]] {
                    fs::remove_file(partial.join(name))?;
                }
                fs::remove_dir(partial.join("payload/notices"))?;
                Ok(fs::remove_dir_all(partial.join(PLACEMENT))?)
            }),
        ];
        for (case, change) in cases {
            let (installation, partial) = Installation::renamed()?;
            change(&installation, &partial)?;
            installation.require_kept(&installation.current(), &partial, case)?;
        }
        Ok(())
    }
}

#[cfg(windows)]
#[test]
fn unix_stage_proof_keeps_the_complete_candidate_separate_from_the_swap() -> Result<()> {
    use transaction::tests::{fixture, write};
    let mut fixture = fixture(false)?;
    let signing = Signing::Macos {
        team_id: "ABCDE12345".into(),
    };
    fixture.original.record.signing = signing.clone();
    let stage = fixture.pointer.with_file_name("private-stage");
    let payload = stage.join(PAYLOAD);
    let placement = stage.join(PLACEMENT);
    let service = "AIRK.app/Contents/MacOS/airksvc";
    let client = "AIRK.app/Contents/MacOS/airk";
    let notice = "notices/about.txt";
    let current_service = payload.join(service);
    let _scope = in_place_journey::scoped_platform(&fixture, current_service.clone());

    for (path, bytes) in [
        (current_service.clone(), b"current service".as_slice()),
        (payload.join(client), b"current client"),
        (placement.join(service), b"previous service"),
        (placement.join(client), b"previous client"),
        (
            placement.join("AIRK.app/Contents/Resources/old.txt"),
            b"old signed resource",
        ),
        (payload.join(notice), b"current notice"),
    ] {
        airk_ipc::endpoint::prepare_root(path.parent().context("fixture parent missing")?)?;
        write(&path, bytes)?;
    }
    let entry = |bytes: &[u8]| json!({"sha256": files::digest_bytes(bytes), "bytes": bytes.len()});
    let inventory: PayloadInventory = serde_json::from_value(json!({
        "schema": "airk-service-payload/1",
        "version": "1.9.1",
        "channel": "stable",
        "target": "aarch64-apple-darwin",
        "executables": {"airk": service, "airkctl": client},
        "admin_assets": fixture.original.record.admin_assets,
        "signing": signing,
        "files": {
            (service): entry(b"current service"),
            (client): entry(b"current client"),
            (notice): entry(b"current notice"),
        }
    }))?;

    assert_eq!(
        verify_stage(plan::Host::Macos, &payload, &inventory)?,
        current_service
    );
    assert_eq!(std::fs::read(placement.join(service))?, b"previous service");
    let foreign = payload.join("notices/extra.txt");
    write(&foreign, b"foreign")?;
    let failure = verify_stage(plan::Host::Macos, &payload, &inventory)
        .expect_err("the candidate stage must contain only the verified package");
    assert!(failure.to_string().contains("notices/extra.txt"));
    assert_eq!(std::fs::read(foreign)?, b"foreign");
    Ok(())
}
