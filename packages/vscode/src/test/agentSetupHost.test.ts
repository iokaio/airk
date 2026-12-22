// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { AgentSetupHost } from '../agentSetupHost';
import { commandResult, type CommandResult } from '../airkctl/reply';

const place = 'idx_' + 'ab'.repeat(16);
const change = { client: 'codex', action: 'connect', default: place };
const save = { ...change, request_id: 'one_review' };
const success = (data: object): CommandResult => ({ class: 'success', exitCode: 0, data });

function session() {
    const host = new AgentSetupHost();
    const signal = new AbortController();
    const state = { current: true };
    const commands: { args: readonly string[]; timeout: number; signal?: AbortSignal }[] = [];
    const execute = (operation: string, body: unknown, run: () => Promise<CommandResult>) =>
        host.call(operation, body, (args, timeout, signal) => {
            commands.push({ args, timeout, signal });
            return run();
        }, () => state.current, signal.signal);
    return { host, signal, state, commands, execute };
}

test('Agent setup accepts only validated fields and the Rust skill name syntax', async () => {
    const s = session(), run = async () => success({});
    for (const [op, body] of [
        ['agents.preview', { ...change, path: '/private' }],
        ['agents.preview', { ...change, client: 'other' }],
        ['agents.preview', { ...change, default: 'name-not-id' }],
        ['agents.preview', { ...change, action: 'disconnect' }],
        ['agents.apply', { ...save, request_id: '' }],
        ['service.startup_set', { change: { setting: 'login', to: 'on' }, request_id: 'review' }],
        ['service.startup', { change: { setting: 'other', to: true } }],
        ['skills.compare', { client: 'codex', shared: false, name: 'a'.repeat(65) }],
        ['skills.compare', { client: 'codex', shared: false, name: 'airk-review\n' }],
        ['skills.compare', { client: 'codex', shared: false, name: '-review' }],
        ['skills.compare', { client: 'codex', shared: false, name: 'review-' }],
    ] as const) {
        const reply = await s.execute(op, body, run);
        assert.equal(reply.kind, 'failed');
        assert.equal(reply.envelope.error.code, 'admin_ui_invalid_request');
    }
    assert.equal(s.commands.length, 0);
    const name = 'a'.repeat(64);
    const reply = await s.execute('skills.compare', { client: 'codex', shared: false, name }, run);
    assert.equal(reply.kind, 'ok');
    assert.deepEqual(s.commands[0].args, ['skills', 'compare', 'codex', name]);
});

test('Agent setup checks access before the command and after its reply', async () => {
    const s = session();
    s.state.current = false;
    assert.deepEqual(await s.execute('agents.status', {}, async () => success({})), { kind: 'no_session' });
    assert.equal(s.commands.length, 0);
    s.state.current = true;
    const reply = await s.execute('agents.preview', change, async () => {
        s.state.current = false;
        return success({ request_id: save.request_id });
    });
    assert.deepEqual(reply, { kind: 'no_session' });
    s.state.current = true;
    const refused = await s.execute('agents.apply', save, async () => success({}));
    assert.equal(refused.kind, 'failed');
    assert.equal(refused.envelope.error.code, 'review_required');
    assert.equal(s.commands.length, 1);
    s.signal.abort();
    assert.deepEqual(await s.execute('agents.status', {}, async () => success({})), { kind: 'no_session' });
    assert.equal(s.commands.length, 1);
});

test('Agent setup reviews match the command, are one-use and end with access', async () => {
    const s = session();
    const preview = async () => success({ request_id: save.request_id });
    const run = async () => success({ done: true });
    assert.equal((await s.execute('agents.preview', change, preview)).kind, 'ok');
    const wrong = await s.execute('agents.apply', { ...save, default: 'idx_' + 'cd'.repeat(16) }, run);
    assert.equal(wrong.kind, 'failed');
    assert.equal(wrong.envelope.error.code, 'review_required');
    assert.equal((await s.execute('agents.apply', save, run)).kind, 'ok');
    const replay = await s.execute('agents.apply', save, run);
    assert.equal(replay.kind, 'failed');
    assert.equal(replay.envelope.error.code, 'review_required');
    assert.equal((await s.execute('agents.preview', change, preview)).kind, 'ok');
    s.host.endAccess();
    const expired = await s.execute('agents.apply', save, run);
    assert.equal(expired.kind, 'failed');
    assert.equal(expired.envelope.error.code, 'review_required');
    assert.deepEqual(s.commands.map(call => call.args.slice(-2)), [
        [place, '--preview'], ['--apply', save.request_id], [place, '--preview'],
    ]);
    assert.equal(s.commands[1].signal, undefined);
});

test('Agent setup reports a missing, slow or failed CLI without claiming success', async () => {
    const cases = [
        { read: null, save: 'service_request_outcome_unknown', run: async () => { throw new Error('missing airk'); } },
        { read: 'command_timeout', save: 'service_request_outcome_unknown', run: async () => commandResult(null, '', 'timeout') },
        { read: 'settings_unavailable', save: 'settings_unavailable', run: async () => ({
            class: 'refused', exitCode: 1, error: { code: 'settings_unavailable', message: 'settings_unavailable', retryable: false },
        } satisfies CommandResult) },
    ] as const;
    for (const item of cases) {
        const s = session();
        const read = await s.execute('agents.test', { client: 'codex' }, item.run);
        if (item.read === null) assert.deepEqual(read, { kind: 'no_session' });
        else {
            assert.equal(read.kind, 'failed');
            assert.equal(read.envelope.error.code, item.read);
            if (item.read === 'settings_unavailable') assert.equal(read.envelope.error.native, undefined);
        }
        assert.equal(s.commands[0].timeout, 50_000);
        assert.equal(s.commands[0].signal, s.signal.signal);
        await s.execute('agents.preview', change, async () => success({ request_id: save.request_id }));
        const refused = await s.execute('agents.apply', save, item.run);
        assert.equal(refused.kind, 'failed');
        assert.equal(refused.envelope.error.code, item.save);
        assert.equal(s.commands[2].timeout, 60_000);
        const replay = await s.execute('agents.apply', save, item.run);
        assert.equal(replay.kind, 'failed');
        assert.equal(replay.envelope.error.code, 'review_required');
        assert.equal(s.commands.length, 3);
    }
});
