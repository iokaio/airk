// SPDX-License-Identifier: Apache-2.0
// Called by the disposable admin_plane fixture. The single-use browser launch
// proof travels over a same-account loopback connection to the headless client.
import assert from 'node:assert/strict';
import { createServer } from 'node:net';
import { relative, isAbsolute, resolve } from 'node:path';
import { realpath } from 'node:fs/promises';
import { once } from 'node:events';
import { browserHarness } from '../../ui/test/browserHarness.mjs';
import { catalogExports } from './catalogExports.mjs';
import { catalogControls, createCatalogEntries } from './catalogSetup.mjs';
import { recoverSplit, reviewSplit } from './catalogSourceJourney.mjs';
import { editorJourney } from '../../vscode/scripts/catalog-management-journey.mjs';

const views = ['extraction_policy', 'vector_selection', 'vector_status', 'roots', 'scan_limits', 'quota_policy', 'quota_status'];
async function run(fixture) {
  if (!fixture.launch) {
    await editorJourney(fixture, new Map(fixture.settings.map(row => [row.input.usage_document.read.settings.view, row])), true);
    return;
  }
  const browser = await browserHarness();
  const inputs = new Map();
  const selector = text => `[...document.querySelectorAll('button')].find(b => b.textContent.trim() === ${JSON.stringify(text)} && b.getClientRects().length)`;
  let step = 'browser launch';
  try {
    const launch = new URL(fixture.launch);
    assert.equal(launch.hostname, '127.0.0.1');
    assert.equal(launch.pathname, '/admin/enter');
    // Observe the original bytes at the HTTP boundary. Every fetch uses the
    // genuine service cookie and same-origin admission.
    const observeCalls = `
      const originalFetch = window.fetch;
      window.wire = [];
      window.fetch = async function(resource, init) {
        const response = await originalFetch.call(this, resource, init);
        const path = new URL(resource, location.href).pathname;
        if (path.startsWith('/admin/api/v1/call/') && init?.body) {
          window.wire.push({ operation: path.split('/').at(-1), input: JSON.parse(init.body),
            status: response.status, output: await response.clone().json() });
        }
        return response;
      };`;
    const navigation = await browser.call('Page.navigate', { url: launch.href });
    assert.equal(navigation.errorText, undefined, 'Authenticated launch navigation failed');
    step = 'open the fixture index';
    const entry = `[...document.querySelectorAll('li.item')].find(li => li.querySelector('code')?.textContent === ${JSON.stringify(fixture.index)} && li.getClientRects().length)`;
    await browser.observed(entry);
    await browser.evaluate(observeCalls);
    if (fixture.exportRevision != null) {
      step = 'catalog downloads';
      await catalogExports(browser,fixture);
      return;
    }
    await browser.evaluate(`${entry}.querySelector('button').click()`);
    const ui = catalogControls(browser, selector);
    if (fixture.recoverSnapshot) {
      step = 'original split recovery';
      await recoverSplit(ui, fixture.recoverSnapshot);
      return;
    }
    step = 'original split selection';
    await reviewSplit(ui, fixture);
    await browser.observed(selector('Settings'));
    await browser.evaluate(`${selector('Settings')}.click()`);
    const section = `[...document.querySelectorAll('h3')].find(h => h.textContent === 'Project settings')?.parentElement`;
    for (const view of views) {
      step = 'browser settings ' + view;
      await browser.observed(`${section}?.querySelector('select')`);
      await browser.evaluate(`{const select = ${section}.querySelector('select'); select.value = ${JSON.stringify(view)}; select.dispatchEvent(new Event('change', {bubbles:true}));}`);
      await browser.evaluate(`${selector('Read settings')}.click()`);
      const observation = `[...(${section}?.querySelectorAll('details') ?? [])].find(d => d.querySelector('summary')?.textContent.includes('Project settings response'))?.querySelector('pre')`;
      await browser.observed(`${observation} && JSON.parse(${observation}.textContent).input.usage_document.read.settings.view === ${JSON.stringify(view)}`);
      const shown = await browser.evaluate(`JSON.parse(${observation}.textContent)`);
      const raw = await browser.evaluate(`window.wire.filter(row => row.operation === 'usage.document').at(-1)`);
      assert.deepEqual(raw.input, {usage_document:{project:fixture.binding,read:{settings:{view}}}});
      assert.deepEqual(shown.input, raw.input);
      assert.equal(raw.status, 200);
      assert.deepEqual(shown.output, {kind:'ok',status:200,envelope:raw.output});
      inputs.set(view, raw);
    }
    for (const [label, paused] of [['Pause indexing', true], ['Resume indexing', false]]) {
      step = 'browser ' + label;
      await browser.evaluate(`${selector(label)}.click()`);
      const original = `[...(${section}?.querySelectorAll('details') ?? [])].find(d => d.querySelector('summary')?.textContent === 'Original request and response')?.querySelector('pre')`;
      await browser.observed(`${original} && JSON.parse(${original}.textContent).input.pause?.paused === ${paused}`);
      const shown = await browser.evaluate(`JSON.parse(${original}.textContent)`);
      const raw = await browser.evaluate("window.wire.filter(row => row.operation === 'indexes.pause').at(-1)");
      assert.deepEqual(raw.input, {pause:{project:fixture.binding,paused}});
      assert.equal(raw.status, 200);
      assert.equal(raw.output.result.project.paused, paused);
      assert.deepEqual(shown.output.envelope, raw.output);
    }
    step = 'editor management';
    await editorJourney(fixture, inputs);
    const original = `[...(${section}?.querySelectorAll('details') ?? [])].find(d => d.querySelector('summary')?.textContent === 'Original request and response')?.querySelector('pre')`;
    const action = async (label, operation, method) => {
      step = 'browser ' + label;
      const baseline = await browser.evaluate('window.wire.length');
      await browser.observed(`${selector(label)} && !${selector(label)}.disabled`);
      await browser.evaluate(`${selector(label)}.click()`);
      await browser.observed(`${original} && JSON.parse(${original}.textContent).operation === ${JSON.stringify(operation)} && window.wire.slice(${baseline}).some(row => row.operation === ${JSON.stringify(operation)}) && JSON.stringify(JSON.parse(${original}.textContent).input) === ${JSON.stringify(JSON.stringify(method))}`);
      const shown = await browser.evaluate(`JSON.parse(${original}.textContent)`);
      const calls = await browser.evaluate(`window.wire.slice(${baseline}).filter(row => row.operation === ${JSON.stringify(operation)})`);
      assert.deepEqual(calls[0].input, method);
      assert.ok(calls.some(row => row.status === 200 && JSON.stringify(row.output) === JSON.stringify(shown.output.envelope)), 'missing admitted native response for ' + operation);
      assert.equal(shown.output.kind, 'ok');
      return shown.output.envelope.result;
    };
    for (const enabled of [true, false]) {
      await action(enabled ? 'Enable watch' : 'Disable watch', 'indexes.watch', {configure_watch:{project:fixture.binding,enabled}});
    }
    step = 'review project configuration';
    const draft = {operation:'reset_scan_limits'};
    await browser.evaluate(`{const field=${section}.querySelector('textarea');field.value=${JSON.stringify(JSON.stringify(draft))};field.dispatchEvent(new Event('input',{bubbles:true}));}`);
    await browser.evaluate(`${selector('Review configuration')}.click()`);
    const form = `${section}.querySelector('form.confirm')`;
    await browser.observed(form);
    const review = await browser.evaluate("window.wire.filter(row => row.operation === 'indexes.prepare_configuration').at(-1)");
    assert.deepEqual(review.input, {prepare_configuration:{project:fixture.binding,draft}});
    assert.equal(review.output.result.status, 'configuration_prepared');
    await browser.evaluate(`{const field=${form}.querySelector('input');field.value='apply';field.dispatchEvent(new Event('input',{bubbles:true}));}`);
    const configured = await action('Apply reviewed configuration','indexes.configure',
      {configure_project:{project:fixture.binding,request:review.output.result.request}});
    assert.match(configured.job.id, /^[0-9a-f]{64}$/);
    const queued = await action('Queue reindex', 'jobs.enqueue', {enqueue:{project:fixture.binding,kind:'index'}});
    assert.match(queued.job.id, /^[0-9a-f]{64}$/);
    step = 'Index Library set and index setup';
    await createCatalogEntries(ui,fixture);
  } catch (error) {
    const snapshot = await browser.evaluate(`({
      path: location.pathname,
      ready: document.readyState,
      headings: [...document.querySelectorAll('h1, h2')].map(node => node.textContent.trim()),
      visibleIndexIds: [...document.querySelectorAll('li.item')].filter(node => node.getClientRects().length)
        .map(node => node.querySelector('code')?.textContent),
      calls: (window.wire ?? []).map(({operation, status}) => ({operation, status})),
      navigationStatus: performance.getEntriesByType('navigation')[0]?.responseStatus,
    })`).catch(() => null);
    throw new Error('Catalog journey failed at ' + step + ' ' + JSON.stringify(snapshot), {cause:error});
  } finally {
    await browser.close();
    assert.equal(browser.observation.profile_removed,true);
    if (process.platform === 'win32') assert.equal(browser.observation.job_drained,true);
    console.log('Admin browser drained; isolated profile removed.');
  }
}

