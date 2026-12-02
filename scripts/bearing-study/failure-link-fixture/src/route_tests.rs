// SPDX-License-Identifier: Apache-2.0
#[test]
fn fails() {
    let computed = crate::calculator::calculate_total();
    assert_eq!(computed, 1, "intentional route fixture failure after edit");
}
