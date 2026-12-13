// SPDX-License-Identifier: Apache-2.0
// Fictional folders and projects, and the service replies that let today's
// browser pages show them beside the finished drawings.
const WORK = 'C:\\work\\';
export const STORAGE = 'D:\\AIRK\\indexes\\';
const names = [['payments-api', 'payments\\api', 412], ['payments-web', 'payments\\web', 268], ['payments-docs', 'payments\\docs', 96],
  ['storefront', 'storefront', 1204], ['support-handbook', 'support\\handbook', 57], ['ledger-export', 'ledger-export', 38]];
const id = (kind, at) => kind + '_' + String(at + 1).padStart(2, '0').repeat(16);
export const folders = names.map(([name, path, files], at) => ({ id: id('idx', at), source: id('src', at), name, path: WORK + path, files }));
export const [api, web, docs, storefront, handbook, ledger] = folders;
export const groups = [['Payments', [api, web, docs]], ['Storefront', [storefront]], ['Support handbook', [handbook]]]
  .map(([name, members], at) => ({ id: id('prj', at), name, members }));

const namespace = '13'.repeat(16), revision = 24, review = '01'.repeat(16);
const indexItem = row => ({ kind: 'index', value: { id: row.id, name: row.name, tombstone: false, source_import: 'complete', definition_revision: 1,
  backing: { root: row.path, data_root: STORAGE + row.name, collection: row.name, binding: row.id.slice(4).repeat(2) } } });
const projectItem = row => ({ kind: 'project', value: { id: row.id, name: row.name, definition_revision: 1, scope_revision: 1, defaults_revision: 1 } });
const members = groups.flatMap(group => group.members.map(row => ({ kind: 'membership', value: { project_id: group.id, index_id: row.id, revision: 1,
  scope: [{ source_root_id: row.source, kind: 'subtree', path: '' }] } })));

function items({ kind, index_id, project_id }) {
  switch (kind) {
    case 'indexes': return folders.map(indexItem);
    case 'projects': return groups.map(projectItem);
    case 'memberships': return members.filter(({ value }) => (!index_id || value.index_id === index_id) && (!project_id || value.project_id === project_id));
    case 'sources': return folders.filter(row => row.id === index_id).map(row =>
      ({ kind: 'source', value: { id: row.source, index_id, canonical_path: row.path, enabled: true, owner: true, aliases: [] } }));
    default: return [];
  }
}

const setup = selection => ({ schema: 1, storage_action: 'create_missing_leaf', review_digest: 'b3'.repeat(32), request: {
  caller: '42'.repeat(16), key: { namespace, epoch: 1, nonce: review }, expected_catalog_revision: selection.expected_catalog_revision,
  name: selection.name, setup_watch: selection.setup_watch,
  registration: { root: selection.primary_root, data_root: selection.data_root, collection: selection.collection, binding: 'c7'.repeat(32) },
  sources: [{ canonical_path: selection.primary_root, aliases: [], owner: true }] } });

/** One reply of the service, or nothing to use the shared fixture's own. */
export function exchange({ operation, body }) {
  const result = value => ({ envelope: { result: value } });
  switch (operation) {
    case 'catalog.page':
      return result({ status: 'catalog_page', page: { namespace, revision, items: items(body.catalog_page.request), continuation: null } });
    case 'catalog.detail': {
      const wanted = body.catalog_detail.entity.id;
      const index = folders.find(row => row.id === wanted), group = groups.find(row => row.id === wanted);
      return result({ detail: { namespace, revision, item: index ? indexItem(index) : group ? projectItem(group) : null } });
    }
    case 'indexes.status': {
      const row = folders.find(item => JSON.stringify(body).includes(item.id));
      return result({ status: 'tool_result', result: { isError: false, structuredContent: { index_state: 'available', files: row.files,
        indexed_vectors: row.files * 12, semantic_readiness: { state: 'ready', completed_artifacts: row.files, selected_artifacts: row.files },
        freshness: { state: 'idle' } } } });
    }
    case 'files.browse':
      return result({ status: 'folders', listing: { schema: 1, breadcrumb: [], truncated: false, marks_complete: true,
        entries: [{ name: 'indexes', path: STORAGE.slice(0, -1), kind: 'folder', start: 'airk_location', airk_location: 'data' }] } });
    case 'catalog.index_setup_draft':
      return { envelope: { review, result: { status: 'catalog_index_setup_draft', draft: setup(body.catalog_index_setup_draft.selection) } } };
    case 'catalog.index_setup_apply':
      return { envelope: { request: { nonce: review, state: 'completed' }, result: { status: 'catalog_index_setup_applied', receipt: {
        schema: 1, operation_id: review, request: body.method.catalog_index_setup_apply.draft.request, request_digest: '9b'.repeat(32),
        index_id: ledger.id, source_ids: [ledger.source], stage: 'ready', catalog_revision: revision + 1, source_revision: 1, preparation: null, completion: null } } } };
    case 'scope.defaults':
      return result({ status: 'workspace_scope_defaults', entries: [{ folder: WORK + 'payments', index_ids: [], index_set_ids: [groups[0].id], applied_unix_ms: Date.UTC(2026, 11, 1) }] });
    default: return undefined;
  }
}

/** Where each of today's pages is, what to press, and the text that shows it is ready. */
export const today = {
  projects: { path: 'index-library', press: ['Index sets', 'Payments > Open'], ready: 'Member indexes' },
  indexes: { path: 'index-library', ready: 'support-handbook' },
  index: { path: 'index-library', press: ['payments-api'], ready: 'so it is readable' },
  orphan: { path: 'index-library', press: ['ledger-export'], ready: 'Make readable' },
  add: { path: 'index-library', press: ['Add a folder'], ready: 'Folder to index' },
  added: { path: 'index-library', press: ['Add a folder', 'Folder to index = ' + ledger.path, 'Review setup', 'Add folder'], ready: 'Follow indexing' },
  defaults: { path: 'agents#agents?view=workspaces', ready: 'Saved folder defaults' },
};
