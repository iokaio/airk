// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import Module, { createRequire } from 'node:module';
import { after, before, test } from 'node:test';
import { browserAvailable, browserHarness } from '../../../ui/test/browserHarness.mjs';

const require = createRequire(new URL('../../package.json', import.meta.url));
const original = Module._load;
const commands = {};
const eventSubscription = () => ({ dispose() {} });
const vscode = { Uri: { joinPath: (_, ...parts) => parts.at(-1) }, commands, window: {},
    workspace: { isTrusted: true, workspaceFolders: [], onDidChangeConfiguration: eventSubscription, getConfiguration: () => ({ inspect: () => undefined }) },
    Disposable: { from: (...items) => ({ dispose: () => items.forEach(item => item.dispose()) }) } };
Module._load = function (name, ...args) {
    if (name === 'vscode') return vscode;
    return original.call(this, name, ...args);
};
let workbenchHtml, compactHtml, managementHtml, workbenchHelpHtml, renderSidebar, initialState, ManagementController;
try {
    ({ workbenchHtml } = require('./out/workbench/webview.js'));
    ({ workbenchHtml: compactHtml } = require('./out/workbenchView.js'));
    ({ managementHtml } = require('./out/management/webview.js'));
    ({ ManagementController } = require('./out/management/panel.js'));
    ({ workbenchHelpHtml } = require('./out/management/helpPanel.js'));
    ({ renderSidebar } = require('./out/explorerSidebar.js'));
    ({ initialState } = require('./out/workbench/model.js'));
} finally { Module._load = original; }

const nonce = 'appearance-fixture';
const asset = name => readFileSync(new URL('../../out/' + name, import.meta.url), 'utf8');
const withScript = (html, name) => html.replace(' src="' + name + '"></script>', () => '>' + asset(name) + '</script>');
const compact = () => withScript(compactHtml({ asWebviewUri: value => value, cspSource: 'vscode-resource:' }, {}, nonce)
    .replace('<link rel="stylesheet" href="workbenchWebview.css">', () => '<style nonce="' + nonce + '">' + asset('workbenchWebview.css') + '</style>'), 'workbenchWebview.js');
const management = () => managementHtml(nonce);
const rows = [
    ['Workbench editor', () => workbenchHtml(nonce)],
    ['Compact Workbench', compact],
    ['Activity-bar dashboard', () => renderSidebar(undefined, 0, nonce, true)],
    ['Management view and editor', management],
    ['Workbench Help', () => withScript(workbenchHelpHtml(nonce, 'workbenchHelpWebview.js'), 'workbenchHelpWebview.js')],
];

let browser;
before(async () => { if (browserAvailable) browser = await browserHarness(); });
after(async () => { await browser?.close(); });
const switchControl = 'document.querySelector(".airk-view-header button")';
const emit = data => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify(data) + '}));true');

async function load(render) {
    await browser.call('Page.navigate', { url: 'about:blank' });
    const stub = 'window.posts=[];window.acquireVsCodeApi=()=>({postMessage:message=>posts.push(message)});';
    const script = '<script nonce="' + nonce + '">';
    const theme = '<style nonce="' + nonce + '">body{--vscode-editor-background:#112233;--vscode-foreground:#fedcba;--vscode-editorWidget-background:#223344;--vscode-sideBar-background:#345678;--vscode-panel-border:#465768;--vscode-contrastBorder:#abcd12;--vscode-focusBorder:#adefab;--vscode-button-background:#aabbcc;--vscode-button-foreground:#112233;--vscode-font-family:Arial,sans-serif;--vscode-editor-font-family:monospace;--vscode-font-size:13px}</style>';
    const html = render().replace('</head>', theme + '</head>').replace(script, script + stub);
    const { frameTree } = await browser.call('Page.getFrameTree');
    await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id, html });
    await browser.observed('window.posts?.some(message => message?.type === "appearance.ready")');
}

