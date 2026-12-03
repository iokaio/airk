# VS Code-native Workbench search

This Phase 2 slice is a separate IDE-native implementation. The editor panel ships inside the VSIX, loads no UI from the AIRK service, and reads evidence through the existing `airkctl session` I2 helper.

Search uses one combined `airk_find_code` request over the indexed roots that belong to this workspace. Missing workspace child folders, member coverage, local context and local brief pins are panel state. Opening a result reuses VS Code's editor so a dirty buffer is not replaced. Search, capability listing, and Preview never start an agent CLI. Help opens the bundled guide before a project is selected.

Composer evidence edits are presentation drafts. First Preview lazily opens one private framed `airkctl workbench open` owner for that panel. Preparation sends only generated I2 owner requests and retains the exact native `TurnRequest`, receipt, admission binding, and selected-scope observation; TypeScript never builds or serializes attachment packet bytes. Explicit Send claims that one preview once, rechecks the current native scope and draft binding, and asks the owner to launch the selected agent. Stop and panel close remain owner operations, and panel disposal closes the owner.
