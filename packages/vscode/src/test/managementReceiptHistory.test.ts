// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import Module from 'node:module';
import type { ExtensionContext, WebviewView } from 'vscode';
import type { Airkctl } from '../airkctl';
import type { AirkctlExplorerHost } from '../airkctl/features/explorerHost';
import { WindowScope } from '../airkctl/features/windowScope';
import type { ManagementState } from '../management/contracts';

const job = '7'.repeat(64);
const successor = '8'.repeat(64);
const handle = '9'.repeat(32);
const retry = { retry: { id: job } };
const operation = 'jobs.retry';
const input = (body: unknown) => ({ type: 'native', operation, body });

test('the editor retains the original lost retry through Refresh and navigation', { timeout: 5000 }, async () => {
    const vscode = {
        workspace: { isTrusted: true, workspaceFolders: [], getConfiguration: () => ({ inspect: () => ({ globalValue: true }) }) },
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
    const session = {
        hello: true,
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
    const airkctl = { state: { kind: 'ready' }, session, oneShotJson: async () => ({ service: { state: 'running' } }) };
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
    const webview = {
        postMessage: async (message: { state: ManagementState }) => {
            state = message.state;
            if (waiting?.predicate(state)) {
                const done = waiting;
                waiting = undefined;
                done.resolve(state);
            }
            return true;
        },
        onDidReceiveMessage: (handler: (message: unknown) => void) => { receive = handler; },
    };
    const send = (message: unknown, predicate: (value: ManagementState) => boolean) => new Promise<ManagementState>(resolve => {
        waiting = { predicate, resolve };
        receive(message);
    });
    const onJobs = (value: ManagementState) => value.screen === 'jobs' && !value.busy;
    const retries = (value: ManagementState) => value.observations.filter(row => row.operation === operation);
    const onRetryCount = (count: number) => (value: ManagementState) => onJobs(value) && retries(value).length === count;
    const onRead = (screen: ManagementState['screen'], previous: string) => (value: ManagementState) =>
        value.screen === screen && !value.busy && value.observations[0]?.id !== previous && value.observations.length > 0;

    try {
        controller.resolveWebviewView({ webview } as unknown as WebviewView);
        await send({ type: 'screen', screen: 'jobs' }, onRead('jobs', ''));
        const busy = await send({ type: 'native', operation: 'jobs.get', body: { job: { id: job } } },
            value => value.observations.some(row => row.operation === 'jobs.get'));
        const refusal = busy.observations.find(row => row.operation === 'jobs.get');
        assert.deepEqual(refusal?.output, retryDelayError);
        assert.equal(refusal?.retryable, true);
        assert.equal(refusal?.retryAfterMs, 275);

        await send(input(retry), onRetryCount(1));
        const lost = await send(input({ prepared: handle }), onRetryCount(2));
        const retained = retries(lost);
        assert.deepEqual(transmitted, [retry, { prepared: handle }]);
        assert.equal(retained[1].retryable, null);

        const refreshed = await send({ type: 'refresh' }, onRead('jobs', lost.observations[0].id));
        assert.deepEqual(retries(refreshed), retained);

        const service = await send({ type: 'screen', screen: 'service' }, onRead('service', ''));
        assert.deepEqual(retries(service), []);
        const restored = await send({ type: 'screen', screen: 'jobs' }, onRead('jobs', ''));
        assert.deepEqual(retries(restored), retained);

        const refused = await send(input(retry), onRetryCount(3));
        assert.equal(retries(refused)[2].error, 'admin_ui_original_preparation_required');
        assert.deepEqual(transmitted, [retry, { prepared: handle }]);

        const recovered = await send(input({ recover: handle }), onRetryCount(4));
        assert.deepEqual(transmitted, [retry, { prepared: handle }, { recover: handle }]);
        assert.deepEqual(retries(recovered)[3].output, {
            schema: 'airk-admin/1', ok: true, operation, result: { job: { id: successor } },
        });
        assert.equal(state.screen, 'jobs');
    } finally { controller.dispose(); }
});
