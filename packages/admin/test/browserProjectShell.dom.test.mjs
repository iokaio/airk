// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { EventEmitter, once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';
import { person } from './person.mjs';
import { describe, indexes, namespace, revision, scopeIdentity } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { build } from 'esbuild';
import { browserSkip, browserHarness } from '../../ui/test/browserHarness.mjs';
import { indexLibrary, logBinding, projectBase, projectName, projectRoot, projectsPage, projectShellFixture } from './projectShellFixture.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const [script, style] = await Promise.all([
  build({ absWorkingDir: root, entryPoints: ['src/main.tsx'], bundle: true, write: false,
    platform: 'browser', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact' }),
  build({ absWorkingDir: root, entryPoints: ['src/browser.css'], bundle: true, write: false }),
]).then(outputs => outputs.map(output => output.outputFiles[0].contents));
const digest = bytes => 'sha256-' + createHash('sha256').update(bytes).digest('base64');
const html = (await readFile(new URL('../src/index.html', import.meta.url), 'utf8'))
  .replace('{{APP_CSS}}', '/admin/assets/test.css').replace('{{APP_CSS_SRI}}', digest(style))
  .replace('{{APP_JS}}', '/admin/assets/test.js').replace('{{APP_JS_SRI}}', digest(script));
const files = {
  'index.html': { bytes: html },
  'test.js': { bytes: script, type: 'text/javascript' },
  'test.css': { bytes: style, type: 'text/css' },
};

test('browser policy locates ignored settings and keeps the observed defaults and exact diagnostics', { skip: browserSkip }, async t => {
  const problems = [
    { section: '[profile:small]', key: 'hooks.deadlineMs.start', code: 'invalid_value', detail: 'must be from 50 to 60000' },
    { section: '[repository:C:/Reports]', key: 'hooks.events.sessionStart', code: 'global_only', detail: 'setting applies globally' },
  ];
  const entries = [
    { key: problems[0].key, group: 'Hooks', description: 'Session start deadline', kind: 'integer', default: 5000, value: 5000, stored: false, global_only: false, minimum: 50, maximum: 60000 },
    { key: problems[1].key, group: 'Hooks', description: 'Record session start', kind: 'boolean', default: true, value: true, stored: false, global_only: true },
  ];
  const settings = { status: 'agent_settings', document: {
    schema: 'airk.agent.settings/1', path: 'C:/Fictional/agent-settings.json', exists: true,
    revision: '0123456789abcdef', digest: 'fedcba9876543210', section: '', entries, sections: [], problems,
  } };
  const fixture = await projectShellFixture(files, { scopedResult: ({ operation }) => operation === 'agents.settings' ? settings : undefined });
  let browser;
  try {
    browser = await browserHarness();
    await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/manage/agent-settings' });
    const alert = 'document.querySelector(".au-problems")';
    await browser.observed(alert + '?.innerText.includes("Profile small")');
    const visible = await browser.evaluate(alert + '.innerText');
    assert.match(visible, /Session start deadline.*Profile small.*outside the allowed range.*50–60,000 ms/);
    assert.match(visible, /Record session start.*Repository C:\/Reports.*applies to the whole service/);
    assert.doesNotMatch(visible, /hooks\.deadlineMs|invalid_value|global_only/);
    const card = alert + '.parentElement';
    const details = card + '.querySelector("details.airk-technical-details")';
    assert.equal(await browser.evaluate(details + '.open'), false);
    const directory = process.env.AIRK_MANAGEMENT_BROWSER_AUDIT_CAPTURE;
    if (directory) t.diagnostic(JSON.stringify({ screenshots: await captureFixturePage(browser, {
      origin: fixture.origin, directory, scene: 'browser-audit-ignored-policy',
    }) }));
    await browser.evaluate(details + '.querySelector("summary").click()');
    for (const problem of problems) assert.ok((await browser.evaluate(details + '.innerText')).includes(problem.code));
    const scope = fixture.requests.find(call => call.operation === 'agents.settings');
    assert.deepEqual(scope.body, { agent_settings: { section: '' } });
    assert.deepEqual(await browser.evaluate('[...document.querySelectorAll(".au-setting output")].map(node => node.textContent)'),
      ['5,000 ms', 'On']);
  } finally {
    await browser?.close();
    await fixture.close();
  }
});

const named = 'document.querySelector(".project-pick select")?.selectedOptions[0]?.textContent === ' + JSON.stringify(projectName);

