// SPDX-License-Identifier: Apache-2.0
use super::*;

fn linux_review() -> Review {
    Review {
        version: "1.10.0".into(),
        program: "/home/user/.local/lib/airk-service".into(),
        damage: Vec::new(),
        installer: "airk-1.10.0-x86_64-unknown-linux-gnu-installer.tar.gz".into(),
        signing: Signing::Linux {
            signed: false,
            integrity: "sha256_owner_record".into(),
        },
    }
}

#[test]
fn a_repair_names_the_released_installer_of_its_platform() {
    for (package, target, expected) in [
        (
            Package::Windows,
            "x86_64-pc-windows-msvc",
            "airk-1.10.0-x86_64-pc-windows-msvc-installer.exe",
        ),
        (
            Package::Linux,
            "x86_64-unknown-linux-gnu",
            "airk-1.10.0-x86_64-unknown-linux-gnu-installer.tar.gz",
        ),
        (
            Package::Macos,
            "aarch64-apple-darwin",
            "airk-1.10.0-aarch64-apple-darwin-installer.dmg",
        ),
    ] {
        assert_eq!(package.name("1.10.0", target), expected);
    }
}

#[test]
fn every_repair_asks_for_a_result_and_an_approved_one_can_only_repair() {
    let result = r"C:\Temp\airk repair\installer-result.json";
    let expected = r"/AIRKRESULT=C:\Temp\airk repair\installer-result.json";
    assert_eq!(
        Package::Windows.arguments(true, result),
        ["--silent", "/AIRKAPPROVE=repair", expected]
    );
    assert_eq!(Package::Windows.arguments(false, result), [expected]);
    for package in [Package::Linux, Package::Macos] {
        assert_eq!(
            package.arguments(true, "/tmp/airk-repair-1/installer-result.json"),
            [
                "--silent",
                "--approve",
                "repair",
                "--result",
                "/tmp/airk-repair-1/installer-result.json"
            ]
        );
        assert_eq!(package.arguments(false, "/r"), ["--result", "/r"]);
    }
}

#[test]
fn each_damaged_file_is_named_and_intact_files_are_not() {
    let program = tempfile::tempdir().unwrap();
    let files = [
        ("bin/airk", "client"),
        ("service/airksvc", "service"),
        ("share/help/index.html", "help"),
    ];
    let mut listed = serde_json::Map::new();
    for (name, text) in files {
        let path = program.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        let digest = Sha256Digest::from_bytes(Sha256::digest(text).into());
        listed.insert(name.into(), json!({"sha256": digest, "bytes": text.len()}));
    }
    let document = json!({
        "schema": "airk-service-payload/1", "version": "1.10.0", "channel": "stable",
        "target": "x86_64-unknown-linux-gnu",
        "executables": {"airk": "service/airksvc", "airkctl": "bin/airk"},
        "files": listed,
        "admin_assets": {
            "inventory_sha256": Sha256Digest::from_bytes([1; 32]),
            "bundle_sha256": Sha256Digest::from_bytes([2; 32]),
        },
        "signing": null,
    });
    let bytes = serde_json::to_vec(&document).unwrap();
    let inventory = PayloadInventory::decode(
        &bytes,
        Sha256Digest::from_bytes(Sha256::digest(&bytes).into()),
    )
    .unwrap();
    assert!(changed_files(program.path(), &inventory).is_empty());

    std::fs::write(program.path().join("bin/airk"), "CLIENT").unwrap();
    std::fs::remove_file(program.path().join("share/help/index.html")).unwrap();
    let found = changed_files(program.path(), &inventory);
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[0], "bin/airk changed since installation");
    assert!(
        found[1].starts_with("share/help/index.html is missing"),
        "{found:?}"
    );
}

/// Package bytes of the fixtures. No fixture is a real installer.
const PACKAGE: &[u8] = b"an AIRK installer";
const REPAIRED: &str = r#"{"schema":"airk-installer-result/1","state":"complete","action":"repair","package_version":"1.10.0","installed":{"version":"1.10.0"},"summary":"AIRK 1.10.0 was repaired. Your indexes and settings were kept.\\r\\n"}"#;

