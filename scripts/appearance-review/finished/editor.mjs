// SPDX-License-Identifier: Apache-2.0
// The finished VS Code Search screen and reviewed agent turn, drawn for the
// owner before they are built. Delete a drawing once the real screen replaces it.
import { api, groups } from './projectsToday.mjs';
import { passages } from './searchToday.mjs';
import { groupsOfStates as browser, page as shell, parts } from './search.mjs';

export { showMode, today, todayPage } from './editorToday.mjs';
export const heading = 'Search and the agent turn in VS Code';
export const styles = 'packages/admin/src/browser.css';
export const sheets = ['search', 'editor'];
export const after = [{ file: '02-editor-search.png', box: [40, 1293, 1242, 770] }, { file: '10-editor-turn.png', box: [40, 1202, 1242, 526] }];

const { button, primary, select, code, details, form, list, results, found, inContext, scored, recipient, caution, viewTabs, attached, message, send, options, pane, ready, opened, searched, latest, READ, MESSAGE, FOLDER, PASSAGE } = parts;
const shared = browser.flatMap(([, items]) => items);
/** A state that looks the same as in the browser, under its own number and caption here. */
const same = (name, changes) => {
  const { chat, ...state } = shared.find(item => item.name === name);
  // The turn's state updates by itself in VS Code, so there is no button that asks for it.
  return { ...state, chat: chat?.replace(button('Check turn status'), ''), today: undefined, ...changes };
};

const ACTIVITY = ['M4 3h7l4 4v10H4zM11 3v4h4', 'M13 13l4 4M14.5 8.5a5.5 5.5 0 1 1-11 0 5.5 5.5 0 0 1 11 0', 'M6 4v12M14 4v3q0 4-8 4M6 4m-1.5 0a1.5 1.5 0 1 0 3 0 1.5 1.5 0 1 0-3 0', 'M3 3h6v6H3zM3 11h6v6H3zM11 11h6v6h-6zM12 3h5v5h-5z'];
const icon = path => `<span><svg width="22" height="22" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.3"><path d="${path}"/></svg></span>`;

/** The editor window around the Workbench. Today's page is shown in the same window. */
export function page(mode, item, showToday) {
  const view = showToday ? `<iframe title="AIRK Workbench" src="/today/${item.today}"></iframe>` : shell(mode, item);
  return `<div class="vscode ${mode}"><header><span>File</span><span>Edit</span><span>Selection</span><span>View</span><b>payments — Visual Studio Code</b></header>
    <div class="activity">${ACTIVITY.map(icon).join('')}<span class="here"><i></i></span></div>
    <div class="tabs"><span>AIRK Workbench <small>×</small></span></div><div class="view">${view}</div>
    <footer><span>main</span><span>AIRK</span></footer></div>`;
}

const editorPassage = opened(button('Open file'));
const noFile = `<button type="button" disabled>Open file</button><span class="why">This folder is not open in this VS Code window.</span>`;
const SUBMIT = `export async function submitPayment(order: Order) {
  let attempt = 0;
  while (true) {
    const reply = await payments.submit(order);
    if (reply.ok) return showReceipt(order);

    // Only a temporary failure is worth another try.
    if (!reply.temporary) return showPaymentFailed(order);
    attempt += 1;
    if (attempt &gt;= RETRY_LIMIT) return showPaymentFailed(order);
    await delay(retryDelay(attempt));
  }
}`;
const searchFailed = `<div class="alert" role="alert"><p><strong>Search failed.</strong> AIRK is busy with other searches. Wait for the current search to finish, then try again.</p><div class="row-actions">${primary('Try again')}</div></div>${details()}`;
const addFailed = `<div class="alert" role="alert"><p><strong>Could not add this passage.</strong> The indexed text for this result is unavailable. Search again to find the current one.</p><div class="row-actions">${button('Try again')}${button('Search again')}${button('Close', 'wk-link')}</div></div>${details()}`;
const pickProject = `<span class="open-pick">${select('Project', 'Payments')}<ul>${groups.map(({ name }, at) => `<li aria-selected="${!at}">${name}</li>`).join('')}<li class="act">Choose folders for this window…</li></ul></span>`;
const switchedOff = form({ text: '', off: true }).replace('Index this project to search', 'Search this project');
const firstStep = (title, text, ...actions) => switchedOff + `<section class="wk-card empty"><h2>${title}</h2><p>${text}</p><div class="row-actions">${actions.join('')}</div></section>`;
const waiting = (reason, agent) => pane(recipient(agent ?? 'Codex · Ready', true, 'No folder yet', !!agent).replace(...(agent ? [button('Refresh agents'), button('Refresh agents', '', true)] : ['', ''])) + viewTabs('Conversation').replace(' (1)', '') + message('') + options + send(reason, { preview: false }));

const noProject = '<select aria-label="Project" disabled><option>No project</option></select>';
/** One missing step stops search and the conversation, and both say which one. */
const blockedWindow = (name, title, caption, heading, text, action) => ({ name, title, caption, held: 0, folders: 'No folders yet', picker: noProject,
  work: firstStep(heading, text, primary(action)), chat: waiting(heading + '.', 'Not checked yet') });

