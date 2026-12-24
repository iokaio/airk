// SPDX-License-Identifier: Apache-2.0
//! The sign-in switch against a stand-in Task Scheduler and a stand-in
//! systemd. No test here changes an OS entry.
use super::{super::task_fixture::Scheduler, *};
use std::{
    collections::BTreeSet,
    panic::{AssertUnwindSafe, catch_unwind},
};

const ID: &str = "0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d";
const NAME: &str = "airk-service-0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d";
const ARGUMENTS: &str = "__airk_role service-login --install-id 0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Os {
    Windows,
    Linux,
}
use Os::{Linux, Windows};

impl Os {
    /// The commands that change something when the entry moves.
    fn switch(self) -> &'static [&'static str] {
        match self {
            Windows => &["/Delete", "/Create"],
            Linux => &["disable", "daemon-reload", "daemon-reload", "enable"],
        }
    }
}

struct Case {
    _owner: tempfile::TempDir,
    os: Os,
    tasks: Scheduler,
    units: PathBuf,
    old: PathBuf,
    new: PathBuf,
    airk: PathBuf,
}

impl Case {
    fn new(os: Os) -> Result<Self> {
        let owner = airk_host::test_support::tempdir()?;
        let root = owner.path().canonicalize()?;
        let [old, new, configuration] =
            ["old-state", "new-state", "configuration"].map(|name| root.join(name));
        for folder in [&old, &new, &configuration] {
            crate::local_ipc::prepare_root(folder)?;
        }
        Ok(Self {
            airk: root.join("program").join("airksvc.exe"),
            _owner: owner,
            os,
            tasks: match os {
                Windows => Scheduler::new(),
                Linux => Scheduler::systemd(&configuration),
            },
            units: configuration.join("systemd").join("user"),
            old,
            new,
        })
    }

    /// As AIRK 1.9.201 registered it, named after the state folder.
    fn earlier(&self) -> Result<String> {
        self.tasks.register_earlier(&self.old, &self.airk, ID)
    }

    /// As a build of this generation registers it, under the kept name.
    fn earlier_with_the_kept_name(&self) -> Result<String> {
        ServiceManager::for_installation(&self.old, &self.airk, ID)?.register()?;
        Ok(NAME.into())
    }

    fn current(&self) -> Result<ServiceManager> {
        ServiceManager::for_installation(&self.new, &self.airk, ID)
    }

    fn observe(&self) -> Result<()> {
        self.current()?.observe_login(&self.old, &self.airk)
    }

    fn settle(&self) -> Result<Option<CarriedLogin>> {
        self.current()?.settle_login()
    }

    fn rewrite_choice(&self, bytes: &[u8]) -> Result<()> {
        let folder = self.new.join("login");
        private_record::write_private(&folder, "login-carry.json", bytes, 4096, true)
    }

    /// Everything the service manager and the unit folder hold.
    fn holdings(&self) -> Result<(BTreeMap<String, String>, BTreeSet<String>, usize)> {
        let files = if self.units.exists() {
            fs::read_dir(&self.units)?.count()
        } else {
            0
        };
        Ok((self.tasks.definitions(), self.tasks.enabled(), files))
    }

    /// The files of one installation's `login` folder.
    fn receipts(state: &Path) -> Result<Vec<(PathBuf, Vec<u8>)>> {
        let mut files = fs::read_dir(state.join("login"))?
            .map(|entry| {
                let path = entry?.path();
                let bytes = fs::read(&path)?;
                Ok((path, bytes))
            })
            .collect::<Result<Vec<_>>>()?;
        files.sort();
        Ok(files)
    }

    /// End the switch, as a killed process would, before its change `index`.
    fn interrupt_switch(&self, index: usize) {
        self.tasks.crash_before_change(index);
        assert!(catch_unwind(AssertUnwindSafe(|| self.settle())).is_err());
    }

    /// How many entries would start AIRK at the next sign-in.
    fn active(&self) -> usize {
        match self.os {
            Windows => self.tasks.definitions().len(),
            Linux => self.tasks.enabled().len(),
        }
    }

