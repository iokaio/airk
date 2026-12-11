// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { cp, mkdir, readFile, readdir, realpath, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath, pathToFileURL } from 'node:url';
import uiHelpers from '../editor-ui.cjs';
import unattended from '../integrated-suite/unattended-editor.cjs';
import { launchWindowsBrowserJob } from '../../packages/ui/test/windowsBrowserJob.mjs';

const [executable, directory, selection] = process.argv.slice(2);
assert.ok(executable && path.isAbsolute(executable) && directory);
assert.ok(selection === undefined || ['--follow-up', '--save-only', '--reconnect-only', '--reconnect-confirmations', '--import-only', '--audit-only', '--management-audit', '--management-activity', '--workbench-full-access'].includes(selection));
const reconnectConfirmations = selection === '--reconnect-confirmations';
const reconnect = selection === '--reconnect-only' || reconnectConfirmations;
const managementAudit = selection === '--management-audit' || selection === '--management-activity';
const fullAccessReview = selection === '--workbench-full-access';
if (selection) assert.match(process.env.AIRK_HOST_REVIEW_SID ?? '', /^S-1-5-21-\d+-\d+-\d+-\d+$/);
const code = await realpath(executable);
assert.equal(path.basename(code).toLowerCase(), 'code.exe');
const output = await realpath(directory);
const temporary = await realpath('temp');
const relative = path.relative(temporary, output);
assert.match(relative, /^host-visible[a-z0-9-]*$/);
assert.deepEqual(await readdir(output), []);
const fixtureSource = fileURLToPath(new URL('./host-console-fixture', import.meta.url));
const extension = fileURLToPath(new URL('../../packages/vscode/', import.meta.url));
const fixture = path.join(output, 'fixture-extension');
await cp(fixtureSource, fixture, { recursive: true, force: false, errorOnExist: true });
if (managementAudit || fullAccessReview) {
    // The editor driver only admits webviews belonging to the AIRK identity prefix.
    const manifest = path.join(fixture, 'package.json');
    const value = JSON.parse(await readFile(manifest, 'utf8'));
    await writeFile(manifest, JSON.stringify({ ...value, publisher: 'iokaio' }));
}
await cp(path.join(extension, 'out'), path.join(fixture, 'out'), { recursive: true, force: false, errorOnExist: true });
await cp(path.join(extension, 'node_modules', 'jsonc-parser'), path.join(fixture, 'node_modules', 'jsonc-parser'),
    { recursive: true, force: false, errorOnExist: true });
const workspace = path.join(output, 'Coastal Atlas');
await mkdir(workspace);
const observations = [];
const saveFailures = [];

