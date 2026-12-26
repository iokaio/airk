// SPDX-License-Identifier: Apache-2.0
// Requests and replies of the evidence methods, written by hand from the closed
// Rust types: evidence_read.rs, evidence_report.rs, location_tree.rs and
// index_catalog.rs in crates/airk-core/src. No code under test builds them.
const hex = (digits: string, length: number) => digits.repeat(length / digits.length);
export const INDEX = 'idx_' + hex('1a', 32), ROOT = 'src_' + hex('11', 32), LINKED = 'src_' + hex('22', 32);
export const REVISION = `airk-r1:${hex('0e', 32)}:7:${hex('8a', 64)}`, HASH = hex('3f', 64);
export const at = (path: string, root = ROOT) => ({ index_id: INDEX, source_root_id: root, path });
export const AT = at('src/csv.rs'), LOCATION = { Lines: { start: 87, end: 89 } };
export const CONTEXT = { scope: hex('c4', 64), publications: [{ index_id: INDEX, revision: REVISION }] };
export const SHOWN = { base: { kind: 'named', name: 'folder:Exporter' }, locations: { include: [{ mode: 'subtree', at: { path: 'src' } }] }, context: CONTEXT };
/** A location list says no freshness. */
const LISTED = { scope: 'folder:Exporter', members: [{ index_id: INDEX, name: 'Exporter', revision: REVISION }], selection: { include: [{ mode: 'subtree', at: at('src') }] }, coverage: 'complete' };
const STATUS = {
    ...LISTED, index_freshness: 'current',
    folders: [{ index_id: INDEX, describes: 'folder', state: 'current', checked_unix_ms: 1_765_000_000_000, last_reconciled_unix_ms: 1_765_000_000_000 }],
};
const cite = (place = AT, revision = REVISION) => ({ at: place, revision, content_hash: HASH, location: LOCATION });

export const SEARCH = { ...SHOWN, continuation: 'airk-page2.next',
    operation: { op: 'search', input: { query: 'settlement date', match: 'terms', kind: null, filters: { languages: ['rust'] }, order: 'best', limit: 20, detail: false } } };
export const FOUND = {
    status: STATUS, context: CONTEXT, continuation: 'airk-page3.next',
    result: { op: 'search', output: { total: { kind: 'at_least', count: 41 }, filtered: { hid_every_match: false, hidden: ['tests'] }, results: [{
        at: AT, path: 'src/csv.rs', revision: REVISION, content_hash: HASH, category: 'code', hit: 'definition', text: 'let settlement_date = payout.submitted_at.date();',
        definition: { name: 'settlement_date', start_line: 87, end_line: 89 }, citation: cite() }], verification: [{ at: AT, check: 'matched' }] } },
};
export const TREE = { base: SHOWN.base, locations: {}, input: { parent: { path: 'src' }, depth: 1, repositories_only: false, limit: 100 }, continuation: 'airk-tree1.next' };
export const PLACES = {
    status: LISTED, total: { kind: 'exact', count: 1 }, continuation: 'airk-tree2.next',
    rows: [{ at: at('src/export'), path: 'src/export', kind: 'directory', level: 1, children: false, coverage: 'complete' }],
};
/** One code file at the cited lines. `verification` is a `SourceCheckState`, `path` the spelling with the alias of its root. */
export const code = (verification: string, place = AT, path = place.path, cited = cite(place)) => ({ status: 'evidence_read', reply: { status: STATUS, context: CONTEXT, result: { op: 'read', output: {
    kind: 'code', at: place, path, language: 'rust', lines: LOCATION.Lines, total_lines: 97, truncated: false, text: 'one\ntwo\nthree', verification, citation: cited } } } });
/** Another citation or publication than the one that was asked for. */
export const elsewhere = { cited: cite(at('src/other.rs')), older: cite(AT, `airk-r1:${hex('0e', 32)}:6:${hex('8b', 64)}`), CONTEXT: { ...CONTEXT, publications: [{ index_id: 'idx_' + hex('2b', 32), revision: REVISION }] } };
/** A document has no source check of its own: a file that changed is refused. */
export const documentOf = (path: string, more: object = {}) => ({ status: 'evidence_read', reply: { status: STATUS, context: CONTEXT, result: { op: 'read', output: { kind: 'document', schema: 'airk.agent.document/2', path, revision: REVISION, outcome: 'found',
    locations: [{ text: 'Settlement date', start_line: 1, end_line: 1, location: { WorksheetRow: { sheet: 'Payouts', row: 18 } }, cell: 'D18' }], truncated: false, indexed_detail_limited: false, ...more } } } });
export const refused = (code: string, more: object = {}) => ({ status: 'evidence_read_failed', error: { code, message: `${code}.`, retryable: false, ...more } });
export const CHANGED = (what: 'scope' | 'publication') => refused('read_context_changed', { details: { kind: 'changed', what }, context: { ...CONTEXT, scope: hex('d5', 64) } });

/** The folder list: one folder with its own root and a second root, which is spelled with its alias. */
export function catalogPage(kind: string, roots: { owner: string; linked?: string; enabled?: boolean; tombstone?: boolean }) {
    const source = (id: string, folder: string, owner: boolean) => ({ kind: 'source', value: { id, index_id: INDEX, canonical_path: folder, owner, enabled: roots.enabled !== false, aliases: owner ? [] : ['rules'] } });
    return { namespace: hex('07', 32), revision: 41, continuation: null, items: kind === 'indexes'
        ? [{ kind: 'index', value: { id: INDEX, name: 'Exporter', tombstone: roots.tombstone === true, definition_revision: 5, source_revision: 6, policy: null, source_import: 'complete' } }]
        : [source(ROOT, roots.owner, true), ...(roots.linked ? [source(LINKED, roots.linked, false)] : [])] };
}