    fn assert_one_working_entry(&self, definition: &str) -> Result<()> {
        let one = BTreeMap::from([(NAME.to_owned(), definition.to_owned())]);
        assert_eq!(self.tasks.definitions(), one);
        if self.os == Linux {
            assert_eq!(self.tasks.enabled(), BTreeSet::from([NAME.to_owned()]));
            assert_eq!(fs::read_dir(&self.units)?.count(), 1);
        }
        let current = self.current()?;
        assert!(current.owned_registration_exists()?);
        assert_eq!(current.status()?.registered_definition_matches, Some(true));
        Ok(())
    }

    fn assert_left(&self, entry: &str, reason: &str) -> Result<()> {
        self.assert_left_by(ServiceManager::settle_login, entry, reason)?;
        forget_login_choice(&self.new, ID)?;
        assert_eq!(self.settle()?, None);
        Ok(())
    }

    /// After setup marked the switch, neither a resume nor an uninstall may
    /// change what it cannot prove.
    fn assert_resume_left(&self, entry: &str, reason: &str) -> Result<()> {
        self.assert_left_by(ServiceManager::withdraw_carried_login, entry, reason)?;
        self.assert_left(entry, reason)
    }

    fn assert_left_by(
        &self,
        finish: fn(&ServiceManager) -> Result<Option<CarriedLogin>>,
        entry: &str,
        reason: &str,
    ) -> Result<()> {
        let before = self.everything()?;
        let Some(CarriedLogin::Left {
            entry: found,
            reason: why,
        }) = finish(&self.current()?)?
        else {
            panic!("{reason}: the entry was not left alone");
        };
        assert!(why.contains(reason), "{why}");
        assert_eq!(found, entry, "{reason}");
        assert_eq!(self.everything()?, before, "{reason}");
        Ok(())
    }

    /// The entries, the commands that changed one, and every file of both
    /// `login` folders and of the unit folder.
    fn everything(&self) -> Result<impl PartialEq + std::fmt::Debug + use<>> {
        let mut files = BTreeMap::new();
        for folder in [
            &self.old.join("login"),
            &self.new.join("login"),
            &self.units,
        ] {
            if folder.exists() {
                for entry in fs::read_dir(folder)? {
                    let path = entry?.path();
                    files.insert(path.clone(), fs::read(path)?);
                }
            }
        }
        // A resume reloads systemd's units first. That changes no entry.
        let mut changes = self.tasks.changes();
        changes.retain(|change| *change != "daemon-reload");
        Ok((self.holdings()?, changes, files))
    }
}

#[test]
fn sign_in_startup_moves_to_one_entry_named_after_the_installation() -> Result<()> {
    for os in [Windows, Linux] {
        let case = Case::new(os)?;
        let previous = case.earlier()?;
        let expected = case.tasks.definitions()[&previous].replace(&previous, NAME);
        let receipts = Case::receipts(&case.old)?;
        let before = case.holdings()?;

        case.observe()?;
        assert!(login_choice_pending(&case.new));
        assert_eq!(case.holdings()?, before, "observing changed an entry");
        assert!(case.tasks.changes().is_empty());

        assert_eq!(case.settle()?, Some(CarriedLogin::On { previous }));
        // Only the name differs: every other setting is the earlier one's.
        case.assert_one_working_entry(&expected)?;
        assert_eq!(case.tasks.changes(), os.switch());
        assert_eq!(
            Case::receipts(&case.old)?,
            receipts,
            "the earlier state changed"
        );
        // The caller clears the record once it has saved the outcome.
        assert!(login_choice_pending(&case.new));
        forget_login_choice(&case.new, ID)?;
        assert!(!login_choice_pending(&case.new));
        assert_eq!(case.settle()?, None, "a finished switch ran again");

        // Uninstall removes the entry the current installation owns.
        case.current()?.uninstall()?;
        assert!(case.tasks.definitions().is_empty() && case.tasks.enabled().is_empty());
        assert!(!case.current()?.owned_registration_exists()?);
    }
    Ok(())
}

