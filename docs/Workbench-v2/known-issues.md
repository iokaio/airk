# Known issues

| Issue | Affected surface | User-visible effect | Workaround | Owner or next step | Status |
| --- | --- | --- | --- | --- | --- |
| Portable v2 transfer of notes and recorded turn activity that cite several indexes (decisions 58 and 63) | Admin record downloads, Workbench web, Workbench VS Code and Workbench console/CLI | Single-index bulk export counts each omitted note or foreign-index trail row as `outside_scope` and exports the eligible items. An individual transfer of an affected item returns `multi_index_export_unavailable`. | Reopen the note or the recorded activity in its project on the same workstation to inspect its citations. | After the Workbench installer, design and authorize a new bundle version that records the index for each citation, with its own contract under decision 11. | Open |
