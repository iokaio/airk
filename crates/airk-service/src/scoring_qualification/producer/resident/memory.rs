// SPDX-License-Identifier: Apache-2.0
//! DXGI and Windows process-memory observations for an exact scoring adapter.

use airk_core::workbench_scoring::{AdapterFit, MemoryClass, Vendor};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{ffi::c_void, mem::size_of, ptr::NonNull};
use windows_sys::{
    Win32::System::{
        Performance::{
            PDH_RAW_COUNTER, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
            PdhGetRawCounterValue, PdhOpenQueryW,
        },
        ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetCurrentProcess,
    },
    core::GUID,
};

#[link(name = "dxgi")]
unsafe extern "system" {
    fn CreateDXGIFactory1(iid: *const GUID, factory: *mut *mut c_void) -> i32;
}

#[link(name = "d3d12")]
unsafe extern "system" {
    fn D3D12CreateDevice(
        adapter: *mut c_void,
        level: i32,
        iid: *const GUID,
        device: *mut *mut c_void,
    ) -> i32;
}

const FACTORY_ONE: GUID = GUID::from_u128(0x770aae78_f26f_4dba_a829_253c83d1b387);
const ADAPTER_THREE: GUID = GUID::from_u128(0x645967a4_1392_4310_a798_8053ce3e93fd);
const DEVICE_TWELVE: GUID = GUID::from_u128(0x189819f1_1db6_4b57_be54_1821339b85f7);
const NO_ADAPTER: i32 = 0x887a_0002_u32 as i32;

struct Com(NonNull<c_void>);

impl Com {
    fn new(status: i32, pointer: *mut c_void, operation: &str) -> Result<Self> {
        ensure!(status >= 0, "{operation} failed ({status:#x})");
        Ok(Self(
            NonNull::new(pointer).context("empty Windows interface")?,
        ))
    }

    fn raw(&self) -> *mut c_void {
        self.0.as_ptr()
    }

    unsafe fn slot(&self, index: usize) -> *const c_void {
        // SAFETY: each caller names the slot of its verified native interface.
        unsafe { *(*(self.raw().cast::<*const *const c_void>())).add(index) }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: IUnknown::Release is slot two of each owned COM interface.
        unsafe {
            let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(self.slot(2));
            release(self.raw());
        }
    }
}

#[repr(C)]
struct Description {
    description: [u16; 128],
    vendor: u32,
    device: u32,
    subsystem: u32,
    revision: u32,
    dedicated_video: usize,
    dedicated_system: usize,
    shared_system: usize,
    luid_low: u32,
    luid_high: i32,
    flags: u32,
}

impl Description {
    fn id(&self) -> String {
        format!(
            "{:04x}-{:04x}-{:08x}-{:02x}",
            self.vendor, self.device, self.subsystem, self.revision
        )
    }

