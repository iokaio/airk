// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { EventEmitter, once } from 'node:events';
import { createServer } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const bookmark = '/admin/spaces/service/manage/agents';
const folder = 'C:/Fixture workspace';
const indexIds = ['idx_' + 'bb'.repeat(16), 'idx_' + 'aa'.repeat(16)];
const setIds = ['prj_' + 'dd'.repeat(16), 'prj_' + 'cc'.repeat(16)];
const saved = { folder, index_ids: indexIds, index_set_ids: setIds, applied_unix_ms: 1700000000123 };

test('Browser Admin reopens stored defaults in order and submits only whole-index and set selections', {
  skip: browserAvailable ? false : 'Edge is unavailable.',
}, async t => {
  const bundle = await build({
    absWorkingDir: root,
    entryPoints: ['src/main.tsx'],
    bundle: true, write: false, platform: 'browser', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact',
  });
  let entries = [saved];
  const calls = [];
  const server = createServer(async (request, response) => {
    if (request.method === 'GET') {
      if (request.url === bookmark) {
        response.writeHead(200, { 'Content-Type': 'text/html' })
          .end('<!doctype html><div id="app"></div><script type="module" src="/app.js"></script>');
      } else if (request.url === '/app.js') {
        response.writeHead(200, { 'Content-Type': 'text/javascript' }).end(bundle.outputFiles[0].contents);
      } else response.writeHead(404).end();
      return;
    }
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const operation = request.url.split('/').at(-1);
    const body = JSON.parse(Buffer.concat(chunks).toString());
    let result = {};
    if (operation === 'scope.default' || operation === 'scope.defaults') {
      calls.push({ operation, body });
      if (operation === 'scope.default') {
        const { folders, index_ids, index_set_ids } = body.workspace_scope_default;
        entries = index_ids.length || index_set_ids.length
          ? folders.map(folder => ({ folder, index_ids, index_set_ids, applied_unix_ms: saved.applied_unix_ms + 1 }))
          : [];
      }
      result = { status: 'workspace_scope_defaults', entries };
    }
    if (operation === 'service.health') result = { observation: { instance: '11'.repeat(16) } };
    response.writeHead(200, { 'Content-Type': 'application/json' })
      .end(JSON.stringify({ schema: 'airk-admin/1', ok: true, operation, result }));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => new Promise(resolve => server.close(resolve)));
  const transitions = new EventEmitter();
  const browser = await browserHarness((method, params) => {
    if (method === 'Page.frameNavigated' && !params.frame.parentId) {
      const committed = new URL(params.frame.url);
      if (params.frame.urlFragment) committed.hash = params.frame.urlFragment;
      transitions.emit(committed.href);
    }
  });
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  const url = 'http://127.0.0.1:' + server.address().port + bookmark + '#agents?view=workspaces';
  const panel = 'document.querySelector("[aria-labelledby=workspace-defaults-heading]")';
  const button = label => '[...' + panel + '.querySelectorAll("button")].find(b=>b.textContent.trim()===' + JSON.stringify(label) + ')';
  const formValues = panel + '?[...'+ panel + '.querySelectorAll("textarea")].map(input=>input.value):[]';
  async function reopen(indexes) {
    const alreadyOpen = await browser.evaluate('location.href === ' + JSON.stringify(url));
    await Promise.all([
      once(transitions, url, { signal: AbortSignal.timeout(5_000) }),
      alreadyOpen ? browser.call('Page.reload') : browser.call('Page.navigate', { url }),
    ]);
    await browser.observed(panel + '?.textContent.includes(' + JSON.stringify(folder) + ')');
    await browser.evaluate(button('Edit ' + folder) + '.click()');
    const fields = [folder, indexes.join('\n'), setIds.join('\n')];
    await browser.observed('JSON.stringify(' + formValues + ')===' + JSON.stringify(JSON.stringify(fields)));
    assert.deepEqual(await browser.evaluate(formValues), fields);
  }

  await reopen(indexIds);
  assert.deepEqual(calls, [{ operation: 'scope.defaults', body: { workspace_scope_defaults: {} } }]);
  assert.deepEqual(JSON.parse(await browser.evaluate(panel + '.querySelector("pre").textContent')),
    { schema: 1, entries: [saved] });
  const reversed = [...indexIds].reverse();
  await browser.evaluate('(()=>{const input=' + panel + '.querySelectorAll("textarea")[1];input.value='
    + JSON.stringify(reversed.join('\n')) + ';input.dispatchEvent(new Event("input",{bubbles:true}));})()');
  await browser.evaluate(button('Save workspace defaults') + '.click()');
  await browser.observed(panel + '.textContent.includes("Workspace default saved.")');
  await reopen(reversed);
  await browser.evaluate(button('Clear workspace defaults') + '.click()');
  await browser.observed(panel + '.textContent.includes("No workspace defaults are saved.")');
  assert.deepEqual(calls, [
    { operation: 'scope.defaults', body: { workspace_scope_defaults: {} } },
    { operation: 'scope.default', body: { workspace_scope_default: { folders: [folder], index_ids: reversed, index_set_ids: setIds } } },
    { operation: 'scope.defaults', body: { workspace_scope_defaults: {} } },
    { operation: 'scope.default', body: { workspace_scope_default: { folders: [folder], index_ids: [], index_set_ids: [] } } },
  ]);
});
