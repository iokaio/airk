// SPDX-License-Identifier: Apache-2.0
// The finished browser Projects and Indexes screens, drawn for the owner before
// they are built. Delete a drawing once the real screen replaces it.
import { api, docs, folders, groups, handbook, ledger, storefront, STORAGE, web } from './projectsToday.mjs';

export { exchange, today } from './projectsToday.mjs';
export const heading = 'Projects and indexes in the browser';
export const styles = 'packages/admin/src/browser.css';
export const after = { file: '08-management-projects.png', box: [40, 1136, 1242, 456] };

const button = (name, kind = 'secondary', off = false) => `<button type="button" class="${kind}"${off ? ' disabled' : ''}>${name}</button>`;
const primary = (name, off) => button(name, '', off);
const link = name => button(name, 'link');
const path = value => `<span class="folder-path">${value}</span>`;
const state = (name, tone = '') => `<span class="state ${tone}">${name}</span>`;
const disclosure = (name, body = '', open = false) => `<details class="airk-technical-details"${open ? ' open' : ''}><summary>${name}</summary>${body}</details>`;
const details = disclosure('Details');
const panel = (name, body) => `<section class="panel">${name ? `<h2>${name}</h2>` : ''}${body}</section>`;
const actions = (...items) => `<div class="actions">${items.join('')}</div>`;
const head = (name, ...items) => `<div class="page-head"><h1>${name}</h1>${items.join('')}</div>`;
const back = name => `<p class="back-link">${link('← ' + name)}</p>`;
const form = (...rows) => `<div class="form">${rows.join('')}</div>`;
const row = (...items) => `<div class="row">${items.join('')}</div>`;
const why = text => `<span class="why">${text}</span>`;
const confirm = (name, action) => form(row(field(`Type ${name} to confirm`), button(action, 'danger', true), button('Cancel')));
const field = (name, value = '', width = 'half') => `<label class="field ${width}">${name}<input value="${value}"></label>`;
const choice = (name, value) => `<label class="field half">${name}<select><option>${value}</option></select></label>`;
const table = (columns, rows) => `<table class="airk-compact-table"><thead><tr>${columns.map(name => `<th>${name}</th>`).join('')}</tr></thead>
  <tbody>${rows.map(cells => `<tr>${cells.map(cell => `<td>${cell}</td>`).join('')}</tr>`).join('')}</tbody></table>`;
const outcome = (tone, name, ...body) => `<section class="airk-outcome airk-outcome-${tone}"><h3>${name}</h3>${body.join('')}</section>`;
const empty = (name, text, ...items) => `<section class="airk-empty-state"><h3>${name}</h3><p>${text}</p>${actions(...items)}</section>`;
const tabs = (names, current) => `<div class="actions admin-page-tabs">${names.map(name => `<button type="button" aria-pressed="${name === current}">${name}</button>`).join('')}</div>`;
const facts = (...items) => `<div class="page-facts">${items.join('')}</div>`;
const progress = (what, done, all) => `<span>${what} · ${done} of ${all} files</span><progress max="${all}" value="${done}"></progress>`;
const count = number => number.toLocaleString('en-US');
const unreachable = what => outcome('error', `Could not load your ${what}`, '<p>AIRK could not reach its local service.</p>',
  '<p>Run this in a terminal, then try again. In VS Code, use Start AIRK Service.</p>', `<p><code class="command">airk service start</code></p>`, actions(primary('Try again'), button('Copy command')), details);

