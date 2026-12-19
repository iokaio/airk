// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import * as path from 'node:path';
import Module from 'node:module';
import { WindowScope, type ScopeSession } from '../airkctl/features/windowScope';
import {
    MANAGEMENT_OPERATIONS, MANAGEMENT_SCREENS, exportManagement, parseManagementMessage, reviewedScoringStatus,
    resultSignals, retryObservation, type ManagementState, type NativeObservation,
} from '../management/contracts';
import { scoringStatusLines } from '../scoringPresentation';
import { managementHtml } from '../management/webview';
import { settingsApplyInput } from '../airkctl/agents/management';
import { parseAdminUiRequest } from '../adminUiContract';

const observation = (id: string, operation: string): NativeObservation => ({
    id, screen: 'jobs', operation, input: { query: id }, output: { jobs: [{ id }], continuation: { after: id }, coverage: 'complete' },
    httpStatus: 200, ok: true, retryable: false, capturedAt: '2026-12-02T00:00:00.000Z',
    signals: { readiness: ['state: ready'], coverage: ['coverage: complete'], continuation: [{ after: id }], truncated: false },
});
const state = (observations: readonly NativeObservation[]): Pick<ManagementState, 'screen' | 'ready' | 'observations'> => ({
    screen: 'jobs', ready: { trusted: true, nativeEnabled: true, service: 'ready' }, observations,
});

test('management destinations expose their reviewed operation groups', () => {
    assert.deepEqual(MANAGEMENT_SCREENS.map(screen => screen.id),
        ['overview', 'indexes', 'jobs', 'service', 'workspace', 'agents', 'records', 'scoring']);
    assert.equal(new Set(MANAGEMENT_SCREENS.map(screen => screen.title)).size, MANAGEMENT_SCREENS.length);
    assert.ok(MANAGEMENT_OPERATIONS.indexes.includes('catalog.index_setup_apply'));
    assert.ok(MANAGEMENT_OPERATIONS.indexes.includes('catalog.source_resolve'));
    assert.ok(MANAGEMENT_OPERATIONS.indexes.includes('indexes.watch_state'));
    assert.ok(MANAGEMENT_OPERATIONS.jobs.includes('usage.document'));
    assert.ok(MANAGEMENT_OPERATIONS.service.includes('recovery.plan_items'));
    assert.ok(MANAGEMENT_OPERATIONS.service.includes('service.configure_resources'));
    assert.ok(MANAGEMENT_OPERATIONS.agents.includes('agents.settings_apply'));
    assert.deepEqual(MANAGEMENT_OPERATIONS.scoring, []);
    const commands = readFileSync(path.resolve(__dirname, '../../src/management/index.ts'), 'utf8');
    assert.match(commands, /'airk\.management2\.open': 'overview'/);
    assert.match(commands, /'airk\.management2\.indexes': 'indexes'/);
    assert.match(commands, /'airk\.management2\.help': 'help'/);
});

