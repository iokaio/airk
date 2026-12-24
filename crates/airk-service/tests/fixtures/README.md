# Native service process fixtures

The Unix removal journey compiles `uninstall_cli_parent.rs` into a disposable
installed client path. It either keeps a second client open on stdin or starts
the real setup-role test and waits for its exit. It takes only the temporary
setup fixture as input and emits the fixture launcher PID and child status.

The Windows test-only `setup_role::in_place_journey` fixture also checks
failure archive custody across two failed Prepare calls and a newer-package
takeover. It stores the original closed receipt and a well-formed receipt
from an unrelated operation in disposable state and checks their exact bytes.
