// SPDX-License-Identifier: Apache-2.0
import type { AgentEvidence } from '../generated/i2';
import { generatedEvidence, indexedRelativePath, type IndexedRoot, type MissingRoot, type SearchLocation, type SearchState } from './contracts';

const object = (value: unknown): Record<string, unknown> => value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
export function resolvePointer(value: unknown, pointer: string): unknown {
    if (!pointer.startsWith('/')) return undefined;
    let current: unknown = value;
    for (const encoded of pointer.slice(1).split('/')) {
        const key = encoded.replaceAll('~1', '/').replaceAll('~0', '~');
        if (Array.isArray(current) && /^\d+$/.test(key)) current = current[Number(key)];
        else if (current && typeof current === 'object' && !Array.isArray(current) && Object.hasOwn(current, key)) current = (current as Record<string, unknown>)[key];
        else return undefined;
    }
    return current;
}
const text = (value: unknown, fallback: string, maximum = 4096): string => typeof value === 'string' && value ? value.slice(0, maximum) : fallback;
const line = (value: unknown, fallback: number): number => typeof value === 'number' && Number.isSafeInteger(value) && value > 0 ? value : fallback;
const id = (index: string, member: number, location: number): string => `${index.slice(-12)}-${member}-${location}`;

export function projectSearch(payload: Record<string, unknown>, indexes: readonly IndexedRoot[], missing: readonly MissingRoot[], prior?: SearchState): SearchState {
    const evidence = generatedEvidence(payload.agent_evidence), byId = new Map(indexes.map(index => [index.id, index]));
    if (!evidence) {
        return { query: prior?.query ?? '', busy: false, initialized: true, error: 'AIRK returned no versioned combined agent evidence.', results: [], coverage: [], partial: true, missing, roots: indexes, context: prior?.context ?? [], pinned: prior?.pinned ?? [] };
    }
    const coverage = evidence.members.map(member => ({ indexId: member.index_id, name: byId.get(member.index_id)?.name ?? member.index_id, coverage: member.coverage, reasons: member.reasons }));
    const results: SearchLocation[] = [];
    for (const [memberIndex, member] of evidence.members.entries()) {
        const index = byId.get(member.index_id);
        if (!index) continue;
        for (const [locationIndex, location] of member.locations.entries()) {
            const native = object(resolvePointer(payload, location.result_pointer));
            const relative = indexedRelativePath(native.path);
            if (!relative) continue;
            const indexed = location.indexed_range;
            const name = text(native.name, relative);
            const start = line(native.line, indexed.start), end = line(object(native.range).end, indexed.end);
            results.push({ id: id(member.index_id, memberIndex, locationIndex), indexId: member.index_id, indexName: index.name, root: index.root, relative,
                startLine: start, endLine: end, name, role: text(native.role, 'evidence', 128), text: text(native.why, text(native.signature, ''), 1024), sourceState: location.source_state, coverage: member.coverage });
        }
    }
    const query = text(object(object(payload.request)).query, prior?.query ?? '');
    return { query, busy: false, initialized: true, results, coverage, partial: payload.partial === true
        || evidence.continuation.state !== 'complete' || coverage.some(row => row.coverage !== 'complete'), missing, roots: indexes,
        context: prior?.context.filter(item => results.some(result => result.id === item)) ?? [], pinned: prior?.pinned.filter(item => results.some(result => result.id === item)) ?? [] };
}
export function initialState(): SearchState {
    return { query: '', busy: false, initialized: false, results: [], coverage: [], partial: false, missing: [], roots: [], context: [], pinned: [] };
}
export function withQuery(state: SearchState, query: string, busy = false): SearchState { return { ...state, query, busy, error: undefined }; }
export function toggle(state: SearchState, target: 'context' | 'pinned', id: string): SearchState {
    if (!state.results.some(result => result.id === id)) return state;
    const values = state[target];
    return { ...state, [target]: values.includes(id) ? values.filter(value => value !== id) : [...values, id] } as SearchState;
}
export function coverageLabel(evidence: Pick<AgentEvidence, 'continuation'>): string {
    return evidence.continuation.state === 'complete' ? 'Complete coverage' : `Partial coverage: ${evidence.continuation.reason.replaceAll('_', ' ')}`;
}