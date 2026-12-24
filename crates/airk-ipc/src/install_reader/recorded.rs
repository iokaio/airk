// SPDX-License-Identifier: Apache-2.0
//! The recorded installation: complete install metadata without image hashes
//! or signatures. A command that only asks the running service uses it. It is
//! not [`Verified`] and converts to none, so it can start, change or remove
//! nothing. Its control folder is private to this crate: the only request it
//! can send is `Health`, and only a matching answer yields a [`BoundService`].
use super::{Verified, read_metadata, sized_pair};
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    install_record::setup_recovery::InstallationImage,
    service::{ControlMethod, ControlResponse, ServiceHealth},
};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// Pointer and record passed every metadata check, and both executables are
/// regular files of the recorded size, reached from the program folder without
/// following a link. Their content was not read.
#[derive(Debug)]
pub struct Recorded(InstallationImage);

/// What the metadata-only reader found.
#[derive(Debug)]
pub enum RecordedDiscovery {
    /// No install pointer exists for this user.
    NotFound,
    Recorded(Box<Recorded>),
    /// A check failed; `code` is the refusal, never a partial result.
    Unverified {
        code: String,
        message: String,
    },
}

/// One running service whose `Health` agreed with an install record. Every
/// later request of the command names `instance`, so a replacement refuses.
#[derive(Debug)]
pub struct BoundService {
    control: PathBuf,
    instance: Incarnation,
}

impl BoundService {
    pub fn control(&self) -> &Path {
        &self.control
    }

    pub fn instance(&self) -> Incarnation {
        self.instance
    }
}

impl Recorded {
    /// The version the record names.
    pub fn version(&self) -> &str {
        &self.0.record.version
    }

    /// The digest the record gives this user's `airk`.
    pub fn client_sha256(&self) -> Sha256Digest {
        self.0.record.executables.airkctl.sha256
    }

    /// The recorded index data folder: text for a request, never opened here.
    pub fn data(&self) -> &Path {
        Path::new(&self.0.record.locations.data)
    }

    /// Whether `verified` is this same pointer and record.
    pub fn same_installation(&self, verified: &Verified) -> bool {
        self.0.pointer == verified.pointer && self.0.record == verified.record
    }

    /// Ask the recorded control folder for `Health`.
    pub async fn health(&self, version: &str) -> Result<ControlResponse> {
        crate::control::request_once(
            Path::new(&self.0.record.locations.state),
            ControlMethod::Health,
            version,
            None,
        )
        .await
    }

    /// The running service, if it reports the recorded version and image.
    /// `Health` is self-reported. This is a consistency check beside the
    /// endpoint's own user check, not proof against another program of this
    /// user.
    pub fn bind(&self, health: &ServiceHealth) -> Option<BoundService> {
        let record = &self.0.record;
        (health.version == record.version
            && health.executable_sha256 == record.executables.airk.sha256.to_string())
        .then(|| BoundService {
            control: PathBuf::from(&record.locations.state),
            instance: health.instance,
        })
    }

    /// The recorded control folder, for admission fixtures only.
    #[cfg(any(test, feature = "test-support"))]
    pub fn control_for_fixture(&self) -> &Path {
        Path::new(&self.0.record.locations.state)
    }
}

/// The full check implies the metadata check, so a command that made it can
/// talk to the service as any other does. There is no conversion the other way.
impl From<Verified> for Recorded {
    fn from(verified: Verified) -> Self {
        Self(InstallationImage {
            pointer: verified.pointer,
            record: verified.record,
        })
    }
}

/// A fixture observes one discovery for both readers.
#[cfg(any(test, feature = "test-support"))]
impl From<super::Discovery> for RecordedDiscovery {
    fn from(discovery: super::Discovery) -> Self {
        use super::Discovery;
        match discovery {
            Discovery::NotFound => Self::NotFound,
            Discovery::Verified(verified) => Self::Recorded(Box::new((*verified).into())),
            Discovery::Unverified { code, message } => Self::Unverified { code, message },
        }
    }
}

/// Read the installation's metadata without reading either executable.
pub fn read_recorded(pointer_path: &Path) -> RecordedDiscovery {
    let image = match read_metadata(pointer_path) {
        Ok(Some(image)) => image,
        Ok(None) => return RecordedDiscovery::NotFound,
        Err((code, message)) => return RecordedDiscovery::Unverified { code, message },
    };
    match sized_pair(Path::new(&image.pointer.program), &image.record) {
        Ok(_) => RecordedDiscovery::Recorded(Box::new(Recorded(image))),
        Err(message) => RecordedDiscovery::Unverified {
            code: "installation_unverified".into(),
            message,
        },
    }
}
