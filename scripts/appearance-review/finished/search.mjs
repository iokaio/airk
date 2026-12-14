// SPDX-License-Identifier: Apache-2.0
// The finished browser Search screen with the conversation beside it, drawn for
// the owner before it is built. Delete a drawing once the real screen replaces it.
import { api } from './projectsToday.mjs';
import { passages, project, query } from './searchToday.mjs';

export { base, exchange, prepare, today } from './searchToday.mjs';
export const heading = 'Search and the agent conversation in the browser';
export const styles = 'packages/admin/src/browser.css';
export const after = [{ file: '01-browser-search.png', box: [40, 1058, 1242, 654] }, { file: '05-browser-conversation.png', box: [40, 1063, 1242, 519] }];

const button = (name, kind = '', off = false) => `<button type="button" class="${kind}"${off ? ' disabled' : ''}>${name}</button>`;
const primary = (name, off) => button(name, 'wk-primary', off);
const select = (label, value, off) => `<select aria-label="${label}"${off ? ' disabled' : ''}><option>${value}</option></select>`;
const code = value => `<code>${value}</code>`;
const details = (name = 'Details', body = '', open = false) => `<details${open ? ' open' : ''}><summary>${name}</summary>${body}</details>`;
const escape = text => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;');

const ICONS = { Search: 'M14 14l4 4 M15 8a6 6 0 1 1-12 0 6 6 0 0 1 12 0', Evidence: 'M6 2h11v13H6z M3 6v12h10', Context: 'M4 2h9l3 4v12H4z M7 9h6m-6 4h6',
  Activity: 'M1 10h4l3-7 4 14 3-9 3 2', Records: 'M4 2h12v16H4z M7 6h6m-6 4h6m-6 4h6', Management: 'M3 5h14M3 10h14M3 15h14M7 3v4m6 1v4m-6 1v4',
  Help: 'M10 1a9 9 0 1 1 0 18 9 9 0 0 1 0-18 M7 7q0-4 4-3 5 2 0 6l-1 2m0 2v1' };
const entries = current => (name, count) => `<a href="#"${name === current ? ' aria-current="page"' : ''}><svg width="17" height="17" viewBox="0 0 20 20" fill="none" stroke="currentColor"
  stroke-width="1.5" stroke-linejoin="round"><path d="${ICONS[name]}"/></svg><span class="wk-nav-label">${name}</span>${count ? `<span class="wk-count">${count}</span>` : ''}</a>`;
const TREE = `<section class="wk-project-tree"><details class="wk-tree-node wk-named-root" open><summary><span></span><span title="">payments-api</span></summary><small class="wk-tree-status">Indexed files · Monitoring updates · Searched</small>
  ${['src/config/retry.ts', 'src/payments/retry_policy.ts', 'src/server.ts'].map(file => `<button type="button" class="wk-tree-file">${file.replaceAll('/', '/<wbr>')}</button>`).join('')}
  ${['Search', 'Manage', 'Jobs'].map(name => `<button type="button" class="wk-tree-file wk-tree-action">${name}</button>`).join('')}</details>
  ${['payments-web', 'payments-docs'].map(name => `<details class="wk-tree-node wk-named-root"><summary><span></span><span title="">${name}</span></summary></details>`).join('')}</section>
  <button type="button" class="wk-find-folders">Find unindexed folders…</button>`;

