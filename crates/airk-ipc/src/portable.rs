// SPDX-License-Identifier: Apache-2.0
//! Verification shared by the extracted CLI and the service it starts.
use crate::{endpoint, install_reader, private_record};
use airk_core::{
    identity::Sha256Digest,
    install_record::{
        Locations, PORTABLE_RUNTIME_DIR, Signing,
        payload_inventory::{INVENTORY_FILE, MAX_INVENTORY_BYTES, PayloadInventory},
    },
    runtime_metadata::{MAX_RUNTIME_METADATA_BYTES, SplitRuntimeMetadata},
    service::{ControlResponse, PROTOCOL_VERSION},
};
use airk_process::{directory::OpenedDirectory, signature};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    time::Duration,
};

const PRIVATE: &str = ".airk-portable";

#[derive(Clone, Copy)]
pub enum Image {
    Client,
    Service,
}

pub struct Package {
    root: OpenedDirectory,
    program: PathBuf,
    metadata: SplitRuntimeMetadata,
    service: PathBuf,
}

impl Package {
    pub fn verify(executable: &Path, image: Image, version: &str) -> Result<Self> {
        Self::verify_with(executable, image, version, verify_signature)
    }

    fn verify_with(
        executable: &Path,
        image: Image,
        version: &str,
        signature: impl FnOnce(&Signing, &[&Path]) -> Result<(), (String, String)>,
    ) -> Result<Self> {
        let (service, client) = match std::env::consts::OS {
            "windows" => airk_core::install_record::WINDOWS_PORTABLE_EXECUTABLES,
            "linux" => ("runtime/airksvc", "runtime/airk"),
            "macos" => (
                "runtime/AIRK.app/Contents/MacOS/airksvc",
                "runtime/AIRK.app/Contents/MacOS/airk",
            ),
            _ => bail!("unsupported portable platform"),
        };
        let relative = Path::new(match image {
            Image::Client => client,
            Image::Service => service,
        });
        ensure!(
            executable.ends_with(relative),
            "run AIRK from the extracted package's rk launcher"
        );
        let program = executable
            .ancestors()
            .nth(relative.components().count())
            .context("portable package root missing")?;
        let root = OpenedDirectory::open(program)?;
        endpoint::require_private_directory_handle(root.as_file())?;
        let program = program.canonicalize()?;
        let metadata = SplitRuntimeMetadata::decode(&bounded(
            &program.join(PORTABLE_RUNTIME_DIR).join("airk-runtime.json"),
            MAX_RUNTIME_METADATA_BYTES,
        )?)?;
        metadata.validate_target(version, std::env::consts::OS, std::env::consts::ARCH)?;
        ensure!(
            metadata.i1_protocol == PROTOCOL_VERSION,
            "portable service protocol is incompatible"
        );

        let bytes = bounded(&program.join(INVENTORY_FILE), MAX_INVENTORY_BYTES)?;
        let inventory = PayloadInventory::decode(&bytes, hash(&bytes))?;
        let signing = inventory
            .signing
            .as_ref()
            .context("portable signing claim missing")?;
        let target = match (metadata.os.as_str(), metadata.arch.as_str()) {
            ("windows", "x86_64") => "x86_64-pc-windows-msvc",
            ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
            ("macos", "x86_64") => "x86_64-apple-darwin",
            ("macos", "aarch64") => "aarch64-apple-darwin",
            _ => bail!("unsupported portable target"),
        };
        ensure!(
            inventory.version == version
                && inventory.target == target
                && signing.portable_executables() == (service, client)
                && inventory.executables.airk == service
                && inventory.executables.airkctl == client
                && inventory.admin_assets.inventory_sha256 == metadata.admin_inventory_sha256
                && inventory
                    .files
                    .get(service)
                    .is_some_and(|entry| entry.sha256 == metadata.airk_sha256)
                && inventory
                    .files
                    .get(client)
                    .is_some_and(|entry| entry.sha256 == metadata.airkctl_sha256),
            "portable inventory and C7 metadata differ"
        );

        let mut names = std::collections::BTreeSet::new();
        walk(&program, &program, &mut names, &mut 8192)?;
        ensure!(
            names
                .iter()
                .map(String::as_str)
                .eq(inventory.files.keys().map(String::as_str)),
            "portable package contains missing or unapproved files"
        );
        for (name, expected) in &inventory.files {
            let path = program.join(name);
            let file = open_file(&path)?;
            ensure!(
                file.metadata()?.len() == expected.bytes,
                "portable file changed size: {name}"
            );
            let mut digest = Sha256::new();
            let count = std::io::copy(
                &mut file.take(expected.bytes.saturating_add(1)),
                &mut digest,
            )?;
            ensure!(
                count == expected.bytes
                    && Sha256Digest::from_bytes(digest.finalize().into()) == expected.sha256,
                "portable payload differs: {name}"
            );
        }
        let service = program.join(service);
        let client = program.join(client);
        signature(signing, &[&client, &service])
            .map_err(|(code, message)| anyhow::anyhow!("{code}: {message}"))?;
        ensure!(
            OpenedDirectory::open(&program)?.identity()? == root.identity()?,
            "portable package root changed during verification"
        );
        Ok(Self {
            root,
            program,
            metadata,
            service,
        })
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    pub fn service(&self) -> &Path {
        &self.service
    }

    pub fn i2_contract(&self) -> u32 {
        self.metadata.i2_contract
    }

    pub fn service_digest(&self) -> Sha256Digest {
        self.metadata.airk_sha256
    }

    pub fn control(&self) -> PathBuf {
        self.program.join(PRIVATE).join("control")
    }

    pub fn existing_control(&self) -> Result<Option<PathBuf>> {
        let control = self.control();
        match OpenedDirectory::open(&control) {
            Ok(directory) => {
                endpoint::require_private_directory_handle(directory.as_file())?;
                Ok(Some(control))
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn locations(&self) -> Result<Locations> {
        fn text(path: &Path) -> Result<String> {
            Ok(path
                .to_str()
                .context("portable location is not UTF-8")?
                .to_owned())
        }
        let private = self.program.join(PRIVATE);
        Ok(Locations {
            program: text(&self.program)?,
            data: text(&private.join("indexes"))?,
            state: text(&self.control())?,
            cache: text(&private.join("cache"))?,
            logs: text(&private.join("logs"))?,
        })
    }

    pub fn lock_transition(&self) -> Result<private_record::PrivateLock> {
        let pin = self.root.open_child(OsStr::new(PRIVATE))?;
        private_record::lock_at(
            &pin,
            "transition.lock",
            "another portable AIRK start or stop is in progress",
        )
    }

    /// Existing private directories are checked in place and new ones are
    /// opened beneath the original pinned package root.
    pub fn prepare_storage(&self) -> Result<()> {
        let private = child(&self.root, PRIVATE)?;
        for name in ["control", "indexes", "cache", "logs"] {
            child(&private, name)?;
        }
        Ok(())
    }
}

fn child(parent: &OpenedDirectory, name: &str) -> Result<OpenedDirectory> {
    let name = OsStr::new(name);
    let directory = match parent.open_child(name) {
        Ok(directory) => directory,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            match endpoint::create_root_at(parent, name) {
                Ok(directory) => directory,
                Err(error) if io_kind(&error) == Some(ErrorKind::AlreadyExists) => {
                    parent.open_child(name)?
                }
                Err(error) => return Err(error),
            }
        }
        Err(error) => return Err(error.into()),
    };
    endpoint::require_private_directory_handle(directory.as_file())?;
    Ok(directory)
}

fn hash(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}

fn open_file(path: &Path) -> Result<File> {
    private_record::require_regular_unlinked(path)?;
    let parent = OpenedDirectory::open(path.parent().context("portable file parent missing")?)?;
    let file = parent.open_file(path.file_name().context("portable file name missing")?)?;
    #[cfg(windows)]
    airk_process::directory::require_default_stream(path, &file)?;
    Ok(file)
}

fn bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_file(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= limit,
        "portable metadata exceeds its byte bound"
    );
    Ok(bytes)
}

fn walk(
    root: &Path,
    directory: &Path,
    names: &mut std::collections::BTreeSet<String>,
    remaining: &mut usize,
) -> Result<()> {
    let pin = OpenedDirectory::open(directory)?;
    for entry in fs::read_dir(directory)? {
        ensure!(*remaining > 0, "portable package has too many entries");
        *remaining -= 1;
        let entry = entry?;
        let name = entry.file_name();
        let path = entry.path();
        if directory == root && name == PRIVATE {
            let private = pin.open_child(&name)?;
            endpoint::require_private_directory_handle(private.as_file())?;
        } else if entry.file_type()?.is_dir() {
            walk(root, &path, names, remaining)?;
        } else {
            private_record::require_regular_unlinked(&path)?;
            if directory == root && name == INVENTORY_FILE {
                continue;
            }
            let relative = path
                .strip_prefix(root)?
                .to_str()
                .context("portable filename is not UTF-8")?;
            names.insert(relative.replace(std::path::MAIN_SEPARATOR, "/"));
        }
    }
    Ok(())
}

pub fn verify_signature(signing: &Signing, images: &[&Path]) -> Result<(), (String, String)> {
    let claim = match signing {
        Signing::Windows {
            publisher,
            identity_eku,
        } => signature::Claim::Windows {
            publisher,
            identity_eku,
        },
        Signing::Macos { team_id } => signature::Claim::Macos { team_id },
        Signing::Linux { signed, integrity } => signature::Claim::Linux {
            signed: *signed,
            integrity,
        },
    };
    signature::verify(claim, images)
        .map(|_| ())
        .map_err(|error| (error.code.into(), error.message))
}

fn io_kind(error: &anyhow::Error) -> Option<ErrorKind> {
    error
        .downcast_ref::<std::io::Error>()
        .map(std::io::Error::kind)
}

/// Use a verified managed program only as a location for a read-only process
/// observation. An invalid or unrelated pointer supplies no authority.
pub async fn require_managed_service_stopped() -> Result<()> {
    require_managed_service_stopped_at(&airk_process::user_folders::install_pointer()?).await
}

async fn require_managed_service_stopped_at(pointer: &Path) -> Result<()> {
    let install_reader::Discovery::Verified(installation) =
        install_reader::read(pointer, verify_signature)
    else {
        return Ok(());
    };
    if let Some(message) = managed_service_conflict(&installation).await {
        bail!("portable_service_conflict: {message}");
    }
    Ok(())
}

/// Identify a verified managed copy through Health without changing its state.
/// A reply other than a confirmed missing endpoint still prevents startup.
pub async fn managed_service_conflict(installation: &install_reader::Verified) -> Option<String> {
    let control = Path::new(&installation.record.locations.state);
    let version = &installation.record.version;
    let until = tokio::time::Instant::now() + Duration::from_secs(5);
    match crate::control::observe_health(control, version, Some(until)).await {
        Err(error)
            if matches!(
                io_kind(&error),
                Some(ErrorKind::NotFound | ErrorKind::ConnectionRefused)
            ) =>
        {
            None
        }
        result => {
            let status = match result {
                Ok(ControlResponse::Health { observation }) => {
                    format!("is running (PID {})", observation.process_id)
                }
                _ => "has an endpoint whose stopped state could not be confirmed".to_owned(),
            };
            Some(format!(
                "Managed AIRK {version} at {} {status}. Stop it in Diagnostics or run airk service stop using the managed client at {}. Then run the extracted launcher again.",
                installation.record.locations.program,
                installation.airkctl.display()
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_payload(program: &Path) -> Result<(&'static str, &'static str, &'static str)> {
        let (service, client, target, signing) = match std::env::consts::OS {
            "windows" => (
                "runtime/airksvc.exe",
                "runtime/airk.exe",
                "x86_64-pc-windows-msvc",
                serde_json::json!({"platform":"windows","publisher":"AIRK fixture","identity_eku":"0.0"}),
            ),
            "linux" => (
                "runtime/airksvc",
                "runtime/airk",
                "x86_64-unknown-linux-gnu",
                serde_json::json!({"platform":"linux","signed":false,"integrity":"record-sha256"}),
            ),
            "macos" => (
                "runtime/AIRK.app/Contents/MacOS/airksvc",
                "runtime/AIRK.app/Contents/MacOS/airk",
                if cfg!(target_arch = "aarch64") {
                    "aarch64-apple-darwin"
                } else {
                    "x86_64-apple-darwin"
                },
                serde_json::json!({"platform":"macos","team_id":"5PX7D99PXA"}),
            ),
            _ => bail!("unsupported fixture target"),
        };
        let version = "1.9.201";
        let admin_digest = hash(b"admin");
        let metadata = SplitRuntimeMetadata {
            schema: airk_core::runtime_metadata::SPLIT_RUNTIME_SCHEMA,
            version: version.into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            airk_sha256: hash(b"fixture service"),
            airkctl_sha256: hash(b"fixture client"),
            i1_protocol: PROTOCOL_VERSION,
            i2_contract: 1,
            admin_inventory_sha256: admin_digest,
        }
        .encode()?;
        let payload = [
            (service, b"fixture service".as_slice()),
            (client, b"fixture client".as_slice()),
            ("runtime/airk-runtime.json", metadata.as_slice()),
            ("README.txt", b"portable manual".as_slice()),
        ];
        let mut inventory = serde_json::Map::new();
        for (name, bytes) in payload {
            let path = program.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, bytes)?;
            inventory.insert(
                name.into(),
                serde_json::json!({"sha256":hash(bytes),"bytes":bytes.len()}),
            );
        }
        let inventory = serde_json::json!({
            "schema":"airk-service-payload/1", "version":version, "channel":"stable", "target":target,
            "executables":{"airk":service,"airkctl":client},
            "admin_assets":{"inventory_sha256":admin_digest,"bundle_sha256":hash(b"admin bundle")},
            "signing":signing, "files":inventory,
        });
        fs::write(
            program.join(INVENTORY_FILE),
            serde_json::to_vec(&inventory)?,
        )?;

        Ok((service, client, version))
    }

    #[test]
    fn extracted_package_rejects_an_unlisted_extra_file() -> Result<()> {
        let owner = crate::test_support::PrivateTempDir::new()?;
        let program = owner.path().canonicalize()?;
        let (_, client, version) = write_payload(&program)?;
        Package::verify_with(&program.join(client), Image::Client, version, |_, _| Ok(()))?;
        let extra = program.join("runtime").join("unlisted.txt");
        fs::write(&extra, b"foreign package content")?;
        let refusal =
            Package::verify_with(&program.join(client), Image::Client, version, |_, _| {
                panic!("an unlisted file must be refused before signature checks")
            })
            .err()
            .context("unlisted file was accepted")?;
        assert_eq!(
            refusal.to_string(),
            "portable package contains missing or unapproved files"
        );
        assert_eq!(fs::read(extra)?, b"foreign package content");
        assert!(!program.join(".airk-portable").exists());
        Ok(())
    }

    #[test]
    fn both_package_images_verify_payload_and_keep_state_separate() -> Result<()> {
        let owner = crate::test_support::PrivateTempDir::new()?;
        let program = owner.path().canonicalize()?;
        let other = crate::test_support::PrivateTempDir::new()?;
        let planted_pointer = other.path().join("current.json");
        fs::write(&planted_pointer, b"unrelated managed pointer")?;
        let (service, client, version) = write_payload(&program)?;
        let calls = std::cell::Cell::new(0);
        let verify = |_: &Signing, images: &[&Path]| {
            assert_eq!(
                images,
                [
                    program.join(client).as_path(),
                    program.join(service).as_path()
                ]
            );
            calls.set(calls.get() + 1);
            Ok(())
        };
        let package = Package::verify_with(&program.join(client), Image::Client, version, verify)?;
        assert_eq!(package.program(), program);
        assert!(!program.join(".airk-portable").exists());
        package.prepare_storage()?;
        {
            let _transition = package.lock_transition()?;
            assert!(package.lock_transition().is_err());
        }
        let service_package =
            Package::verify_with(&program.join(service), Image::Service, version, verify)?;
        assert_eq!(
            service_package.existing_control()?,
            Some(program.join(".airk-portable/control"))
        );
        assert_eq!(calls.get(), 2);
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(require_managed_service_stopped_at(&planted_pointer))?;
        assert_eq!(fs::read(&planted_pointer)?, b"unrelated managed pointer");

        fs::write(program.join(service), b"changed service")?;
        assert!(
            Package::verify_with(&program.join(client), Image::Client, version, verify).is_err()
        );
        assert!(
            Package::verify_with(&program.join(client), Image::Service, version, verify).is_err()
        );
        assert_eq!(calls.get(), 2);
        Ok(())
    }
}
