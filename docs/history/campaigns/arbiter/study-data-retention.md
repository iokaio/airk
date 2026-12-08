# Retained study data

Set 29 November 2026 at the user's request. The paid and free agent-study
data is the baseline for later work in
[coding-playbook.md](../bearing/coding-playbook.md),
[developer-work-playbook.md](../bearing/developer-work-playbook.md) and
[product-roadmap.md](../bearing/product-roadmap.md). It must survive every
D: cleanup.

## Protected folders

All under the private campaign folder
`artifacts/v190/final-plan/exec-20261116T052942Z/answer-eval-r1/`. Each holds
a `RETAINED-STUDY-DATA.json` marker.

| Folder | What it holds |
| --- | --- |
| `agent-cost/` | Every paid and replayed actor series: baseline, E2E, Aardvark through Dragonfly, Egret, Firefly, Gecko, Heron (all parts), with client streams, session receipts, invoices, hook records, patches and grades |
| `study/` | Frozen tasks and their check proofs, snapshots, hand-written Gecko maps, Heron matched inputs, blind grading packets and verdicts, native fixture seals and replays, probes, accuracy and catalog receipts |
| `sessions/` | Earlier session folders the transcript coding (`session_study.py`, `session_measures.py`) reads |

## Rules

- Do not delete, move or prune these folders, or anything inside them, to
  recover space. Choose other disk savings first; if none remain, stop and ask
  the user.
- The only children that may be removed are regenerable ones, after the run
  that owns them has settled: `*.index-data` folders (index copies rebuilt from
  a snapshot), `study/heron/rebuild-*/target` (Cargo output) and `tmp` build
  scratch. Keep every receipt, stream, binary named in a seal, and grade.
- New series and study receipts go inside these folders, so they are covered
  as they are written.
- The data is private (task text and private source excerpts). It stays local
  and is never published or committed. Analyses that reuse it commit only
  derived figures, as the study pages already do.
