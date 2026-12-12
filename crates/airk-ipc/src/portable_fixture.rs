// SPDX-License-Identifier: Apache-2.0
//! Admission for signed, disposable Windows I4 portable journeys.
use crate::{endpoint, private_record};
use airk_core::install_record::{
    InstallRecord, Installer, Locations, OperationKind, SetupOperation,
    WINDOWS_PORTABLE_EXECUTABLES,
    setup_recovery::active::{ActiveSetup, Target},
};
use airk_process::{
    directory::{OpenedDirectory, identity},
    signature::{self, Claim},
    user_folders,
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs::File,
    path::{Path, PathBuf},
    sync::OnceLock,
};

const MARKER: &str = "portable-fixture.identity";
const MARKER_LIMIT: usize = 256;
static SELECTED: OnceLock<Fixture> = OnceLock::new();

#[derive(Debug)]
pub struct Fixture {
    root: PathBuf,
    pin: OpenedDirectory,
}

fn private_directory(path: &Path) -> Result<OpenedDirectory> {
    let pin = OpenedDirectory::open(path)?;
    endpoint::require_private_directory_handle(pin.as_file())?;
    Ok(pin)
}

impl Fixture {
    fn open(root: &Path) -> Result<Self> {
        let pin = private_directory(root)?;
        Ok(Self {
            root: root.to_owned(),
            pin,
        })
    }

    fn marker(&self) -> Result<Vec<u8>> {
        use airk_process::directory::ObjectIdentity;
        let ObjectIdentity::Windows {
            volume_serial,
            file_id,
        } = self.pin.identity()?
        else {
            anyhow::bail!("portable I4 fixture requires a Windows directory identity");
        };
        Ok(format!("airk-portable-fixture/1 {volume_serial:016x} {file_id:02x?}\n").into_bytes())
    }

    fn read_marker(&self) -> Result<()> {
        let actual = private_record::read_private_at(&self.pin, MARKER, MARKER_LIMIT)?;
        ensure!(
            actual.as_deref() == Some(self.marker()?.as_slice()),
            "portable I4 fixture marker does not bind this directory"
        );
        Ok(())
    }

    fn require_private_subroots(&self) -> Result<()> {
        for path in [
            self.root.join("state"),
            self.control(),
            self.root.join("data"),
            self.root.join("cache"),
            self.root.join("logs"),
            self.source(),
        ] {
            match OpenedDirectory::open(&path) {
                Ok(directory) => endpoint::require_private_directory_handle(directory.as_file())?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("portable I4 fixture location {}", path.display())
                    });
                }
            }
        }
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn pointer(&self) -> PathBuf {
        self.root.join("install-pointer/current.json")
    }

    pub fn control(&self) -> PathBuf {
        self.root.join("state").join("control")
    }

    pub fn source(&self) -> PathBuf {
        self.root.join("source")
    }

    pub fn recovery(&self) -> PathBuf {
        self.root.join("recovery")
    }

    pub fn program(&self) -> PathBuf {
        self.root.join("program")
    }

    pub fn driver(&self) -> PathBuf {
        self.root.join("driver/airk.exe")
    }

    pub fn locations(&self) -> Locations {
        let absolute = |path: PathBuf| {
            path.into_os_string()
                .into_string()
                .expect("validated UTF-8 fixture root")
        };
        Locations {
            program: absolute(self.program()),
            data: absolute(self.root.join("data")),
            state: absolute(self.control()),
            cache: absolute(self.root.join("cache")),
            logs: absolute(self.root.join("logs")),
        }
    }

    pub fn require_locations(&self, locations: &Locations) -> Result<()> {
        ensure!(
            *locations == self.locations(),
            "portable I4 fixture refuses locations outside the private layout"
        );
        Ok(())
    }

    pub fn require_record(&self, record: &InstallRecord) -> Result<()> {
        self.require_locations(&record.locations)?;
        ensure!(
            record.installed_by.installer == Installer::Portable
                && record.executables.airk.path == WINDOWS_PORTABLE_EXECUTABLES.0
                && record.executables.airkctl.path == WINDOWS_PORTABLE_EXECUTABLES.1,
            "portable I4 fixture refuses nonportable registration or image paths"
        );
        Ok(())
    }

    pub fn require_active(&self, active: &ActiveSetup) -> Result<()> {
        self.require_locations(&active.operation.locations)?;
        match &active.target {
            Target::Place { publication } => {
                self.require_record(&publication.candidate.record)?;
                if let Some(prior) = &publication.prior {
                    self.require_record(&prior.record)?;
                }
            }
            Target::Remove { installation } => self.require_record(&installation.record)?,
        }
        Ok(())
    }

    /// Pin a private operation directory before reading anything from the request.
    pub fn pin_operation(&self, path: &Path) -> Result<OpenedDirectory> {
        let folder = path
            .parent()
            .context("portable I4 fixture operation parent missing")?;
        let authority = folder
            .parent()
            .context("portable I4 fixture authority missing")?;
        let name = path.file_name();
        let setup = authority == self.root.join("install-pointer/operations")
            && matches!(
                name.and_then(OsStr::to_str),
                Some("operation.json" | "operation-request.json")
            );
        let remove = authority == self.recovery() && name == Some(OsStr::new("operation.json"));
        ensure!(
            setup || remove,
            "portable I4 fixture refuses this operation path"
        );
        private_directory(folder)
    }

    /// Match the canonical operation to its exact fixture custody before state lookup.
    pub fn require_operation(&self, path: &Path, operation: &SetupOperation) -> Result<()> {
        self.require_locations(&operation.locations)?;
        let id = operation.operation_id.to_string();
        let folder = path
            .parent()
            .context("portable I4 fixture operation parent missing")?;
        let expected = match (operation.requested_by.as_str(), operation.kind) {
            ("airkctl-portable", OperationKind::Install) => {
                self.root.join("install-pointer/operations").join(id)
            }
            ("airkctl", OperationKind::Uninstall) => {
                self.recovery().join(format!("airk-setup-{id}"))
            }
            _ => anyhow::bail!(
                "portable I4 fixture refuses nonportable registry or uninstall registration"
            ),
        };
        ensure!(
            folder == expected,
            "portable I4 fixture operation identity differs"
        );
        ensure!(
            !operation.options.login_startup
                && !operation.options.start
                && operation.options.trust.is_none()
                && !operation.acknowledgements.predecessor_removal,
            "portable I4 fixture refuses login startup, implicit start, trust or legacy retirement"
        );
        Ok(())
    }

    /// The actual calling process must be the signed CLI at its declared fixture location.
    pub fn require_client(&self, actual: &Path, removal: bool, program: &Path) -> Result<()> {
        let program_client = program.join(WINDOWS_PORTABLE_EXECUTABLES.1);
        let client = if removal {
            self.driver()
        } else {
            program_client.clone()
        };
        let file = private_image(&client)?;
        ensure!(
            actual == client && identity(&file)? == identity(&private_image(actual)?)?,
            "portable I4 fixture caller executable differs"
        );
        let service = program.join(WINDOWS_PORTABLE_EXECUTABLES.0);
        let service_file = private_image(&service)?;
        let program_file = private_image(&program_client)?;
        if removal {
            ensure!(
                digest(&file)? == digest(&program_file)?,
                "portable I4 fixture removal driver differs from the original CLI"
            );
        }
        let signer = signature::identity().map_err(|error| anyhow::anyhow!("{error}"))?;
        signature::verify(
            Claim::Windows {
                publisher: &signer.windows_publisher,
                identity_eku: &signer.windows_identity_eku,
            },
            &[
                client.as_path(),
                program_client.as_path(),
                service.as_path(),
            ],
        )
        .map_err(|error| anyhow::anyhow!("{error}"))?;
        drop(service_file);
        Ok(())
    }
}

