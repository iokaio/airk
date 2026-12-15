// SPDX-License-Identifier: Apache-2.0
// Workbench Evidence uses the same scoped tools as CLI and existing evidence views.
import { parseCitations, type ParsedCitation } from '../explorerContracts';
import { absentFromIndex, publicationOf, type NativeTool } from '../explorerEvidenceCore';
import { nativeSavedSourceState, readResultBody } from '../sourceVerification';
import type { ErrorPresentation } from '../errorCatalog';
import type { AgentCoverage, QualifiedOrigin } from '../generated/i3';

export const EVIDENCE_READS = {
    airk_search: ['Search passages', { query: '', limit: 32 }],
    airk_find_code: ['Find code', { query: '' }],
    airk_symbols: ['Symbols', { name: '', path_prefix: '', limit: 50 }],
    airk_code_facts: ['Code facts', { name: '', path_prefix: '', limit: 50 }],
    airk_references: ['Textual references', { name: '', path_prefix: '', order: 'path', limit: 50 }],
    airk_relationships: ['Relationships', { symbol: '', direction: 'outgoing', hops: 1, limit: 50 }],
    airk_outline: ['Outline', { path: '', limit: 100 }],
    airk_document_facts: ['Document facts', { kind: '', name: '', path_prefix: '', limit: 50 }],
    airk_file_info: ['Source verification', { path: '' }],
    airk_read_file: ['Read indexed lines', { path: '', start_line: 1, end_line: 20 }],
    airk_context: ['Read around an indexed line', { path: '', line: 1 }],
    airk_list_files: ['List indexed files', { prefix: '', limit: 50 }],
    airk_imports: ['Imports', { path_prefix: '', limit: 50 }],
    airk_status: ['Index status', {}],
    airk_diagnostics: ['Index diagnostics', {}],
    airk_capabilities: ['Index capabilities', {}],
    airk_query_scope: ['Query scope', { view: 'projects' }],
} as const satisfies Partial<Record<NativeTool | 'airk_find_code', readonly [string, Record<string, unknown>]>>;

export const EVIDENCE_TASKS = {
    airk_search: { label: 'Find passages', fields: [['query', 'Search query', true], ['path_prefix', 'Search within folder', false]] },
    airk_symbols: { label: 'Find a symbol', fields: [['name', 'Symbol name', true], ['path_prefix', 'Search within folder', false]] },
    airk_references: { label: 'Find references', fields: [['name', 'Symbol name', true], ['path_prefix', 'Search within folder', false]] },
    airk_outline: { label: 'Show file outline', fields: [['path', 'Indexed file path', true]] },
    airk_read_file: { label: 'Read indexed lines', fields: [['path', 'Indexed file path', true], ['start_line', 'First line', true], ['end_line', 'Last line', true]] },
    airk_file_info: { label: 'Check original file', fields: [['path', 'Indexed file path', true]] },
} as const satisfies Partial<Record<keyof typeof EVIDENCE_READS, { label: string; fields: readonly (readonly [string, string, boolean])[] }>>;

export type EvidenceTask = keyof typeof EVIDENCE_TASKS;

export function evidenceTaskRequest(task: EvidenceTask, values: Readonly<Record<string, string>>, index: string): EvidenceRequest {
    const args: EvidenceInput = { ...EVIDENCE_READS[task][1] };
    for (const [key, label, required] of EVIDENCE_TASKS[task].fields) {
        const value = (values[key] ?? String(args[key] ?? '')).trim();
        if (!value && required) throw Error('Enter ' + (/^[aeiou]/i.test(label) ? 'an ' : 'a ') + label.toLowerCase() + '.');
        if (key === 'start_line' || key === 'end_line') {
            const line = Number(value);
            if (!/^[0-9]+$/.test(value) || !Number.isSafeInteger(line) || line < 1) throw Error('Enter a positive whole line number.');
            args[key] = line;
        } else if (value) args[key] = value; else delete args[key];
    }
    if (Number(args.end_line) < Number(args.start_line)) throw Error('The last line must be at or after the first line.');
    if (ORIGIN_READS.includes(task) && !index) throw Error('Choose the folder that holds this file.');
    return { tool: task, arguments: { ...args, ...(index && { index_ids: [index] }),
        ...(task === 'airk_file_info' && { verification: 'report' }) } };
}

