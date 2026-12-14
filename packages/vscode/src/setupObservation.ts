// SPDX-License-Identifier: Apache-2.0
import type { AirkctlSession } from './airkctl/session';
import { agentEntries, listAgents } from './airkctl/agents/index';
import { libraryCommands, WindowScopeError } from './airkctl/features/windowScope';
import { catalogObject } from './indexingCatalog';
import { statusSummary } from './explorerStatus';
import type { SetupFacts } from './setupReadiness';

export const indexIdPattern = /^idx_[0-9a-f]{32}$/;
type Session = Pick<AirkctlSession, 'control' | 'invoke' | 'json'>;
type TextFacts = Pick<SetupFacts, 'textReady' | 'textFilesDone' | 'textFilesTotal'>;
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
    const current = sampledJob.state === 'running' || sampledJob.state === 'pending';
    const job = current ? sampledJob : record(value.pending_job ?? (Array.isArray(value.queued_jobs) ? value.queued_jobs[0] : undefined));
    const updatesText = (kind: unknown) => kind === 'index' || kind === 'reconcile' || kind === 'rebuild';
    if (!updatesText(job.kind) || value.project_paused === true) {
        return updatesText(sampledJob.kind) && sampledJob.state === 'failed' ? { textReady: 'failed' } : {};
    }
    const progress = current ? record(sample.progress) : {};
    const done = fileCount(progress.captured_files), total = fileCount(progress.total_files);
    return done !== undefined && total !== undefined && done <= total
        ? { textReady: 'building', textFilesDone: done, textFilesTotal: total } : { textReady: 'building' };
}

export async function observeSetupIndex(session: Session, indexId: string): Promise<TextFacts> {
    const [status, detail] = await Promise.allSettled([
        session.json(['index', 'status', '--index', indexId]),
        catalogDetail(session, 'index', indexId),
    ]);
    let noPublicationObserved = false;
    if (status.status === 'fulfilled') {
        const response = record(status.value), tool = record(response.result);
        if (response.status === 'tool_result' && tool.isError === false) {
            const content = record(tool.structuredContent);
            const member = Array.isArray(content.members) ? content.members.map(record).find(row =>
                row.index_id === indexId && row.outcome === 'complete' && row.is_error === false) : undefined;
            const body = content.schema === 'airk.combined-read/1'
                ? record(record(member?.result).structuredContent ?? member?.result) : content;
            const publication = statusSummary(body).indexState;
            if (publication === 'available') return { textReady: 'ready' };
            noPublicationObserved = publication === 'unavailable';
            const evidence = textWork(body.work);
            if (evidence.textReady !== undefined) return evidence;
        }
    }
    const binding = detail.status === 'fulfilled' ? record(detail.value?.backing).binding : undefined;
    if (typeof binding === 'string' && /^[0-9a-f]{64}$/.test(binding)) {
        const progress = await session.control({ progress: { project: binding } });
        if (progress.status === 'progress') {
            const evidence = textWork({ progress: progress.observation, pending_job: progress.pending_job,
                queued_jobs: progress.queued_jobs, project_paused: progress.project_paused });
            if (evidence.textReady !== undefined || noPublicationObserved) return evidence;
        }
    }
    throw Error('AIRK could not check whether text search is ready.');
}

export async function observeSetupAgent(session: Session, folder: string): Promise<boolean | undefined> {
    const report = record(await listAgents({ session }, [folder], false));
    const entries = agentEntries(report);
    if (entries.some(entry => entry.transport === 'https' && entry.status === 'ok')) return true;
    if (!Array.isArray(report.blockers) || report.blockers.length || entries.some(entry => entry.status === null)) return;
    return false;
}

export type SetupObservation = FolderFacts & TextFacts & {
    agentConnected?: boolean;
    checking: boolean;
    outdated: boolean;
};

type Reads = {
    folder(folder: string): Promise<FolderFacts>;
    index(id: string): Promise<TextFacts>;
    agent(folder: string): Promise<boolean | undefined>;
    changed(): void;
};
type Timing = { now(): number; later(callback: () => void, delay: number): () => void };
const timing: Timing = {
    now: Date.now,
    later: (callback, delay) => {
        const timer = setTimeout(callback, delay);
        return () => clearTimeout(timer);
    },
};

const FOCUS_INTERVAL = 30_000;
const PROGRESS_INTERVAL = 10_000;
const PROGRESS_LIMIT = 30;