for (const [name, render] of rows) {
    test(name + ' changes both directions in its existing document and keeps both high-contrast palettes', { skip: !browserAvailable }, async () => {
        await load(render);
        if (name === 'Workbench editor') await emit({ type: 'state', state: initialState() });
        const managementView = name === 'Management view and editor';
        if (managementView) await emit({ type: 'state', state: { screen: 'indexes',
            ready: { trusted: true, nativeEnabled: true, service: 'ready' }, busy: false,
            observations: [], workspaceChoices: [], workspaceFolders: [] } });
        const inactiveRail = 'getComputedStyle([...document.querySelectorAll("#navigation button")].find(button=>button.textContent==="Jobs and logs")).backgroundColor';
        assert.equal(await browser.evaluate(switchControl + '.textContent.trim()'), 'Themed');
        assert.equal(await browser.evaluate(switchControl + '.disabled'), true);
        await emit({ type: 'appearance.state', mode: 'airk' });
        const inspect = () => browser.evaluate('({background:getComputedStyle(document.body).backgroundColor,foreground:getComputedStyle(document.body).color,pressed:' + switchControl + '.getAttribute("aria-pressed")})');
        assert.deepEqual(await inspect(), { background: 'rgb(242, 244, 248)', foreground: 'rgb(32, 43, 61)', pressed: 'true' });
        if (managementView) assert.equal(await browser.evaluate(inactiveRail), 'rgba(0, 0, 0, 0)');
        await browser.evaluate('window.originalHeader=' + switchControl + '; originalHeader.click(); true');
        assert.deepEqual(await browser.evaluate('posts.findLast(message=>message?.type==="appearance.set")'), { type: 'appearance.set', mode: 'vscode' });
        await emit({ type: 'appearance.state', mode: 'vscode' });
        assert.deepEqual(await inspect(), { background: 'rgb(17, 34, 51)', foreground: 'rgb(254, 220, 186)', pressed: 'false' });
        if (managementView) assert.equal(await browser.evaluate(inactiveRail), 'rgba(0, 0, 0, 0)');
        await browser.evaluate('originalHeader.click(); true');
        assert.deepEqual(await browser.evaluate('posts.findLast(message=>message?.type==="appearance.set")'), { type: 'appearance.set', mode: 'airk' });
        for (const theme of ['vscode-high-contrast', 'vscode-high-contrast-light']) {
            await browser.evaluate('document.body.className += " ' + theme + '"; true');
            await emit({ type: 'appearance.state', mode: 'airk' });
            assert.deepEqual(await inspect(), { background: 'rgb(17, 34, 51)', foreground: 'rgb(254, 220, 186)', pressed: 'true' });
            await emit({ type: 'appearance.state', mode: 'vscode' });
            assert.deepEqual(await inspect(), { background: 'rgb(17, 34, 51)', foreground: 'rgb(254, 220, 186)', pressed: 'false' });
            await browser.evaluate('document.body.classList.remove("' + theme + '"); true');
        }
        await emit({ type: 'appearance.state', mode: 'airk' });
        assert.equal(await browser.evaluate('originalHeader===' + switchControl + ' && originalHeader.isConnected'), true);
        assert.deepEqual(await inspect(), { background: 'rgb(242, 244, 248)', foreground: 'rgb(32, 43, 61)', pressed: 'true' });
    });
}

