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

For 1.9.x, follow [replacement and rebuild](#upgrade-a-19-installation). The compatibility and reuse instructions below apply to Trim builds.

Open **AIRK → Admin** in a local VS Code window. Check the extension version, service version, program location and service status. Keep the extension installed. If an older extension lacks this information, check its version in Extensions and use the matching service's status command. Choose the row that matches your goal.

| Situation | What to do |
| --- | --- |
| The service is running and compatible | Select **Open Workbench**. The CLI and browser UI are already available. Running the matching standalone installer again should show **Reuse** and keep the original location, settings, indexes and shortcut. |
| The extension is present but the service and CLI are missing | With a 1.10 VSIX, approve the bundled setup in Admin. Alternatively run the standalone installer once, then select **Check again**. For an older extension, [update the VSIX](#upgrade-to-a-new-version) to get bundled setup. |
| The service is stopped or damaged | Choose **Start** if you want to resume a stopped service. For a damaged installation, review **Repair** at the recorded location. A stopped service alone never triggers a reinstall. |
| The versions differ | Check the compatibility result. Reuse a compatible service and CLI or follow the [upgrade steps](#upgrade-to-a-new-version). Keep a newer healthy pair when the VSIX is older. |
| You want to try the ZIP | Stop the managed service in Diagnostics and close AIRK windows. [Run the extracted launcher](#run-the-portable-zip). To return, stop the portable service, reopen VS Code and start the managed service in Admin. No uninstall, shared index or change to the shortcut is required. |

## Upgrade to a new version

These steps cover updates between Trim builds. For the first move from 1.9.x, use [replacement and rebuild](#upgrade-a-19-installation).

1. **Check before changing anything.** Open Diagnostics to check the active copy, versions, location and data. In 1.10 you can also use `airk doctor`. For a ZIP use its own launcher. Pick the matching OS and architecture. Retain the old package and a recoverable copy of the state. Finish active indexing and review any rebuild, disk cost or interruption.
2. **Follow the appropriate route below.** An extension update alone never authorizes a native replacement, data migration or downgrade. A compatible existing pair can stay in place. An explicit upgrade replaces the matched service and CLI together, once.
3. **Verify before cleanup.** Check both versions, program and storage locations, the existing groups, exclusions, shortcut and MCP choices. Open an approved folder and check a known citation in Workbench and the CLI. Reconnect the extension when applicable. If verification fails, [resume or roll back](#switch-and-recover) before deleting anything.

| Starting point | How to upgrade |
| --- | --- |
| Trim VSIX installed first | Update the extension in VS Code. Offline, select [Install from VSIX](https://code.visualstudio.com/docs/configure/extensions/extension-marketplace#_install-from-a-vsix) from Extensions and choose the new platform package. Reload if prompted. Open AIRK Admin and compare versions. If an upgrade is needed, select **Review upgrade** and approve the change to the service and CLI. The extension uses its bundled payload. |
| Standalone installer, with or without the extension | Run the newer verified installer for the same target. Select **Upgrade** at the recorded location. If the extension is installed, reopen Admin in VS Code and check compatibility. Update the extension if required. When both packages update, the second setup rechecks and reuses the pair already upgraded by the first. |
| Zero-install ZIP | Stop the old copy. Extract the new ZIP into a different folder. Launch it directly. The new copy starts with its own empty storage, so approve the source folders again and let AIRK rebuild the indexes. Version 1.10.0 has no import of earlier portable data ([Decision 188](../campaigns/workbench-v2/decisions.md)). Leave the old folder untouched. To roll back, stop the new copy and launch the old one. |
| Existing 1.9.x installation | Use the [replacement procedure](#upgrade-a-19-installation). A new ZIP starts separately with fresh storage. |

For a private build such as `1.9.201` moving to `1.9.202`, follow the same steps for your package. After an automatic extension update, check Admin before assuming the service version changed.

A failed or cancelled upgrade leaves the last verified installation recoverable. If an older extension cannot connect to an upgraded service, keep it disconnected and explain which extension to update. Never let the extension overwrite a newer service or point an older binary at migrated state.

**Where to find these instructions.** Ship the existing-VSIX and version-upgrade walkthroughs in the extension's local setup screen, the standalone installation guide and the ZIP's root manual. Link the same versioned text from the release download page, `airk help installation`, `airk help upgrades` and browser Help. Keep it readable before the service starts and when offline.

## Upgrade a 1.9 installation

The installer replaces the existing 1.9.x program using the placement and verification work delivered in 1.9.15. The private 1.9.201 series contains Trim development builds. Identify the installed product from its verified record.

**Rebuild every index for 1.10.x.** Approve source folders and review space for a fresh build. Create new storage and verify a known result against the source. Indexing takes time and older search results will be unavailable. A missing source stays unavailable. Never reuse a 1.9 index or silently inherit access.

[Decision 176](../campaigns/workbench-v2/decisions.md#decision-176--rebuild-every-index-for-110) removes 1.9.x data conversion, legacy record export, PDF citation support and downgrade testing. Review [MCP availability](mcp-and-skills.md#shared-mcp-availability) separately from folder approval. A repair of an existing Trim installation preserves the user's choices.

**Keep skill setup separate.** All three formats include the same verified offline [skill catalog](skills.md) and guides. Offer **Set up skills** as a link to Agent setup. Installing AIRK or the VSIX, repairing or upgrading either, and rolling back never populate, replace or remove personal skills. Retain ownership evidence across upgrades. Warn when installed skills need a newer AIRK and offer compatible instructions. Explicitly [review changes](skills.md#install-all-in-one-review) to the client separately.

### Migration matrix

| Item | Moving from 1.9.x | Verification |
| --- | --- | --- |
| Installed program | Use existing native replacement after verifying ownership and stopping the old process. | Confirm one active matched pair, health and the selected shortcut. |
| Folders and permissions | Review source selection, exclusions, watching and agent access afresh. | No indexing or access expansion on discovery. |
| Indexes | Build every approved index from source. | Confirm a fresh publication, clear coverage and unsupported PDF reporting. |
| Models and caches | No model setup or download. | No shared cache cleanup. |
| Records and citations | Leave previous data outside the new store. | No legacy reader or export dependency. |
| MCP and skills | Require separate setup choices. | Preserve unrelated client entries and custom files. |
| Service | Prevent competing instances. | Check ownership before stopping or replacing a process. |
| Shortcut | Check collisions and use the approved selection. | Leave other programs and scripts intact. |

### Switch and recover

1. Verify setup ownership and the installed pair. Resume an interrupted operation through the native recovery path.
2. Check service health, folder identities, exclusions, current citations and the shortcut. Report any incomplete rebuild explicitly.
3. For updates between compatible Trim builds, retain recovery of the last verified Trim installation. Never start an old binary on new state.
4. Keep cleanup separate. Preview exact owned artifacts and protect user sources. An interrupted cleanup must be resumable.

See the [removal inventory](removal-inventory.md) for implementation responsibilities and the [acceptance scenarios](acceptance-criteria.md#required-scenarios) for qualification.
