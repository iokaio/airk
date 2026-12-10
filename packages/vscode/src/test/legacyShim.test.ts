// SPDX-License-Identifier: Apache-2.0
import { strict as assert } from 'node:assert';
import * as fs from 'node:fs/promises';
import * as os from 'node:os';
import * as path from 'node:path';
import { test } from 'node:test';
import { retireLegacyShim } from '../legacyShim';
import type { Spawner } from '../airkctl/runner';

test('absent legacy wrapper starts no shell', async context => {
    const root = await fs.mkdtemp(path.join(os.tmpdir(), 'airk-extension-shim-'));
    context.after(() => fs.rm(root, { recursive: true, force: true }));
    assert.equal(await retireLegacyShim(root, async () => { throw new Error('unexpected shell'); }), false);
});

test('extension uses the native marker check for its own storage and honors its result', async context => {
    const root = await fs.mkdtemp(path.join(os.tmpdir(), 'airk-extension-shim-'));
    context.after(() => fs.rm(root, { recursive: true, force: true }));
    const storage = path.join(root, 'User', 'globalStorage', 'iokaio.airk');
    const bin = path.join(storage, 'service-cli', 'bin');
    await fs.mkdir(bin, { recursive: true });
    await fs.writeFile(path.join(bin, 'airk.cmd'), '');
    for (const [result, expected] of [['True', true], ['False', false]] as const) {
        const run: Spawner = async (file, args, options) => {
            assert.equal(path.win32.basename(file), 'powershell.exe');
            assert.ok(args.includes('-NoProfile'));
            assert.equal(options.env.AIRK_SHIM_STORAGE, storage);
            assert.ok(options.input?.endsWith('Remove-AirkLegacyShim -Storage $env:AIRK_SHIM_STORAGE'));
            return { exitCode: 0, signal: null, stdout: Buffer.from(result), stderr: Buffer.alloc(0), timedOut: false, overflow: false };
        };
        assert.equal(await retireLegacyShim(storage, run), expected);
    }
    assert.equal(await fs.readFile(path.join(bin, 'airk.cmd'), 'utf8'), '');
});
