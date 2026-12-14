// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import fixturePath from 'node:path';
import { PassThrough } from 'node:stream';
import { readFileSync } from 'node:fs';
import Module, { createRequire } from 'node:module';
import { after, before, test } from 'node:test';
import { browserAvailable, browserSkip, browserHarness } from '../../../ui/test/browserHarness.mjs';
import { person } from '../../../admin/test/person.mjs';

const require = createRequire(new URL('../../package.json', import.meta.url));
const original = Module._load;
const commands = {};
const eventSubscription = () => ({ dispose() {} });
const vscode = { Uri: { joinPath: (_, ...parts) => parts.at(-1) }, commands, window: {},
    workspace: { isTrusted: true, workspaceFolders: [], onDidChangeConfiguration: eventSubscription, getConfiguration: () => ({ inspect: () => undefined, get: () => undefined }) },
    Disposable: { from: (...items) => ({ dispose: () => items.forEach(item => item.dispose()) }) } };
Module._load = function (name, ...args) {
    if (name === 'vscode') return vscode;
    return original.call(this, name, ...args);
};
let workbenchHtml, managementHtml, workbenchHelpHtml, initialState, ManagementController;
try {
    ({ workbenchHtml } = require('./out/workbench/webview.js'));
    ({ managementHtml } = require('./out/management/webview.js'));
    ({ ManagementController } = require('./out/management/panel.js'));
    ({ workbenchHelpHtml } = require('./out/management/helpPanel.js'));
    ({ initialState } = require('./out/workbench/model.js'));
} finally { Module._load = original; }

const { AirkctlSession, FrameReader } = require('./out/airkctl/session.js');
const nonce = 'appearance-fixture';
const asset = name => readFileSync(new URL('../../out/' + name, import.meta.url), 'utf8');
const withScript = (html, name) => html.replace(' src="' + name + '"></script>', () => '>' + asset(name) + '</script>');
const management = mode => managementHtml(nonce, mode);
const rows = [
    ['Workbench editor', 'AIRK Workbench', mode => workbenchHtml(nonce, mode)],
    ['Management view and editor', 'AIRK Management', management],
    ['Help', 'AIRK Help', mode => withScript(workbenchHelpHtml(nonce, 'workbenchHelpWebview.js', mode), 'workbenchHelpWebview.js')],
];

let browser;
before(async () => { if (browserAvailable) browser = await browserHarness(); });
after(async () => { await browser?.close(); });
const switchControl = 'document.querySelector(".wk-title-bar .airk-appearance-toggle")';
const emit = data => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify(data) + '}));true');

async function load(render, setup = '') {
    await browser.call('Page.navigate', { url: 'about:blank' });
    const stub = 'window.posts=[];window.acquireVsCodeApi=()=>({postMessage:message=>posts.push(message)});';
    const script = '<script nonce="' + nonce + '">';
    const theme = '<style nonce="' + nonce + '">body{--vscode-editor-background:#112233;--vscode-titleBar-activeBackground:#213243;--vscode-titleBar-activeForeground:#e1d2c3;--vscode-foreground:#fedcba;--vscode-editorWidget-background:#223344;--vscode-sideBar-background:#345678;--vscode-panel-border:#465768;--vscode-contrastBorder:#abcd12;--vscode-focusBorder:#adefab;--vscode-button-background:#aabbcc;--vscode-button-foreground:#112233;--vscode-font-family:Arial,sans-serif;--vscode-editor-font-family:monospace;--vscode-font-size:13px}</style>';
    const html = render().replace('</head>', theme + '</head>').replace(script, script + stub + setup);
    const { frameTree } = await browser.call('Page.getFrameTree');
    await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id, html });
    await browser.observed('window.posts?.some(message => message?.type === "appearance.ready")');
}

