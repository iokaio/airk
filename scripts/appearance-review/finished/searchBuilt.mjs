// SPDX-License-Identifier: Apache-2.0
// How each finished Search and conversation drawing is reached on the built
// page, with the fictional service replies that the state needs.
// capture-built.mjs uses it.
import { scopeIdentity } from '../../../packages/ui/test/fixtures/workbenchSearch.mjs';
import { api, docs, exchange as manage, folders, groups } from './projectsToday.mjs';
import { parts } from './search.mjs';
import { passages, project, query } from './searchToday.mjs';

const { PASSAGE, FOLDER } = parts;
const reply = result => ({ envelope: { result } });
const tool = (data, failed = false) => reply({ status: 'tool_result', result: { isError: failed, structuredContent: data, content: [{ type: 'text', text: JSON.stringify(data) }] } });
const never = () => new Promise(() => undefined);
const unreachable = { status: 503, envelope: { schema: null } };
const hash = '56'.repeat(32);
const selection = { owner: 'admin', scope_identity: scopeIdentity, catalog_revision: 24 };
/** The versions that the drawings name. */
const publicationOf = row => {
  const generation = { 'payments-api': 12, 'payments-web': 9 }[row.name] ?? 4, incarnation = row.id.slice(4), revision = incarnation.slice(0, 2).repeat(32);
  return { collection: row.name, generation, incarnation, revision, token: ['airk-r1', incarnation, generation, revision].join(':') };
};

/** One combined reply. `data` gives each folder's own body, and `ranked` the rows in order as [folder, pointer, path]. */
function combined(body, data, ranked = [], changes = {}) {
  const rows = body.selection.index_ids.map(id => folders.find(row => row.id === id));
  return tool({ schema: 'airk.combined-read/1', partial: false, truncated: false,
    selection: { selection, index_ids: rows.map(row => row.id), project_ids: [project.id] },
    publication_vector: { authority: 'cd'.repeat(32), members: rows.map(row => data(row) ? { index_id: row.id, publication: publicationOf(row) } : { index_id: row.id, state: 'unpublished' }) },
    members: rows.map(row => data(row) ? { index_id: row.id, outcome: 'complete', is_error: false, result: { content: [], structuredContent: {
      scope_observation: { selection, members: [{ index_id: row.id, source_root_ids: [row.source], memberships: [{ project_id: project.id }] }] }, ...data(row) } } }
      : { index_id: row.id, outcome: 'unavailable', is_error: false, result: {} }),
    ranking: ranked.map(([row, pointer, path]) => ({ index_id: row.id, result_pointer: `/members/${rows.indexOf(row)}/result/structuredContent${pointer}`,
      origin: { index_id: row.id, project_ids: [project.id], source_root_id: row.source, source_relative_path: path, publication_ref: { member: rows.indexOf(row) } } })),
    ...changes });
}
const cited = item => ({ path: item.path, start_line: item.start, end_line: item.end, content_hash: hash });

function search(body, { without, found = passages, change = {} } = {}) {
  const of = row => found.filter(item => item.folder === row);
  const shown = found.filter(item => item.folder !== without);
  const answer = combined(body, row => row === without ? undefined : { hits: of(row).map(item => ({ text: item.excerpt, truncated: false, citation: cited(item) })) },
    shown.map(item => [item.folder, `/hits/${of(item.folder).indexOf(item)}`, item.path]), without ? { partial: true, ...change } : change);
  return answer;
}
function outline(body, path, partial) {
  const rows = passages.filter(item => item.path === path && body.selection.index_ids[0] === item.folder.id);
  return combined(body, () => ({ facts: rows.map(item => ({ kind: 'definition', name: item.name, citation: cited(item) })) }),
    rows.map((item, at) => [item.folder, `/facts/${at}`, path]), partial ? { partial: true } : {});
}
const file = path => path.endsWith('retry.ts') ? ['// Retries for payments.', '', "import { settings } from './settings';", '', 'export const TIMEOUT = settings.timeout;', '', '', '', '', '', '', ...PASSAGE.split('\n')] : [];

/** Answers for one state. `changes` replaces a tool or an operation. */
function service(changes = {}) {
  return async call => {
    const { operation, body } = call;
    const { tool: name, arguments: args } = body.method?.tools_call ?? {};
    const own = await (changes[name ?? operation])?.(body, call);
    if (own) return own;
    if (operation === 'search.call') switch (name) {
      case 'airk_search': return search(body);
      case 'airk_outline': return outline(body, args.path);
      case 'airk_read_file': {
        const item = passages.find(row => row.path === args.path), start = args.start_line, end = args.end_line;
        const lines = file(args.path).slice(start - 1, end).join('\n');
        return combined(body, () => ({ read: { status: 'content', requested_path: args.path, resolved_path: args.path, publication: publicationOf(item.folder) },
          hits: [{ text: lines || item.excerpt, truncated: false, citation: { ...cited(item), start_line: start, end_line: end } }] }), [[item.folder, '/hits/0', args.path]]);
      }
      case 'airk_list_files': {
        const paths = ['src/config/retry.ts', 'src/payments/retry_policy.ts', 'src/server.ts'];
        return combined(body, () => ({ paths }), paths.map((path, at) => [api, `/paths/${at}`, path]));
      }
      case 'airk_file_info': return combined(body, () => ({ path: args.path, publication: publicationOf(api), content_hash: hash, indexed_lines: file(args.path).length,
        extraction_method: 'utf8', source: { root: api.path, relative_path: args.path } }), [[api, '', args.path]]);
      case 'airk_query_scope': return tool({ schema: 'airk.query-scope/1', view: 'indexes', catalog_revision: 24, scope_identity: 'cd'.repeat(32), truncated: false, cursor: null,
        selection: { selection, project_ids: [project.id], index_ids: body.selection.index_ids, identity: '73'.repeat(32), member_availability: 'report' },
        items: body.selection.index_ids.map(id => ({ index_id: id, watch_state: 'watching', membership: { membership: { project_id: project.id, index_id: id } } })) });
      default: return tool({ error: { code: 'not_available', message: 'This drawing does not use this tool.' } }, true);
    }
    switch (operation) {
      case 'project.describe': return describe(project.members);
      case 'workbench.scope': return reply({ ...body, identity: '78'.repeat(32), selection: { ...selection, catalog_revision: body.expected_catalog_revision } });
      default: return manage(call);
    }
  };
}
const describe = members => reply({ state: members.length ? 'catalogued' : 'unindexed', project_id: project.id, name: project.name, namespace: '13'.repeat(16), catalog_revision: 24,
  members_truncated: false, members: members.map(row => ({ index_id: row.id, name: row.name, state: 'catalogued', roots: [{ id: row.source, path: row.path, state: 'present' }] })) });
