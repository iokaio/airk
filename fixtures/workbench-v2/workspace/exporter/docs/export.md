# Payout export notes

The v1 CSV writer lives in src/csv.rs.

v1 writes three columns.

The settlement date column currently uses the submission date.

The Payments spec is a separate root.

Time zone note:
Dates in the CSV are written in the account’s time zone.

That note does not define which calendar date the settlement column carries.

The bank posting date is stated in the Payments workbook.

Open the Payments workbook cell Payouts!D18 for the field definition.

This note is not a substitute for that cell.
