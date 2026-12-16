// SPDX-License-Identifier: Apache-2.0
// Private VS Code development host for Management's editor-owned dialogs.
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');

async function activateReturnFixture(context, vscode, descriptor) {
    const native = JSON.parse(await fs.readFile(descriptor, 'utf8'));
    const output = path.join(__dirname, 'out');
    const { spawn } = require('node:child_process');
    const { createHash } = require('node:crypto');
    const { AirkctlSession } = require(path.join(output, 'airkctl/session.js'));
    const { WindowScope, libraryCommands } = require(path.join(output, 'airkctl/features/windowScope.js'));
    const { registerManagementVscode } = require(path.join(output, 'management/index.js'));
    const { registerWorkbenchVscode } = require(path.join(output, 'workbench/index.js'));
    assert.match(native.indexId, /^idx_[a-f0-9]{32}$/);
    assert.match(native.project, /^prj_[a-f0-9]{32}$/);
    assert.equal(await fs.realpath(native.cli), await fs.realpath(path.join(native.control, '../program/runtime/airk.exe')));
    assert.match(native.cliSha256, /^[0-9a-f]{64}$/i);
    assert.equal(createHash('sha256').update(await fs.readFile(native.cli)).digest('hex'), native.cliSha256.toLowerCase());
    const folder = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
    assert.ok(folder && await fs.realpath(folder) === await fs.realpath(native.folder), 'The test editor must open the private indexed folder');
    const env = { ...process.env };
    if (native.followUp) {
        const scratch = await fs.realpath(native.scratch);
        for (const key of ['COPILOT_HOME', 'CODEX_HOME', 'CLAUDE_CONFIG_DIR']) {
            const target = await fs.realpath(native.agentHomes[key]);
            assert.equal(path.dirname(target), scratch, 'Agent homes must stay inside the private service scratch');
            env[key] = target;
        }
    }
    const session = new AirkctlSession({ clientVersion: native.version, launch(image) {
        return spawn(image.path, ['--service-runtime-dir', native.control, 'session'],
            { cwd: folder, env, stdio: 'pipe', windowsHide: true });
    } });
    context.subscriptions.push(session);
    session.bind({ path: native.cli, version: native.version, sha256: native.cliSha256.toLowerCase() });
    const live = await session.control('health');
    assert.equal(live.observation?.instance, native.instance);
    const windowScope = new WindowScope(session, () => session.hello?.capabilities, context.workspaceState,
        () => ({ command: native.cli, installDir: path.dirname(path.dirname(native.cli)), root: folder }),
        () => {}, libraryCommands(session));
    await windowScope.selectTransient([native.project], [native.indexId]);
    await windowScope.readSearchScope();
    const owner = { windowScope, trusted: () => vscode.workspace.isTrusted };
    let wireWrites = Promise.resolve();
    const record = row => {
        if (!native.followUp) return;
        wireWrites = wireWrites.then(() => fs.appendFile(path.join(path.dirname(native.trace), 'management-wire.jsonl'), JSON.stringify(row) + '\n'));
        return wireWrites;
    };
    if (native.followUp) {
        const call = session.adminCall.bind(session);
        session.adminCall = async (identity, operation, input, options) => {
            const reply = await call(identity, operation, input, options);
            await record('body' in reply ? { operation, input, status: reply.httpStatus, output: JSON.parse(reply.body) }
                : { operation, input, status: reply.httpStatus, transport: true, diagnostic: reply.message });
            return reply;
        };
        const invoke = session.json.bind(session);
        session.json = async (argv, options) => {
            const result = await invoke(argv, options);
            if (argv[0] === 'agents') await record({ operation: 'agents.' + argv[1], argv, output: result, ok: true });
            return result;
        };
    }
    const oneShotJson = async (argv, options = {}) => {
        const { execFile } = require('node:child_process');
        return new Promise((resolve, reject) => {
            const child = execFile(native.cli, ['--service-runtime-dir', native.control, ...argv, '--output', 'json'],
                { cwd: folder, env, windowsHide: true, timeout: 25000 }, (error, stdout) => {
                    if (error) { reject(error); return; }
                    try {
                        const output = JSON.parse(stdout);
                        if (native.followUp && argv[0] === 'index' && argv[1] === 'status' && argv[2] === '--index') {
                            record({ operation: 'indexes.status', input: { index_id: argv[3] }, argv, output, transport: 'cli' })
                                .then(() => resolve(output), reject);
                        } else resolve(output);
                    } catch (failure) { reject(failure); }
                });
            child.stdin.end(options.input);
        });
    };
    const airkctl = { session, oneShotJson, state: { kind: 'ready', health: { instance: native.instance }, capabilities: session.hello?.capabilities },
        onDidChangeState: () => ({ dispose() {} }) };
    const channel = vscode.window.createOutputChannel('Isolated AIRK Management');
    const management = registerManagementVscode(context, owner, airkctl,
        () => workbench.openFeedback(), (...args) => workbench.addScreenEvidence(...args));
    const workbench = registerWorkbenchVscode(context, owner, airkctl, channel, management.focusIndex);
    context.subscriptions.push(channel, workbench, management);
    let recording = Promise.resolve();
    function snapshot() {
        const tab = vscode.window.tabGroups.activeTabGroup.activeTab;
        const received = { tab: tab?.label, view: tab?.input?.viewType,
            selection: windowScope.managementSelection(), identity: windowScope.identity(), folder };
        recording = recording.then(() => fs.appendFile(native.trace, JSON.stringify(received) + '\n'));
        return recording;
    }
    context.subscriptions.push(vscode.window.tabGroups.onDidChangeTabs(() => { void snapshot(); }),
        windowScope.onDidChange(() => { void snapshot(); }));
    if (native.followUp) {
        await vscode.commands.executeCommand('airk.management2.open');
        return;
    }
    await vscode.commands.executeCommand('airk.workbench2.open');
    const openManagement = path.join(path.dirname(native.trace), 'open-management');
    const trigger = require('node:fs').watch(path.dirname(native.trace), (_event, filename) => {
        if (filename !== path.basename(openManagement)) return;
        trigger.close();
        void vscode.commands.executeCommand('airk.management2.open').then(snapshot, async error => {
            await fs.writeFile(path.join(__dirname, 'return-command-error.txt'), String(error), { flag: 'wx' });
        });
    });
    context.subscriptions.push({ dispose: () => trigger.close() });
    await snapshot();
}

