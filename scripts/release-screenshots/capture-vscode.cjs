// SPDX-License-Identifier: Apache-2.0
// Capture Workbench in an isolated VS Code profile with the candidate VSIX and the fixture folder.
const fs = require('node:fs/promises');
const path = require('node:path');
const { assertPublicText, captureText } = require('./visibleText.cjs');
const { checkBlockingDialog } = require('../integrated-suite/unattended-editor.cjs');
const { EditorCase } = require('../integrated-suite/extension-window.cjs');
const { workbenchSearch, WORKBENCH } = require('../integrated-suite/extension-cases.cjs');
const { resolveEditor, EDITOR_SETTINGS } = require('../integrated-suite/extension-suite.cjs');

function editorFrame() {
    const toasts = [...document.querySelectorAll('.notifications-toasts .notification-toast')].filter(node => {
        if (!node.checkVisibility({opacityProperty:true,visibilityProperty:true})) return false;
        const rect = node.getBoundingClientRect();
        return rect.width && rect.height && rect.right > 0 && rect.bottom > 0 &&
            rect.left < innerWidth && rect.top < innerHeight;
    });
    return {title:document.title, toasts:toasts.length};
}

function assertCleanFrame(frame, text) {
    if (!frame || typeof text !== 'string') throw Error('Could not inspect the VS Code screenshot viewport');
    if (frame.toasts !== 0) throw Error('VS Code shows a notification toast. Capture refused.');
    if (/Extension Development Host/i.test(frame.title + '\n' + text)) {
        throw Error('VS Code is running an Extension Development Host. Capture refused.');
    }
}

async function seedRuntimeArguments(c) {
    const product = JSON.parse(await fs.readFile(path.join(path.dirname(c.input.editorCli), '../product.json'), 'utf8'));
    if (!/^\.[a-z0-9][a-z0-9.-]*$/i.test(product.dataFolderName)) throw Error('Unexpected VS Code runtime arguments folder');
    const directory = path.join(c.directory, 'home', product.dataFolderName);
    await fs.mkdir(directory, {recursive:true});
    await fs.writeFile(path.join(directory, 'argv.json'), '{}\n', {flag:'wx'});
}

async function editorCommand(ui, name) {
    const renderer = await ui.until(() => ui.workbench('true'), 'private VS Code window', 30_000);
    const key = {key:'F1', code:'F1', windowsVirtualKeyCode:112};
    await renderer.client.call('Input.dispatchKeyEvent', {type:'rawKeyDown', ...key});
    await renderer.client.call('Input.dispatchKeyEvent', {type:'keyUp', ...key});
    await ui.until(async () => (await ui.workbench(
        'document.activeElement?.matches(".quick-input-widget input")'))?.value, 'VS Code command palette', 5_000);
    await renderer.client.call('Input.insertText', {text:name});
    await ui.quickPick(name, '');
}

async function main() {
    const input = JSON.parse(await fs.readFile(process.argv[2], 'utf8'));
    const forbidden = JSON.parse(await fs.readFile(input.forbidden, 'utf8'));
    await resolveEditor(input);
    const c = new EditorCase(input, 'workbench');
    await fs.mkdir(path.join(c.profile, 'User'), { recursive: true });
    await fs.writeFile(path.join(c.profile, 'User', 'settings.json'),
        JSON.stringify({ ...EDITOR_SETTINGS, 'workbench.colorTheme': 'Default Dark Modern' }, null, 2) + '\n', { flag: 'wx' });
    await seedRuntimeArguments(c);
    try {
        c.installed = await c.install();
        await c.open(input.fixtureRoot, c.installed, {installedOnly:true});
        await workbenchSearch({
            ui:c.ui,
            async command(id) {
                if (id !== 'airk.workbench2.open') throw Error('Unexpected capture command');
                await editorCommand(c.ui, 'AIRK: Open Workbench (v2)');
            },
        }, input.query);
        const expression = '(' + captureText.toString() + ')()';
        const frameExpression = '(' + editorFrame.toString() + ')()';
        const frame = async () => (await c.ui.workbench(frameExpression))?.value;
        if ((await frame())?.toasts) {
            await editorCommand(c.ui, 'Notifications: Clear All Notifications');
            await c.ui.until(async () => (await frame())?.toasts === 0, 'clear VS Code notification toasts', 5_000);
        }
        const webview = (await c.ui.document(WORKBENCH, expression))?.value;
        const window = (await c.ui.workbench(expression))?.value;
        assertCleanFrame(await frame(), window);
        if (typeof webview !== 'string' || !webview.includes('payout_export.py')) throw Error('Workbench did not show the fixture result');
        assertPublicText(webview + '\n' + window, forbidden, 'VS Code Workbench');
        await c.takeScreenshot('airk-workbench-vscode');
        assertCleanFrame(await frame(), window);
        await fs.copyFile(path.join(c.directory, 'airk-workbench-vscode.png'),
            path.join(input.staging, 'airk-workbench-vscode.png'), fs.constants.COPYFILE_EXCL);
    } catch (error) {
        if (c.ui) {
            try { await checkBlockingDialog(c.ui, 'release screenshot'); }
            catch (diagnostic) {
                if (diagnostic.code === 'editor_modal_blocked') {
                    diagnostic.cause = error;
                    throw diagnostic;
                }
            }
        }
        throw error;
    } finally {
        await c.close();
    }
}

if (require.main === module) {
    main().catch(error => {
        console.error(error);
        process.exitCode = 1;
    });
}

module.exports = {assertCleanFrame, editorFrame, seedRuntimeArguments};
