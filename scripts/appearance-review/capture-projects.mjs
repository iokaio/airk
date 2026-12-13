// SPDX-License-Identifier: Apache-2.0
// Capture every screen where a user meets a project, from a private service.
// See README.md in this folder for the commands. With AIRK_PROJECT_PROPOSALS=1
// it also draws the proposed version of each screen over the captured page.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdir, readdir, readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { indexes, project as fictionalProject, respond } from '../../packages/ui/test/fixtures/workbenchSearch.mjs';
import { renderedText } from '../../packages/ui/test/oldNames.mjs';
import { projectFixtureLabels } from '../ui-review/projection.mjs';

const { assertPublicText, captureText } = createRequire(import.meta.url)('../release-screenshots/visibleText.cjs');
const MANAGE = '/admin/spaces/service/manage/';
const DEMO_FOLDER = 'C:\\Users\\demo\\payout';
const modes = ['dark', 'light'];

/** Click the visible button, link or tab with this exact name. Runs in the page. */
function press(name) {
  const shown = node => node.getClientRects().length && !node.matches(':disabled');
  const named = node => (node.getAttribute('aria-label') ?? node.textContent).trim() === name || node.textContent.trim() === name;
  const found = [...document.querySelectorAll('button, a, summary, [role=tab]')].filter(node => shown(node) && named(node));
  if (!found.length) throw Error('No control named ' + name);
  found[0].click();
  return true;
}

