// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import Module from 'node:module';
import * as path from 'node:path';
import test from 'node:test';
import type { Airkctl } from '../airkctl';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import type { FailureEnvelope, SuccessEnvelope } from '../generated/i3';

function deferred() {
    let resolve!: () => void;
    const promise = new Promise<void>(ready => { resolve = ready; });
    return { promise, resolve };
}

const operation = 'logs.project_recent';
const fixture = JSON.parse(readFileSync(path.resolve(__dirname, '../../../../fixtures/split/i3/scoped_logs.json'), 'utf8')) as {
    schema: string;
    cases: { name: string; body: unknown; status: number; envelope: SuccessEnvelope | FailureEnvelope }[];
};

test('management captures the Rust-emitted log and retry cases under the active editor scope', { timeout: 5000 }, async () => {
    assert.equal(fixture.schema, 'airk.split.admin.scoped-logs/1');
    const vscode = {
        workspace: { isTrusted: true, getConfiguration: () => ({ inspect: () => ({ globalValue: true }), get: () => undefined }) },
    };
    const loader = Module as unknown as { _load: (name: string, ...args: unknown[]) => unknown };
    const original = loader._load;
    loader._load = function (this: unknown, name: string, ...args: unknown[]) {
        return name === 'vscode' ? vscode : original.call(this, name, ...args);
    };
    let Native: typeof import('../management/native').ManagementNative;
    try { ({ ManagementNative: Native } = require('../management/native')); }
    finally { loader._load = original; }
    const selected = { namespace: '21'.repeat(16), expected_catalog_revision: 1,
        project_ids: [`prj_${'22'.repeat(16)}`], index_ids: [`idx_${'23'.repeat(16)}`] };
    const calls: { operation: string; body: unknown }[] = [];
    const identity = { serviceInstance: 'fixture-only' };
    let current = selected;
    const watchers = new Set<() => void>();
    const binding='ab'.repeat(32), scopeIdentity='cd'.repeat(32);
    const target={project:selected.project_ids[0],index:selected.index_ids[0],revision:1,identity:scopeIdentity};
    const windowScope = { managementSelection: () => current,
        searchScopeSummary:()=>({active:true,scopeIdentity}),
        searchScopeChoices:()=>({revision:1,namespace:selected.namespace,indexes:[{id:target.index,name:'Selected',backing:{binding}}]}),
        onDidChange(listener: () => void) {
            watchers.add(listener);
            return { dispose: () => watchers.delete(listener) };
        } };
    const grant = { httpStatus: 200, body: JSON.stringify({
        schema: 'airk-admin/1', ok: true, operation: 'search.select_scope', result: { status: 'admin_scope_granted' },
    }) };
    const responses = [fixture.cases[0],...fixture.cases];
    const received = deferred();
    const release = deferred();
    const session = {
        hello: true,
        captureAdmin: () => identity,
        adminCurrent: (candidate: unknown) => candidate === identity,
        adminClose: async () => {},
        adminCall: async (_identity: unknown, operationName: string, body: unknown) => {
            calls.push({ operation: operationName, body });
            if (operationName === 'search.select_scope') return grant;
            assert.equal(operationName, operation);
            const entry = responses.shift();
            if (entry) return { httpStatus: entry.status, body: JSON.stringify(entry.envelope) };
            received.resolve();
            await release.promise;
            return { httpStatus: fixture.cases[0].status, body: JSON.stringify(fixture.cases[0].envelope) };
        },
    };
    const native = new Native({ airkctl: { state: { kind: 'ready' }, session } as unknown as Airkctl,
        host: { windowScope,trusted:()=>true } as unknown as AirkctlExplorerHost });
    try {
        for (const foreign of [{...target,revision:2},{...target,identity:'other-window'},{...target,index:'idx_'+'ff'.repeat(16)},{...target,project:'prj_'+'ff'.repeat(16)}]) {
            await assert.rejects(native.readFocused('jobs',foreign),/no longer in this window/);
        }
        assert.equal(calls.length,0);
        await native.readFocused('jobs',target);
        assert.deepEqual(calls.splice(0),[
            {operation:'search.select_scope',body:{admin_scope_grant:{selection:selected}}},
            {operation,body:{scoped_logs:{request:{project:binding,limit:32}}}},
        ]);
        for (const entry of fixture.cases) {
            const observed = await native.call('jobs', operation, entry.body);
            assert.deepEqual(calls.splice(0), [
                { operation: 'search.select_scope', body: { admin_scope_grant: { selection: selected } } },
                { operation, body: entry.body },
            ], entry.name);
            assert.equal(observed.httpStatus, entry.status, entry.name);
            assert.deepEqual(observed.input, entry.body, entry.name);
            assert.deepEqual(observed.output, entry.envelope, entry.name);
            assert.equal(observed.retryable, !entry.envelope.ok && entry.envelope.error.retryable, entry.name);
            assert.equal(observed.retryAfterMs, entry.name === 'registry_busy' ? 100 : undefined, entry.name);
        }
        const held = native.call('jobs', operation, fixture.cases[0].body);
        await received.promise;
        current = { ...selected, project_ids: [`prj_${'24'.repeat(16)}`] };
        for (const notify of watchers) notify();
        release.resolve();
        const refused = await held;
        assert.equal(refused.ok, false);
        assert.equal(refused.output, null);
        assert.match(refused.error ?? '', /workspace scope changed/i);
        assert.equal(watchers.size, 0);
    } finally { native.dispose(); }
});

test('record policy disclosure and changes use the local owner command instead of the scoped read session', async () => {
    const vscode = { workspace: {} };
    const loader = Module as unknown as { _load: (name: string, ...args: unknown[]) => unknown };
    const original = loader._load;
    loader._load = function (this: unknown, name: string, ...args: unknown[]) {
        return name === 'vscode' ? vscode : original.call(this, name, ...args);
    };
    let Native: typeof import('../management/native').ManagementNative;
    try { ({ ManagementNative: Native } = require('../management/native')); }
    finally { loader._load = original; }

    const owner: string[][] = [];
    const reads: string[][] = [];
    const session = { json: async (argv: string[]) => { reads.push(argv); return { entries: [] }; } };
    const windowScope = { async loadChoices() {}, searchScopeChoices: () => undefined, managementSelection: () => undefined };
    const native = new Native({
        airkctl: { session, oneShotJson: async (argv: string[]) => { owner.push(argv); return { full_text: false }; } } as unknown as Airkctl,
        host: { windowScope } as unknown as AirkctlExplorerHost,
    });
    try {
        const state = await native.read('records');
        assert.ok(state.observations.every(observation => observation.ok));
        assert.ok((await native.applyRecordSettings('conversation', 'record-policy-revision', undefined, 'until_removed')).ok);
        assert.ok((await native.recordDisclosure(true)).ok);
        assert.deepEqual(reads, [['settings', 'show']]);
        assert.deepEqual(owner, [
            ['records', 'settings', 'disclosure'],
            ['records', 'settings', 'set', 'conversation', '--expected-revision', 'record-policy-revision', '--retention', 'until_removed'],
            ['records', 'settings', 'disclosure', '--full-text', 'true'],
        ]);
    } finally { native.dispose(); }
});
