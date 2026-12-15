// SPDX-License-Identifier: Apache-2.0
// Run the current Admin frontend against the authenticated private native service.
import assert from 'node:assert/strict';
import { once, EventEmitter } from 'node:events';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { mkdir, mkdtemp, readFile, realpath, watch, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { buildAdminAssets } from '../../packages/admin/build.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { pageName } from '../../packages/ui/src/destinations.ts';
import { body, command } from '../integrated-suite/browser-common.mjs';
import { isEntry, withoutEntry } from '../integrated-suite/browser-signin.mjs';
import { observeBrowserControls } from './browser-control-inventory.mjs';
import { managementJourneys, workbenchContextJourney, workbenchRailJourney } from './browser-management-journeys.mjs';

const receipts = new EventEmitter();
const observations = [];
const pendingReads = new Map();
const errors = [];
const unretained = [];
const settingsCommands = [];
const usageImportCommands = [];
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
    const read = observations.slice(after).find(row => (!operation || row.operation === operation) && matches(row));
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

async function overview(browser, output, checks) {
  await browser.observed("!!document.querySelector('.admin-overview')");
  const health = await waitFor('service.health');
  assert.match(successful(health, 'health').observation.instance, /^[0-9a-f]{32}$/);
  const indexPage = successful(await waitFor('indexes.list'), 'projects').page;
  assert.ok(Array.isArray(indexPage.projects), 'Native index page is missing');
  const service = area('Local service');
  const indexes = area('Indexes');
  const refresh = action(indexes, 'Refresh');
  await browser.observed(`${refresh} && !(${refresh}).disabled && (${service}).innerText.includes('The service is running')`);
  const after = observations.length;
  await browser.evaluate(refresh + '.click()');
  const refreshed = await waitFor('service.health', after);
  const updated = successful(await waitFor('indexes.list', after), 'projects').page;
  assert.equal(successful(refreshed, 'health').observation.instance, health.envelope.result.observation.instance);
  const disclosure = '(' + service + ').querySelector(".airk-technical-details")';
  await browser.observed(disclosure);
  assert.equal(await browser.evaluate(disclosure + '.open'), false);
  await browser.evaluate(disclosure + '.querySelector("summary").click()');
  const raw = await browser.evaluate('JSON.parse(' + disclosure + '.querySelector("pre").textContent)');
  assert.deepEqual(raw.output.envelope, refreshed.envelope);
  if (checks) {
    await browser.evaluate("Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async value => { window.copiedOverview = value; } } })");
    await browser.evaluate(action(disclosure, 'Copy JSON') + '.click()');
    await browser.observed('typeof window.copiedOverview === "string"');
    const retained = await browser.evaluate('window.copiedOverview');
    assert.deepEqual(JSON.parse(retained), raw);
    assert.equal(await waitForDownload(browser, action(disclosure, 'Download JSON'), output, 'airk-service.health.json'), retained);
    await browser.evaluate('delete window.copiedOverview');
    for (const label of ['Details', 'Copy JSON', 'Download JSON']) checks.push({ scope: 'Public response disclosure', label,
      witness: 'Opened the common disclosure and compared the copied and downloaded bytes with the live health result' });
    await browser.evaluate(action(disclosure, 'Copy Markdown') + '.click()');
    await browser.observed('typeof window.copiedOverview === "string"');
    const copied = await browser.evaluate('window.copiedOverview');
    assert.match(copied, /Complete original native response/);
    const json = [...copied.matchAll(/`{3,}json\n([\s\S]*?)\n`{3,}/g)].map(match => JSON.parse(match[1]));
    assert.deepEqual(json[0], refreshed.input);
    assert.deepEqual(json[1].output.envelope, refreshed.envelope);
    const downloaded = await waitForDownload(browser, action(disclosure, 'Export Markdown'), output, 'airk-service.health.md');
    assert.equal(downloaded, copied);
    for (const label of ['Copy Markdown', 'Export Markdown']) checks.push({ scope: 'Local service', label, witness: 'Retained exact live health request and response in the exported Markdown' });
  }
  await browser.evaluate(disclosure + '.querySelector("summary").click()');

  await browser.observed(refresh + ' && !(' + refresh + ').disabled');
  if (!updated.projects.length) {
    assert.match(await browser.evaluate('(' + indexes + ').innerText'), /No registered indexes/);
  } else {
    const registered = await browser.evaluate(`[...document.querySelectorAll('[aria-label="Registered indexes"] tbody tr')]
      .map(row => [...row.cells].map(cell => cell.innerText))`);
    assert.deepEqual(registered.map(row => row[1]), updated.projects.map(project => project.registration.root));
    assert.deepEqual(registered.map(row => row[2]), updated.projects.map(project => project.paused ? 'Paused' : 'Enabled'));

    const progress = area('Indexing activity');
    const binding = updated.projects[0].registration.binding;
    const selectedIndex = '(' + progress + ').querySelector("select")';
    await browser.observed(selectedIndex + '?.options.length');
    assert.equal(await browser.evaluate(selectedIndex + '.value'), binding);
    if (checks) {
      await browser.evaluate(selectedIndex + '.dispatchEvent(new Event("change", { bubbles: true }))');
      checks.push({ scope: 'Indexing activity', label: 'Index', witness: 'Matched the selected named folder to the native progress binding' });
    }
    const checkProgress = action(progress, 'Check progress');
    await browser.observed(checkProgress);
    const startProgress = observations.length;
    await browser.evaluate(checkProgress + '.click()');
    const progressReply = await waitFor('indexes.progress', startProgress, row => row.input?.progress?.project === binding);
    assert.equal(progressReply.status, 200);
    const progressDetail = '(' + progress + ').querySelector(".airk-technical-details")';
    await browser.observed(progressDetail + ' && ' + checkProgress);
    if (checks && await browser.evaluate('(' + progress + ').innerText.includes("No job is running or waiting.")')) {
      assert.ok(!progressReply.envelope.result.pending_job || progressReply.envelope.result.project_paused === true);
      checks.push({ scope: 'Overview', label: 'No job is running or waiting.', witness: 'The selected index has no running or admissible waiting job in native progress' });
    }
    await browser.evaluate(progressDetail + '.querySelector("summary").click()');
    const retainedProgress = await browser.evaluate('JSON.parse(' + progressDetail + '.querySelector("pre").textContent)');
    assert.deepEqual(retainedProgress.output.envelope, progressReply.envelope);
    await browser.evaluate(progressDetail + '.querySelector("summary").click()');

    const workers = '[...document.querySelectorAll("main details.panel")].find(node => node.firstElementChild?.textContent === "Check index workers")';
    assert.equal(await browser.evaluate('!!(' + workers + ')'), false);
    await browser.evaluate(nav('Service and recovery') + '.click()');
    await browser.observed(workers);
    const rosterStart = observations.length;
    await browser.evaluate(workers + '.firstElementChild.click()');
    const workerLabels = '[...(' + workers + ').querySelectorAll("fieldset label")]';
    const workerFolder = workerLabels + '.find(label => label.querySelector(".muted")?.textContent === '
      + JSON.stringify(' · ' + updated.projects[0].registration.root) + ')?.querySelector("input[type=checkbox]")';
    await browser.observed(workerFolder);
    await browser.evaluate(workerFolder + '.click()');
    const checkWorkers = action(workers, 'Check index workers');
    await browser.observed(checkWorkers);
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
    if (checks) {
      const nativeRoster = observations.slice(rosterStart).filter(row => row.operation === 'indexes.list')
        .flatMap(row => successful(row, 'projects').page.projects);
      const shown = await browser.evaluate(workerLabels + '.map(label => label.querySelector(".muted")?.textContent.slice(3))');
      const shownBindings = shown.map(root => {
        const matches = nativeRoster.filter(row => row.registration.root === root);
        assert.equal(matches.length, 1, 'Each shown worker has a matching native registry entry');
        return matches[0].registration.binding;
      });
      await browser.evaluate(action(workers, 'Select all shown') + '.click()');
      assert.equal(await browser.evaluate(workers + '.querySelectorAll("input:checked").length'), shownBindings.length);
      const all = observations.length;
      await browser.evaluate(checkWorkers + '.click()');
      const allWorkers = await waitFor('service.workers', all);
      assert.deepEqual([...allWorkers.input.workers.projects].sort(), shownBindings.sort());
      for (const [label, element] of [['Check index workers', 'summary'], ['Select all shown', 'button'],
        ['Check index workers', 'button'], ['Status', 'th'], ['Index', 'th']]) {
        checks.push({ scope: 'Service and recovery', label, element,
          witness: 'Expanded the worker picker and verified the live request for all named folders and its returned worker rows' });
      }
    }
    await browser.evaluate(nav('Overview') + '.click()');
    await browser.observed(refresh + ' && !(' + refresh + ').disabled');
  }

  if (checks) {
    const network = offline => browser.call('Network.emulateNetworkConditions',
      { offline, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });
    await network(true);
    try {
      await browser.evaluate(refresh + '.click()');
      await browser.observed('(' + service + ').innerText.includes("Service status unavailable")');
      checks.push({ scope: 'Overview', label: 'Service status unavailable Couldn’t check whether the service is running.',
        witness: 'The private browser lost transport and retained its last observed service status' });
    } finally { await network(false); }
    const restored = observations.length;
    await browser.evaluate(refresh + '.click()');
    assert.equal((await waitFor('service.health', restored)).status, 200);
  }
  const toggle = 'document.querySelector("button.airk-appearance-toggle[role=switch]")';
  assert.equal(await browser.evaluate(toggle + '.getAttribute("aria-checked")'), 'true');
  await browser.evaluate(toggle + '.click()');
  await browser.observed(toggle + '.getAttribute("aria-checked")==="false" && document.body.dataset.airkAppearance==="light"');
  await browser.call('Page.reload');
  await browser.observed(`!!document.querySelector('.admin-overview') &&
    ${toggle}.getAttribute('aria-checked')==='false' && document.body.dataset.airkAppearance==='light'`);

  // These two pages keep their addresses. The menu has no entry for them.
  for (const [id, route] of [['search', 'search'], ['review', 'search#review/changes']]) {
    const name = pageName(id);
    assert.equal(await browser.evaluate('!!' + nav(name)), false);
    await browser.call('Page.navigate', { url: new URL(adminRoot + route, await browser.evaluate('location.origin')).href });
    await browser.observed(`location.pathname+location.hash===${JSON.stringify(adminRoot + route)} &&
      [...document.querySelectorAll('h1')].some(heading => heading.checkVisibility() && heading.textContent===${JSON.stringify(name)})`);
  }
  for (const [id, route] of [['projects', 'projects'], ['overview', 'overview']]) {
    const name = pageName(id);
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

async function seedUsageMeasurements({ cli, fixture, control, selected }) {
  assert.match(selected, /^[a-f0-9]{64}$/);
  const scope = ['--output', 'json', '--service-runtime-dir', control, '--service-project', selected];
  // The capture fixture starts with its indexes paused, including configuration jobs.
  const resume = [...scope, 'index', 'resume'];
  const resumed = await command(cli, resume, fixture);
  usageImportCommands.push({ command: [cli, ...resume], exit: resumed.code,
    elapsedMs: resumed.elapsed_ms, response: resumed.stdout });
  assert.equal(resumed.code, 0, 'The private Usage index could not be resumed: ' + withoutEntry(resumed.stderr));
  const observedAt = Date.now();
  const code = {
    schema_version: 1, event_id: '0'.repeat(31) + '1', unix_ms: observedAt,
    client: 'codex', content_kind: 'code', provenance: 'client_reported',
    context: {
      baseline_kind: 'observed_alternative', generation: 1, representation: 'logical_result_json',
      baseline_utf8_bytes: 80, returned_utf8_bytes: 400, tokens: null,
    },
    session: { model_revision_sha256: 'a'.repeat(64), requests: 2, input_tokens: 120,
      cached_input_tokens: 20, output_tokens: 12, elapsed_ms: 1000, tool_round_trips: null },
    paired_task: null,
  };
  const markdown = {
    schema_version: 1, event_id: '0'.repeat(31) + '2', unix_ms: observedAt,
    client: 'claude_code', content_kind: 'markdown', provenance: 'user_supplied', context: null,
    session: { model_revision_sha256: 'b'.repeat(64), requests: 3, input_tokens: 60,
      cached_input_tokens: null, output_tokens: null, elapsed_ms: null, tool_round_trips: null },
    paired_task: null,
  };
  for (const [name, sample] of [['code', code], ['markdown', markdown]]) {
    const path = join(fixture, 'usage-measurement-' + name + '.json');
    const input = Buffer.from(JSON.stringify(sample) + '\n');
    await writeFile(path, input, { flag: 'wx' });
    const digest = createHash('sha256').update(input).digest('hex');
    const base = [...scope, 'usage', 'import', path];
    for (const review of [['--preview'], ['--if-sha256', digest]]) {
      const args = [...base, ...review];
      const result = await command(cli, args, fixture);
      usageImportCommands.push({ command: [cli, ...args], inputSha256: digest,
        exit: result.code, elapsedMs: result.elapsed_ms, response: result.stdout, diagnostic: result.stderr });
      assert.equal(result.code, 0, 'The private usage import was refused: ' + withoutEntry(result.stderr));
      if (review[0] === '--preview') continue;
      let job = JSON.parse(result.stdout).job;
      const id = job.id;
      assert.match(id, /^[a-f0-9]{64}$/);
      const look = [...scope, 'jobs', 'get', id];
      const deadline = AbortSignal.timeout(12000);
      while (job.state === 'pending' || job.state === 'running') {
        deadline.throwIfAborted();
        const status = await command(cli, look, fixture, 3000);
        usageImportCommands.push({ command: [cli, ...look], exit: status.code,
          elapsedMs: status.elapsed_ms, response: status.stdout, diagnostic: status.stderr });
        assert.equal(status.code, 0);
        job = JSON.parse(status.stdout).job;
        assert.equal(job.id, id);
        assert.equal(job.project, selected);
      }
      assert.equal(job.state, 'succeeded', 'The native import job did not finish successfully');
    }
  }
}

async function usage(browser, output, native, checks) {
  const prove = (label, witness) => checks?.push({ scope: 'Usage', label, witness });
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
  const options = await browser.evaluate(`[...${picker}.options].slice(1).map(option => [option.value, option.textContent])`);
  const choice = native?.binding ? options.find(([binding]) => binding === native.binding) : options[0];
  assert.ok(choice, 'The named indexed fixture folder must be available for Usage');
  const [selected, label] = choice;
  await select('Index and source folder', selected);
  await select('Date range', '14');
  if (native && process.env.AIRK_ADMIN_CONTROL_USAGE_MEASUREMENTS === '1') {
    await seedUsageMeasurements({ ...native, selected });
  }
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
  const decimal = value => value == null ? 'not available' : browser.evaluate('Number(' + JSON.stringify(value) + ').toLocaleString()');
  const date = (value, utc = true) => value == null ? 'not available' : browser.evaluate('new Date(' + JSON.stringify(value) +
    ').toLocaleString(undefined,' + (utc ? '{timeZone:"UTC"}' : '{}') + ')');
  const size = async value => {
    if (value == null) return 'not available';
    const units = ['bytes', 'KiB', 'MiB', 'GiB', 'TiB'];
    let amount = Number(value);
    let unit = 0;
    for (; Math.abs(amount) >= 1024 && unit < units.length - 1; unit++) amount /= 1024;
    return (unit ? amount.toFixed(1) : await decimal(amount)) + ' ' + units[unit];
  };
  if (checks) {
    const facts = [
      ['Period', 'Last 14 UTC days'], ['Recorded calls', localizedCalls],
      ['Window starts (UTC)', await date(report.report.start_unix_ms)],
      ['Window ends before (UTC)', await date(report.report.end_unix_ms_exclusive)],
      ['Calls outside the selected folder or window', await decimal(report.report.outside_scope_or_window)],
      ['Recorded failed calls', await decimal(Object.values(report.report.operations ?? {}).reduce((sum, row) => sum + Number(row.failed ?? 0), 0))],
      ['Calls retained since recording began', await decimal(report.lifetime?.calls)],
      ['Recording coverage', report.health?.complete_history === true ? 'Complete for the selected period'
        : report.health?.complete_history === false ? 'Some days or calls are missing' : 'Coverage unavailable'],
    ];
    for (const [key, value] of facts) {
      assert.equal(await browser.evaluate(displayedFact(key)), value);
      prove(key, 'Matched the selected native Usage report');
    }
    if (report.report.calls > 0) {
      for (const [key, field] of [
        ['Calls that returned source evidence', 'eligible_evidence_calls'],
        ['Calls without a baseline', 'missing_baseline_calls'],
        ['Calls with a mismatched baseline', 'mismatched_baseline_calls'],
        ['Calls excluded from estimates', 'excluded_from_estimation_calls'],
      ]) {
        assert.equal(await browser.evaluate(displayedFact(key)), await decimal(report.report[field]));
        prove(key, 'Matched the native Usage estimates input');
      }
      assert.equal(await browser.evaluate(displayedFact('Provider token usage observed')),
        report.report.provider_token_usage_observed === true ? 'Yes' : report.report.provider_token_usage_observed === false ? 'Unavailable' : 'Unknown');
      prove('Provider token usage observed', 'Matched the native indicator for observed provider tokens');
      assert.equal(await browser.evaluate(displayedFact('Estimated bill savings')), report.report.estimated_bill_savings ?? 'Not available. AIRK does not see provider bills.');
      prove('Estimated bill savings', 'Matched the estimate or its documented absence');
      const assumption = report.report.heuristic;
      assert.equal(await browser.evaluate(displayedFact('Bytes per token assumed')), assumption ?
        (await decimal(assumption.nominal_bytes_per_token)) + ' (range ' + (await decimal(assumption.minimum_bytes_per_token)) + '–' + (await decimal(assumption.maximum_bytes_per_token)) + ')'
        : 'not available');
      prove('Bytes per token assumed', 'Matched the reported token approximation and range');
    }
    for (const key of ['Index and source folder', 'Date range', 'Show usage']) prove(key, 'Submitted the verified named index and requested 14-day interval');
  }
  let additionalMeasurements;
  if (usageImportCommands.length) {
    assert.ok(Number(report.report.clients.unknown) > 0, 'The service must retain the preceding scoped browser read');
    assert.match(await browser.evaluate(displayedFact('Clients observed')), /(?:^| · )Unknown client(?:$| · )/);
    const groups = report.supplemental.flatMap(day => day.summaries);
    assert.equal(groups.length, 2, 'The service must report one measurement group per imported stratum');
    const table = 'document.querySelector(' + JSON.stringify('[aria-label="Additional usage measurements"]') + ')';
    await browser.observed(table + '?.tBodies[0].rows.length === 2');
    const rows = await browser.evaluate(`[...${table}.tBodies[0].rows].map(row =>
      [...row.cells].map(cell => cell.innerText))`);
    const codex = rows.find(row => row[1] === 'Codex');
    const claude = rows.find(row => row[1] === 'Claude Code');
    assert.deepEqual(codex?.slice(2, 4), ['Code', 'Client report']);
    assert.deepEqual(claude?.slice(2, 4), ['Markdown', 'User supplied']);
    assert.match(codex?.[4], /Returned context: 400 bytes · Baseline: 80 bytes/);
    assert.match(codex?.[4], /Input tokens: 120\nOutput tokens: 12/);
    assert.match(claude?.[4], /Input tokens: 60\nOutput tokens: Not reported/);
    assert.doesNotMatch(rows.flat().join(' '), /[a-f0-9]{32,}/);
    additionalMeasurements = { rows, passed: true };
  }
  for (const tab of ['Breakdown', 'Recording', 'Summary']) {
    const target = action(controls, tab);
    await browser.evaluate(target + '.click()');
    await browser.observed(target + '.getAttribute("aria-pressed")==="true"');
    prove(tab, 'Selected this view of the retained native Usage report');
    if (checks && tab === 'Breakdown' && Object.keys(report.report.clients ?? {}).length === 1 && Object.hasOwn(report.report.clients, 'unknown')) {
      const byClient = '[...document.querySelectorAll(".admin-usage table")].find(node => node.caption?.textContent==="Calls by client")';
      const cells = await browser.evaluate('[...(' + byClient + ').tBodies[0].rows[0].cells].map(cell=>cell.textContent.trim())');
      assert.deepEqual(cells, ['Unknown client', await decimal(report.report.clients.unknown),
        Math.round(Number(report.report.clients.unknown) / Number(report.report.calls) * 100) + '%']);
      for (const label of ['Client', 'Share']) prove(label, 'Matched the native client total and its share of recorded calls');
    }
    if (checks && tab === 'Breakdown' && Object.keys(report.report.operations ?? {}).length) {
      const table = '[...document.querySelectorAll(".admin-usage table")].find(node => node.caption?.textContent.startsWith("Calls by operation"))';
      await browser.observed(table);
      const rows = await browser.evaluate('[...(' + table + ').tBodies[0].rows].map(row=>[...row.cells].map(cell=>cell.textContent.trim()))');
      const labels = ['Operation', 'Calls', 'Succeeded', 'Empty', 'Failed', 'Not ready', 'Cancelled', 'Over capacity', 'Truncated', 'Average time', 'Returned'];
      const counts = ['calls', 'successful', 'empty', 'failed', 'not_ready', 'cancelled', 'capacity_limited', 'truncated'];
      assert.equal(rows.length, Object.keys(report.report.operations).length);
      for (const [operation, value] of Object.entries(report.report.operations)) {
        const cells = rows.find(row => row[0] === operation.replaceAll('_', ' '));
        assert.ok(cells, 'Missing native operation from Usage breakdown: ' + operation);
        const fields = await Promise.all(counts.map(name => value[name] == null ? '—' : decimal(value[name])));
        const average = Number(value.calls) > 0 && value.total_elapsed_us != null ? Number(value.total_elapsed_us) / Number(value.calls) / 1000 : undefined;
        assert.deepEqual(cells.slice(1), [...fields, average === undefined ? '—' : average.toFixed(average < 10 ? 1 : 0) + ' ms',
          Number(value.measured_responses) > 0 ? await size(value.returned_utf8_bytes) : '—']);
      }
      for (const label of labels) prove(label, 'The table matched each native operation and all its counters and measurements');
    }
    if (checks && tab === 'Recording') {
      const policy = (await waitFor('usage.document', after, row => row.input?.usage_document.read === 'policy')).envelope.result.document;
      for (const [key, value] of [
        ['Feedback', (await Promise.all([['useful_feedback', 'useful'], ['partly_useful_feedback', 'partly useful'],
          ['not_useful_feedback', 'not useful']].filter(([field]) => report.health?.[field] != null).map(async ([field, name]) =>
          (await decimal(report.health[field])) + ' ' + name))).join(', ') || 'Feedback counts unavailable'],
        ['Days on record', await decimal(report.health?.retained_days)],
        ['Lost in this service process', await decimal(report.process_dropped_observations)],
        ['Duplicate observations ignored', await decimal(report.health?.duplicate_observations)],
        ['Duplicate supplemental observations', await decimal(report.health?.supplemental_duplicate_observations)],
        ['Calls outside scope or window', await decimal(report.report.outside_scope_or_window)],
        ['Oldest recorded day', await date(report.health?.earliest_retained_unix_ms, false)],
        ['Newest recorded day', await date(report.health?.latest_retained_unix_ms, false)],
        ['History complete', report.health?.complete_history === true ? 'yes' : report.health?.complete_history === false ? 'no' : 'not available'],
        ['Usage database size', await size(report.health?.database_bytes)],
        ['Lost observations', report.health?.dropped_observations == null ? 'Unknown' : await decimal(report.health.dropped_observations)],
        ['Daily totals kept for', (await decimal(policy.aggregate_retention_days)) + ' days'],
        ['Diagnostic events kept for', (await decimal(policy.diagnostic_retention_hours)) + ' hours'],
        ['Size limit for this index', await size(policy.max_collection_bytes)],
        ['Size limit for its data folder', await size(policy.max_data_root_bytes)],
      ]) {
        assert.equal(await browser.evaluate(displayedFact(key)), value);
        prove(key, 'Matched the native recording health counter');
      }
    }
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
  prove('CSV report ready to export.', 'Matched the completed notice to the native export returned for the selected folder');
  const csvBytes = await waitForDownload(browser, download, output, 'airk-usage.csv');
  assert.equal(csvBytes, csv, 'The installed service report and downloaded CSV differ');
  if (checks) {
    await browser.evaluate("Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async value => { window.copiedUsage = value; } } })");
    await browser.evaluate(action(controls, 'Copy CSV') + '.click()');
    await browser.observed('typeof window.copiedUsage === "string"');
    assert.equal(await browser.evaluate('window.copiedUsage'), csv);
    for (const key of ['Copy CSV', 'Download CSV', 'Report format', 'Prepare export', 'Exports and index settings']) {
      prove(key, 'Rendered native CSV completion and matched both copied and downloaded bytes');
    }
    await select('Index settings', 'vector_status');
  }
  if (checks) {
    const reportDisclosure = '([...document.querySelectorAll(".admin-usage .airk-technical-details")].find(node => node.querySelector("pre")?.textContent.includes("\\\"observation\\\": \\\"Usage report\\\"")))';
    await browser.observed(reportDisclosure);
    await browser.evaluate(reportDisclosure + '.querySelector("summary").click()');
    const retained = await browser.evaluate('JSON.parse(' + reportDisclosure + '.querySelector("pre").textContent)');
    assert.deepEqual(retained.output.envelope.result.document, report);
    await browser.evaluate('delete window.copiedUsage');
    await browser.evaluate(action(reportDisclosure, 'Copy Markdown') + '.click()');
    await browser.observed('typeof window.copiedUsage === "string"');
    const markdown = await browser.evaluate('window.copiedUsage');
    const documents = [...markdown.matchAll(/`{3}json\n([\s\S]*?)\n`{3}/g)].map(match => JSON.parse(match[1]));
    assert.deepEqual(documents[0], retained.input);
    assert.deepEqual(documents[1].output.envelope, retained.output.envelope);
    assert.equal(await waitForDownload(browser, action(reportDisclosure, 'Export Markdown'), output, 'airk-usage.document.md'), markdown);
    await browser.evaluate(reportDisclosure + '.querySelector("summary").click()');
    for (const key of ['Copy Markdown', 'Export Markdown']) prove(key, 'Compared the copied and downloaded Markdown with the exact retained native Usage report');
  }
  const settings = action(controls, 'Read settings');
  await browser.observed(settings);
  const beforeSettings = observations.length;
  await browser.evaluate(settings + '.click()');
  const settingReply = await waitFor('usage.document', beforeSettings);
  assert.equal(settingReply.status, 200);
  assert.equal(settingReply.input.usage_document.read.settings.view, checks ? 'vector_status' : 'roots');
  const viewed = checks ? 'Meaning-based search for ' : 'Source folders for ';
  await browser.observed('[...' + controls + '.querySelectorAll("section[aria-label]")].some(node => node.getAttribute("aria-label").startsWith(' + JSON.stringify(viewed) + ') && node.querySelector("dl"))');
  const observed = await observeBrowserControls(browser);
  if (checks) {
    for (const key of ['Index settings', 'Read settings']) prove(key, 'Selected semantic search status and confirmed the same view in the native request');
    await browser.evaluate(action(controls, 'Recording') + '.click()');
    const help = '[...document.querySelectorAll(".admin-usage a")].find(node => node.textContent==="Open Help for usage reporting")';
    await browser.observed(help);
    await browser.evaluate(help + '.click()');
    await browser.observed('location.pathname.endsWith("/help") && document.querySelector(".help-screen")');
    prove('Open Help for usage reporting', 'Opened Browser Help from this live index’s recording policy');
  }
  return { case: 'named index report and CSV', additionalMeasurements, controls: observed };
}

async function quietUsage(browser, origin, { cli, fixture, control, binding }, checks) {
  assert.match(binding, /^[a-f0-9]{64}$/);
  const scope = ['--output', 'json', '--service-runtime-dir', control, '--service-project', binding];
  const execute = async args => {
    const result = await command(cli, [...scope, ...args], fixture, 5000);
    usageImportCommands.push({ command: [cli, ...scope, ...args], exit: result.code,
      elapsedMs: result.elapsed_ms, response: result.stdout, diagnostic: result.stderr });
    assert.equal(result.code, 0, 'Private usage command failed: ' + args.join(' ') + ' ' + result.stderr);
    return JSON.parse(result.stdout);
  };
  const apply = async args => {
    const accepted = await execute(args);
    let job = accepted.job;
    if (!job) return;
    const id = job.id;
    const deadline = AbortSignal.timeout(12000);
    while (job.state === 'pending' || job.state === 'running') {
      deadline.throwIfAborted();
      job = (await execute(['jobs', 'get', id])).job;
      assert.equal(job.id, id);
      assert.equal(job.project, binding);
    }
    assert.equal(job.state, 'succeeded');
  };
  for (const [args, status, label] of [
    [['usage', 'clear'], 'empty', 'Recording is on, but no calls were recorded in this window.'],
    [['usage', 'configure', '--mode', 'disabled'], 'disabled', 'Recording is off for this index, so there is nothing new to report.'],
  ]) {
    await apply(args);
    await browser.call('Page.navigate', { url: origin + adminRoot + 'usage' });
    const picker = 'document.querySelector(".admin-usage select")';
    await browser.observed(picker + '?.options.length > 1');
    await browser.evaluate('(() => {const select=' + picker + '; select.value=' + JSON.stringify(binding) + '; select.dispatchEvent(new Event("change", { bubbles:true }));})()');
    const show = action('document.querySelector(".admin-usage")', 'Show usage');
    await browser.observed(show);
    const start = observations.length;
    await browser.evaluate(show + '.click()');
    const reply = await waitFor('usage.document', start, row => row.input?.usage_document?.read?.report?.format === 'json');
    const report = successful(reply, 'usage_document').document;
    assert.equal(report.status, status);
    assert.equal(report.report.calls, 0);
    await browser.observed('document.querySelector(".admin-usage")?.innerText.includes(' + JSON.stringify(label) + ')');
    checks.push({ scope: 'Usage', label, witness: 'Matched the explicit native ' + status + ' report and its zero observed calls' });
  }
}

const workbenchRail = name =>
  '[...document.querySelectorAll(\'nav[aria-label="Workbench pages"] a\')].find(node => node.querySelector(".wk-nav-label")?.textContent.trim() === ' + JSON.stringify(name) + ')';

async function workbenchSearch(browser, project) {
  const path = '/admin/spaces/' + project + '/workbench/search';
  await browser.call('Page.navigate', { url: new URL(adminRoot + 'search', await browser.evaluate('location.origin')).href });
  const target = `document.querySelector(${JSON.stringify('main a[href="' + path + '"]')})`;
  await browser.observed(target);
  assert.ok((await browser.evaluate(target + '.innerText')).trim(), 'The named Workbench link needs visible text');
  const beforeProject = observations.length;
  await browser.evaluate(target + '.click()');
  await browser.observed(`location.pathname===${JSON.stringify(path)} && !!document.querySelector('form[role=search] input[type=search]')`);
  const described = await waitFor('project.describe', beforeProject);
  assert.equal(described.envelope.result.project_id, project);
  await browser.evaluate(`(() => {
    const kind = document.querySelector('select[data-help-action="search-type"]');
    kind.value = 'passages';
    kind.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  await browser.evaluate('document.querySelector(\'form[role=search] input[type=search]\').focus()');
  await browser.call('Input.insertText', { text: 'wb_probe' });
  const beforeSearch = observations.length;
  await browser.evaluate('document.querySelector(\'form[role=search]\').requestSubmit()');
  const search = await waitFor('search.call', beforeSearch, row => row.input?.method?.tools_call?.tool === 'airk_search');
  const packet = body(search.envelope.result.result);
  assert.ok(packet.ranking.length, 'Native search did not return a fixture passage');
  const rootPublication = packet.publication_vector.members.find(member => member.publication?.generation != null)?.publication;
  assert.ok(rootPublication, 'Native search did not identify an indexed version');
  const summaries = 'document.querySelector("main section.wk-task > details")';
  await browser.observed(summaries);
  await browser.evaluate('if (!' + summaries + '.open) ' + summaries + '.querySelector("summary").click()');
  await browser.observed(summaries + `?.innerText.includes(${JSON.stringify('Indexed version ' + rootPublication.generation)})`);
  const result = 'document.querySelector(\'ul[aria-label="Search results"]\')';
  await browser.observed(result + '?.innerText.includes("api/probe.rs")');
  const cite = result + '.querySelector("[data-help-action=open-citation]")';
  await browser.observed(cite);
  const beforeCitation = observations.length;
  await browser.evaluate(cite + '.click()');
  const read = await waitFor('search.call', beforeCitation, row => row.input?.method?.tools_call?.tool === 'airk_read_file');
  assert.equal(read.envelope.ok, true);
  await browser.observed(result + '?.querySelector(".passage")?.innerText.includes("wb_probe")');
  return observeBrowserControls(browser);
}

async function workbenchEvidence(browser, origin, project, statuses, toolsEnabled = false, checks) {
  const rail = workbenchRail;
  await browser.call('Page.navigate', { url: origin + adminRoot + 'search#review/changes' });
  const bookmark = '/admin/spaces/' + project + '/workbench/search#review/changes';
  const expectedRoute = '/admin/spaces/' + project + '/workbench/activity#review/changes';
  const link = 'document.querySelector(' + JSON.stringify('main a[href="' + bookmark + '"]') + ')';
  await browser.observed(link);
  const beforeProject = observations.length;
  await browser.evaluate(link + '.click()');
  const panel = 'document.querySelector(".wk-main .project-impact")';
  await browser.observed(rail('Activity') + '?.getAttribute("aria-current")==="page" && ' + panel);
  assert.equal(await browser.evaluate('location.pathname+location.hash'), expectedRoute);
  assert.equal(await browser.evaluate(rail('Search') + '.getAttribute("aria-current")'), null);
  const describe = await waitFor('project.describe', beforeProject);
  assert.equal(describe.envelope.result.project_id, project);
  if (checks) {
    const impact = action('document.querySelector("main")', 'Impact and agent facts');
    const runActivity = action('document.querySelector("main")', 'Run activity');
    await browser.observed(impact + '?.getAttribute("aria-pressed")==="true"');
    await browser.evaluate(runActivity + '.click()');
    await browser.observed(impact + '?.getAttribute("aria-pressed")==="false" && ' + runActivity + '?.getAttribute("aria-pressed")==="true"');
    await browser.evaluate(impact + '.click()');
    await browser.observed(impact + '?.getAttribute("aria-pressed")==="true" && ' + panel);
    checks.push({ scope: 'Workbench shell', label: 'Impact and agent facts', witness: 'Switched between the project’s run activity and impact tools' });
  }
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
  const fixtureFolder = async () => {
    const field = formField('Folder', 'select');
    const option = field + ' && [...(' + field + ').options].find(option => option.text === "combined2")';
    await browser.observed(option);
    const id = await browser.evaluate('(' + option + ').value');
    await choice('Folder', id);
    return id;
  };
  const path = 'api/probe.rs';
  const cases = [
    ['changes', 'review_changes', 'Review changes', { view: 'changes', input: { format: 'paths', text: path, change: 'modified' } }],
    ['impact', 'review_changes', 'Read impact', { view: 'impact', input: { format: 'paths', text: path, change: 'modified' } }],
    ['tests', 'review_changes', 'Review changes', { view: 'tests', input: { format: 'paths', text: path, change: 'modified' } }],
    ['related', 'airk_related_code', 'Find evidence', { target: 'wb_probe', purpose: 'trace' }],
    ['map', 'airk_session_map', 'Find evidence', { focus: 'components' }],
    ['covering', 'airk_covering_tests', 'Find evidence', { path, symbol: 'wb_probe' }],
  ];
  for (const [mode, tool, submit, initial] of cases.filter(([, tool]) => !toolsEnabled || tool !== 'review_changes')) {
    const expected = structuredClone(initial);
    const disabled = !toolsEnabled && tool !== 'review_changes';
    const key = disabled ? mode + '-disabled' : mode;
    try {
      const modeField = formField('Task', 'select');
      await browser.observed(modeField);
      if (await browser.evaluate(modeField + '.value') !== mode) await choice('Task', mode);
      const selected = await fixtureFolder();
      if (tool === 'review_changes') {
        if (checks) expected.input.text += '\napi/missing-review-file.rs';
        await choice('Input format', 'paths');
        await choice('Change kind', 'modified');
        await input('Review pasted changes', 'textarea', expected.input.text);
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
        await browser.observed(panel + '?.innerText.includes("In the VS Code Command Palette, open AIRK Management. Choose Agents, then Agent policy settings.")');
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
      let attached = false;
      if (checks) {
        if (mode === 'covering' && response.links?.length) {
          const table = panel + '.querySelector(\'[aria-label="Test files"] tbody\')';
          await browser.observed(table + '?.rows.length === ' + response.links.length);
          const shown = await browser.evaluate('[...(' + table + ').rows].map(row => [...row.cells].slice(0, 3).map(cell => cell.innerText))');
          assert.deepEqual(shown, response.links.map(link => [link.path, link.path,
            [link.uses?.length ? 'uses ' + link.uses.join(', ') : '', link.tests?.length ? 'tests ' + link.tests.join(', ') : ''].filter(Boolean).join(' · ')]));
          for (const label of ['Result', 'Location', 'Why it appears']) checks.push({ scope: 'Evidence task covering', label,
            witness: 'Matched the native covering test paths and each supplied call and test name' });
        }
        const partial = mode === 'related' ? response.more > 0 || response.dropped > 0 || response.limit_reached || response.locations?.some(row => row.live === 'unchecked')
          : mode === 'map' ? response.cuts?.length > 0 : mode === 'covering' ? response.examination_truncated || response.more_links > 0 : false;
        if (partial) {
          const label = 'Some evidence was omitted or could not be checked. See Details for the limits of this result.';
          await browser.observed(panel + '?.innerText.includes(' + JSON.stringify(label) + ')');
          checks.push({ scope: 'Evidence task ' + mode, label, witness: 'Matched the visible coverage warning to the native narrowed evidence' });
        }
        if (mode === 'related') {
          const table = panel + '.querySelector(\'[aria-label="Call path, in order"] tbody\')';
          await browser.observed(table + '?.rows.length === ' + response.locations.length);
          const shown = await browser.evaluate('[...(' + table + ').rows].map(row => [...row.cells].slice(0, 3).map(cell => cell.innerText))');
          assert.deepEqual(shown, response.locations.map(item => {
            const range = item.range && (item.range.start === item.range.end ? String(item.range.start) : item.range.start + '–' + item.range.end);
            return [item.name ?? item.path, item.path + (range ? ':' + range : ''), item.why ?? ''];
          }));
          for (const label of ['Result', 'Location', 'Why it appears']) checks.push({ scope: 'Evidence task related', label,
            witness: 'Matched every displayed name, source line and explanation with the scoped Related code response' });
        }
        const add = action(panel, 'Add current result to context');
        if (await browser.evaluate('Boolean(' + add + ')')) {
          await browser.evaluate(add + '.click()');
          await browser.observed(panel + '?.innerText.includes("Added to context.")');
          attached = true;
          checks.push({ scope: 'Evidence task ' + key, label: 'Add current result to context',
            witness: 'Attached the current matched native evidence rather than a previous result' });
        }
        if (tool === 'review_changes') {
          const shown = await browser.evaluate(`[...${panel}.querySelectorAll('table[aria-label="Changed files"] tbody tr')].map(row => [...row.cells].slice(0, 3).map(cell => cell.innerText))`);
          const missing = 'api/missing-review-file.rs';
          const missingRead = response.files.find(file => file.path === missing)?.reads[0].response;
          assert.equal(missingRead.isError, false);
          assert.equal(missingRead.structuredContent.read.status, 'unknown');
          assert.deepEqual(shown, response.files.map(file => [file.path, 'Modified', file.test_candidate === true ? 'Test candidate · Not run'
            : file.path === missing || file.reads.some(read => read.response.isError === true) ? 'Some checks unavailable' : 'Indexed evidence read']));
          for (const label of ['File', 'Change', 'Observation']) checks.push({ scope: 'Evidence task ' + key, label,
            witness: 'Matched each changed path, supplied change and actual disposition to the native review' });
          {
            const warning = await browser.evaluate(panel + '?.querySelector("[role=alert]")?.innerText');
            const toolOff = response.files.some(file => file.reads.some(read =>
              read.response.isError && read.response.structuredContent?.error?.code === 'tool_disabled'));
            assert.equal(warning, 'Some files could not be read in combined2. ' + (toolOff
              ? 'Impact checks are off for combined2. In the VS Code Command Palette, open AIRK Management. Choose Agents, then Agent policy settings.'
              : 'Check the paths, then read them again.'));
            checks.push({ scope: 'Evidence task ' + key, label: 'Part of the review could not be read',
              witness: 'The native receipt reported the submitted path unavailable, and the page showed the named coverage warning' });
          }
          if (mode === 'changes') {
            await browser.evaluate(details + '.querySelector("summary").click()');
            const exporter = details + '.querySelector(".wb-export")';
            await browser.evaluate(exporter + '.querySelector("summary").click()');
            await browser.observed(exporter + '?.open');
            const beforeExport = observations.length;
            await browser.evaluate(action(exporter, 'Select rows') + '.click()');
            const exported = await waitFor('workbench.result.export', beforeExport);
            assert.equal(exported.status, 200);
            assert.equal(exported.envelope.ok, true);
            assert.deepEqual(exported.input.pages[0].response, reading.envelope.result);
            const exportedRows = JSON.parse(exported.envelope.result.document).pages.flatMap(page => page.rows);
            await browser.observed(exporter + '?.querySelectorAll("fieldset input[type=checkbox]").length === ' + exportedRows.length);
            assert.deepEqual(await browser.evaluate('[...(' + exporter + ').querySelectorAll("fieldset input[type=checkbox]")].map(input => input.labels[0].innerText.trim())'),
              exportedRows.map(row => row.label));
            checks.push({ scope: 'Evidence task ' + key, label: 'Export evidence', witness: 'Opened export, requested the full public page and matched every returned selection row' });
            await browser.evaluate(details + '.querySelector("summary").click()');
          }
        }
      }
      statuses[key] = { passed: true, operation: tool, attached, controls: await observeBrowserControls(browser) };
    } catch (error) {
      statuses[key] = { passed: false, operation: tool, error: withoutEntry(error.message),
        controls: await observeBrowserControls(browser).catch(() => undefined) };
    }
  }
  if (checks && toolsEnabled) {
    try {
      await choice('Task', 'related');
      const selected = await fixtureFolder();
      await choice('Purpose', 'trace');
      await input('Symbol', 'input', '');
      await input('Indexed path', 'input', path);
      await input('Line', 'input', '2');
      const detail = panel + '.querySelector("fieldset input[type=checkbox]")';
      assert.equal(await browser.evaluate(detail + '.checked'), false);
      await browser.evaluate(detail + '.click()');
      const submit = action(panel, 'Find evidence');
      const start = observations.length;
      await browser.evaluate(submit + '.click()');
      const read = await waitFor('search.call', start, row => row.input?.method?.tools_call?.tool === 'airk_related_code');
      assert.deepEqual(read.input.method.tools_call.arguments, { target: path + ':2', purpose: 'trace', detail: true });
      assert.deepEqual(read.input.selection.index_ids, [selected]);
      for (const label of ['Line', 'Include detail']) checks.push({ scope: 'Evidence task related', label,
        witness: 'The live scoped Related code request retained the selected line and detail option' });
      await input('Indexed path', 'input', '');
      await input('Line', 'input', '');
      await input('Described change', 'input', 'Adjust wb_probe for the next local build');
      await choice('Purpose', 'change');
      const described = observations.length;
      await browser.evaluate(submit + '.click()');
      const reply = await waitFor('search.call', described, row => row.input?.method?.tools_call?.tool === 'airk_related_code');
      assert.deepEqual(reply.input.method.tools_call.arguments, { change: 'Adjust wb_probe for the next local build', purpose: 'change', detail: true });
      assert.equal(reply.envelope.ok, true);
      checks.push({ scope: 'Evidence task related', label: 'Described change', witness: 'The service received the exact described change without a conflicting target' });
    } catch (error) {
      statuses['related-controls'] = { passed: false, operation: 'airk_related_code', error: withoutEntry(error.message) };
    }
  }
  await browser.observed(rail('Search'));
  await browser.evaluate(rail('Search') + '.click()');
  await browser.observed(rail('Search') + '?.getAttribute("aria-current")==="page" && !!document.querySelector(\'form[role=search] input[type=search]\')');
}

async function reconnectSession(browser, origin, checks) {
  const gate = 'document.querySelector(".admin-session-gate")';
  const healthPath = origin + '/admin/api/v1/call/service.health';
  await browser.call('Network.emulateNetworkConditionsByRule', {
    offline: false, matchedNetworkConditions: [{ urlPattern: healthPath, latency: 7000, downloadThroughput: -1, uploadThroughput: -1 }],
  });
  try {
    await browser.call('Page.navigate', { url: origin + adminRoot + 'overview' });
    await browser.observed(gate + '?.innerText.includes("Opening AIRK Management") && document.querySelector("#console-navigation")');
    checks.push({ scope: 'Session gates', label: 'Checking the local service and session.', witness: 'Observed the opening notice with the live service health transport delayed' });
    await browser.observed(gate + '?.innerText.includes("Cannot reach AIRK Service")');
    const help = action(gate, 'Read offline Help');
    await browser.evaluate(help + '.click()');
    await browser.observed('document.querySelector(".help-screen") && document.querySelector("#console-navigation")');
    checks.push({ scope: 'Unreachable session', label: 'Read offline Help', witness: 'Opened the installed guides while the service health transport was unavailable' });
    const back = action('document.querySelector(".help-rail")', 'Management');
    await browser.observed(back);
    await browser.evaluate(back + '.click()');
    await browser.observed(gate + '?.innerText.includes("Cannot reach AIRK Service")');
  } finally {
    await browser.call('Network.emulateNetworkConditionsByRule', { offline: false, matchedNetworkConditions: [] });
  }
  const before = observations.length;
  await browser.evaluate(action(gate, 'Check again') + '.click()');
  await waitFor('service.health', before, row => row.envelope.ok);
  await browser.observed('document.querySelector(".admin-overview")');
  checks.push({ scope: 'Unreachable session', label: 'Check again', witness: 'Restored the transport and retried, then matched live health and the Overview landing' });
  const init = await browser.call('Page.addScriptToEvaluateOnNewDocument', {
    source: 'if (location.hash === "#fixture-recovery") history.replaceState = () => { throw Error("Browser startup fixture"); };',
  });
  try {
    await browser.call('Page.navigate', { url: origin + adminRoot + 'help' });
    await browser.observed('document.querySelector(".help-screen")');
    await browser.call('Page.navigate', { url: origin + adminRoot + 'overview#fixture-recovery' });
    await browser.observed(gate + '?.innerText.includes("Could not open this page")');
    const beforeRetry = observations.length;
    await browser.evaluate(action(gate, 'Check again') + '.click()');
    await waitFor('service.health', beforeRetry, row => row.envelope.ok);
    await browser.observed('document.querySelector(".admin-overview")');
    checks.push({ scope: 'Startup failure', label: 'Check again', witness: 'Triggered the renderer’s browser-startup failure, then retried successfully using the original live service' });
  } finally {
    await browser.call('Page.removeScriptToEvaluateOnNewDocument', { identifier: init.identifier });
  }
}

async function emptyIndexJourney(browser, origin, { cli, fixture, control }, checks) {
  const seen = observations.findLast(row => row.operation === 'catalog.page' && row.input?.catalog_page?.request?.kind === 'indexes');
  const page = seen?.envelope?.result?.page;
  assert.ok(page?.items?.length && !page.continuation, 'Retirement needs a complete private catalog page');
  const scratch = await realpath(tmpdir());
  assert.ok(within(scratch, await realpath(fixture)));
  const entries = page.items.filter(row => row.kind === 'index' && row.value.tombstone === false);
  assert.ok(entries.length);
  for (const { value: entry } of entries) {
    assert.match(entry.id, /^idx_[a-f0-9]{32}$/);
    assert.match(entry.name, /^combined[0-9]+$/);
    assert.ok(within(scratch, await realpath(entry.backing.root)));
    assert.ok(within(scratch, await realpath(entry.backing.data_root)));
  }
  for (const { value: entry } of entries) {
    const args = ['--output', 'json', '--service-runtime-dir', control, 'library', 'retire', '--index', entry.id, '--yes', '--confirm', entry.name];
    const reply = await command(cli, args, fixture);
    settingsCommands.push({ command: [cli, ...args], exit: reply.code, elapsedMs: reply.elapsed_ms });
    assert.equal(reply.code, 0, 'The private native owner refused retirement for ' + entry.name);
  }
  const before = observations.length;
  await browser.call('Page.navigate', { url: origin + adminRoot + 'overview' });
  const listed = successful(await waitFor('indexes.list', before), 'projects');
  assert.deepEqual(listed.page.projects, []);
  const target = action(area('Indexes'), 'Indexes and sources');
  await browser.observed(target + ' && (' + area('Indexes') + ').innerText.includes("No registered indexes")');
  await browser.evaluate(target + '.click()');
  // The list keeps retired indexes, so it does not become empty.
  await browser.observed(`(() => {
    const states = [...document.querySelectorAll('main table[aria-label="Indexes"] [data-index-id]')];
    return location.pathname.endsWith('/index-library') && states.length === ${entries.length} && states.every(state => state.textContent === 'Retired');
  })()`);
  checks.push({ scope: 'Overview', label: 'Indexes and sources', witness: 'Confirmed the empty Overview after retiring every private fixture index and opened the retained retired rows' });
}

async function expiredSession(browser, origin, checks) {
  await browser.call('Page.navigate', { url: origin + adminRoot + 'overview' });
  const service = area('Local service');
  const refresh = action(area('Indexes'), 'Refresh');
  await browser.observed(refresh + ' && !(' + refresh + ').disabled && (' + service + ').innerText.includes("The service is running")');
  const before = observations.length;
  const { cookies } = await browser.call('Network.getCookies', { urls: [origin + '/admin/'] });
  assert.ok(cookies.length, 'The private fixture browser has no admitted cookie');
  for (const { name, domain, path } of cookies) {
    assert.equal(domain, '127.0.0.1');
    await browser.call('Network.deleteCookies', { name, domain, path });
  }
  // The first authenticated request may be Overview's concurrent progress read.
  await browser.evaluate(refresh + '.click()');
  await waitFor(undefined, before, row => row.status === 401 && row.envelope.error?.code === 'admin_session_invalid');
  const notice = 'document.querySelector(".admin-session-gate")';
  await browser.observed(notice + '?.innerText.includes("Your session expired")');
  const openHelp = action(notice, 'Read offline Help');
  await browser.evaluate(openHelp + '.click()');
  await browser.observed('document.querySelector(".help-screen") && document.querySelector("#console-navigation [aria-current=page]")?.getAttribute("aria-label")==="Help"');
  if (checks) {
    const localSearch = 'document.querySelector("input[aria-label=\\"Search installed guides\\"]")';
    await browser.observed(localSearch);
    await browser.evaluate('(() => {const input=' + localSearch + '; input.value="index"; input.dispatchEvent(new Event("input", { bubbles:true }));})()');
    await browser.observed('document.querySelector(".help-body button[data-guide]")');
    checks.push({ scope: 'Offline Help', label: 'Search installed guides', witness: 'Search opened named installed-guide results after actual native authentication loss' });
    const home = action('document.querySelector(".help-rail")', 'Help home');
    for (const label of [
      'Agent connections', 'Jobs and recovery', 'Saved records and access',
      'Create your first index Make a folder searchable.', 'Find a passage Search files and check a source.',
      'Connect an agent Choose which files it can read.', 'AIRK cannot connect to the service',
      'A folder is missing from search', 'An indexing job stopped', 'An index needs rebuilding', 'My agent cannot read a folder',
    ]) {
      await browser.evaluate(home + '.click()');
      const query = '[...document.querySelectorAll(".help-body button")].find(button => button.getClientRects().length && button.innerText.replace(/\\s+/g," ").trim()===' + JSON.stringify(label) + ')';
      await browser.observed(query);
      await browser.evaluate(query + '.click()');
      await browser.observed('document.querySelector(".help-article h1")?.textContent.trim().length');
      checks.push({ scope: 'Offline Help', label, witness: 'Opened the selected installed guide after actual session expiry' });
    }
    await browser.evaluate(home + '.click()');
    const all = '[...document.querySelectorAll(".help-body summary")].find(summary => summary.innerText === "All guides")';
    await browser.observed(all);
    await browser.evaluate(all + '.click()');
    await browser.observed(all + '?.parentElement.open && ' + all + '?.parentElement.querySelector("button")');
    checks.push({ scope: 'Offline Help', label: 'All guides', witness: 'Expanded the installed guide list after native authentication loss' });
    for (const region of ['.help-rail', '.help-body']) {
      for (const label of ['Indexes and sources', 'Search and evidence', 'Agent connections']) {
        await browser.evaluate(home + '.click()');
        await browser.observed(action('document.querySelector(' + JSON.stringify(region) + ')', label));
        await browser.evaluate(action('document.querySelector(' + JSON.stringify(region) + ')', label) + '.click()');
        await browser.observed('document.querySelector(".help-article h1")?.textContent.trim().length');
        checks.push({ scope: 'Offline Help', label, witness: 'Read the selected installed article in the actual expired session' });
      }
    }
  }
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

async function auditCoverageFixture(root, workspace) {
  const sid = process.env.AIRK_UI_REVIEW_EXPECTED_SID;
  assert.match(sid ?? '', /^S-1-5-21-(?:\d+-){3}\d+$/);
  const source = "$ErrorActionPreference='Stop'; . ./scripts/dev/assert-human-execution.ps1; " +
    "$sid=$args[0]; $scratch=$args[1]; $root=$args[2]; $workspace=$args[3]; " +
    "$null=Assert-AirkHumanExecution -ExpectedSid $sid; " +
    "if(!$workspace){$null=Assert-AirkOutputParent -Path (Join-Path $root 'fictional-coverage') -Root $scratch -ExpectedSid $sid; exit}; " +
    "$null=Assert-AirkCreatedOutput -Path $workspace -Root $scratch -ExpectedSid $sid; " +
    "foreach($entry in (Get-ChildItem -LiteralPath $workspace -Recurse -Force)){ " +
    "if($entry.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Unexpected link in coverage fixture'}; " +
    "if((Get-Acl -LiteralPath $entry.FullName).GetOwner([Security.Principal.SecurityIdentifier]).Value -ne $sid){throw 'Coverage fixture output has a foreign owner'} }";
  const args = ['-NoLogo', '-NoProfile', '-NonInteractive', '-CommandWithArgs', source, sid, await realpath(tmpdir()), root, workspace ?? ''];
  const checked = await command('pwsh', args, fileURLToPath(new URL('../../', import.meta.url)), 20000);
  assert.equal(checked.code, 0, 'The isolated coverage source failed its identity or output audit: ' + checked.stderr);
}

async function seedCoverageFixture({ cli, fixture, control, folder, binding }) {
  const root = await realpath(folder);
  assert.ok(within(await realpath(tmpdir()), root), 'Refuse to extend a folder outside the private fixture');
  assert.match(binding, /^[a-f0-9]{64}$/);
  await auditCoverageFixture(root);
  const workspace = await mkdtemp(join(root, 'fictional-coverage-'));
  const target = basename(workspace);
  const data = [...Array(18)].flatMap((_, index) => [
    [join(workspace, 'tests', 'probe_' + index + '.rs'), '#[test]\nfn verifies_probe_' + index + '() { assert_eq!(fictional::wb_probe(), 20); }\n'],
    [join(workspace, 'component_reporting_area_' + index, 'mod.rs'), 'pub fn report_' + index + '() -> usize { ' + index + ' }\n'],
  ]);
  for (const [path, bytes] of data) {
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, bytes, { flag: 'wx' });
  }
  await auditCoverageFixture(root, workspace);
  const base = ['--output', 'json', '--service-runtime-dir', control];
  const show = await command(cli, [...base, 'settings', 'show'], fixture);
  assert.equal(show.code, 0);
  const changes = [['tools.liveCheck', 'off'], ['map.budget.under500', 100], ['covering.maxExamined', 10]];
  const input = { expected_revision: JSON.parse(show.stdout).revision, changes: changes.map(([key, value]) => ({ key, value })) };
  const child = spawn(cli, [...base, 'settings', 'apply'], { cwd: fixture, windowsHide: true, signal: AbortSignal.timeout(10000), stdio: ['pipe', 'pipe', 'pipe'] });
  const chunks = [];
  child.stdout.on('data', chunk => chunks.push(chunk));
  child.stderr.resume();
  const closed = once(child, 'close');
  child.stdin.end(JSON.stringify(input));
  assert.equal((await closed)[0], 0, 'The isolated native settings owner refused bounded test settings');
  const settings = JSON.parse(Buffer.concat(chunks));
  for (const [key, value] of changes) assert.equal(settings.entries.find(entry => entry.key === key)?.value, value);
  settingsCommands.push({ command: [cli, ...base, 'settings', 'apply'], input, exit: 0 });
  const scope = [...base, '--service-project', binding];
  const queued = await command(cli, [...scope, 'index'], fixture);
  assert.equal(queued.code, 0, 'Could not queue the private fixture scan: ' + queued.stderr);
  let job = JSON.parse(queued.stdout).job;
  const id = job.id;
  const deadline = AbortSignal.timeout(18000);
  const get = [...scope, 'jobs', 'get', id];
  while (job.state === 'pending' || job.state === 'running') {
    deadline.throwIfAborted();
    const polled = await command(cli, get, fixture, 3000);
    assert.equal(polled.code, 0);
    job = JSON.parse(polled.stdout).job;
    assert.equal(job.id, id);
    assert.equal(job.project, binding);
  }
  assert.equal(job.state, 'succeeded');
  settingsCommands.push({ command: [cli, ...scope, 'index'], exit: 0, job: id, source: target });
}

async function recordedActivity(browser, { client, control, folder, project, ownerSha256, checks }) {
  const args = ['--exact', 'workbench::host::tests::scope_owner_subprocess', '--ignored', '--nocapture'];
  const owner = spawn(client, args, {
    cwd: folder, windowsHide: true, stdio: ['ignore', 'ignore', 'pipe'],
    env: { ...process.env, AIRK_TEST_SCOPE_BROWSER_CONTROL: control,
      AIRK_TEST_SCOPE_BROWSER_PROJECT: project, AIRK_TEST_SCOPE_BROWSER_FOLDER: folder,
      AIRK_TEST_UI_PARITY_PERMISSIONS: '1', AIRK_TEST_SCOPE_RECORD_ACTIVITY: '1',
      TEMP: dirname(control), TMP: dirname(control) },
  });
  const closed = once(owner, 'close');
  const diagnostics = createInterface({ input: owner.stderr });
  const element = selector => 'document.querySelector(' + JSON.stringify(selector) + ')';
  const button = label => action('document', label);
  const rail = workbenchRail;
  const act = async selector => {
    await browser.observed(selector + ' && !(' + selector + ').disabled');
    await browser.evaluate(selector + '.click()');
  };
  const choose = (selector, value) => browser.evaluate(`(() => {
    const input = ${selector};
    input.value = ${value};
    input.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  try {
    const until = AbortSignal.timeout(10000);
    for (;;) {
      const [line] = await Promise.race([once(diagnostics, 'line', { signal: until }), closed.then(() => [])]);
      assert.ok(line, 'The isolated recorder exited before registration');
      if (line === 'scope-browser-helper-ready') break;
    }

    const collapsed = element('.chat-closed button');
    if (await browser.evaluate('Boolean(' + collapsed + ')')) await act(collapsed);
    const beforeClients = observations.length;
    await act(element('[data-help-action=check-helper]'));
    const capabilities = successful(await waitFor('workbench.capabilities', beforeClients), 'capabilities');
    const recipient = capabilities.clients.find(candidate => candidate.adapter_id === 'claude');
    assert.equal(recipient?.executable, client, 'The selected client must be the verified fixture companion');
    assert.equal(recipient?.destination, 'local deterministic fixture');
    const picker = element('select[data-help-action=client]');
    await browser.observed(`${picker}?.querySelector('option[value=claude]')`);
    await choose(picker, JSON.stringify('claude'));
    const edit = element('[data-help-action=permission-level]');
    await browser.observed(edit);
    await choose(edit, JSON.stringify('ask_before_editing'));
    const directory = element('[data-help-action=working-folder]');
    await browser.observed(`[...(${directory}?.options ?? [])].some(option => Boolean(option.value))`);
    await choose(directory, `[...${directory}.options].find(option => Boolean(option.value)).value`);
    const message = element('textarea[data-help-action=message]');
    await browser.evaluate(`(() => {
      const field = ${message};
      field.focus();
      field.value = 'Check the isolated fixture.';
      field.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    assert.equal(await browser.evaluate(message + '.value'), 'Check the isolated fixture.');
    const beforePrepare = observations.length;
    await act(element('[data-help-action=prepare-turn]'));
    if (checks) {
      const preview = (await waitFor('workbench.prepare_turn', beforePrepare, row => row.envelope.ok)).envelope.result;
      assert.equal(await realpath(preview.binding.working_directory), await realpath(folder));
      assert.equal(await realpath(preview.binding.intended_write_folder), await realpath(folder));
      await browser.observed('document.querySelector(".wk-agent dl.reviewed")?.innerText.includes("Working folder")');
      const browse = element('[data-help-action=browse-files]');
      if (await browser.evaluate(browse + '?.getAttribute("aria-expanded") === "false"')) await act(browse);
      const tree = 'document.querySelector(".wk-project-tree")';
      const summary = tree + '?.querySelector("details.wk-tree-node > summary")';
      await browser.observed(summary);
      assert.equal(await browser.evaluate('(() => {const summary=' + summary + '; const node=summary.parentElement; const before=node.open; summary.click(); return node.open!==before;})()'), true);
      checks.push({ scope: 'Export folder tree', label: 'Intended folder', witness: 'Checked the exact native work and intended-write folder, then toggled its named tree section' });
    }
    await act(element('[data-help-action=send-turn]'));
    const turn = element('[aria-label="Current turn"]');
    await browser.observed(turn + '?.innerText.includes("fixture cwd verified")');
    const stop = element('[data-help-action=stop-turn]');
    await act(stop);
    await browser.observed('!(' + stop + ') || (' + stop + ').disabled');

    await act(rail('Activity'));
    await browser.observed(rail('Activity') + '?.getAttribute("aria-current") === "page"');
    assert.equal(await browser.evaluate('location.pathname'), '/admin/spaces/' + project + '/workbench/activity');
    const index = element('[aria-label="Run activity"] select');
    const option = index + ' && [...(' + index + ').options].find(option => option.text === "combined2")';
    await browser.observed(option);
    const selected = await browser.evaluate('(' + option + ').value');
    await choose(index, JSON.stringify(selected));
    const check = button('Find recorded sessions');
    await browser.observed(check + ' && !(' + check + ').disabled');
    const beforeList = observations.length;
    await act(check);
    const read = (tool, after, extra = () => true) => waitFor('search.call', after,
      row => row.input?.method?.tools_call?.tool === tool && extra(row));
    const list = await read('workbench_trail_sessions', beforeList);
    assert.equal(list.envelope.ok, true);
    const saved = body(list.envelope.result.result);
    assert.equal(saved.index_id, selected);
    assert.deepEqual(list.input.selection.project_ids, [project]);
    assert.equal(saved.sessions.length, 1, 'One deterministic turn should record one visible session');
    const session = saved.sessions[0];
    const sessionButton = element('table[aria-label="Recorded sessions"] button');
    await browser.observed(sessionButton + '?.textContent === "Session 1"');
    const beforeLoad = observations.length;
    await act(sessionButton);
    await browser.observed(sessionButton + '?.getAttribute("aria-pressed") === "true"');
    const activity = await read('trail_query', beforeLoad, row => row.input.method.tools_call.arguments.limit !== 1);
    assert.equal(activity.envelope.ok, true);
    assert.equal(activity.input.method.tools_call.arguments.session, session);
    assert.equal(activity.input.method.tools_call.arguments.recording_index, selected);
    assert.deepEqual(activity.input.selection.index_ids, [selected]);
    assert.deepEqual(activity.input.selection.project_ids, [project]);
    const page = body(activity.envelope.result.result).result;
    assert.equal(page.status, 'found');
    assert.equal(page.session_id, session);
    const table = element('table[aria-label="Activity events"]');
    await browser.observed(table + '?.tBodies[0]?.rows.length === ' + page.events.length);
    const displayed = await browser.evaluate(`[...${table}.tBodies[0].rows]
      .map(row => [...row.cells].map(cell => cell.innerText))`);
    const kinds = page.events.map(item => item.row.event.kind);
    const primary = ['command_launch', 'agent_statement', 'command_exit'];
    assert.deepEqual(kinds.filter(kind => primary.includes(kind)), primary);
    assert.deepEqual(displayed.map(cells => Number(cells[1].split(' · ')[0])),
      page.events.map(item => item.row.sequence));
    const launch = kinds.indexOf('command_launch');
    const statement = kinds.indexOf('agent_statement');
    assert.equal(displayed[launch][2], page.events[launch].row.event.command_text ?? 'Command text unavailable');
    assert.equal(displayed[statement][2], page.events[statement].row.event.statement_text ?? 'Statement text unavailable');
    assert.equal(displayed[launch][3], 'Outcome not recorded.');
    assert.equal(displayed[statement][3], 'Outcome not recorded.');
    assert.doesNotMatch(displayed.flat().join(' '), /\\b(?:idx_|prj_)[a-f0-9]{16,}\\b/);
    const more = button('Load more activity');
    assert.equal(await browser.evaluate('Boolean(' + more + ')'), Boolean(page.next_cursor));
    if (page.next_cursor) {
      const beforeMore = observations.length;
      await act(more);
      const continuation = await read('trail_query', beforeMore);
      assert.equal(continuation.input.method.tools_call.arguments.cursor, page.next_cursor);
      assert.equal(continuation.input.method.tools_call.arguments.session, session);
      assert.deepEqual(continuation.input.selection, activity.input.selection);
    }
    return { passed: true, command: [client, ...args], ownerSha256, sessionCount: saved.sessions.length,
      pageContinued: Boolean(page.next_cursor), displayed, controls: await observeBrowserControls(browser) };
  } finally {
    diagnostics.close();
    if (owner.exitCode === null && owner.signalCode === null) owner.kill();
    await closed;
  }
}

async function imageDigest(path) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest('hex');
}

async function fixtureImages(client, cli, fixture, sums, ownerSha256) {
  const paths = [
    await privatePath(fixture, client, 'Fixture client'),
    await privatePath(fixture, join(dirname(client), 'airksvc.exe'), 'Fixture service'),
  ];
  const digest = Object.fromEntries((await readFile(sums, 'utf8')).trim().split(/\r?\n/).map(line => {
    const match = /^([a-f0-9]{64})  (airksvc\.exe|airk\.exe)$/.exec(line);
    assert.ok(match, 'Expected a shared service SHA256SUMS entry');
    return [match[2], match[1]];
  }));
  for (const path of paths) {
    const name = basename(path);
    const expected = name === 'airk.exe' && ownerSha256 ? ownerSha256 : digest[name];
    assert.equal(await imageDigest(path), expected, 'Fixture image differs from the shared build');
  }
  if (ownerSha256) assert.equal(await imageDigest(cli), digest['airk.exe'], 'The private CLI differs from the shared build');
  return ownerSha256 ? { ...digest, recorder: ownerSha256 } : digest;
}

async function main({ entry, fixture, cli, control, output, build, sums, project, client = cli, folder, ownerSha256 }) {
  assert.ok(!within(fixture, output) && fixture !== output, 'Receipts must survive disposing the fixture');
  assert.match(build, /^[a-f0-9]{8,40}$/);
  const started = performance.now();
  const hashes = await fixtureImages(client, cli, fixture, sums, ownerSha256);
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
    const qualify = process.env.AIRK_ADMIN_CONTROL_REACHABLE === '1';
    if (qualify) inventory.reachable = { checks: [], failures: [] };
    inventory.overview = await overview(browser, output, inventory.reachable?.checks);
    let binding;
    if (project && process.env.AIRK_ADMIN_CONTROL_USAGE_MEASUREMENTS === '1') {
      const indexPage = successful(await waitFor('indexes.list'), 'projects').page;
      const locator = path => path.replaceAll('\\', '/').replace(/^\/\/\?\//, '').toLowerCase();
      binding = indexPage.projects.find(({ registration }) => locator(registration.root) === locator(folder))?.registration.binding;
      assert.ok(binding, 'The fixture workbench folder needs an exact native usage binding');
      inventory.workbenchSearch = await workbenchSearch(browser, project);
      if (qualify) await workbenchContextJourney({ browser, ...inventory.reachable });
      await browser.call('Page.navigate', { url: bookmark.href });
    }
    inventory.usage = await usage(browser, output, { cli, fixture, control, binding }, inventory.reachable?.checks);
    if (qualify && binding) {
      try { await quietUsage(browser, entry.origin, { cli, fixture, control, binding }, inventory.reachable.checks); }
      catch (error) { inventory.reachable.failures.push({ name: 'Usage with no activity and with recording off', message: error.message }); }
    }
    if (project) {
      if (!inventory.workbenchSearch) {
        inventory.workbenchSearch = await workbenchSearch(browser, project);
        if (qualify) await workbenchContextJourney({ browser, ...inventory.reachable });
      }
      inventory.evidence = {};
      await workbenchEvidence(browser, entry.origin, project, inventory.evidence, false, inventory.reachable?.checks);
      await enableFixtureEvidenceTools(cli, fixture, control);
      if (qualify && binding && process.env.AIRK_ADMIN_CONTROL_COVERAGE_FIXTURE === '1') {
        try { await seedCoverageFixture({ cli, fixture, control, folder, binding }); }
        catch (error) { inventory.reachable.failures.push({ name: 'Populated and bounded evidence corpus', message: error.message }); }
      }
      await workbenchEvidence(browser, entry.origin, project, inventory.evidence, true, inventory.reachable?.checks);
      if (ownerSha256) {
        await browser.call('Page.navigate', { url: entry.origin + '/admin/spaces/' + project + '/workbench/search' });
        await browser.observed('document.querySelector("form[role=search] input[type=search]")');
        inventory.runActivity = await recordedActivity(browser, { client, control, folder, project, ownerSha256, checks: inventory.reachable?.checks });
      }
    }
    if (project && qualify) {
      const { checks, failures } = inventory.reachable;
      const context = { browser, origin: entry.origin, project, observations, waitFor, checks, failures };
      await managementJourneys(context);
      await workbenchRailJourney(context);
    }
    if (qualify) {
      try { await reconnectSession(browser, entry.origin, inventory.reachable.checks); }
      catch (error) { inventory.reachable.failures.push({ name: 'Unreachable session and retry', message: error.message }); }
    }
    if (qualify && process.env.AIRK_ADMIN_CONTROL_EMPTY_INDEXES === '1') {
      try { await emptyIndexJourney(browser, entry.origin, { cli, fixture, control }, inventory.reachable.checks); }
      catch (error) { inventory.reachable.failures.push({ name: 'Overview after fixture index retirement', message: error.message }); }
    }
    inventory.expiredSession = await expiredSession(browser, entry.origin, inventory.reachable?.checks);
    assert.deepEqual(errors, []);
    assert.ok(Object.values(inventory.evidence ?? {}).every(test => test.passed), 'One or more native Evidence checks failed');
    assert.deepEqual(inventory.reachable?.failures ?? [], [], 'One or more reachable-control journeys failed');
    complete = true;
  } catch (error) {
    failedPage = await observeBrowserControls(browser).catch(() => undefined);
    throw new Error(withoutEntry(error.message), { cause: error });
  } finally {
    await browser.close();
    const receipt = { command: [cli, ...args], dataRoot: fixture, build, hashes, project,
      frontend,
      elapsedMs: Math.round(performance.now() - started), browser: browser.observation,
      observations, settingsCommands, usageImportCommands, inventory, errors, unretained, failedPage, complete };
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
  const checkout = fileURLToPath(new URL('../..', import.meta.url)).replace(/[\\/]+$/, '');
  const sourceScratch = process.env.AIRK_ADMIN_CONTROL_SOURCE_SCRATCH ?? checkout + '-source-scratch';
  const approvedParent = await realpath(sourceScratch);
  // The native runner admits the scratch beside the checkout it was compiled from.
  assert.equal(dirname(approvedParent), dirname(checkout), 'Use source scratch beside the review worktree');
  assert.match(basename(approvedParent), /-source-scratch$/);
  assert.equal(dirname(lease), approvedParent, 'Use a dedicated child of the approved source scratch');
  assert.match(basename(lease), /^browser-admin-[a-z0-9-]+$/i);
  const fixture = await privatePath(lease, dirname(state), 'Owned native capture fixture');
  await privatePath(lease, catalogRoot, 'Source fixture owner');
  const source = await privatePath(lease, folder, 'Fictional source folder');
  const companion = await privatePath(fixture, client, 'Private fixture companion');
  const ownerSha256 = process.env.AIRK_ADMIN_CONTROL_RECORDER_SHA256;
  if (ownerSha256) assert.match(ownerSha256, /^[a-f0-9]{64}$/);
  await main({ entry, fixture, project, client: companion, folder: source, ownerSha256,
    cli: ownerSha256 ? await privatePath(temporary, process.env.AIRK_ADMIN_CONTROL_COMMAND_CLI, 'Shared CLI copy') : companion,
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
