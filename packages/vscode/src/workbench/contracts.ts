// SPDX-License-Identifier: Apache-2.0
import type { AgentEvidence, AgentLocation, AgentCoverage, AgentCoverageReason } from '../generated/i2';

export const WORKBENCH2_VIEW_TYPE = 'airk.workbench2';
export const MAX_QUERY_BYTES = 4096;
export interface IndexedRoot { readonly id: string; readonly name: string; readonly root: string }
export interface MissingRoot { readonly root: string; readonly name: string }
export interface SearchLocation {
    readonly id: string;
    readonly indexId: string;
    readonly indexName: string;
    readonly root: string;
    readonly relative: string;
    readonly startLine: number;
    readonly endLine: number;
    readonly name: string;
    readonly role: string;
    readonly text: string;
    readonly sourceState: AgentLocation['source_state'];
    readonly coverage: AgentCoverage;
}
export interface CoverageRow { readonly indexId: string; readonly name: string; readonly coverage: AgentCoverage; readonly reasons: readonly AgentCoverageReason[] }
export interface SearchState {
    readonly query: string;
    readonly busy: boolean;
    readonly initialized: boolean;
    readonly error?: string;
    readonly results: readonly SearchLocation[];
    readonly coverage: readonly CoverageRow[];
    readonly partial: boolean;
    readonly missing: readonly MissingRoot[];
    readonly roots: readonly IndexedRoot[];
    readonly context: readonly string[];
    readonly pinned: readonly string[];
}
export type WebviewMessage =
    | { readonly type: 'ready' }
    | { readonly type: 'search'; readonly query: string }
    | { readonly type: 'open'; readonly id: string }
    | { readonly type: 'context'; readonly id: string }
    | { readonly type: 'pin'; readonly id: string }
    | { readonly type: 'index'; readonly root: string };
export type HostMessage = { readonly type: 'state'; readonly state: SearchState };

export function utf8(value: string): number { return new TextEncoder().encode(value).length; }
export function searchQuery(value: unknown): string | undefined {
    if (typeof value !== 'string' || /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/.test(value) || utf8(value.trim()) > MAX_QUERY_BYTES) return undefined;
    return value.trim();
}
/** One canonical collection-relative slash path; it never authorizes an absolute or redirected source. */
export function indexedRelativePath(value: unknown): string | undefined {
    if (typeof value !== 'string' || !value || value.length > 4096 || value.includes('\\') || value.includes(':') || value.startsWith('/')
        || /[\u0000-\u001f\u007f]/.test(value) || value.split('/').some(part => !part || part === '.' || part === '..')) return undefined;
    return value;
}
export function parseWebviewMessage(value: unknown): WebviewMessage | undefined {
    if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
    const row = value as Record<string, unknown>, keys = Object.keys(row);
    switch (row.type) {
        case 'ready': return keys.length === 1 ? { type: 'ready' } : undefined;
        case 'search': { const query = searchQuery(row.query); return query !== undefined && keys.length === 2 ? { type: 'search', query } : undefined; }
        case 'open': case 'context': case 'pin': return typeof row.id === 'string' && /^[A-Za-z0-9_-]{1,96}$/.test(row.id) && keys.length === 2 ? { type: row.type, id: row.id } as WebviewMessage : undefined;
        case 'index': return typeof row.root === 'string' && row.root.length > 0 && row.root.length <= 4096
            && !/[\u0000-\u001f\u007f]/.test(row.root) && keys.length === 2 ? { type: 'index', root: row.root } : undefined;
        default: return undefined;
    }
}
export function generatedEvidence(value: unknown): AgentEvidence | undefined {
    if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
    const evidence = value as Partial<AgentEvidence>;
    return evidence.schema === 'airk.combined.agent-evidence/1' && evidence.operation === 'find_code' && Array.isArray(evidence.members) ? evidence as AgentEvidence : undefined;
}