/// The operating system of one case. It records what it is asked, in order.
struct Fake {
    asked: std::cell::RefCell<Vec<String>>,
    unsigned: Option<&'static str>,
    product: (&'static str, &'static str),
    spctl: &'static str,
    app_version: &'static str,
    /// Replaces one listing line, or adds one.
    entry: Option<&'static str>,
    /// Entries that the mounted image lacks.
    missing: Option<&'static str>,
    /// Tries to change the private copy after this step.
    change_after: Option<&'static str>,
    result: Option<&'static str>,
    code: i32,
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            asked: Default::default(),
            unsigned: None,
            product: ("AIRK Service", "1.10.0"),
            spctl: "copy.dmg: accepted\nsource=Notarized Developer ID\n",
            app_version: "1.10.0\n",
            entry: None,
            missing: None,
            change_after: None,
            result: Some(REPAIRED),
            code: 0,
        }
    }
}

impl Fake {
    fn asked(&self, step: &str) {
        self.asked.borrow_mut().push(step.into());
    }

    fn started(&self) -> bool {
        self.asked.borrow().iter().any(|step| step == "start")
    }

    /// Windows refuses this write, because the copy is held open.
    fn change(&self, step: &str, copy: &Path) {
        if self.change_after == Some(step) {
            let changed = std::fs::write(copy, b"something else");
            assert_eq!(changed.is_ok(), cfg!(unix), "{changed:?}");
        }
    }

    fn installer_ends(&self, arguments: &[String]) {
        self.asked("start");
        let result = arguments.last().unwrap();
        let result = result.strip_prefix("/AIRKRESULT=").unwrap_or(result);
        if let Some(text) = self.result {
            write_private(Path::new(result), text.as_bytes());
        }
    }
}

/// `owned_bytes` reads only files of this user, as the installer writes them.
fn write_private(path: &Path, bytes: &[u8]) {
    let folder = airk_process::directory::OpenedDirectory::open(path.parent().unwrap()).unwrap();
    let mut file =
        airk_ipc::endpoint::create_private_file_at(&folder, path.file_name().unwrap()).unwrap();
    std::io::Write::write_all(&mut file, bytes).unwrap();
}

impl Host for Fake {
    fn signature(&self, _: &Signing, file: &Path) -> anyhow::Result<()> {
        let app = file.extension().is_some_and(|suffix| suffix == "app");
        let step = if app { "app signature" } else { "signature" };
        self.asked(step);
        ensure!(self.unsigned != Some(step), "signature_unverified: {step}");
        if !app {
            assert_eq!(std::fs::read(file)?, PACKAGE);
            self.change(step, file);
        }
        Ok(())
    }

    fn product(&self, _: &Path) -> anyhow::Result<(String, String)> {
        self.asked("product");
        Ok((self.product.0.into(), self.product.1.into()))
    }

    fn tool(&self, program: &str, arguments: &[&str]) -> anyhow::Result<String> {
        let name = program.rsplit('/').next().unwrap();
        assert!(program.starts_with("/usr/"), "{program}");
        match (name, arguments[0]) {
            ("spctl", _) => {
                self.asked("notarization");
                ensure!(!self.spctl.is_empty(), "{program} failed: rejected");
                return Ok(self.spctl.into());
            }
            ("hdiutil", "attach") => {
                self.asked("mount");
                assert!(arguments.contains(&"-readonly"));
                let folder = Path::new(arguments[5]);
                for file in [
                    "Install AIRK.command",
                    "payload/AIRK.app/Contents/Info.plist",
                ] {
                    if self.missing != Some(file) {
                        let path = folder.join(file);
                        std::fs::create_dir_all(path.parent().unwrap())?;
                        std::fs::write(path, "x")?;
                    }
                }
            }
            ("hdiutil", "detach") => self.asked("unmount"),
            ("PlistBuddy", _) => return Ok(self.app_version.into()),
            ("tar", first) if first.starts_with("--index-file=") => {
                self.asked("listing");
                let root = "airk-1.10.0-x86_64-unknown-linux-gnu-installer";
                let mut text = format!(
                    "-rwxr-xr-x 0/0           22267 1970-01-01 00:00 {root}/install.sh\n\
                     -rw-r--r-- 0/0              12 1970-01-01 00:00 {root}/payload/notices/A B.txt\n"
                );
                if let Some(entry) = self.entry {
                    text.push_str(entry);
                }
                // `tar` fills the private file that is already there.
                let listing = Path::new(first.strip_prefix("--index-file=").unwrap());
                assert_eq!(std::fs::read(listing)?, b"");
                std::fs::write(listing, text)?;
                self.change("listing", Path::new(arguments[4]));
            }
            ("tar", _) => {
                self.asked("extract");
                let root =
                    Path::new(arguments[5]).join("airk-1.10.0-x86_64-unknown-linux-gnu-installer");
                std::fs::create_dir(&root)?;
                std::fs::write(root.join("install.sh"), "x")?;
            }
            other => panic!("{other:?}"),
        }
        Ok(String::new())
    }

