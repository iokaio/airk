# AIRK 1.8.213 local source candidate

Windows setup records PATH entries that Windows refuses to open during the CLI
alias check and continues checking accessible entries. Silent setup selects the
alias during native Prepare. For a headless upgrade, the signed installer
accepts `/SKIPPATHALIASCHECK` with `/VERYSILENT /SUPPRESSMSGBOXES`. The native
setup receipt records the opt-out. Upgrade checks for retained indexes and
settings still apply.

The candidate carries the absolute Claude Code hook registration and typed Cargo,
.NET and pytest receipts from [1.8.212](release-1.8.212.md). The signed installer upgraded the live 1.8.211 installation in silent mode
with the default alias check. The catalog and settings were preserved. The
stock Claude Code registrar wrote eight absolute hook commands. The installed
Cargo and .NET gates both stopped at the first private-instance trial. The
stock adapter omitted typed receipts when the private endpoint differed
from the installed control path.
[Signed build and keep-data upgrade](../Bearing/analysis/phase2-route-proof.md#signed-18213-build-and-keep-data-upgrade-1-december-2026) · [Private gate results](../Bearing/analysis/phase2-route-proof.md#18213-private-instance-delivery-rerun)
