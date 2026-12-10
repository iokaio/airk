// SPDX-License-Identifier: Apache-2.0
// Window scope and shared evidence types used by the Workbench and browser Admin.
export interface CapturedLifecycleResponse {
    capturedAt:number; qualification:'historical_native_lifecycle_response';
    runtime:{installDir:string;controlDir:string;runtimeSha256:string}; namespace:string;
    before_health:Record<string,unknown>|null; force:boolean; response:Record<string,unknown>;
}

export type AgentEntryStatus = 'stdio_retired' | 'stdio_missing_command' | 'https_unknown_connection' | 'https_endpoint_mismatch' | 'https_helper_missing' | 'ok';

export interface AgentConfigFinding {
    readonly agent: string;
    readonly label: string;
    readonly file: string;
    /** `project`: a recognized file under a project folder; `user`: the agent's user-level configuration. */
    readonly scope?: 'project' | 'user';
    readonly serverKey?: string;
    readonly containerPath?: readonly string[];
    readonly command?: string;
    readonly url?: string;
    readonly connectionId?: string;
    /** Project folder recorded by the entry (`--root`) or the reconnect ledger. */
    readonly root?: string;
    readonly collection?: string;
    readonly problem: Exclude<AgentEntryStatus, 'ok'> | 'unreadable';
    readonly detail?: string;
    /** Captured before the installation that this entry referenced was replaced. */
    readonly ledger?: boolean;
}

export type ConnectionState = 'connecting' | 'ready' | 'degraded' | 'disconnected' | 'incompatible' | 'untrusted';

export type IndexState = 'not_registered' | 'not_indexed' | 'indexing' | 'available' | 'unavailable' | 'unknown';

export type FreshnessState = 'unregistered' | 'unavailable' | 'idle' | 'pending' | 'running' | 'paused' | 'blocked' | 'failed' | 'unknown';

export type SemanticState = 'pending' | 'partial' | 'ready' | 'failed' | 'disabled' | 'unavailable' | 'unknown';

export type EvidenceClass = 'E1' | 'E2' | 'E3' | 'E4';

export type LiveCheck = 'matches_index' | 'changed_since_index' | 'not_saved' | 'missing' | 'outside_workspace' | 'unchecked';

export interface ProjectSummary {
    readonly project: string;
    readonly collection: string;
    readonly name: string;
    readonly root: string;
    readonly current: boolean;
    readonly paused?: boolean;
    readonly watching?: boolean;
    readonly publication?: string;
    readonly indexedFiles?: number;
    readonly semanticCompleted?: number;
    readonly semanticSelected?: number;
    readonly discoveryState?: string;
    readonly semantic?: SemanticState;
    readonly semanticReadiness?: Record<string, unknown>;
    readonly legacyAdoption?: Record<string, unknown>;
    readonly indexState?: string;
    readonly jobState?: string;
    readonly jobKind?: string;
    readonly phase?: string;
    readonly observedAt?: number;
    /** Current or latest job and the queued job of the native Progress read (U103). */
    readonly jobId?: string;
    readonly pendingJobId?: string;
    readonly pendingJobState?: string;
    /** Counters of the sampled attempt (`WorkProgress.committed_changes` / `captured_files`). */
    readonly committedChanges?: number;
    readonly capturedFiles?: number;
}

export interface StatusSummary {
    readonly nativeFailure?: Record<string, unknown>;
    /** Independent member observations; their counts are sums, never unique-source counts. */
    readonly combined?: {
        readonly available: number; readonly total: number; readonly partial: boolean;
        readonly countsQualifier: string;
        readonly members: readonly { indexId: string; outcome: string; status: StatusSummary }[];
        readonly publicationVector?: Record<string, unknown>;
        readonly nativeResult: Record<string, unknown>;
    };
    readonly indexState: IndexState;
    readonly indexError?: string;
    readonly publication?: string;
    readonly files?: number;
    readonly chunks?: number;
    readonly vectors?: number;
    readonly discoveryState?: string;
    readonly semantic: SemanticState;
    readonly semanticReadiness?: Record<string, unknown>;
    readonly legacyAdoption?: Record<string, unknown>;
    readonly semanticCompleted?: number;
    readonly semanticSelected?: number;
    readonly freshness: FreshnessState;
    readonly liveSourceVerified?: boolean;
    readonly vectorsEnabled?: boolean;
    readonly localModelReady?: boolean;
    readonly versionsMatch?: boolean | null;
    readonly runtimeVersions?: readonly FactRow[];
    readonly workPhase?: string;
    readonly workPaused?: boolean;
    /** Job state and counters of the status reply's `work.progress` observation. */
    readonly workJobState?: string;
    readonly workCommitted?: number;
    readonly workCaptured?: number;
    /** The complete native `work` observation (for example with `index_read_unavailable`). */
    readonly work?: Record<string, unknown>;
    /** (U108) The service's configured query concurrency (airk_status `query_concurrency`): index reads run at once. */
    readonly queryConcurrency?: number;
    readonly observedAt: number;
    /** Independent time for retained runtime/configuration details; not scalar cache age. */
    readonly detailsObservedAt?: number;
}

