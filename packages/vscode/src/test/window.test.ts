// SPDX-License-Identifier: Apache-2.0
// The extension in one window: what it registers, what it offers for each state
// and what it leaves to the user.
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import test, { type TestContext } from 'node:test';
import type { AirkctlState } from '../airkctl/states';
import { AT, catalogPage, code, LOCATION, refused, SEARCH, SHOWN, TREE } from './evidenceReplies';
import { forThisComputer } from './setupPackage';
import { FakeView, fakeContext, fakeVscode, withVscode } from './fakeVscode';

const ROOT = path.resolve(__dirname, '..', '..');
const manifest = JSON.parse(fs.readFileSync(path.join(ROOT, 'package.json'), 'utf8'));
type Answer = (text: string, choices: string[]) => string | undefined;
/** A window on a computer without AIRK. */
async function opened(t: TestContext, change: { answer?: Answer; trusted?: boolean; native?: boolean; later?: string; remote?: string; bare?: boolean; configure?: (host: ReturnType<typeof fakeVscode>) => void } = {}) {
    const vscode = fakeVscode(), home = fs.mkdtempSync(path.join(os.tmpdir(), 'airk-window-')), before = process.env.AIRK_TEST_INSTALL_HOME;
    process.env.AIRK_TEST_INSTALL_HOME = home;
    fs.cpSync(path.join(ROOT, 'images'), path.join(home, 'images'), { recursive: true });
    // A release contains the installer of its platform. A development build has none.
    if (!change.bare) { fs.mkdirSync(path.join(home, 'installer')); fs.writeFileSync(path.join(home, 'installer', 'setup.json'), JSON.stringify(forThisComputer())); }
    vscode.workspace.isTrusted = change.trusted ?? true;
    vscode.env.remoteName = change.remote;
    if (change.native === false) { vscode.settings.set('airk.runtime.nativeExecution', false); }
    change.configure?.(vscode);
    if (change.answer) { vscode.answer = change.answer; }
    const context = fakeContext(vscode, home), module = withVscode(vscode, () => require('../serviceExtension') as typeof import('../serviceExtension'));
    if (change.later) { await context.globalState.update('airk.setup.later', change.later); }
    const api = await module.activate(context as never);
    t.after(() => {
        for (const item of context.subscriptions.splice(0).reverse()) { item.dispose(); }
        if (before === undefined) { delete process.env.AIRK_TEST_INSTALL_HOME; } else { process.env.AIRK_TEST_INSTALL_HOME = before; }
        fs.rmSync(home, { recursive: true, force: true });
    });
    await api.whenReady();
    await settled();
    // The window reads its own package before it offers setup.
    if (vscode.workspace.isTrusted && change.native !== false && !change.later) { await until(() => vscode.messages.length === 1); await settled(); }
    return { vscode, context, module, api };
}
const settled = async () => { for (let turn = 0; turn < 20; turn++) { await new Promise<void>(resolve => setImmediate(resolve)); } };

const ROUTING = 'chat.agentHost.experimental.mcpToolRouting';

test('activation turns off unconfigured MCP routing globally and logs the change once', async t => {
    const { vscode } = await opened(t, { trusted: false, configure: host => host.defaults.set(ROUTING, true) });
    assert.deepEqual(vscode.writes, [{ key: ROUTING, value: false, target: vscode.ConfigurationTarget.Global }]);
    assert.deepEqual(vscode.output, [`AIRK set ${ROUTING} to false in User settings.`]);
    assert.deepEqual(vscode.messages, []);
});

for (const choice of ['unknown', 'false', 'true']) {
    test(`activation leaves MCP routing alone: ${choice}`, async t => {
        const { vscode } = await opened(t, { trusted: false, configure(host) {
            if (choice !== 'unknown') {
                host.defaults.set(ROUTING, true);
                host.settings.set(ROUTING, choice === 'true');
            }
        } });
        assert.deepEqual(vscode.writes, []);
        assert.deepEqual(vscode.output, []);
    });
}

for (const scope of ['workspaceSettings', 'folderSettings'] as const) {
    test(`activation ignores MCP routing in ${scope} just as the agent host does`, async t => {
        const { vscode } = await opened(t, { trusted: false, configure(host) {
            host.defaults.set(ROUTING, true);
            host[scope].set(ROUTING, scope === 'folderSettings');
        } });
        assert.deepEqual(vscode.writes, [{ key: ROUTING, value: false, target: vscode.ConfigurationTarget.Global }]);
    });
}

