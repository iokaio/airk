// SPDX-License-Identifier: Apache-2.0
// How each finished VS Code drawing is reached on the built Workbench page, with
// the fictional AIRK replies, agent helper and setup step that the state needs.
// capture-built.mjs runs each one in its own private window of the real extension.
import { codex, codexSignedOut, ownerChannel, permissionId, readReply, refused, toolResult, trailEvent, trailPage }
  from '../../../packages/vscode/src/test/editorFixture.mjs';
import { ACTIVITY, ASK, CONTEXT_COUNT, IN_ROW, LATEST, MESSAGE_BOX, PANE_BUTTON, PANE_SAYS, REPLY, ROW, SEARCH_BOX, WORK_BUTTON, WORK_SAYS, searchFor }
  from '../../../packages/vscode/src/test/editorPerson.mjs';
import { indexes, project, query } from '../../../packages/ui/test/fixtures/workbenchSearch.mjs';

const MESSAGE = 'Where is the retry limit set, and what reads it?';
const never = () => new Promise(() => undefined);
const [exporter] = indexes;
const sessionId = 'ses_' + '11'.repeat(16);

const searched = async user => { await searchFor(user, query); await user.see(ROW('Exporter')); };
const add = async (user, match = 'Exporter', count = 1) => { await user.press(IN_ROW(match, '+ Add to context')); await user.see(CONTEXT_COUNT(count)); };
const withSearch = async ({ user }) => { await searched(user); await add(user); };
/** The fixture's own reply to a read, changed by `change`. */
const changed = (tool, change) => (name, args) => {
  if (name !== tool) return undefined;
  const body = readReply(name, args).structuredContent;
  change(body);
  return toolResult(body);
};
const readyChat = user => user.see(`(${PANE_SAYS('Type a message.')} || ${PANE_SAYS('Preview')}) && !${PANE_SAYS('Checking agents…')}`);
const typed = async user => { await readyChat(user); await user.type(MESSAGE_BOX, MESSAGE); };
const previewed = async user => { await typed(user); await user.press(PANE_BUTTON('Preview outgoing turn')); await user.see(`${PANE_BUTTON('Send')}?.disabled === false`); };
const sent = async user => { await previewed(user); await user.press(PANE_BUTTON('Send')); };
const collapse = `[...document.querySelectorAll('[aria-label="Agent conversation"] button')].find(node => node.textContent.trim().endsWith('Collapse'))`;
const showAll = `[...document.querySelectorAll('[aria-label="Agent conversation"] button')].find(node => node.textContent.trim().startsWith('Show all'))`;
const permission = { kind: 'permission_request', permission_id: permissionId, action: 'Run cargo test', target_path: 'src/retry.rs', outside_write_root: false,
  options: [{ choice_id: 'allow', label: 'Allow once' }, { choice_id: 'deny', label: 'Deny' }] };
const finish = owner => owner.pushEvent({ kind: 'turn', turn: { ...owner.turn(), phase: 'terminal', terminal_kind: 'completed', stop_status: 'not_requested' } });
const recorded = () => {
  const owner = ownerChannel({ clients: [codex] });
  owner.state.recordingAddress = { index_id: exporter.id, session_id: sessionId };
  return owner;
};
/** The recorded events of the turn: a file read, then a command or a read that AIRK refused. */
const trail = refusedRead => owner => async (tool, args) => {
  if (tool !== 'trail_query') return undefined;
  const turnId = owner.state.clickId, event = (id, body) => trailEvent({ id, indexId: exporter.id, sessionId, turnId, event: body });
  return trailPage({ indexId: exporter.id, sessionId, events: [
    event('ev-1', { kind: 'file_action', action: 'read', source: { index_id: exporter.id, source_root_id: exporter.rootId,
      project_ids: [project], source_relative_path: 'src/retry.rs', publication: exporter.publication } }),
    event('ev-2', refusedRead ? { kind: 'mcp_read', tool: 'airk_read_file', citations: [], outcome: { kind: 'refused' } }
      : { kind: 'command_exit', termination: { kind: 'exit', code: 0 } }),
  ] });
};

/**
 * Each drawing by name: `steps` that a person takes, `ready` for what shows the state, and the window's
 * `owner` (agent helper), `answer` (AIRK replies), `trail`, `folders` and `setupStep` when the state needs them.
 */
