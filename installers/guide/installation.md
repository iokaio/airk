# Install AIRK @VERSION@

AIRK comes in three forms for each platform. Each one works offline and needs nothing else from AIRK.

- VS Code package (.vsix): the extension with AIRK setup inside it.
- Standalone installer: the AIRK service, the airk command and the browser pages. VS Code is not needed.
- Portable ZIP: extract it and run it. It installs nothing.

The VS Code package and the standalone installer share one AIRK installation. Use either first. The second one finds the installation and reuses it. For new storage, Setup creates the index, service state, cache and log folders below trim in the chosen parent folders. For the exact paths after setup, run airk doctor --json and look under data.location.

## If you already installed the VS Code extension

Open AIRK, then Admin, in a local VS Code window. Check the extension version, the service version, the program folder and the service status. Then choose the case that matches.

- The service is running and compatible. Select Open Workbench. The airk command and the browser pages are ready. If you run the matching standalone installer, it offers Reuse and keeps your locations, settings, indexes and shortcut.
- The service and the airk command are missing. Approve the setup shown in Admin. You can also run the standalone installer once and then select Check again.
- The service is stopped. Select Start. A stopped service never needs a new installation.
- The installation is damaged. Review Repair at the recorded location.
- The versions differ. Read the compatibility result. Keep a compatible service, or follow the upgrade steps below. If the installed service is newer than the extension, keep it and update the extension.
- You want to try the portable ZIP. Stop the installed service first and close AIRK windows. Your installed copy keeps its own indexes and settings.

## Repair an installation

Run airk service repair to see what is wrong. It names each missing or changed program file and the installer that you need. Then run the installer for the installed version again, or add --installer and the path of that file to the command. On Linux also add --sha256 and the SHA-256 value from the SHA256SUMS file on the release page. If the installer finds damage it offers Repair, which places the program files again and keeps your indexes, settings and shortcut. If a program file was changed, setup names the file and stops. Move that file away and run the installer again.

## Remove one part

Removing the extension leaves the AIRK service, the airk command and your data in place. Removing the AIRK installation leaves the extension, which then shows that AIRK is not installed. Deleting indexes and settings is always a separate choice.

## Use the portable ZIP

Extract the whole ZIP into a new private folder that you can write to, and keep its files together. Use the real folder path, not a link to it. Choose a folder where it can stay: the copy does not start after its folder is moved or renamed. On macOS, use /private/tmp instead of /tmp. Open a terminal in that folder.

On Windows, in PowerShell:

```
.\rk.cmd open
```

On Linux and macOS:

```
./rk open
```

Approve each source folder in Admin. The copy keeps its indexes, settings and logs in the .airk-portable folder beside it. It does not change PATH, sign-in startup, VS Code or an installed AIRK. Run the same launcher with doctor to see its version and location.

If another AIRK copy is running, the launcher names it and stops. Stop that copy from its own Admin first. The ZIP also contains the VS Code package. Installing it is optional.

Keep the folder where you first started the copy. It does not start after the folder is moved or renamed, or when its drive gets another letter. Move the folder back, or extract a new copy and add your folders again. Stop the copy before you delete its folder:

```
.\rk.cmd service stop
./rk service stop
```
