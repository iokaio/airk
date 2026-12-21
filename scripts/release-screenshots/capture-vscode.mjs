// SPDX-License-Identifier: Apache-2.0
// Captures the Workbench and Admin of the candidate VSIX in a private VS Code
// window that has the fixture folder open. capture.py starts it with one JSON
// file: airk, fixtureRoot, folder, query, forbidden, staging, run, editor, vsix,
// vsixSha256 and disposableInstallId.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { copyFile, constants, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { installExtension, openWindow, privateEditor } from '../integrated-suite/editor-window.mjs';
import { adminSteps } from '../ui-review/admin-steps.mjs';
import { workbenchSteps } from '../ui-review/workbench-steps.mjs';
import visibleText from './visibleText.cjs';

const { assertPublicText, captureText } = visibleText, TEXT = `(${captureText})()`;
/** What VS Code itself shows besides AIRK. */
export const FRAME = `({ title: document.title, toasts: [...document.querySelectorAll('.notification-toast')].filter(node => node.checkVisibility()).length })`;
export function assertCleanFrame(frame, text) {
  assert.ok(frame && typeof text === 'string', 'The VS Code window could not be read');
  assert.equal(frame.toasts, 0, 'VS Code shows a notification. Capture refused.');
  assert.doesNotMatch(`${frame.title}\n${text}`, /Extension Development Host/i, 'VS Code runs an Extension Development Host. Capture refused.');
}

async function main(file) {
  const input = JSON.parse(await readFile(file, 'utf8')), forbidden = JSON.parse(await readFile(input.forbidden, 'utf8')), vsix = await readFile(input.vsix);
  assert.equal(createHash('sha256').update(vsix).digest('hex'), input.vsixSha256.toLowerCase(), 'The VSIX is not the reviewed one');
  const own = await privateEditor({ editor: input.editor, directory: join(input.run, 'editor') });
  await installExtension(own, input.vsix, JSON.parse(await readFile(new URL('../../packages/vscode/package.json', import.meta.url), 'utf8')).version);
  const window = await openWindow(own, { workspace: input.fixtureRoot });
  /** Checks everything that the picture shows, before and after it is taken. */
  async function capture(page, name) {
    if ((await window.evaluate(FRAME)).toasts) await window.command('Notifications: Clear All Notifications');
    await window.user.see(`${FRAME}.toasts === 0`);
    const clean = async () => { const text = await window.evaluate(TEXT); assertCleanFrame(await window.evaluate(FRAME), text); assertPublicText(`${await page.browser.evaluate(TEXT)}\n${text}`, forbidden, name, [input.fixtureRoot]); };
    await clean();
    await window.capture(join(input.run, name));
    await clean();
    await copyFile(join(input.run, name), join(input.staging, name), constants.COPYFILE_EXCL);
  }
  try {
    await window.command('AIRK: Open Workbench');
    const workbench = await window.page('workbench'), steps = workbenchSteps(workbench.user, workbench.browser);
    await steps.choose(input.folder);
    await steps.find(input.query);
    await steps.see('payout_export.py');
    await capture(workbench, 'airk-workbench-vscode.png');
    await window.command('AIRK: Open Admin');
    const admin = await window.page('admin');
    await adminSteps(admin.user).see(input.folder);
    await capture(admin, 'airk-admin-vscode.png');
  } finally { await window.close(); }
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main(process.argv[2]);