for (const [name, title, render] of rows) {
    test(name + ' starts in saved Light before the first host reply', { skip: browserSkip }, async () => {
        assert.match(render('light'), /<body[^>]*data-airk-appearance="light"/);
        assert.match(render('light'), /role="switch" aria-label="Dark appearance" aria-checked="false"/);
        await load(() => render('light'));
        assert.deepEqual(await browser.evaluate(`({
            mode: document.body.dataset.airkAppearance,
            checked: document.querySelector('.airk-appearance-toggle').getAttribute('aria-checked'),
            background: getComputedStyle(document.body).backgroundColor,
        })`), { mode: 'light', checked: 'false', background: 'rgb(242, 244, 248)' });
    });

    test(name + ' applies both AIRK palettes live, then restores the saved mode after high contrast', { skip: browserSkip }, async () => {
        await load(render);
        if (name === 'Workbench editor') await emit({ type: 'state', state: initialState() });
        const managementView = name === 'Management view and editor';
        if (managementView) await emit({ type: 'state', state: { screen: 'indexes',
            ready: { trusted: true, nativeEnabled: true, service: 'ready' }, busy: false,
            observations: [], workspaceChoices: [], workspaceFolders: [] } });
        assert.deepEqual(await browser.evaluate(`({
            title: document.querySelector('.wk-title-bar .wk-brand').textContent,
            logo: document.querySelector('.wk-title-bar .wk-brand i').getAttribute('aria-hidden'),
            rails: document.querySelectorAll('.wk-rail .wk-brand').length,
            bars: document.querySelectorAll('.wk-title-bar').length,
        })`), { title, logo: 'true', rails: 0, bars: 1 });
        const inspect = () => browser.evaluate(`({
            mode: document.body.dataset.airkAppearance,
            checked: document.querySelector('.airk-appearance-toggle').getAttribute('aria-checked'),
            enabled: !document.querySelector('.airk-appearance-toggle').disabled,
            background: getComputedStyle(document.body).backgroundColor,
            foreground: getComputedStyle(document.body).color,
        })`);
        const inspectTitleBar = () => browser.evaluate(`(() => {
            const bar = document.querySelector('.wk-title-bar');
            const { backgroundColor, color } = getComputedStyle(bar);
            const bounds = bar.getBoundingClientRect();
            const mark = bar.querySelector('.wk-brand').getBoundingClientRect();
            const choice = bar.querySelector('button[role="switch"]').getBoundingClientRect();
            return { backgroundColor, color, height: bounds.height, fillsWidth: bounds.width === document.documentElement.clientWidth,
                inline: mark.right <= choice.left && choice.right <= bounds.right };
        })()`);
        const inactiveRail = 'getComputedStyle([...document.querySelectorAll("#navigation button")].find(button=>button.textContent==="Jobs and logs")).backgroundColor';
        const dark = { mode: 'dark', checked: 'true', enabled: true, background: 'rgb(23, 34, 52)', foreground: 'rgb(237, 241, 250)' };
        const light = { mode: 'light', checked: 'false', enabled: true, background: 'rgb(242, 244, 248)', foreground: 'rgb(32, 43, 61)' };
        const darkTitle = { backgroundColor: 'rgb(17, 26, 40)', color: 'rgb(255, 255, 255)', height: 42, fillsWidth: true, inline: true };
        assert.deepEqual(await inspect(), { ...dark, enabled: false });
        assert.deepEqual(await browser.evaluate(`[...document.querySelectorAll(".wk-title-bar [role=switch]")]
            .map(node => [node.textContent, node.getAttribute("aria-label")])`), [['Dark', 'Dark appearance']]);
        await emit({ type: 'appearance.state', mode: 'dark' });
        assert.deepEqual(await inspect(), dark);
        assert.deepEqual(await inspectTitleBar(), darkTitle);
        if (managementView) assert.equal(await browser.evaluate(inactiveRail), 'rgba(0, 0, 0, 0)');

        await browser.evaluate('window.originalHeader=' + switchControl + '; document.body.tabIndex = -1; document.body.focus(); true');
        await browser.call('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
        await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
        assert.equal(await browser.evaluate('document.activeElement === originalHeader'), true);
        assert.equal(await browser.evaluate('getComputedStyle(originalHeader).outlineStyle'), 'solid');
        await browser.call('Input.dispatchKeyEvent', { type: 'keyDown', key: ' ', code: 'Space', windowsVirtualKeyCode: 32 });
        await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: ' ', code: 'Space', windowsVirtualKeyCode: 32 });
        await browser.observed('posts.some(message=>message?.type==="appearance.set" && message.mode==="light")');
        assert.equal(await browser.evaluate('originalHeader.getAttribute("aria-busy")'), 'true');
        await browser.evaluate('originalHeader.click(); true');
        assert.equal(await browser.evaluate('posts.filter(message=>message?.type==="appearance.set").length'), 1);
        await emit({ type: 'appearance.state', mode: 'light' });
        assert.deepEqual(await inspect(), light);
        assert.deepEqual(await inspectTitleBar(), { ...darkTitle, backgroundColor: 'rgb(24, 39, 58)' });
        await browser.evaluate('originalHeader.focus(); true');
        assert.equal(await browser.evaluate('document.activeElement === originalHeader'), true);
        await browser.call('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', text: '\r', windowsVirtualKeyCode: 13 });
        await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
        assert.deepEqual(await browser.evaluate('posts.findLast(message=>message?.type==="appearance.set")'), { type: 'appearance.set', mode: 'dark' });
        if (managementView) assert.equal(await browser.evaluate(inactiveRail), 'rgba(0, 0, 0, 0)');

        for (const theme of ['vscode-high-contrast', 'vscode-high-contrast-light']) {
            await browser.evaluate('document.body.classList.add("' + theme + '"); true');
            await emit({ type: 'appearance.state', mode: 'light' });
            await browser.observed('originalHeader.disabled && !originalHeader.parentElement.querySelector(".airk-high-contrast-label").hidden');
            assert.deepEqual(await inspect(), { ...light, enabled: false, background: 'rgb(17, 34, 51)', foreground: 'rgb(254, 220, 186)' });
            assert.equal((await inspectTitleBar()).backgroundColor, 'rgb(33, 50, 67)');
            assert.equal(await browser.evaluate('originalHeader.getAttribute("aria-describedby")'), 'airk-high-contrast-note');
            assert.equal(await browser.evaluate('originalHeader.parentElement.querySelector(".airk-high-contrast-label").innerText'), 'High contrast from VS Code');
            await browser.evaluate('document.body.classList.remove("' + theme + '"); true');
            await browser.observed('!originalHeader.disabled');
            assert.deepEqual(await inspect(), light);
        }
        assert.equal(await browser.evaluate('originalHeader===' + switchControl + ' && originalHeader.isConnected'), true);
        await browser.call('Emulation.setDeviceMetricsOverride', { width: 320, height: 720, deviceScaleFactor: 1, mobile: false });
        try {
            assert.deepEqual(await inspectTitleBar(), { ...darkTitle, backgroundColor: 'rgb(24, 39, 58)' });
            await emit({ type: 'appearance.state', mode: 'dark' });
            assert.deepEqual(await inspectTitleBar(), darkTitle);
        } finally {
            await browser.call('Emulation.clearDeviceMetricsOverride');
        }
        assert.deepEqual(await inspect(), dark);
    });
}

