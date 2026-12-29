// SPDX-License-Identifier: Apache-2.0
//! `airk service repair`: check the installed program files, and hand a repair
//! to AIRK's own installer.
//!
//! The installer owns every change. It reviews the installation again under the
//! setup lock, stops the service, places the files, checks health and can be
//! resumed. This module only reads. It takes a private copy of the named file,
//! checks that the copy is the installer of the installed release, and starts it.
//! It never uses the network.
use crate::contract::{ErrorLine, ExitClass};
use airk_core::{
    identity::Sha256Digest,
    install_record::{
        Signing,
        payload_inventory::{INVENTORY_FILE, MAX_INVENTORY_BYTES, PayloadInventory},
        setup_recovery::InstallationImage,
    },
};
use anyhow::{Context, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

mod custody;
mod host;
use custody::Custody;
use host::{Host, Native};

const RESULT_FILE: &str = "installer-result.json";
const MAX_RESULT_BYTES: usize = 256 * 1024;
/// The installer's exit code when setup finished and its result was not written.
const RESULT_UNDELIVERED: i32 = 13;
/// `AppName` of `installers/windows/airk-service.iss`.
const PRODUCT: &str = "AIRK Service";
/// The bounds of `scripts/package-standalone-linux.py` for one archive.
const MAX_ENTRIES: usize = 2052;
const MAX_LISTING_BYTES: usize = 2 << 20;

/// The installed release and what is wrong with it.
#[derive(Debug, Serialize)]
pub struct Review {
    pub version: String,
    pub program: String,
    /// One line for each problem. Empty: every program file is as installed.
    pub damage: Vec<String>,
    /// The released file that can place this release again.
    pub installer: String,
    #[serde(skip)]
    pub(crate) signing: Signing,
}

/// How this platform's released installer is started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Package {
    Windows,
    Linux,
    Macos,
}

impl Package {
    const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Macos
        } else {
            Self::Linux
        }
    }

    const fn suffix(self) -> &'static str {
        match self {
            Self::Windows => ".exe",
            Self::Linux => ".tar.gz",
            Self::Macos => ".dmg",
        }
    }

    /// The name `scripts/standalone-installer-contract.py` gives this installer.
    fn name(self, version: &str, target: &str) -> String {
        format!("airk-{version}-{target}-installer{}", self.suffix())
    }

    fn by_hand(self, version: &str, target: &str) -> String {
        let name = self.name(version, target);
        let steps = match self {
            Self::Windows => format!("run {name} and choose Repair"),
            Self::Linux => format!("extract {name} and run ./install.sh in the extracted folder"),
            Self::Macos => format!("open {name}, double-click Install AIRK and click Repair"),
        };
        format!("To repair it, {steps}. Download: {}", release_page(version))
    }

    /// Every run asks for a result. An approved repair asks no questions and
    /// refuses any other action; otherwise the installer shows its own review.
    fn arguments(self, approved: bool, result: &str) -> Vec<String> {
        let approval: &[&str] = match (self, approved) {
            (_, false) => &[],
            (Self::Windows, true) => &["--silent", "/AIRKAPPROVE=repair"],
            (Self::Linux | Self::Macos, true) => &["--silent", "--approve", "repair"],
        };
        let result = match self {
            Self::Windows => vec![format!("/AIRKRESULT={result}")],
            Self::Linux | Self::Macos => vec!["--result".into(), result.into()],
        };
        approval
            .iter()
            .map(|word| (*word).to_owned())
            .chain(result)
            .collect()
    }
}

fn unverified(code: &str, message: &str) -> ErrorLine {
    ErrorLine::new(ExitClass::InstallationUnverified, code, false, message)
}

fn not_started(error: &anyhow::Error) -> ErrorLine {
    ErrorLine::new(
        ExitClass::Refused,
        "repair_not_started",
        false,
        &format!("{error:#}"),
    )
}

