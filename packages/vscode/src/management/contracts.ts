// SPDX-License-Identifier: Apache-2.0
import { parseAgentManagementMessage } from '../airkctl/agents/management';
import type { Client } from '../airkctl/agents';
import type { ErrorLine } from '../generated/i2';
import { nativeScoringStatus } from '../scoringPresentation';
import type { WorkbenchScoringStatus } from '../generated/i3';
import type { Operation } from '../adminUiContract';
import type { ServiceLifecycleAction } from '../serviceLifecycle';

export const MANAGEMENT_VIEW_ID = 'airk.management.v2';
export const MAX_MANAGEMENT_COPY_BYTES = 1024 * 1024;
export const MAX_MANAGEMENT_MESSAGE_BYTES = 64 * 1024;

export const MANAGEMENT_SCREENS = [
    { id: 'indexes', title: 'Indexes and sources', description: 'Index library, sources, setup, retirement and readiness.' },
    { id: 'jobs', title: 'Jobs and logs', description: 'Jobs, events, client requests, usage and service logs.' },
    { id: 'service', title: 'Service and recovery', description: 'Health, resources, storage, lifecycle and repair plans.' },
    { id: 'workspace', title: 'Workspace switching', description: 'Choose this window\'s readable indexes and index sets.' },
    { id: 'agents', title: 'Agent connect and repair', description: 'Endpoint, connection, repair and policy settings.' },
    { id: 'records', title: 'Record settings', description: 'Owner-channel capture, retention and disclosure settings.' },
    { id: 'scoring', title: 'Local scoring status', description: 'Offline scoring/model status. Search remains available without a model.' },
    { id: 'help', title: 'Workbench Help', description: 'Offline screen guidance and exact native Help topics.' },
] as const;
export type ManagementScreen = (typeof MANAGEMENT_SCREENS)[number]['id'];

export const MANAGEMENT_OPERATIONS: Readonly<Record<ManagementScreen, readonly Operation[]>> = {
    indexes: [
        'service.health', 'service.workers', 'indexes.list', 'indexes.pause', 'indexes.progress', 'indexes.inspect',
        'indexes.watch', 'indexes.prepare_configuration', 'indexes.configure', 'usage.document', 'jobs.enqueue', 'models.catalog',
        'catalog.page', 'catalog.detail', 'catalog.preview', 'catalog.apply', 'catalog.receipt', 'catalog.index_setup_draft',
        'catalog.index_setup_apply', 'catalog.index_setup_receipt', 'catalog.source_draft', 'catalog.source_observation',
        'catalog.pending_source', 'catalog.source_resolve', 'catalog.policy_status', 'catalog.policy_resume', 'catalog.policy_resume_receipt',
        'catalog.retirement_evidence', 'files.browse',
    ],
    jobs: ['events.page', 'jobs.get', 'jobs.retry', 'jobs.cancel', 'requests.list', 'logs.recent', 'logs.project_recent', 'usage.document', 'catalog.page'],
    service: ['service.health', 'service.resources', 'service.configure_resources', 'service.workers', 'service.stop', 'service.restart', 'storage.inventory',
        'storage.purge_plan', 'storage.purge', 'recovery.plan', 'recovery.plan_create', 'recovery.plan_items',
        'service.login_startup_status', 'service.login_startup_install', 'service.login_startup_uninstall'],
    workspace: [],
    agents: ['agents.endpoint', 'agents.settings', 'agents.settings_apply', 'tools.catalog'],
    records: [], scoring: [],
    help: ['tools.catalog', 'search.call'],
};

export const MUTATING_OPERATIONS = new Set<Operation>([
    'indexes.watch', 'indexes.configure', 'jobs.enqueue',
    'service.configure_resources', 'indexes.pause', 'catalog.preview', 'catalog.apply', 'catalog.index_setup_draft', 'catalog.index_setup_apply',
    'catalog.source_draft', 'catalog.source_resolve',
    'catalog.policy_resume', 'jobs.retry', 'jobs.cancel', 'service.stop', 'service.restart', 'storage.purge_plan', 'storage.purge',
    'recovery.plan_create', 'service.login_startup_install', 'service.login_startup_uninstall', 'agents.settings_apply',
]);