#[test]
fn an_interrupted_switch_finishes_and_never_leaves_two_entries() -> Result<()> {
    for os in [Windows, Linux] {
        for kept_name in [false, true] {
            for stop in 0..os.switch().len() {
                // Also as if the new receipt was written and its definition not.
                for without_definition in [false, true] {
                    let label = format!("{os:?} {kept_name} {stop} {without_definition}");
                    let case = Case::new(os)?;
                    let previous = if kept_name {
                        case.earlier_with_the_kept_name()?
                    } else {
                        case.earlier()?
                    };
                    let expected = case.tasks.definitions()[&previous].replace(&previous, NAME);
                    case.observe()?;

                    case.tasks.crash_before_change(stop);
                    assert!(
                        catch_unwind(AssertUnwindSafe(|| case.settle())).is_err(),
                        "{label}"
                    );
                    assert_eq!(case.active(), usize::from(stop == 0), "{label}");
                    let receipt = case.new.join("login").join("login-owner.json");
                    if without_definition && receipt.exists() {
                        fs::remove_file(&case.current()?.definition)?;
                    }

                    assert_eq!(
                        case.settle()?,
                        Some(CarriedLogin::On { previous }),
                        "{label}"
                    );
                    case.assert_one_working_entry(&expected)?;
                    case.current()?.uninstall()?;
                    assert_eq!(case.active(), 0, "{label}");
                }
            }
        }
    }
    Ok(())
}

/// The outcome was not saved, so the record is still there.
#[test]
fn a_switch_interrupted_after_registration_is_found_complete() -> Result<()> {
    for os in [Windows, Linux] {
        let case = Case::new(os)?;
        let previous = case.earlier()?;
        let expected = case.tasks.definitions()[&previous].replace(&previous, NAME);
        case.observe()?;
        case.settle()?;
        assert_eq!(case.settle()?, Some(CarriedLogin::On { previous }));
        case.assert_one_working_entry(&expected)?;
    }
    Ok(())
}

#[test]
fn sign_in_startup_the_user_turned_off_stays_off() -> Result<()> {
    fn remove(case: &Case, name: &str) -> Result<()> {
        if case.os == Linux {
            fs::remove_file(case.units.join(format!("{name}.service")))?;
            case.tasks.set_enabled(name, false);
        }
        case.tasks.remove(name);
        Ok(())
    }
    for os in [Windows, Linux] {
        // Never registered.
        let case = Case::new(os)?;
        case.observe()?;
        assert_eq!(case.settle()?, Some(CarriedLogin::Off));
        assert_eq!(case.active(), 0);
        drop(case);

        // Removed by the user before setup ran, while its receipt remains, and
        // removed between Prepare and the switch. Neither is an interruption.
        for after_prepare in [false, true] {
            let case = Case::new(os)?;
            let previous = case.earlier()?;
            if after_prepare {
                case.observe()?;
                remove(&case, &previous)?;
            } else {
                remove(&case, &previous)?;
                case.observe()?;
            }
            assert_eq!(case.settle()?, Some(CarriedLogin::Off), "{after_prepare}");
            assert!(case.tasks.definitions().is_empty());
            assert!(case.tasks.changes().is_empty());
            assert!(!case.current()?.owned_registration_exists()?);
        }
    }

    // A disabled unit stays as it is, whenever the user disabled it.
    for after_prepare in [false, true] {
        let case = Case::new(Linux)?;
        let previous = case.earlier()?;
        if after_prepare {
            case.observe()?;
            case.tasks.set_enabled(&previous, false);
        } else {
            case.tasks.set_enabled(&previous, false);
            case.observe()?;
        }
        case.assert_left(&previous, "it is turned off")?;
        assert!(case.tasks.changes().is_empty());
    }
    Ok(())
}

