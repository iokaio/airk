# Workbench v2 webview delivery spike

This directory is a Phase 0 probe for decision 13. It implements a manifest-verified,
digest-addressed cache and a strict-CSP VS Code webview bridge so the host can be
measured independently of the shipping Workbench UI.

It is intentionally **not wired into extension activation**, commands, views,
`package.json`, or packaging. The compiled `out/workbenchSpike/` tree is excluded by
the extension's current package file allowlist. Run the probe through
`scripts/dev/workbench-probes/webview/` only.