test('Workbench offers a retry when the host does not answer its initial read', { skip: browserSkip }, async () => {
    await load(() => workbenchHtml(nonce, 'dark'), `
        const normalTimer = window.setTimeout;
        const normalClear = window.clearTimeout;
        const deadlines = window.workbenchDeadlines = new Map();
        let id = 0;
        window.setTimeout = (callback, delay, ...args) => {
            if (delay !== 15_000) return normalTimer(callback, delay, ...args);
            deadlines.set(--id, callback);
            return id;
        };
        window.clearTimeout = handle => {
            if (!deadlines.delete(handle)) normalClear(handle);
        };
        window.expireWorkbenchDeadline = () => {
            const [handle, callback] = deadlines.entries().next().value;
            deadlines.delete(handle);
            callback();
        };
    `);
    const user = person(browser);
    const shell = 'document.querySelector("#editorShell")';
    const readyPosts = 'posts.filter(message => message.type === "ready")';
    const retry = '[...document.querySelectorAll("#editorShell button")].find(button => button.textContent.trim() === "Try again")';
    await user.see(shell + '.innerText.includes("Connecting to the Workbench…") && ' + readyPosts + '.length === 1');
    await user.see('workbenchDeadlines.size === 1');
    await browser.evaluate('expireWorkbenchDeadline()');
    await user.see(retry + '?.checkVisibility() && ' + retry + '?.disabled === false');
    await user.see(shell + '.innerText.includes("AIRK Workbench did not respond.")');
    assert.equal(await browser.evaluate(shell + '.innerText.includes("Connecting to the Workbench…")'), false);
    await user.press(retry);
    await user.see(readyPosts + '.length === 2 && ' + shell + '.innerText.includes("Connecting to the Workbench…")');
    await user.see('workbenchDeadlines.size === 1');
    await emit({ type: 'state', state: initialState() });
    await user.see('workbenchDeadlines.size === 0 && !(' + retry + ') && !' + shell + '.innerText.includes("Connecting to the Workbench…")');
});

test('Management export menu preserves all eight exact complete and selected actions', { skip: browserSkip }, async () => {
    await load(management);
    const observation = { id: 'payout-fixture', operation: 'service.health', ok: true, input: { health: {} }, output: { field_added_later: ['keep'] },
        screen: 'service', httpStatus: null, capturedAt: '2026-12-08T00:00:00Z', signals: { readiness: [], coverage: [], continuation: [], truncated: false } };
    await emit({ type: 'state', state: { screen: 'service', ready: { trusted: true, nativeEnabled: true, service: 'ready' }, busy: false,
        workspaceChoices: [], workspaceFolders: [], observations: [observation] } });
    const actions = [
        { type: 'copy', selected: [], format: 'json' },
        { type: 'save', selected: [], format: 'json' },
        { type: 'copy', selected: ['payout-fixture'], format: 'json' },
        { type: 'save', selected: ['payout-fixture'], format: 'json' },
        { type: 'copy', selected: [], format: 'markdown' },
        { type: 'save', selected: [], format: 'markdown' },
        { type: 'copy', selected: ['payout-fixture'], format: 'markdown' },
        { type: 'save', selected: ['payout-fixture'], format: 'markdown' },
    ];
    const user = person(browser);
    const menu = 'document.getElementById("management-export")';
    const scope = menu + '.querySelector(\'select[aria-label="Export scope"]\')';
    const format = menu + '.querySelector(\'select[aria-label="Export format"]\')';
    const checkbox = menu + '.querySelector("#management-export-items input")';
    const selected = scope + '.querySelector(\'option[value="selected"]\')';
    await user.open(menu);
    assert.equal(await browser.evaluate(menu + '.querySelector("summary").textContent'), 'Export this page');
    assert.deepEqual(await browser.evaluate('[...' + menu + '.querySelectorAll("button")].map(item => item.textContent)'), ['Copy', 'Save']);
    assert.deepEqual(await browser.evaluate('[...' + scope + '.options].map(item => item.textContent)'), ['All', 'Selected']);
    await user.see(selected + '.disabled && ' + menu + '.innerText.includes("Tick one or more observations")');
    await user.check(checkbox);
    await user.choose(scope, 'selected');
    await user.check(checkbox, false);
    await user.see(scope + '.value === "selected" && ' + selected + '.disabled && '
        + '[...' + menu + '.querySelectorAll("button")].every(button => button.disabled)');
    assert.equal(await browser.evaluate('posts.some(message=>message?.type==="copy" || message?.type==="save")'), false);
    await user.check(checkbox);
    for (const payload of actions) {
        await user.open(menu);
        await user.choose(scope, payload.selected.length ? 'selected' : 'all');
        await user.choose(format, payload.format);
        const prior = await browser.evaluate('posts.length');
        await user.press(menu + '.querySelector(\'button[data-export="' + payload.type + '"]\')');
        await user.see('posts.length === ' + (prior + 1) + ' && !' + menu + '.open');
        assert.deepEqual(await browser.evaluate('posts.at(-1)'), payload);
    }
});