const summary = `<dl class="reviewed"><dt>Agent</dt><dd>Codex · OpenAI</dd><dt>Working folder</dt><dd>${code(api.path)}</dd><dt>Permission</dt><dd>Ask before editing</dd><dt>Can read</dt><dd>payments-api, payments-web, payments-docs</dd>
  <dt>Billing</dt><dd>Unknown</dd><dt>Earlier messages</dt><dd>None</dd><dt>Instructions</dt><dd>None</dd><dt>Sub-agents</dt><dd>Off. The terminal Workbench can allow them with ${code('/subagents&nbsp;on')}.</dd></dl>`;
const packet = (stale = '') => `<section class="wk-card review">${stale}<h2>Message</h2><p>${MESSAGE}</p><h2>Included evidence</h2><p>1 excerpt · 214 of 8,192 bytes</p><p>payments-api · ${code('src/config/retry.ts')} · lines 12–18</p>
  <pre>${PASSAGE}</pre><h2>Left out of this message</h2><p>payments-api · ${code('src/payments/retry_policy.ts')} · lines 21–29 <span class="removed">You removed it</span>${button('Restore', 'wk-link')}</p>${details()}
  <div class="row-actions">${button('Edit selection')}${button('Back to search')}</div></section>`;
const review = { current: 'Context', heading: 'Review outgoing message' };

export const normal = { name: 'results', today: 'results', title: 'Results',
  caption: 'The same search box, list and conversation as in the browser. Selected text in the editor can be searched from here too.', ...searched(passages, inContext) };