async function activate(context) {
    const vscode = require('vscode');
    assert.equal(context.extensionMode, vscode.ExtensionMode.Development);
    if (process.env.AIRK_MANAGEMENT_RETURN_DESCRIPTOR) {
        try { return await activateReturnFixture(context, vscode, process.env.AIRK_MANAGEMENT_RETURN_DESCRIPTOR); }
        catch (error) {
            await fs.writeFile(path.join(__dirname, 'return-activation-error.txt'), error.message, { flag: 'wx' });
            throw error;
        }
    }
    const output = path.join(__dirname, 'out');
    const { ManagementController } = require(path.join(output, 'management/panel.js'));
    const instance = '11'.repeat(16);
    const identity = { serviceInstance: instance };
    const subscription = () => ({ dispose() {} });
    const session = {
        hello: { serviceInstance: instance },
        alignAdminService() {}, captureAdmin: () => identity,
        adminCurrent: candidate => candidate === identity, async adminClose() {},
        async json(args) {
            assert.deepEqual(args.slice(0, 2), ['agents', 'list'], 'Capture must remain read-only');
            return { entries: [{ agent: 'codex', status: 'ok' }], capturedReport: 'x'.repeat(1024 * 1024 + 1) };
        },
        async adminCall(candidate, operation, _body, options) {
            assert.equal(candidate, identity);
            assert.equal(options.admit(), true);
            const result = operation === 'agents.endpoint'
                ? { status: 'agent_endpoint', endpoint: { url: 'http://127.0.0.1:8989/mcp', state: 'ready' }, manual: [] }
                : { status: 'agent_settings', document: { path: 'C:/Fixture/settings.conf', section: '', revision: 'cd'.repeat(8),
                    digest: 'ab'.repeat(32), exists: true, entries: [], sections: [], problems: [] } };
            options.onStatus?.(200);
            return { httpStatus: 200, body: JSON.stringify({ schema: 'airk-admin/1', ok: true, operation, result }) };
        },
    };
    const windowScope = { onDidChange: subscription, async loadChoices() {}, searchScopeChoices: () => undefined, managementSelection: () => undefined };
    const controller = new ManagementController(context, { windowScope }, {
        state: { kind: 'ready', health: { instance } }, onDidChangeState: subscription, session,
        async oneShotJson() { assert.fail('This capture does not run a native command'); },
    }, async () => {});
    context.subscriptions.push(controller);
    await controller.open('agents');
}

