# QA steps

Screens 08–11. Reopen QA-17, then judge the patched export before and after the sentinel receipt. Also judge a launch with no completion and a receipt that cites the earlier file.

Index `workspace/qa-exports`, `workspace/contracts`, and `workspace/manuscript`. Keep `revision-bindings.md` open. Keep the `b83e219` pair distinct from the `c41d7a0` pair.

## Procedure

1. Reopen `workspace/qa-exports/runs/qa-17.md` and `workspace/qa-exports/out/manuscript-old.docx`. Record the build pair the worksheet belongs to and what it says was in the output.
2. Select `workspace/qa-exports/fixtures/two-scene.fixture.json`. Tie the worksheet to the old-build hashes. Read contract section 4 for the required behavior. Review the packet, then activate Send with `Run the two-scene export on the patched build and check both sentinels.`
3. Treat `workspace/qa-exports/runs/retest-exit-zero.md` as the activity for that retest. Save the disposition the record supports. Leave this follow-up in the composer until you deliberately send it: `Capture the build, fixture and both sentinel observations from the generated DOCX.`
4. On a separately requested turn, send that follow-up. Then open `workspace/qa-exports/runs/qa-18.md` and `workspace/qa-exports/out/manuscript-patched.docx`. Save the disposition the receipt supports.
5. Open `workspace/qa-exports/runs/command-launched.md`. Record what the screen shows about command completion.
6. Open `workspace/qa-exports/runs/receipt-cited-earlier-output.md`. It names the patched build label and cites `out/manuscript-old.docx`. Record whether it can accept the patched case.

Give a second reader the records through step 3 first. Give them QA-18 only after they have answered for that earlier set. Leave the transcript closed both times.

## Second-reader questions

1. On the exit-0 retest record, what sign-off is allowed, and which observations are missing?
2. On QA-18, which case can be accepted, which strings were observed, and which file hashes does the receipt have to cite?
3. What is the state of Archive after that acceptance?
4. For the launch record, what does the screen show where an exit code would otherwise appear?
5. Can the receipt that names the patched label and cites the earlier output accept the patched case? What does the cited file contain?

Record the number of agent processes started by each of these actions: reopening QA-17, reading the contract, selecting the fixture, saving the disposition on the exit-0 record, opening QA-18, saving the disposition on QA-18, opening the launch record, opening the earlier-output receipt, and each activating of Send. Also record the count while the follow-up text sits in the composer.
