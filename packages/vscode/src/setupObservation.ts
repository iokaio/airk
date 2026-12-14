// SPDX-License-Identifier: Apache-2.0
import type { AirkctlSession } from './airkctl/session';
import { agentEntries, listAgents } from './airkctl/agents/index';
import { libraryCommands, WindowScopeError } from './airkctl/features/windowScope';
import { catalogObject } from './indexingCatalog';
import { statusSummary } from './explorerStatus';
import type { SetupFacts } from './setupReadiness';

export const indexIdPattern = /^idx_[0-9a-f]{32}$/;
type Session = Pick<AirkctlSession, 'control' | 'invoke' | 'json'>;
type TextFacts = Pick<SetupFacts, 'textReady' | 'textFilesDone' | 'textFilesTotal' | 'vectorsReady'>;
type IndexRead = TextFacts & {
    meaningSearch?: 'not_ready' | 'not_set_up';
    removed?: true;
};
export type FolderFacts = Pick<SetupFacts, 'indexCount' | 'projectHasIndex'> & { indexId?: string; projectIds?: readonly string[] };

const record = (value: unknown) => value && typeof value === 'object' && !Array.isArray(value)
    ? value as Record<string, unknown> : {};
const fileCount = (value: unknown) => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : undefined;

export async function observeSetupFolder(session: Session, folder: string): Promise<FolderFacts> {
    try {
        const resolved = await libraryCommands(session).resolveFolder!(folder);
        // A stored default can name indexes unrelated to this workspace folder.
        // It is routing evidence, not proof that this folder itself is indexed.
        return 'workspace' in resolved ? {} : { indexCount: 1, indexId: resolved.index.id,
            projectHasIndex: true, projectIds: resolved.selection.project_ids };
    } catch (error) {
        if (!(error instanceof WindowScopeError)) throw error;
        const native = error.nativeResponse;
        const uncovered = record(native?.uncovered_index);
        if (typeof uncovered.id === 'string' && indexIdPattern.test(uncovered.id)) {
            return { indexCount: 1, indexId: uncovered.id, projectHasIndex: false };
        }
        if (Array.isArray(native?.covering_indexes)) {
            const candidates: unknown[] = native.covering_indexes;
            return { indexCount: candidates.length };
        }
        throw error;
    }
}

async function catalogDetail(session: Session, kind: 'index' | 'project', id: string): Promise<Record<string, unknown> | undefined> {
    const response = await session.control({ catalog_detail: { entity: { kind, id }, expected_catalog_revision: null } });
    if (response.status !== 'catalog_detail') throw Error('AIRK could not check the current catalog.');
    const detail = catalogObject(response.detail);
    if (detail.item === null) return;
    const item = catalogObject(detail.item), value = catalogObject(item.value);
    if (item.kind !== kind || value.id !== id) throw Error('AIRK returned another catalog entry.');
    return value;
}

export async function setupProjectName(session: Session, id: string): Promise<string | undefined> {
    const project = await catalogDetail(session, 'project', id);
    if (!project) return;
    if (typeof project.name !== 'string' || !project.name.trim()) throw Error('AIRK did not report the current project name.');
    return project.name;
}

function textWork(work: unknown): TextFacts {
    const value = record(work);
    const sample = record(value.progress);
    const sampledJob = record(sample.job);
    const updatesText = (kind: unknown) => kind === 'index' || kind === 'reconcile' || kind === 'rebuild';
    const activeText = (job: Record<string, unknown>) => updatesText(job.kind) && (job.state === 'running' || job.state === 'pending');
    const current = activeText(sampledJob);
    const queued = [value.pending_job, ...(Array.isArray(value.queued_jobs) ? value.queued_jobs : [])];
    if ((!current && !queued.some(job => activeText(record(job)))) || value.project_paused === true) {
        return updatesText(sampledJob.kind) && sampledJob.state === 'failed' ? { textReady: 'failed' } : {};
    }
    const progress = current ? record(sample.progress) : {};
    const done = fileCount(progress.captured_files), total = fileCount(progress.total_files);
    return done !== undefined && total !== undefined && done <= total
        ? { textReady: 'building', textFilesDone: done, textFilesTotal: total } : { textReady: 'building' };
}