export function scopeSpansIndexes(summary: { readonly active: boolean; readonly indexIds?: readonly string[] } | undefined): boolean {
    return !!summary?.active && (summary.indexIds?.length ?? 0) > 1;
}

export interface SearchScopeSummary {
    /** The service advertises `window-scope/1`. */
    readonly available: boolean;
    readonly active: boolean;
    /** A read was refused `scoped_read_unavailable` (or the remembered choice could not be applied): reselect. */
    readonly outOfDate: boolean;
    /** A choice is remembered for this workspace. */
    readonly remembered: boolean;
    /** Index set and index names (or IDs) of the granted scope. */
    readonly label?: string;
    readonly indexIds?: readonly string[];
    readonly projectIds?: readonly string[];
    readonly scopeIdentity?: string;
    readonly catalogRevision?: number;
    /** How Explorer reads this window's index when no scope was chosen (U103). Absent until resolved. */
    readonly route?: ReadRouteView;
    /** (U104) The granted scope is the automatic one for this window's index (present only when true). */
    readonly automatic?: boolean;
}

export interface OpenDefaultSelection {
    /** The catalog revision the selection was resolved at, before the read was sent. */
    readonly revision: number;
    readonly indexes: readonly string[];
    readonly projects: readonly string[];
    readonly via: Readonly<Record<string, readonly string[]>>;
}

export interface ReadRouteView {
    readonly state: 'checking' | 'scope' | 'workspace' | 'binding' | 'not_readable' | 'cleared' | 'failed';
    readonly automatic?: boolean;
    readonly workspace?: string;
    readonly workspaceDefault?: string;
    readonly indexId?: string;
    readonly indexName?: string;
    readonly code?: string;
    readonly message?: string;
}

export interface HitView {
    readonly indexId?: string;
    readonly projectIds?: readonly string[];
    readonly ref: string;
    readonly path: string;
    readonly startLine: number;
    readonly endLine: number;
    readonly text: string;
    readonly truncated: boolean;
    readonly contentHash: string;
    readonly evidenceClass: EvidenceClass;
    readonly location?: string;
}

export interface SearchScoringView {
    readonly message: string;
    readonly scores?: readonly { readonly ordinaryRank: number; readonly score: number;
        /** Present when the passage was scored on its first N tokens. */
        readonly scoredPassageTokens?: number }[];
}

export function orderSearchHitsByRank<T>(hits: readonly T[], ranks: readonly number[] | undefined, ordinary: boolean): readonly T[] {
    if (ordinary || !ranks?.length) return hits;
    return [...ranks.map(rank => hits[rank - 1]), ...hits.slice(ranks.length)];
}

export interface SearchResultView {
    readonly scoring?: SearchScoringView;
    /** Complete canonical response, including every member's receipt and failures. */
    readonly nativeResult?: Record<string, unknown>;
    readonly query: string;
    readonly appliedMode: string;
    readonly ordering: 'index_identity' | 'fused_rank' | 'unknown';
    readonly returned: number;
    readonly limit: number;
    readonly truncated: boolean;
    readonly publication?: string;
    readonly semantic?: SemanticState;
    readonly hits: readonly HitView[];
    readonly warnings: readonly string[];
}

export interface PassageView {
    readonly ref: string;
    readonly path: string;
    readonly startLine: number;
    readonly endLine: number;
    readonly text: string;
    readonly truncated: boolean;
    readonly publication?: string;
}