#[test]
fn an_unproven_entry_is_reported_and_never_changed() -> Result<()> {
    type Change = fn(&Case, &str) -> Result<()>;
    fn forge(case: &Case, field: &str, value: &str) -> Result<()> {
        let path = case.old.join("login").join("login-owner.json");
        let mut receipt: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        receipt[field] = value.into();
        Ok(fs::write(path, serde_json::to_vec(&receipt)?)?)
    }
    // Each change is made before Prepare, and again between Prepare and the
    // switch; the two looks may give different reasons.
    let cases: [(&str, &str, Change); 5] = [
        (
            "it has no AIRK ownership receipt",
            "its ownership receipt is missing",
            |case, _| Ok(fs::remove_dir_all(case.old.join("login"))?),
        ),
        (
            "different or could not be verified",
            "different or could not be verified",
            |case, id| {
                case.tasks.set(id, "C:\\Windows\\notepad.exe", "");
                Ok(())
            },
        ),
        // The same command with a setting of the user's, such as turned off.
        (
            "different or could not be verified",
            "different or could not be verified",
            |case, id| {
                case.tasks.edit(
                    id,
                    "<StartWhenAvailable>true<",
                    "<StartWhenAvailable>false<",
                );
                Ok(())
            },
        ),
        (
            "was modified",
            "receipt changed after setup recorded it",
            |case, _| forge(case, "definition_sha256", &"ab".repeat(32)),
        ),
        (
            "names another entry",
            "receipt changed after setup recorded it",
            |case, _| forge(case, "id", "airk-service-elsewhere"),
        ),
    ];
    for (before, after, change) in cases {
        let case = Case::new(Windows)?;
        let previous = case.earlier()?;
        change(&case, &previous)?;
        case.observe()?;
        case.assert_left(&previous, before)?;
        drop(case);

        let case = Case::new(Windows)?;
        let previous = case.earlier()?;
        case.observe()?;
        change(&case, &previous)?;
        case.assert_left(&previous, after)?;
    }
    Ok(())
}

/// The command alone never proves who owns an entry.
#[test]
fn an_occupied_new_name_leaves_both_entries() -> Result<()> {
    let occupied = "another entry already uses the name";
    for command in [None, Some("C:\\Windows\\notepad.exe")] {
        let case = Case::new(Windows)?;
        case.earlier()?;
        case.observe()?;
        let airk = windows_path(case.airk.to_str().unwrap());
        case.tasks.set(
            NAME,
            command.unwrap_or(&airk),
            command.map_or(ARGUMENTS, |_| ""),
        );
        case.assert_left(NAME, occupied)?;
        assert_eq!(case.tasks.definitions().len(), 2);
    }

    // A unit with AIRK's own text that this setup did not write.
    let case = Case::new(Linux)?;
    case.earlier()?;
    case.observe()?;
    let unit = case.current()?.plan()?.definition;
    fs::write(case.units.join(format!("{NAME}.service")), unit)?;
    case.assert_left(NAME, occupied)?;
    assert_eq!(fs::read_dir(&case.units)?.count(), 2);

    Ok(())
}

