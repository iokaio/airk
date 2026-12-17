# Native service process fixtures

The Unix removal journey compiles `uninstall_cli_parent.rs` into a disposable
installed client path. It either keeps a second client open on stdin or starts
the real setup-role test and waits for its exit. It takes only the temporary
setup fixture as input and emits the fixture launcher PID and child status.
