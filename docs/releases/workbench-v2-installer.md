# Workbench v2 installer release notes

## Known issue

Portable v2 transfer cannot export a note that cites several indexes. Single-index bulk export counts each omitted note as `outside_scope` and exports the eligible records. The single-index picker lists eligible records. A single-record download request for the exact snapshot of a multi-index note reports `multi_index_export_unavailable`. You can save and reopen the note in its project on the same workstation. [Workbench known issues](../Workbench-v2/known-issues.md)
