// SPDX-License-Identifier: Apache-2.0
// Called by the disposable admin_plane fixture. The single-use browser launch
// proof travels over a same-account loopback connection to the headless client.
import assert from 'node:assert/strict';
import { createServer } from 'node:net';
import { relative, isAbsolute, resolve } from 'node:path';
import { realpath } from 'node:fs/promises';
import { once } from 'node:events';
import { browserHarness } from '../../ui/test/browserHarness.mjs';
import { catalogExports, terminal } from './catalogExports.mjs';
import { catalogControls, createCatalogEntries } from './catalogSetup.mjs';
import { editorJourney } from '../../vscode/scripts/catalog-management-journey.mjs';

const views = ['extraction_policy', 'vector_selection', 'vector_status', 'roots', 'scan_limits', 'quota_policy', 'quota_status'];
async function run(fixture) {
  if (!fixture.launch) {
    await editorJourney(fixture, new Map(fixture.settings.map(row => [row.input.usage_document.read.settings.view, row])), true);
    return;
  }
  const browser = await browserHarness();
  const inputs = new Map();
  const selector = text => `[...document.querySelectorAll('button')].find(b => b.textContent.trim() === ${JSON.stringify(text)} && b.checkVisibility())`;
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
    const ui = catalogControls(browser, selector);
    const { see, press, choose, open } = ui;
    await see(`[...document.querySelectorAll('main h1')].some(node => node.checkVisibility() && node.textContent === 'Indexes and sources')`);
    await see(`${selector('Refresh')} && !${selector('Refresh')}.disabled`);
    await browser.evaluate(observeCalls);
    await ui.click('Refresh');
    const namedFixture = `window.wire.filter(row => row.operation === 'catalog.page').flatMap(row => row.output.result?.page.items ?? [])
      .find(item => item.kind === 'index' && item.value.id === ${JSON.stringify(fixture.index)})?.value`;
    const known = await see(namedFixture);
    assert.equal(known.backing.binding, fixture.binding);
    const entry = `[...document.querySelectorAll('table[aria-label="Indexes"] tbody tr')].find(row => row.cells[0]?.innerText.trim() === ${JSON.stringify(known.name)})`;
    await see(entry);
    if (fixture.exportRevision != null) {
      step = 'catalog downloads';
      await catalogExports(ui,fixture);
      return;
    }
    await press(`${entry}?.querySelector('button')`);
    // The sidebar has its own Settings entry, so the tab is found in its group.
    const settingsTab = `[...document.querySelectorAll('[aria-label="Index views"] button')].find(b => b.textContent === 'Settings' && b.checkVisibility())`;
    await press(settingsTab);
    const section = `[...document.querySelectorAll('section.panel')].find(panel => panel.checkVisibility() && panel.querySelector('h2')?.textContent === 'Index settings')`;
    // Each row shows what the service reports and only the action that applies to it.
    const row = name => `[...(${section}?.querySelectorAll('.setting') ?? [])].filter(node => node.querySelector('strong').textContent === ${JSON.stringify(name)})
      .map(node => [node.children[1].textContent, ...[...node.querySelectorAll('button')].map(button => button.textContent)].join(' | '))[0]`;
    const shows = async (name, expected) => {
      step = `browser ${name} as ${expected}`;
      // A saved setting waits for its job, and the page says so meanwhile.
      await see(`${row(name)} === ${JSON.stringify(expected)}`, { patience: 30_000 });
    };
    await shows('Indexing', 'On | Pause indexing\u2026');
    await shows('Watch for file changes', 'Off | Start watching\u2026');
    await shows('Meaning-based search', 'On | Turn off\u2026');
    // One saved setting at a time is read under Details on the same tab.
    const chosen = `[...document.querySelectorAll('select')].find(field => field.querySelector('option[value=extraction_policy]'))`;
    const details = `${chosen}?.closest('details')`;
    await open(details);
    for (const view of views) {
      step = 'browser settings ' + view;
      await choose(chosen, view);
      await ui.click('Check settings');
      const observation = `[...(${details}?.querySelectorAll('.airk-technical-details pre') ?? [])]
        .find(node => JSON.parse(node.textContent).input?.usage_document?.read?.settings?.view === ${JSON.stringify(view)})`;
      const shown = await see(`JSON.parse(${observation}.textContent)`);
      const raw = await browser.evaluate(`window.wire.filter(row => row.input.usage_document?.read.settings?.view === ${JSON.stringify(view)}).at(-1)`);
      assert.deepEqual(raw.input, {usage_document:{project:fixture.binding,read:{settings:{view}}}});
      assert.deepEqual(shown.input, raw.input);
      assert.equal(raw.status, 200);
      assert.deepEqual(shown.result, {kind:'ok',status:200,envelope:raw.output});
      inputs.set(view, raw);
    }
    for (const [label, paused] of [['Pause indexing', true], ['Resume indexing', false]]) {
      step = 'browser ' + label;
      await ui.click(label + '\u2026');
      await ui.click(label);
      const original = `[...(${section}?.querySelectorAll('.airk-technical-details pre') ?? [])]
        .find(node => JSON.parse(node.textContent).input?.pause?.paused === ${paused})`;
      const shown = await see(`JSON.parse(${original}.textContent)`);
      const raw = await browser.evaluate("window.wire.filter(row => row.operation === 'indexes.pause').at(-1)");
      assert.deepEqual(raw.input, {pause:{project:fixture.binding,paused}});
      assert.equal(raw.status, 200);
      assert.equal(raw.output.result.project.paused, paused);
      assert.deepEqual(shown.result.envelope, raw.output);
      await shows('Indexing', paused ? 'Paused | Resume indexing\u2026' : 'On | Pause indexing\u2026');
    }
    step = 'editor management';
    await editorJourney(fixture, inputs);
    const action = async (label, operation, method) => {
      const original = `[...(${section}?.querySelectorAll('.airk-technical-details pre') ?? [])].find(node =>
        JSON.stringify(JSON.parse(node.textContent).input) === ${JSON.stringify(JSON.stringify(method))})`;
      step = 'browser ' + label;
      const baseline = await browser.evaluate('window.wire.length');
      await ui.click(label);
      await see(`${original} && window.wire.slice(${baseline}).some(row => row.operation === ${JSON.stringify(operation)}) && JSON.stringify(JSON.parse(${original}.textContent).input) === ${JSON.stringify(JSON.stringify(method))}`);
      const shown = await browser.evaluate(`JSON.parse(${original}.textContent)`);
      const calls = await browser.evaluate(`window.wire.slice(${baseline}).filter(row => row.operation === ${JSON.stringify(operation)})`);
      assert.deepEqual(calls[0].input, method);
      assert.ok(calls.some(row => row.status === 200 && JSON.stringify(row.output) === JSON.stringify(shown.result.envelope)), 'missing admitted native response for ' + operation);
      assert.equal(shown.result.kind, 'ok');
      return shown.result.envelope.result;
    };
    for (const enabled of [true, false]) {
      const label = enabled ? 'Start watching' : 'Stop watching';
      await ui.click(label + '\u2026');
      await action(label, 'indexes.watch', {configure_watch:{project:fixture.binding,enabled}});
      await shows('Watch for file changes', enabled ? 'On | Stop watching\u2026' : 'Off | Start watching\u2026');
    }
    for (const enabled of [false, true]) {
      step = 'review project configuration';
      const draft = {operation:'vectors', enabled};
      await ui.click(enabled ? 'Turn on\u2026' : 'Turn off\u2026');
      await see(selector('Apply setting'));
      const review = await browser.evaluate("window.wire.filter(row => row.operation === 'indexes.prepare_configuration').at(-1)");
      assert.deepEqual(review.input, {prepare_configuration:{project:fixture.binding,draft}});
      assert.equal(review.output.result.status, 'configuration_prepared');
      const configured = await action('Apply setting','indexes.configure',
        {configure_project:{project:fixture.binding,request:review.output.result.request}});
      assert.match(configured.job.id, /^[0-9a-f]{64}$/);
      // The saved setting changes when its job ends, without a reload of the page.
      await shows('Meaning-based search', enabled ? 'On | Turn off\u2026' : 'Off | Turn on\u2026');
    }
    await ui.click('Update the index\u2026');
    const queued = await action('Update the index', 'jobs.enqueue', {enqueue:{project:fixture.binding,kind:'index'}});
    assert.match(queued.job.id, /^[0-9a-f]{64}$/);
    await shows('Saved source changes', 'None waiting | Update the index\u2026');
    step = 'create a project, add a folder and change its sources';
    await createCatalogEntries(ui,fixture);
    step = 'open the index that the command names';
    const printed = (await terminal(fixture,['admin','url','--page','index-library','--show-index',known.name])).toString().trim();
    assert.equal(new URL(printed).origin,launch.origin);
    await browser.call('Page.navigate',{url:printed});
    await see(`[...document.querySelectorAll('main h1')].find(node => node.checkVisibility())?.textContent === ${JSON.stringify(known.name)} && location.hash === ''`);
  } catch (error) {
    const snapshot = await browser.evaluate(`({
      path: location.pathname,
      ready: document.readyState,
      headings: [...document.querySelectorAll('h1, h2')].map(node => node.textContent.trim()),
      visibleIndexIds: [...document.querySelectorAll('[data-index-id]')].filter(node => node.checkVisibility())
        .map(node => node.dataset.indexId + ' ' + node.dataset.indexStatus),
      alerts: [...document.querySelectorAll('[role=alert]')].filter(node => node.checkVisibility()).map(node => node.textContent),
      buttons: [...document.querySelectorAll('main button')].filter(node => node.checkVisibility())
        .map(node => node.textContent.trim() + (node.disabled ? ' (disabled)' : '')),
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
