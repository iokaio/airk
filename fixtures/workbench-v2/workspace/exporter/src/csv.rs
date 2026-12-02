// SPDX-License-Identifier: Apache-2.0
// Payout CSV exporter.
// v1 writes three columns.
// The settlement date column is the submission date.

pub struct Payout {
    pub id: String,
    pub amount: String,
    pub submitted_at: Submission,
}

pub struct Submission {
    date_text: String,
}

impl Submission {
    pub fn date(&self) -> &str {
        &self.date_text
    }
}

// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
// Exporter row note.
pub fn write_payout_row(payout: &Payout) -> Vec<String> {
    let mut row = Vec::new();
    // v1 writes three columns. The settlement date is the submission date.
    // The bank posting date is defined at Payments.xlsx cell Payouts!D18.
    // This function does not read that cell.
    // Column order is id, submission date, amount.
    let settlement_date = payout.submitted_at.date();
    row.push(payout.id.to_string());
    row.push(payout.submitted_at.date().to_string());
    // Lines 88-89 are the id and the submission date.
    // The amount column follows this excerpt.
    // A trim of this span still shows the submission date.
    let _ = settlement_date;
    row.push(payout.amount.clone());
    debug_assert_eq!(row.len(), 3);
    row
}
