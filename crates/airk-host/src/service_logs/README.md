# Service diagnostic logs

The service writes a bounded owner-wide diagnostic ring and a separate raw job error ring. The rings belong to the service's canonical control root. CLI and Admin log reads use the native record format in `airk_core::service_logs`. Project log reads filter on the original binding and omit resident process identity.

The resident writer takes the acquired service lease as its authority to record startup and shutdown. Start and terminal records are synchronously flushed. The next start uses the most recent retained resident record to report a preceding instance that left no terminal outcome. See the [service lifetime contract](../../../airk-service/src/service_runtime/CONTRACT.md#resident-exit-diagnostics).
