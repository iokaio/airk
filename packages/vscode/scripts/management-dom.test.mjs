// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import test from 'node:test';
import { browserSkip, browserHarness, closeFixtureServer } from '../../ui/test/browserHarness.mjs';
import { person } from '../../admin/test/person.mjs';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';

const require = createRequire(import.meta.url);
const { managementHtml } = require('../out/management/webview.js');
const fixture = JSON.parse(readFileSync(new URL('../../../fixtures/split/i3/cpu-scoring.json', import.meta.url), 'utf8'));
const nonce = 'fixture-nonce';
const html = managementHtml(nonce).replace('</head>', `<script nonce="${nonce}">
window.fixtureMessages = [];
window.acquireVsCodeApi = () => ({
  postMessage(message) {
    window.fixtureMessages.push(message);
    if (message.type === 'appearance.ready' || message.type === 'appearance.set') {
      const mode = message.mode ?? 'dark';
      window.dispatchEvent(new MessageEvent('message', { data: { type: 'appearance.state', mode } }));
    }
  },
});
</script></head>`);

const narrowWidth = 600;
const narrowHeight = 900;

function inspectNarrowManagement() {
  const root = document.querySelector('.airk-management');
  const main = root.querySelector('main');
  const navigation = root.querySelector('#navigation');
  const visible = node => Boolean(node.getClientRects().length && getComputedStyle(node).visibility !== 'hidden');
  const items = [...navigation.querySelectorAll(':scope > section > button')];
  const failures = [];
  const checked = { navigation: items.length, tabs: 0, placeholders: 0, selections: 0, actions: 0 };
  const active = items.filter(node => node.getAttribute('aria-current') === 'page');
  const back = items.find(node => ['Open Workbench', 'Back to Workbench'].includes(node.getAttribute('aria-label')));
  if (active.length !== 1 || !visible(active[0]) || !getComputedStyle(active[0]).boxShadow.includes('inset')) {
    failures.push('The active destination is missing or unmarked');
  }
  if (!back || back.disabled || !visible(back)) failures.push('Back to Workbench is unavailable');
  for (const button of items) {
    const name = button.getAttribute('aria-label');
    const label = button.querySelector('.mgmt-nav-label');
    if (!name || (button.title !== name) || label?.textContent !== name || visible(label)
      || !visible(button.querySelector('svg')) || button.scrollWidth > button.clientWidth + 1) {
      failures.push('Navigation: ' + name);
    }
  }

  const canvas = document.createElement('canvas').getContext('2d');
  function fits(node, text, reserved = 0) {
    const style = getComputedStyle(node);
    canvas.font = style.fontWeight + ' ' + style.fontSize + ' ' + style.fontFamily;
    const width = node.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight) - reserved;
    return canvas.measureText(text).width <= width + 1;
  }
  for (const node of main.querySelectorAll('button, summary, a[href], input, select, textarea')) {
    if (!visible(node)) continue;
    const label = node.textContent.trim() || node.getAttribute('aria-label') || node.placeholder || node.name;
    const bounds = node.getBoundingClientRect();
    if (bounds.right > main.getBoundingClientRect().right + 1 || bounds.left < main.getBoundingClientRect().left - 1) {
      failures.push('Control outside content: ' + label);
    }
    if (node.matches('button, summary, a[href]')) {
      checked[node.hasAttribute('aria-pressed') ? 'tabs' : 'actions'] += 1;
      if (node.clientWidth && (node.scrollWidth > node.clientWidth + 1 || node.scrollHeight > node.clientHeight + 1)) {
        failures.push('Action or tab: ' + label);
      }
    }
    if (node.matches('input[placeholder], textarea[placeholder]') && !node.value) {
      checked.placeholders += 1;
      if (!fits(node, node.placeholder)) failures.push('Placeholder: ' + node.placeholder);
    }
    if (node.matches('select') && node.selectedOptions.length) {
      checked.selections += 1;
      const value = node.selectedOptions[0].textContent.trim();
      if (!fits(node, value, 14)) failures.push('Selected value: ' + value);
    }
  }
  if (window.innerWidth !== 600 || document.documentElement.scrollWidth > window.innerWidth + 1 || main.scrollWidth > main.clientWidth + 1) {
    failures.push('Horizontal overflow: ' + JSON.stringify({ viewport: window.innerWidth,
      document: document.documentElement.scrollWidth, main: main.scrollWidth, available: main.clientWidth }));
  }
  return { viewport: window.innerWidth, contentWidth: main.clientWidth, active: active[0]?.getAttribute('aria-label'),
    returnsToWorkbench: Boolean(back && !back.disabled && visible(back)), checked, failures };
}

async function checkNarrowManagement(t, browser, scene, origin) {
  const dir = process.env.AIRK_MANAGEMENT_NARROW_CAPTURE_DIR;
  const scenes = process.env.AIRK_MANAGEMENT_CAPTURE_SCENES?.split(',');
  const capture = dir && (!scenes || scenes.includes(scene));
  const toggle = 'document.querySelector(".wk-title-bar [role=switch]")';
  const appearance = 'document.body.dataset.airkAppearance';
  const initial = await browser.evaluate(appearance);
  assert.equal(await browser.evaluate('document.querySelector("#management-bootstrap")'), null);
  const observations = [];
  const paths = [];
  async function setMode(mode) {
    if (await browser.evaluate(appearance) !== mode) await person(browser).press(toggle);
    await person(browser).see(appearance + ' === ' + JSON.stringify(mode));
  }
  assert.equal(await browser.evaluate('location.origin'), origin);
  try {
    await browser.call('Emulation.setDeviceMetricsOverride', { width: narrowWidth, height: narrowHeight, deviceScaleFactor: 1, mobile: false });
    for (const mode of ['dark', 'light']) {
      await setMode(mode);
      await browser.evaluate('document.fonts.ready.then(() => new Promise(resolve => requestAnimationFrame(resolve)))');
      const observation = await browser.evaluate('(' + inspectNarrowManagement.toString() + ')()');
      observations.push({ mode, ...observation });
      if (capture) {
        const screenshot = await browser.call('Page.captureScreenshot', { format: 'png' });
        const path = join(realpathSync(dir), scene + '-' + mode + '-narrow.png');
        writeFileSync(path, Buffer.from(screenshot.data, 'base64'), { flag: 'wx' });
        paths.push(path);
      }
    }
  } finally {
    await browser.call('Emulation.clearDeviceMetricsOverride');
    await setMode(initial);
  }
  t.diagnostic(JSON.stringify({ narrowScene: scene, observations, screenshots: paths }));
  return observations.flatMap(row => row.failures.map(failure => scene + ' / ' + row.mode + ' / ' + failure));
}

test('Opening Management clears on direct entry and refresh in every editor destination', {
  skip: browserSkip,
}, async t => {
  const server = createServer((_, response) => response.writeHead(200, { 'Content-Type': 'text/html' }).end(html));
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => closeFixtureServer(server));
  const browser = await browserHarness();
  t.after(() => browser.close());
  const { see } = person(browser);
  const origin = 'http://127.0.0.1:' + server.address().port;
  for (const [screen, title] of [
    ['overview', 'Overview'], ['indexes', 'Indexes and sources'], ['jobs', 'Jobs and logs'], ['service', 'Service and recovery'],
    ['agents', 'Agents'], ['workspace', 'Projects'], ['records', 'Record settings'], ['scoring', 'Local scoring status'],
  ]) {
    await browser.call('Page.navigate', { url: origin + '/' + screen });
    await see('location.pathname === ' + JSON.stringify('/' + screen)
      + ' && window.fixtureMessages?.some(message => message.type === "ready")');
    assert.equal(await browser.evaluate('document.querySelector("#management-bootstrap")?.textContent'), 'Opening Management…');
    const state = { screen, busy: false, ready: { trusted: true, nativeEnabled: true, service: 'stopped' },
      observations: [], workspaceChoices: [], workspaceFolders: [] };
    for (const busy of [false, true, false]) {
      const update = JSON.stringify({ type: 'state', state: { ...state, busy } });
      await browser.evaluate('window.dispatchEvent(new MessageEvent("message", { data: ' + update + ' }))');
      assert.equal(await browser.evaluate('document.querySelector("#title").textContent'), title);
      assert.equal(await browser.evaluate('document.querySelector("#management-bootstrap")'), null);
      assert.equal(await browser.evaluate('document.querySelector("#shared-management").innerText.includes("Opening Management")'), false);
    }
  }
});


test('Management checklist and notices share live readiness and keep recovery visible', {
  skip: browserSkip,
}, async t => {
  const server = createServer((_, response) => response.writeHead(200, { 'Content-Type': 'text/html' }).end(html));
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => closeFixtureServer(server));
  const browser = await browserHarness();
  t.after(() => browser.close());
  const { see, press } = person(browser);
  const origin = 'http://127.0.0.1:' + server.address().port;
  await browser.call('Page.navigate', { url: origin });
  await see('window.fixtureMessages?.some(message => message.type === "ready")');
  const ready = { trusted: true, nativeEnabled: true, service: 'ready' };
  const overview = { screen: 'overview', ready, busy: false, observations: [], workspaceFolders: [], workspaceChoices: [] };
  const panel = 'document.querySelector("#shared-management")';
  const contains = text => see(panel + '?.innerText.includes(' + JSON.stringify(text) + ')');
  const button = label => '[...document.querySelectorAll("#shared-management button")].find(button => button.textContent.trim() === '
    + JSON.stringify(label) + ')';
  async function show(update) {
    await browser.evaluate('window.dispatchEvent(new MessageEvent("message", { data: ' +
      JSON.stringify({ type: 'state', state: { ...overview, ...update } }) + ' }))');
  }
  async function capture(scene) {
    const directory = process.env.AIRK_MANAGEMENT_CAPTURE_DIR;
    const scenes = process.env.AIRK_MANAGEMENT_CAPTURE_SCENES?.split(',');
    if (!directory || (scenes && !scenes.includes(scene))) return;
    const paths = await captureFixturePage(browser, { origin, directory, scene, fullPage: true });
    t.diagnostic(JSON.stringify({ screenshots: paths }));
  }

  for (const [scene, gate, reason, label, action] of [
    ['untrusted', { trusted: false }, 'Trust this workspace so that AIRK can work in it.', 'Manage Workspace Trust', 'trust-workspace'],
    ['native-off', { nativeEnabled: false }, 'Turn on native execution so that VS Code can use AIRK Service.', 'Enable Native Execution', 'enable-native-execution'],
    ['missing', { service: 'not_installed' }, 'Install AIRK Service to index and search your folders.', 'Install AIRK Service', 'install-service'],
    ['stopped', { service: 'stopped' }, 'Start AIRK Service to search and manage your indexes.', 'Start AIRK Service', 'start-service'],
  ]) {
    await show({ screen: 'indexes', ready: { ...ready, ...gate } });
    await contains(reason);
    await contains('Your indexes appear here.');
    assert.equal(await browser.evaluate(panel + '.innerText.includes("Check the local service")'), false);
    await press(button(label));
    assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'setup-action', action });
    await capture('editor-setup-notice-' + scene);
    if (scene !== 'stopped') {
      await show({ ready: { ...ready, ...gate } });
      await contains(reason);
      await see(button(label) + '?.disabled === false');
      await capture('editor-setup-overview-' + scene);
    }
  }

  for (const [service, reason, recovery] of [
    ['checking', 'Checking AIRK Service…', false],
    ['updating', 'AIRK Service is being updated. Wait for setup to finish.', false],
    ['unverified', 'AIRK could not verify the installed service.', true],
    ['incompatible', 'This version of AIRK Service cannot connect to this extension.', true],
    ['refused', 'AIRK Service refused the connection.', true],
  ]) {
    await show({ screen: 'indexes', ready: { ...ready, service } });
    await contains(reason);
    assert.equal(await browser.evaluate(button('Service and recovery') + ' !== undefined'), recovery);
    await capture('editor-setup-notice-' + service);
  }

  await show({ screen: 'jobs', ready: { ...ready, service: 'stopped' } });
  await contains('Recent jobs and logs appear here.');
  await capture('editor-setup-jobs-stopped');

  await show({ ready: { ...ready, service: 'stopped' } });
  await contains('Setup checklist');
  await contains('When AIRK Service is running.');
  await contains('Not checked yet.');
  await see(button('Start AIRK Service') + '?.disabled === false');
  await capture('editor-setup-overview-stopped');
  await t.test('The next action fills the third column and stacks under the muted note at 600 px', async () => {
    const actions = '[...document.querySelectorAll(".management-setup-action button")]';
    assert.deepEqual(await browser.evaluate(actions + '.map(x => [x.textContent.trim(), x.classList.contains("wk-primary")])'),
      [['Start AIRK Service', true], ['Agents', false]]);
    assert.equal(await browser.evaluate(actions + '.every(x => x.getBoundingClientRect().left === '
      + actions + '[0].getBoundingClientRect().left)'), true);
    assert.notEqual(await browser.evaluate('getComputedStyle(' + actions + '[0]).backgroundColor'),
      await browser.evaluate('getComputedStyle(' + actions + '[1]).backgroundColor'));
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 600, height: 900, deviceScaleFactor: 1, mobile: false });
    await see('innerWidth === 600');
    assert.equal(await browser.evaluate(actions
      + '.every(x => x.getBoundingClientRect().top > x.closest("li").querySelector(".management-setup-status").getBoundingClientRect().bottom)'), true);
    await browser.call('Emulation.clearDeviceMetricsOverride');
  });
  await show({ screen: 'indexes', ready: { ...ready, service: 'stopped' }, lifecycle: { action: 'start', phase: 'pending' } });
  await contains('AIRK Service is starting.');
  await see(button('Starting AIRK Service…') + '?.disabled === true');
  await capture('editor-setup-notice-starting');

  const observed = { folderOpen: true, checking: false, outdated: false, starting: false };
  // Deliver the Overview read only after the waiting state is visible.
  await show({ busy: true, setup: { ...observed, checking: true, facts: {} } });
  await contains('Checking AIRK Service…');
  await capture('editor-setup-overview-checking');
  await show({ observations: [{ operation: 'service.health', ok: false, output: {}, input: {},
    retryable: false, capturedAt: '2026-12-10T00:00:00.000Z' }], setup: { ...observed, facts: {} } });
  await contains('AIRK could not check the service.');
  await capture('editor-setup-overview-health-unavailable');
  await show({ setup: { ...observed, facts: { indexCount: 1, textReady: 'building',
    textFilesDone: 96, textFilesTotal: 312, projectHasIndex: true, windowScopeReady: true } } });
  await contains('Reading files 96 of 312.');
  await t.test('Meaning-based search reports known progress during text indexing', async () => {
    assert.match(await browser.evaluate(panel + '.innerText'), /Not ready yet[.]/);
  });
  await t.test('The active index shows the primary View progress action', async () => {
    assert.equal(await browser.evaluate(button('View progress') + '.classList.contains("wk-primary")'), true);
  });
  await press(button('View progress'));
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'setup-action', action: 'view-progress' });
  await capture('editor-setup-overview-indexing');
  await show({ setup: { ...observed, outdated: true, facts: { indexCount: 1, textReady: 'building',
    textFilesDone: 96, textFilesTotal: 312 } } });
  await contains('Setup information may be out of date.');
  assert.equal(await browser.evaluate(button('View progress') + ' === undefined'), true);
  await capture('editor-setup-overview-outdated');

  await show({ setup: { ...observed, folderOpen: false, facts: { indexCount: 0 } } });
  await contains('No folder is open.');
  await press(button('Add a folder'));
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'setup-action', action: 'add-folder' });
  await capture('editor-setup-overview-no-folder');
  await show({ setup: { ...observed, facts: { indexCount: 1, textReady: 'ready', projectHasIndex: false } } });
  await contains('No project covers this folder.');
  await press(button('Choose folders for this window'));
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'screen', screen: 'workspace' });
  await capture('editor-setup-overview-no-project');

  const completeSetup = { ...observed, projectName: 'Beacon Atlas', facts: { indexCount: 1, textReady: 'ready',
    vectorsReady: 'ready', projectHasIndex: true, windowScopeReady: true, agentConnected: true } };
  const health = { operation: 'service.health', ok: true, output: {}, input: {},
    retryable: false, capturedAt: '2026-12-10T00:00:00.000Z' };
  const workbenchButton = button('Open Workbench');
  await t.test('Completed setup requires current health before offering Open Workbench', async () => {
    await show({ setup: completeSetup, observations: [], busy: true });
    await contains('Checking AIRK Service…');
    assert.equal(await browser.evaluate(workbenchButton), undefined);
    assert.doesNotMatch(await browser.evaluate(panel + '.innerText'), /is ready to search/);
    await capture('editor-setup-overview-health-recheck');

    await show({ setup: completeSetup, observations: [{ ...health, ok: false }] });
    await contains('AIRK could not check the service.');
    assert.equal(await browser.evaluate(workbenchButton), undefined);
    assert.doesNotMatch(await browser.evaluate(panel + '.innerText'), /is ready to search/);
    await capture('editor-setup-overview-health-failed-complete');
  });

  await show({ setup: completeSetup, observations: [health] });
  await contains('Beacon Atlas is ready to search.');
  await contains('Local scoring model is verified (optional)');
  await press(button('Open Workbench'));
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'open-workbench' });
  await capture('editor-setup-overview-ready');

  const project = { ...observed, projectName: 'Beacon Atlas' };
  const indexed = { indexCount: 1, textReady: 'ready', projectHasIndex: true, windowScopeReady: true };
  const note = label => '[...document.querySelectorAll(".management-setup-list li")].find(row => row.firstElementChild.textContent.startsWith('
    + JSON.stringify(label) + ')).querySelector(".management-setup-status")';
  const scoringNote = note('Local scoring model');
  const agentNote = note('An agent is installed');
  const connectionNote = note('Your agent can reach');
  const vectorNote = note('Meaning-based search');
  const checkNote = (selector, text) => see(selector + '?.textContent === ' + JSON.stringify(text));

  await show({ setup: { ...project, meaningSearch: 'not_ready', facts: { ...indexed, agentConnected: false } },
    overview: { scoring: 'checking' } });
  await checkNote(scoringNote, 'Checking local scoring…');
  await checkNote(agentNote, 'Check this on the Agents page.');
  await checkNote(connectionNote, 'No agent is connected.');
  await checkNote(vectorNote, 'Not ready yet.');
  const agentsAction = connectionNote + '.nextElementSibling.querySelector("button")';
  assert.equal(await browser.evaluate(agentsAction + '.textContent.trim()'), 'Agents');
  await press(agentsAction);
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'screen', screen: 'agents' });
  await press('document.querySelector("#navigation button[aria-label=Help]")');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'open-guides' });
  await capture('editor-setup-overview-optional-checking');

  await show({ setup: { ...project, meaningSearch: 'not_set_up', facts: { ...indexed, agentConnected: false } },
    overview: { scoring: 'not_set_up', agents: [{ id: 'codex', state: 'not_signed_in' }] } });
  await checkNote(scoringNote, 'Not set up.');
  await checkNote(vectorNote, 'Not set up.');
  await checkNote(agentNote, 'Codex is not signed in.');
  await capture('editor-setup-overview-optional-unconfigured');

  await show({ setup: { ...project, facts: indexed },
    overview: { scoring: 'not_verified', agents: [{ id: 'codex', state: 'not_installed' }] } });
  await checkNote(scoringNote, 'Not verified yet.');
  await checkNote(agentNote, 'No agent with a sign-in check was found.');
  await checkNote(connectionNote, 'Not checked yet.');
  await checkNote(vectorNote, 'Not checked yet.');
  await capture('editor-setup-overview-optional-unverified');

  await show({ setup: { ...project, connectedAgent: 'codex', facts: { ...indexed, agentConnected: true, vectorsReady: 'ready' } },
    overview: { scoring: 'verified', agents: [{ id: 'codex', state: 'ready' }] } });
  await checkNote(scoringNote, 'Done');
  await checkNote(agentNote, 'Codex is signed in.');
  await checkNote(connectionNote, 'Codex is connected.');
  await checkNote(vectorNote, 'Done');
  assert.equal(await browser.evaluate('[' + [scoringNote, agentNote, connectionNote, vectorNote].join(', ')
    + '].every(node => { const style = getComputedStyle(node);'
    + ' return node.matches("strong") && Number(style.fontWeight) >= 600'
    + ' && style.color !== getComputedStyle(document.querySelector(".management-setup-list .muted")).color; })'), true);
  await capture('editor-setup-overview-optional-ready');

  await show({ setup: { ...project, facts: indexed }, overview: { agents: [] } });
  await checkNote(scoringNote, 'Not checked yet.');
  await checkNote(agentNote, 'Sign-in could not be confirmed.');
  assert.equal(await browser.evaluate(scoringNote + '.classList.contains("muted")'), true);
  await capture('editor-setup-overview-optional-unknown');

  await show({ screen: 'workspace', workspaceFolders: ['C:/Fixture/Beacon Atlas'],
    workspaceRevision: { namespace: 'b'.repeat(32), revision: 1 }, workspaceChoices: [] });
  await contains('No indexes are available yet');
  await press(button('Add this folder'));
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'setup-action', action: 'add-folder' });
  await capture('editor-setup-projects-empty');

  await show({ screen: 'service', ready: { ...ready, service: 'stopped' } });
  await see('document.querySelector("#title")?.textContent === "Service and recovery"');
  assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Set up AIRK"]\')'), null);
  await press('[...document.querySelectorAll("#navigation button")].find(button => button.getAttribute("aria-label") === "Help")');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'open-guides' });
});

