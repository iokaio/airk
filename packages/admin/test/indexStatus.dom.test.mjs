// SPDX-License-Identifier: Apache-2.0
// The Indexes page shows each index's readiness, file count and semantic
// status from its own `indexes.status` reply. The production Admin shell runs
// in Chromium against a disposable loopback fixture; every expected value is
// written out below.
import assert from 'node:assert/strict';
import { EventEmitter, once } from 'node:events';
import { createServer } from 'node:http';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { person } from './person.mjs';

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

/** What the open index page states. Detailed coverage stays under Details. */
const shown = index => `(() => {
  const status = [...document.querySelectorAll('.page-facts [data-index-id="${index}"]')].find(node => !node.closest('[hidden]'));
  if (!status) return null;
  const page = status.closest('main');
  const field = name => { const node = [...page.querySelectorAll('[data-field="' + name + '"]')].find(node => !node.closest('[hidden]'));
    return node ? { text: node.textContent, value: node.getAttribute('data-value') } : null; };
  return { state: status.getAttribute('data-index-status'), readiness: status.firstElementChild.textContent,
    files: field('files'), semantic: field('semantic'), reason: field('reason')?.text ?? null,
    item: [...page.querySelectorAll('h1')].find(node => !node.closest('[hidden]'))?.textContent ?? null };
})()`;

const list = 'table[aria-label="Indexes"]';
const tableStatus = index => `document.querySelector('${list} [data-index-id="${index}"]')?.firstElementChild.textContent`;
const users = new WeakMap();
const userOf = browser => { if (!users.has(browser)) users.set(browser, person(browser)); return users.get(browser); };
const backToList = async browser => {
  const back = "[...document.querySelectorAll('.back-link button')].find(button => button.checkVisibility())";
  if (await browser.evaluate(`!!(${back})`)) await userOf(browser).press(back);
  await until(browser, `document.querySelector('${list}')?.checkVisibility()`, 'the list of indexes');
};
const openStatus = async (browser, index, name) => {
  await backToList(browser);
  await clickButton(browser, name, `${list} tr:has([data-index-id="${index}"]) button`);
  await until(browser, `!['pending', undefined].includes((${shown(index)})?.state)`, 'selected index status');
};

async function until(browser, expression, label) {
  // A state that changes by itself is read again after a few seconds.
  await userOf(browser).see(expression, { patience: 20_000 }).catch(error => { throw Error(label + ': ' + error.message, { cause: error }); });
}

async function withStatusPage(t, answer, exercise, hash = '') {
  const calls = [];
  let inFlight = 0, widest = 0;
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
    const { review, ...result } = await answer(operation, body);
    if (status) inFlight--;
    const refusal = result.refusal;
    response.writeHead(refusal ? refusal.status : 200, { 'Content-Type': 'application/json' });
    response.end(JSON.stringify(refusal
      ? { schema: 'airk-admin/1', ok: false, operation, error: refusal.error }
      : { schema: 'airk-admin/1', ok: true, operation, result, ...(review && { review }) }));
  });
  let browser;
  try {
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    browser = await browserHarness();
    await browser.call('Page.navigate', { url: 'http://127.0.0.1:' + server.address().port + route + hash });
    await browser.observed("!!document.querySelector('#app')");
    await browser.evaluate("document.head.append(Object.assign(document.createElement('script'), { src: '/admin-fixture.js' })); true");
    await exercise(browser, calls, () => widest);
  } finally {
    try { await browser?.close(); } finally {
      const closed = once(server, 'close');
      server.close();
      await closed;
      t.diagnostic(JSON.stringify({ browser_ownership: browser?.observation }));
    }
  }
}