/** The whole page: title bar, side menu, search and conversation. */
export function page(mode, { work, chat, held = 1, folders = '3 indexed folders', tree, closed, heading: title = 'Search', current = 'Search', picker = select('Project', project.name) }) {
  const entry = entries(current);
  return `<div class="wk-shell"><header class="wk-title-bar"><div class="wk-brand"><i aria-hidden="true"></i><span>AIRK Workbench</span></div>
    <button class="airk-appearance-toggle" type="button" role="switch" aria-checked="${mode === 'dark'}"><span class="airk-appearance-track"></span>Dark</button></header>
  <aside class="wk-rail"><div class="project-pick"><span class="wk-eyebrow">Project</span>${picker}<small>${folders}</small></div>
    <nav><section>${['Search', 'Evidence'].map(name => entry(name)).join('')}${entry('Context', held)}${entry('Activity')}${entry('Records')}</section>
    <section>${entry('Management')}${entry('Help')}</section></nav><div class="browse">${button(tree ? 'Hide files' : 'Browse files')}${tree ? TREE : ''}</div></aside>
  <main class="wk-main"><header class="wk-header plain"><h1>${title}</h1>${closed ?? ''}</header>
    <div class="${closed ? 'wk-single' : 'wk-columns'}"><div class="wk-work">${work}</div>${chat}</div></main></div>`;
}

const KIND = 'Passages find code and text by words or meaning.';
const form = ({ text = query, busy, off } = {}) => `<section class="wk-card query"><input type="search" aria-label="Search this project" value="${text}" placeholder="${off ? 'Index this project to search' : 'Search this project'}"${off ? ' disabled' : ''}>
  ${primary(busy ? 'Searching…' : 'Search', busy || off)}<kbd>Ctrl+K</kbd><div><label>Type ${select('Type', 'Passages', off)}</label><label>Scope ${select('Scope', 'Entire project', off)}</label><span>${KIND}</span></div></section>`;
function result(item, { added, busy, body } = {}) {
  const add = added ? '<button type="button" class="wk-result-add" aria-pressed="true">✓ In context · Remove</button>' : `<button type="button" class="wk-result-add">+ Add to context</button>`;
  return `<li class="wb-citation wk-result${added ? ' wk-in-context' : ''}${body ? ' open' : ''}"><span class="wk-file-kind">${item.kind}</span>
    <button type="button" class="wk-result-title" aria-expanded="${!!body}"${busy ? ' disabled' : ''}>${item.name}</button>
    <code class="wb-locator">${item.folder.name} · ${item.path} · lines ${item.start}–${item.end}</code>${add}
    ${body?.includes('<pre>') ? '' : `<span class="wk-result-excerpt">${escape(item.excerpt)}</span>`}${body ? `<div class="passage">${body}</div>` : ''}</li>`;
}
const list = (rows, options = {}) => `<ul class="wb-citations">${rows.map((item, at) => result(item, options[at])).join('')}</ul>`;
const results = (summary, body, notice = '', more = details()) => form() + `<section class="wk-card wk-task"><div class="results-head"><h2>Results</h2><p role="status">${summary}</p></div>${notice}${more}${body}</section>`;
const found = passages.length + ' matches · 3 of 3 indexes searched';
/** Beside the count when the local model ordered the list. */
const scored = `Locally scored · ${button('Show ordinary order', 'wk-link')}`;
const inContext = { 0: { added: true } };

/** The turn's events have one list, under Tool activity. Conversation names the latest and leads to it. */
const latest = (text, count, note = '') => `<p class="latest"><span class="muted">Latest</span> <span>${text}</span>${note ? `<span class="refused">${note}</span>` : ''}${button(`Show all ${count} events`, 'wk-link')}</p>`;
const READ = `AIRK · airk_read_file · ${code('src/config/retry.ts')}`;
/** One row for each event, oldest first. Who saw it and the indexed version are in the one Details below the list.
 * Every AIRK read in one turn records the version that the turn started with. */
const EVENTS = [['AIRK · airk_search', 'Refused'], ['AIRK · airk_search'], [READ], [`AIRK · airk_read_file · ${code('src/checkout/submit.ts')}`]];
const activity = `<section class="wk-inline-activity" aria-label="Recorded tool activity"><ol aria-label="Recorded events">${EVENTS.map(([text, refused]) => `<li><span>${text}</span>${refused ? `<span class="refused">${refused}</span>` : ''}</li>`).join('')}</ol></section>`
  + details('Details', `<ol class="detail-list">${EVENTS.map(() => '<li>Seen by Workbench · Indexed version 12</li>').join('')}</ol><div class="row-actions">${button('Refresh', 'wk-link')}</div>`, true);