test('Focused index keeps navigation while checking and shows live vector progress, pause and refusal', { skip: browserSkip }, async () => {
    await load(management);
    const user = person(browser);
    const panel = 'document.getElementById("shared-management")';
    const check = '[...document.querySelectorAll("#shared-management button")].find(node => node.textContent.trim() === "Check index")';
    const seeText = text => user.see(panel + '.innerText.includes(' + JSON.stringify(text) + ')');
    const hasResume = '[...document.querySelectorAll("#shared-management button")].some(node => node.textContent.trim() === "Review resume")';
    const capturedAt = '2026-12-08T12:00:00Z';
    const state = { screen: 'indexes', focusedIndex: 'Coastal Atlas',
        ready: { trusted: true, nativeEnabled: true, service: 'ready' }, observations: [],
        workspaceChoices: [], workspaceFolders: [] };
    const show = (busy, observations = []) => emit({ type: 'state', state: { ...state, busy, observations } });
    const observe = (operation, output, ok = true) => ({ id: operation, operation, input: {}, output, ok,
        httpStatus: operation === 'indexes.progress' ? 200 : null, retryable: null, capturedAt,
        signals: { readiness: [], coverage: [], continuation: [], truncated: false } });
    const status = observe('airk_status', { isError: false, structuredContent: { index_state: 'available', files: 12 } });
    const working = {
        status: 'progress', project_paused: false, pending_job: null, queued_jobs: [],
        observation: { observed_unix_ms: 1796731200000, job: { kind: 'vectors', state: 'running', id: 'fixture-vector-job' },
            progress: { phase: 'embedding', elapsed_ms: 10000, last_advance_age_ms: 500, captured_files: 0, total_files: 0,
                completed_semantic_units: 224 } },
    };
    const progress = result => observe('indexes.progress',
        { schema: 'airk-admin/1', ok: true, operation: 'indexes.progress', result });
    await show(false);
    await user.press(check);
    await user.see('posts.at(-1)?.type === "refresh"');
    await show(true);
    await seeText('Checking index status…');
    await user.see('document.querySelector("#navigation button[aria-label=\'Back to Workbench\']")?.checkVisibility()');
    assert.equal(await browser.evaluate(hasResume), false);

    await show(false, [status, progress({ ...working, pending_job: {
        kind: 'vectors', state: 'running', id: 'fixture-pending-vector-job',
    }, observation: null })]);
    await seeText('Building vectors · started not yet reported · last activity not yet reported');
    assert.equal(await browser.evaluate(hasResume), false);
    await show(false, [status, progress(working)]);
    await seeText('Building vectors · started ');
    await seeText(' · last activity ');
    assert.doesNotMatch(await browser.evaluate(panel + '.innerText'), /0 of 0|0 captured|fixture-vector-job/);
    assert.equal(await browser.evaluate(hasResume), false);
    await show(false, [status, progress({ ...working, vector_counts: { vector_selected_files: 7, vector_completed_files: 3 } })]);
    await seeText('Vectors: 3 of 7 files');
    assert.doesNotMatch(await browser.evaluate(panel + '.innerText'), /Semantic units/);
    await user.open(panel + '.querySelector("details")');
    await seeText('Semantic units: 224');
    await user.press(panel + '.querySelector("details[open] summary")');
    await user.see('!' + panel + '.querySelector("details").open');
    assert.equal(await browser.evaluate(hasResume), false);
    const paused = progress({ ...working, observation: null, project_paused: true });
    await show(false, [status, paused]);
    await seeText('Paused');
    await user.see(hasResume);
    await show(false, [status, paused, observe('indexes.pause', { status: 'paused', project_paused: false })]);
    await seeText('Indexing resumed');
    assert.equal(await browser.evaluate(hasResume), false);
    await show(false, [observe('airk_status', {
        isError: true, structuredContent: { error: { code: 'registry_busy', retryable: true } },
    }, false)]);
    await seeText('AIRK is already handling other work.');
    await seeText('Wait for the current work to finish, then try again.');
    assert.doesNotMatch(await browser.evaluate(panel + '.innerText'), /registry_busy/);
    assert.equal(await browser.evaluate(hasResume), false);
});

const managementContent = 'document.getElementById("shared-management")';
const confirmForm = 'document.querySelector("#shared-management form.confirm")';
const managementButton = label => '[...document.querySelectorAll("#shared-management button")].find(node => node.textContent.trim() === ' + JSON.stringify(label) + ')';

function connectManagement(controller) {
    let latest, receive, parkedTest;
    let delivery = Promise.resolve();
    const replies = new Map();
    const held = [];
    const sent = [];
    controller.attach({ visible: true, onDidChangeViewState: eventSubscription, onDidDispose: eventSubscription,
        webview: { onDidReceiveMessage: callback => { receive = callback; return eventSubscription(); },
            postMessage: message => {
                if (message.type === 'state') latest = message.state;
                if (message.type === 'management.admin-result') replies.set(message.requestId, message.result);
                delivery = delivery.then(() => emit(message));
                return delivery;
            } } });
    function dispatch(message) {
        sent.push(message);
        receive(message);
    }
    async function pump() {
        await delivery;
        const posts = await browser.evaluate('posts.splice(0)');
        for (const message of posts) {
            if (message.type.startsWith('appearance.')) continue;
            if (parkedTest?.(message)) held.push(message);
            else dispatch(message);
        }
        await delivery;
    }
    async function wait(probe, label) {
        const deadline = Date.now() + 3000;
        while (Date.now() < deadline) {
            await pump();
            const value = await probe(latest);
            if (value) return value;
            await browser.evaluate('new Promise(resolve => requestAnimationFrame(() => resolve(true)))');
        }
        assert.fail('Management fixture deadline waiting for ' + label + ' in ' + JSON.stringify(latest?.observations.map(row => [row.operation, row.error])) + '\n' +
            await browser.evaluate(managementContent + '?.innerText'));
    }
    return {
        dispatch, pump, wait, sent, replies, held,
        park(test) { parkedTest = test; },
        release() { parkedTest = undefined; for (const message of held.splice(0)) dispatch(message); },
        get state() { return latest; },
        async shows(text) {
            await wait(() => browser.evaluate(managementContent + '?.innerText.includes(' + JSON.stringify(text) + ')'), text);
        },
        async click(label) {
            const button = managementButton(label);
            await wait(() => browser.evaluate('!!(' + button + ' && !(' + button + ').disabled)'), label);
            await browser.evaluate('(' + button + ').click(); true');
        },
        async reply(message) {
            dispatch(message);
            await wait(() => replies.has(message.requestId), message.requestId);
            return replies.get(message.requestId);
        },
        async fill(phrase) {
            await browser.evaluate('{ const input=' + confirmForm + '.querySelector("input"); input.value=' + JSON.stringify(phrase)
                + '; input.dispatchEvent(new Event("input",{bubbles:true})); true; }');
        },
        async details(result) {
            const expected = JSON.stringify(result);
            const match = '[...document.querySelectorAll("#shared-management details.airk-technical-details pre")]'
                + '.find(node => node.textContent.includes(' + JSON.stringify(expected) + '))';
            await wait(() => browser.evaluate('!!(' + match + ')'), 'retained technical response ' + result);
            assert.equal(await browser.evaluate('(' + match + ').closest("details").open'), false);
            return JSON.parse(await browser.evaluate('(' + match + ').textContent'));
        },
    };
}

function serviceReply(operation, result, request) {
    return { httpStatus: 200, body: JSON.stringify({ schema: 'airk-admin/1', ok: true, operation, result, ...(request ? { request } : {}) }) };
}

