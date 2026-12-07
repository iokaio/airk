// SPDX-License-Identifier: Apache-2.0
//! Core ML route inputs for the built-in gte scorer (decision 83): the macOS
//! version floor and the scoring-local memory admission before each Core ML
//! bucket compile.
//!
//! Route admission itself (build, `workbench.scoring.gpu`, OS floor) and the
//! typed `FallbackReason` belong to the shared owner in `mod.rs`; this module
//! only supplies the Core ML observations it reads.

#[cfg(feature = "local-inference")]
use airk_core::workbench_scoring::FallbackReason;

/// Core ML is admitted from macOS 15.0. The pinned ORT Core ML sources use
/// 14.4 and 15.0 APIs without availability guards; AIRK keeps its 13.3 floor
/// with those symbols weak-linked (coordinator ruling, 6 December 2026).
pub(super) const COREML_MIN_MACOS: (u32, u32) = (15, 0);

/// Measured on the Mac Neo: each static Core ML bucket session grew the
/// process by about 400 MiB. Admission reserves 512 MiB for it, plus a
/// 256 MiB margin (Copilot review P2; coordinator ruling, option B).
#[cfg(feature = "local-inference")]
pub(super) const COREML_BUCKET_BYTES: u64 = 512 << 20;
#[cfg(feature = "local-inference")]
pub(super) const COREML_MARGIN_BYTES: u64 = 256 << 20;

/// One OS memory observation for a Core ML bucket open.
#[cfg(feature = "local-inference")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MemoryReading {
    /// The kernel reports warning or critical memory pressure.
    pub(super) pressure: bool,
    /// Free plus inactive pages, in bytes; None when unobserved.
    pub(super) reclaimable_bytes: Option<u64>,
}

/// Scoring-local admission before each Core ML bucket compile. It is not
/// charged to the service resource budget. Refusal keeps scoring on CPU.
#[cfg(feature = "local-inference")]
pub(super) fn admit_bucket(reading: MemoryReading) -> Result<(), FallbackReason> {
    match reading {
        MemoryReading {
            pressure: false,
            reclaimable_bytes: Some(bytes),
        } if bytes >= COREML_BUCKET_BYTES + COREML_MARGIN_BYTES => Ok(()),
        _ => Err(FallbackReason::InsufficientMemory),
    }
}

/// Read kernel memory pressure and free plus inactive pages.
#[cfg(all(feature = "local-inference", target_os = "macos"))]
pub(super) fn memory_reading() -> MemoryReading {
    MemoryReading {
        pressure: pressure_level().is_none_or(|level| level >= 2),
        reclaimable_bytes: reclaimable_bytes(),
    }
}

#[cfg(all(feature = "local-inference", not(target_os = "macos")))]
pub(super) fn memory_reading() -> MemoryReading {
    MemoryReading {
        pressure: true,
        reclaimable_bytes: None,
    }
}

/// `kern.memorystatus_vm_pressure_level`: 1 normal, 2 warning, 4 critical.
#[cfg(all(feature = "local-inference", target_os = "macos"))]
fn pressure_level() -> Option<i32> {
    let mut level: libc::c_int = 0;
    let mut length = std::mem::size_of::<libc::c_int>();
    // SAFETY: NUL-terminated name, a writable integer of the stated size, no new value.
    let status = unsafe {
        libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr(),
            (&raw mut level).cast(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    (status == 0 && length == std::mem::size_of::<libc::c_int>()).then_some(level)
}

#[cfg(all(feature = "local-inference", target_os = "macos"))]
fn reclaimable_bytes() -> Option<u64> {
    use std::sync::OnceLock;
    // One host send right for the process lifetime; never released.
    static HOST: OnceLock<libc::mach_port_t> = OnceLock::new();
    // SAFETY: returns this process's host port send right.
    #[allow(deprecated)]
    let host = *HOST.get_or_init(|| unsafe { libc::mach_host_self() });
    let mut statistics = std::mem::MaybeUninit::<libc::vm_statistics64>::zeroed();
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: the output buffer is a vm_statistics64 and count is its integer size.
    let status = unsafe {
        libc::host_statistics64(
            host,
            libc::HOST_VM_INFO64,
            statistics.as_mut_ptr().cast(),
            &mut count,
        )
    };
    if status != libc::KERN_SUCCESS {
        return None;
    }
    // SAFETY: host_statistics64 filled the record on success.
    let statistics = unsafe { statistics.assume_init() };
    // SAFETY: scalar configuration query.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    let page = u64::try_from(page).ok().filter(|&page| page > 0)?;
    (u64::from(statistics.free_count) + u64::from(statistics.inactive_count)).checked_mul(page)
}

/// The running macOS product version, as (major, minor), read once.
pub(super) fn os_version() -> Option<(u32, u32)> {
    static OS_VERSION: std::sync::OnceLock<Option<(u32, u32)>> = std::sync::OnceLock::new();
    *OS_VERSION.get_or_init(read_os_version)
}

#[cfg(target_os = "macos")]
fn read_os_version() -> Option<(u32, u32)> {
    let mut buffer = [0u8; 32];
    let mut length = buffer.len();
    // SAFETY: the name is a NUL-terminated literal, the output buffer and
    // its length are valid, and no new value is written.
    let status = unsafe {
        libc::sysctlbyname(
            c"kern.osproductversion".as_ptr(),
            buffer.as_mut_ptr().cast(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 || length == 0 || length > buffer.len() {
        return None;
    }
    parse_version(std::str::from_utf8(&buffer[..length]).ok()?)
}

#[cfg(not(target_os = "macos"))]
fn read_os_version() -> Option<(u32, u32)> {
    None
}

#[cfg(any(target_os = "macos", test))]
fn parse_version(text: &str) -> Option<(u32, u32)> {
    let text = text.trim_end_matches('\0').trim();
    let mut parts = text.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = match parts.next() {
        Some(minor) => minor.parse().ok()?,
        None => 0,
    };
    Some((major, minor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_versions_parse_as_major_and_minor() {
        assert_eq!(parse_version("26.5.1"), Some((26, 5)));
        assert_eq!(parse_version("15.0\0"), Some((15, 0)));
        assert_eq!(parse_version("16"), Some((16, 0)));
        assert_eq!(parse_version("10.16"), Some((10, 16)));
        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("x.1"), None);
    }

    #[cfg(feature = "local-inference")]
    const MIB: u64 = 1 << 20;

    #[cfg(feature = "local-inference")]
    #[test]
    fn a_bucket_needs_768_mib_reclaimable_and_no_pressure() {
        let reading = |pressure, mib: Option<u64>| MemoryReading {
            pressure,
            reclaimable_bytes: mib.map(|value| value * MIB),
        };
        assert_eq!(admit_bucket(reading(false, Some(768))), Ok(()));
        assert_eq!(admit_bucket(reading(false, Some(4096))), Ok(()));
        for refused in [
            reading(false, Some(767)),
            reading(false, Some(0)),
            reading(false, None),
            reading(true, Some(4096)),
            reading(true, None),
        ] {
            assert_eq!(
                admit_bucket(refused),
                Err(FallbackReason::InsufficientMemory),
                "{refused:?}"
            );
        }
    }

    #[cfg(all(feature = "local-inference", target_os = "macos"))]
    #[test]
    fn this_host_reports_memory() {
        let reading = memory_reading();
        assert!(reading.reclaimable_bytes.is_some_and(|bytes| bytes > 0));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn this_host_reports_a_product_version() {
        assert!(os_version().is_some_and(|(major, _)| major >= 13));
    }
}
