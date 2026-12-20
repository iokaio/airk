// SPDX-License-Identifier: Apache-2.0
// Synthetic Admin bindings over independently authored Workbench role fixtures.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

const fixture = new URL('../../../../fixtures/workbench-v2/', import.meta.url);
const bytes = path => readFileSync(new URL(path, fixture));
const lines = path => bytes(path).toString().split(/\r?\n/);
export const workspace = 'C:\\workbench-fixture';
export const query = 'settlement date';
export const namespace = '13'.repeat(16);
export const scopeIdentity = 'ab'.repeat(32);
export const project = 'prj_' + '10'.repeat(16);
export const revision = 7;
export const exporterText = lines('workspace/exporter/src/csv.rs').slice(87, 89).join('\n');
export const exporterLine = lines('workspace/exporter/src/csv.rs').findIndex(line => line.includes('fn write_payout_row')) + 1;
export const importerLine = lines('workspace/importer/tests/payout.rs').findIndex(line => line.includes('fn reads_v1_payout')) + 1;
export const settlement = lines('workspace/payments/payments-spec.md').find(line => line.startsWith('Settlement date:'));
export const indexes = ['exporter', 'importer', 'payments'].map((collection, i) => {
  const incarnation = String(i + 1).padStart(2, '0').repeat(16), revision = String(i + 1).padStart(2, '0').repeat(32);
  return {
    id: 'idx_' + incarnation, rootId: 'src_' + String(i + 4).padStart(2, '0').repeat(16),
    root: workspace + '\\' + collection, name: ['Exporter', 'Importer', 'Payments'][i], collection,
    publication: { collection, generation: i + 1, incarnation, revision,
      token: ['airk-r1', incarnation, i + 1, revision].join(':') },
  };
});
export const worksheet = {
  kind: 'table_cell', name: 'D18 Settlement date: ' + settlement,
  citation: {
    path: 'Payments.xlsx', start_line: 2, end_line: 2,
    content_hash: createHash('sha256').update(bytes('workspace/payments/Payments.xlsx')).digest('hex'),
    location: { WorksheetRow: { sheet: 'Payouts', row: 18 } },
  },
  document: { table: { sheet: 'Payouts', row: 18, cells: [{ address: 'D18', value: settlement }] } },
};

const observation = index => ({ selection: { owner: 'admin', scope_identity: scopeIdentity, catalog_revision: revision },
  members: [{ index_id: index.id }] });
const origin = (index, position, path) => ({ index_id: index.id, project_ids: [project],
  source_root_id: index.rootId, source_relative_path: path, publication_ref: { member: position } });

export function packet(tool, accepted = indexes.slice(0, 2), options = {}) {
  const anchorPaths = ['src/csv.rs', 'tests/payout.rs'];
  const members = accepted.map((index, i) => {
    let data = { scope_observation: observation(index) };
    if (tool === 'find_code') {
      data = { ...data, schema: 'airk.agent.find/1', outcome: 'found',
        results: i >= 2 ? [] : [{ path: anchorPaths[i], line: [exporterLine, importerLine][i],
          name: ['write_payout_row', 'reads_v1_payout'][i], role: ['production', 'test'][i],
          signature: i === 0 ? '<img src=x onerror="window.workbenchInjection=true">' : undefined,
          ...(i === 0 ? { first_uses: ['src/csv.rs:88'], tests: ['checks/test_csv_export.py'] } : {}),
        }] };
    } else if (tool === 'document_facts') {
      data.facts = index.collection === 'payments' ? [worksheet] : [];
      data.truncated = false;
    } else {
      const path = options.path ?? anchorPaths[0], start = options.start_line ?? 88, end = options.end_line ?? 89;
      data.read = { status: 'content', requested_path: path, resolved_path: path, publication: index.publication };
      data.hits = [{ text: index.collection === 'payments' ? settlement : exporterText, truncated: false,
        citation: { path, start_line: start, end_line: end,
          content_hash: index.collection === 'payments' ? worksheet.citation.content_hash : '56'.repeat(32) } }];
    }
    return { index_id: index.id, outcome: 'complete', is_error: false, result: { structuredContent: data } };
  });
  const result = {
    schema: 'airk.combined-read/1',
    selection: { selection: observation(accepted[0]).selection, index_ids: accepted.map(index => index.id), project_ids: [project] },
    publication_vector: { authority: 'cd'.repeat(32), members: accepted.map(index => ({ index_id: index.id, publication: index.publication })) },
    members, partial: false, truncated: false, ranking: [],
  };
  if (tool === 'find_code') {
    result.agent_evidence = {
      schema: 'airk.combined.agent-evidence/1', operation: 'find_code', continuation: { state: 'complete' },
      effective_budget: { limit: 32, max_bytes: 65536 },
      members: accepted.map((index, i) => {
        const base = '/members/' + i + '/result/structuredContent/results/0';
        const line = [exporterLine, importerLine][i], bounds = { start: line, end: i === 0 ? 89 : line };
        const locations = i >= 2 ? [] : [
          { result_pointer: base, origin: origin(index, i, anchorPaths[i]), indexed_range: bounds, live_range: bounds, source_state: 'current' },
          ...(i === 0 ? [
            { result_pointer: base + '/first_uses/0', origin: origin(index, i, anchorPaths[i]), indexed_range: { start: 88, end: 88 }, source_state: 'indexed_only' },
            { result_pointer: base + '/tests/0', origin: origin(index, i, 'checks/test_csv_export.py'), indexed_range: { start: 1, end: 1 }, source_state: 'indexed_only' },
          ] : []),
        ];
        return { index_id: index.id, admitted_source_root_ids: [index.rootId], coverage: 'complete', reasons: [], locations };
      }),
    };
  }
  if (tool === 'document_facts' && accepted.includes(indexes[2])) {
    result.ranking = [{ index_id: indexes[2].id, result_pointer: '/members/2/result/structuredContent/facts/0',
      origin: origin(indexes[2], 2, 'Payments.xlsx') }];
  }
  return structuredClone(result);
}

