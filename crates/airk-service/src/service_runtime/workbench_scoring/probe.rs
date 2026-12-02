// SPDX-License-Identifier: Apache-2.0

use airk_core::workbench_scoring::Vendor;

#[cfg(any(windows, target_os = "linux"))]
fn vendor(id: u16) -> Vendor {
    match id {
        0x10de => Vendor::Nvidia,
        0x1002 => Vendor::Radeon,
        0x8086 => Vendor::Intel,
        _ => Vendor::Other,
    }
}

pub(super) fn vendors() -> Vec<Vendor> {
    let mut found = hardware_vendors();
    found.sort_unstable();
    found.dedup();
    found
}

#[cfg(windows)]
fn hardware_vendors() -> Vec<Vendor> {
    #[link(name = "cfgmgr32")]
    unsafe extern "system" {
        fn CM_Get_Device_ID_List_SizeW(length: *mut u32, filter: *const u16, flags: u32) -> u32;
        fn CM_Get_Device_ID_ListW(
            filter: *const u16,
            list: *mut u16,
            length: u32,
            flags: u32,
        ) -> u32;
    }

    let class = "{4d36e968-e325-11ce-bfc1-08002be10318}"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let flags = 0x200 | 0x100; // present device nodes in the Display class
    let mut length = 0;
    // Both calls use the same terminated filter. The allocated buffer is in UTF-16 code units.
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut length, class.as_ptr(), flags) } != 0
        || !(1..=65_536).contains(&length)
    {
        return vec![];
    }
    let mut list = vec![0u16; length as usize];
    if unsafe { CM_Get_Device_ID_ListW(class.as_ptr(), list.as_mut_ptr(), length, flags) } != 0 {
        return vec![];
    }
    list.split(|unit| *unit == 0)
        .take_while(|entry| !entry.is_empty())
        .filter_map(|entry| {
            let id = String::from_utf16(entry).ok()?;
            let vendor_id = id.strip_prefix("PCI\\VEN_")?.split('&').next()?;
            (vendor_id.len() == 4)
                .then(|| u16::from_str_radix(vendor_id, 16).ok())
                .flatten()
        })
        .map(vendor)
        .collect()
}

#[cfg(target_os = "linux")]
fn hardware_vendors() -> Vec<Vendor> {
    let Ok(cards) = std::fs::read_dir("/sys/class/drm") else {
        return vec![];
    };
    cards
        .take(256)
        .flatten()
        .filter_map(|card| {
            let name = card.file_name();
            let index = name.to_str()?.strip_prefix("card")?;
            if index.is_empty() || !index.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            let id = std::fs::read_to_string(card.path().join("device/vendor")).ok()?;
            u16::from_str_radix(id.trim().strip_prefix("0x")?, 16)
                .ok()
                .map(vendor)
        })
        .collect()
}

#[cfg(not(any(windows, target_os = "linux")))]
fn hardware_vendors() -> Vec<Vendor> {
    vec![]
}
