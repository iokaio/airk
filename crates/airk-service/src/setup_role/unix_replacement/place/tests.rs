// SPDX-License-Identifier: Apache-2.0
//! Exercise the filesystem operations against the host's own filesystem.
use super::*;

#[cfg(target_os = "linux")]
#[test]
fn linux_replacement_renames_over_a_running_image_and_recovers_copy() -> Result<()> {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
        sync::mpsc,
        time::Duration,
    };

    let temp = airk_host::test_support::tempdir()?;
    let program = temp.path().join("program");
    fs::create_dir(&program)?;
    let installed_parent = OpenedDirectory::open(&program)?;
    let unrelated_volume = OpenedDirectory::open(Path::new("/proc"))?;
    let unrelated = require_stage_volume(&installed_parent, &unrelated_volume).unwrap_err();
    assert!(
        unrelated
            .to_string()
            .contains("mounted from another volume")
    );
    let executable = program.join("airk");
    fs::copy("/bin/cat", &executable)?;
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755))?;
    let candidate = temp.path().join("candidate");
    let expected = b"#!/bin/sh\nprintf 'new image\\n'\n";
    fs::write(&candidate, expected)?;
    fs::set_permissions(&candidate, fs::Permissions::from_mode(0o751))?;
    let inventory = InventoryFile {
        sha256: files::digest_bytes(expected),
        bytes: 31,
    };
    let mut child = Command::new(&executable)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let stdout = child
        .stdout
        .take()
        .context("old image has no stdout pipe")?;
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let exercise = (|| -> Result<()> {
        let mut input = child.stdin.take().context("old image has no stdin pipe")?;
        let exchange = |input: &mut std::process::ChildStdin, message: &str| -> Result<()> {
            writeln!(input, "{message}")?;
            assert_eq!(rx.recv_timeout(Duration::from_secs(10))??, message);
            Ok(())
        };
        exchange(&mut input, "old image ready")?;

        let parent = OpenedDirectory::open(&program)?;
        let partial = program.join(".airk-operation.incoming");
        fs::write(&partial, b"#!/bin")?;
        fs::set_permissions(&partial, fs::Permissions::from_mode(0o600))?;
        publish(
            &parent,
            OsStr::new("airk"),
            OsStr::new(".airk-operation.incoming"),
            &candidate,
            &inventory,
            true,
        )?;

        assert!(!partial.exists());
        assert_eq!(fs::read(&executable)?, expected);
        assert_eq!(
            fs::metadata(&executable)?.permissions().mode() & 0o777,
            0o751
        );
        exchange(&mut input, "old image still running")?;
        let new = Command::new(&executable).output()?;
        assert!(new.status.success());
        assert_eq!(new.stdout, b"new image\n");
        Ok(())
    })();
    let _ = child.kill();
    child.wait()?;
    reader
        .join()
        .map_err(|_| anyhow::anyhow!("old image output reader panicked"))?;
    exercise
}

#[cfg(target_os = "macos")]
#[test]
fn macos_replacement_keeps_the_printed_recovery_command_after_swap_and_failed_start() -> Result<()>
{
    use std::process::Command;

    fn tool(program: &str, args: &[&OsStr]) -> Result<Vec<u8>> {
        let output = Command::new(program).args(args).output()?;
        ensure!(
            output.status.success(),
            "{program} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(output.stdout)
    }

    fn fixture(folder: &Path, identifier: &str, attribute: &str) -> Result<()> {
        let app = folder.join(APP);
        let contents = app.join("Contents");
        let executable = contents.join("MacOS/fixture");
        fs::create_dir_all(executable.parent().context("fixture parent missing")?)?;
        let code = folder.join("fixture.c");
        fs::write(
            &code,
            format!(
                r#"
#include <stdio.h>
#include <string.h>
int main(int argc, char **argv) {{
    if (argc == 2 && strcmp(argv[1], "start") == 0) return 73;
    if (argc != 5 || strcmp(argv[1], "__airk_role") != 0 ||
        strcmp(argv[2], "setup") != 0 || strcmp(argv[3], "--operation") != 0) return 74;
    if (!fopen(argv[4], "r")) return 75;
    puts("{identifier}");
    return 0;
}}
"#
            ),
        )?;
        fs::write(
            contents.join("Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{identifier}</string>
<key>CFBundleExecutable</key><string>fixture</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>"#
            ),
        )?;
        tool(
            "/usr/bin/clang",
            &[code.as_os_str(), OsStr::new("-o"), executable.as_os_str()],
        )?;
        tool(
            "/usr/bin/codesign",
            &[OsStr::new("--sign"), OsStr::new("-"), app.as_os_str()],
        )?;
        tool(
            "/usr/bin/xattr",
            &[
                OsStr::new("-w"),
                OsStr::new("com.airk.upgrade-fixture"),
                OsStr::new(attribute),
                app.as_os_str(),
            ],
        )?;
        Ok(())
    }

    fn verify(folder: &Path, attribute: &[u8]) -> Result<()> {
        let app = folder.join(APP);
        tool(
            "/usr/bin/codesign",
            &[
                OsStr::new("--verify"),
                OsStr::new("--strict"),
                app.as_os_str(),
            ],
        )?;
        let value = tool(
            "/usr/bin/xattr",
            &[
                OsStr::new("-p"),
                OsStr::new("com.airk.upgrade-fixture"),
                app.as_os_str(),
            ],
        )?;
        assert_eq!(value, attribute);
        Ok(())
    }

    let temp = airk_host::test_support::tempdir()?;
    let program = temp.path().join("program");
    let source = temp.path().join("package");
    let stage = temp.path().join("stage");
    let payload = stage.join(PAYLOAD);
    let placement = stage.join(PLACEMENT);
    fs::create_dir_all(&payload)?;
    fs::create_dir(&placement)?;
    fixture(&program, "test.airk.original", "original")?;
    fixture(&source, "test.airk.candidate", "candidate")?;
    copy_bundle(&source.join(APP), &payload.join(APP))?;
    copy_bundle(&payload.join(APP), &placement.join(APP))?;
    verify(&payload, b"candidate\n")?;
    verify(&placement, b"candidate\n")?;
    verify(&program, b"original\n")?;

    let request = stage.join(REQUEST);
    fs::write(&request, b"original setup request fixture")?;
    let relative = "AIRK.app/Contents/MacOS/fixture";
    let original_command = recovery_command(&Pending {
        version: "1.9.1".into(),
        setup_image: payload.join(relative),
        operation: request,
        recovery_note: None,
    });

    check_swap_volume(&program, ".airk-swap-fixture")?;
    let live = OpenedDirectory::open(&program)?;
    let exchange = OpenedDirectory::open(&placement)?;
    swap_entries(&live, c"AIRK.app", &exchange, c"AIRK.app")?;
    verify(&program, b"candidate\n")?;
    verify(&placement, b"original\n")?;
    let failed_start = Command::new(program.join(relative)).arg("start").status()?;
    assert_eq!(failed_start.code(), Some(73));
    verify(&payload, b"candidate\n")?;
    assert_eq!(
        tool(
            "/bin/sh",
            &[OsStr::new("-c"), OsStr::new(&original_command)]
        )?,
        b"test.airk.candidate\n"
    );
    Ok(())
}
