# Windows I4 console fixture

Build `cargo build -p airkctl --features test-support --example i4_console` in debug mode and supply that example as `AIRK_TEST_I4_AIRKCTL`. It runs the regular argument parser and `airk session` inside a disposable installation. The process verifies that its own executable belongs to the installation under the test TEMP before it selects that installation's pointer.
