# VS Code Workbench search probe

This Phase 2 probe starts one owner-private, debug `airk`/`airkctl` pair and an
isolated VS Code editor. It copies `fixtures/workbench-v2/workspace`, admits and
indexes only `exporter` and `importer`, leaves `payments` unindexed, and runs the
actual `WorkbenchSearchPanel` plus `AirkctlSession` code from `out/`.

The assertions come from `fixtures/workbench-v2/README.md` and
`fixtures/workbench-v2/developer/steps.md`: the retained `settlement date` query
must return Exporter source/doc evidence, report complete coverage for the two
indexed roots, and show Payments as an explicit missing-index action. The script
starts no agent CLI and writes all state, logs and editor profiles under its fresh
`--run-root`.