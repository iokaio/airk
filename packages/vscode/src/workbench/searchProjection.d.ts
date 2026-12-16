// SPDX-License-Identifier: Apache-2.0
// build-explorer bundles the implementation in editorWebview/searchProjection.ts.
import type { WorkbenchOwnerEvent, WorkbenchTurnSnapshot } from '../generated/i2';
import type { ActivityProjection } from './contracts';
export function nativeCodeLocation(body: Record<string, unknown>, position: number, pointer: string, lines: {start:number; end:number}):
    { row: Record<string, unknown>; path: string; role: string } | undefined;
export function publicationNotice(member: Record<string, unknown>): string | undefined;
/** The version and the content that a read without a version answered from. */
export function currentVersion(body: Record<string, unknown>, indexId: string): { revision: string; hash: string } | undefined;
export function currentVersionNote(revision: string): string;
export const PASSAGE_OUT_OF_DATE: string;
export const PASSAGE_UNCONFIRMED: string;
export const VERSION_SUPERSEDED: string;
export function workerStartRefusal(error: unknown): string | undefined;
export function searchCoverageReason(reason: string): string;
export function searchMemberPacket(member: Record<string, unknown>): Record<string, unknown>;
export function codeMemberCoverage(native: Record<string, unknown>, coverage: import('../generated/i3').AgentCoverage, reasons: readonly string[],
    notice?: string): { state: import('../generated/i3').AgentCoverage; reasons: string[] };
export function searchMemberSummary(folder: string, member: Record<string, unknown>, packet: Record<string, unknown>,
    publication: Record<string, unknown> | undefined, options: { state: import('../generated/i3').AgentCoverage; reasons?: readonly string[] }): string;
export function workbenchName(kind: 'index' | 'project', id: string, name: unknown): string;
export function codeCoverageReasons(member: unknown, reasons: readonly string[]): readonly string[];
export interface OwnerTranscript {at:number;text:string;through:number;gap:boolean;turn?:WorkbenchTurnSnapshot;permissions:Extract<WorkbenchOwnerEvent,{kind:'permission_request'}>[]}
export const emptyTranscript: OwnerTranscript;
export function appendEvent(transcript:OwnerTranscript, event:WorkbenchOwnerEvent): OwnerTranscript;
export function withTurn(transcript:OwnerTranscript, turn:WorkbenchTurnSnapshot, at?:number): OwnerTranscript;
export function turnSettled(turn?:WorkbenchTurnSnapshot): boolean;
export function joinTrailPages(turn:WorkbenchTurnSnapshot, pages:readonly unknown[]):unknown;
export function turnActivityPage(turn:WorkbenchTurnSnapshot, page:unknown):ActivityProjection;
import type { ProjectDispositionOutcome, ProjectDispositionRequest } from '../generated/i2';
export function withheldCitationOrdinals(value: unknown): number[];
export const dispositionLabels: Record<Extract<ProjectDispositionRequest['request'], { action: 'save' }>['disposition'], string>;
export function confirmedDisposition(project: string, request: ProjectDispositionRequest, result: ProjectDispositionOutcome): ProjectDispositionOutcome;
import type { ContextDraft, IndexedRoot, SearchState } from './contracts';

export const CONTEXT_FULL: string;
export function contextScopeNotice(scope: 'window' | 'project', gone: { folders: number; paths: number; screens: number }, messageKept: boolean, changes?: string): string;
export interface DraftChange { items: ContextDraft[]; outcome: 'added' | 'present' | 'restored' | 'removed' | 'full' | 'missing'; forgotten?: ContextDraft }
export const draftItems: {
    room(items: readonly ContextDraft[], id: string): boolean;
    add(items: ContextDraft[], item: ContextDraft): DraftChange;
    restore(items: ContextDraft[], id: string, pin?: boolean): DraftChange;
    remove(items: ContextDraft[], id: string): DraftChange;
    forget(items: readonly ContextDraft[]): { items: ContextDraft[]; forgotten: number };
};

import type { EvidenceAnswer, EvidenceFailure, EvidenceInput, EvidenceRequest } from './evidenceReads';
type NamedFolders = readonly { readonly id: string; readonly name: string }[];
export function evidenceAnswer(request: EvidenceRequest, payload: EvidenceInput, name: (index: string) => string, folder: string,
    shown?: EvidenceAnswer): { answer: EvidenceAnswer; next?: EvidenceRequest } | { failure: EvidenceFailure };
export function evidenceFolderLabel(request: EvidenceRequest, indexes: NamedFolders): string;
export function evidenceReadFailure(request: EvidenceRequest, folder: string, cause: { code?: string; message?: string; transport?: boolean }): EvidenceFailure;

import type { ImpactTask, ImpactView } from '../../../ui/src/workbench/impactTypes';
type Diagnostic = import('../errorCatalog').NativeDiagnostic;
export function diagnosticOf(error: Record<string, unknown>): Diagnostic;
export function impactRefusal(error: Diagnostic, target: string): string;
export function impactView(input: { task: ImpactTask; index: string; files: readonly Record<string, unknown>[]; reply: Record<string, unknown>;
    project: { readonly id: string; readonly members: readonly { readonly id: string; readonly name: string; readonly roots: readonly { readonly id: string }[] }[] } }): ImpactView;

type Searched = { readonly indexId: string; readonly name: string; readonly kind: 'Code' | 'Documents' | 'Scope'; readonly state: import('../generated/i3').AgentCoverage;
    readonly reasons: readonly string[]; readonly summary?: string };
export const EMPTY_PAGES: number;
export function pageLimits(raw: Record<string, unknown>): { cursor?: string; rest?: 'more' | 'cut'; cut?: string[] };
export function mergeCoverage(previous: readonly Searched[], page: readonly Searched[]): Searched[];
export interface PassageIndex extends IndexedRoot {
    readonly collection: string;
    readonly sources: readonly Record<string, unknown>[];
    readonly open?: true;
}
type OutlineReceipt = import('./evidenceReads').EvidenceObservation;
type ReadOutline = (index: string, projects: readonly string[], path: string, revision: string,
    retain: (receipt: OutlineReceipt) => void) => Promise<Record<string, unknown>>;
type OutlineProgress = Pick<SearchState, 'outlineEntries' | 'outlineNotes' | 'titleReads'> & { titles: string[] };
export type EditorPassageProjection = Pick<SearchState, 'results' | 'coverage' | 'partial'> & {
    loadOutlines(read: ReadOutline, current: () => boolean, publish: (progress: OutlineProgress) => void): Promise<void>;
};
export function projectEditorPassages(payload: Record<string, unknown>, indexes: readonly PassageIndex[],
    query: string, generation: number): EditorPassageProjection;
export function projectEditorDocuments(payload: Record<string, unknown>, indexes: readonly PassageIndex[],
    generation: number): Pick<SearchState, 'results' | 'coverage' | 'partial'>;
