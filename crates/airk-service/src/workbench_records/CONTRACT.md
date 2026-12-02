# Workbench repository admission

The resident service owns the private Workbench data and supplies the
admitted installation control root and index scope. [Store's database
contract](../../../airk-store/src/service/workbench_records/CONTRACT.md)
owns the versioned SQLite database, its schema and transaction rules.
[Core](../../../airk-core/src/workbench_records/CONTRACT.md) owns the
encoded payloads and digest inputs.

The service binds an existing protected control directory with the native
directory pin and calls the Store repository API. The admission adapter
opens the fixed Workbench child without following links, creates an
owner-private child only for writes and passes a pinned directory handle to
Store. It checks the database and journal with the native owner-private
regular-file policy. Native application code supplies the selected index and
admitted roots before using the repository. The service's boundary tests
exercise real private directory admission and the Store API together.
