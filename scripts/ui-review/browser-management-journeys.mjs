// SPDX-License-Identifier: Apache-2.0
// Grouped product navigation checks against the authenticated private fixture.
import assert from 'node:assert/strict';
import { person } from '../../packages/admin/test/person.mjs';
import { pageName } from '../../packages/ui/src/destinations.ts';
import { TERMS } from '../../packages/ui/src/terms.ts';

const serviceRoot = '/admin/spaces/service/manage/';
const element = selector => 'document.querySelector(' + JSON.stringify(selector) + ')';
const panel = title => '[...document.querySelectorAll("main .panel")].find(node => node.querySelector("h2")?.textContent === ' + JSON.stringify(title) + ')';
const byText = (scope, selector, label) => '[...(' + scope + ')?.querySelectorAll(' + JSON.stringify(selector) +
  ') ?? []].find(node => node.getClientRects().length && !node.matches(":disabled") && (node.getAttribute("aria-label") || node.innerText).replace(/\\s+/g, " ").trim() === ' + JSON.stringify(label) + ')';

const projectsOpen = 'location.pathname.endsWith("/manage/projects") && document.querySelector(\'select[aria-label="Project"]:enabled\')';

export async function managementJourneys({ browser, origin, project, observations, waitFor, checks, failures }) {
  const user = person(browser);
  const main = element('main');
  const rail = name => element('#console-navigation [aria-label="' + name + '"]');
  const query = (selector, title) => byText(main, selector, title);
  const click = target => user.press(target);
  const sent = async (operation, target, expected) => {
    const start = observations.length;
    await click(target);
    const row = await waitFor(operation, start);
    assert.equal(row.status, 200);
    assert.equal(row.envelope.ok, true);
    if (expected) assert.deepEqual(row.input, expected);
    return row;
  };
  const record = (scope, label, witness) => checks.push({ scope, label, witness });
  const go = async (name, route, target = rail(name)) => {
    await click(target);
    await browser.observed('location.pathname+location.hash===' + JSON.stringify(serviceRoot + route) +
      ' && !!document.querySelector("#console-navigation [aria-current=page]")');
    record(target === rail(name) ? 'Management rail' : 'Overview panel', name, 'Activated and reached ' + route);
  };

  // Folder defaults, Record settings and Local scoring status are the tabs of Settings.
  const settings = async (id, route) => {
    const name = pageName(id);
    await click(rail(pageName('settings')));
    await click(byText(element('[aria-label="Settings views"]'), 'button', name));
    await browser.observed('location.pathname+location.hash===' + JSON.stringify(serviceRoot + route) +
      ' && document.querySelector("#console-navigation [aria-current=page]")?.getAttribute("aria-label")===' + JSON.stringify(pageName('settings')));
    record('Settings views', name, 'Activated and reached ' + route);
  };

  const overview = async () => {
    await browser.call('Page.navigate', { url: origin + serviceRoot + 'overview' });
    await browser.observed('document.querySelector(".admin-overview")');
  };
  // The link loads a new page, which ends a watch that started on the old one.
  const arrived = condition => browser.observed(condition).catch(error => {
    if (!/navigated or closed/.test(error.message)) throw error;
    return browser.observed(condition);
  });
  const step = async (name, check) => {
    try { await check(); }
    catch (error) { failures.push({ name, message: error.message, path: await browser.evaluate('location.pathname').catch(() => '') }); }
  };

  await step('Indexes and named project', async () => {
    await overview();
    await go('Indexes and sources', 'index-library', byText(panel('Indexes'), 'button', 'Indexes and sources'));
    await browser.observed('document.querySelector(\'table[aria-label="Indexes"]\')');
    await go(pageName('projects'), 'projects');
    await browser.observed(projectsOpen);
    await user.choose(element('select[aria-label="Project"]'), project);
    const workbench = '/admin/spaces/' + project + '/workbench/search';
    const beforeProject = observations.length;
    await click(byText(main, 'a', pageName('workbench')));
    assert.equal((await waitFor('project.describe', beforeProject)).envelope.result.project_id, project);
    await browser.observed('location.pathname===' + JSON.stringify(workbench) + ' && !!document.querySelector(".wk-rail")');
    record(pageName('projects'), pageName('workbench'), 'Opened the named project and received its matching project.describe');
  });
  await step('Jobs and logs', async () => {
    await overview();
    await go('Jobs and logs', 'activity', byText(panel('Indexing activity'), 'button', 'Jobs and logs'));
    for (const [tab, title, label, operation] of [[undefined, 'Recent jobs', 'Check again', 'events.page'],
      ['Events', 'Recent events', 'Refresh', 'events.page'], ['Requests', 'Saved requests', 'Refresh', 'requests.list']]) {
      if (tab) await click(query('button', tab));
      const read = await sent(operation, byText(panel(title), 'button', label));
      record(title, label, operation + ' returned ' + read.envelope.result.status);
    }
    await click(query('button', 'Logs'));
    await browser.observed('location.pathname.endsWith("/logs")');
    record('Activity views', 'Logs', 'Opened the Logs tab');
    // The folder list comes after the page and moves the button beside it.
    await browser.observed('[...(' + panel('Recent service logs') + ').querySelectorAll("option")].length > 1');
    await sent('logs.recent', byText(panel('Recent service logs'), 'button', 'Check recent service logs'));
    record('Recent service logs', 'Check recent service logs', 'Received the service log page');
    await click(query('button', 'Jobs'));
    await browser.observed('location.pathname.endsWith("/activity")');
    record('Activity views', 'Jobs', 'Returned to the Jobs tab');
    await click(query('button', 'Usage'));
    await browser.observed('location.pathname.endsWith("/usage")');
    record('Activity views', 'Usage', 'Opened the Usage tab');
    await go('Jobs and logs', 'activity');

  });
  await step('Service runtime and storage', async () => {
    await overview();
    await go('Service and recovery', 'service', byText(panel('Local service'), 'button', 'Service and recovery'));
    await overview();
    await go('Service and recovery', 'service');
    const resources = await sent('service.resources', byText(panel('Resources'), 'button', 'Refresh resources'), 'resources');
    assert.ok(resources.envelope.result.observation);
    await browser.observed('(' + panel('Resources') + ')?.innerText.includes("Last observed")');
    record('Resources', 'Refresh resources', 'Received and displayed a dated native resource report');
    await click(query('button', 'Storage'));
    await browser.observed('location.pathname.endsWith("/storage")');
    record('Service views', 'Storage', 'Opened the Storage tab');
    await sent('storage.inventory', byText(panel('Storage inventory'), 'button', 'Check storage'));
    record('Storage inventory', 'Check storage', 'Received native storage inventory');
    for (const title of ['Clean up the cache', 'Clean up closed logs']) {
      const result = await sent('storage.purge_plan', byText(panel(title), 'button', 'Review purge plan'));
      assert.ok(result.envelope.result.plan);
      await browser.observed('(' + panel(title) + ')?.querySelector("input")');
      record(title, 'Review purge plan', 'Rendered the confirmation for the actual native plan');
    }
    await click(query('button', 'Verification'));
    await browser.observed('location.pathname.endsWith("/recovery")');
    record('Service views', 'Verification', 'Opened the Verification tab');
    await click(query('button', 'Service'));
    await browser.observed('location.pathname.endsWith("/service")');
    record('Service views', 'Service', 'Returned to the service runtime');
  });
  await step('Agents and workspace defaults', async () => {
    await overview();
    await go('Agents', 'agents');
    await sent('workbench.client_inventory', query('button', 'Check installed agents'));
    record('Installed agent CLIs', 'Check installed agents', 'Received the native installed-client inventory');
    await click(query('button', 'Agent settings'));
    await browser.observed('location.pathname.endsWith("/agent-settings")');
    record('Agents views', 'Agent settings', 'Opened the private owner settings view');
    await settings('folder-defaults', 'agents#agents?view=workspaces');
    await browser.observed('document.querySelector("#workspace-defaults-heading")');
  });
  await step('Record settings', async () => {
    await overview();
    await settings('records', 'records');
    const recordLink = element('a[href="/admin/spaces/' + project + '/workbench/records"]');
    await click(recordLink);
    await browser.observed('location.pathname===' + JSON.stringify('/admin/spaces/' + project + '/workbench/records') + ' && !!document.querySelector(".wk-rail")');
    record('Project picker', 'View records', 'Opened the matching project records');
  });
  await step('Local scoring status', async () => {
    await overview();
    await settings('scoring', 'scoring');
    await sent('workbench.scoring_status', query('button', 'Check again'));
    await browser.observed('document.querySelector(\'main [aria-label="Local scoring settings"]\')');
    record('Local scoring status', 'Check again', 'Received and displayed the native scoring settings');
    await browser.call('Page.navigate', { url: origin + '/admin/spaces/' + project + '/workbench/search#local-scoring' });
    await arrived('location.pathname==="/admin/spaces/service/manage/scoring" && document.querySelector(\'main [aria-label="Local scoring settings"]\')');
    record('Local scoring status', 'Scoring bookmark redirect', 'The old project #local-scoring address opened Local scoring status');
  });
  await step('Project fallback navigation', async () => {
    const absent = project.replace(/[a-f0-9](?=[a-f0-9]*$)/, digit => digit === 'a' ? 'b' : 'a');
    assert.notEqual(absent, project);
    const fallback = '/admin/spaces/' + absent + '/manage/overview';
    await browser.call('Page.navigate', { url: origin + fallback });
    const picker = byText(main, 'a', 'Choose a project');
    await browser.observed(picker);
    await click(picker);
    await browser.observed(projectsOpen);
    record('Project fallback', 'Choose a project', 'The absent project directed back to the real Projects page');
    await browser.call('Page.navigate', { url: origin + fallback });
    const projectMenu = element('.project-pick select[aria-label="Project"]');
    await browser.observed(projectMenu + ' && [...(' + projectMenu + ').options].some(option => option.value === ' + JSON.stringify(project) + ')');
    await user.pick(projectMenu, project);
    await arrived('location.pathname===' + JSON.stringify('/admin/spaces/' + project + '/workbench/search') + ' && !!document.querySelector(".wk-rail")');
    record('Project fallback', 'Project', 'The unavailable project menu opened the chosen real project');
    await browser.call('Page.navigate', { url: origin + fallback });
    await click(element('a[data-help-action=help]'));
    await browser.observed('location.pathname.endsWith("/manage/help") && document.querySelector(".help-screen")');
    record('Project fallback', 'Help', 'The unavailable project header opened real Browser Help');
    await overview();
    await click(rail(pageName('workbench')));
    // It opens the project used last, which the steps above opened.
    await arrived('location.pathname===' + JSON.stringify('/admin/spaces/' + project + '/workbench/search') + ' && !!document.querySelector(".wk-rail")');
    record('Management rail', pageName('workbench'), 'Opened the Workbench of the project used last');
  });
  await step('Help', async () => {
    await overview();
    await go('Help', 'help');
    await browser.observed('document.querySelector(".help-screen")');
    for (const name of ['Search guides', 'Help home', 'Getting started']) {
      await click(byText(element('.help-rail'), 'button', name));
      await browser.observed(name === 'Search guides' ? 'document.activeElement?.matches(".help-search input")'
        : byText(element('.help-rail'), 'button[aria-current=page]', name));
      record('Help navigation', name, name === 'Search guides' ? 'Focused the original Help search box' : 'Changed the active Help destination');
    }
    await click(byText(element('.help-rail'), 'button', 'Help home'));
    const openReport = query('button', 'Report a problem');
    await click(openReport);
    await browser.observed('document.querySelector("#help-report-draft .admin-projects")');
    record('Help', 'Report a problem', 'Opened the named project draft picker without sending feedback');
    for (const label of [
      'Agent connections', 'Jobs and recovery', 'Saved records and access',
      'Create your first index Make a folder searchable.', 'Find a passage Search files and check a source.',
      'Connect an agent Choose which files it can read.', 'AIRK cannot connect to the service',
      'A folder is missing from search', 'An indexing job stopped', 'An index needs rebuilding', 'My agent cannot read a folder',
    ]) {
      await step('Help: ' + label, async () => {
        await click(byText(element('.help-rail'), 'button', 'Help home'));
        const button = query('button', label);
        await click(button);
        const article = element('.help-article h1');
        await browser.observed(article + '?.textContent.trim().length');
        record('Help', label, 'Opened the chosen guide and received its readable article');
      });
    }
    for (const region of ['.help-rail', '.help-body']) {
      for (const label of ['Indexes and sources', 'Search and evidence']) {
        await click(byText(element('.help-rail'), 'button', 'Help home'));
        await click(byText(element(region), 'button', label));
        await browser.observed(element('.help-article h1') + '?.textContent.trim().length');
        record('Help', label, 'Opened the named topic from both available regions');
      }
    }
    await click(byText(element('.help-breadcrumb'), 'button', 'Help'));
    await browser.observed(byText(element('.help-rail'), 'button[aria-current=page]', 'Help home'));
    record('Help', 'Help', 'The article breadcrumb returned to Help home');
    const helpInput = element('.help-search input[name=question]');
    await user.type(helpInput, 'index a folder');
    const searched = await sent('search.call', query('button', 'Search'));
    assert.equal(searched.input.tools_call.tool, 'help');
    await browser.observed('document.querySelector(".help-body button[data-guide]")');
    record('Help', 'Ask a question or search Help', 'Submitted a fictional guide question to the native Help operation');
    record('Help', 'Search', 'Presented native matching guides');
    await click(byText(element('.help-rail'), 'button', 'Help home'));
    const guides = query('summary', 'All guides');
    await click(guides);
    await browser.observed('(' + guides + ')?.parentElement.open');
    record('Help', 'All guides', 'Opened the guide catalog below the topic list');
    const workbench = byText(element('.help-rail'), 'a', 'Workbench');
    await click(workbench);
    await browser.observed(projectsOpen);
    record('Help', 'Workbench', 'The service Help destination opened the named project picker');
    await overview();
    await go('Help', 'help');
    const management = byText(element('.help-rail'), 'a', 'Management');
    await click(management);
    await arrived('location.pathname.endsWith("/index-library") && !!document.querySelector(\'table[aria-label="Indexes"]\')');
    record('Help', 'Management', 'The online Help destination opened its Management bookmark');
  });
  await overview();
}

