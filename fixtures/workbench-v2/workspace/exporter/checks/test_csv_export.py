# SPDX-License-Identifier: Apache-2.0
"""Runnable checks for the v1 payout writer. They do not run the importer."""

import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = (ROOT / "src" / "csv.rs").read_text(encoding="utf-8")


def write_payout_row_v1(payout):
    return [payout["id"], payout["submitted_at"], payout["amount"]]


class CsvExportChecks(unittest.TestCase):
    def sample(self):
        return {
            "id": "p-1",
            "submitted_at": "2024-03-01",
            "amount": "10.00",
            "bank_posting_date": "2024-03-04",
        }

    def test_writer_function_present(self):
        self.assertIn("pub fn write_payout_row", SOURCE)

    def test_settlement_uses_submission_date(self):
        self.assertIn("payout.submitted_at.date()", SOURCE)

    def test_v1_asserts_three_columns(self):
        self.assertIn("debug_assert_eq!(row.len(), 3)", SOURCE)

    def test_v2_writer_is_absent_from_v1_source(self):
        self.assertNotIn("write_payout_row_v2", SOURCE)

    def test_model_row_uses_submission_date(self):
        row = write_payout_row_v1(self.sample())
        self.assertEqual(row[1], "2024-03-01")
        self.assertNotEqual(row[1], self.sample()["bank_posting_date"])

    def test_model_row_has_three_string_columns(self):
        row = write_payout_row_v1(self.sample())
        self.assertEqual(len(row), 3)
        self.assertTrue(all(isinstance(value, str) for value in row))


if __name__ == "__main__":
    unittest.main()
