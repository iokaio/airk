// SPDX-License-Identifier: Apache-2.0
// Grouped product navigation checks against the authenticated private fixture.
import assert from 'node:assert/strict';

const serviceRoot = '/admin/spaces/service/manage/';
const element = selector => 'document.querySelector(' + JSON.stringify(selector) + ')';
const panel = title => '[...document.querySelectorAll("main .panel")].find(node => node.querySelector("h2")?.textContent === ' + JSON.stringify(title) + ')';
const byText = (scope, selector, label) => '[...(' + scope + ')?.querySelectorAll(' + JSON.stringify(selector) +
  ') ?? []].find(node => node.getClientRects().length && !node.matches(":disabled") && (node.getAttribute("aria-label") || node.innerText).replace(/\\s+/g, " ").trim() === ' + JSON.stringify(label) + ')';

export async function managementJourneys({ browser, origin, project, observations, waitFor, checks, failures }) {
  const main = element('main');
  const rail = name => element('#console-navigation [aria-label="' + name + '"]');
  const query = (selector, title) => byText(main, selector, title);
  const click = async target => {
    await browser.observed('(() => {const node=' + target +
      ';if(!node || node.matches(":disabled"))return false;node.click();return true})()');
  };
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

  const overview = async () => {
    await browser.call('Page.navigate', { url: origin + serviceRoot + 'overview' });
    await browser.observed('document.querySelector(".admin-overview")');
  };
  const step = async (name, check) => {
    try { await check(); }
    catch (error) { failures.push({ name, message: error.message, path: await browser.evaluate('location.pathname').catch(() => '') }); }
  };

  await step('Indexes and named project', async () => {
    await overview();
    await go('Indexes and sources', 'index-library', byText(panel('Indexes'), 'button', 'Indexes and sources'));
    await browser.observed('document.querySelector("#browser-projects")');
    const projectManagement = '/admin/spaces/' + project + '/manage/overview';
    const settings = element('a[href="' + projectManagement + '"]');
    const beforeProject = observations.length;
    await click(settings);
    assert.equal((await waitFor('project.describe', beforeProject)).envelope.result.project_id, project);
    await browser.observed('location.pathname===' + JSON.stringify(projectManagement) + ' && !!document.querySelector(".wk-rail")');
    record('Project picker', 'Manage project', 'Opened the named project and received its matching project.describe');
  });
  await step('Jobs and logs', async () => {
    await overview();
    await go('Jobs and logs', 'activity', byText(panel('Indexing activity'), 'button', 'Jobs and logs'));
    for (const [title, operation] of [['Recent activity', 'events.page'], ['Saved requests', 'requests.list']]) {
      const read = await sent(operation, byText(panel(title), 'button', 'Refresh'));
      record(title, 'Refresh', operation + ' returned ' + read.envelope.result.status);
    }
    await click(query('button', 'Logs'));
    await browser.observed('location.pathname.endsWith("/logs")');
    record('Activity views', 'Logs', 'Opened the Logs tab');
    await sent('logs.recent', byText(panel('Recent service logs'), 'button', 'Load recent logs'));
    record('Recent service logs', 'Load recent logs', 'Received the service log page');
    await click(query('button', 'Jobs and logs'));
    await browser.observed('location.pathname.endsWith("/activity")');
    record('Activity views', 'Jobs and logs', 'Returned to the Jobs and logs tab');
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
    await sent('storage.inventory', byText(panel('Storage inventory'), 'button', 'Load'));
    record('Storage inventory', 'Load', 'Received native storage inventory');
    for (const title of ['Clean up the cache', 'Clean up closed logs']) {
      const result = await sent('storage.purge_plan', byText(panel(title), 'button', 'Review purge plan'));
      assert.ok(result.envelope.result.plan);
      await browser.observed('(' + panel(title) + ')?.querySelector("input")');
      record(title, 'Review purge plan', 'Rendered the confirmation for the actual native plan');
    }
    await click(query('button', 'Recovery'));
    await browser.observed('location.pathname.endsWith("/recovery")');
    record('Service views', 'Recovery', 'Opened the Recovery tab');
    await click(query('button', 'Service and recovery'));
    await browser.observed('location.pathname.endsWith("/service")');
    record('Service views', 'Service and recovery', 'Returned to the service runtime');
    await click(query('button', 'Models'));
    await browser.observed('document.querySelector(".admin-scoring")');
    record('Runtime and models', 'Models', 'Opened live local scoring details');
    await click(query('button', 'Runtime'));
    await browser.observed('(' + panel('Resources') + ')?.getClientRects().length');
    record('Runtime and models', 'Runtime', 'Returned to the runtime details');

  });
  await step('Agents and workspace defaults', async () => {
    await overview();
    await go('Agents', 'agents');
    await sent('workbench.client_inventory', query('button', 'Refresh installed agents'));
    record('Installed agent CLIs', 'Refresh installed agents', 'Received the native installed-client inventory');
    await click(query('button', 'Agent settings'));
    await browser.observed('location.pathname.endsWith("/agent-settings")');
    record('Agents views', 'Agent settings', 'Opened the private owner settings view');
    await go('Workspace switching', 'agents#agents?view=workspaces');
    await browser.observed('document.querySelector("#workspace-defaults-heading")');
  });
  await step('Record settings', async () => {
    await overview();
    await go('Record settings', 'records');
    const recordLink = element('a[href="/admin/spaces/' + project + '/workbench/records"]');
    await click(recordLink);
    await browser.observed('location.pathname===' + JSON.stringify('/admin/spaces/' + project + '/workbench/records') + ' && !!document.querySelector(".wk-rail")');
    record('Project picker', 'View records', 'Opened the matching project records');
  });
  await step('Local scoring status', async () => {
    await overview();
    await go('Local scoring status', 'scoring');
    await sent('workbench.scoring_status', query('button', 'Refresh scoring status'));
    await browser.observed('document.querySelector(".admin-scoring")');
    record('Local scoring status', 'Refresh scoring status', 'Received and displayed the native scoring settings');
    const scoring = element('a[href="/admin/spaces/' + project + '/workbench/search#local-scoring"]');
    await click(scoring);
    await browser.observed('location.hash==="#local-scoring" && document.querySelector(".wk-rail [aria-current=page][aria-label=\\"Local model\\"]")');
    record('Project picker', 'Scoring options', 'Opened Local model for the matching project');

  });
  await step('Project fallback navigation', async () => {
    const absent = project.replace(/[a-f0-9](?=[a-f0-9]*$)/, digit => digit === 'a' ? 'b' : 'a');
    assert.notEqual(absent, project);
    const fallback = '/admin/spaces/' + absent + '/manage/overview';
    await browser.call('Page.navigate', { url: origin + fallback });
    const picker = byText(main, 'a', 'Choose a project space');
    await browser.observed(picker);
    await click(picker);
    await browser.observed('location.pathname.endsWith("/index-library") && document.querySelector("#browser-projects")');
    record('Project fallback', 'Choose a project space', 'The absent project directed back to the real named project picker');
    await browser.call('Page.navigate', { url: origin + fallback });
    await click(byText(element('.wk-header'), 'a', 'Project picker'));
    await browser.observed('location.pathname.endsWith("/index-library") && document.querySelector("#browser-projects")');
    record('Project fallback', 'Project picker', 'The unavailable project header opened the real project picker');
    await browser.call('Page.navigate', { url: origin + fallback });
    await click(element('a[data-help-action=help]'));
    await browser.observed('location.pathname.endsWith("/manage/help") && document.querySelector(".help-screen")');
    record('Project fallback', 'Help', 'The unavailable project header opened real Browser Help');
    await overview();
    await click(byText(element('#console-navigation'), 'a', 'Project spaces'));
    await browser.observed('location.pathname.endsWith("/index-library") && document.querySelector("#browser-projects")');
    record('Management rail', 'Project spaces', 'Opened and loaded the private installation’s project picker');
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
    await browser.observed(helpInput);
    await browser.evaluate('(() => {const input=' + helpInput + ';input.value="index a folder";input.dispatchEvent(new Event("input",{bubbles:true}));})()');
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
    await browser.observed('location.pathname.endsWith("/index-library") && document.querySelector("#browser-projects")');
    record('Help', 'Workbench', 'The service Help destination opened the named project picker');
    await overview();
    await go('Help', 'help');
    const management = byText(element('.help-rail'), 'a', 'Management');
    await click(management);
    await browser.observed('location.pathname.endsWith("/index-library") && document.querySelector("#browser-projects")');
    record('Help', 'Management', 'The online Help destination opened its Management bookmark');
  });
  await overview();
}