test('the window starts while the MCP routing write is pending', async t => {
    let finish!: () => void;
    const pending = new Promise<void>(resolve => { finish = resolve; });
    const { vscode } = await opened(t, { trusted: false, configure(host) {
        host.defaults.set(ROUTING, true);
        host.beforeUpdate = () => pending;
    } });
    assert.equal(vscode.status.command, 'airk.manageWorkspaceTrust');
    assert.deepEqual(vscode.writes, []);
    finish();
    await until(() => vscode.settings.get(ROUTING) === false);
});

test('a concurrent window that already disabled MCP routing leaves no error', async t => {
    const { vscode } = await opened(t, { trusted: false, configure(host) {
        host.defaults.set(ROUTING, true);
        host.beforeUpdate = async () => {
            host.settings.set(ROUTING, false);
            throw new Error('Settings changed on disk');
        };
    } });
    assert.equal(vscode.settings.get(ROUTING), false);
    assert.deepEqual(vscode.output, []);
    assert.deepEqual(vscode.messages, []);
});

test('a refused MCP routing write logs the error and leaves the window available', async t => {
    const { vscode } = await opened(t, { trusted: false, configure(host) {
        host.defaults.set(ROUTING, true);
        host.refuseSettings = true;
    } });
    assert.ok(vscode.registered.has('airk.setup'));
    assert.deepEqual(vscode.output, [`AIRK could not set ${ROUTING}: Error: User settings are read-only`]);
    assert.deepEqual(vscode.messages, []);
});

