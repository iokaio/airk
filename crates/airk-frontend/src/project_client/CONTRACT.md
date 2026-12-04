# Canonical project connection reads

`Connection::exchange` carries the original bounded read attempt. The Host
owns scope admission and the native worker checks the selected authority.
The closed Query envelope refuses unrecognized fields.

## D06 accepted read and connection admission are separate clocks

The existing55-second client reuse cutoff and60-second native broker/worker
connection admission expiry remain unchanged. They decide whether a NEW query
may be submitted/admitted; neither rewrites the original accepted read budget.
An admitted read keeps its original monotonic parent, request ID, cancellation
and immutable source binding through native completion and delivery. The
caller-provided deadline and the operation's hard-reap boundary apply to the
accepted read.

Connection reuse remains fresh/healthy and source-ticket checked before the
first frame. A cached connection is not replaced merely because its admission
expiry precedes the parent read deadline: the broker owns actual acceptance.
After acceptance, expiration of the admission window prohibits further queries
on that connection, while the existing owner awaits the accepted native result.
Delivery still refuses caller expiry/cancellation and actual nonce, catalog,
installed source scope, configuration or publication changes. The connection
admission clock never grants source authority or permits expired scope delivery.

Injected-clock regressions distinguish accepted completion at70s under the same
120s parent from refused new submission after55s; parent expiry/cancellation
still refuse. An actual local IPC case preserves the captured120s absolute wire
expiry/request/arguments exactly rather than narrowing it to55s. No model runs.

## Typed setup transients (23 November 2026, change-log entry 67)

`setup_retryable` also recognizes the typed pre-query transients that the
in-process selection and open admissions return: Supervisor
`ConnectionSetupPending`, catalog-control `CatalogRevisionChanged`,
`CatalogClockPending` and `CatalogAdmissionPending`. They are retried within
the existing setup budget and, when it runs out, reported with
`retryable: true`. A `ScopeReadRefused` and any untyped text stay final.
Test: `typed_in_process_setup_transients_are_retryable`.

Change-log entry 68 part 5: `ConnectionSetupPending::RestartBackoff` is the
exception. The supervisor holds a restart backoff only after the project's
last start failed, and the read that met that failure is refused with
`retryable: false` (`project startup failed or timed out`). A read during the
backoff reports the same failed start, so it is final too; the answer no
longer depends on which read came first. The supervisor's three-attempt
automatic restart budget is unchanged. Test:
`a_restart_backoff_after_a_failed_start_is_final_like_the_failed_start`;
integration: `combined_reads` `deleted_source_recovery`.

A terminal scoped connection setup failure writes a `connection_failed` service log
record. Its `code` identifies the error class and numeric OS error when available.
Project and job fields are empty. The public refusal retains its existing shape.
The classification regression is `scoped_setup_log_uses_only_error_classes_and_numeric_os_codes`.

The usage, settings and validation document collector (`usage_client.rs`)
collects a read-only document again from its first page when a newer
publication lands under the same scope during pagination, at most three
collections; a publication still moving is `publication_busy`. A changed
scope is still a failure. Test:
`usage_client::pagination_tests::a_newer_publication_during_pagination_is_the_typed_restart`
(the header comparison; the restart loop itself is not exercised).