    fn run(&self, _: &str, script: &Path, arguments: &[String]) -> anyhow::Result<i32> {
        assert!(script.is_file());
        self.installer_ends(arguments);
        Ok(self.code)
    }

    fn launch(&self, custody: Custody, arguments: &[String]) -> anyhow::Result<u32> {
        assert_eq!(std::fs::read(custody.path())?, PACKAGE);
        self.installer_ends(arguments);
        Ok(7)
    }
}

fn released(package: Package) -> Review {
    let target = match package {
        Package::Windows => "x86_64-pc-windows-msvc",
        Package::Linux => "x86_64-unknown-linux-gnu",
        Package::Macos => "aarch64-apple-darwin",
    };
    Review {
        installer: package.name("1.10.0", target),
        ..linux_review()
    }
}

struct Case {
    outcome: Result<Value, ErrorLine>,
    host: Fake,
    /// Names that the run left in its parent folder.
    left: Vec<String>,
}

/// Run one repair with the file named as `released` says, in private folders.
fn repair(package: Package, host: Fake, name: Option<&str>, sha256: Option<&str>) -> Case {
    let downloads = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let review = released(package);
    let installer = downloads.path().join(name.unwrap_or(&review.installer));
    std::fs::write(&installer, PACKAGE).unwrap();
    let outcome = Repair {
        host: &host,
        package,
        review: &review,
        parent: parent.path(),
    }
    .start(&installer, sha256, true);
    assert_eq!(std::fs::read(&installer).unwrap(), PACKAGE);
    let left = std::fs::read_dir(parent.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    Case {
        outcome,
        host,
        left,
    }
}

fn digest_text() -> String {
    Sha256Digest::from_bytes(Sha256::digest(PACKAGE).into()).to_string()
}

#[test]
fn a_verified_installer_of_the_installed_release_is_started() {
    let digest = digest_text();
    for (package, sha256, expected) in [
        (
            Package::Windows,
            None,
            &["signature", "product", "start"][..],
        ),
        (
            Package::Windows,
            Some(digest.to_uppercase()),
            &["signature", "product", "start"],
        ),
        (
            Package::Macos,
            None,
            &[
                "signature",
                "notarization",
                "mount",
                "app signature",
                "start",
                "unmount",
            ],
        ),
        (
            Package::Linux,
            Some(digest),
            &["listing", "extract", "start"],
        ),
    ] {
        let case = repair(package, Fake::default(), None, sha256.as_deref());
        let answer = case.outcome.unwrap();
        assert_eq!(*case.host.asked.borrow(), expected);
        assert_eq!(answer["started"], true);
        if package == Package::Windows {
            // The installer still runs, so nothing more is known.
            assert_eq!(answer["finished"], false);
            assert_eq!(answer["process_id"], 7);
            assert_eq!(case.left.len(), 1);
        } else {
            assert_eq!(answer["finished"], true);
            assert_eq!(answer["result"]["action"], "repair");
            assert!(case.left.is_empty(), "{:?}", case.left);
        }
    }
}

/// Name, platform, host, given file name, given digest and expected message.
type Unproven<'a> = (
    &'a str,
    Package,
    Fake,
    Option<&'a str>,
    Option<&'a str>,
    &'a str,
);

