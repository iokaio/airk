# Private editor host capture fixture

The fixture runs compiled AIRK host commands in a disposable VS Code window with fictional scoped replies. The controls use the native VS Code UI. The fixture does not start an AIRK client or access the installed service.

Compile the extension first. From the repository root, supply the absolute path to Code.exe and an existing, empty directory under this worktree's `temp` whose name starts with `host-visible`.

```powershell
node scripts/ui-review/capture-host-console.mjs $CodeExe $CaptureDirectory
```

The driver stages the compiled extension and its local parser dependency under the fixture extension so Code correctly attributes notifications to AIRK. It creates the two private editor profiles, extensions folders and fictional workspace under that capture directory. It captures Dark Modern and Light Modern, saves screenshots and a private receipt, and closes the Code job after each palette. Pass `--follow-up` after the output directory to capture the scope, confirmation, removal and export follow-ups. The profile uses the editor-rendered VS Code file dialog. The status-bar text `Host review fixture ready` belongs to the fixture and is absent from the product.
