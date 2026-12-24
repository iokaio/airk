# Index deletion and native retirement

## Remove a folder or purge its index in AIRK 1.10

Remove a folder in **Folders** in Admin, or run `airk folder remove <folder> --preview`. Review the proposal and use the request ID with `--apply` and the current name with `--confirm` to remove it from the library. The source files and the stored index stay on disk.

To reclaim storage, open **Folders → Removed folders** and choose **Review the stored index → Review and delete** for the folder. To preview the purge in a terminal, run `airk index purge --in <removed-folder> --preview`. The separate purge review lists the derived storage to delete. Applying it deletes the folder's usage counts and queues deletion of its owned index files. Cleanup waits for live readers and preserves unknown or foreign state. Check **Removed folders** for progress and **Diagnostics** for failures. Source files stay in place. [Removal contract](../../../crates/airk-store/src/service/registry/CONTRACT.md#removed-folders-and-their-stored-index)

The sections below document earlier retirement contracts.


## Delete an index in 1.8.11

**AIRK 1.8.11 retirement procedure.**

In **Indexing → Index library**, choose **Delete index**, inspect **Delete this
index?**, then confirm **Delete index and stop maintenance**. The existing native
retirement owner stops that index's maintenance, removes its default references,
marks its rules in index sets as removed and schedules cleanup of its owned derived data.
The UI reports logical removal and physical cleanup separately. Pending cleanup
is retained and must not be described as reclaimed disk space until confirmed.
Original source files, independent indexes and shared models are preserved.

A different independent index can cover some of the same source files without a
split: use a fresh storage leaf, collection and backing identity in **Set up a new
index**. Exact retired backing remains retired; deletion does not clear permanent
source exclusions or authorize adoption of unknown storage. See
[setup and selection](service-project-setup.md) and the
[1.8.11 working-build record](../../releases/release-1.8.11.md).

The native mechanics and dated qualification below remain inherited evidence.
`Project`, context and grant terms describe native records; the 1.8.11 UI presents
sets and handles native scope setup through **Search scope → Apply selection**.

## Missing files, source folders and index storage in the 1.8.8 working build

**AIRK 1.8.8 development contract.**

**Post-P14 development behavior; selected local qualification is recorded.**
Windows recovery tests, the corrected owning CLI suite, actual 1.8.7 upgrade
process scenarios, Mac portable tests and the final optimized-runtime extension
suite have passed within their recorded scope. The [working-build
record](../../releases/release-1.8.8.md) distinguishes combined test acceptance from the
original failed full runs and identifies the local test package. Earlier P14
results retain their original source and package identities. Version **1.8.8**
remains unpublished; manual installed-editor acceptance and broader platform
qualification remain separate.

A missing source is not an instruction to forget its index. When storage remains,
retained evidence can still be available with verification **Off**. **Report**
labels observed source-verification failures; **Require** enforces verification.
Resume paused work and explicitly update an existing index to publish individual
file removals. Retiring the entire index is a separate reviewed choice.

Missing index storage is reported as an unavailable member. For a Project that
combines indexes, member availability **Report** keeps healthy members' evidence
and the complete failed-member details. **Require** refuses an incomplete result.
Source verification and member availability are separate controls. Neither read
path unregisters an index, recreates a missing folder or silently narrows a grant.

The earlier 1.8.8 UI exposed this as **Prepare native index-retirement review**
inside the selected index. In 1.8.11 use **Delete index** and its confirmation.
The same native reviewed request remains authoritative. Retirement cancels the selected index's work,
disables its source authority and removes its
default references, including context defaults that no Project includes any more. A Project that
included the index keeps the rule, marked as removed, and refuses searches until you review it. Other rules,
associations and independent indexes remain intact. Frozen grants and historical
receipts remain unchanged: an old grant that names the retired index becomes
stale; apply a fresh **Search scope** selection for the desired remaining indexes
and index sets.
An active reviewed split can require its exact recovery to finish first.

Logical retirement and physical cleanup are reported separately. Cleanup can
settle a missing collection or a wholly missing data-root ancestor using retained
native ownership and qualified absence; it does not create replacement folders,
ledgers or locks merely to remove references. When a shared data root remains,
cleanup releases only the retired index's proven disposable allocations. A
surviving owner, unknown file, changed binding or returned foreign storage keeps
cleanup pending rather than deleting unrelated data or releasing its credit.
Interrupted cleanup retains its native proof and resumes through the existing
owner. Source files, other indexes and shared models are preserved. This is
logical deletion, not secure erasure of earlier results, exports or backups.

