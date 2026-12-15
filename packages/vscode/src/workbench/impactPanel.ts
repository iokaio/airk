// SPDX-License-Identifier: Apache-2.0
// Impact on the Evidence page of the VS Code Workbench: what the changed files of one folder touch. The changes come
// from Git in VS Code, or from what the person pasted when Git cannot be read.
import { createHash } from 'node:crypto';
import type { ImpactPlace, ImpactTask, ImpactView } from '../../../ui/src/workbench/impactTypes';
import { ToolCallError, type AirkctlToolSession } from '../airkctl/tools';
import { nativeRefusal } from '../agentFacts';
import { GitUnavailable, workingTreeChanges } from '../management/impact/workingTree';
import { materializeNativeMetadata } from '../nativeMetadata';
import { failureOf } from '../workbenchSearchRows';
import { evidencePayload, type EvidenceInput, type EvidenceObservation } from './evidenceReads';
import { diagnosticOf, impactRefusal, impactView } from './searchProjection';
import type { ImpactMessage, ImpactState, SearchLocation } from './contracts';

type Grant = { namespace: unknown; revision: unknown; identity: string; projects: readonly string[]; indexes: readonly string[] };
type Folder = { readonly id: string; readonly name: string };
type Source = { readonly id: string; readonly path: string };
type Files = readonly Record<string, unknown>[];
type Read = { grant: Grant; project: string; index: string; task: ImpactTask; folder: string; folders: readonly Folder[]; sources: readonly Source[];
    input: unknown; files: Files; next?: number; page: { args: EvidenceInput; result: EvidenceInput }; observations: readonly EvidenceObservation[] };

const FOLDERS_CHANGED = 'The folders of this window changed. Read the impact again.';
const ITEM_LIMIT = 65536;
const LABELS: Record<ImpactTask, string> = { changes: 'Changed files', impact: 'Impact candidates', tests: 'Test candidates' };
const object = (value: unknown): EvidenceInput => value && typeof value === 'object' && !Array.isArray(value) ? value as EvidenceInput : {};
const records = (value: unknown): EvidenceInput[] => Array.isArray(value) ? value.map(object) : [];

export class WorkbenchImpactController {
    private generation = 0;
    private transport?: AirkctlToolSession;
    private held?: Read;
    private places = new Map<string, SearchLocation>();

    constructor(private readonly deps: {
        /** What this window may read now. Without it no folder was chosen. */
        grant(): Grant | undefined;
        project(): string | undefined;
        folders(): Promise<readonly Folder[]>;
        sources(transport: AirkctlToolSession, index: string, project: string, current: () => boolean): Promise<readonly Source[]>;
        transport(): AirkctlToolSession;
        scope(): Parameters<typeof workingTreeChanges>[0]['scope'];
        control(request: object): Promise<unknown>;
        attach(identity: string, text: string, label: string): Promise<void>;
        current(): ImpactState | undefined;
        changed(state: ImpactState): void;
    }) {}

    cancel(): void {
        this.generation++;
        this.transport?.close();
        this.transport = this.held = undefined;
        this.places.clear();
    }
    location(id: string): SearchLocation | undefined { return this.places.get(id); }
    locations(): readonly SearchLocation[] { return [...this.places.values()]; }
    /** The replies behind the result on view. */
    observations(): readonly EvidenceObservation[] { return this.held?.observations ?? []; }