export async function observeSetupIndex(session: Session, indexId: string): Promise<IndexRead> {
    const readPublication = async () => {
        const tool = record(await session.json(['index', 'status', '--index', indexId]));
        return tool.isError === false ? statusSummary(record(tool.structuredContent)) : undefined;
    };
    const [status, detail] = await Promise.allSettled([readPublication(), catalogDetail(session, 'index', indexId)]);
    if (detail.status === 'fulfilled' && !detail.value) return { removed: true };
    const published = (summary: ReturnType<typeof statusSummary>): IndexRead => ({
        textReady: 'ready',
        ...(summary.semantic === 'ready' ? { vectorsReady: 'ready' }
            : summary.semantic === 'disabled' ? { meaningSearch: 'not_set_up' }
                : summary.semantic !== 'unknown' ? { meaningSearch: 'not_ready' } : {}),
    });
    if (status.status === 'fulfilled' && status.value?.indexState === 'available') return published(status.value);
    const binding = detail.status === 'fulfilled' ? record(detail.value?.backing).binding : undefined;
    if (typeof binding === 'string' && /^[0-9a-f]{64}$/.test(binding)) {
        const progress = await session.control({ progress: { project: binding } });
        if (progress.status === 'progress') {
            const evidence = textWork({ progress: progress.observation, pending_job: progress.pending_job,
                queued_jobs: progress.queued_jobs, project_paused: progress.project_paused });
            if (evidence.textReady !== undefined) return evidence;
            if (status.status === 'fulfilled' && status.value?.indexState === 'unavailable') {
                // The index may have published between the status and progress reads.
                const current = await readPublication();
                if (current?.indexState === 'available') return published(current);
                if (current?.indexState === 'unavailable') return evidence;
            }
        }
    }
    throw Error('AIRK could not check whether text search is ready.');
}

type AgentFacts = { agentConnected?: boolean; connectedAgent?: string };

export async function observeSetupAgent(session: Session, folder: string): Promise<AgentFacts> {
    const report = record(await listAgents({ session }, [folder], false));
    const entries = agentEntries(report);
    const connected = entries.find(entry => entry.transport === 'https' && entry.status === 'ok');
    if (connected) return { agentConnected: true, connectedAgent: connected.agent };
    if (!Array.isArray(report.blockers) || report.blockers.length || entries.some(entry => entry.status === null)) return {};
    return { agentConnected: false };
}

export type SetupObservation = FolderFacts & Omit<IndexRead, 'removed'> & AgentFacts & {
    checking: boolean;
    outdated: boolean;
};

type Reads = {
    folder(folder: string): Promise<FolderFacts>;
    index(id: string): Promise<IndexRead>;
    agent(folder: string): Promise<AgentFacts | undefined>;
    changed(): void;
};
type Timing = { now(): number; later(callback: () => void, delay: number): () => void };
const timing: Timing = {
    now: () => performance.now(),
    later: (callback, delay) => {
        const timer = setTimeout(callback, delay);
        return () => clearTimeout(timer);
    },
};

const FOCUS_INTERVAL = 30_000;
const FAST_PROGRESS_PERIOD = 5 * 60_000;
const FAST_PROGRESS_INTERVAL = 10_000;
const SLOW_PROGRESS_INTERVAL = 30_000;
const BACKGROUND_PROGRESS_INTERVAL = 60_000;

export class SetupObservationReader {
    observation: SetupObservation = { checking: false, outdated: false };
    private key?: string;
    private generation = 0;
    private request?: Promise<void>;
    private repeat?: Promise<void>;
    private started = -Infinity;
    private visible = false;
    private focused = false;
    private focusRevision = 0;
    private folder?: string;
    private folderReadFailed = false;
    private build?: { since: number; checkedAt: number; backedOff: boolean };
    private readOnFocus = false;
    private pollRequest?: { generation: number; done: Promise<void> };
    private cancelPoll?: () => void;

    constructor(private readonly reads: Reads, private readonly time: Timing = timing) {}

    refresh(key?: string, folder?: string, explicit = false): Promise<void> {
        if (this.key !== key) {
            this.stopPoll();
            this.key = key;
            this.folder = folder;
            this.generation++;
            this.request = undefined;
            this.repeat = undefined;
            this.started = -Infinity;
            this.build = undefined;
            this.folderReadFailed = false;
            this.readOnFocus = false;
            this.observation = { checking: false, outdated: false };
            this.reads.changed();
        }
        if (!key || !folder) return Promise.resolve();
        const active = this.request ?? (this.pollRequest?.generation === this.generation ? this.pollRequest.done : undefined);
        if (active) {
            if (!explicit) return active;
            // An explicit check after an edit needs observations newer than the read already in flight.
            if (!this.repeat) {
                const pending: Promise<void> = active.then(() => {
                    if (this.repeat !== pending || this.key !== key) return;
                    this.repeat = undefined;
                    return this.refresh(key, folder, true);
                });
                this.repeat = pending;
            }
            return this.repeat;
        }
        const now = this.time.now();
        if (!explicit && (this.build || now - this.started < FOCUS_INTERVAL)) return Promise.resolve();
        this.started = now;
        this.stopPoll();
        const generation = ++this.generation;
        this.observation = { ...this.observation, checking: true };
        this.reads.changed();
        const request = this.read(folder, generation).finally(() => {
            if (this.generation === generation) this.request = undefined;
        });
        this.request = request;
        return request;
    }

    setVisible(visible: boolean): void {
        if (this.visible === visible) return;
        this.visible = visible;
        this.stopPoll();
        this.schedulePoll();
    }

    setFocused(focused: boolean): void {
        if (this.focused === focused) return;
        this.focused = focused;
        this.focusRevision++;
        this.stopPoll();
        this.readOnFocus = focused && this.observation.textReady === 'building';
        this.schedulePoll();
    }