export interface ProvenanceView { readonly producer: string; readonly basis?: string; readonly coverage?: string }

export interface FactItemView {
    readonly indexId?: string;
    readonly projectIds?: readonly string[];
    readonly ref?: string;
    readonly path: string;
    readonly startLine?: number;
    readonly endLine?: number;
    readonly kind: string;
    readonly name: string;
    readonly signature?: string;
    readonly qualifiedName?: string;
    /** Handle for a native symbol id; pass it back to inspect relationships. */
    readonly symbolRef?: string;
    readonly evidenceClass: EvidenceClass;
    readonly basis?: string;
    readonly producer?: string;
    readonly resolution?: string;
    readonly target?: string;
    readonly heading?: readonly string[];
    /** Original document location (page, slide, sheet row) when the citation is not plain lines. */
    readonly location?: string;
    readonly detail?: string;
}

export interface FactListView {
    readonly nativeResult?: Record<string, unknown>;
    /** Complete independent native pages retained when the UI appends results. */
    readonly nativePages?: readonly Record<string, unknown>[];
    readonly nativeFailure?: boolean;
    readonly tool: string;
    readonly items: readonly FactItemView[];
    readonly returned: number;
    readonly limit: number;
    readonly truncated: boolean;
    readonly publication?: string;
    /** Continuation handle when AIRK returned a cursor; absent for tools without cursors. */
    readonly more?: string;
    readonly provenance: readonly ProvenanceView[];
    readonly notes: readonly string[];
}

export function appendFactPage(previous: FactListView, next: FactListView): FactListView {
    const pages = [...(previous.nativePages ?? (previous.nativeResult ? [previous.nativeResult] : [])),
        ...(next.nativePages ?? (next.nativeResult ? [next.nativeResult] : []))];
    return { ...next, items: [...previous.items, ...next.items], returned: previous.returned + next.returned,
        provenance: [...previous.provenance, ...next.provenance], notes: [...new Set([...previous.notes, ...next.notes])],
        ...(previous.nativeFailure || next.nativeFailure ? { nativeFailure: true } : {}),
        ...(pages.length ? { nativePages: pages } : {}) };
}

export interface InspectView {
    readonly nativeResult?: Record<string, unknown>;
    readonly nativeFailure?: boolean;
    readonly ref: string;
    readonly path: string;
    readonly startLine: number;
    readonly endLine: number;
    readonly contentHash: string;
    readonly publication?: string;
    readonly live: LiveCheck;
    readonly liveMessage: string;
    readonly language?: string;
    readonly parseStatus?: string;
    readonly lineBasis?: string;
    readonly extractionMethod?: string;
    readonly indexedLines?: number;
    readonly sourceBytes?: number;
    readonly chunks?: number;
    readonly facts?: number;
    readonly sourceRoot?: string;
    readonly sourceVerification?: Record<string, unknown>;
    readonly legacySavedEvidence?: Record<string, unknown>;
    readonly legacyAvailabilityMessage?: string;
}

export type CitationStatus = 'valid' | 'changed_since_index' | 'not_saved' | 'missing' | 'not_found' | 'line_out_of_range' | 'outside_collection' | 'unchecked';

export interface CitationResult {
    readonly text: string;
    readonly path: string;
    readonly startLine: number;
    readonly endLine: number;
    readonly status: CitationStatus;
    readonly message: string;
    readonly ref?: string;
}

export interface CitationCheckView {
    readonly sourceVerifications?: readonly { path: string; receipt: Record<string, unknown> }[];
    /** False when the text contains no supported citation: prose alone is never a pass. */
    readonly supported: boolean;
    readonly citations: readonly CitationResult[];
    /** True when more citations were present than one check examines. */
    readonly limited: boolean;
    readonly publication?: string;
}

export type FactRow = readonly [string, string];

export interface ProjectWorkView {
    readonly current: boolean;
    readonly worker: 'connected' | 'unavailable' | 'restarting' | 'unknown';
    readonly observedAt?: number;
    readonly phase?: string;
    readonly elapsedMs?: number;
    readonly phaseElapsedMs?: number;
    readonly lastAdvanceMs?: number;
    readonly captured?: number;
    readonly extracted?: number;
    readonly prepared?: number;
    readonly committed?: number;
    readonly publications?: number;
    readonly verified?: number;
    readonly total?: number;
    readonly semanticUnits?: number;
    readonly wait: string;
    readonly phaseTimes: readonly FactRow[];
}

