# VS Code build and development checks

The extension's ordinary test command selects the portable owner-route checks in `src/test/managementOwnerRoutes.test.ts`. The focused selection below uses the same compiled tests. The recipe dialog test covers the separate `records owner` caller.

```powershell
npm run compile --prefix packages/vscode
node --test packages/vscode/out/test/managementOwnerRoutes.test.js packages/vscode/out/test/workbenchRecipeDialogs.test.js
```

## Real agent check on Windows

Run this check when changing the editor's Agents request, native owner routing or Workbench client inventory. It sends the editor's check request through production extension code and compares the reply with the direct CLI result. It needs a debug CLI built with `test-support` and empty private known-folder fixtures. It runs without a service, an editor or installed agents.

From the repository root, use [checked Windows execution](../../../CONTRIBUTING.md#checked-windows-execution) for the build, compile and fixture. If the extension dependencies are absent, run `npm ci --prefix packages/vscode` with an approved cache. Use the worktree's `target` for Cargo. Set `$verifiedSid` to the verified human SID and `$fixtureParent` to an existing approved scratch directory inside the checkout.

```powershell
cargo build -p airkctl --bin airk --features test-support --locked --timings
npm run compile --prefix packages/vscode

. ./scripts/dev/assert-human-execution.ps1
$root = (Get-Location).Path
$fixture = Join-Path $fixtureParent ("airk-workbench-known-folders-" + [guid]::NewGuid())
foreach ($directory in @($fixture) + @('profile', 'local', 'roaming', 'control' | ForEach-Object { Join-Path $fixture $_ })) {
    $null = Assert-AirkOutputParent -Path $directory -Root $root -ExpectedSid $verifiedSid
    $null = New-Item -ItemType Directory -Path $directory
    $null = Assert-AirkCreatedOutput -Path $directory -Root $root -ExpectedSid $verifiedSid
}

$env:AIRK_OWNER_CHECK_FIXTURE = $fixture
node --test packages/vscode/scripts/management-agent-owner.test.mjs
```

The check selects one case and prints its result. It refuses a non-fixture CLI before requesting installed clients. The test disposes of its CLI session and leaves the fixture directory available for the output audit.
