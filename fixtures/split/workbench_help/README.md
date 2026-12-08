# Workbench Help qualification fixtures

These reviewed expectations cover the committed Workbench slice and call out
dependencies that are still pending. Edit the roster after the corresponding
surface decision. Do not regenerate it from the Help catalog or the checker.

Run `python scripts/dev/check-workbench-help.py --check` from the repository.
The checker compares this matrix to command and action registrations,
native contracts, and the release Help manifest. It prints each pending row.
Use `--require-complete` for Phase 4 closure. The unit controls remove a
mapping from a shipped service and remove a registration and its mapping
while retaining the expectation. Both must fail.

`no-project.json` is the independent no-project fixture. Reuse its literal
query and expected guide, section and success text on each applicable
surface. Use the installed publication identity in the receipt. This fixture
contains only product Help expectations. `ranking.json` holds the separate
top-three questions for the committed native Help tasks.

Read the [Help plan](../../../docs/campaigns/workbench-v2/help-plan.md) for candidate,
transport and installed acceptance cases.