export interface ResultSignals {
    readonly readiness: string[];
    readonly coverage: string[];
    readonly continuation: unknown[];
    readonly truncated: boolean;
}
export interface NativeObservation {
    readonly id: string;
    readonly screen: ManagementScreen;
    readonly operation: string;
    readonly input: unknown;
    readonly output: unknown;
    readonly httpStatus: number | null;
    readonly ok: boolean;
    readonly error?: string;
    readonly retryable: boolean | null;
    readonly retryAfterMs?: number;
    readonly capturedAt: string;
    readonly signals: ResultSignals;
    readonly nativeError?: ErrorLine;
}
export interface WorkspaceChoice {
    readonly kind: 'index' | 'set';
    readonly id: string;
    readonly name: string;
    readonly selected: boolean;
}
export interface ManagementReadiness {
    readonly trusted: boolean;
    readonly nativeEnabled: boolean;
    readonly service: string;
}
export interface ReviewedWorkspace { readonly namespace: string; readonly revision: number }
export interface IndexFocus {
    readonly index: string; readonly project: string; readonly identity: string; readonly revision: number;
}
export type ReviewedLifecycleAction = Exclude<ServiceLifecycleAction, 'start'>;

export type LifecycleState = { readonly action: ServiceLifecycleAction } & (
    | { readonly phase: 'preparing' | 'pending' }
    | { readonly phase: 'review'; readonly preparation: string; readonly instance: string; readonly input: unknown }
    | { readonly phase: 'done'; readonly outcome: string; readonly failed: boolean; readonly recover?: string }
);

export function lifecycleReply(observation: NativeObservation, action: ReviewedLifecycleAction, instance?: string):
    { kind: 'prepared'; handle: string } | { kind: 'accepted' } | { kind: 'refused' } | { kind: 'unknown' } {
    const envelope = rec(observation.output);
    if (envelope?.schema !== 'airk-admin/1') return { kind: 'unknown' };
    if (envelope.ok === false) {
        const error = rec(envelope.error);
        return typeof error?.code === 'string' && typeof error.class === 'string' && error.class !== 'unavailable'
            ? { kind: 'refused' } : { kind: 'unknown' };
    }
    if (!observation.ok || envelope.ok !== true || envelope.operation !== 'service.' + action) return { kind: 'unknown' };
    const result = rec(envelope.result);
    if (typeof result?.preparation === 'string' && /^[0-9a-f]{32}$/.test(result.preparation)
        && result.receipt_operation === null && envelope.request === undefined) {
        return { kind: 'prepared', handle: result.preparation };
    }
    const record = rec(result?.record);
    const request = rec(record?.request);
    if (instance && result?.status === 'lifecycle_accepted' && result.service_instance === instance
        && request?.action === action && request.expected_instance === instance
        && typeof record?.id === 'string' && /^[0-9a-f]{64}$/.test(record.id)
        && rec(envelope.request)?.state === 'accepted') return { kind: 'accepted' };
    return { kind: 'unknown' };
}

export interface ManagementState {
    readonly lifecycle?: LifecycleState;
    readonly serviceAdmin?: { readonly kind: 'connected' } | { readonly kind: 'reconnect'; readonly detail: string };
    readonly focusedIndex?: string;
    readonly screen: ManagementScreen;
    readonly ready: ManagementReadiness;
    readonly busy: boolean;
    readonly error?: string;
    readonly observations: readonly NativeObservation[];
    readonly workspaceChoices: readonly WorkspaceChoice[];
    readonly workspaceRevision?: ReviewedWorkspace;
    readonly workspaceFolders: readonly string[];
}
export const SCORING_KEYS = {
    search: 'workbench.scoring.search',
    'screen-context': 'workbench.scoring.screenContext',
} as const;
export type ScoringSetting = keyof typeof SCORING_KEYS;
export type ScoringChange = Extract<ManagementMessage, { type: 'scoring-setting' }>;

export type ManagementExportFormat = 'json' | 'markdown';