test('the extension registers exactly the commands, views and tab of its manifest', async t => {
    const { vscode } = await opened(t);
    const commands = manifest.contributes.commands.map((item: { command: string }) => item.command);
    assert.deepEqual([...vscode.registered.keys()].sort(), [...commands].sort());
    assert.deepEqual([...vscode.providers.keys()].sort(), ['airk.folders', 'airk.workbench']);
    assert.deepEqual([...vscode.serializers.keys()], ['airk.admin']);
    // Every menu, key and step of the manifest runs one of them.
    const text = JSON.stringify([manifest.contributes.menus, manifest.contributes.keybindings, manifest.contributes.walkthroughs]);
    for (const [, name] of text.matchAll(/(?:"command":"|command:)(airk\.[A-Za-z.]+)/g)) { assert.ok(commands.includes(name), name); }
    assert.equal(manifest.contributes.views['airk-workbench'][0].id, 'airk.workbench');
    assert.equal(manifest.contributes.viewsContainers.secondarySidebar[0].id, 'airk-workbench');
});

test('the secondary sidebar keeps a short AIRK tab and leaves the tab row free of Workbench actions', () => {
    const { viewsContainers, views, menus } = manifest.contributes;
    assert.deepEqual(viewsContainers.activitybar, [{ id: 'airk', title: 'AIRK Nav', icon: 'images/airk.svg' }]);
    assert.equal(views.airk[0].name, 'Folders');
    assert.deepEqual(viewsContainers.secondarySidebar, [{ id: 'airk-workbench', title: 'AIRK', icon: 'images/airk.svg' }]);
    assert.equal(views['airk-workbench'][0].name, 'AIRK Workbench');
    assert.ok(menus['view/title'].every((item: { when: string }) => item.when === 'view == airk.folders'));
});

test('the Help commands appear together and open their pages in one Admin tab', async t => {
    const expected = [
        { command: 'airk.openHelp', title: 'Open Help', path: '/admin/help' },
        { command: 'airk.reportAProblem', title: 'Report a problem', path: '/admin/help/report-a-problem' },
        { command: 'airk.joinTheCommunity', title: 'Join the community', path: '/admin/help/join-the-community' },
    ];
    const menu = manifest.contributes.menus['view/title']
        .filter((entry: { group: string }) => entry.group.startsWith('2_help@'));
    assert.deepEqual(menu.slice(0, 3), expected.map(({ command }, index) => ({ command, when: 'view == airk.folders', group: `2_help@${index + 1}` })));
    for (const { command, title } of expected) {
        assert.deepEqual(manifest.contributes.commands.find((entry: { command: string }) => entry.command === command),
            { command, title, category: 'AIRK' });
    }

    const { vscode } = await opened(t);
    await vscode.commands.executeCommand('airk.openHelp');
    const [tab] = vscode.panels;
    assert.match(tab.webview.html, /&#34;path&#34;:&#34;\/admin\/help&#34;/);
    tab.webview.send({ type: 'ready' });
    for (const { command, path } of expected.slice(1)) {
        await vscode.commands.executeCommand(command);
        assert.deepEqual(tab.webview.posts.at(-1), { type: 'go', path });
    }
    assert.equal(vscode.panels.length, 1);
});

test('a computer without AIRK gets one offer, and nothing starts by itself', async t => {
    const { vscode, api } = await opened(t);
    assert.deepEqual(vscode.messages, [{ kind: 'info', text: 'AIRK is not installed on this computer.', choices: ['Set up AIRK', 'Not now'] }]);
    assert.deepEqual([vscode.status.text, vscode.status.command, vscode.status.tooltip], ['$(cloud-download) AIRK: set up', 'airk.setup', 'AIRK is not installed on this computer.']);
    assert.deepEqual(vscode.executed.filter(item => item.command !== 'setContext'), []);
    assert.deepEqual([vscode.panels.length, vscode.output], [0, []]);
    assert.deepEqual(await api.getServerDefinitions(), []);
});

test('without an installer for this computer nothing promises one, and Help is the step', async t => {
    for (const [change, reason] of [[{ bare: true }, 'This development build has no AIRK setup.'], [{ remote: 'ssh-remote' }, 'This window works on another computer. Open a local VS Code window to set up AIRK here.']] as const) {
        const { vscode } = await opened(t, change), view = new FakeView();
        assert.deepEqual(vscode.messages, [{ kind: 'warning', text: `AIRK is not installed on this computer. ${reason}`, choices: ['Help', 'Not now'] }]);
        assert.deepEqual([vscode.status.text, vscode.status.command], ['$(warning) AIRK: not installed', 'airk.openHelp']);
        // The folder list and the Workbench know it without the setup page.
        vscode.providers.get('airk.folders')!.provider.resolveWebviewView(view); view.webview.send({ type: 'ready' });
        assert.equal(view.webview.posts[0].state.setup.unavailable, reason);
    }
});

test('the Admin tab has an icon that can be seen in a dark and in a light editor', async t => {
    const { vscode } = await opened(t, { answer: (_text, choices) => choices[0] });
    const icon = vscode.panels[0].iconPath as Record<'light' | 'dark', { toString(): string }>;
    const drawn = (name: 'light' | 'dark') => Buffer.from(icon[name].toString().split('base64,')[1], 'base64').toString('utf8');
    assert.match(drawn('dark'), /stroke="#cccccc"/);
    assert.match(drawn('light'), /stroke="#3b3b3b"/);
    assert.doesNotMatch(drawn('dark') + drawn('light'), /currentColor/);
});

test('the offer opens the setup page, and Not now is remembered for this version and state', async t => {
    const accepted = await opened(t, { answer: (_text, choices) => choices[0] });
    assert.equal(accepted.vscode.panels.length, 1);
    assert.match(accepted.vscode.panels[0].webview.html, /&#34;path&#34;:&#34;\/admin\/setup&#34;/);
    const declined = await opened(t, { answer: () => 'Not now' });
    assert.equal(declined.context.globalState.get('airk.setup.later'), '1.9.201:install');
    assert.equal(declined.vscode.panels.length, 0);
    const later = await opened(t, { later: '1.9.201:install' });
    assert.deepEqual(later.vscode.messages, []);
    await until(() => later.vscode.status.command === 'airk.setup'); // Setup stays available.
    const updated = await opened(t, { later: '1.9.200:install' });
    await until(() => updated.vscode.messages.length > 0);
    assert.equal(updated.vscode.messages.length, 1);
});

test('an untrusted workspace and native execution that is off run nothing and name the step', async t => {
    const untrusted = await opened(t, { trusted: false });
    assert.deepEqual([untrusted.vscode.status.text, untrusted.vscode.status.command, untrusted.vscode.messages], ['$(circle-slash) AIRK: off', 'airk.manageWorkspaceTrust', []]);
    // The user trusts the workspace. The window looks for AIRK then.
    untrusted.vscode.workspace.isTrusted = true; untrusted.vscode.trust.fire(); await settled();
    await until(() => untrusted.vscode.messages.length === 1);
    const off = await opened(t, { native: false });
    assert.equal(off.vscode.status.command, 'airk.enableNativeExecution');
    await off.vscode.registered.get('airk.enableNativeExecution')!();
    assert.deepEqual(off.vscode.writes, [{ key: 'airk.runtime.nativeExecution', value: true, target: 1 }]);
    await until(() => off.vscode.status.command === 'airk.setup');
});
async function until(condition: () => boolean): Promise<void> {
    const deadline = performance.now() + 5_000;
    while (!condition()) {
        if (performance.now() >= deadline) { assert.fail('Window condition was not met within five seconds'); }
        await new Promise<void>(resolve => setImmediate(resolve));
    }
}

test('a choice of appearance reaches every open view of this window and no evidence view of the browser', async t => {
    const { vscode } = await opened(t), views = ['airk.folders', 'airk.workbench'].map(id => { const view = new FakeView(); vscode.providers.get(id)!.provider.resolveWebviewView(view); view.webview.send({ type: 'ready' }); return view; });
    views[0].webview.send({ type: 'do', action: { kind: 'appearance', value: 'light' } });
    await settled();
    for (const { webview } of views) { assert.equal(webview.posts.at(-1).state.appearance, 'light'); }
    assert.deepEqual(vscode.writes, [{ key: 'airk.appearance', value: 'light', target: 1 }]);
    await vscode.registered.get('airk.workbench.appearance')!();
    assert.deepEqual([views[0].webview.posts.at(-1).type, views[1].webview.posts.at(-1).type], ['state', 'appearance-menu']);
});

test('copy and save use VS Code, and a cancelled save says so', async t => {
    const { vscode } = await opened(t, { later: '1.9.201:install' });
    await vscode.registered.get('airk.openAdmin')!();
    const [view] = vscode.panels;
    const ask = async (id: number, question: object) => { view.webview.send({ type: 'ask', id, ask: question }); await settled(); return view.webview.posts.find(post => post.type === 'answer' && post.id === id)?.value; };
    view.webview.send({ type: 'ready' });
    assert.equal(await ask(1, { kind: 'copy', text: 'src/retry.rs:42' }), true);
    assert.deepEqual(vscode.clipboardText, ['src/retry.rs:42']);
    assert.equal(await ask(2, { kind: 'save', name: 'briefing.md', text: '# A' }), false);
    vscode.savePath = path.resolve('/work/briefing.md');
    assert.equal(await ask(3, { kind: 'save', name: '../../briefing.md', text: '# A' }), true);
    assert.deepEqual(vscode.written, [{ path: path.resolve('/work/briefing.md'), text: '# A' }]);
});

test('another service ends the evidence of the Workbench at once, before discovery finds it', async t => {
    const vscode = fakeVscode(), { AirkWindow } = withVscode(vscode, () => require('../serviceExtension') as typeof import('../serviceExtension')), window = new AirkWindow(fakeContext(vscode, ROOT) as never);
    t.after(() => window.dispose());
    // The copy of the module that this window loaded.
    const { SessionError } = require('../airkctl/session') as typeof import('../airkctl/session');
    // The session of the window, as far as an evidence read uses it.
    const session = window.airkctl.session as unknown as { control(): Promise<unknown>; listeners: Set<(event: unknown) => void> }, view = new FakeView();
    vscode.providers.get('airk.workbench')!.provider.resolveWebviewView(view); view.webview.send({ type: 'ready' });
    // Discovery answers when the test says so.
    let checks = 0, found!: () => void;
    (window.airkctl as unknown as { check(): Promise<void> }).check = () => { checks++; return new Promise(resolve => { found = resolve; }); };
    const restarted = () => view.webview.posts.filter(post => post.type === 'restarted').length;
    const forms: (() => Promise<unknown>)[] = [
        async () => refused('service_restarted', { retryable: true }), async () => ({ status: 'failure', code: 'service_restarted' }), async () => { throw new SessionError('service_restarted', true, true); },
    ];
    for (const [index, form] of forms.entries()) {
        session.control = form;
        view.webview.send({ type: 'ask', id: index + 1, ask: { kind: 'evidence', request: SEARCH } });
        await until(() => restarted() === index + 1);
        // The page hears about the end before it gets the answer.
        await until(() => view.webview.posts.at(-1).type === 'answer');
        assert.deepEqual(view.webview.posts.slice(-2), [{ type: 'restarted' }, { type: 'answer', id: index + 1, value: { kind: 'restarted' } }]);
        assert.equal(vscode.output.at(-1), 'AIRK evidence: service_restarted');
    }
    for (const listener of session.listeners) { listener({ kind: 'resync', reason: 'service_restarted' }); }
    assert.deepEqual([restarted(), checks], [4, 4]);
    // The page opens again with the state that discovery leaves, also when it is the same.
    found();
    await until(() => view.webview.posts.at(-1).type === 'state');
    // A read of the earlier process answers after this window knows the next one.
    let late!: (reply: object) => void;
    session.control = () => new Promise(resolve => { late = resolve; });
    view.webview.send({ type: 'ask', id: 9, ask: { kind: 'evidence', request: SEARCH } });
    await until(() => late !== undefined);
    for (const listener of session.listeners) { listener({ kind: 'resync', reason: 'service_restarted' }); }
    late({ status: 'failure', code: 'service_restarted' });
    await until(() => view.webview.posts.at(-1).type === 'answer');
    assert.deepEqual([restarted(), checks], [5, 5], 'one end for one process');
});

/** A window over sessions that the test answers, with the Workbench open. */
function over(t: TestContext, root = ROOT) {
    const vscode = fakeVscode(), { AirkWindow } = withVscode(vscode, () => require('../serviceExtension') as typeof import('../serviceExtension')), window = new AirkWindow(fakeContext(vscode, root) as never), view = new FakeView();
    t.after(() => window.dispose());
    vscode.providers.get('airk.workbench')!.provider.resolveWebviewView(view); view.webview.send({ type: 'ready' });
    const answers = () => view.webview.posts.filter(post => post.type === 'answer').map(({ id, value }) => [id, value]);
    return { vscode, window, answers, ask: (id: number, ask: object) => view.webview.send({ type: 'ask', id, ask }) };
}
test('Agent setup opens only the existing service-selected settings file while access is current', async t => {
    const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'airk-agent-file-')), file = path.join(folder, 'config.toml');
    t.after(() => fs.rmSync(folder, { recursive: true, force: true }));
    const { vscode, window } = over(t);
    const service = window.airkctl as unknown as { current: object; command(args: readonly string[]): Promise<object> };
    service.current = { kind: 'ready' };
    const calls: string[][] = [];
    service.command = async args => {
        calls.push([...args]);
        return { class: 'success', exitCode: 0, data: { client: 'codex', file, text: 'example' } };
    };
    const open = () => window.ask({ kind: 'open-agent-file', client: 'codex' }, new AbortController().signal);
    assert.equal(await open(), 'missing');
    assert.equal(fs.existsSync(file), false);
    assert.deepEqual(vscode.opened, []);
    fs.writeFileSync(file, 'existing');
    assert.equal(await open(), 'opened');
    assert.deepEqual(vscode.opened, [{ path: file, options: { preview: false } }]);
    const read = vscode.workspace.openTextDocument;
    vscode.workspace.openTextDocument = async uri => { vscode.workspace.isTrusted = false; return read(uri); };
    assert.equal(await open(), null);
    assert.equal(await open(), null);
    assert.equal(vscode.opened.length, 1);
    assert.deepEqual(calls, Array(3).fill(['mcp', 'config', 'codex', '--setup']));
    assert.equal(fs.readFileSync(file, 'utf8'), 'existing');
});
test('Agent setup learns the open folders of a trusted window on this computer, and nothing else', async t => {
    const { vscode, window } = over(t), open = () => window.ask({ kind: 'workspace-folders' }, new AbortController().signal);
    assert.deepEqual(await open(), []);
    const local = path.join(os.tmpdir(), 'airk-open-folder');
    vscode.workspace.workspaceFolders = [{ uri: vscode.Uri.file(local) }, { uri: vscode.Uri.parse('vscode-remote://host/work') }];
    assert.deepEqual(await open(), [local]);
    vscode.workspace.isTrusted = false;
    assert.deepEqual(await open(), []);
});

for (const [name, withdrawal, expected] of [
    ['a refusal of the service', refused('scoped_read_unavailable'), { kind: 'refused', code: 'scoped_read_unavailable', message: 'scoped_read_unavailable.', retryable: false }],
    ['another scope', refused('read_context_changed', { details: { kind: 'changed', what: 'scope' } }), { kind: 'refused', code: 'read_context_changed', message: 'read_context_changed.', retryable: false, details: { kind: 'changed', what: 'scope' } }],
    ['a connection that closed', { status: 'failure', code: 'service_channel_disconnected' }, { kind: 'cut_off' }],
] as const) {
    test(`${name} ends every pending read and original of the window before the page hears of it`, async t => {
        const folder = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'airk-withdrawn-')));
        t.after(() => fs.rmSync(folder, { recursive: true, force: true }));
        fs.mkdirSync(path.join(folder, 'src')); fs.writeFileSync(path.join(folder, 'src', 'csv.rs'), 'text');
        const { vscode, window, answers, ask } = over(t), waiting: ((reply: object) => void)[] = [], heard: number[] = [];
        (window as unknown as { admins: { request(request: { payload: { body: { catalog_page: { request: { kind: string } } } } }): Promise<unknown>; close(): Promise<void> } }).admins = {
            request: async ({ payload }) => ({ current: true, reply: { httpStatus: 200, body: JSON.stringify({ ok: true, result: { page: catalogPage(payload.body.catalog_page.request.kind, { owner: folder }) } }) } }), close: async () => {} };
        const session = window.airkctl.session as unknown as { control(method: object, limit: number, signal: AbortSignal): Promise<object> };
        // The original passed its read, and VS Code still opens the file.
        session.control = async () => code('matched');
        let show!: () => void, opening = false;
        const read = vscode.workspace.openTextDocument;
        vscode.workspace.openTextDocument = async (uri: Parameters<typeof read>[0]) => { opening = true; await new Promise<void>(resolve => { show = resolve; }); return read(uri); };
        ask(1, { kind: 'open-original', at: AT, location: LOCATION, shown: SHOWN });
        await until(() => opening);
        session.control = (_method, _limit, signal) => { signal.addEventListener('abort', () => heard.push(answers().length)); return new Promise(resolve => { waiting.push(resolve); }); };
        ask(2, { kind: 'evidence', request: SEARCH }); ask(3, { kind: 'tree', request: TREE }); ask(4, { kind: 'evidence', request: SEARCH });
        await until(() => waiting.length === 3);
        waiting[2](withdrawal);
        await until(() => answers().length > 0);
        assert.deepEqual(heard, [0, 0, 0], 'every read ended before the page heard of it');
        waiting[0](refused('invalid_arguments')); waiting[1](refused('invalid_arguments')); show();
        await until(() => answers().length === 4);
        assert.deepEqual(answers()[0], [4, expected], 'the page hears the reason first');
        assert.deepEqual(answers().sort(([a], [b]) => a - b).slice(0, 3), [[1, { opened: false, reason: 'AIRK no longer shows this source.' }], [2, { kind: 'signed_out' }], [3, { kind: 'signed_out' }]]);
        assert.deepEqual([vscode.opened, vscode.external], [[], []]);
        // What the page asks from now on has access again, as far as the service gives it.
        session.control = async () => refused('invalid_arguments');
        ask(5, { kind: 'evidence', request: SEARCH });
        await until(() => answers().length === 5);
        assert.equal(answers()[4][1].code, 'invalid_arguments');
    });
}
test('an original whose folder left the list ends the other reads too, and says why', async t => {
    const { window, answers, ask } = over(t);
    let signal: AbortSignal | undefined;
    (window.airkctl.session as unknown as { control(method: object, limit: number, signal: AbortSignal): Promise<object> }).control = (_method, _limit, given) => { signal = given; return new Promise(() => {}); };
    (window as unknown as { admins: object }).admins = { request: async () => ({ current: true, reply: { httpStatus: 200, body: JSON.stringify({ ok: true, result: { page: catalogPage('indexes', { owner: '', tombstone: true }) } }) } }), close: async () => {} };
    ask(1, { kind: 'evidence', request: SEARCH });
    await until(() => signal !== undefined);
    ask(2, { kind: 'open-original', at: AT, location: LOCATION, shown: SHOWN });
    await until(() => answers().length === 1);
    assert.deepEqual(answers(), [[2, { opened: false, reason: 'The folder of this source is no longer approved.', access: 'withdrawn' }]]);
    assert.equal(signal!.aborted, true);
});
test('a session that the service refuses is looked at again, and a late refusal of an earlier one is not', async t => {
    const { window } = over(t), noted: number[] = [], statuses: number[] = [401, 200];
    (window.airkctl as unknown as { noteReadInterruption(): void }).noteReadInterruption = () => { noted.push(statuses.length); };
    (window as unknown as { admins: object }).admins = { request: async (_request: unknown, _context: unknown, onStatus: (status: number) => void) => { onStatus(statuses.shift()!); return { epoch: 1, current: true, reply: { httpStatus: 200, body: '{}' } }; }, close: async () => {} };
    for (const operation of ['catalog.page', 'catalog.page']) { await window.admin({ operation }, 'admin'); }
    assert.deepEqual(noted, [1]);
});