export type EvidenceOperation = keyof typeof EVIDENCE_READS;
export type EvidenceInput = Record<string, unknown>;
export type EvidenceRequest = { tool: EvidenceOperation; arguments: EvidenceInput };
export type EvidenceObservation = { request: unknown; response: unknown };
export type VerifiedRead = { observation: EvidenceObservation; payload: EvidenceInput };
export type EvidenceBatch = Awaited<ReturnType<typeof checkEvidenceCitations>>;

/** `retry`: the service said that the same request is safe to repeat. `again`: a person may ask the same question again. */
export type EvidenceProblem = ErrorPresentation & { retry: boolean; again: boolean };
/** The place in the index that a row stands for. Only a row with one can be opened, checked or added. */
export type EvidenceSource = { key: string; origin: QualifiedOrigin; path: string; start?: number; end?: number; hash?: string;
    /** The row holds the text of these lines, and not only a name that AIRK found there. */
    passage: boolean;
    /** The folder of the original on this computer, where the host knows it. */
    root?: string };
export type EvidenceRow = { folder: string; title: string; location: string; text: string; source?: EvidenceSource;
    version?: string; readiness?: readonly string[]; coverage?: string; partial?: boolean; problem?: EvidenceProblem };
/** What a read said about one folder. */
export type EvidenceFolder = { indexId: string; name: string; kind: 'Code' | 'Documents' | 'Scope'; state: AgentCoverage; reasons: readonly string[]; summary?: string };
/** A read that answered, with the question that it answers. */
export type EvidenceAnswer = { request: EvidenceRequest; rows: readonly EvidenceRow[]; folders: readonly EvidenceFolder[]; readiness: readonly string[]; more: boolean };
export type EvidenceFailure = { message: string; retry: boolean; request?: EvidenceRequest };

const object = (value: unknown): EvidenceInput | undefined =>
    value && typeof value === 'object' && !Array.isArray(value) ? value as EvidenceInput : undefined;

export function normalizeSelection(text: string): string | undefined {
    const query = text.replace(/\s+/g, ' ').trim();
    return query && !/[\u0000-\u001f\u007f]/.test(query) && new TextEncoder().encode(query).length <= 4096 ? query : undefined;
}

export function defaultCodeSearch(query: string): EvidenceRequest {
    return { tool: 'airk_find_code', arguments: { query, limit: 32, max_bytes: 65536, detail: true } };
}

export function evidenceRequest(tool: unknown, args: unknown): EvidenceRequest | undefined {
    const value = object(args);
    if (typeof tool !== 'string' || !Object.hasOwn(EVIDENCE_READS, tool) || !value) return undefined;
    return { tool: tool as EvidenceOperation, arguments: value };
}

export const ORIGIN_READS: readonly EvidenceOperation[] = [
    'airk_file_info', 'airk_read_file', 'airk_context', 'airk_outline', 'airk_imports', 'airk_relationships',
];

export function selectedEvidenceIndexes(input: EvidenceRequest, admitted: readonly string[]): string[] {
    const subset = input.arguments.index_ids;
    const indexIds = subset === undefined ? [...admitted] : subset;
    if (!Array.isArray(indexIds) || !indexIds.length || !indexIds.every(id => admitted.includes(id))
        || new Set(indexIds).size !== indexIds.length) {
        throw new Error('Choose folders that this window searches.');
    }
    if (ORIGIN_READS.includes(input.tool) && indexIds.length !== 1) {
        throw new Error('Choose the folder that holds this file.');
    }
    return indexIds;
}

/** Decode the native body without changing or discarding the response envelope. */
export function evidencePayload(response: unknown): EvidenceInput | undefined {
    const structured = object(object(response)?.structuredContent);
    if (structured && Object.keys(structured).length) return structured;
    const body = readResultBody(response);
    if (body !== response || !Array.isArray(body.content)) return body;
    const text = object(body.content[0])?.text;
    if (typeof text !== 'string') return undefined;
    try { return object(JSON.parse(text)); } catch { return undefined; }
}

export function continuationOf(payload: EvidenceInput): string | undefined {
    const root = payload.cursor, page = object(payload.page)?.cursor;
    const cursor = root ?? page;
    return !(root != null && page != null) && typeof cursor === 'string' && cursor.length > 0
        && new TextEncoder().encode(cursor).length <= 32768 ? cursor : undefined;
}

type BatchCitation = ParsedCitation & { selectors?: EvidenceInput };

