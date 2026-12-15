// SPDX-License-Identifier: Apache-2.0
// Exercise Workbench controls against the scoped native service in private Code.
import assert from 'node:assert/strict';
import { exerciseClaimSelections, nativeClaimPassages } from './workbench-claims-journey.mjs';

const q = JSON.stringify;
const element = selector => 'document.querySelector(' + q(selector) + ')';
const named = (selector, name) => '[...document.querySelectorAll(' + q(selector) + ')].find(node => '
  + 'node.getClientRects().length && (node.getAttribute("aria-label") ?? node.textContent.trim()) === ' + q(name) + ')';
const rail = name => '[...document.querySelectorAll(\'nav[aria-label="Workbench pages"] a\')].find(node => '
  + 'node.getClientRects().length && node.querySelector(".wk-nav-label")?.textContent.trim() === ' + q(name) + ')';
const active = name => '(' + rail(name) + ')?.getAttribute("aria-current") === "page"';
const projectMenu = element('.project-pick select[aria-label="Project"]');
const projectTitle = '(' + projectMenu + ')?.selectedOptions[0]?.textContent.trim()';
const management = 'document.title === "AIRK Management" && !!document.querySelector("#shared-management")';
const workbench = 'document.title === "AIRK Workbench" && !!document.querySelector(".wk-shell")';
const picker = [
  ['Search', 'Search'],
  ['Evidence', 'Evidence'],
  ['Context', 'Context'],
  ['Activity', 'Activity'],
  ['Records', 'Records'],
  ['Management', 'Overview', 'management'],
  ['Help', 'Help', 'help'],
];

