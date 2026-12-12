// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import Module from 'node:module';
import type { ExtensionContext, WebviewPanel } from 'vscode';
import type { Airkctl } from '../airkctl';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { WindowScope } from '../airkctl/features/windowScope';
import { resultSignals, type ManagementState } from '../management/contracts';
import { AirkctlCommandError } from '../airkctl/session';

const job = '7'.repeat(64);
const successor = '8'.repeat(64);
const handle = '9'.repeat(32);
const retry = { retry: { id: job } };
const operation = 'jobs.retry';

test('the editor retains the original lost retry through Refresh and navigation', { timeout: 5000 }, async () => {
    const subscription = () => ({ dispose() {} });
    const vscode = {
        workspace: { isTrusted: true, workspaceFolders: [], getConfiguration: () => ({ inspect: () => ({ globalValue: true }), get: () => undefined }),
            onDidChangeConfiguration: subscription },
        Disposable: { from: (...items: ReturnType<typeof subscription>[]) => ({ dispose: () => items.forEach(item => item.dispose()) }) },
        window: { showWarningMessage: async () => 'Run exact request' },
    };
    const loader = Module as unknown as { _load: (name: string, ...args: unknown[]) => unknown };
    const original = loader._load;
    loader._load = function (this: unknown, name: string, ...args: unknown[]) {
        return name === 'vscode' ? vscode : original.call(this, name, ...args);
    };
    let Controller: typeof import('../management/panel').ManagementController;
    try { ({ ManagementController: Controller } = require('../management/panel')); }
    finally { loader._load = original; }

    const transmitted: unknown[] = [];
    const retryDelayError = { schema: 'airk-admin/1', ok: false, error: {
        code: 'registry_busy', class: 'refused', retryable: true, retry_after_ms: 275,
        native: { status: 'failure', code: 'registry_busy' },
    } };
    const identity = { serviceInstance: 'fixture-service' };
    let finishGreeting!: () => void;
    const greeting = new Promise<void>(resolve => { finishGreeting = resolve; });
    let greeted = false;
    const session = {
        get hello() { return greeted ? true : undefined; },
        async control() { await greeting; greeted = true; return {}; },
        captureAdmin: () => identity,
        adminCurrent: (candidate: unknown) => candidate === identity,
        adminClose: async () => {},
        adminCall: async (_identity: unknown, call: string, body: unknown) => {
            if (call === 'jobs.get') return { httpStatus: 409, body: JSON.stringify(retryDelayError) };
            let result: unknown = {};
            if (call === operation) {
                transmitted.push(body);
                if (transmitted.length === 1) result = { preparation: handle, receipt_operation: 'requests.receipt' };
                else if (transmitted.length === 2) throw Error('fixture loses the submitted response');
                else if (transmitted.length === 3) result = { job: { id: successor } };
                else assert.fail('an additional retry request reached the native transport');
            }
            return { httpStatus: 200, body: JSON.stringify({ schema: 'airk-admin/1', ok: true, operation: call, result }) };
        },
    };
    const airkctl = { state: { kind: 'ready' }, onDidChangeState: subscription, session, oneShotJson: async () => ({ service: { state: 'running' } }) };
    const windowScope = new WindowScope({
        async control() { assert.fail('the owner-wide Jobs view does not read WindowScope'); },
        async scopeSelect() { assert.fail('the receipt fixture does not grant WindowScope'); },
        async scopeRelease() { assert.fail('the receipt fixture owns no WindowScope grant'); },
    }, () => [], { get: () => undefined, update: async () => {} }, () => undefined);
    const controller = new Controller({ subscriptions: [] } as unknown as ExtensionContext,
        { windowScope } as unknown as AirkctlExplorerHost, airkctl as unknown as Airkctl, async () => {});
    let receive!: (message: unknown) => void;
    let state!: ManagementState;
    let waiting: { predicate(value: ManagementState): boolean; resolve(value: ManagementState): void } | undefined;
    let pending: { requestId: string; resolve(result: unknown): void } | undefined;
    let serial = 0;
    const webview = {
        postMessage: async (message: { type: string; state?: ManagementState; requestId?: string; result?: unknown }) => {
            if (pending && message.type === 'management.admin-result' && pending.requestId === message.requestId) {
                const held = pending;
                pending = undefined;
                held.resolve(message.result);
            }
            if (message.state) {
                state = message.state;
                if (waiting?.predicate(state)) {
                    const done = waiting;
                    waiting = undefined;
                    done.resolve(state);
                }
            }
            return true;
        },
        onDidReceiveMessage: (handler: (message: unknown) => void) => { receive = handler; return subscription(); },
    };
    const send = (message: unknown, predicate: (value: ManagementState) => boolean) => new Promise<ManagementState>(resolve => {
        waiting = { predicate, resolve };
        receive(message);
    });
    const rpc = (operation?: string, body?: unknown) => new Promise<unknown>(resolve => {
        const requestId = 'management-fixture-' + ++serial;
        pending = { requestId, resolve };
        receive(operation ? { v: 1, epoch: 1, type: 'admin.call', requestId, operation, payload: { body } }
            : { v: 1, epoch: 1, type: 'admin.session', requestId });
    });
    const onJobs = (value: ManagementState) => value.screen === 'jobs' && !value.busy;
    const retries = (value: ManagementState) => value.observations.filter(row => row.operation === operation);
    const onService = (value: ManagementState) => value.screen === 'service' && !value.busy && value.observations.length > 0;

    try {
        (controller as unknown as { attach(panel: WebviewPanel): void }).attach({ webview, onDidChangeViewState: subscription, onDidDispose: subscription } as unknown as WebviewPanel);
        const opening = rpc();
        await send({ type: 'screen', screen: 'jobs' }, onJobs);
        finishGreeting();
        assert.deepEqual(await opening, { epoch: 1, serviceInstance: identity.serviceInstance, pending: [] });
        await rpc('jobs.get', { job: { id: job } });
        const refusal = state.observations.find(row => row.operation === 'jobs.get');
        assert.deepEqual(refusal?.output, retryDelayError);
        assert.equal(refusal?.retryable, true);
        assert.equal(refusal?.retryAfterMs, 275);

        await rpc(operation, retry);
        await rpc(operation, { prepared: handle });
        const retained = retries(state);
        assert.equal(retained.length, 2);
        assert.deepEqual(transmitted, [retry, { prepared: handle }]);
        assert.equal(retained[1].retryable, null);

        const refreshed = await send({ type: 'refresh' }, onJobs);
        assert.deepEqual(retries(refreshed), retained);
        const service = await send({ type: 'screen', screen: 'service' }, onService);
        assert.deepEqual(retries(service), []);
        const restored = await send({ type: 'screen', screen: 'jobs' }, onJobs);
        assert.deepEqual(retries(restored), retained);

        assert.deepEqual(await rpc(operation, retry), { refusal: 'admin_ui_original_preparation_required' });
        assert.equal(retries(state)[2].error, 'admin_ui_original_preparation_required');
        assert.deepEqual(transmitted, [retry, { prepared: handle }]);

        await rpc(operation, { recover: handle });
        assert.deepEqual(transmitted, [retry, { prepared: handle }, { recover: handle }]);
        assert.deepEqual(retries(state)[3].output, {
            schema: 'airk-admin/1', ok: true, operation, result: { job: { id: successor } },
        });
        assert.equal(state.screen, 'jobs');
    } finally { controller.dispose(); }
});

