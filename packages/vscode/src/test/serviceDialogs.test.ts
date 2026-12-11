// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import Module from 'node:module';
import test from 'node:test';

const workspace = [{
    name: 'Northwind', uri: { scheme: 'file', fsPath: 'C:/fictional/northwind' },
}, {
    name: 'Coastal Atlas', uri: { scheme: 'file', fsPath: 'C:/fictional/coastal-atlas' },
}];
const folder = workspace[1].uri.fsPath;
const file = folder + '/.codex/config.toml';
const config = { agent: 'codex', scope: 'project', file, containerPath: ['mcp_servers'] };
const live = { ...config, transport: 'https', serverKey: 'airk-project', status: 'https_endpoint_mismatch',
    url: 'http://127.0.0.1:9/mcp', connectionId: 'ab'.repeat(16) };
const old = { ...config, transport: 'stdio', serverKey: 'airk-retired', status: 'stdio_retired', command: 'fictional-old' };
const other = { ...old, serverKey: 'airk-legacy' };

function fixture(picks: string[], confirmations: boolean[] = [], stale = false) {
    const nativeCalls: string[][] = [];
    const quickPickLabels: string[][] = [];
    const modals: { message: string; detail: string; action: string }[] = [];
    const states: unknown[] = [];
    const notices: string[] = [];
    const workspaceState = new Map<string, unknown>();
    let repaired = false;
    let definitions = 0;
    const window = {
        showQuickPick: async (items: { label: string }[]) => {
            quickPickLabels.push(items.map(item => item.label));
            const choice = picks.shift();
            return items.find(item => item.label === choice);
        },
        showWarningMessage: async (message: string, options: { modal: boolean; detail: string }, action: string | { title: string },
            dismiss?: { title: string; isCloseAffordance: boolean }) => {
            assert.equal(options.modal, true);
            modals.push({ message, detail: options.detail, action: typeof action === 'string' ? action : action.title });
            if (dismiss) assert.deepEqual(dismiss, { title: 'Keep entries', isCloseAffordance: true });
            return confirmations.shift() ? action : dismiss;
        },
    };
    const editor = { window, workspace: { workspaceFolders: workspace, isTrusted: true } };
    const loader = Module as unknown as { _load(name: string, ...args: unknown[]): unknown };
    const original = loader._load;
    loader._load = (name, ...args) => name === 'vscode' ? editor
        : (name === './workbench/index' || name === './management/index') ? {} : original.call(loader, name, ...args);
    let ctor: typeof import('../serviceExtension').SplitExtension;
    try {
        delete require.cache[require.resolve('../serviceExtension')];
        ({ SplitExtension: ctor } = require('../serviceExtension'));
    } finally { loader._load = original; }

    const extension = Object.assign(Object.create(ctor.prototype), {
        airkctl: {
            state: { kind: 'ready', capabilities: ['agents-entry-remove/1'] },
            installation: { pointer: { install_id: 'verified-fictional-installation' } },
            session: { json: async (argv: string[]) => {
                nativeCalls.push(argv);
                switch (argv[1]) {
                    case 'list': {
                        const entries = repaired ? [{ ...live, status: 'ok' }, old,
                            stale ? { ...other, command: 'changed since review' } : other] : [live, old, other];
                        return { entries, blockers: [], findings: entries.filter(entry => entry.status !== 'ok') };
                    }
                    case 'repair':
                        repaired = true;
                        return { schema: 1, blockers: [], actions: [] };
                    case 'remove':
                        return { schema: 1, blockers: [], actions: [{ file, serverKey: old.serverKey, changed: true, error: null }] };
                    case 'connect':
                        return { schema: 1, blockers: [], actions: [] };
                    default:
                        assert.fail('Unexpected native operation ' + argv[1]);
                }
            } },
        },
        context: { workspaceState: {
            get: (key: string) => workspaceState.get(key),
            update: async (key: string, value: unknown) => { workspaceState.set(key, value); states.push(value); },
        } },
        definitions: { fire: () => { definitions++; } },
        agentReport: (_severity: string, _title: string, summary: { status: string }) => notices.push(summary.status),
        notify: (_severity: string, message: string) => notices.push(message),
    }) as import('../serviceExtension').SplitExtension;
    return { extension, nativeCalls, quickPickLabels, modals, states, notices, definitions: () => definitions };
}

test('Connect shows named workspaces and clients and writes only the selected pair', async () => {
    const f = fixture(['Coastal Atlas', 'Codex']);
    await f.extension.connectAgent();
    assert.deepEqual(f.quickPickLabels, [['Northwind', 'Coastal Atlas'],
        ['Claude Code', 'Codex', 'VS Code / GitHub Copilot Chat']]);
    assert.deepEqual(f.nativeCalls, [['agents', 'connect', '--client', 'codex', '--project-folder', folder]]);
    const canceled = fixture(['Coastal Atlas']);
    await canceled.extension.connectAgent();
    assert.deepEqual(canceled.nativeCalls, []);
});

test('Copilot changes only the chosen window setting and cancel emits no update', async () => {
    const f = fixture(['Make AIRK available to Copilot', 'Disable the AIRK connection for Copilot']);
    await f.extension.manageVscodeMcp();
    await f.extension.manageVscodeMcp();
    await f.extension.manageVscodeMcp();
    assert.deepEqual(f.states, ['verified-fictional-installation', undefined]);
    assert.equal(f.definitions(), 2);
    assert.deepEqual(f.nativeCalls, []);
});

test('reconnect requires separate repair and removal consent', async () => {
    const refusedRepair = fixture([], [false]);
    await refusedRepair.extension.reconnectAgents();
    assert.deepEqual(refusedRepair.nativeCalls.map(argv => argv[1]), ['list']);
    assert.deepEqual(refusedRepair.modals.map(dialog => dialog.action), ['Repair connections']);
    assert.match(refusedRepair.modals[0].detail, /airk-project/);
    assert.doesNotMatch(refusedRepair.modals[0].detail, /airk-retired/);

    const refusedRemoval = fixture([], [true, false]);
    await refusedRemoval.extension.reconnectAgents();
    assert.deepEqual(refusedRemoval.nativeCalls.map(argv => argv[1]), ['list', 'repair', 'list']);
    assert.deepEqual(refusedRemoval.modals.map(dialog => dialog.action), ['Repair connections', 'Remove entries']);
    assert.match(refusedRemoval.modals[1].detail, /airk-retired/);
    assert.match(refusedRemoval.notices[0], /Repaired 1 agent connection \(Codex\).*retired connections are still in place/i);

    const approved = fixture([], [true, true], true);
    await assert.rejects(approved.extension.reconnectAgents(), /Agent connection review is incomplete/);
    assert.deepEqual(approved.nativeCalls.map(argv => argv[1]), ['list', 'repair', 'list', 'list', 'remove']);
    const remove = approved.nativeCalls.at(-1)!;
    assert.deepEqual(remove.slice(remove.indexOf('--entry')), ['--entry', JSON.stringify(old)]);
    assert.match(approved.modals[1].detail, /airk-retired/);
    assert.doesNotMatch(approved.modals[1].detail, /airk-legacy/);
});
