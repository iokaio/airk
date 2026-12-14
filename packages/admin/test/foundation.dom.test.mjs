// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { indexLibrary, projectBase, projectShellFixture } from './projectShellFixture.mjs';
import { catalogControls } from './catalogSetup.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const options = { absWorkingDir: root, bundle: true, write: false, jsx: 'automatic', jsxImportSource: 'preact' };
const dark = 'document.body.dataset.airkAppearance === "dark"';
const light = 'document.body.dataset.airkAppearance === "light"';
const appearance = 'document.querySelector(".airk-appearance-toggle[role=switch]")';
const checked = mode => appearance + '?.getAttribute("aria-checked") === ' + JSON.stringify(String(mode === 'dark'));
const tech = 'document.querySelector(".airk-technical-details")';
const captures = process.env.AIRK_FOUNDATION_CAPTURES;
const screenshot = async (browser, origin, scene) => {
  if (captures) {
    assert.equal(await browser.evaluate(`[...document.querySelectorAll('nav')]
      .some(nav => nav.checkVisibility() && !!nav.querySelector('a[href], button'))`), true, 'the page has working navigation');
    for (const path of await captureFixturePage(browser, { origin, directory: captures, scene })) console.log(path);
  }
};
const css = (await build({ ...options, entryPoints: ['src/browser.css'] })).outputFiles[0].contents;

async function productionBrowserFixture(exchange) {
  const script = (await build({ ...options, entryPoints: ['src/main.tsx'], platform: 'browser', format: 'iife' })).outputFiles[0].contents;
  const digest = bytes => 'sha256-' + createHash('sha256').update(bytes).digest('base64');
  const html = (await readFile(new URL('../src/index.html', import.meta.url), 'utf8'))
    .replace('{{APP_CSS}}', '/admin/assets/foundation.css').replace('{{APP_CSS_SRI}}', digest(css))
    .replace('{{APP_JS}}', '/admin/assets/foundation.js').replace('{{APP_JS_SRI}}', digest(script));
  return projectShellFixture({
    'index.html': { bytes: html },
    'foundation.css': { bytes: css, type: 'text/css' },
    'foundation.js': { bytes: script, type: 'text/javascript' },
  }, { exchange });
}

test('the production browser app defaults dark and retains its appearance across routes and reloads', { skip: !browserAvailable, timeout: 40_000 }, async () => {
  const fixture = await productionBrowserFixture();
  let browser;
  try {
    browser = await browserHarness();
    const go = route => browser.call('Page.navigate', { url: fixture.origin + route });
    const label = name => 'document.querySelector(".wk-title-bar .wk-brand")?.textContent === ' + JSON.stringify(name);
    await go(projectBase + '/workbench/search');
    await browser.observed(dark + ' && ' + label('AIRK Workbench'));
    assert.equal(await browser.evaluate(checked('dark')), true);
    assert.equal(await browser.evaluate('getComputedStyle(document.body).backgroundColor'), 'rgb(23, 34, 52)');
    await screenshot(browser, fixture.origin, 'workbench-title');
    await browser.evaluate(appearance + '.click()');
    await browser.observed(light);
    assert.equal(await browser.evaluate('localStorage.getItem("airk.appearance")'), 'light');
    await browser.call('Page.addScriptToEvaluateOnNewDocument', { source: `
      document.addEventListener('DOMContentLoaded', () => {
        const toggle = document.querySelector('.airk-appearance-toggle');
        window.firstAppearance = [document.body.dataset.airkAppearance, toggle?.getAttribute('aria-checked'),
          !!document.querySelector('nav[aria-label="AIRK main navigation"]')];
      }, { once: true, capture: true });
    ` });
    await browser.call('Page.reload');
    await browser.observed(light + ' && ' + checked('light') + ' && Array.isArray(window.firstAppearance)');
    assert.deepEqual(await browser.evaluate('window.firstAppearance'), ['light', 'false', true]);
    await go('/admin/spaces/service/manage/overview');
    await browser.observed(light + ' && ' + label('AIRK Management'));
    const cardColor = 'getComputedStyle(document.querySelector(".admin-console main .panel")).backgroundColor';
    const lightCard = await browser.evaluate(cardColor);
    await browser.evaluate(appearance + '.click()');
    await browser.observed(dark + ' && localStorage.getItem("airk.appearance") === "dark"');
    assert.notEqual(await browser.evaluate(cardColor), lightCard);
    await browser.evaluate(appearance + '.click()');
    await browser.observed(light + ' && localStorage.getItem("airk.appearance") === "light"');
    assert.equal(await browser.evaluate(cardColor), lightCard);
    await screenshot(browser, fixture.origin, 'management-title');
    await go('/admin/spaces/service/manage/help');
    await browser.observed(light + ' && ' + label('AIRK Help'));
    assert.equal(await browser.evaluate('document.querySelector(".airk-technical-details") === null'), true);
    await screenshot(browser, fixture.origin, 'help-title');
  } finally {
    try { await browser?.close(); } finally { await fixture.close(); }
  }
});

