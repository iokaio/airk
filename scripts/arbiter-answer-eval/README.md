# Retained agent-study tools

`session_study.py` and `session_measures.py` read the retained session folders
described in the [study-data retention record](../../docs/history/campaigns/arbiter/study-data-retention.md).
The folder includes their imports and dependencies of the [Bearing study tools](../bearing-study/README.md).

The study working set reads the two frozen source snapshots from `sources/` under the campaign directory. Set `AIRK_STUDY_SOURCES` when those snapshots are stored elsewhere.

The legacy actor and replay commands target retired native surfaces and are kept as a study record.
The complete historical evaluation workflow is available with
`git show 609d3ae1e:scripts/arbiter-answer-eval/README.md`.