test('index settings show the observed value and clear it when the selected setting changes', edge, async t => {
  const requests = [];
  const answer = (operation, input) => {
    if (operation === 'service.health') return { observation: { instance: '11'.repeat(16) } };
    if (operation === 'catalog.page') return { page: { namespace, revision: 7, continuation: null,
      items: input.catalog_page.request.kind === 'indexes' ? [rows[0]] : [] } };
    if (operation === 'catalog.detail') return { detail: { namespace, revision: 7, item: rows[0] } };
    if (operation === 'indexes.status') return tool(ready);
    if (operation === 'usage.document') {
      requests.push(input);
      const document = input.usage_document.read.settings.view === 'roots'
        ? { primary_root: 'C:/Fictional/Atlas', configured: {}, indexed: {}, generation: 8, pending_index: false }
        : { file_bytes: 0, files: 150 };
      return { status: 'usage_document', document };
    }
    return {};
  };
  await withStatusPage(t, answer, async browser => {
    await openStatus(browser, READY, 'ready-index');
    await clickButton(browser, 'Settings', '[aria-label="Index views"] button');
    await openFold(browser, 'Details');
    await clickButton(browser, 'Check settings');
    await until(browser, 'document.querySelector(\'[aria-label="Source folders for ready-index"]\') !== null', 'source observation');
    const fact = label => '[...document.querySelectorAll("dt")].find(node => node.textContent === ' + JSON.stringify(label) + ')?.nextElementSibling.textContent';
    assert.equal(await browser.evaluate(fact('Primary folder')), 'C:/Fictional/Atlas');
    assert.equal(await browser.evaluate(fact('Indexed version')), '8');
    await browser.evaluate(`{ const field = [...document.querySelectorAll('label')].find(node => node.textContent.startsWith('Setting to check')).querySelector('select');
      field.value = 'scan_limits'; field.dispatchEvent(new Event('change', { bubbles: true })); }`);
    assert.equal(await browser.evaluate(fact('Indexed version')), undefined);
    await clickButton(browser, 'Check settings');
    await until(browser, fact('Per-file limit') + ' === "0 bytes"', 'observed zero byte limit');
    assert.equal(await browser.evaluate(fact('Total file size limit')), 'Not reported');
    assert.equal(await browser.evaluate(fact('Files allowed')), '150');
    assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="File scan limits for ready-index"]\').nextElementSibling.open'), false);
    // The tab reads the meaning-based search setting for its own row. Everything else waits for Check settings.
    const checks = requests.filter(request => request.usage_document.read.settings.view !== 'vector_status');
    assert.deepEqual(checks, ['roots', 'scan_limits'].map(view => ({
      usage_document: { project: '5c'.repeat(32), read: { settings: { view } } },
    })));
  });
});

// What the service really returns for one index: its status covers the published
// index only. Jobs, the pause, watching and the meaning-based setting are separate reads.
const observed = { version: '1.9.1', health: 'unknown', index_state: 'available', publication: { token: 'p-4' },
  files: 12, chunks: 40, indexed_vectors: 40, query_concurrency: 16,
  semantic_readiness: { state: 'ready', completed_artifacts: 12, selected_artifacts: 12 },
  freshness: { state: 'unavailable', live_source_verified: false } };
const unpublished = { version: '1.9.1', health: 'unknown', index_state: 'unavailable', publication: null, files: null, chunks: null,
  freshness: { state: 'unavailable', live_source_verified: false },
  index_error: { code: 'index_status_unavailable', retryable: false } };
const jobOf = (kind, state) => ({ id: '9e'.repeat(32), kind, state });
const setting = name => `(() => { const row = [...document.querySelectorAll('.setting')].find(node => node.checkVisibility() && node.querySelector('strong').textContent === ${JSON.stringify(name)});
  return row && [row.children[1].textContent, ...[...row.querySelectorAll('button')].map(button => button.textContent)].join(' | '); })()`;

