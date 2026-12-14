// SPDX-License-Identifier: Apache-2.0
// How each finished project drawing is reached on the built pages, with the
// fictional service replies that the state needs. capture-built.mjs uses it.
import { api, exchange as normal, folders, groups, handbook, ledger } from './projectsToday.mjs';

const namespace = '13'.repeat(16), revision = 24, review = '01'.repeat(16);
const reply = result => ({ envelope: { result } });
// A gateway error without AIRK's own reply, as when the service has stopped.
const unreachable = { status: 503, envelope: { schema: null } };
const refused = code => ({ status: 400, envelope: { ok: false, result: undefined, error: { code, class: 'invalid_input', retryable: false, message: code } } });
const page = items => reply({ status: 'catalog_page', page: { namespace, revision, items, continuation: null } });
// The service reports one index in two replies. Its status covers the published
// index and never its work; its progress has the jobs and whether it is paused.
const status = (row, { published = true, vectors = row.files } = {}) => reply({ status: 'tool_result', result: { isError: false, structuredContent: {
  version: '1.9.1', health: 'unknown', freshness: { state: 'unavailable', live_source_verified: false }, ...(published ? {
    index_state: 'available', files: row.files, chunks: row.files * 12, indexed_vectors: vectors * 12,
    semantic_readiness: { state: vectors === row.files ? 'ready' : 'building', completed_artifacts: vectors, selected_artifacts: row.files },
  } : { index_state: 'unavailable', publication: null, files: null, chunks: null,
    index_error: { code: 'index_status_unavailable', retryable: false } }) } } });
const bindingOf = body => JSON.stringify(body).match(/"project":"([0-9a-f]{64})"/)?.[1];
const progress = (project, running) => reply({ status: 'progress', project, project_paused: false, pending_job: null, queued_jobs: [], observation: {
  job: { id: 'ab'.repeat(32), kind: 'index', state: running ? 'running' : 'succeeded' },
  progress: running ?? { phase: 'finished', captured_files: 0, total_files: 0 } } });
/** One folder while AIRK indexes it. The reviewed setup of a new folder names its own registration. */
const indexing = (row, read, running, binding = row.id.slice(4).repeat(2)) => ({ ...statusOf(row.name, status(row, read)),
  'indexes.progress': body => bindingOf(body) === binding ? progress(binding, running) : undefined });
const rebuild = reply({ status: 'tool_result', result: { isError: true, structuredContent: { error: {
  code: 'vector_engine_reindex_required', action: 'reindex', collection: 'support-handbook', expected_engine: 'candle-cpu', retryable: false, recorded_engine: null,
  indexed_revision: `airk-r1:${'0a'.repeat(16)}:3:${'0b'.repeat(32)}`,
  message: 'This index was built with a previous vector engine. Open Management and reindex it to search again.' } } } });