export function waitForEditorProject(observe, until) {
  return until(() => observe(`(() => {
    const select = document.querySelector('.project-pick select[aria-label="Project"]');
    const name = select?.selectedOptions[0]?.textContent.trim();
    return name && !['Loading…', 'No project', 'Choose folders for this window…'].includes(name) ? name : '';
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
  const chooseOption = async (selector, value) => {
    await visible('!!(' + selector + ') && !(' + selector + ').disabled', 'selectable control ' + selector);
    await ui.dispatch(workbench, '!!(' + selector + ') && !(' + selector + ').disabled',
      '(() => { const select = ' + selector + '; select.value = ' + q(value)
      + '; select.dispatchEvent(new Event("change", { bubbles: true })); return true; })()');
  };
  const searchField = element('form[role=search] input[type=search]');
  const searchSubmit = element('form[role=search] button[type=submit]');
  const resultsList = element('ul[aria-label="Search results"]');
  const runSearch = async query => {
    await fill(searchField, query);
    await click(searchSubmit);
    await visible('!document.querySelector("[data-help-action=search]:disabled") && !!document.querySelector(\'ul[aria-label="Search results"], .wk-task .empty, .wk-work [role=alert]\')', query);
  };
  const readSearchReceipt = async () => {
    const details = element('main section.wk-task > details');
    await visible(details, 'search details');
    const wasOpen = await observe(details + '?.open');
    if (!wasOpen) await click(details + '?.querySelector(":scope > summary")');
    const tech = details + '?.querySelector("details.airk-technical-details")';
    await visible(tech, 'search technical details');
    if (!await observe(tech + '?.open')) await click(tech + '?.querySelector("summary")');
    await visible(tech + '?.querySelector("pre")?.textContent', 'search receipt text');
    const raw = await observe(tech + '?.querySelector("pre")?.textContent');
    if (!wasOpen) await click(details + '?.querySelector(":scope > summary")');
    return raw;
  };
  const openBrowseFiles = async () => {
    if (!await observe('!!document.querySelector(".wk-project-tree")')) {
      await click(element('button[data-help-action=browse-files]'));
    }
    await visible('!!document.querySelector(".wk-project-tree")', 'opened project file tree');
  };
  const openProjectPicker = async () => {
    await chooseOption(projectMenu, 'choose-folders');
    await until(readPanel(management, 'document.querySelector("#title")?.innerText === "Projects"'),
      'editor Projects picker', 10000);
  };
  if (modes.has('conflicts')) {
    await check('Editor compares only selected native citations', async () => {
      await showWorkbench();
      const admitted = await waitForEditorProject(observe, until);
      await activate('Context');
      await click(named('.wk-work button', 'Search the project'));
      await visible(active('Search'), 'Search from the empty Context page');
      await chooseOption(element('select[data-help-action=search-type]'), 'code');
      const collectedTitles = [];
      for (const { query, path } of nativeClaimPassages) {
        await runSearch(query);
        const row = '[...document.querySelectorAll(\'ul[aria-label="Search results"] .wk-result\')].find(node => '
          + 'node.querySelector(".wb-locator")?.textContent.includes(' + q(path) + ') && node.querySelector(".wk-result-title")?.textContent === ' + q(query) + ')';
        await visible(row, query);
        const native = await readSearchReceipt();
        assert.ok(native?.includes(path), 'The native search receipt should identify ' + path);
        await click(row + '?.querySelector(".wk-result-add")');
        await visible(row + '?.querySelector(".wk-result-add")?.getAttribute("aria-pressed") === "true"', 'Collected ' + query);
        const title = await observe(row + '?.querySelector(".wk-result-title")?.textContent');
        assert.ok(title?.trim(), 'The scoped native result needs a title');
        collectedTitles.push(title);
        mark('Native editor result collected for the comparison', { query, path, title });
      }
      await activate('Context');
      const compare = named('main summary', 'Compare sources');
      await click(compare);
      await visible('(' + compare + ')?.parentElement.open', 'opened Compare sources');
      const titles = await exerciseClaimSelections({ observe, wait: expression => visible(expression, 'claim comparison state'), click,
        dispatch: expression => ui.dispatch(workbench, '!!document.querySelector(\'[aria-label="Claim cited source"]\')', expression) },
      nativeClaimPassages.map(({ path }) => path));
      assert.deepEqual(titles, collectedTitles);
      await click(element('.wk-claims .airk-empty-state button'));
      await visible(active('Search'), 'Search from the cleared comparison');
      assert.equal(await observe(projectTitle), admitted);
      mark('Editor zero, partial, complete and cleared claim selections', { titles, project: admitted });
    });
  }
  if (modes.has('navigation')) {
    const startingProject = await waitForEditorProject(observe, until);
    await check('Editor navigation roster', async () => {
      const label = await observe('[...document.querySelectorAll(\'nav[aria-label="Workbench pages"] a .wk-nav-label\')].map(item => item.textContent.trim())');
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
        await visible('[...document.querySelectorAll(".wk-header h1")].some(node => node.getClientRects().length && node.innerText.includes(' + q(heading) + '))', 'editor content for ' + name);
      }
      await showWorkbench();
      assert.equal(await observe(projectTitle), startingProject);
      mark('Editor opens ' + name, { heading, project: startingProject });
    });
    await check('Editor Project menu reads native catalog choices', async () => {
      await showWorkbench();
      await openProjectPicker();
      const setInputs = 'document.querySelectorAll("#shared-management input[type=checkbox]")';
      await until(readPanel(management, setInputs + '.length >= 2'), 'admitted native workspace catalogs', 10000);
      const labelFor = name => '[...document.querySelectorAll("#shared-management label")].find(node => node.getClientRects().length && node.textContent.trim().startsWith(' + q(name) + '))';
      const choices = (await ui.document(management,
        '[...document.querySelectorAll("#shared-management label")].filter(node => node.querySelector("input[type=checkbox]"))'
        + '.map(node => ({ name: node.textContent.trim().split("\\n")[0].trim(), selected: node.querySelector("input[type=checkbox]").checked }))')).value;
      assert.ok(choices.some(choice => choice.selected));
      mark('Project menu opens the live scoped workspace roster', { choices });
      const alternate = choices.find(choice => !choice.selected && choice.name.startsWith('Fictional Project '));
      assert.ok(alternate);
      const reviewBtn = named('button', 'Review selection');
      const applyBtn = named('button', 'Apply to this window');
      const selectProject = async name => {
        const target = labelFor(name);
        await ui.dispatch(management, '!!(' + target + ') && !!(' + reviewBtn + ')', '(() => { for (const label of '
          + 'document.querySelectorAll("#shared-management label")) { const box = label.querySelector("input[type=checkbox]"); '
          + 'if (!box) continue; const want = label === (' + target + '); if (box.checked !== want) box.click(); } (' + reviewBtn + ').click(); return true; })()');
        await until(readPanel(management, '!!(' + applyBtn + ') && !(' + applyBtn + ').disabled'), 'review workspace selection', 10000);
        await ui.dispatch(management, '!!(' + applyBtn + ') && !(' + applyBtn + ').disabled', '(' + applyBtn + ').click(); true');
        await until(readPanel(management, '(' + target + ')?.querySelector("input[type=checkbox]")?.checked === true'), 'native workspace selection update', 10000);
      };
      await selectProject(alternate.name);
      await showWorkbench();
      await visible(projectTitle + ' === ' + q(alternate.name), 'alternate admitted project in the Workbench');
      mark('Project menu applies the selected native scope', { original: startingProject, selected: alternate.name });
      await openProjectPicker();
      await until(readPanel(management, '!!(' + labelFor(startingProject) + ')'), 'original native scope choice', 10000);
      await selectProject(startingProject);
      await showWorkbench();
      await visible(projectTitle + ' === ' + q(startingProject), 'restored native project scope');
    });
  }
  if (modes.has('tree')) {
    await check('Editor project tree and original file', async () => {
      await showWorkbench();
      await activate('Search');
      await openBrowseFiles();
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
      if (await observe('!!(' + readiness + ')')) {
        await click(readiness);
        const indexStatus = '(' + index + ')?.querySelector(":scope > .wk-tree-status")?.textContent';
        await visible('(' + indexStatus + ')?.includes("Index status")', 'qualified native index readiness');
        mark('Editor native index status completed', { status: await observe(indexStatus) });
      }
      const root = index + '?.querySelector(":scope > details.wk-tree-node")';
      await open(root);
      const more = named('.wk-project-tree button', 'Load more files');
      await visible(more, 'tree file continuation');
      const count = await observe(root + '.querySelectorAll(":scope > details, :scope > button.wk-tree-file").length');
      await click(more);
      await visible(root + '.querySelectorAll(":scope > details, :scope > button.wk-tree-file").length > ' + count, 'next indexed file page');
      const directFile = '[...document.querySelectorAll(".wk-project-tree button.wk-tree-file")].find(node => node.textContent.includes("api/probe.rs"))';
      if (await observe('!!(' + directFile + ')')) {
        await click(directFile);
      } else {
        const item = named('.wk-project-tree details > summary span', 'api/probe.rs');
        await click(item + '?.closest("summary")');
        await click('[...(' + item + ')?.closest("details")?.querySelectorAll("button") ?? []]'
          + '.find(button => button.textContent.trim() === "Open cited file")');
      }
      await until(async () => (await ui.workbench('[...document.querySelectorAll(".tabs-container [role=tab]")].some(tab => '
        + '(tab.getAttribute("aria-label") ?? tab.innerText).includes("probe.rs") && tab.getAttribute("aria-selected") === "true")'))?.value,
      'verified original file in private Code', 12000);
      mark('Editor tree browse, two native file pages and Open file');
      await showWorkbench();
    });
  }
  if (modes.has('evidence')) {
    await check('Editor partial native Evidence and continuation', async () => {
      await showWorkbench();
      await activate('Evidence');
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
    await check('Editor search kinds, inline passage and scoring order', async () => {
      await showWorkbench();
      await activate('Search');
      const kind = element('select[data-help-action=search-type]');
      for (const value of ['code', 'passages']) {
        await chooseOption(kind, value);
        await runSearch('wb_probe');
        await visible(resultsList + '?.innerText.includes("api/probe.rs")', 'native source result for ' + value);
        mark('Editor search kind uses the native published source', { kind: value });
      }
      const details = element('main section.wk-task > details');
      await click(details + '?.querySelector(":scope > summary")');
      await visible(details + '?.innerText.includes("combined2")', 'human-readable scoped folder status');
      mark('Editor search kinds and scoped coverage');
      const ordinary = named('.wk-work button', 'Show ordinary order');
      if (await observe('!!(' + ordinary + ')')) {
        await click(ordinary);
        const scored = named('.wk-work button', 'Show scored order');
        await visible(scored, 'ordinary order from the same scored read');
        await click(scored);
        await visible(ordinary, 'restored native scoring order');
      }
      const cite = element('ul[aria-label="Search results"] [data-help-action=open-citation]');
      await click(cite);
      const passage = element('ul[aria-label="Search results"] .passage');
      await visible(passage + '?.innerText.includes("wb_probe")', 'verified cited passage');
      await click(named('ul[aria-label="Search results"] .passage button', 'Open file'));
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
      await openBrowseFiles();
      const tree = element('.wk-project-tree');
      const index = tree + '?.querySelector(":scope > details.wk-tree-node")';
      await visible(index, 'selected project index');
      if (!await observe('(' + index + ')?.open')) await click('(' + index + ')?.querySelector("summary")');
      const root = index + '?.querySelector(":scope > details.wk-tree-node")';
      await visible(root, 'selected native source');
      if (!await observe('(' + root + ')?.open')) await click('(' + root + ')?.querySelector("summary")');
      await click(named('.wk-project-tree button', 'Search within root'));
      await runSearch('wb_probe');
      await visible(resultsList + '?.innerText.includes("api/probe.rs")', 'native result from the selected tree folder');
      const parsed = JSON.parse(await readSearchReceipt());
      const observed = parsed.search ?? parsed;
      assert.equal(observed.request.name, 'airk_search');
      assert.match(observed.request.arguments.source_root_id, /^src_[a-f0-9]{32}$/);
      assert.equal(observed.request.arguments.index_ids.length, 1);
      mark('Editor tree scope retains one source and one index in the native search request');
      await click(named('.wk-work button', 'Search whole project'));
      await visible('!document.querySelector("select[data-help-action=search-type]")?.disabled', 'unrestricted project search options');
      mark('Editor clears the tree scope and restores whole-project Search');
      await activate('Evidence');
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
      await openProjectPicker();
      const labelFor = name => '[...document.querySelectorAll("#shared-management label")].find(node => node.getClientRects().length && node.textContent.trim().startsWith(' + q(name) + '))';
      const folder = labelFor('combined2');
      const set = labelFor(project);
      const reviewBtn = named('button', 'Review selection');
      const applyBtn = named('button', 'Apply to this window');
      const eligible = '!!(' + folder + ') && (' + set + ')?.querySelector("input[type=checkbox]")?.checked === true && !!(' + reviewBtn + ')';
      await until(readPanel(management, eligible), 'native workspace choices with their current project', 10000);
      await ui.dispatch(management, eligible, '(() => { const box = (' + folder + ').querySelector("input[type=checkbox]"); if (!box.checked) box.click(); (' + reviewBtn + ').click(); return true; })()');
      await until(readPanel(management, '!!(' + applyBtn + ') && !(' + applyBtn + ').disabled'), 'review workspace selection', 10000);
      await ui.dispatch(management, '!!(' + applyBtn + ') && !(' + applyBtn + ').disabled', '(' + applyBtn + ').click(); true');
      await until(readPanel(management, '(' + folder + ')?.querySelector("input[type=checkbox]")?.checked === true && (' + set + ')?.querySelector("input[type=checkbox]")?.checked === true'),
        'native scope apply with the project and selected guide folder', 12000);
      await showWorkbench();
      assert.equal(await waitForEditorProject(observe, until), project);
      mark('Editor selects a guide folder and retains its native project', { project, folder: 'combined2' });
      await click(rail('Management'));
      const settingsNav = named('#navigation button, #navigation a', 'Settings');
      await until(readPanel(management, '!!(' + settingsNav + ')'), 'Management Settings navigation', 10000);
      await ui.dispatch(management, '!!(' + settingsNav + ')', '(' + settingsNav + ').click(); true');
      const button = named('button', 'Saved searches and workflow guides');
      const records = 'document.querySelector("#title")?.innerText === "Record settings" && !!(' + button + ')';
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