const refusedRead = () => tool({ error: { code: 'not_found', message: 'The indexed text is not available.' } }, true);
/** The service answers the first call, and the state needs the next one. */
const onSecond = (first, later) => { let calls = 0; return body => (++calls === 1 ? first(body) : later(body)); };

const RETRY = 'src/config/retry.ts', SUBMIT = 'src/checkout/submit.ts';
const path = project.id + '/workbench/search';
const searched = ['Search this project = ' + query, 'Search'];
const four = passages.filter(item => item.kind === 'TS');
const browse = ['Browse files', 'payments-api', '… src/server.ts'];
const unindexedFolder = { 'files.browse': body => reply({ status: 'folders', listing: body.folder_browse.path
  ? { schema: 1, path: 'C:\\work\\payments', breadcrumb: [], truncated: false, marks_complete: true, entries: [...project.members.map(row => ({ name: row.name, path: row.path, kind: 'folder' })), { name: 'reports', path: FOLDER, kind: 'folder' }] }
  : { schema: 1, path: null, breadcrumb: [], truncated: false, marks_complete: true, entries: [{ name: 'payments', path: 'C:\\work\\payments', kind: 'folder', start: 'home' }] } }) };
const findFolders = ['Browse files', 'Find unindexed folders…', 'Home: payments', 'Use this folder', 'Hide files'];

/** path, steps, the text that shows the state, the replies it needs, and the agent's turn. */
export const built = {
  results: { press: searched, ready: 'RETRY_LIMIT' },
  'before-search': { ready: 'Search' },
  searching: { press: [...searched, 'Search'], ready: 'Searching 3 indexes…', service: { airk_search: onSecond(search, never) } },
  partial: { press: [...searched, ...findFolders], ready: FOLDER, service: { ...unindexedFolder, airk_search: body => search(body, { without: docs, found: four }),
    'indexes.progress': body => reply({ status: 'progress', project: body.progress.project, project_paused: false, pending_job: null, queued_jobs: [],
      observation: { job: { id: 'ab'.repeat(32), kind: 'index', state: 'running' }, progress: { phase: 'extracting', captured_files: 12, total_files: 96 } } }) } },
  'no-results': { press: [...searched, 'Search'], ready: 'No matches', service: { airk_search: onSecond(search, body => search(body, { found: [] })) } },
  'search-failed': { press: [...searched, 'Search'], ready: 'Search failed', service: { airk_search: onSecond(search, () => unreachable) } },
  unindexed: { ready: 'Add a folder to this project first.', service: { 'project.describe': () => describe([]) } },
  'passage-open': { press: [...searched, 'RETRY_LIMIT'], ready: 'Indexed passage' },
  'passage-failed': { press: [...searched, 'shouldRetry'], ready: 'Could not open this passage.', service: { airk_read_file: body => body.method.tools_call.arguments.path.endsWith('retry_policy.ts') ? refusedRead() : undefined } },
  added: { press: [...searched, 'RETRY_LIMIT > + Add to context'], ready: 'In context' },
  'more-results': { press: searched, ready: 'Load more results', service: { airk_search: body => search(body, { change: { cursor: 'next-page' } }) } },
  'cut-short': { press: [...searched, 'Details · 3 indexes · 2 partial source outlines'], ready: 'cut short', service: {
    airk_search: body => search(body, { change: { truncated: true, continuation_unavailable: 'combined_cursor_unavailable' } }),
    airk_outline: body => { const at = body.method.tools_call.arguments.path; return outline(body, at, [SUBMIT, 'guides/retries.md'].includes(at)); } } },
  'browse-files': { press: [...searched, ...browse], ready: 'retry_policy.ts' },
};
/** States that no drawing shows, for the coordinator's approval. */
export const undrawn = {
  'file-open': { press: [...searched, ...browse, RETRY], ready: '18 lines' },
  'unindexed-folders': { press: [...searched, ...findFolders], ready: FOLDER, service: unindexedFolder },
  'switch-project': { press: [...searched, 'Project = ' + groups[1].id], ready: 'belong to Payments' },
};
for (const state of [...Object.values(built), ...Object.values(undrawn)]) Object.assign(state, { path, exchange: service(state.service) });