test('the production Index Library keeps navigation through setup outcomes and the original receipt check', { skip: !browserAvailable, timeout: 60_000 }, async () => {
  const source = 'C:\\Projects\\Field Notes';
  const data = 'C:\\AIRK\\Indexes';
  const nonce = '4e'.repeat(16);
  const catalog = { status: 'catalog_page', page: { namespace: '23'.repeat(16), revision: 12, items: [], continuation: null } };
  let review = '', draft, pending;
  const failure = (status, code, kind, extra = {}) => ({
    status, envelope: { ok: false, error: { code, class: kind, retryable: false }, ...extra },
  });
  const receipt = (stage = 'ready') => ({
    schema: 1, operation_id: nonce, request: draft.request, request_digest: '9b'.repeat(32),
    index_id: 'idx_' + '47'.repeat(16), source_ids: ['src_' + '18'.repeat(16)],
    stage, catalog_revision: 13, source_revision: 1, preparation: null, completion: null,
  });
  const confirmed = state => () => ({
    status: state === 'completed' ? 200 : 202,
    envelope: { request: { nonce, state }, result: state === 'submitted' ? null
      : { status: 'catalog_index_setup_applied', receipt: receipt(state === 'accepted' ? 'prepared' : 'ready') } },
  });
  const fixture = await productionBrowserFixture(async ({ operation, body }) => {
    if (operation === 'catalog.page') return { envelope: { result: catalog } };
    if (operation === 'files.browse') return { envelope: { result: { status: 'folders', listing: {
      schema: 1, entries: [{ name: 'Indexes', path: data, kind: 'folder', start: 'airk_location', airk_location: 'data' }],
      breadcrumb: [], truncated: false, marks_complete: true,
    } } } };
    if (operation === 'catalog.index_setup_draft') {
      review = (fixture.requests.filter(call => call.operation === operation).length).toString(16).padStart(32, '0');
      const selection = body.catalog_index_setup_draft.selection;
      draft = { schema: 1, storage_action: 'create_missing_leaf', review_digest: 'b3'.repeat(32), request: {
        caller: '42'.repeat(16), key: { namespace: '23'.repeat(16), epoch: 1, nonce: review },
        expected_catalog_revision: selection.expected_catalog_revision,
        name: selection.name, setup_watch: selection.setup_watch,
        registration: { root: selection.primary_root, data_root: selection.data_root, collection: selection.collection, binding: 'c7'.repeat(32) },
        sources: [{ canonical_path: selection.primary_root, aliases: [], owner: true }],
      } };
      return { envelope: { review, result: { status: 'catalog_index_setup_draft', draft } } };
    }
    if (operation === 'catalog.index_setup_apply') return pending.promise;
    if (operation === 'catalog.index_setup_receipt') return { envelope: { result: { status: 'catalog_index_setup_receipt', receipt: receipt() } } };
  });
  let browser;
  try {
    browser = await browserHarness();
    const indexPath = fixture.origin + indexLibrary;
    const overview = 'document.querySelector("nav button[aria-label=Overview]")';
    const visibleButton = label => '[...document.querySelectorAll("main button")].find(button => button.checkVisibility() && button.textContent.trim() === ' + JSON.stringify(label) + ')';
    const { click, fill, press } = catalogControls(browser, visibleButton);
    const read = selector => 'document.querySelector(' + JSON.stringify(selector) + ')';
    const outcome = (phase, text) => {
      const selector = phase === 'loading' ? 'main .airk-loading-state' : 'main .airk-outcome-' + phase;
      return browser.observed('[...document.querySelectorAll(' + JSON.stringify(selector) + ')].some(node => node.checkVisibility() && node.innerText.includes(' + JSON.stringify(text) + '))')
        .catch(async error => {
          const actual = await browser.evaluate('document.querySelector("main")?.innerText');
          throw new Error('Expected ' + phase + ' with ' + text + ', observed ' + actual, { cause: error });
        });
    };
    const toLibrary = async () => {
      await browser.call('Page.navigate', { url: indexPath });
      await browser.observed('document.querySelector("main h1")?.textContent === "Indexes and sources" && '
        + overview + '?.checkVisibility() && document.querySelector("main")?.innerText.includes("Add your first folder")');
    };
    const captureState = async (scene, target) => {
      if (!captures) return;
      if (target) {
        // Scroll the real page to its result, retaining its sticky title and navigation.
        await browser.call('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
        await browser.evaluate(read(target) + '.scrollIntoView({ block: "end" })');
        assert.equal(await browser.evaluate(read(target) + '.getBoundingClientRect().bottom <= innerHeight'), true);
      }
      await screenshot(browser, fixture.origin, scene);
    };
    const returnToOverview = async () => {
      await browser.evaluate(overview + '.click()');
      await browser.observed('location.pathname.endsWith("/manage/overview") && ' + overview + '?.getAttribute("aria-current") === "page"');
    };
    const resumeSetup = async () => {
      await browser.evaluate('document.querySelector(\'nav button[aria-label="Indexes and sources"]\').click()');
      await browser.observed('location.pathname.endsWith("/manage/index-library")');
    };

    await toLibrary();
    assert.equal(await browser.evaluate(visibleButton('Add a folder') + '.disabled'), false);
    await captureState('result-empty');
    await returnToOverview();
    for (const [scene, phase, text, reply] of [
      ['submitted', 'submitted', 'Folder request sent', confirmed('submitted')],
      ['accepted', 'accepted', 'Folder request accepted', confirmed('accepted')],
      ['completed', 'success', 'Folder added', confirmed('completed')],
      ['error', 'error', 'Your account cannot read this location', failure(403, 'folder_not_readable', 'forbidden')],
      ['unknown', 'error', 'Change could not be confirmed', failure(503, 'catalog_index_setup_outcome_unknown', 'unavailable')],
    ]) {
      await toLibrary();
      await click('Add a folder');
      await fill('Folder to index', source);
      await click('Review setup');
      pending = Promise.withResolvers();
      await click('Add folder');
      await outcome('loading', 'Adding Field Notes');
      if (scene === 'submitted') {
        await captureState('result-loading', 'main .airk-loading-state');
        await returnToOverview();
        await resumeSetup();
        await outcome('loading', 'Adding Field Notes');
      }
      pending.resolve(typeof reply === 'function' ? reply() : reply);
      await outcome(phase, text);
      const sent = fixture.requests.findLast(call => call.operation === 'catalog.index_setup_apply');
      assert.deepEqual(sent.body, { review, method: { catalog_index_setup_apply: { draft } } });
      const selector = 'main .airk-outcome-' + phase;
      const details = read(selector + ' details');
      assert.equal(await browser.evaluate(details + '.open'), false);
      await captureState('result-' + scene, selector);
      if (scene === 'completed') {
        await browser.evaluate(details + '.querySelector("summary").click()');
        assert.equal(await browser.evaluate(details + '.open'), true);
        await captureState('result-technical', selector + ' details summary');
      }
      if (scene === 'error') {
        // The folder became unreadable after its review. The next step opens the folder list over the filled form.
        await click('Choose another folder');
        await browser.observed('document.querySelector("[role=dialog]")?.innerText.includes("Choose the folder to index")');
        await press('[...document.querySelectorAll("[role=dialog] button")].find(node => node.textContent.trim() === "Cancel")');
        await browser.observed('!document.querySelector("[role=dialog]") && !!' + visibleButton('Review setup'));
        assert.equal(await browser.evaluate('[...document.querySelectorAll("label.field")].find(node => node.checkVisibility() && node.textContent.trim() === "Folder to index").querySelector("input").value'), source);
      }
      await returnToOverview();
      if (scene === 'unknown') {
        await resumeSetup();
        await click('Check original request');
        // The saved receipt shows that the first request finished, so the page ends where a confirmed add does.
        await outcome('success', 'Folder added');
        const checked = fixture.requests.findLast(call => call.operation === 'catalog.index_setup_receipt');
        assert.deepEqual(checked.body, { review, method: { catalog_index_setup_receipt: {} } });
      }
    }
  } finally {
    pending?.resolve();
    try { await browser?.close(); } finally { await fixture.close(); }
  }
});

const specimen = String.raw`
import { h, render } from 'preact';
import { Outcome } from './src/render';
import { appearanceTitleBar, bindAppearanceControl, browserAppearancePreference } from '../ui/src/appearance';
import { presentationComponents } from '../ui/src/presentation';
import { createNameResolver } from '../ui/src/nameResolver';
const el = (tag, props, ...children) => h(tag, props, ...children);
const ui = presentationComponents(el);
const folder = 'Projects / Field Notes';
const index = 'idx_0123456789abcdef0123456789abcdef';
const nonce = '7856fefe7856fefe7856fefe7856fefe';
const names = createNameResolver([{ kind: 'index', id: index, name: 'Field Notes', folder }]);
const at = 1234;
const operation = 'catalog.index_setup_apply';
const completed = { phase: 'done', operation, at, publicInput: { folder }, result: {
  kind: 'ok', status: 200, envelope: { operation, ok: true, result: { index, jobs: 1, omitted: 0 }, request: { nonce, state: 'completed' } },
} };
const accepted = { phase: 'done', operation, at: at - 1, publicInput: { folder }, result: {
  kind: 'ok', status: 202, envelope: {
    operation, ok: true, result: { jobQueued: true }, request: { nonce, state: 'accepted' },
  },
} };
const failure = { phase: 'done', operation, at, publicInput: { folder }, result: {
  kind: 'failed', status: 403, envelope: { ok: false, error: { code: 'folder_not_readable', class: 'forbidden', retryable: false } },
} };
const unknown = { phase: 'done', operation, at, publicInput: { folder }, result: {
  kind: 'failed', status: 503, envelope: { ok: false, error: {
    code: 'catalog_index_setup_outcome_unknown', class: 'unavailable', retryable: false,
  } },
} };
const openFolderPicker = { label: 'Choose another folder', run: () => window.show('choose') };
const openJob = { label: 'View indexing job', run: () => window.show('job') };
const openRequest = { label: 'Check original request', run: () => window.show('receipt') };
const description = {
  title: 'Add a folder',
  pending: 'Adding Field Notes…',
  errorTitle: diagnostic => diagnostic.code === 'folder_not_readable' ? 'AIRK couldn’t read Field Notes' : undefined,
  recover: diagnostic => diagnostic.code === 'folder_not_readable' ? openFolderPicker : undefined,
  accepted: value => ({
    title: 'Indexing request accepted',
    status: 'The service accepted the request. Field Notes is waiting to be added.',
    action: value.jobQueued ? openJob : undefined,
  }),
  success: value => ({ title: names.resolve('index', value.index).label + ' was added',
    status: value.jobs === 1 ? 'Indexing is queued.' : 'Check the folder before searching.',
    facts: [{ label: 'Folder', value: folder }],
    action: value.jobs === 1 ? openJob : undefined }),
};
if (location.search === '?blocked=read') Object.defineProperty(window, 'localStorage', { get() { throw new Error('Storage is disabled'); } });
if (location.search === '?blocked=write') Storage.prototype.setItem = () => { throw new Error('Storage is read-only'); };
const main = document.getElementById('main');
const observations = { accepted, completed, error: failure, unknown };
function folderPicker() {
  return h('form', { onSubmit: event => { event.preventDefault(); window.show('loading'); } },
    h('label', null, 'Choose a source folder',
      h('select', null, h('option', { value: folder }, folder), h('option', null, 'Projects / Lighthouse Archive'))),
    ui.Toolbar({ label: 'Folder setup', items: [h('button', { type: 'submit' }, 'Review folder')] }));
}
window.show = state => {
  let content;
  switch (state) {
    case 'empty':
      content = ui.EmptyState({ title: 'Add your first folder', description: 'Choose a folder to search.',
        action: { ...openFolderPicker, label: 'Add a folder' } });
      break;
    case 'choose':
      content = folderPicker();
      break;
    case 'job':
      content = h('section', null, h('h2', null, 'Field Notes indexing job'), h('p', null, 'Queued'));
      break;
    case 'receipt':
      content = h('section', null, h('h2', null, 'Original request'), h('p', { role: 'status' }, 'Awaiting confirmation.'));
      break;
    default:
      content = h(Outcome, { state: observations[state] ?? { phase: 'pending', operation }, description,
        checkOriginalRequest: openRequest });
  }
  render(h('div', { class: 'wk-main' }, h('h1', null, 'Indexes and sources'), content), main);
};
window.extraTechnicalDetails = () => render(ui.TechnicalDetails({
  value: { index, nonce, omitted: 0 }, filename: 'airk-export.json',
  copy: async text => { window.copied = text; },
  export: (name, text) => { window.exported = { name, text }; },
  extraActions: h('button', { type: 'button' }, 'Copy Markdown'),
}), main);
window.showPresentationSamples = () => {
  window.selectedAction = null;
  const entries = [{ label: 'Field Notes', count: 3 }, { label: 'Release Journal', count: 7 }];
  render(h('div', null,
    ui.Toolbar({ label: 'Index operations', items: [
      h('button', { type: 'button', onClick: () => { window.selectedAction = 'refresh'; } }, 'Refresh'),
    ] }),
    ui.CompactTable({
      label: 'Index counts', rows: entries, key: row => row.label,
      columns: [{ label: 'Index', cell: row => row.label }, { label: 'Files', cell: row => String(row.count) }],
    }),
    ui.CompactList({
      label: 'Saved folders', items: entries.map(row => ({
        key: row.label, content: h('button', { type: 'button', onClick: () => { window.selectedAction = row.label; } }, row.label),
      })),
    }),
  ), main);
};
render(appearanceTitleBar(el, 'AIRK Management'), document.getElementById('header'));
bindAppearanceControl(document.body, browserAppearancePreference(window));
window.show('empty');
`;

test('shared result states, full disclosure and appearance synchronization use the browser DOM', { skip: !browserAvailable, timeout: 40_000 }, async () => {
  const script = (await build({ ...options, stdin: { contents: specimen, resolveDir: root, sourcefile: 'foundation-fixture.ts' },
    platform: 'browser', format: 'esm' })).outputFiles[0].contents;
  const html = '<!doctype html><html lang="en"><head><title>Foundation fixture</title><link rel="stylesheet" href="/style.css"></head>'
    + '<body class="airk-surface"><div id="header"></div><main id="main"></main><script type="module" src="/fixture.js"></script></body></html>';
  const server = createServer((request, response) => {
    if (request.url === '/fixture.js') return response.writeHead(200, { 'Content-Type': 'text/javascript' }).end(script);
    if (request.url === '/style.css') return response.writeHead(200, { 'Content-Type': 'text/css' }).end(css);
    return response.writeHead(200, { 'Content-Type': 'text/html' }).end(html);
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const origin = 'http://127.0.0.1:' + server.address().port;
  let browser;
  try {
    browser = await browserHarness();
    await browser.call('Page.navigate', { url: origin });
    await browser.observed(dark + ' && typeof window.show === "function"');
    assert.match(await browser.evaluate('document.querySelector("main").innerText'), /Add your first folder/);
    await browser.evaluate('document.querySelector(".airk-empty-state button").click(); true');
    assert.equal(await browser.evaluate('document.querySelector("form select").value'), 'Projects / Field Notes');
    await browser.evaluate('document.querySelector("form").requestSubmit(); true');
    assert.equal(await browser.evaluate('document.querySelector("main [role=status]").innerText'), 'Adding Field Notes…');
    assert.equal(await browser.evaluate(tech + ' === null'), true);

    await browser.evaluate('show("accepted"); true');
    assert.match(await browser.evaluate('document.querySelector("main").innerText'), /Indexing request accepted/);
    assert.ok(await browser.evaluate('!!document.querySelector(".airk-outcome-accepted")'));
    const acceptedColor = await browser.evaluate('getComputedStyle(document.querySelector(".airk-outcome")).borderInlineStartColor');
    assert.doesNotMatch(await browser.evaluate('document.querySelector("main").innerText'), /Field Notes was added/);

    await browser.evaluate('show("completed"); true');
    assert.match(await browser.evaluate('document.querySelector("main").innerText'), /Field Notes was added[\s\S]*Indexing is queued/);
    assert.doesNotMatch(await browser.evaluate('document.querySelector("main").innerText'), /idx_|7856fefe|catalog\.index_setup_apply/);
    assert.equal(await browser.evaluate(tech + '.open'), false);
    assert.ok(await browser.evaluate('!!document.querySelector(".airk-outcome-success")'));
    assert.notEqual(await browser.evaluate('getComputedStyle(document.querySelector(".airk-outcome")).borderInlineStartColor'), acceptedColor);
    await browser.evaluate('document.querySelector("main .airk-outcome > button").click(); true');
    assert.match(await browser.evaluate('document.querySelector("main").innerText'), /Field Notes indexing job/);
    await browser.evaluate('show("completed"); true');
    await browser.evaluate(tech + '.querySelector("summary").click(); true');
    const publicResult = await browser.evaluate('JSON.parse(' + tech + '.querySelector("pre").textContent)');
    assert.deepEqual(publicResult, {
      operation: 'catalog.index_setup_apply',
      observedAt: '1970-01-01T00:00:01.234Z',
      input: { folder: 'Projects / Field Notes' },
      response: { kind: 'ok', status: 200, envelope: { ok: true, operation: 'catalog.index_setup_apply',
        result: { index: 'idx_0123456789abcdef0123456789abcdef', jobs: 1, omitted: 0 },
        request: { nonce: '7856fefe7856fefe7856fefe7856fefe', state: 'completed' } } },
    });

    await browser.evaluate('show("error"); true');
    assert.match(await browser.evaluate('document.querySelector("main [role=alert]").innerText'), /AIRK couldn’t read Field Notes[\s\S]*Your account cannot read this location/);
    assert.doesNotMatch(await browser.evaluate('document.querySelector("main").innerText'), /folder_not_readable|403/);
    assert.equal(await browser.evaluate(tech + '.open'), false);
    await browser.evaluate('document.querySelector("main .airk-outcome > button").click(); true');
    assert.match(await browser.evaluate('document.querySelector("form").innerText'), /Choose a source folder/);

    await browser.evaluate('show("unknown"); true');
    assert.match(await browser.evaluate('document.querySelector("main [role=alert]").innerText'), /Change could not be confirmed/);
    assert.doesNotMatch(await browser.evaluate('document.querySelector("main").innerText'), /try again|catalog_index_setup_outcome_unknown/i);
    assert.equal(await browser.evaluate('document.querySelector("main .airk-outcome > button").innerText'), 'Check original request');
    await browser.evaluate('document.querySelector("main .airk-outcome > button").click(); true');
    assert.equal(await browser.evaluate('document.querySelector("main [role=status]").innerText'), 'Awaiting confirmation.');

    await browser.evaluate('extraTechnicalDetails(); ' + tech + '.querySelector("summary").click(); true');
    await browser.evaluate(tech + '.querySelector("button").click(); true');
    await browser.observed('!!window.copied');
    await browser.evaluate(tech + '.querySelectorAll("button")[1].click(); true');
    const exports = await browser.evaluate('({ copied, exported, labels: [...' + tech + '.querySelectorAll("button")].map(button => button.innerText) })');
    const payload = { index: 'idx_0123456789abcdef0123456789abcdef', nonce: '7856fefe7856fefe7856fefe7856fefe', omitted: 0 };
    assert.equal(exports.copied, JSON.stringify(payload, null, 2) + '\n');
    assert.deepEqual(exports.exported, { name: 'airk-export.json', text: exports.copied });
    assert.deepEqual(exports.labels, ['Copy JSON', 'Download JSON', 'Copy Markdown']);

    await browser.evaluate('showPresentationSamples(); true');
    const components = await browser.evaluate(`({
      toolbar: document.querySelector('[role="group"][aria-label="Index operations"]').innerText,
      columns: [...document.querySelectorAll('.airk-compact-table th[scope="col"]')].map(col => col.innerText),
      tableLabel: document.querySelector('table.airk-compact-table').getAttribute('aria-label'),
      rows: [...document.querySelectorAll('.airk-compact-table tbody tr')].map(row => [...row.cells].map(cell => cell.innerText)),
      items: [...document.querySelectorAll('ul[aria-label="Saved folders"] li')].map(item => item.innerText),
    })`);
    assert.deepEqual(components, {
      toolbar: 'Refresh', columns: ['Index', 'Files'], tableLabel: 'Index counts',
      rows: [['Field Notes', '3'], ['Release Journal', '7']], items: ['Field Notes', 'Release Journal'],
    });
    await browser.evaluate('document.querySelector(".airk-toolbar button").click(); true');
    assert.equal(await browser.evaluate('window.selectedAction'), 'refresh');
    await browser.evaluate('document.querySelector(".airk-compact-list li:last-child button").click(); true');
    assert.equal(await browser.evaluate('window.selectedAction'), 'Release Journal');

    await browser.evaluate('const tab = document.createElement("iframe"); tab.src="/second"; document.body.append(tab); true');
    const second = 'document.querySelector("iframe").contentDocument';
    await browser.observed(second + '.body?.dataset.airkAppearance === "dark"');
    await browser.evaluate(appearance + '.click()');
    await browser.observed(second + '.body?.dataset.airkAppearance === "light" && ' + light);
    await browser.evaluate(second + '.querySelector(".airk-appearance-toggle[role=switch]").click()');
    await browser.observed(dark);
    for (const blocked of ['read', 'write']) {
      await browser.call('Page.navigate', { url: origin + '/?blocked=' + blocked });
      await browser.observed(dark + ' && ' + checked('dark'));
      await browser.evaluate(appearance + '.click()');
      await browser.observed(light + ' && ' + checked('light'));
      await browser.evaluate(appearance + '.click()');
      await browser.observed(dark + ' && ' + checked('dark'));
    }
  } finally {
    try { await browser?.close(); } finally { await new Promise(resolve => server.close(resolve)); }
  }
});
