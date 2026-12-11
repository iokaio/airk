// SPDX-License-Identifier: Apache-2.0
// Exercise Workbench controls against the scoped native service in private Code.
import assert from 'node:assert/strict';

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
  ['Conflicts', 'Resolve conflicting claims'],
  ['Run activity', 'Review'],
  ['Change reports', 'Review'],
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
    const root = '!!document.querySelector(".monaco-workbench")';
    const target = await ui.workbench(tab + '?.getAttribute("aria-selected")');
    if (target?.value !== 'true') {
      await ui.dispatch(root, '!!(' + tab + ')', '(' + tab + ').click(); true', 'page');
    }
    await visible('!!document.querySelector(".wk-rail")', 'active Workbench editor');
  };
  const readPanel = (predicate, expression) => async () => (await ui.document(predicate, expression))?.value;
  const activate = async name => {
    await click(rail(name));
    await visible(active(name), 'active editor rail ' + name);
  };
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
      await showWorkbench();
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
    });
  }
}