fn private_image(path: &Path) -> Result<File> {
    let folder = path
        .parent()
        .context("portable I4 fixture image parent missing")?;
    let leaf = path
        .file_name()
        .context("portable I4 fixture image name missing")?;
    let directory = private_directory(folder)?;
    let file = directory.open_file(leaf)?;
    endpoint::require_private_metadata_handle(&file)?;
    directory.require_default_stream(leaf, &file)?;
    Ok(file)
}

fn digest(mut file: &File) -> Result<sha2::digest::Output<Sha256>> {
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash)?;
    Ok(hash.finalize())
}

/// Stamp only a fresh, owner-private, verified test directory. The journey
/// harness creates the private root before calling this helper.
pub fn mark(root: &Path) -> Result<()> {
    user_folders::validate_i4_fixture_root(root, |root| {
        let fixture = Fixture::open(root)?;
        ensure!(
            std::fs::read_dir(root)?.next().is_none(),
            "portable I4 fixture root is not empty"
        );
        private_record::write_private_at(
            &fixture.pin,
            MARKER,
            &fixture.marker()?,
            MARKER_LIMIT,
            false,
        )
    })?;
    Ok(())
}

/// Choose the existing native I4 fixture pointer only after caller-specific
/// admission. Retain the real root handle for the process lifetime.
pub fn select(
    root: &Path,
    authenticate: impl FnOnce(&Fixture) -> Result<()>,
) -> Result<&'static Fixture> {
    let fixture = user_folders::select_i4_fixture_root(root, |root| {
        let fixture = Fixture::open(root)?;
        fixture.read_marker()?;
        private_directory(&root.join("install-pointer"))?;
        private_directory(&fixture.recovery())?;
        fixture.require_private_subroots()?;
        authenticate(&fixture)?;
        Ok(fixture)
    })?;
    SELECTED
        .set(fixture)
        .map_err(|_| anyhow::anyhow!("portable I4 fixture already selected"))?;
    SELECTED
        .get()
        .context("portable I4 fixture selection missing")
}

pub fn selected() -> Option<&'static Fixture> {
    SELECTED.get()
}

#[cfg(test)]
mod tests;
