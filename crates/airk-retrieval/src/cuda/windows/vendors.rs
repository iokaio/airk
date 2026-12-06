// SPDX-License-Identifier: Apache-2.0
//! Resolve the approved optional provider closure through protected Windows locations.
use super::*;
use airk_process::user_folders::program_files;

const PROVIDERS: &[&str] = &[
    "onnxruntime_providers_shared.dll",
    "onnxruntime_providers_cuda.dll",
];

const TOOLKIT: &[&str] = &[
    "cublas64_12.dll",
    "cublaslt64_12.dll",
    "cudart64_12.dll",
    "cufft64_11.dll",
    "curand64_10.dll",
    "nvrtc64_120_0.dll",
    "nvrtc-builtins64_128.dll",
];

const CUDNN: &[&str] = &[
    "cudnn64_9.dll",
    "cudnn_adv64_9.dll",
    "cudnn_cnn64_9.dll",
    "cudnn_engines_precompiled64_9.dll",
    "cudnn_engines_runtime_compiled64_9.dll",
    "cudnn_graph64_9.dll",
    "cudnn_heuristic64_9.dll",
    "cudnn_ops64_9.dll",
];

pub(super) fn requires_vendor_pin(name: &str) -> bool {
    [
        "cublas",
        "cudart",
        "cudnn",
        "cufft",
        "curand",
        "cusolver",
        "cusparse",
        "nvfatbin",
        "nvrtc",
        "nvjitlink",
    ]
    .into_iter()
    .any(|prefix| name.starts_with(prefix))
}

/// Check the protected Workbench policy on the approved product descriptor
/// before opening executable images. Package projection data carries no authority.
pub(super) fn validate_product(product: &manifest::ProductRuntimeManifest) -> Result<()> {
    const CUDA_PROVIDER: &str = "onnxruntime_providers_cuda.dll";
    let files: BTreeMap<_, _> = product
        .files
        .iter()
        .map(|row| (row.name.as_str(), row))
        .collect();
    ensure!(
        product.system_imports.iter().all(|name| {
            !requires_vendor_pin(name) && !name.starts_with("onnxruntime_providers_")
        }) && files.keys().all(|name| {
            PROVIDERS.contains(name) || TOOLKIT.contains(name) || CUDNN.contains(name)
        }),
        UntrustedLibraryLocation
    );
    // These images include runtime-opened cuDNN algorithms and NVRTC builtins.
    // Their absence cannot be detected from the provider's PE imports alone.
    ensure!(
        TOOLKIT
            .iter()
            .chain(CUDNN)
            .all(|name| files.contains_key(name)),
        "required CUDA machine prerequisite missing"
    );
    ensure!(
        product
            .load_order
            .last()
            .is_some_and(|name| name == CUDA_PROVIDER),
        "CUDA provider must follow the preloaded closure"
    );
    let mut available: BTreeSet<_> = product.system_imports.iter().map(String::as_str).collect();
    for name in &product.load_order {
        let row = files.get(name.as_str()).context("unlisted CUDA image")?;
        // Delay-import names are authenticated by the manifest and file
        // inspection. Only eager imports constrain the preload order.
        ensure!(
            row.imports
                .iter()
                .all(|import| available.contains(import.as_str()))
                && available.insert(name),
            "CUDA eager dependency must be loaded before its importer"
        );
    }
    Ok(())
}