/// Check the installed release against the inventory its setup approved.
/// Nothing is changed, and the service is not asked.
pub fn review() -> Result<Review, ErrorLine> {
    let pointer = crate::install::pointer_path()
        .map_err(|error| unverified("installation_unverified", &format!("{error:#}")))?;
    let active =
        airk_ipc::install_reader::active_owner_for_setup_review(&pointer).map_err(|error| {
            unverified(
                "setup_owner_refused",
                &format!(
                    "could not verify {}: {error:#}",
                    pointer.with_file_name("active-setup.json").display()
                ),
            )
        })?;
    if let Some(message) =
        airk_ipc::install_reader::retired_portable_refusal(&pointer, active.as_ref(), None)
    {
        return Err(unverified("portable_registration_retired", &message));
    }
    let image = airk_ipc::install_reader::read_metadata(&pointer)
        .map_err(|(code, message)| unverified(&code, &message))?
        .ok_or_else(|| {
            ErrorLine::new(
                ExitClass::ServiceMissing,
                "service_not_installed",
                false,
                "AIRK is not installed for this account. Run the AIRK installer, or set up AIRK in VS Code.",
            )
        })?;
    let record = &image.record;
    if let Some(message) =
        airk_ipc::install_reader::retired_portable_refusal(&pointer, None, Some(record))
    {
        return Err(unverified("portable_registration_retired", &message));
    }
    Ok(Review {
        damage: damage(&pointer, &image).unwrap_or_else(|error| vec![format!("{error:#}")]),
        installer: Package::current().name(&record.version, &record.target),
        version: record.version.clone(),
        program: record.locations.program.clone(),
        signing: record.signing.clone(),
    })
}

/// Every program file that is missing or changed. An error means that the
/// installation cannot say which files it should have.
fn damage(pointer: &Path, image: &InstallationImage) -> anyhow::Result<Vec<String>> {
    let approved = airk_ipc::install_reader::setup_inventory(pointer, image)?
        .context("the installation has no completed setup proof")?;
    let program = Path::new(&image.record.locations.program);
    let bytes = crate::install::owned_bytes(&program.join(INVENTORY_FILE), MAX_INVENTORY_BYTES)
        .map_err(|message| anyhow::anyhow!(message))?;
    let mut found = changed_files(program, &PayloadInventory::decode(&bytes, approved)?);
    if found.is_empty() {
        let pair = [
            &image.record.executables.airk,
            &image.record.executables.airkctl,
        ]
        .map(|executable| program.join(&executable.path));
        if let Err((_, message)) =
            crate::install::platform_signature(&image.record.signing, &[&pair[0], &pair[1]])
        {
            found.push(message);
        }
    }
    Ok(found)
}

fn changed_files(program: &Path, inventory: &PayloadInventory) -> Vec<String> {
    let mut found = Vec::new();
    for (relative, listed) in &inventory.files {
        // Inventory names are relative and use `/` on every platform.
        let path = program.join(relative.split('/').collect::<PathBuf>());
        match digest(&path) {
            Ok(observed) if observed == (listed.sha256, listed.bytes) => {}
            Ok(_) => found.push(format!("{relative} changed since installation")),
            Err(error) => {
                found.push(format!(
                    "{relative} is missing or could not be read: {error:#}"
                ));
            }
        }
    }
    found
}

pub(crate) fn digest(path: &Path) -> anyhow::Result<(Sha256Digest, u64)> {
    airk_ipc::private_record::require_regular_unlinked(path)?;
    let mut hash = Sha256::new();
    let bytes = std::io::copy(&mut std::fs::File::open(path)?, &mut hash)?;
    Ok((Sha256Digest::from_bytes(hash.finalize().into()), bytes))
}

/// Check that `installer` is the released file of the installed release, and
/// start a private copy of it. With `approved` it repairs without questions and
/// refuses any other action. Otherwise its own review asks.
///
/// `sha256` is the digest on the release page. Linux installers have no
/// signature, so it is required there. Elsewhere it is an additional check.
///
/// On Windows the installer replaces this running program, so the caller must
/// report `started` and exit at once. On Linux and macOS this waits, and only
/// this installer's own report of a completed repair is a success.
pub fn start(
    review: &Review,
    installer: &Path,
    sha256: Option<&str>,
    approved: bool,
) -> Result<Value, ErrorLine> {
    Repair {
        host: &Native,
        package: Package::current(),
        review,
        parent: &std::env::temp_dir(),
    }
    .start(installer, sha256, approved)
}

/// The release page lists each file with its digest.
pub(crate) fn release_page(version: &str) -> String {
    format!("https://github.com/iokaio/airk/releases/tag/v{version}")
}

/// How a person repairs the installed release with its own installer.
pub(crate) fn by_hand(version: &str, target: &str) -> String {
    Package::current().by_hand(version, target)
}

