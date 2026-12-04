# Canonical project connection reads

`Connection::exchange` validates an existing original read attempt and Core
PartitionAllowance before its first frame write. A valid `is_ordinary_focus()`
allowance accepts only canonical `airk_search`; every other valid partition,
including a zero-optional-work Context share, accepts only `airk_answer`. Neither
accepts NativeRead requests or public aliases at this internal boundary. An
unsupported peer cannot carry any partition. No partition leaves the ordinary
connection path unchanged.

The selector/Host owns actual selection admission. This frontend predicate is
purpose validation only and grants no authority. Existing Host clock, original
request identity, immutable absolute expiry, native worker/scope proof, transport
submission and delivery fences remain required; nothing creates a new budget
or retries a submitted query.

Cheap regressions in `project_client::read_attempt_tests` use Rust-emitted Core
allowance fixtures and the actual Connection exchange over local IPC. They
compare original allowances and arguments, retain the original attempt ID and
check crossed/native/unsupported/malformed refusal before the first frame.

Direct LocalTools SDK dispatch applies the same Core purpose predicate to every
partition before selecting an operation-specific attempt path. A partition on
any other canonical tool is refused, rather than silently discarded. Existing
Search/Answer aliases retain their previous local-only mapping; the native
connection continues to require canonical wire names.

## D06 accepted read and connection admission are separate clocks

The existing55-second client reuse cutoff and60-second native broker/worker
connection admission expiry remain unchanged. They decide whether a NEW query
may be submitted/admitted; neither rewrites the original accepted read budget.
An admitted read keeps its original monotonic parent, request ID, cancellation,
partition and immutable source/selection binding through native completion and
outer delivery. The caller's actual120-second Answer cap/125-second transport
parent and existing125-second hard-reap boundary still apply. No completed work
or receipt is rebound, no query is replayed, and no authority lifetime is renewed.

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