pub(super) fn hold(
    row: &manifest::RuntimeFile,
    program: &OpenedDirectory,
    root: &Path,
    deadline: Instant,
) -> Result<HeldFile> {
    let name = row.name.as_str();
    if PROVIDERS.contains(&name) {
        let provider = HeldFile::open(program, &root.join(name), true, deadline)?;
        ensure!(
            provider.bytes == row.bytes && provider.sha == row.sha256,
            "provider seal differs"
        );
        trusted_signature(&provider)?;
        return Ok(provider);
    }
    ensure!(
        TOOLKIT.contains(&name) || CUDNN.contains(&name),
        UntrustedLibraryLocation
    );
    let paths = system_candidates(name).context(UntrustedLibraryLocation)?;
    let mut eligible = None;
    let mut present = false;
    for path in paths {
        in_time(deadline)?;
        let file = match hold_vendor(row, &path, false, deadline) {
            Ok(file) => file,
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound) =>
            {
                continue;
            }
            Err(error) => return Err(error.context(UntrustedLibraryLocation)),
        };
        present = true;
        if file.bytes == row.bytes && file.sha == row.sha256 {
            ensure!(eligible.is_none(), UntrustedLibraryLocation);
            eligible = Some(file);
        }
    }
    // The approved CUDA and cuDNN images are user-installed prerequisites.
    // Report which one is absent or different so Help can name the fix.
    match eligible {
        Some(file) => Ok(file),
        None if present => Err(anyhow::Error::new(PrerequisiteMismatch).context(name.to_owned())),
        None => Err(anyhow::Error::new(PrerequisiteMissing).context(name.to_owned())),
    }
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
pub(super) fn fixture_files(
    roster: &[manifest::RuntimeFile],
    deadline: Instant,
) -> Result<BTreeMap<String, HeldFile>> {
    let Some(path) = std::env::var_os("AIRK_TEST_I4_CUDA_VENDOR_DIR") else {
        return Ok(BTreeMap::new());
    };
    fixture_directory(&PathBuf::from(path), roster, deadline)
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
fn fixture_directory(
    path: &Path,
    roster: &[manifest::RuntimeFile],
    deadline: Instant,
) -> Result<BTreeMap<String, HeldFile>> {
    let directory = OpenedDirectory::open(path)?;
    security(directory.as_file(), true)?;
    let mut files = BTreeMap::new();
    for (index, entry) in std::fs::read_dir(path)?.enumerate() {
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
        if !name.to_ascii_lowercase().ends_with(".dll") {
            continue;
        }
        ensure!(
            TOOLKIT.contains(&name) || CUDNN.contains(&name),
            "unexpected I4 CUDA vendor image"
        );
        let row = roster
            .iter()
            .find(|row| row.name == name)
            .context("I4 vendor image absent from the sealed descriptor")?;
        let held = HeldFile::open(&directory, &entry.path(), true, deadline)?;
        ensure!(
            held.bytes == row.bytes && held.sha == row.sha256,
            "I4 CUDA vendor file differs from the sealed descriptor"
        );
        ensure!(
            files.insert(name.to_owned(), held).is_none(),
            "duplicate I4 CUDA vendor image"
        );
    }
    ensure!(
        !files.is_empty(),
        "I4 CUDA vendor directory has no admitted images"
    );
    Ok(files)
}

fn system_candidates(name: &str) -> Result<Vec<PathBuf>> {
    refuse_elevated_vendor_search()?;
    let base = program_files()?;
    security(OpenedDirectory::open(&base)?.as_file(), false)?;
    let toolkit = base.join("NVIDIA GPU Computing Toolkit/CUDA/v12.8/bin");
    if TOOLKIT.contains(&name) {
        return Ok(vec![toolkit]);
    }
    let cudnn = base.join("NVIDIA/CUDNN");
    let mut candidates = vec![toolkit];
    let installed = match OpenedDirectory::open(&cudnn) {
        Ok(installed) => installed,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(candidates),
        Err(error) => return Err(error.into()),
    };
    security(installed.as_file(), false)?;
    for (index, version) in std::fs::read_dir(&cudnn)?.enumerate() {
        ensure!(index < 32, UntrustedLibraryLocation);
        let version = version?;
        let name = version.file_name();
        let Some(number) = name.to_str().and_then(|name| name.strip_prefix("v9.")) else {
            continue;
        };
        if !number.is_empty()
            && number
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'.')
        {
            let bin = version.path().join("bin");
            // NVIDIA's cuDNN 9 Windows installer places the CUDA 12 images in
            // bin\12.<minor>; archive layouts use bin directly.
            if let Ok(children) = std::fs::read_dir(&bin) {
                for (index, child) in children.enumerate() {
                    ensure!(index < 32, UntrustedLibraryLocation);
                    let child = child?;
                    if child
                        .file_name()
                        .to_str()
                        .and_then(|name| name.strip_prefix("12."))
                        .is_some_and(cuda_minor)
                    {
                        candidates.push(child.path());
                    }
                }
            }
            candidates.push(bin);
        }
    }
    ensure!(candidates.len() <= 32, UntrustedLibraryLocation);
    Ok(candidates)
}

