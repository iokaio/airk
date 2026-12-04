# Workbench v2 installer release notes

## Known issue

Portable v2 transfer cannot export a note that cites several indexes or a trail row that cites a different index from the one owning the turn. Single-index bulk export counts each omitted note or affected row as `outside_scope` and exports the eligible items. The single-index picker lists eligible records. A single-record download request for the exact snapshot of a multi-index note reports `multi_index_export_unavailable`. Individual transfer of a foreign-index trail row returns the same reason. Reopen the note or trail in its project on the same workstation. [Workbench known issues](../Workbench-v2/known-issues.md)

Workbench case acceptance covers one witnessed build, indexed fixture and
format. Version 1 supports only a direct native executable that reads the
fixture on stdin and writes Manuscript DOCX on stdout. The bounds are 60
seconds, a 256 MiB executable, a 1 MiB fixture and an 8 MiB document.
Unverified process or file custody returns `custody_unavailable` before launch.
[Workbench known issues](../Workbench-v2/known-issues.md)
