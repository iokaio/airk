// SPDX-License-Identifier: Apache-2.0
import type { ConnectionState, IndexState, ProjectSummary, ReadRouteView, SourceUpdate, StatusSummary } from './explorerContracts';
import { comparePublicationVector } from './publications';
import { observedConcurrency } from './indexingCatalog';
import { folderFreshness, type FreshnessState } from './savedSourceObservation';

type Value = Record<string, unknown>;
const obj = (value: unknown): Value => value && typeof value === 'object' && !Array.isArray(value) ? value as Value : {};
const count = (value: unknown): number | undefined => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : undefined;

/** Worst first. */
const FRESHNESS: readonly FreshnessState[] = ['unknown', 'changes_detected', 'refreshing', 'current'];
const SOURCE_UPDATES: readonly SourceUpdate[] = ['failed', 'interrupted', 'running', 'pending', 'paused', 'unknown', 'idle'];

/**
 * The work that one folder's freshness report implies. A folder that nothing watches has none waiting. After a gap
 * in watching, nobody knows whether changes wait, so the report names none.
 */
function sourceUpdate(freshness: Value): SourceUpdate {
    if (freshness.state === 'refreshing') { return 'running'; }
    if (freshness.reason === 'reconciliation_failed' || typeof freshness.failure === 'string') { return 'failed'; }
    if (freshness.reason === 'paused') { return 'paused'; }
    if (freshness.reason === 'reconciliation_interrupted') { return 'interrupted'; }
    if (freshness.state === 'changes_detected' || freshness.reason === 'reconciliation_pending') { return 'pending'; }
    return freshness.state === 'current' || ['unwatched', 'polled'].includes(String(freshness.reason)) ? 'idle' : 'unknown';
}

/** Prefer the complete MCP snapshot; use console metadata until it arrives. Never combine revisions. */
export function indexContents(project: ProjectSummary, status?: StatusSummary) {
    if(status)return {...status};
    return {indexState:project.indexState,files:project.indexedFiles,chunks:undefined,
        discoveryState:project.discoveryState,publication:project.publication,observedAt:project.observedAt,sourceUpdate:undefined};
}

export function sourceWorkExplanation(update?:SourceUpdate):string {
    return ({pending:'More saved changes are waiting to be indexed.',running:'Updating the text index from saved source changes.',
        paused:'Source updates are paused.',interrupted:'The latest source update did not finish; the published snapshot is shown above.',failed:'The latest source update failed; the published snapshot is shown above.',
        idle:'No source update is currently reported as pending. This does not verify unsaved or live file contents.'} as Record<string,string>)[update??'']??'Current source-update status has not been reported in this observation.';
}

