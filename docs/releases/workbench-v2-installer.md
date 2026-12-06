# Workbench v2 installer release notes

## Built-in local scoring

The service installer and portable archives include gte-reranker-modernbert-base. Search reranking and Screen context selection work offline and default on. Use `airk scoring status` to inspect model verification and the active route. To turn off Search reranking, run `airk scoring off`. For Screen context, run `airk scoring off --screen-context`. The INT8 graph runs on CPU on every platform. GPU acceleration uses the built-in FP16 graph with NVIDIA CUDA on Windows and Linux. macOS runs the INT8 graph on CPU. AIRK ships no vendor libraries. When the user's CUDA or cuDNN libraries are absent or the GPU cannot run the graph, AIRK uses CPU. If scoring cannot finish in time, Workbench explains the fallback to ordinary Search order or unscored Screen context. [Scoring contract](../Workbench-v2/scoring-contract.md)

## Keep indexes when uninstalling on Windows

Windows uninstall now offers to keep indexes and settings. Silent uninstall
keeps them by default. To delete owned local data, pass both `/PURGE=1` and
`/ACKNOWLEDGE-RESET=1`. A later Windows or portable setup under the same user
can start with the kept catalog and indexes after verifying their format and
ownership. [Windows installation guide](../service-installation.md#keep-indexes-and-settings-when-uninstalling-on-windows)

## Known issue

Portable v2 transfer cannot export a note that cites several indexes or a trail row that cites a different index from the one owning the turn. Single-index bulk export counts each omitted note or affected row as `outside_scope` and exports the eligible items. The single-index picker lists eligible records. A single-record download request for the exact snapshot of a multi-index note reports `multi_index_export_unavailable`. Individual transfer of a foreign-index trail row returns the same reason. Reopen the note or trail in its project on the same workstation. [Workbench known issues](../Workbench-v2/known-issues.md)

Workbench case acceptance covers one witnessed build, indexed fixture and
format. Version 1 supports only a direct native executable that reads the
fixture on stdin and writes Manuscript DOCX on stdout. The bounds are 60
seconds, a 256 MiB executable, a 1 MiB fixture and an 8 MiB document.
Unverified process or file custody returns `custody_unavailable` before launch.
[Workbench known issues](../Workbench-v2/known-issues.md)
