// SPDX-License-Identifier: Apache-2.0
//! Opaque native CUDA witnesses. No serialized value grants execution.
use airk_core::identity::Sha256Digest;
use anyhow::{Context, Result, ensure};
#[cfg(any(test, feature = "test-support", target_arch = "x86_64"))]
use serde::Deserialize;
use serde::Serialize;
#[cfg(any(
    test,
    feature = "test-support",
    all(
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    )
))]
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};
#[cfg(any(
    test,
    all(
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    )
))]
mod context;
mod external_data;
mod manifest;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod modules;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod pe;
mod placement;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod provenance;
mod run;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod security;
#[cfg(all(
    feature = "test-support",
    target_os = "linux",
    target_arch = "x86_64",
    target_env = "gnu"
))]
pub use manifest::linux::{
    encode_build_provenance, encode_empty_product, encode_product, linux_cuda_payload_names,
};

/// Maximum sealed private ELF backing retained outside the scorer address space.
#[cfg(all(
    feature = "test-support",
    all(target_os = "linux", target_arch = "x86_64", target_env = "gnu")
))]
pub fn linux_cuda_private_backing(raw: &[u8]) -> Result<u64> {
    let (descriptor, _) = manifest::linux::Descriptor::approved(raw)?;
    let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) })?;
    ensure!(page.is_power_of_two(), "Linux system page size unavailable");
    descriptor.files().iter().try_fold(0_u64, |sum, file| {
        let extent = file
            .bytes
            .checked_next_multiple_of(page)
            .context("Linux ELF page extent overflow")?;
        sum.checked_add(extent)
            .context("private Linux CUDA backing byte overflow")
    })
}
pub use placement::{PlacedNode, PlacementObservation};
#[cfg(test)]
mod tests;
#[cfg(all(windows, target_arch = "x86_64"))]
mod windows;
#[cfg(all(windows, target_arch = "x86_64"))]
use windows as platform;
/// Build-only Decision 76 descriptor producer for Windows CUDA packages.
#[cfg(all(windows, target_arch = "x86_64", feature = "test-support"))]
pub use windows::producer as windows_producer;
#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
mod linux;
#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
use linux as platform;
#[cfg(any(
    test,
    all(target_os = "linux", target_arch = "x86_64", target_env = "gnu")
))]
mod elf;
static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);
/// Actual native poison observation, including admission failures before a
/// CudaDevice could be returned. This never grants execution authority.
pub fn process_poisoned() -> bool {
    #[cfg(all(
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    ))]
    {
        platform::runtime_poisoned()
    }
    #[cfg(not(all(
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    )))]
    {
        false
    }
}

// Keep the original typed cause and its display first when cleanup also fails.
fn preserve_primary(error: anyhow::Error, secondary: impl std::fmt::Display) -> anyhow::Error {
    let summary = format!("{error:#}; {secondary}");
    error.context(summary)
}

pub(super) fn in_time(deadline: Instant) -> Result<()> {
    ensure!(
        Instant::now() < deadline,
        "original GPU operation deadline expired"
    );
    Ok(())
}
#[derive(Clone, Debug, Serialize)]
pub struct AdapterIdentity {
    pub uuid: [u8; 16],
    pub ordinal: i32,
    pub compute_major: i32,
    pub compute_minor: i32,
    pub driver_api_version: i32,
    pub driver_image_sha256: Sha256Digest,
    pub physical_total_bytes: u64,
    pub dedicated_memory: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct AdapterObservation {
    pub uuid: [u8; 16],
    pub ordinal: i32,
    pub compute_major: i32,
    pub compute_minor: i32,
    pub driver_api_version: i32,
    pub driver_image_sha256: Sha256Digest,
    pub physical_total_bytes: u64,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub epoch: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dedicated_memory: Option<bool>,
}
impl AdapterObservation {
    fn identity(&self) -> AdapterIdentity {
        AdapterIdentity {
            uuid: self.uuid,
            ordinal: self.ordinal,
            compute_major: self.compute_major,
            compute_minor: self.compute_minor,
            driver_api_version: self.driver_api_version,
            driver_image_sha256: self.driver_image_sha256,
            physical_total_bytes: self.physical_total_bytes,
            dedicated_memory: self.dedicated_memory == Some(true),
        }
    }
}

#[derive(Default)]
struct Claims {
    next: u64,
    unspent: BTreeMap<u64, (u64, u64)>,
}
impl Claims {
    fn reserve(&mut self, free: u64, bytes: u64, headroom: u64) -> Result<u64> {
        ensure!(headroom > 0, "GPU claim must have explicit bounds");
        let pending = self.unspent.values().try_fold(0u64, |a, b| {
            a.checked_add(b.0).context("GPU claims overflow")
        })?;
        let required = pending
            .checked_add(bytes)
            .and_then(|v| {
                v.checked_add(
                    self.unspent
                        .values()
                        .map(|v| v.1)
                        .max()
                        .unwrap_or(0)
                        .max(headroom),
                )
            })
            .context("GPU capacity overflow")?;
        if free < required {
            return Err(capacity_fault(format!(
                "actual free VRAM {free} cannot cover pending work+headroom {required}"
            )));
        }
        self.next = self
            .next
            .checked_add(1)
            .context("GPU claim generation overflow")?;
        self.unspent.insert(self.next, (bytes, headroom));
        Ok(self.next)
    }