/** airk_status payload → published readiness summary. Unknown or absent values stay unknown. */
export function statusSummary(payload: Value, observedAt = Date.now(), rawPayload: Value = payload): StatusSummary {
    if (payload.schema === 'airk.combined-read/1') { return combinedStatusSummary(payload, observedAt, rawPayload); }
    const indexState: IndexState = payload.index_state === 'available' ? 'available' : payload.index_state === 'unavailable' ? 'unavailable' : 'unknown';
    const publication = obj(payload.publication), freshness = obj(payload.freshness), discovery=obj(payload.discovery_readiness);
    const runtime = obj(payload.runtime), work = obj(payload.work), indexError = obj(payload.index_error);
    // `work.progress` is the native ProgressObservation: counters in `.progress`, the sampled job in `.job`.
    const sample = obj(work.progress), progress = Object.keys(obj(sample.progress)).length ? obj(sample.progress) : sample, sampledJob = obj(sample.job);
    const runtimeVersions = ([['MCP frontend (airk)', 'mcp_frontend'], ['Index worker (airk)', 'index_worker']] as const).map(([label, key]): readonly [string, string] => {
        const observed = obj(runtime[key]), process = obj(observed.process);
        const version = typeof process.version === 'string' ? process.version.slice(0, 64) : 'not observed';
        const basis = typeof observed.basis === 'string' ? observed.basis.slice(0, 80) : 'no process observation';
        return [label, `${version} · ${basis}${count(process.process_id) !== undefined ? ` · PID ${process.process_id}` : ''}`];
    });
    const summary: StatusSummary = {
        indexState,
        ...(Object.keys(obj(payload.legacy_adoption)).length ? { legacyAdoption: structuredClone(obj(payload.legacy_adoption)) } : {}),
        freshness: folderFreshness(freshness), sourceUpdate: sourceUpdate(freshness),
        observedAt,
        ...(Array.isArray(payload.retired_vector_inputs) ? {
            retiredVectorInputs: payload.retired_vector_inputs.filter((name): name is string => typeof name === 'string'),
        } : {}),
        ...(typeof indexError.code === 'string' ? { indexError: indexError.code.slice(0, 128) } : {}),
        ...(indexError.code === 'memory_budget' && typeof indexError.message === 'string'
            ? { indexErrorMessage: indexError.message.slice(0, 96) } : {}),
        ...(typeof publication.token === 'string' ? { publication: publication.token } : {}),
        ...(count(payload.files) !== undefined ? { files: count(payload.files) } : {}),
        ...(count(payload.chunks) !== undefined ? { chunks: count(payload.chunks) } : {}),
        ...(typeof discovery.state==='string' ? {discoveryState:discovery.state.slice(0,64)} : {}),
        ...('versions_match' in runtime ? { versionsMatch: typeof runtime.versions_match === 'boolean' ? runtime.versions_match : null } : {}),
        ...(runtime.mcp_frontend || runtime.index_worker ? { runtimeVersions } : {}),
        ...(typeof progress.phase === 'string' ? { workPhase: progress.phase.slice(0, 64) } : {}),
        ...(typeof work.project_paused === 'boolean' ? { workPaused: work.project_paused } : {}),
        ...(typeof sampledJob.state === 'string' ? { workJobState: sampledJob.state.slice(0, 64) } : {}),
        ...(count(progress.committed_changes) !== undefined ? { workCommitted: count(progress.committed_changes) } : {}),
        ...(count(progress.captured_files) !== undefined ? { workCaptured: count(progress.captured_files) } : {}),
        ...(Object.keys(work).length ? { work: structuredClone(work) } : {}),
        ...(observedConcurrency(payload.query_concurrency) !== undefined ? { queryConcurrency: observedConcurrency(payload.query_concurrency) } : {}),
    };
    return summary;
}