const ICONS = {
  Overview: 'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z',
  Projects: 'M3 5h6l2 3h10v11H3z',
  'Indexes and sources': 'M3 5h18v5H3zM3 14h18v5H3zM6 7.5h.01M6 16.5h.01',
  'Jobs and logs': 'M3 12h4l3-8 4 16 3-8h4',
  'Service and recovery': 'M4 7h16M4 17h16M8 4v6M16 14v6',
  Agents: 'M5 8h14v12H5zM12 3v5M9 12h.01M15 12h.01M9 16h6M2 12h3M19 12h3',
  Settings: 'M12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7M12 2.5v3M12 18.5v3M2.5 12h3M18.5 12h3M5.3 5.3l2.1 2.1M16.6 16.6l2.1 2.1M5.3 18.7l2.1-2.1M16.6 7.4l2.1-2.1',
  'Open Workbench': 'M3 4h18v16H3zM3 9h18M14 9v11',
  Help: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M9 9a3 3 0 1 1 4 3c-1 .5-1 1-1 2M12 17h.01',
};
const MENU = [['Manage', ['Overview', 'Projects', 'Indexes and sources', 'Jobs and logs', 'Service and recovery', 'Agents', 'Settings']],
  ['Open', ['Open Workbench', 'Help']]];

function menuEntry(name, current) {
  return `<button type="button" class="nav${current ? ' current' : ''}"${current ? ' aria-current="page"' : ''}><svg class="destination-icon" viewBox="0 0 24 24"
    fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="${ICONS[name]}"/></svg><span class="nav-label">${name}</span></button>`;
}

/** The whole page: title bar, side menu and content. */
export function page(mode, { current, body }) {
  return `<header class="wk-title-bar"><div class="wk-brand"><i aria-hidden="true"></i><span>AIRK Management</span></div>
    <div class="airk-appearance"><button class="airk-appearance-toggle" type="button" role="switch" aria-checked="${mode === 'dark'}"><span class="airk-appearance-track"></span>Dark</button>
    <button type="button" class="sign-out">Sign out</button></div></header>
  <div class="layout admin-console wk-theme browser-management"><header class="admin-mobile-menu"></header>
    <nav class="wk-navigation" aria-label="AIRK main navigation">${MENU.map(([group, names]) =>
      `<section class="console-nav-group"><h2>${group}</h2>${names.map(name => menuEntry(name, name === current)).join('')}</section>`).join('')}</nav>
    <main>${body}</main></div>`;
}

const payments = [api, web, docs];
const readyOf = (rows, waiting = {}) => item => waiting[item.name] ?? state('Ready');
const picker = name => `<select aria-label="Project"><option>${name}</option></select>`;
const openPicker = `<span class="open-menu">${picker('Payments')}<ul role="listbox">${groups.map(({ name, members }, at) =>
  `<li aria-selected="${at === 0}">${name} <span>${members.length} index${members.length === 1 ? '' : 'es'}</span></li>`).join('')}</ul></span>`;

function projects(name, summary, rows, { waiting, extra = '', choose = picker(name) } = {}) {
  const status = readyOf(rows, waiting), open = rows.length ? primary('Open Workbench') : primary('Open Workbench', true) + why('Add an index first.');
  return head('Projects', button('Refresh'))
    + panel('Project', `<div class="actions project-pick">${choose}${button('Create project')}${open}</div><p>${summary}</p>`) + extra
    + panel('Member indexes', (rows.length ? table(['Index', 'Source folder', 'Status', 'Files', 'Action'], rows.map(item =>
      [link(item.name), path(item.path), status(item), count(item.files), link('Remove…')])) : '<p>This project has no indexes, so there is nothing to search yet.</p>')
      + actions(button('Add index', rows.length ? 'secondary' : ''), button('Project settings')) + details);
}

function indexes(repair = {}) {
  return head('Indexes and sources', button('Refresh'), primary('Add a folder'))
    + panel('Indexes', `<div class="actions filter-row"><label>Filter <input type="search"></label><span class="muted">${folders.length} indexes</span></div>`
      + table(['Index', 'Source folder', 'Status', 'Indexed files'], folders.map(item =>
        [link(item.name), path(item.path), repair[item.name] ?? state('Ready'), count(item.files)])) + details);
}