test('Management Overview waits for health and keeps the separate Help action usable', { skip: browserSkip }, async t => {
    await load(management);
    const identity = { serviceInstance: '32'.repeat(16) };
    const pendingHealth = Promise.withResolvers();
    t.after(() => pendingHealth.resolve());
    const calls = [];
    const opened = [];
    commands.executeCommand = id => { opened.push(id); };
    const controller = new ManagementController({ subscriptions: [] }, { windowScope: { onDidChange: eventSubscription } }, {
        state: { kind: 'ready', health: { instance: identity.serviceInstance } },
        onDidChangeState: eventSubscription,
        session: { hello: identity, alignAdminService() {}, captureAdmin: () => identity, adminCurrent: candidate => candidate === identity,
            async adminClose() {}, async adminCall(candidate, operation, payload) {
                assert.equal(candidate, identity);
                calls.push([operation, payload]);
                await pendingHealth.promise;
                return serviceReply(operation, { observation: { instance: identity.serviceInstance } });
            } },
    }, async () => {});
    t.after(() => controller.dispose());
    const f = connectManagement(controller);
    const user = person(browser, { between: f.pump });
    const nav = label => 'document.querySelector(' + JSON.stringify('#navigation button[aria-label="' + label + '"]') + ')';
    await user.see(nav('Overview') + '?.getAttribute("aria-current") === "page"');
    await user.press(nav('Overview'));
    await user.see(managementContent + '.innerText.includes("Checking AIRK Service…")');
    await user.press(nav('Help'));
    await f.pump();
    assert.deepEqual(opened, ['airk.management2.help']);
    assert.equal(f.state.screen, 'overview');
    assert.equal(f.state.busy, true);
    assert.deepEqual(calls, [['service.health', 'health']]);
    pendingHealth.resolve();
    await user.see(managementContent + '.innerText.includes("Setup checklist") && '
        + managementContent + '.innerText.includes("AIRK has not checked your indexes yet.") && !'
        + managementContent + '.innerText.includes("Checking AIRK Service…")');
    assert.equal(f.state.observations.length, 1);
    assert.deepEqual(f.state.observations[0].output,
        { schema: 'airk-admin/1', ok: true, operation: 'service.health', result: { observation: { instance: identity.serviceInstance } } });
});

test('Management keeps Agents visible and runs the current setup action', { skip: browserSkip }, async t => {
    for (const [gate, expected, command] of [
        ['untrusted', 'Trust this workspace so that AIRK can work in it.', 'workbench.trust.manage'],
        ['native disabled', 'Turn on native execution so that VS Code can use AIRK Service.', 'airk.enableNativeExecution'],
        ['missing', 'Install AIRK Service to index and search your folders.', 'airk.downloadService'],
        ['stopped', 'Start AIRK Service to search and manage your indexes.', 'airk.serviceStart'],
    ]) await t.test(gate, async step => {
        await load(management);
        const workspace = vscode.workspace;
        const { isTrusted, getConfiguration } = workspace;
        workspace.isTrusted = gate !== 'untrusted';
        workspace.getConfiguration = () => ({ inspect: () => ({ globalValue: gate !== 'native disabled' }), get: () => undefined });
        step.after(() => Object.assign(workspace, { isTrusted, getConfiguration }));
        const opened = [];
        commands.executeCommand = candidate => { opened.push(candidate); return false; };
        const windowScope = { onDidChange: eventSubscription,
            managementSelection: () => undefined, searchScopeChoices: () => undefined };
        const controller = new ManagementController({ subscriptions: [] }, { windowScope }, {
            state: { kind: gate === 'missing' ? 'not_installed' : gate === 'stopped' ? 'stopped' : 'gated' },
            onDidChangeState: eventSubscription,
            session: { async adminCall() { assert.fail('Management must wait for service readiness'); } },
        }, async () => {});
        step.after(() => controller.dispose());
        const f = connectManagement(controller);
        const user = person(browser, { between: f.pump });
        await user.press('document.querySelector("#navigation button[aria-label=Agents]")');
        const setup = 'document.querySelector(\'[aria-label="Set up AIRK"]\')';
        await user.see(setup + '?.textContent.includes(' + JSON.stringify(expected) + ')');
        await user.see(managementContent + '.innerText.includes("Agent connections")');
        await user.press(setup + '?.querySelector("button")');
        await f.wait(state => opened.length === 1 && state.lifecycle === undefined && !state.busy, 'finished setup action');
        assert.deepEqual(opened, [command]);
        assert.equal(f.state.screen, 'agents');
        assert.equal(await browser.evaluate(managementContent + '.innerText.includes("Start AIRK Service accepted.")'), false);
    });
});

