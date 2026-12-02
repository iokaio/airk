# Workbench store fixture

store-v1.sql is the retained logical layout of the
[Workbench database](../../../src/service/workbench_records/CONTRACT.md).
It contains only an empty database schema and its format marker. Load it
into an isolated SQLite database for native reopen checks. The
[Core fixtures](../../../../airk-core/tests/fixtures/workbench_records/)
hold the synthetic record payloads.
