// SPDX-License-Identifier: Apache-2.0
// Capture the browser and editor's folder status during and after rebuild.
import assert from 'node:assert/strict';
import { readdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { person } from '../../packages/admin/test/person.mjs';
import { payments, shellFixture } from '../../packages/admin/test/shellFixture.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { administration, editorPage } from '../../packages/vscode/src/test/editorPage.mjs';
import { named, text } from './admin-steps.mjs';

const [directory, phase] = process.argv.slice(2);
assert.ok(directory && ['before', 'after', 'actions'].includes(phase), 'Name an empty directory and a capture phase');
const output = resolve(directory);
assert.deepEqual(await readdir(output), [], 'Expected an empty capture directory');
const path = '/admin/manage/folders';
const size = { width: 1240, height: 900 };
const refused = {
  name: 'refused', code: 'rebuild_index_storage_missing',
  message: 'The stored index of this folder is missing, so AIRK did not rebuild it. Remove the folder, then add it again with a new name.',
};
const scenes = phase === 'actions' ? [refused, {
  name: 'unverified', code: 'rebuild_folder_change_unverified',
  message: 'AIRK could not verify the saved settings of this index (waiting folder change), so it did not rebuild it. Remove the folder, then add it again with a new name.',
}] : phase === 'before' ? [{
  name: 'damaged', code: 'index_damaged', message: 'The index is damaged. Rebuild it.',
}] : [{
  name: 'waiting', code: 'source_unavailable', retryable: true,
  message: 'The source folder is unavailable. AIRK is waiting for it to return.',
}, refused];

const browser = await browserHarness();
try {
  await browser.call('Emulation.setDeviceMetricsOverride', { ...size, deviceScaleFactor: 1, mobile: false });
  for (const scene of scenes) for (const theme of ['light', 'dark']) for (const host of ['browser', 'editor']) {
    const state = payments();
    const { code, message, retryable = false } = scene;
    const status = {
      status: 'index_status',
      result: { isError: false, structuredContent: {
        schema: 'airk.index.status/3', index_state: 'unavailable', index_error: { code, message, retryable },
      } },
    };
    const exchange = (operation, body) => operation === 'indexes.status' && body.index_id === state.folders[0].id ? status : undefined;
    const editor = host === 'editor'
      ? await editorPage(browser, 'admin', { size, theme, path, state: administration(state), exchange })
      : null;
    const fixture = editor ? null : await shellFixture({ state, exchange });
    try {
      if (fixture) {
        await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: theme }] });
        await browser.call('Page.navigate', { url: fixture.origin + path });
      }
      const user = editor?.user ?? person(browser);
      await user.see(text(message));
      if (phase === 'actions') {
        const actions = named('Actions for Exporter');
        if (await browser.evaluate(`(${actions})?.getAttribute('aria-expanded')`) === 'false') await user.press(actions);
        await user.see(`Boolean(${named('Review exclusions', 'Exporter')})`);
        assert.equal(await browser.evaluate(`Boolean(${named('Refresh now', 'Exporter')})`), false);
        assert.equal(await browser.evaluate(`Boolean(${named('Rebuild', 'Exporter')})`), scene.name === 'unverified');
      }
      await browser.evaluate('document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))');
      if (editor) assert.deepEqual(await editor.errors(), []);
      const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
      const bytes = Buffer.from(data, 'base64');
      assert.ok(bytes.length > 1000, scene.name);
      await writeFile(resolve(output, [host, scene.name, theme].join('-') + '.png'), bytes, { flag: 'wx' });
    } finally {
      if (editor) await editor.close();
      if (fixture) await fixture.close();
    }
  }
} finally {
  await browser.close();
}