    fn settle_exact(&mut self, id: u64) -> Result<()> {
        ensure!(
            self.unspent.remove(&id).is_some(),
            "exact GPU work claim is missing"
        );
        Ok(())
    }
}
/// No Deserialize, no public field constructor. Host retains the actual service lease.
#[cfg(all(
    target_arch = "x86_64",
    any(windows, all(target_os = "linux", target_env = "gnu"))
))]
static RUNTIME_OWNER: Mutex<Weak<CudaRuntime>> = Mutex::new(Weak::new());

#[cfg(any(
    test,
    all(
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    )
))]
fn same_native_lease(a: &Arc<dyn Send + Sync>, b: &Arc<dyn Send + Sync>) -> bool {
    Arc::ptr_eq(a, b)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VendorCustody {
    Packaged,
    ProtectedSystem,
}

impl VendorCustody {
    #[cfg(all(
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    ))]
    fn accepts(self, admitted: Self) -> bool {
        self == Self::Packaged || admitted == Self::ProtectedSystem
    }
}

#[derive(Debug)]
pub struct UntrustedLibraryLocation;

impl std::fmt::Display for UntrustedLibraryLocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GPU library location is outside the admitted custody")
    }
}

impl std::error::Error for UntrustedLibraryLocation {}

/// A pinned GPU prerequisite (CUDA, cuDNN, the driver or a host library) is
/// absent from every admitted location. Scoring reports `prerequisite_missing`.
#[derive(Debug)]
pub struct PrerequisiteMissing;

impl std::fmt::Display for PrerequisiteMissing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GPU prerequisite is not installed in an admitted location")
    }
}

impl std::error::Error for PrerequisiteMissing {}

/// A GPU prerequisite exists in an admitted location but its bytes, size,
/// SONAME or imports differ from the approved build. Scoring reports
/// `prerequisite_mismatch`.
#[derive(Debug)]
pub struct PrerequisiteMismatch;

impl std::fmt::Display for PrerequisiteMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GPU prerequisite differs from the approved version")
    }
}

impl std::error::Error for PrerequisiteMismatch {}
#[derive(Debug)]
pub struct DriverMismatch;

impl std::fmt::Display for DriverMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CUDA adapter or driver changed")
    }
}

impl std::error::Error for DriverMismatch {}

pub struct CudaRuntime {
    #[cfg(all(
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    ))]
    loaded: &'static platform::LoadedRuntime,
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu")))]
    manifest: manifest::RuntimeDescriptor,
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    manifest: manifest::NativeRuntimeDescriptor,
    identity: Sha256Digest,
    _native_lease: Arc<dyn Send + Sync>,
    devices: Mutex<BTreeMap<[u8; 16], Weak<CudaDevice>>>,
}
impl CudaRuntime {
    /// # Safety
    /// Host must pass its actual exclusive native ServiceLease and retain the
    /// ordinary ServiceComputeScope. No caller metadata/flags can replace it.
    pub unsafe fn from_native_lease(
        lease: Arc<dyn Send + Sync>,
        root: &Path,
        manifest_path: &Path,
        deadline: Instant,
    ) -> Result<Arc<Self>> {
        Self::admit(
            lease,
            root,
            manifest_path,
            VendorCustody::Packaged,
            deadline,
        )
    }

