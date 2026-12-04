// SPDX-License-Identifier: Apache-2.0
// build-explorer bundles the implementation in workbenchWebview/searchProjection.ts.
import type { IndexedRoot, SearchState } from './contracts';

export interface PassageIndex extends IndexedRoot {
    readonly collection: string;
    readonly sources: readonly Record<string, unknown>[];
}
export type ReadOutline = (index:string, projects:readonly string[], path:string, revision:string) => Promise<Record<string,unknown>>;
export function projectEditorPassages(payload: Record<string, unknown>, indexes: readonly PassageIndex[],
    query: string, generation: number, readOutline: ReadOutline, check: () => void):
    Promise<Pick<SearchState, 'results' | 'coverage' | 'partial' | 'outlineNotes' | 'searchLimitNote'>>;