/// Once setup has marked the switch, its own receipt is the only proof of what
/// it staged under the new name.
#[test]
fn a_resumed_switch_changes_only_what_its_receipt_proves() -> Result<()> {
    let occupied = "another entry already uses the name";
    let changed = "different or could not be verified";
    let foreign_receipt = "receipt is not the one setup wrote";

    // Marked, and nothing changed yet. Then a unit with AIRK's own text, which
    // is not enabled, or a task with AIRK's own command appears.
    let case = Case::new(Linux)?;
    let previous = case.earlier()?;
    case.observe()?;
    case.interrupt_switch(0);
    let current = case.current()?;
    fs::write(&current.definition, current.plan()?.definition)?;
    current.reload_user_manager()?;
    case.assert_resume_left(NAME, occupied)?;
    assert_eq!(case.tasks.enabled(), BTreeSet::from([previous]));
    drop(case);

    let case = Case::new(Windows)?;
    let previous = case.earlier()?;
    case.observe()?;
    case.interrupt_switch(0);
    let airk = windows_path(case.airk.to_str().unwrap());
    case.tasks.set(NAME, &airk, ARGUMENTS);
    case.assert_resume_left(NAME, occupied)?;
    assert!(case.tasks.definitions().contains_key(&previous));
    drop(case);

    // The task name was taken just before setup registered it.
    let case = Case::new(Windows)?;
    case.earlier()?;
    case.observe()?;
    case.interrupt_switch(1);
    case.tasks.set(NAME, "C:\\Windows\\notepad.exe", "");
    case.assert_resume_left(NAME, changed)?;
    drop(case);

    for os in [Windows, Linux] {
        // A staged entry whose receipt, or whose definition, is not setup's.
        for definition in [false, true] {
            let case = Case::new(os)?;
            case.earlier()?;
            case.observe()?;
            case.interrupt_switch(os.switch().len() - 1);
            let current = case.current()?;
            let reason = if definition {
                fs::write(&current.definition, "the user's own file")?;
                current.reload_user_manager()?;
                "definition was changed"
            } else {
                let mut receipt: serde_json::Value =
                    serde_json::from_slice(&fs::read(&current.receipt)?)?;
                receipt["definition_sha256"] = "ab".repeat(32).into();
                fs::write(&current.receipt, serde_json::to_vec(&receipt)?)?;
                foreign_receipt
            };
            case.assert_resume_left(NAME, reason)?;
        }

        // The receipt is gone; the staged unit then belongs to nobody.
        if os == Linux {
            let case = Case::new(os)?;
            case.earlier()?;
            case.observe()?;
            case.interrupt_switch(3);
            fs::remove_file(&case.current()?.receipt)?;
            case.assert_resume_left(NAME, occupied)?;
        }
    }

    // Registered, then edited by the user before setup saved the outcome.
    let case = Case::new(Windows)?;
    case.earlier()?;
    case.observe()?;
    case.settle()?;
    case.tasks.edit(
        NAME,
        "<LogonTrigger><Enabled>true<",
        "<LogonTrigger><Enabled>false<",
    );
    case.assert_resume_left(NAME, changed)
}

#[test]
fn an_uninstall_turns_a_pending_choice_off() -> Result<()> {
    for os in [Windows, Linux] {
        for stop in [None, Some(0), Some(1)] {
            let case = Case::new(os)?;
            case.earlier()?;
            case.observe()?;
            if let Some(stop) = stop {
                case.tasks.crash_before_change(stop);
                assert!(catch_unwind(AssertUnwindSafe(|| case.settle())).is_err());
            }
            let current = case.current()?;
            assert_eq!(
                current.withdraw_carried_login()?,
                Some(CarriedLogin::Off),
                "{os:?} {stop:?}"
            );
            forget_login_choice(&case.new, ID)?;
            assert_eq!(case.holdings()?, (BTreeMap::new(), BTreeSet::new(), 0));
            assert!(!current.owned_registration_exists()?);
        }
    }
    Ok(())
}

/// An interrupted switch can leave its receipt without the definition or the
/// entry. The uninstall check accepts exactly that, and changes nothing.
#[test]
fn an_uninstall_accepts_a_switch_that_only_wrote_its_receipt() -> Result<()> {
    for os in [Windows, Linux] {
        for definition in [false, true] {
            let case = Case::new(os)?;
            case.earlier()?;
            case.observe()?;
            case.interrupt_switch(os.switch().len() - 1);
            let current = case.current()?;
            if !definition {
                fs::remove_file(&current.definition)?;
                current.reload_user_manager()?;
            }
            let before = case.everything()?;
            current.preflight_uninstall()?;
            assert_eq!(case.everything()?, before, "{os:?} {definition}");

            assert_eq!(current.withdraw_carried_login()?, Some(CarriedLogin::Off));
            forget_login_choice(&case.new, ID)?;
            assert!(!current.owned_registration_exists()?);
            assert_eq!(case.holdings()?, (BTreeMap::new(), BTreeSet::new(), 0));
            assert!(Case::receipts(&case.new)?.iter().all(|(file, _)| {
                !file.ends_with("login-owner.json") && !file.ends_with("login-carry.json")
            }));
        }
    }
    Ok(())
}

