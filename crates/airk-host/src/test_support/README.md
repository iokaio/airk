# Native component test fixtures

Use `airk_host::test_support::tempdir()` to create a unique scratch directory
under the native temporary parent. Keep the returned owner alive until the test
finishes. On macOS and Linux the helper resolves the temporary parent so native
no-follow readers can open the fixture when Darwin returns a `/var/folders`
path or a Linux `TMPDIR` sits behind a link. Windows keeps the original spelling.
Construct the test's paths from the returned directory. Tests can still create
links below that directory to exercise refusal.

Use `temp_base()` when a test needs the native temporary parent itself, for
example to leave a diagnostic file available after a failed assertion.

Use `scaled_wait(Duration)` for fixture deadlines that wait for events such
as service startup or indexing completion. `AIRK_TEST_TIME_SCALE` is a
positive integer multiplier with a default of 1. Keep product request budgets
and timing assertions independent of the scale.
