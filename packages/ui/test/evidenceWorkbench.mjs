// SPDX-License-Identifier: Apache-2.0
// The shared Workbench without a browser, for a test that decides when each
// answer comes. Every reply here is written by hand.
import { evidenceModules } from './evidenceModules.mjs';

const { controller: { createController }, selection, boundary } = await evidenceModules('controller', 'selection', 'boundary');
export { boundary, selection };
const NOW = Date.UTC(2026, 2, 4, 12);
export const NAMES = ['Exporter', 'Specs', 'Importer'];
export const id = name => `idx_${name}`;
const root = name => `src_${name}`;
export const at = (name, path) => ({ index_id: id(name), source_root_id: root(name), path });
export const LIST = {
  complete: true, folders: NAMES.map(name => ({ id: id(name), name, complete: true, roots: [{ id: root(name), primary: true, alias: null, path: `D:\\work\\${name}` }] })),
  groups: [{ id: 'prj_payments', name: 'Payments', needs_review: false, complete: true, rules: NAMES.map(name => ({ at: at(name, ''), mode: 'subtree' })) }],
};
export const STATUS = { scope: 'group:Payments', coverage: 'complete', members: NAMES.map(name => ({ index_id: id(name), name, revision: 'r1' })), selection: { include: NAMES.map(name => ({ mode: 'subtree', at: at(name, '') })) } };
export const PARTIAL = { ...STATUS, coverage: 'partial', coverage_gaps: [{ reason: 'time_budget' }] };
export const context = (revision = 'r1') => ({ scope: 'c4', publications: NAMES.map(name => ({ index_id: id(name), revision })) });
export const cited = (name, path, line, hash = 'h1') => ({ at: at(name, path), revision: 'r1', content_hash: hash, location: { Lines: { start: line, end: line } } });
export const match = (path, text, hash = 'h1', name = 'Exporter') => ({ at: at(name, path), path, revision: 'r1', content_hash: hash, category: 'code', hit: 'text', text, citation: cited(name, path, 3, hash) });
const reply = (op, output, more) => ({ kind: 'ok', value: { status: STATUS, result: { op, output }, context: context(), ...more } });
/** Every cited file once, as the service reports it beside the rows. */
const checked = results => [...new Map(results.map(row => [JSON.stringify(row.at), { at: row.at, check: 'matched' }])).values()];
export const found = (results, more = {}, output = {}) => reply('search', { results, total: { kind: 'at_least', count: 40 }, verification: checked(results), ...output }, more);
export const symbol = (name, path, text) => ({ kind: 'symbol', at: at(name, path), location: { Lines: { start: 3, end: 3 } }, name: text });
export const related = (more = {}) => ({
  role: 'edit_site', support: 'candidate', basis: 'inferred', subject: symbol('Exporter', 'a.rs', 'date'), relation: 'produces', target: { state: 'unresolved', written: 'x' }, condition: null,
  rule: { id: 'map.binding', version: 1 }, citations: [cited('Exporter', 'a.rs', 3)], target_citations: [], missing: [{ gap: 'ambiguous', evidence: 'binding', check: 'read_source' }], ...more,
});
export const mapped = (relationships, output = {}, more = {}) =>
  reply('map', { schema: 'airk.agent.related/2', targets: [], relationships, total: { kind: 'exact', count: relationships.length }, missing: [], filtered: { hidden: 0, roles: [] }, rules: [], verification: [], ...output }, more);
export const overview = (claims = [], more = {}) => reply('overview', { schema: 'airk.profile/1', member_total: { kind: 'exact', count: 3 }, claims, sections: [] }, more);
/** One file as the service answers it: its context names the folder that holds the file, and no other. */
export const file = (path, text, name = 'Exporter', output = {}, more = {}) => reply('read', {
  kind: 'code', at: at(name, path), path, language: 'rust', lines: { start: 1, end: 5 }, total_lines: 9, truncated: false, text, verification: 'matched', citation: cited(name, path, 1), ...output,
}, { context: { scope: 'c4', publications: [{ index_id: id(name), revision: 'r1' }] }, ...more });
export const refused = (code, more = {}) => ({ kind: 'refused', code, message: code, retryable: false, ...more });
export const ended = (name, publication = 'r2') => ({ index_id: id(name), job_id: 'j', attempt: 1, publication });

/** Lets every promise that is ready settle. */
export const settle = () => new Promise(resolve => setImmediate(resolve));

/** The Workbench on a host that keeps each request until the test answers it. */
export async function workbench(options = {}) {
  const reads = [], trees = [], groups = [], copies = [], opens = [], refreshes = [], went = [];
  const kept = { state: options.state ?? null, preferences: null, cleared: 0 };
  const hold = (list, entry) => new Promise(resolve => { list.push({ ...entry, answer: async value => { resolve(value); await settle(); } }); });
  const host = {
    kind: 'browser', shell: 'powershell',
    read: (request, signal) => hold(reads, { request, signal, op: request.operation.op }),
    tree: options.heldTree ? (request, signal) => hold(trees, { request, signal }) : options.tree ?? (async () => ({ kind: 'ok', value: { status: STATUS, rows: [], total: { kind: 'exact', count: 0 } } })),
    scopes: options.scopes ?? (async () => ({ kind: 'ok', value: options.list ?? LIST })),
    saveGroup: (draft, signal) => hold(groups, { draft, signal }),
    refresh: (folders, watch) => hold(refreshes, { folders, watch }),
    openOriginal: (target, signal) => hold(opens, { target, signal }), copy: (text, signal) => hold(copies, { text, signal }),
    openHelp: topic => went.push(topic), navigate: to => went.push(to),
    loadState: () => kept.state, saveState: value => { kept.state = structuredClone(value); }, clearState: () => { kept.state = null; kept.cleared++; },
    loadPreferences: () => kept.preferences, savePreferences: value => { kept.preferences = value; }, ...options.host,
  };
  const c = createController(host, () => NOW);
  c.setLayout(options.layout ?? 'narrow');
  // The first question is part of the start, and the test answers it.
  void c.start(options.opening ?? null);
  await settle();
  const last = op => reads.filter(read => read.op === op).at(-1);
  return { c, host, reads, trees, groups, copies, opens, refreshes, kept, went, last, rows: () => c.state.panes.find.rows.map(row => row.text) };
}
/** Payments is chosen, Find is open and the question has been asked. */
export async function asked(query = 'settlement date', options) {
  const page = await workbench(options);
  page.c.setBase('group:Payments');
  page.c.selectTab('find');
  page.c.setQuery('find', query);
  page.c.submit('find');
  return page;
}