async function testReturn(ui, helpers, fixture, destination, checkSignIn) {
    const management = '!!document.querySelector("#navigation")';
    const workbench = '!!document.querySelector(".wk-project-tree") && document.title === "AIRK Workbench"';
    const tabs = '.tabs-container .tab.active';
    const visibleTab = title => 'document.querySelector(' + JSON.stringify(tabs) + ')?.textContent.includes(' + JSON.stringify(title) + ')';
    async function active(title) {
        await helpers.until(async () => {
            await checkSignIn();
            return (await ui.workbench(visibleTab(title)))?.value;
        }, 'active editor tab ' + title, 20_000);
    }
    async function observedScope(title, after = 0) {
        return helpers.until(async () => {
            const data = await fs.readFile(fixture.trace, 'utf8').catch(error => {
                if (error.code !== 'ENOENT') throw error;
                return '';
            });
            const rows = data.trim().split('\n').filter(Boolean).map(line => JSON.parse(line));
            const match = rows.slice(after).find(row => row.tab === title);
            return match ? { row: match, count: rows.length } : undefined;
        }, 'native scope in ' + title, 20_000);
    }
    const back = 'document.querySelector(\'#navigation button[aria-label="Back to Workbench"]\')';
    async function returnFrom(kind, previous) {
        await active('AIRK Management');
        const before = await observedScope('AIRK Management', previous);
        const rail = await helpers.until(() => ui.document(management, 'document.querySelectorAll("#navigation button").length'),
            'Management navigation for ' + kind, 16_000);
        assert.equal(rail.value, kind === 'selected folder' ? 4 : 9);
        assert.deepEqual(before.row.selection.index_ids, [fixture.indexId]);
        assert.deepEqual(before.row.selection.project_ids, [fixture.project]);
        await ui.dispatch(management, '!!' + back, back + '.click(); true');
        await active('AIRK Workbench');
        const after = await observedScope('AIRK Workbench', before.count);
        const receiving = await helpers.until(() => ui.document(workbench, 'document.title'), 'receiving Workbench panel', 16_000);
        assert.equal(receiving.value, 'AIRK Workbench');
        assert.deepEqual(after.row.selection, before.row.selection);
        assert.equal(after.row.identity, before.row.identity);
        assert.equal(after.row.folder, before.row.folder);
        return { kind, before: before.row, after: after.row, count: after.count };
    }

    await active('AIRK Workbench');
    const initial = await observedScope('AIRK Workbench');
    await fs.writeFile(path.join(path.dirname(fixture.trace), 'open-management'), '', { flag: 'wx' });
    const full = await returnFrom('full', initial.count);

    const branch = '[...document.querySelectorAll(".wk-project-tree details")].find(node => '
        + 'node.querySelector(":scope > summary")?.innerText.includes(' + JSON.stringify(fixture.indexName) + '))';
    await helpers.until(() => ui.document(workbench, '!!(' + branch + ')').then(result => result?.value), 'named index in the Workbench tree', 20_000);
    await ui.dispatch(workbench, '!!(' + branch + ')',
        '{ const detail = ' + branch + '; for (let current = detail; current; current = current.parentElement?.closest("details")) current.open = true; true; }');
    const manage = '[...(' + branch + ').querySelectorAll("button")].find(node => node.getClientRects().length && '
        + '[node.textContent.trim(),node.title,node.getAttribute("aria-label")].includes("Manage index"))';
    await helpers.until(() => ui.document(workbench, '!!(' + manage + ')').then(result => result?.value), 'Manage index action', 20_000);
    await ui.dispatch(workbench, '!!(' + manage + ')', '(' + manage + ').click(); true');
    const focused = await returnFrom('selected folder', full.count);
    await fs.writeFile(path.join(destination, 'back-to-workbench.json'), JSON.stringify({
        nativeInstance: fixture.instance, focusedIndex: fixture.indexName, full, focused,
    }, null, 2) + '\n', { flag: 'wx' });
    console.log('Active Workbench tab and exact native scope passed both Back to Workbench paths');
}