for (const [palette, theme] of [['dark', 'Dark Modern'], ['light', 'Light Modern']]) {
    const parent = path.join(output, palette);
    const profile = path.join(parent, 'profile');
    const extensions = path.join(parent, 'extensions');
    const shared = path.join(parent, 'shared');
    await mkdir(parent);
    await mkdir(profile);
    await mkdir(extensions);
    await mkdir(shared);
    const user = path.join(profile, 'User');
    await mkdir(user);
    await writeFile(path.join(user, 'settings.json'), JSON.stringify({
        ...unattended.trustSettings(), 'window.titleBarStyle': 'custom',
        'workbench.colorTheme': theme, 'window.autoDetectColorScheme': false, 'airk.appearance': palette,
        'update.mode': 'none', 'telemetry.telemetryLevel': 'off', 'extensions.autoCheckUpdates': false,
        'extensions.autoUpdate': false, 'workbench.startupEditor': 'none', 'chat.disableAIFeatures': true,
        'git.enabled': false, 'github.gitAuthentication': false, 'workbench.enableExperiments': false,
        'workbench.tips.enabled': false, 'files.simpleDialog.enable': false,
    }), { flag: 'wx' });
    const args = [...unattended.trustArguments(), '--new-window', '--user-data-dir', profile,
        '--extensions-dir', extensions, '--shared-data-dir', shared,
        '--extensionDevelopmentPath=' + fixture, '--remote-debugging-port=0', '--remote-debugging-address=127.0.0.1',
        '--disable-extension', 'vscode.github-authentication', '--disable-extension', 'vscode.microsoft-authentication',
        '--disable-updates', '--disable-telemetry', '--skip-welcome', '--skip-release-notes', '--folder-uri', pathToFileURL(workspace).href];
    const environment = uiHelpers.privateEditorEnvironment();
    if (managementAudit || reconnect || fullAccessReview || !selection) {
        const agentHome = path.join(parent, 'agent-home');
        Object.assign(environment, uiHelpers.privateClientEnvironment(environment, agentHome));
        environment.COPILOT_HOME = path.join(agentHome, '.copilot');
        const homes = ['CODEX_HOME', 'CLAUDE_CONFIG_DIR', 'COPILOT_HOME'];
        for (const key of ['HOME', 'USERPROFILE', ...homes, 'APPDATA', 'LOCALAPPDATA', 'XDG_CONFIG_HOME']) {
            await mkdir(environment[key], { recursive: true });
            const child = path.relative(parent, await realpath(environment[key]));
            assert.ok(child && !child.startsWith('..') && !path.isAbsolute(child), key + ' must resolve inside the owned Code profile');
            if (homes.includes(key)) assert.deepEqual(await readdir(environment[key]), [], key + ' must start empty');
        }
    }
    Object.assign(process.env, environment, {
        AIRK_HOST_REVIEW_WORKSPACE: workspace, AIRK_HOST_REVIEW_SAVE_ONLY: String(selection === '--save-only'),
        AIRK_HOST_REVIEW_AUDIT: String(selection === '--audit-only'),
        AIRK_HOST_REVIEW_MANAGEMENT_AUDIT: String(managementAudit),
        AIRK_HOST_REVIEW_WORKBENCH_FULL_ACCESS: String(fullAccessReview),
    });
    for (const key of Object.keys(process.env)) {
        if (key.toUpperCase().startsWith('VSCODE_') || key === 'ELECTRON_RUN_AS_NODE' || key === 'NODE_COMPILE_CACHE') delete process.env[key];
    }
    const jobObservation = {};
    const job = launchWindowsBrowserJob(code, args, jobObservation);
    let ui;
    const deadline = Date.now() + 90000;
    async function until(check, label) {
        const expires = Math.min(deadline, Date.now() + 9000);
        while (Date.now() < expires) {
            const result = await check();
            if (result) return result;
            await pause(100);
        }
        throw Error('Private editor did not show ' + label);
    }
    try {
        const endpoint = await until(() => readFile(path.join(profile, 'DevToolsActivePort'), 'utf8')
            .catch(error => { if (error.code !== 'ENOENT' && error.code !== 'EBUSY') throw error; }), 'the loopback debugger');
        const port = Number(endpoint.split(/\r?\n/)[0]);
        assert.ok(Number.isSafeInteger(port) && port > 0 && port < 65536);
        ui = await uiHelpers.editorUi(port, deadline);
        const host = await until(() => ui.workbench('document.title'), 'the window shell');
        const call = (method, args) => host.client.call(method, args);
        const evaluate = async expression => (await ui.workbench(expression))?.value;
        const checkSignIn = async () => {
            if (await evaluate('/Microsoft account|too many requests|0x80860010|sign in to sync/i.test(document.body.innerText)')) {
                throw Error('The private editor displayed an account prompt. The job will close.');
            }
        };
        await until(() => evaluate('document.body.innerText.includes("Host review fixture ready")'), 'the compiled host fixture');
        const visible = '.quick-input-widget';
        const modal = '.monaco-dialog-box, [role=alertdialog]';
        const notices = '.notifications-toasts';
        const widget = selector => 'Array.from(document.querySelectorAll(' + JSON.stringify(selector)
            + ')).filter(element => element.getBoundingClientRect().height > 0).map(element => element.innerText).join("\\n")';
        const waitText = (selector, text) => until(() => evaluate(widget(selector) + '.includes(' + JSON.stringify(text) + ')'), text);
        async function key(code, vk) {
            for (const type of ['keyDown', 'keyUp']) await call('Input.dispatchKeyEvent', { type, code, key: code, windowsVirtualKeyCode: vk });
        }
        async function choose(label) {
            await ui.quickPick(label, '');
        }
        async function command(label) {
            await checkSignIn();
            const anchor = await until(() => evaluate(`(() => {
                const items = [...document.querySelectorAll('.statusbar-item')];
                const ready = items.find(item => item.textContent.trim() === 'Host review fixture ready');
                const bounds = ready?.getBoundingClientRect();
                return bounds?.width ? { x: bounds.x + bounds.width / 2, y: bounds.y + bounds.height / 2 } : null;
            })()`), 'the private fixture status item');
            // Focus the editor chrome before sending the shortcut. Closing a
            // picker can otherwise return focus to the result webview.
            await call('Input.dispatchMouseEvent', { type: 'mousePressed', ...anchor, button: 'left', clickCount: 1 });
            await call('Input.dispatchMouseEvent', { type: 'mouseReleased', ...anchor, button: 'left', clickCount: 1 });
            if (selection === '--save-only') {
                assert.equal(label, 'Recipes', 'The save-only status item opens the compiled recipe handler.');
                return;
            }
            await key('F1', 112);
            await until(() => evaluate('!!document.querySelector(".quick-input-widget input:focus")'), 'the Command Palette');
            await call('Input.insertText', { text: 'Review Fixture: ' + label });
            await waitText(visible, 'Review Fixture: ' + label);
            await key('Enter', 13);
        }
        async function start(label) {
            if (await evaluate(widget(notices))) {
                await command('Clear Notifications');
                await until(() => evaluate('!(' + widget(notices) + ')'), 'previous notifications to clear');
            }
            await command(label);
        }
        async function shot(number, selector, marker) {
            await checkSignIn();
            await waitText(selector, marker);
            const content = await evaluate(widget(selector));
            const files = [];
            try {
                for (const [size, width, height] of [['panel', 1280, 800], ['browser', 1520, 1000]]) {
                    await call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
                    await evaluate('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))');
                    const png = await call('Page.captureScreenshot', { format: 'png' });
                    const file = path.join(output, number + '-' + palette + '-' + size + '.png');
                    await writeFile(file, Buffer.from(png.data, 'base64'), { flag: 'wx' });
                    files.push(file);
                }
            } finally { await call('Emulation.clearDeviceMetricsOverride'); }
            observations.push({ number, palette, content, files });
        }
        async function reconnectScreens() {
            await start('Reconnect');
            await shot('n10-reconnect-confirm', modal, 'Repair agent connections?');
            await ui.confirm('Repair connections', ['Repair agent connections?', 'Connections to repair: 1']);
            await shot('n10a-remove-retired-confirm', modal, 'Remove retired agent connections?');
            const removal = ['Remove retired agent connections?', 'Keep entries', 'Connections to remove if unchanged: 2'];
            if (reconnectConfirmations) {
                await ui.confirm('Keep entries', removal);
                return;
            }
            await ui.confirm('Remove entries', removal);
            await shot('n11-reconnect-outcome', notices, 'Removed 2 retired connections.');
        }
        async function originalScreens() {
            await command('Impact');
            await shot('n01-impact-task', visible, 'Read session map');
            await choose('Read session map');
            await shot('n02-map-focus', visible, 'Component relationships');
            await choose('Component relationships');
            await shot('n03-map-follow-up', visible, 'Add current result to outgoing context');
            await key('Escape', 27);

            await command('Impact');
            await choose('Read related code');
            await shot('n04-related-input', visible, 'Indexed path or symbol');
            await choose('Indexed path or symbol');
            await shot('n05-related-target', visible, 'Target path, path:line or symbol');
            await call('Input.insertText', { text: 'payout' });
            await key('Enter', 13);
            await shot('n06-related-purpose', visible, 'Trace related code');
            await choose('Trace related code');
            await shot('n07-related-detail', visible, 'Full location detail');
            await key('Escape', 27);

            await start('Expired Scope');
            await choose('Read session map');
            await shot('n09-scope-error', notices, 'Review the scope');
            await reconnectScreens();
            await start('Connect');
            await shot('n12-connect-client', visible, 'GitHub Copilot Chat');
            await key('Escape', 27);
            await start('Copilot Connection');
            await shot('n13-copilot-choice', visible, 'Disable the AIRK connection for Copilot');
            await key('Escape', 27);
            await start('Recipes');
            await shot('n14-recipe-choices', visible, 'List saved searches and guides');
            await choose('Import saved searches and guides');
            await shot('n15-recipe-import-handoff', notices, 'Open browser Workbench');

            await start('Impact');
            await choose('Read related code');
            await choose('Described change');
            await shot('n16-related-change-description', visible, 'Describe the change');
            await key('Escape', 27);
            await start('Impact');
            await choose('Read covering tests');
            await shot('n17-covering-tests-source', visible, 'Indexed source path');
            await call('Input.insertText', { text: 'src/payout.rs' });
            await key('Enter', 13);
            await shot('n18-covering-tests-symbol', visible, 'Leave blank to inspect the whole file.');
            await key('Escape', 27);
            await start('Recipes');
            await choose('Preview a workflow guide');
            await shot('n19-workflow-guide-choice', visible, 'Choose a workflow guide');
            await choose('Investigate a bug');
            await waitText(visible, 'Folder within this index (optional)');
            await shot('n20-workflow-guide-folder', visible, 'Leave blank to use the whole selected index.');
            await key('Escape', 27);
            await start('Recipes');
            await choose('Export saved searches and guides');
            await shot('n21-recipe-export-types', visible, 'Choose what to export');
            await key('Escape', 27);
            await start('Recipes');
            await choose('Open a saved search or guide');
            await shot('n22-saved-recipe-choice', visible, 'Settlement exceptions');
            await key('Escape', 27);
        }
        if (!selection) await originalScreens();
        if (reconnect || selection === '--import-only') {
            await start('Impact');
            await choose('Read session map');
            await choose('Component relationships');
            await waitText(visible, 'Add current result to outgoing context');
            await key('Escape', 27);
            if (reconnect) await reconnectScreens();
            else {
                await start('Recipes');
                await choose('Import saved searches and guides');
                await shot('n15-recipe-import-handoff', notices, 'Open browser Workbench');
            }
        }
        const editorShell = '!!document.querySelector(".monaco-workbench")';
        if (fullAccessReview) {
            await command('Workbench Full Access');
            const workbench = 'document.title === "AIRK Workbench" && !!document.querySelector(".wk-shell")';
            const folder = 'C:\\Projects\\Coastal Atlas';
            await until(async () => (await ui.document(workbench,
                'document.querySelector(".wk-agent")?.innerText.includes(' + JSON.stringify(folder) + ')'))?.value,
                'fictional intended write folder');
            await shot('wb46-full-access-confirmation', modal, 'Full access lets the agent edit files');
            await key('Escape', 27);
            await until(() => evaluate('!(' + widget(modal) + ').includes("Full access lets the agent edit files")'),
                'cancelled Full access acknowledgement');
        }
        if (managementAudit) {
            const management = 'document.title === "AIRK Management"';
            const activity = '[...document.querySelectorAll("summary")].find(node => node.textContent.trim() === "Browse saved run activity")';
            const clickPage = async (target, label) => {
                await until(async () => (await ui.document(management, '!!(' + target + ') && !(' + target + ').disabled'))?.value, label);
                return ui.dispatch(management, '!!(' + target + ')', '(' + target + ').click(); true');
            };
            const button = label => '[...document.querySelectorAll("button")].find(node=>node.textContent.trim() === '
                + JSON.stringify(label) + ')';
            await start('Activity Removal');
            await clickPage(activity, 'saved activity disclosure');
            await clickPage(button('Check saved sessions'), 'saved activity list');
            const session = '[...document.querySelectorAll("label")].find(node=>node.textContent.startsWith("Saved session"))?.querySelector("select")';
            await until(async () => (await ui.document(management, '(' + session + ')?.options.length > 1'))?.value, 'named fictional session');
            await ui.dispatch(management, '!!(' + session + ')', '(() => { const picker = ' + session
                + '; picker.selectedIndex = 1; picker.dispatchEvent(new Event("change",{bubbles:true})); return true; })()');
            await clickPage(button('Review session removal'), 'review a named session');
            await clickPage(button('Remove saved activity'), 'open the native confirmation');
            await waitText(modal, 'Session: Codex ·');
            await waitText(modal, 'Folder: Coastal Atlas');
            assert.doesNotMatch(await evaluate(widget(modal)), /host-visible/);
            await shot('audit-460-activity-removal', modal, 'Remove 3 saved activity events?');
            await key('Escape', 27);
            await until(() => evaluate('!(' + widget(modal) + ').includes("Remove 3 saved activity events?")'),
                'cancelled activity removal');
        }
        if (selection === '--management-audit') {
            const management = 'document.title === "AIRK Management"';
            const clickNotice = async label => {
                const target = '[...document.querySelectorAll(".notifications-toasts .monaco-button")].find(node=>node.textContent.trim() === '
                    + JSON.stringify(label) + ')';
                await waitText(notices, label);
                return ui.dispatch(editorShell, '!!(' + target + ')', '(' + target + ').click(); true', 'page');
            };
            await start('Invalid Management Request');
            await waitText(notices, 'Select up to 256 results per export.');
            await shot('audit-507-invalid-management-request', notices, 'Reopen Management');
            await clickNotice('Reopen Management');
            await until(async () => (await ui.document(management, 'document.querySelector("#title")?.textContent.includes("Record settings")'))?.value,
                'reopened Record settings');

            await start('Recipe Handoff Failure');
            await choose('Import saved searches and guides');
            await clickNotice('Open browser Workbench');
            await shot('audit-512-recipe-handoff', notices, 'Open Service and recovery');
            await clickNotice('Open Service and recovery');
            await until(async () => (await ui.document(management, 'document.querySelector("#title")?.textContent.includes("Service and recovery")'))?.value,
                'Service and recovery destination');
        }
        if (selection === '--audit-only') {
            async function activateNotice(label) {
                const target = '[...document.querySelectorAll(".notifications-toasts .monaco-button")].find(button => button.textContent.trim() === ' + JSON.stringify(label) + ')';
                return ui.dispatch(editorShell, '!!(' + target + ')',
                    '(() => { const button = ' + target + '; if (!button) return false; button.click(); return true; })()', 'page');
            }
            await start('Launcher Recovery');
            await shot('audit-487-launcher-recovery', notices, 'AIRK Service is stopped.');
            await activateNotice('Open Service and recovery');
            await start('Terminal Recovery');
            await shot('audit-492-terminal-recovery', notices, 'Integrated terminals may still use it.');
            await start('Setup Recovery');
            await shot('audit-491-setup-notice', notices, 'Review setup attempt');
            await activateNotice('Review setup attempt');
            await shot('audit-491-setup-receipt', '.editor-group-container.active', 'Last AIRK setup attempt');
            await start('Recipes');
            await choose('List saved searches and guides');
            await until(() => evaluate('!(' + widget(visible) + ') && (' + widget('.editor-group-container.active')
                + ').includes("Saved searches and workflow guides")'), 'the compiled Local records view');
            await start('Recipes');
            await shot('n14-recipe-actions', visible, 'Saved searches and workflow guides');
            await choose('Open a saved search or guide');
            await shot('n22-saved-recipe-choice', visible, 'Saved recipes · page 1');
            await key('Escape', 27);
        }
        if (selection === '--follow-up') {
            await start('Impact');
            await choose('Read session map');
            await choose('Component relationships');
            await waitText(visible, 'Add current result to outgoing context');
            await key('Escape', 27);
            await start('Recipes');
            await choose('Preview a workflow guide');
            await choose('Inspect a component');
            await waitText(visible, 'Folder within this index (optional)');
            await shot('n20-workflow-guide-folder', visible, 'Leave blank to use the whole selected index.');
            await key('Enter', 13);
            await shot('n23-workflow-confirmation', notices, 'Review the step below before running or saving this guide.');
            const save = `[...document.querySelectorAll('.notifications-toasts .monaco-button')].find(button => button.textContent.trim() === 'Save workflow guide')`;
            await ui.dispatch(editorShell, '!!(' + save + ')',
                '(() => { const button = ' + save + '; if (!button) return false; button.click(); return true; })()', 'page');
            await shot('n24-workflow-save-title', visible, 'Name this workflow guide');
            await key('Escape', 27);
            await start('Workbench Impact');
            await choose('Tracked agent sessions');
            await shot('n25-session-picker', visible, 'First recorded activity ·');
            await key('Escape', 27);
            await start('Recipes');
            await choose('Review removal');
            await choose('Settlement exceptions');
            await shot('n26-remove-recipe-confirm', modal, 'Remove Settlement exceptions from Coastal Atlas?');
            await key('Escape', 27);
        }
        if (selection === '--save-only') {
            await start('Recipes');
            await choose('List saved searches and guides');
            await until(() => evaluate('!(' + widget(visible) + ') && document.body.innerText.includes("Saved searches and workflow guides")'),
                'the compiled Local records editor tab');
        }
        if (selection === '--follow-up' || selection === '--save-only') {
            await start('Recipes');
            await choose('Export saved searches and guides');
            await waitText(visible, 'Saved searches');
            const checkbox = `(() => {
                const row = [...document.querySelectorAll('.quick-input-widget .monaco-list-row')]
                    .find(item => item.innerText.trim() === 'Saved searches');
                return row?.querySelector('input[type=checkbox], .monaco-custom-toggle, [role=checkbox]');
            })()`;
            await ui.dispatch(editorShell, '!!(' + checkbox + ')',
                '(() => { const toggle = ' + checkbox + '; if (!toggle) return false; toggle.click(); return true; })()', 'page');
            await waitText(visible, '1 Selected');
            const ok = `[...document.querySelectorAll('.quick-input-widget .monaco-button')].find(button => button.textContent.trim() === 'OK')`;
            await call('Page.bringToFront');
            await ui.dispatch(editorShell, '!!(' + ok + ')',
                '(() => { const button = ' + ok + '; if (!button) return false; button.click(); return true; })()', 'page');
            const capture = fileURLToPath(new URL('./capture-host-save-dialog.ps1', import.meta.url));
            try {
                const native = await promisify(execFile)('pwsh', [
                    '-NoProfile', '-NonInteractive', '-File', capture, '-CodePid', String(jobObservation.pid),
                    '-ExpectedSid', process.env.AIRK_HOST_REVIEW_SID, '-Profile', profile, '-Output', output, '-Palette', palette,
                ], { timeout: 20000, windowsHide: true });
                const files = native.stdout.trim().split(/\r?\n/);
                assert.equal(files.length, 2);
                observations.push({ number: 'n27-save-recipe-bundle', palette,
                    content: 'Save AIRK record bundle\ncoastal-atlas-bundle.json\nSave\nCancel', files,
                    ...(native.stderr.trim() ? { note: native.stderr.trim() } : {}) });
            } catch (error) {
                saveFailures.push(error);
                observations.push({ number: 'n27-save-recipe-bundle', palette, error: String(error) });
            }
        }
    } finally {
        ui?.close();
        await job.drain(true);
        observations.push({ palette, jobDrained: jobObservation.job_drained === true });
        await writeFile(path.join(parent, 'receipt.json'), JSON.stringify(observations.filter(row => row.palette === palette), null, 2) + '\n', { flag: 'wx' });
    }
}
if (saveFailures.length) throw new AggregateError(saveFailures, 'Native save dialog evidence is incomplete.');