test('management messages preserve exact inputs and reject unreviewed shapes', () => {
    const body = { catalog_page: { request: { limit: 32 } } };
    const request = { v: 1, type: 'admin.call', epoch: 1, requestId: 'management-test-1', operation: 'catalog.page', payload: { body } };
    assert.deepEqual(parseAdminUiRequest(request), request);
    assert.equal(parseManagementMessage({ type: 'native', operation: 'catalog.page', body }), undefined);
    assert.equal(parseManagementMessage({ type: 'native', operation: 'catalog.page', body: {}, extra: true }), undefined);
    assert.equal(parseManagementMessage({ type: 'record-settings', recordClass: 'conversation', expectedRevision: 'revision-4' }), undefined);
    const scope = { type: 'workspace', indexIds: ['idx_0123456789abcdef0123456789abcdef'], projectIds: [] };
    const reviewed = { namespace: 'ab'.repeat(16), revision: 4 };
    assert.deepEqual(parseManagementMessage({ ...scope, reviewed }), { ...scope, reviewed });
    assert.equal(parseManagementMessage(scope), undefined);
    assert.equal(parseManagementMessage({ ...scope, reviewed, extra: true }), undefined);
    assert.equal(parseManagementMessage({ ...scope, reviewed: { ...reviewed, extra: true } }), undefined);
    assert.equal(parseManagementMessage({ type: 'screen', screen: 'workspace', enabled: true }), undefined);
    assert.equal(parseManagementMessage({ type: 'record-settings', recordClass: 'conversation', expectedRevision: 'absent',
        capture: 'outline', enabled: false }), undefined);
    assert.equal(parseManagementMessage({ type: 'record-disclosure', enabled: true, screen: 'records' }), undefined);
    assert.equal(parseManagementMessage({ type: 'save', selected: [], setting: 'search' }), undefined);
    assert.equal(parseManagementMessage({ ...scope, reviewed: { ...reviewed, revision: -1 } }), undefined);
    assert.equal(parseManagementMessage({ type: 'agent-connect', client: 'gemini', project: 'C:\\repo', reviewed: { folders: ['C:\\repo'] } }), undefined);
    assert.deepEqual(parseManagementMessage({ type: 'record-disclosure', enabled: true }), { type: 'record-disclosure', enabled: true });
    const reviewedDisconnect = { type: 'agent-disconnect', reviewed: { folders: ['C:\\repo'], installation: 'test-installation' } };
    assert.deepEqual(parseManagementMessage(reviewedDisconnect), reviewedDisconnect);
    assert.equal(parseManagementMessage({ type: 'agent-disconnect' }), undefined);
    assert.deepEqual(parseManagementMessage({ type: 'open-guides' }), { type: 'open-guides' });
    assert.equal(parseManagementMessage({ type: 'open-guides', topic: '../project' }), undefined);
    assert.deepEqual(parseManagementMessage({ type: 'feedback' }), { type: 'feedback' });
});

test('run activity only accepts exact session IDs and bounded continuations', () => {
    const session = '81'.repeat(16);
    const request = { type: 'run-activity', session, cursor: 'opaque-resume' };
    assert.deepEqual(parseManagementMessage(request), request);
    assert.deepEqual(parseManagementMessage({ type: 'run-activity', session }), { type: 'run-activity', session });
    for (const forged of [
        { ...request, session: '0'.repeat(32) },
        { ...request, session: '../private' },
        { ...request, cursor: 'x'.repeat(4097) },
        { ...request, capture: 'full_text' },
        { type: 'native', operation: 'catalog.page', body: {}, session },
    ]) assert.equal(parseManagementMessage(forged), undefined);
});

test('scoring requests have fixed owner actions, exact revision, and no renderer-controlled path', () => {
    const expectedRevision = 'absent';
    const profileSha256 = 'b'.repeat(64);
    const setting = { type: 'scoring-setting', setting: 'screen-context', enabled: false, expectedRevision };
    const importModel = { type: 'scoring-acquisition', action: 'import', expectedRevision, profileSha256 };
    assert.deepEqual(parseManagementMessage(setting), setting);
    assert.deepEqual(parseManagementMessage({ ...setting, setting: 'search', enabled: true }), { ...setting, setting: 'search', enabled: true });
    assert.equal(parseManagementMessage(importModel), undefined);
    for (const invalid of [
        { ...setting, setting: 'other' },
        { ...setting, expectedRevision: 'stale-or-malformed' },
        { ...setting, enabled: 'false' },
        { ...importModel, directory: '/forged' },
        { ...importModel, action: 'initialize' },
        { ...importModel, profileSha256: null },
    ]) assert.equal(parseManagementMessage(invalid), undefined);
});

