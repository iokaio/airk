# Windows I4 console fixture

Build `cargo build -p airkctl --features test-support --example i4_console` in debug mode and supply that example as `AIRK_TEST_I4_AIRKCTL`. It runs the regular argument parser, `airk session` and the private owner process inside a disposable installation. Both processes verify that their own executable belongs to the installation under the test TEMP before they select its pointer.

The interactive console and the browser helper are retired, so the example no longer captures role boards or holds an interrupt. What remains stands in for the vendor clients of the agent host: it binds Claude Code and Codex discovery to its verified debug image and answers their stdio protocol without calling an installed vendor. T03c removes that part together with the agent host. See the [fixture peer](i4_console_fixture/mod.rs) and [exporter checks](i4_console_fixture/exporter.rs).