const workbenchNav = label =>
  '[...document.querySelectorAll(\'nav[aria-label="Workbench pages"] a\')].find(node => node.getClientRects().length && node.querySelector(".wk-nav-label")?.textContent.trim() === ' + JSON.stringify(label) + ')';

export async function workbenchRailJourney({ browser, origin, project, observations, waitFor, checks, failures }) {
  const user = person(browser);
  const base = '/admin/spaces/' + project;
  const search = base + '/workbench/search';
  const button = label => workbenchNav(label);
  try {
    await browser.call('Page.navigate', { url: origin + search });
    await browser.observed(button('Search') + '?.getAttribute("aria-current")==="page"');
    const searchField = element('form[role=search] input[type=search]');
    const before = observations.length;
    await user.type(searchField, 'wb_probe');
    await user.key('Enter');
    const result = await waitFor('search.call', before, row => row.input?.method?.tools_call?.arguments?.query === 'wb_probe');
    assert.equal(result.status, 200);
    await browser.observed('document.querySelector(\'ul[aria-label="Search results"]\')?.innerText.includes("api/probe.rs")');
    checks.push({ scope: 'Workbench shell', label: 'Search this project', witness: 'Submitted the scoped native query and rendered its fixture citation' });
    const browse = element('[data-help-action=browse-files]');
    await user.press(browse);
    await browser.observed('document.querySelector(".wk-project-tree") && document.querySelector("[data-help-action=find-unindexed-folders]")');
    checks.push({ scope: 'Workbench shell', label: 'Browse files', witness: 'Expanded the current project’s file tree and unindexed folder finder' });
    const projectMenu = element('.project-pick select[aria-label="Project"]');
    await browser.observed(projectMenu + '?.value === ' + JSON.stringify(project));
    checks.push({ scope: 'Workbench shell', label: 'Project', witness: 'The rail project selector retained the admitted project without mutating selection' });
  } catch (error) { failures.push({ name: 'Workbench header and workspace controls', message: error.message }); }
  const expected = [
    ['Search', search, 'Search'],
    ['Evidence', base + '/workbench/evidence', 'Evidence'],
    ['Context', base + '/workbench/context', 'Context'],
    ['Activity', base + '/workbench/activity', 'Activity'],
    ['Records', base + '/workbench/records', 'Records'],
    ['Management', base + '/manage/overview', 'Management'],
    ['Help', base + '/manage/help', 'Help'],
  ];
  try {
    await browser.call('Page.navigate', { url: origin + base + '/manage/overview' });
    await browser.observed(button('Management') + '?.getAttribute("aria-current")==="page"');
    await user.press(element('[data-help-action=project-index-library]'));
    await browser.observed(element('[data-help-action=return-to-project]'));
    checks.push({ scope: 'Workbench shell', label: 'Add a folder', witness: 'Opened index setup within the current project from Management' });
    await user.press(element('[data-help-action=return-to-project]'));
    await browser.observed(button('Management') + '?.getAttribute("aria-current")==="page"');
  } catch (error) { failures.push({ name: 'Workbench navigation: Add a folder', message: error.message }); }
  for (const [name, path, selected] of expected) {
    try {
      await browser.call('Page.navigate', { url: origin + search });
      await browser.observed(button('Search') + '?.getAttribute("aria-current")==="page"');
      const control = button(name);
      await user.press(control);
      await browser.observed('location.pathname+location.hash===' + JSON.stringify(path) +
        ' && ' + button(selected) + '?.getAttribute("aria-current")==="page"');
      checks.push({ scope: 'Workbench pages', label: name, witness: 'Activated and reached the expected native browser route' });
    } catch (error) {
      failures.push({ name: 'Workbench navigation: ' + name, message: error.message,
        path: await browser.evaluate('location.pathname').catch(() => '') });
    }
  }
}