test('index settings show each reported state and read it again after a change', edge, async t => {
  const project = '5c'.repeat(32);
  const service = { paused: false, watching: true, meaning: true, refuse: false };
  const sent = [];
  const refusal = { refusal: { status: 404, error: { class: 'not_found', code: 'admin_operation_unknown', retryable: false } } };
  const answer = (operation, input) => {
    switch (operation) {
      case 'service.health': return { observation: { instance: '11'.repeat(16) } };
      case 'catalog.page': return { page: { namespace, revision: 7, continuation: null, items: input.catalog_page.request.kind === 'indexes' ? [rows[0]] : [] } };
      case 'catalog.detail': return { detail: { namespace, revision: 7, item: rows[0] } };
      case 'indexes.status': return tool(observed);
      case 'indexes.progress': return service.refuse ? refusal : { status: 'progress', project, project_paused: service.paused, pending_job: null, queued_jobs: [],
        observation: { job: jobOf('verify', 'succeeded'), progress: { phase: 'finished', captured_files: 12, total_files: null } } };
      case 'indexes.watch_state': return service.refuse ? refusal : { status: 'watch', project, observation: { enabled: service.watching } };
      case 'usage.document': return service.refuse ? refusal : { status: 'usage_document', document: { enabled: service.meaning, indexed_vectors: 40, pending_reindex: false } };
      // The reply claims the opposite of the state, so a page that trusted it would be wrong.
      case 'indexes.watch': sent.push(input); service.watching = input.configure_watch.enabled; return { status: 'watch', project, observation: { enabled: !service.watching } };
      case 'indexes.pause': sent.push(input); service.paused = input.pause.paused; return { status: 'project', project: { paused: !service.paused } };
      case 'indexes.prepare_configuration': return { status: 'configuration_prepared', request: { configuration: input.prepare_configuration.draft } };
      case 'indexes.configure': return { status: 'job', job: jobOf('configure', 'running') };
      default: return {};
    }
  };
  await withStatusPage(t, answer, async browser => {
    const state = (name, expected) => until(browser, `${setting(name)} === ${JSON.stringify(expected)}`, name + ' as ' + expected);
    await openStatus(browser, READY, 'ready-index');
    await until(browser, "document.querySelector('main').innerText.includes('Watching for file changes')", 'watching beside the name');
    await clickButton(browser, 'Settings', '[aria-label="Index views"] button');
    await state('Indexing', 'On | Pause indexing…');
    await state('Watch for file changes', 'On | Stop watching…');
    await state('Meaning-based search', 'On | Turn off…');
    await state('Saved source changes', 'None waiting | Update the index…');

    await clickButton(browser, 'Stop watching…');
    await clickButton(browser, 'Stop watching');
    await state('Watch for file changes', 'Off | Start watching…');
    await state('Indexing', 'On | Pause indexing…');

    await clickButton(browser, 'Start watching…');
    await clickButton(browser, 'Start watching');
    await state('Watch for file changes', 'On | Stop watching…');
    await clickButton(browser, 'Pause indexing…');
    await clickButton(browser, 'Pause indexing');
    await state('Indexing', 'Paused | Resume indexing…');
    // A pause says nothing about watching.
    await state('Watch for file changes', 'On | Stop watching…');
    assert.deepEqual(sent, [
      { configure_watch: { project, enabled: false } }, { configure_watch: { project, enabled: true } }, { pause: { project, paused: true } },
    ]);

    // A saved setting changes when its job ends. The service reports no running job of this kind, and the page shows it without a reload.
    await clickButton(browser, 'Turn off\u2026');
    await clickButton(browser, 'Apply setting');
    await until(browser, "document.querySelector('main').innerText.includes('Configuration job: Running.')", 'the accepted change');
    await state('Meaning-based search', 'On | Turn off\u2026');
    service.meaning = false;
    await state('Meaning-based search', 'Off | Turn on\u2026');

    service.refuse = true;
    await clickButton(browser, 'Refresh', '.page-head button, header button');
    await state('Watch for file changes', 'Not reported | Stop watching… | Start watching… | Refresh');
    await state('Indexing', 'Not reported | Pause indexing… | Resume indexing… | Refresh');
    await state('Meaning-based search', 'Not reported | Turn off… | Turn on… | Refresh');
    assert.deepEqual(await browser.evaluate("[...document.querySelectorAll('main [role=alert]')].filter(node => node.checkVisibility()).map(node => node.textContent)"), []);
    service.refuse = false;
    service.meaning = true;
    await clickButton(browser, 'Refresh', '.setting button');
    await state('Meaning-based search', 'On | Turn off…');
    await state('Indexing', 'Paused | Resume indexing…');
  });
});

test('a settings read that AIRK dropped is made again while its row says so, and not after leaving', edge, async t => {
  let dropping = false;
  const reads = [];
  const dropped = { refusal: { status: 409, error: { class: 'refused', code: 'usage_read_failed', retryable: false,
    native: { message: 'native project read failed; see the complete result', status: 'usage_read_failed',
      native: { code: 'service_request_outcome_unknown', status: 'failure' } } } } };
  const answer = (operation, input) => {
    switch (operation) {
      case 'service.health': return { observation: { instance: '11'.repeat(16) } };
      case 'catalog.page': return { page: { namespace, revision: 7, continuation: null, items: input.catalog_page.request.kind === 'indexes' ? [rows[0]] : [] } };
      case 'catalog.detail': return { detail: { namespace, revision: 7, item: rows[0] } };
      case 'indexes.status': return tool(observed);
      case 'indexes.progress': return { status: 'progress', project: '5c'.repeat(32), project_paused: false, pending_job: null, queued_jobs: [], observation: null };
      case 'indexes.watch_state': return { status: 'watch', project: '5c'.repeat(32), observation: { enabled: true } };
      case 'usage.document': reads.push(input.usage_document.read.settings.view);
        return dropping ? dropped : { status: 'usage_document', document: { enabled: true } };
      default: return {};
    }
  };
  await withStatusPage(t, answer, async browser => {
    const state = expected => until(browser, `${setting('Meaning-based search')} === ${JSON.stringify(expected)}`, 'meaning-based search as ' + expected);
    const pauses = expected => until(browser, `JSON.stringify(window.pauses.map(pause => pause.state)) === ${JSON.stringify(JSON.stringify(expected))}`, 'pauses ' + expected);
    const refresh = () => clickButton(browser, 'Refresh', '.page-head button, header button');
    const view = name => clickButton(browser, name, '[aria-label="Index views"] button');
    await openStatus(browser, READY, 'ready-index');
    await view('Settings');
    await state('On | Turn off\u2026');
    // Only the pause before a repeated read lasts 500 ms, and the test decides when it ends.
    await browser.evaluate(`{ const later = window.setTimeout.bind(window), cancel = window.clearTimeout.bind(window);
      window.pauses = [];
      window.setTimeout = (run, ms, ...rest) => ms === 500 ? -window.pauses.push({ state: 'waiting', end() { this.state = 'ended'; run(); } }) : later(run, ms, ...rest);
      window.clearTimeout = id => { if (id < 0) { const pause = window.pauses[-id - 1]; if (pause.state === 'waiting') pause.state = 'cancelled'; } else cancel(id); }; }`);

    dropping = true;
    await refresh();
    await pauses(['waiting']);
    await state('Checking\u2026 | Turn off\u2026');
    await browser.evaluate('window.pauses[0].end()');
    await pauses(['ended', 'waiting']);
    dropping = false;
    await browser.evaluate('window.pauses[1].end()');
    await state('On | Turn off\u2026');
    assert.equal(reads.length, 4);

    // Another view of the index ends the read. Coming back starts a new one.
    dropping = true;
    await refresh();
    await pauses(['ended', 'ended', 'waiting']);
    await view('Overview');
    await pauses(['ended', 'ended', 'cancelled']);
    dropping = false;
    await view('Settings');
    await state('On | Turn off\u2026');
    assert.equal(reads.length, 6);

    // So does leaving the index.
    dropping = true;
    await refresh();
    await pauses(['ended', 'ended', 'cancelled', 'waiting']);
    await backToList(browser);
    await pauses(['ended', 'ended', 'cancelled', 'cancelled']);
    assert.equal(reads.length, 7);
    assert.deepEqual([...new Set(reads)], ['vector_status']);
  });
});

