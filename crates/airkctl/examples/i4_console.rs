// SPDX-License-Identifier: Apache-2.0
//! Run the regular CLI and its attested owner inside a disposable debug I4 installation.
#[cfg(all(windows, debug_assertions))]
fn main() -> anyhow::Result<std::process::ExitCode> {
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(run)?
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

#[cfg(all(windows, debug_assertions))]
fn run() -> anyhow::Result<std::process::ExitCode> {
    use airkctl::install::{Discovery, read, with_fixture_discovery};
    use anyhow::{Context, ensure};
    use std::path::Path;

    let exe = std::env::current_exe()?.canonicalize()?;
    let root = exe
        .parent()
        .and_then(Path::parent)
        .context("expected the installed I4 client")?;
    ensure!(
        root.starts_with(std::env::temp_dir().canonicalize()?) && root.ends_with("i4"),
        "the console fixture requires a disposable I4 installation under the test TEMP"
    );
    let root = airk_process::user_folders::select_i4_fixture_root(root, |root| {
        let pointer = root.join("install-pointer/current.json");
        let Discovery::Verified(pair) = read(&pointer, |signing, images| {
            airk_ipc::install_reader::verify_i4_fixture_images(root, signing, images)
                .map_err(|err| ("installation_unverified".into(), err.to_string()))
        }) else {
            anyhow::bail!("invalid I4 runtime pair")
        };
        ensure!(
            pair.airkctl.canonicalize()? == exe
                && Path::new(&pair.record.locations.state).canonicalize()?
                    == root.join("state").canonicalize()?,
            "client and scope must belong to this installation"
        );
        Ok(root.to_owned())
    })?;
    with_fixture_discovery(
        move || {
            read(
                &root.join("install-pointer/current.json"),
                |signing, images| {
                    airk_ipc::install_reader::verify_i4_fixture_images(&root, signing, images)
                        .map_err(|err| ("installation_unverified".into(), err.to_string()))
                },
            )
        },
        || -> anyhow::Result<std::process::ExitCode> {
            airkctl::bind_i4_console_fixture_vendor()?;
            let mut io = airkctl::cli::Io {
                stdin: &mut std::io::stdin(),
                stdout: &mut std::io::stdout().lock(),
                stderr: &mut std::io::stderr().lock(),
                read_attempt: None,
                full_responses: false,
                window: None,
            };
            Ok(std::process::ExitCode::from(airkctl::cli::run(
                std::env::args_os().collect(),
                &mut io,
            )))
        },
    )
}

#[cfg(not(all(windows, debug_assertions)))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}
