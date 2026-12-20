// SPDX-License-Identifier: Apache-2.0
//! Builds an Office package from its XML parts as a ZIP with stored entries.

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

pub fn package(parts: &[(&str, &str)]) -> Vec<u8> {
    let u16s = |out: &mut Vec<u8>, values: &[u16]| {
        for value in values {
            out.extend_from_slice(&value.to_le_bytes());
        }
    };
    let u32s = |out: &mut Vec<u8>, values: &[u32]| {
        for value in values {
            out.extend_from_slice(&value.to_le_bytes());
        }
    };
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, text) in parts {
        let offset = out.len() as u32;
        let size = text.len() as u32;
        for (header, entry) in [(&mut out, false), (&mut central, true)] {
            u32s(header, &[if entry { 0x0201_4b50 } else { 0x0403_4b50 }]);
            if entry {
                u16s(header, &[20]); // version made by
            }
            u16s(header, &[20, 0, 0, 0, 0x21]); // version, flags, stored, time, date
            u32s(header, &[crc32(text.as_bytes()), size, size]);
            u16s(header, &[name.len() as u16, 0]); // name, extra
            if entry {
                u16s(header, &[0, 0, 0]); // comment, disk, internal attributes
                u32s(header, &[0, offset]); // external attributes, local header
            }
            header.extend_from_slice(name.as_bytes());
        }
        out.extend_from_slice(text.as_bytes());
    }
    let offset = out.len() as u32;
    let entries = parts.len() as u16;
    out.extend_from_slice(&central);
    u32s(&mut out, &[0x0605_4b50]);
    u16s(&mut out, &[0, 0, entries, entries]);
    u32s(&mut out, &[central.len() as u32, offset]);
    u16s(&mut out, &[0]);
    out
}
