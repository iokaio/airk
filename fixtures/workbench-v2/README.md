# Workbench v2 role fixtures

This directory is the invented workspace for the four Workbench tracks. Index the six roots below, follow one step script, and leave the second-reader questions with the saved record.

The architect, QA, and writer tracks share the Manuscript contract, the writer, and the QA notes. The developer track uses the exporter, the importer check, and the Payments workbook. Those sources cite one another, so they live in one workspace.

## Inputs

Index each directory as its own root. Index only these roots.

| Path | Story name |
| --- | --- |
| `workspace/contracts` | Contracts |
| `workspace/manuscript` | Manuscript |
| `workspace/exporter` | Exporter |
| `workspace/importer` | Importer |
| `workspace/payments` | Payments spec |
| `workspace/qa-exports` | QA exports |

The developer steps begin with Exporter and Importer indexed and with Payments spec unindexed. The other tracks index the roots they open.

`revision-bindings.md` gives the SHA-256 for each file. The storyboard labels `b83e219`, `c41d7a0`, and `f42bc80` each mean the files named there. The strings `r-22c7`, `r-4f2a`, and `r-81d0` were drawn on more than one storyboard file, so cite the file hash instead.

This workspace contains no Archive export.

Locators:

Spacer lines above the cited functions keep the storyboard line numbers on those statements.

- The export-contract heading `4. Manuscript DOCX` follows two page breaks. That placement is the storyboard's page 3. Cite the heading.
- `workspace/manuscript/docs/compatibility.md` line 14 reads `All exports omit scenes marked Cut.`
- `workspace/manuscript/src/docx_writer.rs` lines 231–233 copy every scene. The function occupies lines 210–248. Its header date is 20 November 2026. The contract says it was adopted on 12 November 2026.
- `workspace/exporter/src/csv.rs` lines 81–97 are `write_payout_row`. Lines 88–89 push the id and `submitted_at.date()`.
- `workspace/exporter/docs/export.md` line 12 is the time-zone sentence.
- `workspace/importer/tests/payout.rs` lines 23–41 are `reads_v1_payout`. Line 26 asserts three columns.
- `workspace/payments/Payments.xlsx` sheet `Payouts` cell D18 is the settlement-date definition.
- `workspace/qa-exports/runs/qa-17.md` lines 3–11 are the earlier worksheet.

## Outputs

The workspace already contains the sources, both generated Manuscript DOCX files, the patch under review at `workspace/exporter/reviews/candidate-v2.rs`, and the QA notes. The tester's Workbench records stay outside this directory: the recommendation, the review note, the hold, the receipt acceptance, and the editorial disposition.

From `workspace/exporter`, run the exporter checks with:

```text
python -m unittest discover -s checks -v
```

The suite reads `src/csv.rs` and checks a three-column row whose settlement column is the submission date. It does not compile Rust, and it does not run `reads_v1_payout`.

## Use

Follow one step script.

- `architect/steps.md` covers screens 01–03.
- `developer/steps.md` covers screens 04–07 in the editor and in the browser.
- `qa/steps.md` covers screens 08–11, the exit-0 record, the launch with no completion, and the receipt that cites the earlier output.
- `writer/steps.md` covers screens 12–14.

The numbered screens are examples with fictional data. When a screen shows a revision string, cite the hash in `revision-bindings.md`. Answers to the second-reader questions are held outside this tree.
