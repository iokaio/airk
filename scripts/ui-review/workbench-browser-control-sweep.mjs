// SPDX-License-Identifier: Apache-2.0
// Exercise the browser Workbench in a real authenticated I4 fixture.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { promisify } from 'node:util';

const run = promisify(execFile);
const q = JSON.stringify;
const element = selector => 'document.querySelector(' + q(selector) + ')';
const named = (selector, name) => '[...document.querySelectorAll(' + q(selector) + ')].find(node => '
  + 'node.getClientRects().length && (node.getAttribute("aria-label") ?? node.textContent.trim()) === ' + q(name) + ')';
const rail = name => named('.wk-rail nav a, .wk-rail nav button', name);
const active = name => element('.wk-rail nav [aria-current=page][aria-label=' + q(name) + ']');
const pageNames = [
  ['Workflow guide', 'Choose a role and a starting question'],
  ['Search', 'Search the project'],
  ['Evidence desk', 'Evidence desk'],
  ['Briefs', 'Prepare a brief'],
  ['Conflicts', 'Resolve conflicting claims'],
  ['Run activity', 'Run activity'],
  ['Change reports', 'Review the change report'],
  ['Assignments', 'Agent sessions'],
  ['Query records', 'Reopen project records'],
  ['Indexes', 'Index Library'],
  ['Agents', 'Agent sessions'],
  ['Service', 'Service'],
  ['Jobs and logs', 'Logs'],
  ['Conversation', 'Review the next turn'],
  ['Local records', 'Reopen project records'],
  ['Workspaces', 'Project overview'],
  ['Local model', 'Local scoring'],
  ['Policy settings', 'Policy settings'],
  ['Help', 'Help'],
];
const outside = new Set(['Assignments', 'Agents', 'Service', 'Jobs and logs', 'Workspaces', 'Policy settings', 'Help']);

async function choose(browser, wait, selector, text) {
  await wait('!!(' + selector + ') && [...(' + selector + ').options].some(option => option.text.trim() === ' + q(text) + ')');
  await browser.evaluate('(() => { const select = ' + selector + '; select.value = [...select.options].find(option => option.text.trim() === '
    + q(text) + ').value; select.dispatchEvent(new Event("change", { bubbles: true })); })()');
}

export async function seedSweepFiles({ client, control, folder, project }) {
  const fixture = join(folder, 'workbench-sweep');
  await mkdir(fixture);
  const files = 104;
  await Promise.all(Array.from({ length: files }, (_, number) =>
    writeFile(join(fixture, 'passage-' + String(number).padStart(3, '0') + '.rs'),
      '// AIRK isolated control verification\npub fn wb_page() { }\n', { flag: 'wx' })));
  const reply = await run(client, ['--service-runtime-dir', control, 'index', '--project', project, '--output', 'json'],
    { cwd: folder, windowsHide: true, timeout: 30000, maxBuffer: 1048576 });
  return { files, response: JSON.parse(reply.stdout) };
}