function combinedStatusSummary(payload: Value, observedAt: number, rawPayload: Value): StatusSummary {
    const rows = Array.isArray(payload.members) && payload.members.length <= 32 ? payload.members.map(obj) : [];
    const seen = new Set<string>();
    const members = rows.map(member => {
        const indexId = typeof member.index_id === 'string' && /^idx_[0-9a-f]{32}$/.test(member.index_id) ? member.index_id : '';
        const envelope = obj(member.result);
        const body = Array.isArray(envelope.content) && Object.keys(obj(envelope.structuredContent)).length ? obj(envelope.structuredContent) : envelope;
        const valid = !!indexId && !seen.has(indexId) && body.schema !== 'airk.combined-read/1';
        seen.add(indexId);
        const stamp = count(body.observed_unix_ms), received = stamp === undefined ? observedAt : Math.min(stamp, observedAt);
        const outcome = valid && member.outcome === 'complete' && member.is_error !== true ? 'complete' : typeof member.outcome === 'string' ? member.outcome : 'unknown';
        return { indexId, outcome, status: statusSummary(valid && outcome === 'complete' ? body : {}, received) };
    });
    const usable = members.filter(member => member.outcome === 'complete' && member.status.indexState === 'available');
    const complete = rows.length > 0 && members.every(member => member.indexId && member.outcome === 'complete' && member.status.indexState === 'available');
    const sum = (key: 'files' | 'chunks'): number | undefined => {
        if (!usable.length || usable.some(member => member.status[key] === undefined)) { return undefined; }
        const value = usable.reduce((total, member) => total + member.status[key]!, 0);
        return Number.isSafeInteger(value) ? value : undefined;
    };
    // The weakest folder speaks for all of them, and among equals the one whose check is oldest or undated.
    const reports = members.map(member => member.status.freshness);
    const weakest = FRESHNESS.find(state => reports.some(report => report.state === state));
    const freshness = reports.filter(report => report.state === weakest)
        .sort((left, right) => (left.checkedAt ?? 0) - (right.checkedAt ?? 0))[0] ?? folderFreshness(undefined);
    const update = SOURCE_UPDATES.find(state => members.some(member => member.status.sourceUpdate === state)) ?? 'unknown';
    const partial = !complete || payload.partial === true;
    return {
        indexState: usable.length ? 'available' : members.length && members.every(member => member.status.indexState === 'unavailable') ? 'unavailable' : 'unknown',
        freshness, sourceUpdate: update, observedAt,
        ...(sum('files') !== undefined ? { files: sum('files') } : {}), ...(sum('chunks') !== undefined ? { chunks: sum('chunks') } : {}),
        ...(observedConcurrency(payload.query_concurrency) !== undefined ? { queryConcurrency: observedConcurrency(payload.query_concurrency) } : {}),
        combined: { available: usable.length, total: rows.length, partial,
            countsQualifier: `Counts sum ${usable.length} available member index(es), not unique sources.${partial ? ' Unavailable or unqueried members are omitted; their outcomes remain below.' : ''}`,
            members, ...(Object.keys(obj(payload.publication_vector)).length ? { publicationVector: obj(payload.publication_vector) } : {}), nativeResult: rawPayload },
    };
}

/** The selected index's live work (native Progress read) and read route, for the header (U103). */
export interface HeadlineWork {
    readonly jobState?: string;
    readonly pendingJobState?: string;
    readonly paused?: boolean;
    readonly committed?: number;
    readonly captured?: number;
    readonly route?: ReadRouteView;
}
/** The selected index's live work (its project summary) and read route, for `headline`. */
export function headlineWork(project: Pick<ProjectSummary, 'jobState' | 'pendingJobState' | 'paused' | 'committedChanges' | 'capturedFiles'> | undefined, route?: ReadRouteView): HeadlineWork {
    return { ...(project?.jobState ? { jobState: project.jobState } : {}), ...(project?.pendingJobState ? { pendingJobState: project.pendingJobState } : {}),
        ...(project?.paused !== undefined ? { paused: project.paused } : {}), ...(project?.committedChanges !== undefined ? { committed: project.committedChanges } : {}),
        ...(project?.capturedFiles !== undefined ? { captured: project.capturedFiles } : {}), ...(route ? { route } : {}) };
}
/** "indexing <committed>/<captured> files" when both counts are known, else "indexing…". */
export function indexingWord(committed: number | undefined, captured: number | undefined): string {
    return committed !== undefined && captured !== undefined ? `indexing ${committed.toLocaleString('en-US')}/${captured.toLocaleString('en-US')} files` : 'indexing…';
}
export const NOT_READABLE_WORD = 'not readable because it is outside every project';
/** One word for the status bar and pill: the worst current condition, never a merged "OK". A known
 * cause (running work, pause, no index set) is named; "index unavailable" is only the native
 * `index_state: unavailable` or another unexplained unreadable state. */