test('a finished setup is the installation that this window finds, with its programs in their own folders', async t => {
    const windows = process.platform === 'win32', mac = process.platform === 'darwin', program = windows ? 'C:\\Users\\u\\AIRK' : '/home/u/airk';
    const [service, cli] = mac ? ['AIRK.app/Contents/MacOS/airksvc', 'AIRK.app/Contents/MacOS/airk'] : windows ? ['service/airksvc.exe', 'bin/airk.exe'] : ['service/airksvc', 'bin/airk'];
    const file = (relative: string) => windows ? `${program}\\${relative.replaceAll('/', '\\')}` : `${program}/${relative}`, locations = { program, data: file('../data'), state: file('../state'), cache: file('../cache'), logs: file('../logs') };
    // The record of the installation, as crates/airk-core writes it, with the fields that setup reads.
    const record = { version: '1.9.201', install_id: '0d'.repeat(16), locations, executables: { airk: { path: service }, airkctl: { path: cli } }, installed_by: { operation_id: '0e'.repeat(16) } };
    const installed = { version: '1.9.201', program, service: file(service), cli: file(cli), shortcut: null };
    for (const [receipt, expected] of [[{}, 'done'], [{ operation_id: '0f'.repeat(16) }, 'failed'], [{ install_id: '0f'.repeat(16) }, 'failed']] as const) {
        const home = fs.mkdtempSync(path.join(os.tmpdir(), 'airk-window-'));
        t.after(() => fs.rmSync(home, { recursive: true, force: true }));
        fs.cpSync(path.join(ROOT, 'images'), path.join(home, 'images'), { recursive: true });
        fs.mkdirSync(path.join(home, 'installer')); fs.writeFileSync(path.join(home, 'installer', 'setup.json'), JSON.stringify(forThisComputer()));
        const { window } = over(t, home), airkctl = window.airkctl as unknown as Record<string, unknown>, step = () => window.state().setup.step;
        airkctl.current = { kind: 'not_installed', predecessor: false, version: '1.9.201' };
        airkctl.check = async () => { airkctl.verified = { state: 'verified', airkctl: file(cli), record }; return airkctl.current = { kind: 'stopped', version: '1.9.201' }; };
        airkctl.setupReceipt = async () => ({ schema: 'airkctl-setup-receipt/1', closed: true, successful: true, operation_id: record.installed_by.operation_id, install_id: record.install_id, receipt: {}, ...receipt });
        const reviewed = { state: 'reviewed', action: 'install', packageVersion: '1.9.201', locations, installed: null, damage: null, blockers: [], needsAcknowledgement: false, summary: '' };
        (window as unknown as { setup: { installer: object } }).setup.installer = { release: async () => {}, run: async ({ kind }: { kind: string }) => ({ exitCode: 0, output: '', folder: home, result: kind === 'review' ? reviewed : { state: 'complete', action: 'install', packageVersion: '1.9.201', locations, installed } }) };
        await window.act({ kind: 'setup-review' });
        const review = step();
        assert.ok(review.kind === 'reviewed');
        await window.act({ kind: 'setup-approve', review: review.id, action: 'install', acknowledged: false, shortcut: { kind: 'none' } });
        assert.equal(step().kind, expected, JSON.stringify(step()));
        assert.deepEqual(window.state().setup.installed, { version: '1.9.201', program }, 'the page names the folder of the installation');
    }
});

