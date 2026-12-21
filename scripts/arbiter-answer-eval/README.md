# Retained agent-study tools

`session_study.py` and `session_measures.py` read the retained session folders
described in the [study-data retention record](../../docs/history/campaigns/arbiter/study-data-retention.md).
The folder includes their imports and dependencies of the [Bearing study tools](../bearing-study/README.md).

The study working set reads the two frozen source snapshots from `sources/` under the campaign directory. Set `AIRK_STUDY_SOURCES` when those snapshots are stored elsewhere.

The other scripts read recorded sessions, tasks and snapshots. None starts AIRK, an agent or a model.
[tool_names.py](tool_names.py) also names the public tools for `scripts/check-service-clients.py`.

AIRK 1.10 removed the scripts that ran and graded new agent sessions. They
started an AIRK test image that no longer exists and called retired commands.
Read them, and the complete evaluation workflow, with
`git show 609d3ae1e:scripts/arbiter-answer-eval/README.md`.
