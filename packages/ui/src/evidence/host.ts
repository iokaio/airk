// SPDX-License-Identifier: Apache-2.0
// What the shared Workbench asks of the browser or of VS Code. A host moves
// requests and replies. It never ranks, filters, counts or merges.
import type { ExpressionFields, ExpressionReply, ExpressionRequest } from './expression';
import type {
  ChangeSubject, DocumentLocation, EvidenceBase, EvidenceReadReply, EvidenceReadRequest, HitKind, Location,
  LocationRequest, LocationTreeReply, LocationTreeRequest, MatchMode, ProfileFocus, ReadContext, RelationshipFocus,
  ResultFilters, ResultOrder, SearchInput,
} from './wire';

export type HostReply<T> =
  | { kind: 'ok'; value: T }
  /** `details`, `retryAfterMs` and `context` as the service sent them. */
  | { kind: 'refused'; code: string; message: string; retryable: boolean; retryAfterMs?: number; details?: unknown; context?: ReadContext }
  /** This service does not offer the operation yet. */
  | { kind: 'not_served' }
  /** A reply that began as a success and cannot be read to its end: access was lost while it was delivered. */
  | { kind: 'cut_off' }
  /** The session is over, or another one took its place. Also a 401 whose body cannot be read. */
  | { kind: 'signed_out' }
  /** The service did not answer. */
  | { kind: 'unreachable' }
  /** The caller's signal ended the request. */
  | { kind: 'cancelled' };
export type HostFailure = Exclude<HostReply<never>, { kind: 'ok' }>;

/** `primary` is the folder's own root. A root that is neither primary nor has an alias cannot be named in a request. */
export type SourceRoot = { id: string; primary: boolean; alias: string | null; path: string };
/** `complete` is false when the host did not read every root of the folder. */
export type FolderScope = { id: string; name: string; roots: readonly SourceRoot[]; complete: boolean };
export type GroupRule = { at: Location; mode: 'subtree' | 'repository' | 'exclude' };
/** `complete` is false unless `rules` is every rule of the group at one revision of its scope. */
export type GroupScope = { id: string; name: string; rules: readonly GroupRule[]; needs_review: boolean; complete: boolean };
export type ScopeList = {
  folders: readonly FolderScope[]; groups: readonly GroupScope[];
  /** False when the catalog has more than the host read. */
  complete: boolean;
};
/** `id` null creates a group. */
export type GroupDraft = { id: string | null; name: string; rules: readonly GroupRule[] };

/** `asked`: sent, but no job is acknowledged yet. `unknown`: the answer to that request was lost, so a job may or may not run. */
export type RefreshState = 'waiting' | 'asked' | 'queued' | 'running' | 'done' | 'failed' | 'cancelled' | 'unknown';
export type RefreshPhase =
  | 'starting' | 'discovering' | 'extracting' | 'preparing' | 'publishing' | 'embedding' | 'verifying' | 'recovering' | 'retiring' | 'finished';
export type RefreshFolder = {
  id: string; job_id: string | null; state: RefreshState;
  /** From an observation of this job's own attempt, or null. Never taken from another job, never completed. */
  phase: RefreshPhase | null; processed: number | null; total: number | null; paused: boolean; stalled: boolean;
  work?: string | null; canStop?: boolean | null; unit?: string | null; activity?: string | null; elapsedMs?: number | null; idleMs?: number | null;
};
export type RefreshProgress = {
  folders: readonly RefreshFolder[];
  /** `refused` when the service would not cancel a job. That job goes on and is followed to its end. */
  cancel: 'none' | 'requested' | 'refused';
};
export type RefreshOutcome = {
  /** `publication` is null when the job succeeded but its record names no published revision. */
  finished: readonly { index_id: string; job_id: string; attempt: number; publication: string | null; work?: string | null }[];
  /** `code` is the service's own reason for a failure. The views turn it into words. */
  failed: readonly { id: string; reason: 'failed' | 'cancelled' | 'unknown'; code: string | null }[];
};
export type RefreshWatch = {
  onProgress(progress: RefreshProgress): void;
  /** Ends the watching only. A job that the service accepted goes on. */
  signal: AbortSignal;
  /** The user cancelled. Ask for no further job, cancel each accepted one, also one that is acknowledged later. */
  cancel: AbortSignal;
  /** The last progress of a watch that ended. Follow its jobs and ask only for the folders that still wait. */
  from?: RefreshProgress;
};

/** `path` is the absolute path of the file on this computer. */
export type OriginalTarget = { at: Location; path: string; location: DocumentLocation | null };
/** `reason` is a sentence for the user. */
export type OpenOutcome = { opened: true } | { opened: false; reason: string };

