# Offline service installation and lifecycle

## Install, upgrade or repair

**Moving from AIRK 1.9?** Run the 1.10 standalone installer for your computer first. The VS Code extension cannot use or upgrade 1.9. After Setup, choose **Check again** in VS Code if you use it. Setup leaves the old indexes and settings unread and in place, and starts with an empty folder list. Add your folders again, review what agents may read and wait for indexing.

For a new installation, choose a standalone installer, a VSIX containing the same installer, or a portable ZIP with separate storage. Follow the [installation guide](../../../installers/guide/installation.md), the [portable ZIP instructions](../../../installers/guide/installation.md#use-the-portable-zip) or the [upgrade guide](../../../installers/guide/upgrades.md). The guides also ship inside the packages.

On a Mac, with an AIRK 1.10.4 or later disk image, open the image and double-click **Install AIRK**. Review the folders before you continue. The [Mac installation steps](../../../installers/guide/installation.md#install-the-standalone-package-on-a-mac) cover older disk images, Terminal and what to do if macOS refuses to open the app.

Setup upgrades compatible managed 1.10 installations in their recorded locations. For the same release, Setup reuses a healthy installation or offers **Repair** for damaged program files. Repair of the program files preserves indexes, settings and the shortcut. Run `airk service repair` to inspect or repair the installed payload. On Mac or Linux, if Setup says program files are in use, close the named programs and run its finish command. If Setup reports `service_registry_schema_unsupported`, it leaves the installation unchanged. Follow the [unsupported-registry recovery](../../../installers/guide/upgrades.md#updating-a-compatible-installation). See [known issues](../../releases/known-issues.md) for other repair refusals.

If the settings database is missing or damaged, Setup can start with new settings and keep the previous settings and index folders under the names it shows. A damaged database requires separate approval in the standalone installer. Add your folders again after Setup finishes.

For a new managed store, the review shows each location. Setup creates it under `trim/<installation ID>/state-3` in the chosen parent. Run `airk doctor --json` and look under `data.location` to see the result. Preserve the parent folders that contain earlier installations' data.

## Startup registration and removal

Setup starts a new installation once. Starting at sign-in is off by default. On Windows and macOS, change it with `airk service settings --login on` or `--login off`. If macOS started AIRK at sign-in, `airk service settings --login off` restarts AIRK once. On Linux, only a new installation can enable this, with `./install.sh --login-startup` and a working systemd user manager. AIRK has no command to turn it on or off for an existing Linux installation. Repair or an in-place update keeps the choice and respects an explicit Stop. If a Mac replacement needs fresh storage, check **System Settings → General → Login Items & Extensions** afterwards.

With **Keep running** off, the service stops after three minutes with no connected client, work, watched folder or signed-in browser holding it open. Start it again with `airk service start`. See [service lifetime](../../architecture/process-model.md) and [agent setup](agent-integration.md).

## Workbench clean reinstall

If Windows Setup reports `predecessor_uninstall_required`, uninstall the AIRK 1.8.213-or-earlier predecessor with its original uninstaller and finish any interrupted removal. Run the current standalone Setup again. It names any older stores it leaves and uses fresh storage. Add your folders again and [reconnect your client](agent-integration.md#reconnecting-after-a-replacement).

## Keep indexes and settings when uninstalling on Windows

In Windows **Installed apps**, uninstall **AIRK Service**. **Keep my indexes and settings** is the default, including in silent uninstall. **Remove everything** also removes verified AIRK indexes, settings, cache and logs. It lists unverified data left behind. For a silent purge, pass both `/PURGE=1` and `/ACKNOWLEDGE-RESET=1`. Your source files stay in place.

Run the next Setup as the same user. Check its preview to see whether it will use the most recent Keep locations, rebuild older indexes, or start fresh:

| Keep data | Result |
| --- | --- |
| Current formats | Setup uses the recorded folders, groups, settings, sharing and indexes. |
| Older index format with usable settings | Setup keeps the configuration and queues rebuilds. Search resumes when the indexes are ready. If Setup cannot queue a rebuild, it says so at the end. Rebuild that index in Admin. |
| Unsupported kept format, including 1.9, or both the data and state folders are gone | Setup names the folders, leaves what still exists and uses fresh storage. Add the source folders again. |
| One of the data or state folders is missing, a kept folder was replaced, ownership or data cannot be verified, or program cleanup is incomplete | Setup reports the problem and refuses adoption. Finish the original cleanup, repair the named problem or choose different storage. |

Choose different locations in Setup to start empty, or use the silent Setup's `/DATA=` and `/CACHE=` options. The newest Keep that matches the selected locations decides, even if Setup cannot use it. To reuse an older Keep, name its original base folders. Setup leaves the other folders at their recorded paths. The uninstall records are under `%LOCALAPPDATA%\AIRK\install-pointer\setup-history`. If an uninstaller reports `inno_program_cleanup_incomplete`, run the original uninstaller again before starting Setup. If Setup reports `kept_program_cleanup_incomplete`, it found program cleanup it could not verify. Follow the [Windows installer recovery notes](../../../installers/windows/README.md).

### Setup files that stay after an uninstall

AIRK 1.10.3 clears verified copies from finished installations, updates and removals. **Remove everything** also clears setup records that belong to the removed installation. A record stays if a separate earlier **Keep my indexes and settings** still needs it. The small setup locks and empty folders that AIRK cannot prove it created can stay too.

On Windows, **AIRK setup leftovers** shows the remaining paths at the end of Setup. Use **Open full report** while the window is open to see every item. A silent run writes the same information to its log. On Linux and macOS, the installer and uninstaller print the remaining paths in the terminal. If a file is in use, close the program using it and let the next Setup try again. Keep the recovery folder if the installation or removal still needs to finish. If Setup says that it could not verify an earlier run and you no longer need to continue that run, you can delete its folder when no AIRK setup or removal is running. This includes an old Linux or macOS work folder that has an image and logs but no saved request. Keep a folder that Setup says an earlier uninstall still needs. If Setup names an unexpected file, check the contents before you delete anything.

Older Windows releases left `airk-setup-recovery-*` folders under `%LOCALAPPDATA%`. Linux and macOS use `.airk-setup-recovery.*` in your home folder. Run current Setup to clear verified finished copies. If it names an old Linux or macOS folder that contains only a setup image and logs without a request, you can delete that folder after closing all AIRK Setup and removal programs. Keep anything in use, anything you need to continue, and any folders or records that hold your indexes and settings.

### Retired portable registrations

For `portable_registration_retired`, close the old installer and uninstaller. Move only the named `active-setup.json` or `current.json` into a private backup outside the installation metadata directory, then retry. If Setup names the other file, back that one up too. Keep the extracted copy and its own install record in place. Choose separate managed folders if the old locations are occupied.

## Earlier installation records

- <a id="replacing-an-installation-through-190"></a>[Replacement through 1.9.0](../../archives/product/setup/service-installation.md#replacing-an-installation-through-190). Use the standalone 1.10 installer for the current upgrade.
- <a id="unavailable-legacy-index-during-upgrade"></a>[Unavailable legacy index during the 1.8 clean break](../../archives/product/setup/service-installation.md#unavailable-legacy-index-during-upgrade). Current Setup uses fresh storage when a kept format is unsupported.
- <a id="explicit-payload-repair"></a>[Earlier payload repair](../../archives/product/setup/service-installation.md#explicit-payload-repair). For 1.10, see [Install, upgrade or repair](#install-upgrade-or-repair).
- [Earlier bootstrap and host cleanup](../../archives/product/setup/service-installation.md#exact-native-bootstrap-and-host-artifact-cleanup)<a id="exact-native-bootstrap-and-host-artifact-cleanup"></a>, [approval and staging](../../archives/product/setup/service-installation.md#approval-and-immutable-staging)<a id="approval-and-immutable-staging"></a>, and [process names and lifetime](../../archives/product/setup/service-installation.md#process-lifetime-and-recognizable-names)<a id="process-lifetime-and-recognizable-names"></a>.