/** Adds what the built pages read to the replies that today's pages read. */
function service(changes = {}) {
  return call => {
    const { operation, body } = call;
    const changed = changes[operation]?.(body, call);
    if (changed) return changed;
    switch (operation) {
      case 'indexes.status': return status(folders.find(row => JSON.stringify(body).includes(row.id)));
      case 'indexes.progress': return progress(bindingOf(body));
      case 'indexes.watch_state': return reply({ status: 'watch', project: bindingOf(body), observation: { enabled: true } });
      case 'usage.document': return body.usage_document.read.settings?.view === 'vector_status'
        ? reply({ status: 'usage_document', document: { enabled: true, indexed_vectors: 4944, pending_reindex: false } }) : normal(call);
      case 'catalog.policy_status': return reply({ status: 'catalog_policy_status', index_id: api.id, snapshot: { operation_id: null, application: null, policy: {
        roots: [{ id: api.source, canonical_path: api.path }], positive_includes: null,
        denies: [{ rule_id: 'deny_' + '05'.repeat(16), source_root_id: api.source, kind: 'subtree', path: 'vendor' }] } } });
      case 'files.browse': {
        const { path } = body.folder_browse;
        return path ? reply({ status: 'folders', listing: { schema: 1, path, breadcrumb: [{ name: path, path }], truncated: false, marks_complete: true, entries: [] } }) : normal(call);
      }
      case 'catalog.retirement_evidence': return reply({ status: 'catalog_retirement_evidence', evidence: { index: { id: api.id, tombstone: false }, retirement: null } });
      case 'catalog.source_draft': return { envelope: { review, result: { status: 'catalog_source_draft', draft: { preview_digest: 'd4'.repeat(32), preview: { before: [], after: [] },
        request: { expected_catalog_revision: revision, operation: { operation: 'retire_index', index_id: api.id } } } } } };
      case 'catalog.preview': return { envelope: { review, result: { status: 'catalog_preview', preview_digest: 'd4'.repeat(32), preview: { before: [], after: [] } } } };
      default: return normal(call);
    }
  };
}
const listed = (kind, choose) => ({ 'catalog.page': body => body.catalog_page.request.kind === kind ? choose(normal({ operation: 'catalog.page', body }).envelope.result.page.items) : undefined });
const only = names => ({ 'catalog.page': body => {
  const items = normal({ operation: 'catalog.page', body }).envelope.result.page.items;
  const kept = groups.filter(group => names.includes(group.name)).map(group => group.id);
  const { kind } = body.catalog_page.request;
  return kind === 'projects' ? page(items.filter(item => kept.includes(item.value.id))) : kind === 'memberships' ? page(items.filter(item => kept.includes(item.value.project_id))) : undefined;
} });
const nothing = { 'catalog.page': () => page([]) };
const statusOf = (name, answer) => ({ 'indexes.status': body => JSON.stringify(body).includes(folders.find(row => row.name === name).id) ? answer : undefined });

const PROJECTS = 'projects', LIBRARY = 'index-library', DEFAULTS = 'agents#agents?view=workspaces';
const openSettings = ['payments-api', 'Settings'], toAdd = ['Add a folder'];
const filled = [...toAdd, 'Folder to index = ' + ledger.path];
const reviewed = [...filled, 'Review setup'];
const closing = { id: 'prj_' + '09'.repeat(16), name: 'Month-end close' };

