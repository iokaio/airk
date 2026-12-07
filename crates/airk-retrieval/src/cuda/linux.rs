// SPDX-License-Identifier: Apache-2.0
//! x86-64 glibc loader for the separately pinned Linux CUDA runtime.
use super::*;
use std::{fs::File, sync::OnceLock};
#[cfg(feature = "test-support")]
mod package;
#[cfg(feature = "test-support")]
pub(super) use package::observe_package_projection;
mod driver;
mod held;
mod mappings;
use self::{
    driver::Driver,
    held::Held,
    mappings::{Handle, ImageId},
};
pub(super) use driver::PrimaryContext;

static ADMISSION: Mutex<()> = Mutex::new(());
static LOADED: OnceLock<LoadedRuntime> = OnceLock::new();
static FAILED: AtomicBool = AtomicBool::new(false);

pub(super) fn runtime_poisoned() -> bool {
    FAILED.load(Ordering::Acquire)
}

type Bootstrap = unsafe extern "C" fn(*const ort::sys::OrtApiBase, i32) -> i32;

struct Assets {
    files: BTreeMap<String, Held>,
    /// Host rows observed at admission; their bytes are not pinned.
    system: Vec<manifest::linux::ElfFile>,
    handles: BTreeMap<String, Handle>,
    permitted: BTreeSet<ImageId>,
    sidecars: Vec<Held>,
}

impl Assets {
    fn reconcile(&self) -> Result<()> {
        for (image, path) in mappings::executable_paths()? {
            if self.permitted.contains(&image) {
                continue;
            }
            ensure!(
                path.as_deref()
                    .is_some_and(|path| driver_companion(path, image)),
                "Linux CUDA executable image outside measured dependency closure"
            );
        }
        Ok(())
    }

    fn bind(
        &mut self,
        row: &manifest::linux::ElfFile,
        bootstrap: Option<Bootstrap>,
        deadline: Instant,
    ) -> Result<()> {
        in_time(deadline)?;
        let expected = ImageId::file(self.files[&row.name].image_file())?;
        let handle = match Handle::no_load(&row.name)? {
            Some(h) => {
                ensure!(
                    bootstrap.is_none(),
                    "CUDA provider appeared before the core installed its genuine ProviderHost"
                );
                h
            }
            None => {
                for dep in &row.needed {
                    let dependency =
                        Handle::no_load(dep)?.context("Linux CUDA dependency not preloaded")?;
                    ensure!(
                        dependency.id()? == ImageId::file(self.files[dep].image_file())?,
                        "Linux ELF DT_NEEDED resolves to different object"
                    );
                }
                let held = &self.files[&row.name];
                // The bytes were hashed at admission; refuse a replaced file or inode.
                held.recheck(deadline)?;
                if let Some(bootstrap) = bootstrap {
                    use std::os::fd::AsRawFd;
                    // The linked core scopes this fd to its own ProviderLibrary call. It sets
                    // the shared ProviderHost before opening this exact sealed CUDA image.
                    let status = unsafe {
                        bootstrap(ort::sys::OrtGetApiBase(), held.image_file().as_raw_fd())
                    };
                    ensure!(
                        status == 0,
                        "protected Linux CUDA provider initialization failed ({status})"
                    );
                    Handle::no_load(&row.name)?
                        .context("core did not load the authenticated CUDA provider")?
                } else {
                    Handle::map(held)?
                }
            }
        };
        // Preserve the mapping through subsequent validation and partial-failure cleanup.
        let handle = self.handles.entry(row.name.clone()).or_insert(handle);
        ensure!(
            handle.id()? == expected,
            "glibc handle differs from authenticated Linux CUDA image"
        );
        let by_name = Handle::no_load(&row.name)?.context("ELF SONAME alias unavailable")?;
        ensure!(
            by_name.id()? == expected,
            "ELF SONAME alias points at another image"
        );
        self.reconcile()
    }

