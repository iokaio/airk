// SPDX-License-Identifier: Apache-2.0
// Run after npm run compile and a debug airkctl build with --features test-support.
// AIRK_OWNER_CHECK_FIXTURE names a private airk-workbench-known-folders-* directory
// containing empty profile, local, roaming and control directories.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { createReadStream, realpathSync } from 'node:fs';
import Module, { createRequire } from 'node:module';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const { AirkctlCommandError, AirkctlSession } = require('../out/airkctl/session.js');
const { airkctlEnvironment, exitClass, spawnBounded, splitErrorLine } = require('../out/airkctl/runner.js');
const { runAgentCommand } = require('../out/airkctl/agents/management.js');
const { parseManagementMessage } = require('../out/management/contracts.js');

function loadManagementHost() {
    const original = Module._load;
    try {
        // The read uses no editor dialog. Command routing and both transports are real.
        Module._load = function(name, ...args) {
            return name === 'vscode' ? {} : original.call(this, name, ...args);
        };
        return require('../out/airkctl/agents/managementHost.js').AgentManagementHost;
    } finally {
        Module._load = original;
    }
}

test('Agent Management uses handwritten owner and session routes', async () => {
    const routes = [
        { argv: ['settings', 'apply'], stdin: '{}', owner: true },
        { argv: ['settings', 'permission', 'claude', 'show'], owner: true },
        { argv: ['agents', 'skills', 'list', '--agent', 'claude'], owner: true },
        { argv: ['agents', 'sessions', '--index', 'idx_' + '1'.repeat(32)], owner: true },
        { argv: ['workbench', 'clients'], owner: true },
        { argv: ['agents', 'list'], owner: false },
        { argv: ['agents', 'connect', '--client', 'codex', '--project-folder', 'C:\\fixture'], owner: false },
        { argv: ['agents', 'manual', '--client', 'vscode', '--project-folder', 'C:\\fixture'], owner: false },
        { argv: ['agents', 'repair', '--no-user'], owner: false },
        { argv: ['agents', 'remove', '--no-user'], owner: false },
        { argv: ['agents', 'hooks', 'status', '--client', 'claude'], owner: false },
        { argv: ['agents', 'silence'], owner: false },
    ];
    for (const expected of routes) {
        const calls = [];
        const airkctl = {
            async oneShotJson(argv, options) {
                calls.push({ route: 'owner', argv: [...argv], stdin: options?.input });
                return { route: 'owner' };
            },
            session: {
                async json(argv) {
                    calls.push({ route: 'session', argv: [...argv] });
                    return { route: 'session' };
                },
            },
        };
        const result = await runAgentCommand(airkctl, expected.argv, expected.stdin);
        assert.equal(result.route, expected.owner ? 'owner' : 'session', expected.argv.join(' '));
        assert.deepEqual(calls, [{
            route: expected.owner ? 'owner' : 'session',
            argv: expected.argv,
            ...(expected.owner ? { stdin: expected.stdin } : {}),
        }], expected.argv.join(' '));
    }
});

test('the Agents check request returns client observations from a real airk process', { timeout: 30_000 }, async () => {
    assert.equal(process.platform, 'win32', 'This case uses the Windows known-folder fixture');
    assert.ok(process.env.AIRK_OWNER_CHECK_FIXTURE, 'Set AIRK_OWNER_CHECK_FIXTURE to a private test directory');
    const fixture = realpathSync(process.env.AIRK_OWNER_CHECK_FIXTURE);
    assert.match(path.basename(fixture), /^airk-workbench-known-folders-/);
    const scratch = path.dirname(fixture);
    const profile = path.join(fixture, 'profile');
    const control = path.join(fixture, 'control');
    const cli = fileURLToPath(new URL('../../../target/debug/airk.exe', import.meta.url));
    const env = airkctlEnvironment({
        SystemRoot: process.env.SystemRoot,
        WINDIR: process.env.WINDIR,
        TEMP: scratch,
        TMP: scratch,
        USERPROFILE: profile,
        LOCALAPPDATA: path.join(fixture, 'local'),
        APPDATA: path.join(fixture, 'roaming'),
        AIRK_TEST_WORKBENCH_KNOWN_FOLDERS: fixture,
    });
    const processOptions = { cwd: fixture, env, timeoutMs: 10_000, maxStdout: 128 * 1024, maxStderr: 64 * 1024 };
    // A release binary would ignore the fixture environment and look in the real profile.
    const fixtureProbe = await spawnBounded(cli, ['--test-browser-entry'], processOptions);
    assert.equal(fixtureProbe.exitCode, 2);
    assert.match(fixtureProbe.stderr.toString('utf8'), /Browser fixture entry requires a supported open command/);

    const hash = createHash('sha256');
    for await (const bytes of createReadStream(cli)) hash.update(bytes);
    const runtime = ['--service-runtime-dir', control];
    const children = [];
    const session = new AirkctlSession({
        clientVersion: '1.9.0',
        launch(image) {
            const child = spawn(image.path, [...runtime, 'session'], { cwd: fixture, env, stdio: 'pipe', windowsHide: true });
            children.push(once(child, 'close'));
            return child;
        },
    });
    session.bind({ path: cli, version: '1.9.0', sha256: hash.digest('hex') });

    async function oneShotJson(argv) {
        const full = [...argv, '--output', 'json'];
        const result = await spawnBounded(cli, [...runtime, ...full], processOptions);
        const klass = result.timedOut || result.overflow ? 'internal' : exitClass(result.exitCode);
        const stdout = result.stdout.toString('utf8');
        const { stderr, error } = splitErrorLine(result.stderr.toString('utf8'));
        if (klass !== 'success') throw new AirkctlCommandError(full,
            { exitCode: result.exitCode, class: klass, stdout, stderr, error });
        return JSON.parse(stdout);
    }

    const AgentManagementHost = loadManagementHost();
    const host = new AgentManagementHost({ session, oneShotJson }, () => [],
        () => ({ trusted: true, nativeEnabled: true, service: 'ready' }),
        (operation, input, output, _status, ok, error, nativeError) => ({ operation, input, output, ok, error, nativeError }));
    try {
        const message = parseManagementMessage({ type: 'agent-clients' });
        assert.ok(message);
        const result = await host.agent(message);
        assert.equal(result.operation, 'workbench.clients');
        assert.deepEqual(result.input, { argv: ['workbench', 'clients', '--output', 'json'] });
        assert.equal(result.ok, true, result.nativeError?.code ?? result.output?.code ?? result.error);
        assert.equal(result.output.schema, 'airk.workbench.clients/1');
        assert.deepEqual(result.output, await oneShotJson(['workbench', 'clients']));
        const codex = result.output.clients.find(client => client.adapter_id === 'codex');
        assert.ok(codex);
        assert.equal(codex.executable, null);
        assert.equal(codex.available, false);
    } finally {
        session.dispose();
        await Promise.all(children);
    }
});
