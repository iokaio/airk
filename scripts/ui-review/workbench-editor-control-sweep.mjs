// SPDX-License-Identifier: Apache-2.0
// Exercise Workbench controls against the scoped native service in private Code.
import assert from 'node:assert/strict';
import { exerciseClaimSelections, nativeClaimPassages } from './workbench-claims-journey.mjs';

const q = JSON.stringify;
const element = selector => 'document.querySelector(' + q(selector) + ')';
const named = (selector, name) => '[...document.querySelectorAll(' + q(selector) + ')].find(node => '
  + 'node.getClientRects().length && (node.getAttribute("aria-label") ?? node.textContent.trim()) === ' + q(name) + ')';
const rail = name => named('.wk-rail nav button', name);
const active = name => element('.wk-rail nav [aria-current=page][aria-label=' + q(name) + ']');
const management = 'document.title === "AIRK Management" && !!document.querySelector("#readiness")';
const workbench = 'document.title === "AIRK Workbench" && !!document.querySelector(".wk-shell")';
const picker = [
  ['Workflow guide', 'Choose a role and a starting question'],
  ['Search', 'Search the project'],
  ['Evidence desk', 'Inspect project evidence'],
  ['Briefs', 'Prepare a brief'],
  ['Conflicts', 'Compare cited claims'],
  ['Run activity', 'Decide whether the patched export was verified'],
  ['Change reports', 'Decide which part of the change is ready'],
  ['Assignments', 'Agent connect and repair', 'management'],
  ['Query records', 'Record settings', 'management'],
  ['Indexes', 'Indexes and sources', 'management'],
  ['Agents', 'Agent connect and repair', 'management'],
  ['Service', 'Service and recovery', 'management'],
  ['Jobs and logs', 'Jobs and logs', 'management'],
  ['Conversation', 'Review the next turn'],
  ['Local records', 'Review decisions'],
  ['Workspaces', 'Workspace switching', 'management'],
  ['Local model', 'Local scoring status', 'management'],
  ['Policy settings', 'Agent connect and repair', 'management'],
  ['Help', 'Help', 'help'],
];

export function waitForEditorProject(observe, until) {
  return until(() => observe(`(() => {
    const name = document.querySelector('.wk-breadcrumb strong')?.innerText.trim();
    return name && !['Select a workspace', 'Workspace loading', 'Workspace unavailable'].includes(name) ? name : '';
  })()`), 'native Workbench project name', 15000);
}