    fn load(
        &mut self,
        descriptor: &manifest::linux::Descriptor,
        bootstrap: Bootstrap,
        deadline: Instant,
    ) -> Result<()> {
        // glibc and its loader may form a resident host cycle. For other host
        // imports the resident exact dependencies determine the loading order.
        let system = std::mem::take(&mut self.system);
        let mut pending: Vec<_> = system.iter().collect();
        while !pending.is_empty() {
            let mut next = Vec::new();
            let count = pending.len();
            for row in pending {
                if Handle::no_load(&row.name)?.is_some()
                    || row.needed.iter().all(|n| self.handles.contains_key(n))
                {
                    self.bind(row, None, deadline)?;
                } else {
                    next.push(row);
                }
            }
            ensure!(
                next.len() < count,
                "unavailable or circular Linux host dependency"
            );
            pending = next;
        }
        self.system = system;
        for name in descriptor.load_order() {
            let row = descriptor
                .files()
                .iter()
                .find(|r| &r.name == name)
                .context("Linux payload order")?;
            self.bind(
                row,
                (name == "libonnxruntime_providers_cuda.so").then_some(bootstrap),
                deadline,
            )?;
        }
        Ok(())
    }
}

pub(super) struct LoadedRuntime {
    collector: super::placement::Collector,
    assets: Assets,
    driver: Driver,
    driver_image: Sha256Digest,
    product: bool,
    vendor_custody: VendorCustody,
    identity: Sha256Digest,
}

struct Attempt(Option<Assets>);

impl Drop for Attempt {
    fn drop(&mut self) {
        if let Some(assets) = self.0.take() {
            FAILED.store(true, Ordering::Release);
            // dlopen may already have run arbitrary package initializers.
            // Keep actual descriptors and handles until process teardown.
            std::mem::forget(assets);
        }
    }
}

fn protected_environment(mut names: impl Iterator<Item = std::ffi::OsString>) -> Result<()> {
    ensure!(
        names.all(|name| {
            let name = name.to_string_lossy();
            !name.starts_with("LD_")
                && name != "CUDNN_FRONTEND_CUDART_LIB_NAME"
                && name != "GLIBC_TUNABLES"
        }),
        UntrustedLibraryLocation
    );
    Ok(())
}

fn hold_workbench_asset(
    root: &Path,
    row: &manifest::linux::ElfFile,
    deadline: Instant,
) -> Result<Held> {
    if manifest::linux::provider_name(&row.name) {
        return Held::elf(&root.join(&row.name), false, row, deadline);
    }
    ensure!(is_vendor(&row.name), UntrustedLibraryLocation);
    Held::vendor_path(&row.name)
        .and_then(|path| Held::protected_vendor(&path, row, deadline))
        .map_err(|error| {
            if error.is::<PrerequisiteMissing>() || error.is::<PrerequisiteMismatch>() {
                error
            } else {
                error.context(UntrustedLibraryLocation)
            }
        })
}

fn is_vendor(name: &str) -> bool {
    manifest::linux::payload_name(name) && !manifest::linux::provider_name(name)
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
fn fixture_vendor_files(
    roster: &[manifest::linux::ElfFile],
    deadline: Instant,
) -> Result<BTreeMap<String, Held>> {
    let Some(path) = std::env::var_os("AIRK_TEST_I4_CUDA_VENDOR_DIR") else {
        return Ok(BTreeMap::new());
    };
    let path = std::path::PathBuf::from(path);
    let _directory = held::fixture_directory(&path)?;
    let mut files = BTreeMap::new();
    for (index, entry) in std::fs::read_dir(&path)?.enumerate() {
        in_time(deadline)?;
        ensure!(
            index < 64,
            "I4 CUDA vendor directory exceeds its entry bound"
        );
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            anyhow::bail!("I4 CUDA vendor has a non-UTF-8 name");
        };
        ensure!(is_vendor(name), "unexpected I4 CUDA vendor ELF");
        let row = roster
            .iter()
            .find(|row| row.name == name)
            .context("I4 vendor ELF absent from the sealed descriptor")?;
        let held = Held::elf(&entry.path(), false, row, deadline)?;
        ensure!(
            files.insert(name.to_owned(), held).is_none(),
            "duplicate I4 vendor ELF"
        );
    }
    ensure!(
        !files.is_empty(),
        "I4 CUDA vendor directory has no admitted images"
    );
    Ok(files)
}