export async function workbenchRailJourney({ browser, origin, project, observations, waitFor, checks, failures }) {
  const base = '/admin/spaces/' + project;
  const search = base + '/workbench/search';
  const button = label => element('.wk-rail [aria-label=' + JSON.stringify(label) + ']');
  try {
    await browser.call('Page.navigate', { url: origin + search });
    await browser.observed(button('Search') + '?.getAttribute("aria-current")==="page"');
    const global = element('input[aria-label="Global project search"]');
    await browser.observed(global);
    const before = observations.length;
    await browser.evaluate('(() => {const input=' + global + ';input.value="wb_probe";input.dispatchEvent(new Event("input",{bubbles:true}));})()');
    await browser.observed(global + '?.value==="wb_probe"');
    await browser.evaluate(global + '.dispatchEvent(new KeyboardEvent("keydown",{key:"Enter",bubbles:true}))');
    const result = await waitFor('search.call', before, row => row.input?.method?.tools_call?.arguments?.query === 'wb_probe');
    assert.equal(result.status, 200);
    await browser.observed('document.querySelector(".wk-work")?.innerText.includes("api/probe.rs")');
    checks.push({ scope: 'Workbench shell', label: 'Global project search', witness: 'The header submitted the scoped native query and rendered its fixture citation' });
    const actions = element('.wk-project-actions summary');
    await browser.evaluate(actions + '.click()');
    await browser.observed(actions + '?.parentElement.open');
    checks.push({ scope: 'Workbench shell', label: 'Project actions', witness: 'Expanded the current project’s available actions' });
    const change = byText(element('.wk-header'), 'a', 'Switch workspace');
    await browser.observed(change);
    await browser.evaluate(change + '.click()');
    await browser.observed('location.pathname.endsWith("/index-library") && document.querySelector("#browser-projects")');
    checks.push({ scope: 'Workbench shell', label: 'Switch workspace', witness: 'Returned to the native project picker without mutating project selection' });
  } catch (error) { failures.push({ name: 'Workbench header and workspace controls', message: error.message }); }
  const expected = [
    ['Search', search, 'Search'], ['Evidence desk', search, 'Evidence desk'],
    ['Run activity', search, 'Run activity'], ['Briefs', search, 'Briefs'],
    ['Conflicts', search, 'Conflicts'], ['Change reports', search, 'Change reports'],
    ['Workflow guide', search, 'Workflow guide'],
    ['Conversation', base + '/workbench/compose', 'Conversation'],
    ['Query records', base + '/workbench/records', 'Local records'], ['Local records', base + '/workbench/records', 'Local records'],
    ['Local model', search + '#local-scoring', 'Local model'],
    ['Agents', base + '/manage/agents', 'Agents'], ['Assignments', base + '/manage/agents', 'Agents'],
    ['Policy settings', base + '/manage/agent-settings', 'Policy settings'],
    ['Workspaces', base + '/manage/overview', 'Workspaces'],
    ['Service', serviceRoot + 'service', null], ['Jobs and logs', base + '/manage/logs', 'Jobs and logs'],
    ['Help', base + '/manage/help', 'Help'],
  ];
  try {
    await browser.call('Page.navigate', { url: origin + search });
    await browser.observed(button('Search') + '?.getAttribute("aria-current")==="page" && !!document.querySelector("#wb-query")');
    await browser.evaluate(button('Indexes') + '.click()');
    await browser.observed(element('[data-help-action=return-to-project]'));
    checks.push({ scope: 'Project navigation', label: 'Indexes', witness: 'Opened index setup within the current project' });
  } catch (error) { failures.push({ name: 'Workbench navigation: Indexes', message: error.message }); }
  for (const [name, path, selected] of expected) {
    try {
      await browser.call('Page.navigate', { url: origin + search });
      await browser.observed(button('Search') + '?.getAttribute("aria-current")==="page"');
      const control = button(name);
      await browser.observed(control);
      await browser.evaluate(control + '.click()');
      await browser.observed('location.pathname+location.hash===' + JSON.stringify(path) +
        (selected ? ' && ' + button(selected) + '?.getAttribute("aria-current")==="page"' :
          ' && document.querySelector("#console-navigation [aria-current=page]")?.getAttribute("aria-label")==="Service and recovery"'));
      checks.push({ scope: 'Project navigation', label: name, witness: 'Activated and reached the expected native browser route' });
    } catch (error) {
      failures.push({ name: 'Workbench navigation: ' + name, message: error.message,
        path: await browser.evaluate('location.pathname').catch(() => '') });
    }
  }
}

