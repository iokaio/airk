// SPDX-License-Identifier: Apache-2.0
//! One registry namespace owns a 1.4 data root, independently of legacy storage.
use crate::store_fs::exists;
use airk_core::identity::Incarnation;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(crate) const OWNER: &str = "service-data-1.4.owner.json";
pub(crate) const PART: &str = "service-data-1.4.owner.part";
pub(crate) const LOCK: &str = "service-data-1.4.lock";
const MAX_BYTES: u64 = 16384;

pub use crate::store_fs::canonical_location;

#[cfg(any(unix, windows))]
mod installation_purge;
mod setup;
#[cfg(any(unix, windows))]
pub use installation_purge::{InstallationStoragePurge, purge_installation_storage};
#[cfg(any(unix, windows))]
pub(crate) use setup::bound_from_existing_setup;
pub(crate) use setup::initial_owner_bytes;
#[cfg(any(unix, windows))]
#[path = "service_data_scope_clean_break.rs"]
mod clean_break;
#[cfg(any(unix, windows))]
pub use clean_break::{
    CleanBreakNamespaceOwner, retire_clean_break_storage_turn, validate_clean_break_storage,
};
#[derive(Debug, Clone, Copy)]
pub struct ForeignDataRoot;
impl std::fmt::Display for ForeignDataRoot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("1.4 data root belongs to another service registry; choose its original service or a fresh data root")
    }
}
impl std::error::Error for ForeignDataRoot {}
#[derive(Debug, Clone, Copy)]
pub struct UnboundDataRoot;
impl std::fmt::Display for UnboundDataRoot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("unbound existing 1.4 collections require their original development runtime or a fresh data root; no implicit adoption")
    }
}
impl std::error::Error for UnboundDataRoot {}
/// Indexes hold source-derived text. On Unix this reports, without refusing,
/// an existing root that other accounts may reach: neither the root nor any
/// ancestor is owned by this user with no group/other access. AIRK never
/// changes permissions of a directory it did not create; it creates new
/// storage directories with mode 0700. POSIX ACLs are not evaluated.
#[cfg(unix)]
pub fn privacy_warning(data: &Path) -> Result<Option<String>> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    if !exists(data)? {
        return Ok(None);
    }
    let canonical = data.canonicalize()?;
    // SAFETY: geteuid takes no pointers and has no failure mode.
    let uid = unsafe { libc::geteuid() };
    for ancestor in canonical.ancestors() {
        let metadata = fs::metadata(ancestor)?;
        if metadata.uid() == uid && metadata.permissions().mode() & 0o077 == 0 {
            return Ok(None);
        }
    }
    let metadata = fs::metadata(&canonical)?;
    Ok(Some(format!(
        "storage_not_private: {} (owner uid {}, mode {:o}) and its ancestors may let other local accounts read stored evidence; use a private directory or restrict it (for example `chmod 700`)",
        canonical.display(),
        metadata.uid(),
        metadata.permissions().mode() & 0o7777
    )))
}
/// Windows storage relies on the inherited profile ACL and is not evaluated here.
#[cfg(not(unix))]
pub fn privacy_warning(_data: &Path) -> Result<Option<String>> {
    Ok(None)
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Scope {
    version: u32,
    data: PathBuf,
    control: PathBuf,
    namespace: Incarnation,
}
#[derive(Clone)]
pub struct BoundDataRoot(Scope, LiveIntegrity);
#[derive(Clone, Debug)]
pub(crate) struct LiveIntegrity(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl LiveIntegrity {
    pub(crate) fn revoked(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }
}
impl BoundDataRoot {
    pub(crate) fn native_integrity_revoked(&self) -> bool {
        self.1.revoked()
    }
    pub(crate) fn native_control_root(&self) -> &Path {
        &self.0.control
    }

    pub(crate) fn live_integrity(&self) -> LiveIntegrity {
        self.1.clone()
    }
    pub(crate) fn revoke_native_integrity(&self) {
        self.1.0.store(true, std::sync::atomic::Ordering::Release);
    }

    pub(crate) fn require_identity(
        &self,
        data: &Path,
        control: &Path,
        namespace: Incarnation,
    ) -> Result<()> {
        self.check()?;
        ensure!(
            self.0.data == data && self.0.control == control && self.0.namespace == namespace,
            "foreign integrity data root"
        );
        Ok(())
    }

    /// Recheck the saved authority before every native query or job.
    pub fn check(&self) -> Result<()> {
        ensure!(
            exists(&self.0.data.join(OWNER))?,
            "service data ownership receipt is missing"
        );
        check(&self.0.data, &self.0.control, self.0.namespace)
    }
}
fn expected(data: &Path, control: &Path, namespace: Incarnation) -> Result<Scope> {
    ensure!(
        namespace != Incarnation::from_bytes([0; 16]),
        "empty service registry identity"
    );
    let data = canonical_location(data)?;
    let control = canonical_location(control)?;
    ensure!(
        !data.starts_with(&control) && !control.starts_with(&data),
        "service data and control roots must be disjoint"
    );
    Ok(Scope {
        version: 1,
        data,
        control,
        namespace,
    })
}
fn read(path: &Path) -> Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    crate::managed_collection::reject_file_aliases(path, &metadata)?;
    ensure!(
        metadata.len() <= MAX_BYTES,
        "service data ownership exceeds bound"
    );
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "service data ownership grew beyond bound"
    );
    Ok(bytes)
}
/// Metadata-only registration check. Missing roots are neither created nor opened.
pub fn check(data: &Path, control: &Path, namespace: Incarnation) -> Result<()> {
    let path = data.join(OWNER);
    if !exists(&path)? {
        return fresh_namespace(data);
    }
    let expected = expected(data, control, namespace)?;
    let bytes = read(&path)?;
    let actual: Scope = serde_json::from_slice(&bytes)?;
    ensure!(actual == expected, ForeignDataRoot);
    ensure!(
        serde_json::to_vec(&actual)? == bytes,
        "changed service data ownership encoding"
    );
    if exists(&data.join(PART))? {
        ensure!(
            bytes.starts_with(&read(&data.join(PART))?),
            "unknown service data claim partial preserved"
        );
    }
    Ok(())
}

