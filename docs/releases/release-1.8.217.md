# AIRK 1.8.217 Workbench source candidate

Uninstall a previous schema-1 Inno installation through Windows Settings or
its original uninstaller before running Windows Setup. Confirm the cleanup of
verified leftover data in the wizard, or pass `/ACKNOWLEDGE-RESET=1` to silent
Setup. The new installation starts with an empty catalog. Add your existing
source folders to the new index after setup.

- Setup shows a bounded notice for leftovers that need attention. The notice
  points to the retained setup report for details.
- AIRK Help works before a project is configured. When a CLI read lacks an
  explicit scope, AIRK resolves it through the catalog's default grant.
- Index setup reports recognized apply refusals with their reason. For an
  unrecognized outcome, AIRK tells the caller to check the result before
  applying the request again.
- Standalone installers carry the runtime inventory and build receipt. Health
  verifies them against the running service. Windows packaging also checks the
  extracted installer with the native build observer.

The native package includes the offline gte scorer. Search reranking and Screen
context selection default on and can be switched independently. If scoring
cannot finish, the service reports the reason and returns ordinary Search order
or the unscored selection. Relevance can vary with the query and indexed
content. This candidate uses INT8 inference on CPU.

The [Workbench ledger](../campaigns/workbench-v2/ledger.md) records build and installed
qualification. See the [installation notes](workbench-v2-installer.md) for
setup and record transfer guidance.
