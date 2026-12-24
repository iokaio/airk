# Workbench installer release notes

> **AIRK 1.9 installer notes.** AIRK 1.10 has no scoring or embedding models and no `airk scoring` command. For 1.10, read [installation and recovery](../product/setup/service-installation.md) and the [1.10.0 release notes](release-1.10.0.md).

## Built-in local scoring

Workbench scoring and indexing run on the CPU on every platform. Both models are built into the service as FP16 weights and run at FP32 with candle. MiniLM builds the semantic index. The embedded gte scorer reranks Search results and selects Screen context offline. Both scoring options default on. Use `airk scoring status` to check model verification and readiness. Run `airk scoring off` to turn off Search reranking or `airk scoring off --screen-context` to turn off Screen context selection. If no pair finishes by the deadline, Workbench explains the fallback to ordinary Search order or unscored Screen context. [Scoring contract](../campaigns/workbench-v2/scoring-contract.md)

## Keep indexes when uninstalling on Windows

Windows uninstall now offers to keep indexes and settings. Silent uninstall
keeps them by default. To delete owned local data, pass both `/PURGE=1` and
`/ACKNOWLEDGE-RESET=1`. A later Windows or portable setup under the same user
can start with the kept catalog and indexes after verifying their format and
ownership. [Windows installation guide](../product/setup/service-installation.md#keep-indexes-and-settings-when-uninstalling-on-windows)

In the signed Windows installer, Keep can stop with “file in use” (`os error 32`) after service removal. Indexes and settings survive. If the next setup reports `kept_program_cleanup_incomplete`, remove the documented program leftovers before reinstalling. [Windows recovery steps](../campaigns/workbench-v2/known-issues.md#windows-uninstall-stops-with-file-in-use)

## Record transfer and archive compatibility

Portable v3 transfers individual records or selected classes that cite several indexes. Each admitted citation keeps its source index and saved revision. If any citation falls outside the export scope, the bundle reports a typed omission and withholds the affected record body. AIRK accepts `airk.workbench.transfer/3`. A v1 file returns `unsupported_bundle_version`.

New private archives use `airk.workbench.import-store/4` and retain the sender envelope for each item. AIRK refuses earlier archives with `unsupported_archive_version` and preserves their bytes. [Core transfer contract](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-core/src/workbench_records/transfer/CONTRACT.md) · [Store transfer contract](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-store/src/service/workbench_records/transfer/CONTRACT.md)

## Known issue

Workbench case acceptance covers one witnessed build, indexed fixture and
format. Version 1 supports only a direct native executable that reads the
fixture on stdin and writes Manuscript DOCX on stdout. The bounds are 60
seconds, a 256 MiB executable, a 1 MiB fixture and an 8 MiB document.
Unverified process or file custody returns `custody_unavailable` before launch.
[Workbench known issues](../campaigns/workbench-v2/known-issues.md)
