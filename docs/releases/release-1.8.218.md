# AIRK 1.8.218 Workbench source candidate

- Uninstall a live Windows 1.8.213 installation through Windows Settings or
  its original uninstaller before running Windows Setup. If Setup finds
  verified leftovers, review the reset and consent to cleanup in the wizard,
  or use `/ACKNOWLEDGE-RESET=1` for silent setup. This reset starts a fresh
  catalog. Add your existing source folders to the new index after setup.
- Windows Setup upgrades a current-format installation in place and preserves
  its indexes.
- Catalog commands with `--output json` write one JSON document per invocation,
  including compound operations such as index setup.

The native package includes the [offline Workbench scorer](release-1.8.214.md).
See the [installation notes](workbench-v2-installer.md) for setup and record
transfer guidance. The [Workbench ledger](../campaigns/workbench-v2/ledger.md) records
build and installed qualification.