/** The fixture supplies its own loopback entry, catalog and folders. */
export async function run({ entry, project, client, control, folder, catalogRoot }) {
  const output = resolve(process.env.AIRK_PROJECT_SCREENS ?? '');
  assert.ok(process.env.AIRK_PROJECT_SCREENS, 'Set AIRK_PROJECT_SCREENS to an existing private folder');
  assert.deepEqual(await readdir(output), [], 'Captures never replace an earlier run');
  const proposals = process.env.AIRK_PROJECT_PROPOSALS === '1' ? { WORDS, TERMINAL, propose } : undefined;
  const source = join(catalogRoot, 'payout');
  await mkdir(source);
  await writeFile(join(source, 'settlement.md'), '# Settlement\n\nA payout settles on the next business day.\n');
  const roots = [{ directory: source, label: DEMO_FOLDER }, { directory: resolve(folder), label: 'fixture\\' + basename(folder) },
    { directory: resolve(catalogRoot), label: 'fixture' }, { directory: dirname(resolve(control)), label: 'installation' }];
  for (const root of roots) root.directory = root.directory.replace(/^\\\\\?\\/, '');
  const lines = [];
  const airk = async (...args) => {
    const { stdout } = await promisify(execFile)(client, [...args, '--service-runtime-dir', control, '--output', 'json'], { windowsHide: true, timeout: 60_000 });
    return JSON.parse(stdout);
  };
  const browser = await browserHarness();
  const evaluate = (work, ...args) => browser.evaluate('(' + work + ')(...' + JSON.stringify(args) + ')');
  const see = async text => {
    const shown = 'document.body.innerText.toLowerCase().includes(' + JSON.stringify(text.toLowerCase()) + ')';
    await browser.observed(shown).catch(async () =>
      assert.fail('The page did not show "' + text + '": ' + (await browser.evaluate('document.body.innerText')).slice(0, 3000)));
  };
  const press_ = async (name, next) => { await evaluate(press, name); if (next) await see(next); };
  const visit = async (path, next) => {
    await browser.call('Page.navigate', { url: 'about:blank' });
    await browser.call('Page.navigate', { url: entry.origin + path });
    await browser.observed('document.querySelector("button.airk-appearance-toggle")');
    await see(next);
  };
  const type = (label, value) => evaluate((name, text) => {
    const field = [...document.querySelectorAll('label')].find(node => node.getClientRects().length && node.textContent.trim().startsWith(name))?.querySelector('input');
    if (!field) throw Error('No field named ' + name);
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(field, text);
    field.dispatchEvent(new Event('input', { bubbles: true }));
    return true;
  }, label, value);
  async function appearance(mode) {
    const toggle = 'document.querySelector("button.airk-appearance-toggle[role=switch]")';
    await browser.observed(toggle + ' && !' + toggle + '.disabled');
    await browser.evaluate('(() => { const toggle = ' + toggle + '; if (toggle.getAttribute("aria-checked") !== "' + (mode === 'dark') + '") toggle.click(); })()');
    await browser.observed('document.body.dataset.airkAppearance === "' + mode + '"');
  }
  const settled = () => browser.observed('!/(Checking|Loading|Reading|Connecting)[^\\n]*…/.test(document.body.innerText)').catch(() => {});
  async function save(name) {
    await settled();
    for (const mode of modes) {
      await appearance(mode);
      await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
      await evaluate(projectFixtureLabels, roots);
      await evaluate(places => {
        for (const field of document.querySelectorAll('input')) for (const { directory, label } of places)
          if (field.value.toLowerCase().startsWith(directory.toLowerCase())) field.value = label + field.value.slice(directory.length);
      }, roots);
      const height = await browser.evaluate('Math.max(900, ...[...document.querySelectorAll("html, body, main, aside, .console-shell, .wk-shell")].map(node => Math.ceil(node.getBoundingClientRect().top + scrollY + node.scrollHeight)))');
      await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height: Math.min(height, 2600), deviceScaleFactor: 1, mobile: false });
      await browser.evaluate('document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true)))))');
      const visible = await browser.evaluate('(' + captureText + ')()');
      try { assertPublicText(visible, [], name); } catch (error) {
        await writeFile(join(output, 'refused.txt'), visible);
        throw error;
      }
      const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
      await writeFile(join(output, name + '-' + mode + '.png'), Buffer.from(data, 'base64'), { flag: 'wx' });
    }
    lines.push('=== ' + name, await browser.evaluate('(' + renderedText + ')()'));
  }
  /** The terminal picker needs Python with pywinpty, pyte and Pillow. */
  async function terminal(name, marker, ...options) {
    const python = process.env.AIRK_PROJECT_PYTHON;
    if (!python) { console.log('AIRK_PROJECT_PYTHON is unset, so ' + name + ' was not captured'); return; }
    if (proposals) await writeFile(join(output, name + '.proposal'), proposals.TERMINAL[name].join('\n'));
    await promisify(execFile)(python, ['-B', fileURLToPath(new URL('project_console.py', import.meta.url)), client, control, folder, output, name, marker, ...options],
      { windowsHide: true, timeout: 120_000 }).catch(error => { throw Error(name + ': ' + error.stderr); });
  }
  /** Today's screen, then the proposed one drawn over the same page. */
  async function screen(name, facts) {
    await save(name + '-today');
    if (!proposals) return;
    await evaluate(proposals.propose, proposals.WORDS, name, facts ?? {});
    await save(name + '-proposed');
  }
  const base = '/admin/spaces/' + project;
  try {
    await browser.call('Page.enable');
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
    await browser.call('Page.navigate', { url: entry.href });
    await browser.observed('document.querySelector("main[aria-label=\\"Admin workspace\\"]")');
    const library = MANAGE + 'index-library';
    const projectName = await (async () => {
      await see('Open Workbench');
      return browser.evaluate('document.querySelector(' + JSON.stringify('a[href="' + base + '/workbench/search"]') + ').closest("li").querySelector("strong").textContent');
    })();
    const steps = {
      async indexes() { await visit(library, projectName); await screen('01-indexes'); },
      async projects() {
        await visit(library, projectName);
        await press_('Index sets', 'Create an index set');
        await evaluate(name => {
          const row = [...document.querySelectorAll('ul.items li, tr')].find(node => node.getClientRects().length && node.textContent.includes(name) && [...node.querySelectorAll('button')].some(button => button.textContent.trim() === 'Open'));
          [...row.querySelectorAll('button')].find(button => button.textContent.trim() === 'Open').click();
        }, projectName);
        await see('Member indexes');
        await screen('02-projects', { project: projectName });
      },
      async add() {
        await visit(library, projectName);
        await press_('Add a folder', 'Folder to index');
        await save('04-add-folder-today');
        await visit(library + '#index-library?root=' + encodeURIComponent(source), 'Folder to index');
        await browser.observed('[...document.querySelectorAll("input")].some(field => field.value === ' + JSON.stringify(source) + ')');
        assert.equal(await browser.evaluate('location.href'), entry.origin + library, 'The folder leaves the address bar');
        // The real command, from its argument to the value in the form.
        for (const name of ['My Docs', 'a#b', 'a&b', 'a%41b', 'a+b', 'caf\u00e9 \u6587']) {
          const odd = join(source, '..', name);
          await mkdir(odd);
          const { stdout } = await promisify(execFile)(client, ['--service-runtime-dir', control, 'admin', 'url', '--page', 'index-library', '--for-folder', odd], { windowsHide: true, timeout: 60_000 });
          const address = new URL(/http:\/\/127\.0\.0\.1:\S+/.exec(stdout)[0].replace(/["'.]+$/, ''));
          assert.equal(address.origin, entry.origin);
          await visit(address.pathname + address.hash, 'Folder to index');
          await browser.observed('[...document.querySelectorAll("input")].some(field => field.value === ' + JSON.stringify(odd.replace(/^\\\\\?\\/, '')) + ')')
            .catch(async () => assert.fail(name + ' did not reach the form: ' + await browser.evaluate('JSON.stringify([...document.querySelectorAll("input")].map(field => field.value))')));
          assert.equal(await browser.evaluate('location.href'), entry.origin + library);
          console.log('prefilled ' + name);
        }
        await visit(library + '#index-library?root=' + encodeURIComponent(source), 'Folder to index');
        if (proposals) {
          await evaluate(proposals.propose, proposals.WORDS, '04-add-folder', {});
          await save('04-add-folder-proposed');
          await visit(library + '#index-library?root=' + encodeURIComponent(source), 'Folder to index');
        }
        await browser.observed('[...document.querySelectorAll("button")].some(button => button.textContent === "Review setup" && !button.disabled)');
        await press_('Review setup', 'Add folder');
        await press_('Add folder', 'View index details');
        await screen('05-folder-added', { project: 'payout' });
      },
      async index() {
        await visit(library, projectName);
        await press_('payout', 'so it is readable');
        await screen('06-index-in-project', { project: 'payout' });
        await visit(library, projectName);
        await press_('payout', 'so it is readable');
        await press_('Access', 'Index sets containing it');
        await screen('07-access-tab', { project: 'payout' });
      },
      async defaults() { await visit(MANAGE + 'agents#agents?view=workspaces', 'Saved folder defaults'); await screen('09-folder-defaults', { projects: ['payout', 'Fictional Project 0', 'Fictional Project 1', 'Fictional Project 2'] }); },
      async workbench() {
        await visit(base + '/workbench/search', projectName);
        await press_('Search options · scope and search tools', 'Entire index set');
        await screen('10-search', { project: projectName });
        await visit(base + '/workbench/records', projectName);
        await screen('11-records', { project: projectName });
        await visit(base + '/workbench/compose', projectName);
        await screen('12-conversation', { project: projectName });
        await visit(base + '/workbench/compose', projectName);
        await press_('Context');
        await screen('13-context', { project: projectName });
      },
      async missing() {
        await visit('/admin/spaces/prj_' + 'e'.repeat(32) + '/workbench/search', 'not found');
        await screen('15-project-not-found', { missing: 'Choose a project' });
      },
      async unindexed() {
        await airk('library', 'set-create', '--name', 'Payout plans', '--yes');
        await visit(library, 'Payout plans');
        const href = await browser.evaluate('[...document.querySelectorAll(".admin-projects li")].find(row => row.textContent.includes("Payout plans")).querySelector("a").getAttribute("href")');
        await visit(href, 'unindexed');
        await screen('14-no-searchable-folder', { project: 'Payout plans' });
        await terminal('21-terminal-projects', 'Up/Down selects');
        await terminal('22-terminal-project-without-folders', 'no default read indexes', '--project', href.split('/')[3]);
      },
      async outside() {
        const id = await projectId('payout');
        await airk('library', 'set-delete', '--set', id, '--confirm', 'payout', '--yes');
        await visit(library, projectName);
        await press_('payout', 'Selected index');
        await see('Make readable');
        await screen('08-index-in-no-project', { project: 'payout' });
      },
      async empty() {
        await visit(library, projectName);
        for (const { name, id } of await projectIds()) await airk('library', 'set-delete', '--set', id, '--confirm', name, '--yes');
        await visit(library, 'No project spaces yet');
        await screen('03-no-projects');
        await terminal('20-terminal-no-projects', 'No projects are available');
      },
    };
    const projectIds = async () => { await settled(); await see('Open Workbench'); return browser.evaluate('[...document.querySelectorAll(".admin-projects li")].map(row => ({ name: row.querySelector("strong").textContent, id: row.querySelector("a").getAttribute("href").split("/")[3] }))'); };
    const projectId = async name => { await visit(library, name); return (await projectIds()).find(row => row.name === name).id; };
    const only = process.env.AIRK_PROJECT_STEPS?.split(',') ?? Object.keys(steps);
    for (const step of only) { console.log('step ' + step); await steps[step](); }
  } finally {
    await writeFile(join(output, 'shown-text.txt'), lines.join('\n') + '\n');
    await browser.close();
  }
}

/** The VS Code pages, from the compiled extension and fictional state. No editor or service runs. */
async function editorPages() {
  const output = resolve(process.env.AIRK_PROJECT_SCREENS ?? '');
  assert.ok(process.env.AIRK_PROJECT_SCREENS, 'Set AIRK_PROJECT_SCREENS to an existing private folder');
  const proposals = process.env.AIRK_PROJECT_PROPOSALS === '1' ? { WORDS, TERMINAL, propose } : undefined;
  const load = createRequire(new URL('../../packages/vscode/package.json', import.meta.url));
  const { workbenchHtml } = load('./out/workbench/webview.js');
  const { managementHtml } = load('./out/management/webview.js');
  const { initialState } = load('./out/workbench/model.js');
  const members = indexes.map((index, position) => ({ ...index, name: ['Payout source', 'Payout docs', 'Payout notes'][position] ?? index.name }));
  const tree = { binding: fictionalProject, label: 'Payout', nodes: [{ id: fictionalProject, kind: 'project', label: 'Payout',
    children: members.map(index => ({ id: index.id, kind: 'index', label: index.name, path: index.name, status: '1 folder', coverage: 'Complete' })) }] };
  const input = { catalog_page: { request: { kind: 'indexes' } } };
  const management = { screen: 'workspace', ready: { trusted: true, nativeEnabled: true, service: 'ready' }, busy: false, workspaceFolders: ['Payout'], workspaceRevision: { namespace: '13'.repeat(16), revision: 7 },
    workspaceChoices: [...members.map((index, position) => ({ kind: 'index', id: index.id, name: index.name, selected: position === 0 })),
      { kind: 'set', id: fictionalProject, name: 'Payout', selected: false }],
    observations: [{ id: 'demo', operation: 'catalog.page', input, output: respond('catalog.page', input), ok: true, httpStatus: null,
      capturedAt: '2026-12-13T20:00:00Z', signals: { readiness: ['Three indexed folders'], coverage: ['Complete'], continuation: [], truncated: false } }] };
  const browser = await browserHarness();
  const lines = [];
  const save = async name => {
    for (const mode of modes) {
      await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({ type: 'appearance.state', mode }) + '})); true');
      await browser.observed('document.body.dataset.airkAppearance === "' + mode + '"');
      await browser.evaluate('document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true)))))');
      assertPublicText(await browser.evaluate('(' + captureText + ')()'), [], name);
      const { data } = await browser.call('Page.captureScreenshot', { format: 'png' });
      await writeFile(join(output, name + '-' + mode + '.png'), Buffer.from(data, 'base64'), { flag: 'wx' });
    }
    lines.push('=== ' + name, await browser.evaluate('(' + renderedText + ')()'));
  };
  try {
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
    for (const [name, html, state, ready, facts] of [
      ['16-editor-search', workbenchHtml, { ...initialState(), tree }, 'Payout docs', { window: true }],
      ['17-editor-window-folders', managementHtml, management, 'Choose which folders to search', { projects: ['Payout'] }],
      ['18-editor-connecting', workbenchHtml, undefined, 'Connecting to the Workbench', { window: true, missing: 'No project chosen' }],
    ]) {
      const nonce = 'project-fixture', tag = '<script nonce="' + nonce + '">';
      await browser.call('Page.navigate', { url: 'about:blank' });
      const { frameTree } = await browser.call('Page.getFrameTree');
      await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id,
        html: html(nonce).replace(tag, tag + 'window.acquireVsCodeApi=()=>({postMessage(){}});') });
      if (state) await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({ type: 'state', state }) + '})); true');
      await browser.observed('document.body.textContent.includes(' + JSON.stringify(ready) + ')');
      await save(name + '-today');
      if (!proposals) continue;
      await browser.evaluate('(' + proposals.propose + ')(...' + JSON.stringify([proposals.WORDS, name, facts]) + ')');
      await save(name + '-proposed');
    }
  } finally {
    await writeFile(join(output, 'shown-text-editor.txt'), lines.join('\n') + '\n');
    await browser.close();
  }
}