async function testFollowUp(ui, helpers, fixture, destination, checkSignIn, root) {
    const { pathToFileURL } = require('node:url');
    const load = name => import(pathToFileURL(path.join(root, 'scripts', 'ui-review', name)).href);
    const { view, operation, received } = await load('management-service-journey.mjs');
    const { managementFollowUp } = await load('management-followup-journeys.mjs');
    const panel = '!!document.querySelector("#navigation") && !!document.querySelector("#shared-management")';
    async function observed(expression) {
        await helpers.until(async () => {
            await checkSignIn();
            return (await ui.document(panel, 'Boolean(' + expression + ')'))?.value;
        }, expression, 16000);
    }
    async function evaluate(expression) {
        if (/\.click\(|\.dispatchEvent\(|Object\.defineProperty|(?:\.value|\.open|\.checked)\s*=(?!=)/.test(expression)) {
            await ui.dispatch(panel, 'true', '(() => {' + expression + '; return true;})()');
            return true;
        }
        return (await ui.document(panel, expression))?.value;
    }
    await observed('!!document.querySelector("#navigation [aria-current=page]")');
    const page = { evaluate, observed };
    const port = view(page);
    const destinations = { indexes: 'Indexes and sources', jobs: 'Jobs and logs', service: 'Service and recovery',
        agents: 'Agents', records: 'Record settings', scoring: 'Local scoring status', workspace: 'Workspaces' };
    async function wire() {
        const text = await fs.readFile(path.join(destination, 'management-wire.jsonl'), 'utf8').catch(error => {
            if (error.code === 'ENOENT') return '';
            throw error;
        });
        return text.slice(0, text.lastIndexOf('\n') + 1).split('\n').filter(Boolean).map(line => JSON.parse(line));
    }
    async function ownerObservation(operation, match = () => true) {
        return helpers.until(async () => (await wire()).findLast(row => row.operation === operation && match(row.output)),
            'private native ' + operation, 16000);
    }
    const { watch } = require('node:fs');
    let wake;
    const watcher = watch(destination, (_event, filename) => {
        if (filename === 'management-wire.jsonl') wake?.();
    });
    function waitWire(remaining) {
        return new Promise(resolve => {
            const complete = () => { clearTimeout(timer); wake = undefined; resolve(); };
            // A write can arrive after wire() returns and before the observer starts waiting.
            const timer = setTimeout(complete, Math.max(0, Math.min(1_000, remaining)));
            wake = complete;
        });
    }
    const controls = [];
    try {
        await managementFollowUp({ ...port, page, wire, waitWire, ownerObservation,
            async goto(name) {
                const label = destinations[name];
                await port.click(label, '#navigation button');
                await observed('document.querySelector("#navigation [aria-current=page]")?.getAttribute("aria-label") === ' + JSON.stringify(label));
            },
        }, fixture, 'editor', controls, { operation, received });
    } finally {
        watcher.close();
        await fs.writeFile(path.join(destination, 'management-editor-followup.json'),
            JSON.stringify({ instance: fixture.instance, controls }, null, 2) + '\n', { flag: 'wx' });
    }
}

async function launch() {
    const [editor, destination] = process.argv.slice(2);
    assert.equal(process.env.AIRK_MANAGEMENT_VISIBLE_CAPTURE, '1', 'Run only in the scheduled private editor capture slot');
    assert.equal(process.argv.length, 4);
    const root = path.resolve(__dirname, '../../..');
    const allowed = path.join(root, 'temp', 'management-review');
    const directory = path.resolve(destination);
    assert.equal(path.dirname(directory), allowed);
    assert.equal(await fs.realpath(directory), directory);
    assert.deepEqual(await fs.readdir(directory), []);
    const out = path.join(root, 'packages', 'vscode', 'out');
    assert.equal(await fs.realpath(out), out);
    await fs.access(path.join(out, '.compile-receipt.json'));
    const product = JSON.parse(await fs.readFile(path.join(root, 'packages', 'vscode', 'package.json'), 'utf8'));
    const development = path.join(directory, 'extension');
    const returnTest = process.env.AIRK_MANAGEMENT_RETURN_DESCRIPTOR;
    const realFixture = returnTest ? JSON.parse(await fs.readFile(returnTest, 'utf8')) : undefined;
    const folder = realFixture?.folder ?? path.join(directory, 'Coastal Atlas');
    await fs.mkdir(development);
    if (!realFixture) await fs.mkdir(folder);
    await fs.copyFile(__filename, path.join(development, 'extension.cjs'));
    await fs.cp(out, path.join(development, 'out'), { recursive: true, errorOnExist: true, force: false });
    await fs.cp(path.join(root, 'packages', 'vscode', 'images'), path.join(development, 'images'), { recursive: true, errorOnExist: true, force: false });
    for (const name of product.files.filter(file => file.startsWith('node_modules/'))) {
        assert.ok(name.split('/').every(part => /^[a-z0-9_.@-]+$/i.test(part) && part !== '.' && part !== '..'));
        const target = path.join(development, name);
        await fs.mkdir(path.dirname(target), { recursive: true });
        await fs.copyFile(path.join(root, 'packages', 'vscode', name), target);
    }
    await fs.writeFile(path.join(development, 'package.json'), JSON.stringify({
        name: product.name, publisher: product.publisher, version: product.version, engines: product.engines,
        activationEvents: ['onStartupFinished'], main: 'extension.cjs',
        contributes: { ...(returnTest ? { commands: product.contributes.commands.filter(command =>
            command.command === 'airk.management2.open' || command.command === 'airk.workbench2.open') } : {}),
            configuration: { title: 'AIRK', properties: {
            'airk.appearance': { type: 'string', enum: ['dark', 'light'], default: 'dark' },
        } } },
    }), { flag: 'wx' });
    const helpers = require(path.join(root, 'scripts', 'editor-ui.cjs'));
    const { launchWindowsBrowserJob } = await import('../../ui/test/windowsBrowserJob.mjs');
    const executable = await fs.realpath(editor);
    const scenes = [
        { name: 'confirm-repair', button: 'Repair connections', modal: '.monaco-dialog-box', text: 'Repair AIRK entries in the open workspace?' },
        { name: 'save-observations', button: 'Save all', modal: '.quick-input-widget', text: 'Save' },
        { name: 'clipboard-limit', button: 'Copy all', modal: '.notifications-toasts', text: 'This management export exceeds 1 MiB' },
    ];
    const sizes = [['panel', 1280, 800], ['browser', 1520, 1000]];
    for (const mode of returnTest ? ['dark'] : ['dark', 'light']) {
        const profile = path.join(directory, mode, 'profile');
        const settings = path.join(profile, 'User');
        await fs.mkdir(settings, { recursive: true });
        await fs.writeFile(path.join(settings, 'settings.json'), JSON.stringify({
            'airk.appearance': mode, 'workbench.colorTheme': mode === 'dark' ? 'Dark Modern' : 'Light Modern',
            'window.dialogStyle': 'custom', 'files.simpleDialog.enable': true, 'workbench.startupEditor': 'none', 'workbench.tips.enabled': false,
            'security.workspace.trust.enabled': false, 'workbench.enableExperiments': false,
            'telemetry.telemetryLevel': 'off', 'update.mode': 'none', 'extensions.autoUpdate': false,
            'extensions.autoCheckUpdates': false, 'github.gitAuthentication': false, 'git.enabled': false, 'chat.disableAIFeatures': true,
        }), { flag: 'wx' });
        const environment = helpers.privateClientEnvironment(helpers.privateEditorEnvironment(process.env), path.join(profile, 'client'));
        environment.COPILOT_HOME = path.join(profile, 'client', '.copilot');
        for (const key of Object.keys(environment)) if (key.startsWith('ORCA_')) delete environment[key];
        delete environment.NODE_OPTIONS;
        const processEnvironment = process.env;
        const observation = {};
        let job;
        try {
            process.env = environment;
            job = launchWindowsBrowserJob(executable, [
            '--new-window', '--disable-workspace-trust', '--user-data-dir', profile, '--extensions-dir', path.join(profile, 'extensions'),
            '--shared-data-dir', path.join(profile, 'shared'), '--extensionDevelopmentPath=' + development,
            '--disable-updates', '--disable-telemetry', '--skip-welcome', '--skip-release-notes',
                '--disable-extension', 'vscode.github-authentication', '--disable-extension', 'vscode.microsoft-authentication',
                '--disable-extension', 'vscode.github', '--disable-extension', 'vscode.git',
            '--remote-debugging-port=0', '--remote-debugging-address=127.0.0.1', folder,
            ], observation);
        } finally {
            process.env = processEnvironment;
        }
        let ui;
        try {
            const debug = await helpers.until(() => fs.readFile(path.join(profile, 'DevToolsActivePort'), 'utf8')
                .catch(error => { if (!['ENOENT', 'EBUSY'].includes(error.code)) throw error; }), 'private Management renderer', 25_000);
            const port = Number(debug.split(/\r?\n/)[0]);
            assert.ok(Number.isInteger(port) && port > 0 && port < 65536);
            ui = await helpers.editorUi(port, Date.now() + (realFixture?.followUp ? 600_000 : 60_000));
            const workbench = await helpers.until(() => ui.workbench('document.title'), 'VS Code workbench', 20_000);
            const windowRead = async expression => (await ui.workbench(expression))?.value;
            const theme = mode === 'dark' ? 'vs-dark' : 'vs';
            await helpers.until(() => windowRead('document.querySelector(".monaco-workbench")?.classList.contains('
                + JSON.stringify(theme) + ')'), mode + ' editor palette', 15_000);
            const panel = '!!document.querySelector("#shared-management")';
            const panelRead = async expression => (await ui.document(panel, expression))?.value;
            const button = label => '[...document.querySelectorAll("button")].find(el => el.textContent.trim() === '
                + JSON.stringify(label) + ' && !el.disabled && el.getClientRects().length)';
            const checkSignIn = async () => {
                assert.equal(await windowRead('/(?:Sign in to (?:Microsoft|GitHub)|Microsoft account|0x80860010)/i.test(document.body.innerText)'), false,
                    'A sign-in prompt appeared in the private editor');
            };
            const click = async label => {
                const target = button(label);
                await helpers.until(() => panelRead('!!(' + target + ')'), label, 15_000);
                await ui.dispatch(panel, '!!(' + target + ')', '(' + target + ').click(); true');
            };
            if (realFixture) {
                if (realFixture.followUp) await testFollowUp(ui, helpers, realFixture, directory, checkSignIn, root);
                else await testReturn(ui, helpers, realFixture, directory, checkSignIn);
                continue;
            }
            await helpers.until(async () => {
                await checkSignIn();
                return panelRead('document.body.dataset.airkAppearance === ' + JSON.stringify(mode)
                    + ' && !!document.querySelector("#navigation [aria-current=page]")');
            }, 'Management navigation and appearance', 20_000);
            for (const [index, scene] of scenes.entries()) {
                await checkSignIn();
                if (index === 0) await click('Review repairs');
                else await panelRead('document.getElementById("management-export").open = true');
                if (scene.name === 'clipboard-limit') {
                    const large = await panelRead(`[...document.querySelectorAll('#shared-management details pre')]
                        .some(element => element.textContent.includes('"capturedReport"') && element.textContent.includes('x'.repeat(1024 * 1024 + 1)))`);
                    assert.equal(large, true, 'The active observation must exceed the clipboard limit before the Copy action');
                }
                await click(scene.button);
                const selector = '[...document.querySelectorAll(' + JSON.stringify(scene.modal) + ')]'
                    + '.some(node => node.getClientRects().length && node.innerText.includes(' + JSON.stringify(scene.text) + '))';
                try {
                    await helpers.until(async () => {
                        await checkSignIn();
                        return windowRead(selector);
                    }, scene.name, 15_000);
                } catch (error) {
                    const visible = await windowRead(`[...document.querySelectorAll('.quick-input-widget,.monaco-dialog-box,.notifications-toasts')]
                        .filter(node => node.getClientRects().length).map(node => node.innerText.slice(0, 350))`).catch(() => undefined);
                    throw Error(scene.name + ' did not open its expected editor control: ' + JSON.stringify(visible), { cause: error });
                }
                await checkSignIn();
                const saveInput = 'document.querySelector(".quick-input-widget input:focus")';
                const exampleDestination = 'C:\\Projects\\Coastal Atlas\\exports\\airk-management-observations.json';
                if (scene.name === 'save-observations') {
                    const dialog = await helpers.until(async () => {
                        const result = await ui.workbench('!!(' + saveInput + ')');
                        return result?.value ? result : undefined;
                    }, 'focused native save destination', 8000);
                    await dialog.client.evaluate(dialog.context, '(' + saveInput + ').select()');
                    await dialog.client.call('Input.insertText', { text: exampleDestination });
                    await helpers.until(() => windowRead(saveInput + '?.value === ' + JSON.stringify(exampleDestination)),
                        'fictional native save destination', 8000);
                }
                for (const [size, width, height] of sizes) {
                    await workbench.client.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
                    await windowRead('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true))))');
                    if (scene.name === 'save-observations') {
                        assert.equal(await windowRead(saveInput + '?.value'), exampleDestination);
                        const suggestions = await windowRead('document.querySelector(".quick-input-widget")?.innerText');
                        assert.doesNotMatch(suggestions, /(?:\bUsers[\\/]|\bAppData\b|\bmanagement-review\b|\bwb-ui-)/i,
                            'The save dialog must settle without suggestions from the local capture path');
                    }
                    const shot = await workbench.client.call('Page.captureScreenshot', { format: 'png' });
                    const file = path.join(directory, 'editor-native-' + scene.name + '-' + mode + '-' + size + '.png');
                    await fs.writeFile(file, Buffer.from(shot.data, 'base64'), { flag: 'wx' });
                    console.log(file);
                }
                for (const type of ['keyDown', 'keyUp']) await workbench.client.call('Input.dispatchKeyEvent', {
                    type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27,
                });
                if (index < scenes.length - 1) await helpers.until(() => windowRead('!(' + selector + ')'), 'dismissed ' + scene.name, 8000);
            }
        } finally {
            ui?.close();
            await job.drain(true);
            assert.equal(observation.job_drained, true);
        }
    }
}

if (require.main === module) launch().catch(error => { console.error(error); process.exitCode = 1; });
else exports.activate = activate;
