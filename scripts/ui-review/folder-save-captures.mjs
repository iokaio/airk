// SPDX-License-Identifier: Apache-2.0
// Capture folder-save read messages in the sealed browser and compiled editor pages.
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { browserHarness, closeFixtureServer } from '../../packages/ui/test/browserHarness.mjs';
import { answers, evidenceFixture, refusal } from '../../packages/admin/test/evidenceFixture.mjs';
import { person } from '../../packages/admin/test/person.mjs';
import { payments, shellFixture } from '../../packages/admin/test/shellFixture.mjs';
import { administration, editorPage } from '../../packages/vscode/src/test/editorPage.mjs';
import { field, workbenchSteps } from './workbench-steps.mjs';
import { text } from './admin-steps.mjs';

const [dir, phase] = process.argv.slice(2);
assert.ok(dir && ['before', 'after', 'corrections'].includes(phase), 'Name an output directory and before, after or corrections');
const output = resolve(dir), after = phase !== 'before';
const size = { width: 1240, height: 900 };
const saving = refusal(after ? 'catalog_admission_pending' : 'catalog_connection_busy', { retryable: true, retryAfterMs: 100 });
const changed = refusal('catalog_revision_changed');
const applying = refusal('policy_applying', { retryable: true, retryAfterMs: 100 });

async function capture(browser, scene, editor) {
  for (const theme of ['light', 'dark']) {
    if (editor) await editor.theme(theme);
    else {
      await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: theme }] });
      await browser.evaluate('document.documentElement.dataset.theme = ' + JSON.stringify(theme));
    }
    await browser.evaluate('document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))');
    const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
    const bytes = Buffer.from(data, 'base64');
    assert.ok(bytes.length > 1000, scene);
    await writeFile(join(output, scene + '-' + theme + '.png'), bytes, { flag: 'wx' });
  }
}

async function workbench(browser, host, name, reply, expected) {
  const exchange = answers('search', () => reply);
  const editor = host === 'editor' ? await editorPage(browser, 'workbench', { size, exchange }) : null;
  const fixture = editor ? null : await evidenceFixture({ exchange });
  try {
    if (fixture) await browser.call('Page.navigate', { url: fixture.url });
    const user = editor?.user ?? person(browser), steps = workbenchSteps(user, browser);
    await steps.choose('Payments');
    await steps.tab('Find');
    await user.type(field('What to find'), 'settlement date');
    await user.key('Enter');
    await steps.see(expected);
    await capture(browser, host + '-workbench-' + name, editor);
    if (editor) assert.deepEqual(await editor.errors(), []);
  } finally {
    if (editor) await editor.close();
    if (fixture) await closeFixtureServer(fixture.server);
  }
}

async function admin(browser, host, name, reply, expected, path = '/admin/manage/folders') {
  const state = payments();
  const exchange = (operation, body) => operation === 'indexes.status' && body.index_id === state.folders[0].id ? reply : undefined;
  const editor = host === 'editor' ? await editorPage(browser, 'admin', { size, path, state: administration(state), exchange }) : null;
  const fixture = editor ? null : await shellFixture({ state, exchange });
  try {
    if (fixture) await browser.call('Page.navigate', { url: fixture.origin + path });
    const user = editor?.user ?? person(browser);
    await user.see(text(expected));
    if (path.startsWith('/admin/help')) {
      await browser.evaluate(`[...document.querySelectorAll('p')].find(node => node.innerText.includes(${JSON.stringify(expected)}))?.scrollIntoView({block:'center'})`);
    }
    await capture(browser, host + '-admin-' + name, editor);
    if (editor) assert.deepEqual(await editor.errors(), []);
  } finally {
    if (editor) await editor.close();
    if (fixture) await fixture.close();
  }
}

for (const host of ['browser', 'editor']) {
  const browser = await browserHarness();
  try {
    await browser.call('Emulation.setDeviceMetricsOverride', { ...size, deviceScaleFactor: 1, mobile: false });
    if (phase === 'corrections') {
      await admin(browser, host, 'saving', saving, 'AIRK is saving a change to your folders or access');
      await admin(browser, host, 'stale', changed, 'The folder list changed.');
      await admin(browser, host, 'policy', applying, 'AIRK is applying a change to this folder.');
      for (const [name, code, expected] of [
        ['git-link', 'ignore_control_git_reference', 'Run git status there to see if the link is broken.'],
        ['git-layout', 'ignore_control_git_layout', 'AIRK cannot use exclusions with this Git folder layout yet'],
        ['git-unreadable', 'ignore_control_git_unreadable', 'Another program may be using them.'],
      ]) {
        const reply = { status: 'index_status', result: { isError: false, structuredContent: {
          index_state: 'unavailable', freshness: { state: 'unknown', reason: 'never_indexed', failure: code },
        } } };
        await admin(browser, host, name, reply, expected);
      }
      await admin(browser, host, 'git-help', undefined, 'add those checkouts as separate folders', '/admin/help/index-exclude');
      continue;
    }
    await workbench(browser, host, 'saving', saving, after ? 'AIRK is saving a change to your folders or access' : 'Search did not finish');
    await workbench(browser, host, 'stale', changed, after ? 'Reload it, then try again.' : 'Search failed');
    await workbench(browser, host, 'interrupted', { cut: true }, after ? 'The read was interrupted' : 'Access ended');
    await admin(browser, host, 'saving', saving, after ? 'AIRK is saving a change to your folders or access' : 'AIRK is already handling other work.');
    await admin(browser, host, 'stale', changed, after ? 'The folder list changed.' : 'Folders or groups changed in another window');
    if (after) {
      await workbench(browser, host, 'policy', applying, 'Try again when its job has finished.');
      await admin(browser, host, 'policy', applying, 'AIRK is applying a change to this folder.');
      await admin(browser, host, 'help', undefined, 'If AIRK is saving a change to your folders or access', '/admin/help/troubleshooting');
    }
  } finally {
    await browser.close();
  }
}