const MESSAGE = 'Which setting controls the retry limit, and where is it used?';
/** The agent menu goes with the other two, unless choosing another agent is the way out. */
const recipient = (agent, off, folder = api.path, agentOff = off) => `<div class="recipient"><label>Agent</label><span>${select('Agent', agent, agentOff)}${button('Refresh agents')}</span>
  <label>Working folder</label><span>${select('Working folder', folder, off)}</span><label>Permission</label><span>${select('Permission', 'Ask before editing', off)}</span></div>`;
const caution = '<p class="caution">This client can write elsewhere.</p>';
const viewTabs = (current, events) => `<div class="wk-agent-tabs">${['Conversation', 'Context (1)', ...(events ? [`Tool activity (${events})`] : [])].map(name =>
  `<button type="button" aria-pressed="${name.startsWith(current)}">${name}</button>`).join('')}</div>`;
const attached = `<label class="attach"><input type="checkbox" checked> Attach selected evidence (1 item)</label><p class="attached">${code('src/config/retry.ts')} · lines 12–18 · 241 bytes of selected text</p>`;
const message = (text, off) => `<label class="message"><span>Message</span><textarea${off ? ' disabled' : ''} placeholder="Message the agent about this project…">${text}</textarea></label>`;
const send = (reason, { preview = true, ready = false, busy, extra = '' } = {}) => `<div class="row-actions send">${busy ? primary('Preparing preview…', true) : button('Preview outgoing turn', ready ? '' : 'wk-primary', !preview)}${button('Send', ready ? 'wk-primary' : '', !ready)}${extra}</div>${reason ? `<p class="why">${reason}</p>` : ''}`;
const options = details('Instructions and saved permission');
const pane = body => `<section class="wk-card wk-agent" aria-label="Agent conversation"><div class="wk-agent-heading"><h2>Agent conversation</h2>${button('› Collapse')}</div>${body}</section>`;
const ready = pane(recipient('Codex · Ready') + caution + viewTabs('Conversation') + attached + message(MESSAGE) + options + send('Preview this turn before sending.'));
const blocked = (agent, card, reason, agentOff = true) => pane(recipient(agent, true, undefined, agentOff) + viewTabs('Conversation') + card + attached + message(MESSAGE) + options + send(reason, { preview: false }));

const PASSAGE = `// How often a payment is tried before it is reported as failed.
export const RETRY_LIMIT = 3;

export function retryDelay(attempt: number): number {
  // Wait longer after each failed attempt.
  return Math.min(250 * 2 ** attempt, 2_000);
}`;
const opened = (file = '', text = PASSAGE) => `<div class="passage-head"><h3>Indexed passage</h3>${button('Close', 'wk-link')}</div>
  <pre>${text}</pre><div class="row-actions">${button('Pin to brief')}${file}<span class="muted">Read from the indexed version.</span></div>${details()}`;
const failed = `<div class="alert" role="alert"><p><strong>Could not open this passage.</strong> The indexed text for this result is unavailable. Search again to find the current one.</p><div class="row-actions">${button('Try again')}${button('Search again')}${button('Close', 'wk-link')}</div></div>${details()}`;
/** The review takes the place of the results in both hosts. */
const summary = `<dl class="reviewed"><dt>Agent</dt><dd>Codex · OpenAI</dd><dt>Working folder</dt><dd>${code(api.path)}</dd><dt>Permission</dt><dd>Ask before editing</dd><dt>Can read</dt><dd>payments-api, payments-web, payments-docs</dd>
  <dt>Billing</dt><dd>Unknown</dd><dt>Earlier messages</dt><dd>None</dd><dt>Instructions</dt><dd>Base instruction</dd><dt>Sub-agents</dt><dd>Off. The terminal Workbench can allow them with ${code('/subagents&nbsp;on')}.</dd></dl>`;
