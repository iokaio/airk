# After 1.9: open follow-ups

These items came out of the AIRK 1.9.0 publication on 13 December 2026. None has started. Each waits for the owner to start it.

## Release workflow

- **Lengthen the Marketplace publication check.** `extension-release.yml` verifies the published extension with 7 attempts over at most 180 seconds. For 1.9.0 the Marketplace took longer than that to list the new version, so the check failed and the listing was verified by hand. A rerun of the failed job also cannot download the first attempt's artifact. Give the check a window that covers the usual listing delay, and let a rerun verify without the original artifact.
- **Re-verify the published Linux and macOS assets.** After publication only the Windows assets were checked locally with `verify-published-release.py --platform win32-x64 --authenticode`. Run the same check for the Linux and both macOS assets.

## Product

- **Fix the Windows uninstall "file in use" failure.** The signed uninstaller can fail with "file in use" because Inno Setup holds `unins000.dat` while `airksvc --finish-inno-removal` opens it to verify the wrapper pair (`crates/airk-service/src/setup_role/inno.rs`, `verify_wrapper_pair` and `hold_wrapper_file`). It is a known issue in 1.9.0.

## Gemini CLI as a Workbench agent

Owner decision, 13 December 2026: in 1.9.1 Gemini CLI is supported only as an MCP client connected through Manual setup ([agent-discovery-fix.md](1.9.1/agent-discovery-fix.md)). Making it a Workbench agent needs a launch adapter, a sign-in check, permission mapping, approval relay and qualification like the other five agents. Not started; waits for the owner.

## Owner decisions from the 1.9 documentation survey

- Whether to close the Workbench v2 campaign and archive its folder under `docs/history`.
- What the "Current assignment" section of `AGENTS.md` (and `docs/campaigns/agent-current-work.md`) should name next.
- Which installed-test result to record as the final 1.9 installed gate, with its build, host and case receipt.
- Whether to finish and publish the 1.9 announcement draft.
