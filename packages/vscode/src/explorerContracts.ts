// SPDX-License-Identifier: Apache-2.0
/** Complete host-captured native data; browser-safe DTO with no native client dependency. */
export interface RuntimeUpgradeProgress {
    readonly fromVersion: string;
    readonly toVersion: string;
    readonly stage: 'checking' | 'staging' | 'draining' | 'activating' | 'reconnecting' | 'rebuilding' | 'cleaning' | 'ready' | 'failed';
    readonly cleanBreak?:boolean;
    readonly clientCleanup?:Record<string,unknown>;
    readonly message: string;
    readonly startedAt: number;
    readonly updatedAt: number;
}
export interface CapturedLifecycleResponse {
    capturedAt:number; qualification:'historical_native_lifecycle_response';
    runtime:{installDir:string;controlDir:string;runtimeSha256:string}; namespace:string;
    before_health:Record<string,unknown>|null; force:boolean; response:Record<string,unknown>;
}
/** Optional repository guidance, shared by the UI and its copy action. */
export const AGENT_INSTRUCTION_FILES = {
    claude: { name: 'Claude Code', file: 'CLAUDE.md' },
    codex: { name: 'Codex', file: 'AGENTS.md' },
    copilot: { name: 'GitHub Copilot', file: '.github/copilot-instructions.md' },
} as const;
/** Classification of one recognized AIRK entry in an agent configuration.
 * Every stdio entry is retired: the native runtime refuses stdio MCP. */
export type AgentEntryStatus = 'stdio_retired' | 'stdio_missing_command' | 'https_unknown_connection' | 'https_endpoint_mismatch' | 'https_helper_missing' | 'ok';
/** One problem in a recognized AIRK entry of a project or user-level agent
 * configuration (`agents.configHealth`, Explorer alerts). `unreadable` names a
 * present file that could not be read or parsed, so its entries could not be checked. */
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
export interface AgentConfigHealthView {
    readonly project: string;
    /** Project-relative configuration files that were present and parsed. */
    readonly checked: readonly string[];
    readonly findings: readonly AgentConfigFinding[];
}
/** Typed outcome of Reconnect for one entry. AIRK never claims a running client reconnected. */
export interface AgentReconnectResult {
    readonly agent: string;
    readonly label: string;
    readonly file: string;
    readonly serverKey: string;
    readonly root?: string;
    readonly status: 'complete' | 'awaiting_host_reconnect' | 'awaiting_index' | 'blocked_unknown_owner' | 'blocked_client_compatibility' | 'recovery_required';
    readonly detail?: string;
    /** The exact action the user takes in that client, for `awaiting_host_reconnect`. */
    readonly hostAction?: string;
}
/** Proactive agent-configuration alert shown in Explorer, the status bar and a notification. */
export interface AgentConfigAlerts {
    readonly digest: string;
    readonly checkedAt: number;
    /** At most 32 findings; `total` counts all of them. */
    readonly findings: readonly AgentConfigFinding[];
    readonly total: number;
    readonly reconnecting?: boolean;
    readonly results?: readonly AgentReconnectResult[];
}
export const AIRK_AGENT_INSTRUCTIONS = [
    '## Using AIRK',
    '',
    '- **Discover AIRK MCP before repository exploration.** Check available tools, including deferred tool discovery when supported, for the `airk` server (often exposed as `mcp__airk__*`); call its `index_status` tool to confirm availability, project binding, freshness and coverage. If absent or failing, inspect the relevant agent configuration (`.codex/config.toml`, `.mcp.json`, or `.vscode/mcp.json`), report the specific limitation briefly, and continue with local tools. Configuration alone does not prove tool access; do not change it without a task requirement.',
    '- **Use available AIRK tools for scoped repository search and code/document navigation.** Read affected source, contracts and tests first. Use `rg` or equivalent local tools for live verification and fallback searches when AIRK is unavailable or its coverage is insufficient. Expand only for a concrete dependency, ambiguity or failure. Do not preload manuals or reread unchanged material already understood.',
].join('\n');
// Pure, versioned contracts between the extension host and the AIRK Explorer webview.
// No Node, vscode or host imports: the webview bundle and the host share this file.
import type { Availability } from './explorerFeatures';
import type { DraftKind, ProposalOutcome, ProposalReceipt } from './explorerDrafts';
import type { ExplorerError, ExplorerErrorCode } from './explorerErrors';
import { ROUTE_KEYS } from './explorerRoutes';
import { parsePilotRequest } from './uiPilotContract';
import { ADMIN_UI_PAYLOAD_BYTES, parseAdminUiRequest } from './adminUiContract';
import type { CatalogView } from './indexingCatalog';

export const MESSAGE_VERSION = 1;
/** Fixed public destinations for user-clicked About links; never agent-supplied URLs. */
export const ABOUT_LINKS = {
    website: { title: 'AIRK at ioka.io', url: 'https://ioka.io/airk' },
    repository: { title: 'Source repository', url: 'https://github.com/iokaio/airk' },
    issues: { title: 'Report an issue on GitHub', url: 'https://github.com/iokaio/airk/issues' },
    contribute: { title: 'Contribute to AIRK', url: 'https://github.com/iokaio/airk/blob/main/CONTRIBUTING.md' },
    ioka: { title: 'Ioka', url: 'https://ioka.io/' },
    discord: { title: 'Join the Ioka Discord community', url: 'https://discord.gg/sJase5FbE' },
    munarium: { title: 'Munarium', url: 'https://github.com/iokaio/munarium' },
    inspiration: { title: 'Inspiration and independent implementation', url: 'https://github.com/iokaio/airk/blob/main/docs/inspiration.md' },
    license: { title: 'Apache 2.0 license', url: 'https://github.com/iokaio/airk/blob/main/LICENSE' },
    notices: { title: 'Third-party notices', url: 'https://github.com/iokaio/airk/blob/main/THIRD_PARTY_NOTICES.md' },
} as const;

