# Combined read integration tests

These tests drive an isolated native service over its control pipe, the
framed editor session, and HTTP MCP. The management runtime case checks native
`find_code` and `related_code` results for explicit response modes.
`agent_tools.rs` checks the agent tools: the same pages over MCP, JSON HTTP and
`airk mcp call`, what a withheld folder leaves out, and lost access.
`agent_usage.rs` checks the owner's counts of those calls through a stop, a
removal and a purge.

Run the focused case with `cargo nextest run --profile ci -p airk-cli --test combined_reads --locked --timings -E 'test(explicit_response_modes_answer_natively_and_stay_refused_on_mcp)'`.
Windows foreground cases require the debug `airk-cli/test-i4-fixture`
feature and an absolute `AIRK_ISOLATED_FIXTURE_CLIENT` path to the checked
debug I4 client from this worktree. The fixture holds the service, CLI and
native reads to its private install pointer and control root.
`model_free_full_reads_preserve_native_order_and_scope` compares the owner
pipe, CLI and authenticated Admin.

Removing a folder keeps its stored index. The retirement cases therefore wait
for the removal, check that the index is still there, and then delete it with
the reviewed purge (`purge_retained_index`).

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

The Windows project-free Help case uses the disposable I4 helper before any
folder is registered. It compares native control, CLI, the private Admin
session and public MCP responses.
Set `AIRK_TEST_I4_AIRKCTL` to the checked companion built in the same
worktree. Select `management_help_matches_the_project_free_i4_service`
with Nextest, `-p airk-cli --test combined_reads` and the `test-i4-fixture`
feature. Use the approved private temporary parent. The test closes the I4
service and verifies its cleanup. Nextest output retains the complete
requests and replies for review.

`a_read_without_a_scope_uses_the_nearest_default_or_the_one_covering_folder`
checks a read that names no folder or group. The service uses the saved
default of the nearest folder, else the one indexed folder that covers the
working directory. It asks for a folder when several cover it or none does.

The Windows recording case uses the debug-only I4 fixture. It inserts
independent console evidence through the native recording registry and
compares the retained outline through the owner
pipe and the private Admin session. Loopback MCP refuses access to the
retained witness.
Run with `test-i4-fixture` and select
`test(recording_retains_failed_console_witness_across_real_transports)`.


## Reproducing parity and lease failures

`group_members_are_readable_without_saved_defaults` reads groups with one or
several folders and an empty group. It uses `test-i4-fixture` and
`AIRK_ISOLATED_FIXTURE_CLIENT`. The clipped citation case compares the same
search through the native CLI and framed editor session using the debug I4
client selected by `AIRK_TEST_I4_AIRKCTL`.

The MCP regression `frozen_related_observations_preserve_exact_results_through_native_and_framed_mcp` publishes two local indexes once, then drives the same Find evidence through the direct adapter and an in-memory framed MCP connection. The test scripts the second member's response and checks the complete envelope, member coverage, rank count and continuation against each case. A cancellation message reaches an admitted reader before the test releases its response. Run it with `cargo nextest run -p airk-mcp --lib -E 'test(frozen_related_observations)' --locked --timings`.

The CLI family matrix and the source-loss cases still start real services. Each native/CLI pair holds one Window across both calls. The retirement cases keep W2 active across cleanup while retaining the original W4 grant for the stale-scope assertions. A failed W2 writes its purpose (`cached_session`, `fixed_reader`, or `lease_owner`), native refusal, service incarnation and lease timing to `artifacts/testing/combined-reads/window-renewals/<window-id>/`.

`fixture_changes` subscribes to the fixture's control directory before observing startup, a Job or physical removal. A directory change wakes the test to check the native RequestEpoch, exact Job ID or the Store's removed-project record. The original deadlines bound these waits. A missing child noticed during a directory scan wakes the same observation. A missing watched directory or another watcher error fails the fixture.

## Windows Trim T02 journey