export type Tab = 'overview' | 'find' | 'map';
export type Opening = {
  tab?: Tab;
  /** Null keeps the question and asks for a location. */
  base?: EvidenceBase | null;
  locations?: LocationRequest;
  /** Runs in Find. */
  search?: SearchInput | null;
  /** Runs in Map change. */
  target?: ChangeSubject;
  /** VS Code: what the saved index covers when the buffer has unsaved changes. */
  note?: string;
};
/** The file of the active editor as an indexed location. `unsaved`: its buffer differs from the file on the disk. */
export type ActiveSource = { at: Location; unsaved: boolean };

export const PAGE_SIZES = [4, 8, 12, 20] as const;
export type PageSize = (typeof PAGE_SIZES)[number];
export type Shell = 'powershell' | 'posix';
export type Preferences = { per_page_find: PageSize; per_page_map: PageSize; shell: Shell };

/**
 * The reply when it says that access is over: the session ended, the reply was cut off, or the locations are no longer
 * available. A host passes such a reply on at once, from whichever part of a call it came.
 */
export const accessEnd = (reply: HostReply<unknown>): HostFailure | null =>
  reply.kind === 'signed_out' || reply.kind === 'cut_off' || reply.kind === 'refused' && (['scoped_read_unavailable', 'read_interrupted'].includes(reply.code)
    || reply.code === 'read_context_changed' && (reply.details as { what?: unknown } | undefined)?.what === 'scope') ? reply : null;

export const SAVED_VIEW = 'airk.workbench-view/3';
/** Where the user was in one tab. Row numbers count from 0 and mean something only at the revisions of `context`. */
export type Position = {
  context: ReadContext;
  /** `other`: a source that is no row of the list was open. */
  opened: number | 'other' | null; checked: number[] | null; pages: number; scroll: number;
};
/**
 * What a host keeps while the user reads Help or a source: the question, the choices, the revisions and the
 * positions of the chosen rows. `locations` are the places that the user chose to search. No result, path of a
 * result, hash, locator, name of a target, excerpt or page token is in it.
 */
export type SavedView = {
  schema: typeof SAVED_VIEW;
  tab: Tab; base: EvidenceBase | null; locations: LocationRequest;
  overview: { focus: ProfileFocus | null };
  /** `limit` null is the user's page size. A number came with an opening. */
  find: { query: string; asked: string | null; match: MatchMode; kind: HitKind | null; order: ResultOrder; limit: number | null; detail: boolean; expression?: SavedExpression };
  map: { query: string; asked: string | null; change: boolean; focus: RelationshipFocus | null; order: ResultOrder };
  filters: ResultFilters;
  /** For each tab that had an answer. A read with its context answers the same evidence or says that it changed. */
  positions: { [Name in Tab]?: Position };
  /** The tabs whose last question came from a reply, so that it is not in here. */
  unkept: readonly Tab[];
};

/** The expression draft and submitted fields belong to the same private view as the plain question. */
export type SavedExpression = {
  mode: 'plain' | 'expression';
  draft: string;
  fields: ExpressionFields | null;
};

export interface EvidenceHost {
  readonly kind: 'browser' | 'editor';
  readonly shell: Shell;
  read(request: EvidenceReadRequest, signal: AbortSignal): Promise<HostReply<EvidenceReadReply>>;
  tree(request: LocationTreeRequest, signal: AbortSignal): Promise<HostReply<LocationTreeReply>>;
  expression(request: ExpressionRequest, signal: AbortSignal): Promise<HostReply<ExpressionReply>>;
  scopes(signal: AbortSignal): Promise<HostReply<ScopeList>>;
  saveGroup(draft: GroupDraft, signal: AbortSignal): Promise<HostReply<{ name: string }>>;
  /** Indexes whole folders and answers when every job has ended. */
  refresh(folderIds: readonly string[], watch: RefreshWatch): Promise<HostReply<RefreshOutcome>>;
  /** Check `signal` before each step that the user can notice: it ends when access is lost. */
  openOriginal(target: OriginalTarget, signal: AbortSignal): Promise<OpenOutcome>;
  copy(text: string, signal: AbortSignal): Promise<boolean>;
  /** A bundled topic ID; '' is Help home. */
  openHelp(topic: string): void;
  navigate(to: 'add-folder' | 'folders' | 'groups' | 'diagnostics'): void;
  /** Validated by the shared code, so a host returns what it stored. */
  loadState(): unknown;
  saveState(state: SavedView): void;
  /** Removes every view that this host keeps, of this visit and of earlier ones. */
  clearState(): void;
  loadPreferences(): unknown;
  savePreferences(preferences: Preferences): void;
  /** Read when "Where to search" opens. Null when no indexed file is active. */
  activeSource?(): ActiveSource | null;
}
