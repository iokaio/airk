// SPDX-License-Identifier: Apache-2.0
use super::*;

fn integer(mut value: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    while value >= 128 {
        bytes.push(value as u8 | 128);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}
fn field(number: u64, bytes: &[u8]) -> Vec<u8> {
    [
        integer(number * 8 + 2),
        integer(bytes.len() as u64),
        bytes.to_vec(),
    ]
    .concat()
}
fn tensor(name: &str, offset: &str, length: &str) -> Vec<u8> {
    let mut bytes = vec![112, 1]; // TensorProto data_location = EXTERNAL.
    for (key, value) in [("location", name), ("offset", offset), ("length", length)] {
        bytes.extend(field(
            13,
            &[field(1, key.as_bytes()), field(2, value.as_bytes())].concat(),
        ));
    }
    bytes
}
fn model(tensor: &[u8]) -> Vec<u8> {
    field(7, &field(5, tensor))
}
fn files() -> BTreeMap<String, u64> {
    BTreeMap::from([("weights.data".into(), 64)])
}

#[test]
fn full_verified_external_ranges_are_admitted_without_filesystem_reads() -> Result<()> {
    assert_eq!(
        validate(&model(&tensor("weights.data", "16", "32")), &files())?,
        BTreeSet::from(["weights.data".into()])
    );
    Ok(())
}
#[test]
fn external_paths_and_unregistered_files_refuse_before_native_loading() {
    for name in [
        "../before",
        "/private/file",
        "D:\\private",
        "dir/file",
        "https://source",
        "unknown.data",
    ] {
        assert!(
            validate(&model(&tensor(name, "0", "32")), &files()).is_err(),
            "{name}"
        );
    }
}
#[test]
fn overflow_outside_ranges_and_ambiguous_raw_tensor_data_refuse() {
    for (offset, length) in [
        ("64", "1"),
        ("18446744073709551615", "2"),
        ("-1", "1"),
        ("0", "0"),
    ] {
        assert!(validate(&model(&tensor("weights.data", offset, length)), &files()).is_err());
    }
    let mut data = tensor("weights.data", "0", "32");
    data.extend(field(9, b"raw"));
    assert!(validate(&model(&data), &files()).is_err());
}
#[test]
fn nested_graph_and_sparse_tensor_references_get_the_same_admission() {
    let bad = tensor("../private", "0", "1");
    // Model.graph -> Graph.node -> Node.attribute -> Attribute.graph -> initializer.
    let nested = field(7, &field(1, &field(5, &field(6, &field(5, &bad)))));
    assert!(validate(&nested, &files()).is_err());
    let sparse = field(7, &field(15, &field(1, &bad)));
    assert!(validate(&sparse, &files()).is_err());
}
#[test]
fn duplicate_properties_unused_assets_and_unreviewed_graph_roots_refuse() {
    let mut data = tensor("weights.data", "0", "32");
    data.extend(field(
        13,
        &[field(1, b"location"), field(2, b"weights.data")].concat(),
    ));
    assert!(validate(&model(&data), &files()).is_err());
    assert!(validate(&field(7, b""), &files()).is_err());
    for tag in [20, 25] {
        assert!(validate(&field(tag, b""), &BTreeMap::new()).is_err());
    }
}
#[test]
fn truncated_overflowing_and_group_wire_fields_are_refused() {
    for bytes in [vec![58, 127], vec![255; 11], vec![59], vec![0]] {
        assert!(validate(&bytes, &BTreeMap::new()).is_err());
    }
}