// ---------------------------------------------------------------------------
// The proposed wording and layout. Delete from here to the gallery once the
// real screens replace the drawings.

/** [pattern, flags, replacement], applied in order to text, labels and placeholders. */
const WORDS = [
  ['Deleting an index set removes the set and its memberships\\. Its indexes and their data stay\\.', '', 'Deleting a project removes the project and its list of indexes. The indexes and their data stay.'],
  ['No project spaces yet\\. Use Indexes and sources to set up an index set\\.', '', 'No projects yet. A project is created when you add a folder.'],
  ['Project space not found', '', 'Project not found'],
  ['Choose a project space', '', 'Choose a project'],
  ['Remove from this set', '', 'Remove from this project'],
  ['Create an index set', '', 'Create a project'],
  ['Review new index set', '', 'Review new project'],
  ['Entire index set', '', 'All folders in this project'],
  ['Index set( name| ·)', 'g', 'Project$1'],
  ['Index sets|Project spaces', 'g', 'Projects'],
  ['index sets|project spaces', 'g', 'projects'],
  ['\\ban index set', 'g', 'a project'],
  ['index set|project space', 'g', 'project'],
  ['Workspace switching', 'g', 'Folder defaults'],
  ['No workspace defaults are saved\\.', '', 'No folder defaults are saved.'],
  ['These defaults apply when AIRK opens this folder without a specified search selection\\.', '',
    'AIRK uses these the next time it opens one of these folders and no project was chosen. To work in a project now, open it in the Workbench.'],
  ['Choose a workspace folder to check for missing indexes\\.', '', 'Choose a folder to check for missing indexes.'],
  ['Choose workspace folder', '', 'Choose a folder'],
  ['^Read scope$', '', 'Folders to search'],
  ['Search scope out of date — reselect\\.', '', "This window's folders changed. Choose them again."],
  ['Select a workspace', '', 'No project chosen'],
  ['Workspace (unavailable|loading)', '', 'Project $1'],
  ['Unnamed workspace', '', 'Unnamed project'],
];