    async run(message: Extract<ImpactMessage, { type: 'impact.read' | 'impact.next' }>): Promise<void> {
        if (this.transport) return;
        const more = message.type === 'impact.next', prior = this.held, before = this.deps.current();
        if (more && prior?.next === undefined) return;
        const generation = ++this.generation, grant = this.deps.grant(), binding = JSON.stringify(grant), project = this.deps.project();
        const { index, task } = more ? prior! : message, pasted = more ? before!.asked.pasted : !!message.input;
        const asked = { task, index, folder: more ? prior!.folder : '', pasted };
        const show = (state: Partial<ImpactState>) => this.deps.changed({ asked, ...(before?.view && { view: before.view, shown: before.shown, more: before.more, attach: before.attach, rows: this.deps.current()?.rows }), ...state });
        show({ busy: more ? 'more' : 'read' });
        const transport = this.transport = this.deps.transport();
        try {
            if (!grant || !project || !grant.indexes.includes(index)) throw new Error('Choose folders for this window first.');
            const requireCurrent = () => { if (generation !== this.generation || binding !== JSON.stringify(this.deps.grant())) throw new Error(FOLDERS_CHANGED); };
            const observations: EvidenceObservation[] = more ? [...prior!.observations] : [];
            const call = async (name: string, args: EvidenceInput, timeout = 90_000) => {
                const request = { name, arguments: args };
                let response: unknown;
                try { response = await transport.request('tools/call', request, timeout); }
                catch (error) { if (!(error instanceof ToolCallError) || !error.result) throw error; response = { ...error.result, isError: true }; }
                requireCurrent();
                observations.push({ request, response });
                return response;
            };
            const folders = more ? prior!.folders : await this.deps.folders();
            requireCurrent();
            asked.folder = folders.find(row => row.id === index)?.name ?? 'this folder';
            show({ busy: more ? 'more' : 'read' });
            const input = more ? prior!.input : message.input ?? await workingTreeChanges({ grant, index, scope: this.deps.scope(), requireCurrent, control: this.deps.control,
                call: (name, args) => call(name, args, 30_000) });
            const sources = more ? prior!.sources : await this.deps.sources(transport, index, project, () => generation === this.generation);
            requireCurrent();
            const unchanged = !more && !message.input && !records(object(input).files).length;
            let files: Files = [], args: EvidenceInput = {}, result: EvidenceInput = { files, total: 0 };
            if (!unchanged) {
                args = { input, view: task, ...(more && { offset: prior!.next }), response_mode: 'full' };
                const response = await call('review_changes', args), body = evidencePayload(response) ?? {};
                const refused = object(response).isError === true || nativeRefusal(body) || !Array.isArray(body.files);
                if (refused) {
                    const error = diagnosticOf(object(body.error ?? object(response).error));
                    show({ failure: { message: impactRefusal(error, asked.folder), settings: error.code === 'tool_disabled' } });
                    return;
                }
                result = body;
                files = records(body.files);
                // The service reviews one folder at a time. Where the window has more, the files are read in the chosen one.
                if (grant.indexes.length > 1) {
                    files = await this.readEach(files, task, (tool, input) => call('airk_' + tool, { ...input, project_ids: [project], index_ids: [index], member_availability: 'report', response_mode: 'full' }), index);
                    result = { ...body, files, read_errors: files.some(file => records(file.reads).some(read => object(read.response).isError === true)) };
                }
            }
            const all = [...(more ? prior!.files : []), ...files], next = typeof result.next_offset === 'number' ? result.next_offset : undefined;
            this.held = { grant, project, index, task, folder: asked.folder, folders, sources, input, files: all, next, page: { args, result }, observations };
            const view = impactView({ task, index, files: all, reply: result,
                project: { id: project, members: folders.map(row => ({ ...row, roots: row.id === index ? sources.map(({ id }) => ({ id })) : [] })) } });
            const off = files.some(file => records(file.reads).some(read => object(object(object(read.response).structuredContent).error).code === 'tool_disabled'));
            show({ view: this.publish(unchanged ? { ...view, status: `Git shows no changed files in ${asked.folder}.` } : view, sources), shown: { ...asked }, more: next !== undefined, rows: undefined,
                attach: unchanged ? undefined : { ready: Buffer.byteLength(this.attachment(), 'utf8') <= ITEM_LIMIT }, ...(off ? { settings: true } : { settings: undefined }) });
        } catch (error) {
            if (generation !== this.generation) return;
            if (error instanceof GitUnavailable) show({ failure: { message: error.message, reason: String(error.cause), paste: true } });
            else {
                const { code, message: said, transport: unreached } = failureOf(error);
                show({ failure: { message: unreached ? 'AIRK could not reach its local service. Check it, then read the impact again.' : code ? impactRefusal({ code }, asked.folder || 'this folder') : said ?? FOLDERS_CHANGED } });
            }
        } finally {
            transport.close();
            if (this.transport === transport) this.transport = undefined;
        }
    }

    /** Adds the last page that was read to the evidence for the next message. */
    async attach(): Promise<void> {
        const held = this.held, state = this.deps.current();
        if (!held || !state?.attach?.ready) return;
        let message = 'Added to context.';
        try { await this.deps.attach(held.grant.identity, this.attachment(), LABELS[held.task] + ' · ' + held.folder); }
        catch (error) { message = error instanceof Error ? error.message : String(error); }
        const now = this.deps.current();
        if (this.held === held && now) this.deps.changed({ ...now, attach: { ready: true, message } });
    }

    private attachment(): string {
        const { args, result } = this.held!.page;
        return JSON.stringify({ arguments: args, result }, null, 2);
    }

    private async readEach(files: Files, task: ImpactTask, call: (tool: string, args: EvidenceInput) => Promise<unknown>, index: string): Promise<Files> {
        const read = async (tool: string, args: EvidenceInput) => {
            const reply = materializeNativeMetadata(evidencePayload(await call(tool, args)) ?? {}), [member, ...others] = records(reply.members);
            const own = reply.schema === 'airk.combined-read/1' && !others.length && member?.index_id === index ? member : undefined;
            const body = own ? evidencePayload(own.result) ?? {} : reply;
            return { request: { tool, arguments: args }, response: { structuredContent: body,
                isError: !own || own.is_error === true || own.outcome !== 'complete' && own.outcome !== 'partial' || !!nativeRefusal(body) } };
        };
        const found: Record<string, unknown>[] = [];
        for (const file of files) {
            const reads: object[] = [], { original_path } = object(file.change);
            for (const path of [...(typeof original_path === 'string' ? [original_path] : []), file.path]) {
                reads.push(await read('file_info', { path }));
                if (task === 'impact') reads.push(await read('related_code', { target: path, purpose: 'change', detail: true }));
                if (task !== 'changes' && file.test_candidate !== true) reads.push(await read('covering_tests', { path }));
            }
            found.push({ ...file, reads });
        }
        return found;
    }

    /** The page gets a handle for each place. Where it is, and which version it belongs to, stays here. */
    private publish(view: ImpactView, sources: readonly Source[]): ImpactView {
        this.places.clear();
        const held = <Row extends { source?: ImpactPlace }>(row: Row): Row => {
            const { source } = row;
            if (!source) return row;
            const id = createHash('sha256').update('impact ' + source.key, 'utf8').digest('hex').slice(0, 32);
            this.places.set(id, { id, generation: 0, indexId: source.indexId, indexName: source.indexName, root: sources.find(root => root.id === source.rootId)?.path ?? '',
                relative: source.path, startLine: source.range.start, endLine: source.range.end, name: source.path, role: '', text: '', sourceState: 'indexed_only', coverage: 'complete', truncated: false,
                origin: { index_id: source.indexId, source_root_id: source.rootId, project_ids: [...source.projects], source_relative_path: source.relative,
                    publication: { token: source.revision } as SearchLocation['origin']['publication'] } });
            return { ...row, source: { ...source, key: id } };
        };
        return { ...view, rows: view.rows.map(held), files: view.files.map(held) };
    }
}
