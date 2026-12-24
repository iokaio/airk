// SPDX-License-Identifier: Apache-2.0
//! Sign-in startup across a replacement that moves the state folder.
//!
//! Setup observes the earlier installation's choice before it publishes
//! anything (`observe_login`) and records it in `<new state>/login/`. The
//! record names everything needed to finish, so any later setup of the new
//! installation can do it (`settle_login`). The earlier state folder is only
//! read. Nothing is inferred from an entry that has disappeared: the record
//! says whether setup itself had started to move it.
use super::*;
use airk_ipc::private_record;

const CHOICE_FILE: &str = "login-carry.json";
const CHOICE_SCHEMA: &str = "airk-login-carry/1";
const MAX_CHOICE: usize = 64 * 1024;
const OCCUPIED: &str =
    "another entry already uses the name this installation needs, so no entry was changed";

/// What became of the earlier installation's sign-in startup.
#[derive(Debug, PartialEq, Eq)]
pub enum CarriedLogin {
    /// It was off, or is off now. No entry was changed.
    Off,
    /// The new installation owns the only entry, in place of `previous`.
    On { previous: String },
    /// `entry` was left as it was found, and sign-in startup was not moved.
    Left { entry: String, reason: String },
    /// The file in the record's place does not read as this installation's
    /// record. The file and every entry were left as they were found.
    Unreadable { reason: String },
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Choice {
    schema: String,
    install_id: String,
    startup: Startup,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "choice", rename_all = "snake_case", deny_unknown_fields)]
