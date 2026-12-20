// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserHarness, browserSkip, closeFixtureServer } from '../../../ui/test/browserHarness.mjs';
import { person } from '../../../admin/test/person.mjs';

const projectA = 'prj_' + '11'.repeat(16), projectB = 'prj_' + '22'.repeat(16);
const index = 'idx_' + '33'.repeat(16), namespace = '44'.repeat(16);
const source = 'C:/Fixture/Field Notes', serviceInstance = '55'.repeat(16);
const review = '66'.repeat(16), binding = '77'.repeat(32);
const specimen = [
  "import { renderManagement } from './packages/vscode/src/editorWebview/management';",
  "const root = document.getElementById('management');",
  "renderManagement(root, fixture.state, fixture.send);",
].join('\n');

function fixtureScript() {
  const values = { projectA, projectB, index, namespace, source, serviceInstance, review, binding };
  return 'window.fixture = (' + makeFixture.toString() + ')(' + JSON.stringify(values) + ');';
}

function makeFixture({ projectA, projectB, index, namespace, source, serviceInstance, review, binding }) {
  let draft;
  window.opened = projectA;
  window.posts = [];
  const state = {
    screen: 'indexes', serviceInstance, ready: { trusted: true, nativeEnabled: true, service: 'ready' },
    observations: [], workspaceChoices: [], workspaceFolders: [source],
    indexSetup: { folder: source, sequence: 1 },
  };
  function answer(operation, body) {
    if (operation === 'catalog.page') {
      const request = body.catalog_page.request;
      const items = request.kind === 'memberships' ? [{ kind: 'membership', value: {
        project_id: projectB, index_id: index, revision: 1,
        rules: [{ at: { index_id: index, source_root_id: 'src_' + '0f'.repeat(16), path: '' }, mode: 'subtree' }],
      } }] : request.kind === 'projects' ? [{ kind: 'project', value: {
        id: projectB, name: 'New project B', definition_revision: 1, scope_revision: 1, defaults_revision: 1, default_indexes: [index],
      } }] : [];
      return { result: { status: 'catalog_page', page: { namespace, revision: 12, items, continuation: null } } };
    }
    if (operation === 'files.browse') return { result: { status: 'folders', listing: {
      schema: 1, entries: [{ name: 'Indexes', path: 'C:/Fixture/Storage', kind: 'folder', start: 'airk_location', airk_location: 'data' }],
      breadcrumb: [], truncated: false, marks_complete: true,
    } } };
    if (operation === 'catalog.index_setup_draft') {
      const selection = body.catalog_index_setup_draft.selection;
      draft = { schema: 1, storage_action: 'create_missing_leaf', review_digest: 'ab'.repeat(32), request: {
        caller: serviceInstance, key: { namespace, epoch: 1, nonce: review }, expected_catalog_revision: 12,
        name: selection.name, setup_watch: selection.setup_watch,
        registration: { root: selection.primary_root, data_root: selection.data_root, collection: selection.collection, binding },
        sources: [{ canonical_path: selection.primary_root, aliases: [], owner: true }],
      } };
      return { review, result: { status: 'catalog_index_setup_draft', draft,
        likely_omitted: { state: 'partial', files: 4, formats: [{ extension: 'pdf', files: 3 }, { extension: '', files: 1 }] } } };
    }
    if (operation === 'catalog.index_setup_apply') return {
      request: { nonce: review, state: 'completed' }, result: { status: 'catalog_index_setup_applied', receipt: {
        schema: 1, operation_id: review, request: draft.request, request_digest: 'ab'.repeat(32), index_id: index,
        source_ids: ['src_' + '88'.repeat(16)], stage: 'ready', catalog_revision: 12, source_revision: 1,
        preparation: null, completion: null,
      } },
    };
    return { result: {} };
  }
  function send(message) {
    if (message.type === 'open-workbench') {
      window.posts.push(message);
      if (message.projectId) window.opened = message.projectId;
      return;
    }
    const respond = result => window.postMessage({
      type: 'management.admin-result', requestId: message.requestId, result,
    }, '*');
    if (message.type === 'admin.session') respond({ epoch: 1, serviceInstance, pending: [] });
    if (message.type === 'admin.call') respond({ epoch: 1, reply: { httpStatus: 200, body: JSON.stringify({
      schema: 'airk-admin/1', ok: true, operation: message.operation, ...answer(message.operation, message.payload.body),
    }) } });
    if (message.type === 'management.index-status') respond({ ok: false, nativeError: { code: 'fixture_status_unavailable' } });
  }
  return { state, send };
}

test('A3 Folder added opens its new project in VS Code Workbench', { skip: browserSkip }, async () => {
  const [{ contents }] = (await build({
    stdin: { contents: specimen, resolveDir: fileURLToPath(new URL('../../../..', import.meta.url)) },
    bundle: true, write: false, platform: 'browser', jsx: 'automatic', jsxImportSource: 'preact',
    alias: { preact: fileURLToPath(new URL('../../../admin/node_modules/preact', import.meta.url)) },
  })).outputFiles;
  const server = createServer((request, response) => {
    if (request.url === '/management.js') return response.writeHead(200, { 'Content-Type': 'application/javascript' }).end(contents);
    response.writeHead(200, { 'Content-Type': 'text/html' }).end(
      '<!doctype html><main id="management"></main><script>' + fixtureScript() + '</script><script src="/management.js"></script>',
    );
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  let browser;
  try {
    browser = await browserHarness((method, data) => {
      if (method === 'Runtime.exceptionThrown') console.error(data.exceptionDetails.exception?.description ?? data.exceptionDetails.text);
    });
    await browser.call('Runtime.enable');
    await browser.call('Page.navigate', { url: 'http://127.0.0.1:' + server.address().port });
    const user = person(browser);
    const button = name => '[...document.querySelectorAll("main button")].find(node => node.checkVisibility() && node.textContent === ' + JSON.stringify(name) + ')';
    await user.press(button('Review setup'));
    const likely = 'document.querySelector("[data-field=likely-omitted]")';
    await user.see(likely + '?.checkVisibility()');
    assert.equal(await browser.evaluate(likely + '.textContent'),
      'At least 4 files (3 .pdf, 1 other). This is judged from file names, so the number can change. AIRK did not look through everything.');
    await user.press(button('Add folder'));
    await user.see('document.querySelector(".airk-outcome-success")?.innerText.includes("New project B")');
    assert.equal(await browser.evaluate('opened'), projectA);
    await user.press(button('Open in Workbench'));
    assert.deepEqual(await browser.evaluate('posts'), [{ type: 'open-workbench', projectId: projectB }]);
    assert.equal(await browser.evaluate('opened'), projectB);
  } finally {
    try { await browser?.close(); } finally { await closeFixtureServer(server); }
  }
});