export const built = {
  results: { steps: withSearch, ready: WORK_SAYS('In context') },
  'before-search': { ready: `!!${SEARCH_BOX} && ${PANE_SAYS('Type a message.')}` },
  searching: { answer: tool => tool === 'airk_search' ? never() : undefined,
    steps: async ({ user }) => { await user.type(SEARCH_BOX, query); await user.key('Enter'); }, ready: WORK_SAYS('Searching') },
  'passage-open': { steps: async context => { await withSearch(context); await context.user.press(`${ROW(0)}.querySelector('.wk-result-title')`); },
    ready: `!!${IN_ROW(0, 'Pin to brief')}` },
  'file-elsewhere': { folders: ['C:\\other-window-folder'],
    steps: async context => { await withSearch(context); await context.user.press(`${ROW(2)}.querySelector('.wk-result-title')`); },
    ready: WORK_SAYS('This folder is not open in this VS Code window.') },
  'passage-failed': { answer: (tool, args) => tool === 'airk_read_file' && args.start_line ? refused('source_unavailable', 'The indexed text for this result is unavailable.') : undefined,
    steps: async ({ user }) => { await searched(user); await user.press(`${ROW(1)}.querySelector('.wk-result-title')`); }, ready: WORK_SAYS('Could not open this passage.') },
  added: { steps: withSearch, ready: WORK_SAYS('In context') },
  'add-failed': { answer: tool => tool === 'airk_read_file' ? refused('source_unavailable', 'The indexed text for this result is unavailable. Search again to find the current one.') : undefined,
    steps: async ({ user }) => { await searched(user); await user.press(IN_ROW(1, '+ Add to context')); }, ready: WORK_SAYS('Could not add this passage.') },
  shortened: { answer: changed('airk_read_file', body => { for (const member of body.members) for (const hit of member.result.structuredContent.hits ?? []) hit.truncated = true; }),
    steps: withSearch, ready: WORK_SAYS('Truncated to') },
  partial: { answer: changed('airk_search', body => {
      body.partial = true;
      body.members[2] = { ...body.members[2], outcome: 'unavailable', is_error: false, result: {} };
      body.publication_vector.members[2] = { index_id: body.members[2].index_id, state: 'unpublished' };
      body.ranking = body.ranking.slice(0, 2);
    }), steps: async ({ user }) => { await searched(user); }, ready: WORK_SAYS('of 3 indexes') },
  'no-results': { answer: changed('airk_search', body => { for (const member of body.members) member.result.structuredContent.hits = []; body.ranking = []; }),
    steps: async ({ user }) => { await searchFor(user, query); }, ready: WORK_SAYS('No') },
  'search-failed': { answer: tool => tool === 'airk_search' ? refused('search_busy', 'AIRK is busy with other searches.') : undefined,
    steps: async ({ user }) => { await searchFor(user, query); }, ready: WORK_SAYS('Search failed') },
  'more-results': { answer: changed('airk_search', body => { body.truncated = true; body.cursor = 'page-2'; }),
    steps: async ({ user }) => { await searched(user); }, ready: `!!${WORK_BUTTON('Load more results')}` },
  scored: { answer: (tool, args) => {
      if (tool !== 'airk_search') return undefined;
      const reply = readReply(tool, args), count = reply.structuredContent.ranking.length;
      return { ...reply, _meta: { 'airk.workbench.search-scoring/1': { state: 'scored', scope: reply.structuredContent.selection.selection, availability: 'verified',
        profile_sha256: '09'.repeat(32), ordinary_count: count, eligible_count: count,
        scored: Array.from({ length: count }, (_, at) => ({ ordinary_rank: at + 1, score: 0.95 - at / 20 })) } } };
    }, steps: async ({ user }) => { await searched(user); }, ready: WORK_SAYS('Locally scored') },
  // Details is open in the drawing, to show what it holds.
  'cut-short': { answer: changed('airk_search', body => { body.truncated = true; body.continuation_unavailable = 'combined_cursor_unavailable'; delete body.cursor; }),
    steps: async ({ user }) => { await searched(user); await user.press(`document.querySelector('main .wk-work details > summary')`); },
    ready: `${WORK_SAYS('cut short')} && document.querySelector('main .wk-work details')?.open === true` },
  'browse-files': { steps: async ({ user }) => { await user.press(`document.querySelector('aside [data-help-action=browse-files]')`); },
    ready: `!!document.querySelector('aside [aria-label="Project files"]')` },
  // A headless browser cannot draw the open list of a menu, so the capture shows the menu chosen.
  'choose-project': { steps: async context => { await withSearch(context); await context.user.press(`document.querySelector('.project-pick select')`); },
    ready: 'document.activeElement?.matches(".project-pick select")' },
  connecting: { setupStep: { id: 'connecting' }, ready: WORK_SAYS('Connecting to the Workbench…') },
  unindexed: { setupStep: { id: 'index', folder: 'payments' }, ready: WORK_SAYS('Add a folder to search') },
  indexing: { setupStep: { id: 'indexing', folder: 'payments', done: 312, total: 1040 }, ready: WORK_SAYS('Indexing is still running') },
  'no-scope': { setupStep: { id: 'folders', folder: 'payments' }, ready: WORK_SAYS('this window does not search it yet') },
  untrusted: { setupStep: { id: 'trust' }, ready: WORK_SAYS('Trust this workspace first') },
  'native-off': { setupStep: { id: 'native' }, ready: WORK_SAYS('Turn on native execution') },
  'not-installed': { setupStep: { id: 'install' }, ready: WORK_SAYS('Install AIRK Service') },
  stopped: { setupStep: { id: 'start' }, ready: WORK_SAYS('Start AIRK Service') },
  'no-agent': { owner: () => ownerChannel({ clients: [] }), steps: withSearch, ready: PANE_SAYS('No supported agents were found') },
  'not-signed-in': { owner: () => ownerChannel({ clients: [codexSignedOut] }), steps: withSearch, ready: PANE_SAYS('codex login') },
  'no-folder': { folders: [], steps: async ({ user }) => { await readyChat(user); }, ready: PANE_SAYS('Open a local workspace folder') },
  preparing: { owner: () => ownerChannel({ clients: [codex], override: method => method === 'prepare_turn' ? never() : undefined }),
    steps: async context => { await withSearch(context); await typed(context.user); await context.user.press(PANE_BUTTON('Preview outgoing turn')); },
    ready: `!!${PANE_BUTTON('Preparing preview…')}` },
  review: { steps: async context => { await withSearch(context); await previewed(context.user); }, ready: '!!document.querySelector(\'main section[aria-label="Outgoing message"]\')' },
  'review-changed': { steps: async context => {
      const { user } = context;
      await withSearch(context);
      await user.press(IN_ROW(1, '+ Add to context')); await user.press(IN_ROW(1, '✓ In context · Remove'));
      await previewed(user);
      // The draft changes while its review is on view, and the message can then be edited beside it.
      await user.press(WORK_BUTTON('Restore'));
      await user.type(MESSAGE_BOX, MESSAGE + ' Also name the tests.');
    },
    ready: `${WORK_SAYS('The draft changed after this preview.')} && ${PANE_SAYS('The draft changed. Preview it again before sending.')}` },
  running: { steps: async context => { await withSearch(context); await sent(context.user); context.owner.pushEvent({ kind: 'output', text: 'Reading src/config/retry.ts…' }); },
    ready: `!!${PANE_BUTTON('Stop')} && ${REPLY}?.innerText.includes('Reading')` },
  permission: { steps: async context => { await withSearch(context); await sent(context.user); context.owner.pushEvent(permission); }, ready: `!!${ASK}` },
  finished: { owner: recorded, trail: trail(false),
    steps: async context => {
      await withSearch(context); await sent(context.user);
      context.owner.pushEvent({ kind: 'output', text: 'The limit is RETRY_LIMIT in src/config/retry.ts, line 13.' });
      finish(context.owner);
    }, ready: PANE_SAYS('Completed') },
  collapsed: { steps: async context => { await withSearch(context); await context.user.press(collapse); }, ready: '!!document.querySelector(".chat-closed button")' },
  'tool-activity': { owner: recorded, trail: trail(false),
    steps: async context => {
      await withSearch(context); await sent(context.user);
      context.owner.pushEvent({ kind: 'output', text: 'Checking tests now.' });
      await context.user.see(`${LATEST}?.innerText.includes('Show all')`);
      await context.user.press(showAll);
    }, ready: `!!${ACTIVITY}` },
  'refused-event': { owner: recorded, trail: trail(true),
    steps: async context => { await withSearch(context); await sent(context.user); context.owner.pushEvent({ kind: 'output', text: 'Checking tests now.' }); },
    ready: `${LATEST}?.innerText.includes('refused')` },
};

/** The agent helper of a state; Codex is ready unless the drawing says otherwise. */
export const helperOf = state => state.owner?.() ?? ownerChannel({ clients: [codex] });