/// The review, and where the missing digest is.
fn digest_required(review: &Review) -> ErrorLine {
    let state = if review.damage.is_empty() {
        "Its program files are as installed.".to_owned()
    } else {
        format!(
            "Its program files need repair:\n{}",
            review.damage.join("\n")
        )
    };
    let mut line = ErrorLine::new(
        ExitClass::Refused,
        "installer_digest_required",
        false,
        &format!(
            "AIRK {} is installed in {}. {state}\nLinux installers carry no signature. Open {} and find the SHA-256 digest of {} in SHA256SUMS. Then run the command again with --sha256 <digest>.",
            review.version,
            review.program,
            release_page(&review.version),
            review.installer,
        ),
    );
    line.native = Some(json!(review));
    line
}

/// One repair. Nothing starts before every check of the private copy passed.
struct Repair<'a> {
    host: &'a dyn Host,
    package: Package,
    review: &'a Review,
    /// Where the private folder of this run is created.
    parent: &'a Path,
}

enum Started {
    /// The Windows installer runs on without this program.
    Detached(u32),
    /// The installer script ended with this exit code.
    Ended(i32),
}

/// The installer script in the opened package.
struct Opened {
    shell: &'static str,
    script: PathBuf,
}

impl Repair<'_> {
    fn start(
        &self,
        installer: &Path,
        sha256: Option<&str>,
        approved: bool,
    ) -> Result<Value, ErrorLine> {
        if self.package == Package::Linux && sha256.is_none() {
            return Err(digest_required(self.review));
        }
        #[cfg(windows)]
        custody::remove_finished(self.parent);
        let custody = self
            .admit(installer, sha256)
            .map_err(|error| not_started(&error))?;
        let folder = custody.root().to_owned();
        let result = folder.join(RESULT_FILE);
        self.start_copy(custody, &result, approved)
            .inspect_err(|_| discard(&folder))
            .map_err(|error| not_started(&error))
            .and_then(|started| match started {
                Started::Detached(process_id) => Ok(json!({
                    "started": true,
                    "finished": false,
                    "process_id": process_id,
                    "result": result.display().to_string(),
                })),
                Started::Ended(code) => self.finished(code, &folder, &result),
            })
    }

    fn start_copy(
        &self,
        custody: Custody,
        result: &Path,
        approved: bool,
    ) -> anyhow::Result<Started> {
        let arguments = self.package.arguments(approved, utf8(result)?);
        if self.package == Package::Windows {
            custody.require_unchanged()?;
            return self.host.launch(custody, &arguments).map(Started::Detached);
        }
        self.run(&custody, &arguments).map(Started::Ended)
    }

    /// The installer ended. Only its own report of this repair is a success. A
    /// document of another format, release or state says nothing about it.
    fn finished(&self, code: i32, folder: &Path, result: &Path) -> Result<Value, ErrorLine> {
        let result = crate::install::owned_bytes(result, MAX_RESULT_BYTES)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .filter(|result| {
                result["schema"] == "airk-installer-result/1"
                    && result["package_version"] == self.review.version.as_str()
                    && matches!(
                        result["state"].as_str(),
                        Some("reviewed" | "complete" | "failed")
                    )
            });
        if code == 0 && repaired(result.as_ref(), &self.review.version) {
            discard(folder);
            return Ok(json!({"started": true, "finished": true, "result": result}));
        }
        Err(refused(result.as_ref(), code, folder, &self.review.version))
    }

    /// A private copy of the named file that is proven to be the installer of
    /// the installed release.
    fn admit(&self, installer: &Path, sha256: Option<&str>) -> anyhow::Result<Custody> {
        let expected = sha256
            .map(|text| {
                text.to_ascii_lowercase()
                    .parse::<Sha256Digest>()
                    .map_err(|_| anyhow::anyhow!("--sha256 needs 64 hexadecimal digits"))
            })
            .transpose()?;
        let installer = std::path::absolute(installer)?;
        let name = &self.review.installer;
        ensure!(
            installer.file_name().and_then(|name| name.to_str()) == Some(name),
            "{} is not the installer of the installed AIRK {}. Use {name} from {}.",
            installer.display(),
            self.review.version,
            release_page(&self.review.version)
        );
        let custody = Custody::take(&installer, name, self.parent)
            .with_context(|| format!("{} cannot be used", installer.display()))?;
        let checked = || -> anyhow::Result<()> {
            ensure!(
                expected.is_none_or(|expected| expected == custody.sha256()),
                "its SHA-256 digest is {}, not the one given",
                custody.sha256()
            );
            let copy = custody.path();
            match self.package {
                Package::Windows => {
                    self.host.signature(&self.review.signing, &copy)?;
                    let (product, version) = self.host.product(&copy)?;
                    self.require_release(&product, &version)
                }
                Package::Macos => {
                    self.host.signature(&self.review.signing, &copy)?;
                    let verdict = self.host.tool(
                        "/usr/sbin/spctl",
                        &[
                            "--assess",
                            "--type",
                            "open",
                            "--context",
                            "context:primary-signature",
                            "--verbose=2",
                            utf8(&copy)?,
                        ],
                    )?;
                    ensure!(
                        verdict
                            .lines()
                            .any(|line| line.trim() == "source=Notarized Developer ID"),
                        "Apple has not notarized it"
                    );
                    Ok(())
                }
                // The digest from the release page is the whole identity.
                Package::Linux => Ok(()),
            }
        };
        if let Err(error) = checked() {
            let folder = custody.root().to_owned();
            drop(custody);
            discard(&folder);
            return Err(error.context(format!("{} was not started", installer.display())));
        }
        Ok(custody)
    }

    fn require_release(&self, product: &str, version: &str) -> anyhow::Result<()> {
        ensure!(
            product == PRODUCT && version == self.review.version,
            "it is the installer of {product} {version}, and AIRK {} is installed",
            self.review.version
        );
        Ok(())
    }

    /// Open the verified package, and await its installer in this terminal.
    fn run(&self, custody: &Custody, arguments: &[String]) -> anyhow::Result<i32> {
        let folder = custody.root().join("package");
        std::fs::create_dir(&folder)?;
        if self.package == Package::Linux {
            let opened = self.extract(custody, &folder)?;
            return self.host.run(opened.shell, &opened.script, arguments);
        }
        let target = utf8(&folder)?;
        custody.require_unchanged()?;
        self.host.tool(
            "/usr/bin/hdiutil",
            &[
                "attach",
                "-readonly",
                "-nobrowse",
                "-noautoopen",
                "-mountpoint",
                target,
                utf8(&custody.path())?,
            ],
        )?;
        let ended = self
            .mounted(&folder)
            .and_then(|opened| self.host.run(opened.shell, &opened.script, arguments));
        if let Err(error) = self.host.tool("/usr/bin/hdiutil", &["detach", target]) {
            eprintln!("The installer image is still open at {target}: {error:#}");
        }
        ended
    }

    /// The signed app in the mounted image is the installed release.
    fn mounted(&self, folder: &Path) -> anyhow::Result<Opened> {
        let app = folder.join("payload/AIRK.app");
        for (path, is_folder) in [
            (folder.join("payload"), true),
            (app.clone(), true),
            (app.join("Contents/Info.plist"), false),
            (folder.join("Install AIRK.command"), false),
        ] {
            let found = std::fs::symlink_metadata(&path)
                .with_context(|| format!("the image has no {}", path.display()))?;
            ensure!(
                found.is_dir() == is_folder && found.is_file() != is_folder,
                "the image has an unexpected {}",
                path.display()
            );
        }
        self.host.signature(&self.review.signing, &app)?;
        let version = self.host.tool(
            "/usr/libexec/PlistBuddy",
            &[
                "-c",
                "Print :CFBundleShortVersionString",
                utf8(&app.join("Contents/Info.plist"))?,
            ],
        )?;
        self.require_release(PRODUCT, version.trim())?;
        Ok(Opened {
            shell: "/bin/bash",
            script: folder.join("Install AIRK.command"),
        })
    }

    /// Extract the archive only after its whole listing was checked.
    fn extract(&self, custody: &Custody, folder: &Path) -> anyhow::Result<Opened> {
        let copy = custody.path();
        let archive = utf8(&copy)?;
        let listing = custody.private_file("entries")?;
        self.host.tool(
            "/usr/bin/tar",
            &[
                &format!("--index-file={}", utf8(&listing)?),
                "--numeric-owner",
                "--quoting-style=escape",
                "-tvzf",
                archive,
            ],
        )?;
        let listing = crate::install::owned_bytes(&listing, MAX_LISTING_BYTES)
            .map_err(|message| anyhow::anyhow!("the archive listing: {message}"))?;
        let root = self
            .review
            .installer
            .strip_suffix(self.package.suffix())
            .context("the installer has no archive name")?;
        require_entries(std::str::from_utf8(&listing)?, root)?;
        custody.require_unchanged()?;
        self.host.tool(
            "/usr/bin/tar",
            &[
                "--no-same-owner",
                "--keep-old-files",
                "-xzf",
                archive,
                "-C",
                utf8(folder)?,
            ],
        )?;
        let script = folder.join(root).join("install.sh");
        airk_ipc::private_record::require_regular_unlinked(&script)
            .context("the archive has no installer script")?;
        Ok(Opened {
            shell: "/bin/sh",
            script,
        })
    }
}

