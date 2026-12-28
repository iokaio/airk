# Upgrade to a new version

If you are moving from a published AIRK 1.9 release, start with the next section. For later versions, see the section "Updating a compatible installation" below.

## Moving from AIRK 1.9

The VS Code extension cannot use or upgrade AIRK 1.9. Download the AIRK 1.10 standalone installer for your computer from https://airk.ioka.io/#downloads and run it. If you use VS Code, return to it and select Check again. Setup replaces the 1.9 program and creates new storage. Earlier indexes and settings stay in their original folders. Approve your source folders again, review agent access, and let AIRK build new indexes. Search has no results until they are built. A new portable ZIP always starts with its own storage.

## When setup asks to remove older installations on a Mac

If Install AIRK asks for separate approval, leave the AIRK disk image mounted and open Terminal. In the command below, replace <image> with the mounted disk image folder.

```
/bin/bash "<image>/Install AIRK.command"
```

Read the list of older installations that Setup will remove. To approve those removals, type "yes" and press Return. To keep them, close Terminal at the approval prompt.

For an unattended run, review the list first, then add --acknowledge-reset to the Terminal command to approve the listed removals.

## Updating a compatible installation

If you use folder exclusions in AIRK 1.10, leave those folders in place while upgrading. After updating, run Refresh now and wait for it to finish before moving or renaming an excluded folder. If you already moved or renamed it, exclude its new path too. Until the first refresh, AIRK can index files at the new path and return them to agents.

An update needs stored data that the new version can read. If setup stops with service_registry_schema_unsupported, it changed nothing. The setup review explains when a predecessor uses an unsupported storage format. Uninstall AIRK with Remove everything, install it again and add your folders. All choices are then new.

1. Check first. Open Diagnostics in Admin or run airk doctor --json and look under data.location for the installed paths. For a portable copy use its own launcher. Note the version, the program folder and the data folder. Let indexing finish. Keep the old package.
2. Upgrade with the steps for your package. Updating the extension never replaces the AIRK service by itself.
3. Check again. Compare the service and command versions, the folders and groups, the exclusions, the shortcut and the MCP choices. Open a citation that you know in Workbench. Delete nothing until this works.

## The VS Code package came first

Update the extension in VS Code. Offline, open Extensions, choose Install from VSIX and select the new package for your platform. Reload if VS Code asks. For AIRK 1.10 and later, open Admin and compare the versions. If an upgrade is needed, select Review upgrade and approve it. The extension uses the installer inside the package.

## The standalone installer came first

Run the newer installer for the same platform. On a Mac, follow Install the standalone package on a Mac above for the version on your disk image. The Install AIRK app shows the recorded folders and offers Update. If you also use the extension, open Admin in VS Code and check compatibility. When both packages are new, the second one finds the finished upgrade and reuses it.

## Portable ZIP

Stop the old copy. Extract the new ZIP into a different folder and start it there. The new copy has its own empty storage, so approve your source folders again and let AIRK build the indexes. The old folder is not changed. To go back, stop the new copy and start the old one.

## If an upgrade stops

Run the same installer again. It continues the saved operation or prints the command that does. A cancelled or failed upgrade keeps the last verified installation recoverable. An installer never replaces a newer AIRK with an older one.