const WSL_DRIVER_ROOT: &str = "/usr/lib/wsl/lib";
const WSL_DRIVER_STORE: &str = "/usr/lib/wsl/drivers";
/// Images the NVIDIA driver maps itself during cuInit or PTX JIT: the WSL
/// proxy's driver-store libcuda and DXG bridge, and the JIT compilers.
const DRIVER_COMPANIONS: &[&str] = &[
    "libcuda.so.",
    "libnvdxgdmal.so.",
    "libnvidia-ptxjitcompiler.so",
    "libnvidia-nvvm",
    "libnvidia-gpucomp.so",
];

/// A driver-loaded image is admitted only from the driver's own root-owned,
/// non-writable locations, with a fixed NVIDIA name and the exact identity
/// the kernel reports for the mapping.
fn driver_companion(path: &Path, image: ImageId) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let located = parent == Path::new(WSL_DRIVER_ROOT)
        || parent == Path::new("/usr/lib/x86_64-linux-gnu")
        || parent.parent() == Some(Path::new(WSL_DRIVER_STORE));
    let named = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            DRIVER_COMPANIONS
                .iter()
                .any(|prefix| name.starts_with(prefix))
        });
    located
        && named
        && Held::open(path, true, 2 << 30)
            .and_then(|held| ImageId::file(held.image_file()))
            .is_ok_and(|actual| actual == image)
}
const PTX_JIT: &str = "libnvidia-ptxjitcompiler.so.1";

/// Host libraries the descriptor's payload and the driver need, followed transitively.
fn host_roots(descriptor: &manifest::linux::Descriptor) -> BTreeSet<String> {
    let allowed = descriptor.system_imports();
    let mut roots: BTreeSet<String> = descriptor
        .files()
        .iter()
        .flat_map(|row| row.needed.iter())
        .filter(|name| allowed.contains(*name))
        .cloned()
        .collect();
    roots.insert("libcuda.so.1".to_owned());
    roots
}

/// Admit glibc, libstdc++ and the NVIDIA driver by trusted root-owned location
/// and SONAME. A driver or distribution update changes their bytes, so the
/// observed SHA-256 identifies them for this process only.
fn admit_host_libraries(
    assets: &mut Assets,
    descriptor: &manifest::linux::Descriptor,
    deadline: Instant,
) -> Result<()> {
    let allowed = descriptor.system_imports();
    let mut queue: Vec<String> = host_roots(descriptor).into_iter().collect();
    while let Some(name) = queue.pop() {
        if assets.files.contains_key(&name) {
            continue;
        }
        let path = Held::system_path(&name)?;
        let (held, row) = Held::host(&path, &name, deadline)?;
        if name == "libcuda.so.1" {
            let directory = path.parent().context("Linux driver directory")?;
            let wsl = directory == Path::new(WSL_DRIVER_ROOT);
            // The WSL proxy opens libdxcore at initialization. A newer GPU JITs
            // compute_86 PTX through the driver's compiler companion. The WSL
            // D3D12 libraries are graphics-only and carry an $ORIGIN RUNPATH, so
            // they are never admitted.
            let companions: &[(&str, bool)] = if wsl {
                &[("libdxcore.so", true), (PTX_JIT, false)]
            } else {
                &[(PTX_JIT, false)]
            };
            for (companion, required) in companions {
                if !allowed.contains(*companion) {
                    continue;
                }
                let present = directory.join(companion).symlink_metadata().is_ok();
                ensure!(
                    present || !required,
                    anyhow::Error::new(PrerequisiteMissing)
                        .context("WSL CUDA proxy requires its libdxcore companion")
                );
                if present {
                    queue.push((*companion).to_owned());
                }
            }
        }
        for dependency in &row.needed {
            ensure!(
                allowed.contains(dependency),
                "Linux host library imports an unlisted dependency"
            );
            queue.push(dependency.clone());
        }
        assets.permitted.insert(ImageId::file(held.image_file())?);
        assets.files.insert(name, held);
        assets.system.push(row);
    }
    Ok(())
}