#[test]
fn an_unproven_installer_is_never_started() {
    use Package::{Linux, Macos, Windows};
    let digest = digest_text();
    let other = "0".repeat(64);
    let root = "airk-1.10.0-x86_64-unknown-linux-gnu-installer";
    let fake = Fake::default;
    let cases: Vec<Unproven> = vec![
        (
            "another file name",
            Windows,
            fake(),
            Some("airk-1.10.1-x86_64-pc-windows-msvc-installer.exe"),
            None,
            "Use airk-1.10.0-x86_64-pc-windows-msvc-installer.exe from https://",
        ),
        (
            "an extension",
            Linux,
            fake(),
            Some("airk-1.10.0-linux-x64.vsix"),
            Some(&digest),
            "Use airk-1.10.0-x86_64-unknown-linux-gnu-installer.tar.gz",
        ),
        (
            "an unsigned file",
            Windows,
            Fake {
                unsigned: Some("signature"),
                ..fake()
            },
            None,
            None,
            "signature_unverified",
        ),
        (
            "a renamed installer of another release",
            Windows,
            Fake {
                product: ("AIRK Service", "1.10.1"),
                ..fake()
            },
            None,
            None,
            "it is the installer of AIRK Service 1.10.1",
        ),
        (
            "another signed product",
            Windows,
            Fake {
                product: ("AIRK Tools", "1.10.0"),
                ..fake()
            },
            None,
            None,
            "it is the installer of AIRK Tools",
        ),
        (
            "another digest on Windows",
            Windows,
            fake(),
            None,
            Some(&other),
            "not the one given",
        ),
        (
            "an unsigned image",
            Macos,
            Fake {
                unsigned: Some("signature"),
                ..fake()
            },
            None,
            None,
            "signature_unverified",
        ),
        (
            "a rejected image",
            Macos,
            Fake {
                spctl: "",
                ..fake()
            },
            None,
            None,
            "rejected",
        ),
        (
            "an accepted image without notarization",
            Macos,
            Fake {
                spctl: "copy.dmg: accepted\nsource=Developer ID\n",
                ..fake()
            },
            None,
            None,
            "not notarized",
        ),
        (
            "an app of another signer",
            Macos,
            Fake {
                unsigned: Some("app signature"),
                ..fake()
            },
            None,
            None,
            "signature_unverified",
        ),
        (
            "an app of another release",
            Macos,
            Fake {
                app_version: "1.10.1\n",
                ..fake()
            },
            None,
            None,
            "it is the installer of AIRK Service 1.10.1",
        ),
        (
            "an image without its installer",
            Macos,
            Fake {
                missing: Some("Install AIRK.command"),
                ..fake()
            },
            None,
            None,
            "Install AIRK.command",
        ),
        (
            "another digest",
            Linux,
            fake(),
            None,
            Some(&other),
            "not the one given",
        ),
        (
            "a malformed digest",
            Linux,
            fake(),
            None,
            Some("abc"),
            "64 hexadecimal digits",
        ),
        (
            "a link in the archive",
            Linux,
            Fake {
                entry: Some(
                    "lrwxrwxrwx 0/0 0 1970-01-01 00:00 airk-1.10.0-x86_64-unknown-linux-gnu-installer/x -> /etc\n",
                ),
                ..fake()
            },
            None,
            Some(&digest),
            "unexpected entry",
        ),
        (
            "an entry outside the package",
            Linux,
            Fake {
                entry: Some("-rw-r--r-- 0/0 1 1970-01-01 00:00 elsewhere/x\n"),
                ..fake()
            },
            None,
            Some(&digest),
            "unexpected entry",
        ),
    ];
    for (name, package, host, file, sha256, expected) in cases {
        let case = repair(package, host, file, sha256);
        let line = case.outcome.expect_err(name);
        assert_eq!(line.code, "repair_not_started", "{name}");
        assert!(line.message.contains(expected), "{name}: {}", line.message);
        assert!(!case.host.started(), "{name}");
        assert!(case.left.is_empty(), "{name}: {:?}", case.left);
        let asked = case.host.asked.borrow();
        assert_eq!(
            asked.iter().filter(|step| *step == "mount").count(),
            asked.iter().filter(|step| *step == "unmount").count(),
            "{name}"
        );
        assert!(!asked.iter().any(|step| step == "extract"), "{name}");
    }
    let entry = |name: &str| format!("-rw-r--r-- 0/0 1 1970-01-01 00:00 {name}\n");
    let script = entry(&format!("{root}/install.sh"));
    require_entries(&script, root).unwrap();
    for listing in [
        String::new(),
        entry(&format!("{root}/payload.sha256")),
        script.clone() + &script,
        script.clone() + &entry(&format!("{root}/../x")),
        script.clone() + &entry(&format!("{root}//x")),
        script.clone() + &entry(&format!("{root}/a\\nb")),
        script.clone() + &format!("-rw-r--r-- 0/0 {} 1970-01-01 00:00 {root}/x\n", 5_u64 << 30),
        script.clone() + "not a listing\n",
        script
            + &(0..MAX_ENTRIES)
                .map(|at| entry(&format!("{root}/{at}")))
                .collect::<String>(),
    ] {
        assert!(require_entries(&listing, root).is_err(), "{listing:.300}");
    }
}