/** The proposed lines of each terminal state. */
const TERMINAL = {
  '20-terminal-no-projects': [
    'AIRK Service is running, but there are no projects yet. A project is created when you add a folder.',
    '',
    'Press Enter to add this folder in your browser: C:\\Users\\demo\\payout',
    '',
    'The same steps as commands:',
    '  In the browser     airk open --page index-library --for-folder "C:\\Users\\demo\\payout"',
    '  In this terminal   airk library setup --name payout --root "C:\\Users\\demo\\payout" --apply',
    '',
    'Type refresh and press F2 to check again. F10 exits.',
  ],
  '21-terminal-projects': [
    'Up/Down selects · Enter opens · Type a project number and press F2. F10 exits.',
    '> 1  Fictional Project 0  (prj_14141414141414141414141414141414)',
    '  2  Fictional Project 1  (prj_15151515151515151515151515151515)',
    '  3  Fictional Project 2  (prj_16161616161616161616161616161616)',
    '  4  Payout plans  (prj_c3b722a3902f789ab3dfabd7b24723d4)',
    'New project missing? Type refresh and press F2.',
  ],
  '22-terminal-project-without-folders': [
    'airk: The project "Payout plans" has no folder to search yet. Add one in the browser:',
    '  airk open --project prj_c3b722a3902f789ab3dfabd7b24723d4 --page index-library',
    'To search an index that is outside the project, name it with --index.',
  ],
};

