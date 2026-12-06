// SPDX-License-Identifier: Apache-2.0
use super::*;
#[test]
fn phase_capacity_uses_incremental_work_after_resident_memory_is_counted() -> Result<()> {
    let mut claims = Claims::default();
    let cold = claims.reserve(120, 100, 20)?;
    assert!(claims.reserve(120, 1, 20).is_err());
    claims.unspent.remove(&cold);
    // Native free80 already excludes resident40; only warm20+headroom20 is due.
    let warm = claims.reserve(80, 20, 20)?;
    assert_eq!(claims.unspent[&warm], (20, 20));
    assert!(
        Claims::default().reserve(80, 100, 20).is_err(),
        "never reserve full100 atop resident40"
    );
    Ok(())
}
#[test]
fn concurrent_claims_preserve_largest_headroom_and_refuse_overflow() -> Result<()> {
    let mut c = Claims::default();
    c.reserve(100, 30, 50)?;
    assert!(c.reserve(100, 30, 1).is_err());
    assert!(Claims::default().reserve(u64::MAX, u64::MAX, 1).is_err());
    Ok(())
}
#[test]
fn settling_one_transfer_keeps_the_other_device_claim_charged() -> Result<()> {
    let mut claims = Claims::default();
    let first = claims.reserve(100, 20, 10)?;
    let embedding = claims.reserve(100, 30, 10)?;

    claims.settle_exact(first)?;
    assert_eq!(claims.unspent.len(), 1);
    assert_eq!(claims.unspent[&embedding], (30, 10));
    assert!(claims.settle_exact(first).is_err());
    assert!(claims.reserve(100, 61, 10).is_err());

    claims.settle_exact(embedding)?;
    assert!(claims.unspent.is_empty());
    Ok(())
}

fn manifest() -> manifest::RuntimeManifest {
    let f = |name: &str| manifest::RuntimeFile {
        name: name.into(),
        bytes: 12,
        sha256: Sha256Digest::from_bytes([1; 32]),
        imports: BTreeSet::new(),
        delay_imports: BTreeSet::new(),
    };
    manifest::RuntimeManifest {
        schema: "airk.native.cuda-runtime-manifest/1".into(),
        ort_version: "1.30.0".into(),
        static_core_build: Sha256Digest::from_bytes([2; 32]),
        producer_name: "producer.json".into(),
        producer_bytes: 10,
        producer_sha256: Sha256Digest::from_bytes([2; 32]),
        files: vec![
            f("onnxruntime_providers_shared.dll"),
            f("onnxruntime_providers_cuda.dll"),
        ],
        load_order: vec![
            "onnxruntime_providers_shared.dll".into(),
            "onnxruntime_providers_cuda.dll".into(),
        ],
        system_imports: BTreeSet::new(),
        fits: [],
    }
}
#[test]
fn manifest_observation_is_not_compiled_approval_and_cannot_name_second_core() -> Result<()> {
    let mut m = manifest();
    m.validate()?;
    assert!(manifest::RuntimeManifest::approved(b"{}").is_err());
    m.files[0].name = "onnxruntime.dll".into();
    assert!(m.validate().is_err());
    Ok(())
}
#[test]
fn manifest_refuses_ambient_imports_paths_duplicates_and_wrong_static_build() -> Result<()> {
    let mut m = manifest();
    m.files[0].imports.insert("evil.dll".into());
    assert!(m.validate().is_err());
    let mut m = manifest();
    m.system_imports.insert("../evil.dll".into());
    assert!(m.validate().is_err());
    let mut m = manifest();
    m.load_order[1] = m.load_order[0].clone();
    assert!(m.validate().is_err());
    let mut m = manifest();
    m.static_core_build = Sha256Digest::from_bytes([3; 32]);
    assert!(m.validate().is_err());
    Ok(())
}
#[test]
fn manifest_refuses_a_retired_model_fit() -> Result<()> {
    let mut value = serde_json::to_value(manifest())?;
    assert!(manifest::RuntimeDescriptor::parse(&serde_json::to_vec(&value)?).is_ok());
    value["fits"] = serde_json::json!([{"execution_identity":"retired-model"}]);
    assert!(manifest::RuntimeDescriptor::parse(&serde_json::to_vec(&value)?).is_err());
    Ok(())
}