export type AgentManagementMessage =
    | { readonly type: 'agent-skills' | 'agent-level'; readonly agent: import('../generated/i2').AgentCli }
    | { readonly type: 'agent-skill-change'; readonly change: import('../generated/i2').SkillChange }
    | { readonly type: 'agent-level-change'; readonly update: import('../generated/i2').PermissionUpdate }
    | { readonly type: 'agent-connect' | 'agent-manual'; readonly client: Client; readonly project: string }
    | { readonly type: 'agent-repair' | 'agent-disconnect' | 'agent-clients' }
    | { readonly type: 'agent-hooks'; readonly client: 'claude' | 'codex' | 'copilot'; readonly action: 'status' | 'install' | 'repair' | 'remove' }
    | { readonly type: 'agent-sessions'; readonly index: string; readonly after?: string; readonly session?: string; readonly review?: string }
    | { readonly type: 'agent-silence'; readonly action: 'list' | 'add' | 'remove'; readonly project?: string };

export type ManagementMessage =
    | { readonly type: 'focus.resume' | 'focus.reindex' | 'focus.return' }
    | AgentManagementMessage
    | { readonly type: 'ready' }
    | { readonly type: 'screen'; readonly screen: ManagementScreen }
    | { readonly type: 'refresh' }
    | { readonly type: 'native'; readonly operation: Operation; readonly body: unknown }
    | { readonly type: 'workspace'; readonly indexIds: readonly string[]; readonly projectIds: readonly string[]; readonly reviewed: ReviewedWorkspace }
    | { readonly type: 'record-settings'; readonly recordClass: string; readonly expectedRevision: string; readonly capture?: string; readonly retention?: string }
    | { readonly type: 'record-disclosure'; readonly enabled: boolean }
    | { readonly type: 'recipes' }
    | { readonly type: 'run-activity'; readonly session: string; readonly cursor?: string }
    | { readonly type: 'scoring-setting'; readonly setting: ScoringSetting; readonly expectedRevision: string; readonly enabled: boolean }
    | { readonly type: 'help'; readonly topic: string }
    | { readonly type: 'open-guides' }
    | { readonly type: 'feedback' }
    | { readonly type: 'catalog-watch-status'; readonly project: string }
    | { readonly type: 'service-command' }
    | { readonly type: 'service-reconnect' }
    | { readonly type: 'copy' | 'save'; readonly selected: readonly string[]; readonly format?: ManagementExportFormat }
    | { readonly type: 'usage-document'; readonly id: string; readonly delivery: 'copy' | 'save' }
    | { readonly type: 'export-catalog'; readonly selected: readonly string[] };