test('Management export menu preserves all eight exact complete and selected actions', { skip: !browserAvailable }, async () => {
    await load(management);
    const observation = { id: 'payout-fixture', operation: 'service.health', ok: true, input: { health: {} }, output: { field_added_later: ['keep'] },
        screen: 'service', httpStatus: null, capturedAt: '2026-12-08T00:00:00Z', signals: { readiness: [], coverage: [], continuation: [], truncated: false } };
    await emit({ type: 'state', state: { screen: 'service', ready: { trusted: true, nativeEnabled: true, service: 'ready' }, busy: false,
        workspaceChoices: [], workspaceFolders: [], observations: [observation] } });
    const actions = [
        ['Copy complete JSON', { type: 'copy', selected: [] }],
        ['Save complete JSON', { type: 'save', selected: [] }],
        ['Copy selected JSON', { type: 'copy', selected: ['payout-fixture'] }],
        ['Save selected JSON', { type: 'save', selected: ['payout-fixture'] }],
        ['Copy complete Markdown', { type: 'copy', selected: [], format: 'markdown' }],
        ['Save complete Markdown', { type: 'save', selected: [], format: 'markdown' }],
        ['Copy selected Markdown', { type: 'copy', selected: ['payout-fixture'], format: 'markdown' }],
        ['Save selected Markdown', { type: 'save', selected: ['payout-fixture'], format: 'markdown' }],
    ];
    const menu = 'document.querySelector(".airk-export")';
    assert.equal(await browser.evaluate(menu + '.querySelector("summary").textContent'), 'Copy or save…');
    assert.deepEqual(await browser.evaluate('[...' + menu + '.querySelectorAll("button")].map(item => item.textContent)'), actions.map(([label]) => label));
    const click = label => browser.evaluate('{ const menu=' + menu + '; menu.open=true; [...menu.querySelectorAll("button")].find(item=>item.textContent===' + JSON.stringify(label) + ').click(); true; }');
    await click('Copy selected JSON');
    assert.equal(await browser.evaluate('posts.some(message=>message?.type==="copy")'), false);
    await browser.evaluate('document.querySelector("input[data-observation]").click();true');
    for (const [label, payload] of actions) {
        await click(label);
        assert.deepEqual(await browser.evaluate('posts.at(-1)'), payload);
        assert.equal(await browser.evaluate(menu + '.open'), false);
    }
});


test('Management Start displays busy, then the canonical status and the result without manual Refresh', { skip: !browserAvailable }, async () => {
    await load(management);
    const changes = new EventTarget();
    let latest, receive, service = 'stopped', start;
    const reads = [];
    commands.executeCommand = (id) => {
        assert.equal(id, 'airk.serviceStart');
        start = Promise.withResolvers();
        return start.promise;
    };
    const controller = new ManagementController({ subscriptions: [] }, {
        windowScope: { onDidChange: eventSubscription },
    }, {
        get state() { return { kind: service }; },
        session: {},
        oneShotJson: async argv => {
            assert.deepEqual(argv, ['service', 'status']);
            reads.push(service);
            return { schema: 1, service: { state: service === 'ready' ? 'running' : 'not_running' } };
        },
    }, async () => {});
    controller.resolveWebviewView({ visible: true, onDidChangeVisibility: eventSubscription, onDidDispose: eventSubscription,
        webview: { onDidReceiveMessage: callback => { receive = callback; return eventSubscription(); },
            postMessage: async message => {
                if (message.type === 'state') { latest = message.state; changes.dispatchEvent(new Event('state')); }
                return true;
            } } });
    const next = (action, condition) => new Promise((resolve, reject) => {
        const timer = setTimeout(() => { changes.removeEventListener('state', observe); reject(Error('Management state deadline')); }, 3000);
        function observe() {
            if (!condition(latest)) return;
            clearTimeout(timer);
            changes.removeEventListener('state', observe);
            resolve(latest);
        }
        changes.addEventListener('state', observe);
        action();
    });
    const button = label => '[...document.querySelectorAll("#controls button")].find(node=>node.textContent===' + JSON.stringify(label) + ')';
    const click = label => browser.evaluate(button(label) + '.click(); posts.at(-1)');
    const read = data => emit({ type: 'state', state: data });
    try {
        await read(await next(() => receive({ type: 'screen', screen: 'service' }),
            state => state.screen === 'service' && !state.busy && state.observations.length > 0));
        assert.match(await browser.evaluate('document.querySelector("#readiness").textContent'), /Service: stopped/);
        const first = await click('Start AIRK Service');
        assert.deepEqual(first, { type: 'service-command' });
        await read(await next(() => receive(first), state => state.lifecycle?.phase === 'pending'));
        assert.equal(await browser.evaluate(button('Starting AIRK…') + '.getAttribute("aria-busy")'), 'true');
        service = 'ready';
        await read(await next(() => start.resolve(), state => state.lifecycle?.phase === 'done' && !state.busy));
        assert.deepEqual(reads, ['stopped', 'ready']);
        assert.match(await browser.evaluate('document.querySelector("#readiness").textContent'), /Service: running/);
        assert.match(await browser.evaluate('document.querySelector("#lifecycle-outcome").textContent'), /Start AIRK Service accepted/);
        const second = await click('Start AIRK Service');
        await read(await next(() => receive(second), state => state.lifecycle?.phase === 'pending'));
        await read(await next(() => start.reject(Object.assign(Error('A lifecycle request is already in progress.'), {
            code: 'lifecycle_request_in_progress', retryable: true,
        })), state => state.lifecycle?.phase === 'done' && !state.busy));
        assert.deepEqual(reads, ['stopped', 'ready', 'ready']);
        assert.equal(await browser.evaluate('document.querySelector("#lifecycle-outcome").getAttribute("role")'), 'alert');
        assert.match(await browser.evaluate('document.querySelector("#lifecycle-outcome").textContent'), /lifecycle_request_in_progress/);
    } finally { controller.dispose(); }
});


