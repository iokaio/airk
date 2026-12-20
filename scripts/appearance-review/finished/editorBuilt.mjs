// SPDX-License-Identifier: Apache-2.0
// Drive the editor's indexed reads, scope controls and setup states.
import { ownerChannel, readReply, refused, toolResult } from '../../../packages/vscode/src/test/editorFixture.mjs';
import { CONTEXT_COUNT, IN_ROW, ROW, SEARCH_BOX, WORK_BUTTON, WORK_SAYS, searchFor } from '../../../packages/vscode/src/test/editorPerson.mjs';
import { query } from '../../../packages/ui/test/fixtures/workbenchSearch.mjs';

const never = () => new Promise(() => undefined);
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
export const built = {
  results: { steps: withSearch, ready: WORK_SAYS('In context') },
  'before-search': { ready: 'Boolean(' + SEARCH_BOX + ')' },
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
};

export const helperOf = () => ownerChannel({ clients: [] });
