// SPDX-License-Identifier: Apache-2.0
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { spawnBounded, type Spawner } from './airkctl/runner';
import { script } from './legacyShimScript';

/** Only the generated predecessor wrapper can authorize removing its PATH entry. */
export async function retireLegacyShim(storage: string, run: Spawner = spawnBounded): Promise<boolean> {
    try { await fs.lstat(path.join(storage, 'service-cli', 'bin', 'airk.cmd')); }
    catch (error) { if ((error as NodeJS.ErrnoException).code === 'ENOENT') { return false; } throw error; }
    const powershell = path.win32.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
    const input = script + '\nRemove-AirkLegacyShim -Storage $env:AIRK_SHIM_STORAGE';
    const result = await run(powershell, ['-NoLogo', '-NoProfile', '-NonInteractive', '-Command',
        '$ErrorActionPreference="Stop"; & ([ScriptBlock]::Create([Console]::In.ReadToEnd()))'], {
        input, env: { ...process.env, AIRK_SHIM_STORAGE: storage }, timeoutMs: 30000, maxStdout: 1024, maxStderr: 4096,
    });
    if (result.exitCode !== 0 || result.timedOut || result.overflow) { throw new Error('Could not verify or retire the old AIRK command.'); }
    return result.stdout.toString('utf8').trim() === 'True';
}