    /// # Safety
    /// The caller holds the actual service lease and thread's compute scope.
    pub unsafe fn from_native_lease_with_protected_vendors(
        lease: Arc<dyn Send + Sync>,
        root: &Path,
        manifest_path: &Path,
        deadline: Instant,
    ) -> Result<Arc<Self>> {
        Self::admit(
            lease,
            root,
            manifest_path,
            VendorCustody::ProtectedSystem,
            deadline,
        )
    }

    fn admit(
        lease: Arc<dyn Send + Sync>,
        root: &Path,
        manifest_path: &Path,
        vendor_custody: VendorCustody,
        deadline: Instant,
    ) -> Result<Arc<Self>> {
        crate::native_inference::require_service_compute()?;
        in_time(deadline)?;
        #[cfg(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        ))]
        {
            let mut owner = RUNTIME_OWNER
                .lock()
                .map_err(|_| anyhow::anyhow!("native CUDA owner cache poisoned"))?;
            let existing = owner.upgrade();
            if let Some(actual) = &existing {
                ensure!(
                    same_native_lease(&actual._native_lease, &lease),
                    "CUDA runtime already belongs to another native service lease"
                );
            }
            let (loaded, manifest, identity) =
                platform::admit(root, manifest_path, vendor_custody, deadline)?;
            if let Some(actual) = existing {
                ensure!(actual.identity == identity, "CUDA owner manifest changed");
                return Ok(actual);
            }

            in_time(deadline)?;
            let actual = Arc::new(Self {
                loaded,
                manifest,
                identity,
                _native_lease: lease,
                devices: Mutex::new(BTreeMap::new()),
            });
            *owner = Arc::downgrade(&actual);
            Ok(actual)
        }
        #[cfg(not(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        )))]
        {
            let _ = (lease, root, manifest_path, vendor_custody);
            anyhow::bail!(RuntimeUnavailable::new("unsupported platform"))
        }
    }
    pub fn runtime_build(&self) -> Sha256Digest {
        self.manifest.build()
    }
    pub fn manifest_identity(&self) -> Sha256Digest {
        self.identity
    }
    pub fn is_product(&self) -> bool {
        self.manifest.is_product()
    }
    pub fn discover_adapters(&self, deadline: Instant) -> Result<Vec<AdapterIdentity>> {
        crate::native_inference::require_service_compute()?;
        in_time(deadline)?;
        ensure!(
            self.is_product(),
            "metadata-only discovery is the product /2 path"
        );
        #[cfg(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        ))]
        {
            self.loaded.discover(deadline)
        }
        #[cfg(not(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        )))]
        {
            anyhow::bail!("CUDA product discovery unavailable")
        }
    }
    /// Reports physical fit for an adapter that matches the exact product profile.
    /// Incompatible or unauthenticated pairs return None. This performs no load.
    pub fn adapters(&self, deadline: Instant) -> Result<Vec<AdapterObservation>> {
        crate::native_inference::require_service_compute()?;
        in_time(deadline)?;
        ensure!(
            !self.is_product(),
            "product discovery must not retain contexts on unselected adapters"
        );
        #[cfg(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        ))]
        {
            self.loaded.adapters(deadline, self._native_lease.clone())
        }
        #[cfg(not(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        )))]
        {
            anyhow::bail!("CUDA unavailable")
        }
    }
    pub fn device(self: &Arc<Self>, uuid: [u8; 16], deadline: Instant) -> Result<Arc<CudaDevice>> {
        let mut devices = self
            .devices
            .lock()
            .map_err(|_| anyhow::anyhow!("GPU adapter owner poisoned"))?;
        if let Some(device) = devices.get(&uuid).and_then(Weak::upgrade) {
            device.observation(deadline)?;
            return Ok(device);
        }
        #[cfg(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        ))]
        let (observed, context) = if self.is_product() {
            let id = self
                .discover_adapters(deadline)?
                .into_iter()
                .find(|v| v.uuid == uuid)
                .context("native product adapter UUID unavailable")?;
            ensure!(
                self.loaded.supports_product_adapter(&id),
                "actual adapter is outside the authenticated runtime architectures"
            );
            let context = self
                .loaded
                .retain_primary(id.ordinal, self._native_lease.clone())?;
            let observed = self.loaded.observe(id.ordinal, &context, deadline)?;
            ensure!(
                observed.uuid == uuid
                    && observed.compute_major == id.compute_major
                    && observed.compute_minor == id.compute_minor
                    && self.loaded.supports_product_adapter(&observed.identity()),
                DriverMismatch
            );
            (observed, context)
        } else {
            let observed = self
                .adapters(deadline)?
                .into_iter()
                .find(|v| v.uuid == uuid)
                .context("native adapter UUID unavailable")?;
            ensure!(
                observed.compute_major == 8 && observed.compute_minor == 6,
                "CUDA compute capability differs from compiled SM86 native policy"
            );
            let context = self
                .loaded
                .retain_primary(observed.ordinal, self._native_lease.clone())?;
            (observed, context)
        };
        #[cfg(not(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        )))]
        let observed = self
            .adapters(deadline)?
            .into_iter()
            .find(|v| v.uuid == uuid)
            .context("native adapter UUID unavailable")?;
        if !self.is_product() {
            ensure!(
                observed.compute_major == 8 && observed.compute_minor == 6,
                "CUDA compute capability differs from compiled SM86 native policy"
            );
        }
        let epoch = NEXT_EPOCH
            .try_update(Ordering::AcqRel, Ordering::Acquire, |v| v.checked_add(1))
            .map_err(|_| anyhow::anyhow!("GPU capability epoch exhausted"))?;
        let device = Arc::new(CudaDevice {
            runtime: self.clone(),
            observed,
            epoch: AtomicU64::new(epoch),
            poisoned: AtomicBool::new(false),
            claims: Mutex::new(Claims::default()),
            #[cfg(all(
                target_arch = "x86_64",
                any(windows, all(target_os = "linux", target_env = "gnu"))
            ))]
            context,
        });
        devices.insert(uuid, Arc::downgrade(&device));
        Ok(device)
    }
}
pub struct CudaDevice {
    runtime: Arc<CudaRuntime>,
    observed: AdapterObservation,
    epoch: AtomicU64,
    poisoned: AtomicBool,
    claims: Mutex<Claims>,
    #[cfg(all(
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    ))]
    context: platform::PrimaryContext,
}
impl CudaDevice {
    pub fn uuid(&self) -> [u8; 16] {
        self.observed.uuid
    }
    pub fn pending_claims(&self) -> Option<usize> {
        self.claims.lock().ok().map(|c| c.unspent.len())
    }
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }
    pub fn poisoned(&self) -> bool {
        self.poisoned.load(Ordering::Acquire) || {
            #[cfg(all(
                target_arch = "x86_64",
                any(windows, all(target_os = "linux", target_env = "gnu"))
            ))]
            {
                platform::runtime_poisoned()
            }
            #[cfg(not(all(
                target_arch = "x86_64",
                any(windows, all(target_os = "linux", target_env = "gnu"))
            )))]
            {
                false
            }
        }
    }
    fn poison(&self) {
        self.poisoned.store(true, Ordering::Release);
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }
    pub fn observation(&self, deadline: Instant) -> Result<AdapterObservation> {
        crate::native_inference::require_service_compute()?;
        in_time(deadline)?;
        ensure!(!self.poisoned(), "CUDA adapter is poisoned");
        #[cfg(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        ))]
        {
            let result =
                self.runtime
                    .loaded
                    .observe(self.observed.ordinal, &self.context, deadline);
            match result {
                Ok(mut value) => {
                    if value.uuid != self.observed.uuid
                        || value.driver_api_version != self.observed.driver_api_version
                        || value.driver_image_sha256 != self.observed.driver_image_sha256
                        || value.compute_major != self.observed.compute_major
                        || value.compute_minor != self.observed.compute_minor
                        || value.physical_total_bytes != self.observed.physical_total_bytes
                        || value.dedicated_memory != self.observed.dedicated_memory
                    {
                        self.poison();
                        return Err(DriverMismatch.into());
                    }
                    value.epoch = self.epoch();
                    Ok(value)
                }
                Err(error) => {
                    self.poison();
                    Err(error)
                }
            }
        }
        #[cfg(not(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        )))]
        {
            anyhow::bail!("CUDA unavailable")
        }
    }
    pub fn synchronize(&self, deadline: Instant) -> Result<()> {
        #[cfg(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        ))]
        {
            // Cleanup is never skipped merely because the original deadline expired.
            if let Err(error) = self.runtime.loaded.synchronize(&self.context) {
                self.poison();
                return Err(error);
            }
            in_time(deadline)
        }
        #[cfg(not(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        )))]
        {
            let _ = deadline;
            anyhow::bail!("CUDA unavailable")
        }
    }
    fn reserve(
        self: &Arc<Self>,
        bytes: u64,
        headroom: u64,
        deadline: Instant,
    ) -> Result<DeviceReservation> {
        let mut claims = self
            .claims
            .lock()
            .map_err(|_| anyhow::anyhow!("GPU capacity owner poisoned"))?;
        let observed = self.observation(deadline)?;
        let id = claims.reserve(observed.free_bytes, bytes, headroom)?;
        Ok(DeviceReservation {
            device: self.clone(),
            id: Some(id),
            deadline,
            attempted: false,
            _thread: std::marker::PhantomData,
        })
    }
    pub fn reserve_cold_load(
        self: &Arc<Self>,
        bytes: u64,
        headroom: u64,
        deadline: Instant,
    ) -> Result<DeviceReservation> {
        self.reserve(bytes, headroom, deadline)
    }
    pub fn reserve_warm_work(
        self: &Arc<Self>,
        extra_bytes: u64,
        headroom: u64,
        deadline: Instant,
    ) -> Result<DeviceReservation> {
        self.reserve(extra_bytes, headroom, deadline)
    }
    pub(super) fn placement(
        &self,
        session: &ort::session::Session,
    ) -> Result<PlacementObservation> {
        #[cfg(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        ))]
        {
            self.runtime.loaded.placement(session)
        }
        #[cfg(not(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        )))]
        {
            let _ = session;
            anyhow::bail!("CUDA placement unavailable")
        }
    }
    /// Observe the final session only while its exact provider mappings remain held.
    pub fn verified_placement(
        &self,
        session: &ort::session::Session,
    ) -> Result<PlacementObservation> {
        crate::native_inference::require_service_compute()?;
        self.placement(session)
    }

    pub fn ordinal(&self) -> i32 {
        self.observed.ordinal
    }
}
/// A pending future-work charge, not a resident allocation or model permit.
pub struct DeviceReservation {
    device: Arc<CudaDevice>,
    id: Option<u64>,
    deadline: Instant,
    attempted: bool,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl DeviceReservation {
    fn finish(&mut self) -> Result<()> {
        self.attempted = true;
        let result = self.device.synchronize(self.deadline);
        if !self.device.poisoned()
            && let Some(id) = self.id
        {
            let settled = self
                .device
                .claims
                .lock()
                .map_err(|_| anyhow::anyhow!("GPU capacity owner poisoned"))
                .and_then(|mut claims| claims.settle_exact(id));
            if let Err(error) = settled {
                self.device.poison();
                return match result {
                    Err(primary) => Err(preserve_primary(primary, format_args!("{error:#}"))),
                    Ok(()) => Err(error),
                };
            }
            self.id = None;
        }
        result
    }
    pub fn settle(mut self) -> Result<()> {
        self.finish()
    }
}
impl Drop for DeviceReservation {
    fn drop(&mut self) {
        if self.id.is_some() {
            if !self.attempted {
                let _ = self.finish();
            }
            if self.device.poisoned() {
                std::mem::forget(self.device.clone());
            }
        }
    }
}

#[derive(Debug)]
pub(crate) struct NativeDeviceFailure {
    message: String,
    capacity: bool,
    source: Option<ort::Error>,
}
impl std::fmt::Display for NativeDeviceFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for NativeDeviceFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source.as_ref().map(|v| v as _)
    }
}
pub(super) fn native_fault(message: String) -> anyhow::Error {
    NativeDeviceFailure {
        message,
        capacity: false,
        source: None,
    }
    .into()
}
pub(super) fn capacity_fault(message: String) -> anyhow::Error {
    NativeDeviceFailure {
        message,
        capacity: true,
        source: None,
    }
    .into()
}
/// Genuine native free-capacity/CUDA OOM facts only; no message matching.
pub fn is_device_capacity_failure(error: &anyhow::Error) -> bool {
    error.chain().any(|v| {
        v.downcast_ref::<NativeDeviceFailure>()
            .is_some_and(|v| v.capacity)
    })
}
pub(super) fn run_failure(error: ort::Error) -> anyhow::Error {
    use ort::ErrorCode;
    if matches!(
        error.code(),
        ErrorCode::GenericFailure
            | ErrorCode::EngineError
            | ErrorCode::RuntimeException
            | ErrorCode::NotImplemented
            | ErrorCode::ExecutionProviderFailure
    ) {
        NativeDeviceFailure {
            message: "native CUDA/ORT execution failed".into(),
            capacity: false,
            source: Some(error),
        }
        .into()
    } else {
        error.into()
    }
}
impl CudaDevice {
    pub fn driver_api_version(&self) -> i32 {
        self.observed.driver_api_version
    }
    pub fn driver_image_sha256(&self) -> Sha256Digest {
        self.observed.driver_image_sha256
    }
}
impl CudaRuntime {
    pub fn poisoned(&self) -> bool {
        self.devices.is_poisoned() || {
            #[cfg(all(
                target_arch = "x86_64",
                any(windows, all(target_os = "linux", target_env = "gnu"))
            ))]
            {
                platform::runtime_poisoned()
            }
            #[cfg(not(all(
                target_arch = "x86_64",
                any(windows, all(target_os = "linux", target_env = "gnu"))
            )))]
            {
                false
            }
        }
    }
}

