# Workbench store fixture

`store-v2.sql` and `import-store-v4.sql` pin the exact bootstrap layouts
for the [native records database](../../../src/service/workbench_records/CONTRACT.md)
and the [import archive](../../../src/service/workbench_records/transfer/CONTRACT.md).
Earlier layouts document the markers that refusal tests use to verify byte preservation. Each layout contains an empty
schema and its format marker.
The [Core fixtures](../../../../airk-core/tests/fixtures/workbench_records/)
supply synthetic payloads for the disposable databases.