test('a folder added a moment ago reads as indexing until its first index is ready', edge, async t => {
  const project = '5c'.repeat(32);
  let step = 'waiting';
  const answer = (operation, input) => {
    switch (operation) {
      case 'service.health': return { observation: { instance: '11'.repeat(16) } };
      case 'catalog.page': return { page: { namespace, revision: 7, continuation: null, items: input.catalog_page.request.kind === 'indexes' ? [rows[0]] : [] } };
      case 'catalog.detail': return { detail: { namespace, revision: 7, item: rows[0] } };
      case 'indexes.status': return tool(step === 'done' ? observed : unpublished);
      case 'indexes.progress': return { status: 'progress', project, project_paused: false, queued_jobs: [],
        pending_job: step === 'waiting' ? jobOf('index', 'pending') : null,
        observation: { job: step === 'waiting' ? jobOf('model_setup', 'succeeded') : jobOf('index', step === 'running' ? 'running' : 'succeeded'),
          progress: step === 'running' ? { phase: 'extracting', captured_files: 5, total_files: 12 } : { phase: 'finished', captured_files: 0, total_files: null } } };
      default: return {};
    }
  };
  await withStatusPage(t, answer, async browser => {
    const line = text => until(browser, `[...document.querySelectorAll('.page-facts [role=status]')].some(node => node.checkVisibility() && node.textContent === ${JSON.stringify(text)})`, text);
    await until(browser, `${tableStatus(READY)} === 'Indexing'`, 'the new folder in the list');
    await openStatus(browser, READY, 'ready-index');
    await line('Waiting to run');
    step = 'running';
    await line('Reading files · 5 of 12 files');
    step = 'done';
    await line('Idle. No indexing work is waiting.');
    assert.equal((await browser.evaluate(shown(READY))).readiness, 'Ready');
  });
});

test('a source folder change shows as indexing, and its folder as included once that ends', edge, async t => {
  const project = '5c'.repeat(32);
  let step = 'paused';
  const source = (name, owner) => ({ kind: 'source', value: { id: 'src_' + name.repeat(16), index_id: READY, owner, aliases: [],
    canonical_path: 'C:\\fixture\\' + name, enabled: step === 'done' } });
  const answer = (operation, input) => {
    switch (operation) {
      case 'service.health': return { observation: { instance: '11'.repeat(16) } };
      case 'catalog.page': { const { kind } = input.catalog_page.request;
        return { page: { namespace, revision: 7, continuation: null, items: kind === 'indexes' ? [rows[0]] : kind === 'sources' ? [source('1a', true), source('2b', false)] : [] } }; }
      case 'catalog.detail': return { detail: { namespace, revision: 7, item: rows[0] } };
      case 'indexes.status': return step === 'done' ? tool(observed) : step === 'failed before' ? tool({ ...observed, freshness: { state: 'failed' } })
        : { refusal: { status: 409, error: { code: 'scoped_read_unavailable', class: 'refused', retryable: false } } };
      case 'indexes.progress': return { status: 'progress', project, project_paused: step === 'paused', queued_jobs: [], observation: null,
        pending_job: step === 'done' ? null : jobOf('index', step === 'failed before' ? 'running' : 'pending') };
      default: return {};
    }
  };
  await withStatusPage(t, answer, async browser => {
    const folders = `[...document.querySelectorAll('main tr')].filter(row => row.checkVisibility() && /fixture.(1a|2b)/.test(row.textContent)).map(row => row.cells[1].textContent).join()`;
    await openStatus(browser, READY, 'ready-index');
    assert.deepEqual((({ readiness, reason }) => [readiness, reason])(await browser.evaluate(shown(READY))),
      ['Paused', 'A change to this index is waiting until indexing resumes.']);
    await clickButton(browser, 'Sources', '[aria-label="Index views"] button');
    await until(browser, `${folders} === 'Not included,Not included'`, 'the folders while the change waits');
    step = 'applying';
    await clickButton(browser, 'Refresh');
    await until(browser, `(${shown(READY)})?.readiness === 'Indexing'`, 'the change being applied');
    // A job can also run on an index whose last update failed. Its end is followed too.
    step = 'failed before';
    await until(browser, `(${shown(READY)})?.readiness === 'Needs attention'`, 'the failed update');
    step = 'done';
    await until(browser, `(${shown(READY)})?.readiness === 'Ready' && ${folders} === 'Included,Included'`, 'the folders once the change is applied');
  });
});