enum Startup {
    Off {
        /// An entry setup found but does not treat as a choice.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        left: Option<LeftEntry>,
    },
    On {
        /// The earlier OS entry, and the receipt that proves who owns it.
        entry: String,
        receipt_sha256: String,
        state: String,
        airk: String,
        /// Written before setup first changes an entry. Only then can a
        /// missing or disabled earlier entry be setup's own doing.
        switching: bool,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct LeftEntry {
    entry: String,
    reason: String,
}

/// What the OS holds under a recorded entry's name.
#[derive(Debug, PartialEq, Eq)]
enum Entry {
    Absent,
    /// Exactly as AIRK registered it, but turned off (systemd).
    Disabled,
    Enabled,
    Unproven(String),
}

/// What this installation's own name holds.
#[derive(Debug, PartialEq, Eq)]
enum Destination {
    Free,
    /// An unfinished registration: the receipt this setup wrote, and at most
    /// its exact definition, not enabled and not changed.
    Staged,
    Registered,
    Occupied(String),
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Where the sign-in choice of the installation with this state is recorded.
pub fn login_choice_file(state: &Path) -> PathBuf {
    state.join("login").join(CHOICE_FILE)
}

/// Whether an unfinished sign-in choice is recorded in this state folder. Only
/// a missing file means none: settling one that cannot be read reports it.
pub fn login_choice_pending(state: &Path) -> bool {
    !fs::symlink_metadata(login_choice_file(state))
        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

/// Whether `login` holds nothing, or only a choice setup recorded for this
/// installation.
pub fn holds_only_login_choice(login: &Path, install_id: &str) -> Result<bool> {
    for entry in fs::read_dir(login)? {
        if entry?.file_name() != CHOICE_FILE || read_choice(login, install_id).is_err() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Clear the recorded choice, once its outcome has been saved or reported.
/// Only a file that now reads as this installation's record is removed. Any
/// other stays as it is, and the error says why it is not the record.
pub fn forget_login_choice(state: &Path, install_id: &str) -> Result<()> {
    if read_choice(&state.join("login"), install_id)?.is_none() {
        return Ok(());
    }
    match fs::remove_file(login_choice_file(state)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).context("the recorded sign-in choice could not be cleared")
        }
        _ => Ok(()),
    }
}

fn read_choice(folder: &Path, install_id: &str) -> Result<Option<Choice>> {
    match fs::symlink_metadata(folder.join(CHOICE_FILE)) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        found => found?,
    };
    let Some(bytes) = private_record::read_private(folder, CHOICE_FILE, MAX_CHOICE)? else {
        return Ok(None);
    };
    let choice: Choice = serde_json::from_slice(&bytes)?;
    ensure!(
        choice.schema == CHOICE_SCHEMA && choice.install_id == install_id,
        "it belongs to another installation or version"
    );
    Ok(Some(choice))
}

impl ServiceManager {
    /// Record, in this new installation's state folder, the sign-in startup of
    /// the earlier one that keeps its state at `state`. Repeating it before
    /// anything is published replaces the record, but never a file that is not
    /// one. Only a task AIRK owns, the OS holds unchanged and (on Linux) is
    /// enabled counts as on.
    pub fn observe_login(&self, state: &Path, airk: &Path) -> Result<()> {
        self.require_carried_login()?;
        self.read_choice().with_context(|| {
            format!(
                "{} is not a sign-in record of this setup; move it away and run setup again",
                self.receipt.with_file_name(CHOICE_FILE).display()
            )
        })?;
        let names = self.earlier_names(state, airk)?;
        let mut startup = Self::observed_startup(&names, state, airk)?;
        if !matches!(startup, Startup::On { .. }) {
            // The earlier installation may itself have been unfinished.
            match names[0].read_choice() {
                Ok(None) => {}
                Ok(Some(unfinished)) => {
                    if unfinished.startup != (Startup::Off { left: None }) {
                        startup = unfinished.startup;
                    }
                }
                Err(error) => {
                    startup = Startup::Off {
                        left: Some(LeftEntry {
                            entry: names[0].id.clone(),
                            reason: format!(
                                "the earlier setup did not finish moving sign-in startup, and the choice it recorded cannot be read: {error:#}"
                            ),
                        }),
                    };
                }
            }
        }
        self.write_choice(startup)
    }

    /// Finish the recorded choice: move the entry, or leave everything as it
    /// is. `None` when nothing is recorded. The record stays until the caller
    /// has saved the result and calls [`forget_login_choice`], so a later setup
    /// can finish or repeat this.
    pub fn settle_login(&self) -> Result<Option<CarriedLogin>> {
        self.finish_choice(true)
    }

    /// Finish the recorded choice by turning sign-in startup off.
    pub fn withdraw_carried_login(&self) -> Result<Option<CarriedLogin>> {
        self.finish_choice(false)
    }

    fn finish_choice(&self, keep: bool) -> Result<Option<CarriedLogin>> {
        self.require_carried_login()?;
        let left = |entry: &str, reason: String| {
            Ok(Some(CarriedLogin::Left {
                entry: entry.to_owned(),
                reason,
            }))
        };
        let choice = match self.read_choice() {
            Ok(None) => return Ok(None),
            Ok(Some(choice)) => choice.startup,
            Err(error) => {
                return Ok(Some(CarriedLogin::Unreadable {
                    reason: format!("{error:#}"),
                }));
            }
        };
        let (entry, receipt, state, airk, switching) = match &choice {
            Startup::Off { left: None } => return Ok(Some(CarriedLogin::Off)),
            Startup::Off { left: Some(found) } => return left(&found.entry, found.reason.clone()),
            Startup::On {
                entry,
                receipt_sha256,
                state,
                airk,
                switching,
            } => (entry, receipt_sha256, state, airk, *switching),
        };

        // Look again at both entries before changing either.
        if switching {
            // Judge the units on disk, not what systemd last loaded.
            self.reload_user_manager()?;
        }
        let previous = self.recorded_entry(entry, state, airk)?;
        let found = previous.find_entry(receipt)?;
        let same_name = previous.id == self.id;
        let destination =
            self.destination(same_name && matches!(found, Entry::Enabled | Entry::Disabled))?;
        let on = || {
            Ok(Some(CarriedLogin::On {
                previous: entry.clone(),
            }))
        };
        if switching && destination == Destination::Registered {
            return on();
        }
        match &found {
            Entry::Enabled => {}
            Entry::Absent | Entry::Disabled if switching => {}
            Entry::Absent => return Ok(Some(CarriedLogin::Off)),
            Entry::Disabled => return left(entry, "it is turned off".into()),
            Entry::Unproven(reason) => return left(entry, reason.clone()),
        }
        match &destination {
            Destination::Free => {}
            Destination::Staged if switching => {}
            // Nothing of this setup's can be there yet, so an uninstall only
            // has the earlier entry to remove.
            _ if !switching && !keep => {}
            Destination::Occupied(reason) => return left(&self.id, reason.clone()),
            _ => return left(&self.id, OCCUPIED.into()),
        }

        if !switching {
            let mut choice = choice.clone();
            if let Startup::On { switching, .. } = &mut choice {
                *switching = true;
            }
            self.write_choice(choice)?;
        }
        let staged = switching && destination == Destination::Staged;
        if staged {
            self.drop_staged_registration()?;
        }
        // Under the kept name a staged unit is the only one, and it is gone.
        if found != Entry::Absent && !(staged && same_name) {
            previous.withdraw_entry()?;
        }
        if !keep {
            return Ok(Some(CarriedLogin::Off));
        }
        self.register_carried()?;
        on()
    }

    fn require_carried_login(&self) -> Result<()> {
        ensure!(
            self.is_split_login() && self.platform != Platform::Macos,
            "this platform keeps its sign-in entry with the program"
        );
        Ok(())
    }

    /// The two names an earlier state folder's entry can have.
    fn earlier_names(&self, state: &Path, airk: &Path) -> Result<[Self; 2]> {
        let install_id = self.install_id();
        Ok([
            Self::split_login(state, airk, install_id, LoginName::Installation)?,
            Self::split_login(state, airk, install_id, LoginName::StateFolder)?,
        ])
    }

    /// The earlier entry a record names.
    fn recorded_entry(&self, entry: &str, state: &str, airk: &str) -> Result<Self> {
        self.earlier_names(Path::new(state), Path::new(airk))?
            .into_iter()
            .find(|name| name.id == entry)
            .context("the recorded sign-in entry is not one of this installation's names")
    }

    /// Whether this installation's name holds only what an interrupted switch
    /// staged, its receipt at least, and [`Self::withdraw_carried_login`] can
    /// take that back. Nothing is changed.
    pub(super) fn holds_staged_switch(&self) -> Result<bool> {
        if !self.is_split_login() || self.platform == Platform::Macos {
            return Ok(false);
        }
        let Ok(Some(Choice {
            startup:
                Startup::On {
                    entry,
                    receipt_sha256,
                    state,
                    airk,
                    switching: true,
                },
            ..
        })) = self.read_choice()
        else {
            return Ok(false);
        };
        if self.destination(false)? != Destination::Staged {
            return Ok(false);
        }
        let earlier = self
            .recorded_entry(&entry, &state, &airk)?
            .find_entry(&receipt_sha256)?;
        Ok(!matches!(earlier, Entry::Unproven(_)))
    }

    fn install_id(&self) -> &str {
        self.id.strip_prefix(SPLIT_LOGIN_PREFIX).unwrap_or(&self.id)
    }

    fn observed_startup(names: &[Self; 2], state: &Path, airk: &Path) -> Result<Startup> {
        let off = |entry: &Self, reason: String| {
            Ok(Startup::Off {
                left: Some(LeftEntry {
                    entry: entry.id.clone(),
                    reason,
                }),
            })
        };
        let receipt = match read_config(&names[0].receipt) {
            Ok(Some(receipt)) => receipt,
            Ok(None) => {
                return match names.iter().find(|name| name.entry_exists()) {
                    Some(entry) => off(entry, "it has no AIRK ownership receipt".into()),
                    None => Ok(Startup::Off { left: None }),
                };
            }
            Err(error) => {
                return off(
                    &names[1],
                    format!("its ownership receipt cannot be read: {error:#}"),
                );
            }
        };
        let recorded = match serde_json::from_slice::<Receipt>(&receipt) {
            Ok(recorded) => recorded,
            Err(_) => return off(&names[1], "its ownership receipt is unreadable".into()),
        };
        let Some(prior) = names.iter().find(|name| name.id == recorded.id) else {
            return off(
                &names[1],
                "its ownership receipt names another entry".into(),
            );
        };
        let receipt_sha256 = digest(&receipt);
        match prior.find_entry(&receipt_sha256) {
            Ok(Entry::Enabled) => {
                let text = |path: &Path| -> Result<String> {
                    Ok(path.to_str().context("non-UTF-8 sign-in path")?.to_owned())
                };
                Ok(Startup::On {
                    entry: prior.id.clone(),
                    receipt_sha256,
                    state: text(state)?,
                    airk: text(airk)?,
                    switching: false,
                })
            }
            Ok(Entry::Absent) => Ok(Startup::Off { left: None }),
            Ok(Entry::Disabled) => off(prior, "it is turned off".into()),
            Ok(Entry::Unproven(reason)) => off(prior, reason),
            Err(error) => off(prior, format!("it could not be checked: {error:#}")),
        }
    }

    /// Whether the OS reports any entry of this name. Unknown counts as none:
    /// the answer only decides whether there is something to report.
    fn entry_exists(&self) -> bool {
        self.query(false)
            .and_then(|query| execute(&query))
            .is_ok_and(|output| self.observed_state(&output).0 == Some(true))
    }

    /// Compare the OS entry with the registration whose receipt has this
    /// digest. An error means the service manager could not answer.
    fn find_entry(&self, receipt_sha256: &str) -> Result<Entry> {
        let output = execute(&self.query(false)?)?;
        let loaded = self
            .observed_state(&output)
            .0
            .with_context(|| format!("service manager status is unavailable: {}", output.text))?;
        if !loaded && !self.unit_file_exists() {
            return Ok(Entry::Absent);
        }
        let prove = || -> Result<()> {
            let receipt =
                read_config(&self.receipt)?.context("its ownership receipt is missing")?;
            ensure!(
                digest(&receipt) == receipt_sha256,
                "its ownership receipt changed after setup recorded it"
            );
            ensure!(self.check_owned()?, "its ownership receipt is missing");
            self.require_registered(&self.status()?)
        };
        Ok(match prove() {
            Err(error) => Entry::Unproven(format!("{error:#}")),
            Ok(()) if self.enabled(&output) => Entry::Enabled,
            Ok(()) => Entry::Disabled,
        })
    }

    /// A registered Windows task differs from its definition when it is turned
    /// off; systemd keeps that state beside the unit.
    fn enabled(&self, output: &Output) -> bool {
        self.platform != Platform::Linux
            || output
                .text
                .lines()
                .any(|line| line.trim() == "UnitFileState=enabled")
    }

    /// Only systemd reads the definition from a folder that others write.
    fn unit_file_exists(&self) -> bool {
        self.platform == Platform::Linux && fs::symlink_metadata(&self.definition).is_ok()
    }

    /// Look at this installation's own name and change nothing. The receipt
    /// setup writes first is the only proof of what it staged: without a valid
    /// one, whatever uses the name belongs to someone else. `earlier_entry`
    /// says that the entry there is the proven earlier one, under the same name.
    fn destination(&self, earlier_entry: bool) -> Result<Destination> {
        let output = execute(&self.query(false)?)?;
        let loaded = self
            .observed_state(&output)
            .0
            .with_context(|| format!("service manager status is unavailable: {}", output.text))?;
        let expected = self.definition_bytes(&self.plan()?.definition);
        let receipt = self.read_receipt().and_then(|receipt| {
            ensure!(
                receipt
                    .as_ref()
                    .is_none_or(|receipt| receipt.definition_sha256 == digest(&expected)),
                "it names another definition"
            );
            Ok(receipt.is_some())
        });
        let changed = |what: &str| {
            Ok(Destination::Occupied(format!(
                "{what}; nothing was changed"
            )))
        };
        match receipt {
            Err(error) => {
                return changed(&format!(
                    "this installation's sign-in receipt is not the one setup wrote ({error:#})"
                ));
            }
            Ok(false) => {
                let used = loaded || fs::symlink_metadata(&self.definition).is_ok();
                return Ok(if used && !earlier_entry {
                    Destination::Occupied(OCCUPIED.into())
                } else {
                    Destination::Free
                });
            }
            Ok(true) => {}
        }
        let definition = match read_config(&self.definition) {
            Ok(definition) => definition,
            Err(error) => {
                return changed(&format!("its definition cannot be read ({error:#})"));
            }
        };
        if definition.is_some_and(|definition| definition != expected) {
            return changed("its definition was changed after setup wrote it");
        }
        if !loaded {
            return Ok(Destination::Staged);
        }
        if let Err(error) = self
            .check_owned()
            .and_then(|_| self.require_registered(&self.status()?))
        {
            return changed(&format!("{error:#}"));
        }
        Ok(if self.enabled(&output) {
            Destination::Registered
        } else {
            Destination::Staged
        })
    }

    /// Take back what this setup staged and did not finish. The receipt is the
    /// proof, so it goes last.
    fn drop_staged_registration(&self) -> Result<()> {
        if fs::symlink_metadata(&self.definition).is_ok() {
            fs::remove_file(&self.definition)?;
            self.reload_user_manager()?;
        }
        fs::remove_file(&self.receipt)?;
        Ok(())
    }

    /// Register this installation's entry. Unlike [`ServiceManager::register`],
    /// the receipt comes before the definition, in one atomic write to the
    /// private state folder.
    fn register_carried(&self) -> Result<()> {
        self.check_launchable()?;
        let free = self.destination(false)?;
        ensure!(
            free == Destination::Free,
            "the new sign-in entry {} cannot be registered: {free:?}",
            self.id
        );
        let definition = self.definition_bytes(&self.plan()?.definition);
        let receipt = Receipt {
            schema: 1,
            id: self.id.clone(),
            data_root: self.data.clone(),
            definition_sha256: digest(&definition),
            runtime: None,
        };
        let (folder, name) = (self.choice_folder()?, self.receipt.file_name());
        private_record::write_private(
            folder,
            name.and_then(|name| name.to_str())
                .context("sign-in receipt name")?,
            &serde_json::to_vec(&receipt)?,
            MAX_CHOICE,
            false,
        )?;
        write_new(&self.definition, &definition)?;
        self.register_and(false)?;
        let registered = self.destination(false)?;
        ensure!(
            registered == Destination::Registered,
            "the new sign-in entry {} could not be verified: {registered:?}",
            self.id
        );
        Ok(())
    }

    /// Remove the OS entry and leave the state folder as it is.
    fn withdraw_entry(&self) -> Result<()> {
        self.unregister_owned()?;
        if self.platform == Platform::Linux {
            fs::remove_file(&self.definition)?;
            self.reload_user_manager()?;
        }
        Ok(())
    }

    fn choice_folder(&self) -> Result<&Path> {
        self.receipt.parent().context("sign-in folder missing")
    }

    fn read_choice(&self) -> Result<Option<Choice>> {
        read_choice(self.choice_folder()?, self.install_id())
    }

    fn write_choice(&self, startup: Startup) -> Result<()> {
        let folder = self.choice_folder()?;
        crate::local_ipc::prepare_root(folder)?;
        private_record::write_private(
            folder,
            CHOICE_FILE,
            &serde_json::to_vec(&Choice {
                schema: CHOICE_SCHEMA.into(),
                install_id: self.install_id().to_owned(),
                startup,
            })?,
            MAX_CHOICE,
            true,
        )
    }
}

#[cfg(all(test, windows))]
mod tests;