// ---- Shared state vocabulary (design §9.2). Words are used identically on every screen.
export type ConnectionState = 'connecting' | 'ready' | 'degraded' | 'disconnected' | 'incompatible' | 'untrusted';
export type IndexState = 'not_registered' | 'not_indexed' | 'indexing' | 'available' | 'unavailable' | 'unknown';
/** Native scheduler freshness (airk_status.freshness.state); never proof that live source bytes match. */
export type FreshnessState = 'unregistered' | 'unavailable' | 'idle' | 'pending' | 'running' | 'paused' | 'blocked' | 'failed' | 'unknown';
export type SemanticState = 'pending' | 'partial' | 'ready' | 'failed' | 'disabled' | 'unavailable' | 'unknown';
/** E1 indexed text, E2 syntax fact, E3 rule observation, E4 provider-asserted (design §9.1). */
export type EvidenceClass = 'E1' | 'E2' | 'E3' | 'E4';
export type SearchMode = 'policy' | 'lexical' | 'vector' | 'hybrid';
export type LiveCheck = 'matches_index' | 'changed_since_index' | 'not_saved' | 'missing' | 'outside_workspace' | 'unchecked';

/** A registered project as observed through the cached native console page. */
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

/** Published readiness of the bound project from airk_status; absent fields stay unknown. */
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

export interface ConnectionCheck {
    phase: 'preparing' | 'checking' | 'verified' | 'failed'; checkedAt?: number; tools?: string[]; error?: string;
    startedAt?: number; message?: string; project?: string; handshakeMs?:number;
    indexState?: 'not_indexed' | 'unavailable' | 'unknown' | 'published';
}
export interface ExplorerViewState {
    /** Bundled read-only shared presentation pilot; no new native authority. */
    readonly pilot?: { readonly epoch: number; readonly available: boolean };
    readonly adminManagement?: { readonly epoch: number; readonly available: boolean };
    readonly revision: number;
    readonly extensionVersion: string;
    readonly workbenchVisible?: boolean;
    readonly extensionUpdate?: { readonly runningVersion: string; readonly installedVersion: string };
    readonly connectionCheck?: ConnectionCheck;
    readonly startup?: { readonly message: string; readonly startedAt: number; readonly failed?: boolean };
    readonly runtimeUpgrade?: RuntimeUpgradeProgress;
    /** Broken or retired AIRK agent entries found in project or user-level configuration. */
    readonly agentConfigAlerts?: AgentConfigAlerts;
    readonly trusted: boolean;
    /** Actual editor trust, separate from disposed/revoked client authority. Absent is unknown. */
    readonly workspaceTrusted?: boolean;
    readonly nativeExecutionEnabled?: boolean;
    readonly connection: ConnectionState;
    readonly projects: readonly ProjectSummary[];
    readonly projectsObservedAt?: number;
    readonly selectedProject?: string;
    /** Last selected source file for this project, independent of editor focus. */
    readonly sourceFile?: string;
    /** Changes whenever project or launcher binding changes. */
    readonly selectionEpoch?: number;
    readonly status?: StatusSummary;
    readonly features: Readonly<Record<string, Availability>>;
    readonly notice?: ExplorerError;
    /** Exact notices hidden by this workspace's local presentation preference. */
    readonly dismissedNotices?: readonly string[];
    /** Last outcome code from the shared control plane (native ServiceError codes pass through). */
    readonly controlMessage?: string;
    /** More registered projects exist beyond the cached page shown. */
    readonly moreProjects?: boolean;
    /** Present while a Management tab is open; built from the shared console state. */
    readonly management?: ManagementView;
    readonly indexing?: CatalogView;
    /** This window's local folders (file scheme), for "Create an index for this folder" (U97). */
    readonly workspaceFolders?: readonly string[];
    /** Agent drafts waiting in this window's Suggestions Inbox (summaries only; bodies are fetched on review). */
    readonly suggestions?: SuggestionsView;
    /** This window's search scope (U77, W4), shown in the Overview and Search headers. */
    readonly searchScope?: SearchScopeSummary;
}

/** (U107) Whether the window's granted search scope spans several indexes, so `limit_per_index` applies. */
export function scopeSpansIndexes(summary: { readonly active: boolean; readonly indexIds?: readonly string[] } | undefined): boolean {
    return !!summary?.active && (summary.indexIds?.length ?? 0) > 1;
}

/** The window search scope as the headers show it. While `active`, Explorer reads run under it. */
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

/** The read route of this window's index. `scope`: under a window scope (chosen, or automatic for
 * the workspace index); `binding`: a project the catalog does not list (legacy); `not_readable`:
 * the index is in no index set, so reads need "Make readable" in AIRK Admin; `cleared`: the user
 * cleared the scope; `failed`: the catalog could not be read (code kept). */
/** The catalog-resolved selection a stored workspace default reads (WindowScope.openDefaultSelection):
 * its direct indexes plus the scoped members of its index sets, the sets as Projects, and for each
 * index reached only through sets, the sets that grant it. */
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

/** One Inbox card. Duplicates by destination and title collapse into one card with a count. */
export interface SuggestionCard {
    readonly id: string;
    readonly kind: DraftKind;
    readonly title: string;
    /** Self-reported by the agent; never authenticated. */
    readonly client: string;
    readonly receivedAt: number;
    readonly expiresAt: number;
    readonly status: 'pending_review' | 'applied' | 'rejected' | 'deferred' | 'expired' | 'conflicted';
    readonly destination: string;
    readonly warnings: readonly string[];
    readonly duplicates: number;
    readonly summary: string;
}
export interface SuggestionsView { readonly open: number; readonly cards: readonly SuggestionCard[]; readonly hidden: number }

/** One search hit. `ref` is an opaque host-issued handle; the webview never sends paths back. */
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
/** The admitted scoring display. The original retrieval view carries the passages and locators. */
export interface SearchScoringView {
    readonly message: string;
    readonly scores?: readonly { readonly ordinaryRank: number; readonly score: number }[];
}

/** The scored prefix contains only positions in the ordinary results. */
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
/** Window-session state only; never written to workspace storage. */
export interface SearchForm { query: string; mode: SearchMode; pathPrefix: string; limit: number; maxBytes: number; fullChunks: boolean;
    /** (U107) Max results per index (`limit_per_index`, 1–100); only while the search scope spans several indexes. */
    limitPerIndex?: number }