/** path, steps, the text that shows the state, and the replies it needs. */
export const built = {
  projects: { path: PROJECTS, ready: '3 of 3 indexes' },
  'no-projects': { path: PROJECTS, ready: 'No projects yet', service: nothing },
  loading: { path: PROJECTS, ready: 'Loading projects', service: { 'catalog.page': () => new Promise(() => undefined) } },
  unreadable: { path: PROJECTS, ready: 'Could not load', service: listed('projects', () => unreachable) },
  'one-project': { path: PROJECTS, ready: '1 of 1 index', service: only(['Storefront']) },
  // A browser draws the open list of a native menu outside the page.
  'several-projects': { path: PROJECTS, ready: '3 of 3 indexes' },
  'partly-ready': { path: PROJECTS, ready: 'still indexing', service: indexing(folders[2], { published: false }, { phase: 'extracting', captured_files: 12, total_files: 96 }) },
  'create-project': { path: PROJECTS, press: ['Create project', 'Project name = Month-end close'], ready: 'Review new project' },
  'empty-project': { path: PROJECTS, ready: 'No indexes yet', service: listed('projects', () => page([{ kind: 'project', value: { ...closing, scope_revision: 1 } }])) },
  'add-index': { path: PROJECTS, press: ['Add index', 'Index to add = ' + ledger.id], ready: 'Payments will be able to search' },
  'remove-index': { path: PROJECTS, press: ['Remove payments-docs…'], ready: 'Type Payments to confirm' },
  'project-settings': { path: PROJECTS, press: ['Project settings'], ready: 'Review deletion' },
  'delete-review': { path: PROJECTS, press: ['Project settings', 'Review deletion'], ready: 'Type Payments to confirm' },
  indexes: { path: LIBRARY, ready: '1,204' },
  'index-needs-repair': { path: LIBRARY, ready: 'Rebuild required', service: statusOf(handbook.name, rebuild) },
  'no-indexes': { path: LIBRARY, ready: 'Add your first folder', service: nothing },
  'indexes-unreadable': { path: LIBRARY, ready: 'Could not load', service: listed('indexes', () => unreachable) },
  'index-not-found': { path: LIBRARY + '#index-library?index=ledger-old', ready: 'No index is named' },
  index: { path: LIBRARY, press: ['payments-api'], ready: 'Searchable in' },
  'index-building': { path: LIBRARY, press: ['payments-api'], ready: 'Building vectors',
    service: indexing(api, { vectors: 120 }, { phase: 'embedding', captured_files: 412, total_files: 412 }) },
  'index-no-project': { path: LIBRARY, press: ['ledger-export'], ready: 'Make this folder searchable' },
  'index-sources': { path: LIBRARY, press: ['payments-api', 'Sources'], ready: 'Remove exclusion' },
  'index-edit-sources': { path: LIBRARY, press: ['payments-api', 'Sources', 'Edit sources', 'Folder name in this index = shared', 'Folder path = C:\\work\\payments\\shared'], ready: 'Remove exclusion' },
  'index-settings': { path: LIBRARY, press: openSettings, ready: 'Meaning-based search' },
  'index-settings-details': { path: LIBRARY, press: [...openSettings, 'Details'], ready: 'Setting to check' },
  'index-retire': { path: LIBRARY, press: [...openSettings, 'Advanced'], ready: 'Check what will change' },
  'index-retire-review': { path: LIBRARY, press: [...openSettings, 'Advanced', 'Check what will change', 'Review retirement'], ready: 'Type payments-api to confirm' },
  'add-folder': { path: LIBRARY, press: toAdd, ready: 'Folder to index' },
  'add-folder-filled': { path: LIBRARY, press: filled, ready: 'Review setup' },
  'add-folder-advanced': { path: LIBRARY, press: [...filled, 'Advanced', 'Add another source folder', 'Path = C:\\work\\ledger-shared', 'Go', 'Use this folder'], ready: 'ledger-shared' },
  'add-folder-refused-storage': { path: LIBRARY, press: [...filled, 'Advanced', 'Index storage folder = ' + ledger.path + '\\index', 'Review setup'], ready: 'overlap',
    service: { 'catalog.index_setup_draft': () => refused('index_setup_paths_overlap') } },
  'add-folder-review': { path: LIBRARY, press: reviewed, ready: 'Review ledger-export' },
  'folder-added': { path: LIBRARY, press: [...reviewed, 'Add folder'], ready: '12 of 38 files', service: {
    ...indexing(ledger, { published: false }, { phase: 'extracting', captured_files: 12, total_files: 38 }, 'c7'.repeat(32)),
    'catalog.page': body => {
      const { kind, index_id } = body.catalog_page.request;
      if (kind === 'memberships' && index_id === ledger.id) return page([{ kind: 'membership', value: { project_id: closing.id, index_id, revision: 1 } }]);
      return kind === 'projects' ? page([{ kind: 'project', value: { ...closing, name: ledger.name } }]) : undefined;
    } } },
  'folder-refused': { path: LIBRARY, press: reviewed, ready: 'could not be read', service: { 'catalog.index_setup_draft': () => refused('folder_not_readable') } },
  'folder-unknown': { path: LIBRARY, press: [...reviewed, 'Add folder'], ready: 'could not be confirmed', service: { 'catalog.index_setup_apply': () => unreachable } },
  'folder-defaults': { path: DEFAULTS, ready: 'To continue' },
  'folder-defaults-edit': { path: DEFAULTS, press: ['Edit C:\\work\\payments'], ready: 'Change a default' },
  'folder-defaults-path': { path: DEFAULTS, press: ['Folder path = payments'], ready: 'Enter a full folder path' },
};
for (const state of Object.values(built)) state.exchange = service(state.service);