/// A change between the check and the start: Unix finds it, and Windows does
/// not permit it.
#[test]
fn the_checked_copy_cannot_change_before_it_starts() {
    for (package, step, sha256) in [
        (Package::Windows, "signature", None),
        (Package::Macos, "signature", None),
        (Package::Linux, "listing", Some(digest_text())),
    ] {
        let host = Fake {
            change_after: Some(step),
            ..Fake::default()
        };
        let case = repair(package, host, None, sha256.as_deref());
        assert_eq!(case.outcome.is_ok(), cfg!(windows), "{:?}", case.outcome);
        assert_eq!(case.host.started(), cfg!(windows));
        if let Err(line) = case.outcome {
            assert!(line.message.contains("changed before"), "{}", line.message);
        }
    }
}

#[test]
fn a_linked_or_missing_installer_is_refused() {
    let downloads = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let review = released(Package::Windows);
    let host = Fake::default();
    let named = downloads.path().join(&review.installer);
    let start = || {
        Repair {
            host: &host,
            package: Package::Windows,
            review: &review,
            parent: parent.path(),
        }
        .start(&named, None, true)
    };
    start().expect_err("a missing file");
    let original = downloads.path().join("original");
    std::fs::write(&original, PACKAGE).unwrap();
    std::fs::hard_link(&original, &named).unwrap();
    start().expect_err("a second name of another file");
    std::fs::remove_file(&named).unwrap();
    std::fs::write(&named, b"").unwrap();
    start().expect_err("an empty file");
    assert!(host.asked.borrow().is_empty());
    assert_eq!(std::fs::read_dir(parent.path()).unwrap().count(), 0);
}

/// The copy of an earlier Windows repair goes when a later one starts. One whose
/// installer is still in use stays, and so does a folder with something else.
#[cfg(windows)]
#[test]
fn a_later_repair_removes_only_finished_copies() {
    let downloads = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let review = released(Package::Windows);
    let installer = downloads.path().join(&review.installer);
    std::fs::write(&installer, PACKAGE).unwrap();
    let start = || {
        let answer = Repair {
            host: &Fake::default(),
            package: Package::Windows,
            review: &review,
            parent: parent.path(),
        }
        .start(&installer, None, true)
        .unwrap();
        let result = PathBuf::from(answer["result"].as_str().unwrap());
        result.parent().unwrap().to_owned()
    };
    let finished = start();
    let running = {
        let next = start();
        assert!(!finished.exists() && next.join(&review.installer).is_file());
        next
    };
    // A real program in place of the installer. It waits for its input.
    let image = running.join(&review.installer);
    let shell = airk_process::bounded_command::windows_tool("cmd.exe").unwrap();
    std::fs::write(&image, std::fs::read(shell).unwrap()).unwrap();
    let mut program = std::process::Command::new(&image)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let other = start();
    std::fs::write(other.join("notes.txt"), "mine").unwrap();
    let unrelated = parent.path().join("airk-repair-notes");
    std::fs::create_dir(&unrelated).unwrap();
    let last = start();
    for kept in [&running, &other, &last] {
        assert!(kept.join(&review.installer).is_file(), "{}", kept.display());
        assert!(kept.join(RESULT_FILE).is_file(), "{}", kept.display());
    }
    assert!(unrelated.is_dir());
    program.kill().unwrap();
    program.wait().unwrap();
    start();
    assert!(!running.exists() && !last.exists() && other.exists());
}

