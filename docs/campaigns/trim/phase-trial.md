# Phase trial: code the whole phase, then test once (Decision 181)

The owner asked to try Decision 181 for three phases and compare progress with the earlier per-slice approach. Under the per-slice approach, each slice ran its affected tests and the coordinator ran a full validation before landing. Under Decision 181, each step lands when it compiles and passes source review, and one pair tests and repairs the whole phase.

## What is measured

For each phase:
- elapsed time from the first coding dispatch to the phase-pass commit;
- the number of coding steps landed, and the median time from dispatch to landing per step;
- test-and-repair time, rounds, and failures found at the phase run, each attributed to a step;
- Cargo and test runs, with wall time from the receipts;
- reviewer rounds per step;
- coordinator reruns caused by script or command errors.

## Per-slice baseline (Foundation, first part)

The source is the `feat/1.10-trim` commit times (MST) and the Trim ledger. The Run started on 18 December at about 23:00 MST. The last per-slice landing was T05a at 02:58 MST on 20 December, about 28 hours later.

| Landing | Time (MST) | Commit |
| --- | --- | --- |
| T02 native read and scoped CLI | 19 Dec 08:37 | 377c07a3c |
| T03b browser callers | 19 Dec 09:44 | d70c0c563 |
| T03a CLI and editor callers | 19 Dec 12:00 | 1db6bd124 |
| T03b service boundary | 19 Dec 12:50 | 3bdc26bcc |
| T04a PDF exclusion | 19 Dec 13:32 | 9c9dfc8c4 |
| T04a OCR producer | 19 Dec 14:22 | 1101935c2 |
| T04a PDF worker | 19 Dec 16:08 | 879d51d6b |
| T04b GTE scoring | 19 Dec 17:05 | 1fe8c2844 |
| T03 VS Code regressions | 19 Dec 19:16 | f552f3532 |
| T04c local inference and vectors | 20 Dec 02:00 | beae267b9 |
| T05a fresh managed storage | 20 Dec 02:58 | 05edf4f56 |

That is 11 code landings in about 28 hours. The slowest slice, T04c, took four correction rounds and repeated native test runs, including three coordinator reruns caused by script errors. Test-run counts and Cargo wall time for the baseline still need to be taken from the receipts.

## Trial phases

| Phase | First dispatch | Steps landed | Phase pass | Elapsed | Failures at phase run | Pushed |
| --- | --- | --- | --- | --- | --- | --- |
| Foundation, rest (C5 r1, T05b r3, T04d, T04r repairs) | 20 Dec, about 10:30Z under Decision 181 | T05b r3 landed 20 Dec (review about 40 min after freeze, no coordinator rebuild); C5 landed 20 Dec (r1 compile gate, review ACCEPT, r2 rebase onto T05b with regenerated assets, no re-review); T04r landed 20 Dec (candidate 1 CORRECT on three weakened tests, correction r1 ACCEPT); T04d landed 20 Dec (candidate CORRECT on five static-check failures, correction r1 ACCEPT); C6 landed 20 Dec 05:40 MST (compile gate, review ACCEPT on the first candidate) | Passed 20 Dec about 15:22Z. One pair (T04r, Sol) made one complete run, one repair batch (55 paths) and one confirming run: 6,176 passed, 69 skipped. Review ACCEPT on the first candidate, no blockers | About 4.9 h from the first Decision 181 dispatch | Run 1: 56 Rust failures (12 harness usage setting) and 24 Python failures plus 19 errors; also the VS Code, Admin, rustfmt and canary items | Yes, with this commit |
| CLI and evidence (T06 to T11) | pending | | | | | |
| Applications and distribution (T12 to T14) | pending | | | | | |
| Agent access and guides (T15 to T16) | pending | | | | | |

Decision 187 merges the last three rows into one test-and-repair round after T16. They are reported together, and the comparison states that the size of the round differs.

The owner extended the approach to every remaining phase on 20 December ("do it all the rest of the way with this new approach"). The coordinator writes the comparison after each phase and a summary after T16.