function reviewedCitations(source: string): { citations: BatchCitation[]; limited: boolean } {
    if (new TextEncoder().encode(source).length > 65536) throw new Error('This report is larger than 64 KiB. Check a shorter part of it.');
    if (!source.trimStart().startsWith('[')) return parseCitations(source);
    const entries: unknown = JSON.parse(source);
    if (!Array.isArray(entries)) throw new Error('Enter the reviewed citations as a JSON list.');
    const citations = entries.slice(0, 50).map(raw => {
        const row = object(raw);
        if (typeof row?.path !== 'string' || !row.path || typeof row.start_line !== 'number' || typeof row.end_line !== 'number'
            || !Number.isSafeInteger(row.start_line) || row.start_line < 1 || !Number.isSafeInteger(row.end_line) || row.end_line < row.start_line) {
            throw new Error('Each reviewed citation needs a path, a start_line and an end_line.');
        }
        const keys = new Set(['path', 'start_line', 'end_line', 'revision', 'known_hash', 'artifact_id', 'follow_moves']);
        if (Object.keys(row).some(key => !keys.has(key))) throw new Error('A reviewed citation holds a field that AIRK does not know.');
        const { path, start_line: startLine, end_line: endLine, ...selectors } = row;
        return { path, startLine, endLine, text: path + ':' + startLine + '–' + endLine, selectors,
            absolute: /^[\\/]|[\\:\u0000-\u001f\u007f]/.test(path) || path.split('/').some(part => !part || part === '.' || part === '..') };
    });
    return { citations, limited: entries.length > 50 };
}

/** Bound distinct native file-info requests, retaining the original scope and verification selectors. */
export async function checkEvidenceCitations(
    source: string,
    read: (request: EvidenceRequest) => Promise<VerifiedRead>,
) {
    const parsed = reviewedCitations(source);
    if (!parsed.citations.length) throw new Error('Enter citations such as src/example.rs:10–12.');
    const argumentsOf = (citation: BatchCitation) => ({ path: citation.path, ...citation.selectors, verification: 'report' });
    const requests = new Map(parsed.citations.filter(citation => !citation.absolute).map(citation => {
        const args = argumentsOf(citation);
        return [JSON.stringify(args), args];
    }));
    const reads: EvidenceObservation[] = [];
    const membersByRequest = new Map<string, EvidenceInput[]>();
    for (const [key, args] of [...requests].slice(0, 25)) {
        const result = await read({ tool: 'airk_file_info', arguments: args });
        reads.push(result.observation);
        const { payload } = result;
        if (Array.isArray(payload.members)) {
            membersByRequest.set(key, payload.members.map(object).filter((member): member is EvidenceInput => !!member));
        }
    }
    const checks = parsed.citations.map(citation => {
        const members = membersByRequest.get(JSON.stringify(argumentsOf(citation))) ?? [];
        return { citation, status: citation.absolute ? 'outside_collection' : members.length ? 'checked' : 'unchecked',
            members: members.map(member => {
                const info = evidencePayload(member.result);
                const hash = citation.selectors?.known_hash ?? info?.content_hash;
                const resolution = object(info?.read);
                const moved = resolution?.status === 'move_candidate' || resolution?.basis === 'unique_compatible_content'
                    && typeof resolution.resolved_path === 'string' && resolution.resolved_path !== citation.path;
                const state = !info ? 'unchecked'
                    : moved ? 'move_candidate'
                    : absentFromIndex(info) ? 'not_found'
                    : Number.isSafeInteger(info.indexed_lines) && citation.endLine > Number(info.indexed_lines) ? 'line_out_of_range'
                    : typeof hash === 'string' ? nativeSavedSourceState(info, hash, publicationOf(info)) : 'unchecked';
                const refused = object(info?.error)?.code;
                return { index_id: member.index_id, outcome: member.outcome, state, code: typeof refused === 'string' ? refused : undefined };
            }),
        };
    });
    return { source, checks, reads, limited: parsed.limited || requests.size > 25 };
}

export interface SourceCitation {
    path: string;
    revision: string;
    hash?: string;
    start: number;
    end: number;
}

export function citationRead(citation: SourceCitation): EvidenceRequest {
    return { tool: 'airk_read_file', arguments: {
        path: citation.path, revision: citation.revision, ...(citation.hash ? { known_hash: citation.hash } : {}),
        start_line: citation.start, end_line: citation.end, follow_moves: false, max_bytes: 8192, verification: 'report',
    } };
}
