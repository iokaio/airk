# Native fixture support

`registry.rs` settles the registry's typed uncertain reply under the fixture's
existing deadline. Observation requests retain their original identity,
revision and scope. Keyed journal operations retain the saved request or
nonce. Unkeyed setup changes use an operation-specific status read. Reviewed
catalog writes use their exact receipts. Unsettled outcomes raise
`OutcomeUnknown` so callers cannot inspect a missing reply as data. Tests of
the wire outcome itself use a raw request.

The exhaustive `settlement` match also supplies the [Python fixture helper](../../../../scripts/check-service-clients.py).
Run `python scripts/dev/generate-registry-settlements.py --write` after
changing the match. Python tests check the generated table and compare its
method names with the wire enum in `airk-core`. Keep the match arms in the
simple grouped variant form that the generator reads. Payload-dependent
methods use the native pipe and cannot be settled by the Python CLI metadata
relay.

## Windows I4 foreground fixture

Enable `airk-cli/test-i4-fixture` in a Windows debug build. The helper in
`i4_fixture.rs` accepts the test's approved temporary parent and an explicit
local `airk` companion. `I4Fixture::prepare` copies the images and writes
the canonical I4 record and pointer in a fresh owner-only layout. The program
tree contains `runtime/airksvc.exe` and `runtime/airk.exe`. Its Portable
record and disposable signing marker go through the Windows debug I4
fixture admission. For a capture that
exercises scoring, set `AIRK_TEST_I4_GTE_PAYLOAD` to the absolute path of a
private verified cache. The fixture copies the six catalog files and verifies
their lengths and SHA-256 fingerprints under
`program/models/workbench-scoring/gte-reranker-modernbert-base/`.
The three fallback cases select `GtePayload::Absent` before staging, so the
fixture's program tree has no GTE payload even when the lane supplies one.
A service with a staged model loads it once at start and holds the single
scoring lane meanwhile, so a read during that load is unscored with the
reason `busy` and the same read a moment later is scored. Every fixture
start (`I4Fixture::start`, the combined-reads fixture and the owned
service) therefore calls `scorer_settled`, which polls scoring status under
a 30 s deadline until the model is resident, both scoring uses are off, or
the model was refused as missing or altered. It returns at once when no
model is staged and in a build without `local-inference`, whose service
never loads one. A test that changes scoring
settings or resource limits afterward restarts the warm-up and must wait
again before it compares scored output.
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
Admin CLI and I2 consumers install fixture discovery before dispatch, including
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
