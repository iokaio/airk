# Upgrade to a new version

These steps apply to updates from AIRK 1.10.0 or later, and from the private test builds 1.9.201 and later. To move from the released 1.9, see the last section.

An update needs stored data that the new version can read. If setup stops with service_registry_schema_unsupported, it changed nothing. An earlier test build can have such data. Uninstall AIRK with Remove everything, install it again and add your folders. All choices are then new.

1. Check first. Open Diagnostics in Admin or run airk doctor --json and look under data.location for the installed paths. For a portable copy use its own launcher. Note the version, the program folder and the data folder. Let indexing finish. Keep the old package.
2. Upgrade with the steps for your package. Updating the extension never replaces the AIRK service by itself.
3. Check again. Compare the service and command versions, the folders and groups, the exclusions, the shortcut and the MCP choices. Open a citation that you know in Workbench. Delete nothing until this works.

## The VS Code package came first

Update the extension in VS Code. Offline, open Extensions, choose Install from VSIX and select the new package for your platform. Reload if VS Code asks. Open Admin and compare the versions. If an upgrade is needed, select Review upgrade and approve it. The extension uses the installer inside the package.

## The standalone installer came first

Run the newer installer for the same platform. It offers Upgrade at the recorded location. If you also use the extension, open Admin in VS Code and check compatibility. When both packages are new, the second one finds the finished upgrade and reuses it.

## Portable ZIP

Stop the old copy. Extract the new ZIP into a different folder and start it there. The new copy has its own empty storage, so approve your source folders again and let AIRK build the indexes. The old folder is not changed. To go back, stop the new copy and start the old one.

## If an upgrade stops

Run the same installer again. It continues the saved operation or prints the command that does. A cancelled or failed upgrade keeps the last verified installation recoverable. An installer never replaces a newer AIRK with an older one.

## Moving from AIRK 1.9

This section is for the released 1.9 versions. Versions 1.9.201 and later are private test builds of this release and use the steps above. Setup replaces the 1.9 program and creates new storage. Earlier data stays in its original folders. Approve your source folders again, review agent access, and let AIRK build new indexes. Search has no results until they are built. A new portable ZIP always starts with its own storage.