/** Runs in the page. Serialized with toString(), so it uses only its arguments. */
function propose(words, name, facts) {
  const reword = value => words.reduce((text, [pattern, flags, next]) => text.replace(new RegExp(pattern, flags), next), value);
  const all = (selector, root = document) => [...root.querySelectorAll(selector)];
  const exact = (selector, text) => all(selector).find(node => node.textContent.trim() === text);
  const make = (tag, className, text) => Object.assign(document.createElement(tag), { className, textContent: text ?? '' });
  const button = (text, primary) => Object.assign(make('button', primary ? '' : 'secondary', text), { type: 'button' });
  const row = (...nodes) => { const actions = make('div', 'actions'); actions.append(...nodes); return actions; };

  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) if (!walk.currentNode.parentElement.closest('script, style, pre')) walk.currentNode.data = reword(walk.currentNode.data);
  for (const attribute of ['placeholder', 'aria-label', 'title'])
    for (const node of all('[' + attribute + ']')) node.setAttribute(attribute, reword(node.getAttribute(attribute)));

  // Management: the project list refreshes itself and can be refreshed by hand.
  const list = document.querySelector('#browser-projects')?.closest('section');
  if (list) {
    const empty = exact('p', 'No projects yet. A project is created when you add a folder.');
    const actions = row(...(empty ? [button('Add a folder', true)] : []), button('Refresh'));
    actions.style.marginTop = '6px';
    list.append(actions);
    if (name.startsWith('05')) {
      const added = list.querySelector('li').cloneNode(true);
      added.querySelector('strong').textContent = facts.project;
      list.querySelector('ul').append(added);
    }
  }
  if (name.startsWith('05')) {
    const status = all('p').find(node => node.textContent === facts.project + ' was added. Follow indexing in Jobs and logs.');
    status.textContent = facts.project + ' was added to the project "' + facts.project + '". You can search it in the Workbench once text indexing finishes; meaning-based search improves when vectors finish.';
    const old = exact('button', 'View index details').parentElement;
    old.replaceWith(row(button('Open in Workbench', true), button('Follow progress'), button('Back to indexes')));
    exact('button', 'Back to folder setup').parentElement.remove();
  }
  if (/^0[678]/.test(name)) {
    const access = exact('button', 'Access');
    const overview = exact('button', 'Overview');
    if (name.startsWith('07')) [access.className, overview.className] = [overview.className, access.className];
    const section = exact('h3', 'Make readable').parentElement;
    if (name.startsWith('07')) {
      access.closest('section').querySelectorAll('section').forEach(node => { node.hidden = node !== section; });
    }
    section.replaceChildren(make('h3', '', 'Projects using this index'));
    if (name.startsWith('08')) section.append(
      make('p', '', 'Not in a project. The Workbench and agents cannot search this folder until it is in one.'),
      row(button('Make this folder searchable', true)));
    else section.append(make('p', '', 'Searchable in: ' + facts.project), row(button('Open in Workbench'), button('Open project')));
    access.remove();
  }
  if (name.startsWith('17')) {
    for (const node of all('h1, nav button, nav a, aside button, aside a')) if (node.textContent.trim() === 'Workspaces') node.textContent = "This window's folders";
    const description = exact('p', "Choose this window's readable indexes and projects.");
    if (description) description.textContent = 'Choose the folders and projects that this VS Code window searches.';
  }
  if (/^(09|17)/.test(name)) {
    for (const label of all('label:has(input[type=checkbox])')) {
      const isProject = facts.projects.includes(label.textContent.trim()) && !label.parentElement.querySelector('.muted');
      if (isProject) label.after(make('span', 'muted', 'Project'));
    }
  }

  // Workbench: one Project selector at the top of the rail names and changes the project.
  const tree = document.querySelector('.wk-project-tree');
  if (tree && !document.querySelector('.wk-proposed-project')) {
    const nav = document.querySelector('.wk-rail nav');
    const heading = nav.querySelector('section').firstElementChild;
    const project = tree.querySelector('strong');
    const section = make('section', 'wk-proposed-project');
    const title = heading.cloneNode(true);
    title.textContent = 'Project';
    const current = facts.missing ?? project.textContent;
    // In VS Code the selector opens the existing review of this window's folders.
    const select = facts.window ? button(current + ' ▾') : make('select');
    if (!facts.window) select.append(make('option', '', current));
    select.style.cssText = 'box-sizing:border-box;width:calc(100% - 14px);margin:2px 7px 8px;text-align:left;border:1px solid currentColor;border-radius:4px;padding:3px 6px;';
    select.setAttribute('aria-label', 'Project');
    section.append(title, select);
    nav.prepend(section);
    heading.remove();
    tree.firstElementChild.remove();
    project.remove();
    const files = all(':scope > *', tree);
    const browse = make('details', 'wk-project-actions');
    browse.append(make('summary', '', 'Browse files'), ...files.filter(node => !node.matches('.wk-project-actions')));
    if (browse.childElementCount > 1) tree.prepend(browse);
    if (!tree.childElementCount) tree.remove();
    for (const link of all('.wk-switch > *')) if (/Switch (workspace|project)|Project picker/.test(link.textContent)) link.remove();
    for (const link of all('.wk-rail nav a, .wk-rail nav button')) {
      if (link.getAttribute('aria-label') !== 'Workspaces') continue;
      const group = link.parentElement;
      if (facts.window) { link.remove(); if (!group.querySelector('a, button')) group.remove(); }
      else link.querySelector('.wk-nav-label').textContent = 'Folder defaults';
    }
    const crumb = document.querySelector('.wk-breadcrumb');
    if (crumb?.firstChild.data === 'Workspace') crumb.firstChild.data = 'Project';
  }
  if (name.startsWith('14')) {
    const card = exact('h2', 'Index setup').parentElement;
    exact('.wk-main p, .wk-main [role=status]', 'This project is unindexed.')?.remove();
    card.replaceChildren(make('h2', '', 'Add a folder to search'),
      make('p', '', 'This project has no searchable folder yet. Add a folder, then wait for text indexing to finish.'),
      row(button('Add a folder', true), button('Refresh project')));
    for (const field of all('.wk-global-search input')) { field.disabled = true; field.placeholder = 'Add a folder to search this project'; }
  }
  if (name.startsWith('15')) {
    const card = exact('a', 'Choose a project').closest('section');
    card.replaceChildren(make('p', '', 'AIRK has no project at this address. It may have been deleted.'), row(button('Choose a project', true)));
  }
  return true;
}