export const WORK_ACTIONS = ['index', 'pause', 'resume', 'watch_on', 'watch_off', 'retry', 'cancel'] as const;

export type WorkAction = typeof WORK_ACTIONS[number];

export interface ParsedCitation { readonly text: string; readonly path: string; readonly startLine: number; readonly endLine: number; readonly absolute: boolean }

const CITATION = /(?<![\w@.\\/-])((?:[A-Za-z]:[\\/]|\/)?(?:[\w@.-]+[\\/])*[\w@.-]+\.[A-Za-z0-9]+)(?::(\d{1,7})(?:\s*[-–]\s*(\d{1,7}))?|#L(\d{1,7})(?:-L?(\d{1,7}))?)/g;

export function parseCitations(text: string, limit = 50): { citations: ParsedCitation[]; limited: boolean } {
    const seen = new Set<string>(), citations: ParsedCitation[] = [];
    let limited = false;
    const input = text.slice(0, 65536);
    for (const match of input.matchAll(CITATION)) {
        const at = match.index ?? 0;
        // Skip anything inside a URL ("https://host/path/file.ts:3").
        if (/[a-z][a-z0-9+.-]*:\/\/\S*$/i.test(input.slice(Math.max(0, at - 200), at))) { continue; }
        const raw = match[1].replaceAll('\\', '/');
        const start = Number(match[2] ?? match[4]), end = Number(match[3] ?? match[5] ?? start);
        if (!start) { continue; }
        const absolute = /^([A-Za-z]:\/|\/)/.test(raw) || raw.split('/').includes('..');
        const key = `${raw}:${start}:${end}`;
        if (seen.has(key)) { continue; }
        if (citations.length >= limit) { limited = true; break; }
        seen.add(key);
        citations.push({ text: match[0], path: raw.replace(/^\.\//, ''), startLine: start, endLine: Math.max(start, end), absolute });
    }
    return { citations, limited };
}

type FieldSpec =
    | { readonly kind: 'string'; readonly max: number; readonly min?: number; readonly maxBytes?: number; readonly pattern?: RegExp; readonly optional?: boolean }
    | { readonly kind: 'int'; readonly min: number; readonly max: number; readonly optional?: boolean }
    | { readonly kind: 'bool'; readonly optional?: boolean }
    | { readonly kind: 'enum'; readonly values: readonly string[]; readonly optional?: boolean }
    /** A plain JSON object of bounded size; the host validates its schema again before use. */
    | { readonly kind: 'json'; readonly max: number; readonly optional?: boolean };

export const ADMIN_PAGES = ['overview', 'index-library', 'activity', 'agents', 'storage', 'recovery', 'service', 'logs', 'usage', 'search', 'help'] as const;

export type AdminPage = typeof ADMIN_PAGES[number];

export const LIBRARY_METHODS = ['page', 'detail', 'policy'] as const;

export const LIBRARY_KINDS = ['indexes', 'projects', 'memberships', 'sources'] as const;

export const AGENT_CLIENTS = ['claude', 'codex', 'vscode'] as const;

export type AgentClient = typeof AGENT_CLIENTS[number];

function valid(spec: FieldSpec, value: unknown): boolean {
    switch (spec.kind) {
        case 'string': return typeof value === 'string' && value.length >= (spec.min ?? 0) && value.length <= spec.max
            && (spec.maxBytes === undefined || new TextEncoder().encode(value).length <= spec.maxBytes)
            && !/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/.test(value) && (!spec.pattern || spec.pattern.test(value));
        case 'int': return typeof value === 'number' && Number.isSafeInteger(value) && value >= spec.min && value <= spec.max;
        case 'bool': return typeof value === 'boolean';
        case 'enum': return typeof value === 'string' && spec.values.includes(value);
        case 'json': {
            if (!value || typeof value !== 'object' || Array.isArray(value) || Object.getPrototypeOf(value) !== Object.prototype) { return false; }
            try { return new TextEncoder().encode(JSON.stringify(value)).length <= spec.max; } catch { return false; }
        }
    }
}
