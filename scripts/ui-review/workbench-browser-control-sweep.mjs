// SPDX-License-Identifier: Apache-2.0
// Exercise the browser Workbench in a real authenticated I4 fixture.
import assert from 'node:assert/strict';
import { person } from '../../packages/admin/test/person.mjs';
import { exerciseClaimSelections, nativeClaimPassages } from './workbench-claims-journey.mjs';
import { execFile } from 'node:child_process';
import { once } from 'node:events';
import { watch } from 'node:fs';
import { mkdir, realpath, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { promisify } from 'node:util';

const run = promisify(execFile);
const q = JSON.stringify;
const element = selector => 'document.querySelector(' + q(selector) + ')';
const named = (selector, name) => '[...document.querySelectorAll(' + q(selector) + ')].find(node => '
  + 'node.getClientRects().length && (node.getAttribute("aria-label") ?? node.textContent.trim()) === ' + q(name) + ')';
const rail = name => '[...document.querySelectorAll(\'nav[aria-label="Workbench pages"] a\')].find(node => '
  + 'node.getClientRects().length && node.querySelector(".wk-nav-label")?.textContent.trim() === ' + q(name) + ')';
const active = name => '(' + rail(name) + ')?.getAttribute("aria-current") === "page"';
const pageNames = [
  ['Search', 'Search'],
  ['Evidence', 'Evidence'],
  ['Context', 'Context'],
  ['Activity', 'Activity'],
  ['Records', 'Records'],
  ['Management', 'Management'],
  ['Help', 'Help'],
];

async function choose(browser, wait, selector, text) {
  await wait('!!(' + selector + ') && [...(' + selector + ').options].some(option => option.text.trim() === ' + q(text) + ')');
  await browser.evaluate('(() => { const select = ' + selector + '; select.value = [...select.options].find(option => option.text.trim() === '
    + q(text) + ').value; select.dispatchEvent(new Event("change", { bubbles: true })); })()');
}

export async function seedSweepFiles({ client, control, folder, project, notes = false }) {
  const fixture = join(folder, 'workbench-sweep');
  await mkdir(fixture);
  const files = 104;
  await Promise.all(Array.from({ length: files }, (_, number) =>
    writeFile(join(fixture, 'passage-' + String(number).padStart(3, '0') + '.rs'),
      '// AIRK isolated control verification\npub fn wb_page() { }\n', { flag: 'wx' })));
  // More headings than one page of a Documents search holds.
  if (notes) await writeFile(join(fixture, 'steps.md'), '# Fictional checklist\n\n'
    + Array.from({ length: 40 }, (_, number) => '## Checklist step ' + String(number + 1).padStart(2, '0') + '\n\nFictional work.\n').join('\n'), { flag: 'wx' });
  const options = { cwd: folder, windowsHide: true, timeout: 30000, maxBuffer: 1048576 };
  const registry = await run(client, ['projects', '--runtime-dir', control, '--output', 'json'], options);
  const projects = JSON.parse(registry.stdout).projects;
  const target = await realpath(folder);
  const matched = (await Promise.all(projects.map(async row =>
    (await realpath(row.root)).toLowerCase() === target.toLowerCase() ? row : undefined))).filter(Boolean);
  assert.equal(matched.length, 1, 'The disposable folder must have one selected service registration');
  assert.match(matched[0].project, /^[0-9a-f]{64}$/);
  const scope = ['--service-runtime-dir', control, '--output', 'json'];
  const resumed = await run(client, [...scope, 'index', 'resume', '--project', project, '--index', 'combined2'], options);
  const events = watch(control);
  const signal = AbortSignal.timeout(70000);
  try {
    const reply = await run(client, [...scope, 'index', '--service-project', matched[0].project], options);
    const accepted = JSON.parse(reply.stdout);
    assert.match(accepted.job?.id ?? '', /^[0-9a-f]{64}$/);
    for (;;) {
      const changed = once(events, 'change', { signal });
      void changed.catch(() => {});
      const polled = await run(client, [...scope, 'jobs', 'get', accepted.job.id], options);
      const result = JSON.parse(polled.stdout);
      assert.equal(result.job?.id, accepted.job.id);
      if (result.job.state === 'succeeded') {
        const frozen = await run(client, [...scope, 'index', 'pause', '--project', project, '--index', 'combined2'], options);
        const paused = JSON.parse(frozen.stdout);
        assert.equal(paused.project?.paused, true, 'The disposable index must keep one publication through the cursor test');
        return { files, project, resumed: JSON.parse(resumed.stdout), paused, result };
      }
      assert.ok(['pending', 'running'].includes(result.job.state), 'The scoped fixture index job ended with ' + result.job.state);
      await changed;
    }
  } finally { events.close(); }
}

export async function verifyBrowserControls(modes, ctx) {
  const { browser, entry, project, click, fill, wait, shown, check, compareRead, requests, publicCase, search, source, needle } = ctx;
  const user = person(browser);
  const searchPath = '/admin/spaces/' + project + '/workbench/search';
  const reset = async () => {
    await browser.call('Page.navigate', { url: entry.origin + searchPath });
    await wait(active('Search') + ' && !!document.querySelector(\'form[role=search] input[type=search]\')');
  };
  const projectMenu = element('.project-pick select[aria-label="Project"]');
  const projectTitle = '(' + projectMenu + ')?.selectedOptions[0]?.textContent.trim()';
  async function switchProject(target) {
    await wait(projectMenu + '?.options.length > 1');
    const chosen = await browser.evaluate(`(() => {
      const select = ${projectMenu};
      const match = [...select.options].find(option => ${target});
      if (!match) return null;
      select.value = match.value;
      select.dispatchEvent(new Event('change', { bubbles: true }));
      return { id: match.value, name: match.text.trim(), path: '/admin/spaces/' + match.value + '/workbench/search' };
    })()`);
    assert.ok(chosen, 'Expected another project in the project selector');
    await wait('location.pathname === ' + q(chosen.path) + ' && ' + active('Search'));
    await wait(projectTitle + ' === ' + q(chosen.name));
    return chosen;
  }
  if (modes.has('conflicts')) {
    await check('Browser compares only selected native citations', async () => {
      await reset();
      const admitted = await browser.evaluate(projectTitle);
      await click(rail('Context'));
      await wait(active('Context'));
      await click(named('.wk-work button', 'Search the project'));
      await wait(active('Search'));
      // A Code result has the name of the definition as its title. A passage has the name of its file.
      await choose(browser, wait, element('select[data-help-action=search-type]'), 'Code');
      for (const { query, path } of nativeClaimPassages) {
        const after = requests.length;
        await search(query);
        const row = '[...document.querySelectorAll(".wk-result")].find(node=>'
          + 'node.querySelector(".wb-locator")?.textContent.includes(' + q(path)
          + ') && node.querySelector(".wk-result-title")?.textContent === ' + q(query) + ')';
        await compareRead('Native result for ' + query, '"query":"' + query + '"', path, after);
        await click(row + '?.querySelector(".wk-result-add")');
        await wait(row + '?.querySelector(".wk-result-add").getAttribute("aria-pressed") === "true"');
        await compareRead('Indexed lines collected from ' + path, '"airk_read_file"', path, after);
      }
      await click(rail('Context'));
      await wait(active('Context'));
      const compare = named('main summary', 'Compare sources');
      await click(compare);
      await wait('(' + compare + ')?.parentElement.open');
      const titles = await exerciseClaimSelections({ observe: browser.evaluate, wait, click, dispatch: browser.evaluate },
        nativeClaimPassages.map(({ path }) => path));
      assert.deepEqual(titles, nativeClaimPassages.map(({ query }) => query));
      await click(element('.wk-claims .airk-empty-state button'));
      await wait(active('Search'));
      assert.equal(await browser.evaluate(projectTitle), admitted);
      publicCase('Browser zero, partial, complete and cleared claim selections', { titles, project: admitted });
    });
  }
  if (modes.has('navigation')) {
    await check('Browser navigation roster', async () => {
      const labels = await browser.evaluate('[...document.querySelectorAll(\'nav[aria-label="Workbench pages"] a .wk-nav-label\')].map(item => item.textContent.trim())');
      assert.deepEqual(labels, pageNames.map(([name]) => name));
      publicCase('All browser project rail entries are present', { labels });
    });
    for (const [name, title] of pageNames) await check('Browser route ' + name, async () => {
      await reset();
      const admitted = await browser.evaluate(projectTitle);
      await click(rail(name));
      await wait('[...document.querySelectorAll(".wk-header h1")].some(node => node.getClientRects().length && node.innerText.includes(' + q(title) + '))');
      await wait(active(name));
      const path = await browser.evaluate('location.pathname');
      assert.notEqual(await browser.evaluate(projectTitle), project, 'The loading shell exposes a native project ID');
      await wait(projectTitle + ' === ' + q(admitted));
      const nameShown = await browser.evaluate(projectTitle);
      assert.ok(path.startsWith('/admin/spaces/' + project + '/'), 'Destination changed the admitted project');
      assert.equal(nameShown, admitted, 'Destination should retain the admitted project name');
      publicCase('Browser opens ' + name, { heading: title, project: nameShown, path });
    });
    await check('Browser Project selector changes the admitted project', async () => {
      await reset();
      const link = await switchProject('option.value !== ' + q(project));
      assert.ok(!link.path.includes(project));
      publicCase('Project selector opens the selected native catalog project', link);
      await reset();
    });
  }
  if (modes.has('recipes')) {
    await check('Browser named recipes and native continuation', async () => {
      await reset();
      await click(rail('Records'));
      await wait(active('Records'));
      const area = element('[aria-label="Saved searches and workflow guides"]');
      await click(named('.wk-work button', 'Saved searches and workflow guides…'));
      await choose(browser, wait, area + '?.querySelector("select")', 'combined2');
      await click(named('.wk-work summary', 'Saved searches and guides'));
      const field = label => '[...document.querySelectorAll(".wk-work label")].find(node => '
        + 'node.getClientRects().length && node.textContent.trim() === ' + q(label) + ')?.querySelector("input")';
      const saved = named('.wk-work button', 'Save search');
      await fill(field('Search query'), needle);
      if (modes.has('recipe-details')) {
        await fill(field('Search within folder'), 'api');
        await fill(field('Skip folder'), 'api/generated');
      }
      for (let i = 0; i < 52; i++) {
        const title = 'Harbor source search ' + String(i + 1).padStart(2, '0');
        await fill(field('Record name'), title);
        await click(saved);
        await shown(area, 'Saved ' + title + '.');
      }
      await click(named('.wk-work summary', 'Workflow guide'));
      const guide = '[...document.querySelectorAll(".wk-work label")].find(label => label.firstChild?.textContent === "Guide")?.querySelector("select")';
      if (modes.has('recipe-details')) await choose(browser, wait, guide, 'Trace an API contract');
      await fill(field('Search words'), needle);
      await fill(field('Symbol'), needle);
      await fill(field('Limit to a folder within the index'), 'api');
      await click(named('.wk-work button', 'Preview workflow guide'));
      await shown(element('[aria-label="Workflow guide preview"]'), 'Searches combined2 / api.');
      await fill(field('Workflow guide name'), 'Harbor source workflow');
      await click(named('.wk-work button', 'Save workflow guide'));
      await shown(area, 'Saved Harbor source workflow.');
      const start = requests.length;
      await click(named('.wk-work button', 'List saved recipes'));
      const more = named('.wk-work button', 'More saved recipes');
      await wait(more);
      const first = await compareRead('Browser recipes return the first scoped native page', '"view":"list"', undefined, start);
      assert.equal(first.schema, 'airk.workbench.read-work-list/1');
      const before = await browser.evaluate('document.querySelectorAll("[aria-label=\\\"Saved recipes\\\"] li").length');
      const next = requests.length;
      await click(more);
      const second = await compareRead('Browser saved recipes follow the native continuation', '"view":"list"', undefined, next);
      assert.ok(second.result.records.length);
      assert.notEqual(second.result.records[0].ref.id, first.result.records[0].ref.id);
      const unique = new Set([...first.result.records, ...second.result.records].map(record => record.record.title));
      assert.ok(unique.has('Harbor source workflow') && unique.size >= 53);
      await shown(area, 'Harbor source search 01');
      await shown(area, 'Harbor source workflow');
      publicCase('Browser lists named saved searches and a saved guide across pages', { count: unique.size, initial_rows: before });
      if (!modes.has('recipe-details')) return;
      const recipe = named('.wk-work button', 'Harbor source search 01');
      const detail = element('[aria-label="Saved search or guide details"]');
      const opened = requests.length;
      await click(recipe);
      const savedPacket = await compareRead('Browser opens the saved search with its retained folder filters',
        row => row.operation === 'workbench.record.details', 'Harbor source search 01', opened);
      assert.equal(savedPacket.schema, 'airk.workbench.read-work/1');
      const savedSearch = savedPacket.result;
      assert.equal(savedSearch.status, 'found');
      const requestedSave = requests.find(row => row.operation === 'workbench.record.recipe'
        && row.payload.includes('"title":"Harbor source search 01"'));
      const inputs = JSON.parse(requestedSave.payload).request.recipe.inputs;
      assert.deepEqual(inputs, { query: needle, path_prefix: 'api', exclude_path_prefix: 'api/generated' });
      assert.deepEqual(savedSearch.record.full_text.body.recipe.inputs, inputs, 'Native record retained both filter values');
      await shown(detail, 'Within api');
      await shown(detail, 'Skip api/generated');
      const replayed = requests.length;
      await click(named('.wk-work button', 'Run saved search'));
      await compareRead('Browser replays the saved query in the reviewed folder',
        '"exclude_path_prefix":"api/generated"', source, replayed);
      await shown(detail, needle);

      assert.equal(await browser.evaluate('(' + guide + ')?.selectedOptions[0]?.text'), 'Trace an API contract');
      const guideRead = requests.length;
      await click(named('.wk-work button', 'Harbor source workflow'));
      await shown(detail, 'Harbor source workflow');
      await compareRead('Browser opens the stored API walkthrough',
        row => row.operation === 'workbench.record.details', 'Harbor source workflow', guideRead);
      const guideRun = requests.length;
      await click(named('.wk-work button', 'Run reviewed guide'));
      await compareRead('Browser executes the selected stored workflow', '"mode":"execute"', source, guideRun);
      await shown(detail, source);

      await click(recipe);
      await shown(detail, 'Within api');
      const review = element('[aria-label="Review recipe removal"]');
      const proposed = requests.length;
      await click(named('.wk-work button', 'Preview removal'));
      await shown(review, 'Remove Harbor source search 01?');
      await compareRead('Browser previews removal of the selected saved search', '"operation":"preview_removal"', 'Harbor source search 01', proposed);
      await click(named('.wk-work button', 'Keep recipe'));
      await wait('!(' + review + ') && !!(' + recipe + ')');
      publicCase('Browser keeps the named recipe when removal is cancelled');
      await click(named('.wk-work button', 'Preview removal'));
      await shown(review, 'Remove Harbor source search 01?');
      const removal = requests.length;
      await click(named('.wk-work button', 'Remove saved recipe'));
      const removed = await compareRead('Browser removes only the reviewed saved search', '"operation":"remove"', undefined, removal);
      assert.equal(removed.status, 'removed');
      await shown(area, 'Saved item removed.');
      await wait('!(' + recipe + ')');
    });
  }
  if (modes.has('recipe-details')) {
    await check('Browser project records browse, filters and permalink', async () => {
      await reset();
      const opened = requests.length;
      await click(rail('Records'));
      await wait(active('Records'));
      const section = element('[aria-labelledby="browse-project-records"]');
      const list = element('[aria-label="Project record results"]');
      const request = row => row.payload.includes('"view":"project_list"');
      const page = await compareRead('Browser opens the native project record list', request, 'Harbor source search', opened);
      assert.equal(page.schema, 'airk.workbench.read-work-list/2');
      assert.equal(page.result.project_id, project);
      assert.ok(page.result.next_cursor);
      const filter = section + '?.querySelector("input[type=search]")';
      const recorded = page.result.records.find(row => row.record?.title.startsWith('Harbor source search '));
      assert.ok(recorded?.record.title);
      await fill(filter, recorded.record.title);
      const link = named('[aria-label="Project record results"] a', recorded.record.title);
      await wait(link);
      await wait(list + '?.querySelectorAll(":scope > li").length === 1');
      await shown(list, 'combined2');
      await shown(list, 'Saved query');
      const row = '(' + link + ')?.closest("li")';
      const details = row + '?.querySelector("input[data-help-action=record-details]")';
      const read = requests.length;
      await click(details);
      const stored = await compareRead('Browser shows the actual scoped record detail', native => native.operation === 'workbench.record.details',
        recorded.record.title, read);
      assert.equal(stored.result.ref.id, recorded.ref.id);
      await shown(row, 'Within api');
      await shown(row, 'Skip api/generated');
      await fill(filter, '');
      const next = requests.length;
      await click(named('[aria-labelledby="browse-project-records"] button', 'Next page'));
      const second = await compareRead('Browser project records continue their live native page',
        native => request(native) && JSON.parse(native.payload).method.tools_call.arguments.cursor === page.result.next_cursor, undefined, next);
      assert.ok(second.result.records.some(record => record.status === 'found'));
      const resetPage = requests.length;
      await click(named('[aria-labelledby="browse-project-records"] button', 'Reload first page'));
      await compareRead('Browser reloads the native project records first page', request, recorded.record.title, resetPage);
      await wait(link);
      const controls = section + '?.querySelectorAll("select")';
      const selected = requests.length;
      await choose(browser, wait, controls + '[0]', 'Saved query');
      const queries = await compareRead('Browser reads the selected saved query class',
        native => request(native) && native.payload.includes('"classes":["saved_query"]'), 'Harbor source search', selected);
      assert.ok(queries.result.records.every(record => !record.ref || record.ref.class === 'saved_query'));
      const retained = requests.length;
      await choose(browser, wait, controls + '[1]', 'Until removed');
      await compareRead('Browser forwards its selected retention to the native record list',
        native => request(native) && native.payload.includes('"retention":"until_removed"'), undefined, retained);
      await choose(browser, wait, controls + '[1]', 'All retention modes');
      await wait(link);
      const bookmark = await browser.evaluate('(' + link + ').pathname + (' + link + ').search');
      const bookmarkRead = requests.length;
      await click(link);
      await wait('location.pathname + location.search === ' + q(bookmark));
      await shown(element('.wk-work'), recorded.record.title);
      await compareRead('Browser reopens the named record permalink in the same project',
        native => native.operation === 'search.call' && native.payload.includes('"view":"detail"'), recorded.record.title, bookmarkRead);
    });
  }
  if (modes.has('evidence')) {
    await check('Browser native partial evidence and continuation', async () => {
      await reset();
      await click(rail('Evidence'));
      await wait(active('Evidence'));
      const area = element('[aria-label="Project evidence"]');
      await choose(browser, wait, area + '?.querySelector("select")', 'combined2');
      const form = area + '?.querySelector("form:has(input)")';
      await choose(browser, wait, form + '?.querySelector("select")', 'Find a symbol');
      await fill(form + '?.querySelector("input")', 'wb_page');
      const start = requests.length;
      await click(form + '?.querySelector("button[type=submit]")');
      const first = await compareRead('Browser Evidence observes the first partial native symbol page',
        '"airk_symbols"', 'workbench-sweep/', start);
      assert.ok(first.ranking.length);
      const records = element('[aria-label="Evidence results"]');
      await shown(records, 'Partial evidence');
      await shown(records, 'Indexed version');
      const count = await browser.evaluate(records + '.querySelectorAll(":scope > li").length');
      const after = requests.length;
      await click(named('.wk-work button', 'Load more evidence'));
      const second = await compareRead('Browser Evidence loads the next qualified native symbol page',
        '"airk_symbols"', 'workbench-sweep/', after);
      assert.ok(second.ranking.length);
      await wait(records + '?.querySelectorAll(":scope > li").length > ' + count);
      publicCase('Browser Evidence retains the initial rows after Load more', { first: first.ranking.length, subsequent: second.ranking.length });
    });
  }
  if (modes.has('tree')) {
    await check('Browser native project tree, status and continuation', async () => {
      await reset();
      await click(element('[data-help-action=browse-files]'));
      const tree = element('.wk-project-tree');
      const index = tree + '?.querySelector(":scope > details.wk-tree-node")';
      const start = requests.length;
      await click(index + '?.querySelector("summary")');
      await shown(index, 'Update monitoring');
      const item = '[...document.querySelectorAll(".wk-project-tree button.wk-tree-file:not(.wk-tree-action)")].find(node => node.getClientRects().length && node.textContent.trim() === ' + q(source) + ')';
      const listing = await compareRead('Browser tree root lists native indexed files', '"airk_list_files"', source, start);
      assert.ok(listing.ranking.length, 'The native root should return at least one indexed file');
      await wait(item);
      const more = named('.wk-project-tree button', 'Load more files');
      await wait(more);
      const before = await browser.evaluate(index + '.querySelectorAll("button.wk-tree-file:not(.wk-tree-action)").length');
      const next = requests.length;
      await click(more);
      const second = await compareRead('Browser tree reads the next qualified file page', '"airk_list_files"', 'workbench-sweep/', next);
      assert.ok(second.ranking.length);

      assert.deepEqual(second.publication_vector.members, listing.publication_vector.members);
      await wait(index + '.querySelectorAll("button.wk-tree-file:not(.wk-tree-action)").length > ' + before);
      const opened = requests.length;
      await click(item);
      await compareRead('Browser tree opens and verifies the chosen original', '"airk_file_info"', source, opened);
      await shown(element('section[aria-label="Indexed file"]'), 'Original matches the indexed copy');
      await click(rail('Management'));
      await wait(active('Management'));
      const refresh = requests.length;
      await click(element('[data-help-action="refresh-project"]'));
      const refreshed = await compareRead('Browser Refresh project rereads the native project',
        row => row.operation === 'project.describe', project, refresh);
      assert.equal(refreshed.project_id, project);
      publicCase('Refresh project reopens the same admitted indexed project', { project });
    });
  }
  if (modes.has('search')) {
    await check('Browser Search shortcut and scope picker', async () => {
      await reset();
      const searchBox = element('form[role=search] input[type=search]');
      await browser.call('Input.dispatchKeyEvent', { type: 'keyDown', key: 'k', code: 'KeyK', modifiers: 2 });
      await wait('document.activeElement === ' + searchBox);
      await fill(searchBox, needle);
      const from = requests.length;
      await user.key('Enter');
      await compareRead('Search shortcut routes to scoped native search', '"query":"' + needle + '"', source, from);
      await shown(element('ul[aria-label="Search results"]'), source);
      const index = element('select[data-help-action=search-scope]');
      await choose(browser, wait, index, 'combined2');
      const select = element('select[data-help-action=search-type]');
      const choices = await browser.evaluate('[...(' + select + ').options].map(option => option.text.trim())');
      assert.ok(choices.length >= 3);
      for (const kind of choices) {
        await choose(browser, wait, select, kind);
        const start = requests.length;
        await search(needle);
        const term = kind === 'Document facts by name' ? 'name' : 'query';
        const operation = q(term) + ':' + q(needle);
        await compareRead('Browser scoped Search kind ' + kind, operation, undefined, start);
        const call = requests.slice(start).find(row => row.payload.includes(operation));
        assert.equal(JSON.parse(call.payload).selection.index_ids.length, 1);
      }
      publicCase('Browser search kind and folder pickers retain the chosen native index', { choices });
    });
    await check('Browser folder observations and original source', async () => {
      await reset();
      await search(needle);
      await shown(element('ul[aria-label="Search results"]'), source);
      const card = element('ul[aria-label="Search results"] [data-help-action=open-citation]');
      const read = requests.length;
      await click(card);
      await compareRead('Browser opens the verified indexed source and its original-source check', '"airk_read_file"', source, read);
      await shown(element('ul[aria-label="Search results"] .passage'), needle);
      await click(named('ul[aria-label="Search results"] .passage button', 'Close'));
      const details = element('main section.wk-task > details');
      await click(details + '?.querySelector("summary")');
      await shown(details, 'combined2');
      publicCase('Browser displays the actual source and scoped folder summary');
    });
    await check('Browser explicitly scoped multi-folder search', async () => {
      await reset();
      await switchProject('option.text.trim() === "Fictional Project 0"');
      await choose(browser, wait, element('select[data-help-action=search-scope]'), 'Entire project');
      const start = requests.length;
      await search(needle);
      await compareRead('Browser searches both native folder members in the selected project', q(needle), source, start);
      const request = JSON.parse(requests.slice(start).find(row => row.payload.includes(q(needle))).payload);
      assert.equal(request.selection.index_ids.length, 2);
      const details = element('main section.wk-task > details');
      if (!await browser.evaluate('(' + details + ')?.open')) await click(details + '?.querySelector("summary")');
      await shown(details, 'combined0');
      await shown(details, 'combined1');
      const after = requests.length;
      await choose(browser, wait, element('select[data-help-action=search-scope]'), 'combined0');
      await search(needle);
      await compareRead('Browser narrows the native read to one of the project folders', q(needle), source, after);
      const narrowed = JSON.parse(requests.slice(after).find(row => row.payload.includes(q(needle))).payload);
      assert.equal(narrowed.selection.index_ids.length, 1);
      assert.deepEqual(narrowed.selection.project_ids, request.selection.project_ids);
      publicCase('Browser scope picker narrows two native folders while retaining the project');
      await reset();
    });
    await check('Browser Local scoring loads the real service status', async () => {
      await reset();
      await search(needle);
      const details = element('main section.wk-task > details');
      if (!await browser.evaluate('(' + details + ')?.open')) await click(details + '?.querySelector("summary")');
      const section = details + '?.querySelector(\'section[aria-label="Local scoring"]\')';
      await wait(section);
      const status = await browser.evaluate(section + '.innerText');
      assert.match(status, /scor/i);
      assert.doesNotMatch(status, /Local scoring status is unavailable/);
      await browser.call('Page.navigate', { url: entry.origin + searchPath + '#local-scoring' });
      // The old address loads another page, so the look can end with the first page.
      await user.see('location.pathname === "/admin/spaces/service/manage/scoring"');
      publicCase('Browser renders admitted local scoring details and redirects the old bookmark', { status });
    });
  }
}
