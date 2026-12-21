// SPDX-License-Identifier: Apache-2.0
//! The I4 installation reader (`docs/split/contracts.md` §5.2–§5.4; split step
//! 3b.1c): the per-user install pointer, the install record it names and the
//! pair of executables the record lists. Every check fails closed. A command that
//! only asks the running service uses [`recorded`], which reads the metadata and
//! neither executable; everything else uses [`discover`]. Executable
//! signatures (§5.4.3; step 3b.1c-sig) are checked by the one implementation
//! in `airk_process::signature` against the C10 identity: Windows
//! Authenticode, macOS `codesign`, Linux digest only (documented weaker).
use airk_core::install_record::Signing;
#[cfg(test)]
use airk_core::install_record::{InstallPointer, InstallRecord, MAX_POINTER_BYTES};
pub(crate) use airk_ipc::install_reader::owned_bytes;
pub use airk_ipc::install_reader::{Discovery, Verified, read};
pub(crate) use airk_ipc::install_reader::{Recorded, RecordedDiscovery, read_recorded};
#[cfg(test)]
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The fixed per-user pointer path (§5.2): native folders, never inherited
/// `HOME`, `XDG_*` or `LOCALAPPDATA` overrides.
pub fn pointer_path() -> anyhow::Result<PathBuf> {
    #[cfg(any(test, feature = "test-support"))]
    anyhow::ensure!(
        FIXTURE_DISCOVERY.with(|factory| factory.try_borrow().is_ok_and(|value| value.is_none())),
        "native install pointer discovery refused in a CLI fixture"
    );
    #[cfg(test)]
    if let Some(fixture) = FIXTURE_POINTER.with_borrow(Clone::clone) {
        return Ok(fixture.pointer);
    }
    airk_process::user_folders::install_pointer()
}

/// The signature check of the platform this build runs on (§5.4.3; step
/// 3b.1c-sig) for the verified executables. A Windows or macOS record must
/// name the C10 identity and both images must carry it; a Linux record
/// carries no signature and rests on the record digest. There is no unsigned
/// or development acceptance here: the record's `signing` has none.
pub fn platform_signature(
    signing: &Signing,
    executables: &[&Path],
) -> Result<(), (String, String)> {
    airk_ipc::portable::verify_signature(signing, executables)
}

pub(crate) fn write_shortcut(
    installation: &Verified,
    output: &mut dyn std::io::Write,
) -> std::io::Result<()> {
    use airk_ipc::install_shortcut::{self, Observation};
    writeln!(output, "CLI: {}", installation.airkctl.display())?;
    match install_shortcut::observe(installation) {
        Ok(Observation::Selected(selected)) => {
            writeln!(
                output,
                "Shortcut: {} ({})",
                selected.alias,
                selected.launcher_path.display()
            )?;
            writeln!(
                output,
                "Use the shortcut's full path or put its directory before conflicting commands on PATH."
            )
        }
        Ok(Observation::None) => writeln!(output, "Shortcut: none"),
        Ok(Observation::NoReceipt) => writeln!(output, "Shortcut: no recorded selection"),
        Err(error) => writeln!(output, "Shortcut verification failed: {error:#}"),
    }
}

/// This user's installation by its metadata alone, for a command that only
/// asks the running service. Nothing here can become a [`Verified`].
pub(crate) fn recorded() -> RecordedDiscovery {
    #[cfg(test)]
    if let Some(fixture) = FIXTURE_POINTER.with_borrow(Clone::clone) {
        return read_recorded(&fixture.pointer);
    }
    #[cfg(any(test, feature = "test-support"))]
    if let Some(observation) =
        FIXTURE_DISCOVERY.with_borrow_mut(|factory| factory.as_mut().map(|factory| factory()))
    {
        return observation.into();
    }
    match pointer_path() {
        Ok(path) => read_recorded(&path),
        Err(error) => RecordedDiscovery::Unverified {
            code: "installation_unverified".into(),
            message: format!("{error:#}"),
        },
    }
}

/// Discover this user's installation and verify both images.
pub fn discover() -> Discovery {
    #[cfg(test)]
    if let Some(fixture) = FIXTURE_POINTER.with_borrow(Clone::clone) {
        return read(&fixture.pointer, |_, _| fixture.signature.clone());
    }
    #[cfg(any(test, feature = "test-support"))]
    if let Some(observation) =
        FIXTURE_DISCOVERY.with_borrow_mut(|factory| factory.as_mut().map(|factory| factory()))
    {
        return observation;
    }
    match pointer_path() {
        Ok(path) => read(&path, platform_signature),
        Err(error) => Discovery::Unverified {
            code: "installation_unverified".into(),
            message: format!("{error:#}"),
        },
    }
}