async function lifecycleFixture(t, action, { preparationOnly = false } = {}) {
    await load(management);
    const original = '11'.repeat(16), replacement = '22'.repeat(16), handle = '33'.repeat(16), id = '44'.repeat(32);
    const operation = 'service.' + action;
    const requests = [], statusReads = [], reviews = [];
    const signals = new EventTarget();
    const stateListeners = new Set();
    let receive, latest, identity = { serviceInstance: original }, service = 'ready', checkCount = 0, polls = 0, applied = false;
    let approve = true;
    const reply = (op, result, request) => ({ httpStatus: 200,
        body: JSON.stringify({ schema: 'airk-admin/1', ok: true, operation: op, result, ...(request ? { request } : {}) }) });
    const preparation = { preparation: handle, receipt_operation: null };
    const receipt = { status: 'lifecycle_accepted', service_instance: original, process_id: 4242,
        record: { id, request: { action, expected_instance: original, runtime: '55'.repeat(32), manager: false }, phase: 'draining' } };
    const health = () => ({ observation: { instance: identity.serviceInstance } });
    const canonicalState = () => ({ kind: service, ...(service === 'ready' ? { health: health() } : {}) });
    vscode.window.showWarningMessage = async (question, options, choice) => {
        reviews.push({ question, review: JSON.parse(options.detail), modal: options.modal });
        return approve ? choice : undefined;
    };
    const errors = [];
    vscode.window.showErrorMessage = message => errors.push(message);
    commands.executeCommand = async command => {
        assert.equal(command, 'airk.serviceStart');
        assert.equal(service, 'stopped');
        identity = { serviceInstance: replacement };
        service = 'ready';
    };
    const controller = new ManagementController({ subscriptions: [] }, { windowScope: { onDidChange: eventSubscription } }, {
        get state() { return canonicalState(); },
        check: async () => { checkCount++; return canonicalState(); },
        onDidChangeState: listen => { stateListeners.add(listen); return { dispose: () => stateListeners.delete(listen) }; },
        noteReadInterruption: () => { polls++; signals.dispatchEvent(new Event('observed')); },
        session: {
            hello: true,
            captureAdmin: () => identity,
            adminCurrent: candidate => candidate === identity && service === 'ready',
            adminClose: async () => {},
            adminCall: async (owner, op, body) => {
                assert.equal(owner, identity);
                if (op === 'service.health') return reply(op, health());
                if (op !== 'service.stop' && op !== 'service.restart') return reply(op, {});
                requests.push({ operation: op, body });
                assert.equal(op, operation);
                if (body.lifecycle) {
                    assert.deepEqual(body, { lifecycle: { action } });
                    return reply(op, preparation);
                }
                if (body.recover) {
                    assert.deepEqual(body, { recover: handle });
                    return reply(op, preparation);
                }
                assert.deepEqual(body, { prepared: handle });
                assert.ok(approve && reviews.length > 0);
                if (preparationOnly) return reply(op, preparation);
                assert.equal(applied, false);
                applied = true;
                return reply(op, receipt, { nonce: '66'.repeat(16), state: 'accepted' });
            },
        },
        oneShotJson: async argv => {
            assert.deepEqual(argv, ['service', 'status']);
            const status = service === 'ready' ? { state: 'running', health: health() } : { state: 'not_running' };
            statusReads.push(status);
            return { schema: 'airkctl-service-status/1', service: status };
        },
    }, async () => {});
    t.after(() => controller.dispose());
    controller.resolveWebviewView({ visible: true, onDidChangeVisibility: eventSubscription, onDidDispose: eventSubscription,
        webview: { onDidReceiveMessage: callback => { receive = callback; return eventSubscription(); },
            postMessage: async message => {
                if (message.type === 'state') { latest = message.state; signals.dispatchEvent(new Event('state')); }
                return true;
            } } });
    const settle = (condition, dispatch) => new Promise((resolve, reject) => {
        const timeout = setTimeout(() => { cleanup(); reject(Error('Lifecycle fixture observation deadline')); }, 3000);
        function cleanup() { clearTimeout(timeout); signals.removeEventListener('state', observe); signals.removeEventListener('observed', observe); }
        function observe() { if (condition(latest)) { cleanup(); resolve(latest); } }
        signals.addEventListener('state', observe);
        signals.addEventListener('observed', observe);
        if (dispatch) dispatch();
        else observe();
    });
    const render = state => emit({ type: 'state', state });
    const renderAfter = async (message, condition) => render(await settle(condition, () => receive(message)));
    const getButton = label => '[...document.querySelectorAll("#controls button")].find(node=>node.textContent===' + JSON.stringify(label) + ')';
    const click = label => browser.evaluate(getButton(label) + '.click(); posts.at(-1)');
    const outcome = () => browser.evaluate('document.querySelector("#lifecycle-outcome").textContent');
    await renderAfter({ type: 'screen', screen: 'service' }, state => !state.busy && state.observations.some(row => row.operation === 'service.health'));
    return { original, replacement, identity: () => identity.serviceInstance, handle, operation, requests, statusReads, reviews, errors,
        applied: () => applied, checkCount: () => checkCount, approve: value => { approve = value; },
        render, settle, renderAfter, click, outcome, receipt, polls: () => polls,
        drain() {
            assert.ok(applied && polls > 0);
            service = 'stopped';
            for (const listener of [...stateListeners]) listener(canonicalState());
        },
    };
}

