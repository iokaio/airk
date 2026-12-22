# Native fixture support

`registry.rs` settles the registry's typed uncertain reply under the fixture's
existing deadline. Observation requests retain their original identity,
revision and scope. A busy observation honors the native retry delay when
another read fits within that deadline. Busy mutation replies pass through.
Keyed journal operations retain the saved request or
nonce. Unkeyed setup changes use an operation-specific status read. Reviewed
catalog writes use their exact receipts. Unsettled outcomes raise
`OutcomeUnknown` so callers cannot inspect a missing reply as data. Tests of
the wire outcome itself use a raw request.

The exhaustive `settlement` match also supplies the [Python fixture helper](../../../../scripts/check-service-clients.py).
Run `python scripts/dev/generate-registry-settlements.py --write` after
changing the match. Python tests check the generated table and compare its
method names with the wire enum in `airk-core`. Keep the match arms in the
simple grouped variant form that the generator reads. Payload-dependent
methods use the native pipe and cannot be settled by the Python fixture's
`airk service rpc` relay.

## Windows I4 foreground fixture

Enable `airk-cli/test-i4-fixture` in a Windows debug build. The helper in
`i4_fixture.rs` accepts the test's approved temporary parent and an explicit
local `airk` companion. `I4Fixture::prepare` copies the images and writes
the canonical I4 record and pointer in a fresh owner-only layout. The program
tree contains `runtime/airksvc.exe` and `runtime/airk.exe`. Its Portable
record and disposable signing marker go through the Windows debug I4
fixture admission. A local-inference build includes the MiniLM encoder in
the service executable. The model-free parity check uses the build without
local inference and an empty fixture cache.

A test can prepare its catalog or cache there before calling `start`. Use the returned
service's instance-bound `request` method for I1 operations. For CLI
comparisons, use the fixture's explicit control directory and the applicable
CLI fixture-discovery adapter for commands that require installation identity.

`I4Service::shutdown` obtains the shutdown acknowledgment, verifies the exact
foreground process and its job exited, checks the service lease, and removes
the fixture. A failed spawn cleans up the unstarted fixture. An incomplete
run after spawn drains the owned job and retains the fixture for diagnosis.
The Windows reviewed-service fixture uses the same I4 record and foreground
owner. It requires an absolute `AIRK_ISOLATED_FIXTURE_CLIENT` and verifies the
private pointer, record and control directory. It initializes an empty catalog
before foreground start and creates the Index through the running owner. Its
CLI and I2 consumers install fixture discovery before dispatch, including
catalog management and its isolated retained-sample pipe. When a
test needs offline access, the owner stops the exact instance and verifies its
job and lease before the callback. Restart uses the same private installation.
The outer reviewed fixture retains the roots until cleanup can prove shutdown.

Route every new real-HTTP or in-process CLI fixture through `FixtureDiscovery`.
Use its private discovery selection for the CLI and I2 entry points. Fixtures
that need no installation use `Discovery::NotFound`. Windows foreground
services also require the explicit I4 fixture root before launch.

```powershell
cargo nextest run --profile ci -p airk-cli --locked --timings --test i4_fixture --features test-i4-fixture
cargo nextest run --profile ci -p airk-cli --locked --timings --test i4_fixture --no-default-features
```

`HttpMcpSession` keeps one HTTP/1.1 connection, and the service gateway closes
a connection that waits 15 s for a request head. Before a send, the session
opens a fresh TCP connection when the old one is closed or the previous
request is 10 s old. No byte of that request was sent, so nothing is
replayed. A failed exchange is still reported and never resent.

`integrity_restart::durable_automatic_check_is_settled_by_the_restarted_native_worker`
uses the same owned subprocess fixture for a native automatic Index job. It
stops the first owner after the persisted scan event and checks that the new
worker settles that exact attempt and publication after a source edit.

## Staged refresh on Windows

The `refresh_interruption` cases in `native_worker_storage` use the debug I4
feature and `airk-kernel/test-support`. They start disposable native project
workers, keep a physical reader pinned, and observe the real WAL and registry
around commit, pause, cancel and checkpoint. The loopback rendezvous exists
only in debug test builds and expects a parent test listening before launch.

## Windows source recovery

The `watch_recovery::trim_watch_` tests in `service_runtime.rs` start a
private I4 service, then observe watcher traversal dates and durable source
job receipts after source removal, a Git checkout, shutdown during a save,
case-variant path selection or a held quota ledger lock. Use
`AIRK_ISOLATED_FIXTURE_CLIENT` to name the owned debug companion executable.
The cases use a separate source and data root per test.

The `public_overview_at_dot_names_the_folder_root_for_a_component_only_tree`
test uses the public CLI and an indexed folder whose files all live in its
components. To use an external debug service built with the fixture feature,
set `AIRK_CATALOG_CANDIDATE_BINARY`
to that service image.
