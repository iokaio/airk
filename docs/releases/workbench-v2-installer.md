# Workbench v2 installer release notes

## Known issue

Portable v2 transfer cannot export a note that cites several indexes or a trail row that cites a different index from the one owning the turn. Single-index bulk export counts each omitted note or affected row as `outside_scope` and exports the eligible items. The single-index picker lists eligible records. A single-record download request for the exact snapshot of a multi-index note reports `multi_index_export_unavailable`. Individual transfer of a foreign-index trail row returns the same reason. Reopen the note or trail in its project on the same workstation. [Workbench known issues](../Workbench-v2/known-issues.md)
