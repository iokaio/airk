# Private editor host capture fixture

The fixture runs compiled AIRK host commands in a disposable VS Code window with fictional scoped replies. The controls use the native VS Code UI. The fixture does not start an AIRK client or access the installed service.

Compile the extension first. From the repository root, supply the absolute path to Code.exe and an existing, empty directory under this worktree's `temp` whose name starts with `host-visible`.

```powershell
node scripts/ui-review/capture-host-console.mjs $CodeExe $CaptureDirectory
```

The driver creates the two private editor profiles, extensions folders and fictional workspace under that capture directory. It captures Dark Modern and Light Modern, saves screenshots and a private receipt, and closes the Code job after each palette.
