# Catalog admission contract

`catalog_admission::NativeCatalogAdmission` owns in-memory catalog issues,
selection leases and their revocation. The gate validates these under its
mutex. It does not resolve source locations, perform I/O or wait for a worker
while holding the gate. The native service owns the durable catalog and the
read executor owns the caller's deadline and delivery checks.

The shared agent selection budget is 32 live leases. It includes direct agent
leases and the worker leases acquired by `register_owner_read` for live owner
grants. Each registration validates the service, grant, owner kind and nonce
and matching reader and owner revisions before checking capacity. A full gate
returns `SelectionLeaseFull` only for a current revision with no pending fence,
without registering a nonce or changing existing leases.
This transient reaches EvidenceRead and the current agent transports as
`selection_busy`, `retryable: true`, `retry_after_ms: 25`, with no context,
folder, index or grant data. Invalid, revoked and out-of-scope grants remain
`scoped_read_unavailable`, `retryable: false`, even when the budget is full.
The caller may repeat the same request after admission becomes available. The
gate never replays it.

The active selection is still checked through delivery. Revoking an owner
revokes the backed worker leases. Losing authority before delivery leaves
only the scope refusal. Read and worker-channel limits remain independent.

[EvidenceRead service contract](../airk-service/src/service_runtime/CONTRACT.md#one-evidence-read-evidenceread-t07)

## Reviewed index setup

Draft and fresh Apply use `index_setup_paths_overlap` for a typed source
boundary refusal, including when the reviewed source changes placement.
Apply returns a definitive refusal only when the failure is classified before
reservation and the original request key has no saved setup receipt. An
unclassifiable failure stays outcome unknown. Exact retries keep their saved
receipt and its request identity.

On Windows the native setup pins directory ancestors without following
reparse points. A symbolic link, junction or folder mount that redirects the
path uses the existing `index_setup_path_redirected` refusal.

## The reviewed folder of an exclusion

`reviewed_folders::ReviewedFolders` keeps in memory what lay at the path of each
exclusion that follows its folder ([Decision 210](../../docs/campaigns/workbench-v2/decisions.md)),
for each request by itself. Apply looks again before it asks a worker to stop, and
once more right before it saves the change.

| At Apply | Answer |
| --- | --- |
| The same folder, or still none | Accepted |
| Another folder, a file, or none any more | `excluded_folder_changed`, no effects |
| The service does not know the review, after a restart or behind 256 newer reviews | `change_review_expired`, no effects, also if a folder is there |
| The request is already applied | The saved receipt, whatever is known of the review |
| A setup that reserved its storage together with the look of its review | It goes on with the folders of that look. The disk is not asked again |
| An unfinished setup that has no such look, for example from an earlier version | `change_review_expired`, no further effects |

The review tells its owner what it saw, from that one look. `FolderReview` has
`tracking` for a change that excludes one folder and `untracked` for one that
excludes several: the folders that gave `NoCreationTime`, in the order of the
change. `review_setup` gives the same list for a new index, for any number of
folders, with the path of the source folder. A path with nothing there, a file and
an exclusion by size are never listed.

The first review of a request stays. A second look at the same request that finds
something else is refused, and a review that gave way is not made again under its
request. The service knows the last 65,536 of those. After a restart it knows none,
so a client that keeps a request must not ask for its review again: the CLI binds
its request ID to the run of the service. A change that was prepared but not saved
before a restart is taken back when the service starts.

An interrupted setup without a look cannot get one, because a later look may see
another folder. Its owner removes the unfinished folder and adds it again.

Tests: `catalog_coordinator::tests::reviewed_folders`,
`catalog_index_setup::tests::interrupted`, in `airk-service`
`service_management::look_tests::unfinished_setup`, in `airk-cli`
`an_agent_never_finds_what_an_interrupted_setup_excluded` and, in `airkctl`,
`an_exclusion_needs_a_new_review_after_a_restart_of_the_service`.

## A change that stops a worker

A change may stop the worker of its index before it commits. That worker is asked
once. Before every commit, `CatalogCoordinator` saves which workers have left, also
when an earlier attempt could not save it because the registry was busy. The next
attempt therefore finishes the change, and no later change waits behind it.

## A change that could not be saved

`CatalogCoordinator` closes the admission before it saves the change that it is
about to make. Until the admission opens again, no folder can be read. Something
can fail in between, for example because the registry is busy, or because a watcher
or a worker does not answer. Then the owner of the registry ends the close by
itself, whoever asked for the change:

| What failed | What ends the close | Answer to a client |
| --- | --- | --- |
| The write transaction did not start | The same turn | `registry_busy`. The same request may come again |
| The watcher or the workers before it | The same turn | Unknown outcome. The same request may come again |
| Something after the transaction started, or its commit | The next turn, at most a second after the registry can be read | Unknown outcome. The same request may come again |
| The read that shows that nothing was saved | The same | Unknown outcome. The same request may come again |
| The release of the watcher | The admission is open already. Each turn asks the watcher again | As for the failure before |

- Only a read that shows that nothing was saved opens the admission. Only the owner
  of the registry saves such a change, so what it reads after the attempt is final.
- Once a receipt has told a client that nothing was saved, the same request is
  refused, so that a late copy of it changes nothing.
- AIRK keeps nothing about its own refused changes
  (`CatalogCoordinator::apply_own_fenced`). They would use up the room for the
  requests of clients.
- Each write of a fenced change waits up to 500 ms for a busy registry, also when
  the work before it has used up the turn.

Tests: `catalog_coordinator::tests::busy_registry`,
`every_write_of_a_fenced_change_waits_after_the_turn_is_over` in `airk-store` and
`service_management::oversized::tests` in `airk-service`.