export async function verifyEditorControls(modes, ctx) {
  const { ui, observe, click, fill, visible, until, check, receipt } = ctx;
  const mark = (control, evidence = {}) => receipt.push({ control, ...evidence });
  const tab = '[...document.querySelectorAll(".tabs-container [role=tab]")].find(tab => (tab.getAttribute("aria-label") ?? tab.textContent).includes("AIRK Workbench"))';
  const showWorkbench = async () => {
    const activeTab = '(' + tab + ')?.getAttribute("aria-selected") === "true"';
    const selected = await ui.workbench(activeTab);
    if (!selected?.value) {
      const locate = '(() => { const tab = ' + tab + '; const bounds = tab?.getBoundingClientRect();'
        + 'return bounds?.width && bounds.height ? { x: bounds.x + bounds.width / 2, y: bounds.y + bounds.height / 2 } : null; })()';
      const target = await until(async () => {
        const observed = await ui.workbench(locate);
        return observed?.value ? observed : undefined;
      }, 'visible Code Workbench tab', 12000);
      const at = { ...target.value, button: 'left', clickCount: 1 };
      await target.client.call('Input.dispatchMouseEvent', { type: 'mousePressed', ...at });
      await target.client.call('Input.dispatchMouseEvent', { type: 'mouseReleased', ...at });
      await until(async () => (await ui.workbench(activeTab))?.value, 'active Code Workbench tab', 12000);
    }
    await visible('!!document.querySelector(".wk-rail")', 'active Workbench editor');
  };
  const readPanel = (predicate, expression) => async () => (await ui.document(predicate, expression))?.value;
  const activate = async name => {
    await click(rail(name));
    await visible(active(name), 'active editor rail ' + name);
  };
  if (modes.has('conflicts')) {
    await check('Editor compares only selected native citations', async () => {
      await showWorkbench();
      const admitted = await waitForEditorProject(observe, until);
      await activate('Conflicts');
      const emptyAction = element('.wk-claims .airk-empty-state button');
      await click(emptyAction);
      await visible(active('Search'), 'Search from the empty comparison');
      const collectedTitles = [];
      for (const { query, path } of nativeClaimPassages) {
        await fill(element('input[aria-label="Search project indexes"]'), query);
        await click(named('.wb-search button', 'Search'));
        const row = '[...document.querySelectorAll(".wb-results .wk-result")].find(node=>'
          + 'node.querySelector(".wb-locator")?.textContent.includes(' + q(' · ' + path + ' · ') + '))';
        await visible('document.querySelector(".wb-status")?.dataset.query === ' + q(query) + ' && ' + row, query);
        const native = await observe('document.querySelector("#searchReceipt pre")?.textContent');
        assert.ok(native?.includes(path), 'The native search receipt should identify ' + path);
        await click(row + '?.querySelector(".wk-result-add")');
        await visible(row + '?.querySelector(".wk-result-add").getAttribute("aria-pressed") === "true"', 'Collected ' + query);
        const title = await observe(row + '?.querySelector(".wk-result-title").textContent');
        assert.ok(title?.trim(), 'The scoped native result needs a title');
        collectedTitles.push(title);
        mark('Native editor result collected for the comparison', { query, path, title });
      }
      await activate('Conflicts');
      const titles = await exerciseClaimSelections({ observe, wait: expression => visible(expression, 'claim comparison state'), click,
        dispatch: expression => ui.dispatch(workbench, '!!document.querySelector(\'[aria-label="Claim cited source"]\')', expression) },
      nativeClaimPassages.map(({ path }) => path));
      assert.deepEqual(titles, collectedTitles);
      await click(emptyAction);
      await visible(active('Search'), 'Search from the cleared comparison');
      assert.equal(await observe(element('.wk-breadcrumb strong') + '.innerText'), admitted);
      mark('Editor zero, partial, complete and cleared claim selections', { titles, project: admitted });
    });
  }
  if (modes.has('navigation')) {
    const breadcrumbs = element('.wk-breadcrumb strong');
    const startingProject = await waitForEditorProject(observe, until);
    await check('Editor navigation roster', async () => {
      const label = await observe('[...document.querySelectorAll(".wk-rail nav button")].map(item => item.getAttribute("aria-label"))');
      assert.deepEqual(label, picker.map(([name]) => name));
      mark('All editor Workbench navigation entries are present', { labels: label });
    });
    for (const [name, heading, host] of picker) await check('Editor route ' + name, async () => {
      await showWorkbench();
      if (name !== 'Search') await activate('Search');
      await click(rail(name));
      if (host === 'management') {
        await until(readPanel(management, 'document.querySelector("#title")?.innerText === ' + q(heading)),
          'management destination ' + heading, 10000);
      } else if (host === 'help') {
        await until(readPanel('document.title === "AIRK Help" || !!document.querySelector(".help-shell")',
          'document.body.innerText.includes("Help")'), 'private editor Help', 10000);
      } else {
        await visible(active(name), 'correct editor Workbench route for ' + name);
        await visible('document.querySelector(".wk-main")?.innerText.includes(' + q(heading) + ')', 'editor content for ' + name);
      }
      await showWorkbench();
      assert.equal(await observe(breadcrumbs + '?.innerText'), startingProject);
      mark('Editor opens ' + name, { heading, project: startingProject });
    });
    await check('Editor Switch project reads native catalog choices', async () => {
      await showWorkbench();
      await click(named('.wk-header button', 'Switch project'));
      await until(readPanel(management, 'document.querySelector("#title")?.innerText === "Workspace switching"'),
        'editor workspace picker', 10000);
      await until(readPanel(management, 'document.querySelectorAll("input[data-scope=set]").length >= 2'),
        'admitted native workspace catalogs', 10000);
      const choices = (await ui.document(management,
        '[...document.querySelectorAll("input[data-scope=set]")].map(input => ({ name: input.parentElement.innerText.trim(), selected: input.checked }))')).value;
      assert.ok(choices.some(choice => choice.selected));
      mark('Switch project opens the live scoped workspace roster', { choices });
      const alternate = choices.find(choice => !choice.selected);
      assert.ok(alternate);
      const namedProject = name => '[...document.querySelectorAll("input[data-scope=set]")].find(input => input.parentElement.innerText.trim() === ' + q(name) + ')';
      const apply = named('button', 'Review and apply workspace scope');
      const selectProject = async name => {
        const target = namedProject(name);
        await ui.dispatch(management, '!!(' + target + ') && !!(' + apply + ')', '(() => { for (const option of '
          + 'document.querySelectorAll("input[data-scope]")) option.checked = option === (' + target + '); (' + apply + ').click(); return true; })()');
        await until(readPanel(management, '(' + target + ')?.checked && document.querySelector("#controls")?.innerText.includes("workspace")'),
          'native workspace selection update', 10000);
      };
      await selectProject(alternate.name);
      await showWorkbench();
      await visible(breadcrumbs + '?.innerText === ' + q(alternate.name), 'alternate admitted project in the Workbench');
      mark('Switch project applies the selected native scope', { original: startingProject, selected: alternate.name });
      await click(named('.wk-header button', 'Switch project'));
      await until(readPanel(management, '!!(' + namedProject(startingProject) + ')'), 'original native scope choice', 10000);
      await selectProject(startingProject);
      await showWorkbench();
      await visible(breadcrumbs + '?.innerText === ' + q(startingProject), 'restored native project scope');
    });
  }
  if (modes.has('tree')) {
    await check('Editor project tree and original file', async () => {
      await showWorkbench();
      await activate('Search');
      const tools = element('.wk-project-actions');
      await click(tools + '?.querySelector("summary")');
      await click(named('.wk-project-actions button', 'Refresh project tree'));
      const tree = element('.wk-project-tree');
      const index = tree + '?.querySelector(":scope > details.wk-tree-node")';
      await visible(index, 'refreshed native tree index');
      const open = async branch => {
        await visible(branch, 'native tree branch');
        if (!await observe('(' + branch + ')?.open')) await click('(' + branch + ')?.querySelector("summary")');
        await visible('(' + branch + ')?.open', 'expanded native tree branch');
      };
      await open(index);
      const readiness = named('.wk-project-tree button', 'Check index status for combined2');
      await click(readiness);
      const indexStatus = '(' + index + ')?.querySelector(":scope > .wk-tree-status")?.textContent';
      await visible('(' + indexStatus + ')?.includes("Index status")', 'qualified native index readiness');
      mark('Editor native index status completed', { status: await observe(indexStatus) });
      const root = index + '?.querySelector(":scope > details.wk-tree-node")';
      await open(root);
      const more = named('.wk-project-tree button', 'Load more files');
      await visible(more, 'tree file continuation');
      const count = await observe(root + '.querySelectorAll(":scope > details").length');
      await click(more);
      await visible(root + '.querySelectorAll(":scope > details").length > ' + count, 'next indexed file page');
      const item = named('.wk-project-tree details > summary span', 'api/probe.rs');
      await click(item + '?.closest("summary")');
      await click('[...(' + item + ')?.closest("details")?.querySelectorAll("button") ?? []]'
        + '.find(button => button.textContent.trim() === "Open cited file")');
      await until(async () => (await ui.workbench('[...document.querySelectorAll(".tabs-container [role=tab]")].some(tab => '
        + '(tab.getAttribute("aria-label") ?? tab.innerText).includes("probe.rs") && tab.getAttribute("aria-selected") === "true")'))?.value,
      'verified original file in private Code', 12000);
      mark('Editor tree refresh, status, two native file pages and Open cited file');
      await showWorkbench();
    });
  }
  if (modes.has('evidence')) {
    await check('Editor partial native Evidence and continuation', async () => {
      await showWorkbench();
      await activate('Evidence desk');
      const area = element('[aria-label="Project evidence"]');
      const form = area + '?.querySelector("form:has(input)")';
      const task = form + '?.querySelector("select")';
      await ui.dispatch(workbench, '!!(' + task + ')', '(() => { const picker = ' + task + '; picker.value = "airk_symbols";'
        + 'picker.dispatchEvent(new Event("change",{bubbles:true})); return true; })()');
      await fill(form + '?.querySelector("input")', 'wb_page');
      await click(form + '?.querySelector("button[type=submit]")');
      const results = element('[aria-label="Evidence results"]');
      await visible(results + '?.innerText.includes("Partial evidence") && ' + results + '?.innerText.includes("Indexed version")',
        'partial Evidence with confirmed publication');
      mark('Editor displays partial Evidence and its index version');
      const count = await observe(results + '.querySelectorAll(":scope > li").length');
      await click(named('.wk-work button', 'Load more evidence'));
      await visible(results + '?.querySelectorAll(":scope > li").length > ' + count, 'retained and additional Evidence rows');
      mark('Editor Evidence displays the partial page and native continuation', { initial: count });
    });
  }
  if (modes.has('search')) {
    await check('Editor global search and search kinds', async () => {
      await showWorkbench();
      await activate('Search');
      const global = element('input[aria-label="Global project search"]');
      await fill(global, 'wb_probe');
      await ui.dispatch(workbench, '!!(' + global + ')', '(' + global + ').dispatchEvent(new KeyboardEvent("keydown",{key:"Enter",bubbles:true})); true');
      await visible('document.querySelector(".wk-work")?.innerText.includes("api/probe.rs")', 'project-wide native search result');
      const options = element('.wk-search-options');
      await click(options + '?.querySelector("summary")');
      await click(named('.wk-search-options button', 'Search the index and add results to context'));
      const input = element('input[aria-label="Search project indexes"]');
      const search = async () => {
        await fill(input, 'wb_probe');
        await click(named('.wb-search button', 'Search'));
        await visible('document.querySelector(".wb-status")?.dataset.query === "wb_probe" && !!document.querySelector(".wb-results")',
          'scoped search result');
        await visible('document.querySelector(".wb-results")?.innerText.includes("api/probe.rs")', 'native source result');
      };
      await click(options + '?.querySelector("summary")');
      const kind = options + '?.querySelector("select")';
      for (const value of ['code', 'passages']) {
        await ui.dispatch(workbench, '!!(' + kind + ')', '(() => { const picker = ' + kind + '; picker.value = ' + q(value)
          + '; picker.dispatchEvent(new Event("change",{bubbles:true})); return true; })()');
        await search();
        mark('Editor search kind uses the native published source', { kind: value });
      }
      const role = options + '?.querySelectorAll("select")[1]';
      await ui.dispatch(workbench, '!!(' + role + ')', '(() => { const picker = ' + role + '; picker.value = "Developer";'
        + 'picker.dispatchEvent(new Event("change",{bubbles:true})); return true; })()');
      await visible('document.querySelector(".wk-header h1")?.innerText.includes("add results to the context")', 'selected Developer search role');
      await search();
      const summary = named('.wk-work summary', 'Searched and skipped folders');
      await click(summary);
      await visible('(' + summary + ')?.parentElement.innerText.includes("combined2")', 'human-readable scoped folder status');
      mark('Editor search switch, Developer role and scoped coverage');
      const ordinary = named('.wk-work button', 'Show ordinary order');
      await click(ordinary);
      const scored = named('.wk-work button', 'Show scored order');
      await visible(scored, 'ordinary order from the same scored read');
      await click(scored);
      await visible(ordinary, 'restored native scoring order');
      const cite = element('.wb-results [data-help-action=open-citation]');
      await click(cite);
      await visible('document.querySelector(".wk-source")?.innerText.includes("wb_probe")', 'verified cited source');
      await click(named('.wk-source button', 'Open file'));
      await until(async () => (await ui.workbench('[...document.querySelectorAll(".tabs-container [role=tab]")].some(tab => '
        + '(tab.getAttribute("aria-label") ?? tab.innerText).includes("probe.rs") && tab.getAttribute("aria-selected") === "true")'))?.value,
      'original searched file in private Code', 12000);
      mark('Editor search opens the verified original and restores native scoring order');
      await showWorkbench();
    });
  }
  if (modes.has('selectors')) {
    await check('Editor folder selection routes Search and Evidence through the selected native source', async () => {
      await showWorkbench();
      await waitForEditorProject(observe, until);
      await activate('Search');
      const tree = element('.wk-project-tree');
      const index = tree + '?.querySelector(":scope > details.wk-tree-node")';
      await visible(index, 'selected project index');
      if (!await observe('(' + index + ')?.open')) await click('(' + index + ')?.querySelector("summary")');
      const root = index + '?.querySelector(":scope > details.wk-tree-node")';
      await visible(root, 'selected native source');
      if (!await observe('(' + root + ')?.open')) await click('(' + root + ')?.querySelector("summary")');
      await click(named('.wk-project-tree button', 'Search within root'));
      const input = element('input[aria-label="Search project indexes"]');
      await fill(input, 'wb_probe');
      await click(named('.wb-search button', 'Search'));
      const result = element('.wb-results');
      await visible(result + '?.innerText.includes("api/probe.rs")', 'native result from the selected tree folder');
      const receipt = element('#searchReceipt details');
      await click(receipt + '?.querySelector("summary")');
      const observed = JSON.parse(await observe(receipt + '?.querySelector("pre")?.textContent'));
      assert.equal(observed.request.name, 'airk_search');
      assert.match(observed.request.arguments.source_root_id, /^src_[a-f0-9]{32}$/);
      assert.equal(observed.request.arguments.index_ids.length, 1);
      mark('Editor tree scope retains one source and one index in the native search request');
      const options = element('.wk-search-options');
      if (!await observe('(' + options + ')?.open')) await click(options + '?.querySelector("summary")');
      await click(named('.wk-search-options button', 'Search the whole project'));
      await visible(options + '?.querySelector("select")', 'unrestricted project search options');
      mark('Editor clears the tree scope and restores whole-project Search');
      await activate('Evidence desk');
      const area = element('[aria-label="Project evidence"]');
      const folder = area + '?.querySelector(\'[aria-label="Evidence folder"]\')';
      const available = '!!(' + folder + ') && [...(' + folder + ').options].some(option => option.textContent === "combined2")';
      await visible(available, 'admitted Evidence folder option');
      await ui.dispatch(workbench, available, '(() => { const select = ' + folder + ';'
        + 'select.value = [...select.options].find(option => option.textContent === "combined2").value;'
        + 'select.dispatchEvent(new Event("change",{bubbles:true})); return true; })()');
      const form = area + '?.querySelector("form")';
      await fill(form + '?.querySelector("input")', 'wb_probe');
      await click(form + '?.querySelector("button[type=submit]")');
      await visible(area + '?.querySelector(\'[aria-label="Evidence results"]\')?.innerText.includes("api/probe.rs")',
        'native Evidence from the selected folder');
      const detail = area + '?.querySelector("details.airk-technical-details")';
      await click(detail + '?.querySelector("summary")');
      const calls = JSON.parse(await observe(detail + '?.querySelector("pre")?.textContent'));
      assert.deepEqual(calls[0].request.arguments.index_ids, observed.request.arguments.index_ids);
      mark('Editor Evidence folder picker uses the same native index as the scoped tree');
    });
  }
  if (modes.has('recipes')) {
    await check('Editor saved searches and workflow guides continue in the same native project', async () => {
      await showWorkbench();
      const project = await waitForEditorProject(observe, until);
      assert.equal(project, 'Fictional Project 2');
      await click(named('.wk-header button', 'Switch project'));
      const choice = (kind, name) => '[...document.querySelectorAll("input[data-scope=' + kind
        + ']")].find(input => input.parentElement.innerText.trim() === ' + q(name) + ')';
      const folder = choice('index', 'combined2');
      const set = choice('set', project);
      const apply = named('button', 'Review and apply workspace scope');
      const eligible = '!!(' + folder + ') && (' + set + ')?.checked === true && !!(' + apply + ')'
        + ' && !document.querySelector("#controls")?.innerText.includes("Reading exact native results")';
      await until(readPanel(management, eligible), 'native workspace choices with their current project', 10000);
      await ui.dispatch(management, eligible, '(() => { if (!(' + folder + ').checked) (' + folder + ').click();'
        + '(' + apply + ').click(); return true; })()');
      const applied = 'document.querySelector("#observations")?.innerText.includes("window.scope.apply — complete")';
      await until(readPanel(management, applied + ' && (' + folder + ')?.checked && (' + set + ')?.checked'),
        'native scope apply with the project and selected guide folder', 12000);
      await showWorkbench();
      assert.equal(await waitForEditorProject(observe, until), project);
      mark('Editor selects a guide folder and retains its native project', { project, folder: 'combined2' });
      await click(rail('Query records'));
      const button = named('button', 'Saved searches and workflow guides');
      const records = 'document.querySelector("#title")?.innerText === "Record settings" && !!(' + button + ')'
        + ' && document.querySelector("#observations")?.innerText.includes("workbench.records.settings — complete")';
      await until(readPanel(management, records), 'native record settings ready for recipe actions', 12000);
      await ui.dispatch(management, records, '(' + button + ').click(); true');
      const native = expression => async () => (await ui.workbench(expression))?.value;
      const menu = '[...document.querySelectorAll(".quick-input-widget")].find(node => node.getBoundingClientRect().height)';
      const titleIs = title => '(' + menu + ')?.querySelector(".quick-input-title")?.textContent.trim() === ' + q(title);
      const key = async (client, name, keyCode) => {
        await client.call('Input.dispatchKeyEvent', { type: 'keyDown', key: name, code: name, windowsVirtualKeyCode: keyCode });
        await client.call('Input.dispatchKeyEvent', { type: 'keyUp', key: name, code: name, windowsVirtualKeyCode: keyCode });
      };
      const pick = async (label, title) => {
        const shown = titleIs(title);
        await until(native(shown + ' && !!(' + menu + ')?.querySelector("input:focus")'), title + ' with native picker focus', 12000);
        const { client } = await ui.workbench(shown);
        await client.call('Input.insertText', { text: label });
        await until(native(shown + ' && [...(' + menu + ').querySelectorAll(".monaco-list-row.focused")]'
          + '.some(row => row.textContent.includes(' + q(label) + '))'), title + ' selects ' + label, 12000);
        await key(client, 'Enter', 13);
      };
      await pick('Open a saved search or guide', 'Saved searches and workflow guides');
      await pick('Load more saved recipes', 'Saved recipes · page 1');
      await pick('Previous page', 'Saved recipes · page 2');
      await until(native(titleIs('Saved recipes · page 1')), 'restored first native saved-recipe page', 12000);
      const widget = await ui.workbench('!!(' + menu + ')?.querySelector("input:focus")');
      await key(widget.client, 'Escape', 27);
      mark('Editor traverses both native saved-query and workflow-guide pages');
      await showWorkbench();
    });
  }
}