export const groupsOfStates = [
  ['Search', [
    same('before-search', { today: 'before', caption: 'The page starts with the search box. The menu on the left has seven entries instead of nineteen.' }),
    same('searching'),
    { name: 'passage-open', title: 'A passage open in place', caption: 'The passage opens under its own row, with Pin to brief and Open file. Today the passage opens below the whole list.',
      ...searched(passages, { 0: { added: true, body: editorPassage } }) },
    { name: 'file-elsewhere', title: 'A passage from a folder that is not open here', caption: 'Open file is switched off with the reason beside it, before you press it.',
      ...searched(passages, { 0: { added: true }, 2: { body: opened(noFile, SUBMIT) } }) },
    same('passage-failed'),
    same('added'),
    { name: 'add-failed', title: 'A passage that could not be added', caption: 'The message appears on the row you pressed. The search result and its count do not change.', ...searched(passages, { 0: { added: true }, 1: { body: addFailed } }) },
    { name: 'shortened', title: 'A long passage added in part', caption: 'The row says how much of the passage was kept, so you are not surprised later.',
      ...searched(passages, { 3: { added: true, body: '<p class="muted kept">Truncated to 4,096 bytes. Open the passage to read all of it.</p>' } }),
      chat: ready.replace('src/config/retry.ts', 'guides/retries.md').replace('lines 12–18 · 214 bytes', 'lines 8–14 · 4,096 bytes') },
    same('partial'),
    same('no-results'),
    { name: 'search-failed', title: 'Search failed', caption: 'The reason is in view, with a retry. A failure is never shown as no results.', work: results('', searchFailed, '', ''), chat: ready },
    same('more-results'),
    { name: 'scored', title: 'Results ordered by the local model', caption: 'The line beside the count says that the list is scored, and puts it back in ordinary order.', work: results(found + ' · ' + scored, list(passages, inContext)), chat: ready },
    same('cut-short'),
    same('browse-files', { caption: 'Browse files opens the project tree in the side menu.' }),
  ]],
  ['Project and setup', [
    { name: 'choose-project', title: 'Choosing a project', caption: 'One selector replaces Switch project and the Workspaces entry. Its last line opens the review of which folders this window searches.', picker: pickProject, ...searched(passages, inContext) },
    { name: 'connecting', today: 'connecting', title: 'Connecting', caption: 'The page keeps its shape while the Workbench starts.', held: 0, folders: 'Loading projects…', picker: '<select aria-label="Project" disabled><option>Loading…</option></select>',
      work: switchedOff + '<section class="wk-card empty"><p role="status">Connecting to the Workbench…</p></section>', chat: waiting('Connecting to the Workbench…', 'Checking agents…') },
    same('unindexed', { title: 'A window with no searchable folder', caption: 'The folder that is open in VS Code is filled in for you.',
      work: firstStep('Add a folder to search', `${code(FOLDER)} is open in this window and has no index. AIRK indexes a folder so you can search it, and your files stay in place.`, primary('Index this folder'), button('Choose folders for this window…')).replace('Search this project" disabled', 'Index this project to search" disabled') }),
    { name: 'indexing', title: 'The folder is still being indexed', caption: 'The progress is on the page, so you know why search is not ready.', held: 0, folders: '1 folder, indexing',
      work: firstStep('Indexing is still running', `Text indexing of ${code(FOLDER)}: 312 of 1,040 files. Search opens when it finishes.`, button('View progress')), chat: waiting('Indexing is still running.') },
    { name: 'no-scope', title: 'A window with no chosen folders', caption: 'The folder is indexed, and no project in this window contains it yet.', held: 0, folders: 'No project chosen', picker: noProject,
      work: firstStep('Choose folders for this window', `${code(FOLDER)} is indexed, but this window does not search it yet.`, primary('Choose folders for this window…')), chat: waiting('Choose folders for this window first.') },
    blockedWindow('untrusted', 'A window that is not trusted', 'The first thing that is missing is named, with the button that fixes it.', 'Trust this workspace first', 'AIRK reads folders and starts agents only in a trusted workspace.', 'Manage Workspace Trust'),
    blockedWindow('native-off', 'Native execution is off', 'The same place names the next missing step.', 'Turn on native execution', 'This VS Code setting lets AIRK run its own program on this computer. Search and agents need it.', 'Enable Native Execution'),
    blockedWindow('not-installed', 'AIRK Service is not installed', 'The button installs it. Help stays open.', 'Install AIRK Service', 'AIRK Service indexes and searches your folders on this computer.', 'Install AIRK Service'),
    blockedWindow('stopped', 'AIRK Service is stopped', 'VS Code can start the service, so the button is here.', 'Start AIRK Service', 'The service is installed but not running. Search and agents need it.', 'Start service'),
  ]],
  ['Agent turn', [
    same('no-agent'),
    same('not-signed-in'),
    { name: 'no-folder', title: 'No local folder is open', caption: 'The agent needs a folder to work in, and the line under the buttons says so.', ...searched(passages, inContext),
      chat: pane(recipient('Codex · Ready', false, 'No local folder').replace('aria-label="Working folder"', 'aria-label="Working folder" disabled') + viewTabs('Conversation') + attached + message(MESSAGE) + options + send('Open a local workspace folder.', { preview: false })) },
    same('preparing', { caption: 'The button shows the work. Preview no longer needs a search first.' }),
    { name: 'review', today: 'review', title: 'Reviewing the outgoing message', caption: 'One page shows the message, what goes with it and what was left out. Nothing is sent until you press Send.', ...review, work: packet(),
      chat: pane(summary + caution + viewTabs('Conversation') + `<p>The message and its evidence are ready for your review.</p>` + send('Send this reviewed message and its evidence.', { ready: true })) },
    { name: 'review-changed', title: 'The draft changed after the preview', caption: 'Send is switched off until you preview again, so you never send something you have not seen.', ...review,
      work: packet('<div class="coverage"><span>The draft changed after this preview.</span></div>'),
      chat: pane(recipient('Codex · Ready') + caution + viewTabs('Conversation') + attached + message(MESSAGE + ' List the callers.') + options + send('The draft changed. Preview it again before sending.')) },
    same('running', { caption: 'Stop is in view while a turn runs. Tool activity appears once there is some, with a count.' }),
    same('permission'),
    { name: 'finished', title: 'The reply', caption: 'The message box is ready for the next turn.', ...searched(passages, inContext),
      chat: pane(recipient('Codex · Ready') + caution + viewTabs('Conversation', 5) + `<div class="turn"><strong>You</strong><p>${MESSAGE}</p></div><div class="turn"><strong>Codex</strong> <span class="muted">· Finished</span><p>The limit is RETRY_LIMIT in src/config/retry.ts, line 13. It is read in two places: shouldRetry in the API and submitPayment in the web checkout.</p></div>`
        + latest(READ, 5) + attached + message('') + options + send('Type a message.', { preview: false })) },
    same('collapsed'),
    same('tool-activity'),
    same('refused-event'),
  ]],
];

export const differences = [
  ['A turn’s events have one list, under Tool activity. Conversation names the latest one and has a button that opens the list.', 'You chose this for the browser. A refused event is named on the Conversation line, and a permission request stays above the tabs.'],
  ['Everything that differs in the browser drawing differs here in the same way.', 'Both hosts use the same list and conversation, so you learn them once.'],
  ['The line about local scoring appears only when the results are scored.', 'An ordinary list has no second order to show.'],
  ['The review page has Back to search and Restore.', 'Edit selection opens the evidence list. Back to search returns to your results, and Restore puts back an item you removed.'],
  ['The review lists what the agent can read, the earlier messages and the instructions.', 'All three go to the agent or decide what it can see, and the browser preview lists them too.'],
  ['The review has no link named Review included and excluded evidence.', 'This page already shows both lists.'],
  ['The evidence size limit can still be changed in VS Code, in the Context view.', 'It works there today. This page only shows the limit.'],
  ['The project selector also opens the review of this window’s folders.', 'The note beside the After panel says so, and the panel did not draw it.'],
  ['There is no Check turn status button.', 'The state of a turn updates by itself in VS Code.'],
  ['Revision numbers are in Details.', 'They matter when you check a citation, not when you read a result.'],
];
export const question = {
  text: 'Should the review of an outgoing message fill the page, as drawn?',
  recommendation: 'We drew it in place of the results, because you can then read the whole message and its evidence at once. The browser would use the same page, in place of its preview section.',
};
