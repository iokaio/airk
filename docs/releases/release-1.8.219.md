# AIRK 1.8.219 Workbench source candidate

- CLI reads without an explicit or saved scope can select the one index that
  covers the current folder, including an index that belongs to an index set.
  When several indexes cover the folder, AIRK asks you to select a scope.
- After a full Windows uninstall with consent to purge indexes, Setup can
  reinstall to the default program location. The uninstaller cleans up its
  verified handoff file so it does not block the next install.
- Windows Setup shows clearer refusal headlines so you can see why setup
  stopped before opening the detailed report.
- Reinstall can retire an owned index root after a stopped writer leaves an
  unfinished quota reservation or an empty lease. It reports torn quota
  records written by older builds and continues retiring the owned root.

See the [Windows installation guide](../service-installation.md) for setup,
upgrade, and removal. The [Workbench ledger](../Workbench-v2/ledger.md) records
build and installed qualification.
