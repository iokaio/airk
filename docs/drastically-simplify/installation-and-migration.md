# Installation and migration for AIRK 1.10.0

[Plan and decisions](../drastically-simplify.md) · [Design gallery](README.md) · [Installer sequence](implementation-plan.md#internal-installer-sequence)

## Required packages

**AIRK 1.10.0 requires three independently usable release files for every supported platform.** The [current build matrix](../development/ci-and-builds.md#build-matrix) gives twelve required combinations. Apply all three requirements to every additional target. A failed, missing or unverified combination blocks release. Distribute the standalone installer independently as well as inside the extension.

| Supported target | Self-contained [VSIX](https://code.visualstudio.com/api/working-with-extensions/publishing-extension#platform-specific-extensions) | Standalone installer | Zero-install portable |
| --- | --- | --- | --- |
| Windows x64 | `win32-x64` | `.exe` | `.zip` |
| Linux x64 | `linux-x64` | `.tar.gz` with installer | `.zip` |
| macOS Apple silicon | `darwin-arm64` | `.dmg` | `.zip` |
| macOS Intel | `darwin-x64` | `.dmg` | `.zip` |

Use the same verified native build for each target's three formats. Include `airksvc`, `airk`, the service web UI, offline manual, skill catalog and required notices. Each format must work on a clean machine with the network disconnected and no AIRK cache. Only the extension route requires VS Code. A developer archive, download link or package for another architecture cannot satisfy a row.

## Two installation routes, one native installation

The [1.9 universal extension](../../packages/vscode/README.md) can fetch a separate installer. Every 1.10 VSIX **must contain** the verified standalone installer for its target, including everything needed for offline setup. Installation must finish within the extension's guided flow. Never redirect the user to acquire or run a second package.

- **Shortcut.** Keep [the `rk` choice](cli.md#installation-and-the-rk-shortcut) in the shared installer. Show the actual shortcut in both setup receipts. A second installation reuses the original selection.
- **Standalone first.** Install the matched `airksvc` and `airk` pair with the complete local Workbench, Admin and Help web UI and bundled manual. Leave VS Code untouched. A later extension verifies the installation and reuses it when compatible.
- **VSIX first.** In a trusted local VS Code session, show one AIRK setup review with version, destination and shortcut choice. On approval run the bundled installer, honor required OS prompts, check health and connect. If declined, leave setup available in Admin. The user can continue later without reacquiring the package. Keep installed binaries outside the disposable extension directory. The same native installer owns setup, repair, upgrade and uninstall in both routes.
- **Repeat or upgrade.** Serialize both entry points with the same setup lock. After acquiring it, recheck for work another installer completed. Verify the native pair against its installation record and check [extension capabilities](../split/contracts.md). Reuse a healthy compatible installation regardless of which route created it unless the user explicitly approves an upgrade. Repair damage explicitly. Never silently downgrade a newer pair or mix versions. Quiesce verified processes before replacement, check health and recover interrupted work.
- **Remove either component.** Removing the extension leaves native clients, data and service intact. Removing the native pair leaves the extension in an actionable disconnected state. Separate data deletion requires an explicit choice. Preserve user preferences, aliases, grants, unrelated agent entries and custom skills.

Prove both orders, repeat installs, old and new combinations, concurrent windows, failed verification, cancellation, interruption, recovery, rollback and uninstall. Confirm one service, one active pair, unchanged scopes and no automatic indexing. Preserve independent payload verification, signatures and platform-specific installer requirements.

## Run the portable ZIP

Extract the entire ZIP into a new private, writable folder. Keep its contents together. From that folder run `.\rk.cmd open` in PowerShell on Windows or `./rk open` on Linux and macOS. Use the same launcher with `doctor` to verify the version and location. The launcher selects its own CLI and service, even if another `airk` or `rk` is on PATH. The browser opens Admin or Workbench. Approve folders separately.

**Zero install means extract and run.** No installation wizard, `service setup --portable` command, managed registration, elevated setup, permanent PATH entry, system shortcut, login item or extension installation. Preserve executable permissions on Unix and the signed app layout on macOS. Verify the payload locally before first use. Installing the copy of the target VSIX included in the archive is a separate user choice. Never invoke it to launch portable AIRK.

Keep portable indexes, settings, logs and control files in private storage belonging to this extracted copy, separate from the verified runtime, source trees and managed installation. Show the storage location in Diagnostics. Never adopt a managed installation or its data on discovery. If another copy is running, identify it and explain how to stop it. Never silently attach, stop it or start a competing service. Stop the portable service with `.\rk.cmd service stop` or `./rk service stop` before moving or retiring the folder. Preserve any data you need before deleting it.

## If you already installed the VSIX

Open **AIRK → Admin** in a local VS Code window. Check the extension version, service version, program location and service status. Keep the extension installed. If an older extension lacks this information, check its version in Extensions and use the matching service's status command. Choose the row that matches your goal.

| Situation | What to do |
| --- | --- |
| The service is running and compatible | Select **Open Workbench**. The CLI and browser UI are already available. Running the matching standalone installer again should show **Reuse** and keep the original location, settings, indexes and shortcut. |
| The extension is present but the service and CLI are missing | With a 1.10 VSIX, approve the bundled setup in Admin. Alternatively run the standalone installer once, then select **Check again**. For an older extension, [update the VSIX](#upgrade-to-a-new-version) to get bundled setup. |
| The service is stopped or damaged | Choose **Start** if you want to resume a stopped service. For a damaged installation, review **Repair** at the recorded location. A stopped service alone never triggers a reinstall. |
| The versions differ | Check the compatibility result. Reuse a compatible service and CLI or follow the [upgrade steps](#upgrade-to-a-new-version). Keep a newer healthy pair when the VSIX is older. |
| You want to try the ZIP | Stop the managed service in Diagnostics and close AIRK windows. [Run the extracted launcher](#run-the-portable-zip). To return, stop the portable service, reopen VS Code and start the managed service in Admin. No uninstall, shared index or change to the shortcut is required. |

## Upgrade to a new version

1. **Check before changing anything.** Open Diagnostics to check the active copy, versions, location and data. In 1.10 you can also use `airk doctor`. For a ZIP use its own launcher. Pick the matching OS and architecture. Retain the old package and a recoverable copy of the state. Finish active indexing and review any rebuild, disk cost or interruption.
2. **Follow the appropriate route below.** An extension update alone never authorizes a native replacement, data migration or downgrade. A compatible existing pair can stay in place. An explicit upgrade replaces the matched service and CLI together, once.
3. **Verify before cleanup.** Check both versions, program and storage locations, the existing groups, exclusions, shortcut and MCP choices. Open an approved folder and check a known citation in Workbench and the CLI. Reconnect the extension when applicable. If verification fails, [resume or roll back](#switch-and-recover) before deleting anything.

| Starting point | How to upgrade |
| --- | --- |
| VSIX installed first, including the older universal extension | Update the extension in VS Code. Offline, select [Install from VSIX](https://code.visualstudio.com/docs/configure/extensions/extension-marketplace#_install-from-a-vsix) from Extensions and choose the new platform package. Reload if prompted. Open AIRK Admin and compare versions. If an upgrade is needed, select **Review upgrade** and approve the change to the service and CLI. The extension uses its bundled payload. |
| Standalone installer, with or without the extension | Run the newer verified installer for the same target. Select **Upgrade** at the recorded location. If the extension is installed, reopen Admin in VS Code and check compatibility. Update the extension if required. When both packages update, the second setup rechecks and reuses the pair already upgraded by the first. |
| Zero-install ZIP | Stop the old copy. Extract the new ZIP into a different folder. Launch it directly and choose **Start fresh** or **Import previous portable data**. For import, select the stopped copy, review the source, destination and compatibility, then approve copying compatible state or rebuilding in new storage. Leave the old folder untouched. To roll back, stop the new copy and launch the old one. |
| Registered 1.9 portable installation | Use the [legacy upgrade review](#upgrade-a-19-installation) before moving retained data. Stop the old copy using its own CLI. Keep its registration and recovery files intact for rollback. Use the new ZIP's explicit import path for a portable upgrade. Never run the old setup command against the new ZIP. |

For a private build such as `1.9.201` moving to `1.9.202`, follow the same steps for your package. After an automatic extension update, check Admin before assuming the service version changed.

A failed or cancelled upgrade leaves the last verified installation recoverable. If an older extension cannot connect to an upgraded service, keep it disconnected and explain which extension to update. Never let the extension overwrite a newer service or point an older binary at migrated state.

**Where to find these instructions.** Ship the existing-VSIX and version-upgrade walkthroughs in the extension's local setup screen, the standalone installation guide and the ZIP's root manual. Link the same versioned text from the release download page, `airk help installation`, `airk help upgrades` and browser Help. Keep it readable before the service starts and when offline.

## Upgrade a 1.9 installation

Identify the actual predecessor and state format. The private 1.9.201 series contains 1.10 development builds. Do not infer the legacy migration path from the version prefix alone.

Use the same [shortcut choice](shortcut.png) and [upgrade review](migration.png) whether setup began in the VSIX or the standalone installer. For a portable import, omit the installed shortcut and review the old and new folders instead. Show the installed and proposed versions, affected folders and groups, features being retired, storage estimate by volume, rollback implications and service interruption. The illustrated 1.2 GB is sample data. Measure the actual installation. Include the old state, new index, temporary files and recovery copies in the disk estimate. If space or ownership cannot be established, keep the existing installation usable and explain the blocker.

A returning user can cancel before any switch. Show that indexing approval and MCP availability are independent. Keep the old listener stopped during cutover. A repair or second installer preserves reviewed 1.10 settings, including disabled folders and exceptions. Proceed only after explicit approval to rebuild. A clean install approves folders separately. Do not start indexing on discovery, on opening a workspace or on a second installation.

**Keep skill setup separate.** All three formats include the same verified offline [skill catalog](skills.md) and guides. Offer **Set up skills** as a link to Agent setup. Installing AIRK or the VSIX, repairing or upgrading either, and rolling back never populate, replace or remove personal skills. Retain ownership evidence across upgrades. Warn when installed skills need a newer AIRK and offer compatible instructions. Explicitly [review changes](skills.md#install-all-in-one-review) to the client separately.

### Migration matrix

| Existing item | During upgrade | Rollback and cleanup |
| --- | --- | --- |
| Matched service, CLI, installation record and VSIX | Verify owner, signatures, version and compatibility. Quiesce the existing service. Stage the new pair outside the extension and retain the previous pair and settings together. | On failed activation restore the previous compatible pair and registration. Never run both services. Keep a mismatched extension disconnected until compatible. |
| Folder approvals, groups, exclusions, storage, sign-in and watching | Preserve reviewed identities and settings where compatible. Show unavailable locations and require review of ambiguous or expanded access. Keep a saved Stop. | Restore the previous catalog and access rules. Report later edits separately. A lost approval cannot turn into full access. |
| 1.9 vector indexes and publication history | Leave the originals intact. Build deterministic indexes in separate private storage after consent. Disclose skipped PDFs and partial results. | Reopen old publications only with the old compatible pair. Label their age, check changes and offer incremental refresh. |
| Downloaded models and runtime caches | Do not load, download or bundle them. Retain owned files needed by the rollback installation. | Offer an itemized cleanup preview with reclaimed bytes. Explain which rollback capabilities would be lost. Never sweep a shared cache. |
| Prior conversations, trails, records and PDF citations | Keep authorized, read-only access and export with original identities, citations and redactions. End new recording. | Preserve originals and exports independently of model or index cleanup. Test recovery with retained records. |
| MCP connections and installed skills | Retain client settings and scopes as defaults. Propose leaving [MCP availability](mcp-and-skills.md#shared-mcp-availability) off for migrated folders until reviewed. Show [tool replacements](mcp-and-skills.md#keep-the-tool-list-short). Reconnect only under user control. | Preserve unrelated entries and customized files. Warn before rolling back that 1.9 cannot enforce the shared exclusions. Recheck the restored connection. |
| Previous hooks and agent configuration | Identify only demonstrably AIRK-owned entries. Preview disabling legacy invocation and preserve exact recovery information. Flag modified entries for manual review. | Restore only reviewed, unchanged entries on explicit request. No silent reactivation, new agent launch or edits to another provider. |
| CLI shortcut, PATH and scripts | Retain the actual shortcut or none. Check collisions and surface the [command migration guide](cli.md#replacing-the-19-cli). | Restore only owned launchers. Keep other programs, shell aliases and user scripts intact. |

### Switch and recover

1. Record the approved changes and last recoverable state. Stop and verify the old process, then activate one new pair. If stopped by user preference, use an explicit temporary maintenance operation for the approved rebuild and restore the stopped state afterward.
2. Resume interrupted work from the last verified step. Check the service, folder identities, exclusions, fresh search, citations, legacy export, CLI shortcut and client compatibility. Report partial indexes explicitly.
3. Offer **Resume**, **Retry** or **Roll back** as applicable. On rollback, stop the new service and restore the matched programs, prior registration and private state. Never write the new representation into the old store or undo source edits. Explain any settings made since upgrade that the older version cannot use.
4. Keep cleanup separate and user initiated. Preview exact owned artifacts, retained records and the available rollback path. An interrupted cleanup must be resumable. Keep compatible 1.9 recovery support until the migration window is explicitly decided.

See the [removal inventory](removal-inventory.md) for implementation responsibilities and the [acceptance scenarios](acceptance-criteria.md#required-scenarios) for qualification.
