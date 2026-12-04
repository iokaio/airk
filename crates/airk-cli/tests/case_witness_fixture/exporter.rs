// SPDX-License-Identifier: Apache-2.0
//! Standalone native fixture producer. No dependency or path outside std I/O.
use std::io::{self, Read, Write};

fn main() -> io::Result<()> {
    assert_eq!(std::env::args().nth(1).as_deref(), Some("manuscript_docx"));
    let mut fixture = String::new();
    io::stdin().read_to_string(&mut fixture)?;
    let escaped = fixture
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let document = format!(
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t xml:space="preserve">{escaped}</w:t></w:r></w:p></w:body></w:document>"#
    );
    let types = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    let relationships = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    io::stdout().write_all(&stored_zip([
        ("[Content_Types].xml", types),
        ("_rels/.rels", relationships),
        ("word/document.xml", &document),
    ]))
}

fn stored_zip<const COUNT: usize>(entries: [(&str, &str); COUNT]) -> Vec<u8> {
    let mut archive = Vec::new();
    let mut directory = Vec::new();
    for (name, text) in entries {
        let local_offset = archive.len() as u32;
        let checksum = crc32(text.as_bytes());
        let size = text.len() as u32;
        let name_size = name.len() as u16;
        u32le(&mut archive, 0x04034b50);
        for field in [20, 0, 0, 0, 0x21] {
            u16le(&mut archive, field);
        }
        for field in [checksum, size, size] {
            u32le(&mut archive, field);
        }
        u16le(&mut archive, name_size);
        u16le(&mut archive, 0);
        archive.extend_from_slice(name.as_bytes());
        archive.extend_from_slice(text.as_bytes());

        u32le(&mut directory, 0x02014b50);
        for field in [20, 20, 0, 0, 0, 0x21] {
            u16le(&mut directory, field);
        }
        for field in [checksum, size, size] {
            u32le(&mut directory, field);
        }
        for field in [name_size, 0, 0, 0, 0] {
            u16le(&mut directory, field);
        }
        u32le(&mut directory, 0);
        u32le(&mut directory, local_offset);
        directory.extend_from_slice(name.as_bytes());
    }
    let offset = archive.len() as u32;
    let length = directory.len() as u32;
    archive.extend_from_slice(&directory);
    u32le(&mut archive, 0x06054b50);
    for field in [0, 0, COUNT as u16, COUNT as u16] {
        u16le(&mut archive, field);
    }
    u32le(&mut archive, length);
    u32le(&mut archive, offset);
    u16le(&mut archive, 0);
    archive
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut sum = u32::MAX;
    for byte in bytes {
        sum ^= u32::from(*byte);
        for _ in 0..8 {
            sum = if sum & 1 == 0 {
                sum >> 1
            } else {
                (sum >> 1) ^ 0xedb88320
            };
        }
    }
    !sum
}

fn u16le(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}
fn u32le(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}