test('Management scoring exposes loading, unavailable, ready, and error states with closed technical details', {
  skip: browserSkip,
}, async t => {
  const server = createServer((_, response) => response.writeHead(200, { 'Content-Type': 'text/html' }).end(html));
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => closeFixtureServer(server));
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  const { see, press } = person(browser);

  const origin = 'http://127.0.0.1:' + server.address().port;
  await browser.call('Page.navigate', { url: origin });
  await see('window.fixtureMessages.some(message => message.type === "ready")');
  assert.equal(await browser.evaluate('document.querySelectorAll("#navigation button").length'), 9);
  assert.equal(await browser.evaluate('document.querySelectorAll(".wk-title-bar [role=switch]").length'), 1);
  const state = {
    screen: 'scoring', busy: true, ready: { trusted: true, nativeEnabled: true, service: 'ready' },
    observations: [], workspaceChoices: [], workspaceFolders: [],
  };
  async function show(update) {
    Object.assign(state, update);
    await browser.evaluate('window.dispatchEvent(new MessageEvent("message", {data: {type: "state", state: ' + JSON.stringify(state) + '}}))');
  }
  const page = 'document.querySelector("#shared-management")';
  const captureDirectory = process.env.AIRK_MANAGEMENT_CAPTURE_DIR;
  const captureScenes = process.env.AIRK_MANAGEMENT_CAPTURE_SCENES?.split(',');
  const narrowFailures = [];
  async function captureScoring(scene) {
    narrowFailures.push(...await checkNarrowManagement(t, browser, scene, origin));
    if (!captureDirectory || (captureScenes && !captureScenes.includes(scene))) return;
    assert.equal(await browser.evaluate('document.querySelector("#navigation [aria-current=page]").textContent'), 'Local scoring status');
    t.diagnostic(JSON.stringify({ screenshots: await captureFixturePage(browser, { origin, directory: captureDirectory, scene }) }));
  }
  const includes = value => page + '?.innerText.includes(' + JSON.stringify(value) + ')';
  function read(output, ok = true) {
    return {
      id: 'scoring-read', operation: 'workbench.scoring_status', input: { argv: ['scoring', 'status', '--output', 'json'] },
      output, ok, capturedAt: '2026-12-10T00:00:00.000Z', retryable: false, ...(ok ? {} : { error: 'scoring_owner_required' }),
    };
  }

  await show({});
  await see(includes('Checking local scoring…'));
  await captureScoring('editor-scoring-loading');
  assert.equal(await browser.evaluate(page + '.querySelectorAll("input").length'), 0);

  const missing = { ...fixture.status, ...fixture.readiness.find(row => row.verification === 'missing') };
  await show({ busy: false, observations: [read(missing)] });
  await see(includes('Search is available in ordinary order.'));
  assert.equal(await browser.evaluate(page + '.querySelector("details.airk-technical-details").open'), false);
  assert.equal(await browser.evaluate(includes(missing.model_revision)), false);
  await captureScoring('editor-scoring-unavailable');
  await press(page + '.querySelector(".airk-technical-details summary")');
  const details = await browser.evaluate(page + '.querySelector(".airk-technical-details pre").textContent');
  assert.deepEqual(JSON.parse(details).output, missing);
  await press(page + '.querySelector(".airk-technical-details summary")');

  const ready = { ...fixture.status, search_enabled: true, verification: 'verified', availability: 'verified' };
  await show({ observations: [read(ready)] });
  await see(includes('Local scoring is ready'));
  assert.deepEqual(await browser.evaluate('[...' + page + '.querySelectorAll("input[type=checkbox]")].map(node => node.checked)'),
    [ready.search_enabled, ready.screen_context_enabled]);
  await captureScoring('editor-scoring');
  await press(page + '.querySelector(".airk-scoring-choice button")');
  await see(includes('Turn off sort passage search results'));
  await captureScoring('editor-scoring-review');
  const apply = '[aria-label="Review Sort passage search results"] button';
  await press(page + '.querySelector(' + JSON.stringify(apply) + ')');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.find(message => message.type === "scoring-setting")'),
    { type: 'scoring-setting', setting: 'search', enabled: false, expectedRevision: ready.configuration_revision });

  await show({ observations: [read({ code: 'scoring_owner_required' }, false)] });
  await see(page + '.querySelector("[role=alert]") !== null');
  assert.equal(await browser.evaluate(includes('scoring_owner_required')), false);
  assert.equal(await browser.evaluate(page + '.querySelector(".airk-technical-details").open'), false);
  await captureScoring('editor-scoring-error');

  await browser.call('Emulation.setDeviceMetricsOverride', { width: 600, height: 900, deviceScaleFactor: 1, mobile: false });
  await see('window.innerWidth === 600');
  assert.deepEqual(await browser.evaluate(`[...document.querySelectorAll('#navigation button')].map(button => ({
    label: button.getAttribute('aria-label'), tooltip: button.title,
    compact: getComputedStyle(button.querySelector('.mgmt-nav-label')).display === 'none'
      && button.querySelector('svg').getBoundingClientRect().width > 0,
  }))`), [
    'Overview', 'Projects', 'Indexes and sources', 'Jobs and logs', 'Service and recovery',
    'Agents', 'Settings', 'Folder defaults', 'Record settings', 'Local scoring status', 'Open Workbench', 'Help',
  ].map(label => ({ label, tooltip: label, compact: true })), 'the 600 px rail shows icons and retains the complete destination names');
  assert.equal(await browser.evaluate('document.querySelector("#navigation [aria-current=page]").getAttribute("aria-label")'), 'Settings');
  assert.equal(await browser.evaluate('document.querySelector("#management-settings [aria-current=page]").textContent'), 'Local scoring status');
  await press('document.querySelector(\'#navigation [aria-label="Open Workbench"]\')');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'open-workbench' });
  await press('[...document.querySelectorAll("#navigation button")].find(button => button.textContent === "Help")');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'open-guides' });
  assert.equal(await browser.evaluate('document.querySelector("[placeholder*=Topic]")'), null);
  assert.deepEqual(narrowFailures, [], 'all scoring states fit at 600 px');
});

