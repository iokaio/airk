# Windows I4 console fixture

Build `cargo build -p airkctl --features test-support --example i4_console` in debug mode. Supply that example as `AIRK_TEST_I4_AIRKCTL` for the console role-board capture. The example runs the regular argument parser, foreground console and private child entry point. Both processes verify that their own executable belongs to the same disposable installation under the test TEMP before selecting its pointer and reading the service's permission settings. The [role capture instructions](../../../scripts/ui-review/README.md) describe the inputs and output frames.

The example binds Claude Code and Codex discovery to its own verified debug image for these offline previews. The capture driver stops before Send. This library-only hook requires the test-support feature and the private fixture pointer in both processes.
