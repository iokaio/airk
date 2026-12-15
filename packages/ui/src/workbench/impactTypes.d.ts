// SPDX-License-Identifier: Apache-2.0
// What an Impact page shows. Both hosts and the shared tables use these types.
export type ImpactTask = 'changes' | 'impact' | 'tests';
/** A place in one indexed version of one source folder. */
export type ImpactPlace = { readonly key: string; readonly indexId: string; readonly indexName: string; readonly rootId: string; readonly projects: readonly string[];
    readonly path: string; readonly relative: string; readonly revision: string; readonly range: { readonly start: number; readonly end: number } };
export type ImpactRow<S = ImpactPlace> = { title: string; location: string; why: string; kind: 'related' | 'test'; source?: S };
export type ImpactFile<S = ImpactPlace> = { path: string; change: string; observation: string; source?: S };
/** A read of changed files as the page shows it. */
export type ImpactView<S = ImpactPlace> = { task: ImpactTask; status?: string; rows: readonly ImpactRow<S>[]; cuts: boolean; files: readonly ImpactFile<S>[]; total?: number; proposed: boolean; problem?: string };
