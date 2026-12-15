// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const { build } = createRequire(new URL('../../vscode/package.json', import.meta.url))('esbuild');
const root = fileURLToPath(new URL('../../../', import.meta.url));
const bundled = await build({ stdin: {
  contents: "export * from './packages/ui/src/navigation'; export { parseBrowserPath, managementBookmarkParams } from './packages/admin/src/browserRoutes';",
  resolveDir: root,
}, bundle: true, write: false, format: 'esm', platform: 'node' });
const actual = await import(`data:text/javascript;base64,${Buffer.from(bundled.outputFiles[0].text).toString('base64')}`);

test('browser navigation retains the eleven destinations and their targets', () => {
  assert.deepEqual(actual.MAIN_DESTINATIONS.map(({ title, browser }) => [title, browser]), [
    ['Overview', 'overview'], ['Search', 'search'], ['Indexes', 'index-library'], ['Activity', 'activity'],
    ['Agents', 'agents'], ['Service', 'service'], ['Code', 'search'], ['Documents', 'search'],
    ['Evidence', 'search'], ['Review', 'search'], ['Help', 'help'],
  ]);
  for (const entry of actual.MAIN_DESTINATIONS) {
    assert.equal(actual.parseBrowserPath('/admin/spaces/service/manage/' + entry.browser)?.view, entry.browser);
  }
  assert.equal(actual.evidenceDestination('review/tests'), 'review');
  assert.equal(actual.evidenceDestination('unregistered'), null);
});

test('all eleven browser deep links survive grouping and Help navigation remains inert', () => {
  for (const page of ['overview', 'index-library', 'activity', 'agents', 'storage', 'recovery', 'service', 'logs', 'usage', 'search', 'help']) {
    assert.deepEqual(actual.parseBrowserPath('/admin/spaces/service/manage/' + page), { space: 'service', area: 'manage', view: page });
    assert.equal(actual.managementBookmarkParams(page, '#' + page + '?guide=engine.installation').get('guide'), 'engine.installation');
  }
  assert.equal(actual.browserDestination('logs'), 'activity'); assert.equal(actual.browserDestination('usage'), 'activity');
  assert.equal(actual.browserDestination('storage'), 'service'); assert.equal(actual.browserDestination('recovery'), 'service');
  assert.equal(actual.parseBrowserPath('/admin/spaces/service/manage/execute'), undefined);
  assert.equal(actual.managementBookmarkParams('help', '#execute?command=anything').size, 0);
});
