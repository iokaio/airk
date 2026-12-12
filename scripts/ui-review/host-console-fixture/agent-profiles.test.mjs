// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readdirSync, realpathSync, rmdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, toNamespacedPath } from 'node:path';
import test from 'node:test';
import { isolateAgentProfiles } from './agent-profiles.mjs';

function fixture(t) {
    const parent = realpathSync(tmpdir());
    const root = mkdtempSync(join(parent, 'airk-agent-isolation-'));
    t.after(() => {
        assert.equal(dirname(realpathSync(root)), parent);
        rmSync(root, { recursive: true });
    });
    const scratch = join(root, 'scratch');
    const service = join(scratch, 'i4');
    const outside = join(root, 'outside');
    mkdirSync(scratch);
    mkdirSync(service);
    const vendor = join(service, 'tmp');
    mkdirSync(vendor);
    mkdirSync(outside);
    return { scratch, service, vendor, outside };
}

test('agent and fallback homes start empty and ignore inherited profile aliases', t => {
    const { scratch, service, vendor, outside } = fixture(t);
    const { environment, verify } = isolateAgentProfiles(scratch, service, {
        CoDeX_HoMe: outside, COPILOT_HOME: outside, CLAUDE_CONFIG_DIR: outside,
        HOME: outside, USERPROFILE: outside, AppData: outside, VSCODE_PORTABLE: outside, HOMEPATH: outside, SAFE: 'value',
    });
    assert.equal(environment.CODEX_HOME, toNamespacedPath(vendor));
    assert.equal(environment.COPILOT_HOME, toNamespacedPath(vendor));
    assert.equal(environment.CLAUDE_CONFIG_DIR, toNamespacedPath(vendor));
    assert.deepEqual(readdirSync(vendor), []);
    const homes = [environment.USERPROFILE, environment.APPDATA, environment.LOCALAPPDATA,
        environment.XDG_CONFIG_HOME, environment.VSCODE_PORTABLE];
    assert.equal(new Set(homes).size, 5);
    assert.equal(environment.HOME, environment.USERPROFILE);
    for (const home of homes) {
        assert.equal(dirname(dirname(realpathSync(home))), service);
        assert.deepEqual(readdirSync(home), []);
    }
    for (const removed of ['CoDeX_HoMe', 'AppData', 'HOMEPATH']) assert.equal(environment[removed], undefined);
    assert.equal(environment.SAFE, 'value');
    verify(['agents', 'connect']);
    verify(['agents', 'hooks', 'install']);
    assert.deepEqual(readdirSync(outside), []);
});

test('agent operations refuse a fixture outside scratch or a redirected home', t => {
    const { scratch, service, vendor, outside } = fixture(t);
    assert.throws(() => isolateAgentProfiles(scratch, outside, {}), /outside the private scratch directory/);
    const { verify } = isolateAgentProfiles(scratch, service, {});
    rmdirSync(vendor);
    symlinkSync(outside, vendor, process.platform === 'win32' ? 'junction' : 'dir');
    assert.throws(() => verify(['agents', 'repair']), /unchanged private directory/);
    assert.deepEqual(readdirSync(outside), []);
});

test('a pre-existing vendor configuration prevents launching the fixture', t => {
    const { scratch, service, vendor } = fixture(t);
    writeFileSync(join(vendor, 'settings.json'), '{}', { flag: 'wx' });
    assert.throws(() => isolateAgentProfiles(scratch, service, {}), /private vendor directory must start empty/);
});

test('skills fail closed because the OS user home ignores environment redirects', t => {
    const { scratch, service } = fixture(t);
    const { verify } = isolateAgentProfiles(scratch, service, {});
    assert.throws(() => verify(['agents', 'skills', 'install']), /cannot prove isolation for agent skills/);
    assert.throws(() => verify(['--output', 'json', 'agents', 'skills', 'install']), /cannot prove isolation for agent skills/);
});
