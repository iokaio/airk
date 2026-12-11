// SPDX-License-Identifier: Apache-2.0
// Run the current Admin frontend against the authenticated private native service.
import assert from 'node:assert/strict';
import { once, EventEmitter } from 'node:events';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { mkdtemp, readFile, realpath, watch, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { buildAdminAssets } from '../../packages/admin/build.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { body, command } from '../integrated-suite/browser-common.mjs';
import { isEntry, withoutEntry } from '../integrated-suite/browser-signin.mjs';
import { observeBrowserControls } from './browser-control-inventory.mjs';

const receipts = new EventEmitter();
const observations = [];
const pendingReads = new Map();
const errors = [];
const unretained = [];
const settingsCommands = [];
const knownAssetPath = /\/admin\/assets\/app\.[a-f0-9]{8}\.(js|css)\b/g;
const adminRoot = '/admin/spaces/service/manage/';
const within = (parent, child) => {
  const path = relative(parent, child);
  return !!path && !isAbsolute(path) && !/^\.\.(?:[\\/]|$)/.test(path);
};

async function privatePath(parent, value, label) {
  assert.ok(value && isAbsolute(value), label + ' must be an absolute path');
  const path = await realpath(value);
  assert.ok(within(parent, path), label + ' must be under the private fixture');
  return path;
}

function currentAssets(files) {
  const html = files.get('index.html').toString('utf8');
  const byType = new Map();
  for (const match of html.matchAll(knownAssetPath)) {
    byType.set(match[1], { path: match[0], bytes: files.get(match[0].split('/').at(-1)) });
  }
  assert.equal(byType.size, 2, 'The current bundle must have one script and one stylesheet');
  return { html, byType };
}

function bundleReceipt(files, revision) {
  assert.match(revision, /^[a-f0-9]{8,40}$/);
  const entries = [...files].filter(([name]) => name !== 'manifest.json').sort(([a], [b]) => a.localeCompare(b, 'en'));
  const hash = createHash('sha256').update('AIRK-DIGEST-1\0');
  for (const field of [Buffer.from('airk/admin-asset-bundle/1'), ...entries.flatMap(([name, bytes]) => [Buffer.from(name), bytes])]) {
    const size = Buffer.alloc(8);
    size.writeBigUInt64BE(BigInt(field.length));
    hash.update(size).update(field);
  }
  return { revision, bundleSha256: hash.digest('hex'),
    files: JSON.parse(files.get('manifest.json')).files,
    delivery: 'The private CDP target replaced only bytes of admitted HTTP 200 static GETs and updated their integrity attributes. Native admission, CSP, API requests and API replies remained in the private service.',
    served: {},
  };
}

async function connect(origin, assets, frontend) {
  let browser;
  const admittedAssets = new Map();
  const nativeRequests = new Map();
  async function responsePaused(event) {
    const url = new URL(event.request.url);
    const proceed = () => browser.call('Fetch.continueResponse', { requestId: event.requestId });
    if (url.origin !== origin || event.request.method !== 'GET' || event.responseStatusCode !== 200) {
      await proceed();
      return;
    }
    const headers = event.responseHeaders;
    let bytes = admittedAssets.get(url.pathname);
    if (!bytes && url.pathname.startsWith('/admin/spaces/') &&
        headers.some(({ name, value }) => name.toLowerCase() === 'content-type' && value.startsWith('text/html'))) {
      const source = await browser.call('Fetch.getResponseBody', { requestId: event.requestId });
      const original = source.base64Encoded ? Buffer.from(source.body, 'base64').toString('utf8') : source.body;
      const loaded = new Map([...original.matchAll(knownAssetPath)].map(match => [match[1], match[0]]));
      if (loaded.size !== assets.byType.size) {
        await proceed();
        throw new Error('The admitted native shell did not advertise its sealed script and stylesheet');
      }
      let html = assets.html;
      for (const [type, asset] of assets.byType) {
        const path = loaded.get(type);
        assert.ok(path && asset.bytes, 'Current and native asset kinds must match');
        admittedAssets.set(path, asset.bytes);
        html = html.replace(asset.path, path);
      }
      bytes = Buffer.from(html);
    }
    if (!bytes) {
      await proceed();
      return;
    }
    // The native service admitted this exact GET. Preserve CSP and the
    // other response headers. The current HTML supplies matching SRI.
    frontend.served[url.pathname] = createHash('sha256').update(bytes).digest('hex');
    const kept = headers.filter(({ name }) => !['content-length', 'content-encoding', 'etag', 'cache-control'].includes(name.toLowerCase()));
    await browser.call('Fetch.fulfillRequest', {
      requestId: event.requestId, responseCode: 200,
      responseHeaders: [...kept, { name: 'Cache-Control', value: 'no-store' }],
      body: bytes.toString('base64'),
    });
  }
  async function finished(requestId) {
    const reading = pendingReads.get(requestId);
    if (!reading) return;
    pendingReads.delete(requestId);
    const input = nativeRequests.get(requestId);
    nativeRequests.delete(requestId);
    let response;
    try { response = await browser.call('Network.getResponseBody', { requestId }); }
    catch (error) {
      if (!error.message.includes('No resource with given identifier found')) throw error;
      unretained.push({ operation: reading.operation, reason: 'Response body was released during navigation' });
      return;
    }
    const text = response.base64Encoded ? Buffer.from(response.body, 'base64').toString('utf8') : response.body;
    observations.push({ ...reading, input, envelope: JSON.parse(text) });
    receipts.emit('response');
  }
  browser = await browserHarness((method, event) => {
    if (method === 'Fetch.requestPaused') {
      void responsePaused(event).catch(error => { errors.push(error.message); });
    } else if (method === 'Network.requestWillBeSent') {
      const url = new URL(event.request.url);
      if (url.origin === origin && event.request.method === 'POST' && url.pathname.includes('/call/') && event.request.postData) {
        try { nativeRequests.set(event.requestId, JSON.parse(event.request.postData)); }
        catch (error) { errors.push(error.message); }
      }
    } else if (method === 'Network.responseReceived') {
      const url = new URL(event.response.url);
      if (url.origin === origin && /^\/admin\/api\/v1\/(?:spaces\/[^/]+\/)?call\/[a-z_.]+$/.test(url.pathname)) {
        pendingReads.set(event.requestId, { operation: url.pathname.split('/').at(-1), status: event.response.status });
      }
    } else if (method === 'Network.loadingFinished') {
      void finished(event.requestId).catch(error => { errors.push(error.message); });
    }
  });
  try {
    await browser.call('Network.enable', { maxTotalBufferSize: 32 * 1024 * 1024, enableDurableMessages: true });
    await browser.call('Fetch.enable', { patterns: [
      { urlPattern: origin + '/admin/spaces/*', requestStage: 'Response', resourceType: 'Document' },
      { urlPattern: origin + '/admin/assets/*', requestStage: 'Response' },
    ] });
    return browser;
  } catch (error) {
    await browser.close();
    throw error;
  }
}

async function waitFor(operation, after = 0, matches = () => true) {
  const signal = AbortSignal.timeout(8000);
  for (;;) {
    const read = observations.slice(after).find(row => row.operation === operation && matches(row));
    if (read) return read;
    await once(receipts, 'response', { signal });
  }
}

const area = name => `[...document.querySelectorAll('.admin-overview .panel')].find(node =>
  node.querySelector('h2')?.textContent === ${JSON.stringify(name)})`;
const action = (container, name) => `[...(${container})?.querySelectorAll('button') ?? []]
  .find(node => !node.disabled && node.getClientRects().length && node.textContent.trim() === ${JSON.stringify(name)})`;
const nav = name => action('document.querySelector("#console-navigation")', name);

function successful(reading, result) {
  assert.equal(reading.status, 200);
  assert.equal(reading.envelope.schema, 'airk-admin/1');
  assert.equal(reading.envelope.ok, true);
  assert.equal(reading.envelope.result?.status, result);
  return reading.envelope.result;
}

async function overview(browser) {
  await browser.observed("!!document.querySelector('.admin-overview')");
  const health = await waitFor('service.health');
  assert.match(successful(health, 'health').observation.instance, /^[0-9a-f]{32}$/);
  const indexPage = successful(await waitFor('indexes.list'), 'projects').page;
  assert.ok(Array.isArray(indexPage.projects), 'Native index page is missing');
  const service = area('Local service');
  const check = action(service, 'Check again');
  await browser.observed(`${check} && (${service}).innerText.includes('The service is running')`);
  const after = observations.length;
  await browser.evaluate(check + '.click()');
  const refreshed = await waitFor('service.health', after);
  assert.equal(successful(refreshed, 'health').observation.instance, health.envelope.result.observation.instance);
  await browser.observed(check);
  const disclosure = '(' + service + ').querySelector(".airk-technical-details")';
  assert.equal(await browser.evaluate(disclosure + '.open'), false);
  await browser.evaluate(disclosure + '.querySelector("summary").click()');
  const raw = await browser.evaluate('JSON.parse(' + disclosure + '.querySelector("pre").textContent)');
  assert.deepEqual(raw.output.envelope, refreshed.envelope);
  await browser.evaluate(disclosure + '.querySelector("summary").click()');

  const indexes = area('Indexes');
  const checkIndexes = action(indexes, 'Check indexes again');
  await browser.observed(checkIndexes);
  const beforeIndexes = observations.length;
  await browser.evaluate(checkIndexes + '.click()');
  const updated = successful(await waitFor('indexes.list', beforeIndexes), 'projects').page;
  await browser.observed(checkIndexes);
  if (!updated.projects.length) {
    assert.match(await browser.evaluate('(' + indexes + ').innerText'), /No registered indexes/);
  } else {
    const registered = await browser.evaluate(`[...document.querySelectorAll('[aria-label="Registered indexes"] tbody tr')]
      .map(row => [...row.cells].map(cell => cell.innerText))`);
    assert.deepEqual(registered.map(row => row[1]), updated.projects.map(project => project.registration.root));
    assert.deepEqual(registered.map(row => row[2]), updated.projects.map(project => project.paused ? 'Paused' : 'Enabled'));

    const progress = area('Indexing activity');
    const binding = updated.projects[0].registration.binding;
    const checkProgress = action(progress, 'Check progress');
    await browser.observed(checkProgress);
    const startProgress = observations.length;
    await browser.evaluate(checkProgress + '.click()');
    const progressReply = await waitFor('indexes.progress', startProgress, row => row.input?.progress?.project === binding);
    assert.equal(progressReply.status, 200);
    const progressDetail = '(' + progress + ').querySelector(".airk-technical-details")';
    await browser.observed(progressDetail + ' && ' + checkProgress);
    await browser.evaluate(progressDetail + '.querySelector("summary").click()');
    const retainedProgress = await browser.evaluate('JSON.parse(' + progressDetail + '.querySelector("pre").textContent)');
    assert.deepEqual(retainedProgress.output.envelope, progressReply.envelope);
    await browser.evaluate(progressDetail + '.querySelector("summary").click()');

    const workers = '[...document.querySelectorAll(".admin-overview details.panel")].find(node => node.firstElementChild?.textContent === "Check index workers")';
    await browser.evaluate(workers + '.firstElementChild.click()');
    await browser.evaluate(workers + '.querySelector("input[type=checkbox]").click()');
    const checkWorkers = action(workers, 'Check workers');
    const startWorkers = observations.length;
    await browser.evaluate(checkWorkers + '.click()');
    const workerReply = await waitFor('service.workers', startWorkers);
    assert.deepEqual(workerReply.input, { workers: { projects: [binding] } });
    const readWorkers = successful(workerReply, 'workers');
    const workerTable = '(' + workers + ').querySelector(' + JSON.stringify('[aria-label="Observed workers"] tbody') + ')';
    await browser.observed(workerTable + '?.rows.length === ' + readWorkers.observations.length);
    if (readWorkers.observations.length === 1) {
      assert.equal(await browser.evaluate(workerTable + '.rows[0].cells[0].innerText'), registered[0][0]);
    }
  }

  const toggle = 'document.querySelector("button.airk-appearance-toggle[role=switch]")';
  assert.equal(await browser.evaluate(toggle + '.getAttribute("aria-checked")'), 'true');
  await browser.evaluate(toggle + '.click()');
  await browser.observed(toggle + '.getAttribute("aria-checked")==="false" && document.body.dataset.airkAppearance==="light"');
  await browser.call('Page.reload');
  await browser.observed(`!!document.querySelector('.admin-overview') &&
    ${toggle}.getAttribute('aria-checked')==='false' && document.body.dataset.airkAppearance==='light'`);

  for (const [name, route] of [['Search and evidence', 'search'], ['Review', 'search#review/changes'], ['Overview', 'overview']]) {
    await browser.observed(nav(name));
    await browser.evaluate(nav(name) + '.click()');
    await browser.observed(`location.pathname+location.hash===${JSON.stringify(adminRoot + route)} &&
      document.querySelector('#console-navigation [aria-current=page]')?.getAttribute('aria-label')===${JSON.stringify(name)}`);
  }
  return observeBrowserControls(browser);
}

async function waitForDownload(browser, button, output, filename) {
  const directory = await mkdtemp(join(output, 'usage-download-'));
  await browser.call('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: directory });
  const events = watch(directory, { signal: AbortSignal.timeout(10000) });
  const pending = events.next();
  try {
    await browser.evaluate(button + '.click()');
    let next = await pending;
    while (!next.done) {
      if (next.value.filename === filename) {
        try { return await readFile(join(directory, filename), 'utf8'); }
        catch (error) { if (error.code !== 'ENOENT') throw error; }
      }
      next = await events.next();
    }
    throw new Error('The Usage download closed without the expected filename');
  } finally {
    await events.return();
  }
}

async function usage(browser, output) {
  await browser.observed(nav('Jobs and logs'));
  await browser.evaluate(nav('Jobs and logs') + '.click()');
  const button = action('document.querySelector("main")', 'Usage');
  await browser.observed(button);
  await browser.evaluate(button + '.click()');
  const controls = 'document.querySelector(".admin-usage")';
  await browser.observed(controls);
  const picker = controls + '.querySelector("select")';
  const indexes = await browser.evaluate(picker + '.options.length');
  if (indexes <= 1) {
    await browser.observed(controls + '?.innerText.includes("Add an index to see its usage.") || ' + picker + '?.options.length>1');
    if (await browser.evaluate(picker + '.options.length') <= 1) {
      return { case: 'no index available', controls: await observeBrowserControls(browser) };
    }
  }

  const select = async (label, value) => browser.evaluate(`(() => {
    const control=[...${controls}.querySelectorAll('label')].find(node=>node.firstChild?.textContent.trim()===${JSON.stringify(label)}).querySelector('select');
    control.value = ${JSON.stringify(value)}; control.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  const selected = await browser.evaluate(picker + '.options[1].value');
  const label = await browser.evaluate(picker + '.options[1].textContent');
  await select('Index and source folder', selected);
  await select('Date range', '14');
  const show = action(controls, 'Show usage');
  await browser.observed(show);
  const after = observations.length;
  await browser.evaluate(show + '.click()');
  const hasDocument = predicate => row => row.envelope.result?.status === 'usage_document' && predicate(row.envelope.result.document);
  const report = (await waitFor('usage.document', after, hasDocument(document => !!document?.report))).envelope.result.document;
  assert.ok(Number.isSafeInteger(report.report.calls) && report.report.calls >= 0, 'Native usage call count must be an observed nonnegative integer');
  const displayedFact = key => `[...${controls}.querySelectorAll('dt')].find(node=>node.textContent.trim()===${JSON.stringify(key)})?.nextElementSibling?.innerText`;
  await browser.observed(`${displayedFact('Recorded calls')} && ${controls}.innerText.includes(${JSON.stringify(label)})`);
  assert.equal(await browser.evaluate(displayedFact('Period')), 'Last 14 UTC days');
  const localizedCalls = await browser.evaluate(`(${JSON.stringify(report.report.calls)}).toLocaleString()`);
  assert.equal(await browser.evaluate(displayedFact('Recorded calls')), localizedCalls);
  for (const tab of ['Breakdown', 'Recording', 'Summary']) {
    const target = action(controls, tab);
    await browser.evaluate(target + '.click()');
    await browser.observed(target + '.getAttribute("aria-pressed")==="true"');
  }
  const exports = `[...${controls}.querySelectorAll('details > summary')].find(node=>node.textContent==='Exports and index settings')`;
  await browser.evaluate(exports + '.click()');
  await select('Report format', 'csv');
  const prepare = action(controls, 'Prepare export');
  const beforeExport = observations.length;
  await browser.evaluate(prepare + '.click()');
  const csv = (await waitFor('usage.document', beforeExport, hasDocument(document => typeof document === 'string'))).envelope.result.document;
  assert.ok(csv.trim(), 'The native CSV report was empty');
  const download = action(controls, 'Download CSV');
  await browser.observed(download + ' && ' + controls + '.innerText.includes("CSV report ready to export.")');
  const csvBytes = await waitForDownload(browser, download, output, 'airk-usage.csv');
  assert.equal(csvBytes, csv, 'The installed service report and downloaded CSV differ');
  const settings = action(controls, 'Read settings');
  await browser.observed(settings);
  const beforeSettings = observations.length;
  await browser.evaluate(settings + '.click()');
  const settingReply = await waitFor('usage.document', beforeSettings);
  assert.equal(settingReply.status, 200);
  assert.equal(settingReply.input.usage_document.read.settings.view, 'roots');
  await browser.observed(controls + '.innerText.includes("Index settings are available in Technical details.")');
  return { case: 'named index report and CSV', controls: await observeBrowserControls(browser) };
}

async function workbenchSearch(browser, project) {
  const path = '/admin/spaces/' + project + '/workbench/search';
  await browser.evaluate(nav('Search and evidence') + '.click()');
  const target = `document.querySelector(${JSON.stringify('main a[href="' + path + '"]')})`;
  await browser.observed(target);
  assert.ok((await browser.evaluate(target + '.innerText')).trim(), 'The named Workbench link needs visible text');
  const beforeProject = observations.length;
  await browser.evaluate(target + '.click()');
  await browser.observed(`location.pathname===${JSON.stringify(path)} && document.querySelector('#wb-query')`);
  const described = await waitFor('project.describe', beforeProject);
  assert.equal(described.envelope.result.project_id, project);
  await browser.evaluate(`(() => {
    const options = document.querySelector('.wk-search-options');
    if (options) options.open = true;
    const kind = document.querySelector('#wb-search-kind');
    kind.value = 'passages';
    kind.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  await browser.evaluate('document.querySelector("#wb-query").focus()');
  await browser.call('Input.insertText', { text: 'wb_probe' });
  const beforeSearch = observations.length;
  await browser.evaluate('document.querySelector("#wb-query").form.requestSubmit()');
  const search = await waitFor('search.call', beforeSearch, row => row.input?.method?.tools_call?.tool === 'airk_search');
  const packet = body(search.envelope.result.result);
  assert.ok(packet.ranking.length, 'Native search did not return a fixture passage');
  const rootPublication = packet.publication_vector.members.find(member => member.publication?.generation != null)?.publication;
  assert.ok(rootPublication, 'Native search did not identify an indexed version');
  const summaries = 'document.querySelector(\'[aria-label="Searched and skipped folders"]\')';
  await browser.observed(summaries + `?.innerText.includes(${JSON.stringify('Indexed version ' + rootPublication.generation)})`);
  const result = 'document.querySelector(".wb-citations")';
  await browser.observed(result + '?.innerText.includes("api/probe.rs")');
  const cite = action(result, 'Inspect passage');
  await browser.observed(cite);
  const beforeCitation = observations.length;
  await browser.evaluate(cite + '.click()');
  const read = await waitFor('search.call', beforeCitation, row => row.input?.method?.tools_call?.tool === 'airk_read_file');
  assert.equal(read.envelope.ok, true);
  await browser.observed('document.querySelector(".wk-source")?.innerText.includes("wb_probe")');
  return observeBrowserControls(browser);
}

async function workbenchEvidence(browser, origin, project, statuses, toolsEnabled = false) {
  const rail = name => 'document.querySelector(' + JSON.stringify('.wk-rail nav [aria-label="' + name + '"]') + ')';
  await browser.call('Page.navigate', { url: origin + adminRoot + 'search#review/changes' });
  const bookmark = '/admin/spaces/' + project + '/workbench/search#review/changes';
  const link = 'document.querySelector(' + JSON.stringify('main a[href="' + bookmark + '"]') + ')';
  await browser.observed(link);
  const beforeProject = observations.length;
  await browser.evaluate(link + '.click()');
  const panel = 'document.querySelector(".wk-main .project-impact")';
  await browser.observed(rail('Evidence desk') + '?.getAttribute("aria-current")==="page" && ' + panel);
  assert.equal(await browser.evaluate('location.pathname+location.hash'), bookmark);
  assert.equal(await browser.evaluate(rail('Search') + '.getAttribute("aria-current")'), null);
  const describe = await waitFor('project.describe', beforeProject);
  assert.equal(describe.envelope.result.project_id, project);
  statuses.handoff = { passed: true, operation: 'project.describe', controls: await observeBrowserControls(browser) };
  const formField = (label, selector) => `[...${panel}.querySelectorAll('fieldset label')]
    .find(node=>node.firstChild?.textContent.trim()===${JSON.stringify(label)})?.querySelector(${JSON.stringify(selector)})`;
  const set = (label, selector, value, type) => browser.evaluate(`(() => {
    const node = ${formField(label, selector)};
    node.value = ${JSON.stringify(value)};
    node.dispatchEvent(new Event(${JSON.stringify(type)}, {bubbles:true}));
  })()`);
  const choice = (label, value) => set(label, 'select', value, 'change');
  const input = (label, type, value) => set(label, type, value, 'input');
  const path = 'api/probe.rs';
  const cases = [
    ['changes', 'review_changes', 'Review changes', { view: 'changes', input: { format: 'paths', text: path, change: 'modified' } }],
    ['impact', 'review_changes', 'Review changes', { view: 'impact', input: { format: 'paths', text: path, change: 'modified' } }],
    ['tests', 'review_changes', 'Review changes', { view: 'tests', input: { format: 'paths', text: path, change: 'modified' } }],
    ['related', 'airk_related_code', 'Find evidence', { target: 'wb_probe', purpose: 'trace' }],
    ['map', 'airk_session_map', 'Find evidence', { focus: 'components' }],
    ['covering', 'airk_covering_tests', 'Find evidence', { path, symbol: 'wb_probe' }],
  ];
  for (const [mode, tool, submit, expected] of cases.filter(([, tool]) => !toolsEnabled || tool !== 'review_changes')) {
    const disabled = !toolsEnabled && tool !== 'review_changes';
    const key = disabled ? mode + '-disabled' : mode;
    try {
      const modeField = formField('Task', 'select');
      await browser.observed(modeField);
      if (await browser.evaluate(modeField + '.value') !== mode) await choice('Task', mode);
      const indexField = formField('Index', 'select');
      await browser.observed(indexField + '?.options.length>1');
      const selected = await browser.evaluate(indexField + '.options[1].value');
      await choice('Index', selected);
      if (tool === 'review_changes') {
        await choice('Input format', 'paths');
        await choice('Change kind', 'modified');
        await input('Changed paths or diff', 'textarea', path);
      } else if (mode === 'related') {
        await input('Symbol', 'input', 'wb_probe');
        await choice('Purpose', 'trace');
      } else if (mode === 'map') {
        await choice('Focus', 'components');
      } else {
        await input('Indexed path', 'input', path);
        await input('Symbol', 'input', 'wb_probe');
      }
      const run = action(panel, submit);
      await browser.observed(run);
      const after = observations.length;
      await browser.evaluate(run + '.click()');
      const reading = await waitFor('search.call', after, row => row.input?.method?.tools_call?.tool === tool);
      assert.deepEqual(reading.input.selection.index_ids, [selected]);
      assert.deepEqual(reading.input.method.tools_call.arguments, expected);
      assert.equal(reading.envelope.ok, true);
      if (disabled) {
        const reply = reading.envelope.result.result;
        assert.equal(reply.isError, true);
        assert.equal(reply.structuredContent.error.code, 'tool_disabled');
        await browser.observed(panel + '?.innerText.includes("This evidence tool is off. Turn it on in Agent settings, then try again.")');
        assert.equal(await browser.evaluate(panel + '.innerText.includes("tool_disabled")'), false);
        statuses[key] = { passed: true, operation: tool, disposition: 'disabled explained', controls: await observeBrowserControls(browser) };
        continue;
      }
      const response = body(reading.envelope.result.result);
      assert.ok(response && !response.error, 'The fixture returned a native evidence error');
      const details = panel + '.querySelector(".airk-technical-details")';
      await browser.observed(details);
      assert.equal(await browser.evaluate(details + '.open'), false);
      if (tool === 'review_changes') {
        await browser.observed(panel + '?.innerText.includes("api/probe.rs")');
        if (mode === 'tests' && response.candidate_basis === 'static_candidates') {
          assert.match(await browser.evaluate(panel + '.innerText'), /Not run/);
        }
      } else {
        await browser.observed(panel + '?.querySelector(\'[aria-label="Related evidence"]\')');
      }
      await browser.evaluate(details + '.querySelector("summary").click()');
      const original = await browser.evaluate('JSON.parse(' + details + '.querySelector("pre").textContent)');
      assert.deepEqual(original.pages[0].response, reading.envelope.result);
      await browser.evaluate(details + '.querySelector("summary").click()');
      statuses[key] = { passed: true, operation: tool, controls: await observeBrowserControls(browser) };
    } catch (error) {
      statuses[key] = { passed: false, operation: tool, error: withoutEntry(error.message),
        controls: await observeBrowserControls(browser).catch(() => undefined) };
    }
  }
  await browser.observed(rail('Search'));
  await browser.evaluate(rail('Search') + '.click()');
  await browser.observed(rail('Search') + '?.getAttribute("aria-current")==="page" && !!document.querySelector("#wb-query")');
}

async function expiredSession(browser, origin) {
  await browser.call('Page.navigate', { url: origin + adminRoot + 'overview' });
  const service = area('Local service');
  const check = action(service, 'Check again');
  await browser.observed(check + ' && (' + service + ').innerText.includes("The service is running")');
  const { cookies } = await browser.call('Network.getCookies', { urls: [origin + '/admin/'] });
  assert.ok(cookies.length, 'The private fixture browser has no admitted cookie');
  for (const { name, domain, path } of cookies) {
    assert.equal(domain, '127.0.0.1');
    await browser.call('Network.deleteCookies', { name, domain, path });
  }
  await browser.observed(check);
  const before = observations.length;
  await browser.evaluate(check + '.click()');
  const refused = await waitFor('service.health', before);
  assert.equal(refused.status, 401);
  assert.equal(refused.envelope.error.code, 'admin_session_invalid');
  const notice = 'document.querySelector(".admin-session-gate")';
  await browser.observed(notice + '?.innerText.includes("Your session expired")');
  const openHelp = action(notice, 'Read offline Help');
  await browser.evaluate(openHelp + '.click()');
  await browser.observed('document.querySelector(".help-screen") && document.querySelector("#console-navigation [aria-current=page]")?.getAttribute("aria-label")==="Help"');
  const back = '[...document.querySelectorAll("main nav button")].find(button => button.textContent.trim() === "Management")';
  await browser.observed(back);
  await browser.evaluate(back + '.click()');
  await browser.observed('location.pathname.endsWith("/overview") && document.querySelector(".admin-session-gate")');
  return observeBrowserControls(browser);
}

async function enableFixtureEvidenceTools(cli, fixture, control) {
  const perform = async args => {
    const request = ['--output', 'json', '--service-runtime-dir', control, 'settings', ...args];
    const result = await command(cli, request, fixture);
    settingsCommands.push({ command: [cli, ...request], exit: result.code, elapsedMs: result.elapsed_ms });
    assert.equal(result.code, 0, 'The private setting owner refused ' + args.join(' '));
    return JSON.parse(result.stdout);
  };
  let settings = await perform(['show']);
  assert.ok(settings.revision, 'The private settings owner supplied no revision');
  for (const [tool, key] of [['related', 'tools.related.enabled'], ['session-map', 'tools.map.enabled'], ['covering-tests', 'tools.coveringTests.enabled']]) {
    const revision = settings.revision;
    settings = await perform(['tool', tool, 'on', '--expected-revision', revision]);
    assert.ok(settings.revision && settings.revision !== revision, 'The private settings revision did not advance');
    assert.equal(settings.entries.find(entry => entry.key === key)?.value, true, 'The native settings did not enable the requested tool');
  }
}

async function fixtureImages(cli, fixture, sums) {
  const paths = [
    await privatePath(fixture, cli, 'Fixture client'),
    await privatePath(fixture, join(dirname(cli), 'airksvc.exe'), 'Fixture service'),
  ];
  const digest = Object.fromEntries((await readFile(sums, 'utf8')).trim().split(/\r?\n/).map(line => {
    const match = /^([a-f0-9]{64})  (airksvc\.exe|airk\.exe)$/.exec(line);
    assert.ok(match, 'Expected a shared service SHA256SUMS entry');
    return [match[2], match[1]];
  }));
  for (const path of paths) {
    const hash = createHash('sha256');
    for await (const chunk of createReadStream(path)) hash.update(chunk);
    assert.equal(hash.digest('hex'), digest[basename(path)], 'Fixture image differs from the shared build');
  }
  return digest;
}

async function main({ entry, fixture, cli, control, output, build, sums, project }) {
  assert.ok(!within(fixture, output) && fixture !== output, 'Receipts must survive disposing the fixture');
  assert.match(build, /^[a-f0-9]{8,40}$/);
  const started = performance.now();
  const hashes = await fixtureImages(cli, fixture, sums);
  const args = ['--output', 'json', 'admin', 'url', '--runtime-dir', control, '--page', 'overview'];
  const result = await command(cli, args, fixture);
  assert.equal(result.code, 0, 'The private CLI could not read the native Management bookmark');
  const bookmark = URL.parse(JSON.parse(result.stdout).url);
  assert.ok(entry?.protocol === 'http:' && entry.hostname === '127.0.0.1' && entry.port &&
    isEntry(entry.href, entry.origin), 'The native fixture did not return an admitted loopback browser launch');
  assert.equal(bookmark?.origin, entry.origin, 'The private CLI bookmark resolves to a different service');
  assert.equal(bookmark?.pathname, adminRoot + 'overview');
  const bundle = await buildAdminAssets();
  const assets = currentAssets(bundle);
  const frontend = bundleReceipt(bundle, process.env.AIRK_ADMIN_CONTROL_UI_COMMIT);
  const browser = await connect(entry.origin, assets, frontend);
  const inventory = {};
  let complete = false;
  let failedPage;
  try {
    await browser.call('Page.navigate', { url: entry.href });
    await browser.observed('location.pathname.startsWith("/admin/spaces/") && document.readyState !== "loading"');
    if (await browser.evaluate('location.pathname') !== bookmark.pathname) {
      await browser.call('Page.navigate', { url: bookmark.href });
    }
    inventory.overview = await overview(browser);
    inventory.usage = await usage(browser, output);
    if (project) {
      inventory.workbenchSearch = await workbenchSearch(browser, project);
      inventory.evidence = {};
      await workbenchEvidence(browser, entry.origin, project, inventory.evidence);
      await enableFixtureEvidenceTools(cli, fixture, control);
      await workbenchEvidence(browser, entry.origin, project, inventory.evidence, true);
    }
    inventory.expiredSession = await expiredSession(browser, entry.origin);
    assert.deepEqual(errors, []);
    assert.ok(Object.values(inventory.evidence ?? {}).every(test => test.passed), 'One or more native Evidence desk checks failed');
    complete = true;
  } catch (error) {
    failedPage = await observeBrowserControls(browser).catch(() => undefined);
    throw new Error(withoutEntry(error.message), { cause: error });
  } finally {
    await browser.close();
    const receipt = { command: [cli, ...args], dataRoot: fixture, build, hashes, project,
      frontend,
      elapsedMs: Math.round(performance.now() - started), browser: browser.observation,
      observations, settingsCommands, inventory, errors, unretained, failedPage, complete };
    await writeFile(join(output, 'admin-overview-controls.json'), withoutEntry(JSON.stringify(receipt, null, 2)) + '\n', { flag: 'wx' });
  }
}

async function standalone() {
  const { values, positionals } = parseArgs({ options: {
    fixture: { type: 'string' }, cli: { type: 'string' }, control: { type: 'string' },
    receipt: { type: 'string' }, build: { type: 'string' }, sums: { type: 'string' },
  }, allowPositionals: true });
  assert.equal(positionals.length, 0);
  const temporary = await realpath(new URL('../../temp/', import.meta.url));
  const fixture = await privatePath(temporary, values.fixture, 'Fixture');
  await main({ fixture, entry: URL.parse(process.env.AIRK_UI_REVIEW_ENTRY ?? ''),
    cli: await privatePath(fixture, values.cli, 'Private CLI'),
    control: await privatePath(fixture, values.control, 'Native control directory'),
    output: await privatePath(temporary, values.receipt, 'Receipt directory'),
    sums: await privatePath(temporary, values.sums, 'Shared binary verification'),
    build: values.build,
  });
}

export async function run({ entry, project, client, control: state, folder, catalogRoot }) {
  assert.match(project, /^prj_[a-f0-9]{32}$/);
  assert.ok(isEntry(entry.href, entry.origin), 'The maintained native capture did not issue its entry');
  const temporary = await realpath(new URL('../../temp/', import.meta.url));
  const lease = await realpath(tmpdir());
  const approvedParent = await realpath(new URL('../../../wb-ui-foundation-source-scratch/', import.meta.url));
  assert.equal(dirname(lease), approvedParent, 'Use a dedicated child of the approved source scratch');
  assert.match(basename(lease), /^browser-admin-[a-z0-9-]+$/i);
  const fixture = await privatePath(lease, dirname(state), 'Owned native capture fixture');
  await privatePath(lease, catalogRoot, 'Source fixture owner');
  await privatePath(lease, folder, 'Fictional source folder');
  await main({ entry, fixture, project,
    cli: await privatePath(fixture, client, 'Private CLI'),
    control: await privatePath(fixture, state, 'Native control directory'),
    output: await privatePath(temporary, process.env.AIRK_ADMIN_CONTROL_RECEIPTS, 'Receipt directory'),
    sums: await privatePath(temporary, process.env.AIRK_ADMIN_CONTROL_SHA256SUMS, 'Shared binary verification'),
    build: process.env.AIRK_ADMIN_CONTROL_BUILD,
  });
}

const invoked = process.argv[1] && await realpath(process.argv[1]) === await realpath(fileURLToPath(import.meta.url));
if (invoked) {
  await standalone().catch(error => {
    // Never print an admission proof or raw command stdout.
    console.error(withoutEntry(error.message));
    process.exitCode = 1;
  });
}