export async function workbenchContextJourney({ browser, checks, failures }) {
  const user = person(browser);
  const mark = (scope, label, witness) => checks.push({ scope, label, witness });
  const click = selector => user.press(selector);
  const scope = element('.wk-agent');
  const step = async (name, work) => {
    try { await work(); } catch (error) { failures.push({ name, message: error.message }); }
  };
  await step('Native citation to conversation context', async () => {
    const add = element('ul[aria-label="Search results"] [data-help-action=add-to-context]');
    await click(add);
    await browser.observed(add + '?.getAttribute("aria-pressed")==="true"');
    mark('Workbench task', '+ Add to context', 'Added the source read through the current project to the conversation context');
    await click(workbenchNav('Context'));
    await browser.observed('document.querySelector("main")?.innerText.includes("api/probe.rs")');
    mark('Workbench pages', 'Context', 'The Context page showed the named indexed passage');
    // This run has no Workbench helper, so the conversation shows how to start one. The run
    // AIRK_WORKBENCH_SWEEP=conversation uses its message, views, instructions and evidence switch.
    await browser.observed(scope + '?.innerText.includes("airk workbench --web --project ")');
    for (const label of ['Copy command', 'Check again']) await browser.observed(byText(scope, 'button', label));
    mark('Agent conversation', 'Check again', 'The conversation named the command that starts its helper');
  });
  await step('Scoped claim source and brief actions', async () => {
    await click(workbenchNav('Context'));
    await browser.observed(workbenchNav('Context') + '?.getAttribute("aria-current")==="page"');
    const compare = byText(element('main'), 'summary', 'Compare sources');
    await click(compare);
    await browser.observed(compare + '?.parentElement.open');
    const container = compare + '.parentElement';
    await click(byText(container, 'button', 'Choose cited source'));
    await browser.observed(element('.wk-inspector'));
    const selector = element('select[aria-label="Claim cited source"]');
    await browser.observed(selector + '?.options.length > 1');
    await user.choose(selector, await browser.evaluate(selector + '.options[1].value'));
    await browser.observed('document.querySelector(".wk-inspector")?.innerText.includes("api/probe.rs")');
    // The same button names the inspector once the claim has its source.
    await click(byText(container, 'button', 'Inspect source →'));
    await browser.observed('!' + element('.wk-inspector'));
    await click(byText(container, 'button', 'Inspect source →'));
    await browser.observed(element('.wk-inspector'));
    mark('Workbench task', 'Inspect source →', 'Opened the actual current project’s claim source inspector');
    await click(byText(container, 'button', 'Pin to brief'));
    await browser.observed(byText(container, 'button', 'Unpin from brief'));
    mark('Workbench task', 'Pin to brief', 'Pinned the selected source and observed the resulting unpin action');
  });
}