test('a status read that never reached its index is made again, and its failure is shown only if it lasts', edge, async t => {
  const notRead = { status: 'tool_result', result: { isError: true, content: [{ type: 'text', text: 'refused' }],
    structuredContent: { error: { code: 'scoped_connection_unavailable', query_submitted: false, retryable: false } } } };
  let refusals = 2;
  const answer = (operation, input) => {
    switch (operation) {
      case 'service.health': return { observation: { instance: '11'.repeat(16) } };
      case 'catalog.page': return { page: { namespace, revision: 7, continuation: null, items: input.catalog_page.request.kind === 'indexes' ? [rows[0]] : [] } };
      case 'indexes.status': return refusals-- > 0 ? notRead : tool(ready);
      default: return {};
    }
  };
  await withStatusPage(t, answer, async (browser, calls) => {
    await until(browser, `${tableStatus(READY)} === 'Ready'`, 'the status after two reads that did not run');
    assert.equal(calls.length, 3);
    refusals = 99;
    await clickButton(browser, 'Refresh');
    await until(browser, `${tableStatus(READY)} === 'Status unavailable'`, 'the failure that lasts');
    assert.equal(calls.length, 7, 'one read and three repeats');
  });
});

test('legacy index labels use their source folder in the list, filter and details', edge, async t => {
  const nativeName = '4a'.repeat(32);
  const legacy = row(READY, nativeName, 'Field notes');
  legacy.value.backing.binding = nativeName;
  const answer = (operation, input) => {
    if (operation === 'service.health') return { observation: { instance: '11'.repeat(16) } };
    if (operation === 'catalog.page') return { page: { namespace, revision: 7, continuation: null,
      items: input.catalog_page.request.kind === 'indexes' ? [legacy] : [] } };
    if (operation === 'catalog.detail') return { detail: { namespace, revision: 7, item: legacy } };
    if (operation === 'indexes.status') return tool(ready);
    return {};
  };
  await withStatusPage(t, answer, async browser => {
    await until(browser, `${tableStatus(READY)} === 'Ready'`, 'legacy index list');
    await userOf(browser).type(`document.querySelector('input[type="search"]')`, 'field notes');
    await openStatus(browser, READY, 'Field notes');
    assert.equal((await browser.evaluate(shown(READY))).item, 'Field notes');
    await until(browser, '[...document.querySelectorAll("main .make-searchable h3")].some(node => !node.closest("[hidden]") && node.textContent === "Not in a project")', 'the offer to make the folder searchable');
    const details = '[...document.querySelectorAll("main details.airk-technical-details")].find(node => '
      + '!node.closest("[hidden]") && node.querySelector("pre")?.textContent.includes(' + JSON.stringify(nativeName) + '))';
    await until(browser, '!!(' + details + ')', 'retained original index observation');
    assert.equal(await browser.evaluate('(' + details + ').open'), false);
    const visible = await browser.evaluate(`(() => {
      const walker = document.createTreeWalker(document.querySelector('main'), NodeFilter.SHOW_TEXT);
      const output = [];
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const parent = node.parentElement;
        const closed = parent?.closest('details:not([open])');
        if (!parent || parent.closest('[hidden]') || (closed && !closed.querySelector(':scope > summary')?.contains(parent))) continue;
        const range = document.createRange();
        range.selectNode(node);
        if (range.getClientRects().length && getComputedStyle(parent).visibility === 'visible') output.push(node.textContent);
      }
      return output.join(' ');
    })()`);
    assert.equal(visible.includes(nativeName), false, visible);
    await userOf(browser).open(details);
    assert.ok((await browser.evaluate('(' + details + ').querySelector("pre").textContent')).includes(nativeName));
  });
});

