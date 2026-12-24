# Storage quotas

AIRK charges plain-index growth to the store quota in 1.10. Inspect the index and storage in Admin or with `airk doctor`, and review [removed folders](../setup/service-project-retirement.md) before reclaiming storage. After resolving space or access problems, request a new pass with `airk index refresh --in <folder>`. The default logical quota is 500 GiB per root and 256 GiB per collection. Physical free-space admission is separate. [Indexing contract](../../../crates/airk-kernel/src/current/indexing/CONTRACT.md#quota-and-progressive-coverage)

## Earlier quota mechanisms

**AIRK 1.2 through 1.9 development record.**

Native relationship/import preparation shares the 64-MiB optional prepared-resource batch bound. Imported producer ceilings remain 100,000 facts, 100,000 relationships, 100,000 source entries and 64 MiB of authoritative analysis, independently of the native 10,000-fact limit. Optional records over 16 MiB or selector preparation over its bounded memory select strict fallback; accepted authoritative imports are retained. The compact simultaneous format-maximum fixture fits the projection budget. Declared metadata bytes/object counts are checked during logical certification and reclamation. Physical turns charge the expanded bytes of the headers, rosters and data pages they verify; a fixed insufficient allowance reports the next required component without silently increasing it.

Optional native fact pages are prepared in memory under a 64-MiB batch limit with actual canonical encoding/compression. The journal first secures its mandatory durable SQL growth/recovery grant, then reserves the exact logical bytes of unique new optional resources separately. Reused objects need no new optional charge. Optional map references use already admitted database slack; they cannot force an otherwise unnecessary capacity increase. Refusal records missing optional coverage and preserves the original publication. The auxiliary guard survives until journal settlement. Rebinding the mandatory grant atomically updates its transaction identity at a stable allocation filename. Version-2 grant records preserve the original allocation scope for bounded recovery lookup; version-1 records remain readable. Neither duplicate capacity nor a release/reacquire gap is introduced. Unsupported older grant readers refuse version 2. This internal format decision accompanies the explicit projection owner capability.

Optional physical projection progress uses a separately quota-admitted `integrity-projection.json`, with the same 16-KiB atomic receipt ceiling. Its single continuation path is bounded without duplicating ordinary 31-damage history or the exceptional baseline-recovery cursor.

The 1.8.0 candidate's exceptional native owner recovery uses its own quota-admitted `integrity-recovery.json` receipt, with the existing 16-KiB per-receipt ceiling and atomic owned scratch writes. It does not enlarge the ordinary integrity receipt or discard sticky damage to fit another cursor. Healthy owner reopen does not read this exceptional receipt. Existing-only publication observation validates the saved WAL allowance and bounded sidecars without recreating missing quota ownership files.

AIRK uses reservations for quota-managed writes in one canonical data root. The default policy allows 500 GiB for the root and 256 GiB for each collection. Temporary publication files, content-addressed source/extraction objects, models, current databases and recovery journals all consume capacity. Current and pending ownership remains protected; a quota never authorizes deleting referenced evidence.

**1.9 exception.** New plain indexes can exceed both the configured root quota and collection quota. Disk-full checks and the hard maximum index size still apply. Monitor index size in Management and free space on the volume. [Reproduction and follow-up](../../campaigns/workbench-v2/known-issues.md#storage-quotas-for-new-plain-indexes)

## Inspect and configure

**Earlier AIRK 1.2–1.9 quota commands.** For AIRK 1.10, use the Admin and CLI observations above.

~~~console
airk --data-dir /path/to/state --collection project-a settings project quota_status
airk --data-dir /path/to/state --collection project-a settings project quota_policy
airk --data-dir /path/to/state --collection project-a configure --file quota-draft.json
~~~

Use a configuration draft such as `{"operation":"quota_policy","path":"/absolute/path/quota-policy.json"}`. The policy file contains the complete shared policy, including collection overrides, with limits in integer bytes:

~~~json
{
  "root_bytes": 536870912000,
  "default_collection_bytes": 274877906944,
  "collections": { "project-a": 214748364800 }
}
~~~

Status distinguishes existing `used_bytes` from outstanding `reserved_bytes`, with corresponding collection totals. A policy cannot be lowered below existing bytes plus active reservations. Canonicalization makes alternate paths to the same root use the same ledger. Collection IDs retain their normal validation rules.

`physical_capacity` separately reports the operating system's current total available to the caller, filesystem free bytes and caller-available bytes. Windows uses `GetDiskFreeSpaceExW`; Unix uses `statvfs`. OS user quotas may make caller-available bytes smaller than filesystem free space. AIRK leaves 16 MiB of physical safety headroom and reports the remaining `available_growth_bytes`. An absent-directory probe resolves its nearest existing ancestor without creating the requested directory.

Private catalog admission also leaves 10% of observed growth available for filesystem activity between planning and the fresh pre-write capacity check. The catalog cap is the smaller of this physical allowance and the remaining logical reservation, with room retained for publishing the active pointer. This margin is not a reservation against other programs; subsequent allocation can still fail safely.

## Admission and publication

**AIRK 1.2–1.9 admission and storage-formats record.**

Managed writers reserve logical growth under the `.quota-1.2` ledger. Current SQL growth reserves the larger database capacity and its rollback allowance before syncing the owner header. Private lexical/graph preparation and retained objects are charged before writes. Old state, shared model assets and other files below the data root still consume logical root capacity; the new namespace does not free them.

Reservations are conservative. Written bytes may also remain covered by a live reservation, and discarded staging does not refund charges within that reservation. Physical capacity checks are point-in-time observations, not disk reservations. Other programs can still fill the device.

Before Applying, failed admission preserves the previous readable head. During Applying, a failed write leaves the collection unavailable until exact captured recovery completes. Durable replay allowances survive process exit; ordinary uncommitted staging is reclaimed under ownership checks. Current objects are reclaimed after complete ownership proof, never by guessing from filenames alone. `collections maintain` repeats bounded cleanup and does not advance the token.

The 1.8.0 candidate's optional [integrity observation receipt](../../archives/architecture/service/service-storage-ownership.md#18-integrity-foundation), including explicit Verify continuation, uses the existing collection metadata reservations and owning cleanup. Quota refusal preserves the last durable receipt and original sources; it does not prove that a new detection or newer audit progress was saved. Registry audit/damage guards use existing bounded control-store ownership and participate in project removal and relocation. This adds no default storage allowance.

## Exact boundary and limitations

**AIRK 1.2–1.9 qualification and diagnostic record.**

This is an application logical-byte quota, not an operating-system filesystem quota or a machine-wide physical disk guarantee. It does not account for allocation-unit slack, filesystem metadata, compression, copy-on-write history or external programs writing files. Separate configured data roots have separate policies. Existing files count by length, so manually placing model assets inside a managed root reduces later admission capacity.

The small `.quota-1.2` control ledger is separately bounded rather than charged recursively: at most 1,024 reservations, 1 KiB per record, zero-length lease files and a 64 KiB policy. Lock files and other bounded administration metadata have their own limits. Inventory refuses linked/nonregular state and stops after one million entries. Normal ledger lock acquisition retries for at most two seconds. In 1.5.7 native service work installs a cancellation-aware admission budget of up to thirty seconds with progress wait observations; optional accounting retains its own shorter deadline. Typed quota contention preserves the underlying native lock cause for existing bounded admission callers. Best-effort usage admission checks a deadline between filesystem operations; an individual operating-system I/O call cannot be preempted. These are not hard wall-clock guarantees.

Managed current-version writers participate in this protocol; raw filesystem changes and older binaries cannot be made safe by an in-process reservation API. Protect the data directory accordingly. Tests cover shared root/collection admission, concurrent growth, sparse-write refusal, SQLite page exhaustion, root-only service allocations, nonblocking optional admission, native capacity observation, missing-directory read-only probes and child-process crash cleanup. Full-disk races, hostile filesystem, power-loss and platform qualification remain release work.

See [collection retention](collections.md#retention-and-removal) and [moving an index](collections.md#moving-an-index-to-other-storage).

In AIRK 1.10, use **Folders → Removed folders** for retained indexes. Use **Diagnostics → Storage** or `airk doctor` for installation and storage locations. See [space management](../../operations.md#space-management).
For new plain indexes in 1.9, these configured limits do not cap growth. Monitor the volume as well as the reported quota status.

After resolving a space or access problem, open **Folders** in Admin to review the affected folder, or use `airk index status --in <folder>`. Use `airk index refresh --in <folder>` to request a fresh pass.

Native line-index preparation shares the existing optional native projection batch, SQL-slack admission and mandatory-grant protection. A 256-MiB source needs at most 4,096 block descriptors, within a 1-MiB index limit even for newline-dense input. Streaming derivation retains a bounded decoded block and descriptors, rather than a full source copy. The bounded index resource is included in scalar/source certification bytes before the read; source verification and index verification share that pass. The internal selected adapter keeps only boundary/prefix blocks; public reads continue complete authentication until the private policy cutover.

Retained-text ranges share the optional native projection batch and exact unique-new-resource admission. Their header is limited to 8 MiB, their root plus logical data to 64 MiB, and their ordered page references to 65,536. These are optional representation bounds: otherwise valid sources/extractions keep strict fallback. Root metadata is charged before logical certification; actual physical data pages use the existing per-turn byte and shared 128-page budget. A fixed insufficient allowance reports the next required size without automatically increasing limits.

Verify file/native/text work and imported work consume one shared per-turn byte allowance and 128-page ceiling. Unused outer counters no longer admit an extra imported allowance after file work. Oversized replies carry a bounded internal witness of the affected authenticated component values for later no-progress scheduling; this adds no background scheduling or automatic budget increase.