export class SetupObservationReader {
    observation: SetupObservation = { checking: false, outdated: false };
    private key?: string;
    private generation = 0;
    private request?: Promise<void>;
    private repeat?: Promise<void>;
    private started = -Infinity;
    private visible = false;
    private polls = 0;
    private pollInFlight = false;
    private indexReadFailed = false;
    private cancelPoll?: () => void;

    constructor(private readonly reads: Reads, private readonly time: Timing = timing) {}

    refresh(key?: string, folder?: string, explicit = false): Promise<void> {
        if (this.key !== key) {
            this.stopPoll();
            this.key = key;
            this.generation++;
            this.request = undefined;
            this.repeat = undefined;
            this.started = -Infinity;
            this.polls = 0;
            this.indexReadFailed = false;
            this.observation = { checking: false, outdated: false };
            this.reads.changed();
        }
        if (!key || !folder) return Promise.resolve();
        if (this.request) {
            if (!explicit) return this.request;
            // An explicit check after an edit needs observations newer than the read already in flight.
            if (!this.repeat) {
                const pending: Promise<void> = this.request.then(() => {
                    if (this.repeat !== pending || this.key !== key) return;
                    this.repeat = undefined;
                    return this.refresh(key, folder, true);
                });
                this.repeat = pending;
            }
            return this.repeat;
        }
        const now = this.time.now();
        if (!explicit && now - this.started < FOCUS_INTERVAL) return Promise.resolve();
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
        this.visible = visible;
        if (visible) this.schedulePoll();
        else this.stopPoll();
    }

    dispose(): void {
        this.generation++;
        this.key = undefined;
        this.repeat = undefined;
        this.visible = false;
        this.stopPoll();
    }

    private async read(folder: string, generation: number): Promise<void> {
        const [index, agent] = await Promise.allSettled([this.reads.folder(folder), this.reads.agent(folder)]);
        if (generation !== this.generation) return;
        const previous = this.observation;
        let outdated = index.status === 'rejected' || agent.status === 'rejected';
        const next: SetupObservation = { ...previous, checking: false, outdated };
        if (agent.status === 'fulfilled') next.agentConnected = agent.value;
        if (index.status === 'fulfilled') {
            const facts = index.value;
            Object.assign(next, { indexCount: facts.indexCount, indexId: facts.indexId, projectHasIndex: facts.projectHasIndex, projectIds: facts.projectIds });
            if (facts.indexId !== previous.indexId) {
                next.textReady = next.textFilesDone = next.textFilesTotal = undefined;
                this.polls = 0;
            }
            if (facts.indexId) {
                try {
                    const text = await this.reads.index(facts.indexId);
                    if (generation !== this.generation) return;
                    if (text.textReady === 'building' && previous.textReady !== 'building') this.polls = 0;
                    this.applyText(next, text);
                    this.indexReadFailed = false;
                } catch {
                    if (generation !== this.generation) return;
                    outdated = true;
                    this.indexReadFailed = true;
                }
            }
        }
        next.outdated = outdated;
        this.observation = next;
        this.reads.changed();
        this.schedulePoll();
    }

    private applyText(value: SetupObservation, text: TextFacts): void {
        value.textReady = text.textReady;
        value.textFilesDone = text.textFilesDone;
        value.textFilesTotal = text.textFilesTotal;
    }

    private schedulePoll(): void {
        const indexId = this.observation.indexId;
        if (!this.visible || this.cancelPoll || this.pollInFlight || !indexId || this.observation.checking
            || this.indexReadFailed || this.observation.textReady !== 'building' || this.polls >= PROGRESS_LIMIT) return;
        const generation = this.generation;
        this.cancelPoll = this.time.later(() => {
            this.cancelPoll = undefined;
            void this.poll(indexId, generation);
        }, PROGRESS_INTERVAL);
    }

    private async poll(indexId: string, generation: number): Promise<void> {
        if (!this.visible || this.generation !== generation) return;
        this.polls++;
        this.pollInFlight = true;
        let next: SetupObservation;
        try {
            const text = await this.reads.index(indexId);
            next = { ...this.observation };
            this.applyText(next, text);
        } catch {
            next = { ...this.observation, outdated: true };
            if (this.generation === generation) this.indexReadFailed = true;
        } finally {
            this.pollInFlight = false;
        }
        if (this.visible && this.generation === generation) {
            this.observation = next;
            this.reads.changed();
        }
        this.schedulePoll();
    }

    private stopPoll(): void {
        this.cancelPoll?.();
        this.cancelPoll = undefined;
    }
}
