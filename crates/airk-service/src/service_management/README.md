# Native registry management

The service metadata actor receives native management requests, catalog connection requests and missing-source reports. It owns one writable registry, catalog coordinator and service lease. The mailbox holds up to 32 waiting requests. During a maintenance turn the worker borrows exclusive use of the writable state, and the actor can answer eligible observations from committed Store data. Each request returns through its original reply channel.

- `actor.rs` schedules maintenance, services observations and honors recovery, checkpoint and shutdown.
- `mailbox.rs` preserves admission order and capacity for deferred requests. The worker returns the original owner through a separate completion slot.
- `maintenance.rs` advances plans, saved catalog work, missing-source recovery and clean-break upkeep.
- `observation.rs` validates the service instance, registry namespace and live catalog clock before delivering a saved result.
- `../service_management.rs` owns native operation dispatch, mutation settlement and caller deadlines.

Run the service management cases and the Store commit-interleaving case with the checked-in Nextest profile.

```console
cargo nextest run --profile ci --locked --offline -p airk-service -p airk-store --lib --no-default-features --features airk-service/test-i4-fixture --build-jobs 4 --test-threads 1 --no-fail-fast --retries 0 --timings -E 'test(/^service_management::/) | test(=service::registry::tests::saved_registry_snapshot_survives_an_overlapping_wal_commit_and_next_read_sees_it)'
```

The [service contract](../service_runtime/CONTRACT.md#registry-observations-and-maintenance) and [Store contract](../../../airk-store/src/service/registry/CONTRACT.md#stable-committed-registry-observations) define the delivery and snapshot rules.
