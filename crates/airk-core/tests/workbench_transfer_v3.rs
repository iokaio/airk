// SPDX-License-Identifier: Apache-2.0
//! Independent portable transfer digests and compatibility vectors.

use airk_core::workbench_records::transfer::{Bundle, OmittedCitation, Refusal};

const LEGACY: &str = include_str!("fixtures/workbench_records/transfer-v2.json");
const COMPLETE: &str = include_str!("fixtures/workbench_records/transfer-v3.json");
const PARTIAL: &str = include_str!("fixtures/workbench_records/transfer-v3-partial.json");

#[test]
fn workbench_transfer_v3_retained_bundle_bytes() -> anyhow::Result<()> {
    for (wire, digest, v3) in [
        (
            LEGACY,
            "cf24983b1e00055e6bb1c05170b2cc69609de0cde04bd3c3acfe01068602cc03",
            false,
        ),
        (
            COMPLETE,
            "c781f22be47db8e0bb764f47a766130d1db1522db4e068a406d52126abcc5c67",
            true,
        ),
        (
            PARTIAL,
            "42746f82da46cc559da45b700939ed59a79073ce4e00732b6d9c3f17cf065fad",
            true,
        ),
    ] {
        let decoded = Bundle::decode(wire.as_bytes())?;
        assert_eq!(decoded.encode()?, wire.trim_end_matches('\n').as_bytes());
        assert_eq!(decoded.digest().to_string(), digest);
        assert_eq!(decoded.is_v3(), v3);
    }
    let complete = Bundle::decode(COMPLETE.as_bytes())?;
    let mut items = complete.items();
    let (_, note) = items.next().unwrap();
    assert_eq!(note.references[0].id, note.references[1].id);
    assert_eq!(note.locators[0].source_relative_path, "docs/export.md");
    assert_eq!(note.locators[1].source_relative_path, "docs/export.md");
    assert_eq!(
        note.locators[0].origin_scope.unwrap().to_string(),
        "3bee6e20c7ea901de56a8eae94085fe698b3a2899165d7bc3ac80f020e192df4"
    );
    assert_eq!(
        note.locators[1].origin_scope.unwrap().to_string(),
        "b0948bfe33c4f1641d079bdb80b317aa58c8e114c56a8d2716f3e8349b95141f"
    );
    assert_ne!(note.locators[0].publication, note.locators[1].publication);
    assert_eq!(
        items.next().unwrap().0.bytes()?,
        Bundle::decode(LEGACY.as_bytes())?
            .items()
            .next()
            .unwrap()
            .0
            .bytes()?
    );
    let (_, trail) = items.next().unwrap();
    assert_eq!(trail.locators, [note.locators[1].clone()]);
    let partial = Bundle::decode(PARTIAL.as_bytes())?;
    assert!(partial.items().next().is_none());
    assert_eq!(partial.omissions().len(), 2);
    assert!(matches!(
        partial.omissions()[0].citations[1],
        OmittedCitation::Withheld { ordinal: 1, .. }
    ));
    assert!(matches!(
        partial.omissions()[1].citations[0],
        OmittedCitation::Withheld { ordinal: 0, .. }
    ));
    Ok(())
}

#[test]
fn workbench_transfer_v3_refuses_tampered_omissions_and_future_versions() {
    let tampered = PARTIAL.replacen("docs/export.md", "docs/changed.md", 1);
    assert!(matches!(
        Bundle::decode(tampered.as_bytes()),
        Err(Refusal::ManifestMismatch)
    ));
    let unknown = COMPLETE.replacen("airk.workbench.transfer/3", "airk.workbench.transfer/4", 1);
    assert!(matches!(
        Bundle::decode(unknown.as_bytes()),
        Err(Refusal::UnsupportedBundleVersion)
    ));
    let downgraded = COMPLETE.replacen("airk.workbench.transfer/3", "airk.workbench.transfer/1", 1);
    assert!(matches!(
        Bundle::decode(downgraded.as_bytes()),
        Err(Refusal::BundleMalformed)
    ));
}