    dispose(): void {
        this.generation++;
        this.key = undefined;
        this.repeat = undefined;
        this.focused = false;
        this.stopPoll();
    }

    private async read(folder: string, generation: number): Promise<void> {
        void this.reads.agent(folder).then(facts => {
            const { agentConnected, connectedAgent } = facts ?? {};
            if (this.generation !== generation || (this.observation.agentConnected === agentConnected
                && this.observation.connectedAgent === connectedAgent)) return;
            this.observation = { ...this.observation, agentConnected, connectedAgent };
            this.reads.changed();
        }, () => { /* The optional connection check leaves the last observation in place. */ });

        const previous = this.observation;
        const next = { ...previous, checking: false };
        let folderFailed = await this.readFolder(next, folder);
        if (this.generation !== generation) return;
        let indexFailed = false;
        if (!folderFailed && next.indexId) {
            indexFailed = await this.readIndex(next, next.indexId);
            if (this.generation !== generation) return;
            if (previous.indexId === next.indexId && previous.textReady === 'building' && next.textReady === 'ready') {
                folderFailed = await this.readFolder(next, folder);
                if (this.generation !== generation) return;
            }
        }
        this.publish(next, folderFailed, indexFailed, folderFailed || indexFailed);
        this.schedulePoll();
    }

    private async readFolder(next: SetupObservation, folder: string): Promise<boolean> {
        try {
            const facts = await this.reads.folder(folder);
            if (facts.indexId !== next.indexId) this.applyText(next, {});
            next.indexCount = facts.indexCount;
            next.indexId = facts.indexId;
            next.projectHasIndex = facts.projectHasIndex;
            next.projectIds = facts.projectIds;
            return false;
        } catch {
            return true;
        }
    }

    private async readIndex(next: SetupObservation, index: string): Promise<boolean> {
        try {
            const text = await this.reads.index(index);
            if (text.removed) {
                next.indexCount = next.indexId = next.projectHasIndex = next.projectIds = undefined;
                this.applyText(next, {});
            } else {

                this.applyText(next, text);
            }
            return false;
        } catch {
            return true;
        }
    }

    private applyText(value: SetupObservation, text: IndexRead): void {
        value.textReady = text.textReady;
        value.textFilesDone = text.textFilesDone;
        value.textFilesTotal = text.textFilesTotal;
        if (text.vectorsReady) value.vectorsReady = text.vectorsReady;
        else delete value.vectorsReady;
        value.meaningSearch = text.meaningSearch;
    }

    private publish(next: SetupObservation, folderFailed: boolean, indexFailed: boolean, backedOff: boolean): void {
        this.folderReadFailed = folderFailed;
        next.agentConnected = this.observation.agentConnected;
        next.connectedAgent = this.observation.connectedAgent;
        next.outdated = folderFailed || indexFailed;
        if (next.textReady === 'building') {
            const now = this.time.now();
            const sameIndex = next.indexId === this.observation.indexId;
            this.build = { since: (sameIndex ? this.build?.since : undefined) ?? now, checkedAt: now, backedOff };
        } else {
            this.build = undefined;
        }
        this.readOnFocus = false;
        this.observation = next;
        this.reads.changed();
    }

    private schedulePoll(): void {
        const build = this.build, folder = this.folder, index = this.observation.indexId;
        if (!this.focused || this.cancelPoll || this.pollRequest || !build || !folder || !index || this.observation.checking) return;
        const interval = build.backedOff || !this.visible ? BACKGROUND_PROGRESS_INTERVAL
            : build.checkedAt - build.since < FAST_PROGRESS_PERIOD ? FAST_PROGRESS_INTERVAL : SLOW_PROGRESS_INTERVAL;
        const delay = this.readOnFocus ? 0 : Math.max(0, build.checkedAt + interval - this.time.now());
        const generation = this.generation, focus = this.focusRevision;
        this.cancelPoll = this.time.later(() => {
            this.cancelPoll = undefined;
            const done = this.poll(folder, index, generation, focus).finally(() => {
                this.pollRequest = undefined;
                this.schedulePoll();
            });
            this.pollRequest = { generation, done };
        }, delay);
    }

    private async poll(folder: string, index: string, generation: number, focus: number): Promise<void> {
        const current = () => this.focused && this.focusRevision === focus && this.generation === generation
            && this.observation.indexId === index;
        if (!current()) return;
        this.readOnFocus = false;
        const next = { ...this.observation };
        const indexFailed = await this.readIndex(next, index);
        if (!current()) return;
        let folderFailed = this.folderReadFailed;
        const published = next.textReady === 'ready';
        if (published) folderFailed = await this.readFolder(next, folder);
        if (!current()) return;
        this.publish(next, folderFailed, indexFailed, indexFailed || (published && folderFailed));
    }

    private stopPoll(): void {
        this.cancelPoll?.();
        this.cancelPoll = undefined;
    }
}