/// Resolve receipt compatibility from the verified installed executable pair.
#[cfg(all(test, windows))]
pub(crate) fn hook_receipt_service(
    verified: &Verified,
    control: &Path,
    executable: &Path,
    version: &str,
) -> Option<airk_core::identity::Sha256Digest> {
    if !cfg!(windows)
        || verified.record.version != version
        || executable.canonicalize().ok()? != verified.airkctl.canonicalize().ok()?
        || control.canonicalize().ok()?
            != Path::new(&verified.record.locations.state)
                .canonicalize()
                .ok()?
    {
        return None;
    }
    Some(verified.record.executables.airk.sha256)
}

#[cfg(any(test, feature = "test-support"))]
type FixtureDiscovery = Box<dyn FnMut() -> Discovery>;
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static FIXTURE_DISCOVERY: std::cell::RefCell<Option<FixtureDiscovery>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    static FIXTURE_POINTER: std::cell::RefCell<Option<FixturePointer>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
#[derive(Clone)]
struct FixturePointer {
    pointer: PathBuf,
    signature: Result<(), (String, String)>,
}

/// Every lookup sees the private installation at `pointer`, and each reader
/// makes its own checks. The fixture images carry no signature, so the caller
/// gives that check's result.
#[cfg(test)]
pub(crate) fn with_fixture_pointer<R>(
    pointer: &Path,
    signature: Result<(), (String, String)>,
    run: impl FnOnce() -> R,
) -> R {
    struct Restore(Option<FixturePointer>);
    impl Drop for Restore {
        fn drop(&mut self) {
            FIXTURE_POINTER.with_borrow_mut(|current| *current = self.0.take());
        }
    }
    let fixture = FixturePointer {
        pointer: pointer.to_owned(),
        signature,
    };
    let previous = FIXTURE_POINTER.with_borrow_mut(|current| current.replace(fixture));
    let _restore = Restore(previous);
    run()
}

/// Locate the disposable console root from its canonical portable client image.
#[cfg(all(windows, debug_assertions, feature = "test-support"))]
pub fn i4_console_fixture_root(client: &Path) -> Option<&Path> {
    let (_, relative_client) = airk_core::install_record::WINDOWS_PORTABLE_EXECUTABLES;
    client
        .ancestors()
        .find(|root| root.ends_with("i4") && client == root.join("program").join(relative_client))
}

/// Scoped in-process fixture only. No CLI flag/environment/runtime bypass exists.
#[cfg(any(test, feature = "test-support"))]
pub fn with_fixture_discovery<R>(
    factory: impl FnMut() -> Discovery + 'static,
    run: impl FnOnce() -> R,
) -> R {
    struct Restore(Option<FixtureDiscovery>);
    impl Drop for Restore {
        fn drop(&mut self) {
            FIXTURE_DISCOVERY.with_borrow_mut(|current| *current = self.0.take());
        }
    }
    let previous = FIXTURE_DISCOVERY.with_borrow_mut(|current| current.replace(Box::new(factory)));
    let _restore = Restore(previous);
    run()
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
thread_local! {
    static RUNTIME_FIXTURE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Bind child roles to this test's verified standalone control and pointer layout.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub fn with_runtime_fixture<R>(control: &Path, run: impl FnOnce() -> R) -> anyhow::Result<R> {
    struct Restore(Option<PathBuf>);
    impl Drop for Restore {
        fn drop(&mut self) {
            RUNTIME_FIXTURE.with_borrow_mut(|current| *current = self.0.take());
        }
    }

    let root = control
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| anyhow::anyhow!("missing private runtime fixture root"))?;
    let root = airk_process::user_folders::checked_runtime_fixture_root(root, control)?;
    airk_ipc::endpoint::require_existing_root(&root)?;
    airk_ipc::endpoint::require_existing_root(control)?;
    airk_ipc::endpoint::require_existing_root(&root.join("install-pointer"))?;
    let previous = RUNTIME_FIXTURE.with_borrow_mut(|current| current.replace(root));
    let _restore = Restore(previous);
    Ok(run())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(crate) fn runtime_fixture_root(control: &Path) -> anyhow::Result<PathBuf> {
    if let Some(fixture) = airk_ipc::portable_fixture::selected() {
        return airk_process::user_folders::checked_runtime_fixture_root(fixture.root(), control);
    }
    RUNTIME_FIXTURE.with_borrow(|root| {
        let root = root
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("private runtime fixture root is required"))?;
        airk_process::user_folders::checked_runtime_fixture_root(root, control)
    })
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
#[test]
fn fixture_discovery_refuses_the_native_pointer_class() {
    with_fixture_discovery(
        || Discovery::NotFound,
        || {
            assert!(matches!(discover(), Discovery::NotFound));
            assert_eq!(
                pointer_path().unwrap_err().to_string(),
                "native install pointer discovery refused in a CLI fixture"
            );
        },
    );
}
