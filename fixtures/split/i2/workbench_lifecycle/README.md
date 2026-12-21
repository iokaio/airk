# Workbench lifecycle semantic cases

The native host that emitted these files is deleted (Trim T03c). Both files stay
only until their last readers go: the browser tests of the old Workbench and the
local endpoint tests.

- `cases.json` holds the frames and outcomes of the 1.9 owner protocol
  (`airk.i2.workbench-lifecycle-cases/1`). Its
  [emitting test](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/tests/workbench_lifecycle_cases.rs) is in the
  history. Nothing regenerates the file.
- `agent_permissions.json` holds the 1.9 permission reviews.