test('every project bookmark opens in the one Workbench page with its entry marked',
  { skip: browserSkip, timeout: 60_000 }, async () => {
    const record = '77'.repeat(16);
    const cases = [
      ['manage/overview', 'Management', 'Manage this installation'],
      ['manage/agents', 'Activity', 'Check saved sessions'],
      ['manage/logs', 'Management', 'Check folder logs'],
      ['manage/agent-settings', 'Management', 'Refresh policy'],
      ['manage/help', 'Help', 'Report a problem'],
      ['manage/index-library', 'Management', 'Indexes and sources'],
      ['manage/activity', 'Management', 'Jobs and logs'],
      ['manage/storage', 'Management', 'Manage this installation'],
      ['manage/recovery', 'Management', 'Service and recovery'],
      ['manage/service', 'Management', 'Service and recovery'],
      ['manage/usage', 'Management', 'Manage this installation'],
      ['manage/search', 'Search', 'Agent conversation', 'workbench/search'],
      ['workbench/search', 'Search', 'Agent conversation'],
      ['workbench/evidence', 'Evidence', 'Find evidence'],
      ['workbench/context', 'Context', 'No evidence in this draft'],
      ['workbench/activity', 'Activity', 'Run activity'],
      ['workbench/records', 'Records', 'New review'],
      ['workbench/records/' + record, 'Records', 'Filter titles on this page'],
      ['workbench/compose', 'Search', 'Agent conversation'],
      ['workbench/compose/' + record, 'Search', 'Agent conversation'],
    ];
    const fixture = await projectShellFixture(files);
    let browser;
    try {
      browser = await browserHarness();
      for (const [path, active, content, address = path] of cases) {
        const url = projectBase + '/' + address;
        await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/' + path });
        await browser.observed(named);
        const rendered = await browser.evaluate(`({
          url: location.pathname,
          brand: document.querySelector(".wk-title-bar .wk-brand")?.textContent,
          titleBarLogo: document.querySelector(".wk-title-bar .wk-brand i")?.getAttribute("aria-hidden"),
          railBrand: document.querySelector(".wk-rail .wk-brand")?.textContent ?? null,
          entries: [...document.querySelectorAll('.wk-shell .wk-rail nav a')].map(node => node.textContent),
          active: document.querySelector('.wk-shell .wk-rail [aria-current=page]')?.textContent ?? null,
          picker: document.querySelector('.wk-shell .project-pick select')?.getAttribute('aria-label'),
          main: document.querySelector('.wk-shell .wk-main')?.innerText,
        })`);
        assert.equal(rendered.url, url);
        assert.equal(rendered.brand, 'AIRK Workbench');
        assert.equal(rendered.titleBarLogo, 'true');
        assert.equal(rendered.railBrand, null);
        assert.deepEqual(rendered.entries, ['Search', 'Evidence', 'Context', 'Activity', 'Records', 'Management', 'Help'], path);
        assert.equal(rendered.active, active, path);
        assert.equal(rendered.picker, 'Project', path);
        assert.ok(rendered.main.includes(content), path + '\n' + rendered.main);
      }
      await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/manage/overview' });
      await browser.observed(named);
      const start = fixture.requests.filter(request => request.operation === 'project.describe').length;
      await browser.evaluate(`[...document.querySelectorAll('.wk-main button')].find(node => node.textContent === 'Project logs').click()`);
      await browser.observed('location.pathname.endsWith("/manage/logs") && document.activeElement.matches(".wk-main")');
      assert.equal(fixture.requests.filter(request => request.operation === 'project.describe').length, start);
      const logField = 'document.querySelector(".wk-main select")';
      const loadLogs = '[...document.querySelectorAll(".wk-main button")].find(node => node.textContent.trim() === "Check folder logs")';
      await browser.observed(logField + ' && ' + loadLogs + '?.disabled === true');
      assert.deepEqual(await browser.evaluate('[...(' + logField + ').options].map(option => option.textContent)'), ['Choose a folder', 'Payout export']);
      await browser.evaluate('{ const picker = ' + logField + '; picker.selectedIndex = 1; picker.dispatchEvent(new Event("change", { bubbles: true })); }');
      await browser.observed(loadLogs + '?.disabled === false');
      assert.equal(await browser.evaluate(logField + '.selectedOptions[0].textContent'), 'Payout export');
      assert.equal(await browser.evaluate('document.querySelector(".wk-main").innerText.includes(' + JSON.stringify(logBinding) + ')'), false);
      const detail = fixture.requests.find(request => request.operation === 'catalog.detail');
      assert.equal(detail?.body?.catalog_detail?.entity?.id, await browser.evaluate(logField + '.value'));
      await browser.evaluate(loadLogs + '.click()');
      await browser.observed('document.querySelector(".wk-main").innerText.includes("No recent log entries for Payout export.")');
      assert.equal(await browser.evaluate('document.querySelector(".wk-main").innerText.includes("0 of 0 loaded entries shown")'), false);
      const project = projectBase.split('/').at(-1);
      assert.deepEqual(fixture.requests.find(request => request.operation === 'logs.project_recent'), {
        path: '/admin/api/v1/spaces/' + project + '/call/logs.project_recent', operation: 'logs.project_recent',
        body: { scoped_logs: { request: { project: logBinding, limit: 32 } } },
      });
      const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
      if (directory && process.env.AIRK_UI_REVIEW_SCENES?.split(',').includes('project-folder-logs')) {
        for (const path of await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'project-folder-logs' })) console.log(path);
      }
      await browser.evaluate('history.back()');
      await browser.observed('location.pathname.endsWith("/manage/overview") && document.querySelector(".wk-header h1")?.textContent === "Management"');
      const projectPanel = 'document.querySelector(\'[aria-label="Folders in this project"]\')';
      assert.equal(await browser.evaluate(projectPanel + '.innerText.includes(' + JSON.stringify(projectRoot) + ')'), false);
      const pathDisclosure = projectPanel + '.querySelector(".airk-source-path")';
      assert.equal(await browser.evaluate(pathDisclosure + '.open'), false);
      assert.equal(await browser.evaluate(pathDisclosure + '.querySelector("summary").innerText'), 'Show folder path');
      await browser.evaluate(pathDisclosure + '.querySelector("summary").click()');
      assert.equal(await browser.evaluate(pathDisclosure + '.querySelector("p").innerText'), projectRoot);
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('Management Review opens the chosen project directly on changed-file evidence', { skip: browserSkip }, async () => {
  const lookup = Promise.withResolvers();
  const fixture = await projectShellFixture(files, { beforeDescribe: () => lookup.promise });
  let browser;
  const reviewPath = '/admin/spaces/service/manage/search#review/changes';
  const bookmark = projectBase + '/workbench/search#review/changes', opened = projectBase + '/workbench/activity#review/changes';
  const current = name => '[...document.querySelectorAll(".wk-rail nav a")].find(node => node.textContent === ' + JSON.stringify(name) + ')';
  try {
    browser = await browserHarness();
    await browser.call('Page.navigate', { url: fixture.origin + reviewPath });
    const link = 'document.querySelector(' + JSON.stringify('main a[href="' + bookmark + '"]') + ')';
    await browser.observed(link);
    await browser.evaluate(link + '.click()');
    await browser.observed('location.pathname+location.hash===' + JSON.stringify(opened) + ' && !!document.querySelector(".wk-header h1")');
    assert.equal(await browser.evaluate('document.querySelector(".wk-header h1").textContent'), 'Activity');
    assert.equal(await browser.evaluate(current('Search') + '.getAttribute("aria-current")'), null);
    assert.equal(await browser.evaluate(current('Activity') + '.getAttribute("aria-current")'), 'page');
    lookup.resolve();
    const task = 'document.querySelector(".project-impact fieldset select")';
    await browser.observed(task + '?.value === "changes"');
    assert.ok(await browser.evaluate(named));
    assert.equal(await browser.evaluate('document.querySelector(".project-impact fieldset label:nth-of-type(2) select").selectedOptions[0].textContent'), 'Payout export');
    assert.ok(fixture.requests.some(call => call.operation === 'project.describe' && call.path.includes(projectBase.split('/').at(-1))));
    assert.equal(fixture.requests.some(call => call.operation === 'search.call'), false);
    await browser.evaluate(current('Search') + '.click()');
    await browser.observed(current('Search') + '?.getAttribute("aria-current") === "page" && location.hash === ""');
    await browser.evaluate('history.back()');
    await browser.observed(current('Activity') + '?.getAttribute("aria-current") === "page" && ' + task + '?.value === "changes"');
    assert.equal(await browser.evaluate('location.pathname+location.hash'), opened);
  } finally {
    lookup.resolve();
    try { await browser?.close(); } finally { await fixture.close(); }
  }
});

test('a Review bookmark cannot switch the active browser project', { skip: browserSkip, timeout: 30_000 }, async () => {
  const fixture = await projectShellFixture(files);
  const searchPath = projectBase + '/workbench/search';
  const otherProject = 'prj_' + '9e'.repeat(16);
  const otherSearchPath = '/admin/spaces/' + otherProject + '/workbench/search';
  assert.notEqual(otherSearchPath, searchPath);
  const current = name => '[...document.querySelectorAll(".wk-rail nav a")].find(node => node.textContent === ' + JSON.stringify(name) + ')';
  // Keep the original project's browser session mounted while changing the URL.
  const openReview = path => `new Promise(resolve => {
    addEventListener('hashchange', () => requestAnimationFrame(() => resolve(location.pathname + location.hash)), { once: true });
    history.pushState(null, '', ${JSON.stringify(path)});
    location.hash = 'review/changes';
  })`;
  let browser;
  try {
    browser = await browserHarness();
    await browser.call('Page.navigate', { url: fixture.origin + searchPath });
    await browser.observed(current('Search') + '?.getAttribute("aria-current") === "page" && !!document.querySelector("main input[type=search]")');
    assert.equal(await browser.evaluate(openReview(otherSearchPath)), otherSearchPath + '#review/changes');
    assert.equal(await browser.evaluate(current('Search') + '.getAttribute("aria-current")'), 'page');
    assert.equal(await browser.evaluate('document.querySelector(".project-impact")'), null);
    assert.ok(await browser.evaluate(named));
    assert.equal(fixture.requests.some(call => call.path.includes('/' + otherProject + '/') || call.operation === 'search.call'), false);

    assert.equal(await browser.evaluate(openReview(searchPath)), projectBase + '/workbench/activity#review/changes');
    await browser.observed(current('Activity') + '?.getAttribute("aria-current") === "page" && ' +
      'document.querySelector(".project-impact fieldset select")?.value === "changes"');
  } finally {
    try { await browser?.close(); } finally { await fixture.close(); }
  }
});

test('Add a folder opens the index page inside the project, and the way back keeps the address',
  { skip: browserSkip, timeout: 30_000 }, async () => {
    const fixture = await projectShellFixture(files);
    let browser;
    try {
      browser = await browserHarness();
      const url = projectBase + '/manage/overview';
      await browser.call('Page.navigate', { url: fixture.origin + url });
      await browser.observed(named);
      await browser.evaluate('document.querySelector("[data-help-action=project-index-library]").click()');
      const library = `[...document.querySelectorAll('.wk-main [aria-label="Index setup"] h2')].find(heading => heading.checkVisibility() && heading.textContent === 'Indexes and sources')`;
      await browser.observed('!!(' + library + ')');
      assert.equal(await browser.evaluate('location.pathname'), url);
      await browser.evaluate('document.querySelector("[data-help-action=return-to-project]").click()');
      await browser.observed(`!document.querySelector('.wk-main [aria-label="Index setup"]')`);
      assert.equal(await browser.evaluate('location.pathname'), url);
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('every installation-wide Admin page uses the Management shell',
  { skip: browserSkip, timeout: 60_000 }, async () => {
    const views = ['overview', 'index-library', 'activity', 'agents', 'agent-settings', 'storage', 'recovery',
      'service', 'logs', 'usage', 'search', 'help', 'records', 'scoring'];
    const fixture = await projectShellFixture(files);
    const transitions = new EventEmitter();
    let browser;
    try {
      browser = await browserHarness((method, params) => {
        if (method === 'Page.frameNavigated' && !params.frame.parentId) transitions.emit(params.frame.url);
      });
      for (const view of views) {
        const url = '/admin/spaces/service/manage/' + view;
        const target = fixture.origin + url;
        await Promise.all([
          once(transitions, target, { signal: AbortSignal.timeout(5_000) }),
          browser.call('Page.navigate', { url: target }),
        ]);
        const brand = view === 'help' ? 'AIRK Help' : 'AIRK Management';
        await browser.observed('location.pathname === ' + JSON.stringify(url)
          + ' && document.querySelector(".admin-console .wk-navigation") && document.querySelector(".admin-console main")'
          + ' && document.querySelector(".wk-title-bar .wk-brand")?.textContent === ' + JSON.stringify(brand));
        assert.equal(await browser.evaluate('document.querySelector(".wk-title-bar .wk-brand").textContent'), brand);
        assert.equal(await browser.evaluate('location.pathname'), url);
      }
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('Folder defaults keeps its saved link and opens in Settings',
  { skip: browserSkip, timeout: 30_000 }, async () => {
    const fixture = await projectShellFixture(files);
    const agents = '/admin/spaces/service/manage/agents';
    const bookmark = agents + '#agents?view=workspaces';
    const entry = name => 'document.querySelector(' + JSON.stringify('#console-navigation [aria-label="' + name + '"]') + ')';
    const selected = entry('Settings') + '?.getAttribute("aria-current") === "page" && '
      + '[...document.querySelectorAll(\'main [aria-label="Settings views"] [aria-pressed=true]\')].map(tab => tab.textContent).join() === "Folder defaults"';
    let browser;
    try {
      browser = await browserHarness();
      await browser.call('Page.navigate', { url: fixture.origin + bookmark });
      await browser.observed(selected);
      await browser.observed('document.querySelector("main h1")?.textContent === "Settings"');
      await browser.observed('document.querySelector("#workspace-defaults-heading")');
      assert.equal(await browser.evaluate('location.pathname + location.hash'), bookmark);
      await browser.evaluate(entry('Agents') + '.click()');
      await browser.observed('document.querySelector("main h1")?.textContent === "Agents" && !location.hash');
      assert.equal(await browser.evaluate('!!document.querySelector("#workspace-defaults-heading").closest("[hidden]")'), true);
      await browser.evaluate('history.back()');
      await browser.observed(selected + ' && location.pathname + location.hash === ' + JSON.stringify(bookmark));
      await browser.evaluate(entry('Overview') + '.click()');
      await browser.observed('document.querySelector(".admin-overview")');
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('Management subviews keep one shared toolbar and retain bookmark selection',
  { skip: browserSkip, timeout: 30_000 }, async () => {
    const fixture = await projectShellFixture(files);
    const base = '/admin/spaces/service/manage/';
    const toolbar = label => 'document.querySelector(' + JSON.stringify('main [role=group][aria-label="' + label + '"]') + ')';
    const tab = (label, button) => '[...' + toolbar(label) + '.querySelectorAll("button")].find(node => node.textContent.trim() === ' + JSON.stringify(button) + ')';
    const active = (label, button) => tab(label, button) + '?.getAttribute("aria-pressed") === "true"';
    const jobs = 'Jobs and logs views';
    const service = 'Service and recovery views';
    let browser;
    try {
      browser = await browserHarness();
      await browser.call('Page.navigate', { url: fixture.origin + base + 'activity#activity?tab=requests' });
      await browser.observed(toolbar(jobs) + ' && ' + active(jobs, 'Requests'));
      assert.equal(await browser.evaluate('location.hash'), '#activity?tab=requests');
      assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Activity views"]\')'), null);
      await browser.evaluate(tab(jobs, 'Events') + '.click()');
      await browser.observed(active(jobs, 'Events') + ' && location.hash === "#activity?tab=events"');
      await browser.evaluate(tab(jobs, 'Usage') + '.click()');
      await browser.observed(active(jobs, 'Usage') + ' && location.pathname.endsWith("/usage")');
      await browser.observed('document.querySelector(".admin-usage")');
      await browser.evaluate('history.back()');
      await browser.observed(active(jobs, 'Events') + ' && location.hash === "#activity?tab=events"');
      await browser.call('Page.navigate', { url: fixture.origin + base + 'logs#logs?job=' + '63'.repeat(32) });
      await browser.observed(toolbar(jobs) + ' && ' + active(jobs, 'Logs'));
      await browser.observed('document.querySelector("main").innerText.includes("Selected job")');
      assert.equal(await browser.evaluate('document.querySelector("main").innerText.includes(' + JSON.stringify('63'.repeat(32)) + ')'), false);

      await browser.call('Page.navigate', { url: fixture.origin + base + 'storage' });
      await browser.observed(toolbar(service) + ' && ' + active(service, 'Storage'));
      assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Service views"]\')'), null);
      await browser.evaluate(tab(service, 'Verification') + '.click()');
      await browser.observed(active(service, 'Verification') + ' && location.pathname.endsWith("/recovery")');
      assert.equal(await browser.evaluate('document.querySelector("main h1").textContent'), 'Service and recovery');
      await browser.evaluate('history.back()');
      await browser.observed(active(service, 'Storage') + ' && location.pathname.endsWith("/storage")');
      await browser.evaluate('document.querySelector(\'#console-navigation button[aria-label="Overview"]\').click()');
      await browser.observed('document.querySelector(".admin-overview")');
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('Record settings provides read-only policy beside the same scoped project picker',
  { skip: browserSkip, timeout: 30_000 }, async () => {
    const policy = Promise.withResolvers();
    const revision = 'c7'.repeat(8);
    const setting = (name, value) => ({
      key: 'workbench.records.conversation.' + name, value, kind: 'choice', group: 'Records', default: value,
      description: '', global_only: true, stored: true,
    });
    const result = { document: { schema: 'airk.agent-settings/1', revision, section: '', digest: 'ab'.repeat(32),
      path: 'C:/Example/settings.conf', exists: true, sections: [], problems: [],
      entries: [setting('capture', 'outline'), setting('retention', 'days_90')],
    } };
    const fixture = await projectShellFixture(files, { exchange: async ({ operation }) => {
      if (operation === 'agents.settings') {
        await policy.promise;
        return { envelope: { result } };
      }
    } });
    const policyView = 'document.querySelector(\'main section[aria-label="Record settings"]\')';
    let browser;
    try {
      browser = await browserHarness();
      await browser.call('Page.navigate', { url: fixture.origin + '/admin/spaces/service/manage/records' });
      await browser.observed(policyView + '?.innerText.includes("Reading saved settings")');
      await browser.observed('document.querySelector(\'#console-navigation [aria-label="Settings"][aria-current=page]\')');
      assert.deepEqual(await browser.evaluate('[...document.querySelectorAll(\'main [aria-label="Settings views"] button\')].map(tab => [tab.textContent, tab.getAttribute("aria-pressed")])'),
        [['Folder defaults', 'false'], ['Record settings', 'true'], ['Local scoring status', 'false']]);
      policy.resolve();
      await browser.observed(policyView + '?.innerText.includes("The policy applies to this AIRK installation.")');
      const selects = await browser.evaluate('[...' + policyView + '.querySelectorAll("select")].map(node=>[node.selectedOptions[0].textContent,node.disabled])');
      assert.deepEqual(selects, [['Conversation records', false]]);
      const facts = await browser.evaluate('[...' + policyView + '.querySelectorAll("dt")].map(node => [node.textContent, node.nextElementSibling.textContent])');
      assert.deepEqual(facts, [['Capture', 'Outline only'], ['Retention', '90 days']]);
      assert.equal(await browser.evaluate(policyView + '.querySelector(".airk-technical-details").open'), false);
      assert.equal(await browser.evaluate(policyView + '.innerText.includes(' + JSON.stringify(revision) + ')'), false);
      assert.deepEqual(fixture.requests.find(request => request.operation === 'agents.settings')?.body, { agent_settings: { section: '' } });
      const picker = 'document.querySelector(' + JSON.stringify('a[href="' + projectBase + '/workbench/records"]') + ')';
      await browser.observed(picker);
      assert.deepEqual(fixture.requests.map(request => request.operation).sort(), ['agents.settings', 'catalog.page', 'service.health']);
      await browser.evaluate(picker + '.click()');
      await browser.observed('document.getElementById("project-records")');
      assert.ok(fixture.requests.some(request => request.operation === 'project.describe'));
    } finally {
      policy.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('project Management and Help name the page, not an ID, while the project loads or is unavailable',
  { skip: browserSkip, timeout: 30_000 }, async t => {
    let ready = Promise.withResolvers();
    const item = (id, name) => ({ kind: 'project', value: { id, name } });
    const fixture = await projectShellFixture(files, { state: 'not_found', beforeDescribe: () => ready.promise,
      exchange: ({ operation, body }) => operation === 'catalog.page' && body.catalog_page.request.kind === 'projects'
        ? { envelope: { result: { status: 'catalog_page', page: { namespace: 'af'.repeat(16), revision: 1,
          items: [item('prj_' + '20'.repeat(16), 'Payments desk')], continuation: null } } } } : undefined });
    const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
    let browser;
    try {
      browser = await browserHarness();
      const projectId = projectBase.split('/').at(-1);
      for (const [view, loading, unavailable] of [
        ['overview', 'Management', 'Project not found'],
        ['help', 'Help', 'Help'],
      ]) {
        ready = Promise.withResolvers();
        await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/manage/' + view });
        const title = 'document.querySelector(".wk-header h1")?.textContent', rail = 'document.querySelector(".project-pick")';
        await browser.observed(title + ' === ' + JSON.stringify(loading) + ' && ' + rail + '.innerText.includes("Loading…")');
        assert.equal(await browser.evaluate(rail + '.innerText.includes(' + JSON.stringify(projectId) + ')'), false);
        assert.equal(await browser.evaluate(rail + '.querySelector("select").getAttribute("aria-label")'), 'Project');
        if (directory) {
          const paths = await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'project-' + view + '-loading' });
          paths.forEach(path => t.diagnostic(path));
        }
        ready.resolve();
        await browser.observed(title + ' === ' + JSON.stringify(unavailable) + ' && ' + rail + '.querySelector("select").selectedOptions[0]?.textContent === "Project unavailable"');
        assert.equal(await browser.evaluate(rail + '.innerText.includes(' + JSON.stringify(projectId) + ')'), false);
        if (directory) {
          const paths = await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'project-' + view + '-unavailable' });
          paths.forEach(path => t.diagnostic(path));
        }
        // Each page still offers the projects that can be opened.
        await browser.observed('[...' + rail + '.querySelector("select").options].some(option => option.textContent === "Payments desk")');
        assert.equal(await browser.evaluate(rail + '.querySelector("select").disabled'), false);
        if (view === 'overview') {
          await browser.evaluate('document.querySelector(' + JSON.stringify('main a[href="' + projectsPage + '"]') + ').click()');
          await browser.observed('location.pathname === ' + JSON.stringify(projectsPage) + ' && !!document.querySelector("#console-navigation")');
        }
      }
    } finally {
      ready.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('the second view of Activity reads agent facts from the chosen index, and Run activity lists a session',
  { skip: browserSkip, timeout: 80_000 }, async t => {
    let hold, crossed = false;
    let nextHeldRead;
    let relatedRefusal = '';
    const sourcePath = 'src/csv.rs';
    const savedSession = 'b5'.repeat(16);
    const observedAt = 1796659200000;
    const testPath = 'tests/payout.rs';
    const scope = selection => ({ owner: 'admin', scope_identity: scopeIdentity, catalog_revision: selection.expected_catalog_revision });
    const fixture = await projectShellFixture(files, { scopedResult: async ({ operation, body }) => {
      if (operation === 'workbench.scope') return { ...body, identity: '78'.repeat(32), selection: scope(body) };
      const tool = body.method?.tools_call;
      if (operation !== 'search.call' || !tool) return undefined;
      if (hold) {
        const current = hold;
        hold = undefined;
        nextHeldRead?.resolve();
        await current.promise;
      }
      const selection = body.selection;
      const observation = { selection: scope(selection), members: [{
        index_id: crossed ? indexes[1].id : selection.index_ids[0], memberships: selection.project_ids.map(project_id => ({ project_id })),
      }] };
      const native = value => ({ status: 'tool_result', result: { isError: false, structuredContent: value } });
      if (tool.tool === 'workbench_trail_sessions') return native({
        schema: 'airk.workbench.trail-sessions/1', index_id: selection.index_ids[0],
        sessions: [savedSession], next_after: null, scan_limited: false,
      });
      if (tool.tool === 'trail_query') return native({
        schema: 'airk.workbench.trail-query/1', result: {
          index_id: selection.index_ids[0], session_id: savedSession, status: 'found',
          events: tool.arguments.cursor ? [{
            row: { id: '73'.repeat(16), observed_at_ms: observedAt + 4000, status: 'observed',
              event: { kind: 'mcp_read', outcome: { kind: 'completed' } } },
          }] : [{
            row: { id: '71'.repeat(16), sequence: 1, observed_at_ms: observedAt, status: 'observed',
              event: { kind: 'command_launch', execution_id: 'exec_' + '73'.repeat(16), command_text: 'cargo test payout::quotes_csv_amount' } },
          }, {
            row: { id: '72'.repeat(16), sequence: 2, observed_at_ms: observedAt + 3000, status: 'observed',
              event: { kind: 'test_receipt', runner: 'cargo', completion: 'finished_tests', counts: { passed: 2, failed: 1, ignored: 0 },
                failing_names: ['payout::quotes_csv_amount'] } },
          }],
          next_cursor: tool.arguments.cursor ? null : 'private-activity-continuation',
          gaps: tool.arguments.cursor ? [] : [{ kind: 'completion_unknown', count: 1 }],
        },
      });
      if (tool.tool === 'review_changes' && tool.arguments.input.text === 'missing-review-file.rs') return native({
        files: [{ path: 'missing-review-file.rs', change: { change: 'modified' }, reads: [
          { response: { isError: false, structuredContent: { scope_observation: observation,
            read: { status: 'unknown', requested_path: 'missing-review-file.rs', resolved_path: null } } } },
        ] }], total: 1, read_errors: false,
      });
      if (tool.tool === 'review_changes') return native({
        files: [{ path: sourcePath, change: { change: 'modified' }, reads: [
          { response: { isError: false, structuredContent: { scope_observation: observation } } },
          { response: { isError: true, structuredContent: { error: { code: 'fixture_file_read_failed' } } } },
        ] }, { path: testPath, change: { change: 'modified' }, test_candidate: true, reads: [
          { response: { isError: false, structuredContent: { scope_observation: observation } } },
        ] }],
        total: 2, read_errors: true, candidate_basis: 'static_candidates',
      });
      if (tool.tool === 'airk_related_code' && relatedRefusal) return {
        status: 'tool_result', result: { isError: true, structuredContent: { error: {
          code: relatedRefusal, retryable: relatedRefusal === 'project_capacity_busy', retry_after_ms: 1900,
        } } },
      };
      if (tool.tool === 'airk_related_code') return native({
        scope_observation: observation, schema: 'airk.agent.related/1', purpose: tool.arguments.purpose, limit_reached: 'time',
        target: { path: sourcePath, range: { start: 88, end: 90 }, name: 'write_payout_row' },
        locations: [{ path: sourcePath, name: 'write_payout_row', range: { start: 88, end: 90 }, why: 'Indexed definition of the requested symbol.' }],
      });
      if (tool.tool === 'airk_session_map') return native({
        scope_observation: observation, schema: 'airk.agent.map/1', focus: tool.arguments.focus,
        publication: indexes[0].publication.token, files: 12, budget_tokens: 1000, approximate_tokens: 32,
        cuts: ['test folders'], text: 'Main components\nPayout export writes CSV rows.\nTests cover the expected payout columns.',
      });
      if (tool.tool === 'airk_covering_tests') return native({
        scope_observation: observation, schema: 'airk.agent.tests/1', target: { path: sourcePath },
        links: [{ path: testPath, tests: ['reads_v1_payout'], uses: ['write_payout_row'] }], examination_truncated: true,
      });
      return undefined;
    } });
    const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
    const area = 'document.querySelector(\'[aria-label="Workbench impact and agent facts"]\')';
    const rail = name => '[...document.querySelectorAll(".wk-rail nav a")].find(item => item.textContent.trim() === ' + JSON.stringify(name) + ')';
    const view = name => '[...document.querySelectorAll(".wk-main button[aria-pressed]")].find(button => button.textContent.trim() === ' + JSON.stringify(name) + ')';
    let browser, pending;
    try {
      browser = await browserHarness();
      await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/workbench/search' });
      await browser.observed(named);
      const go = async destination => {
        await browser.observed(rail(destination));
        await browser.evaluate(rail(destination) + '.click()');
        await browser.observed(rail(destination) + '?.getAttribute("aria-current") === "page"');
      };
      await go('Activity');
      await browser.observed(view('Impact and agent facts'));
      await browser.evaluate(view('Impact and agent facts') + '.click()');
      await browser.observed(area + ' && location.hash === "#review/changes"');
      const capture = async (scene, focus) => {
        assert.equal(await browser.evaluate('document.querySelector(".wk-title-bar .wk-brand")?.textContent'), 'AIRK Workbench');
        const selected = process.env.AIRK_UI_REVIEW_SCENES?.split(',');
        if (!directory || selected && !selected.includes(scene)) return;
        assert.equal(await browser.evaluate(rail('Activity') + '?.getAttribute("aria-current")'), 'page');
        await browser.evaluate('document.querySelector(".wk-main")?.scrollTo(0, 0); window.scrollTo(0, 0);');
        if (focus) await browser.evaluate(focus + '?.scrollIntoView({ block: "nearest" })');
        const paths = await captureFixturePage(browser, { origin: fixture.origin, directory, scene });
        paths.forEach(path => t.diagnostic(path));
      };
      const enter = (selector, value, event) => browser.evaluate(`(() => {
        const field = ${area}.querySelector(${JSON.stringify(selector)});
        field.value = ${JSON.stringify(value)};
        field.dispatchEvent(new Event(${JSON.stringify(event)}, { bubbles: true }));
      })()`);
      const select = (order, value) => enter('fieldset > label:nth-of-type(' + order + ') select', value, 'change');
      const seen = value => browser.observed(area + '?.innerText.includes(' + JSON.stringify(value) + ')');
      const run = () => browser.evaluate(area + '.querySelector("fieldset button").click()');
      const details = area + '.querySelector(".airk-technical-details")';
      for (const [mode, title, toolName, expected] of [
        ['changes', 'Changed files', 'review_changes', 'Some checks unavailable'],
        ['impact', 'Impact candidates', 'review_changes', 'Some checks unavailable'],
        ['tests', 'Test candidates', 'review_changes', 'Test candidate · Not run'],
        ['related', 'Related code', 'airk_related_code', 'Indexed definition of the requested symbol.'],
        ['map', 'Session map', 'airk_session_map', 'Payout export writes CSV rows.'],
        ['covering', 'Covering tests', 'airk_covering_tests', 'reads_v1_payout'],
      ]) {
        await select(1, mode);
        await browser.observed(area + '.querySelector("select").selectedOptions[0].textContent === ' + JSON.stringify(title));
        assert.equal(await browser.evaluate(area + '.querySelector("fieldset > label").firstChild.textContent.trim()'), 'Task');
        if (mode === 'related') await seen('Enter a file, symbol or change to find related code');
        await capture('project-evidence-' + mode + '-ready');
        await select(2, indexes[0].id);
        if (toolName === 'review_changes') await enter('textarea', [sourcePath, testPath].join('\n'), 'input');
        if (mode === 'related' || mode === 'covering') await enter('input', sourcePath, 'input');
        if (mode === 'related') {
          assert.equal(await browser.evaluate(area + '.innerText.includes("Deadline in milliseconds")'), false);
          assert.equal(await browser.evaluate(area + '.innerText.includes("Investigate a change")'), true);
        }
        if (mode === 'map') assert.equal(await browser.evaluate(area + '.innerText.includes("All observed relationships")'), true);
        if (mode === 'changes') {
          pending = hold = Promise.withResolvers();
          await run();
          await seen('Reading indexed evidence');
          await capture('project-evidence-changes-loading', area + '.querySelector("[role=status]")');
          pending.resolve();
        } else {
          await run();
        }
        await seen(expected);
        await seen('Payout export');
        assert.equal(await browser.evaluate(details + '.open'), false);
        const read = fixture.requests.findLast(frame => frame.operation === 'search.call' && frame.body.method.tools_call.tool === toolName);
        assert.deepEqual(read.body.selection.index_ids, [indexes[0].id]);
        assert.equal(Object.hasOwn(read.body.method.tools_call.arguments, 'deadline_ms'), false);
        if (toolName === 'review_changes') assert.deepEqual(read.body.method.tools_call.arguments.input, {
          format: 'paths', text: [sourcePath, testPath].join('\n'), change: 'modified',
        });
        await capture('project-evidence-' + mode + '-partial', area + '.querySelector(' + JSON.stringify('table, [aria-label="Related evidence"]') + ')');
        if (mode === 'changes' || mode === 'related' || mode === 'map') {
          await browser.evaluate(details + '.querySelector("summary").click()');
          await capture('project-evidence-' + mode + '-technical-details', details + '.querySelector("summary")');
          await browser.evaluate(details + '.querySelector("summary").click()');
        }
      }
      await select(1, 'related');
      await select(2, indexes[0].id);
      await enter('input', sourcePath, 'input');
      relatedRefusal = 'tool_disabled';
      await run();
      await seen('Impact checks are off for Payout export. In the VS Code Command Palette, open AIRK Management. Choose Agents, then Agent policy settings.');
      await capture('impact-disabled', area + '.querySelector("[role=alert]")');
      assert.equal(await browser.evaluate(area + '.innerText.includes("tool_disabled")'), false);
      assert.equal(await browser.evaluate(details + '.open'), false);
      relatedRefusal = 'project_capacity_busy';
      await run();
      await seen('Another project is using the available workers.');
      await seen('Try again in 2 seconds.');
      assert.equal(await browser.evaluate(area + '.innerText.includes("project_capacity_busy")'), false);

      await select(1, 'changes');
      await select(2, indexes[0].id);
      await enter('textarea', 'missing-review-file.rs', 'input');
      await run();
      await seen('Some checks unavailable');
      const changed = area + '.querySelector(\'[aria-label="Changed files"] tbody tr\')';
      assert.deepEqual(await browser.evaluate('[...(' + changed + ').cells].map(cell => cell.innerText)'),
        ['missing-review-file.rs', 'Modified', 'Some checks unavailable', '']);
      await seen('Some files could not be read in Payout export.');
      assert.equal(await browser.evaluate(details + '.open'), false);
      await enter('textarea', sourcePath, 'input');
      crossed = true;
      await run();
      await seen('AIRK could not finish this evidence read. Check again or open Jobs and logs.');
      assert.equal(await browser.evaluate(area + '.querySelector(' + JSON.stringify('[aria-label="Changed files"]') + ') === null'), true);
      assert.equal(await browser.evaluate(details + '.open'), false);
      assert.equal(await browser.evaluate(area + '.innerText.includes(' + JSON.stringify(indexes[1].id) + ')'), false);
      await capture('project-evidence-changes-error', area + '.querySelector("[role=alert]")');
      crossed = false;
      relatedRefusal = '';
      const personUsingImpact = person(browser);
      const started = fixture.requests.length;
      nextHeldRead = Promise.withResolvers();
      hold = pending = Promise.withResolvers();
      await personUsingImpact.press(area + '.querySelector("fieldset button")');
      await personUsingImpact.see(area + '.innerText.includes("Reading indexed evidence")');
      try {
        await nextHeldRead.promise;
        await personUsingImpact.choose(area + '.querySelector("fieldset select")', 'related');
        await personUsingImpact.see(area + '.innerText.includes("Indexed path")');
      } finally { pending.resolve(); }
      await personUsingImpact.see(area + '.querySelector("fieldset select").value === "related"');
      assert.equal(await browser.evaluate(area + '.querySelector(\'[aria-label="Changed files"]\')'), null);
      assert.equal(fixture.requests.slice(started).filter(frame => frame.body.method?.tools_call?.tool === 'review_changes').length, 1);
      await go('Search');
      await browser.observed('!!document.querySelector("main input[type=search]")');
      await go('Activity');
      const runArea = 'document.querySelector(\'[aria-label="Run activity"]\')';
      const sessionChoice = runArea + '.querySelector(\'table[aria-label="Recorded sessions"] button\')';
      await browser.observed(sessionChoice);
      const date = await browser.evaluate('new Intl.DateTimeFormat(undefined,{dateStyle:"medium",timeStyle:"short"}).format(' + observedAt + ')');
      await browser.observed(sessionChoice + '?.closest("tr")?.innerText.includes(' + JSON.stringify(date) + ')');
      await capture('project-run-activity-ready');
      await browser.evaluate(sessionChoice + '.click()');
      await browser.observed(sessionChoice + '?.getAttribute("aria-pressed") === "true"');
      await capture('project-run-activity-selected', sessionChoice);
      await browser.observed(runArea + '?.innerText.includes("2 recorded events in this view.")');
      const timeline = runArea + '.querySelector(\'table[aria-label="Activity events"]\')';
      const rows = await browser.evaluate('[...' + timeline + '.tBodies[0].rows].map(row => ({ time: row.querySelector("time").dateTime, text: [...row.cells].slice(1).map(cell => cell.innerText) }))');
      assert.deepEqual(rows, [
        { time: new Date(observedAt).toISOString(), text: ['1 · Command started', 'cargo test payout::quotes_csv_amount', 'Outcome not recorded.'] },
        { time: new Date(observedAt + 3000).toISOString(), text: ['2 · Test results', 'Cargo', '2 passed, 1 failed, 0 ignored · payout::quotes_csv_amount'] },
      ]);
      await browser.observed(runArea + '?.innerText.includes("Some activity could not be recorded.")');
      assert.equal(await browser.evaluate(sessionChoice + '?.getAttribute("aria-pressed")'), 'true');
      assert.equal(await browser.evaluate(runArea + '.querySelector("details").open'), false);
      assert.equal(await browser.evaluate(runArea + '.innerText.includes(' + JSON.stringify(savedSession) + ')'), false);
      const read = fixture.requests.findLast(frame => frame.body.method?.tools_call?.tool === 'trail_query');
      assert.deepEqual(read.body.selection.index_ids, [indexes[0].id]);
      assert.deepEqual(read.body.method.tools_call.arguments, { session: savedSession, recording_index: indexes[0].id, capture: 'outline' });
      await capture('project-run-activity-result', timeline);
      const more = '[...' + runArea + '.querySelectorAll("button")].find(button => button.textContent === "Load more activity")';
      await browser.evaluate(more + '.click()');
      await browser.observed(runArea + '?.innerText.includes("Read completed")');
      const continued = fixture.requests.findLast(frame => frame.body.method?.tools_call?.tool === 'trail_query');
      assert.deepEqual(continued.body.selection, read.body.selection);
      assert.deepEqual(continued.body.method.tools_call.arguments, { session: savedSession, recording_index: indexes[0].id, capture: 'outline', cursor: 'private-activity-continuation' });
      assert.equal(await browser.evaluate('!!' + more), false);
      await go('Search');
    } finally {
      pending?.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('project Overview keeps navigation while reading the last observed indexing completion',
  { skip: browserSkip, timeout: 30_000 }, async t => {
    const waiting = Promise.withResolvers();
    const at = Date.UTC(2026, 11, 14, 16, 42);
    const namespace = '63'.repeat(16);
    const fixture = await projectShellFixture(files, { scopedResult: async ({ operation, body }) => {
      if (operation !== 'events.page') return undefined;
      assert.equal(body.events.project, logBinding);
      if (body.events.cursor === null) return { status: 'events', page: { namespace, oldest_sequence: 1, snapshot_through: 39, events: [] } };
      assert.deepEqual(body.events.cursor, { namespace, project: logBinding, after: 7, through: 39 });
      await waiting.promise;
      return { status: 'events', page: { namespace, snapshot_through: 39, events: [
        { project: logBinding, kind: 'job_succeeded', job_kind: 'index', observed_unix_ms: at },
        { project: logBinding, kind: 'job_succeeded', job_kind: 'verify', observed_unix_ms: at + 5000 },
      ] } };
    } });
    let browser;
    try {
      browser = await browserHarness();
      const user = person(browser);
      await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/manage/overview' });
      const main = 'document.querySelector("main")';
      await user.see(main + '.innerText.includes("Checking recent jobs")');
      assert.equal(await browser.evaluate(main + '.innerText.includes("Payout export")'), true);
      const openWorkbench = '[...document.querySelectorAll("main button")].find(node => node.textContent.trim() === "Open Workbench")';
      await user.see(openWorkbench + '?.disabled === false');
      waiting.resolve();
      const shown = await browser.evaluate('new Date(' + at + ').toLocaleString()');
      await user.see(main + '.innerText.includes(' + JSON.stringify(shown) + ')');
      const reads = fixture.requests.filter(frame => frame.operation === 'events.page');
      assert.equal(reads.length, 2);
      const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
      const scenes = process.env.AIRK_UI_REVIEW_SCENES?.split(',');
      if (directory && (!scenes || scenes.includes('project-overview'))) {
        (await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'project-overview' })).forEach(path => t.diagnostic(path));
      }
      const documentStart = await browser.evaluate('performance.timeOrigin');
      await user.press(openWorkbench);
      await user.see('location.pathname === ' + JSON.stringify(projectBase + '/workbench/search'));
      assert.equal(await browser.evaluate('performance.timeOrigin'), documentStart);
    } finally {
      waiting.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('service logs resolves the selected index to a project under the same catalog revision',
  { skip: browserSkip, timeout: 30_000 }, async t => {
    const waiting = Promise.withResolvers(), arrived = Promise.withResolvers();
    const identity = describe([indexes[0]]);
    const job = 'a4'.repeat(32);
    const fixture = await projectShellFixture(files, { scopedResult: async ({ operation, body }) => {
      if (operation === 'indexes.list') return { status: 'projects', page: { revision: 1, after: null,
        projects: [{ registration: { binding: logBinding, root: projectRoot, collection: indexes[0].collection }, paused: false }] } };
      if (operation !== 'catalog.page') return undefined;
      const input = body.catalog_page.request;
      let items;
      if (input.kind === 'memberships') {
        assert.equal(input.index_id, indexes[0].id);
        arrived.resolve();
        await waiting.promise;
        items = [{ kind: 'membership', value: { index_id: indexes[0].id, project_id: identity.project_id } }];
      } else if (input.kind === 'projects') {
        assert.equal(input.expected_catalog_revision, identity.catalog_revision);
        items = [{ kind: 'project', value: { id: identity.project_id, name: projectName } }];
      } else items = [{ kind: 'index', value: { id: indexes[0].id, name: 'Payout export', backing: {
        root: projectRoot, collection: indexes[0].collection, binding: logBinding } } }];
      return { status: 'catalog_page', page: { namespace: identity.namespace, revision: identity.catalog_revision, items, continuation: null } };
    } });
    let browser;
    try {
      browser = await browserHarness();
      const user = person(browser);
      const href = '/admin/spaces/service/manage/logs#logs?' + new URLSearchParams({ project: logBinding, job });
      await browser.call('Page.navigate', { url: fixture.origin + href });
      await user.see('document.querySelector("main").innerText.includes("Checking which projects contain this index")');
      await arrived.promise;
      assert.equal(await browser.evaluate('[...document.querySelectorAll("main button")].some(node => node.textContent.trim() === "Check folder logs")'), false);
      waiting.resolve();
      const link = '[...document.querySelectorAll("main a")].find(node => node.textContent.trim() === "Open logs in Payout demo")';
      await user.see(link);
      assert.equal(await browser.evaluate(link + '.getAttribute("href")'),
        projectBase + '/manage/logs#logs?' + new URLSearchParams({ index: indexes[0].id, job }));
      assert.equal(fixture.requests.filter(frame => frame.operation === 'logs.project_recent').length, 0);
      const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
      const scenes = process.env.AIRK_UI_REVIEW_SCENES?.split(',');
      if (directory && (!scenes || scenes.includes('jobs-project'))) {
        (await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'jobs-project' })).forEach(path => t.diagnostic(path));
      }
    } finally {
      waiting.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('project logs keeps the index and job in a reloaded bookmark with delayed lookup and read',
  { skip: browserSkip, timeout: 30_000 }, async t => {
    const lookup = Promise.withResolvers(), reading = Promise.withResolvers();
    const job = 'a4'.repeat(32), other = 'b5'.repeat(32);
    const fixture = await projectShellFixture(files, { scopedResult: async ({ operation, body }) => {
      if (operation === 'catalog.detail') await lookup.promise;
      if (operation !== 'logs.project_recent') return undefined;
      await reading.promise;
      assert.deepEqual(body, { scoped_logs: { request: { project: logBinding, limit: 32 } } });
      return { status: 'scoped_logs', page: { project: logBinding, tail_truncated: true, records: [
        { kind: 'job_failed', project: logBinding, job, observed_unix_ms: 1796659200000 },
        { kind: 'worker_stopped', project: logBinding, job: other, observed_unix_ms: 1796659300000 },
      ] } };
    } });
    let browser;
    try {
      browser = await browserHarness();
      const user = person(browser);
      const bookmark = projectBase + '/manage/logs#logs?' + new URLSearchParams({ index: indexes[0].id, job });
      await browser.call('Page.navigate', { url: fixture.origin + bookmark });
      await user.see('document.querySelector("main").innerText.includes("Checking the selected folder")');
      assert.equal(await browser.evaluate('document.querySelector("main select.field")?.value ?? [...document.querySelectorAll("main select")].find(node => node.value === ' + JSON.stringify(indexes[0].id) + ')?.value'), indexes[0].id);
      lookup.resolve();
      await browser.call('Page.reload');
      await user.see('location.pathname + location.search + location.hash === ' + JSON.stringify(bookmark));
      const read = '[...document.querySelectorAll("main button")].find(node => node.textContent.trim() === "Check folder logs")';
      await user.press(read);
      await user.see('document.querySelector("main").innerText.includes("Checking recent logs")');
      reading.resolve();
      await user.see('document.querySelector("main").innerText.includes("An indexing job failed")');
      const rendered = await browser.evaluate('document.querySelector("main").innerText');
      assert.match(rendered, /1 of 2 loaded entries shown/);
      assert.match(rendered, /Older entries are outside this view/);
      assert.doesNotMatch(rendered, /Indexing stopped|includes older entries/);
      assert.equal(fixture.requests.filter(frame => frame.operation === 'logs.project_recent').length, 1);
      const back = '[...document.querySelectorAll("main button")].find(node => node.textContent.trim() === "Back to Payout demo")';
      await user.see(back + '?.disabled === false');
      const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
      const scenes = process.env.AIRK_UI_REVIEW_SCENES?.split(',');
      if (directory && (!scenes || scenes.includes('logs-more'))) {
        (await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'logs-more' })).forEach(path => t.diagnostic(path));
      }
      const documentStart = await browser.evaluate('performance.timeOrigin');
      await user.press(back);
      await user.see('location.pathname === ' + JSON.stringify(projectBase + '/manage/overview'));
      assert.equal(await browser.evaluate('performance.timeOrigin'), documentStart);
    } finally {
      lookup.resolve(); reading.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('the report bookmark names its project and ignores a failed form read after leaving Help',
  { skip: browserSkip, timeout: 30_000 }, async t => {
    const waiting = Promise.withResolvers(), arrived = Promise.withResolvers();
    const fixture = await projectShellFixture(files, { scopedResult: async ({ operation }) => {
      if (operation !== 'workbench.feedback') return undefined;
      arrived.resolve();
      await waiting.promise;
      return undefined;
    } });
    let browser;
    try {
      browser = await browserHarness();
      const user = person(browser);
      const report = 'document.querySelector("#project-help-report")';
      await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/manage/help#help?report=1' });
      await user.see(report + '?.innerText.includes("project’s Workbench helper")');
      assert.equal(await browser.evaluate(report + '.querySelector("code").textContent'),
        'airk workbench --web --project ' + projectBase.split('/').at(-1));
      const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
      const scenes = process.env.AIRK_UI_REVIEW_SCENES?.split(',');
      if (directory && (!scenes || scenes.includes('help-report'))) {
        (await captureFixturePage(browser, { origin: fixture.origin, directory, scene: 'help-report' })).forEach(path => t.diagnostic(path));
      }
      const button = '[...' + report + '.querySelectorAll("button")].find(node => node.textContent === "Open feedback form")';
      await user.press(button);
      await user.see(report + '.innerText.includes("Opening the feedback form")');
      await arrived.promise;
      await user.press('[...document.querySelectorAll(".wk-rail nav a")].find(node => node.textContent.trim() === "Search")');
      await user.see('location.pathname.endsWith("/workbench/search")');
      waiting.resolve();
      await user.see('document.querySelector("main input[type=search]")');
      assert.equal(await browser.evaluate('!!' + report), false);
      assert.equal(fixture.requests.filter(frame => frame.operation === 'workbench.feedback').length, 1);
    } finally {
      waiting.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

const mainButton = label => '[...document.querySelectorAll("main button")].find(node => node.textContent.trim() === ' + JSON.stringify(label) + ')';
const mainShows = text => 'document.querySelector("main")?.innerText.includes(' + JSON.stringify(text) + ')';

async function captureCorrection(t, browser, fixture, scene) {
  const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
  const scenes = process.env.AIRK_UI_REVIEW_SCENES?.split(',');
  if (directory && (!scenes || scenes.includes(scene))) {
    (await captureFixturePage(browser, { origin: fixture.origin, directory, scene, fullPage: true }))
      .forEach(path => t.diagnostic(path));
  }
}

test('Usage requires a fresh export after the index and range change during a delayed reply',
  { skip: browserSkip, timeout: 45_000 }, async t => {
    const release = Promise.withResolvers();
    const binding = '51'.repeat(32), nextBinding = '52'.repeat(32);
    const firstCsv = 'day,calls\r\n2026-12-14,11\r\n', nextCsv = 'day,calls\r\n2026-12-13,27\r\n';
    const firstRead = { project: binding, read: { report: { days: 7, format: 'csv' } } };
    const nextRead = { project: nextBinding, read: { report: { days: 30, format: 'csv' } } };
    const fixture = await projectShellFixture(files, { scopedResult: async ({ operation, body }) => {
      if (operation === 'catalog.page') return { status: 'catalog_page', page: {
        namespace, revision, continuation: null, items: indexes.slice(0, 2).map((index, position) => ({
          kind: 'index', value: {
            id: index.id, name: index.name, backing: { binding: position ? nextBinding : binding, root: index.root },
          },
        })),
      } };
      if (operation !== 'usage.document') return undefined;
      const first = body.usage_document.project === binding;
      assert.deepEqual(body.usage_document, first ? firstRead : nextRead);
      if (first) await release.promise;
      return { status: 'usage_document', document: first ? firstCsv : nextCsv };
    } });
    let browser;
    try {
      const loaded = new EventEmitter();
      let firstResponse;
      browser = await browserHarness((method, params) => {
        if (method === 'Network.responseReceived' && params.response.url.endsWith('/usage.document')) {
          firstResponse ??= params.requestId;
        }
        if (method === 'Network.loadingFinished' && params.requestId === firstResponse) loaded.emit('export');
      });
      await browser.call('Network.enable');
      const user = person(browser);
      await browser.call('Page.navigate', { url: fixture.origin + '/admin/spaces/service/manage/usage' });
      const folder = 'document.querySelector(".admin-usage select")';
      await user.choose(folder, binding);
      await user.open('document.querySelector(".admin-usage details.panel")');
      await user.choose('document.querySelector(".admin-usage details.panel select")', 'csv');
      await user.press(mainButton('Prepare export'));
      await user.see(mainButton('Prepare export') + '?.disabled');
      await user.choose(folder, nextBinding);
      await user.choose('document.querySelector(".admin-usage label.narrow select")', '30');
      const delivered = once(loaded, 'export', { signal: AbortSignal.timeout(10_000) });
      release.resolve();
      await delivered;
      await user.see(mainButton('Prepare export') + ' && !' + mainButton('Prepare export') + '.disabled');
      assert.equal(await browser.evaluate('Boolean(' + mainButton('Copy CSV') + ' || ' + mainButton('Download CSV') + ')'), false);
      await captureCorrection(t, browser, fixture, 'usage-export-selection-changed');

      await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', { configurable: true,
        value: { writeText: async text => { window.copiedExport = text; } } });
        const objects = new Map();
        const createURL = URL.createObjectURL.bind(URL);
        URL.createObjectURL = blob => {
          const url = createURL(blob);
          objects.set(url, blob);
          return url;
        };
        HTMLAnchorElement.prototype.click = function () {
          const filename = this.download;
          objects.get(this.href).text().then(text => { window.downloadedExport = { filename, text }; });
        };`);
      await user.press(mainButton('Prepare export'));
      await user.see(mainShows('CSV report ready to export.'));
      await user.press(mainButton('Copy CSV'));
      await user.see(mainShows('Copied'));
      assert.equal(await browser.evaluate('window.copiedExport'), nextCsv);
      await user.press(mainButton('Download CSV'));
      await user.see('window.downloadedExport');
      assert.deepEqual(await browser.evaluate('window.downloadedExport'), { filename: 'airk-usage.csv', text: nextCsv });
      assert.deepEqual(fixture.requests.filter(call => call.operation === 'usage.document').map(call => call.body.usage_document),
        [firstRead, nextRead]);
      await captureCorrection(t, browser, fixture, 'usage-export-new-selection');
    } finally {
      release.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

const logsPath = projectBase + '/manage/logs';
const bookmarkedJob = 'a4'.repeat(32);
const folderSelect = 'document.querySelector("main label.field select")';
const folderLogs = mainButton('Check folder logs');
const logReads = fixture => fixture.requests.filter(frame => frame.operation === 'logs.project_recent');
const logsBookmark = index => logsPath + '#logs?' + new URLSearchParams({ index, job: bookmarkedJob });

test('Opening a job bookmark for the same Logs folder starts a new catalog lookup',
  { skip: browserSkip, timeout: 30_000 }, async t => {
    const release = Promise.withResolvers();
    let lookups = 0;
    const fixture = await projectShellFixture(files, { scopedResult: async ({ operation }) => {
      if (operation === 'catalog.detail' && ++lookups === 2) await release.promise;
      if (operation !== 'logs.project_recent') return undefined;
      return { status: 'scoped_logs', page: { project: logBinding, records: [
        { kind: 'job_failed', project: logBinding, job: bookmarkedJob, observed_unix_ms: 1796659200000 },
        { kind: 'worker_stopped', project: logBinding, job: 'b5'.repeat(32), observed_unix_ms: 1796659300000 },
      ] } };
    } });
    let browser;
    try {
      browser = await browserHarness();
      const user = person(browser);
      await browser.call('Page.navigate', { url: fixture.origin + logsPath });
      await user.choose(folderSelect, indexes[0].id);
      await user.see(folderLogs + ' && !' + folderLogs + '.disabled');
      assert.equal(lookups, 1);
      await browser.call('Page.navigate', { url: fixture.origin + logsBookmark(indexes[0].id) });
      await user.see(mainShows('Selected job') + ' && ' + mainShows('Checking the selected folder'));
      assert.equal(await browser.evaluate(folderLogs + '.disabled'), true);
      assert.deepEqual(logReads(fixture), []);
      release.resolve();
      await user.press(folderLogs);
      await user.see(mainShows('1 of 2 loaded entries shown'));
      assert.equal(lookups, 2);
      assert.equal(await browser.evaluate(mainShows('An indexing job failed')), true);
      assert.equal(await browser.evaluate(mainShows('Indexing stopped')), false);
      assert.deepEqual(logReads(fixture).map(call => call.body), [{ scoped_logs: { request: { project: logBinding, limit: 32 } } }]);
      await captureCorrection(t, browser, fixture, 'logs-restored-job');
    } finally {
      release.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('A Logs bookmark for a folder outside the project cannot read the previous folder',
  { skip: browserSkip, timeout: 30_000 }, async t => {
    const fixture = await projectShellFixture(files);
    let browser;
    try {
      browser = await browserHarness();
      const user = person(browser);
      await browser.call('Page.navigate', { url: fixture.origin + logsPath });
      await user.choose(folderSelect, indexes[0].id);
      await user.see(folderLogs + ' && !' + folderLogs + '.disabled');
      await browser.call('Page.navigate', { url: fixture.origin + logsBookmark(indexes[1].id) });
      await user.see(mainShows('The folder in this bookmark is unavailable in this project.'));
      assert.equal(await browser.evaluate(folderSelect + '.value'), '');
      assert.equal(await browser.evaluate(folderLogs + '.disabled'), true);
      assert.deepEqual(logReads(fixture), []);
      await captureCorrection(t, browser, fixture, 'logs-unavailable-bookmark');

      await user.choose(folderSelect, indexes[0].id);
      await user.press(folderLogs);
      await user.see(mainShows('No recent log entries'));
      assert.equal(await browser.evaluate(mainShows('Selected job')), false);
      assert.deepEqual(logReads(fixture).map(call => call.body), [{ scoped_logs: { request: { project: logBinding, limit: 32 } } }]);
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

const feedbackCases = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/browser_feedback_cases.json', import.meta.url)));
const feedbackRef = {
  owner_generation: feedbackCases.prepared.owner_generation,
  review_id: feedbackCases.prepared.review_id,
};
const plainHelpPath = projectBase + '/manage/help';
const feedbackForm = 'document.querySelector("#project-help-report fieldset")';
const feedbackPreview = 'document.querySelector(\'[aria-label="Final public issue"]\')';
const unconfirmedFeedback = mainShows('AIRK could not confirm that the request reached the helper');

async function reviewFeedback(fixture, browser, user, { plainHelp = false } = {}) {
  const path = plainHelp ? plainHelpPath : plainHelpPath + '#help?report=1';
  await browser.call('Page.navigate', { url: fixture.origin + path });
  if (plainHelp) await user.press(mainButton('Report a problem'));
  await user.press(mainButton('Open feedback form'));
  await user.choose(feedbackForm + '?.querySelector("select")', feedbackCases.draft.kind);
  await user.type(feedbackForm + '.querySelector("input[required]")', feedbackCases.draft.title);
  for (const [index, value] of feedbackCases.draft.fields.entries()) {
    if (value) await user.type(feedbackForm + '.querySelectorAll("textarea")[' + index + ']', value);
  }
  await user.press(mainButton('Preview issue'));
  await user.press(mainButton('Request issue confirmation'));
}

function feedbackFixture(release, status) {
  return projectShellFixture(files, { exchange: async ({ operation, body }) => {
    if (operation !== 'workbench.feedback') return undefined;
    if (body.action === 'form') return { envelope: { result: feedbackCases.form } };
    if (body.action === 'prepare') {
      assert.deepEqual(body, feedbackCases.draft);
      return { envelope: { result: feedbackCases.prepared } };
    }
    if (body.action === 'request_review') {
      assert.deepEqual(body, { action: 'request_review', ...feedbackRef });
      await release.promise;
      return { stream: async () => {} };
    }
    if (body.action === 'status') {
      assert.deepEqual(body, { action: 'status', ...feedbackRef });
      return status;
    }
  } });
}

function feedbackActions(fixture) {
  return fixture.requests.filter(call => call.operation === 'workbench.feedback').map(call => call.body.action);
}

async function assertFeedbackPreview(browser) {
  assert.deepEqual(await browser.evaluate('[...' + feedbackPreview + '.querySelectorAll("pre")].map(node => node.textContent)'),
    [feedbackCases.prepared.title, feedbackCases.prepared.body]);
  assert.equal(await browser.evaluate(mainButton('Request issue confirmation') + '.disabled'), true);
}

test('Leaving and returning to Help preserves the exact unconfirmed issue and its status read',
  { skip: browserSkip, timeout: 45_000 }, async t => {
    const release = Promise.withResolvers();
    const fixture = await feedbackFixture(release, { envelope: { result: { status: 'pending', review_id: feedbackRef.review_id } } });
    let browser;
    try {
      browser = await browserHarness();
      const user = person(browser);
      await reviewFeedback(fixture, browser, user);
      await user.see(mainShows('Checking issue submission…'));
      release.resolve();
      await user.see(unconfirmedFeedback);
      await user.key('k', { modifiers: 2 });
      await user.see('location.pathname.endsWith("/workbench/search") && !' + feedbackPreview);
      await browser.evaluate('history.back()');
      await user.see(unconfirmedFeedback + ' && ' + mainButton('Check status'));
      await assertFeedbackPreview(browser);
      assert.deepEqual(feedbackActions(fixture), ['form', 'prepare', 'request_review']);
      await captureCorrection(t, browser, fixture, 'feedback-after-return');
      await user.press(mainButton('Check status'));
      await user.see(mainButton('Check status') + ' && !' + mainButton('Check status') + '.disabled && !(' + unconfirmedFeedback + ')');
      assert.deepEqual(feedbackActions(fixture), ['form', 'prepare', 'request_review', 'status']);
    } finally {
      release.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('An expired feedback status keeps the reviewed issue and offers one new form',
  { skip: browserSkip, timeout: 45_000 }, async t => {
    const release = Promise.withResolvers();
    const fixture = await feedbackFixture(release, {
      status: 409, envelope: { ok: false, error: { class: 'refused', code: 'feedback_review_stale', retryable: false } },
    });
    let browser;
    try {
      browser = await browserHarness();
      const user = person(browser);
      await reviewFeedback(fixture, browser, user);
      await user.see(mainShows('Checking issue submission…'));
      release.resolve();
      await user.see(unconfirmedFeedback);
      await user.press(mainButton('Check status'));
      await user.see(mainShows('The issue may already have been posted.'));
      await assertFeedbackPreview(browser);
      assert.equal(await browser.evaluate('Boolean(' + mainButton('Check status') + ')'), false);
      assert.deepEqual(feedbackActions(fixture), ['form', 'prepare', 'request_review', 'status']);
      await captureCorrection(t, browser, fixture, 'feedback-expired-review');

      await user.press(mainButton('Open a new feedback form'));
      await user.see(feedbackForm + ' && !' + feedbackForm + '.disabled && !' + feedbackPreview);
      assert.equal(await browser.evaluate(feedbackForm + '.querySelector("input[required]").value'), '');
      assert.deepEqual(feedbackActions(fixture), ['form', 'prepare', 'request_review', 'status', 'form']);
    } finally {
      release.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('Plain project Help keeps the new form open after a lost confirmation and expired status',
  { skip: browserSkip, timeout: 45_000 }, async t => {
    const release = Promise.withResolvers();
    const fixture = await feedbackFixture(release, {
      status: 409, envelope: { ok: false, error: { class: 'refused', code: 'feedback_review_stale', retryable: false } },
    });
    let browser;
    try {
      browser = await browserHarness();
      const user = person(browser);
      await reviewFeedback(fixture, browser, user, { plainHelp: true });
      await user.see(mainShows('Checking issue submission…'));
      release.resolve();
      await user.see(unconfirmedFeedback);
      assert.equal(await browser.evaluate('location.pathname + location.hash'), plainHelpPath);
      await user.key('k', { modifiers: 2 });
      await user.see('location.pathname.endsWith("/workbench/search") && !' + feedbackPreview);
      await browser.evaluate('history.back()');
      await user.see('location.pathname + location.hash === ' + JSON.stringify(plainHelpPath) + ' && ' + mainButton('Check status'));
      await user.press(mainButton('Check status'));
      await user.see(mainShows('The issue may already have been posted.'));
      await assertFeedbackPreview(browser);
      assert.deepEqual(feedbackActions(fixture), ['form', 'prepare', 'request_review', 'status']);

      await user.press(mainButton('Open a new feedback form'));
      await user.see(feedbackForm + '?.checkVisibility() && !' + feedbackForm + '.disabled && !' + feedbackPreview);
      const title = feedbackForm + '.querySelector("input[required]")';
      assert.equal(await browser.evaluate(title + '.value'), '');
      await captureCorrection(t, browser, fixture, 'feedback-new-form-from-plain-help');
      await user.type(title, 'New report');
      assert.deepEqual(feedbackActions(fixture), ['form', 'prepare', 'request_review', 'status', 'form']);
    } finally {
      release.resolve();
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('unavailable project keeps the shared shell and a picker recovery link',
  { skip: browserSkip, timeout: 30_000 }, async () => {
    const fixture = await projectShellFixture(files, { state: 'not_found' });
    let browser;
    try {
      browser = await browserHarness();
      await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/workbench/search' });
      await browser.observed('document.querySelector(".wk-shell .wk-main h1")?.textContent === "Project not found"');
      assert.equal(await browser.evaluate('document.querySelector(".wk-main section a").getAttribute("href")'), projectsPage);
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });

test('project Management names a missing folder and reveals its exact path',
  { skip: browserSkip, timeout: 30_000 }, async () => {
    const observation = describe([{ ...indexes[0], root: projectRoot, name: 'Payout export' }], { state: 'partial', name: projectName });
    observation.members[0].roots[0].state = 'missing';
    const fixture = await projectShellFixture(files, {
      exchange: ({ operation }) => operation === 'project.describe' ? { envelope: { result: observation } } : undefined,
    });
    let browser;
    try {
      browser = await browserHarness();
      await browser.call('Page.navigate', { url: fixture.origin + projectBase + '/manage/overview' });
      const area = 'document.querySelector(\'[aria-label="Folders in this project"]\')';
      await browser.observed(area + '?.textContent.includes("payout · Folder missing")');
      assert.equal(await browser.evaluate(area + '.checkVisibility()'), true);
      assert.equal(await browser.evaluate(area + '.innerText.includes(' + JSON.stringify(projectRoot) + ')'), false);
      const path = area + '.querySelector(".airk-source-path")';
      assert.equal(await browser.evaluate(path + '.open'), false);
      assert.equal(await browser.evaluate(path + '.querySelector("summary").innerText'), 'Show folder path');
      await browser.evaluate(path + '.querySelector("summary").click()');
      assert.equal(await browser.evaluate(path + '.querySelector("p").innerText'), projectRoot);
      assert.match(await browser.evaluate(area + '.innerText'), /payout · Folder missing/);
    } finally {
      try { await browser?.close(); } finally { await fixture.close(); }
    }
  });