/// Without proof of what setup staged, the uninstall is refused before it
/// changes anything.
#[test]
fn an_uninstall_refuses_a_staged_switch_it_cannot_prove() -> Result<()> {
    type Change = fn(&Case, &str) -> Result<()>;
    let cases: [(&str, Change); 5] = [
        ("an edited receipt", |case, _| {
            let receipt = case.new.join("login").join("login-owner.json");
            let mut edited: serde_json::Value = serde_json::from_slice(&fs::read(&receipt)?)?;
            edited["definition_sha256"] = "ab".repeat(32).into();
            Ok(fs::write(receipt, serde_json::to_vec(&edited)?)?)
        }),
        ("a foreign entry under the new name", |case, _| {
            case.tasks.set(NAME, "C:\\Windows\\notepad.exe", "");
            Ok(())
        }),
        ("a foreign entry under the earlier name", |case, earlier| {
            case.tasks.set(earlier, "C:\\Windows\\notepad.exe", "");
            Ok(())
        }),
        ("no record", |case, _| {
            Ok(fs::remove_file(
                case.new.join("login").join("login-carry.json"),
            )?)
        }),
        ("an unrelated file as the record", |case, _| {
            case.rewrite_choice(b"the user's notes")
        }),
    ];
    for (label, change) in cases {
        let case = Case::new(Windows)?;
        let earlier = case.earlier()?;
        case.observe()?;
        case.interrupt_switch(1);
        let current = case.current()?;
        fs::remove_file(&current.definition)?;
        current.preflight_uninstall()?;

        change(&case, &earlier)?;
        let before = case.everything()?;
        let error = format!("{:#}", current.preflight_uninstall().unwrap_err());
        assert!(
            error.contains("installed service definition is missing"),
            "{label}: {error}"
        );
        assert!(error.contains(NAME), "{label}: {error}");
        assert_eq!(case.everything()?, before, "{label}");
    }
    Ok(())
}

/// A later generation replaces an installation that never finished its switch.
#[test]
fn an_unfinished_choice_moves_on_with_the_next_replacement() -> Result<()> {
    for stop in [None, Some(0), Some(1)] {
        let case = Case::new(Windows)?;
        let previous = case.earlier()?;
        let expected = case.tasks.definitions()[&previous].replace(&previous, NAME);
        case.observe()?;
        if let Some(stop) = stop {
            case.tasks.crash_before_change(stop);
            assert!(catch_unwind(AssertUnwindSafe(|| case.settle())).is_err());
        }
        let later = case.new.with_file_name("later-state");
        crate::local_ipc::prepare_root(&later)?;
        let next = ServiceManager::for_installation(&later, &case.airk, ID)?;
        next.observe_login(&case.new, &case.airk)?;
        assert_eq!(
            next.settle_login()?,
            Some(CarriedLogin::On { previous }),
            "{stop:?}"
        );
        assert_eq!(
            case.tasks.definitions(),
            BTreeMap::from([(NAME.to_owned(), expected)])
        );
        assert!(next.owned_registration_exists()?);
    }
    Ok(())
}