const INDEX_TABS = ['Overview', 'Sources', 'Settings'];
function index(item, tab, known, body, open = primary('Open Workbench')) {
  return back('Indexes and sources') + head(item.name, button('Refresh'), open) + facts(...known, path(item.path)) + tabs(INDEX_TABS, tab) + body;
}
const vectors = files => `<span>Vectors: ${files} of ${files} files</span>`;
const watching = '<span class="muted">Watching for file changes</span>';
const apiReady = [state('Ready'), '<span>412 files</span>', vectors(412), watching];
const idle = panel('Indexing', facts('<span>Idle. No indexing work is waiting.</span>', link('View jobs')));
const sources = extra => panel('Sources', table(['Folder or path', 'In this index', 'Action'], [
  [path(api.path), 'Included', ''],
  [path(api.path + '\\vendor'), 'Excluded · folder and its contents', link('Remove exclusion…')]]) + extra);
const setting = (name, now, change) => `<div class="setting"><strong>${name}</strong>${now}${button(change)}</div>`;
const rename = panel('Rename', form(row(field('New name'), button('Review rename', 'secondary', true), why('Enter a new name first.'))));

const retire = reviewed => '<h3>Retire this index</h3><p>Retiring this index removes it from every project and keeps its history. Your original files stay in place.</p>'
  + actions(button('Check what will change'), button('Review retirement', 'secondary', !reviewed), reviewed ? '' : why('Check what will change first.'))
  + (reviewed ? '<p class="checked">No earlier retirement was reported for this index.</p><h3>Retire payments-api</h3>'
    + '<dl class="summary"><dt>Current</dt><dd>Index available</dd><dt>Proposed</dt><dd>Index retired, and removed from every project</dd></dl>' + confirm('payments-api', 'Retire index') : '');
const indexSettings = ({ advanced, details: open = false } = {}) => panel('Index settings', setting('Indexing', state('On'), 'Pause indexing…') + setting('Watch for file changes', state('On'), 'Stop watching…')
  + setting('Meaning-based search', state('On'), 'Turn off…') + setting('Saved source changes', '<span class="muted">Up to date</span>', 'Update the index…')) + rename
  + disclosure('Advanced', advanced, !!advanced)
  + disclosure('Details', open ? form(row(choice('Setting to check', 'Source folders'), button('Check settings'))) : '', open);

const addHead = back('Indexes and sources') + head('Add a folder');
const addForm = (folder, name, need, { storage = STORAGE + name, refused, more = '', open = false } = {}) => addHead + panel('', form(
  row(field('Folder to index', folder, 'wide'), button('Browse…')),
  row(field('Name', name)),
  row('<label class="check"><input type="checkbox" checked> Watch for file changes and keep the index current</label>'),
  disclosure('Advanced', row(field('Index storage folder', storage, 'wide'), button('Browse…')) + (refused ? `<p class="error" role="alert">${refused}</p>` : '')
    + '<p class="muted">AIRK creates a storage folder for the index. You can use the default or choose an empty folder.</p>' + more + row(button('Add another source folder')), open),
  need ? `<p class="need">To continue, ${need}.</p>` : '', actions(primary('Review setup', !!need), button('Cancel'))));
const settingsHead = back('Payments') + head('Project settings · Payments') + rename;

function folderDefaults(folder, { chosen, saved = false, need, hint } = {}) {
  return head('Settings', button('Refresh')) + tabs(['Folder defaults', 'Record settings', 'Local scoring status'], 'Folder defaults')
    + panel('Folder defaults', '<p>A folder default is what AIRK searches when it opens a folder and nothing else is chosen. A change applies the next time the folder is opened.</p>'
      + table(['Folder', 'Searches', 'Action'], [[path('C:\\work\\payments'), 'Payments', link('Edit')]]))
    + panel(saved ? 'Change a default' : 'Set a default', form(row(field('Folder path', folder, 'wide'), button('Browse…')), hint ? `<p class="need">${hint}</p>` : '')
      + `<ul class="airk-compact-list choices">${groups.map(({ name, members }) => `<li><label><input type="checkbox"${name === chosen ? ' checked' : ''}> ${name}</label><span class="muted">Project · ${members.length} index${members.length === 1 ? '' : 'es'}</span></li>`).join('')}`
      + folders.map(item => `<li><label><input type="checkbox"> ${item.name}</label>${path(item.path)}</li>`).join('') + '</ul>'
      + (need ? `<p class="need">To continue, ${need}.</p>` : '')
      + actions(primary('Review folder default', !!need), saved ? button('Review removal') : '') + details);
}