export function screenOf(value: unknown): ManagementScreen | undefined {
    return typeof value === 'string' && MANAGEMENT_SCREENS.some(screen => screen.id === value) ? value as ManagementScreen : undefined;
}
const rec = (value: unknown): Record<string, unknown> | undefined => value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
const jsonBytes = (value: unknown): number => { try { return Buffer.byteLength(JSON.stringify(value) ?? '', 'utf8'); } catch { return MAX_MANAGEMENT_MESSAGE_BYTES + 1; } };
export function parseManagementMessage(value: unknown): ManagementMessage | undefined {
    const row = rec(value);
    if (!row) return undefined;
    if (typeof row.type === 'string' && row.type.startsWith('agent-')) return parseAgentManagementMessage(row);
    if (row.type === 'run-activity') {
        if (Object.keys(row).some(key => !['type', 'session', 'cursor'].includes(key))
            || typeof row.session !== 'string' || !/^[0-9a-f]{32}$/.test(row.session) || row.session === '0'.repeat(32)
            || (row.cursor !== undefined && (typeof row.cursor !== 'string' || !row.cursor || row.cursor.length > 4096 || Buffer.byteLength(row.cursor, 'utf8') > 4096))) return undefined;
        return { type: 'run-activity', session: row.session, ...(typeof row.cursor === 'string' ? { cursor: row.cursor } : {}) };
    }
    if (!Object.keys(row).every(key => ['type', 'screen', 'operation', 'body', 'indexIds', 'projectIds', 'client', 'project',
        'recordClass', 'expectedRevision', 'capture', 'retention', 'enabled', 'topic', 'selected', 'setting', 'action', 'profileSha256', 'format', 'reviewed'].includes(key))) return undefined;
    if (row.type === 'focus.resume' || row.type === 'focus.reindex' || row.type === 'focus.return')
        return Object.keys(row).length === 1 ? {type:row.type} : undefined;
    if (row.type === 'ready' || row.type === 'refresh' || row.type === 'service-command' || row.type === 'service-reconnect' || row.type === 'open-guides' || row.type === 'feedback' || row.type === 'recipes') return Object.keys(row).length === 1 ? { type: row.type } : undefined;
    if (row.type === 'screen') { const screen = screenOf(row.screen); return screen && Object.keys(row).length === 2 ? { type: 'screen', screen } : undefined; }
    if (row.type === 'native') {
        const operation = typeof row.operation === 'string' ? row.operation : '';
        if (!operation || jsonBytes(row.body) > MAX_MANAGEMENT_MESSAGE_BYTES) return undefined;
        return { type: 'native', operation: operation as Operation, body: row.body };
    }
    if (row.type === 'catalog-watch-status') return Object.keys(row).length === 2 && typeof row.project === 'string' && /^[0-9a-f]{64}$/.test(row.project)
        ? { type: row.type, project: row.project } : undefined;
    if (row.type === 'workspace') {
        const valid = (items: unknown) => Array.isArray(items) && items.length <= 32 && items.every(item => typeof item === 'string' && item.length <= 64);
        const reviewed = rec(row.reviewed);
        if (typeof reviewed?.namespace !== 'string' || !/^[0-9a-f]{32}$/.test(reviewed.namespace)
            || typeof reviewed.revision !== 'number' || !Number.isSafeInteger(reviewed.revision) || reviewed.revision < 0
            || !valid(row.indexIds) || !valid(row.projectIds)) return undefined;
        return { type: 'workspace', indexIds: row.indexIds as string[], projectIds: row.projectIds as string[],
            reviewed: { namespace: reviewed.namespace, revision: reviewed.revision } };
    }
    if (row.type === 'record-settings') {
        if (typeof row.recordClass !== 'string' || !/^(activity|conversation|brief|decision|selectedEvidence|changeReport|reviewNote|savedQuery|reusableReadPlan)$/.test(row.recordClass)
            || typeof row.expectedRevision !== 'string' || !/^[A-Za-z0-9_-]{1,128}$/.test(row.expectedRevision)) return undefined;
        if (row.capture !== undefined && row.capture !== 'outline' && row.capture !== 'full_text') return undefined;
        if (row.retention !== undefined && row.retention !== 'days_90' && row.retention !== 'until_removed') return undefined;
        if (row.capture === undefined && row.retention === undefined) return undefined;
        return { type: 'record-settings', recordClass: row.recordClass, expectedRevision: row.expectedRevision, ...(row.capture ? { capture: row.capture } : {}), ...(row.retention ? { retention: row.retention } : {}) } as ManagementMessage;
    }
    if (row.type === 'record-disclosure') return typeof row.enabled === 'boolean' ? { type: 'record-disclosure', enabled: row.enabled } : undefined;
    if (row.type === 'scoring-setting') {
        if (Object.keys(row).length !== 4 || typeof row.expectedRevision !== 'string'
            || !/^(?:absent|[a-f0-9]{16})$/.test(row.expectedRevision)) return undefined;
        if ((row.setting !== 'search' && row.setting !== 'screen-context') || typeof row.enabled !== 'boolean') return undefined;
        return { type: row.type, setting: row.setting, expectedRevision: row.expectedRevision, enabled: row.enabled };
    }
    if (row.type === 'help') return typeof row.topic === 'string' && row.topic.length <= 256 ? { type: 'help', topic: row.topic.trim() } : undefined;
    if (row.type === 'usage-document') return Object.keys(row).length === 3 && typeof row.id === 'string' && /^[a-zA-Z0-9_.-]{1,160}$/.test(row.id)
        && (row.delivery === 'copy' || row.delivery === 'save') ? { type: row.type, id: row.id, delivery: row.delivery } : undefined;
    if (row.type === 'copy' || row.type === 'save' || row.type === 'export-catalog') {
        if (!Array.isArray(row.selected) || row.selected.length > 256
            || !row.selected.every(id => typeof id === 'string' && /^[a-zA-Z0-9_.-]{1,160}$/.test(id))) return undefined;
        const selected = row.selected as string[];
        if (row.type === 'export-catalog') return Object.keys(row).length === 2 ? { type: row.type, selected } : undefined;
        if (row.format !== undefined && row.format !== 'json' && row.format !== 'markdown') return undefined;
        return { type: row.type, selected, ...(row.format === undefined ? {} : { format: row.format }) };
    }
    return undefined;
}

