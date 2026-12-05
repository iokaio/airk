// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';

const root = fileURLToPath(new URL('../', import.meta.url));
const bundle = await build({
  absWorkingDir: root,
  stdin: {
    contents: "export {observeBrowserScoring} from './src/api';export {adoptBrowserSpace,dropSession} from './src/session';",
    resolveDir: root,
  },
  bundle: true, write: false, platform: 'node', format: 'esm',
});
const { observeBrowserScoring, adoptBrowserSpace, dropSession } =
  await import('data:text/javascript;base64,' + Buffer.from(bundle.outputFiles[0].text).toString('base64'));

test('browser scoring status sends only an empty read and preserves missing files and an inactive route', async t => {
  const scoring = {
    schema: 'airk.workbench.scoring-status/2', configuration_revision: 'absent',
    search_enabled: false, screen_context_enabled: true, ordinary_retrieval: true,
    model: 'Alibaba-NLP/gte-reranker-modernbert-base', model_revision: 'f7481e6055501a30fb19d090657df9ec1f79ab2c',
      catalog_sha256: 'c'.repeat(64), verification: 'missing', target: 'x86_64-pc-windows-msvc', active_route: null,
  };
  const envelope = {
    schema: 'airk-admin/1', ok: true, operation: 'workbench.scoring_status',
    result: { status: 'workbench_scoring', scoring },
  };
  const sends = [];
  t.mock.method(globalThis, 'fetch', async (path, options) => {
    sends.push([path, options.method, options.body, options.headers['X-AIRK-Request']]);
    return new Response(JSON.stringify(envelope), { status: 200 });
  });
  assert.deepEqual(await observeBrowserScoring(), { kind: 'no_session' });
  adoptBrowserSpace('proj_0123456789abcdef0123456789abcdef', null);
  try {
    const response = await observeBrowserScoring();
    assert.deepEqual(sends, [['/admin/api/v1/call/workbench.scoring_status', 'POST', '{}', '1']]);
    assert.deepEqual(response, { kind: 'ok', status: 200, envelope });
  } finally {
    dropSession();
  }
});

test('a scoring status response cannot cross a browser session change', async t => {
  t.mock.method(globalThis, 'fetch', async () => {
    dropSession();
    return new Response(JSON.stringify({ ok: true, schema: 'airk-admin/1', result: {} }), { status: 200 });
  });
  adoptBrowserSpace('proj_0123456789abcdef0123456789abcdef', null);
  assert.deepEqual(await observeBrowserScoring(), { kind: 'no_session' });
});