test('the AIRK 1.9 warning links to the separate installer and the instructions', async t => {
    const { vscode, window } = over(t);
    const airkctl = window.airkctl as unknown as { current: object; listeners: Set<(state: object) => void> };
    vscode.answer = () => 'Download AIRK 1.10';
    airkctl.current = { kind: 'incompatible', reason: 'unsupported_commands', airkctlVersion: '1.9.14', extensionVersion: '1.10.0', installed: 'older' };
    for (const listener of airkctl.listeners) { listener(airkctl.current); }
    await settled();
    assert.equal(window.state().setup.offer, 'standalone');
    assert.deepEqual(vscode.messages, [{ kind: 'warning', text: 'AIRK 1.9 is installed. This extension cannot use or upgrade it. Download and run the AIRK 1.10 installer for this computer, then return to VS Code and choose Check again.', choices: ['Download AIRK 1.10', 'View instructions', 'Not now'] }]);
    assert.deepEqual(vscode.external, ['https://airk.ioka.io/#downloads']);
});

test('the pages are told that the package is not read yet, before they are told what it offers', async t => {
    const { vscode, window } = over(t), view = new FakeView();
    vscode.providers.get('airk.folders')!.provider.resolveWebviewView(view); view.webview.send({ type: 'ready' });
    let found!: () => void;
    const { setup, airkctl } = window as unknown as { setup: { host: { bundle(): Promise<object> }; stateChanged(): void }; airkctl: { current: object; listeners: Set<(state: object) => void> } };
    setup.host.bundle = () => new Promise(resolve => { found = () => resolve({ kind: 'absent' }); });
    airkctl.current = { kind: 'not_installed', predecessor: false, version: '1.9.201' };
    for (const listener of airkctl.listeners) { listener(airkctl.current); }
    const last = () => view.webview.posts.at(-1).state.setup;
    assert.deepEqual([last().offer, last().bundle, last().unavailable], ['install', 'unknown', undefined]);
    assert.deepEqual([vscode.status.text, vscode.status.command, vscode.messages], ['$(sync~spin) AIRK', 'airk.showOutput', []]);
    found(); await until(() => last().bundle === 'absent');
    assert.deepEqual([last().unavailable, vscode.status.command], ['This development build has no AIRK setup.', 'airk.openHelp']);
    await until(() => vscode.messages.length === 1);
});