#[test]
fn pe_parser_refuses_invalid_or_truncated_images() {
    for b in [b"".as_slice(), b"MZ", b"MZnot a native DLL"] {
        assert!(pe::imports(b).is_err());
    }
}
#[test]
fn pe_import_census_reads_literal_import_and_rejects_va_delay_descriptor() -> Result<()> {
    let mut b = vec![0u8; 1024];
    b[0..2].copy_from_slice(b"MZ");
    b[0x3c..0x40].copy_from_slice(&64u32.to_le_bytes());
    b[64..68].copy_from_slice(b"PE\0\0");
    b[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
    b[70..72].copy_from_slice(&1u16.to_le_bytes());
    b[84..86].copy_from_slice(&240u16.to_le_bytes());
    b[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
    b[148..152].copy_from_slice(&1024u32.to_le_bytes());
    b[196..200].copy_from_slice(&16u32.to_le_bytes());
    b[208..212].copy_from_slice(&512u32.to_le_bytes());
    b[212..216].copy_from_slice(&40u32.to_le_bytes());
    b[524..528].copy_from_slice(&600u32.to_le_bytes());
    b[600..613].copy_from_slice(b"kernel32.dll\0");
    assert_eq!(
        pe::imports(&b)?,
        (BTreeSet::from(["kernel32.dll".into()]), BTreeSet::new())
    );
    b[304..308].copy_from_slice(&640u32.to_le_bytes());
    b[308..312].copy_from_slice(&64u32.to_le_bytes());
    b[644..648].copy_from_slice(&600u32.to_le_bytes());
    assert!(pe::imports(&b).is_err());
    Ok(())
}

#[test]
fn native_fault_classifier_is_typed_and_excludes_input_source_deadline_errors() {
    use ort::ErrorCode;
    for code in [
        ErrorCode::ExecutionProviderFailure,
        ErrorCode::RuntimeException,
        ErrorCode::EngineError,
    ] {
        let e = run_failure(ort::Error::new_with_code(
            code,
            "literal native execution fault",
        ));
        assert!(e.is::<NativeDeviceFailure>());
    }
    for code in [
        ErrorCode::InvalidArgument,
        ErrorCode::InvalidGraph,
        ErrorCode::InvalidProtobuf,
        ErrorCode::NoSuchFile,
    ] {
        let e = run_failure(ort::Error::new_with_code(
            code,
            "CUDA failure text cannot change class",
        ));
        assert!(!e.is::<NativeDeviceFailure>());
    }
    for text in [
        "original deadline expired",
        "authority changed",
        "source digest differs",
        "cancelled",
        "CUDA allocation failed",
    ] {
        assert!(!anyhow::anyhow!(text).is::<NativeDeviceFailure>());
    }
}
#[test]
fn explicit_zero_incremental_requirement_is_not_missing_or_full_peak() {
    let mut c = Claims::default();
    let id = c.reserve(20, 0, 20).unwrap();
    assert_eq!(c.unspent[&id], (0, 20));
    assert!(c.reserve(19, 0, 20).is_err());
}

#[test]
fn missing_or_invalid_runtime_approval_is_not_a_native_execution_failure() {
    let error = manifest::RuntimeManifest::approved(b"{}").err().unwrap();
    assert!(!error.is::<NativeDeviceFailure>());
    assert!(
        !anyhow::Error::new(RuntimeUnavailable::new("literal unavailable"))
            .is::<NativeDeviceFailure>()
    );
}

#[test]
fn native_broker_lease_identity_is_actual_arc_not_equal_payload() {
    let a: Arc<dyn Send + Sync> = Arc::new(String::from("same"));
    let b = a.clone();
    let c: Arc<dyn Send + Sync> = Arc::new(String::from("same"));
    assert!(same_native_lease(&a, &b));
    assert!(!same_native_lease(&a, &c));
}

#[cfg(feature = "test-support")]
#[test]
fn package_projection_refuses_unpinned_nonabsolute_and_aliased_descriptor_requests() {
    let sha = Sha256Digest::from_bytes([1; 32]);
    assert!(
        package_request(
            Path::new("relative"),
            Path::new("relative/descriptor.json"),
            sha
        )
        .is_err()
    );
    let absolute = std::env::current_dir().unwrap();
    assert!(package_request(&absolute, &absolute.join("../descriptor.json"), sha).is_err());
    assert!(package_request(&absolute, &absolute.join("nested/descriptor.json"), sha).is_err());
    assert!(package_request(&absolute, &absolute.join("DESCRIPTOR.json"), sha).is_err());
    assert!(
        package_request(
            &absolute,
            &absolute.join("descriptor.json"),
            Sha256Digest::from_bytes([0; 32])
        )
        .is_err()
    );
}

// On Linux, run this test with no LD_* variables (for example nv -u LD_LIBRARY_PATH`n// on the built test binary). `cargo test` exports LD_LIBRARY_PATH, which the
// loader's interposition check refuses before it reaches the approval check.
#[cfg(not(all(windows, target_arch = "x86_64")))]
#[test]
fn unavailable_platform_or_unapproved_linux_refuses_before_manifest_access() -> Result<()> {
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    if option_env!("AIRK_APPROVED_LINUX_CUDA_MANIFEST_SHA256").is_some()
        && option_env!("AIRK_STATIC_LINUX_CUDA_BUILD_SHA256").is_some()
    {
        return Ok(()); // This control specifically exercises an unapproved image.
    }
    let control = tempfile::Builder::new()
        .prefix("airk-cuda-unsupported-")
        .tempdir_in(std::env::temp_dir().canonicalize()?)?;
    let lease = Arc::new(airk_store::service::ServiceLease::acquire(control.path())?);
    lease.admit_inference_owner()?;
    // SAFETY: this actual exclusive native lease outlives the compute scope and
    // refusal call; the unsupported platform path performs no native FFI.
    let scope = unsafe { crate::native_inference::ServiceComputeScope::enter()? };
    let root = control.path().join("unread-runtime");
    let descriptor = root.join("unread-manifest.json");
    assert!(!root.exists());
    // SAFETY: pass that same retained real service lease, never a role surrogate.
    let result = unsafe {
        CudaRuntime::from_native_lease(
            lease.clone(),
            &root,
            &descriptor,
            Instant::now() + std::time::Duration::from_secs(1),
        )
    };
    let error = result.err().context("unsupported runtime was admitted")?;
    assert!(error.downcast_ref::<RuntimeUnavailable>().is_some());
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu")))]
    assert!(error.to_string().contains("unsupported platform"));
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    assert!(error.to_string().contains("approval not compiled"));
    assert!(!root.exists());
    drop(scope);
    Ok(())
}