export async function verifyBrowserControls(modes, ctx) {
  const { browser, entry, project, click, fill, wait, shown, check, compareRead, requests, publicCase, search, source, needle } = ctx;
  const searchPath = '/admin/spaces/' + project + '/workbench/search';
  const reset = async () => {
    await browser.call('Page.navigate', { url: entry.origin + searchPath });
    await wait(active('Search') + ' && !!document.querySelector("#wb-query")');
  };
  const projectTitle = element('.wk-breadcrumb strong');
  if (modes.has('navigation')) {
    await check('Browser navigation roster', async () => {
      const labels = await browser.evaluate('[...document.querySelectorAll(".wk-rail nav a, .wk-rail nav button")].map(item => item.getAttribute("aria-label"))');
      assert.deepEqual(labels, pageNames.map(([name]) => name));
      publicCase('All browser project rail entries are present', { labels });
    });
    for (const [name, title] of pageNames) await check('Browser route ' + name, async () => {
      await reset();
      const admitted = await browser.evaluate(projectTitle + '?.innerText');
      await click(rail(name));
      if (name === 'Indexes') {
        await shown(element('.wk-work'), title);
      } else {
        const heading = outside.has(name) ? 'h1' : '.wk-header h1';
        await wait('[...document.querySelectorAll(' + q(heading) + ')].some(node => node.getClientRects().length && node.innerText.includes(' + q(title) + '))');
        if (!outside.has(name)) await wait(active(name));
      }
      const path = await browser.evaluate('location.pathname');
      const nameShown = await browser.evaluate(projectTitle + '?.innerText');
      if (name === 'Service') assert.match(path, /^\/admin\/spaces\/service\//);
      else {
        assert.ok(path.startsWith('/admin/spaces/' + project + '/'), 'Destination changed the admitted project');
        assert.equal(nameShown, admitted, 'Destination should retain the admitted project name');
      }
      if (outside.has(name)) {
        if (nameShown && name !== 'Service') await click(rail('Search'));
        else await browser.call('Page.navigate', { url: entry.origin + searchPath });
        await wait(active('Search'));
        await wait(projectTitle + '?.innerText === ' + q(admitted));
      }
      publicCase('Browser opens ' + name, { heading: title, project: nameShown, path });
    });
    await check('Browser Switch workspace changes the admitted project', async () => {
      await reset();
      await click(named('a', 'Switch workspace'));
      await wait(element('#browser-projects'));
      await wait('document.querySelectorAll(".admin-project-actions a").length > 3');
      const alternate = '[...document.querySelectorAll(".admin-project-actions a")].find(node => node.getAttribute("aria-label")?.startsWith("Open Workbench for ") && !node.pathname.includes(' + q(project) + '))';
      const link = await browser.evaluate('({ path: (' + alternate + ')?.pathname, label: (' + alternate + ')?.getAttribute("aria-label") })');
      assert.ok(link.path && link.label);
      await click(alternate);
      await wait(active('Search'));
      await wait('location.pathname === ' + q(link.path));
      await wait(projectTitle + '?.innerText === ' + q(link.label.replace('Open Workbench for ', '')));
      publicCase('Switch workspace opens the selected native catalog project', link);
      await reset();
    });
  }
  if (modes.has('search')) {
    await check('Browser Global search and scope picker', async () => {
      await reset();
      const header = element('input[aria-label="Global project search"]');
      await browser.call('Input.dispatchKeyEvent', { type: 'keyDown', key: 'k', code: 'KeyK', modifiers: 2 });
      await wait('document.activeElement === ' + header);
      await fill(header, needle);
      const from = requests.length;
      await browser.call('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
      await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
      await compareRead('Global search routes to scoped native search', '"query":"' + needle + '"', source, from);
      await shown(element('[aria-labelledby=wb-results]'), source);
      const options = element('.wk-search-options');
      await click(options + '?.querySelector("summary")');
      const index = element('#wb-search-index');
      await choose(browser, wait, index, 'combined2');
      const select = element('#wb-search-kind');
      const choices = await browser.evaluate('[...(' + select + ').options].map(option => option.text.trim())');
      assert.ok(choices.length >= 3);
      for (const kind of choices) {
        await choose(browser, wait, select, kind);
        const start = requests.length;
        await search(needle);
        await compareRead('Browser scoped Search kind ' + kind, '"query":"' + needle + '"', undefined, start);
        const call = requests.slice(start).find(row => row.payload.includes('"query":"' + needle + '"'));
        assert.equal(JSON.parse(call.payload).selection.index_ids.length, 1);
      }
      publicCase('Browser search kind and folder pickers retain the chosen native index', { choices });
    });
    await check('Browser Local scoring loads the real service status', async () => {
      await reset();
      await click(rail('Local model'));
      await wait(active('Local model'));
      await wait(element('.wk-scoring-status details[open]'));
      const status = await browser.evaluate(element('.wk-scoring-status details[open]') + '.innerText');
      assert.match(status, /scor/i);
      assert.doesNotMatch(status, /Local scoring status is unavailable/);
      publicCase('Browser renders admitted local scoring details', { status });
    });
  }
}
