# Combined read integration tests

These tests drive an isolated native service over its control pipe, the
framed editor session, and HTTP MCP. The management runtime case uses a
private catalog fixture and exercises the same response-mode header as the
VS Code MCP provider. It compares explicit and default modes with the native
reply for `find_code` and `related_code` in the same named index.

Run the focused case with `cargo nextest run --profile ci -p airk-cli --test combined_reads --locked --timings -E 'test(management_runtime_editor_response_default_yields_to_explicit_mode)'`.
Windows foreground cases require the debug `airk-cli/test-i4-fixture`
feature and an absolute `AIRK_ISOLATED_FIXTURE_CLIENT` path to the checked
debug I4 client from this worktree. The fixture holds the service, CLI and
I2 reads to its private install pointer and control root. Inference cases
also use the verified two-model cache and enable
`airk-cli/local-inference`.

Source fixtures use an owner-only directory outside every Git checkout.
On Windows, set `TEMP` and `TMP` to a private directory under the user's
native `LocalAppData/Temp` or to the checkout's `<checkout-name>-source-scratch`
sibling. Use that sibling when the native Temp ancestry grants mutation
rights to another principal. `AIRK_PRIVATE_CENSUS_BASE` can select the
configured temporary directory or an owner-only descendant. The Combined
fixture checks the temporary boundary and checkout ancestry. The shared
`PrivateTempDir` checks the exact owner and the pinned ancestry before
creating scratch. Protected saved-source verification examines ancestor ignore
controls and refuses the linked worktree's `.git` file because it points to
a separate Git directory. Each owned fixture supplies its own Git
configuration and empty excludes file to the native service and its children.

The Windows project-free Help case uses the disposable I4 helper and enters
the authenticated browser route before any project registration. It compares
native control, CLI, framed I2, browser-cookie I3 and public MCP responses.
Set `AIRK_TEST_I4_AIRKCTL` to the checked companion built in the same
worktree. Select `management_help_matches_the_project_free_i4_service`
with Nextest, `-p airk-cli --test combined_reads` and the `test-i4-fixture`
feature. Use the approved private temporary parent. The test closes the I4
service and verifies its cleanup. Nextest output retains the complete
requests and replies for review.

The Windows `catalog_cli_reads_use_the_same_default_root` case checks Search
and Read against an index shared by two sets, a folder covered by two indexes,
and a folder outside all covering memberships. A read from `api/feature`
can reach siblings in the `api` membership. The companion ambiguity case
checks complete structured identities for 20 covering indexes whose names
exceed the error message budget. The default-root case verifies that a
persisted workspace default wins over either a unique or ambiguous
covering index. Without a stored default, it compares the covering member
and sets with the native folder resolution used by the editor. It also
checks the cited-source snapshot and rejects a changed hash and traversal. Two fixture child processes exercise
the full command roster from an indexed folder and a folder outside the
catalog. The `open` row sends an invalid bookmark to exercise launch
admission without opening a desktop window. The case also deletes one
fixture set and retires its index through the reviewed CLI path.

The Windows recording case uses the debug-only I4 fixture. It checks the
silent CLI callbacks for three vendor event shapes with disposable cwd
folders, then inserts independent console evidence through the native
recording registry. It compares the retained outline through the owner
pipe, CLI, framed window session, authenticated project HTTP API and MCP.
Run with `test-i4-fixture` and select
`test(recording_retains_failed_console_witness_across_real_transports)`.


## Reproducing parity and lease failures

`console_opens_projects_without_saved_defaults` opens the terminal Workbench in a hidden Windows console for a project from `airk library setup`, a project with one index, a project with several indexes and an empty project. It needs the `test-i4-fixture` feature, `AIRK_ISOLATED_FIXTURE_CLIENT` and `AIRK_TEST_UI_PYTHON`, a Python with pywin32.

The MCP regression `frozen_find_observations_preserve_exact_results_through_native_and_framed_mcp` publishes two local indexes once, then drives the same Find evidence through the direct adapter and an in-memory framed MCP connection. The test scripts the second member's response and checks the complete envelope, member coverage, rank count and continuation against each case. A cancellation message reaches an admitted reader before the test releases its response. Run it with `cargo nextest run -p airk-mcp --lib -E 'test(frozen_find_observations)' --locked --timings`.

The CLI family matrix and the source-loss cases still start real services. Each native/CLI pair holds one Window across both calls. The retirement cases keep W2 active across cleanup while retaining the original W4 grant for the stale-scope assertions. A failed W2 writes its purpose (`cached_session`, `fixed_reader`, or `lease_owner`), native refusal, service incarnation and lease timing to `artifacts/testing/combined-reads/window-renewals/<window-id>/`.

`fixture_changes` subscribes to the fixture's control directory before observing startup, a Job or physical removal. A directory change wakes the test to check the native RequestEpoch, exact Job ID or the Store's removed-project record. The original deadlines bound these waits. A missing child noticed during a directory scan wakes the same observation. A missing watched directory or another watcher error fails the fixture.
