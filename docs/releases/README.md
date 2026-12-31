# Release records

See [GitHub Releases](https://github.com/iokaio/airk/releases/latest) for the latest published version. This workspace contains [AIRK 1.10.6](release-1.10.6.md). Open issues are in [known issues](known-issues.md), which is updated with each release note.

## Current: AIRK 1.10

| Version | Published | Changes |
| --- | --- | --- |
| [1.10.6](release-1.10.6.md) | [Release status](https://github.com/iokaio/airk/releases) | Connects every coding agent in one review in Agent setup, with the skills, and starts at the open project in VS Code |
| [1.10.5](release-1.10.5.md) | 30 December 2026 | Lets AIRK in VS Code recover after a long break, tells agents when a cited file changed, and makes Map change say when it cannot follow `require()` |
| [1.10.4](release-1.10.4.md) | 28 December 2026 | Adds a signed Mac installer app, improves repair and refresh messages, and tracks individually excluded folders after a rename |
| [1.10.3](release-1.10.3.md) | 26 December 2026 | Measures large folders before indexing, shows why index changes are blocked and cleans up finished Setup files |
| [1.10.2](release-1.10.2.md) | 24 December 2026 | Changes how VS Code shows MCP tools, explains how agents connect and removes duplicate skill warnings |
| [1.10.1](release-1.10.1.md) | 24 December 2026 | Gives Workbench a shorter VS Code tab and explains how to replace AIRK 1.9 |
| [1.10.0](release-1.10.0.md) | 24 December 2026 | Deterministic local search, the simplified Workbench, agent setup and upgrading from 1.9 |

The [1.10 delivery record](../campaigns/trim/ledger.md#airk-1100-is-published-24-december-generations-30-and-31) holds the publication evidence for 1.10.0 and 1.10.1. The 1.10.2 release is on [GitHub Releases](https://github.com/iokaio/airk/releases/tag/v1.10.2); its publication record is not yet in the repository. The [1.10.6 plan](../campaigns/1.10.6/plan.md#publication-of-1105) holds the publication record of 1.10.5. To check a download, follow [release verification](../product/setup/release-verification.md).

## Earlier versions

None of these records describes AIRK 1.10. Each keeps its original version, date and qualification limits, and a record alone does not establish publication. Section 3 of the [project history](../HISTORY.md#3-release-records) states what each record claims.

- [1.9.12 release notes](release-1.9.12.md) cover first-run setup, Workbench approvals and recorded turns. They belong to a private candidate of the 1.9 repair plan, which was suspended; 1.9.12 was not published.
- [1.9.0 release notes](release-1.9.0.md), published 13 December 2026 on GitHub, the downloads site and the VS Code Marketplace ([publication record](release-1.9.0.md#publication-2026-12-13)): Workbench and its four role flows, per-turn AIRK tools, five agent CLIs, appearance switching, multi-index Records, offline CPU scoring with the embedded gte model and the registry upgrade to WAL. The notes preserve the earlier candidate record under Development history. Its [issue list](../campaigns/workbench-v2/known-issues.md) covers 1.9.0 only. AIRK 1.9 used portable v3 record bundles and produced v4 private archives with sender provenance. AIRK 1.10 leaves old records and archives in place. [Imported Records](release-1.9.0.md#imported-records) · [Store transfer contract](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-store/src/service/workbench_records/transfer/CONTRACT.md)
- [1.8.219 Workbench source candidate](release-1.8.219.md) fixed implicit CLI scope and reinstall with leftover predecessor state. The [signed Windows uninstaller file lock](../campaigns/workbench-v2/known-issues.md#windows-uninstall-stops-with-file-in-use) is a separate issue in 1.9.0.
- [1.8.218 Workbench source candidate](release-1.8.218.md) covers Windows predecessor reset, in-place upgrades and catalog JSON output.
- [1.8.217 Workbench source candidate](release-1.8.217.md) improves setup notices, Help and catalog scope, index setup refusals, and installed build health.
- [1.8.216 Workbench source candidate](release-1.8.216.md) updates source change recovery, portable removal custody and CLI output.
- [1.8.215 Workbench source candidate](release-1.8.215.md) fixes portable purge and runtime health evidence.
- [1.8.214 Workbench source candidate](release-1.8.214.md) bundles the offline gte scorer and adds portable setup.
- [1.8.213 local source candidate](release-1.8.213.md) fixes Windows setup when an alias PATH entry is inaccessible.
- [1.8.212 local source candidate](release-1.8.212.md) brings the Claude Code hook route fixes and console readers to a Windows installer candidate.
- [1.8.211 local source candidate](release-1.8.211.md) restores upgrade compatibility with older setup receipts.
- [1.8.210 local source candidate](release-1.8.210.md) prepares the version-matched service and extension for the Bearing study.
- [1.8.209 local source candidate](release-1.8.209.md): the unified Explorer, Admin and Workbench UI ported onto loopback HTTP, on top of 1.8.208. Installed and platform qualification remain separately recorded.
- [1.8.208 local source candidate](release-1.8.208.md): local trust simplification (plain HTTP on loopback, no credentials or grants, fences as consistency checks, automatic migration of https installs with CA removal), operation-record pruning and service-owned Answer jobs. Installed and platform qualification remain separately recorded.
- [1.8.207 local source candidate](release-1.8.207.md): canonical manual agent setup, open-read and Workbench repairs, shared 8192-token/120-second defaults, Service/Agents navigation and additive qualification contracts. Artifact, installed and model qualification remain separately recorded.

The following notices retain historical candidate status.

The 1.8.23 manual installation reported an HTTP cleanup refusal. Its subsequent
native fix is an untested source checkpoint; no replacement installer was built.
Repair and qualification stopped at the user's direction on 10 November 2026.

- [1.8.35 split candidate](release-1.8.35.md): open agent connections (default scope stored by the service; agent choice off by default, narrowing only inside the assigned set; `list_indexes` and any index when on), one-click agent connection from the Explorer that follows the window's search scope, union search scope, index and index-set descriptions, `limit_per_index` and concurrent member reads with `index_name`/`elapsed_ms`, Workbench named-index reads, `airkctl agents connect --open`, `agents default`, `tools call --index/--set/--connection`, `library describe` (U104–U109). Manifests synchronized at 1.8.35.
- [1.8.34 split candidate](release-1.8.34.md): a new index is readable at once (setup creates its index set; **Make readable** for older indexes), live indexing progress in AIRK Admin and the Explorer, the Explorer's index actions, usage and activity (U103), `airkctl progress`/`jobs`, and a session relay that follows the operation table. Manifests synchronized at 1.8.34.
- [1.8.33 split candidate](release-1.8.33.md): index setup works on a new installation (data and cache folders created; setup refusals named), the M24 folder dialog, a data root default, and readable Agents (manual MCP configuration), Usage, Activity and Help pages. Manifests synchronized at 1.8.33.
- [1.8.32 split candidate](release-1.8.32.md): the installed service creates its index catalog on first start (1.8.31 never did, so no index could be created and AIRK Admin had no listener); `airkctl` commands find the installed service without `--service-runtime-dir`. Manifests synchronized at 1.8.32; the four U102 items move to a later candidate.
- [1.8.31 split candidate](release-1.8.31.md): index creation completed: admin Index library and Usage pages, `airkctl library` and service management, typed confirmation (U98), Storage cleanup, Windows sign-in startup, window search scopes, read-only Explorer Indexing with Open AIRK Admin (U97); `airk-cli` split into ten crates. Manifests synchronized at 1.8.31; four planned items moved to 1.8.32 (U102).
- [1.8.30 split candidate](release-1.8.30.md): 1.8.29 plus upgrades with VS Code open (I4 replacement notice), a setup process scan that tolerates exiting processes, cleanup of pre-split stdio agent entries and the downloads link. Manifests synchronized at 1.8.30; installed and platform qualification pending.
- [1.8.29 split candidate](release-1.8.29.md): 1.8.27 plus setup taking over a pre-split retirement that stopped before moving anything, and a progress page while the installer checks data locations. Manifests synchronized at 1.8.29 (1.8.28 unused); installed and platform qualification pending.
- [1.8.27 split candidate](release-1.8.27.md): 1.8.26 plus a version line on every Management tab that names the installed extension version even when no AIRK Service is found. Manifests synchronized at 1.8.27; installed and platform qualification pending.
- [1.8.26 split candidate](release-1.8.26.md): 1.8.25 plus setup's refusal while a pre-split AIRK extension runs and a Windows process scan that no longer refuses upgrades. Manifests synchronized at 1.8.26; installed and platform qualification pending.
- [1.8.25 split candidate](release-1.8.25.md): 1.8.24 plus the pre-split retirement fix and the installer's report of anything setup leaves behind. Manifests synchronized at 1.8.25; installed and platform qualification pending.
- [1.8.24 first split candidate](release-1.8.24.md): `airk` service only, `airkctl` client, UI-only universal VSIX, admin pages, locally signed Windows AIRK Service installer. Manifests synchronized at 1.8.24; installed and platform qualification pending.
- [1.8.23 Windows debug manual-test candidate](release-1.8.23.md): then-required full uninstall, including the same build (superseded by the [1.9 upgrade rules](release-1.9.0.md#upgrade-and-compatibility)); empty successor without automatic indexing; ordinary reopen reconnects; Reconnect uses existing reviewed single/combined scopes. Source manifests and lockfiles are synchronized at 1.8.23; the Windows debug native package and VSIX are built and package-verified. Installed-editor and platform qualification remain pending.
- [1.8.22 local VSIX candidate](release-1.8.22.md) (failed manual-test artifact; corrected source prepared for 1.8.23): one resident `airk.exe` (the service), with workers inside it; one session per VS Code window; direct HTTPS agents and credential helper. Reconnect created an index before failing its scope check. Original artifact identity and evidence are retained.
- [1.8.20 local VSIX candidate](release-1.8.20.md) (dated history, corrected by 1.8.22): a fresh install registers login startup, so the service keeps running and starts again after a reboot; Explorer restarts an idle-exited service and flags agent configurations that name a removed launcher.
- [1.8.19 local VSIX candidate](release-1.8.19.md) (dated history; its "agent configurations outside VS Code are not edited" is reversed in 1.8.22): until 1.9.0, installing over an earlier version stops and removes it and installs fresh; no index is created until you add one.
- [1.8.18 local VSIX candidate](release-1.8.18.md): focused simplification closeout, unchanged state baseline and explicit qualification evidence for Windows manual testing.
- [1.8.16 clean-break baseline](release-1.8.16.md): persisted `airk-state/1` baseline and retained failed installed-editor acceptance.
- [1.8.14 implementation record](release-1.8.14.md): unpublished One AIRK implementation in progress; C0 source metadata and later acceptance evidence remain distinct.
- [1.8.12 manual-test working build](release-1.8.12.md): persistent Explorer notice dismissal, automatic AIRK extension replacement and current local qualification.
- [1.8.11 manual-test working build](release-1.8.11.md): simplified Indexing, index deletion and its original Windows package evidence.
- [1.8.8 manual-test checkpoint](release-1.8.8.md): retained phase identities and validation before later manual acceptance and promotion.
- [1.8.7](release-1.8.7.md): all unpublished 1.8.0-1.8.6 changes, complete CLI/MCP/Workbench read results, configured concurrency and dated validation.

Versioned release notes and dated release evidence live here. Each record retains its original version, date and qualification limits; a record alone does not establish publication. Current release procedures remain in the [release workflow](../development/release-workflow.md).

## Versions

- [1.7.6](./release-1.7.6.md) — published stable release (2026-10-31): review 02 follow-up (setup review, native execution control, uninstall cleanup, data purge, advisory gate)
- [1.7.3](./release-1.7.3.md) — published stable release: Marketplace images, release promotion and repository review fixes

- [1.7.2](./release-1.7.2.md) — Explorer toolbar and panel project selection candidate
- [1.7.1](./release-1.7.1.md) — compact Workbench controls candidate
- [1.7.0](./release-1.7.0.md) — unreleased Workbench candidate
- [1.6.4](./release-1.6.4.md)
- [1.6.3](./release-1.6.3.md)
- [1.6.2](./release-1.6.2.md)
- [1.6.1](./release-1.6.1.md)
- [1.6.0](./release-1.6.0.md)
- [1.5.12](./release-1.5.12.md)
- [1.5.11](./release-1.5.11.md)
- [1.5.10](./release-1.5.10.md)
- [1.5.9](./release-1.5.9.md)
- [1.5.8](./release-1.5.8.md)
- [1.5.7](./release-1.5.7.md)
- [1.5.6](./release-1.5.6.md)
- [1.5.5](./release-1.5.5.md)
- [1.5.4](./release-1.5.4.md)
- [1.5.3](./release-1.5.3.md)
- [1.5.2](./release-1.5.2.md)
- [1.5.1](./release-1.5.1.md)
- [1.5.0](./release-1.5.0.md)
- [1.4.4](./release-1.4.4.md)
- [1.4.3](./release-1.4.3.md)
- [1.4.2](./release-1.4.2.md)
- [1.4.1](./release-1.4.1.md)
- [1.4.0](./release-1.4.0.md)
- [1.3.2](./release-1.3.2.md)
- [1.3.1](./release-1.3.1.md)
- [1.3.0](./release-1.3.0.md)
- [1.2.5](./release-1.2.5.md)
- [1.2.4](./release-1.2.4.md)
- [1.2.3](./release-1.2.3.md)
- [1.2.2](./release-1.2.2.md)
- [1.2.1](./release-1.2.1.md)
- [1.2.0](./release-1.2.0.md)
- [1.1.4](./release-1.1.4.md)
- [1.1.3](./release-1.1.3.md)
- [1.1.2](./release-1.1.2.md)
- [1.1.1](./release-1.1.1.md)
- [1.1.0](./release-1.1.0.md)
- [1.0.0](./release-1.0.0.md)

## Dated records

- [October 17, 2026 release summary](releases-2026-10-17.md)
- [Historical 0.1.0 review and release checklist](release-checklist-0.1.0.md)

- [1.7.1 local candidate — compact Workbench and first opening](release-1.7.1.md)