const item = (kind, value) => ({ kind, value });
export function describe(accepted = indexes.slice(0, 2), changes = {}) {
  return { state: 'catalogued', project_id: project, name: 'Developer fixtures', namespace,
    catalog_revision: revision, members_truncated: false, members: accepted.map(index => ({
      index_id: index.id, name: index.name, state: 'catalogued',
      roots: [{ id: index.rootId, path: index.root, state: 'present' }],
    })), ...changes };
}
export function respond(operation, request, indexed = false) {
  const accepted = indexed ? indexes : indexes.slice(0, 2);
  if (operation === 'project.describe') return describe(accepted);
  if (operation === 'catalog.detail') {
    const { kind, id } = request.catalog_detail.entity, source = kind === 'source' && accepted.find(index => index.rootId === id);
    if (source) return { detail: { namespace, revision, item: item('source', { id, index_id: source.id,
      canonical_path: source.root, enabled: true, owner: true, aliases: [] }) } };
    const index = accepted.find(index => index.id === id);
    return { detail: { namespace, revision, item: index ? item('index', { id: index.id, name: index.name,
      tombstone: false, source_import: 'complete', backing: { root: index.root, collection: index.collection } }) : null } };
  }
  if (operation === 'catalog.page') {
    const { kind, index_id } = request.catalog_page.request;
    const pages = {
      indexes: accepted.map(index => item('index', { id: index.id, name: index.name, tombstone: false,
        source_import: 'complete', backing: { root: index.root, collection: index.collection } })),
      projects: [item('project', { id: project, name: 'Developer fixtures' })],
      memberships: accepted.map(index => item('membership', { project_id: project, index_id: index.id,
        rules: [{ at: { index_id: index.id, source_root_id: index.rootId, path: '' }, mode: 'subtree' }] })),
      sources: accepted.filter(index => index.id === index_id).map(index => item('source', {
        id: index.rootId, index_id, canonical_path: index.root, enabled: true, owner: true, aliases: [],
      })),
    };
    return { status: 'catalog_page', page: { namespace, revision, items: pages[kind] ?? [], continuation: null } };
  }
  if (operation === 'files.browse') {
    const { path } = request.folder_browse;
    const root = { name: 'Fixture workspace', path: workspace, kind: 'folder', start: 'home' };
    const entries = path ? [
      ...indexes.map(index => ({ name: index.collection, path: index.root, kind: 'folder' })),
      { name: 'escape', path: workspace + '\\..\\private', kind: 'folder' },
      { name: 'foreign', path: 'C:\\foreign', kind: 'folder' },
      { name: 'link', path: workspace + '\\link', kind: 'link' },
    ] : [root];
    return { listing: { schema: 1, path, breadcrumb: path ? [root] : [], entries, truncated: false, marks_complete: true } };
  }
  if (operation === 'search.call') {
    const { tool, arguments: args } = (request.method ?? request).tools_call;
    if(tool==='airk_query_scope' && args.view==='indexes' && args.include_watch===true) {
      const ids=request.selection.index_ids;
      const body={schema:'airk.query-scope/1',view:'indexes',catalog_revision:request.selection.expected_catalog_revision,
        scope_identity:'cd'.repeat(32),selection:{selection:{owner:'admin',scope_identity:scopeIdentity,catalog_revision:request.selection.expected_catalog_revision},
          project_ids:[project],index_ids:ids,identity:'73'.repeat(32),member_availability:'report'},
        items:accepted.filter(index=>ids.includes(index.id)).map(index=>({index_id:index.id,watch_state:'not_watching',
          membership:{membership:{project_id:project,index_id:index.id}}})),truncated:false,cursor:null};
      return {status:'tool_result',result:{content:[{type:'text',text:JSON.stringify(body)}],structuredContent:body}};
    }
    const selected = accepted.filter(index => args.index_ids.includes(index.id));
    const body = packet(tool.replace(/^airk_/, ''), selected, args);
    return { status: 'tool_result', result: { content: [{ type: 'text', text: JSON.stringify(body) }], structuredContent: body } };
  }
  return {};
}

/** Passages for the selected indexes, with an origin that the project's grant accepts. */
export function passages(operation, request, includeAll = false) {
  const value = respond(operation, request, includeAll);
  const body = value.result.structuredContent;
  body.ranking = request.selection.index_ids.map((id, position) => {
    const index = indexes.find(row => row.id === id);
    const member = body.members[position].result.structuredContent;
    member.scope_observation.members[0].source_root_ids = [index.rootId];
    member.scope_observation.members[0].memberships = [{ project_id: project }];
    return {
      index_id: id,
      result_pointer: '/members/' + position + '/result/structuredContent/hits/0',
      origin: {
        index_id: id,
        source_root_id: index.rootId,
        project_ids: [project],
        source_relative_path: member.hits[0].citation.path,
        publication_ref: { member: position },
      },
    };
  });
  value.result.content = [{ type: 'text', text: JSON.stringify(body) }];
  return value;
}