Run one case from the integrated T02a and T02b checkout in a debug Windows
profile with the fixture feature and a matched pair. Build the companion
using the approved target with airkctl/test-i4-fixture and set
AIRK_ISOLATED_FIXTURE_CLIENT to the absolute path of its airk.exe. The
service comes from the same target's Cargo test binary selection. The
feature-minimal build uses no model weights. Configure private native Temp
or the checkout's approved source-scratch sibling as described above, and
budget the private copies of both binaries and scratch. Use the checked
Windows launch procedure and a single target owner.

    cargo nextest run --profile ci -p airk-cli --no-default-features --features test-i4-fixture --test combined_reads --locked --timings --target-dir <assigned> -E 'test(=combined_reads::trim_t02_windows::trim_t02_windows_isolated_cli_and_agent_refusals)'

Before launching the journey, use the same command with the filter
`test(=combined_reads::trim_t02_windows::trim_t02_windows_empty_catalog_preflight)`.
Expect one selected case. It uses the service image identity to settle fresh
Genesis and opens the native catalog pages for indexes and projects. It
needs no companion, binaries copied into the fixture, or running service.
The live fixture repeats this preflight with its copied service image.
Approval must still create the first index and project. The additional
`trim_t02_windows_agent_transport_preflight` selector checks the public MCP
catalog and exercises the JSON read dispatcher and refusal envelope in
process. It uses a stub reader and requires no service or indexed data.

Expect one selected test, two tracked source copies (the Payments writer
and workbook), a disposable foreground service and its paired CLI. The
selection exercises explicit runtime refusals, preview, exact approval
and receipt, scoped refresh, status and doctor, lexical code and workbook
row citations, and a new publication after a saved edit. For each writer
revision, the ordinary lexical result must disclose the 768-byte snippet
and cite the declaration. A scoped indexed read uses that result's
publication token and source hash to check the exact assignment at line
89 with a 256-byte budget. The workbook citation stays at Payouts row 18,
and the old identifier must be absent from the edited publication. Actual
MCP calls for Search and list_scopes receive UNKNOWN_TOOL, while the public
find_code reaches the scoped_read_unavailable refusal through a configured
scope header. JSON HTTP accepts all three names and returns HTTP 200 with
the exact scoped_read_unavailable envelope. The JSON Search and Find calls
also name the real index in their arguments. A framed native hook refusal
and a successful owner read exercise the same service. Named scope reads use the CLI catalog route,
while the explicit folder and diagnostic calls use their nonstarting
command paths. The test fixture shuts down through native control and
checks cleanup on success and after a handled test failure. Unconfirmed
startup or shutdown retains the reported private root for checked teardown
by the coordinator. The outer directory never removes the I4 fixture or
its source and Git inputs before native shutdown verifies writer exit.

Job completion waits for native job state, using filesystem notifications
only to wake the observer under a deadline. No install or model setup runs.
The journey exercises the JSON status and doctor paths. Default text output,
interrupted publication and live read cancellation need separate evidence.
The prior pending-job cancellation and kernel revocation checks cover their
own boundaries. The live refusal matrix covers Search, list_scopes and Find on both
transports. It leaves unscoped Help, changed or omitted headers and other tool
names outside this live run. The service unit suite checks the Help admission
predicate.

## Windows freshness witnesses

The foreground checkpoint test pins an index reader, builds a spilling
refresh through the I4 service, and observes the native checkpoint before
and after that transaction completes.

The combined freshness test uses a bounded loopback exchange enabled only
by Windows debug test support. It holds the source watcher's last empty
turn until the native adapter reports the fixture edit and the service has
answered Search, Map and Overview for the two folders. The test verifies
the same cited file on every route and checks each folder's freshness
individually. The exchange ends on release, connection loss or its deadline.

## Owner tree and NTFS availability

Select `owner_tree_`, `agent_exclusion_`, `agent_parent_withholds_off_child`
and the named NTFS case and alias tests in `evidence_delivery.rs` under the Windows
`test-i4-fixture` feature. The fixture writes its sources under the approved
temporary parent. It observes worker and pipe boundaries before applying
catalog changes. The deadline case injects backpressure after the real pipe
accepts its header because Windows can expand a pipe buffer enough to accept
the full reply. The alias test reserves a temporary SUBST drive and removes
its mapping when it finishes.