async function readJson(stream) {
  const chunks = [];
  let size = 0;
  // Preserve the reply side after the fixture finishes sending the descriptor.
  for await (const bytes of stream.iterator({ destroyOnReturn: false })) {
    size += bytes.length;
    assert.ok(size <= 4 * 1024 * 1024);
    chunks.push(bytes);
  }
  return JSON.parse(Buffer.concat(chunks).toString('utf8'));
}

if (process.argv.includes('--browser-client')) {
  // The installer stays in its restrictive desktop job. This independent
  // client accepts authenticated fixture descriptors and fixed test actions.
  const nonce = process.env.AIRK_TEST_CATALOG_CLIENT_NONCE;
  assert.match(nonce, /^[a-f0-9]{64}$/);
  const server = createServer({allowHalfOpen:true});
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  process.stdout.write(String(server.address().port) + '\n');
  try {
    // Management plus recovery, or export before and after source movement.
    for (let n = 0; n < 2; n++) {
      const [socket] = await once(server, 'connection', {signal:AbortSignal.timeout(240000)});
      socket.setTimeout(120000, () => socket.destroy(Error('catalog fixture timed out')));
      try {
        const fixture = await readJson(socket);
        assert.equal(fixture.nonce === nonce,true,'unexpected fixture sender');
        const control = relative(await realpath(process.env.TEMP),await realpath(fixture.control));
        assert.ok(control && !control.startsWith('..') && !isAbsolute(control),'service must belong to the private fixture');
        fixture.cli = resolve(process.env.AIRK_TEST_CATALOG_UI_CLI);
        await run(fixture);
        socket.end('ok');
      } catch (error) {
        socket.end('browser journey failed');
        throw error;
      }
    }
  } finally { server.close(); }
} else {
  await run(await readJson(process.stdin));
}