test('Management Start displays busy, then the canonical status and the result without manual Refresh', { skip: browserSkip }, async t => {
    await load(management);
    const listeners = new Set(), reads = [];
    const identity = { serviceInstance: '11'.repeat(16) };
    let service = 'stopped', start;
    const serviceState = () => ({ kind: service, ...(service === 'ready' ? { health: { instance: identity.serviceInstance } } : {}) });
    const setService = status => { service = status; for (const listener of [...listeners]) listener(serviceState()); };
    commands.executeCommand = id => {
        assert.equal(id, 'airk.serviceStart');
        start = Promise.withResolvers();
        return start.promise;
    };
    const controller = new ManagementController({ subscriptions: [] }, { windowScope: { onDidChange: eventSubscription } }, {
        get state() { return serviceState(); },
        onDidChangeState(listener) { listeners.add(listener); return { dispose: () => listeners.delete(listener) }; },
        session: { hello: identity, alignAdminService() {}, captureAdmin: () => identity, adminCurrent: candidate => candidate === identity,
            async adminClose() {}, async adminCall(candidate, operation) {
                assert.equal(candidate, identity);
                return serviceReply(operation, operation === 'service.health' ? { observation: { instance: identity.serviceInstance } } : {});
            } },
        async oneShotJson(argv) {
            assert.deepEqual(argv, ['service', 'status']);
            reads.push(service);
            return { schema: 1, service: { state: service === 'ready' ? 'running' : 'not_running' } };
        },
    }, async () => {});
    t.after(() => controller.dispose());
    const f = connectManagement(controller);
    f.dispatch({ type: 'screen', screen: 'service' });
    await f.wait(state => state.screen === 'service' && !state.busy && state.observations.some(row => row.operation === 'service.status'), 'stopped status');
    await f.shows('The service has stopped.');
    await f.click('Start AIRK Service');
    await f.shows('Starting AIRK Service…');
    assert.deepEqual(f.sent.find(message => message.type === 'service-command'), { type: 'service-command' });
    assert.equal(await browser.evaluate('(' + managementButton('Start AIRK Service') + ').disabled'), true);
    setService('ready');
    start.resolve(true);
    await f.wait(state => state.lifecycle?.phase === 'done' && !state.busy, 'start result');
    await f.shows('The service is running.');
    await f.shows('Start AIRK Service accepted.');
    assert.deepEqual(reads, ['stopped', 'ready']);

    setService('stopped');
    await f.wait(state => state.ready.service === 'stopped' && !state.busy, 'second stopped status');
    await f.click('Start AIRK Service');
    await f.shows('Starting AIRK Service…');
    setService('ready');
    start.reject(Object.assign(Error('A lifecycle request is already in progress.'), { code: 'lifecycle_request_in_progress', retryable: true }));
    await f.wait(state => state.lifecycle?.phase === 'done' && !state.busy, 'failed start result');
    await f.shows('Service could not start');
    assert.equal(await browser.evaluate('document.querySelector("#shared-management .airk-outcome [role=alert]") !== null'), true);
    assert.deepEqual((await f.details('lifecycle_request_in_progress')), {
        code: 'lifecycle_request_in_progress', message: 'A lifecycle request is already in progress.', retryable: true,
    });
    assert.doesNotMatch(await browser.evaluate(managementContent + '.innerText'), /lifecycle_request_in_progress/);
    assert.deepEqual(reads, ['stopped', 'ready', 'stopped', 'ready']);

    setService('stopped');
    await f.wait(state => state.ready.service === 'stopped' && !state.busy, 'stopped before reported refusal');
    await f.click('Start AIRK Service');
    await f.shows('Starting AIRK Service…');
    start.resolve(false);
    await f.wait(state => !state.lifecycle && !state.busy, 'start refusal already reported by command');
    await f.shows('The service has stopped.');
    assert.doesNotMatch(await browser.evaluate(managementContent + '.innerText'), /Start AIRK Service accepted/);
    assert.equal(f.sent.some(message => message.type === 'refresh'), false);
});

function lifecycleRequest(requestId, operation, body) {
    return { v: 1, type: 'admin.call', epoch: 1, requestId, operation, payload: { body } };
}

async function lifecycleFixture(t, action, { preparationOnly = false, framed = false } = {}) {
    await load(management);
    const original = '11'.repeat(16), replacement = '22'.repeat(16), handle = '33'.repeat(16), id = '44'.repeat(32);
    const operation = 'service.' + action, replacementHandle = '34'.repeat(16);
    const requests = [], statusReads = [], errors = [], stateListeners = new Set();
    let identity = { serviceInstance: original }, service = 'ready', checkCount = 0, polls = 0, applied = false;
    const canonicalState = () => ({ kind: service, ...(service === 'ready' ? { health: { instance: identity.serviceInstance } } : {}) });
    function answer(instance, op, body) {
        if (op === 'service.health') return serviceReply(op, { observation: { instance } });
        if (op !== 'service.stop' && op !== 'service.restart') return serviceReply(op, {});
        const initial = instance === original, selected = initial ? action : 'restart';
        const currentHandle = initial ? handle : replacementHandle;
        const preparation = { preparation: currentHandle, receipt_operation: null };
        assert.equal(op, 'service.' + selected);
        requests.push({ instance, operation: op, body });
        if (body.lifecycle) {
            assert.deepEqual(body, { lifecycle: { action: selected } });
            return serviceReply(op, preparation);
        }
        if (body.recover) {
            assert.deepEqual(body, { recover: currentHandle });
            return serviceReply(op, preparation);
        }
        if (body.acknowledged) {
            assert.deepEqual(body, { acknowledged: currentHandle });
            return serviceReply(op, { acknowledged: currentHandle });
        }
        assert.deepEqual(body, { prepared: currentHandle });
        if (preparationOnly) return serviceReply(op, preparation);
        assert.equal(requests.filter(row => row.instance === instance && row.body.prepared).length, 1);
        applied = true;
        return serviceReply(op, { status: 'lifecycle_accepted', service_instance: instance, process_id: 4242,
            record: { id, request: { action: selected, expected_instance: instance, runtime: '55'.repeat(32), manager: false }, phase: 'draining' } },
        { nonce: '66'.repeat(16), state: 'accepted' });
    }
    vscode.window.showErrorMessage = message => errors.push(message);
    commands.executeCommand = async command => {
        assert.equal(command, 'airk.serviceStart');
        assert.equal(service, 'stopped');
        identity = { serviceInstance: replacement };
        service = 'ready';
        return true;
    };
    const transport = framed ? framedAdmin(() => {
        const instance = identity.serviceInstance;
        return method => {
            if (method.hello) return { service_instance: instance };
            if (method.control) return { status: 'control', response: { observation: { instance } } };
            if (method.admin_close) return { status: 'admin_closed' };
            if (method.cancel) return { status: 'cancelled' };
            const { operation: op, body } = method.admin_call;
            assert.equal(instance, identity.serviceInstance, 'no Admin call uses the stopped instance');
            const reply = answer(instance, op, body);
            const bytes = Buffer.from(reply.body);
            return { status: 'admin_chunk', chunk: { http_status: reply.httpStatus, total_bytes: bytes.length,
                offset: 0, data: [...bytes], done: true } };
        };
    }) : undefined;
    if (transport) t.after(() => transport.session.dispose());
    const controller = new ManagementController({ subscriptions: [] }, { windowScope: { onDidChange: eventSubscription } }, {
        get state() { return canonicalState(); },
        check: async () => { checkCount++; return canonicalState(); },
        onDidChangeState: listen => { stateListeners.add(listen); return { dispose: () => stateListeners.delete(listen) }; },
        noteReadInterruption: () => { polls++; },
        session: transport?.session ?? {
            get hello() { return identity; },
            alignAdminService() {},
            captureAdmin: () => identity,
            adminCurrent: owner => owner === identity && service === 'ready',
            async adminClose() {},
            async adminCall(owner, op, body) {
                assert.equal(owner, identity);
                return answer(identity.serviceInstance, op, body);
            },
        },
        async oneShotJson(argv) {
            assert.deepEqual(argv, ['service', 'status']);
            const status = service === 'ready' ? { state: 'running', health: { instance: identity.serviceInstance } } : { state: 'not_running' };
            statusReads.push(status);
            return { schema: 'airkctl-service-status/1', service: status };
        },
    }, async () => {});
    t.after(() => controller.dispose());
    const bridge = connectManagement(controller);
    bridge.dispatch({ type: 'screen', screen: 'service' });
    await bridge.wait(state => !state.busy && state.serviceAdmin?.kind === 'connected', 'initial service connection');
    await bridge.shows('The service is running.');
    return Object.assign(bridge, {
        original, replacement, identity: () => identity.serviceInstance, handle, replacementHandle, operation, requests, statusReads, errors,
        children: transport?.children, applied: () => applied, checkCount: () => checkCount, polls: () => polls,
        bodies: () => requests.filter(entry => !entry.body.acknowledged).map(entry => entry.body),
        async review(which) {
            await bridge.click('Review ' + which);
            await bridge.shows('Type ' + which + ' service to confirm');
        },
        async confirm(which) {
            await bridge.fill(which + ' service');
            await bridge.click(which === 'stop' ? 'Stop AIRK Service' : 'Stop for restart');
        },
        async observeStop() {
            await bridge.wait(() => polls > 0, 'native status observation after acceptance');
            assert.equal(applied, true);
            service = 'stopped';
            transport?.children.at(-1)?.send({ event: { kind: 'resync', reason: 'service_restarted' } });
            for (const listener of [...stateListeners]) listener(canonicalState());
            await bridge.wait(state => !state.busy && state.ready.service === 'stopped'
                && state.observations.some(row => row.output?.service?.state === 'not_running'), 'stopped instance status');
            await bridge.shows('The service has stopped.');
            assert.deepEqual(statusReads.at(-1), { state: 'not_running' });
        },
        async startReplacement() {
            await bridge.click('Start AIRK Service');
            await bridge.wait(state => !state.busy && state.serviceAdmin?.kind === 'connected'
                && state.observations.some(row => row.output?.service?.health?.instance === replacement), 'replacement service observation');
            await bridge.shows('The service is running.');
            assert.equal(identity.serviceInstance, replacement);
        },
    });
}