test('editor skill management preserves native refusal and recovery locations', async () => {
    const loader = Module as unknown as { _load: (name: string, ...args: unknown[]) => unknown };
    const original = loader._load;
    loader._load = function (name, ...args) { return name === 'vscode' ? {} : original.call(this, name, ...args); };
    let Host: typeof import('../airkctl/agents/managementHost').AgentManagementHost;
    try { ({ AgentManagementHost: Host } = require('../airkctl/agents/managementHost')); }
    finally { loader._load = original; }

    const revision = 'e'.repeat(64);
    const argv = ['agents', 'skills', 'update', '--agent', 'gemini', '--skill', 'airk-search', '--expected-revision', revision];
    for (const [code, uncertain] of [
        ['workbench_skill_revision_changed', false], ['workbench_skill_unmanaged', false],
        ['workbench_skill_unsafe_target', false], ['workbench_skill_publication_unconfirmed', true],
    ] as const) {
        const failure = { code, detail: 'Native diagnostic for ' + code, uncertain,
            recovery_locations: uncertain ? ['/fixture/live', '/fixture/stage', '/fixture/receipt'] : [] };
        const error = { airkctl_error: 1 as const, class: 'refused' as const, code, message: failure.detail,
            retryable: false, native: failure };
        const result = { exitCode: 1, class: 'refused' as const, stdout: '', stderr: '', error };
        const native = { oneShotJson: async (args: readonly string[]) => {
            assert.deepEqual(args, argv);
            throw new AirkctlCommandError(args, result);
        } };
        const host = new Host(native as unknown as Airkctl, () => [],
            () => ({ trusted: true, nativeEnabled: true, service: 'ready' }),
            (operation, input, output, httpStatus, ok, error, nativeError) => ({
                id: 'fixture', screen: 'agents', operation, input, output, httpStatus, ok, error, nativeError,
                retryable: false, capturedAt: '', signals: resultSignals(output),
            }));
        const observation = await host.agent({ type: 'agent-skill-change', change: {
            agent: 'gemini', skill: 'airk-search', action: 'update', expected_revision: revision,
        } });
        assert.equal(observation.ok, false);
        assert.deepEqual(observation.nativeError, error);
        assert.deepEqual(observation.output, { code, result });
    }
});