const packet = (stale = '') => `<section class="wk-card review">${stale}<h2>Message</h2><p>${MESSAGE}</p><h2>Included evidence</h2><p>1 excerpt · 882 of 8,192 bytes</p><p>payments-api · ${code('src/config/retry.ts')} · lines 12–18</p>
  <pre>${PASSAGE}</pre><h2>Left out of this message</h2><p>payments-api · ${code('src/payments/retry_policy.ts')} · lines 21–29 <span class="removed">You removed it</span>${button('Restore', 'wk-link')}</p>${details()}
  <div class="row-actions">${button('Edit selection')}${button('Back to search')}</div></section>`;
const review = { current: 'Context', heading: 'Review outgoing message' };
const searched = (rows, options_, extra) => ({ work: results(found, list(rows, options_)), chat: ready, ...extra });
const FOLDER = 'C:\\work\\payments\\reports';

export const normal = { name: 'results', today: 'results', title: 'Results',
  caption: 'One search box, one list of results and the conversation beside them. A result’s title opens the passage, and each row has one button.',
  ...searched(passages, inContext) };

export const groupsOfStates = [
  ['Search', [
    { name: 'before-search', today: 'before', title: 'Before a search', caption: 'The page starts with the search box. Ctrl+K returns to it from anywhere in the Workbench.', held: 0,
      work: form({ text: '' }) + '<section class="wk-card empty"><p class="muted">Search for a name, a setting or a question. Results show the file and lines they come from.</p></section>',
      chat: pane(recipient('Codex · Ready') + caution + viewTabs('Conversation').replace(' (1)', '') + message('') + options + send('Type a message.', { preview: false })) },
    { name: 'searching', title: 'Searching', caption: 'The button shows the work. The conversation stays usable.', work: form({ busy: true }) + '<section class="wk-card wk-task"><div class="results-head"><h2>Results</h2><p role="status">Searching 3 indexes…</p></div></section>', chat: ready },
    { name: 'partial', today: 'partial', title: 'Partial coverage with a missing folder', caption: 'The normal list stays, with one line for what was not searched and a button that fixes it. Today a search from the top of the page replaces the list with this card.',
      work: results('4 matches · 2 of 3 indexes searched', list(passages.filter(item => item.kind === 'TS'), inContext),
        `<div class="coverage"><span>Partial coverage · payments-docs is still indexing.</span>${button('View progress')}</div><div class="coverage"><span>1 folder is not indexed · ${code(FOLDER)}</span>${button('Index this folder')}</div>`,
        details('Details · 2 indexes searched · 1 still indexing')), chat: ready },
    { name: 'no-results', title: 'No results', caption: 'The page says what was searched and what to try.', work: results('No matches · 3 of 3 indexes searched',
      `<div class="empty"><p>Nothing in Payments matches “${query}”.</p><p class="muted">Try fewer words, or change Type to Code to look for an exact name.</p></div>`), chat: ready },
    { name: 'search-failed', title: 'Search failed', caption: 'The reason is in view, with a retry. A failure is never shown as no results.', work: results('', `<div class="alert" role="alert"><p><strong>Search failed.</strong> AIRK could not reach its local service.</p><p>Run this in a terminal, then try again. In VS Code, use Start AIRK Service.</p><code class="command">airk service start</code><div class="row-actions">${primary('Try again')}${button('Copy command')}</div></div>${details()}`, '', ''), chat: ready },
    { name: 'unindexed', today: 'unindexed', title: 'A project with no searchable folder', caption: 'Search and the conversation stay in place, switched off, with the reason and the step that turns them on.', held: 0, folders: 'No indexed folders',
      work: form({ text: '', off: true }) + `<section class="wk-card empty"><h2>Add a folder to search</h2><p>Payments has no indexed folder yet. AIRK indexes a folder so you can search it, and your files stay in place.</p><div class="row-actions">${primary('Add a folder')}${button('Open this project in Management')}</div></section>`,
      chat: pane(recipient('Codex · Ready', true, 'No folder yet', false) + viewTabs('Conversation').replace(' (1)', '') + message('') + options + send('Add a folder to this project first.', { preview: false })) },
    { name: 'passage-open', title: 'A passage open in place', caption: 'The passage opens under its own row. Pin to brief is here, not on every row.', ...searched(passages, { 0: { added: true, body: opened() } }) },
    { name: 'passage-failed', title: 'A passage that could not be opened', caption: 'The message appears on the row you pressed, and the other results are not affected.', ...searched(passages, { 0: { added: true }, 1: { body: failed } }) },
    { name: 'added', title: 'Added to context', caption: 'The row changes, the Context count goes up, and the conversation shows what is selected.', held: 2,
      work: results(found, list(passages, { 0: { added: true }, 3: { added: true } })),
      chat: ready.replace('Context (1)', 'Context (2)').replace('(1 item)', '(2 items)').replace('lines 12–18 · 241 bytes of selected text', `lines 12–18<br>${code('guides/retries.md')} · lines 8–14<br>300 bytes of selected text`) },
    { name: 'more-results', title: 'More results than one page', caption: 'Load more adds to the list. It appears only when there is more to read.', ...searched(passages, inContext),
      work: results('5 matches shown · more available · 3 of 3 indexes searched', list(passages, inContext) + `<div class="more">${button('Load more results')}</div>`) },
    { name: 'cut-short', title: 'Results cut short', caption: 'When the rest cannot be loaded, the page says so and what to do. Details is open here to show what it holds.',
      work: results('5 matches shown · cut short · 3 of 3 indexes searched · ' + scored, list(passages, inContext), '<div class="coverage"><span>Results were cut short; narrow the search.</span></div>',
        details('Details · 3 indexes · 2 partial source outlines', `<ul class="detail-list"><li>payments-api · Indexed version 12 · Couldn’t confirm whether the index is up to date · Searched · Text not checked · 2 matches</li><li>payments-web · Indexed version 9 · Couldn’t confirm whether the index is up to date · Searched · Text not checked · 2 matches</li><li>payments-docs · Indexed version 4 · Couldn’t confirm whether the index is up to date · Searched · Text not checked · 1 match</li><li>Partial source outlines (2): ${code('src/server.ts')}, ${code('src/legacy/ledger.ts')}</li><li>5 of 5 passages scored</li></ul>${details('Raw result')}${details('Export…')}`, true)), chat: ready },
    { name: 'browse-files', title: 'Browsing files', caption: 'Browse files opens the project tree in the side menu. Today the tree is always there, under nineteen entries.', tree: true, ...searched(passages, inContext) },
  ]],
  ['Agent conversation', [
    { name: 'no-agent', title: 'No agent installed', caption: 'The conversation says what is missing and where to set it up. Search works without an agent.', ...searched(passages, inContext),
      chat: blocked('No agent found', `<div class="coverage"><span>No supported agents were found. Install Claude Code, Codex, GitHub Copilot, Grok or Google Antigravity.</span>${button('Open Agents in Management')}</div>`, 'Install an agent, then press Refresh agents.') },
    { name: 'not-signed-in', title: 'The agent is not signed in', caption: 'The chosen agent stays chosen, with its sign-in command beside it.', ...searched(passages, inContext),
      chat: blocked('Codex · Not signed in', `<div class="coverage"><span>Codex is not signed in. Run this in a terminal, then press Refresh agents.</span></div><code class="command">codex login</code><div class="row-actions">${button('Copy command')}</div>`, 'Sign in to Codex to preview this turn.', false) },
    { name: 'helper-missing', title: 'The browser helper is not running', caption: 'The exact command takes the place of controls that cannot work without it. Today you find this only inside a closed section.', ...searched(passages, inContext),
      chat: pane(`<div class="wk-agent-tabs"></div><p>Agent chat in the browser needs the Workbench helper. Run this in a terminal and keep it open.</p><code class="command">airk workbench --web --project ${project.id}</code><div class="row-actions">${primary('Copy command')}${button('Check again')}</div><p class="why">Your message and selected evidence are kept.</p>`) },
    { name: 'preparing', title: 'Preparing the preview', caption: 'The button shows the work and cannot be pressed twice.', ...searched(passages, inContext),
      chat: pane(recipient('Codex · Ready', true) + caution + viewTabs('Conversation') + attached + message(MESSAGE, true) + options + send('', { busy: true })) },
    { name: 'review', title: 'Reviewing the outgoing message', caption: 'One page shows the message, what goes with it and what was left out. Nothing is sent until you press Send.', ...review, work: packet(),
      chat: pane(summary + caution + viewTabs('Conversation') + `<p>The message and its evidence are ready for your review.</p>` + send('Send this reviewed message and its evidence.', { ready: true })) },
    { name: 'review-changed', title: 'The draft changed after the preview', caption: 'Send is switched off until you preview again, so you never send something you have not seen.', ...review,
      work: packet('<div class="coverage"><span>The draft changed after this preview.</span></div>'),
      chat: pane(recipient('Codex · Ready') + caution + viewTabs('Conversation') + attached + message(MESSAGE + ' List the callers.') + options + send('The draft changed. Preview it again before sending.')) },
    { name: 'running', title: 'A turn is running', caption: 'Stop is always in view. Tool activity appears once there is some, with a count.', ...searched(passages, inContext),
      chat: pane(recipient('Codex · Ready', true) + caution + viewTabs('Conversation', 3) + `<div class="turn"><strong>You</strong><p>${MESSAGE}</p></div><div class="turn"><strong>Codex</strong> <span class="muted">· Responding</span><p>The limit is RETRY_LIMIT in src/config/retry.ts, line 13. It is read in two places: shouldRetry in the API and submitPayment in the web checkout…</p></div>`
        + latest(READ, 3) + message('', true) + `<div class="row-actions send">${button('Stop', 'wk-primary')}${button('Check turn status')}</div><p class="why">You can write the next message when this turn ends.</p>`) },
    { name: 'permission', title: 'The agent asks for permission', caption: 'The request sits above the tabs and cannot be missed. If the conversation is collapsed, it opens.', ...searched(passages, inContext),
      chat: pane(recipient('Codex · Ready', true) + caution + `<section class="ask"><strong>Permission requested</strong><p>Codex wants to edit a file.</p><p>Target ${code(api.path + '\\src\\config\\retry.ts')}</p><div class="row-actions">${primary('Allow once')}${button('Deny')}</div></section>`
        + viewTabs('Conversation', 4) + `<div class="turn"><strong>You</strong><p>Raise the retry limit to 5.</p></div><div class="turn"><strong>Codex</strong> <span class="muted">· Waiting for permission</span><p>I will change RETRY_LIMIT from 3 to 5.</p></div>` + latest('Permission requested', 4) + `<div class="row-actions send">${button('Stop')}${button('Check turn status')}</div>`) },
    { name: 'collapsed', title: 'The conversation collapsed', caption: 'Search takes the full width. Chat shows that a draft is waiting, and your choice is remembered.', ...searched(passages, inContext), chat: '',
      closed: `<span class="chat-closed">${button('<span class="dot" style="display:inline-block;margin-right:6px"></span>Chat · draft')}</span>` },
    { name: 'tool-activity', title: 'Tool activity', caption: 'The one list of what happened in this turn. A refused event says so in its row. Details, drawn open here, says who saw each event and which indexed version it used.', ...searched(passages, inContext),
      chat: pane(recipient('Codex · Ready', true) + caution + viewTabs('Tool activity', 4) + activity + `<div class="row-actions send">${button('Stop', 'wk-primary')}${button('Check turn status')}</div>`) },
    { name: 'refused-event', title: 'A refused event', caption: 'The Conversation line says that something was refused, so a failure is never hidden behind the tab.', ...searched(passages, inContext),
      chat: pane(recipient('Codex · Ready', true) + caution + viewTabs('Conversation', 4) + `<div class="turn"><strong>You</strong><p>${MESSAGE}</p></div><div class="turn"><strong>Codex</strong> <span class="muted">· Responding</span><p>The limit is RETRY_LIMIT in src/config/retry.ts, line 13.</p></div>`
        + latest(`AIRK · airk_read_file · ${code('src/checkout/submit.ts')}`, 4, '1 refused') + message('', true) + `<div class="row-actions send">${button('Stop', 'wk-primary')}${button('Check turn status')}</div><p class="why">You can write the next message when this turn ends.</p>`) },
  ]],
];