for (const [action, label] of [['stop', 'Stop'], ['restart', 'Stop for restart']]) {
    test('editor ' + label + ' applies only the reviewed preparation and observes the original instance exit', { skip: browserSkip }, async t => {
        const f = await lifecycleFixture(t, action);
        await f.review(action);
        assert.equal(f.identity(), f.original);
        assert.equal(f.applied(), false);
        assert.equal(f.checkCount(), 0);
        assert.deepEqual(f.requests, []);

        await f.fill('incorrect phrase');
        assert.equal(await browser.evaluate(confirmForm + '.querySelector("button[type=submit]").disabled'), true);
        await f.click('Cancel');
        await f.wait(() => browser.evaluate('!' + confirmForm), 'cancelled review');
        assert.deepEqual(f.requests, []);

        await f.review(action);
        f.park(message => message.type === 'admin.call' && message.payload.body.prepared === f.handle);
        await f.confirm(action);
        await f.wait(() => f.held.length === 1, 'prepared request queued by the reviewed action');
        const initial = { lifecycle: { action } };
        assert.deepEqual(f.bodies(), [initial]);
        assert.equal(f.applied(), false);
        const wrong = await f.reply(lifecycleRequest('fixture-wrong-action', action === 'stop' ? 'service.restart' : 'service.stop', { prepared: f.handle }));
        assert.deepEqual(wrong, { refusal: 'admin_ui_original_preparation_required' });
        assert.deepEqual(f.bodies(), [initial]);
        assert.equal(f.applied(), false);
        f.release();

        await f.shows('The service accepted the stop request.');
        await f.wait(() => f.requests.some(row => row.body.acknowledged === f.handle), 'accepted receipt acknowledged');
        const retained = await f.details('lifecycle_accepted');
        assert.deepEqual(retained.publicInput, {
            request: { lifecycle: { action } }, preparation: { preparation: f.handle, receipt_operation: null },
        });
        assert.deepEqual(retained.result.envelope.result, {
            status: 'lifecycle_accepted', service_instance: f.original, process_id: 4242,
            record: { id: '44'.repeat(32),
                request: { action, expected_instance: f.original, runtime: '55'.repeat(32), manager: false }, phase: 'draining' },
        });
        assert.deepEqual(retained.result.envelope.request, { nonce: '66'.repeat(16), state: 'accepted' });
        assert.deepEqual(f.bodies(), [initial, { prepared: f.handle }]);
        await f.observeStop();
        if (action === 'restart') await f.startReplacement();
    });
}

