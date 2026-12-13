// SPDX-License-Identifier: Apache-2.0
// A fictional search and agent, and the service replies that let today's
// browser Search show them beside the finished drawings.
import { api, docs, exchange as manage, groups, web } from './projectsToday.mjs';

export const query = 'retry limit';
export const [project] = groups;
const passage = (folder, name, path, start, end, kind, excerpt, role = 'production') => ({ folder, name, path, start, end, kind, excerpt, role });
export const passages = [
  passage(api, 'RETRY_LIMIT', 'src/config/retry.ts', 12, 18, 'TS', 'export const RETRY_LIMIT = 3;'),
  passage(api, 'shouldRetry', 'src/payments/retry_policy.ts', 21, 29, 'TS', 'return attempt < RETRY_LIMIT && isTemporary(error);'),
  passage(web, 'submitPayment', 'src/checkout/submit.ts', 40, 52, 'TS', 'if (attempt >= RETRY_LIMIT) return showPaymentFailed(order);'),
  passage(docs, 'Retries', 'guides/retries.md', 8, 14, 'MD', 'A payment is tried three times before the customer is told.'),
  passage(web, 'stops after the retry limit', 'tests/submit.test.ts', 63, 78, 'TS', "expect(await submitPayment(order)).toBe('failed');", 'test'),
];
export const base = '/admin/spaces/';

const selection = { owner: 'admin', scope_identity: 'ab'.repeat(32), catalog_revision: 24 };
const publications = project.members.map((row, at) => {
  const incarnation = row.id.slice(4), revision = String(at + 1).padStart(2, '0').repeat(32);
  return { collection: row.name, generation: at + 1, incarnation, revision, token: ['airk-r1', incarnation, at + 1, revision].join(':') };
});
const published = at => ({ index_id: project.members[at].id, publication: publications[at] });

export function codeSearch(failed) {
  const rows = project.members.map(row => failed === row ? [] : passages.filter(item => item.folder === row && item.kind === 'TS'));
  return { schema: 'airk.combined-read/1', partial: !!failed, truncated: false, ranking: [],
    selection: { selection, index_ids: project.members.map(row => row.id), project_ids: [project.id] },
    publication_vector: { authority: 'cd'.repeat(32), members: project.members.map((_, at) => published(at)) },
    members: project.members.map((row, at) => ({ index_id: row.id, outcome: failed === row ? 'unavailable' : 'complete', is_error: failed === row, result: { structuredContent: {
      scope_observation: { selection, members: [{ index_id: row.id }] }, schema: 'airk.agent.find/1', outcome: rows[at].length ? 'found' : 'not_found',
      results: rows[at].map(item => ({ path: item.path, line: item.start, name: item.name, role: item.role, signature: item.excerpt })) } } })),
    agent_evidence: { schema: 'airk.combined.agent-evidence/1', operation: 'find_code', continuation: { state: 'complete' }, effective_budget: { limit: 32, max_bytes: 65536 },
      members: project.members.map((row, at) => ({ index_id: row.id, admitted_source_root_ids: [row.source], coverage: failed === row ? 'unavailable' : 'complete',
        reasons: failed === row ? ['index_unavailable'] : [], locations: rows[at].map((item, position) => {
          const lines = { start: item.start, end: item.start };
          return { result_pointer: `/members/${at}/result/structuredContent/results/${position}`, indexed_range: lines, live_range: lines, source_state: 'current',
            origin: { index_id: row.id, project_ids: [project.id], source_root_id: row.source, source_relative_path: item.path, publication_ref: { member: at } } };
        }) })) } };
}

let situation = 'ready';
/** Today's page for one situation: all folders ready, one unavailable, or none indexed. */
export const prepare = wanted => { situation = wanted ?? 'ready'; };

export function exchange(call) {
  const result = value => ({ envelope: { result: value } });
  if (call.operation === 'project.describe') return result({ state: situation === 'unindexed' ? 'unindexed' : 'catalogued', project_id: project.id, name: project.name,
    namespace: '13'.repeat(16), catalog_revision: 24, members_truncated: false, members: situation === 'unindexed' ? [] : project.members.map(row =>
      ({ index_id: row.id, name: row.name, state: 'catalogued', roots: [{ id: row.source, path: row.path, state: 'present' }] })) });
  if (call.operation === 'workbench.capabilities') return result({ status: 'capabilities', owner_generation: '42'.repeat(16), clients: [
    { adapter_id: 'codex', adapter_version: '1', destination: 'OpenAI', available: true, edit_modes: ['ask_before_editing', 'automatic'],
      write_root_enforced: false, status_label: 'Ready', executable: null }] });
  if (call.operation === 'search.call') {
    const { tool } = (call.body.method ?? call.body).tools_call;
    if (tool === 'airk_find_code') {
      const packet = codeSearch(situation === 'partial' ? docs : undefined);
      return result({ status: 'tool_result', result: { content: [{ type: 'text', text: JSON.stringify(packet) }], structuredContent: packet } });
    }
  }
  return manage(call);
}

const search = project.id + '/workbench/search';
const agent = ['Client, folder and instructions', 'Choose or refresh clients', 'Agent client = codex', 'Working folder = ' + api.path];
export const today = {
  before: { path: search, ready: 'Search the indexed project' },
  results: { path: search, press: [...agent, 'Client, folder and instructions', 'Search project indexes = ' + query, 'Search project indexes > Search'], ready: 'RETRY_LIMIT' },
  partial: { path: search, situation: 'partial', press: ['Global project search = ' + query + '\n'], ready: 'Find the definition behind the code' },
  unindexed: { path: search, situation: 'unindexed', ready: 'This project has no readable index.' },
};
