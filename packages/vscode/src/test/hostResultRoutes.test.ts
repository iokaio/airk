// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import Module from 'node:module';
import test from 'node:test';
import type { ResultPage } from '../management/impact/resultData';

function fixture(location: ResultPage) {
    const commands: unknown[][] = [], posted: unknown[] = [], copied: string[] = [], files: unknown[][] = [], errors: string[] = [];
    let receive!: (value: unknown) => void;
    let onDispose!: () => void;
    let destination: { fsPath: string } | undefined;
    let current = true, broken = false, closed = false;
    const dispose = { dispose() {} };
    const vscode = {
        Uri: { file: (fsPath: string) => ({ fsPath }), joinPath: (_path: unknown, file: string) => file },
        ViewColumn: { Active: 1 },
        env: { clipboard: { writeText: async (value: string) => { copied.push(value); } } },
        workspace: {
            getConfiguration: () => ({ get: () => 'dark' }),
            onDidChangeConfiguration: () => dispose,
            fs: { writeFile: async (...entry: unknown[]) => { files.push(entry); } },
        },
        window: {
            createWebviewPanel: () => ({
                webview: { postMessage: async (value: unknown) => { posted.push(value); },
                    onDidReceiveMessage: (listener: typeof receive) => { receive = listener; return dispose; },
                    asWebviewUri: (file: unknown) => file },
                onDidDispose: (listener: () => void) => { onDispose = listener; return dispose; },
                onDidChangeViewState: () => dispose,
                dispose() { closed = true; onDispose(); },
            }),
            showErrorMessage: async (value: string) => { errors.push(value); },
            showSaveDialog: async () => destination,
        },
        commands: { executeCommand: async (...args: unknown[]) => {
            commands.push(args);
            if (broken) throw Error('Fictional route unavailable');
        } },
    };
    const loader = Module as unknown as { _load(name: string, ...args: unknown[]): unknown };
    const original = loader._load;
    loader._load = (name, ...args) => name === 'vscode' ? vscode : original.call(loader, name, ...args);
    let panel: import('../management/impact/resultPanel').HostResultPanel;
    try {
        for (const file of ['../management/impact/resultPanel', '../appearance']) delete require.cache[require.resolve(file)];
        const { HostResultPanel } = require('../management/impact/resultPanel') as typeof import('../management/impact/resultPanel');
        panel = new HostResultPanel('Read evidence', 'Reading evidence…', () => current, location);
    } finally { loader._load = original; }
    return { panel, receive, commands, posted, copied, files, errors, closed: () => closed,
        fail: () => { broken = true; }, expire: () => { current = false; },
        destination: (fsPath: string) => { destination = { fsPath }; } };
}
const settled = () => new Promise(resolve => setImmediate(resolve));

test('result panel routes each destination through its owning command and closes after successful navigation', async () => {
    const cases: [ResultPage, string, string][] = [
        ...(['main', 'indexes', 'jobs', 'agents', 'service', 'impact', 'workspace', 'records', 'scoring', 'help'].map(
            page => [{ surface: 'management', page: 'impact' }, page, 'airk.management2.' + (page === 'main' ? 'open' : page)],
        ) as [ResultPage, string, string][]),
        ...(['main', 'Search', 'Evidence desk', 'Run activity', 'Local records'].map(
            page => [{ surface: 'workbench', page: 'Run activity' }, page, 'airk.workbench2.open'],
        ) as [ResultPage, string, string][]),
        ...(['Indexes:indexes', 'Agents:agents', 'Service:service', 'Jobs and logs:jobs', 'Workspaces:workspace',
            'Local model:scoring', 'Workbench Help:help'].map(row => {
            const [page, command] = row.split(':');
            return [{ surface: 'workbench', page: 'Local records' }, page, 'airk.management2.' + command];
        }) as [ResultPage, string, string][]),
    ];
    for (const [location, destination, command] of cases) {
        const f = fixture(location);
        f.receive({ type: 'result.navigate', destination });
        await settled();
        assert.deepEqual(f.commands, [[command, destination]]);
        assert.equal(f.closed(), true);
    }
    const failed = fixture({ surface: 'management', page: 'impact' });
    failed.fail();
    failed.receive({ type: 'result.navigate', destination: 'anything else' });
    assert.deepEqual(failed.commands, []);
    failed.receive({ type: 'result.navigate', destination: 'main' });
    await settled();
    assert.equal(failed.closed(), false);
    assert.deepEqual(failed.errors, ['AIRK could not open the selected page.']);
});

test('result technical actions copy or save only a retained result within the current scope', async () => {
    const f = fixture({ surface: 'management', page: 'agents' });
    const value = { result: 'Fictional retained response', count: 3 };
    f.panel.show({ phase: 'success', title: 'Receipt', pending: 'Loading receipt', summary: { status: 'Saved' },
        technical: { value, filename: 'fixture.json' } });
    f.receive('result.copy');
    f.receive('result.export');
    await settled();
    assert.deepEqual(f.copied, [JSON.stringify(value, null, 2) + '\n']);
    assert.equal(f.files.length, 0);
    assert.deepEqual(f.posted, [{ type: 'result.copy.reply', ok: true }]);
    f.destination('fixture.json');
    f.receive('result.export');
    await settled();
    assert.deepEqual(f.files, [[{ fsPath: 'fixture.json' }, new TextEncoder().encode(JSON.stringify(value, null, 2) + '\n')]]);
    f.expire();
    f.receive('result.copy');
    f.receive('result.export');
    await settled();
    assert.equal(f.copied.length, 1);
    assert.equal(f.files.length, 1);
    assert.deepEqual(f.posted.at(-1), { type: 'result.copy.reply', ok: false });
});