/// Another user could exchange a name in this path before a tool opens it.
#[cfg(unix)]
#[test]
fn a_parent_that_others_can_change_is_refused_before_the_copy() {
    use std::os::unix::fs::PermissionsExt;
    let downloads = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let parent = shared.path().join("temporary");
    std::fs::create_dir(&parent).unwrap();
    let mode = |mode| std::fs::set_permissions(shared.path(), PermissionsExt::from_mode(mode));
    let review = released(Package::Linux);
    let installer = downloads.path().join(&review.installer);
    std::fs::write(&installer, PACKAGE).unwrap();
    let host = Fake::default();
    let start = || {
        Repair {
            host: &host,
            package: Package::Linux,
            review: &review,
            parent: &parent,
        }
        .start(&installer, Some(&digest_text()), true)
    };
    mode(0o777).unwrap();
    let refused = start().unwrap_err();
    assert_eq!(refused.code, "repair_not_started");
    assert!(host.asked.borrow().is_empty());
    assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 0);
    mode(0o700).unwrap();
    start().unwrap();
}

#[test]
fn a_linux_repair_without_a_digest_prints_the_review_and_where_the_digest_is() {
    let case = repair(Package::Linux, Fake::default(), None, None);
    let line = case.outcome.unwrap_err();
    assert_eq!(line.code, "installer_digest_required");
    for expected in [
        "AIRK 1.10.0 is installed in /home/user/.local/lib/airk-service.",
        "https://github.com/iokaio/airk/releases/tag/v1.10.0",
        "airk-1.10.0-x86_64-unknown-linux-gnu-installer.tar.gz",
        "SHA256SUMS",
        "--sha256 <digest>",
    ] {
        assert!(line.message.contains(expected), "{}", line.message);
    }
    assert_eq!(line.native.unwrap()["version"], "1.10.0");
    assert!(case.host.asked.borrow().is_empty() && case.left.is_empty());
}

#[test]
fn only_the_installers_report_of_this_repair_is_a_success() {
    const OTHER_VERSION: &str = r#"{"schema":"airk-installer-result/1","state":"complete","action":"repair","package_version":"1.10.1","installed":{"version":"1.10.1"}}"#;
    const REUSED: &str = r#"{"schema":"airk-installer-result/1","state":"reviewed","action":"reuse","package_version":"1.10.0","installed":{"version":"1.10.0"}}"#;
    const REUSED_OTHER: &str = r#"{"schema":"airk-installer-result/1","state":"reviewed","action":"reuse","package_version":"1.10.1","installed":{"version":"1.10.1"}}"#;
    const REUSED_OLDER: &str = r#"{"schema":"airk-installer-result/1","state":"reviewed","action":"reuse","package_version":"1.10.0","installed":{"version":"1.9.0"}}"#;
    const NO_STATE: &str = r#"{"schema":"airk-installer-result/1","action":"reuse","package_version":"1.10.0","message":"All is well."}"#;
    const OTHER_FORMAT: &str = r#"{"schema":"airk-installer-result/2","state":"failed","package_version":"1.10.0","message":"All is well."}"#;
    const OFFERED: &str = r#"{"schema":"airk-installer-result/1","state":"reviewed","action":"upgrade","package_version":"1.10.0"}"#;
    const FAILED: &str = r#"{"schema":"airk-installer-result/1","state":"failed","package_version":"1.10.0","code":"installation_in_progress","message":"Another AIRK setup is running."}"#;
    for (code, result, class, message) in [
        (0, None, ExitClass::OutcomeUnknown, "its result is missing"),
        (13, None, ExitClass::OutcomeUnknown, "its result is missing"),
        (
            0,
            Some("{"),
            ExitClass::OutcomeUnknown,
            "its result is missing",
        ),
        (
            0,
            Some(OTHER_VERSION),
            ExitClass::OutcomeUnknown,
            "cannot be used",
        ),
        (
            0,
            Some(REUSED_OTHER),
            ExitClass::OutcomeUnknown,
            "cannot be used",
        ),
        (
            0,
            Some(NO_STATE),
            ExitClass::OutcomeUnknown,
            "cannot be used",
        ),
        (1, Some(OTHER_FORMAT), ExitClass::Refused, "did not finish"),
        (0, Some(REUSED_OLDER), ExitClass::Refused, "did not finish"),
        (1, Some(REUSED), ExitClass::Refused, "did not finish"),
        (0, Some(FAILED), ExitClass::Refused, "did not finish"),
        (0, Some(REUSED), ExitClass::Refused, "It repaired nothing."),
        (
            1,
            Some(OFFERED),
            ExitClass::Refused,
            "offers upgrade, not repair",
        ),
        (
            1,
            Some(FAILED),
            ExitClass::Refused,
            "Another AIRK setup is running.",
        ),
        (1, None, ExitClass::Refused, "did not finish"),
        (1, Some(REPAIRED), ExitClass::Refused, "did not finish"),
    ] {
        let host = Fake {
            result,
            code,
            ..Fake::default()
        };
        let case = repair(Package::Linux, host, None, Some(&digest_text()));
        let line = case.outcome.unwrap_err();
        assert_eq!((line.code.as_str(), line.class), ("repair_failed", class));
        assert!(line.message.contains(message), "{}", line.message);
        // The installer's files stay for its own recovery and the reader.
        assert_eq!(case.left.len(), 1);
        assert!(line.message.contains(&case.left[0]), "{}", line.message);
    }
}

