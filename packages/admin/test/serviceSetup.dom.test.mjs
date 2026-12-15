// SPDX-License-Identifier: Apache-2.0
// Browser Management over fixture requests, and the shared manual entry renderer.
import assert from 'node:assert/strict';
import { before, after, test } from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';
import { readFile, writeFile } from 'node:fs/promises';
import { join, resolve, sep } from 'node:path';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { browserAvailable, browserSkip, browserHarness } from '../../ui/test/browserHarness.mjs';
import { adminBundle } from './adminBundle.mjs';
import { person } from './person.mjs';
import { projectShellFixture } from './projectShellFixture.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const manual = JSON.parse(await readFile(new URL('../../../fixtures/split/i2/agent_manual.json', import.meta.url), 'utf8')).entries;
const base = '/admin/spaces/service/manage/';
const live = { skip: browserSkip };
const nav = label => 'document.querySelector(' + JSON.stringify('nav button[aria-label="' + label + '"]') + ')';
const measurement = label => '[...document.querySelectorAll("main .summary dt")].find(row => row.textContent === '
  + JSON.stringify(label) + ')?.nextElementSibling?.textContent';
let browser, server;

before(async () => {
  if (!browserAvailable) return;
  server = createServer((_, response) => {
    response.setHeader('Content-Type', 'text/html');
    response.end('<!doctype html><div id="root"></div>');
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  browser = await browserHarness();
});
after(async () => {
  try { await browser?.close(); }
  finally { if (server) await new Promise((resolve, reject) => server.close(error => error ? reject(error) : resolve())); }
});

const bundle = await build({ absWorkingDir: root, stdin: { resolveDir: root, sourcefile: 'manual-entry-dom.tsx', contents: `
  import {h,render} from 'preact';
  import {ManualCard} from './src/agents';
  window.mountManual=()=>render(h(ManualCard,{entries:window.manualEntries,url:'http://127.0.0.1:57421/mcp'}),document.getElementById('root'));
` }, bundle: true, write: false, format: 'iife', platform: 'browser', jsx: 'automatic', jsxImportSource: 'preact' });

async function reset() {
  await browser.call('Page.navigate', { url: 'http://127.0.0.1:' + server.address().port + '/' });
  await browser.observed('document.getElementById("root")');
  await browser.evaluate(`Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText:async text=>{window.copied=text;}}});`);
  await browser.evaluate(bundle.outputFiles[0].text);
}

const resources = { status: 'resources', configuration_error: false, observation: {
  configuration: { query_concurrency: 4, preset: 'balanced' }, logical_cpus: 8, resident_workers: 1, resident_limit: 4,
  observed_rss_bytes: 2147483648, available_memory_bytes: 8589934592, memory_reserved_bytes: 1073741824,
  detected_memory_bytes: 17179869184, memory_reserved: true, running_jobs: 2, waiting_projects: 0,
  telemetry_complete: true, pressure: false, provider_drain_error: false,
} };
async function management(run) {
  const fixture = await projectShellFixture(await adminBundle(), {
    scopedResult: ({ operation }) => operation === 'service.resources' ? resources : undefined,
  });
  try {
    await browser.call('Page.navigate', { url: fixture.origin + base + 'overview' });
    const user = person(browser);
    await user.see(nav('Service and recovery') + ' && !' + nav('Service and recovery') + '.disabled');
    await run(fixture, user);
  } finally {
    await browser.call('Emulation.clearDeviceMetricsOverride');
    await browser.call('Page.navigate', { url: 'about:blank' });
    await fixture.close();
  }
}

test('browser Management shows distinct accessible rail icons and reads Service resources without starting a model', live,
  () => management(async (fixture, user) => {
    const buttons = '[...document.querySelectorAll("#console-navigation button")]';
    assert.deepEqual(await browser.evaluate(buttons + '.map(node => node.getAttribute("aria-label"))'),
      ['Overview', 'Projects', 'Indexes and sources', 'Jobs and logs', 'Service and recovery', 'Agents', 'Settings', 'Open Workbench', 'Help']);
    assert.equal(await browser.evaluate('new Set(' + buttons + '.map(node => node.querySelector("path").getAttribute("d"))).size'), 9);
    await user.press(nav('Service and recovery'));
    await user.see(measurement('Logical CPUs') + ' === "8"');
    assert.equal(await browser.evaluate(measurement('Service memory in use')), '2.0 GiB');
    assert.equal(await browser.evaluate('document.querySelector(".airk-technical-details")?.open'), false);
    assert.ok(fixture.requests.some(row => row.operation === 'service.resources'));
    assert.equal(fixture.requests.some(row => /^(models|inference)\.|^arbiter\.(provision|configure|initialize|remove)/.test(row.operation)), false);
    for (const width of [1280, 800]) {
      await browser.call('Emulation.setDeviceMetricsOverride', { width, height: 900, deviceScaleFactor: 1, mobile: false });
      await user.see(nav('Help') + '?.checkVisibility()');
      const shown = await browser.evaluate(buttons + '.map(node => ({ named: node.title === node.getAttribute("aria-label"), width: node.querySelector("svg").getBoundingClientRect().width, label: node.querySelector(".nav-label").checkVisibility() }))');
      assert.ok(shown.every(row => row.named && row.width > 0 && row.label));
      assert.equal(await browser.evaluate('(() => { const box = (' + nav('Help') + ').getBoundingClientRect(); return box.top >= 0 && box.bottom <= innerHeight; })()'), true);
      if (process.env.AIRK_UI_SCREENSHOT_DIR) {
        const target = resolve(process.env.AIRK_UI_SCREENSHOT_DIR);
        assert.ok(target.startsWith(resolve(root, '../../artifacts/v190/final-plan') + sep));
        const capture = await browser.call('Page.captureScreenshot', { format: 'png' });
        await writeFile(join(target, 'service-' + width + '.png'), Buffer.from(capture.data, 'base64'), { flag: 'wx' });
      }
    }
  }));

test('opening the Service page reads CPU resources without changing settings', live,
  () => management(async (fixture, user) => {
    await user.press(nav('Service and recovery'));
    await user.see(measurement('Logical CPUs') + ' === "8"');
    assert.equal(fixture.requests.some(row => row.operation === 'service.configure_resources'), false);
  }));

test('all native manual variants render and Copy exactly, including changed ports and escaped server names',live,async()=>{
 await reset();for(const entry of manual){await browser.evaluate(`window.manualEntries=[${JSON.stringify(entry)}];window.mountManual()`);await browser.observed(`!!document.getElementById('au-tab-${entry.client}')`);await browser.evaluate(`document.getElementById('au-tab-${entry.client}').click()`);await browser.observed(`(() => { const pre = document.querySelector('.au-snippet pre'); return pre && JSON.parse(pre.textContent).configuration === ${JSON.stringify(entry.text)}; })()`);await browser.evaluate(`document.querySelector('.au-snippet button').click()`);await browser.observed(`window.copied===${JSON.stringify(entry.text)}`);assert.equal(await browser.evaluate(`document.querySelector('.au-snippet figcaption').textContent.startsWith(${JSON.stringify(entry.file)})`),true);
  // Local trust plan C: no client tab carries a certificate or trust step.
  const shown=await browser.evaluate(`document.getElementById('root').textContent`);for(const forbidden of ['NODE_EXTRA_CA_CERTS','CODEX_CA_CERTIFICATE','airk service trust','CA certificate','https://'])assert.equal(shown.includes(forbidden),false,entry.client+': '+forbidden);}
});

test('a rejected clipboard write reports failure and preserves the native entry for manual selection',live,async()=>{
 await reset();const entry=manual[0];await browser.evaluate(`window.manualEntries=[${JSON.stringify(entry)}];window.mountManual();navigator.clipboard.writeText=async()=>{throw Error('denied');};`);
 await browser.observed(`!!document.querySelector('.au-snippet pre')`);await browser.evaluate(`document.querySelector('.au-snippet button').click()`);
 await browser.observed(`document.querySelector('.au-copy [role="alert"]')?.textContent.includes('Copy failed')`);
 assert.equal(await browser.evaluate(`document.querySelector('.au-snippet button').textContent.trim()`),'Copy configuration');
 assert.equal(await browser.evaluate(`JSON.parse(document.querySelector('.au-snippet pre').textContent).configuration`),entry.text);
 assert.equal(await browser.evaluate(`document.querySelector('.au-snippet details').open`),false);
});

test('compact browser menu opens Service and Projects, and Back restores the prior view', live,
  () => management(async (fixture, user) => {
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 390, height: 780, deviceScaleFactor: 1, mobile: false });
    const menu = 'document.querySelector(".console-menu")';
    await user.see(menu + '?.getAttribute("aria-expanded") === "false"');
    assert.equal(await browser.evaluate('getComputedStyle(document.querySelector("#console-navigation")).display'), 'none');
    await user.press(menu);
    await user.press(nav('Service and recovery'));
    await user.see('location.pathname === ' + JSON.stringify(base + 'service') + ' && document.querySelector("main h1")?.textContent === "Service and recovery"');
    await user.press(menu);
    await user.press(nav('Projects'));
    await user.see('location.pathname === ' + JSON.stringify(base + 'projects') + ' && document.querySelector("main h1")?.textContent === "Projects"');
    assert.equal(await browser.evaluate('document.activeElement === document.querySelector("main")'), true);
    await browser.evaluate('history.back()');
    await user.see('location.pathname === ' + JSON.stringify(base + 'service') + ' && document.querySelector("main h1")?.textContent === "Service and recovery"');
  }));
