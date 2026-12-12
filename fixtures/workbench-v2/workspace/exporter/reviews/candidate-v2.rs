// SPDX-License-Identifier: Apache-2.0
// Scenario patch under review. src/csv.rs is unchanged.
// v2 writes the bank posting date. v1 still writes three columns.

pub struct PayoutV2 {
    pub id: String,
    pub amount: String,
    pub bank_posting_date: String,
}

pub fn write_payout_row_v2(payout: &PayoutV2) -> Vec<String> {
    let mut row = Vec::new();
    row.push(payout.id.to_string());
    row.push(payout.bank_posting_date.clone());
    row.push(payout.amount.clone());
    debug_assert_eq!(row.len(), 3);
    row
}
