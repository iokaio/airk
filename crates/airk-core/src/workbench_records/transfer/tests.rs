// SPDX-License-Identifier: Apache-2.0
//! Retained Workbench v2 wire examples with independently specified bytes.

use super::*;
use serde_json::Value;

const INPUT: &str =
    include_str!("../../../tests/fixtures/workbench_records/transfer-single-v3.json");
const EXPECTED: &str =
    include_str!("../../../tests/fixtures/workbench_records/transfer-cases-v3.json");

#[test]
fn retained_transfer_manifest_and_origin_digests() -> anyhow::Result<()> {
    let expected: Value = serde_json::from_str(EXPECTED)?;
    let bundle = Bundle::decode(INPUT.as_bytes())?;
    assert_eq!(
        bundle.encode()?,
        INPUT.as_bytes().strip_suffix(b"\n").unwrap()
    );
    assert_eq!(bundle.digest().to_string(), expected["manifest_digest"]);
    for scope in ["A", "B"] {
        let input = &expected["scope_inputs"][scope];
        let index = IndexId::from_identity(
            input["native_index_incarnation"]
                .as_str()
                .unwrap()
                .parse()?,
        );
        let root = SourceRootId::from_identity(
            input["native_root_incarnation"].as_str().unwrap().parse()?,
        );
        let origin = origin_scope(input["catalog_namespace"].as_str().unwrap().parse()?, index);
        assert_eq!(origin.to_string(), input["origin_scope"]);
        assert_eq!(root_scope(origin, root).to_string(), input["root_scope"]);
    }
    assert_eq!(bundle.items().count(), 8);
    let source = expected["source_utf8"].as_str().unwrap();
    assert_eq!(
        raw_digest(source.as_bytes()).to_string(),
        expected["source_digest"]
    );
    Ok(())
}

#[test]
fn workbench_transfer_refuses_v1_before_decoding_items() {
    let v1 = include_bytes!("../../../tests/fixtures/workbench_records/transfer-v1.json");
    for bytes in [v1.as_slice(), br#"{"schema":"airk.workbench.transfer/1"}"#] {
        let refusal = Bundle::decode(bytes).err().expect("v1 refused");
        assert_eq!(refusal, Refusal::UnsupportedBundleV1);
        assert_eq!(refusal.code(), "unsupported_bundle_version");
        assert!(refusal.to_string().contains("airk.workbench.transfer/1"));
        assert!(refusal.to_string().contains("airk.workbench.transfer/3"));
    }
}

#[test]
fn retained_transfer_refusals() {
    let changed = INPUT.replacen("Release QA", "Release QB", 1);
    assert!(matches!(
        Bundle::decode(changed.as_bytes()),
        Err(Refusal::ManifestMismatch)
    ));
    let bad = format!("{}{}", "[".repeat(33), "]".repeat(33));
    assert!(matches!(
        Bundle::decode(bad.as_bytes()),
        Err(Refusal::BundleLimit)
    ));
    let duplicate = INPUT.replacen(
        r#""schema":"airk.workbench.transfer/3""#,
        r#""schema":"airk.workbench.transfer/3","schema":"airk.workbench.transfer/3""#,
        1,
    );
    assert!(matches!(
        Bundle::decode(duplicate.as_bytes()),
        Err(Refusal::BundleMalformed)
    ));
}