/// Read-only distinction between an actual saved binding and a fresh location.
/// Successful `check` alone deliberately also permits an unbound empty root.
pub fn has_saved_binding(data: &Path, control: &Path, namespace: Incarnation) -> Result<bool> {
    check(data, control, namespace)?;
    exists(&data.join(OWNER))
}

/// A recorded data binding still proves its state path after settings loss.
/// An unbound root only counts when it has entries in the native index directory.
pub fn has_settings_reset_data(data: &Path, control: &Path) -> Result<bool> {
    let path = data.join(OWNER);
    if exists(&path)? {
        let scope: Scope = serde_json::from_slice(&read(&path)?)?;
        return has_saved_binding(data, control, scope.namespace);
    }
    match fresh_namespace(data) {
        Ok(()) => Ok(false),
        Err(error) if error.is::<UnboundDataRoot>() => Ok(true),
        Err(error) => Err(error),
    }
}

/// Recognize only the bounded native shape of an interrupted initial claim.
/// This is not ownership or admission: callers must already retain the exact
/// saved setup reservation and its project lease before attempting `bind`.
pub fn recoverable_setup_binding(
    data: &Path,
    control: &Path,
    namespace: Incarnation,
) -> Result<bool> {
    ensure!(!exists(&data.join(OWNER))?, "binding is already complete");
    let scope = expected(data, control, namespace)?;
    let bytes = serde_json::to_vec(&scope)?;
    let scratch = super::registry::catalog::setup::native_setup_scratch_name(OWNER, &bytes);
    let mut seen = false;
    for (number, entry) in fs::read_dir(data)?.enumerate() {
        ensure!(number < 5, "unowned setup storage contains unknown entries");
        let entry = entry?;
        match entry.file_name().to_str() {
            Some(PART) => {
                ensure!(
                    bytes.starts_with(&read(&entry.path())?),
                    "foreign setup ownership partial preserved"
                );
                seen = true;
            }
            Some(LOCK) => {
                let metadata = fs::symlink_metadata(entry.path())?;
                crate::managed_collection::reject_file_aliases(&entry.path(), &metadata)?;
                ensure!(metadata.len() == 0, "unexpected setup claim lock contents");
                seen = true;
            }
            Some(name) if name == scratch => {
                ensure!(
                    bytes.starts_with(&read(&entry.path())?),
                    "foreign setup ownership scratch preserved"
                );
                seen = true;
            }
            _ if crate::quota::initial_service_claim_entry(&entry.file_name()) => {
                crate::quota::validate_existing_service_claim(data)?;
                seen = true;
            }
            _ => anyhow::bail!("unowned setup storage contains unknown entries"),
        }
    }
    Ok(seen)
}