test('a previous-engine index starts one replacement only after its named rebuild review is confirmed', edge, async t => {
  const message = 'This index was built with a previous vector engine. Open Management and reindex it to search again.';
  const binding = '6d'.repeat(32);
  const affected = row(REFUSED, 'retained index', 'old');
  affected.value.backing.binding = binding;
  const queued = [];
  const rebuildJob = '46'.repeat(32);
  const job = { id: rebuildJob, project: binding, kind: 'rebuild', state: 'pending' };
  const answer = (operation, input) => {
    if (operation === 'service.health') return { observation: { instance: '11'.repeat(16) } };
    if (operation === 'catalog.page') return { page: { namespace, revision: 7, continuation: null,
      items: input.catalog_page.request.kind === 'indexes' ? [rows[0], affected] : [] } };
    if (operation === 'catalog.detail') return { detail: { namespace, revision: 7, item: input.catalog_detail.entity.id === READY ? rows[0] : affected } };
    if (operation === 'indexes.status') return input.index_id === READY ? tool(ready) :
      tool({ ...failed, index_error: { code: 'vector_engine_reindex_required', collection: 'local', expected_engine: 'candle-cpu',
      indexed_revision: 'airk-r1:79bfd9a098a3b500afde39b3d79a0305:4:614df4ccbc98515c1da95b5e37b49c9dc4d7aaf44cecea857b0b9aefdeffc476', retryable: false, action: 'reindex', message } });
    if (operation === 'jobs.enqueue') {
      queued.push(input);
      return { status: 'job', job: input.enqueue.kind === 'rebuild' ? job
        : { id: '48'.repeat(32), project: input.enqueue.project, kind: 'index', state: 'pending' } };
    }
    if (operation === 'jobs.get' && input.job.id === rebuildJob) return { status: 'job', job };
    return {};
  };
  await withStatusPage(t, answer, async browser => {
    await until(browser, `${tableStatus(REFUSED)} === 'Rebuild required'`, 'retained index row');
    assert.equal(await browser.evaluate(tableStatus(READY)), 'Ready');
    assert.deepEqual(queued, []);
    await openStatus(browser, REFUSED, 'retained index');
    const rebuild = '[...document.querySelectorAll("main .panel")].find(panel => panel.querySelector("h2")?.textContent === "Rebuild required" && !panel.closest("[hidden]"))';
    await until(browser, `(${rebuild})?.innerText.includes('Rebuild retained index to search it again.')`, 'rebuild explanation');
    await clickButton(browser, 'Review rebuild');
    assert.deepEqual(queued, []);
    await clickButton(browser, 'Rebuild retained index');
    await until(browser, `(${rebuild})?.querySelector('.airk-outcome')?.textContent.includes('Rebuild queued')`, 'rebuild result');
    assert.equal(await browser.evaluate(`(${rebuild}).querySelector('.airk-outcome details').open`), false);
    assert.deepEqual(queued, [{ enqueue: { project: binding, kind: 'rebuild' } }]);
    await clickButton(browser, 'View job');
    await until(browser, 'document.querySelector("main")?.innerText.includes("Rebuild · retained index")', 'the rebuild job');
    assert.equal(await browser.evaluate('location.hash'), '#activity?job=' + rebuildJob);
    await browser.evaluate('history.back()');
    await until(browser, `document.querySelector('${list}')?.checkVisibility() && ${tableStatus(READY)} === 'Ready'`, 'return to the index library');

    await openStatus(browser, READY, 'ready-index');
    await clickButton(browser, 'Settings', '[aria-label="Index views"] button');
    await clickButton(browser, 'Update the index\u2026');
    assert.equal(queued.length, 1);
    await clickButton(browser, 'Update the index');
    await until(browser, "[...document.querySelectorAll('main .airk-outcome')].some(node => node.checkVisibility() && node.textContent.includes('Index update queued for ready-index'))", 'update result');
    assert.deepEqual(queued, [
      { enqueue: { project: binding, kind: 'rebuild' } },
      { enqueue: { project: rows[0].value.backing.binding, kind: 'index' } },
    ]);
  });
});