/** The state the owner sees first, beside today's page. */
export const normal = { name: 'projects', current: 'Projects', today: 'projects', title: 'Projects',
  caption: 'Choose a project, see what it searches and open it in the Workbench. Rename and delete have moved to Project settings.',
  body: projects('Payments', '3 of 3 indexes are ready to search.', payments) };

export const groupsOfStates = [
  ['Projects', [
    { name: 'no-projects', current: 'Projects', title: 'No projects yet', caption: 'The page gives the step that creates a project.',
      body: head('Projects', button('Refresh')) + empty('No projects yet', 'A project is created when you add a folder. The Workbench and your agents search projects.', primary('Add a folder'), button('Create project')) },
    { name: 'loading', current: 'Projects', title: 'Loading', caption: 'The page keeps its shape while the list is read.',
      body: head('Projects', button('Refresh', 'secondary', true)) + panel('Project', `<div class="actions project-pick"><select disabled><option>Loading projects…</option></select>${button('Create project', 'secondary', true)}${primary('Open Workbench', true)}</div><p role="status">Loading projects…</p>`) },
    { name: 'unreadable', current: 'Projects', title: 'The project list could not be read', caption: 'The message says what failed and what to do. It never says that there are no projects.',
      body: head('Projects', button('Refresh')) + unreachable('projects') },
    { name: 'one-project', current: 'Projects', title: 'One project', caption: 'With one project, Open Workbench in the side menu goes straight to it.',
      body: projects('Storefront', '1 of 1 index is ready to search.', [storefront]) },
    { name: 'several-projects', current: 'Projects', title: 'Several projects, with the list open', caption: 'Open Workbench in the side menu uses the project you opened last. Until you have opened one, it comes to this page.',
      body: projects('Payments', '3 of 3 indexes are ready to search.', payments, { choose: openPicker }) },
    { name: 'partly-ready', current: 'Projects', title: 'One index is still building', caption: 'The line under the project says what cannot be searched yet.',
      body: projects('Payments', '2 of 3 indexes are ready to search. payments-docs is still indexing.', payments, { waiting: { 'payments-docs': state('Indexing', 'busy') } }) },
    { name: 'create-project', current: 'Projects', title: 'Creating a project', caption: 'Create project opens one field. The change is reviewed first, as today.',
      body: head('Projects', button('Refresh')) + panel('Create a project', form(row(field('Project name', 'Month-end close')), '<p class="muted">You choose its indexes next.</p>', actions(primary('Review new project'), button('Cancel')))) },
    { name: 'empty-project', current: 'Projects', title: 'A project with no indexes', caption: 'A new project starts like this. The page gives the one step that makes it useful.',
      body: projects('Month-end close', 'No indexes yet.', []) },
    { name: 'add-index', current: 'Projects', title: 'Adding an index', caption: 'Choosing an index shows its folders at once. Today that needs a separate button.',
      body: projects('Payments', '3 of 3 indexes are ready to search.', payments, { extra: panel('Add an index to Payments', form(row(choice('Index to add', ledger.name)), `<p>Payments will be able to search this folder and its contents: ${path(ledger.path)}</p>`, actions(primary('Review adding this index'), button('Cancel')))) }) },
    { name: 'remove-index', current: 'Projects', title: 'Removing an index from a project', caption: 'Remove… opens this review. The index itself stays.',
      body: projects('Payments', '3 of 3 indexes are ready to search.', payments, { extra: panel('Remove payments-docs from Payments', '<p>Searches in Payments stop reading this index. The index and its data stay, and other projects can still use it.</p>' + confirm('Payments', 'Remove index')) }) },
    { name: 'project-settings', current: 'Projects', title: 'Project settings', caption: 'Rename and delete are one click away from the daily work. Both are reviewed first.',
      body: settingsHead + panel('Delete', `<p>Deleting a project removes it from the Workbench. Its indexes and their data stay.</p>${actions(button('Review deletion'))}`) },
    { name: 'delete-review', current: 'Projects', title: 'Reviewing a deletion', caption: 'The review says what stays. Deleting needs the project’s name, as today.',
      body: settingsHead + panel('Delete Payments', '<p>The Workbench and your agents can no longer search through this project. Its indexes and their data stay.</p>'
        + `<dl class="summary"><dt>Indexes that stay</dt><dd>${payments.map(item => item.name).join(', ')}</dd></dl>` + confirm('Payments', 'Delete project') + details) },
  ]],
  ['Indexes and sources', [
    { name: 'indexes', current: 'Indexes and sources', today: 'indexes', title: 'The index list', caption: 'The page starts with the list. The project cards and the row of view buttons are gone, and every folder path is in view. An index’s name opens its page.', body: indexes() },
    { name: 'index-needs-repair', current: 'Indexes and sources', title: 'An index that needs attention', caption: 'A link appears beside the status only when there is something to fix.',
      body: indexes({ 'support-handbook': state('Rebuild required', 'warn') + ' ' + link('View rebuild options') }) },
    { name: 'no-indexes', current: 'Indexes and sources', title: 'No folders yet', caption: 'A new installation shows one next step.',
      body: head('Indexes and sources', button('Refresh')) + empty('Add your first folder', 'AIRK indexes the folder so you can search it. Your original files stay in place.', primary('Add a folder'), link('Open the setup guide')) },
    { name: 'indexes-unreadable', current: 'Indexes and sources', title: 'The index list could not be read', caption: 'The message replaces the list and has its own retry.',
      body: head('Indexes and sources', button('Refresh')) + unreachable('indexes') },
    { name: 'index-not-found', current: 'Indexes and sources', title: 'A command named an index that does not exist', caption: 'Opening an index from a terminal goes straight to its page. A wrong name is reported here, where today it is ignored.',
      body: back('Indexes and sources') + head('Index not found') + outcome('error', 'No index is named ledger-old', '<p>It may have been renamed or retired.</p>', actions(primary('Back to Indexes and sources'))) },
  ]],
  ['One index', [
    { name: 'index', current: 'Indexes and sources', today: 'index', title: 'One index', caption: 'An index has its own page, with one Refresh and a way back. Three tabs replace six.',
      body: index(api, 'Overview', apiReady, panel('Projects using this index', `<p>Searchable in: ${link('Payments')}</p>`) + idle + details) },
    { name: 'index-building', current: 'Indexes and sources', title: 'An index that is still building', caption: 'The progress line counts the files that have vectors, instead of showing 0 of 0.',
      body: index(api, 'Overview', [state('Indexing', 'busy'), '<span>412 files</span>', watching], panel('Projects using this index', `<p>Searchable in: ${link('Payments')}. Text search works now. Meaning-based search improves as vectors finish.</p>`)
        + panel('Indexing', facts(progress('Building vectors', 120, 412), link('View job'))) + details) },
    { name: 'index-no-project', current: 'Indexes and sources', today: 'orphan', title: 'An index in no project', caption: 'The page says why this folder cannot be searched, with the fix beside it. An index that has a project never shows this.',
      body: index(ledger, 'Overview', [state('Ready'), '<span>38 files</span>', vectors(38), watching], outcome('accepted', 'Not in a project', '<p>The Workbench and your agents can’t search this folder until it belongs to a project.</p>', actions(primary('Make this folder searchable'))) + idle + details, why('Not in a project yet') + primary('Open Workbench', true)) },
    { name: 'index-sources', current: 'Indexes and sources', title: 'Sources', caption: 'Folders and exclusions are one list. The change form opens only from Edit sources.',
      body: index(api, 'Sources', apiReady, sources(actions(button('Edit sources')) + details)) },
    { name: 'index-edit-sources', current: 'Indexes and sources', title: 'Adding a source folder later', caption: 'The folder can be chosen with Browse. Today its path must be typed.',
      body: index(api, 'Sources', apiReady, sources(details) + panel('Edit sources', form(row(choice('Change', 'Add a source folder'), field('Folder name in this index', 'shared')), row(field('Folder path', 'C:\\work\\payments\\shared', 'wide'), button('Browse…')), actions(primary('Review source change'), button('Cancel'))))) },
    { name: 'index-settings', current: 'Indexes and sources', title: 'Index settings', caption: 'Each setting shows its current state and only the action that applies to it. Rarely used controls are closed under Advanced and Details.',
      body: index(api, 'Settings', apiReady, indexSettings()) },
    { name: 'index-settings-details', current: 'Indexes and sources', title: 'Index settings with Details open', caption: 'Details holds the menu that reads one saved setting at a time.',
      body: index(api, 'Settings', apiReady, indexSettings({ details: true })) },
    { name: 'index-retire', current: 'Indexes and sources', title: 'Index settings with Advanced open', caption: 'Retiring an index is here, where it had its own Maintenance tab. Its two steps have not changed.',
      body: index(api, 'Settings', apiReady, indexSettings({ advanced: retire(false) })) },
    { name: 'index-retire-review', current: 'Indexes and sources', title: 'Reviewing a retirement', caption: 'The review says what the change does to projects. Retiring still needs the index’s name.',
      body: index(api, 'Settings', apiReady, indexSettings({ advanced: retire(true) })) },
  ]],
  ['Add a folder', [
    { name: 'add-folder', current: 'Indexes and sources', today: 'add', title: 'Add a folder', caption: 'A new user sees a folder, a name and one checkbox. The line above the button says what is still missing.',
      body: addForm('', '', 'choose a folder to index and enter a name') },
    { name: 'add-folder-filled', current: 'Indexes and sources', title: 'Ready to review', caption: 'A folder sent from a terminal fills in the form in the same way. Nothing starts until you review it.',
      body: addForm(ledger.path, ledger.name, '') },
    { name: 'add-folder-advanced', current: 'Indexes and sources', title: 'Advanced open', caption: 'Advanced holds the storage folder and any further source folders. It is closed until you open it.',
      body: addForm(ledger.path, ledger.name, '', { open: true, more: `<ul class="airk-compact-list choices"><li>${path('C:\\work\\ledger-shared')}${link('Remove')}</li></ul>` }) },
    { name: 'add-folder-refused-storage', current: 'Indexes and sources', title: 'A refused value under Advanced', caption: 'Advanced opens by itself when the problem is inside it.',
      body: addForm(ledger.path, ledger.name, '', { open: true, storage: ledger.path + '\\index', refused: 'These source and storage locations overlap. Choose separate locations and review the new paths.' }) },
    { name: 'add-folder-review', current: 'Indexes and sources', title: 'Review', caption: 'The exact folders, and the project that will hold them, are shown before anything is created.',
      body: addHead + panel('Review ledger-export', `<dl class="summary"><dt>Folder</dt><dd>${path(ledger.path)}</dd><dt>Index storage</dt><dd>${path(STORAGE + ledger.name)}</dd><dt>Watch for file changes</dt><dd>On</dd><dt>Project</dt><dd>A new project named ledger-export</dd></dl><p>Your original files stay in place.</p>${actions(primary('Add folder'), button('Cancel'))}${details}`) },
    { name: 'folder-added', current: 'Indexes and sources', today: 'added', title: 'Folder just added and still indexing', caption: 'The result replaces the review. It names the project and leads to the Workbench.',
      body: addHead + outcome('success', 'Folder added', '<p>ledger-export was added to the project “ledger-export”. You can search it in the Workbench once text indexing finishes; meaning-based search improves when vectors finish.</p>', facts(progress('Reading files', 12, 38)), actions(primary('Open in Workbench'), button('Follow progress'), button('Back to Indexes and sources')), details) },
    { name: 'folder-refused', current: 'Indexes and sources', title: 'The folder could not be read', caption: 'The message gives the cause, and the button beside it fixes it.',
      body: addHead + outcome('error', 'Folder could not be read', '<p>Your account cannot read this location.</p><p>Check access or select a readable folder.</p>', actions(primary('Choose another folder'), button('Back to Indexes and sources')), details) },
    { name: 'folder-unknown', current: 'Indexes and sources', title: 'The result is not known', caption: 'Check original request appears only here, where the outcome is uncertain. Today it appears after every success.',
      body: addHead + outcome('error', 'Change could not be confirmed', '<p>This change may already have taken effect.</p><p>Check the original request before making another change.</p>', actions(primary('Check original request'), button('Back to Indexes and sources')), details) },
  ]],
  ['Settings', [
    { name: 'folder-defaults', current: 'Settings', today: 'defaults', title: 'Folder defaults', caption: 'This replaces the page called Workspace switching. One sentence says what a default is, and the line above the buttons says what is missing.',
      body: folderDefaults('', { need: 'enter a folder path and choose at least one project or index' }) },
    { name: 'folder-defaults-edit', current: 'Settings', title: 'Changing a saved default', caption: 'Edit fills in the form with what is saved. Review removal appears only here.',
      body: folderDefaults('C:\\work\\payments', { chosen: 'Payments', saved: true }) },
    { name: 'folder-defaults-path', current: 'Settings', title: 'A folder path that is not complete', caption: 'The page says what is wrong with the path. Today the button is disabled with no reason.',
      body: folderDefaults('payments', { need: 'enter a full folder path and choose at least one project or index', hint: 'Enter a full folder path, for example C:\\work\\payments.' }) },
  ]],
];

