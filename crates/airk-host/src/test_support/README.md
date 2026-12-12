# Native component test fixtures

Use `airk_host::test_support::tempdir()` to create a unique scratch directory
under the native temporary parent. Keep the returned owner alive until the test
finishes. On macOS the helper resolves the temporary parent so native no-follow
readers can open the fixture even when Darwin returns a `/var/folders` path.
Construct the test's paths from the returned directory. Tests can still create
links below that directory to exercise refusal.

Use `temp_base()` when a test needs the native temporary parent itself, for
example to leave a diagnostic file available after a failed assertion.