export function reviewedScoringStatus(observations: readonly NativeObservation[]): WorkbenchScoringStatus | undefined {
    const observation = [...observations].reverse().find(item => item.screen === 'scoring' && item.operation === 'workbench.scoring_status');
    return observation?.ok ? nativeScoringStatus(observation.output) : undefined;
}

/** Only a native refusal may establish retryability. Transport loss leaves it unknown. */
export function retryObservation(value: unknown): Pick<NativeObservation, 'retryable' | 'retryAfterMs'> {
    const error = rec(value);
    const retryable = typeof error?.retryable === 'boolean' ? error.retryable : null;
    return {
        retryable,
        ...(typeof error?.retry_after_ms === 'number' && Number.isSafeInteger(error.retry_after_ms) && error.retry_after_ms >= 0
            ? { retryAfterMs: error.retry_after_ms } : {}),
    };
}

export function resultSignals(value: unknown): ResultSignals {
    const readiness: string[] = [], coverage: string[] = [], continuation: unknown[] = [];
    let truncated = false;
    const pending: unknown[] = [value], seen = new WeakSet<object>();
    while (pending.length) {
        const next = pending.pop();
        if (!next || typeof next !== 'object' || seen.has(next as object)) continue;
        seen.add(next as object);
        if (Array.isArray(next)) { pending.push(...next); continue; }
        for (const [key, item] of Object.entries(next)) {
            const lower = key.toLowerCase();
            if (/ready|readiness|available|state/.test(lower) && (typeof item === 'string' || typeof item === 'boolean')) readiness.push(`${key}: ${String(item)}`);
            if (/coverage/.test(lower)) coverage.push(`${key}: ${JSON.stringify(item)}`);
            if (/continuation|cursor|after/.test(lower) && item !== null && item !== undefined) {
                const encoded = JSON.stringify(item);
                const duplicate = continuation.some(existing => JSON.stringify(existing) === encoded || typeof item !== 'object' && typeof existing === 'object' && JSON.stringify(existing).includes(encoded));
                if (!duplicate) continuation.push(item);
            }
            if ((/truncated|omitted/.test(lower) && (item === true || typeof item === 'number' && item > 0))) truncated = true;
            if (item && typeof item === 'object') pending.push(item);
        }
    }
    return { readiness: readiness.slice(0, 32), coverage: coverage.slice(0, 32), continuation: continuation.slice(0, 16), truncated };
}

/** Deliver the document the service rendered for the retained report request. */
export function retainedUsageDocument(observation: NativeObservation | undefined) {
    if (!observation?.ok || observation.screen !== 'jobs' || observation.operation !== 'usage.document') return;
    const request = rec(rec(observation.input)?.usage_document);
    const format = rec(rec(request?.read)?.report)?.format;
    const envelope = rec(observation.output), result = rec(envelope?.result);
    if (envelope?.ok !== true || envelope.operation !== 'usage.document' || result?.status !== 'usage_document') return;
    const document = result.document;
    if (format === 'json' && rec(document)) return { text: JSON.stringify(document, null, 2), extension: 'json' };
    if ((format === 'csv' || format === 'markdown') && typeof document === 'string')
        return { text: document, extension: format === 'csv' ? 'csv' : 'md' };
}

export function exportManagement(state: Pick<ManagementState, 'screen' | 'ready' | 'observations'>, selected: readonly string[] = [],
    format: ManagementExportFormat = 'json'): string {
    const selectedSet = new Set(selected), observations = state.observations.filter(item => !selectedSet.size || selectedSet.has(item.id));
    const document = `${JSON.stringify({ schema: 'airk.management.export/1', screen: state.screen, readiness: state.ready,
        selection: selectedSet.size ? [...selectedSet] : 'complete', complete: !selectedSet.size,
        omitted_observations: state.observations.length - observations.length,
        observations }, null, 2)}\n`;
    if (format === 'json') return document;
    let fenceLength = 3;
    for (const [run] of document.matchAll(/`+/g)) fenceLength = Math.max(fenceLength, run.length + 1);
    const fence = '`'.repeat(fenceLength);
    const coverage = selectedSet.size ? 'Selected observations' : 'Complete observations';
    return `# AIRK management — ${coverage}\n\n${fence}json\n${document}${fence}\n`;
}