test('the Workbench knows the file of the active editor and whether it is saved', async t => {
    const { vscode } = await opened(t), view = new FakeView(), file = path.resolve('/work/app/retry.rs');
    const document = { uri: { scheme: 'file', fsPath: file }, isDirty: false }, posts = () => view.webview.posts.filter(post => post.type === 'active').map(post => post.file);
    vscode.providers.get('airk.workbench')!.provider.resolveWebviewView(view);
    view.webview.send({ type: 'ready' });
    vscode.window.activeTextEditor = { document }; vscode.editor.fire();
    document.isDirty = true; vscode.edited.fire(); vscode.edited.fire();
    document.isDirty = false; vscode.saved.fire();
    vscode.window.activeTextEditor = { document: { uri: { scheme: 'untitled', fsPath: 'Untitled-1' }, isDirty: true } }; vscode.editor.fire();
    assert.deepEqual(posts(), [null, { path: file, unsaved: false }, { path: file, unsaved: true }, { path: file, unsaved: false }, null]);
});

test('Map change without a file in an editor explains itself', async t => {
    const { vscode } = await opened(t, { later: '1.9.201:install' });
    await vscode.registered.get('airk.mapChange')!();
    assert.deepEqual(vscode.messages.map(item => item.text), ['Open a saved file first. Map change starts from a symbol or a line in it.']);
});