test('scoring write binding uses the newest successful exact owner status only', () => {
    const fixture = JSON.parse(readFileSync(path.resolve(__dirname, '../../../../fixtures/split/i3/cpu-scoring.json'), 'utf8'));
    const status = fixture.status;
    const current: NativeObservation = { ...observation('status', 'workbench.scoring_status'), screen: 'scoring', output: status };
    assert.deepEqual(reviewedScoringStatus([current]), status);
    for (const readiness of fixture.readiness) {
        const output = { ...status, ...readiness };
        assert.deepEqual(reviewedScoringStatus([{ ...current, output }]), output);
    }
    const { availability: _availability, ...incomplete } = status;
    assert.equal(reviewedScoringStatus([{ ...current, output: incomplete }]), undefined);
    const missing = reviewedScoringStatus([{ ...current, output: { ...status, verification: 'integrity_failed', availability: null } }]);
    assert.ok(missing);
    const lines = scoringStatusLines(missing);
    assert.ok(lines.includes('CPU scorer Idle'));
    assert.ok(lines.includes('Verification Failed: files differ from this build'));
    assert.ok(!lines.some(line => line.includes('Verified:')));
    assert.ok(scoringStatusLines(status as never).includes('CPU scorer Ready'));

    assert.equal(reviewedScoringStatus([current, { ...current, ok: false }]), undefined);
    assert.equal(reviewedScoringStatus([{ ...current, output: { ...status, verification: 'forged' } }]), undefined);
    assert.equal(reviewedScoringStatus([{ ...current, output: { ...status, verification: ['verified'] } }]), undefined);
    assert.equal(reviewedScoringStatus([{ ...current, output: { ...status, availability: ['verified'] } }]), undefined);
});

test('agent management keeps explicit probing and exact settings requests on their owner routes', () => {
    const request = {
        expected_revision: '0123456789abcdef', section: '[profile:qa]',
        changes: [{ key: 'trace.label', value: 'Q&A' }],
    };
    const body = { agent_settings_apply: { request } };
    const message = { v: 1, type: 'admin.call', epoch: 1, requestId: 'management-test-2', operation: 'agents.settings_apply', payload: { body } };
    assert.deepEqual(parseAdminUiRequest(message), message);
    assert.equal(parseManagementMessage({ type: 'native', operation: 'agents.settings_apply', body }), undefined);
    assert.equal(settingsApplyInput(body), JSON.stringify(request));
    assert.throws(() => settingsApplyInput({ agent_settings_apply: { request, another: {} } }));
    assert.throws(() => settingsApplyInput({ agent_settings_apply: { request: { ...request, expected_revision: '' } } }));
    assert.deepEqual(parseManagementMessage({ type: 'agent-clients' }), { type: 'agent-clients' });
    const index = 'idx_' + '1'.repeat(32), session = '2'.repeat(32), review = '3'.repeat(32);
    assert.equal(parseManagementMessage({ type: 'agent-sessions', clear: true }), undefined);
    assert.equal(parseManagementMessage({ type: 'agent-sessions', index, review }), undefined);
    assert.deepEqual(parseManagementMessage({ type: 'agent-sessions', index, session, review }),
        { type: 'agent-sessions', index, after: undefined, session, review });
    assert.equal(parseManagementMessage({ type: 'agent-connect', client: 'codex', project: 'C:\\repo',
        reviewed: { folders: ['C:\\repo'] }, checkSignIn: true }), undefined);
    for (const action of ['status', 'install', 'repair', 'remove']) {
        assert.equal(parseManagementMessage({ type: 'agent-hooks', client: 'copilot', action }), undefined);
    }
    assert.equal(parseManagementMessage({ type: 'agent-silence', action: 'list' }), undefined);
    assert.equal(parseManagementMessage({ type: 'agent-hooks', client: 'vscode', action: 'repair' }), undefined);
    assert.equal(parseManagementMessage({ type: 'agent-silence', action: 'remove' }), undefined);
});

test('result signals disclose coverage continuation and truncation without dropping raw data', () => {
    const signals = resultSignals({ readiness: 'ready', coverage: { kind: 'partial' }, continuation: { after: 'cursor' }, truncated: true, omitted: 4 });
    assert.deepEqual(signals.readiness, ['readiness: ready']);
    assert.ok(signals.coverage[0]?.includes('partial'));
    assert.deepEqual(signals.continuation, [{ after: 'cursor' }]);
    assert.equal(signals.truncated, true);
});

