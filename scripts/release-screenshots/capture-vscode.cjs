// SPDX-License-Identifier: Apache-2.0
// Capture Workbench in an isolated VS Code profile with the candidate VSIX and the fixture folder.
const fs = require('node:fs/promises');
const path = require('node:path');
const { assertPublicText, captureText } = require('./visibleText.cjs');
const { EditorCase } = require('../integrated-suite/extension-window.cjs');
const { boot, workbenchSearch, WORKBENCH } = require('../integrated-suite/extension-cases.cjs');
const { resolveEditor, EDITOR_SETTINGS } = require('../integrated-suite/extension-suite.cjs');

async function main() {
    const input = JSON.parse(await fs.readFile(process.argv[2], 'utf8'));
    const forbidden = JSON.parse(await fs.readFile(input.forbidden, 'utf8'));
    await resolveEditor(input);
    const c = new EditorCase(input, 'workbench');
    await fs.mkdir(path.join(c.profile, 'User'), { recursive: true });
    await fs.writeFile(path.join(c.profile, 'User', 'settings.json'),
        JSON.stringify({ ...EDITOR_SETTINGS, 'workbench.colorTheme': 'Default Dark Modern' }, null, 2) + '\n', { flag: 'wx' });
    try {
        c.installed = await c.install();
        await boot(c, { workspace: input.fixtureRoot });
        await workbenchSearch(c, input.query);
        const expression = '(' + captureText.toString() + ')()';
        const webview = (await c.ui.document(WORKBENCH, expression))?.value;
        const window = (await c.ui.workbench(expression))?.value;
        if (typeof webview !== 'string' || typeof window !== 'string') throw Error('Could not inspect all visible VS Code text');
        if (!webview.includes('payout_export.py')) throw Error('Workbench did not show the fixture result');
        assertPublicText(webview + '\n' + window, forbidden, 'VS Code Workbench');
        await c.takeScreenshot('airk-workbench-vscode');
        await fs.copyFile(path.join(c.directory, 'airk-workbench-vscode.png'),
            path.join(input.staging, 'airk-workbench-vscode.png'), fs.constants.COPYFILE_EXCL);
    } finally {
        await c.close();
    }
}

main().catch(error => {
    console.error(error);
    process.exitCode = 1;
});