fn cuda_minor(value: &str) -> bool {
    !value.is_empty() && value.len() <= 4 && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn hold_vendor(
    row: &manifest::RuntimeFile,
    path: &Path,
    private: bool,
    deadline: Instant,
) -> Result<HeldFile> {
    let directory = OpenedDirectory::open(path)?;
    security(directory.as_file(), private)?;
    HeldFile::open(&directory, &path.join(&row.name), private, deadline)
}

fn refuse_elevated_vendor_search() -> Result<()> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    let mut token = std::ptr::null_mut();
    // SAFETY: the current process token output is writable, and success
    // transfers a handle with the required query right.
    win(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) })?;
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut elevation = TOKEN_ELEVATION::default();
    let mut bytes = 0;
    // SAFETY: token and fixed-size output live for the native call.
    win(unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut bytes,
        )
    })?;
    ensure!(elevation.TokenIsElevated == 0, UntrustedLibraryLocation);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decision_76_requires_protected_preload_order() -> Result<()> {
        const APPROVED_ORDER: &[&str] = &[
            "cublaslt64_12.dll",
            "cublas64_12.dll",
            "cudart64_12.dll",
            "cufft64_11.dll",
            "curand64_10.dll",
            "nvrtc-builtins64_128.dll",
            "nvrtc64_120_0.dll",
            "cudnn64_9.dll",
            "cudnn_graph64_9.dll",
            "cudnn_ops64_9.dll",
            "cudnn_adv64_9.dll",
            "cudnn_cnn64_9.dll",
            "cudnn_engines_precompiled64_9.dll",
            "cudnn_engines_runtime_compiled64_9.dll",
            "cudnn_heuristic64_9.dll",
            "onnxruntime_providers_shared.dll",
            "onnxruntime_providers_cuda.dll",
        ];
        let mut closure = manifest::ProductRuntimeManifest {
            schema: "airk.native.cuda-runtime-manifest/2".into(),
            ort_version: "1.30.0".into(),
            static_core_build: Sha256Digest::from_bytes([1; 32]),
            provenance: airk_core::workbench_scoring::Asset {
                name: "airk-cuda-build-provenance.json".into(),
                role: airk_core::workbench_scoring::AssetRole::Notice,
                bytes: 11,
                sha256: Sha256Digest::from_bytes([2; 32]),
            },
            files: APPROVED_ORDER
                .iter()
                .map(|&name| manifest::RuntimeFile {
                    name: name.into(),
                    bytes: 17,
                    sha256: Sha256Digest::from_bytes([3; 32]),
                    imports: match name {
                        "cublas64_12.dll" => BTreeSet::from(["cublaslt64_12.dll".into()]),
                        "cudnn_adv64_9.dll" => BTreeSet::from([
                            "cudnn_ops64_9.dll".into(),
                            "cudnn_graph64_9.dll".into(),
                        ]),
                        "cudnn_ops64_9.dll" => BTreeSet::from(["cudnn_graph64_9.dll".into()]),
                        "onnxruntime_providers_cuda.dll" => BTreeSet::from([
                            "onnxruntime_providers_shared.dll".into(),
                            "cublas64_12.dll".into(),
                            "kernel32.dll".into(),
                        ]),
                        _ => BTreeSet::new(),
                    },
                    delay_imports: BTreeSet::new(),
                })
                .collect(),
            load_order: APPROVED_ORDER.iter().copied().map(str::to_owned).collect(),
            system_imports: BTreeSet::from(["kernel32.dll".into()]),
            requirements: [],
        };
        let raw = serde_json::to_vec(&closure)?;
        let manifest::RuntimeDescriptor::Product(parsed) =
            manifest::RuntimeDescriptor::parse(&raw)?
        else {
            anyhow::bail!("producer-shaped product descriptor was refused");
        };
        validate_product(&parsed)?;

        closure.load_order.swap(0, 1);
        assert!(
            validate_product(&closure)
                .unwrap_err()
                .to_string()
                .contains("eager dependency")
        );
        closure.load_order.swap(0, 1);
        closure.system_imports.insert("cusparse64_12.dll".into());
        assert!(
            validate_product(&closure)
                .unwrap_err()
                .is::<UntrustedLibraryLocation>()
        );
        closure.system_imports.remove("cusparse64_12.dll");
        closure
            .system_imports
            .insert("onnxruntime_providers_webgpu.dll".into());
        assert!(
            validate_product(&closure)
                .unwrap_err()
                .is::<UntrustedLibraryLocation>()
        );
        closure
            .system_imports
            .remove("onnxruntime_providers_webgpu.dll");
        closure
            .files
            .retain(|row| row.name != "cudnn_graph64_9.dll");
        closure
            .load_order
            .retain(|name| name != "cudnn_graph64_9.dll");
        assert!(
            validate_product(&closure)
                .unwrap_err()
                .to_string()
                .contains("machine prerequisite")
        );
        Ok(())
    }

    fn fixture_row() -> manifest::RuntimeFile {
        manifest::RuntimeFile {
            name: "cudnn64_9.dll".into(),
            bytes: 15,
            sha256: "154ef3de865483ed0e47da165c4e06e568689cc3563c69906106bfc2c5fc3402"
                .parse()
                .unwrap(),
            imports: BTreeSet::new(),
            delay_imports: BTreeSet::new(),
        }
    }

    #[test]
    fn production_vendor_custody_refuses_the_user_owned_library_directory() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let row = fixture_row();
        std::fs::write(directory.path().join(&row.name), b"sealed cuDNN QA")?;
        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        assert!(hold_vendor(&row, directory.path(), false, deadline).is_err());
        if let Some(path) = std::env::var_os("AIRK_VERIFY_UNTRUSTED_VENDOR") {
            let path = PathBuf::from(path);
            assert!(path.join(&row.name).is_file());
            assert!(
                hold_vendor(&row, &path, false, deadline)
                    .is_err_and(|error| { format!("{error:#}").contains("owner mismatch") })
            );
        }
        Ok(())
    }

    #[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
    #[test]
    fn i4_vendor_seam_holds_the_exact_files_and_rejects_changes_and_extra_dlls() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let row = fixture_row();
        let path = directory.path().join(&row.name);
        std::fs::write(&path, b"sealed cuDNN QA")?;
        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        let held = fixture_directory(directory.path(), std::slice::from_ref(&row), deadline)?;
        assert_eq!(held.len(), 1);
        assert_eq!(held[&row.name].sha, row.sha256);
        drop(held);
        std::fs::write(&path, b"sealed cuDNN QB")?;
        assert!(fixture_directory(directory.path(), std::slice::from_ref(&row), deadline).is_err());
        std::fs::write(&path, b"sealed cuDNN QA")?;
        std::fs::write(directory.path().join("replacement.dll"), b"other image")?;
        assert!(fixture_directory(directory.path(), std::slice::from_ref(&row), deadline).is_err());
        Ok(())
    }
}
