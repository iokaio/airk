// SPDX-License-Identifier: Apache-2.0
//! The stored file-check record.
use super::*;

#[test]
fn the_record_is_canonical_and_bounded() -> Result<()> {
    let record = FileChecks {
        version: 1,
        inputs: Sha256Digest::from_bytes([0x11; 32]),
        full_read_unix_ms: Some(10_000),
        due_unix_ms: None,
        checked_unix_ms: Some(20_000),
    };
    let bytes = record.encode()?;
    assert_eq!(
        String::from_utf8(bytes.clone())?,
        format!(
            r#"{{"version":1,"inputs":"{}","full_read_unix_ms":10000,"checked_unix_ms":20000}}"#,
            "11".repeat(32)
        )
    );
    assert_eq!(FileChecks::decode(&bytes)?, record);
    let spaced = String::from_utf8(bytes)?.replace(',', ", ");
    assert!(FileChecks::decode(spaced.as_bytes()).is_err());
    assert!(
        FileChecks {
            version: 2,
            ..record
        }
        .encode()
        .is_err()
    );
    assert!(FileChecks::decode(br#"{"version":1,"inputs":"00","extra":1}"#).is_err());
    Ok(())
}

#[test]
fn what_a_batch_writes_is_charged_with_its_paths_and_reasons() -> Result<()> {
    use crate::index::{FileStat, Refusal};
    let stat = FileStat {
        size: 1,
        modified_ns: 2,
        changed_ns: 3,
        file_id: vec![7; 24],
        rules: Sha256Digest::from_bytes([0x22; 32]),
    };
    // Three integers of 8 bytes, the identity and the rules digest.
    assert_eq!(stat.stored_bytes(), 24 + 24 + 32);
    let observed = ObservedFiles {
        stats: vec![("a.rs".into(), Some(stat.clone())), ("b.rs".into(), None)],
        refusals: vec![
            (
                "c.bin".into(),
                Some(Refusal {
                    cause: "format".into(),
                    reason: "binary data".into(),
                    stat,
                }),
            ),
            ("d.bin".into(), None),
        ],
        ..Default::default()
    };
    assert_eq!(
        observed.growth()?,
        (4 + 80) + 4 + (5 + 6 + 11 + 80) + 5,
        "values, cleared values, a refusal and a forgotten one"
    );
    assert!(observed.meta()?.is_empty());
    let produced = ObservedFiles {
        produced: true,
        ..Default::default()
    };
    assert_eq!(
        produced.meta()?,
        [(
            PRODUCER_KEY.to_owned(),
            airk_core::EXTRACTOR_VERSION.as_bytes().to_vec()
        )]
    );
    assert_eq!(
        produced.growth()?,
        (PRODUCER_KEY.len() + airk_core::EXTRACTOR_VERSION.len()) as u64
    );
    Ok(())
}