fn fresh_namespace(data: &Path) -> Result<()> {
    let directory = data.join("collections-1.4");
    if exists(&directory)? {
        let metadata = fs::symlink_metadata(&directory)?;
        ensure!(
            metadata.is_dir() && !metadata.file_type().is_symlink(),
            "unowned 1.4 collection namespace preserved"
        );
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                metadata.file_attributes() & 0x400 == 0,
                "unowned redirected 1.4 collection namespace preserved"
            );
        }
        ensure!(
            fs::read_dir(&directory)?.next().transpose()?.is_none(),
            UnboundDataRoot
        );
    }
    Ok(())
}
/// Run only after native project activation, before opening any collection.
/// Legacy collections/models/settings remain untouched. Scope is immutable.
pub fn bind(data: &Path, control: &Path, namespace: Incarnation) -> Result<BoundDataRoot> {
    let scope = expected(data, control, namespace)?;
    check(&scope.data, &scope.control, namespace)?;
    if exists(&scope.data.join(OWNER))? {
        return Ok(BoundDataRoot(scope, LiveIntegrity(Default::default())));
    }
    fresh_namespace(&scope.data)?;
    // A missing root is created owner-only; an existing root keeps its permissions.
    {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&scope.data)?;
    }
    ensure!(
        scope.data.canonicalize()? == scope.data,
        "service data root redirected during claim"
    );
    let _lock = super::acquire_file(&scope.data, LOCK)?;
    check(&scope.data, &scope.control, namespace)?;
    if exists(&scope.data.join(OWNER))? {
        return Ok(BoundDataRoot(scope, LiveIntegrity(Default::default())));
    }
    fresh_namespace(&scope.data)?;
    let bytes = serde_json::to_vec(&scope)?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "service data ownership exceeds bound"
    );
    let partial = scope.data.join(PART);
    let present = exists(&partial)?;
    if present {
        ensure!(
            bytes.starts_with(&read(&partial)?),
            "unknown service data claim partial preserved"
        );
    }
    let quota = crate::quota::Quota::open_service(&scope.data)?;
    let reservation = quota.reserve_root(bytes.len() as u64)?;
    reservation.charge(bytes.len() as u64)?;
    let mut options = OpenOptions::new();
    options.write(true);
    if present {
        options.truncate(true);
    } else {
        options.create_new(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&partial)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(partial, scope.data.join(OWNER))?;
    crate::store_fs::sync_parent(&scope.data)?;
    Ok(BoundDataRoot(scope, LiveIntegrity(Default::default())))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Result<(tempfile::TempDir, PathBuf, PathBuf, PathBuf)> {
        let root = tempfile::tempdir()?;
        let base = root.path().canonicalize()?;
        let data = base.join("data");
        let first = base.join("first-control");
        let second = base.join("second-control");
        for path in [&data, &first, &second] {
            fs::create_dir(path)?;
        }
        Ok((root, data, first, second))
    }
    #[cfg(unix)]
    #[test]
    fn purge_preserves_uncertifiable_directory_names_and_finishes() -> Result<()> {
        use std::os::unix::ffi::OsStrExt;

        let (_root, data, control, _second) = fixture()?;
        let namespace = Incarnation::from_bytes([1; 16]);
        drop(super::super::registry::ServiceRegistry::open(
            &control, namespace,
        )?);
        bind(&data, &control, namespace)?;
        let unusual = [
            b"control-\x07".as_slice(),
            // APFS rejects non-UTF-8 names at creation.
            #[cfg(target_os = "linux")]
            b"invalid-\xff".as_slice(),
        ]
        .map(|name| data.join(std::ffi::OsStr::from_bytes(name)));
        for folder in &unusual {
            fs::create_dir(folder)?;
            fs::write(folder.join("source.txt"), b"keep this")?;
        }
        let root = fs::File::open(&data)?;
        let report = purge_installation_storage(&root, &data, Some(&control))?;
        for folder in &unusual {
            assert!(report.preserved.contains(folder), "{:?}", report.preserved);
            assert_eq!(fs::read(folder.join("source.txt"))?, b"keep this");
        }
        assert!(!data.join(OWNER).exists());
        Ok(())
    }

    #[test]
    fn saved_binding_probe_is_read_only_and_never_calls_freshness_ownership_proof() -> Result<()> {
        let (_root, data, first, second) = fixture()?;
        let namespace = Incarnation::from_bytes([1; 16]);
        assert!(!has_saved_binding(&data, &first, namespace)?);
        assert!(fs::read_dir(&data)?.next().is_none());
        bind(&data, &first, namespace)?;
        let before = fs::read(data.join(OWNER))?;
        assert!(has_saved_binding(&data, &first, namespace)?);
        assert!(has_saved_binding(&data, &second, namespace).is_err());
        assert!(has_saved_binding(&data, &first, Incarnation::from_bytes([2; 16])).is_err());
        assert_eq!(fs::read(data.join(OWNER))?, before);
        fs::write(data.join(OWNER), b"invalid native receipt")?;
        assert!(has_saved_binding(&data, &first, namespace).is_err());
        assert_eq!(fs::read(data.join(OWNER))?, b"invalid native receipt");
        Ok(())
    }
    #[test]
    fn setup_partial_probe_checks_native_quota_prefix_and_preserves_unknown_contents() -> Result<()>
    {
        let (_root, data, control, _second) = fixture()?;
        let namespace = Incarnation::from_bytes([1; 16]);
        bind(&data, &control, namespace)?;
        let owner = fs::read(data.join(OWNER))?;
        fs::remove_file(data.join(OWNER))?;
        fs::write(data.join(PART), &owner[..8])?;
        assert!(recoverable_setup_binding(&data, &control, namespace)?);
        assert!(!data.join(OWNER).exists());
        assert_eq!(fs::read(data.join(PART))?, &owner[..8]);
        let unknown = data.join("user-original.txt");
        fs::write(&unknown, b"original bytes")?;
        assert!(recoverable_setup_binding(&data, &control, namespace).is_err());
        assert_eq!(fs::read(&unknown)?, b"original bytes");
        assert_eq!(fs::read(data.join(PART))?, &owner[..8]);
        fs::remove_file(&unknown)?;
        bind(&data, &control, namespace)?.check()?;
        assert_eq!(fs::read(data.join(OWNER))?, owner);
        Ok(())
    }
    #[test]
    fn setup_partial_probe_rejects_foreign_prefix_without_claiming_or_rewriting() -> Result<()> {
        let (_root, data, control, _second) = fixture()?;
        let namespace = Incarnation::from_bytes([1; 16]);
        fs::write(data.join(PART), b"foreign claim")?;
        assert!(recoverable_setup_binding(&data, &control, namespace).is_err());
        assert_eq!(fs::read(data.join(PART))?, b"foreign claim");
        assert!(!data.join(OWNER).exists());
        assert!(!data.join(LOCK).exists());
        assert!(!data.join(".quota-1.4").exists());
        Ok(())
    }
    #[test]
    fn native_owner_scratch_probe_matches_full_native_name_and_prefix_without_effects() -> Result<()>
    {
        let (_root, data, control, _second) = fixture()?;
        let namespace = Incarnation::from_bytes([1; 16]);
        let bytes = serde_json::to_vec(&expected(&data, &control, namespace)?)?;
        let scratch =
            super::super::registry::catalog::setup::native_setup_scratch_name(OWNER, &bytes);
        let file = data.join(&scratch);
        fs::write(&file, &bytes[..8])?;
        assert!(recoverable_setup_binding(&data, &control, namespace)?);
        assert_eq!(fs::read(&file)?, bytes[..8]);
        assert!(!data.join(OWNER).exists());
        fs::write(&file, b"foreign native partial")?;
        assert!(recoverable_setup_binding(&data, &control, namespace).is_err());
        assert_eq!(fs::read(&file)?, b"foreign native partial");
        fs::write(&file, &bytes[..8])?;
        let unknown = data.join(".setup-write-00000000000000000000000000000000");
        fs::write(&unknown, b"unknown source bytes")?;
        assert!(recoverable_setup_binding(&data, &control, namespace).is_err());
        assert_eq!(fs::read(&unknown)?, b"unknown source bytes");
        assert_eq!(fs::read(&file)?, bytes[..8]);
        assert!(!data.join(OWNER).exists());
        Ok(())
    }
    #[test]
    fn scope_survives_restart_and_rejects_other_control_or_recreated_registry() -> Result<()> {
        let (_root, data, first, second) = fixture()?;
        let namespace = Incarnation::from_bytes([1; 16]);
        let proof = bind(&data, &first, namespace)?;
        let original = fs::read(data.join(OWNER))?;
        bind(&data, &first, namespace)?.check()?;
        assert!(
            check(&data, &second, namespace)
                .unwrap_err()
                .is::<ForeignDataRoot>()
        );
        let error = match bind(&data, &first, Incarnation::from_bytes([2; 16])) {
            Ok(_) => anyhow::bail!("foreign namespace claimed data"),
            Err(error) => error,
        };
        assert!(error.is::<ForeignDataRoot>());
        assert_eq!(fs::read(data.join(OWNER))?, original);
        fs::remove_file(data.join(OWNER))?;
        assert!(proof.check().is_err());
        fs::write(data.join(OWNER), &original)?;
        proof.check()?;
        Ok(())
    }
    #[test]
    fn fresh_binding_preserves_legacy_files_and_quota_ownership() -> Result<()> {
        let (_root, data, control, _second) = fixture()?;
        let legacy = data.join("collections-1.2/original");
        fs::create_dir_all(&legacy)?;
        fs::write(legacy.join("user-fixture.txt"), b"legacy original")?;
        let quota = crate::quota::Quota::open(&data)?;
        let before = quota.status()?.used_bytes;
        bind(&data, &control, Incarnation::from_bytes([1; 16]))?.check()?;
        assert_eq!(quota.status()?.used_bytes, before);
        assert_eq!(
            fs::read(legacy.join("user-fixture.txt"))?,
            b"legacy original"
        );
        assert!(!data.join("collections-1.4").exists());
        Ok(())
    }
    #[test]
    fn unbound_populated_state_and_unknown_partials_are_preserved_without_adoption() -> Result<()> {
        let (_root, data, control, _second) = fixture()?;
        let original = data.join("collections-1.4/old-development");
        fs::create_dir_all(&original)?;
        fs::write(original.join("saved.txt"), b"retained original")?;
        let ns = Incarnation::from_bytes([1; 16]);
        assert!(bind(&data, &control, ns).is_err());
        assert!(!data.join(OWNER).exists() && !data.join(LOCK).exists());
        assert_eq!(fs::read(original.join("saved.txt"))?, b"retained original");
        let other = data.parent().unwrap().join("fresh-data");
        fs::create_dir(&other)?;
        fs::write(other.join(PART), b"preserve foreign intent")?;
        assert!(bind(&other, &control, ns).is_err());
        assert_eq!(fs::read(other.join(PART))?, b"preserve foreign intent");
        assert!(!other.join(".quota-1.4").exists());
        Ok(())
    }
    #[test]
    fn matching_interrupted_claim_resumes_and_aliased_or_oversized_receipts_fail() -> Result<()> {
        let (root, data, control, _second) = fixture()?;
        let ns = Incarnation::from_bytes([1; 16]);
        let bytes = serde_json::to_vec(&expected(&data, &control, ns)?)?;
        fs::write(data.join(PART), &bytes[..bytes.len() / 2])?;
        bind(&data, &control, ns)?.check()?;
        assert!(!data.join(PART).exists());
        assert_eq!(fs::read(data.join(OWNER))?, bytes);
        let alias = root.path().join("scope-alias");
        fs::hard_link(data.join(OWNER), &alias)?;
        assert!(check(&data, &control, ns).is_err());
        fs::remove_file(alias)?;
        fs::write(data.join(OWNER), vec![b' '; MAX_BYTES as usize + 1])?;
        assert!(check(&data, &control, ns).is_err());
        Ok(())
    }
    #[test]
    fn registration_check_never_creates_missing_storage() -> Result<()> {
        let (_root, data, control, _second) = fixture()?;
        let missing = data.join("not-created");
        check(&missing, &control, Incarnation::from_bytes([1; 16]))?;
        assert!(!missing.exists());
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn dangling_claim_never_creates_foreign_target() -> Result<()> {
        let (_root, data, control, _second) = fixture()?;
        let foreign = data.parent().unwrap().join("foreign");
        std::os::unix::fs::symlink(&foreign, data.join(PART))?;
        assert!(bind(&data, &control, Incarnation::from_bytes([1; 16])).is_err());
        assert!(!foreign.exists());
        Ok(())
    }
    #[test]
    fn racing_first_claims_elect_one_registry_without_overwriting_ownership() -> Result<()> {
        let (_root, data, first, second) = fixture()?;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let mut claims = Vec::new();
        for (control, namespace) in [
            (first, Incarnation::from_bytes([1; 16])),
            (second, Incarnation::from_bytes([2; 16])),
        ] {
            let data = data.clone();
            let barrier = barrier.clone();
            claims.push(std::thread::spawn(move || {
                barrier.wait();
                bind(&data, &control, namespace)
            }));
        }
        let mut winners = 0;
        for claim in claims {
            if let Ok(proof) = claim.join().unwrap() {
                proof.check()?;
                winners += 1;
            }
        }
        assert_eq!(winners, 1);
        assert!(!data.join("collections-1.4").exists());
        Ok(())
    }
}
