// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { EventEmitter, once } from 'node:events';
import { createServer } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserSkip, browserHarness, closeFixtureServer } from '../../ui/test/browserHarness.mjs';
import { person } from './person.mjs';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const route = '/admin/spaces/service/manage/agents';
const bookmark = route + '#agents?view=workspaces';
const folder = 'C:/Fixture workspace';
const pickedFolder = 'C:/Second workspace';
const windowsDrive = '\\\\?\\C:\\';
const indexIds = ['idx_' + 'bb'.repeat(16), 'idx_' + 'aa'.repeat(16)];
const setIds = ['prj_' + 'dd'.repeat(16), 'prj_' + 'cc'.repeat(16)];
const saved = { folder, index_ids: indexIds, index_set_ids: setIds, applied_unix_ms: 1700000000123 };

test('Browser Admin reopens stored defaults in order and submits only whole-index and set selections', {
  skip: browserSkip,
}, async t => {
  const bundle = await build({
    absWorkingDir: root,
    entryPoints: ['src/main.tsx'],
    bundle: true, write: false, platform: 'browser', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact',
  });
  const captureDirectory = process.env.AIRK_MANAGEMENT_BROWSER_AUDIT_CAPTURE;
  const css = captureDirectory ? (await build({ absWorkingDir: root, entryPoints: ['src/browser.css'], bundle: true,
    write: false })).outputFiles[0].contents : undefined;
  let entries = [saved];
  const calls = [];
  const requests = new EventEmitter();
  const server = createServer(async (request, response) => {
    if (request.method === 'GET') {
      if (request.url === route) {
        response.writeHead(200, { 'Content-Type': 'text/html' })
          .end('<!doctype html>' + (css ? '<link rel="stylesheet" href="/style.css">' : '') +
             '<div id="app"></div><script type="module" src="/app.js"></script>');
      } else if (request.url === '/style.css' && css) {
        response.writeHead(200, { 'Content-Type': 'text/css' }).end(css);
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
      requests.emit(operation);
      if (operation === 'scope.default') {
        const { folders, index_ids, index_set_ids } = body.workspace_scope_default;
        entries = index_ids.length || index_set_ids.length
          ? folders.map(folder => ({ folder, index_ids, index_set_ids, applied_unix_ms: saved.applied_unix_ms + 1 }))
          : [];
      }
      result = { status: 'workspace_scope_defaults', entries };
    }
    if (operation === 'files.browse') {
      calls.push({ operation, body });
      const selected = body.folder_browse.path === pickedFolder;
      result = { status: 'folders', listing: { ...(selected ? { path: pickedFolder } : {}),
        breadcrumb: selected ? [{ name: windowsDrive, path: windowsDrive }, { name: 'Second workspace', path: pickedFolder }] : [],
        entries: selected ? [] : [{ name: 'Second workspace', path: pickedFolder, kind: 'folder' }],
        truncated: false, marks_complete: true } };
    }
    if (operation === 'service.health') result = { observation: { instance: '11'.repeat(16) } };
    if (operation === 'catalog.page') {
      const indexes = body.catalog_page.request.kind === 'indexes';
      const names = indexes ? ['Recorded reports', 'Reference papers'] : ['Research sources', 'Review sources'];
      result = { status: 'catalog_page', page: { namespace: '22'.repeat(16), revision: 1, continuation: null,
        items: (indexes ? indexIds : setIds).map((id, index) => ({ kind: indexes ? 'index' : 'project', value: { id, name: names[index] } })) } };
    }
    response.writeHead(200, { 'Content-Type': 'application/json' })
      .end(JSON.stringify({ schema: 'airk-admin/1', ok: true, operation, result }));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => closeFixtureServer(server));
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  const url = 'http://127.0.0.1:' + server.address().port + bookmark;
  const panel = 'document.querySelector("[aria-labelledby=workspace-defaults-heading]")';
  const button = label => '[...' + panel + '.querySelectorAll("button")].find(b=>b.textContent.trim()===' + JSON.stringify(label) + ')';
  const selected = panel + '?[...'+ panel + '.querySelectorAll("input[type=checkbox]:checked")].map(input=>input.value):[]';
  const path = panel + '.querySelector("input:not([type=checkbox])")';
  const toggler = id => panel + '.querySelector(' + JSON.stringify('input[value="' + id + '"]') + ')';
  async function click(label) {
    await browser.observed(button(label) + ' && !' + button(label) + '.disabled');
    await browser.evaluate(button(label) + '.click()');
  }
  let opened = false;
  async function reopen() {
    const read = once(requests, 'scope.defaults', { signal: AbortSignal.timeout(10_000) });
    if (opened) await browser.call('Page.reload', { ignoreCache: true });
    else await browser.call('Page.navigate', { url });
    opened = true;
    await read;
    await browser.observed(panel + '?.innerText.includes("Recorded reports")');
    await click('Edit');
    await browser.observed(selected + '.length === 4');
    assert.equal(await browser.evaluate(path + '.value'), folder);
    assert.deepEqual(await browser.evaluate(selected), [...setIds, ...indexIds]);
    assert.equal(await browser.evaluate(panel + '.querySelector("details.airk-technical-details").open'), false);
    assert.equal(await browser.evaluate(panel + '.innerText.includes(' + JSON.stringify(indexIds[0]) + ')'), false);
  }

  await reopen();
  assert.deepEqual(calls, [{ operation: 'scope.defaults', body: { workspace_scope_defaults: {} } }]);
  await browser.evaluate(panel + '.querySelector("details.airk-technical-details summary").click()');
  assert.deepEqual(JSON.parse(await browser.evaluate(panel + '.querySelector("pre").textContent')).result,
    { status: 'workspace_scope_defaults', entries: [saved] });
  await browser.evaluate(panel + '.querySelector("details.airk-technical-details summary").click()');
  const reversed = [...indexIds].reverse();
  await browser.evaluate(toggler(indexIds[0]) + '.click()');
  await browser.observed(toggler(indexIds[0]) + '.checked === false');
  await browser.evaluate(toggler(indexIds[0]) + '.click()');
  await click('Review folder default');
  await browser.observed(panel + '.innerText.includes("Reference papers, Recorded reports")');
  assert.equal(calls.length, 1, 'review does not write a default');
  await click('Apply folder default');
  await browser.observed(panel + '.innerText.includes("Folder default saved.")');
  await reopen();
  await browser.observed(panel + '.innerText.includes("Reference papers, Recorded reports")');
  await click('Review removal');
  assert.equal(calls.length, 3, 'review does not clear a default');
  await click('Apply folder default');
  await browser.observed(panel + '.innerText.includes("No folder defaults are saved.")');
  assert.deepEqual(calls, [
    { operation: 'scope.defaults', body: { workspace_scope_defaults: {} } },
    { operation: 'scope.default', body: { workspace_scope_default: { folders: [folder], index_ids: reversed, index_set_ids: setIds } } },
    { operation: 'scope.defaults', body: { workspace_scope_defaults: {} } },
    { operation: 'scope.default', body: { workspace_scope_default: { folders: [folder], index_ids: [], index_set_ids: [] } } },
  ]);

  await browser.evaluate('{const input = ' + path + '; input.value = ""; input.dispatchEvent(new Event("input", { bubbles: true }));}');
  await click('Browse…');
  const choice = 'document.querySelector(' + JSON.stringify('.folders button[title="' + pickedFolder + '"]') + ')';
  await browser.observed(choice + ' && !' + choice + '.disabled');
  await browser.evaluate(choice + '.click()');
  await browser.observed(button('Use this folder') + '?.disabled === false');
  assert.equal(await browser.evaluate('document.querySelector(".picker .crumbs button").textContent'), 'C:');
  assert.equal(await browser.evaluate('document.querySelector(".picker p strong[title]").textContent'), 'Second workspace');
  assert.equal(await browser.evaluate('document.querySelector(".picker p strong[title]").title'), pickedFolder);
  if (captureDirectory) {
    t.diagnostic(JSON.stringify({ screenshots: await captureFixturePage(browser, {
      origin: new URL(url).origin, directory: captureDirectory, scene: 'browser-audit-folder-chooser',
    }) }));
  }
  await click('Use this folder');
  assert.equal(await browser.evaluate(path + '.value'), pickedFolder);
  await browser.evaluate(toggler(indexIds[1]) + '.click()');
  await click('Review folder default');
  await browser.observed(panel + '.innerText.includes("Second workspace")');
  assert.deepEqual(calls.slice(4), [
    { operation: 'files.browse', body: { folder_browse: {} } },
    { operation: 'files.browse', body: { folder_browse: { path: pickedFolder } } },
  ], 'choosing and reviewing a folder makes no change');
  await click('Apply folder default');
  await browser.observed(panel + '.innerText.includes("Folder default saved.")');
  assert.deepEqual(calls.at(-1), { operation: 'scope.default',
    body: { workspace_scope_default: { folders: [pickedFolder], index_ids: [indexIds[1]], index_set_ids: [] } } });

  // The saved folder is the same one however a person writes it.
  const user = person(browser);
  for (const written of ['c:\\SECOND workspace', 'C:\\Second workspace\\', '\\\\?\\C:\\Second workspace']) {
    await user.type(path, written);
    await user.see(button('Review removal'));
  }
  await user.press(button('Review removal'));
  await user.press(button('Apply folder default'));
  await user.see(panel + '.innerText.includes("Folder default removed.")');
  assert.deepEqual(calls.at(-1), { operation: 'scope.default',
    body: { workspace_scope_default: { folders: [pickedFolder], index_ids: [], index_set_ids: [] } } });
  await user.type(path, 'C:\\Second workspaces');
  assert.equal(await browser.evaluate(`Boolean(${button('Review removal')})`), false);

  // A path that is not complete says what is wrong beside the button it holds back.
  await user.check(toggler(indexIds[1]));
  await user.see(button('Review folder default') + '.disabled === false');
  await user.type(path, 'payments');
  await user.see(panel + `.innerText.includes(${JSON.stringify(process.platform === 'win32'
    ? 'Enter a full folder path, for example C:\\work\\payments.' : 'Enter a full folder path, for example /home/me/payments.')})`);
  await user.see(panel + '.innerText.includes("To continue, enter a full folder path.")');
  assert.equal(await browser.evaluate(button('Review folder default') + '.disabled'), true);
});