test('Management mounts shared pages using scoped fixture responses and named controls', {
  skip: browserSkip,
}, async t => {
  const index = 'idx_' + '24'.repeat(16), set = 'prj_' + '15'.repeat(16), binding = '35'.repeat(32);
  const instance = '46'.repeat(16), namespace = '57'.repeat(16), job = '68'.repeat(32);
  const timestamp = 1796925600000;
  const folder = 'C:\\Projects\\Coastal Atlas';
  const settings = { schema: 'airk.settings/1', section: '', revision: '1234567890abcdef', entries: [
    { key: 'workbench.records.conversation.capture', value: 'outline' },
    { key: 'workbench.records.conversation.retention', value: 'days_90' },
  ] };
  const indexRow = { kind: 'index', value: { id: index, name: 'Coastal Atlas', tombstone: false,
    backing: { root: folder, binding }, definition_revision: 1, source_revision: 1, source_import: 'complete' } };
  const setRow = { kind: 'project', value: { id: set, name: 'Field guides', defaults_revision: 1, scope_revision: 1, definition_revision: 1 } };
  const source = 'src_' + '37'.repeat(16);
  const sourceRow = { kind: 'source', value: { id: source, index_id: index, owner: true, canonical_path: folder, aliases: [], enabled: true } };
  const running = { kind: 'job_running', job, job_kind: 'index', project: binding, sequence: 1, observed_unix_ms: timestamp };
  const status = { index_state: 'available', health: 'ok', files: 248, chunks: 1000, semantic_readiness: { state: 'ready' }, freshness: { state: 'idle' } };
  const replies = {
    'agents.endpoint': { status: 'agent_endpoint', endpoint: { url: 'http://127.0.0.1:9898/mcp', state: 'ready' }, manual: [] },
    'indexes.list': { status: 'projects', page: { revision: 1, projects: [], after: null } },
    'events.page': { status: 'events', page: { namespace, oldest_sequence: 1, snapshot_through: 1, events: [running] } },
    'requests.list': { status: 'requests', pending: [] },
    'scope.defaults': { status: 'workspace_scope_defaults', entries: [] },
    'logs.recent': { status: 'logs', page: { records: [{ kind: 'service_started', observed_unix_ms: timestamp }], tail_truncated: false } },
    'storage.inventory': { status: 'storage_inventory', inventory: { locations: [{ path: 'C:/Fixture AIRK storage', bytes: 2048, complete: true }] } },
    'storage.purge_plan': { status: 'storage_purge_plan', plan_digest: '7b'.repeat(32), plan: {
      path: 'C:/Fixture AIRK storage/cache', files: [{ relative: 'reviewed.tmp', bytes: 12 }, { relative: 'cleanup.tmp', bytes: 8 }], truncated: false } },
    'catalog.policy_status': { status: 'catalog_policy_status', index_id: index,
      snapshot: { operation_id: '35'.repeat(16), policy: { denies: [] } } },
    'service.health': { status: 'health', observation: { instance } },
    'service.resources': { status: 'resources', observation: { configuration: { query_concurrency: 2 }, running_jobs: 1 } },
  };
  const rebuildRequired = { ...status, index_state: 'unavailable', index_error: {
    code: 'vector_engine_reindex_required', collection: 'coastal-atlas', expected_engine: 'candle-cpu',
    indexed_revision: 'airk-r1:79bfd9a098a3b500afde39b3d79a0305:4:614df4ccbc98515c1da95b5e37b49c9dc4d7aaf44cecea857b0b9aefdeffc476',
    retryable: false, action: 'reindex', message: 'This index was built with a previous vector engine. Open Management and reindex it to search again.',
  } };
  const operationId = '63'.repeat(16);
  const additional = 'C:/Field Archive';
  const before = { primary_root: folder, aliases: {} };
  const after = { primary_root: folder, aliases: { archive: additional } };
  const request = { operation: { operation: 'begin_index_source_change', id: index, plan: {
    before, after, configuration: { configuration: { operation: 'add_root', alias: 'archive', path: additional } },
  } } };
  const sourceObservation = { begin: { request, metadata: { operation_id: operationId } },
    job: { state: 'running' }, configuration_result: null, completion: null };
  Object.assign(replies, {
    'indexes.prepare_configuration': { status: 'configuration_prepared', request: {
      incarnation: instance, settings: '82'.repeat(32), configuration: { operation: 'vectors', enabled: true },
    } },
    'catalog.pending_source': { status: 'catalog_pending_source_change', index_id: index, observation: sourceObservation },
    'catalog.source_observation': { status: 'catalog_source_change_observation', observation: {
      ...sourceObservation, job: { state: 'succeeded' }, configuration_result: { status: 'configuration_applied' },
    } },
    'catalog.source_resolve': { status: 'catalog_source_change_resolved', observation: {
      ...sourceObservation, job: { state: 'succeeded' }, completion: { schema: 1 },
    } },
    'catalog.policy_status': { status: 'catalog_policy_status', index_id: index, snapshot: {
      operation_id: operationId, policy: { roots: [{ id: source, canonical_path: folder }],
        positive_includes: null, denies: [{ source_root_id: source, kind: 'subtree', path: 'drafts' }] },
      application: null,
    }, job: { state: 'failed' } },
    'catalog.policy_resume': { status: 'catalog_policy_resumed', index_id: index, accepted_job_id: '64'.repeat(32),
      job: { id: '64'.repeat(32), state: 'pending' }, snapshot: { application: null } },
    'catalog.policy_resume_receipt': { status: 'catalog_policy_resume_receipt', index_id: index, operation_id: operationId,
      receipt: { job: { id: '64'.repeat(32), state: 'failed' }, result: null }, expired: false },
    'catalog.retirement_evidence': { status: 'catalog_index_retirement_evidence', index_id: index, evidence: null },
    'catalog.source_draft': { status: 'catalog_source_mutation_draft', draft: { request,
      preview_digest: '74'.repeat(32), preview: { before: [], after: [] } } },
    'catalog.apply': { status: 'catalog_applied', receipt: { schema: 1, operation_id: operationId } },
    'catalog.receipt': { status: 'catalog_receipt', receipt: null, fence: { state: 'pending' } },
  });
  const requests = { instance, namespace, indexRow, setRow, sourceRow, status, rebuildRequired, replies, empty: false };
  const bundled = html.replace('window.fixtureMessages = [];', `
window.fixtureMessages = [];
window.managementFixture = ${JSON.stringify(requests)};
window.adminReply = function(message) {
  const f = window.managementFixture;
  if (!message.requestId) return;
  let result;
  if (message.type === 'management.catalog-export') result = JSON.stringify({ pages: [{ rows: [{ id: '1:/page/items/0', label: 'Coastal Atlas' }] }] });
  else if (message.type === 'admin.session') result = { epoch: 1, serviceInstance: f.instance, pending: [] };
  else if (message.type === 'management.index-status') result = f.dropStatus ? undefined : { ok: true, output: { structuredContent: f.status, isError: false } };
  else if (message.type === 'admin.call') {
    let output = f.replies[message.operation] ?? {};
    if (message.operation === 'service.login_startup_status' && f.loginRefused) {
      result = { epoch: 1, current: true, reply: { httpStatus: 503, body: JSON.stringify({ schema: 'airk-admin/1',
        operation: message.operation, ok: false, error: { code: 'login_startup_unavailable', class: 'unavailable', retryable: true } }) } };
      window.dispatchEvent(new MessageEvent('message', { data: { type: 'management.admin-result', requestId: message.requestId, result } }));
      return;
    }
    // AIRK 1.9.0 has no such operation in Admin.
    if (message.operation === 'indexes.watch_state' && f.watching === undefined) {
      result = { epoch: 1, current: true, reply: { httpStatus: 404, body: JSON.stringify({ schema: 'airk-admin/1',
        operation: message.operation, ok: false, error: { code: 'admin_operation_unknown', class: 'not_found', retryable: false } }) } };
      window.dispatchEvent(new MessageEvent('message', { data: { type: 'management.admin-result', requestId: message.requestId, result } }));
      return;
    }
    if (message.operation === 'indexes.watch') f.watching = message.payload.body.configure_watch.enabled;
    if (message.operation === 'indexes.watch_state' || message.operation === 'indexes.watch') {
      output = { status: 'watch', project: f.indexRow.value.backing.binding, observation: { enabled: f.watching } };
    }
    if (message.operation === 'service.login_startup_uninstall' && f.holdLoginChange) {
      result = { epoch: 1, current: true, reply: { httpStatus: 503, body: JSON.stringify({ schema: 'airk-admin/1',
        operation: message.operation, ok: false, error: { code: 'service_request_outcome_unknown', class: 'unavailable', retryable: false } }) } };
      window.finishLoginChange = () => window.dispatchEvent(new MessageEvent('message', { data: {
        type: 'management.admin-result', requestId: message.requestId, result,
      } }));
      return;
    }
    if (message.operation === 'recovery.plan_create') {
      const request = message.payload.body;
      const preparation = '71'.repeat(16);
      output = request.prepared === preparation ? { status: 'plan', plan: { id: '72'.repeat(32) } }
        : request.acknowledged === preparation ? { acknowledged: preparation }
          : { preparation, receipt_operation: null };
    }
    if (message.operation === 'recovery.plan') output = { status: 'plan', plan: { id: '72'.repeat(32) } };
    if (message.operation === 'recovery.plan_items') {
      const { id, after } = message.payload.body.plan_items;
      output = { status: 'plan_items', page: { plan: { id },
        items: after === null ? [{ project: f.indexRow.value.backing.binding, phase: 'inspect_queued', action: null, availability: null }]
          : [{ project: '75'.repeat(32), phase: 'succeeded', action: 'verify', availability: 'read_only',
            outcome: { state: 'succeeded' } }],
        after: after === null ? '73'.repeat(32) : null } };
    }
    if (message.operation === 'catalog.page' && f.pausePrefill) {
      (f.heldPrefill ??= []).push(message);
      return;
    }
    if (message.operation === 'catalog.page') {
      const request = message.payload.body.catalog_page.request;
      const { kind } = request;
      const items = f.empty ? [] : kind === 'indexes' ? [f.indexRow] : kind === 'projects' ? [f.setRow] : kind === 'sources' ? [f.sourceRow]
        : kind === 'memberships' && f.hasProject ? [{ kind: 'membership', value: { index_id: f.indexRow.value.id, project_id: f.setRow.value.id } }] : [];
      const page = Number(request.after?.after ?? 0);
      const continuation = kind === 'indexes' && f.partialNames && page < 16
        ? { namespace: f.namespace, revision: 1, after: String(page + 1) } : null;
      output = { status: 'catalog_page', page: { namespace: f.namespace, revision: 1, items, continuation } };
    }
    if (message.operation === 'files.browse' && f.extraSource) {
      const path = message.payload.body.folder_browse.path;
      output = { listing: { schema: 1, path, breadcrumb: path ? [{ name: 'Reference material', path }] : [],
        entries: [], truncated: false, marks_complete: true } };
    }
    if (message.operation === 'catalog.detail') output = { status: 'catalog_detail', detail: { namespace: f.namespace, revision: 1,
      item: message.payload.body.catalog_detail.entity.id === f.setRow.value.id ? f.setRow : f.indexRow } };
    if (message.operation === 'catalog.source_draft' || message.operation === 'catalog.policy_resume') {
      result = { epoch: 1, current: true, reply: { httpStatus: 200, body: JSON.stringify({ schema: 'airk-admin/1', ok: true,
        operation: message.operation, review: '83'.repeat(16), result: output }) } };
    } else if (message.operation === 'indexes.configure') {
      result = { epoch: 1, current: true, reply: { httpStatus: 200, body: JSON.stringify({ schema: 'airk-admin/1', ok: true,
        operation: message.operation, result: { status: 'job', job: { id: '84'.repeat(32), state: 'running' } },
        request: { nonce: '85'.repeat(16), state: 'accepted' } }) } };
    } else if (message.operation === 'jobs.enqueue' && message.payload.body.enqueue?.kind === 'index') {
      result = { epoch: 1, current: true, reply: { httpStatus: 200, body: JSON.stringify({ schema: 'airk-admin/1', ok: true,
        operation: message.operation, result: { status: 'job', job: { id: '86'.repeat(32), state: 'pending' } },
        request: { nonce: '87'.repeat(16), state: 'accepted' } }) } };
    } else if (message.operation === 'catalog.index_setup_draft') {
      const { name, primary_root, data_root, collection, setup_watch } = message.payload.body.catalog_index_setup_draft.selection;
      const binding = 'ac'.repeat(32);
      output = { status: 'catalog_index_setup_draft', draft: { storage_action: 'create',
        preview_digest: '92'.repeat(32), request: { name, setup_watch,
          registration: { root: primary_root, data_root, binding, collection }, sources: [{ owner: true, canonical_path: primary_root }] } } };
      result = { epoch: 1, current: true, reply: { httpStatus: 200, body: JSON.stringify({ schema: 'airk-admin/1', ok: true,
        operation: message.operation, review: '42'.repeat(16), result: output }) } };
    } else if (message.operation === 'catalog.index_setup_apply') {
      const refusal = f.setupState === 'refused' || f.setupState === 'unknown';
      const httpStatus = f.setupState === 'refused' ? 403 : f.setupState === 'unknown' ? 503 : 200;
      const error = f.setupState === 'refused' ? { code: 'folder_not_readable', class: 'forbidden', retryable: false }
        : { code: 'catalog_index_setup_outcome_unknown', class: 'unavailable', retryable: false };
      const request = { nonce: '19'.repeat(16), state: f.setupState };
      result = { epoch: 1, current: true, reply: { httpStatus, body: JSON.stringify({ schema: 'airk-admin/1',
        operation: message.operation, ok: !refusal, ...(refusal ? { error } : { request, result: { status: 'catalog_index_setup_applied',
          receipt: { index_id: f.indexRow.value.id, stage: f.setupState === 'completed' ? 'ready' : 'prepared' } } }) }) } };
      if (f.pauseSetup) {
        window.completeSetup = () => window.dispatchEvent(new MessageEvent('message', { data: {
          type: 'management.admin-result', requestId: message.requestId, result,
        } }));
        return;
      }
    } else if (message.operation === 'catalog.index_setup_receipt') {
      output = { status: 'catalog_index_setup_receipt', receipt: { index_id: f.indexRow.value.id, stage: 'ready' } };
      result = { epoch: 1, current: true, reply: { httpStatus: 200, body: JSON.stringify({ schema: 'airk-admin/1', ok: true,
        operation: message.operation, result: output }) } };
    } else if (message.operation === 'jobs.enqueue' && message.payload.body.enqueue?.kind === 'rebuild') {
      result = { epoch: 1, current: true, reply: { httpStatus: 503, body: JSON.stringify({ schema: 'airk-admin/1', ok: false,
        operation: message.operation, error: { code: 'service_request_outcome_unknown', class: 'unavailable', retryable: false } }) } };
    } else result = { epoch: 1, current: true, reply: { httpStatus: 200, body: JSON.stringify({ schema: 'airk-admin/1', ok: true, operation: message.operation, result: output }) } };
  }
  const deliver = () => window.dispatchEvent(new MessageEvent('message', { data: { type: 'management.admin-result', requestId: message.requestId, result } }));
  if (message.operation === 'scope.defaults' && f.holdDefaults) f.heldDefaults.push(deliver);
  else deliver();
};
`).replace('window.fixtureMessages.push(message);', 'window.fixtureMessages.push(message); window.adminReply(message);');

  const server = createServer((_, response) => response.writeHead(200, { 'Content-Type': 'text/html' }).end(bundled));
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => closeFixtureServer(server));
  const browser = await browserHarness();
  t.after(async () => {
    try { await browser.close(); }
    finally { t.diagnostic(JSON.stringify({ browser_ownership: browser.observation })); }
  });
  const { see, press, type, choose } = person(browser);
  const origin = 'http://127.0.0.1:' + server.address().port;
  await browser.call('Page.navigate', { url: origin });
  await see('window.fixtureMessages.some(message => message.type === "ready")');
  const observation = (operation, output) => ({
    id: operation, operation, output, input: {}, ok: true, retryable: false, capturedAt: new Date(timestamp).toISOString(),
  });
  const baseline = {
    ready: { trusted: true, nativeEnabled: true, service: 'ready' }, busy: false, workspaceChoices: [],
    workspaceFolders: [folder], observations: [], serviceInstance: instance,
  };
  const panel = 'document.querySelector("#shared-management")';
  async function show(screen, state = {}) {
    await browser.evaluate('window.dispatchEvent(new MessageEvent("message", {data: {type: "state", state: '
      + JSON.stringify({ ...baseline, screen, ...state }) + '}}))');
  }
  const contains = text => see(panel + '?.innerText.includes(' + JSON.stringify(text) + ')');
  const click = (label, selector = '#shared-management button') => press('[...document.querySelectorAll(' + JSON.stringify(selector)
    + ')].find(button => button.checkVisibility() && !button.disabled && button.textContent.trim() === ' + JSON.stringify(label) + ')');
  const narrowFailures = [];
  async function capture(scene, expandedTechnicalDetails = false, focusText) {
    if (!expandedTechnicalDetails) assert.equal(await browser.evaluate(panel + '.innerText.includes(' + JSON.stringify(index) + ')'), false);
    assert.equal(await browser.evaluate('!!document.querySelector("#navigation [aria-current=page]")'), true);
    assert.equal(await browser.evaluate('document.querySelectorAll(".wk-title-bar [role=switch]").length'), 1);
    assert.equal(await browser.evaluate(`[...document.querySelectorAll('#shared-management button[aria-pressed=true].wk-primary')].every(button => {
      if (!button.getClientRects().length) return true;
      const other = button.parentElement.querySelector('button[aria-pressed=false].secondary');
      return !!other && getComputedStyle(button).backgroundColor !== getComputedStyle(other).backgroundColor;
    })`), true, 'the selected view must remain visually distinct without focus');
    narrowFailures.push(...await checkNarrowManagement(t, browser, scene, origin));
    const directory = process.env.AIRK_MANAGEMENT_CAPTURE_DIR;
    const scenes = process.env.AIRK_MANAGEMENT_CAPTURE_SCENES?.split(',');
    if (directory && (!scenes || scenes.includes(scene))) {
      const rules = ['editor-indexes-extraction-rules', 'editor-indexes-semantic-rules'].includes(scene);
      if (rules || focusText) {
        await browser.call('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
        if (rules) await browser.evaluate('document.querySelector(\'table[aria-label="Configured matching rules"]\').scrollIntoView({block: "center"})');
        else await browser.evaluate(`[...document.querySelectorAll('#shared-management h3, #shared-management h4, #shared-management p, #shared-management label, #shared-management dd')].find(node => node.getClientRects().length && node.textContent.includes(${JSON.stringify(focusText)}))?.scrollIntoView({ block: 'center' })`);
      }
      const fullPage = /^editor-(agents|overview|settings-rail)/.test(scene);
      try { t.diagnostic(JSON.stringify({ screenshots: await captureFixturePage(browser, { origin, directory, scene, fullPage }) })); }
      finally { if (rules || focusText) await browser.evaluate('window.scrollTo(0, 0)'); }
    }
  }

  await show('overview', { observations: [observation('service.health', {})], setup: {
    folderOpen: true, checking: false, outdated: false, starting: false, projectName: 'Coastal Atlas',
    facts: { indexCount: 1, textReady: 'ready', projectHasIndex: true, windowScopeReady: true },
  } });
  await contains('Coastal Atlas is ready to search.');
  await capture('editor-overview-ready');
  await show('overview', { ready: { ...baseline.ready, service: 'stopped' } });
  await contains('Start AIRK Service');
  await capture('editor-overview-stopped');
  await show('indexes');
  await press('document.querySelector(\'#navigation button[aria-label="Settings"]\')');
  await see('document.querySelector("#management-settings")?.checkVisibility()');
  await see('document.querySelector(\'#navigation button[aria-current="page"]\')?.getAttribute("aria-label") === "Indexes and sources"');
  await see('[...document.querySelectorAll("#management-settings button")].map(button => button.textContent).join(", ") === "Folder defaults, Record settings, Local scoring status"');
  assert.equal(await browser.evaluate('[...document.querySelectorAll("#navigation button svg")].every(icon => icon.checkVisibility())'), true);
  await capture('editor-settings-rail');
  await click('Folder defaults', '#management-settings button');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'screen', screen: 'workspace' });
  await show('workspace');
  await see('document.activeElement?.id === "workspace-defaults-heading"');
  await press('document.querySelector(\'#navigation button[aria-label="Settings"]\')');
  await see('!document.querySelector("#management-settings")');

  await browser.evaluate('window.managementFixture.empty = true');
  await show('indexes');
  await contains('Add your first folder');
  await contains('Your original files stay in place.');
  await contains('Open the setup guide');
  for (const label of ['Filter', 'Load more', '0 indexes', 'Export']) {
    assert.equal(await browser.evaluate(panel + '.innerText.includes(' + JSON.stringify(label) + ')'), false);
  }
  const messageCount = await browser.evaluate('window.fixtureMessages.length');
  await click('Open the setup guide');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.slice(' + messageCount + ').filter(message => message.type === "open-guides")'),
    [{ type: 'open-guides' }]);
  await capture('editor-indexes-empty');
  await browser.evaluate('window.managementFixture.empty = false');
  await show('jobs');
  await contains('Recent jobs');
  await contains('Coastal Atlas');
  await capture('editor-jobs');
  await press('document.querySelector(\'table[aria-label="Recent jobs"] tbody button\')');
  await click('View job logs');
  await contains('Clear job filter');
  await click('Clear job filter');
  await see('!' + panel + '.innerText.includes("Clear job filter")');
  await click('Jobs');
  await click('Logs');
  await see('!' + panel + '.innerText.includes("Clear job filter")');
  await click('Events');
  await contains('Recent events');
  await contains('1 event shown');
  await capture('editor-jobs-events');
  await click('Requests');
  await contains('Saved requests');
  await contains('No requests are waiting.');
  assert.equal(await browser.evaluate(panel + '.innerText.includes("0 saved requests")'), false);
  await capture('editor-jobs-requests');
  await click('Logs');
  await click('Check recent service logs');
  await contains('Service started');
  await capture('editor-jobs-logs');
  const previous = { instance: '32'.repeat(16), last_log_unix_ms: 42 };
  const exitRecord = { kind: 'previous_instance_ended_without_record', observed_unix_ms: timestamp, previous_exit: previous };
  await browser.evaluate('window.managementFixture.replies["logs.recent"] = ' +
    JSON.stringify({ status: 'logs', page: { records: [exitRecord] } }));
  await click('Check recent service logs');
  const previousNotice = 'previous service session ended without a recorded stop';
  await contains(previousNotice);
  const logDetails = '[...document.querySelectorAll("#shared-management details.airk-technical-details")]'
    + '.find(node => node.querySelector("pre")?.textContent.includes("previous_exit"))';
  await see(logDetails);
  assert.equal(await browser.evaluate('(' + logDetails + ').open'), false);
  await press('(' + logDetails + ').querySelector("summary")');
  assert.deepEqual(await browser.evaluate('JSON.parse((' + logDetails + ').querySelector("pre").textContent).result.envelope.result.page.records'),
    [exitRecord]);
  await press('(' + logDetails + ').querySelector("summary")');
  const folderPicker = '[...document.querySelectorAll("#shared-management label")].find(node => node.firstChild?.textContent.trim() === "Folder")?.querySelector("select")';
  await browser.evaluate('window.managementFixture.replies["indexes.list"].page.projects = ' +
    JSON.stringify([{ registration: { binding, root: folder, collection: 'coastal-atlas' }, paused: false }]));
  await show('agents');
  await show('jobs');
  await click('Logs');
  await see(folderPicker + '?.options.length > 1');
  await browser.evaluate('window.managementFixture.replies["logs.project_recent"] = ' +
    JSON.stringify({ status: 'scoped_logs', page: { project: binding, records: [] } }));
  await choose(folderPicker, binding);
  await click('Check folder logs');
  await contains('No recent log entries for Coastal Atlas.');
  assert.equal(await browser.evaluate(panel + '.innerText.includes(' + JSON.stringify(previousNotice) + ')'), false);
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.findLast(message => message.operation === "logs.project_recent").payload.body'),
    { scoped_logs: { request: { project: binding, limit: 32 } } });

  await browser.evaluate('window.managementFixture.replies["service.health"] = ' +
    JSON.stringify({ observation: { instance, previous_exit: previous } }));
  await show('service');
  await contains(previousNotice);
  const healthDetails = '[...document.querySelectorAll("#shared-management details.airk-technical-details")]'
    + '.find(node => node.querySelector("pre")?.textContent.includes("previous_exit"))';
  await see(healthDetails);
  assert.equal(await browser.evaluate('(' + healthDetails + ').open'), false);
  await press('(' + healthDetails + ').querySelector("summary")');
  assert.deepEqual(await browser.evaluate('JSON.parse((' + healthDetails + ').querySelector("pre").textContent).result.envelope.result.observation.previous_exit'),
    previous);
  await browser.evaluate('window.managementFixture.replies["service.health"] = ' + JSON.stringify({ observation: { instance } }));
  await show('jobs');
  await click('Usage');
  await contains('Show usage');
  await capture('editor-jobs-usage');
  await show('indexes');
  await contains('Coastal Atlas');
  const longSource = 'C:\\Synthetic data\\' + 'Fictional source directory\\'.repeat(8) + 'Coastal Atlas';
  await browser.evaluate('window.managementFixture.indexRow.value.backing.root = ' + JSON.stringify('\\\\?\\' + longSource));
  await click('Refresh');
  const sourceCell = 'document.querySelector(\'table[aria-label="Indexes"] .folder-path\')';
  await see(sourceCell + '?.innerText === ' + JSON.stringify(longSource));
  await capture('editor-indexes-long-source');
  await browser.evaluate('window.managementFixture.indexRow.value.backing.root = ' + JSON.stringify(folder));
  await click('Refresh');
  await browser.evaluate('window.managementFixture.partialNames = true');
  await show('jobs');
  await contains('Load more folders');
  await capture('editor-jobs-partial-folders');
  await click('Load more folders');
  await see('!' + panel + '.innerText.includes("Load more folders")');
  assert.equal(await browser.evaluate('window.fixtureMessages.findLast(message => message.operation === "catalog.page").payload.body.catalog_page.request.expected_catalog_revision'), 1);
  await browser.evaluate('window.managementFixture.partialNames = false');
  await show('indexes');
  await contains('Coastal Atlas');
  await contains('248');
  await capture('editor-indexes');
  // VS Code has no Projects destination, so its index library shows projects in place.
  await click('Projects');
  await contains('Member indexes');
  await contains('This project has no indexes, so there is nothing to search yet.');
  assert.equal(await browser.evaluate('[...document.querySelectorAll("#shared-management a[href]")].some(link => link.getAttribute("href").startsWith("/admin"))'), false);
  await click('Add index');
  const pickIndex = '[...document.querySelectorAll("#shared-management label")].find(node => node.getClientRects().length && node.firstChild?.textContent.trim() === "Index to add")?.querySelector("select")';
  await see(pickIndex);
  await choose(pickIndex, index);
  await contains('Field guides will be able to search this folder and its contents: ' + folder);
  await capture('editor-audit-member-folders', false, 'will be able to search this folder');
  await click('Cancel');
  await click('← Indexes and sources');
  const listDetails = '[...document.querySelectorAll("#shared-management summary")].find(node => node.textContent === "Details" && node.checkVisibility())';
  await press(listDetails);
  await press('document.querySelector("#shared-management .wb-export > summary")');
  await click('Select rows', '#shared-management .wb-export button');
  await contains('Filter rows on export');
  const exported = await browser.evaluate('window.fixtureMessages.findLast(message => message.type === "management.catalog-export").capture');
  assert.equal(exported.kind, 'catalog');
  assert.deepEqual(exported.selection, { mode: 'complete' });
  assert.equal(exported.pages[0].request.catalog_page.request.kind, 'indexes');
  assert.deepEqual(exported.pages[0].response.envelope.result.page.items, [indexRow]);
  await press('document.querySelector("#shared-management .wb-export > summary")');
  await press(listDetails);
  const filter = '#shared-management .filter-row input[type=search]';
  await type('document.querySelector(' + JSON.stringify(filter) + ')', 'no match');
  await contains('No index has a name like that');
  await capture('editor-indexes-filtered');
  await click('Clear filter');
  await contains('Coastal Atlas');
  // Choosing a page again drops the status reads under way. The row offers the read again.
  await browser.evaluate('window.managementFixture.dropStatus = true');
  await click('Refresh');
  await contains('Status unavailable');
  await browser.evaluate('window.managementFixture.dropStatus = false');
  await click('Check again');
  await contains('Ready');
  await browser.evaluate('window.managementFixture.status = window.managementFixture.rebuildRequired');
  await click('Refresh');
  await click('View rebuild options');
  await contains('Rebuild Coastal Atlas to search it again.');
  await contains('Review rebuild');
  assert.equal(await browser.evaluate('[...document.querySelectorAll("#shared-management h1")].length'), 0, 'VS Code prints the page name itself');
  // This window searches its own folders, so an index in no project can still be opened in the Workbench.
  await contains('Not in a project');
  await click('Open Workbench');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'open-workbench' });
  await browser.evaluate('window.managementFixture.hasProject = true');
  await click('Refresh');
  await contains('Field guides');
  await click('Open Workbench');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.findLast(message => message.type === "open-workbench")'),
    { type: 'open-workbench', projectId: set }, 'the index detail opens its admitted project');
  await browser.evaluate('window.managementFixture.hasProject = false');
  const openFold = async name => {
    const summary = '[...document.querySelectorAll("#shared-management summary")].find(node => node.textContent === ' + JSON.stringify(name) + ' && node.checkVisibility())';
    await press(summary);
  };
  await capture('editor-indexes-selected');
  for (const [label, expected] of [
    ['Sources', 'Edit sources'], ['Settings', 'Index settings'],
  ]) {
    await click(label);
    await contains(expected);
    await capture('editor-indexes-' + label.toLowerCase());
    if (label === 'Sources') {
      const sourceSection = '#shared-management section:not([hidden])';
      await contains(folder + '\\drafts');
      await contains('Excluded · folder and its contents');
      await click('Edit sources');
      const setField = (label, value) => type(`[...document.querySelectorAll('#shared-management label')]
        .find(item => item.checkVisibility() && item.firstChild?.textContent.trim() === ${JSON.stringify(label)})?.querySelector('input')`, value);
      await setField('Folder name in this index', 'archive');
      await setField('Folder path', additional);
      await click('Review source change');
      await contains('Add a source folder in Coastal Atlas');
      await contains('This folder is outside the index');
      await contains('Included after indexing');
      await contains(additional);
      await capture('editor-audit-source-review', false, 'This folder is outside the index');
      await type("document.querySelector('#shared-management form.confirm input')", 'Coastal Atlas');
      await click('Apply source change');
      await contains('AIRK recorded the source change.');
      await click('Check original request');
      await contains('Original request · Add a source folder in Coastal Atlas');
      await contains('The change is still pending.');
      assert.equal(await browser.evaluate('[...document.querySelectorAll(".airk-outcome")].some(node => node.innerText.includes("Original request · Add a source folder in Coastal Atlas") && node.innerText.includes("C:/Field Archive"))'), true);
      await capture('editor-audit-catalog-receipt', false, 'Original request · Add a source folder');
      await click('Check for a pending source change');
      await contains('Configuration job: Running.');
      await click('Check original source change');
      await contains('The configuration job finished. The folder update has yet to be confirmed.');
      await click('Resolve');
      await contains('AIRK confirmed the folder update.');
      await see('![...document.querySelectorAll("button")].some(node => node.textContent.trim() === "Resolve" || node.textContent.trim() === "Apply source change")');
      assert.doesNotMatch(await browser.evaluate(panel + '.innerText'), /Configuration job: Running|has yet to be confirmed|The change is still pending/);
      assert.deepEqual(await browser.evaluate('window.fixtureMessages.findLast(message => message.operation === "catalog.source_resolve").payload.body'),
        { catalog_source_change_resolve: { begin_operation: operationId } });
      await capture('editor-audit-source-resolution', false, 'AIRK confirmed the folder update.');
      // A second change is followed under its own identity, not the first one's.
      const secondOperation = '8c'.repeat(16);
      await browser.evaluate('window.managementFixture.replies["catalog.apply"].receipt.operation_id = ' + JSON.stringify(secondOperation));
      await setField('Folder name in this index', 'archive');
      await setField('Folder path', additional);
      await click('Review source change');
      await see('!!document.querySelector("#shared-management form.confirm input")');
      await type("document.querySelector('#shared-management form.confirm input')", 'Coastal Atlas');
      await click('Apply source change');
      await see('!document.body.innerText.includes("AIRK confirmed the folder update.")');
      await click('Check original source change');
      await contains('The configuration job finished. The folder update has yet to be confirmed.');
      assert.deepEqual(await browser.evaluate('window.fixtureMessages.findLast(message => message.operation === "catalog.source_observation").payload.body'),
        { catalog_source_change_observation: { begin_operation: secondOperation } });
      await openFold('Details');
      await click('Check source policy');
      await contains('Source policy for Coastal Atlas');
      await contains('All configured source folders are eligible');
      await contains('drafts');
      await contains('Policy job: Failed.');
      assert.equal(await browser.evaluate(`document.querySelector(${JSON.stringify(sourceSection + ' [aria-label="Observed source policy"]')})?.innerText.includes(${JSON.stringify(source)})`), false);
      await capture('editor-audit-source-policy', false, 'Included paths');
      await click('Resume policy change');
      await contains('Policy resume for Coastal Atlas');
      await contains('Policy job: Queued.');
      await click('Check original request', '#shared-management [aria-label="Source policy actions"] .row button');
      await contains('The resumed policy job failed. Check the current source policy before trying again.');
      assert.doesNotMatch(await browser.evaluate(panel + '.innerText'), /Policy job: Queued/);
      await capture('editor-audit-policy-receipt', false, 'Original policy request for Coastal Atlas');
      await browser.evaluate(`{
        const status = window.managementFixture.replies['catalog.policy_status'];
        status.job.state = 'succeeded';
        status.snapshot.application = { no_index: false, physical_cleanup_pending: false, observed_unix_ms: ${timestamp} };
      }`);
      await click('Check source policy');
      await see('[...document.querySelectorAll(".airk-outcome")].some(node => node.innerText.includes("Current source policy for Coastal Atlas") && node.innerText.includes("The policy was applied."))');
      await contains('The resumed policy job failed.');
      assert.doesNotMatch(await browser.evaluate(panel + '.innerText'), /Review resuming|Resume policy change|Check the current source policy before trying again/);
      assert.equal(await browser.evaluate('window.fixtureMessages.filter(message => message.operation === "catalog.policy_resume").length'), 1);
      await capture('editor-audit-policy-checked-again', false, 'Current source policy for Coastal Atlas');
      await browser.evaluate('window.managementFixture.replies["catalog.policy_status"].snapshot.application.physical_cleanup_pending = true');
      await click('Check source policy');
      await contains('The policy was applied. Storage cleanup is still pending.');
      await see('[...document.querySelectorAll(\'[aria-label="Source policy actions"] button\')].some(button => button.textContent.trim() === "Resume policy change" && !button.disabled)');
      await browser.evaluate(`{
        const receipt = window.managementFixture.replies['catalog.policy_resume_receipt'].receipt;
        receipt.job.state = 'succeeded';
        receipt.result = { no_index: false, physical_cleanup_pending: true, removed_artifacts: 2, observed_unix_ms: ${timestamp} };
      }`);
      await click('Check original request', '#shared-management [aria-label="Source policy actions"] .row button');
      await contains('The policy was applied. Storage cleanup is still pending.');
      assert.doesNotMatch(await browser.evaluate(panel + '.innerText'), /publication was not reported|The resumed policy job failed/);
    }
    if (label === 'Settings') {
      const row = name => '[...document.querySelectorAll("#shared-management .setting")].find(node => node.checkVisibility() && node.querySelector("strong").textContent === ' + JSON.stringify(name) + ')';
      const shown = name => '(() => { const row = ' + row(name) + '; return row && [row.children[1].textContent, ...[...row.querySelectorAll("button")].map(button => button.textContent)].join(" | "); })()';
      // A service that refuses this read leaves its row unreported and the rest of the page as it was.
      await see(shown('Watch for file changes') + ' === "Not reported | Stop watching… | Start watching… | Refresh"');
      assert.deepEqual(await browser.evaluate('[...document.querySelectorAll("#shared-management [role=alert]")].filter(node => node.checkVisibility()).map(node => node.textContent)'), []);
      assert.equal(await browser.evaluate('window.fixtureMessages.findLast(message => message.operation === "indexes.watch_state").payload.body.watch.project'), binding);
      const document = { primary_root: folder, configured: {}, indexed: {}, generation: 8, pending_index: false };
      await browser.evaluate('window.managementFixture.replies["usage.document"] = ' + JSON.stringify({ status: 'usage_document', document }));
      await openFold('Details');
      await click('Check settings');
      await contains('Source folders for Coastal Atlas');
      await contains('Indexed version');
      await capture('editor-indexes-settings-observed');
      const setting = '[...document.querySelectorAll("#shared-management label")].find(label => '
        + 'label.firstChild?.textContent.trim() === "Setting to check")?.querySelector("select")';
      const chooseSetting = async (value, document) => {
        await browser.evaluate('window.managementFixture.replies["usage.document"] = ' + JSON.stringify({ status: 'usage_document', document }));
        await choose(setting, value);
        await click('Check settings');
      };
      const matches = 'document.querySelector(\'table[aria-label="Configured matching rules"] tbody\')';
      await chooseSetting('extraction_policy', { configured_detail: 'balanced', published_detail: 'balanced', pending_reindex: true,
        policy: { rules: [{ adapter_id: 'cpp', case_sensitive: true,
          selector: { kind: 'scoped', prefix: 'manual', basename: 'shared.h', suffix: '.h' } }] },
        adapters: [{ profile: { adapter_id: 'cpp', language: 'cpp' } }] });
      await see(matches + '?.rows.length === 1');
      assert.deepEqual(await browser.evaluate('[...(' + matches + ').querySelectorAll("li")].map(row => row.textContent)'),
        ['Folder: manual', 'File name: shared.h', 'File ending: .h', 'Case-sensitive match']);
      await contains('Extract as C++');
      await capture('editor-indexes-extraction-rules');
      await chooseSetting('vector_selection', { pending_reindex: false, policy: {
        exclusions: [{ id: 'internal-exclusion', path_prefix: 'drafts', suffix: '.txt', language: 'text' }],
        inclusions: [{ id: 'internal-inclusion', basename: 'overview.md' }],
      } });
      await see(matches + '?.rows.length === 2');
      assert.deepEqual(await browser.evaluate('[...(' + matches + ').rows].map(row => row.cells[1].textContent)'),
        ['Exclude from meaning-based search', 'Include in meaning-based search']);
      assert.equal(await browser.evaluate(matches + '.innerText.includes("internal-")'), false);
      await capture('editor-indexes-semantic-rules');
      await chooseSetting('extraction_policy', { configured_detail: 'balanced', pending_reindex: false, policy: { rules: [] } });
      await contains('No matching rules are configured.');
      assert.equal(await browser.evaluate(matches), null);
      await capture('editor-indexes-no-rules');
      await openFold('Details');
      // This fixture does not report the meaning-based search setting, so both changes stay available.
      await click('Turn on…');
      await contains('Turn on meaning-based search');
      await contains('This applies the next time AIRK indexes this folder.');
      await see('[...document.querySelectorAll("#shared-management button")].some(button => button.textContent === "Apply setting")');
      assert.deepEqual(await browser.evaluate('window.fixtureMessages.findLast(message => message.operation === "indexes.prepare_configuration").payload.body'),
        { prepare_configuration: { project: binding, draft: { operation: 'vectors', enabled: true } } });
      await capture('editor-audit-semantic-review', false, 'This applies the next time AIRK indexes this folder.');
      await click('Apply setting');
      await contains('Turn on meaning-based search for Coastal Atlas');
      await contains('Configuration job: Running.');
      await click('Update the index…');
      assert.equal(await browser.evaluate('window.fixtureMessages.some(message => message.operation === "jobs.enqueue")'), false);
      await click('Update the index');
      await contains('Index update queued for Coastal Atlas');
      await capture('editor-audit-job-phase', false, 'Index update queued for Coastal Atlas');
      assert.deepEqual(await browser.evaluate('window.fixtureMessages.findLast(message => message.operation === "jobs.enqueue").payload.body'),
        { enqueue: { project: binding, kind: 'index' } });
      // A service that answers shows one state and its one action, read again after each change.
      await browser.evaluate('window.managementFixture.watching = true');
      await press('[...' + row('Watch for file changes') + '.querySelectorAll("button")].at(-1)');
      await see(shown('Watch for file changes') + ' === "On | Stop watching…"');
      await click('Stop watching…');
      await click('Stop watching');
      await see(shown('Watch for file changes') + ' === "Off | Start watching…"');
      await openFold('Advanced');
      await contains('Retiring this index removes it from every project and keeps its history.');
      await click('Check what will change');
      await contains('No earlier retirement was reported for this index.');
      await capture('editor-audit-retirement', false, 'Retire this index');
    }
  }
  await click('Overview');
  await click('Review rebuild');
  await contains('Rebuild Coastal Atlas');
  await capture('editor-indexes-review');
  assert.equal(await browser.evaluate('window.fixtureMessages.filter(message => message.operation === "jobs.enqueue").length'), 1);
  await click('Rebuild Coastal Atlas');
  await contains('Change could not be confirmed');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.filter(message => message.operation === "jobs.enqueue").map(message => message.payload.body)'),
    [{ enqueue: { project: binding, kind: 'index' } }, { enqueue: { project: binding, kind: 'rebuild' } }]);
  await capture('editor-indexes-unknown');
  await contains('Look for a Rebuild job for Coastal Atlas');
  await click('Open Jobs and logs');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'screen', screen: 'jobs' });
  await show('service');
  await contains('The service is running');
  await contains('Waiting indexes');
  const resourceFacts = '[...document.querySelectorAll("#shared-management dl dt")].filter(node => node.checkVisibility()).map(node => [node.innerText, node.nextElementSibling.innerText])';
  assert.deepEqual(await browser.evaluate(resourceFacts), [
    ['Concurrent evidence requests', '2'], ['Logical CPUs', 'Unavailable'], ['Resident workers', 'Unavailable'],
    ['Service memory in use', 'Unavailable'], ['System memory available', 'Unavailable'], ['System memory detected', 'Unavailable'],
    ['Running jobs', '1'], ['Waiting indexes', 'Unavailable'],
  ]);
  assert.equal(await browser.evaluate(panel + '.innerText.includes("Unavailable of Unavailable")'), false);
  await capture('editor-service');
  const signIn = '#shared-management details:has(>summary)';
  await click('Start AIRK when I sign in', signIn + ' > summary');
  await browser.evaluate('window.managementFixture.replies["service.login_startup_status"] = {status: "login_startup", login: {supported: true, registered: false}}');
  await click('Check status');
  await contains('Start at sign-in is Off.');
  await capture('editor-service-sign-in-off');
  await click('Turn on…');
  await contains('AIRK Service will start automatically the next time you sign in.');
  await capture('editor-service-sign-in-review');
  await click('Cancel');
  assert.equal(await browser.evaluate('window.fixtureMessages.some(message => message.operation === "service.login_startup_install")'), false);
  await browser.evaluate('window.managementFixture.replies["service.login_startup_status"] = {status: "login_startup", login: {supported: true, registered: true}}; window.managementFixture.holdLoginChange = true');
  await click('Check status');
  await contains('Start at sign-in is On.');
  await capture('editor-service-sign-in-on');
  await click('Turn off…');
  await contains('Turn off startup at sign-in');
  await capture('editor-service-sign-in-turn-off');
  await click('Turn off');
  await contains('Turning off start at sign-in…');
  await capture('editor-service-sign-in-changing');
  await browser.evaluate('window.finishLoginChange()');
  await contains('AIRK could not confirm the change. Check status before trying again.');
  assert.equal(await browser.evaluate(panel + '.innerText.includes("Turning off start at sign-in")'), false);
  assert.equal(await browser.evaluate(panel + '.innerText.includes("Turn off…")'), false);
  await capture('editor-service-sign-in-unknown');
  await browser.evaluate('window.managementFixture.replies["service.login_startup_status"] = {status: "login_startup", login: {supported: false, registered: false}}');
  await click('Check status');
  await contains('This service cannot manage startup at sign-in here.');
  assert.equal(await browser.evaluate(panel + '.innerText.includes("Start at sign-in is Off.")'), false);
  await capture('editor-service-sign-in-unavailable');
  await browser.evaluate('window.managementFixture.loginRefused = true');
  await click('Check status');
  await contains('Could not check the startup setting.');
  await capture('editor-service-sign-in-refused');
  await click('Check again', signIn + ' button');
  assert.equal(await browser.evaluate('window.fixtureMessages.at(-1).operation'), 'service.login_startup_status');
  await browser.evaluate('window.managementFixture.loginRefused = false');
  await click('Start AIRK when I sign in', signIn + ' > summary');
  await click('Review restart');
  await contains('Stop AIRK Service for restart');
  await capture('editor-service-restart-review');
  await click('Cancel');
  await click('Review stop');
  await contains('Stop AIRK Service');
  await capture('editor-service-stop-review');
  await click('Cancel');
  await click('Storage');
  await click('Check storage');
  await contains('2,048 bytes');
  await capture('editor-service-storage');
  await click('Review purge plan');
  const cleanupFiles = 'document.querySelector(\'table[aria-label="Files in this cleanup"] tbody\')';
  await see(cleanupFiles + '?.rows.length === 2');
  assert.deepEqual(await browser.evaluate('[...(' + cleanupFiles + ').rows].map(row => [...row.cells].map(cell => cell.textContent))'), [
    ['reviewed.tmp', '12 bytes', 'Remove file'], ['cleanup.tmp', '8 bytes', 'Remove file'],
  ]);
  await capture('editor-service-cleanup-files');
  await browser.evaluate('window.managementFixture.replies["indexes.list"].page.projects = ' +
    JSON.stringify([{ registration: { binding, root: folder, collection: 'coastal-atlas' }, paused: false }]));
  await click('Verification');
  await contains('Verification and recovery');
  await capture('editor-service-verification');
  const verificationFolder = '[...document.querySelectorAll("#shared-management label")].find(node => node.firstChild?.textContent.trim() === "Folder")?.querySelector("select")';
  await see(verificationFolder + '?.options.length > 1');
  await choose(verificationFolder, binding);
  await click('Review verification plan');
  await click('Prepare plan');
  await contains('The verification plan is available');
  await click('View planned checks');
  await contains('Showing the last planned checks AIRK read.');
  const checks = 'document.querySelector(\'table[aria-label="Last planned checks read"] tbody\')';
  await see(checks + '?.rows.length === 1');
  assert.deepEqual(await browser.evaluate('[...(' + checks + ').rows[0].cells].map(cell => cell.textContent)'),
    ['Coastal Atlas', 'Inspection queued', 'Not proposed yet', 'Not reported', 'Not recorded']);
  await capture('editor-service-verification-checks');
  await click('Load more');
  await see(checks + '?.rows.length === 2');
  assert.deepEqual(await browser.evaluate('[...(' + checks + ').rows].map(row => [...row.cells].map(cell => cell.textContent))'), [
    ['Coastal Atlas', 'Inspection queued', 'Not proposed yet', 'Not reported', 'Not recorded'],
    ['Unavailable index (refresh)', 'Completed', 'Verify index', 'Read-only check', 'Succeeded'],
  ]);
  assert.equal(await browser.evaluate(checks + '.innerText.includes(' + JSON.stringify('75'.repeat(32)) + ')'), false);
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.filter(message => message.operation === "recovery.plan_items").map(message => message.payload.body)'), [
    { plan_items: { id: '72'.repeat(32), after: null, limit: 32 } },
    { plan_items: { id: '72'.repeat(32), after: '73'.repeat(32), limit: 32 } },
  ]);
  await click('Service');
  await show('service', { serviceAdmin: { kind: 'reconnect' } });
  await contains('AIRK could not open the management session.');
  await capture('editor-service-reconnect');
  await click('Reconnect');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'service-reconnect' });
  const stopped = { ...baseline.ready, service: 'stopped' };
  await show('service', { ready: stopped, serviceInstance: undefined });
  await click('Service');
  await contains('The service has stopped.');
  await capture('editor-service-stopped');
  await click('Start AIRK Service');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'service-command' });
  await show('service', { ready: stopped, serviceInstance: undefined, lifecycle: { phase: 'pending', action: 'start' } });
  await contains('Starting AIRK Service…');
  await capture('editor-service-starting');
  await show('service', { lifecycle: { phase: 'done', action: 'start', failed: false, outcome: 'Start AIRK Service accepted.' } });
  await contains('Start AIRK Service accepted.');
  await contains('The service is running.');
  await capture('editor-service-start-accepted');
  await show('service', { observations: [
    observation('service.health', { status: 'health', observation: { instance } }),
    observation('requests.list', { status: 'requests', pending: [] }),
  ] });
  const exportPage = 'document.querySelector("#management-export")';
  await click('Export this page', '#management-export > summary');
  assert.deepEqual(await browser.evaluate('[...' + exportPage + '.querySelectorAll(\'select[aria-label="Export format"] option\')]'
    + '.map(option => option.textContent)'), ['JSON', 'Markdown']);
  const selectedScope = exportPage + '.querySelector(\'option[value="selected"]\')';
  await see(selectedScope + '?.disabled === true');
  await see(exportPage + '.innerText.includes("Tick one or more observations")');
  const firstExportRow = exportPage + '.querySelector("#management-export-items input")';
  await press(firstExportRow);
  await see(firstExportRow + '.checked && ' + selectedScope + '?.disabled === false');
  const startError = { code: 'service_start_refused', retryable: false, message: 'The fixture refused startup.' };
  await show('service', { ready: stopped, serviceInstance: undefined, lifecycle: { phase: 'done', action: 'start', failed: true,
    outcome: 'AIRK could not start the service. Check the service status before trying again.', diagnostic: startError } });
  await contains('Service could not start');
  assert.equal(await browser.evaluate(panel + '.innerText.includes("service_start_refused")'), false);
  assert.equal(await browser.evaluate(panel + '.querySelector(".airk-outcome details").open'), false);
  assert.deepEqual(JSON.parse(await browser.evaluate(panel + '.querySelector(".airk-outcome pre").textContent')), startError);
  await capture('editor-service-start-failed');
  const connectionCheck = '[aria-label="Agent check"]';
  const codexRow = 'li[aria-label="Codex"]';
  const copilotRow = 'li[aria-label="GitHub Copilot"]';
  const workspaceSelect = 'document.querySelector("#shared-management .agent-workspace-folder select")';
  const secondFolder = 'C:\\Projects\\Tide Almanac';
  const agentsList = observation('agents.list', { entries: [
    { agent: 'claude', file: folder + '\\.mcp.json', scope: 'project', status: 'ok' },
  ], checked: [folder + '\\.gemini\\settings.json'] });
  const checkedAgents = (codexSignIn = null) => observation('workbench.clients', { clients: [
    { adapter_id: 'codex', executable: 'C:\\Fixture\\codex.exe', available: !codexSignIn, status_label: codexSignIn },
    { adapter_id: 'claude', executable: 'C:\\Fixture\\claude.exe', available: true, status_label: null },
    { adapter_id: 'grok', executable: null, available: false, status_label: 'Client executable unavailable' },
  ] });
  const multiAgentState = { workspaceFolders: [folder, secondFolder], copilotRegistration: { state: 'not_enabled' },
    observations: [agentsList, checkedAgents()] };
  const checkButton = '[...document.querySelectorAll(' + JSON.stringify(connectionCheck + ' button')
    + ')].find(button => button.textContent.trim() === "Check installed agents and sign-in")';
  const rowConnect = (row = codexRow) => 'document.querySelector(' + JSON.stringify(row + ' button') + ')';
  const checkFailure = {
    ...observation('workbench.clients', null), ok: false,
    error: 'The fixture could not check its agent. Try again.',
    nativeError: { airkctl_error: 1, class: 'refused', code: 'fixture_agents_unavailable',
      message: 'The fixture could not check its agent. Try again.', retryable: false },
  };
  await show('agents', multiAgentState);
  await see(checkButton + '?.disabled === false');
  assert.equal(await browser.evaluate(checkButton + '.classList.contains("wk-primary")'), true);
  await contains("AIRK cannot check this agent's sign-in.");
  await contains('Off. Turn this on to make AIRK available to Copilot Chat.');
  const copilotState = 'document.querySelector(' + JSON.stringify(copilotRow + ' .agent-state') + ')';
  const copilotActions = 'document.querySelector(' + JSON.stringify(copilotRow + ' .agent-actions') + ')';
  await see(copilotState + '?.textContent.includes("Make AIRK available to Copilot in this window first.")');
  assert.equal(await browser.evaluate(copilotActions + '.textContent.includes("Make AIRK available")'), false);
  const connectionsPanel = '(' + checkButton + ').closest("section.panel")';
  assert.equal(await browser.evaluate(connectionsPanel + '.nextElementSibling?.getAttribute("aria-label")'), 'Copilot in this window');
  await press(checkButton);
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'agent-clients' });
  await show('agents', { ...multiAgentState, agentCheckPending: true });
  await see(checkButton + '?.disabled === true');
  await contains('Checking installed agents and sign-in…');
  await contains('Wait for the check to finish.');
  await contains('Connected · Signed in');
  await see(rowConnect() + '?.disabled === true');
  await see(workspaceSelect + '?.options.length === 2');
  await choose(workspaceSelect, secondFolder);
  await see(workspaceSelect + '.value === ' + JSON.stringify(secondFolder));
  await contains('Checking installed agents and sign-in…');
  await choose(workspaceSelect, folder);
  await see(workspaceSelect + '.value === ' + JSON.stringify(folder));
  await capture('editor-agents-checking');

  await show('agents', { ...multiAgentState, observations: [...multiAgentState.observations, checkFailure] });
  await contains(checkFailure.nativeError.message);
  await contains('Connected · Signed in');
  await capture('editor-agents-check-failed');
  await click('Try again', connectionCheck + ' button');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'agent-clients' });
  await show('agents', { ...multiAgentState, observations: [agentsList, checkedAgents('Sign in with codex login')] });
  await contains('Not connected · Sign-in needed');
  await contains('Run codex login in a terminal, then check again.');
  await see('document.querySelector(' + JSON.stringify(codexRow + ' code') + ')?.textContent === "codex login"');
  await capture('editor-agents-sign-in');
  await show('agents', multiAgentState);
  await contains('Not connected · Signed in');
  assert.equal(await browser.evaluate(panel + '.innerText.includes(' + JSON.stringify(checkFailure.nativeError.message) + ')'), false);
  assert.equal(await browser.evaluate(panel + '.innerText.includes("Checking installed agents and sign-in…")'), false);
  const other = '[...document.querySelectorAll("#shared-management summary")].find(summary => summary.textContent.trim() === "Other agents")';
  await press(other);
  await contains('Grok · Not found');
  await contains('The agent may still be installed. In AIRK Management in the browser, open Agents, select Find installed agents, then open Folders searched.');
  await press(other);

  assert.equal(await browser.evaluate(panel + '.innerText.includes("127.0.0.1")'), false);
  await capture('editor-agents');
  const codexSettings = 'document.querySelector("#shared-management button[aria-label=\\"Agent settings for Codex\\"]")';
  await browser.observed(codexSettings + ' != null');
  await browser.evaluate(codexSettings + '.click()');
  await contains('Codex settings');
  await contains('Skills');
  await contains('Activity recording');
  await contains('Policy');
  await contains("Check skills and permissions to see this agent's policy.");
  assert.equal(await browser.evaluate(panel + '.innerText.includes("Agent connections")'), false);
  await capture('editor-agents-codex-settings');
  await click('Check skills and permissions', '#shared-management button');
  const profileRequests = 'window.fixtureMessages.filter(message => message.type === "agent-skills" || message.type === "agent-level")';
  await browser.observed(profileRequests + '.length >= 2');
  assert.deepEqual(await browser.evaluate(profileRequests + '.slice(-2)'), [
    { type: 'agent-skills', agent: 'codex' },
    { type: 'agent-level', agent: 'codex' },
  ]);
  const policy = { acknowledgement_required: true, effective: 'full_access',
    policy: { agent: 'codex', full_access_acknowledged: false, saved_level: null, settings_revision: 'absent' },
    requested: { level: 'full_access', source: 'factory' },
    warning: 'Full access lets the agent edit files and run commands without asking.' };
  const skill = { skill: 'airk-workbench-search', activity: 'Search', topic: 'workbench-search', release: 'fixture',
    installed_release: null, status: 'absent', revision: 'first', actions: ['install'], detail: null };
  const inventory = { agent: 'codex', executable: 'fixture-codex', home: 'C:/Fixture User/.agents/skills',
    readers: ['codex', 'copilot', 'grok'], skills: [skill] };
  const permissionRead = observation('agents.permission', policy);
  permissionRead.input = { argv: ['settings', 'permission', 'codex', 'show'] };
  const skillsRead = observation('agents.skills', inventory);
  skillsRead.input = { argv: ['agents', 'skills', 'list', '--agent', 'codex'] };
  await show('agents', { observations: [permissionRead, skillsRead] });
  await click('Review Full access risk', '#shared-management button');
  await click('Acknowledge Full access risk', '#shared-management button');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'agent-level-change',
    update: { agent: 'codex', expected_revision: 'absent', change: { action: 'acknowledge_full_access' } } });
  await click('Review install', '#shared-management button');
  await click('Install Search', '#shared-management button');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'agent-skill-change',
    change: { agent: 'codex', skill: skill.skill, expected_revision: 'first', action: 'install' } });
  const acknowledged = { ...policy, acknowledgement_required: false,
    policy: { ...policy.policy, full_access_acknowledged: true, settings_revision: 'acknowledged' } };
  const removed = { ...inventory, skills: [{ ...skill, installed_release: 'fixture', status: 'current',
    revision: 'installed', actions: ['remove'] }] };
  await show('agents', { observations: [
    { ...permissionRead, output: acknowledged }, { ...skillsRead, output: removed },
  ] });
  await click('Review revoking acknowledgement', '#shared-management button');
  await click('Revoke Full access acknowledgement', '#shared-management button');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'agent-level-change',
    update: { agent: 'codex', expected_revision: 'acknowledged', change: { action: 'revoke_full_access' } } });
  await click('Review remove', '#shared-management button');
  await click('Remove Search', '#shared-management button');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'agent-skill-change',
    change: { agent: 'codex', skill: skill.skill, expected_revision: 'installed', action: 'remove' } });
  await click('Back to Agents', '#shared-management button');
  await contains('Agent connections');
  await show('agents', { observations: [
    observation('agents.list', { entries: [], checked: [folder + '\\.gemini\\settings.json'], findings: [], blockers: [] }),
    observation('workbench.clients', { clients: [{ adapter_id: 'codex', available: true, status_label: null }] }),
  ] });
  const geminiReason = 'Workbench does not support starting Gemini CLI. Use Google Antigravity (agy).';
  await contains(geminiReason);
  const geminiRow = 'document.querySelector(\'li[aria-label="Gemini CLI"]\')';
  await see(geminiRow + ' != null');
  assert.equal(await browser.evaluate(geminiRow + '.querySelectorAll("button, select, a[href]").length'), 0);
  await show('agents', { observations: [
    observation('agents.list', { entries: [], checked: [folder + '\\.mcp.json'], findings: [], blockers: [] }),
    observation('workbench.clients', { clients: [{ adapter_id: 'codex', available: true, status_label: null }] }),
  ] });
  await see(geminiRow + ' == null');
  await show('agents', multiAgentState);
  await click('Connect', codexRow + ' button');
  await contains('Add the AIRK entry to the Codex configuration.');
  await see('document.querySelector(\'li[aria-label="Codex"] [aria-label="Connect Codex"]\')?.checkVisibility()');
  await capture('editor-agents-review');
  await click('Cancel', codexRow + ' button');
  await see('document.activeElement === ' + rowConnect());
  await click('Connect', codexRow + ' button');
  await contains('Add the AIRK entry to the Codex configuration.');
  await choose(workspaceSelect, secondFolder);
  await see(workspaceSelect + '.value === ' + JSON.stringify(secondFolder)
    + ' && !document.querySelector(\'[aria-label="Connect Codex"]\')');
  await click('Connect', codexRow + ' button');
  await contains('Workspace folder: ' + secondFolder);
  await click('Connect', '[aria-label="Connect Codex"] button');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), {
    type: 'agent-connect', client: 'codex', project: secondFolder, reviewed: { folders: [folder, secondFolder] },
  });
  await choose(workspaceSelect, folder);
  await click('Review repairs');
  await contains('Check and repair AIRK entries');
  await capture('editor-agents-repair-review');
  await click('Cancel');
  await click('Review disconnection');
  await contains('Remove the matching AIRK connections');
  await capture('editor-agents-disconnect-review');
  await click('Cancel');

  const copilotRegistration = '[aria-label="Copilot in this window"]';
  const copilotSwitch = copilotRegistration + ' input[role="switch"]';
  await show('agents', { ...multiAgentState, copilotRegistration: undefined });
  await contains('AIRK has not checked Copilot registration in this window.');
  assert.equal(await browser.evaluate(panel + '.innerText.includes("Off. Turn this on")'), false);
  await capture('editor-agents-copilot-unobserved');
  await show('agents', { ...multiAgentState, copilotRegistration: undefined, copilotRegistrationPending: true });
  await browser.observed('document.querySelector(' + JSON.stringify(copilotSwitch) + ')?.disabled === true');
  await contains('Checking the Copilot connection…');
  await capture('editor-agents-copilot-checking');
  await show('agents', { ...multiAgentState, copilotRegistration: { state: 'untrusted' },
    ready: { ...baseline.ready, trusted: false } });
  await contains('This workspace must be trusted');
  assert.equal(await browser.evaluate(`(() => {
    const reason = 'Trust this workspace before changing agent connections.';
    const row = document.querySelector(${JSON.stringify(codexRow)});
    const batch = [...document.querySelectorAll('#shared-management button')].find(button => button.textContent === 'Review repairs').parentElement;
    return row.querySelector('.agent-actions button').disabled && row.querySelector('.agent-state').innerText.includes(reason)
      && [...batch.querySelectorAll('button')].every(button => button.disabled) && batch.innerText.includes(reason);
  })()`), true);
  await capture('editor-agents-copilot-untrusted');
  await click('Manage Workspace Trust');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'setup-action', action: 'trust-workspace' });
  await show('agents', { ...multiAgentState, copilotRegistration: { state: 'registration_disabled' } });
  await contains('AIRK registration is disabled in VS Code settings.');
  await capture('editor-agents-copilot-registration-off');
  await click('Open Settings');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'copilot-settings' });
  await show('agents', { ...multiAgentState, copilotRegistration: { state: 'service_not_ready' },
    ready: { ...baseline.ready, service: 'stopped' } });
  await contains('AIRK Service must be ready before it can be offered to Copilot.');
  await capture('editor-agents-copilot-service-stopped');
  const start = '[...document.querySelectorAll("#shared-management button")].filter(button => button.textContent === "Start AIRK Service")';
  assert.equal(await browser.evaluate(start + '.length'), 1);
  await click('Start AIRK Service');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'setup-action', action: 'start-service' });
  await show('agents', { ...multiAgentState, copilotRegistration: { state: 'installation_changed' } });
  await contains('The AIRK installation changed. Enable Copilot again for this window.');
  await capture('editor-agents-copilot-installation-changed');
  await show('agents', { ...multiAgentState, copilotRegistration: { state: 'endpoint_unavailable' } });
  await contains('AIRK could not verify the Copilot endpoint.');
  await capture('editor-agents-copilot-endpoint');
  await show('agents', { ...multiAgentState, copilotRegistration: { state: 'ready' } });
  await see('document.querySelector(' + JSON.stringify(copilotSwitch) + ')?.checked === true');
  await contains('AIRK is available to Copilot in this window.');
  await capture('editor-agents-copilot-ready');
  await press('document.querySelector(' + JSON.stringify(copilotSwitch) + ')');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'copilot-manage' });
  await show('agents', { ...multiAgentState, workspaceFolders: [] });
  await contains('Open a workspace folder to connect an agent');
  await contains('Open a folder first.');
  await capture('editor-agents-no-folder');
  await show('agents', { ...multiAgentState, ready: { ...baseline.ready, nativeEnabled: false } });
  await contains('Enable native execution before changing agent connections.');
  await see(rowConnect() + '?.disabled === true');

  const atlasA = 'C:\\' + 'Fictional long fixture parent\\'.repeat(8) + 'North\\Coastal Atlas';
  const atlasB = 'C:\\' + 'Fictional long fixture parent\\'.repeat(8) + 'South\\Coastal Atlas';
  const unique = 'C:\\' + 'Fictional long fixture parent\\'.repeat(8) + 'River Notes';
  await show('agents', { workspaceFolders: [atlasA, atlasB, unique] });
  await see(workspaceSelect + '?.options.length === 3');
  assert.deepEqual(await browser.evaluate('[...' + workspaceSelect + '.options].map(node => [node.text, node.value, node.title])'), [
    ['Coastal Atlas — North', atlasA, atlasA], ['Coastal Atlas — South', atlasB, atlasB], ['River Notes', unique, unique],
  ]);
  await choose(workspaceSelect, atlasB);
  assert.equal(await browser.evaluate(workspaceSelect + '.title'), atlasB);
  await capture('editor-agents-long-folder');
  await press(workspaceSelect + '.closest(".agent-workspace-folder").querySelector("summary")');
  await contains(atlasB);
  await capture('editor-agents-long-folder-path');

  const defaultsPanel = 'document.querySelector("[aria-labelledby=workspace-defaults-heading]")';
  const defaultFolder = defaultsPanel + '?.querySelector("input[type=text]")';
  const defaultProject = defaultsPanel + '?.querySelector(' + JSON.stringify('input[value="' + set + '"]') + ')';
  const defaultButton = label => '[...(' + defaultsPanel + '?.querySelectorAll("button") ?? [])].find(button => button.textContent.trim() === ' + JSON.stringify(label) + ')';
  const folderIs = value => see(defaultFolder + '?.value === ' + JSON.stringify(value));
  const heldDefaults = count => see('window.managementFixture.heldDefaults.length === ' + count);
  const settleDefaults = () => browser.evaluate('window.managementFixture.heldDefaults.shift()()');
  const withoutWrites = async () => assert.deepEqual(await browser.evaluate('window.fixtureMessages.filter(row => row.operation === "scope.default")'), []);
  const firstDefault = { folderDefault: { folder, sequence: 1 } };
  await browser.evaluate('window.managementFixture.holdDefaults = true; window.managementFixture.heldDefaults = []');
  await show('workspace', firstDefault);
  await heldDefaults(1);
  await folderIs(folder);
  await see('document.activeElement?.id === "workspace-defaults-heading"');
  await contains('Reading saved folder defaults');
  await see(defaultButton('Review folder default') + '?.disabled');
  await settleDefaults();
  await contains('No folder defaults are saved.');
  await withoutWrites();

  const folderDefaultCapture = process.env.AIRK_FOLDER_DEFAULT_CAPTURE;
  let folderDefaultSnapshot;
  if (folderDefaultCapture) {
    await see('location.origin === ' + JSON.stringify(origin) + ' && document.body.dataset.airkAppearance === "dark"');
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1280, height: 950, deviceScaleFactor: 1, mobile: false });
    await browser.evaluate('document.fonts.ready.then(() => new Promise(resolve => requestAnimationFrame(resolve)))');
    const screenshot = await browser.call('Page.captureScreenshot', { format: 'png' });
    folderDefaultSnapshot = Buffer.from(screenshot.data, 'base64');
    await browser.call('Emulation.clearDeviceMetricsOverride');
  }

  const typedDefault = 'C:\\Notes';
  await type(defaultFolder, typedDefault);
  await press(defaultProject);
  await show('workspace', { ...firstDefault, workspaceFolders: [folder, typedDefault] });
  await folderIs(typedDefault);
  await see(defaultProject + '?.checked');
  await press(defaultButton('Check again'));
  await heldDefaults(1);
  await folderIs(typedDefault);
  await settleDefaults();
  await see(defaultButton('Review folder default') + '?.disabled === false');
  await folderIs(typedDefault);
  await see(defaultProject + '?.checked');
  await press(defaultButton('Review folder default'));
  await see(defaultButton('Apply folder default'));

  await press(defaultButton('Check again'));
  await heldDefaults(1);
  await show('workspace', { folderDefault: { folder: atlasB, sequence: 2 } });
  await folderIs(atlasB);
  await heldDefaults(2);
  assert.equal(await browser.evaluate('Boolean(' + defaultButton('Apply folder default') + ')'), false);
  await browser.evaluate('window.managementFixture.heldDefaults.pop()()');
  await see(defaultProject + '?.disabled === false');
  await settleDefaults();
  await folderIs(atlasB);
  await press(defaultProject);
  await press(defaultButton('Review folder default'));
  await see(defaultButton('Apply folder default'));
  await press(defaultButton('Cancel'));
  await see('!(' + defaultButton('Apply folder default') + ')');
  await withoutWrites();

  await show('overview');
  await see('!(' + defaultsPanel + ')');
  await press('document.querySelector(\'#navigation [aria-label="Projects"]\')');
  await see('window.fixtureMessages.at(-1)?.screen === "workspace"');
  await show('workspace');
  await heldDefaults(1);
  await folderIs('');
  await browser.evaluate('window.managementFixture.holdDefaults = false');
  await settleDefaults();
  await contains('No folder defaults are saved.');
  await withoutWrites();
  if (folderDefaultSnapshot) {
    writeFileSync(folderDefaultCapture, folderDefaultSnapshot, { flag: 'wx' });
    t.diagnostic('Dark Folder defaults capture: ' + folderDefaultCapture);
  }

  await show('workspace', { workspaceChoices: [], workspaceFolders: [],
    workspaceRevision: { namespace, revision: 1 } });
  await contains('This window');
  await contains('Project scope is reviewed in the new window.');
  const selectedInWindow = 'document.querySelector(\'section[aria-label="This window"]\')';
  await see(selectedInWindow + '.innerText.includes("No indexes are available yet")');
  await click('Open folder');
  await see('window.fixtureMessages.some(message => message.type === "open-folder")');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.findLast(message => message.type === "open-folder")'), { type: 'open-folder' });
  assert.equal(await browser.evaluate(selectedInWindow + '.querySelectorAll("input:checked").length'), 0);

  await show('workspace', { workspaceChoices: [
    { kind: 'index', id: index, name: 'Coastal Atlas', folder, selected: true },
    { kind: 'set', id: set, name: 'Field guides', selected: false, memberNames: [folder] },
  ], workspaceRevision: { namespace, revision: 1 } });
  await contains('This window');
  await contains('Field guides');
  await contains('No folder defaults are saved.');
  await capture('editor-workspace');
  await press('document.querySelector(' + JSON.stringify('#shared-management input[value="' + set + '"]') + ')');
  await click('Review selection');
  await contains('Apply to this window');
  await capture('editor-workspace-review');
  await click('Cancel');
  await browser.evaluate('window.managementFixture.replies["scope.defaults"].entries = ' + JSON.stringify([
    { folder, index_ids: [index], index_set_ids: [set], applied_unix_ms: timestamp },
  ]));
  await click('Check again', '[aria-labelledby=workspace-defaults-heading] button');
  await click('Edit');
  await capture('editor-workspace-saved-defaults');
  await click('Review folder default');
  await contains('Apply folder default');
  await capture('editor-workspace-saved-default-review');
  await click('Cancel');
  await show('records', { observations: [
    observation('workbench.records.settings', settings),
    observation('workbench.records.settings.disclosure', { full_text: false }),
  ] });
  await contains('Conversation records');
  await contains('90 days');
  await capture('editor-records');
  await show('records', { observations: [
    observation('workbench.records.settings', settings),
    { ...observation('workbench.records.settings.disclosure', null), ok: false, error: 'settings_file_unreadable' },
  ] });
  await contains('AIRK could not check whether other local programs can read full saved-record text.');
  assert.equal(await browser.evaluate(panel + '.innerText.includes("Review access")'), false);
  await capture('editor-records-access-unavailable');
  await show('records', { observations: [observation('workbench.records.settings', settings)] });
  await contains('Conversation records');
  assert.equal(await browser.evaluate(panel + '.innerText.includes("Access by other local programs")'), false);
  const activity = '#shared-management details.panel';
  await press('document.querySelector(' + JSON.stringify(activity + ' > summary') + ')');
  await contains('Choose a folder to read saved activity');
  await capture('editor-records-activity-empty');
  const savedSession = '6a'.repeat(16);
  const activityScope = { window_scope_selection: { namespace, expected_catalog_revision: 1, index_ids: [index], project_ids: [set] },
    scope_identity: 'bd'.repeat(32) };
  const activityState = {
    workspaceChoices: [{ kind: 'index', id: index, name: 'Coastal Atlas', folder, selected: true }],
    recordActivityScope: activityScope,
  };
  const activityList = {
    ...observation('agents.sessions', { schema: 'airk.workbench.trail-sessions/1', index_id: index, sessions: [savedSession], next_after: null, scan_limited: false }),
    input: { index, selection: activityScope },
  };
  const trail = {
    ...observation('trail_query', { structuredContent: { schema: 'airk.workbench.trail-query/1',
      result: { status: 'found', recording: 'on', client_coverage: 'supported', disclosed_capture: 'outline', gaps: [], next_cursor: null,
        events: [{ row: { id: '8d'.repeat(16), observed_at_ms: timestamp, witness: { client: 'codex' }, event: { kind: 'command_launch' } } }] } } }),
    input: { selection: activityScope, request: { arguments: { recording_index: index, session: savedSession } } },
  };
  const activitySettings = observation('workbench.records.settings', settings);
  await show('records', { ...activityState, observations: [activitySettings] });
  await press('document.querySelector(' + JSON.stringify(activity + ' > summary') + ')');
  await contains('Check saved sessions');
  await click('Check saved sessions');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'agent-sessions', index });
  await show('records', { ...activityState, recordActivityPending: true, observations: [activitySettings] });
  await contains('Reading saved activity…');
  await capture('editor-records-activity-loading');
  const activityMetadata = { ...trail, input: { ...trail.input, request: { arguments: { ...trail.input.request.arguments, limit: 1 } } } };
  await show('records', { ...activityState, observations: [activitySettings, activityList, activityMetadata] });
  const sessionSelector = activity + ' label:nth-of-type(1) select';
  await see('document.querySelectorAll(' + JSON.stringify(sessionSelector) + ').length === 2');
  await choose('[...document.querySelectorAll(' + JSON.stringify(sessionSelector) + ')].at(-1)', savedSession);
  await click('Read activity');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'run-activity', index, session: savedSession });
  await show('records', { ...activityState, observations: [activitySettings, activityList, activityMetadata, trail] });
  await contains('Command started');
  await contains('Outcome not recorded.');
  assert.equal(await browser.evaluate(panel + '.innerText.includes(' + JSON.stringify(savedSession) + ')'), false);
  assert.equal(await browser.evaluate('document.querySelector(' + JSON.stringify(activity + ' .airk-technical-details') + ').open'), false);
  await capture('editor-records-activity-ready');
  const error = { ...trail, ok: false, error: 'scoped_read_unavailable' };
  await show('records', { ...activityState, observations: [activitySettings, activityList, activityMetadata, trail, error] });
  await contains('Could not load the result');
  await capture('editor-records-activity-error');

  const hooks = { ...observation('agents.hooks', { events: [{ event: 'SessionEnd', installed: true, current: true }] }),
    input: { argv: ['agents', 'hooks', 'status', '--client', 'codex'] } };
  const config = folder + '\\.vscode\\mcp.json';
  const recovery = {
    path: 'C:\\Fictional AIRK recovery\\.airk\\agent-edits\\v1\\17\\mcp.json.before',
    message: 'The recovery copy at C:\\Fictional AIRK recovery\\.airk\\agent-edits\\v1\\17\\mcp.json.before holds your earlier settings. '
      + 'When you no longer need the copy, you can delete its folder at C:\\Fictional AIRK recovery\\.airk\\agent-edits\\v1\\17.',
  };
  const agentEntry = { agent: 'copilot', scope: 'project', file: config, serverKey: 'airk', status: 'ok' };
  const connectionList = observation('agents.list', { entries: [...agentsList.output.entries, agentEntry], checked: agentsList.output.checked });
  const connect = { ...observation('agents.connect', { client: 'copilot', file: config, changed: true,
    hooks: { skipped: 'private diagnostic' }, recovery }), input: {
      argv: ['agents', 'connect', '--client', 'vscode', '--project-folder', folder] } };
  await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', {
    configurable: true, value: { writeText: async value => { window.copiedAgentRecoveryPath = value; } }
  }); window.copiedAgentRecoveryPath = undefined;`);
  await show('agents', { ...multiAgentState, copilotRegistration: { state: 'ready' } });
  await click('Connect', copilotRow + ' button');
  await contains('AIRK also tries to install user-level activity recording hooks.');
  await capture('editor-agents-connection-review');
  await click('Cancel');
  await show('agents', { ...multiAgentState, copilotRegistration: { state: 'ready' },
    agentDefaultOffer: { receipt: 'agents.connect', state: 'available' },
    observations: [checkedAgents('Sign in with codex login'), connect, connectionList] });
  await contains('Connection added');
  await contains('AIRK could not install the recording hooks');
  await contains('Restart GitHub Copilot so it reads the new configuration');
  await contains(recovery.message);
  await contains('Save this folder as the default scope');
  await see('document.querySelector(\'li[aria-label="GitHub Copilot"] [aria-label="Connection result"]\')?.checkVisibility()');
  const connectionOutcome = 'document.querySelector("[aria-label=\\"Connection result\\"]")';
  await see(connectionOutcome + '?.querySelector("details")?.open === false');
  assert.deepEqual(await browser.evaluate(`(() => {
    const frame = ${connectionOutcome};
    const message = frame.querySelector(':scope > .airk-outcome');
    return {
      frameBorder: getComputedStyle(frame).borderTopWidth,
      messageBorder: getComputedStyle(message).borderTopWidth,
      message: message.querySelector('h3').textContent,
      recoveryAction: [...frame.querySelectorAll('button')].some(button => button.textContent === 'Copy recovery path'),
      scopeOffer: [...frame.querySelectorAll('button')].some(button => button.textContent === 'Save this folder as the default scope'),
      details: [...frame.querySelectorAll('summary')].map(summary => summary.textContent),
    };
  })()`), {
    frameBorder: '1px', messageBorder: '0px', message: 'Connection added',
    recoveryAction: true, scopeOffer: true, details: ['Details'],
  });
  assert.deepEqual(JSON.parse(await browser.evaluate(connectionOutcome + '.querySelector(".airk-technical-details pre").textContent')).output.recovery, recovery);
  await capture('editor-agents-connection-confirmed');
  await capture('editor-agents-default-scope');
  await click('Copy recovery path', '[aria-label="Connection result"] button');
  await see('window.copiedAgentRecoveryPath === ' + JSON.stringify(recovery.path));
  assert.equal(await browser.evaluate('window.copiedAgentRecoveryPath'), recovery.path);
  assert.equal(await browser.evaluate(panel + '.innerText.includes("private diagnostic")'), false);
  const hooksRecovery = {
    path: 'C:/Fixture/agent-edits/v1/18/hooks.json.before',
    message: 'The earlier hooks are in C:/Fixture/agent-edits/v1/18/hooks.json.before.',
  };
  const connectedWithHooks = { ...connect, output: { ...connect.output,
    hooks: { changed: true, recovery: hooksRecovery } } };
  await show('agents', { ...multiAgentState, copilotRegistration: { state: 'ready' },
    agentDefaultOffer: { receipt: 'agents.connect', state: 'available' },
    observations: [checkedAgents('Sign in with codex login'), connectedWithHooks, connectionList] });
  await contains(hooksRecovery.message);
  const copies = `[...${connectionOutcome}.querySelectorAll('button')].filter(button => ['Copy recovery path', 'Copied'].includes(button.textContent))`;
  assert.equal(await browser.evaluate(copies + '.length'), 2);
  await browser.evaluate(copies + '.at(-1).click()');
  await see('window.copiedAgentRecoveryPath === ' + JSON.stringify(hooksRecovery.path));

  for (const [reason, status] of [
    ['conflict_retained', 'Compare the file with the kept copy'],
    ['outcome_unknown', 'The file may have changed'],
  ]) {
    const uncertainHooks = { ...connect, output: { ...connect.output,
      hooks: { skipped: 'Native hook edit detail', reason, detail: 'Native hook edit detail', file: 'C:/Fixture/hooks.json', manual: null } } };
    await show('agents', { ...multiAgentState, copilotRegistration: { state: 'ready' },
      observations: [checkedAgents('Sign in with codex login'), uncertainHooks, connectionList] });
    await contains(status);
    await contains('Connection added');
  }

  await show('agents', { ...multiAgentState, copilotRegistration: { state: 'ready' },
    agentDefaultOffer: { receipt: 'agents.connect', state: 'available' },
    observations: [checkedAgents('Sign in with codex login'), connect, connectionList] });
  await click('Save this folder as the default scope', copilotRow + ' button');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'agent-default', receipt: 'agents.connect' });
  await show('agents', { ...multiAgentState, observations: [connect, { ...connectionList, ok: false, output: null }] });
  await contains('AIRK could not check the current connections.');
  await click('Check connections again');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'refresh' });

  const manual = {
    client: 'vscode', scope: 'project', file: config, format: 'json',
    text: '{\n  "servers": {\n    "airk": {\n      "url": "http://127.0.0.1:9898/mcp"\n    }\n  }\n}\n',
  };
  const automaticPolicy = {
    reason: 'automatic_policy', file: config, detail: 'The parent folder has a package policy that requires a manual edit.', manual,
  };
  const manualRequired = {
    airkctl_error: 1, class: 'refused', code: 'agent_config_edit_refused',
    message: 'AIRK requires a manual connection edit for this configuration.', retryable: false, native: automaticPolicy,
  };
  const connectRefused = {
    ...observation('agents.connect', { code: manualRequired.code, result: { error: manualRequired } }),
    ok: false, error: manualRequired.message, nativeError: manualRequired,
    input: { argv: ['agents', 'connect', '--client', 'vscode', '--project-folder', folder] },
  };
  await show('agents', { ...multiAgentState, copilotRegistration: { state: 'ready' },
    observations: [...multiAgentState.observations, connectRefused, connectionList] });
  await see(copilotState + '?.textContent.includes("Existing connection")');
  await contains(automaticPolicy.detail);

  await show('agents', { ...multiAgentState, copilotRegistration: { state: 'ready' },
    observations: [checkedAgents(), connectRefused, agentsList] });
  await see(copilotState + '?.textContent.includes("Not connected")');
  await contains(automaticPolicy.detail);
  await contains(manual.file);
  await contains(manual.text);
  await capture('editor-agents-connect-refused');
  await click('Copy entry', '[aria-label="Connection result"] button');
  await see('window.copiedAgentRecoveryPath === ' + JSON.stringify(manual.text));

  const recoveryRequired = { ...manualRequired, native: { ...automaticPolicy, reason: 'recovery_copy_unavailable' } };
  await show('agents', { observations: [connectionList, { ...connectRefused, nativeError: recoveryRequired }] });
  await contains('Could not save a recovery copy');
  await contains('Save a copy of the configuration before editing it manually.');
  await contains(automaticPolicy.detail);
  await contains(manual.text);

  const unfamiliar = { ...manualRequired, message: 'AIRK declined this configuration change.',
    native: { ...automaticPolicy, reason: 'future_agent_reason' } };
  await show('agents', { observations: [connectionList, { ...connectRefused, nativeError: unfamiliar }] });
  await contains(unfamiliar.message);
  assert.equal(await browser.evaluate(panel + '.innerText.includes("future_agent_reason")'), false);
  assert.equal(await browser.evaluate(panel + '.innerText.includes(' + JSON.stringify(manual.text) + ')'), false);

  const reviewed = { entries: [agentEntry, { ...agentEntry, agent: 'codex', file: folder + '\\.codex\\config.toml' }] };
  const removalResult = { reviewedList: reviewed, result: { actions: [
    { file: config, serverKey: 'airk', changed: true, error: null, recovery },
    { file: reviewed.entries[1].file, serverKey: 'airk', changed: null, error: 'The configuration changed during review.' },
  ], blockers: [] } };
  const partial = { ...observation('agents.remove', removalResult), ok: false };
  await show('agents', { ...multiAgentState, observations: [...multiAgentState.observations, connectionList, partial] });
  await contains('Some connections still need attention');
  await contains('1 connection removed. 1 configuration needs follow-up.');
  await contains('Showing connections from the last successful check.');
  const outcomes = 'document.querySelector("table[aria-label=\\"Connection outcomes\\"]")';
  await see(outcomes + '?.rows.length === 3');
  assert.deepEqual(await browser.evaluate('[...(' + outcomes + ').tBodies[0].rows].map(row => [row.cells[0].textContent, row.cells[1].textContent])'),
    [['GitHub Copilot', 'Removed'], ['Codex', 'Could not change']]);
  await contains('The configuration changed during review.');
  await contains(recovery.message);
  await click('Copy recovery path', '[aria-label="Connection outcomes"] button');
  await see('window.copiedAgentRecoveryPath === ' + JSON.stringify(recovery.path));
  await capture('editor-agents-connection-partial');
  const repaired = observation('agents.repair', { reviewedList: reviewed, result: {
    actions: [{ file: config, serverKey: 'airk', changed: true, error: null, recovery }], blockers: [] } });
  await show('agents', { ...multiAgentState, observations: [connectionList, repaired] });
  await contains(recovery.message);
  await click('Copy recovery path', '[aria-label="Connection outcomes"] button');

  for (const [operation, reason, title, next] of [
    ['agents.repair', 'conflict_retained', 'Changed, but another edit happened at the same time',
      'Compare the file with the kept copy before changing it again.'],
    ['agents.remove', 'outcome_unknown', 'AIRK could not confirm the change',
      'The file may have changed. Check connections again before trying again.'],
  ]) {
    const receipt = 'Inspect C:/Private/agent-edits/receipt.json.';
    const result = { ...observation(operation, { reviewedList: reviewed, result: { actions: [
      { file: config, serverKey: 'airk', changed: null, reason, error: receipt },
    ], blockers: [] } }), ok: false };
    await show('agents', { ...multiAgentState, observations: [...multiAgentState.observations, result] });
    await see(outcomes + '?.tBodies[0].rows[0]?.cells[1]?.innerText === ' + JSON.stringify(title));
    await contains(next);
    await contains(receipt);
    await contains('Review each result before changing a configuration again.');
    assert.equal(await browser.evaluate(outcomes + '.innerText.includes("Could not change")'), false);
    assert.equal(await browser.evaluate(panel + '.innerText.includes("AIRK declined")'), false);
    assert.equal(await browser.evaluate(panel + '.innerText.includes("holds your earlier settings")'), false);
    if (reason === 'conflict_retained') await capture('editor-agents-repair-result');
    else {
      await contains('AIRK could not confirm the previous change. Check connections again first.');
      await capture('editor-agents-remove-unknown-result');
    }
  }

  const refused = { ...observation('agents.remove', { reviewedList: reviewed, result: { actions: [
    { file: config, serverKey: 'airk', changed: null, reason: 'recovery_copy_unavailable', error: 'The settings folder cannot keep a private copy.' },
  ], blockers: [] } }), ok: false };
  await show('agents', { observations: [connectionList, refused] });
  await contains('Could not save a recovery copy');
  await contains('Save a copy of the configuration before editing it manually.');
  await contains('Remove the AIRK entry manually from this configuration.');
  await capture('editor-agents-connection-refused');

  const unknownRemove = { ...refused, output: { reviewedList: reviewed, result: { actions: [
    { file: config, serverKey: 'airk', changed: null, reason: 'future_agent_reason',
      error: 'The agent did not allow this change.' },
  ], blockers: [] } } };
  await show('agents', { observations: [connectionList, unknownRemove] });
  await contains('Could not change');
  await contains('The agent did not allow this change.');
  assert.equal(await browser.evaluate(panel + '.innerText.includes("future_agent_reason")'), false);
  assert.equal(await browser.evaluate(panel + '.innerText.includes("Could not save a recovery copy")'), false);

  const uncertain = { ...connect, ok: false, output: null, error: 'session_outcome_unknown' };
  await show('agents', { observations: [connectionList, uncertain] });
  await contains('Change could not be confirmed');
  await contains('Showing connections from the last successful check.');
  await see('document.querySelector("[aria-label=\\"Connection result\\"] button").textContent === "Check connections again"');
  assert.equal(await browser.evaluate('[...document.querySelectorAll("#shared-management button")].find(button => button.textContent === "Review repairs").disabled'), true);
  await capture('editor-agents-connection-unknown');
  await click('Check connections again', '[aria-label="Connection result"] button');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'refresh' });
  await show('agents', { observations: [uncertain, { ...connectionList, capturedAt: new Date(timestamp + 10).toISOString() }] });
  await contains('Review the connection table before trying another change.');

  await show('agents', { ...activityState, observations: [
    observation('workbench.clients', { clients: [{ adapter_id: 'codex', available: true, status_label: null }] }),
    activityList, activityMetadata, hooks,
  ] });
  await click('Agent settings', '#shared-management button[aria-label="Agent settings for Codex"]');
  await contains('Codex settings');
  const openDetail = async label => {
    const target = '[...document.querySelectorAll("#shared-management summary")].find(summary => summary.textContent.trim() === '
      + JSON.stringify(label) + ')';
    await press(target);
  };
  await openDetail('Activity recording');
  await contains('1 activity hook installed for Codex.');
  const hookTable = 'document.querySelector(\'table[aria-label="Agent recording hooks"] tbody\')';
  await see(hookTable + '?.rows.length === 1');
  assert.deepEqual(await browser.evaluate('[...(' + hookTable + ').rows[0].cells].map(cell => cell.textContent)'),
    ['Session ended', 'Installed']);
  await click('Pause activity for this folder…');
  await contains('This changes whether AIRK records future hook events');
  await capture('editor-agents-activity-recording-review');
  await click('Cancel');
  for (const action of ['install', 'repair', 'remove']) {
    const path = 'C:/Fixture/agent-edits/' + action + '/hooks.json.before';
    const saved = { path, message: 'The earlier settings are in ' + path + '.' };
    const result = { ...observation('agents.hooks', { action, changed: true, recovery: saved }),
      input: { argv: ['agents', 'hooks', action, '--client', 'codex'] } };
    await show('agents', { ...activityState, observations: [activityList, activityMetadata, result] });
    await contains(saved.message);
    await click('Copy recovery path', '#shared-management button');
    await see('window.copiedAgentRecoveryPath === ' + JSON.stringify(path));
  }
  await click('Back to Agents', '#shared-management button');
  await openDetail('Browse saved run activity');
  const agentsSession = 'document.querySelector(' + JSON.stringify('select:has(option[value="' + savedSession + '"])') + ')';
  await choose(agentsSession, savedSession);
  await click('Review session removal');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'agent-sessions', index, session: savedSession });
  const removal = { ...observation('agents.sessions.preview', { index_id: index, review: 'ca'.repeat(16), plan: { session_id: savedSession, event_count: 4 } }),
    input: { index, session: savedSession, selection: activityScope } };
  await show('agents', { ...activityState, observations: [activityList, activityMetadata, hooks, removal] });
  await contains('Remove 4 saved activity events');
  await click('Read saved events');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'run-activity', index, session: savedSession });
  await capture('editor-agents-activity-removal-review');
  await click('Remove saved activity');
  assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'),
    { type: 'agent-sessions', index, session: savedSession, review: 'ca'.repeat(16) });

  const fill = (label, value) => type('[...document.querySelectorAll("#shared-management label.field")].find(node => node.checkVisibility() && node.textContent.trim() === '
    + JSON.stringify(label) + ')?.querySelector("input")', value);

  await browser.evaluate('window.managementFixture.pausePrefill = true');
  await show('indexes', { indexSetup: { folder, sequence: 1 } });
  const folderField = '[...document.querySelectorAll("#shared-management label.field")].find(node => node.checkVisibility()'
    + ' && node.textContent.trim() === "Folder to index")?.querySelector("input")';
  const reviewButton = '[...document.querySelectorAll("#shared-management button")].find(button => button.textContent.trim() === "Review setup")';
  await see(folderField + '?.value === ' + JSON.stringify(folder));
  await see('window.managementFixture.heldPrefill?.length > 0 && ' + reviewButton + '?.disabled === true');
  await capture('editor-setup-add-folder-checking');
  await openFold('Advanced');
  await fill('Index storage folder', 'C:/AIRK Fixture/Indexes/Coastal Atlas');
  await browser.evaluate('(() => { const f = window.managementFixture; f.pausePrefill = false;'
    + 'for (const message of f.heldPrefill.splice(0)) window.adminReply(message); })()');
  await see(reviewButton + '?.disabled === false && ' + folderField + '?.value === ' + JSON.stringify(folder));
  assert.equal(await browser.evaluate('window.fixtureMessages.some(message => message.operation === "catalog.index_setup_apply")'), false);
  await capture('editor-setup-add-folder');
  const pickedSetup = { folder, sequence: 1 };
  const editedFolder = folder + '/Draft source';
  const editedName = 'Shoreline notes';
  const editedStorage = 'C:/AIRK Fixture/Indexes/Coastal Atlas';
  const field = label => '[...document.querySelectorAll("#shared-management label.field")].find(node => node.checkVisibility()'
    + ' && node.textContent.trim() === ' + JSON.stringify(label) + ')?.querySelector("input")';
  await fill('Folder to index', editedFolder);
  await fill('Name', editedName);
  const extraSource = folder + '/Reference material';
  await browser.evaluate('window.managementFixture.extraSource = true');
  await click('Add another source folder');
  const sourcePicker = '#shared-management [role=dialog]';
  const sourcePath = '[...document.querySelectorAll("#shared-management [role=dialog] label")].find(label => '
    + 'label.textContent.trim() === "Path")?.querySelector("input")';
  await type(sourcePath, extraSource);
  await click('Go', sourcePicker + ' button');
  await see('document.querySelector(' + JSON.stringify(sourcePicker) + ')?.innerText.includes("Selected:")');
  await click('Use this folder', sourcePicker + ' button');
  await see('!document.querySelector(' + JSON.stringify(sourcePicker) + ')');
  await browser.evaluate('window.managementFixture.extraSource = false');
  const otherSources = 'document.querySelector(\'[aria-label="Other source folders"]\')';
  const watch = 'document.querySelector("#shared-management .check input")';
  await press(watch);
  await see(watch + '?.checked === false');
  const readDraft = async () => {
    await see(field('Name') + '?.value === ' + JSON.stringify(editedName));
    assert.equal(await browser.evaluate(folderField + '.value'), editedFolder);
    assert.equal(await browser.evaluate(field('Index storage folder') + '.value'), editedStorage);
    assert.equal(await browser.evaluate(watch + '.checked'), false);
    assert.match(await browser.evaluate(otherSources + '?.innerText'), /Reference material/);
  };
  await show('indexes', { indexSetup: pickedSetup, ready: { ...baseline.ready, service: 'stopped' } });
  await contains('Start AIRK Service to search and manage your indexes.');
  await see('!(' + folderField + ')');
  await show('indexes', { indexSetup: pickedSetup });
  await see(reviewButton + '?.disabled === false');
  await readDraft();

  await click('Review setup');
  await contains('Review ' + editedName);
  const secondInstance = '1'.repeat(32);
  await browser.evaluate('window.managementFixture.instance = ' + JSON.stringify(secondInstance));
  await show('indexes', { indexSetup: pickedSetup, serviceInstance: secondInstance });
  await contains('AIRK Service changed. Review setup again before adding this folder.');
  await readDraft();
  assert.doesNotMatch(await browser.evaluate(panel + '.innerText'), /Your original files stay in place/);
  assert.equal(await browser.evaluate('window.fixtureMessages.some(message => message.operation === "catalog.index_setup_apply")'), false);
  await capture('editor-setup-add-folder-review-again');

  const screenMessages = 'window.fixtureMessages.filter(message => message.type === "screen")';
  const beforeCancel = await browser.evaluate(screenMessages + '.length');
  await click('Cancel');
  await see(screenMessages + '.length === ' + (beforeCancel + 1));
  assert.deepEqual(await browser.evaluate(screenMessages + '.at(-1)'), { type: 'screen', screen: 'indexes' });
  await browser.evaluate('window.managementFixture.instance = ' + JSON.stringify(instance));
  await show('indexes');
  await click('Add a folder');
  await see('[...document.querySelectorAll("#shared-management label.field")].find(node => node.checkVisibility()'
    + ' && node.textContent.trim() === "Folder to index")?.querySelector("input")?.value === ""');

  for (const [phase, notice] of [
    ['submitted', 'Folder request sent'],
    ['accepted', 'Folder request accepted'],
    ['completed', 'Folder added'],
    ['refused', 'Folder could not be read'],
    ['unknown', 'Change could not be confirmed'],
  ]) {
    await show('jobs');
    await browser.evaluate('window.managementFixture.setupState = ' + JSON.stringify(phase)
      + '; window.managementFixture.pauseSetup = ' + (phase === 'submitted'));
    await show('indexes');
    await click('Add a folder');
    await fill('Folder to index', folder);
    await openFold('Advanced');
    await fill('Index storage folder', 'C:/AIRK Fixture/Indexes/Coastal Atlas');
    await click('Review setup');
    await contains('Your original files stay in place.');
    await contains('A new project named Coastal Atlas');
    assert.equal(await browser.evaluate(panel + '.innerText.includes(' + JSON.stringify('ac'.repeat(32)) + ')'), false);
    assert.equal(await browser.evaluate(panel + '.innerText.includes(' + JSON.stringify('92'.repeat(32)) + ')'), false);
    if (phase === 'submitted') await capture('editor-add-folder-review');
    await click('Add folder');
    if (phase === 'submitted') {
      await contains('Adding ');
      await capture('editor-add-folder-loading');
      const applies = 'window.fixtureMessages.filter(message => message.operation === "catalog.index_setup_apply").length';
      const beforeRestart = await browser.evaluate(applies);
      await show('indexes', { ready: { ...baseline.ready, service: 'updating' } });
      await contains('AIRK Service is being updated.');
      await show('indexes');
      await contains('Adding ');
      assert.equal(await browser.evaluate(applies), beforeRestart);
      await browser.evaluate('window.completeSetup()');
    }
    const outcome = '#shared-management > div:not([hidden]) .airk-outcome';
    await see('document.querySelector(' + JSON.stringify(outcome)
      + ')?.innerText.includes(' + JSON.stringify(notice) + ')');
    assert.equal(await browser.evaluate('document.querySelector(' + JSON.stringify(outcome + ' .airk-technical-details') + ').open'), false);
    await capture('editor-add-folder-' + phase);
    if (phase === 'unknown') {
      await click('Check original request', outcome + ' button');
      await contains('Folder added');
      assert.doesNotMatch(await browser.evaluate(panel + '.innerText'), /Change could not be confirmed|may have taken effect/);
      await capture('editor-audit-setup-receipt', false, 'Folder added');
      assert.deepEqual(await browser.evaluate('window.fixtureMessages.findLast(message => message.operation === "catalog.index_setup_receipt").payload.body'),
        { method: { catalog_index_setup_receipt: {} }, review: '42'.repeat(16) });
    }
    if (phase === 'completed') {
      await contains('Coastal Atlas was added to the project “Coastal Atlas”.');
      await openFold('Details');
      await openFold('Raw data');
      const details = (await browser.evaluate('JSON.parse(document.querySelector(' + JSON.stringify(outcome + ' .airk-technical-details pre') + ').textContent)')).apply;
      const dispatchedSetup = await browser.evaluate('window.fixtureMessages.findLast(message => message.operation === "catalog.index_setup_apply").payload.body');
      assert.deepEqual(details.input, dispatchedSetup.method);
      assert.equal(details.input.catalog_index_setup_apply.draft.request.registration.binding, 'ac'.repeat(32));
      assert.equal(JSON.stringify(details.input).includes('42'.repeat(16)), false, 'the editor preparation token stays private');
      assert.equal(details.response.envelope.result.receipt.index_id, index);
      await capture('editor-add-folder-technical-details', true);
      // This window's Workbench does not wait for a project.
      await click('Open in Workbench');
      assert.deepEqual(await browser.evaluate('window.fixtureMessages.at(-1)'), { type: 'open-workbench' });
    }
  }
  assert.deepEqual(narrowFailures, [], 'Management page states and controls fit at 600 px');
});