export const differences = [
  ['Selected evidence shows how many bytes of text are selected. After a preview it shows how many bytes will be sent.', 'Only the service knows the size it sends, so that number comes from the preview. It follows the Attach switch. The revision moved from this line to the passage’s Details.'],
  ['One line beside Type and Scope says what the chosen type finds.', 'The names alone do not tell a new user which type to choose.'],
  ['The project menu shows how many indexed folders the project has.', 'You can see at once whether there is anything to search.'],
  ['Working folder and Permission are menus.', 'You choose both today. The After panel printed them as text.'],
  ['Refresh agents is beside the agent.', 'Today it is inside a closed section, so a new user cannot find it.'],
  ['One closed line holds outgoing instructions and the saved permission.', 'Those controls exist, and the After panel left them out.'],
  ['A turn’s events have one list, under Tool activity. Conversation names the latest one and has a button that opens the list.', 'You chose this. Today both places list the same events. A refused event is named on the Conversation line, and a permission request stays above the tabs.'],
  ['The line about sub-agents is in the review.', 'One After panel printed it under every message. It matters when you check what will be sent.'],
  ['Results have no “Indexed passages” heading.', 'It repeated the Results heading just above it.'],
  ['Each result keeps its file type and its excerpt on one line.', 'This is today’s row, and it shows more results on the page.'],
  ['A result in the context reads “In context · Remove”.', 'The same button takes it out again.'],
  ['The Context entry shows how many items you have added.', 'You can see that an addition worked without opening the conversation’s tab.'],
];
export const question = {
  text: 'Is this the right amount in the conversation column?',
  recommendation: 'We drew the agent, folder and permission as three short menus that stay in view, because they decide where an agent can write.',
};
/** Choices the plan leaves to the owner, drawn the recommended way. */
export const assumed = [
  ['The browser has no Allow sub-agents checkbox.', 'Nothing in the browser can turn sub-agents on. The review says how to do it in the terminal.'],
  ['Search starts with the type Passages.', 'It finds code and text from a question or a name.'],
  ['A file in the project tree opens in view, so you choose the lines before you add it to the context.', 'Today it can add only the first line of the file.'],
  ['The review shows the size limit for evidence. The browser has no control to change it.', 'The browser uses this fixed limit today, and a control would add a setting to a busy column.'],
  ['The middle permission level is called “Edit automatically” in every place. It is not visible in these drawings.', 'Some places call it “Auto” today. The longer name says what the agent will do.'],
];

/** The parts that the VS Code screen shares, so both hosts show the same thing. */
export const parts = { button, primary, select, code, details, form, list, results, found, inContext, scored, recipient, caution, viewTabs, attached, message, send, options, pane, ready, blocked, opened, searched, latest, activity, READ, MESSAGE, FOLDER, PASSAGE };
