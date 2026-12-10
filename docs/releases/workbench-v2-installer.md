# Workbench v2 installer release notes

## Built-in local scoring

Workbench scoring and indexing run on the CPU on every platform. Both models are built into the service as FP16 weights and run at FP32 with candle. MiniLM builds the semantic index. The embedded gte scorer reranks Search results and selects Screen context offline. Both scoring options default on. Use `airk scoring status` to check model verification and readiness. Run `airk scoring off` to turn off Search reranking or `airk scoring off --screen-context` to turn off Screen context selection. If no pair finishes by the deadline, Workbench explains the fallback to ordinary Search order or unscored Screen context. [Scoring contract](../campaigns/workbench-v2/scoring-contract.md)

## Keep indexes when uninstalling on Windows

Windows uninstall now offers to keep indexes and settings. Silent uninstall
keeps them by default. To delete owned local data, pass both `/PURGE=1` and
`/ACKNOWLEDGE-RESET=1`. A later Windows or portable setup under the same user
can start with the kept catalog and indexes after verifying their format and
ownership. [Windows installation guide](../product/setup/service-installation.md#keep-indexes-and-settings-when-uninstalling-on-windows)

## Known issue

Portable v3 transfers individual records or selected classes that cite several indexes. Each admitted citation keeps its source index and saved revision. If any citation falls outside the export scope, the bundle reports a typed omission and withholds the affected record body. Earlier bundle files stay importable.

The first successful import of a multi-index item upgrades the private import archive to `airk.workbench.import-store/3`. This is a one-way upgrade. An older AIRK build refuses the upgraded archive and v3 bundle files. There is no installed Workbench archive to migrate for this release. [Recorded transfer contract](../campaigns/workbench-v2/record-transfer-v3-proposal.md) · [Workbench known issues](../campaigns/workbench-v2/known-issues.md)

Workbench case acceptance covers one witnessed build, indexed fixture and
format. Version 1 supports only a direct native executable that reads the
fixture on stdin and writes Manuscript DOCX on stdout. The bounds are 60
seconds, a 256 MiB executable, a 1 MiB fixture and an 8 MiB document.
Unverified process or file custody returns `custody_unavailable` before launch.
[Workbench known issues](../campaigns/workbench-v2/known-issues.md)