for (const [action, label] of [['stop', 'Stop'], ['restart', 'Stop for restart']]) {
    test('editor ' + label + ' applies only the reviewed preparation and observes the original instance exit', { skip: !browserAvailable }, async t => {
        const f = await lifecycleFixture(t, action);
        let prepare;
        if (action === 'stop') {
            // Reproduce the installed failure through its exact native request form.
            prepare = await browser.evaluate(`{
                const select=document.querySelector('[aria-label="Native management operation"]');
                select.value='service.stop';
                document.querySelector('[aria-label="Complete native request body"]').value='{"lifecycle":{"action":"stop"}}';
                select.closest('details').open=true;
                select.closest('details').querySelector('button').click();
                posts.at(-1);
            }`);
        } else prepare = await f.click('Review ' + label);
        const initialRequest = { lifecycle: { action } };
        assert.deepEqual(prepare, { type: 'native', operation: f.operation, body: initialRequest });
        await f.renderAfter(prepare, state => state.lifecycle?.phase === 'review');
        assert.equal(f.identity(), f.original);
        assert.equal(f.applied(), false);
        assert.equal(f.checkCount(), 0);
        assert.equal(f.reviews.length, 0);
        assert.equal(await f.outcome(), '');
        assert.match(await browser.evaluate('document.querySelector("[aria-label=\\"Service lifecycle\\"]").textContent'), /Prepared for review/);
        const expectedReview = { service_instance: f.original, operation: f.operation,
            request: initialRequest, submit: { prepared: f.handle } };
        assert.deepEqual(JSON.parse(await browser.evaluate('document.querySelector("[aria-label=\\"Service lifecycle\\"] pre").textContent')), expectedReview);

        await f.renderAfter({ type: 'native', operation: action === 'stop' ? 'service.restart' : 'service.stop',
            body: { prepared: f.handle } }, state => state.lifecycle?.phase === 'review' && f.errors.length === 1);
        assert.equal(f.requests.length, 1);
        assert.equal(f.reviews.length, 0);
        const apply = await f.click('Apply reviewed action');
        assert.deepEqual(apply, { type: 'native', operation: f.operation, body: { prepared: f.handle } });
        f.approve(false);
        await f.renderAfter(apply, state => state.lifecycle?.phase === 'review' && f.reviews.length === 1);
        assert.equal(f.applied(), false);
        assert.equal(f.requests.length, 1);
        f.approve(true);
        await f.renderAfter(await f.click('Apply reviewed action'), state => state.lifecycle?.phase === 'done'
            && state.observations.some(row => row.output?.result?.status === 'lifecycle_accepted'));
        assert.deepEqual(f.reviews.at(-1), { question: 'Apply the reviewed ' + label + ' request?', review: expectedReview, modal: true });
        assert.equal(await f.outcome(), label + ' accepted.');
        assert.equal(f.applied(), true);
        assert.deepEqual(f.requests.map(entry => entry.body), [initialRequest, { prepared: f.handle }]);

        await f.settle(() => f.polls() > 0);
        await f.render(await f.settle(state => !state.busy && state.ready.service === 'stopped'
            && state.observations.some(row => row.output?.service?.state === 'not_running'), () => f.drain()));
        assert.match(await browser.evaluate('document.querySelector("#readiness").textContent'), /Service: stopped/);
        const drain = f.statusReads.at(-1);
        assert.deepEqual(drain, { state: 'not_running' });
        if (action === 'restart') {
            // As in browser Admin, an explicit Start completes Stop for restart.
            await f.renderAfter(await f.click('Start AIRK Service'), state => !state.busy
                && state.observations.some(row => row.output?.service?.health?.observation?.instance === f.replacement));
            assert.equal(f.identity(), f.replacement);
        }
    });
}

test('a preparation-shaped apply reply yields an unconfirmed result and recovers the original handle read-only', { skip: !browserAvailable }, async t => {
    const f = await lifecycleFixture(t, 'stop', { preparationOnly: true });
    await f.renderAfter(await f.click('Review Stop'), state => state.lifecycle?.phase === 'review');
    await f.renderAfter(await f.click('Apply reviewed action'), state => state.lifecycle?.phase === 'done');
    assert.match(await f.outcome(), /outcome unconfirmed/);
    assert.equal(f.applied(), false);
    assert.equal(f.identity(), f.original);
    const submit = f.requests[1];
    assert.deepEqual(submit.body, { prepared: f.handle });
    const recover = await f.click('Read original lifecycle receipt');
    assert.deepEqual(recover, { type: 'native', operation: f.operation, body: { recover: f.handle } });
    await f.renderAfter(recover, state => state.lifecycle?.phase === 'review');
    assert.deepEqual(f.requests.map(entry => entry.body), [{ lifecycle: { action: 'stop' } }, { prepared: f.handle }, { recover: f.handle }]);
    assert.equal(await f.outcome(), '');
    assert.equal(f.applied(), false);
});
