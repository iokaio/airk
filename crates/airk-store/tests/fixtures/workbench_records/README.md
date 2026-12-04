# Workbench store fixture

`store-v2.sql` and `import-store-v2.sql` pin the exact bootstrap layouts
for the [native records database](../../../src/service/workbench_records/CONTRACT.md)
and the [import archive](../../../src/service/workbench_records/transfer/CONTRACT.md).
The version 1 layouts let refusal tests verify that both databases reject the
retired format and preserve the existing bytes. Each layout contains an empty
schema and its format marker.
The [Core fixtures](../../../../airk-core/tests/fixtures/workbench_records/)
supply synthetic payloads for the disposable databases.
