# Workbench record database

This Store module owns the versioned SQLite schema, durable trail sequence,
per-class policies and native transaction and read APIs. The service passes
an admitted installation control root and native directory and file policy.
The [contract](CONTRACT.md) describes the persisted rows and the focused
fixture checks.