/// A real signed system program: the version resource and the publisher are
/// read from the file, and neither is AIRK's.
#[cfg(windows)]
#[test]
fn a_real_program_of_another_publisher_is_not_an_airk_installer() {
    let program = airk_process::bounded_command::windows_tool("cmd.exe").unwrap();
    let (product, version) = Native.product(&program).unwrap();
    assert!(product.contains("Windows"), "{product}");
    assert!(version.starts_with("10.0."), "{version}");
    let identity = airk_process::signature::identity().unwrap();
    let signing = Signing::Windows {
        publisher: identity.windows_publisher.clone(),
        identity_eku: identity.windows_identity_eku.clone(),
    };
    Native.signature(&signing, &program).unwrap_err();
    let folder = tempfile::tempdir().unwrap();
    let text = folder.path().join("text.exe");
    std::fs::write(&text, "not a program").unwrap();
    Native.product(&text).unwrap_err();
}

/// The real tools list and extract one archive.
#[cfg(target_os = "linux")]
#[test]
fn a_real_archive_is_listed_extracted_and_run() {
    let downloads = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let review = released(Package::Linux);
    let root = review.installer.strip_suffix(".tar.gz").unwrap();
    let package = downloads.path().join(root);
    std::fs::create_dir(&package).unwrap();
    std::fs::write(
        package.join("install.sh"),
        format!("umask 077\nfor last; do :; done\nprintf '%s' '{REPAIRED}' >\"$last\"\n"),
    )
    .unwrap();
    let installer = downloads.path().join(&review.installer);
    let made = std::process::Command::new("/usr/bin/tar")
        .args(["--no-recursion", "-czf"])
        .arg(&installer)
        .arg("-C")
        .arg(downloads.path())
        .arg(format!("{root}/install.sh"))
        .status()
        .unwrap();
    assert!(made.success());
    let digest =
        Sha256Digest::from_bytes(Sha256::digest(std::fs::read(&installer).unwrap()).into());
    let answer = Repair {
        host: &Native,
        package: Package::Linux,
        review: &review,
        parent: parent.path(),
    }
    .start(&installer, Some(&digest.to_string()), true)
    .unwrap();
    assert_eq!(answer["result"]["action"], "repair");
}

#[test]
fn a_computer_without_airk_gets_the_way_to_install_it() {
    let folder = tempfile::tempdir().unwrap();
    // A computer where AIRK's installation metadata folder does not exist yet.
    let absent = crate::install::with_fixture_pointer(
        &folder.path().join("absent").join("installation.json"),
        Ok(()),
        || review().unwrap_err(),
    );
    assert_eq!(absent.code, "service_not_installed");
    assert_eq!(absent.class, ExitClass::ServiceMissing);

    // An empty owner-private installation metadata folder: create it
    // owner-only because the OS temporary folder may grant other accounts
    // access, which `active_owner_for_setup_review` refuses.
    let empty = folder.path().join("empty");
    airk_ipc::endpoint::prepare_root(&empty).unwrap();
    let line =
        crate::install::with_fixture_pointer(&empty.join("installation.json"), Ok(()), || {
            review().unwrap_err()
        });
    assert_eq!(line.code, "service_not_installed");
    assert_eq!(line.class, ExitClass::ServiceMissing);
}
