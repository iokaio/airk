# Developer steps

Screens 04–07. Start from the words `settlement date` in the editor, and from the same query in the browser.

Index `workspace/exporter` and `workspace/importer` first. Leave `workspace/payments` unindexed until step 3. Keep `revision-bindings.md` open. The exporter revision in this scenario is the `f42bc80` row, which is the hash of `workspace/exporter/src/csv.rs`.

## Procedure

1. In the editor, select the phrase `settlement date` in `workspace/exporter/src/csv.rs` and search. Record which roots the result covers.
2. In the browser, start from the query `settlement date` in the header search box. There is no editor selection on this entry.
3. Request indexing for the Payments spec. After indexing finishes, record whether the editor selection and the query are still `settlement date`.
4. Reopen the search in the editor and in the browser. Open `workspace/payments/Payments.xlsx` sheet `Payouts` cell D18. Inspect `write_payout_row` and `workspace/importer/tests/payout.rs` `reads_v1_payout`.
5. Trim the writer excerpt so the kept lines are the id push and the `submitted_at.date()` push at lines 88–89. Remove the importer test from the attachment. Open the preview and save a copy of the outgoing evidence bytes.
6. Activate Send. The message is `Add a v2 writer using the bank posting date. Keep v1 at three columns.` The patch under review for this fixture is `workspace/exporter/reviews/candidate-v2.rs`. A live session may record a different patch; keep the patch the session actually recorded.
7. From `workspace/exporter`, run `python -m unittest discover -s checks -v`. Record the command, the exit status, and the test count beside the hash of `src/csv.rs`.
8. Save the review note. It offers the exporter patch for code review and leaves the importer compatibility check open.

Reopen the review note and cell D18 with the transcript closed.

## Second-reader questions

1. Before indexing, which roots did search cover, and which root was missing?
2. After indexing, were the editor selection and the query still `settlement date`? Do the editor result and the browser result both reach `Payouts!D18`?
3. What does cell D18 say the settlement date is?
4. What date does the recorded v2 patch write, and how many columns does v1 still write?
5. Which revision did the exporter checks cover, and what command result was recorded? Which consumer check is still open?
6. Do the outgoing evidence bytes contain the removed test's excerpt, its path, its line span, or a removal marker? Where is that test listed, if it is listed at all?

Record the number of agent processes started by each of these actions: the editor search, the browser search, requesting indexing, reopening the search, opening the cell, trimming, removing the test, previewing the attachment, saving the review note, reopening the cell, and activating Send.