Registration can precede the first worker or index build. A reviewed retirement
can remove that never-started index's current references without initializing
ownership, quota or writer-advisory files just to clean up. Native cleanup checks
that no selected storage or credit needs disposal and preserves unrelated files
and other indexes sharing the data root. Releasing selected credit still requires
its actual writer advisory and retained native custody. Unknown or changed native
state keeps cleanup pending; missing ownership is not permission to adopt it.

An unavailable old index source during an upgrade from an older installation is
handled by the clean break, not by this retirement path. The explicit legacy
upgrade retirement commands and the extension's review command were removed on
9 November 2026; see [unavailable legacy index during the clean
break](service-installation.md#unavailable-legacy-index-during-upgrade).

## Historical 1.6.4 removal contract

**AIRK 1.6.4 removal record.**

Removal cancels work, stops monitoring and new admission, drains owned workers, then automatically deletes the ownership-matched index, usage ledger and saved project settings. Registry details and job/configuration receipts are removed after files are gone. Opaque identifiers and removal time remain as minimal history and an opt-out marker. Sources and shared model assets are untouched. Pending removal is durable and resumes after interruption; it is not reported complete until deletion finishes. Earlier inactive registrations enter this path during the schema-10 migration. Unknown entries, aliases, ownership failures and held leases defer deletion and report failure. See [1.6.4](../../releases/release-1.6.4.md).

## Historical two-step implementation through 1.6.1

**AIRK 1.6.1 and earlier.**

The remainder records the earlier unregister/retained-cleanup behavior and its original validation; it is superseded by the later removal contracts above.

Development work for 1.4.0. Unregister and deletion of derived state are separate operations. This contract does not authorize automatic cleanup of 1.3 state or unknown directories.

## Unregister

**AIRK through 1.6.1, historical command.**

From 1.5.3, **Management › Projects › Remove project…** runs a native inspection, prepares the exact unregister request and asks for confirmation. It works from retained settings when the registered source folder has been deleted and does not require opening that project in the editor. On success the view switches to unregistered projects, where **Preview / resume index cleanup** and **Delete reviewed index state** reclaim its derived storage through the existing separate confirmation. The same removal action is available in Management › Indexing. A missing source stays missing: neither operation recreates it. `root_unavailable` remains an honest watcher observation until the source is restored or the project is unregistered; it is not treated as an empty source tree.

The trusted console's project settings offer **Unregister project**. Native CLI clients prepare the same configuration with `configure --stdin` and `{"operation":"unregister"}`. The ordinary inspection/configuration guard binds the exact project, incarnation and settings before a durable request is accepted. The console presents the host, collection, source, data location and effect before dispatch. Lost trust, declined approval and stale native guards prevent submission or execution.

Preparation does not unregister a project. The registry commits successful completion, the final configuration result, disabled watching, canceled queued project work, cleared continuations and inactive registration in one transaction. A crash after recording preparation resumes this metadata transition under a new proven worker fence; it cannot recover a successful job while leaving registration active. A missing preparation result rolls the completion transaction back.

Fresh brokerage and mutation admission reject inactive registrations. The supervisor drains its own exact child and descendants before releasing resident/query allowances. The completion receipt labels worker drain as a separate observation. Idle direct transports close on deliberate shutdown; blocking work retains its inner materialization permit and process ownership until completion or proven native exit. Other projects retain their workers and indexes.

Unregister is eligible while a project is paused. Ordinary configuration and source jobs remain paused; read-only inspection, unregister and the separate inactive cleanup operations can pass that gate. The running-work control uses the same classification. All-project repair includes active registrations only. Shutdown and predecessor ownership audits deliberately include inactive bindings so a crash during drain cannot hide an owner.

Sources, saved settings, models, derived files and unrelated registrations remain intact. Inactive bindings remain in bounded registry metadata, count toward its 1,024 retained-binding limit and retain their storage/source isolation. Unregister advances the request epoch to invalidate unaccepted old proposals; already accepted keys continue returning their original receipts. Explicit reviewed registration can reactivate the same binding. Replaying an old successful unregister key after reactivation returns its original receipt and does not unregister it again.

Registry format five added bounded registration state to the existing project rows; format six adds the persistent cleanup barrier. Live opening upgrades prior development registries without changing their namespace, project bindings, job receipts or pause preference. Saved earlier-format inspection remains read-only and does not migrate. Unknown columns in an earlier schema, missing initialized state and invalid registration/cleanup flags fail closed.

Windows passes all 278 store tests, including atomic completion, paused admission, canceled queued work, independent projects, active repair membership, retained ownership audits, saved observations, explicit reactivation, replay, captured-result recovery, migration and damaged-state preservation. The real native test passes an idle direct client held across paused unregister, canceled source work, worker drain, unchanged sources/settings/indexes, independent-project reads and receipt replay after explicit reactivation. The extension suite passes 206 tests with six skips, including approval and trust loss. Final source and platform qualification remain separate gates.

## Derived state

**AIRK 1.6 through 1.8 historical storage model.**

Unregister does not reclaim disk space. The trusted console's **Unregistered projects / cleanup** view lists inactive bindings separately from registered projects and bulk repair. **Preview / resume index cleanup** accepts a durable native preparation job. Its result binds collection ownership, the exact active/retired/replacement incarnation set, saved settings, registry namespace and request epoch. File/byte counts are bounded observations; incomplete inventories explicitly report lower bounds. **Delete reviewed index state** requires a completed preview and a host confirmation naming source, data, host, counts and effect. Declining, stale proposals or lost trust prevent dispatch.

Cleanup uses a private role of the same main executable, with its own inactive project lease and fencing generation. It opens the proven collection directly, without a Kernel, source scan, query endpoint, grant or inference session. Supervision and worker-side admission both prevent cleanup from reaching the old query owner during unregister/drain races. Both cleanup operations can run while paused; other configuration remains subject to its existing gate.

A durable owner-bound intent and registry barrier precede removal. Original retired slots drain first. Abandoned replacements become explicit retirement receipts. Five saved configuration files (roots, extraction, vector/custom-model selection, compression and scan limits) copy into a fresh empty owned slot, within 1 MiB, and are verified before atomic manifest selection. The previous active slot then retires in turns of at most 4,096 known files. Existing reader gates, alias/link checks, exact path ownership and quota-grant retirement remain enforced. Unknown entries are preserved and stop cleanup. Source trees, shared installed models/calibration inputs, root usage ledgers and unrelated collections are untouched.

Cancellation/failure retains the intent and re-registration barrier. Preview returns the same resumable approval; retry can continue it. An interrupted running cleanup can recover under the existing three-attempt job bound. Success requires all selected old slots to be absent and a durable complete report. Capturing that report precedes the atomic successful-job/barrier-clear transaction; crash recovery completes both together. Explicit registration then starts with the preserved settings and requires fresh indexing. An older preview cannot select a later registration's index; retained successful receipts replay their original result.

For CLI review, save `{"operation":"prepare_derived_cleanup"}` to a small JSON file and run `airk service requests --runtime-dir <control> prepare-configuration --service-project <binding> --file <draft.json>`. This persists an unsubmitted request. Submit the exact saved nonce with `airk service requests --runtime-dir <control> retry <nonce>`. Read job/configuration-result metadata through `airk service rpc --runtime-dir <control> --request-file <request.json>`. After reviewing the returned preview, separately prepare and submit `{"operation":"delete_derived","preview":"<guard>"}`. This never requires reconnecting to an inactive project's evidence endpoint. Unknown acknowledgment outcomes retain the saved request for exact recovery.

This operation owns only the selected 1.4 collection. [Explicit legacy 1.3 retirement](../../archives/architecture/service/service-legacy-transition.md#explicit-old-derived-state-deletion) uses a separate offline CLI preview and captured removal intent. Neither operation adopts unknown directories or uses retired direct-store commands as a fallback.

## Reviewing retained AIRK data

Open **Diagnostics → Storage** in Admin or run `airk doctor --json` and look under `data.location` to inspect service locations. Use **Folders → Removed folders** to review stored indexes of removed folders.

In AIRK 1.10, use the [separate remove and purge reviews](#remove-a-folder-or-purge-its-index-in-airk-110) for a folder's index. Use `airk doctor` for installation and storage observations.
