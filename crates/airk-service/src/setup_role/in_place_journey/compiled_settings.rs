// SPDX-License-Identifier: Apache-2.0
//! Native test entry points for the isolated compiled Windows Setup check.
use super::*;
use std::ffi::OsString;

const ROOT: &str = "AIRK_TEST_COMPILED_SETTINGS_ROOT";

fn root() -> Result<PathBuf> {
    let root = PathBuf::from(std::env::var_os(ROOT).context("missing compiled test root")?)
        .canonicalize()?;
    let temp = std::env::temp_dir().canonicalize()?;
    ensure!(
        root != temp
            && root.starts_with(&temp)
            && root
                .file_name()
                .is_some_and(|name| name == "uninstall-discover"),
        "compiled Setup must run under the private test TEMP"
    );
    Ok(root)
}

fn image(root: &Path, path: PathBuf) -> Result<PathBuf> {
    let path = path.canonicalize()?;
    ensure!(
        path.starts_with(root),
        "test image escaped the compiled Setup fixture"
    );
    Ok(PathBuf::from(display_path(&path)))
}

fn scope() -> Result<(PathBuf, FixtureScope)> {
    let root = root()?;
    let launched = image(
        &root,
        PathBuf::from(
            std::env::var_os("AIRK_TEST_COMPILED_SETTINGS_IMAGE").context("missing test image")?,
        ),
    )?;
    let root = PathBuf::from(display_path(&root));
    let template = fixture(false)?;
    let scope = scoped_pointer(
        &root.join("install-pointer/current.json"),
        template.original.record.signing,
        launched,
    );
    PLATFORM.with_borrow(|platform| {
        let platform = platform.as_ref().unwrap();
        platform.version.set("1.9.202");
        platform.account.replace(Some(root.join("private")));
    });
    Ok((root, scope))
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "run by the isolated compiled Windows Setup check"]
async fn call_role() -> Result<()> {
    let args = std::env::var("AIRK_TEST_COMPILED_SETTINGS_ARGS")?
        .split('\u{1}')
        .map(OsString::from)
        .collect::<Vec<_>>();
    let (root, _scope) = scope()?;
    let (request, fixture_root) = super::super::parse_arguments(&args)?;
    ensure!(
        fixture_root.is_none(),
        "the bridge owns the private installation"
    );
    if let Ok(stage) = std::env::var("AIRK_TEST_COMPILED_SETTINGS_STOP") {
        ensure!(stage == "settings-before-archive", "unexpected test stop");
        PLATFORM
            .with_borrow(|platform| platform.as_ref().unwrap().exit_after_interruption.set(true));
        arm_interruption("settings-before-archive");
    }
    if request.mode == SetupMode::ConfirmReview
        && std::env::var_os("AIRK_TEST_COMPILED_SETTINGS_VANISH").is_some()
    {
        let installed =
            files::read_installation()?.context("missing fixture installation for review race")?;
        let state = Path::new(&installed.record.locations.state);
        fs::rename(
            state.join("service-1.4.sqlite3"),
            root.join("missing-after-review.sqlite3"),
        )?;
    }
    let result = run(request).await;
    use std::io::Write;
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("native.log"))?;
    let mode = args
        .first()
        .context("missing Setup mode")?
        .to_string_lossy();
    match &result {
        Ok(()) => writeln!(log, "{mode}: finished")?,
        Err(error) => writeln!(log, "{mode}: {error:#}")?,
    }
    std::process::exit(if result.is_ok() { 0 } else { 96 });
}

#[test]
#[ignore = "run by the isolated compiled Windows Setup check"]
fn prepare_payload() -> Result<()> {
    let root = root()?;
    let payload = root.join("payload");
    let template = fixture(false)?.original.record;
    let executable = image(&root, payload.join(&template.executables.airk.path))?;
    let bytes = fs::read(executable)?;
    let license = fs::read(payload.join("notices/LICENSE"))?;
    let scratch = tempfile::tempdir()?;
    let recipe = scratch.path().join("p");
    airk_ipc::endpoint::prepare_root(&recipe)?;
    let inventory = package(
        &recipe,
        &template,
        "1.9.202",
        &bytes,
        &[("notices/LICENSE", &license)],
    )?;
    fs::copy(
        recipe.join(&template.executables.airkctl.path),
        payload.join(&template.executables.airkctl.path),
    )?;
    fs::write(payload.join(INVENTORY_FILE), inventory)?;
    Ok(())
}

#[test]
#[ignore = "run by the isolated compiled Windows Setup check"]
fn inspect_installation() -> Result<()> {
    let (root, _scope) = scope()?;
    let installed = files::read_installation()?.context("nothing installed in the test fixture")?;
    let locations = &installed.record.locations;
    let (state, data) = (
        PathBuf::from(&locations.state),
        PathBuf::from(&locations.data),
    );
    let database = state.join("service-1.4.sqlite3");
    let action = std::env::var("AIRK_TEST_COMPILED_SETTINGS_STEP")?;
    match action.as_str() {
        "first-index" | "second-index" => {
            let source = root.join(format!("source-{action}"));
            let content = if action == "first-index" {
                "firstneedle"
            } else {
                "secondneedle"
            };
            register_real_indexed_folder(
                &state,
                &data,
                &source,
                &action,
                "note.txt",
                content.as_bytes(),
            )?;
            let kernel = airk_kernel::Kernel::open_service_collection(
                &source.canonicalize()?,
                Some(data.canonicalize()?),
                &action,
            )?;
            let found = kernel.search(&airk_core::SearchQuery {
                text: content.into(),
                path_prefix: None,
                limit: 5,
                max_bytes: 65_536,
            })?;
            ensure!(
                found.hits.len() == 1,
                "new index did not return the expected document"
            );
            println!("Compiled Setup search for {content} returned one document.");
            if action == "second-index" {
                let saved = settings_reset::previous_settings_folders(
                    &files::pointer_path()?,
                    installed.record.install_id,
                )?;
                ensure!(
                    saved.len() == 2 && saved.iter().all(|path| path.is_dir()),
                    "earlier settings and index folders were not preserved"
                );
                ensure!(
                    !files::pointer_path()?
                        .with_file_name("settings-reset.json")
                        .exists(),
                    "completed reset still has a pending record"
                );
            }
        }
        "damage" => fs::write(database, b"damaged settings")?,
        "missing" => {
            for name in [
                "service-1.4.sqlite3",
                "service-1.4.sqlite3-wal",
                "service-1.4.sqlite3-shm",
            ] {
                match fs::remove_file(state.join(name)) {
                    Ok(()) => (),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                    Err(error) => return Err(error.into()),
                }
            }
        }
        _ => bail!("unknown compiled Setup step {action}"),
    }
    Ok(())
}