test('#11 returning focus to VS Code notifies both the folders sidebar and the open Admin tab', async t => {
    const { vscode } = await opened(t, { later: '1.9.201:install' });
    const folders = new FakeView();
    vscode.providers.get('airk.folders')!.provider.resolveWebviewView(folders);
    folders.webview.send({ type: 'ready' });
    await vscode.registered.get('airk.openAdmin')!();
    const [admin] = vscode.panels;
    admin.webview.send({ type: 'ready' });
    const beforeFolders = folders.webview.posts.filter(post => post.type === 'changed').length;
    const beforeAdmin = admin.webview.posts.filter(post => post.type === 'changed').length;
    vscode.focus.fire({ focused: true });
    assert.equal(folders.webview.posts.filter(post => post.type === 'changed').length, beforeFolders + 1);
    assert.equal(admin.webview.posts.filter(post => post.type === 'changed').length, beforeAdmin + 1);
});

test('each state has one status text and one step', async t => {
    const { module: { advice, serviceView } } = await opened(t), state = (kind: string, more: object = {}) => ({ kind, version: '1.9.201', ...more }) as unknown as AirkctlState;
    const incompatible = (installed: string) => state('incompatible', { installed, airkctlVersion: installed === 'newer' ? '1.10.0' : '1.9.12', extensionVersion: '1.9.201' });
    for (const [given, starting, text, command, step] of [
        [state('ready', { health: { instance: 'c'.repeat(32) } }), false, 'AIRK', 'airk.openWorkbench', undefined], [state('checking'), false, 'AIRK', 'airk.showOutput', undefined],
        [state('stopped'), false, 'AIRK: stopped', 'airk.startService', undefined], [state('stopped'), true, 'AIRK: starting', 'airk.showOutput', undefined],
        [state('updating'), false, 'AIRK: updating', 'airk.showOutput', undefined], [state('unverified', { code: 'digest', detail: '' }), false, 'AIRK: repair', 'airk.setup', 'Review repair'],
        [incompatible('older'), false, 'AIRK: upgrade', 'airk.setup', 'Review upgrade'], [incompatible('newer'), false, 'AIRK: update extension', 'airk.updateExtension', 'Update extension'],
        [state('unverified', { code: 'digest', detail: '', version: '1.10.0', installed: 'newer' }), false, 'AIRK: update extension', 'airk.updateExtension', 'Update extension'],
        [state('refused', { error: { code: 'busy', message: '' } }), false, 'AIRK: check', 'airk.checkAgain', 'Check again'],
    ] as const) {
        const found = advice(given, starting, { bundle: 'present' });
        assert.deepEqual([found.text, found.command, found.step], [text, command, step], given.kind);
        // Without an installer only the offers of setup change.
        const without = advice(given, starting, { bundle: 'absent', unavailable: 'This development build has no AIRK setup.' });
        assert.deepEqual([without.command, without.step], command === 'airk.setup' ? ['airk.openHelp', 'Help'] : [command, step], given.kind);
        // Before the package is read there is neither an offer nor a notification for them.
        const early = advice(given, starting, { bundle: 'unknown' });
        assert.deepEqual([early.command, early.step, early.notify], command === 'airk.setup' ? ['airk.showOutput', undefined, undefined] : [command, step, found.notify], given.kind);
    }
    assert.deepEqual(serviceView(state('ready', { health: { instance: 'c'.repeat(32) } }), false), { kind: 'ready', sentence: 'AIRK 1.9.201 is running.', starting: false, instance: 'c'.repeat(32) });
    assert.equal(serviceView(state('unverified', { code: 'digest', detail: '', version: '1.10.0', installed: 'newer' }), false).sentence, 'The installed AIRK 1.10.0 is damaged (digest), and it is newer than this extension. Update the extension to repair it.');
    assert.equal(serviceView(incompatible('newer'), false).sentence, 'AIRK 1.10.0 is newer than this extension 1.9.201 can use. Update the extension.');
});