#[derive(Debug)]
pub struct RuntimeUnavailable {
    reason: &'static str,
}
impl RuntimeUnavailable {
    pub(super) fn new(reason: &'static str) -> Self {
        Self { reason }
    }
}
impl std::fmt::Display for RuntimeUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GPU runtime unavailable: {}", self.reason)
    }
}
impl std::error::Error for RuntimeUnavailable {}

/// New native metadata artifacts. The caller must retain/write these exact bytes
/// and use the updated file map before constructing the actual EvaluationCatalog.
#[cfg(feature = "test-support")]
fn package_request(root: &Path, descriptor: &Path, digest: Sha256Digest) -> Result<()> {
    let name = descriptor
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .context("package descriptor basename missing")?;
    ensure!(
        root.is_absolute()
            && descriptor.parent() == Some(root)
            && digest != Sha256Digest::from_bytes([0; 32])
            && name.len() <= 128
            && !name.is_empty()
            && name == name.to_ascii_lowercase()
            && !name.contains("..")
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')),
        "package descriptor must be pinned direct safe child"
    );
    Ok(())
}
/// Descriptive held native package projection only; no activation or execution permit.
/// # Safety
/// Caller retains its actual exclusive ServiceLease/compute scope throughout.
#[cfg(feature = "test-support")]
pub unsafe fn observe_runtime_package_projection(
    _native_lease: Arc<dyn Send + Sync>,
    root: &Path,
    descriptor: &Path,
    descriptor_sha256: Sha256Digest,
    deadline: Instant,
) -> Result<Vec<u8>> {
    crate::native_inference::require_service_compute()?;
    in_time(deadline)?;
    package_request(root, descriptor, descriptor_sha256)?;
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        windows::observe_package_projection(root, descriptor, descriptor_sha256, deadline)
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    {
        linux::observe_package_projection(root, descriptor, descriptor_sha256, deadline)
    }
    #[cfg(not(all(
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    )))]
    {
        anyhow::bail!("native CUDA package projection requires a supported x64 host")
    }
}
