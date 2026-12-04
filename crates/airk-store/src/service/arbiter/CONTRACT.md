# Independent Arbiter stage state and asset custody

Owner: airk-store::service::{arbiter,arbiter_assets}. New state decision recorded
15 November 2026 under the approved Focus/Context contract. This is not an
airk-state/1 modification.

Current configuration and assets live in the private arbiter-v3 directory under
the actual ServiceLease. The device store reads and writes
`airk.arbiter.configuration/5` with exact installation, source namespace and
compiled device catalog bindings. Ordinary reads and missing-state inspection
create nothing. An unknown version or malformed document is refused with its
bytes intact.

Explicit Initialize takes the native service lease, writer lock and
descriptor-relative configuration lock. It requires proof of absence or the
exact bounded digest of a single retained v1/v2 configuration. It publishes a
new revision-one configuration with both stages disabled and empty. A current
file already on disk must pass the current decoder. A directory or interrupted
lock alone does not establish that initialization completed.

Each mutation uses a common monotonic revision and validates both stages before
publishing. Changes to either stage revoke stale composed delivery. Original
native asset pins and resident reservations remain held until actual drain
settlement. Reads and restarts do not provision missing assets.

Detailed asset publication/removal fences remain owned by
[the asset transaction contract](../arbiter_assets/CONTRACT.md).


The store refuses ordinary mutation when the current file is absent and
retained v1/v2 state is present. Explicit initialization checks the retained
digest and original management liveness before publication.

Native current-format catalog rebinding, where authorized, uses independently
authenticated compiled catalogs and source bindings, the exact prior bytes and
revision, and the live owning authorization predicate. The original installation
and source namespace remain bound.

Retained archive AND staged configuration files execute one common file.sync_all fence after either fresh creation/write OR reopening matching existing bytes. Recovery opens ReadWrite for the Windows FlushFileBuffers capability, preserves exact byte/object custody, then fsyncs the file before directory.sync or configuration replacement. Matching bytes or a directory fsync never proves file-data durability. A failed sync propagates before publication; the original active configuration and retained objects remain. Only a later explicit authorized recovery can retry the file fsync. The injectable retention-sync seam is private; public native methods always use real File::sync_all, never a metadata success bit.

The read-only initialization status requires positively observed absence of
the current file and the presence of a retained v1/v2 configuration. An
ambiguous retained digest refuses. A malformed current file is refused through
the device decoder. With no current or retained file, management reports
ordinary disabled state. The service verifies that no live work remains before
issuing the initialization observation.

The same decoder rejects configuration/3 and /4 for management and diagnostics.
The focused store tests exercise refusal, unchanged original bytes and absence
of a replacement or archive. Current assets/4 receipts still carry their
established configuration/4 provenance label.