/// Every entry of `tar -tv`: a regular file below `root`, listed once, within
/// the bounds of the packaging script. One line is
/// `-rwxr-xr-x 0/0 22267 1970-01-01 00:00 <root>/install.sh`.
fn require_entries(listing: &str, root: &str) -> anyhow::Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    let mut total = 0_u64;
    for line in listing.lines() {
        let refuse = || format!("the archive has an unexpected entry: {line}");
        let mut rest = line;
        let mut fields = [""; 5];
        for field in &mut fields {
            (*field, rest) = rest
                .trim_start_matches(' ')
                .split_once(' ')
                .with_context(refuse)?;
        }
        let name = rest
            .strip_prefix(root)
            .and_then(|name| name.strip_prefix('/'))
            .with_context(refuse)?;
        ensure!(
            fields[0].starts_with('-')
                && !name.contains('\\')
                && name.split('/').all(|part| !matches!(part, "" | "." | ".."))
                && seen.insert(name),
            refuse()
        );
        total = fields[2]
            .parse::<u64>()
            .ok()
            .and_then(|bytes| total.checked_add(bytes))
            .with_context(refuse)?;
        ensure!(
            seen.len() <= MAX_ENTRIES && total <= custody::MAX_INSTALLER_BYTES,
            "the archive is larger than an AIRK installer"
        );
    }
    ensure!(
        seen.contains("install.sh"),
        "the archive has no installer script"
    );
    Ok(())
}