export async function workbenchContextJourney({ browser, checks, failures }) {
  const mark = (scope, label, witness) => checks.push({ scope, label, witness });
  const click = async selector => {
    await browser.observed('!!(' + selector + ') && !(' + selector + ').matches(":disabled")');
    await browser.evaluate('(' + selector + ').click()');
  };
  const scope = element('.wk-agent');
  const tab = label => byText(element('.wk-agent-tabs'), 'button', label);
  const agent = label => byText(scope, 'button', label);
  const step = async (name, work) => {
    try { await work(); } catch (error) { failures.push({ name, message: error.message }); }
  };
  await step('Native citation to conversation context', async () => {
    await click(byText(element('main'), 'button', 'Inspect source →'));
    await click(element('[data-help-action=add-excerpt]'));
    mark('Indexed source', 'Add excerpt to chat', 'Added the source read through the current project to the conversation context');
    await click(tab('Context'));
    await browser.observed(scope + '?.innerText.includes("api/probe.rs")');
    mark('Agent views', 'Context', 'The context showed the named indexed passage');
    await click(agent('Edit'));
    await browser.observed(element('.wk-edit-context') + '?.open');
    mark('Agent conversation', 'Edit', 'Opened the context editor with the selected passage');
    await click(tab('Tool activity'));
    await browser.observed(tab('Tool activity') + '?.getAttribute("aria-pressed")==="true"');
    mark('Agent views', 'Tool activity', 'Selected activity in the scoped conversation');
    await click(tab('Conversation'));
    await browser.observed(tab('Conversation') + '?.getAttribute("aria-pressed")==="true"');
    mark('Agent views', 'Conversation', 'Returned to the scoped conversation');
  });
  await step('Conversation draft controls', async () => {
    const curate = agent('Curate messages');
    await click(curate);
    await browser.observed(curate + '?.getAttribute("aria-expanded")==="true" && !!document.querySelector("[aria-label=\\"Curate messages\\"]")');
    mark('Agent views', 'Curate messages', 'Opened the draft history panel');
    await click(curate);
    const instructions = byText(scope, 'summary', 'Client, folder and instructions');
    await click(instructions);
    await browser.observed(instructions + '?.parentElement.open');
    mark('Agent conversation', 'Client, folder and instructions', 'Opened the scoped draft fields');
    await click(agent('Propose Options'));
    const prompt = element('textarea[data-help-action=message]');
    await browser.observed(prompt + '?.value.includes("Compare the available options and cite the evidence for each.")');
    mark('Agent conversation', 'Propose Options', 'Added the promised instructions to the current draft');
    mark('Agent conversation', 'Message', 'Draft receives the local prompt edit');
    const checkbox = element('.wk-composer input[type=checkbox]:not(:disabled)');
    await browser.observed(checkbox);
    const before = await browser.evaluate(checkbox + '.checked');
    await click(checkbox);
    await browser.observed(checkbox + '?.checked===' + !before);
    assert.equal(await browser.evaluate(checkbox + '.labels[0].textContent.trim()'), 'Send screen context');
    mark('Agent conversation', 'Send screen context', 'Toggled the exact context choice without sending a turn');
    const disabled = 'Array.from(document.querySelectorAll(".wk-composer label")).find(node => node.textContent.trim()==="Allow sub-agents")?.querySelector("input")?.disabled';
    assert.equal(await browser.evaluate(disabled), true);
    mark('Agent conversation', 'Allow sub-agents', 'Browser turns keep the documented sub-agent control disabled');
  });
  await step('Conversation source attachment', async () => {
    await click(element('.wk-rail [aria-label="Evidence desk"]'));
    await click(agent('+ Attach source'));
    await browser.observed(element('.wk-rail [aria-label=Search]') + '?.getAttribute("aria-current")==="page" && !!document.querySelector("#wb-query")');
    mark('Workbench task', '+ Attach source', 'Returned to the indexed project search from the conversation’s source action');
  });
  await step('Scoped claim source and brief actions', async () => {
    await click(element('.wk-rail [aria-label=Conflicts]'));
    await browser.observed(element('.wk-rail [aria-label=Conflicts]') + '?.getAttribute("aria-current")==="page"');
    const source = '[...document.querySelectorAll(".wk-source-actions")].find(node => node.getClientRects().length)';
    await click(byText(source, 'button', 'Inspect source →'));
    await browser.observed(element('.wk-inspector'));
    mark('Workbench task', 'Inspect source →', 'Opened the actual current project’s claim source inspector');
    const selector = element('select[aria-label="Claim cited source"]');
    await browser.observed(selector + '?.options.length > 1');
    await browser.evaluate('(() => {const select=' + selector + '; select.selectedIndex=1;select.dispatchEvent(new Event("change",{bubbles:true}));})()');
    await browser.observed('document.querySelector(".wk-inspector")?.innerText.includes("api/probe.rs")');
    await click(byText(source, 'button', 'Pin to brief'));
    await browser.observed(byText(source, 'button', 'Unpin from brief'));
    mark('Workbench task', 'Pin to brief', 'Pinned the selected source and observed the resulting unpin action');
    await click(byText(source, 'button', '+ Add to context'));
    await click(tab('Context'));
    await browser.observed(scope + '?.innerText.includes("api/probe.rs")');
    mark('Workbench task', '+ Add to context', 'The selected native passage remains present in the scoped context');
  });
}