pub(super) fn admit(
    root: &Path,
    path: &Path,
    vendor_custody: VendorCustody,
    deadline: Instant,
) -> Result<(
    &'static LoadedRuntime,
    manifest::linux::Descriptor,
    Sha256Digest,
)> {
    let _exclusive = ADMISSION
        .lock()
        .map_err(|_| anyhow::anyhow!("Linux GPU module admission poisoned"))?;
    ensure!(
        !runtime_poisoned(),
        "prior partial Linux CUDA admission requires restart"
    );
    protected_environment(std::env::vars_os().map(|(name, _)| name))?;
    if option_env!("AIRK_APPROVED_LINUX_CUDA_MANIFEST_SHA256").is_none()
        || option_env!("AIRK_STATIC_LINUX_CUDA_BUILD_SHA256").is_none()
    {
        return Err(RuntimeUnavailable::new(
            "Linux CUDA manifest or static-core approval not compiled",
        )
        .into());
    }
    in_time(deadline)?;
    ensure!(
        path.parent() == Some(root) && std::env::current_exe()?.parent() == Some(root),
        "Linux CUDA runtime and manifest must be direct siblings of native image"
    );
    let mut description = Held::open(path, false, 128 << 10)?;
    let (descriptor, identity) =
        manifest::linux::Descriptor::approved(&description.metadata_bytes(deadline)?)?;
    ensure!(
        vendor_custody == VendorCustody::Packaged || descriptor.is_product(),
        UntrustedLibraryLocation
    );
    if let Some(existing) = LOADED.get() {
        ensure!(
            existing.identity == identity,
            "another Linux CUDA runtime is already mapped"
        );
        ensure!(
            vendor_custody.accepts(existing.vendor_custody),
            UntrustedLibraryLocation
        );
        existing.recheck(deadline)?;
        return Ok((existing, descriptor, identity));
    }
    let provenance = descriptor.provenance();
    let mut proof = Held::open(&root.join(&provenance.name), false, 1 << 20)?;
    let proof_bytes = proof.metadata_bytes(deadline)?;
    ensure!(
        proof_bytes.len() as u64 == provenance.bytes && proof.sha == provenance.sha256,
        "Linux CUDA provenance differs"
    );
    let legal = descriptor.verify_provenance(&proof_bytes)?;
    let mut sidecars = vec![description, proof];
    for item in legal {
        let mut notice = Held::open(&root.join(&item.name), false, item.bytes.min(16 << 20))?;
        let data = notice.metadata_bytes(deadline)?;
        ensure!(
            data.len() as u64 == item.bytes && notice.sha == item.sha256,
            "Linux CUDA notice differs"
        );
        sidecars.push(notice);
    }
    let main_id = ImageId::file(&File::open("/proc/self/exe")?)?;
    let main = Handle::main_image()?;
    ensure!(
        main.id()? == main_id
            && mappings::identity_at(ort::sys::OrtGetApiBase as *const () as usize)? == main_id,
        "Linux CUDA requires the main executable's single static ORT core"
    );
    let collector = unsafe { main.symbol(c"airk_ort_collect_final_placement_v1", main_id) }
        .context(RuntimeUnavailable::new(
            "Linux final-placement capability absent",
        ))?;
    let mut assets = Assets {
        files: BTreeMap::new(),
        system: Vec::new(),
        handles: BTreeMap::new(),
        permitted: BTreeSet::from([main_id]),
        sidecars,
    };
    admit_host_libraries(&mut assets, &descriptor, deadline)?;
    // The preexisting process may only contain the main executable and the
    // exact host file images declared by this descriptor.
    assets.reconcile()?;
    #[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
    let mut fixture_files = if vendor_custody == VendorCustody::ProtectedSystem {
        fixture_vendor_files(descriptor.files(), deadline)?
    } else {
        BTreeMap::new()
    };
    for row in descriptor.files() {
        let held = match vendor_custody {
            VendorCustody::Packaged => Held::elf(&root.join(&row.name), false, row, deadline)?,
            VendorCustody::ProtectedSystem => {
                let protected = hold_workbench_asset(root, row, deadline);
                #[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
                let protected = protected.or_else(|error| {
                    if error.is::<UntrustedLibraryLocation>() || error.is::<PrerequisiteMissing>() {
                        return fixture_files.remove(&row.name).ok_or(error);
                    }
                    Err(error)
                });
                protected?
            }
        };
        assets.permitted.insert(ImageId::file(held.image_file())?);
        assets.files.insert(row.name.clone(), held);
    }
    let driver_image = assets
        .files
        .get("libcuda.so.1")
        .context("Linux host driver absent")?
        .sha;
    crate::onnx::initialize_runtime()?;
    use ort::execution_providers::ExecutionProvider;
    ensure!(
        ort::execution_providers::CUDAExecutionProvider::default().is_available()?,
        "linked Linux native core was not compiled CUDA-capable"
    );
    // Resolve before any optional mapping so CPU-only cores produce a typed refusal.
    let bootstrap: Bootstrap = unsafe { main.symbol(c"airk_ort_bootstrap_linux_cuda_v1", main_id) }
        .context(RuntimeUnavailable::new(
            "Linux protected provider bootstrap absent",
        ))?;
    let mut attempt = Attempt(Some(assets));
    let assets = attempt.0.as_mut().expect("admission owns assets");
    assets.load(&descriptor, bootstrap, deadline)?;
    assets.reconcile()?;
    let handle = &assets.handles["libcuda.so.1"];
    let driver = Driver::new(handle, descriptor.is_product())?;
    driver.initialize()?;
    assets.reconcile()?;
    in_time(deadline)?;
    let loaded = LoadedRuntime {
        collector,
        assets: attempt.0.take().expect("loaded assets"),
        driver,
        driver_image,
        product: descriptor.is_product(),
        vendor_custody,
        identity,
    };
    LOADED
        .set(loaded)
        .map_err(|_| anyhow::anyhow!("Linux CUDA admission ownership raced"))?;
    Ok((
        LOADED.get().expect("stored Linux CUDA runtime"),
        descriptor,
        identity,
    ))
}

impl LoadedRuntime {
    fn recheck(&self, deadline: Instant) -> Result<()> {
        self.assets.reconcile()?;
        for held in self.assets.files.values().chain(&self.assets.sidecars) {
            held.recheck(deadline)?;
        }
        Ok(())
    }
    pub(super) fn supports_product_adapter(&self, id: &AdapterIdentity) -> bool {
        self.product
            && id.uuid != [0; 16]
            && id.driver_image_sha256 != Sha256Digest::from_bytes([0; 32])
            && id.dedicated_memory
            && (id.compute_major, id.compute_minor) >= (8, 6)
            && id.driver_api_version >= 12080
    }

    pub(super) fn placement(
        &self,
        session: &ort::session::Session,
    ) -> Result<PlacementObservation> {
        self.assets.reconcile()?;
        Ok(unsafe { super::placement::observe(self.collector, session) })
    }
}

#[cfg(test)]
mod tests;