fn utf8(path: &Path) -> anyhow::Result<&str> {
    path.to_str()
        .with_context(|| format!("{} is not UTF-8", path.display()))
}

/// Remove this run's own private folder. An image that is still mounted there
/// is read-only and stays.
fn discard(folder: &Path) {
    let _ = std::fs::remove_dir_all(folder);
}

/// The installer itself says that it repaired this release. `finished` checked
/// the format and the release of the document.
fn repaired(result: Option<&Value>, version: &str) -> bool {
    result.is_some_and(|result| {
        result["state"] == "complete"
            && result["action"] == "repair"
            && result["installed"]["version"] == version
    })
}

/// The installer ran and did not report this repair. Its own message says how
/// to go on.
fn refused(result: Option<&Value>, code: i32, folder: &Path, version: &str) -> ErrorLine {
    let text = |name: &str| result.and_then(|result| result[name].as_str());
    let unknown = result.is_none() && matches!(code, 0 | RESULT_UNDELIVERED);
    let message = match (text("state"), text("action")) {
        (Some("failed"), _) if code != 0 && text("message").is_some() => {
            text("message").unwrap_or_default().to_owned()
        }
        (Some("reviewed"), Some("reuse"))
            if code == 0
                && result.is_some_and(|result| result["installed"]["version"] == version) =>
        {
            "The installer found the installed AIRK complete and healthy. It repaired nothing."
                .into()
        }
        (Some("reviewed"), Some(action @ ("install" | "upgrade" | "replace" | "resume"))) => {
            format!("This installer offers {action}, not repair. Run it yourself to review that.")
        }
        (None, _) if unknown => {
            "The installer finished, but its result is missing or cannot be used. Run airk service status to see the installed AIRK."
                .into()
        }
        _ => "The installer did not finish the repair. Its output above says why.".into(),
    };
    let mut line = ErrorLine::new(
        if unknown {
            ExitClass::OutcomeUnknown
        } else {
            ExitClass::Refused
        },
        "repair_failed",
        false,
        &format!(
            "{message}\nThe installer's files are kept in {}.",
            folder.display()
        ),
    );
    line.native = result.cloned();
    line
}

#[cfg(test)]
mod tests;
