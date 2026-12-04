# Known issues

| Issue | Affected surface | User-visible effect | Workaround | Owner or next step | Status |
| --- | --- | --- | --- | --- | --- |
| Portable v2 transfer of notes that cite several indexes (decision 58) | Admin record downloads, Workbench web, Workbench VS Code and Workbench console/CLI | Single-index bulk export omits each such note and counts it as `outside_scope`. A single-record download returns `multi_index_export_unavailable`. | Save and reopen the note within its project on the same workstation to inspect its citations. | After the Workbench installer, design and authorize a new bundle version that records the index for each citation, with its own contract under decision 11. | Open |
