// SPDX-License-Identifier: Apache-2.0
//! Temporary files that a killed Setup left in the program folder. Their names
//! and contents repeat what a killed 1.9.203 repair left behind.
use super::*;

const SERVICE: &str = "service/is-Z3PLFFVY5I.tmp";
const UNINSTALLER: &str = "is-H3Z28UCUQB.tmp";
const ROSTER: &str = "is-0123456789.tmp";

/// The first `written` bytes of `whole`, and zeros up to its full length.
fn cut_short(whole: &[u8], written: usize) -> Vec<u8> {
    let mut bytes = whole.to_vec();
    bytes[written..].fill(0);
    bytes
}

/// What the kill left: a part of the packaged service and a whole uninstaller.
/// A kill at another moment leaves a part of the package's file list.
fn leave_own(program: &Path, package: &Path) -> Result<()> {
    let service = fs::read(package.join("service/airksvc.exe"))?;
    write(&program.join(SERVICE), &cut_short(&service, 5))?;
    write(
        &program.join(ROSTER),
        &cut_short(&fs::read(package.join(INVENTORY_FILE))?, 20),
    )?;
    write(
        &program.join(UNINSTALLER),
        &fs::read(program.join("unins000.exe"))?,
    )
}

/// Files that look similar, each with one difference that breaks the proof.
fn leave_unproven(program: &Path, package: &Path) -> Result<Vec<(PathBuf, Vec<u8>)>> {
    let service = fs::read(package.join("service/airksvc.exe"))?;
    let mut changed = cut_short(&service, 5);
    *changed.last_mut().context("empty fixture service")? = b'x';
    let files = [
        // Something else follows the part of the service.
        ("service/is-AAAAAAAAAA.tmp", changed),
        // The same bytes at another length.
        ("service/is-BBBBBBBBBB.tmp", service[..5].to_vec()),
        ("service/is-CCCCCCCCCC.tmp", Vec::new()),
        // Setup writes the service only into its own folder.
        ("is-DDDDDDDDDD.tmp", service.clone()),
        // Setup gives no file these names.
        ("service/copy.tmp", service.clone()),
        ("service/is-short.tmp", service.clone()),
        ("service/is-eeeeeeeeee.tmp", service),
    ];
    files
        .into_iter()
        .map(|(name, bytes)| {
            let path = plan::program_file(program, name);
            write(&path, &bytes)?;
            Ok((path, bytes))
        })
        .collect()
}

fn own_files_left(program: &Path) -> Vec<&'static str> {
    [SERVICE, UNINSTALLER, ROSTER]
        .into_iter()
        .filter(|name| program.join(name).exists())
        .collect()
}

#[tokio::test]
async fn an_uninstall_removes_the_temporary_files_of_a_killed_setup() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(1, OperationKind::Install))
        .await?;
    leave_own(journey.program(), journey.program())?;
    let remove = journey.operation(2, OperationKind::Uninstall);
    journey.run(&remove, SetupMode::Complete).await?;
    assert!(own_files_left(journey.program()).is_empty());
    journey.finish_removal(&remove).await?;
    let receipt = files::read_receipt(Path::new(&remove.locations.state), &remove.operation_id)?
        .context("no removal receipt")?;
    assert!(receipt.closed && receipt.failure.is_none());
    Ok(())
}

#[tokio::test]
async fn an_uninstall_names_and_keeps_each_file_that_setup_cannot_prove() -> Result<()> {
    let journey = ReinstallJourney::new()?;
    journey
        .install(&journey.operation(1, OperationKind::Install))
        .await?;
    leave_own(journey.program(), journey.program())?;
    let unproven = leave_unproven(journey.program(), journey.program())?;
    let remove = journey.operation(2, OperationKind::Uninstall);
    let error = journey.run(&remove, SetupMode::Complete).await.unwrap_err();
    let error = format!("{error:#}").replace('/', "\\");
    assert!(error.contains("removal_program_unverified"), "{error}");
    for (path, bytes) in &unproven {
        assert!(error.contains(&path.display().to_string()), "{error}");
        assert_eq!(&fs::read(path)?, bytes);
    }
    for own in [SERVICE, UNINSTALLER, ROSTER] {
        assert!(!error.contains(&own.replace('/', "\\")), "{error}");
    }
    assert!(files::read_installation()?.is_some());
    Ok(())
}

#[tokio::test]
async fn a_finished_repair_removes_what_its_killed_run_left() -> Result<()> {
    let journey = Journey::new(VERSION, OperationKind::Repair, &[], &[])?;
    let program = Path::new(&journey.operation.locations.program);
    let package = journey.request.parent().context("no package folder")?;
    journey.prepare("repair").await?;
    leave_own(program, package)?;
    let unproven = leave_unproven(program, package)?;
    // Setup starts again with the same request.
    journey.run(SetupMode::Prepare).await?;
    journey.finish().await?;
    assert!(own_files_left(program).is_empty());
    for (path, bytes) in &unproven {
        assert_eq!(&fs::read(path)?, bytes);
    }
    Ok(())
}
