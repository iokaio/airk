// SPDX-License-Identifier: Apache-2.0
//! The persistent browser HTTP secret. Only an opened owner-private file can
//! supply a credential. This record is independent of the native I1 protocol.
use airk_core::{
    evidence_read::SearchInput,
    identity::{Incarnation, Sha256Digest},
    location_selection::LocationRequest,
    read_scope::EvidenceBase,
    service_http::EndpointDescriptor,
};
use airk_process::directory::OpenedDirectory;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    fmt,
    io::{self, Read},
    path::Path,
    time::{Duration, Instant},
};

const NAME: &str = "access-token.json";
const LOCK: &str = "access-token.lock";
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
    /// How often the browsers of this account were signed out. A browser
    /// session of an earlier number has ended.
    #[serde(default)]
    browser_sessions: u64,
}

/// What a request to the browser listener is judged against.
#[derive(Clone)]
pub struct Access {
    pub token: String,
    pub browser_sessions: u64,
}

/// The scope and query `airk open workbench` hands to the page. It grants
/// nothing: each read it leads to is admitted on its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    /// `None` when no scope could be settled. The page then asks for one.
    pub base: Option<EvidenceBase>,
    #[serde(default)]
    pub locations: LocationRequest,
    /// `None` only selects the scope.
    pub search: Option<SearchInput>,
}

impl Opening {
    /// Locations narrow a base, so they need one.
    pub fn is_coherent(&self) -> bool {
        self.base.is_some() || self.locations == LocationRequest::default()
    }
}

/// The largest [`LaunchRequest`]. An opening may carry a scope and a query,
/// which have their own types' limits.
pub const MAX_LAUNCH_BODY: u64 = 64 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchRequest {
    pub target: String,
    /// Accepted only with the Workbench page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening: Option<Opening>,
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
        // The next sign-out could not raise it.
        || record.browser_sessions == u64::MAX
    {
        return Err(AccessError::Invalid);
    }
    Ok(record)
}

pub fn load(control: &Path, endpoint: &EndpointDescriptor) -> Result<String, AccessError> {
    Ok(load_access(control, endpoint)?.token)
}

pub fn load_access(control: &Path, endpoint: &EndpointDescriptor) -> Result<Access, AccessError> {
    let record = read(&root(control)?, endpoint)?;
    Ok(Access {
        token: record.token,
        browser_sessions: record.browser_sessions,
    })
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
    record: &Record,
    replace: bool,
) -> Result<(), AccessError> {
    let bytes = serde_json::to_vec(record).map_err(|_| AccessError::Unavailable)?;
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
        Err(AccessError::Missing) => {
            let first = Record {
                schema: SCHEMA.into(),
                installation: endpoint.installation,
                user: endpoint.user.clone(),
                namespace: endpoint.namespace,
                generation: 1,
                token: random_proof()?,
                browser_sessions: 0,
            };
            match publish(&root, endpoint, &first, false) {
                Ok(()) => Ok(()),
                Err(AccessError::Unavailable) => read(&root, endpoint).map(|_| ()),
                Err(error) => Err(error),
            }
        }
        Err(error) => Err(error),
    }
}

/// The one writer of an existing record. A rotation and a sign-out hold this
/// for one small write, so the other waits a moment.
fn lock_record(root: &OpenedDirectory) -> Result<crate::private_record::PrivateLock, AccessError> {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        match crate::private_record::lock_at(root, LOCK, "HTTP access record busy") {
            Ok(lock) => return Ok(lock),
            Err(error) if Instant::now() < until && held_by_another(&error) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return Err(AccessError::Unavailable),
        }
    }
}

/// Another writer has the lock, or it creates the lock file just now.
fn held_by_another(error: &anyhow::Error) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    matches!(
        error.downcast_ref::<std::fs::TryLockError>(),
        Some(std::fs::TryLockError::WouldBlock)
    ) || cfg!(windows)
        && error
            .downcast_ref::<io::Error>()
            .is_some_and(|error| error.raw_os_error() == Some(SHARING_VIOLATION))
}

/// Only the explicit CLI command calls this. Locking serializes the writers,
/// while ordinary readers open either the old or the atomically published file.
pub fn rotate(control: &Path, endpoint: &EndpointDescriptor) -> Result<(), AccessError> {
    let root = root(control)?;
    let _lock = lock_record(&root)?;
    let mut record = read(&root, endpoint)?;
    record.generation = record
        .generation
        .checked_add(1)
        .ok_or(AccessError::Invalid)?;
    record.token = random_proof()?;
    publish(&root, endpoint, &record, true)
}

/// Saves that every browser session before number `sessions` has ended. The
/// number never falls, and the token stays as it is.
pub fn end_browser_sessions(
    control: &Path,
    endpoint: &EndpointDescriptor,
    sessions: u64,
) -> Result<(), AccessError> {
    if sessions == u64::MAX {
        return Err(AccessError::Invalid);
    }
    let root = root(control)?;
    let _lock = lock_record(&root)?;
    let mut record = read(&root, endpoint)?;
    if record.browser_sessions >= sessions {
        return Ok(());
    }
    record.browser_sessions = sessions;
    publish(&root, endpoint, &record, true)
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
        // The first writers also create their lock, and each one waits its turn.
        std::thread::scope(|scope| {
            let writers: Vec<_> = (1..=2)
                .map(|number| {
                    let (control, endpoint) = (control.path(), &endpoint);
                    scope.spawn(move || end_browser_sessions(control, endpoint, number))
                })
                .collect();
            for writer in writers {
                assert_eq!(writer.join().unwrap(), Ok(()));
            }
        });
        assert_eq!(load_access(control.path(), &endpoint)?.browser_sessions, 2);
        // A sign-out keeps the token, and a rotation keeps the sign-outs.
        end_browser_sessions(control.path(), &endpoint, 3)?;
        end_browser_sessions(control.path(), &endpoint, 2)?;
        // A number that no sign-out could raise again is never written.
        let highest = end_browser_sessions(control.path(), &endpoint, u64::MAX);
        assert_eq!(highest, Err(AccessError::Invalid));
        let signed_out = load_access(control.path(), &endpoint)?;
        assert!(signed_out.token == first && signed_out.browser_sessions == 3);
        rotate(control.path(), &endpoint)?;
        let rotated = load_access(control.path(), &endpoint)?;
        assert!(first != rotated.token && rotated.browser_sessions == 3);
        let path = http.join(NAME);
        // Only an absent number is zero.
        let written: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        for (number, read_as) in [
            (None, Some(0)),
            (Some(serde_json::json!("3")), None),
            (Some(serde_json::json!(-1)), None),
            (Some(serde_json::json!(u64::MAX)), None),
            (Some(serde_json::Value::Null), None),
        ] {
            let mut changed = written.clone();
            let members = changed.as_object_mut().unwrap();
            members.remove("browser_sessions");
            if let Some(number) = &number {
                members.insert("browser_sessions".into(), number.clone());
            }
            let root = root(control.path())?;
            crate::private_record::write_private_at(
                &root,
                NAME,
                &serde_json::to_vec(&changed)?,
                LIMIT,
                true,
            )?;
            let found = load_access(control.path(), &endpoint);
            match read_as {
                Some(sessions) => assert_eq!(found?.browser_sessions, sessions),
                None => {
                    assert_eq!(found.err(), Some(AccessError::Invalid), "{number:?}");
                    let refused = end_browser_sessions(control.path(), &endpoint, 4);
                    assert_eq!(refused, Err(AccessError::Invalid));
                }
            }
        }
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