test('complete and selected exports retain envelopes and disclose omitted rows', () => {
    const complete = JSON.parse(exportManagement(state([observation('one', 'jobs.get'), observation('two', 'requests.list')])));
    assert.equal(complete.schema, 'airk.management.export/1');
    assert.equal(complete.complete, true);
    assert.equal(complete.observations.length, 2);
    assert.deepEqual(complete.observations[0].input, { query: 'one' });
    const selected = JSON.parse(exportManagement(state([observation('one', 'jobs.get'), observation('two', 'requests.list')]), ['two']));
    assert.equal(selected.complete, false);
    assert.equal(selected.selection[0], 'two');
    assert.equal(selected.omitted_observations, 1);
    assert.equal(selected.observations.length, 1);
    assert.equal(selected.observations[0].operation, 'requests.list');
});

test('Markdown complete and selected exports preserve the exact JSON and fence embedded markup', () => {
    const first = observation('one', 'jobs.get'), second = {
        ...observation('two', 'requests.list'),
        output: { error: { retryable: false, retry_after_ms: 412, native: '````<script>unsafe</script>' }, review: 'original' },
    };
    const input = state([first, second]);
    for (const selection of [[], ['two']]) {
        const markdown = exportManagement(input, selection, 'markdown');
        const expected = exportManagement(input, selection);
        assert.ok(markdown.includes('\n`````json\n' + expected + '`````\n'));
    }
    assert.deepEqual(parseManagementMessage({ type: 'save', selected: ['two'], format: 'markdown' }),
        { type: 'save', selected: ['two'], format: 'markdown' });
    assert.equal(parseManagementMessage({ type: 'copy', selected: [], format: 'html' }), undefined);
});

test('management retains the original retry decision and distinguishes an unknown outcome', () => {
    assert.deepEqual(retryObservation({ code: 'busy', retryable: true, retry_after_ms: 412 }),
        { retryable: true, retryAfterMs: 412 });
    assert.deepEqual(retryObservation({ code: 'stale', retryable: false }), { retryable: false });
    assert.deepEqual(retryObservation({ transport: true }), { retryable: null });
});

