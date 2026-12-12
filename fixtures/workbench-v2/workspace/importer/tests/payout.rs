// SPDX-License-Identifier: Apache-2.0
// Importer consumer check for a v1 payout row.
// The exporter suite does not run this function.

fn fields_from_v1_row(row: &str) -> Vec<&str> {
    row.split(',').collect()
}

// Consumer check.
// Consumer check.
// Consumer check.
// Consumer check.
// Consumer check.
// Consumer check.
// Consumer check.
// Consumer check.
// Consumer check.
// Consumer check.
// Consumer check.
// Consumer check.
// Consumer check.
// Consumer check.
fn reads_v1_payout() {
    let row = "p-1,2024-03-01,10.00";
    let fields = fields_from_v1_row(row);
    assert_eq!(fields.len(), 3, "v1 has three columns");
    assert_eq!(fields[0], "p-1");
    assert_eq!(fields[1], "2024-03-01");
    assert_eq!(fields[2], "10.00");
    // The expected v1 shape is three columns.
    // Column two of this fixture row is the submission date.
    // This check does not read Payments.xlsx.
    // Compatibility with a changed exporter output is still open.
    // The exporter patch review does not record this result.
    let _open = true;
    let _ = _open;
    let _name = "reads_v1_payout";
    let _ = _name;
    let _row = row;
    let _ = _row;
}