/// The interrupted switch had already removed the only entry, and what it
/// recorded can no longer be read. The user is told; nothing is guessed.
#[test]
fn an_unreadable_unfinished_choice_is_reported_by_the_next_replacement() -> Result<()> {
    for malformed in [true, false] {
        let case = Case::new(Windows)?;
        case.earlier()?;
        case.observe()?;
        case.interrupt_switch(1);
        let record = case.new.join("login").join("login-carry.json");
        if malformed {
            case.rewrite_choice(b"{")?;
        } else {
            fs::remove_file(&record)?;
            fs::create_dir(&record)?;
        }
        assert!(login_choice_pending(&case.new));
        let before = (case.holdings()?, case.tasks.changes());

        let later = case.new.with_file_name("later-state");
        crate::local_ipc::prepare_root(&later)?;
        let next = ServiceManager::for_installation(&later, &case.airk, ID)?;
        next.observe_login(&case.new, &case.airk)?;
        let Some(CarriedLogin::Left { entry, reason }) = next.settle_login()? else {
            panic!("the lost choice was not reported");
        };
        assert_eq!(entry, NAME);
        assert!(
            reason.contains("did not finish moving sign-in startup"),
            "{reason}"
        );
        assert_eq!((case.holdings()?, case.tasks.changes()), before);
        assert!(!next.owned_registration_exists()?);
        assert!(record.exists(), "the earlier state changed");
    }
    Ok(())
}

/// Prepare never replaces a file of that name which is not its own record.
#[test]
fn an_unrelated_file_is_not_replaced_by_the_record() -> Result<()> {
    let case = Case::new(Windows)?;
    case.earlier()?;
    case.observe()?;
    case.rewrite_choice(b"the user's notes")?;
    let error = format!("{:#}", case.observe().unwrap_err());
    assert!(
        error.contains("move it away and run setup again"),
        "{error}"
    );
    let record = case.new.join("login").join("login-carry.json");
    assert_eq!(fs::read(record)?, b"the user's notes");
    Ok(())
}

#[test]
fn the_record_names_the_earlier_entry() -> Result<()> {
    let case = Case::new(Windows)?;
    let previous = case.earlier()?;
    case.observe()?;
    let record = case.new.join("login").join("login-carry.json");
    let receipt = fs::read(case.old.join("login").join("login-owner.json"))?;
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(&record)?)?,
        serde_json::json!({
            "schema": "airk-login-carry/1",
            "install_id": ID,
            "startup": {
                "choice": "on",
                "entry": &previous,
                "receipt_sha256": format!("{:x}", Sha256::digest(&receipt)),
                "state": case.old.to_str(),
                "airk": case.airk.to_str(),
                "switching": false,
            },
        })
    );
    Ok(())
}

/// Whatever stands in the record's place and is not this installation's record
/// stays there, and no entry is changed because of it.
#[test]
fn only_this_installations_own_record_is_used_and_cleared() -> Result<()> {
    for os in [Windows, Linux] {
        // Before the switch, and at each of its changes.
        for stop in std::iter::once(None).chain((0..os.switch().len()).map(Some)) {
            let case = Case::new(os)?;
            case.earlier()?;
            case.observe()?;
            if let Some(stop) = stop {
                case.interrupt_switch(stop);
            }
            let record = case.new.join("login").join("login-carry.json");
            let own = fs::read_to_string(&record)?;
            let other = own.replace(ID, "0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e");
            assert_ne!(own, other);
            let later = own.replace("airk-login-carry/1", "airk-login-carry/2");
            for bytes in ["the user's notes", &other, &later, ""] {
                let label = format!("{os:?} {stop:?} {bytes}");
                case.rewrite_choice(bytes.as_bytes())?;
                let before = case.everything()?;
                for finish in [
                    ServiceManager::settle_login,
                    ServiceManager::withdraw_carried_login,
                ] {
                    assert!(
                        matches!(
                            finish(&case.current()?)?,
                            Some(CarriedLogin::Unreadable { .. })
                        ),
                        "{label}"
                    );
                }
                assert!(forget_login_choice(&case.new, ID).is_err(), "{label}");
                assert_eq!(case.everything()?, before, "{label}");
                assert_eq!(fs::read(&record)?, bytes.as_bytes(), "{label}");
            }

            // The record itself still works, and only then is it cleared.
            case.rewrite_choice(own.as_bytes())?;
            assert!(matches!(case.settle()?, Some(CarriedLogin::On { .. })));
            forget_login_choice(&case.new, ID)?;
            assert!(!record.exists());
        }
    }
    Ok(())
}
