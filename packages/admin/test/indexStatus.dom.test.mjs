// SPDX-License-Identifier: Apache-2.0
// The Indexes page shows each index's readiness, file count and semantic
// status from its own `indexes.status` reply. The production Admin shell runs
// in Chromium against a disposable loopback fixture; every expected value is
// written out below.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const bundle = await build({
  absWorkingDir: root, bundle: true,
  stdin: { resolveDir: root, contents: "import './src/main';" },
  write: false, platform: 'browser', format: 'iife',
});
const edge = { skip: browserAvailable ? false : 'Chromium unavailable.' };
const prefix = '/admin/api/v1/call/';
const route = '/admin/spaces/service/manage/index-library';
const namespace = '0a'.repeat(16);
const id = byte => 'idx_' + byte.repeat(16);

const READY = id('a1'), INDEXING = id('b2'), FAILED = id('c3'), STARTING = id('d4'), REFUSED = id('e5'), RETIRED = id('f6');
const row = (index, name, folder, tombstone = false) => ({ kind: 'index', value: {
  id: index, name, tombstone, definition_revision: 1, source_revision: 1, source_import: 'complete', policy: null,
  // Folder names that are numbers: a count on the page must come from status.
  backing: { root: 'C:\\fixture\\' + folder, data_root: 'C:\\fixture\\data\\' + folder, collection: name, binding: '5c'.repeat(32) },
} });
const rows = [
  row(READY, 'ready-index', '1441'),
  row(INDEXING, 'indexing-index', '20250'),
  row(FAILED, 'failed-index', '777'),
  row(STARTING, 'starting-index', '4242'),
  row(REFUSED, 'refused-index', '9001'),
  row(RETIRED, 'retired-index', '31337', true),
];
const tool = status => ({ status: 'tool_result',
  result: { content: [{ type: 'text', text: 'status' }], structuredContent: status, isError: false } });
const ready = { version: '1.9.0', health: 'ok', index_state: 'available', publication: { token: 'p-17' },
  files: 1441, chunks: 20250, indexed_vectors: 20250,
  semantic_readiness: { state: 'ready', completed_artifacts: 1441, selected_artifacts: 1441 },
  freshness: { state: 'idle', live_source_verified: false } };
const indexing = { version: '1.9.0', health: 'ok', index_state: 'available', publication: { token: 'p-3' },
  files: 312, chunks: 4100, indexed_vectors: 1900,
  semantic_readiness: { state: 'partial', completed_artifacts: 140, selected_artifacts: 312 },
  freshness: { state: 'running', live_source_verified: false } };
const failed = { version: '1.9.0', health: 'degraded', index_state: 'unavailable', publication: null, files: null, chunks: null,
  freshness: { state: 'failed' },
  index_error: { code: 'index_open_failed', retryable: false, message: 'The published snapshot could not be opened.' } };
const starting = { version: '1.9.0', health: 'unknown', index_state: 'unknown', publication: null, files: null, chunks: null,
  requested_scope: { confirmed: false, selection: { index_ids: [STARTING] } },
  index_error: { code: 'service_starting', stage: 'observation', retryable: true,
    message: 'The AIRK service is starting, so index readiness is not observed yet. Check status again shortly.',
    warm_up: { uptime_ms: 41000, startup_window_ms: 300000 } } };
const warmed = { version: '1.9.0', health: 'ok', index_state: 'available', publication: { token: 'p-9' },
  files: 58, chunks: 600, indexed_vectors: 0, vectors_enabled: false,
  semantic_readiness: { state: 'disabled' }, freshness: { state: 'idle', live_source_verified: false } };

/** The rendered status of one index: its state and each field's text and value. */
const shown = index => `(() => {
  const status = document.querySelector('.catalog-list li.item .index-status[data-index-id="${index}"]');
  if (!status) return null;
  const field = name => { const node = status.querySelector('[data-field="' + name + '"]');
    return node ? { text: node.textContent, value: node.getAttribute('data-value') } : null; };
  return { state: status.getAttribute('data-index-status'), readiness: field('readiness')?.text ?? null,
    files: field('files'), semantic: field('semantic'), reason: field('reason')?.text ?? null,
    item: status.closest('li.item').querySelector('strong')?.textContent ?? null };
})()`;

