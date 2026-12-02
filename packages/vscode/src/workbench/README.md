# VS Code-native Workbench search

This Phase 2 slice is a separate IDE-native implementation. The editor panel ships
inside the VSIX, loads no UI from the AIRK service, and reads evidence only through
the existing `airkctl session` I2 helper.

Search uses one combined `airk_find_code` request over the indexed roots that belong
to this workspace. Missing workspace child folders, member coverage, local context
and local brief pins are panel state. Opening a result reuses VS Code's editor so a
dirty buffer is not replaced. No command in this directory starts an agent.