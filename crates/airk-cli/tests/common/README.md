# Windows I4 foreground fixture

Enable `airk-cli/test-i4-fixture` in a Windows debug build. The helper in
`i4_fixture.rs` accepts the test's approved temporary parent and an explicit
local `airk` companion. `I4Fixture::prepare` copies the images and writes
the canonical I4 record and pointer in a fresh owner-only layout. A test can
prepare its catalog or cache there before calling `start`. Use the returned
service's instance-bound `request` method for I1 operations. For CLI
comparisons, use the fixture's explicit control directory and the applicable
CLI fixture-discovery adapter for commands that require installation identity.

`I4Service::shutdown` obtains the shutdown acknowledgment, verifies the exact
foreground process and its job exited, checks the service lease, and removes
the fixture. A failed spawn cleans up the unstarted fixture. An incomplete
run after spawn drains the owned job and retains the fixture for diagnosis.
The test records use synthetic signing facts and local executable hashes. The
fixture launches only the foreground service. On Windows, shared foreground
HTTP tests require an explicit `AIRK_ISOLATED_FIXTURE_CLIENT`. Reviewed
standalone HTTP fixtures select the owner-private pointer folder under the
test temporary directory and verify the child's selected path before serving
requests.

```powershell
cargo nextest run --profile ci -p airk-cli --locked --timings --test i4_fixture --features test-i4-fixture
cargo nextest run --profile ci -p airk-cli --locked --timings --test i4_fixture --no-default-features
```