export function headline(connection: ConnectionState, status: StatusSummary | undefined, projects: number, work: HeadlineWork = {}): { word: string; severity: 'ok' | 'warn' | 'error' | 'info' } {
    if (connection === 'untrusted') { return { word: 'untrusted', severity: 'warn' }; }
    if (connection === 'incompatible') { return { word: 'incompatible', severity: 'error' }; }
    if (connection === 'disconnected') { return { word: 'disconnected', severity: 'error' }; }
    if (connection === 'connecting') { return { word: 'connecting', severity: 'info' }; }
    if (!projects) { return { word: 'no projects', severity: 'info' }; }
    // A starting service has observed no index yet. Retained or separately
    // sampled work, job, route and freshness are not current, so none of them
    // may replace it.
    if (status?.indexState === 'unknown' && status.indexError === 'service_starting') { return { word: 'starting…', severity: 'info' }; }
    if (status?.indexState === 'unknown' && status.indexError === 'memory_budget' && status.indexErrorMessage) {
        return { word: status.indexErrorMessage, severity: 'info' };
    }
    // A paused index keeps its job record; pause is the cause to name.
    if ((work.paused ?? status?.workPaused) === true) { return { word: 'paused', severity: 'info' }; }
    const jobState = work.jobState ?? status?.workJobState;
    if (jobState === 'running') {
        return { word: indexingWord(work.committed ?? status?.workCommitted, work.captured ?? status?.workCaptured), severity: 'info' };
    }
    if (work.route?.state === 'not_readable' || status?.indexError === 'index_read_unavailable') { return { word: NOT_READABLE_WORD, severity: 'warn' }; }
    if (!status) { return { word: connection === 'degraded' ? 'degraded' : 'ready', severity: connection === 'degraded' ? 'warn' : 'info' }; }
    if (status.combined?.partial) { return { word: status.combined.available ? 'partial indexes' : 'member status unknown', severity: 'warn' }; }
    if (status.indexState !== 'available') {
        if (work.pendingJobState === 'pending' || status.sourceUpdate === 'pending' || status.sourceUpdate === 'running') { return { word: 'indexing…', severity: 'info' }; }
        if (status.indexState === 'unknown' && status.indexError) { return { word: `not readable (${status.indexError})`.slice(0, 96), severity: 'warn' }; }
        return { word: 'index unavailable', severity: 'warn' };
    }
    if (status.sourceUpdate === 'failed' || status.sourceUpdate === 'interrupted') { return { word: 'attention', severity: 'error' }; }
    if (connection === 'degraded') { return { word: 'degraded', severity: 'warn' }; }
    if (status.sourceUpdate === 'running' || status.sourceUpdate === 'pending') { return { word: 'indexing', severity: 'info' }; }
    return { word: 'ready', severity: 'ok' };
}


/** Preserve separately sampled details without presenting them as freshly sampled.
 * Native counts/readiness always come from the scalar observation. A merged
 * scalar and detailed timestamps stay independent across subsequent cache hits.
 */
export function scalarWithRetainedDetails(scalar: StatusSummary, details?: StatusSummary, publicationDetailsValid = true): StatusSummary {
    if (!details) { return scalar; }
    const runtime = {
        ...(details.versionsMatch !== undefined ? { versionsMatch: details.versionsMatch } : {}),
        ...(details.runtimeVersions !== undefined ? { runtimeVersions: details.runtimeVersions } : {}),
    };
    const samePublication = publicationDetailsValid && (scalar.combined && details.combined
        ? comparePublicationVector({ authority: 'same-bound-status', vector: scalar.combined.publicationVector }, { authority: 'same-bound-status', vector: details.combined.publicationVector }) === 'equal'
        : scalar.publication !== undefined && scalar.publication === details.publication);
    const publicationDetails = samePublication ? {
        ...(details.workPhase !== undefined ? { workPhase: details.workPhase } : {}),
        ...(details.workPaused !== undefined ? { workPaused: details.workPaused } : {}),
    } : {};
    const retained = Object.keys(runtime).length + Object.keys(publicationDetails).length > 0;
    return { ...runtime, ...publicationDetails, ...scalar,
        ...(retained ? { detailsObservedAt: details.detailsObservedAt ?? details.observedAt } : {}) };
}

/** The Management version line, shown even when no service is found. The
 * extension version is this bundle's; the service version is only what a live
 * health observation of a connected service reported. */
export function installedVersions(extensionVersion: string, service?: { readonly connected: boolean; readonly serviceVersion?: string }): string {
    const observed = !service ? 'not observed' : !service.connected ? 'not connected' : service.serviceVersion ?? 'version not reported';
    return `VS Code extension ${extensionVersion} · AIRK Service ${observed}`;
}