/** What the owner reads beside the pictures. */
export const differences = [
  ['Projects has its own page and side-menu entry.', 'You chose this. Open Workbench and Switch project land on it, and Indexes and sources starts with its list.'],
  ['An index is Ready, not Published, and the project line says how many are ready to search.', 'Ready is the word that the index list already uses. A published index is not always ready.'],
  ['The Readiness column is called Status, and an index’s name opens its page.', 'Status is the heading that the index list uses. The name is the shortest way to that index.'],
  ['The project’s name is not repeated above its indexes.', 'The selector just above shows it.'],
  ['Each index row also has a file count and a Remove link.', 'Removing an index decides what the project can search, so it stays on this page. The After panel left it out.'],
  ['The page has a Refresh button.', 'A folder added from a terminal or VS Code would otherwise not appear.'],
  ['The title bar has Sign out.', 'The browser has no way to end its session today. The After panel did not draw one.'],
  ['The side menu has one heading above its pages.', 'The After panel printed both Management and Manage.'],
];
/** The owner's further choices, with the drawings that show each one. */
export const accepted = [
  ['The index list has no Open details link. The index’s name opens its page.', ['indexes', 'index-needs-repair']],
  ['On Add a folder, the storage folder and further source folders are under Advanced.', ['add-folder', 'add-folder-advanced', 'add-folder-refused-storage']],
  ['On an index’s Settings, the Setting to check menu is in Details.', ['index-settings-details']],
  ['Retiring an index is under Advanced in Settings, and the Maintenance tab is gone.', ['index-retire', 'index-retire-review']],
  ['Folder defaults shows Review removal only when a saved default is selected.', ['folder-defaults', 'folder-defaults-edit']],
];
