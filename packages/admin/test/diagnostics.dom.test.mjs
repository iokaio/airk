// SPDX-License-Identifier: Apache-2.0
// Service and diagnostics: the controls of the service, the log, the storage
// and the text for a report.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { folder, payments } from './shellFixture.mjs';
import { held, shellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const path = '/admin/manage/diagnostics';

test('the service card shows the version and the time, and stopping asks first', options, async t => {
  const page = await shellPage(t, { path });
  await page.see('Version 1.10.0 · running for 2 hours');
  await page.press('Stop service');
  await page.see('Searches, watching and MCP stop until AIRK starts again.');
  await page.press('Cancel', 'Stop AIRK');
  assert.equal(page.sent('service.stop').length, 0);
  await page.press('Stop service');
  await page.press('Stop AIRK', 'Stop AIRK');
  await page.see('AIRK is stopping. It finishes the work in hand first.');
  assert.equal(page.sent('service.stop').length, 1);
  await page.read();
});

test('a stop without an answer says what is known of the service, and a refusal keeps the question open', options, async t => {
  const answers = [() => ({ error: { code: 'service_busy', class: 'refused', retryable: true }, httpStatus: 409 }), () => ({ drop: true }), state => { state.stopped = true; return { drop: true }; }];
  const page = await shellPage(t, { path, ask: (operation, _body, state) => operation === 'service.stop' ? answers.shift()(state) : undefined });
  await page.press('Stop service');
  await page.press('Stop AIRK', 'Stop AIRK');
  await page.user.see(`document.querySelector('[role=alert]') !== null`);
  assert.doesNotMatch(await page.read(), /AIRK is stopping/);
  // The request broke off before AIRK read it, so the service still runs.
  await page.press('Stop AIRK', 'Stop AIRK');
  await page.see('AIRK did not confirm that it stops. It still runs as before.');
  await page.user.see(`document.activeElement?.id === 'stop-service'`);
  await page.press('Stop service');
  await page.press('Stop AIRK', 'Stop AIRK');
  await page.see('AIRK did not confirm that it stops, and it does not answer now.');
  assert.doesNotMatch(await page.read(), /AIRK Service Running/);
  assert.equal(page.sent('service.stop').length, 3);
});

test('a lost stop is unconfirmed while the page does not know which start of the service it asked', options, async t => {
  const first = held(), checks = [];
  // The shell asks first. The card of the service asks second, and its answer stays away.
  const page = await shellPage(t, { path, ask: operation => operation === 'service.stop' ? { drop: true } : operation === 'service.health' && checks.push(1) === 2 ? first.ask() : undefined });
  await first.arrived;
  await page.press('Stop service');
  await page.press('Stop AIRK', 'Stop AIRK');
  await page.see('AIRK did not confirm that it stops. It answers now, but this page cannot tell whether it started again.');
  assert.doesNotMatch(await page.read(), /AIRK has started again/);
  first.release(undefined);
  await page.see('Version 1.10.0');
  await page.see('AIRK did not confirm that it stops.');
});

test('start at sign-in is a switch that shows what the system holds', options, async t => {
  const page = await shellPage(t, { path }), state = value => `document.querySelector('[aria-label="Start at sign-in"]')?.getAttribute('aria-checked') === '${value}'`;
  await page.user.see(state(false));
  await page.press('Start at sign-in');
  await page.user.see(state(true));
  assert.equal(page.sent('service.login_startup_install').length, 1);
});

test('the log opens on request, in words, and can be saved', options, async t => {
  const page = await shellPage(t, { path, before: `const made = URL.createObjectURL; window.saved = []; URL.createObjectURL = blob => { blob.text().then(text => window.saved.push(text)); return made.call(URL, blob); };` });
  await page.see('Index health');
  assert.equal(page.sent('logs.recent').length, 0);
  await page.press('Show the last 50 entries');
  await page.user.see(`document.querySelectorAll('.log li').length === 2`);
  await page.see('The full text of errors is in the folder job-errors-1 under Logs');
  await page.read();
  await page.press('Save as a file');
  const [saved] = await page.user.see('window.saved.length && window.saved');
  assert.equal(JSON.parse(saved).page.records.length, 2);
  // The file lands in the private profile and not among the files of the person.
  await page.browser.download;
  assert.equal(await readFile(join(page.browser.observation.downloads, 'airk-log.json'), 'utf8'), saved);
});

test('storage is measured on request, and only the cache and old logs can be deleted there', options, async t => {
  const page = await shellPage(t, { path });
  await page.press('Show what AIRK stores');
  await page.see('1.8 GB');
  await page.press('Clear cache');
  await page.see('AIRK deletes 1 file (1.0 MB) in C:\\Users\\Public\\airk\\cache.');
  await page.press('Delete', 'Delete files');
  await page.gone('AIRK deletes 1 file');
  const [purged] = page.sent('storage.purge');
  assert.deepEqual([purged.method.storage_purge.kind, purged.confirm_text], ['cache', 'C:\\Users\\Public\\airk\\cache']);
  await page.read();
});

test('the text for a report names no folder and no path', options, async t => {
  const state = payments();
  state.folders.push(folder(66, 'Archive', 'E:\\archive', { health: 'missing' }));
  const page = await shellPage(t, { path, state });
  await page.see('It may have been moved or renamed');
  await page.press('Copy diagnostics');
  const [report] = await page.user.see('window.copied.length && window.copied');
  assert.match(report, /^AIRK diagnostics\nVersion: 1\.10\.0\nBrowser: /);
  assert.match(report, /\nFolders: 4\n/);
  assert.match(report, /Folder 1: Failed\./);
  assert.doesNotMatch(report, /Archive|Exporter|Specs|Payments|archive|work|[A-Z]:\\/);
});