test('browser Admin Indexes shows readiness, file count and semantic status from each status reply', edge, async t => {
  let warm = false, refuse = true;
  const answer = (operation, body) => {
    if (operation === 'service.health') return { observation: { instance: '11'.repeat(16) } };
    if (operation === 'catalog.page') {
      return { page: { namespace, revision: 7, continuation: null, items: body.catalog_page.request.kind === 'indexes' ? rows : [] } };
    }
    if (operation === 'catalog.detail') return { detail: { namespace, revision: 7, item: rows.find(row => row.value.id === body.catalog_detail.entity.id) } };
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
  await withStatusPage(t, answer, async (browser, calls, widest) => {
    const expected = [[READY, 'Ready'], [INDEXING, 'Indexing'], [FAILED, 'Failed'], [STARTING, 'Service starting'], [REFUSED, 'Status unavailable']];
    for (const [index, state] of expected) await until(browser, `${tableStatus(index)} === ${JSON.stringify(state)}`, 'status of ' + index);

    await openStatus(browser, READY, 'ready-index');
    assert.deepEqual(await browser.evaluate(shown(READY)), { item: 'ready-index', state: 'ready', readiness: 'Ready',
      files: { text: '1,441 files', value: '1441' },
      semantic: { text: 'Meaning-based search: Semantic coverage ready · 1,441 of 1,441 selected files · 20,250 vectors', value: 'ready' },
      reason: null });
    await openStatus(browser, INDEXING, 'indexing-index');
    assert.deepEqual(await browser.evaluate(shown(INDEXING)), { item: 'indexing-index', state: 'indexing', readiness: 'Indexing',
      files: { text: '312 files', value: '312' },
      semantic: { text: 'Meaning-based search: Semantic coverage is partial · 140 of 312 selected files · 1,900 vectors', value: 'partial' },
      reason: null });
    await openStatus(browser, FAILED, 'failed-index');
    assert.deepEqual(await browser.evaluate(shown(FAILED)), { item: 'failed-index', state: 'failed', readiness: 'Failed',
      files: null,
      semantic: { text: 'Meaning-based search: Semantic status unknown', value: 'unknown' },
      reason: 'AIRK could not open the published index. Check Service and recovery before trying again.' });
    // Decision 84: a starting service shows its state and message, with no file or semantic field at all.
    await openStatus(browser, STARTING, 'starting-index');
    assert.deepEqual(await browser.evaluate(shown(STARTING)), { item: 'starting-index', state: 'starting',
      readiness: 'Service starting', files: null, semantic: null,
      reason: 'AIRK Service is starting. Check index status again shortly.' });
    await openStatus(browser, REFUSED, 'refused-index');
    assert.deepEqual(await browser.evaluate(shown(REFUSED)), { item: 'refused-index', state: 'unavailable',
      readiness: 'Status unavailable', files: null, semantic: null,
      reason: 'The selected action is unavailable for this folder or permission. Review which folders this connection can access.' });
    // Folder names such as 9001 and 4242 are on the page, but never as a count.
    assert.equal(await browser.evaluate("document.querySelector('main').textContent.includes('C:\\\\fixture\\\\9001')"), true);
    const listCounts = await browser.evaluate("[...document.querySelectorAll('table[aria-label=Indexes] tbody tr')].map(row => row.cells[3].textContent)");
    assert.deepEqual(listCounts, ['1,441', '312', '—', '—', '—', '—']);
    // A retired index is listed without a status read.
    assert.equal(await browser.evaluate(tableStatus(RETIRED)), 'Retired');
    assert.equal(await browser.evaluate(`document.querySelector('main').innerText.includes('${RETIRED}')`), false);
    assert.equal(await browser.evaluate(shown(RETIRED)), null);
    assert.deepEqual(calls.slice(0, 5), [READY, INDEXING, FAILED, STARTING, REFUSED].map(index => ({ index_id: index })));
    assert.equal(widest(), 1, 'status reads overlapped');

    // The starting row is read again on its own and then shows the observed index.
    warm = true;
    await openStatus(browser, STARTING, 'starting-index');
    await until(browser, `(${shown(STARTING)})?.state === 'ready'`, 'the warmed service status');
    await openStatus(browser, STARTING, 'starting-index');
    assert.deepEqual(await browser.evaluate(shown(STARTING)), { item: 'starting-index', state: 'ready', readiness: 'Ready',
      files: { text: '58 files', value: '58' },
      semantic: { text: 'Meaning-based search: Vector search is turned off · 0 vectors', value: 'disabled' }, reason: null });
    // Only states that change by themselves are read again.
    assert.ok(calls.slice(5).some(call => call.index_id === STARTING));
    assert.deepEqual(calls.slice(5).filter(call => call.index_id !== STARTING && call.index_id !== INDEXING), []);

    // A refusal that a new read cannot change by itself offers no Check again. Refresh reads the page again.
    refuse = false;
    await openStatus(browser, REFUSED, 'refused-index');
    assert.equal(await browser.evaluate("[...document.querySelectorAll('main button')].some(button => button.checkVisibility() && button.textContent === 'Check again')"), false);
    const before = calls.length;
    await clickButton(browser, 'Refresh');
    await until(browser, `(${shown(REFUSED)})?.state === 'ready'`, 'the refreshed status');
    assert.deepEqual((await browser.evaluate(shown(REFUSED))).files, { text: '1,441 files', value: '1441' });
    const again = calls.slice(before).map(call => call.index_id);
    assert.ok(again.includes(REFUSED));
    assert.equal(again.includes(RETIRED), false);
    assert.equal(new Set(again).size, again.length, 'one refresh read an index twice');

    // The complete native result stays available under Details.
    await openStatus(browser, INDEXING, 'indexing-index');
    await openFold(browser, 'Details');
    await openFold(browser, 'Raw data');
    await until(browser, `[...document.querySelectorAll('main pre')].some(node => node.checkVisibility() && node.textContent.includes('"indexed_vectors": 1900'))`, 'the complete status result');
    assert.equal(widest(), 1, 'status reads overlapped');
  });
});

// Open one disclosure of the page in view.
const openFold = async (browser, name) => {
  const summary = `[...document.querySelectorAll('main summary')].find(node => node.textContent === ${JSON.stringify(name)} && node.checkVisibility())`;
  await userOf(browser).open(`(${summary})?.parentElement`);
};
const clickButton = async (browser, label, selector = 'button') => {
  const target = `[...document.querySelectorAll(${JSON.stringify(selector)})]
    .find(button => button.checkVisibility() && button.textContent.trim() === ${JSON.stringify(label)} && !button.disabled)`;
  await userOf(browser).press(target);
};

test('retiring an open index does not send status reads for the selected tombstone', edge, async t => {
  let retired = false;
  const readsAfterRetirement = [];
  const answer = (operation, body) => {
    const revision = retired ? 8 : 7;
    const selected = row(READY, 'ready-index', '1441', retired);
    switch (operation) {
      case 'catalog.page': return { page: { namespace, revision, continuation: null,
        items: body.catalog_page.request.kind === 'indexes' ? [selected, rows[1]] : [] } };
      case 'catalog.detail': return { detail: { namespace, revision, item: selected } };
      case 'catalog.retirement_evidence': return {};
      case 'catalog.source_draft': return { review: '07'.repeat(16),
        draft: { request: { operation: { operation: 'retire_index', index_id: READY } }, preview_digest: '08'.repeat(32) } };
      case 'catalog.apply':
        retired = true;
        return { status: 'catalog_applied' };
      case 'indexes.status':
        if (retired) readsAfterRetirement.push(body);
        if (retired && body.index_id === READY) return {
          refusal: { status: 409, error: { class: 'refused', code: 'scoped_read_unavailable', retryable: false } },
        };
        return tool(body.index_id === READY ? ready : indexing);
      default: return {};
    }
  };
  await withStatusPage(t, answer, async (browser, calls) => {
    await until(browser, `${tableStatus(INDEXING)} === 'Indexing'`, 'initial index statuses');
    assert.deepEqual(calls, [{ index_id: READY }, { index_id: INDEXING }]);

    await openStatus(browser, READY, 'ready-index');
    await clickButton(browser, 'Settings', '[aria-label="Index views"] button');
    await openFold(browser, 'Advanced');
    await clickButton(browser, 'Check what will change');
    await until(browser, "[...document.querySelectorAll('button')].some(button => button.textContent === 'Review retirement' && !button.disabled)", 'retirement evidence');
    await clickButton(browser, 'Review retirement');
    await until(browser, "!!document.querySelector('form.confirm input')", 'reviewed retirement');
    await userOf(browser).type("document.querySelector('form.confirm input')", 'ready-index');
    await clickButton(browser, 'Retire index', 'form.confirm button');
    await until(browser, "document.querySelector('main').textContent.includes('This index is retired')", 'retirement details');
    await until(browser, `${tableStatus(INDEXING)} === 'Indexing'`, 'refreshed live status');
    assert.deepEqual(await browser.evaluate(shown(READY)), { item: 'ready-index', state: 'pending', readiness: 'Retired',
      files: null, semantic: null, reason: null });
    assert.deepEqual(readsAfterRetirement, [{ index_id: INDEXING }]);
  });
});

test('opening an index outside the loaded page waits for its details before its status', edge, async t => {
  const { promise: releaseDetail, resolve: sendDetail } = Promise.withResolvers();
  const requests = new EventEmitter();
  const requested = once(requests, 'index', { signal: AbortSignal.timeout(30_000) });
  const answer = async (operation, body) => {
    if (operation === 'catalog.page') {
      const kind = body.catalog_page.request.kind;
      return { page: { namespace, revision: 7,
        continuation: kind === 'indexes' ? { namespace, revision: 7 } : null, items: kind === 'indexes' ? [rows[0]] : [] } };
    }
    if (operation === 'catalog.detail') {
      requests.emit('index', body.catalog_detail.entity);
      await releaseDetail;
      return { detail: { namespace, revision: 7, item: rows[1] } };
    }
    if (operation === 'indexes.status') return tool(body.index_id === READY ? ready : indexing);
    return {};
  };
  await withStatusPage(t, answer, async (browser, calls) => {
    try {
      assert.deepEqual(await requested, [{ kind: 'index', id: INDEXING }]);
      await until(browser, `${tableStatus(READY)} === 'Ready'`, 'status of the listed index');
      assert.deepEqual(calls, [{ index_id: READY }]);
    } finally { sendDetail(); }
    await until(browser, `(${shown(INDEXING)})?.state === 'indexing'`, 'status of the live index outside the loaded page');
    assert.deepEqual(calls, [{ index_id: READY }, { index_id: INDEXING }]);
  }, '#index-library?index=' + INDEXING);
});