async function until(browser, expression, label) {
  const deadline = Date.now() + 20_000;
  for (;;) {
    if (await browser.evaluate(expression)) return;
    if (Date.now() > deadline) throw Error('Deadline: ' + label);
    await browser.observed('true');
  }
}

test('browser Admin Indexes shows readiness, file count and semantic status from each status reply', edge, async t => {
  const calls = [];
  let inFlight = 0, widest = 0, warm = false, refuse = true;
  const answer = (operation, body) => {
    if (operation === 'service.health') return { observation: { instance: '11'.repeat(16) } };
    if (operation === 'catalog.page') {
      return { page: { namespace, revision: 7, continuation: null, items: body.catalog_page.request.kind === 'indexes' ? rows : [] } };
    }
    if (operation !== 'indexes.status') return {};
    switch (body.index_id) {
      case READY: return tool(ready);
      case INDEXING: return tool(indexing);
      case FAILED: return tool(failed);
      case STARTING: return tool(warm ? warmed : starting);
      case REFUSED: return refuse
        ? { refusal: { status: 409, error: { class: 'refused', code: 'scoped_read_unavailable', retryable: false } } }
        : tool(ready);
      default: throw Error('unexpected status read for ' + body.index_id);
    }
  };
  const server = createServer(async (request, response) => {
    if (request.url === route) {
      response.writeHead(200, { 'Content-Type': 'text/html',
        'Set-Cookie': 'airk_admin=fixture; HttpOnly; SameSite=Strict; Path=/admin' });
      response.end('<!doctype html><div id="app"></div>');
      return;
    }
    if (request.url === '/admin-fixture.js') {
      response.writeHead(200, { 'Content-Type': 'application/javascript' });
      response.end(bundle.outputFiles[0].text);
      return;
    }
    if (!request.url.startsWith(prefix)) { response.writeHead(404).end(); return; }
    const operation = request.url.slice(prefix.length);
    let input = '';
    for await (const chunk of request) input += chunk;
    const body = JSON.parse(input);
    const status = operation === 'indexes.status';
    if (status) {
      calls.push(body);
      widest = Math.max(widest, ++inFlight);
      // Hold the reply for a turn of the event loop so overlapping reads would be seen.
      await new Promise(resolve => setImmediate(resolve));
    }
    const result = answer(operation, body);
    if (status) inFlight--;
    const refusal = result.refusal;
    response.writeHead(refusal ? refusal.status : 200, { 'Content-Type': 'application/json' });
    response.end(JSON.stringify(refusal
      ? { schema: 'airk-admin/1', ok: false, operation, error: refusal.error }
      : { schema: 'airk-admin/1', ok: true, operation, result }));
  });
  let browser;
  try {
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    browser = await browserHarness();
    await browser.call('Page.navigate', { url: 'http://127.0.0.1:' + server.address().port + route });
    await browser.observed("!!document.querySelector('#app')");
    await browser.evaluate("document.head.append(Object.assign(document.createElement('script'), { src: '/admin-fixture.js' })); true");
    const settled = index => `(${shown(index)})?.state !== 'pending' && (${shown(index)}) !== null`;
    for (const index of [READY, INDEXING, FAILED, STARTING, REFUSED]) await until(browser, settled(index), 'status of ' + index);

    assert.deepEqual(await browser.evaluate(shown(READY)), { item: 'ready-index', state: 'ready', readiness: 'Ready',
      files: { text: 'Files: 1,441', value: '1441' },
      semantic: { text: 'Semantic: Semantic coverage ready · 1,441 of 1,441 selected files · 20,250 vectors', value: 'ready' },
      reason: null });
    assert.deepEqual(await browser.evaluate(shown(INDEXING)), { item: 'indexing-index', state: 'indexing', readiness: 'Indexing',
      files: { text: 'Files: 312', value: '312' },
      semantic: { text: 'Semantic: Semantic coverage is partial · 140 of 312 selected files · 1,900 vectors', value: 'partial' },
      reason: 'Saved source changes are being indexed. Counts describe the published snapshot.' });
    assert.deepEqual(await browser.evaluate(shown(FAILED)), { item: 'failed-index', state: 'failed', readiness: 'Failed',
      files: { text: 'Files: not reported', value: '' },
      semantic: { text: 'Semantic: Semantic status unknown', value: 'unknown' },
      reason: 'The index is not readable: index_open_failed — The published snapshot could not be opened.' });
    // Decision 84: a starting service shows its state and message, with no file or semantic field at all.
    assert.deepEqual(await browser.evaluate(shown(STARTING)), { item: 'starting-index', state: 'starting',
      readiness: 'Service starting', files: null, semantic: null,
      reason: 'The AIRK service is starting, so index readiness is not observed yet. Check status again shortly.' });
    assert.deepEqual(await browser.evaluate(shown(REFUSED)), { item: 'refused-index', state: 'unavailable',
      readiness: 'Status unavailable', files: null, semantic: null,
      reason: 'The status read was refused: scoped_read_unavailable.' });
    // Folder names such as 9001 and 4242 are on the page, but never as a count.
    assert.equal(await browser.evaluate("document.querySelector('main').textContent.includes('C:\\\\fixture\\\\9001')"), true);
    assert.deepEqual(await browser.evaluate("[...document.querySelectorAll('.index-status [data-field=\"files\"]')].map(node => node.getAttribute('data-value'))"),
      ['1441', '312', '']);
    // A retired index is listed without a status read.
    assert.equal(await browser.evaluate(`[...document.querySelectorAll('.catalog-list li.item')].some(item => item.textContent.includes('${RETIRED}'))`), true);
    assert.equal(await browser.evaluate(shown(RETIRED)), null);
    assert.deepEqual(calls.slice(0, 5), [READY, INDEXING, FAILED, STARTING, REFUSED].map(index => ({ index_id: index })));
    assert.equal(widest, 1, 'status reads overlapped');

    // The starting row is read again on its own and then shows the observed index.
    warm = true;
    await until(browser, `(${shown(STARTING)})?.state === 'ready'`, 'the warmed service status');
    assert.deepEqual(await browser.evaluate(shown(STARTING)), { item: 'starting-index', state: 'ready', readiness: 'Ready',
      files: { text: 'Files: 58', value: '58' },
      semantic: { text: 'Semantic: Vector search is turned off · 0 vectors', value: 'disabled' }, reason: null });
    assert.ok(calls.slice(5).every(call => call.index_id === STARTING), 'only the starting index was read again');

    // Check status reads that one index again and replaces the refusal.
    refuse = false;
    const before = calls.length;
    await browser.evaluate(`[...document.querySelectorAll('.index-status[data-index-id="${REFUSED}"] button')].find(button => button.textContent.trim() === 'Check status').click(); true`);
    await until(browser, `(${shown(REFUSED)})?.state === 'ready'`, 'the refreshed status');
    assert.deepEqual(calls.slice(before), [{ index_id: REFUSED }]);
    assert.deepEqual((await browser.evaluate(shown(REFUSED))).files, { text: 'Files: 1,441', value: '1441' });

    // The complete native result stays available beside the summary.
    await browser.evaluate(`(() => { const details = document.querySelector('.index-status[data-index-id="${INDEXING}"] details'); details.open = true; details.dispatchEvent(new Event('toggle')); return true; })()`);
    await until(browser, `document.querySelector('.index-status[data-index-id="${INDEXING}"] details pre')?.textContent.includes('"indexed_vectors": 1900')`, 'the complete status result');
    assert.equal(widest, 1, 'status reads overlapped');
  } finally {
    try { await browser?.close(); } finally {
      const closed = once(server, 'close');
      server.close();
      await closed;
      t.diagnostic(JSON.stringify({ browser_ownership: browser?.observation }));
    }
  }
});