// ---------------------------------------------------------------------------
// The approval gallery: today's screen, the proposal and the mockup together.

/** The simplification IDs this package changes, and the package that owns each of the others it meets. */
const IN_PACKAGE = ['S-009', 'S-015', 'S-017', 'S-022', 'S-029', 'S-055', 'S-064', 'S-068', 'S-114', 'S-139'];
const OTHER_PACKAGE = { 'S-002': 'WP-06', 'S-003': 'WP-17 and WP-21', 'S-066': 'WP-17', 'S-067': 'WP-16 and WP-21', 'S-071': 'WP-13', 'S-070': 'WP-07', 'S-072': 'WP-13',
  'S-073': 'WP-13', 'S-075': 'WP-14', 'S-083': 'WP-15 and WP-16', 'S-096': 'WP-16', 'S-098': 'WP-09', 'S-099': 'WP-07', 'S-100': 'WP-07', 'S-101': 'WP-07',
  'S-102': 'WP-07', 'S-103': 'WP-07', 'S-104': 'WP-15', 'S-112': 'WP-13', 'S-113': 'WP-13', 'S-116': 'WP-07', 'S-118': 'WP-07', 'S-143': 'WP-02' };

const SCREENS = [
  ['01-indexes', 'Management: Indexes and sources', ['“Project spaces” and “Index sets” are the same thing today. Both become “Projects”.', 'The project list gets a Refresh button and refreshes by itself after you add a folder.', '“Workspace switching” in the side menu becomes “Folder defaults”.'], ['08'],
    'WP-06 later moves the project list to its own page (S-009). Until then it stays here, so nothing disappears between packages.'],
  ['02-projects', 'Management: the Projects tab with a project open', ['Every “index set” label on this tab becomes “project”.', 'The delete warning says the same thing in plainer words.'], [], 'Mockup 08, shown with screen 1, is the matching design.'],
  ['03-no-projects', 'Management: no projects yet', ['The text says a project is created when you add a folder.', 'An Add a folder button opens that form. Today there is only text, and it points to the page you are already on.']],
  ['04-add-folder', 'Management: Add a folder, opened from a command or the terminal', ['airk open --page index-library --for-folder <folder> opens this form with the folder filled in. Today AIRK ignores the folder.', 'Nothing is added until you press Review setup and then Add folder.', 'The folder is removed from the address bar once the form has it.']],
  ['05-folder-added', 'Management: after a folder is added', ['The result names the project and says when search will work.', 'Open in Workbench is the main next step, beside Follow progress and Back to indexes.', 'Check original request appears only when AIRK cannot tell whether the folder was added (S-015).', 'The new project appears in the list above without a reload.']],
  ['06-index-in-project', 'Management: an index that is in a project', ['“Make readable” is hidden because nothing needs doing.', 'A section named Projects using this index shows where you can search it.', 'The Access tab goes (S-022).']],
  ['07-access-tab', 'Management: the Access tab', ['This tab is removed. Its list moves to Overview, under Projects using this index, with every page of the list and any warning about a partial list.']],
  ['08-index-in-no-project', 'Management: an index that is in no project', ['“Make readable” becomes Make this folder searchable and appears only in this case.', 'The text says why the folder cannot be searched. The same review still runs first, and it still lists the folders.']],
  ['09-folder-defaults', 'Management: Folder defaults (today Workspace switching)', ['The page gets a name that matches what it does.', 'Projects in the list are marked Project, so a project and an index with the same name can be told apart.']],
  ['10-search', 'Browser Workbench: Search', ['A Project selector at the top of the side menu shows the project and changes it. It replaces “Active project”, the Switch workspace button and the second project name (S-068).', 'The file tree moves behind Browse files.', '“Read scope: Entire index set” becomes “Folders to search: All folders in this project”.', '“Workspaces” in the side menu becomes “Folder defaults”.'], ['01']],
  ['11-records', 'Browser Workbench: Local records', ['Only the Project selector, Browse files and the side menu names change.'], ['03']],
  ['12-conversation', 'Browser Workbench: Conversation', ['Only the Project selector, Browse files and the side menu names change.'], ['05']],
  ['13-context', 'Browser Workbench: Context', ['Only the Project selector, Browse files and the side menu names change.'], ['09']],
  ['14-no-searchable-folder', 'Browser Workbench: a project with no searchable folder', ['The page says what to do next, with Add a folder and Refresh project.', 'The search box stays off and gives the reason.']],
  ['15-project-not-found', 'Browser Workbench: project not found', ['The page says the project may have been deleted and gives a button to choose another.']],
  ['16-editor-search', 'VS Code Workbench: Search', ['The Project selector takes the same place as in the browser. It replaces the Switch project button and the “Workspaces” entry (S-114).', 'Selecting it opens This window’s folders, where you review the change before it applies, as today.'], ['02', '10']],
  ['17-editor-window-folders', 'VS Code Management: This window’s folders (today Workspaces)', ['The page gets a name that matches what it does.', 'Projects in the list are marked Project.']],
  ['18-editor-connecting', 'VS Code Workbench: connecting, no project chosen', ['“Select a workspace” becomes “No project chosen”.']],
  ['19-small-texts', 'Other texts that change', ['These messages and menu names appear in many places or only after a problem. Each one uses “project” in the same way.']],
  ['20-terminal-no-projects', 'Terminal: no projects yet', ['Enter opens Add a folder in your browser with the current folder filled in.', 'The same steps are printed as commands, for a terminal without a browser.', 'The hint to start the service goes, because the service has just answered. It stays when the project list could not be read.', 'Typing refresh and pressing F2 checks again.']],
  ['21-terminal-projects', 'Terminal: choosing a project', ['One line explains how to look for new projects.']],
  ['22-terminal-project-without-folders', 'Terminal: opening a project that has no folder', ['The message names the project and gives the command that fixes it. The service hint goes here too.']],
];
const SMALL_TEXTS = [
  ['VS Code Command Palette', 'AIRK: Switch Workspace Scope', 'AIRK: Choose This Window’s Folders'],
  ['VS Code AIRK side bar, beside an index', 'not readable: no index set', 'not in a project'],
  ['VS Code AIRK side bar', 'Search scope out of date — reselect.', 'This window’s folders changed. Choose them again.'],
  ['VS Code AIRK side bar', 'This window has no search scope. Choose one again.', 'This window has no folders to search. Choose them again.'],
  ['VS Code status text', 'Search scope: …', 'This window’s folders: …'],
  ['VS Code, creating a project', 'Enter a name for the new index set (at most 128 characters).', 'Enter a name for the new project (at most 128 characters).'],
  ['VS Code, project limit reached', 'An index set has more members than a search scope can hold.', 'This project has more indexes than one window can search.'],
  ['VS Code, search refused', 'Open Management > Workspace switching to choose indexes or index sets and review the scope grant before searching.', 'Open Management > This window’s folders, choose folders or projects, and review the change before searching.'],
  ['VS Code and browser, project without a name', 'Unnamed workspace, Unnamed index set', 'Unnamed project'],
  ['Management, Agents', 'Use Workspaces to review the folders AIRK makes available.', 'Use Folder defaults to review the folders AIRK makes available.'],
  ['Management, Agents and Logs', 'Open a project space', 'Open a project'],
  ['Management, retiring an index', 'Retiring this index removes it from every index set and keeps its history.', 'Retiring this index removes it from every project and keeps its history.'],
  ['Management, an index in no project', 'It is not a member of any index set.', 'Not in a project'],
  ['Workbench search', 'The selected index is no longer in this project. Choose a read scope again.', 'The selected index is no longer in this project. Choose the folders to search again.'],
  ['Workbench search', 'No readable indexes are available. Set up an index or add it to an index set.', 'This project has no searchable folder yet. Add a folder, then wait for text indexing to finish.'],
  ['Error message', 'Choose a project space.', 'Choose a project.'],
];