test('a preparation-shaped apply reply yields an unconfirmed result and recovers the original handle read-only', { skip: browserSkip }, async t => {
    const f = await lifecycleFixture(t, 'stop', { preparationOnly: true });
    await f.review('stop');
    await f.confirm('stop');
    await f.shows('AIRK could not confirm the original request.');
    assert.equal(f.applied(), false);
    assert.equal(f.identity(), f.original);
    assert.deepEqual(f.bodies(), [{ lifecycle: { action: 'stop' } }, { prepared: f.handle }]);
    await f.click('Check original request');
    await f.wait(() => f.requests.some(row => row.body.recover === f.handle), 'read-only original request');
    await f.shows('AIRK could not confirm the original request.');
    assert.deepEqual(f.bodies(), [{ lifecycle: { action: 'stop' } }, { prepared: f.handle }, { recover: f.handle }]);
    assert.equal(f.applied(), false);
    assert.equal(await browser.evaluate('(' + managementButton('Review stop') + ').disabled'), true);
    assert.doesNotMatch(await browser.evaluate(managementContent + '.innerText'), /accepted the stop request/);
});

function framedAdmin(launchRequest) {
    const image = { path: fixturePath.resolve('fictional-airk'), sha256: '07'.repeat(32), version: '1.9.0' };
    const children = [];
    const session = new AirkctlSession({ clientVersion: image.version, launch: () => {
        const child = new EventEmitter();
        const reader = new FrameReader();
        Object.assign(child, { stdin: new PassThrough(), stdout: new PassThrough(), stderr: new PassThrough(), exitCode: null, signalCode: null });
        child.send = frame => {
            const body = Buffer.from(JSON.stringify(frame));
            const prefix = Buffer.alloc(4);
            prefix.writeUInt32BE(body.length);
            child.stdout.write(Buffer.concat([prefix, body]));
        };
        child.kill = () => { child.signalCode = 'SIGTERM'; child.emit('exit'); return true; };
        child.stdin.on('finish', () => { child.exitCode = 0; child.emit('exit'); });
        const receive = launchRequest();
        child.stdin.on('data', bytes => {
            for (const frame of reader.push(bytes)) {
                const message = JSON.parse(frame);
                const answer = receive(message.request);
                if (answer) child.send({ id: message.id, outcome: message.request.hello ? {
                    status: 'hello', protocol: 2, version: image.version, i2_contract: 1,
                    capabilities: ['session/2', 'admin-management/1'], executable_sha256: image.sha256, ...answer,
                } : answer });
            }
        });
        children.push(child);
        return child;
    } });
    session.bind(image);
    return { session, children };
}

async function replaceServiceOnOpenPanel(f) {
    await f.review('stop');
    await f.confirm('stop');
    await f.shows('The service accepted the stop request.');
    await f.wait(() => f.requests.some(row => row.body.acknowledged === f.handle), 'original stop acknowledged');
    await f.observeStop();
    await f.startReplacement();
}

test('one open Management panel stops, starts and reviews restart against the replacement Admin session', { skip: browserSkip }, async t => {
    const f = await lifecycleFixture(t, 'stop', { framed: true });
    await replaceServiceOnOpenPanel(f);
    const stale = await f.reply(lifecycleRequest('fixture-stale-preparation', 'service.stop', { prepared: f.handle }));
    assert.deepEqual(stale, { refusal: 'admin_ui_original_preparation_required' });
    assert.deepEqual(f.bodies(), [{ lifecycle: { action: 'stop' } }, { prepared: f.handle }]);

    await f.review('restart');
    assert.deepEqual(f.bodies(), [{ lifecycle: { action: 'stop' } }, { prepared: f.handle }]);
    assert.equal(f.children.length, 2);
    assert.notEqual(f.children[0].exitCode, null);
    await f.confirm('restart');
    await f.shows('The service accepted the stop request.');
    await f.wait(() => f.requests.some(row => row.body.acknowledged === f.replacementHandle), 'replacement restart acknowledged');
    assert.deepEqual(f.requests.filter(row => !row.body.acknowledged).map(({ instance, operation, body }) => [instance, operation, body]), [
        [f.original, 'service.stop', { lifecycle: { action: 'stop' } }], [f.original, 'service.stop', { prepared: f.handle }],
        [f.replacement, 'service.restart', { lifecycle: { action: 'restart' } }], [f.replacement, 'service.restart', { prepared: f.replacementHandle }],
    ]);
    assert.match(JSON.stringify(await f.details(f.replacementHandle)), new RegExp(f.replacement));
});

test('an ended Admin session after replacement offers Reconnect and never retries the refused review', { skip: browserSkip }, async t => {
    const f = await lifecycleFixture(t, 'stop', { framed: true });
    await replaceServiceOnOpenPanel(f);
    f.children.at(-1).send({ event: { kind: 'resync', reason: 'service_restarted' } });
    await f.review('restart');
    await f.confirm('restart');
    await f.wait(state => state.serviceAdmin?.kind === 'reconnect', 'explicit reconnect after the old Admin session ended');
    await f.shows('AIRK could not open the management session.');
    const failed = f.state.observations.findLast(row => row.operation === 'service.restart' && !row.ok);
    assert.equal(failed.error, 'admin_ui_context_changed');
    assert.equal(await browser.evaluate('(' + managementButton('Review restart') + ').disabled'), true);
    assert.deepEqual(f.bodies(), [{ lifecycle: { action: 'stop' } }, { prepared: f.handle }], 'the refusal never reaches native transport');

    await f.click('Reconnect');
    await f.wait(state => state.serviceAdmin?.kind === 'connected' && !state.busy, 'explicit reconnection');
    assert.deepEqual(f.sent.findLast(message => message.type === 'service-reconnect'), { type: 'service-reconnect' });
    assert.equal(f.children.length, 3);
    assert.deepEqual(f.bodies(), [{ lifecycle: { action: 'stop' } }, { prepared: f.handle }], 'Reconnect never replays the refused review or mutation');

    await f.review('restart');
    f.park(message => message.type === 'admin.call' && message.payload.body.prepared === f.replacementHandle);
    await f.confirm('restart');
    await f.wait(() => f.held.length === 1, 'fresh restart prepared on the new session');
    assert.deepEqual(f.requests.filter(row => !row.body.acknowledged).at(-1),
        { instance: f.replacement, operation: 'service.restart', body: { lifecycle: { action: 'restart' } } });
    assert.equal(f.requests.filter(row => row.operation === 'service.restart' && row.body.prepared).length, 0);
});
