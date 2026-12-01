# AIRK 1.8.213 local source candidate

Windows setup records PATH entries that Windows refuses to open during the CLI
alias check and continues checking accessible entries. Silent setup selects the
alias during native Prepare. For a headless upgrade, the signed installer
accepts `/SKIPPATHALIASCHECK` with `/VERYSILENT /SUPPRESSMSGBOXES`. The native
setup receipt records the opt-out. Upgrade checks for retained indexes and
settings still apply.

The candidate carries the absolute Claude Code hook registration and typed Cargo,
.NET and pytest receipts from [1.8.212](release-1.8.212.md). The signed build,
keep-data upgrade, and installed Cargo and .NET delivery gates are pending.
[Phase 2 route proof](../Bearing/analysis/phase2-route-proof.md)