export interface SearchSessionView {
    readonly nativeFailure?: Record<string, unknown>;
    readonly project: string;
    readonly selectionEpoch: number;
    readonly form: SearchForm;
    readonly page: number;
    readonly result?: SearchResultView;
    readonly resultStale?: boolean;
    readonly busy: boolean;
    readonly error?: string;
    readonly failure?: ExplorerError;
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
export interface OpenSourceResult { readonly live: LiveCheck; readonly opened: boolean; readonly message: string;readonly nativeResult?:Record<string,unknown> }

/** Who produced a fact and what that producer covers (verbatim from AIRK). */
export interface ProvenanceView { readonly producer: string; readonly basis?: string; readonly coverage?: string }
/** One structural or document fact with its cited location. Handles are opaque and host-issued. */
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

/** Append only a host-validated page. Each native page remains a self-contained
 * result with its original member receipts and relative reference pointers. */
export function appendFactPage(previous: FactListView, next: FactListView): FactListView {
    const pages = [...(previous.nativePages ?? (previous.nativeResult ? [previous.nativeResult] : [])),
        ...(next.nativePages ?? (next.nativeResult ? [next.nativeResult] : []))];
    return { ...next, items: [...previous.items, ...next.items], returned: previous.returned + next.returned,
        provenance: [...previous.provenance, ...next.provenance], notes: [...new Set([...previous.notes, ...next.notes])],
        ...(previous.nativeFailure || next.nativeFailure ? { nativeFailure: true } : {}),
        ...(pages.length ? { nativePages: pages } : {}) };
}

/** One file's indexed record compared with its saved bytes (Evidence › Inspector). */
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

export type WorkspaceFileKind = 'plans' | 'strategies' | 'recipes';
export interface WorkspaceFilesView {
    readonly kind: WorkspaceFileKind;
    readonly workspace: string;
    readonly roots: readonly { id: string; name: string }[];
    readonly base: string;
    readonly directory: string;
    readonly entries: readonly { name: string; path: string; directory: boolean }[];
    readonly more?: number;
    readonly missing: boolean;
}

// ---- Management (shared Service Console controller, organized into tabs).
/** A labeled observation; values are already formatted text. Unknown stays "Not observed". */
export type FactRow = readonly [string, string];
/** Fenced native work sample. Source counters describe one attempt; semantic units may include retained work. */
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
export interface ProjectHealthView {
    readonly routineWork?: boolean;
    readonly severity: 'ok' | 'info' | 'warn' | 'error';
    readonly title: string;
    readonly detail: string;
    readonly action?: 'restartProject' | 'resume' | 'retryJob' | 'inspect' | 'enableSemantic' | 'retryRecovery';
    readonly actionLabel?: string;
    readonly reviewTab?: 'repair' | 'logs';
}
export interface ManagedProject {
    readonly monitoring?: { readonly state: 'observed' | 'pending' | 'stale' | 'not_monitored'; readonly reason?: string;
        readonly tracked: readonly string[]; readonly observed: readonly string[]; readonly omitted: readonly string[]; readonly limit: number };
    readonly health: ProjectHealthView;
    readonly work: ProjectWorkView;
    readonly lifecycle: string;
    readonly requests: readonly FactRow[];
    readonly events: readonly string[];
    readonly configuration: { readonly detail?: string; readonly configuredRetention?: string; readonly publishedRetention?: string; readonly state?: string; readonly pending: boolean; readonly failure?: string; readonly vectorsEnabled?: boolean; readonly requestedVectors?: boolean; readonly requestedDetail?: string };
    readonly storage: {
        readonly root?: string;
        readonly observedAt?: number;
        readonly usedBytes?: number;
        readonly reservedBytes?: number;
        readonly limitBytes?: number;
        readonly availableBytes?: number;
        readonly rows: readonly FactRow[];
    };
    readonly watchDiagnostics?: readonly FactRow[];
    readonly summary: ProjectSummary;
    readonly rows: readonly FactRow[];
    readonly activity: readonly FactRow[];
    readonly selected: boolean;
    readonly jobId?: string;
    readonly jobState?: string;
    readonly pendingJobId?: string;
    readonly configurationResult: boolean;
    readonly canDeleteDerived: boolean;
    readonly uncertainConfiguration: boolean;
}
export interface PlanItemView { readonly project: string; readonly phase: string; readonly action: string; readonly availability: string; readonly estimate: string; readonly source: string; readonly fallback: string; readonly result: string; readonly cleanup: string }
export interface PlanView {
    readonly outcome?: 'succeeded' | 'failed' | 'cleanup_pending' | 'incomplete';
    readonly id?: string;
    readonly preview?: string;
    readonly phase?: string;
    readonly rows: readonly FactRow[];
    readonly items: readonly PlanItemView[];
    readonly morePages: boolean;
    readonly paused: boolean;
    /** True only when every preview page was read and the plan is ready: approval is allowed. */
    readonly approvable: boolean;
}
export interface PendingIntentView { readonly id: string; readonly title: string; readonly unknown: boolean; readonly lifecycle: boolean; readonly forceAvailable: boolean }
export interface ManagementView {
    readonly runtimeDiagnostics?:{readonly capturedAt:number};
    readonly cleanBreakRebuild?:Record<string,unknown>;
    readonly capturedLifecycle?:CapturedLifecycleResponse;
    readonly capturedLifecycleUnavailable?:string;
    readonly busy: boolean;
    readonly connected: boolean;
    readonly checkedAt?: number;
    readonly trusted: boolean;
    readonly authority: string;
    readonly lifecycle?: string;
    readonly responseMode: string;
    readonly message?: string;
    /** Version from the service's own health observation; absent when not reported. */
    readonly serviceVersion?: string;
    readonly service: readonly FactRow[];
    readonly runtime: readonly FactRow[];
    readonly runtimeVersions: readonly FactRow[];
    readonly resources: readonly FactRow[];
    readonly inference: readonly FactRow[];
    /** Which lifecycle and runtime actions the console would currently accept. */
    readonly enabled: Readonly<Record<string, boolean>>;
    readonly projects: readonly ManagedProject[];
    readonly inactive: boolean;
    readonly morePages: boolean;
    readonly pageNote: string;
    readonly selectedCount: number;
    readonly plan?: PlanView;
    readonly pending: readonly PendingIntentView[];
    readonly events: readonly string[];
    readonly processEvents: readonly string[];
    readonly processLogStatus: string;
    readonly historyOmitted: boolean;
    /** The bounded snapshot left out some project configuration results. */
    readonly configurationResultsOmitted: boolean;
    readonly legacy?: { readonly rows: readonly FactRow[]; readonly canRemove: boolean; readonly reviewed: boolean; readonly receipts: readonly { id: string; phase: string; service: string }[] };
    readonly preview?: string;
    readonly includePaths: boolean;
}

/** Console action names the Explorer may send; identical to the console's own allowlist (tested). */
export const MANAGE_ACTIONS = [
    'copyRuntimeDiagnostics','openRuntimeDiagnostics','saveRuntimeDiagnostics',
    'copyLifecycle', 'openLifecycle', 'saveLifecycle',
    'reviewLegacyStartup', 'legacyStartupReceipts', 'removeLegacyStartup', 'copyLegacyStartup', 'registeredProjects', 'inactiveProjects', 'registerWorkspace',
    'refresh', 'connect', 'start', 'stop', 'restart', 'repairRuntime', 'upgradeRuntime', 'rollbackRuntime', 'resumeActivation', 'logs', 'resources', 'queryConcurrency',
    'responseMode', 'recoverLifecycle', 'abandonLifecycle', 'startEmbedding', 'stopEmbedding', 'forceEmbedding', 'firstPage', 'nextPage', 'morePlan',
    'refreshPlan', 'pausePlan', 'resumePlan', 'cancelPlan', 'approvePlan', 'previewReport', 'copyReport', 'openReport', 'saveReport', 'exportLogs', 'openRawLogs', 'saveRawLogs',
    'unregisterProject', 'previewCleanup', 'deleteDerived', 'inspect', 'index', 'pause', 'resume', 'restartProject', 'retryRecovery', 'watch', 'modelSetup', 'configureProject', 'copyConfiguration', 'enableSemantic', 'disableSemantic', 'configureDetail',
    'select', 'repair', 'resumeLegacyStartup', 'retryJob', 'cancelJob', 'retryIntent', 'forgetIntent', 'forceIntent',
] as const;
/** Existing AIRK commands that Management may open; each keeps its own dialogs and confirmations. */
/** Only commands the extension registers and contributes (serviceExtension.ts, package.json). */
export const MANAGE_COMMANDS = ['airk.setupAgent', 'airk.reconnectAgents', 'airk.manageVscodeMcp', 'airk.showExtensionOutput', 'airk.serviceStart'] as const;
/** Everyday index actions the Explorer offers (U103), each one `airk` command through the window session. */
export const WORK_ACTIONS = ['index', 'pause', 'resume', 'watch_on', 'watch_off', 'retry', 'cancel'] as const;
export type WorkAction = typeof WORK_ACTIONS[number];

/** One Explorer help topic, compiled from src/explorerHelp at build time and versioned with the VSIX. */
export interface HelpTopic {
    readonly id: string;
    readonly title: string;
    readonly route?: string;
    readonly area: string;
    /** From the feature manifest at build time: never claims a screen that is not shipped. */
    readonly applicability: 'implemented' | 'prototype_only' | 'unsupported' | 'disabled';
    readonly aliases: readonly string[];
    /** airk_help topic ids for engine-level detail (served by AIRK Retrieval, not proxied). */
    readonly relatedAirkHelp: readonly string[];
    /** Repository-relative topic file, reported as the help source identity. */
    readonly source: string;
    readonly body: string;
}
export interface HelpCatalog { readonly catalogVersion: 1; readonly extensionVersion: string; readonly topics: readonly HelpTopic[] }

/** The extension-owned Explorer Assistance MCP server. It never calls AIRK Retrieval or the service. */
export const ASSISTANCE_SERVER_NAME = 'airk-explorer';
/** Assistance tools shipped in this version, in tools/list order. Draft tools arrive with the Suggestions Inbox. */
export const ASSISTANCE_TOOLS = ['airk_explorer_help_search', 'airk_explorer_help_get', 'airk_explorer_ui_status', 'airk_explorer_suggest_search',
    'airk_explorer_suggest_strategy', 'airk_explorer_suggest_plan', 'airk_explorer_suggest_review', 'airk_explorer_suggest_management', 'airk_explorer_proposal_status',
    'airk_explorer_templates_list', 'airk_explorer_template_get', 'airk_explorer_validate_draft', 'airk_explorer_suggest_navigation', 'airk_explorer_handoff_get'] as const;
export const ASSISTANCE_HELP_URI = 'airk-explorer-help://';

/**
 * Written by each trusted Explorer window to <assistance dir>/windows/<session_id>.json
 * (user-only). The Assistance server reads it at connect time; the credential never
 * appears in agent configuration, process arguments or the environment.
 */
export const WINDOW_SCHEMA = 'airk-explorer-window/1';
export const WINDOW_DESCRIPTOR_LIMIT = 16384;
/** Largest single IPC line in either direction; drafts are at most 16 KiB. */
export const ASSISTANCE_IPC_LIMIT = 65536;
export interface WindowDescriptor {
    readonly schema: typeof WINDOW_SCHEMA;
    readonly session_id: string;
    readonly endpoint: string;
    readonly credential: string;
    /** Canonical workspace folder paths; an agent attaches when its working directory is inside one. */
    readonly roots: readonly string[];
    readonly binding_fingerprint: string;
    readonly extension_version: string;
    readonly expires_unix_ms: number;
}
const WINDOW_KEYS = ['schema', 'session_id', 'endpoint', 'credential', 'roots', 'binding_fingerprint', 'extension_version', 'expires_unix_ms'];
const PIPE = /^\\\\\.\\pipe\\airk-explorer-[0-9a-f]{32}$/;
const SOCKET = /^\/(?:[^/\0]+\/)*airk-explorer\.sock$/;

export function parseWindowDescriptor(value: unknown): WindowDescriptor | undefined {
    if (!value || typeof value !== 'object' || Array.isArray(value)) { return undefined; }
    const entry = value as Record<string, unknown>;
    if (Object.keys(entry).some(key => !WINDOW_KEYS.includes(key))) { return undefined; }
    const hex = (text: unknown, length: number) => typeof text === 'string' && new RegExp(`^[0-9a-f]{${length}}$`).test(text);
    const roots = entry.roots;
    const valid = entry.schema === WINDOW_SCHEMA && hex(entry.session_id, 32) && hex(entry.credential, 64) && hex(entry.binding_fingerprint, 16)
        && typeof entry.endpoint === 'string' && entry.endpoint.length <= 1024 && (PIPE.test(entry.endpoint) || (SOCKET.test(entry.endpoint) && !entry.endpoint.includes('/../')))
        && Array.isArray(roots) && roots.length >= 1 && roots.length <= 32 && roots.every(root => typeof root === 'string' && root.length > 0 && root.length <= 4096)
        && typeof entry.extension_version === 'string' && entry.extension_version.length <= 64
        && typeof entry.expires_unix_ms === 'number' && Number.isSafeInteger(entry.expires_unix_ms);
    return valid ? entry as unknown as WindowDescriptor : undefined;
}

/** One request per connection: the window credential and a typed request. */
export type AssistanceIpcRequest = { readonly v: 1; readonly credential: string; readonly project?: string } & (
    | { readonly type: 'status' }
    | { readonly type: 'validate'; readonly kind: DraftKind; readonly draft: unknown }
    | { readonly type: 'handoff_get'; readonly token: string }
    | { readonly type: 'suggest'; readonly kind: DraftKind; readonly draft: unknown; readonly client: { readonly name: string; readonly version: string } }
    | { readonly type: 'proposal_status'; readonly proposal_id: string });
export interface AssistanceWindowStatus {
    readonly selected_project?: string;
    readonly binding_fingerprint: string;
    readonly explorer_open: boolean;
    /** Current Studio and Planner draft revisions, for expected_target_revision. */
    readonly target_revisions: { readonly studio?: number; readonly planner?: number };
    readonly active_route?: string;
    readonly binding_generation?: number;
    readonly blockers?: readonly string[];
}
export interface ExplorerHandoff {
    readonly token: string;
    readonly kind: 'studio' | 'planner';
    readonly draft_revision: number;
    readonly workspace_binding: string;
    readonly evidence_publication?: string;
    readonly content: string;
    readonly content_sha256: string;
    readonly expires_unix_ms: number;
    readonly executed: false;
}
export type AssistanceIpcReply =
    | { readonly v: 1; readonly ok: true; readonly status: AssistanceWindowStatus }
    | { readonly v: 1; readonly ok: true; readonly receipt: ProposalReceipt }
    | { readonly v: 1; readonly ok: true; readonly proposal: ProposalOutcome }
    | { readonly v: 1; readonly ok: true; readonly validation: Record<string, unknown> }
    | { readonly v: 1; readonly ok: true; readonly handoff: ExplorerHandoff }
    | { readonly v: 1; readonly ok: false; readonly code: ExplorerErrorCode; readonly message?: string };
/** airk_help reply as shown in the Explorer. */
export interface EngineHelpView { readonly topic: string; readonly title: string; readonly content: string; readonly version?: string; readonly topics: readonly { id: string; title: string }[]; readonly truncated: boolean;
    readonly startLine?: number; readonly nextLine?: number; readonly command?: string; readonly tool?: string }

/** A citation parsed from free text, e.g. "src/a.ts:12", "src/a.ts:12-20", "src/a.ts#L12-L20". */
export interface ParsedCitation { readonly text: string; readonly path: string; readonly startLine: number; readonly endLine: number; readonly absolute: boolean }
const CITATION = /(?<![\w@.\\/-])((?:[A-Za-z]:[\\/]|\/)?(?:[\w@.-]+[\\/])*[\w@.-]+\.[A-Za-z0-9]+)(?::(\d{1,7})(?:\s*[-–]\s*(\d{1,7}))?|#L(\d{1,7})(?:-L?(\d{1,7}))?)/g;

/** Extract supported citations; URLs and bare prose are ignored. At most `limit` unique citations are returned. */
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

// ---- Webview → host messages. Each field is validated strictly; unknown keys are rejected.
type FieldSpec =
    | { readonly kind: 'string'; readonly max: number; readonly min?: number; readonly maxBytes?: number; readonly pattern?: RegExp; readonly optional?: boolean }
    | { readonly kind: 'int'; readonly min: number; readonly max: number; readonly optional?: boolean }
    | { readonly kind: 'bool'; readonly optional?: boolean }
    | { readonly kind: 'enum'; readonly values: readonly string[]; readonly optional?: boolean }
    /** A plain JSON object of bounded size; the host validates its schema again before use. */
    | { readonly kind: 'json'; readonly max: number; readonly optional?: boolean };

const PROJECT = { kind: 'string', min: 64, max: 64, pattern: /^[0-9a-f]{64}$/ } as const;
/** AIRK Admin pages a route may open (`airk open --page and airk admin url --page`, crates/airkctl/src/admin.rs PAGES). */
export const ADMIN_PAGES = ['overview', 'index-library', 'activity', 'agents', 'storage', 'recovery', 'service', 'logs', 'usage', 'search', 'help'] as const;
export type AdminPage = typeof ADMIN_PAGES[number];
/** Native catalog reads the read-only index library issues (ControlMethod catalog_page|catalog_detail|catalog_policy_status|catalog_split_status). */
export const LIBRARY_METHODS = ['page', 'detail', 'policy', 'split'] as const;
export const LIBRARY_KINDS = ['indexes', 'projects', 'memberships', 'sources'] as const;
const REF = { kind: 'string', min: 1, max: 64, pattern: /^[A-Za-z0-9_-]+$/ } as const;
/** Agents Management › Agents connects (`airk agents connect --client`; U91, U104). */
export const AGENT_CLIENTS = ['claude', 'codex', 'vscode'] as const;
export type AgentClient = typeof AGENT_CLIENTS[number];
/** (U105) Descriptions are edited on indexes and index sets (`airk library describe --index|--set`). */
export const DESCRIPTION_KINDS = ['index', 'set'] as const;

export const WEBVIEW_MESSAGES = {
    'ready': {},
    'pilot.read': { epoch: { kind: 'int', min: 0, max: Number.MAX_SAFE_INTEGER }, read: { kind: 'json', max: 1024 } },
    'admin.catalogExport': { epoch: { kind: 'int', min: 0, max: Number.MAX_SAFE_INTEGER }, capture: { kind: 'json', max: 8 * 1024 * 1024 } },
    'admin.session': { epoch: { kind: 'int', min: 0, max: Number.MAX_SAFE_INTEGER } },
    'admin.call': { epoch: { kind: 'int', min: 0, max: Number.MAX_SAFE_INTEGER }, operation: { kind: 'string', min: 1, max: 128 }, payload: { kind: 'json', max: ADMIN_UI_PAYLOAD_BYTES } },
    'admin.close': { epoch: { kind: 'int', min: 0, max: Number.MAX_SAFE_INTEGER } },
    'nav.go': { route: { kind: 'string', min: 1, max: 128 } },
    'help.openExternal': { destination: { kind: 'enum', values: Object.keys(ABOUT_LINKS) } },
    'project.select': { project: PROJECT },
    'status.refresh': {},
    'extension.reload': {},
    'notice.dismiss': { key: { kind: 'string', min: 1, max: 8192, maxBytes: 8192 } },
    'workspace.manageTrust': {},
    'workbench.toggle': {},
    'workbench.focus': {},
    'details.copy': { section: { kind: 'enum', values: ['index', 'health', 'progress', 'activity', 'semantic', 'service', 'storage', 'recovery'] }, project: { kind: 'string', min: 64, max: 64, pattern: /^[a-f0-9]{64}$/, optional: true } },
    'search.page': { project: PROJECT, selectionEpoch: { kind: 'int', min: 0, max: Number.MAX_SAFE_INTEGER }, page: { kind: 'int', min: 0, max: 4 } },
    'search.form': {
        project: PROJECT, selectionEpoch: { kind: 'int', min: 0, max: Number.MAX_SAFE_INTEGER },
        query: { kind: 'string', min: 0, max: 4096 },
        mode: { kind: 'enum', values: ['policy', 'lexical', 'vector', 'hybrid'] },
        pathPrefix: { kind: 'string', max: 1024 },
        limit: { kind: 'int', min: 1, max: 100 }, maxBytes: { kind: 'int', min: 1024, max: 65536 }, fullChunks: { kind: 'bool' },
        limitPerIndex: { kind: 'int', min: 1, max: 100, optional: true },
    },
    'search.run': {
        query: { kind: 'string', min: 1, max: 4096 },
        mode: { kind: 'enum', values: ['policy', 'lexical', 'vector', 'hybrid'] },
        pathPrefix: { kind: 'string', max: 1024, optional: true },
        limit: { kind: 'int', min: 1, max: 100 },
        maxBytes: { kind: 'int', min: 1024, max: 65536 },
        fullChunks: { kind: 'bool' },
        limitPerIndex: { kind: 'int', min: 1, max: 100, optional: true },
    },
    'evidence.expand': { ref: REF, before: { kind: 'int', min: 0, max: 100 }, after: { kind: 'int', min: 0, max: 100 } },
    'source.open': { ref: REF },
    'code.symbols': { name: { kind: 'string', max: 256, optional: true }, pathPrefix: { kind: 'string', max: 1024, optional: true }, limit: { kind: 'int', min: 1, max: 100 } },
    'code.facts': { name: { kind: 'string', min: 1, max: 512 }, pathPrefix: { kind: 'string', max: 1024, optional: true }, limit: { kind: 'int', min: 1, max: 100 } },
    'code.references': { name: { kind: 'string', min: 1, max: 256 }, pathPrefix: { kind: 'string', max: 1024, optional: true }, limit: { kind: 'int', min: 1, max: 100 } },
    'code.relationships': { symbol: REF, direction: { kind: 'enum', values: ['incoming', 'outgoing'] }, hops: { kind: 'int', min: 1, max: 3 }, limit: { kind: 'int', min: 1, max: 100 } },
    'code.outline': { ref: { ...REF, optional: true } },
    /** Step 5.2: the agent facts for the chosen source file (or the outline row `ref`); `symbol` narrows tests or names a related symbol. */
    'agent.tests': { ref: { ...REF, optional: true }, symbol: { kind: 'string', min: 1, max: 512, optional: true } },
    'agent.related': { ref: { ...REF, optional: true }, symbol: { kind: 'string', min: 1, max: 512, optional: true },
        change: { kind: 'string', min: 1, max: 1024, maxBytes: 1024, optional: true }, purpose: { kind: 'enum', values: ['change', 'trace'], optional: true }, detail: { kind: 'bool', optional: true } },
    'agent.map': { focus: { kind: 'enum', values: ['full', 'components', 'testing'] } },
    'list.more': { more: REF },
    'help.engine': { topic: { kind: 'string', min: 1, max: 64, pattern: /^[a-z][a-z0-9-]*$/, optional: true },
        command: { kind: 'string', min: 1, max: 160, pattern: /^[a-z0-9][a-z0-9-]*(?: [a-z0-9][a-z0-9-]*)*$/, optional: true },
        tool: { kind: 'string', min: 1, max: 128, pattern: /^airk_[a-z_]+$/, optional: true }, startLine: { kind: 'int', min: 1, max: 100000, optional: true } },
    'evidence.inspect': { ref: { ...REF, optional: true } },
    'evidence.check': { text: { kind: 'string', min: 1, max: 65536 } },
    'docs.facts': {
        kind: { kind: 'enum', values: ['any', 'requirement', 'decision', 'design', 'architecture', 'feature', 'acceptance', 'date', 'section', 'table_row', 'table_cell'] },
        name: { kind: 'string', max: 256, optional: true }, pathPrefix: { kind: 'string', max: 1024, optional: true }, limit: { kind: 'int', min: 1, max: 100 },
    },
    'indexing.recommendations': { arguments: {kind:'json',max:8192} },
    'indexing.recommendations.dismiss': {},
    'indexing.recommendations.copy': {},
    'indexing.recommendations.use': {},
    'indexing.scope.read': { kind:{kind:'enum',values:['indexes','projects'],optional:true},next:{kind:'bool',optional:true} },
    'indexing.scope.apply': { selection:{kind:'json',max:4096},generation:{kind:'int',min:0,max:Number.MAX_SAFE_INTEGER} },
    /** U104: save the checked indexes and the members of the checked sets as a new named index set (`library set-create --index`). */
    'indexing.scope.saveSet': { name:{kind:'string',min:1,max:128}, selection:{kind:'json',max:4096} },
    /** U105: set (`text`, at most 1 KiB) or clear (no `text`) the description of an index or index set (`library describe … --yes`). */
    'indexing.scope.describe': { kind:{kind:'enum',values:DESCRIPTION_KINDS}, id:{kind:'string',min:36,max:36,pattern:/^(idx|prj)_[0-9a-f]{32}$/},
        text:{kind:'string',min:1,max:1024,maxBytes:1024,optional:true} },
    'manage.command': { command: { kind: 'enum', values: MANAGE_COMMANDS } },
    'manage.observe': { open: { kind: 'bool' } },
    /** U103: one everyday action on the selected index; `job` names the job for retry and cancel. */
    'work.action': { action: { kind: 'enum', values: WORK_ACTIONS }, project: PROJECT, job: { kind: 'string', min: 64, max: 64, pattern: /^[0-9a-f]{64}$/, optional: true } },
    /** U103: `airk usage report` for the selected index (complete native result). */
    'work.usage': { days: { kind: 'int', min: 1, max: 365 } },
    /** U103: recent activity: this window's session status/job events and `airk service logs`. */
    'work.activity': {},
    /** Step 5.2: the client sessions AIRK is tracking and what each was given (`airk agents sessions`; read only). */
    'work.sessions': {},
    /** U104, U110: Management › Agents: this window folder's agent entries (`airk agents list --no-user`), the endpoint
     * (`airk agents endpoint`), the workspace defaults of this window's folders (`airk scope defaults`) and the window scope. */
    'agents.read': {},
    /** U110: write the agent's entry for this folder with the URL and response mode only (`airk agents connect`). */
    'agents.connect': { client: { kind: 'enum', values: AGENT_CLIENTS } },
    /** U110: remove this folder's project-level entries for one agent (`airk agents remove --entry`). */
    'agents.disconnect': { client: { kind: 'enum', values: AGENT_CLIENTS } },
    /** Read-only index library (U97): one native catalog read through the window's airk session. */
    'library.read': {
        method: { kind: 'enum', values: LIBRARY_METHODS },
        kind: { kind: 'enum', values: LIBRARY_KINDS, optional: true },
        id: { kind: 'string', min: 36, max: 36, pattern: /^(?:idx|prj)_[0-9a-f]{32}$/, optional: true },
        after: { kind: 'json', max: 8192, optional: true },
        revision: { kind: 'int', min: 0, max: Number.MAX_SAFE_INTEGER, optional: true },
        operation: { kind: 'string', min: 32, max: 32, pattern: /^[0-9a-f]{32}$/, optional: true },
    },
    /** Launch the standalone console in the default browser. */
    'admin.open': {},
    'strategy.run': { strategy: { kind: 'json', max: 32768 }, params: { kind: 'json', max: 8192 }, scope: { kind: 'json', max: 2048 } },
    'strategy.run.export':{runId:{kind:'string',min:32,max:32,pattern:/^[0-9a-f]{32}$/},digest:{kind:'string',min:64,max:64,pattern:/^[0-9a-f]{64}$/},format:{kind:'enum',values:['copy','json']}},
    'strategy.export': { strategy: { kind: 'json', max: 32768 } },
    'studio.save': { document: { kind: 'json', max: 393216 }, name: { kind: 'string', min: 1, max: 64, pattern: /^[a-z][a-z0-9-]*$/ },
        revision: { kind: 'int', min: 0, max: 1_000_000_000 }, expectedHash: { kind: 'string', min: 64, max: 64, pattern: /^[a-f0-9]{64}$/, optional: true } },
    'strategy.import': {},
    'clipboard.write': { text: { kind: 'string', min: 1, max: 262144 } },
    'planner.openDraft': { plan: { kind: 'json', max: 131072 } },
    'planner.import': {},
    'source.choose': {},
    'help.choose': { route: { kind: 'enum', values: ROUTE_KEYS } },
    'files.list': { kind: { kind: 'enum', values: ['plans', 'strategies', 'recipes'] },
        workspace: { kind: 'string', min: 1, max: 4096, optional: true }, directory: { kind: 'string', min: 0, max: 1024 }, offset: { kind: 'int', min: 0, max: 10000, optional: true } },
    'files.load': { kind: { kind: 'enum', values: ['plans', 'strategies', 'recipes'] }, workspace: { kind: 'string', min: 1, max: 4096 },
        path: { kind: 'string', min: 1, max: 1024, pattern: /^(?!\/)(?!.*(?:^|\/)\.{1,2}(?:\/|$))(?!.*\/\/)(?!.*\/$)[^\\:\u0000-\u001f\u007f]+$/ } },
    'recipes.export': { recipe: { kind: 'json', max: 8192 } },
    'recipes.import': {},
    'planner.exportJSON': { plan: { kind: 'json', max: 131072 }, revision: { kind: 'int', min: 0, max: 1_000_000_000 },
        fileName: { kind: 'string', min: 6, max: 120, pattern: /^[A-Za-z0-9][A-Za-z0-9._-]{0,113}\.json$/ } },
    'planner.saveInWorkspace': { plan: { kind: 'json', max: 131072 }, revision: { kind: 'int', min: 0, max: 1_000_000_000 },
        fileName: { kind: 'string', min: 4, max: 120, pattern: /^[A-Za-z0-9][A-Za-z0-9._-]{0,115}\.md$/ } },
    'review.changes': {
        offset: { kind: 'int', min: 0, max: Number.MAX_SAFE_INTEGER, optional: true },
        snapshot: { kind: 'string', min: 64, max: 64, pattern: /^[a-f0-9]{64}$/, optional: true },
        publication: { kind: 'string', min: 1, max: 256, optional: true },
    },
    'review.impact': {},
    'review.tests': {},
    'recipes.list': {},
    'suggestions.get': { id: { kind: 'string', min: 24, max: 24, pattern: /^ex-prop-[0-9a-f]{16}$/ } },
    'suggestions.resolve': { id: { kind: 'string', min: 24, max: 24, pattern: /^ex-prop-[0-9a-f]{16}$/ }, status: { kind: 'enum', values: ['applied', 'rejected', 'deferred', 'conflicted'] },
        targetRevision: { kind: 'int', min: 0, max: 1000000000, optional: true } },
    'suggestions.discardAll': {},
    'suggestions.revisions': { studio: { kind: 'int', min: 0, max: 1_000_000_000 }, planner: { kind: 'int', min: 0, max: 1_000_000_000 } },
    'suggestions.applied': { id: { kind: 'string', min: 24, max: 24, pattern: /^ex-prop-[0-9a-f]{16}$/ }, revision: { kind: 'int', min: 0, max: 1_000_000_000 } },
    'handoff.share': { kind: { kind: 'enum', values: ['studio', 'planner'] }, revision: { kind: 'int', min: 0, max: 1_000_000_000 },
        content: { kind: 'string', min: 1, max: 24576 }, publication: { kind: 'string', min: 9, max: 256, optional: true } },
    'recipes.save': { recipe: { kind: 'json', max: 8192 }, expected: { kind: 'string', min: 4, max: 8192, optional: true } },
    'recipes.delete': { name: { kind: 'string', min: 1, max: 80 } },
} as const satisfies Record<string, Record<string, FieldSpec>>;

export type WebviewMessageType = keyof typeof WEBVIEW_MESSAGES;

/** Transport classification follows actual host effects, not naming prefixes.
 * A lost acknowledgement never authorizes replay of native or local writes.
 * Draft/preview and receipt reads stay reads even when they retain observations. */
const UNCERTAIN_REQUESTS: ReadonlySet<WebviewMessageType> = new Set<WebviewMessageType>([
    'admin.call', 'admin.close',
    'notice.dismiss',
    'indexing.scope.apply', 'indexing.recommendations.use', 'indexing.recommendations.copy',
    'strategy.run.export', 'details.copy', 'clipboard.write',
    'manage.command', 'work.action', 'planner.saveInWorkspace', 'planner.exportJSON',
    'indexing.scope.saveSet', 'agents.connect', 'agents.disconnect',
    'indexing.scope.describe',
    'strategy.export', 'studio.save', 'suggestions.resolve',
    'suggestions.applied', 'suggestions.discardAll', 'handoff.share',
    'recipes.save', 'recipes.delete', 'recipes.export',
]);
const INTERACTIVE_READ_REQUESTS: ReadonlySet<WebviewMessageType> = new Set<WebviewMessageType>([
    'planner.import', 'strategy.import', 'recipes.import', 'source.open', 'source.choose',
    'help.choose', 'workspace.manageTrust', 'planner.openDraft', 'admin.open',
]);
export function explorerRequestPolicy(type: WebviewMessageType): { uncertain: boolean; interactive: boolean } {
    const uncertain = UNCERTAIN_REQUESTS.has(type);
    return { uncertain, interactive: uncertain || INTERACTIVE_READ_REQUESTS.has(type) };
}

type FieldValue<S> = S extends { kind: 'string' } ? string : S extends { kind: 'int' } ? number : S extends { kind: 'bool' } ? boolean
    : S extends { kind: 'enum'; values: readonly (infer V)[] } ? V : S extends { kind: 'json' } ? Record<string, unknown> : never;
type Fields<T> = { -readonly [K in keyof T as T[K] extends { optional: true } ? never : K]: FieldValue<T[K]> }
    & { -readonly [K in keyof T as T[K] extends { optional: true } ? K : never]?: FieldValue<T[K]> };
export type WebviewMessage = { [T in WebviewMessageType]: { v: 1; type: T; requestId: string } & Fields<(typeof WEBVIEW_MESSAGES)[T]> }[WebviewMessageType];
export type WebviewMessageOf<T extends WebviewMessageType> = Extract<WebviewMessage, { type: T }>;

const REQUEST_ID = /^[A-Za-z0-9_-]{1,64}$/;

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

/** Accept only a known message type with exactly its declared fields; anything else is undefined. */
export function parseWebviewMessage(input: unknown): WebviewMessage | undefined {
    if (!input || typeof input !== 'object' || Array.isArray(input)) { return undefined; }
    const message = input as Record<string, unknown>;
    if (message.v !== MESSAGE_VERSION || typeof message.type !== 'string' || !Object.hasOwn(WEBVIEW_MESSAGES, message.type)
        || typeof message.requestId !== 'string' || !REQUEST_ID.test(message.requestId)) { return undefined; }
    const fields = WEBVIEW_MESSAGES[message.type as WebviewMessageType] as Record<string, FieldSpec>;
    for (const key of Object.keys(message)) {
        if (key !== 'v' && key !== 'type' && key !== 'requestId' && !Object.hasOwn(fields, key)) { return undefined; }
    }
    for (const [key, spec] of Object.entries(fields)) {
        if (message[key] === undefined) { if (spec.optional) { continue; } return undefined; }
        if (!valid(spec, message[key])) { return undefined; }
    }
    if (message.type === 'pilot.read' && parsePilotRequest(message) === null) { return undefined; }
    if (['admin.session', 'admin.call', 'admin.close'].includes(message.type) && parseAdminUiRequest(message) === null) { return undefined; }
    return message as WebviewMessage;
}

// ---- Host → webview messages.
export type HostMessage =
    | { v: 1; type: 'admin.ended'; epoch: number; status: 401 }
    | { v: 1; type: 'state'; state: ExplorerViewState }
    | { v: 1; type: 'indexing.session'; session: CatalogView }
    | { v: 1; type: 'search.session'; session: SearchSessionView }
    | { v: 1; type: 'navigate'; route: string }
    /** A query entered outside the panel (sidebar quick search or a command); the webview runs it. */
    | { v: 1; type: 'search'; query: string }
    /** Open the Suggestions Inbox (AIRK: Show Agent Suggestions). */
    | { v: 1; type: 'inbox' }
    | { v: 1; type: 'result'; requestId: string; ok: true; data: unknown }
    | { v: 1; type: 'result'; requestId: string; ok: false; error: ExplorerError };
