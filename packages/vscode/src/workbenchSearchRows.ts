// SPDX-License-Identifier: Apache-2.0
// What the results of one search, the evidence that was added from them and their failures have in common.
import { AirkctlCommandError, SessionError } from './airkctl/session';
import { ToolCallError } from './airkctl/tools';
import type { ContextDraft, CoverageRow, SearchLocation, SearchState } from './workbench/contracts';
import { presentError } from './errorCatalog';
import { failureCause, PLAIN_READS, plainFailure, type ReadFailure } from './explorerErrors';
import { mergeCoverage, workerStartRefusal } from './workbench/searchProjection';

const record = (value: unknown): Record<string, unknown> => value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};

/** The exact lines of one indexed file. A later search that finds them again finds the same passage. */
export function passageOf(row: Pick<SearchLocation, 'origin' | 'startLine' | 'endLine'>): string {
    const { index_id, source_root_id, source_relative_path, publication } = row.origin;
    return JSON.stringify([index_id, source_root_id, source_relative_path, publication.token, row.startLine, row.endLine]);
}
function heldPassage(item: ContextDraft): string | undefined {
    if (item.passage || 'screen_context' in item.origin || !item.lines) return item.passage;
    return JSON.stringify([item.origin.index_id, item.origin.source_root_id, item.origin.source_relative_path, item.revision, item.lines.first, item.lines.last]);
}
export function itemOf(items: readonly ContextDraft[], passage: string): ContextDraft | undefined {
    return items.find(item => heldPassage(item) === passage);
}

/** A result is in context when its passage is, however it was added. */
export function contextMarks(items: readonly ContextDraft[], results: readonly SearchLocation[]): Pick<SearchState, 'context' | 'pinned'> {
    const marked = (chosen: readonly ContextDraft[]) => {
        const passages = new Set(chosen.map(heldPassage));
        return [...new Set([...chosen.map(item => item.id), ...results.filter(row => passages.has(passageOf(row))).map(row => row.id)])];
    };
    const active = items.filter(item => !item.removed);
    return { context: marked(active), pinned: marked(active.filter(item => item.pinned)) };
}

export const linesOf = (row: Pick<SearchLocation, 'startLine' | 'endLine'>): string =>
    row.startLine === row.endLine ? 'line ' + row.startLine : 'lines ' + row.startLine + '–' + row.endLine;

export const messageOf = (error: unknown): string => plainFailure(error)?.message ?? (error instanceof Error ? error.message : String(error));

/** Why AIRK could not read or open something: words for a person, and what the failure itself says for Details. */
export function readFailure(error: unknown, action: string): ReadFailure {
    const plain = plainFailure(error);
    if (plain) return plain;
    const { code, message, transport } = error instanceof AirkctlCommandError ? { code: error.code, message: error.message, transport: false } : failureOf(error);
    const technical = [code, message === code ? undefined : message].filter(Boolean).join(': ');
    if (error instanceof ToolCallError && transport && (error.code === 'timeout' || error.code === 'overloaded')) return { message: PLAIN_READS[error.code === 'timeout' ? 'timed_out' : 'busy'], technical };
    if (transport) return { message: 'AIRK could not reach its local service.', technical };
    if (!code) return { message: message ?? 'AIRK could not finish this. Try again.', technical: failureCause(error) };
    const guidance = workerStartRefusal({ code, message });
    if (Object.hasOwn(PLAIN_READS, code)) return { message: PLAIN_READS[code], technical };
    if (guidance && !guidance.startsWith(code)) return { message: guidance, technical };
    const said = presentError({ code }, { action, dispatch: 'read' });
    return { message: said.message + ' ' + said.nextStep, technical };
}

/** Why a read failed: the code and the words of AIRK when it answered, and whether AIRK was reached at all. */
export function failureOf(error: unknown): NonNullable<SearchState['failure']> {
    const message = messageOf(error);
    if (error instanceof SessionError) return { code: error.code, message, transport: true };
    if (error instanceof ToolCallError) {
        const refusal = record(error.result?.error);
        return typeof refusal.code === 'string'
            ? { code: refusal.code, message: typeof refusal.message === 'string' ? refusal.message : undefined }
            : { code: error.code, message, transport: error.code !== 'too_large' && error.code !== 'rpc' };
    }
    const cause = record(error instanceof Error ? error.cause : undefined);
    return typeof cause.code === 'string' ? { code: cause.code, message: typeof cause.message === 'string' ? cause.message : message } : { message };
}

/** Adds the next page of the same search. A definition or a document that the list already has stays where it is. */
export function withPage(shown: SearchState, page: Pick<SearchState, 'results' | 'coverage' | 'partial'>): Pick<SearchState, 'results' | 'coverage' | 'partial'> {
    const known = new Set(shown.asked?.kind === 'passages' ? [] : shown.results.map(passageOf));
    const coverage: readonly CoverageRow[] = mergeCoverage(shown.coverage.map(asSearched), page.coverage.map(asSearched))
        .map(({ state, ...row }) => ({ ...row, coverage: state }));
    return { results: [...shown.results, ...page.results.filter(row => !known.has(passageOf(row)))], coverage, partial: shown.partial || page.partial };
}
const asSearched = ({ coverage, ...row }: CoverageRow) => ({ ...row, kind: 'Scope' as const, state: coverage });
