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
const vscode = { Uri: { joinPath: (_, ...parts) => parts.at(-1) }, commands,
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
