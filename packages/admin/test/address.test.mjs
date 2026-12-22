// SPDX-License-Identifier: Apache-2.0
// The addresses and the landing rules, against a list written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const root = fileURLToPath(new URL('../', import.meta.url));
const built = await build({ absWorkingDir: root, stdin: { contents: "export * from './src/address';", resolveDir: root }, bundle: true, write: false, format: 'esm', platform: 'node' });
const { landingPage, openingIn, pathOf, placeAt, topicPath } = await import(`data:text/javascript;base64,${Buffer.from(built.outputFiles[0].text).toString('base64')}`);

test('AIRK opens on Add folder without a folder, and on the Workbench with one', () => {
  assert.equal(landingPage(0), 'folders');
  assert.equal(landingPage(1), 'workbench');
  assert.equal(landingPage(7), 'workbench');
});

test('each page has one address, and an address without a page chooses the landing page', () => {
  const pages = { workbench: '/admin/workbench', folders: '/admin/manage/folders', groups: '/admin/manage/groups', diagnostics: '/admin/manage/diagnostics', agents: '/admin/manage/agents', usage: '/admin/manage/usage', help: '/admin/help' };
  for (const [page, path] of Object.entries(pages)) {
    assert.equal(pathOf(page), path);
    assert.deepEqual(placeAt(path), { page, topic: '' });
  }
  for (const path of ['/admin', '/admin/']) assert.deepEqual(placeAt(path), { page: 'landing' });
});

test('a Help address names one topic, and every other address is unknown', () => {
  assert.equal(topicPath(''), '/admin/help');
  assert.equal(topicPath('command.search'), '/admin/help/command.search');
  assert.deepEqual(placeAt('/admin/help/ignore-files'), { page: 'help', topic: 'ignore-files' });
  for (const path of ['/admin/help/', '/admin/help/a/b', '/admin/help/Upper', '/admin/help/%2e%2e', '/admin/help/' + 'a'.repeat(65),
    '/admin/spaces/service/manage/overview', '/admin/workbench/', '/admin/manage', '/admin/manage/folders/idx_11', '/']) {
    assert.deepEqual(placeAt(path), { page: 'unknown' }, path);
  }
});

test('the address of a CLI opening carries only its one-use name', () => {
  assert.equal(openingIn('#open=' + '0a'.repeat(16)), '0a'.repeat(16));
  for (const hash of ['', '#', '#open=', '#open=' + '0a'.repeat(15), '#open=' + '0A'.repeat(16), '#open=' + '0a'.repeat(16) + '&q=settlement', '#q=settlement']) assert.equal(openingIn(hash), null, hash);
});
