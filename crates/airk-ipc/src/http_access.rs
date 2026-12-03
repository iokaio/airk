// SPDX-License-Identifier: Apache-2.0
//! The persistent browser HTTP secret. Only an opened owner-private file can
//! supply a credential. This record is independent of the native I1 protocol.
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    service_http::EndpointDescriptor,
};
use airk_process::directory::OpenedDirectory;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    fmt,
    io::{self, Read},
    path::Path,
};

const NAME: &str = "access-token.json";
const SCHEMA: &str = "airk.http-access-token/1";
const LIMIT: usize = 1024;
pub const LAUNCH_PATH: &str = "/admin/api/v1/launch";
pub const ENTER_PATH: &str = "/admin/enter";
pub const COOKIE_NAME: &str = "airk_local";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessError {
    Missing,
    Insecure,
    Invalid,
    Unavailable,
}
impl AccessError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Missing => "http_access_token_missing",
            Self::Insecure => "http_access_token_insecure",
            Self::Invalid => "http_access_token_invalid",
            Self::Unavailable => "http_access_token_unavailable",
        }
    }
}
impl fmt::Display for AccessError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(self.code())
    }
}
impl std::error::Error for AccessError {}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: String,
    installation: Sha256Digest,
    user: String,
    namespace: Incarnation,
    generation: u64,
    token: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchRequest {
    pub target: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchReply {
    pub proof: String,
}

pub fn canonical_secret(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn root(control: &Path) -> Result<OpenedDirectory, AccessError> {
    let root = control.join("http-1");
    crate::endpoint::require_existing_root(&root).map_err(|_| AccessError::Insecure)?;
    let root = root.canonicalize().map_err(|_| AccessError::Insecure)?;
    let root = OpenedDirectory::open(&root).map_err(|_| AccessError::Insecure)?;
    crate::endpoint::require_private_directory_handle(root.as_file())
        .map_err(|_| AccessError::Insecure)?;
    #[cfg(target_os = "macos")]
    crate::endpoint::require_no_extended_acl(root.as_file()).map_err(|_| AccessError::Insecure)?;
    Ok(root)
}

fn read(root: &OpenedDirectory, endpoint: &EndpointDescriptor) -> Result<Record, AccessError> {
    let file = root
        .open_file(OsStr::new(NAME))
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => AccessError::Missing,
            _ => AccessError::Insecure,
        })?;
    crate::endpoint::require_secret_file_handle(&file).map_err(|_| AccessError::Insecure)?;
    #[cfg(target_os = "macos")]
    crate::endpoint::require_no_extended_acl(&file).map_err(|_| AccessError::Insecure)?;
    let mut bytes = Vec::new();
    file.take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| AccessError::Unavailable)?;
    if bytes.len() > LIMIT {
        return Err(AccessError::Invalid);
    }
    let record: Record = serde_json::from_slice(&bytes).map_err(|_| AccessError::Invalid)?;
    if record.schema != SCHEMA
        || record.installation != endpoint.installation
        || record.user != endpoint.user
        || record.namespace != endpoint.namespace
        || record.generation == 0
        || !canonical_secret(&record.token)
    {
        return Err(AccessError::Invalid);
    }
    Ok(record)
}

pub fn load(control: &Path, endpoint: &EndpointDescriptor) -> Result<String, AccessError> {
    Ok(read(&root(control)?, endpoint)?.token)
}

pub fn random_proof() -> Result<String, AccessError> {
    use std::fmt::Write;
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| AccessError::Unavailable)?;
    let mut text = String::with_capacity(64);
    for byte in bytes {
        write!(text, "{byte:02x}").map_err(|_| AccessError::Unavailable)?;
    }
    Ok(text)
}

fn publish(
    root: &OpenedDirectory,
    endpoint: &EndpointDescriptor,
    generation: u64,
    replace: bool,
) -> Result<(), AccessError> {
    let record = Record {
        schema: SCHEMA.into(),
        installation: endpoint.installation,
        user: endpoint.user.clone(),
        namespace: endpoint.namespace,
        generation,
        token: random_proof()?,
    };
    let bytes = serde_json::to_vec(&record).map_err(|_| AccessError::Unavailable)?;
    crate::private_record::write_private_at(root, NAME, &bytes, LIMIT, replace)
        .map_err(|_| AccessError::Unavailable)?;
    read(root, endpoint)?;
    Ok(())
}

/// Called before publishing the listener. Concurrent first starts cannot
/// overwrite a previously committed credential.
pub fn initialize(control: &Path, endpoint: &EndpointDescriptor) -> Result<(), AccessError> {
    let root = root(control)?;
    match read(&root, endpoint) {
        Ok(_) => Ok(()),
        Err(AccessError::Missing) => match publish(&root, endpoint, 1, false) {
            Ok(()) => Ok(()),
            Err(AccessError::Unavailable) => read(&root, endpoint).map(|_| ()),
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    }
}

/// Only the explicit CLI command calls this. Locking serializes rotations,
/// while ordinary readers open either the old or the atomically published file.
pub fn rotate(control: &Path, endpoint: &EndpointDescriptor) -> Result<(), AccessError> {
    let root = root(control)?;
    let _lock =
        crate::private_record::lock_at(&root, "access-token.lock", "HTTP token rotation busy")
            .map_err(|_| AccessError::Unavailable)?;
    let generation = read(&root, endpoint)?
        .generation
        .checked_add(1)
        .ok_or(AccessError::Invalid)?;
    publish(&root, endpoint, generation, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::service_http::{EndpointState, HTTP_CONTRACT_VERSION, LoopbackMcpUrl};

    #[test]
    fn owner_private_token_persists_rotates_and_refuses_insecure_permissions() -> anyhow::Result<()>
    {
        let control = tempfile::tempdir()?;
        let http = control.path().join("http-1");
        crate::endpoint::prepare_root(&http)?;
        let endpoint = EndpointDescriptor {
            schema: HTTP_CONTRACT_VERSION,
            installation: Sha256Digest::from_bytes([1; 32]),
            user: crate::endpoint::current_user()?,
            namespace: Incarnation::from_bytes([2; 16]),
            generation: 1,
            service_instance: Incarnation::from_bytes([3; 16]),
            executable_sha256: Sha256Digest::from_bytes([4; 32]),
            url: LoopbackMcpUrl::new(41234)?,
            state: EndpointState::Ready,
            predecessor_digest: None,
        };
        assert!(matches!(
            load(control.path(), &endpoint),
            Err(AccessError::Missing)
        ));
        initialize(control.path(), &endpoint)?;
        let first = load(control.path(), &endpoint)?;
        initialize(control.path(), &endpoint)?;
        assert!(first == load(control.path(), &endpoint)?);
        rotate(control.path(), &endpoint)?;
        let second = load(control.path(), &endpoint)?;
        assert!(first != second);
        let path = http.join(NAME);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
        }
        #[cfg(windows)]
        {
            // Public test data under the directory's inherited ACL contrasts
            // with the explicit, protected ACL used for the genuine token.
            std::fs::remove_file(&path)?;
            std::fs::write(&path, b"{}")?;
        }
        assert!(matches!(
            initialize(control.path(), &endpoint),
            Err(AccessError::Insecure)
        ));
        assert!(matches!(
            rotate(control.path(), &endpoint),
            Err(AccessError::Insecure)
        ));
        let refusal = load(control.path(), &endpoint).err();
        assert_eq!(refusal, Some(AccessError::Insecure));
        println!(
            "{}",
            serde_json::json!({"insecure_token_acl":refusal.map(AccessError::code)})
        );
        Ok(())
    }
}