    /// RDP may expose a second DXGI description with the same PCI fields
    /// but another LUID. Only a physical WDDM counter can break that tie.
    fn has_physical_counter(&self) -> bool {
        let path: Vec<u16> = format!(
            r"\GPU Adapter Memory(luid_0x{:08x}_0x{:08x}_phys_0)\Total Committed",
            self.luid_high, self.luid_low
        )
        .encode_utf16()
        .chain(Some(0))
        .collect();
        let mut query = std::ptr::null_mut();
        // SAFETY: PDH initializes the query handle through the valid out-pointer.
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
            return false;
        }
        let mut counter = std::ptr::null_mut();
        let mut value = PDH_RAW_COUNTER::default();
        // SAFETY: query and counter live until CloseQuery. PDH reads the
        // NUL-terminated UTF-16 path and writes the initialized counter record.
        unsafe {
            let observed = PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) == 0
                && PdhCollectQueryData(query) == 0
                && PdhGetRawCounterValue(counter, std::ptr::null_mut(), &mut value) == 0
                && matches!(value.CStatus, 0 | 1);
            PdhCloseQuery(query);
            observed
        }
    }

    fn vendor(&self) -> Vendor {
        match self.vendor {
            0x10de => Vendor::Nvidia,
            0x1002 => Vendor::Radeon,
            0x8086 => Vendor::Intel,
            _ => Vendor::Other,
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct VideoBudget {
    budget: u64,
    usage: u64,
    available_for_reservation: u64,
    reservation: u64,
}

#[repr(C)]
#[derive(Default)]
struct Architecture {
    node: u32,
    tile_based: i32,
    unified: i32,
    coherent: i32,
    isolated: i32,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Snapshot {
    pub(super) available_device: u64,
    pub(super) available_host: u64,
    pub(super) available_shared: u64,
    pub(super) used_device: u64,
    pub(super) used_shared: u64,
    pub(super) host_commit: u64,
}

pub(crate) struct Adapter {
    interface: Option<Com>,
    pub(super) ordinal: i32,
    pub(super) fit: AdapterFit,
}

impl Adapter {
    pub(crate) fn open(expected: &AdapterFit) -> Result<Self> {
        if expected.memory_class() == MemoryClass::Host {
            ensure!(*expected == AdapterFit::cpu(), "invalid host scoring fit");
            return Ok(Self {
                interface: None,
                ordinal: 0,
                fit: expected.clone(),
            });
        }
        let mut pointer = std::ptr::null_mut();
        // SAFETY: writes an IDXGIFactory1 pointer for this interface IID.
        let factory = Com::new(
            unsafe { CreateDXGIFactory1(&FACTORY_ONE, &mut pointer) },
            pointer,
            "DXGI factory",
        )?;
        let mut matching = Vec::new();
        for ordinal in 0..64 {
            let mut pointer = std::ptr::null_mut();
            // SAFETY: IDXGIFactory1::EnumAdapters1 is slot 12.
            let status = unsafe {
                let enumerate: unsafe extern "system" fn(
                    *mut c_void,
                    u32,
                    *mut *mut c_void,
                ) -> i32 = std::mem::transmute(factory.slot(12));
                enumerate(factory.raw(), ordinal, &mut pointer)
            };
            if status == NO_ADAPTER {
                break;
            }
            let adapter = Com::new(status, pointer, "DXGI adapter")?;
            // SAFETY: DXGI_ADAPTER_DESC1 is returned through slot ten.
            let description = unsafe {
                let mut output = std::mem::MaybeUninit::<Description>::uninit();
                let get: unsafe extern "system" fn(*mut c_void, *mut Description) -> i32 =
                    std::mem::transmute(adapter.slot(10));
                ensure!(
                    get(adapter.raw(), output.as_mut_ptr()) >= 0,
                    "DXGI adapter description unavailable"
                );
                output.assume_init()
            };
            if description.flags & 2 != 0
                || description.id() != expected.device_id
                || description.vendor() != expected.vendor
            {
                continue;
            }
            matching.push((ordinal, description, adapter));
        }
        if matching.len() > 1 {
            matching.retain(|(_, description, _)| description.has_physical_counter());
        }
        ensure!(matching.len() <= 1, "ambiguous physical GPU hardware fit");
        let (ordinal, description, adapter) = matching
            .pop()
            .context("approved physical scoring adapter unavailable")?;
        let mut device_ptr = std::ptr::null_mut();
        // SAFETY: the held adapter is IDXGIAdapter1, accepted as IUnknown by D3D12.
        let device = Com::new(
            unsafe { D3D12CreateDevice(adapter.raw(), 0xb000, &DEVICE_TWELVE, &mut device_ptr) },
            device_ptr,
            "D3D12 architecture probe",
        )?;
        let mut flags = Architecture::default();
        // SAFETY: ID3D12Device::CheckFeatureSupport is slot 13. Feature
        // 16 writes precisely D3D12_FEATURE_DATA_ARCHITECTURE1.
        unsafe {
            let features: unsafe extern "system" fn(*mut c_void, i32, *mut c_void, u32) -> i32 =
                std::mem::transmute(device.slot(13));
            ensure!(
                features(
                    device.raw(),
                    16,
                    (&mut flags as *mut Architecture).cast(),
                    size_of::<Architecture>() as u32
                ) >= 0,
                "GPU unified-memory class is unavailable"
            );
        }
        ensure!(
            (flags.unified != 0) == expected.unified,
            "live GPU memory class differs"
        );
        ensure!(
            driver(&description)? == expected.driver,
            "live GPU driver differs"
        );
        let mut budget = std::ptr::null_mut();
        // SAFETY: IUnknown::QueryInterface adds a separately held reference on success.
        let status = unsafe {
            let query: unsafe extern "system" fn(
                *mut c_void,
                *const GUID,
                *mut *mut c_void,
            ) -> i32 = std::mem::transmute(adapter.slot(0));
            query(adapter.raw(), &ADAPTER_THREE, &mut budget)
        };
        Ok(Self {
            interface: Some(Com::new(status, budget, "DXGI memory budget interface")?),
            ordinal: ordinal as i32,
            fit: expected.clone(),
        })
    }

    pub(super) fn snapshot(&self) -> Result<Snapshot> {
        let query = |segment| {
            let mut memory = VideoBudget::default();
            let Some(interface) = &self.interface else {
                return Ok(memory);
            };
            // SAFETY: IDXGIAdapter3::QueryVideoMemoryInfo is slot 14, and
            // DXGI_QUERY_VIDEO_MEMORY_INFO has four unsigned 64-bit fields.
            let status = unsafe {
                let observe: unsafe extern "system" fn(
                    *mut c_void,
                    u32,
                    i32,
                    *mut VideoBudget,
                ) -> i32 = std::mem::transmute(interface.slot(14));
                observe(interface.raw(), 0, segment, &mut memory)
            };
            ensure!(status >= 0, "GPU segment budget unavailable ({status:#x})");
            Ok(memory)
        };
        let local = query(0)?;
        let nonlocal = query(1)?;
        let (dedicated, shared) = match self.fit.memory_class() {
            MemoryClass::Shared => (VideoBudget::default(), local),
            MemoryClass::Discrete | MemoryClass::Host => (local, nonlocal),
        };
        let mut status = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let mut process = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        // SAFETY: these two Win32 APIs write the correctly sized initialized records.
        unsafe {
            ensure!(
                GlobalMemoryStatusEx(&mut status) != 0,
                "host physical memory observation unavailable"
            );
            ensure!(
                GetProcessMemoryInfo(
                    GetCurrentProcess(),
                    (&mut process as *mut PROCESS_MEMORY_COUNTERS_EX)
                        .cast::<PROCESS_MEMORY_COUNTERS>(),
                    process.cb
                ) != 0,
                "resident process commit observation unavailable"
            );
        }
        Ok(Snapshot {
            available_device: dedicated.budget.saturating_sub(dedicated.usage),
            available_host: status.ullAvailPhys,
            available_shared: shared.budget.saturating_sub(shared.usage),
            used_device: dedicated.usage,
            used_shared: shared.usage,
            host_commit: process.PrivateUsage as u64,
        })
    }
}

fn driver(description: &Description) -> Result<String> {
    use windows_sys::Win32::Foundation::DEVPROPKEY;
    const DRIVER_VERSION: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0xa8b865dd_2e3d_4094_ad97_e593a70c75d6),
        pid: 3,
    };
    #[link(name = "cfgmgr32")]
    unsafe extern "system" {
        fn CM_Get_Device_ID_List_SizeW(length: *mut u32, filter: *const u16, flags: u32) -> u32;
        fn CM_Get_Device_ID_ListW(
            filter: *const u16,
            list: *mut u16,
            length: u32,
            flags: u32,
        ) -> u32;
        fn CM_Locate_DevNodeW(handle: *mut u32, name: *const u16, flags: u32) -> u32;
        fn CM_Get_DevNode_PropertyW(
            handle: u32,
            key: *const DEVPROPKEY,
            kind: *mut u32,
            output: *mut u8,
            bytes: *mut u32,
            flags: u32,
        ) -> u32;
    }
    let class: Vec<_> = "{4d36e968-e325-11ce-bfc1-08002be10318}"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut size = 0;
    let flags = 0x300;
    // SAFETY: class has a terminal NUL and size is a writable DWORD.
    ensure!(
        unsafe { CM_Get_Device_ID_List_SizeW(&mut size, class.as_ptr(), flags) } == 0
            && (1..=65536).contains(&size),
        "Windows display device census unavailable"
    );
    let mut rows = vec![0_u16; size as usize];
    // SAFETY: rows holds size writable UTF-16 code units.
    ensure!(
        unsafe { CM_Get_Device_ID_ListW(class.as_ptr(), rows.as_mut_ptr(), size, flags) } == 0,
        "Windows display device census changed"
    );
    let instance = format!(
        "PCI\\VEN_{:04X}&DEV_{:04X}&SUBSYS_{:08X}&REV_{:02X}\\",
        description.vendor, description.device, description.subsystem, description.revision
    );
    let mut owner = None;
    for row in rows
        .split(|unit| *unit == 0)
        .take_while(|row| !row.is_empty())
    {
        let row = String::from_utf16(row)?;
        if !row.starts_with(&instance) {
            continue;
        }
        ensure!(owner.is_none(), "ambiguous Windows driver device");
        let instance: Vec<_> = row.encode_utf16().chain(Some(0)).collect();
        let mut handle = 0;
        let mut result = [0_u16; 97];
        let mut bytes = size_of::<[u16; 97]>() as u32;
        let mut kind = 0;
        // SAFETY: the terminated id and property key are stable, and result
        // has the complete writable capacity passed as bytes.
        unsafe {
            ensure!(
                CM_Locate_DevNodeW(&mut handle, instance.as_ptr(), 0) == 0,
                "Windows driver owner unavailable"
            );
            ensure!(
                CM_Get_DevNode_PropertyW(
                    handle,
                    &DRIVER_VERSION,
                    &mut kind,
                    result.as_mut_ptr().cast(),
                    &mut bytes,
                    0
                ) == 0,
                "Windows driver version unavailable"
            );
        }
        ensure!(
            kind == 0x12 && bytes.is_multiple_of(2),
            "unexpected Windows driver property layout"
        );
        let (end, value) = result
            .get(..(bytes / 2) as usize)
            .and_then(|slice| slice.split_last())
            .context("empty Windows driver version")?;
        ensure!(
            *end == 0 && !value.is_empty(),
            "malformed Windows driver version"
        );
        owner = Some(String::from_utf16(value)?);
    }
    owner.context("installed Windows scoring driver unavailable")
}
