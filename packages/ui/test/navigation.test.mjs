// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const { build } = createRequire(new URL('../../vscode/package.json', import.meta.url))('esbuild');
const root = fileURLToPath(new URL('../../../', import.meta.url));
const bundled = await build({ stdin: { contents: `export * from './packages/ui/src/navigation'; export {parseRoute as browserRoute} from './packages/admin/src/app';`,
  resolveDir: root }, bundle: true, write: false, format: 'esm', platform: 'node', jsx: 'automatic', jsxImportSource: 'preact',
  plugins: [{ name: 'route-observation', setup(plugin) {
    plugin.onLoad({ filter: /packages[\\/]admin[\\/]src[\\/]app\.tsx$/ }, async args => ({ contents: `${await readFile(args.path, 'utf8')}\nexport {parseRoute};`, loader: 'tsx', resolveDir: `${root}/packages/admin/src` }));
  } }],
});
const actual = await import(`data:text/javascript;base64,${Buffer.from(bundled.outputFiles[0].text).toString('base64')}`);

test('browser navigation retains the twelve destinations and their targets', () => {
  assert.deepEqual(actual.MAIN_DESTINATIONS.map(({ title, browser }) => [title, browser]), [
    ['Overview', 'overview'], ['Search', 'search'], ['Indexes', 'index-library'], ['Activity', 'activity'],
    ['Agents', 'agents'], ['Service', 'service'], ['Code', 'search'], ['Documents', 'search'],
    ['Evidence', 'search'], ['Review', 'search'], ['Strategies', 'search'], ['Help', 'help'],
  ]);
  for (const entry of actual.MAIN_DESTINATIONS) assert.ok(actual.browserRoute(entry.browser, 1));
  assert.equal(actual.evidenceDestination('review/tests'), 'review');
  assert.equal(actual.evidenceDestination('unregistered'), null);
});

test('all eleven browser deep links survive grouping and Help navigation remains inert', () => {
  for (const page of ['overview', 'index-library', 'activity', 'agents', 'storage', 'recovery', 'service', 'logs', 'usage', 'search', 'help']) {
    assert.equal(actual.browserRoute(`#${page}?guide=engine.installation`, 7).page, page);
  }
  assert.equal(actual.browserDestination('logs'), 'activity'); assert.equal(actual.browserDestination('usage'), 'activity');
  assert.equal(actual.browserDestination('storage'), 'service'); assert.equal(actual.browserDestination('recovery'), 'service');
  assert.equal(actual.browserRoute('#execute?command=anything', 1), null);
});