async function gallery(shots, destination) {
  const escape = text => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('"', '&quot;');
  const picture = async (file, text) => '<img alt="' + escape(text) + '" src="data:image/png;base64,' + (await readFile(join(shots, file))).toString('base64') + '">';
  const mockups = new Map();
  const browser = await browserHarness();
  try {
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1600, height: 1200, deviceScaleFactor: 1, mobile: false });
    const folder = new URL('../../docs/roadmap/1.9.1/simplification-mockups/', import.meta.url);
    for (const file of (await readdir(folder)).filter(name => name.endsWith('.html'))) {
      const number = file.slice(0, 2);
      if (!SCREENS.some(([, , , used]) => used?.includes(number))) continue;
      await browser.call('Page.navigate', { url: new URL(file, folder).href });
      await browser.observed('document.readyState === "complete" && document.querySelectorAll("main > section").length === 2');
      const found = await browser.evaluate('(() => { const part = document.querySelectorAll("main > section")[1], box = part.getBoundingClientRect(); return { title: document.querySelector("h1").textContent, ids: [...new Set([...part.querySelectorAll(".ref")].map(node => node.textContent.slice(0, 5)))], clip: { x: box.x, y: box.y + scrollY, width: box.width + 24, height: box.height, scale: 1 } }; })()');
      const { data } = await browser.call('Page.captureScreenshot', { format: 'png', clip: found.clip, captureBeyondViewport: true });
      mockups.set(number, { ...found, data });
    }
  } finally { await browser.close(); }
  const mockup = number => {
    const { title, ids, data } = mockups.get(number);
    const ours = ids.filter(id => IN_PACKAGE.includes(id)), others = ids.filter(id => OTHER_PACKAGE[id]), none = ids.filter(id => !ours.includes(id) && !OTHER_PACKAGE[id]);
    return '<figure class="mockup"><figcaption>Mockup ' + number + ', After panel: ' + escape(title) + '</figcaption><img alt="Mockup ' + number + '" src="data:image/png;base64,' + data + '">'
      + '<ul><li><b>In this package:</b> ' + ours.join(', ') + '</li>'
      + (others.length ? '<li><b>In another 1.9.1 package, not changed here:</b> ' + others.map(id => id + ' (' + OTHER_PACKAGE[id] + ')').join(', ') + '</li>' : '')
      + (none.length ? '<li><b>Not in 1.9.1 unless the owner adds it:</b> ' + none.join(', ') + '</li>' : '') + '</ul></figure>';
  };
  const parts = [];
  for (const [position, [name, title, changes, used = [], note]] of SCREENS.entries()) {
    const number = position + 1;
    assert.equal(Number(name.slice(0, 2)), number);
    const pairs = [];
    if (name === '19-small-texts') pairs.push('<table><thead><tr><th>Where</th><th>Today</th><th>Proposed</th></tr></thead><tbody>'
      + SMALL_TEXTS.map(row => '<tr>' + row.map(cell => '<td>' + escape(cell) + '</td>').join('') + '</tr>').join('') + '</tbody></table>');
    else for (const mode of modes) pairs.push('<div class="pair ' + mode + '">' + (await Promise.all([['today', 'Today'], ['proposed', 'Proposed']].map(async ([file, label]) =>
      '<figure><figcaption>' + label + '</figcaption>' + await picture(name + '-' + file + '-' + mode + '.png', title + ', ' + label + ', ' + mode) + '</figure>'))).join('') + '</div>');
    parts.push('<article id="s' + number + '"><h2><span>' + number + '</span> ' + escape(title) + '</h2><p><b>What changes</b></p><ul>'
      + changes.map(text => '<li>' + escape(text) + '</li>').join('') + '</ul>' + (note ? '<p class="note">' + escape(note) + '</p>' : '') + pairs.join('') + used.map(mockup).join('') + '</article>');
  }
  const style = `body{margin:0;font:15px/1.5 "Segoe UI",system-ui,sans-serif;color:#1d2730;background:#f3f4f2}
header,article{max-width:1800px;margin:0 auto;padding:20px 28px}header{padding-top:28px}h1{margin:0 0 8px;font-size:28px}h2{font-size:20px;margin:0 0 8px}h2 span{display:inline-block;min-width:26px;padding:0 7px;text-align:center;border-radius:5px;background:#3b3a8c;color:#fff}
article{border-top:1px solid #c5cbc9}p,ul{max-width:1000px;margin:6px 0}.note{color:#4d5a60}nav ol{columns:2;max-width:1200px;margin:8px 0;padding-left:26px}
.modes{position:sticky;top:0;z-index:2;background:#f3f4f2;border-bottom:1px solid #c5cbc9;padding:8px 28px}.modes button{font:inherit;padding:4px 14px;margin-right:6px;border:1px solid #3b3a8c;border-radius:5px;background:#fff;color:#3b3a8c;cursor:pointer}.modes button[aria-pressed=true]{background:#3b3a8c;color:#fff}
.pair{display:grid;grid-template-columns:1fr 1fr;gap:16px;align-items:start;margin:12px 0}body[data-mode=dark] .pair.light,body[data-mode=light] .pair.dark{display:none}
figure{margin:0}figcaption{font-weight:600;margin-bottom:4px}img{display:block;width:100%;border:1px solid #aab3b1;cursor:zoom-in}.mockup{max-width:1100px;margin:18px 0 6px;padding:12px;border:1px solid #aab3b1;border-radius:6px;background:#fff}.mockup img{border:0}
.zoom{position:fixed;inset:0;z-index:9;overflow:auto;background:#10151ae8;padding:24px;cursor:zoom-out}.zoom img{width:auto;max-width:none;margin:auto}table{border-collapse:collapse;max-width:1500px}td,th{text-align:left;vertical-align:top;border:1px solid #c5cbc9;padding:6px 10px;background:#fff}`;
  const script = `const set=mode=>{document.body.dataset.mode=mode;for(const b of document.querySelectorAll('.modes button'))b.setAttribute('aria-pressed',String(b.value===mode));};
document.addEventListener('click',event=>{const open=document.querySelector('.zoom');if(open){open.remove();return;}if(event.target.matches('.modes button'))set(event.target.value);
else if(event.target.matches('img')){const box=document.createElement('div');box.className='zoom';box.append(event.target.cloneNode());document.body.append(box);}});set('dark');`;
  const page = '<!doctype html><html lang="en"><head><meta charset="utf-8"><title>AIRK 1.9.1: projects and wording</title><style>' + style + '</style></head><body data-mode="dark"><header><h1>Projects and wording: ' + SCREENS.length + ' screens to approve</h1>'
    + '<p>AIRK 1.9 uses several names for one thing: project space, index set, workspace and search scope. This package calls it a <b>project</b> everywhere, and adds a next step where a screen had none.</p>'
    + '<p><b>Today</b> is the running 1.9.1 starting point with test data. <b>Proposed</b> is the same page with the change drawn on it; nothing has been changed in the product yet, except that <b>--for-folder</b> now works. Select a picture to see it full size.</p>'
    + '<p>Browser and terminal pictures come from a private test service. The VS Code pictures (16 to 18) show AIRK’s pages with sample data, without the VS Code window around them. Names such as “combined2” are test data.</p>'
    + '<p>Saved data, command options, JSON and IDs keep their current names, so scripts keep working.</p><nav><ol>' + SCREENS.map(([, title], position) => '<li><a href="#s' + (position + 1) + '">' + escape(title) + '</a></li>').join('') + '</ol></nav></header>'
    + '<div class="modes"><button value="dark">Dark</button><button value="light">Light</button></div>' + parts.join('') + '<script>' + script + '</script></body></html>';
  assertPublicText(page.replace(/data:image\/png;base64,[^"]+/g, '').replace(/<style>[^]*?<\/style>|<script>[^]*?<\/script>|<[^>]+>/g, ' '), [], 'gallery');
  await writeFile(destination, page);
  console.log(destination + ' ' + SCREENS.length + ' screens, ' + page.length + ' characters');
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [command, ...paths] = process.argv.slice(2);
  if (command === 'editor' && !paths.length) await editorPages();
  else if (command === 'gallery' && paths.length === 2) await gallery(...paths.map(path => resolve(path)));
  else throw Error('Usage: capture-projects.mjs editor | gallery <captures folder> <output.html>');
}