test('management HTML is an accessible, self-contained IDE view', () => {
    const html = managementHtml('nonce_value');
    assert.match(html, /ARIA|aria-label=/);
    assert.match(html, /Skip to management screen/);
    assert.match(html, /@media \(forced-colors: active\)/);
    assert.match(html, /aria-live="polite"/);
    assert.match(html, /<summary>Export this page<\/summary>/);
    assert.match(html, /aria-label="Export format"/);
    assert.match(html, /aria-label="Export scope"/);
    assert.match(html, /<header class="wk-title-bar">[\s\S]*?AIRK Management[\s\S]*?class="airk-appearance-toggle" type="button" role="switch" aria-label="Dark appearance" aria-checked="true"[\s\S]*?Dark<\/button>[\s\S]*?<\/header>/);
    assert.match(html, /Content-Security-Policy/);
    assert.doesNotMatch(html, /https:\/\//);
    assert.match(html, /record-disclosure/);
    assert.match(html, /open-guides/);
    const markup = html.replace(/<script\b[^>]*>[\s\S]*?<\/script>/g, '');
    assert.doesNotMatch(markup, /Help topic|Native Help|Run an exact native management operation|Complete native results/);
    assert.match(html, /["']Details["']/);
    assert.match(html, /renderManagement/);
});

test('Management applies the confirmed narrowing, clear and external WindowScope change to the choices it sends to the webview', async () => {
    const subscription = () => ({ dispose() {} });
    const offered = { scheme: 'file', fsPath: 'C:/Fictional/Outside window' };
    let pickFolder = true;
    let service: 'ready' | 'stopped' = 'ready';
    let copilot: import('../management/contracts').CopilotRegistrationState = 'ready';
    const commands: unknown[][] = [];
    const vscode = { workspace: { isTrusted: true, workspaceFolders: [], getConfiguration: () => ({ inspect: () => undefined, get: () => undefined }),
        onDidChangeConfiguration: subscription }, Disposable: { from: (...items: ReturnType<typeof subscription>[]) => ({ dispose: () => items.forEach(item => item.dispose()) }) },
        commands: { executeCommand: async (...args: unknown[]) => {
            commands.push(args);
            if (args[0] === 'airk.serviceStart') { service = 'ready'; copilot = 'ready'; }
        } },
        window: { showErrorMessage: (message: string) => assert.fail(message), showOpenDialog: async (options: unknown) => {
            assert.deepEqual(options, { canSelectFiles: false, canSelectFolders: true, canSelectMany: false, openLabel: 'Open folder' });
            return pickFolder ? [offered] : undefined;
        } } };
    const moduleLoader = Module as unknown as { _load(name: string, ...args: unknown[]): unknown };
    const original = moduleLoader._load;
    moduleLoader._load = function (name, ...args) { return name === 'vscode' ? vscode : original.call(this, name, ...args); };
    let Controller: typeof import('../management/panel').ManagementController;
    try { ({ ManagementController: Controller } = require('../management/panel')); }
    finally { moduleLoader._load = original; }

    const namespace = '12'.repeat(16), indexA = 'idx_' + 'ab'.repeat(16), indexB = 'idx_' + 'cd'.repeat(16), set = 'prj_' + 'ef'.repeat(16);
    const reviewed = { namespace, revision: 5 };
    const grants: unknown[] = [], stored = new Map<string, unknown>();
    const scope = new WindowScope({
        async control(method) {
            const { kind } = (method as { catalog_page: { request: { kind: string } } }).catalog_page.request;
            const items = kind === 'indexes' ? [indexA, indexB].map(id => ({ kind: 'index', value: { id, name: id, tombstone: false,
                definition_revision: 1, source_revision: 1, backing: { root: `/fixture/${id}` } } })) : kind === 'projects' ? [{ kind: 'project', value: { id: set, name: 'Set',
                    definition_revision: 1, scope_revision: 1, defaults_revision: 1, default_indexes: [] } }] :
                [indexA, indexB].map(index_id => ({ kind: 'membership', value: { index_id, project_id: set,
                    revision: 1, scope: [{ source_root_id: 'src_' + 'ba'.repeat(16), kind: 'subtree', path: 'api' }] } }));
            return { status: 'catalog_page', page: { namespace, revision: 5, items, continuation: null } };
        },
        async scopeSelect(selection) {
            grants.push(structuredClone(selection));
            return { status: 'scope', catalog_revision: 5, scope_identity: 'ad'.repeat(32), expires_at_ms: 1000 };
        },
        async scopeRelease() { grants.push(null); return { status: 'scope_released' }; },
    } as ScopeSession, () => ['window-scope/1'], {
        get: <T>(key: string) => stored.get(key) as T | undefined,
        update: async (key, value) => { stored.set(key, value); },
    }, () => undefined);
    const panelStates: ManagementState[] = [];
    const controller = new Controller({ subscriptions: [] } as unknown as import('vscode').ExtensionContext,
        { windowScope: scope } as unknown as import('../airkctl/features/explorerHost').AirkctlExplorerHost,
        { get state() { return { kind: service }; }, onDidChangeState: subscription, session: { json: async () => ({ schema: 1, entries: [] }) } } as unknown as import('../airkctl').Airkctl,
        async () => {}, { registration: async () => ({ state: copilot }), manage: async () => assert.fail('Unexpected Copilot opt-in') });
    (controller as unknown as { attach(panel: import('vscode').WebviewPanel): void }).attach({ webview: { onDidReceiveMessage: subscription, postMessage: (message: { state: ManagementState }) => panelStates.push(message.state) },
        onDidChangeViewState: subscription, onDidDispose: subscription } as unknown as import('vscode').WebviewPanel);
    const receive = (message: NonNullable<ReturnType<typeof parseManagementMessage>>) =>
        (controller as unknown as { receive: (value: typeof message) => Promise<void> }).receive(message);
    const checked = () => panelStates.at(-1)?.workspaceChoices.filter(choice => choice.selected).map(choice => choice.id);
    await scope.readSearchScope();
    await scope.applySearchScope({ index_ids: [indexA, indexB], project_ids: [set] }, reviewed);
    await receive({ type: 'screen', screen: 'workspace' });
    assert.deepEqual(checked(), [indexA, indexB, set]);

    const beforeDialog = structuredClone(grants);
    await receive({ type: 'open-folder' });
    assert.deepEqual(commands, [['vscode.openFolder', offered, { forceNewWindow: true }]]);
    assert.deepEqual(checked(), [indexA, indexB, set]);
    assert.deepEqual(grants, beforeDialog);
    pickFolder = false;
    await receive({ type: 'open-folder' });
    assert.equal(commands.length, 1);

    await receive({ type: 'workspace', indexIds: [indexA], projectIds: [set], reviewed });
    assert.deepEqual(checked(), [indexA, set]);
    const applied = panelStates.at(-1)?.observations.at(-1);
    assert.equal(applied?.operation, 'window.scope.apply');
    assert.deepEqual((applied?.output as { binding: unknown }).binding, scope.retryScope());
    assert.deepEqual(grants.at(-1), { namespace, expected_catalog_revision: 5, index_ids: [indexA], project_ids: [set] });
    await receive({ type: 'workspace', indexIds: [indexB], projectIds: [set], reviewed: { namespace, revision: 4 } });
    assert.equal(panelStates.at(-1)?.observations.at(-1)?.ok, false);
    assert.deepEqual(checked(), [indexA, set]);

    await receive({ type: 'workspace', indexIds: [], projectIds: [], reviewed });
    assert.equal(grants.at(-1), null);
    assert.deepEqual(checked(), []);
    await scope.applySearchScope({ index_ids: [indexB], project_ids: [set] }, reviewed);
    assert.deepEqual(checked(), [indexB, set]);
    await scope.clearSearchScope();
    assert.deepEqual(checked(), []);

    service = 'stopped';
    copilot = 'service_not_ready';
    await receive({ type: 'screen', screen: 'agents' });
    assert.equal(panelStates.at(-1)?.copilotRegistration?.state, 'service_not_ready');
    await receive({ type: 'setup-action', action: 'start-service' });
    assert.deepEqual(commands.slice(1), [['airk.serviceStart']]);
    assert.equal(panelStates.at(-1)?.screen, 'agents');
    assert.equal(panelStates.at(-1)?.copilotRegistration?.state, 'ready');
    controller.dispose();
});

test('package contributes the Workbench launcher and commands for the Management and Help editor panels', () => {
    const manifest = JSON.parse(readFileSync(path.resolve(__dirname, '../../package.json'), 'utf8'));
    assert.deepEqual(manifest.files.filter((name: string) => name.startsWith('out/management/')), [
        'out/management/catalog.js', 'out/management/index.js', 'out/management/panel.js', 'out/management/contracts.js',
        'out/management/native.js', 'out/management/helpPanel.js', 'out/management/webview.js', 'out/management/serviceWebview.js',
        'out/management/serviceRequestPage.js', 'out/management/impact/impact.js',
        'out/management/impact/resultData.js', 'out/management/impact/resultPanel.js']);
    assert.deepEqual(manifest.contributes.views, { airk: [{ id: 'airk.workbenchLauncher', name: 'AIRK Workbench' }] });
    const commands = manifest.contributes.commands.map(({ command }: { command: string }) => command);
    for (const command of ['airk.workbench2.open', 'airk.management2.open', 'airk.management2.help', 'airk.feedback']) {
        assert.ok(commands.includes(command), command);
    }
    assert.ok(manifest.files.includes('out/workbench/panel.js'));
    assert.ok(manifest.files.includes('out/*.js'));
    assert.match(readFileSync(path.resolve(__dirname, '../resultPanelWebview.js'), 'utf8'), /Includes Preact/);
    assert.equal(typeof require('../errorCatalog').presentError, 'function');
    assert.match(readFileSync(path.resolve(__dirname, '../workbenchHelpWebview.js'), 'utf8'), /Includes Preact/);
});
