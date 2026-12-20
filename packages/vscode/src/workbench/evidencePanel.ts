// SPDX-License-Identifier: Apache-2.0
import { searchCoverageReason, type PassageIndex } from './searchProjection';
import type { ErrorPresentation } from '../errorCatalog';
import { workbenchName } from './searchProjection';
import { evidenceAnswer, evidenceFolderLabel, evidenceReadFailure, publicationNotice } from './searchProjection';
import { createHash, randomBytes } from 'node:crypto';
import { basename, isAbsolute } from 'node:path';
import { combinedRows, validateSearchScope } from '../explorerSearch';
import { displayPath } from '../explorerSource';
import { confirmedNativeMetadata } from '../nativeMetadata';
import { indexedRelativePath, type TreeState, type SearchLocation, type WindowProject } from './contracts';
import { ToolCallError, type AirkctlToolSession, type ToolTransport } from '../airkctl/tools';
import type { EvidenceMessage, SearchState } from './contracts';
import type { QualifiedOrigin } from '../generated/i3';
import { failureOf } from '../workbenchSearchRows';
import {
    checkEvidenceCitations, continuationOf, evidencePayload, selectedEvidenceIndexes,
    type EvidenceAnswer, type EvidenceInput, type EvidenceObservation, type EvidenceRequest, type VerifiedRead,
} from './evidenceReads';

type EvidenceState = NonNullable<SearchState['evidence']>;
type EvidenceFolders = readonly { readonly id: string; readonly name: string }[];
const FOLDERS_CHANGED = 'The folders of this window changed. Read the evidence again.';
const TREE_CHANGED = 'The folders of this window changed. Refresh the project files.';
const TREE_UNREADABLE = 'The project files could not be read completely. Refresh them, then try again.';
type ReadAction = Exclude<EvidenceMessage, { type: 'evidence.export' }>;

/** The reads of the Evidence page. The session and native service own admission, and the page asks for a row by its handle. */
export class WorkbenchEvidenceController {
    private transport?: AirkctlToolSession;
    private next?: { request: EvidenceRequest; scope: string };
    private followups = new Map<string, { binding: string; plan: EvidenceInput }>();
    private generation = 0;
    private shown?: EvidenceAnswer;
    private places = new Map<string, SearchLocation>();
    /** The folders that the last read answered for. */
    selection?: EvidenceInput;

    constructor(private readonly deps: {
        readScope(): unknown;
        scopeArguments(): EvidenceInput;
        transport(): AirkctlToolSession;
        current(): EvidenceState | undefined;
        changed(state: EvidenceState): void;
        /** The names of the folders that a read can go to. A default that the window did not list has them only in its answer. */
        folders?(selection?: EvidenceInput): EvidenceFolders | Promise<EvidenceFolders>;
        /** The folder of an original on this computer, where the window knows it already. */
        root?(origin: QualifiedOrigin): string | undefined;
    }) {}

    cancel() {
        this.generation++;
        this.followups.clear();
        this.places.clear();
        this.shown = this.selection = undefined;
        this.transport?.close();
        this.transport = undefined;
        this.next = undefined;
    }

    location(id: string): SearchLocation | undefined { return this.places.get(id); }
    locations(): readonly SearchLocation[] { return [...this.places.values()]; }

    /** The page gets a handle for each place. Where it is, and which version it belongs to, stays here. */
    private publish(answer: EvidenceAnswer): EvidenceAnswer {
        this.shown = answer;
        this.places.clear();
        return { ...answer, rows: answer.rows.map(row => {
            const { source } = row;
            if (!source) return row;
            const id = createHash('sha256').update(source.key, 'utf8').digest('hex').slice(0, 32), root = this.deps.root?.(source.origin);
            this.places.set(id, { id, generation: 0, indexId: source.origin.index_id, indexName: row.folder, root: root ?? '', relative: source.path,
                startLine: source.start ?? 1, endLine: source.end ?? source.start ?? 1, name: row.title, role: '', text: row.text, sourceState: 'indexed_only',
                coverage: 'complete', truncated: false, origin: source.origin, ...(source.hash ? { contentHash: source.hash } : {}), ...(source.passage && row.text ? { passage: row.text } : {}) });
            return { ...row, source: { ...source, key: id, ...(root ? { root } : {}) } };
        }) };
    }

    async run(message: ReadAction) {
        if (this.transport) return;
        const generation = ++this.generation, binding = JSON.stringify(this.deps.readScope()), prior = this.next;
        const follow = message.type === 'evidence.follow' ? this.followups.get(message.id) : undefined;
        const more = message.type === 'evidence.next', read = more || message.type === 'evidence.read', before = this.deps.current();
        const observations: EvidenceObservation[] = [...before?.observations ?? []], kept = observations.length;
        if (message.type === 'evidence.follow') this.followups.clear();
        const { answer, rows, followups, omittedFollowups, folders } = before ?? { busy: false };
        const held = { answer, rows, folders, ...(message.type === 'evidence.follow' ? {} : { followups, omittedFollowups }) };
        const show = (state: Partial<EvidenceState>) => this.deps.changed({ busy: false, observations, ...held, rows: this.deps.current()?.rows, ...state });
        show({ busy: message.type === 'evidence.check' ? 'check' : more ? 'continue' : read ? 'read' : 'follow', ...(message.type === 'evidence.check' ? { checking: message.source } : {}) });
        let transport: AirkctlToolSession | undefined, named: EvidenceFolders = [];
        const input = message.type === 'evidence.read' ? message.input : more ? prior?.request : undefined;
        try {
            if (!binding || more && prior?.scope !== binding) throw new Error(FOLDERS_CHANGED);
            const scope = this.deps.scopeArguments();
            transport = this.deps.transport();
            this.transport = transport;
            const live = () => generation === this.generation && binding === JSON.stringify(this.deps.readScope());
            const ask = async (request: EvidenceRequest) => {
                const result = await readEditorEvidence(transport!, request, scope);
                if (!live()) throw new Error(FOLDERS_CHANGED);
                observations.push(result.observation);
                if (!Object.keys(result.payload).length) {
                    // The command was refused, so there is no reply of the tool that could say why.
                    const error = object(object(result.observation.response).error);
                    throw new Error(typeof error.message === 'string' ? error.message : 'AIRK gave no answer. Try again.', { cause: error });
                }
                return result;
            };
            if (message.type === 'evidence.follow') {
                if (!follow || follow.binding !== binding) throw Error('Read the evidence again before you follow it.');
                const request = { name: 'airk_parse', arguments: { schema: 'airk.parse.request/1', mode: 'execute',
                    response_mode: 'full', ...object(follow.plan.query_scope), plan: follow.plan } };
                let response: unknown;
                try { response = await transport.request('tools/call', request, 30000); }
                catch (error) { if (!(error instanceof ToolCallError) || !error.result) throw error; response = error.result; }
                if (!live()) throw new Error(FOLDERS_CHANGED);
                observations.push({ request, response });
                const [step] = records(follow.plan.steps), args = object(step.args), index_ids = object(follow.plan.query_scope).index_ids;
                const asked: EvidenceRequest = { tool: step.tool === 'symbols' ? 'airk_symbols' : 'airk_relationships', arguments: { ...args, index_ids } };
                const body = evidencePayload(response) ?? {}, folders = this.deps.current()?.folders ?? [];
                const found = evidenceAnswer(asked, evidencePayload(records(body.steps)[0]?.result) ?? body,
                    id => folders.find(row => row.id === id)?.name ?? 'Unavailable folder', evidenceFolderLabel(asked, folders));
                if ('failure' in found) { show({ failure: { ...found.failure, retry: false } }); return; }
                this.next = undefined;
                show({ answer: this.publish(found.answer), rows: undefined });
            } else if (message.type === 'evidence.check') {
                const batch = await checkEvidenceCitations(message.source, input => ask(message.indexId
                    ? { ...input, arguments: { ...input.arguments, index_ids: [message.indexId] } } : input));
                if (generation === this.generation) show({ batch });
            } else {
                if (!input) throw new Error('There is no further page. Read the evidence again.');
                named = await this.deps.folders?.() ?? [];
                const result = await ask(input), { payload } = result, selection = object(payload.selection);
                const asked = object(object(result.observation.request).arguments).index_ids;
                if (Array.isArray(asked) && records(payload.members).some(member => !asked.includes(member.index_id))) throw new Error('AIRK answered for other folders than the ones you asked about. Read the evidence again.');
                named = await this.deps.folders?.(selection) ?? named;
                if (!live()) throw new Error(FOLDERS_CHANGED);
                const name = (id: string) => named.find(row => row.id === id)?.name ?? 'Unavailable folder';
                const found = evidenceAnswer(input, payload, name, evidenceFolderLabel(input, named), more ? this.shown : undefined);
                if ('failure' in found) {
                    // The earlier answer stays, with its own replies and its own next page.
                    show({ failure: found.failure, observations: answer ? observations.slice(0, kept) : observations });
                    return;
                }
                this.next = found.next && { scope: binding, request: found.next };
                this.selection = selection;
                const choices = evidenceFollowups(input, payload, this.deps.readScope());
                this.followups.clear();
                const offered = choices.items.map(({ label, plan }) => {
                    const id = treeId();
                    this.followups.set(id, { binding, plan });
                    return { id, label };
                });
                show({ answer: this.publish(found.answer), observations: more ? observations : observations.slice(kept), ...(more ? {} : { rows: undefined }),
                    folders: named, followups: offered, omittedFollowups: choices.omitted });
            }
        } catch (error) {
            if (generation !== this.generation) return;
            const { code, message: said, transport: unreached } = failureOf(error);
            if (message.type === 'evidence.check') show({ checkProblem: { source: message.source, message: unreached ? 'AIRK could not reach its local service.' : said ?? 'AIRK could not check this citation.' } });
            else if (input) show({ failure: evidenceReadFailure(input, evidenceFolderLabel(input, named), { code: unreached ? undefined : code, message: said, transport: unreached }) });
            else show({ failure: { message: said ?? FOLDERS_CHANGED, retry: false } });
        } finally {
            transport?.close();
            if (this.transport === transport) this.transport = undefined;
        }
    }
}

/** The request and response on the actual framed editor session, before view projection. */
export async function readEditorEvidence(
    transport: ToolTransport,
    input: EvidenceRequest,
    scope: EvidenceInput,
    timeoutMs = 90000,
): Promise<VerifiedRead> {
    const { index_ids: admitted } = scope;
    const indexIds = Array.isArray(admitted) ? selectedEvidenceIndexes(input, admitted) : input.arguments.index_ids;
    const { index_ids: _selected, ...native } = input.arguments;
    const args = input.tool === 'airk_query_scope' ? native : { ...native, ...scope, index_ids: indexIds };
    const request = { name: input.tool, arguments: input.tool === 'airk_query_scope' ? args : { ...args, response_mode: 'full' } };
    try {
        const response = await transport.request('tools/call', request, timeoutMs);
        return { observation: { request, response }, payload: evidencePayload(response) ?? {} };
    } catch (error) {
        if (!(error instanceof ToolCallError) || !error.result) throw error;
        return { observation: { request, response: error.result }, payload: {} };
    }
}

// The host retains selectors, cursors and publication-bound file handles. The webview
// can only request an operation on a handle from the current revision.
type TreeNode = import('../../../ui/src/workbench/projectTreeTypes').ProjectTreeNode;
type Binding = { scope_identity: string; window_scope_selection: import('../generated/i2').WindowSelection };
type Branch = {
    node: TreeNode; project: string; index?: string; root?: string; path?: string; prefix?: string; citation?: SearchLocation;
    cursor?: string; publication?: string; transport?: AirkctlToolSession; statusTransport?: AirkctlToolSession;
};
const object = (v: unknown): EvidenceInput => v && typeof v === 'object' && !Array.isArray(v) ? v as EvidenceInput : {};
const records = (v: unknown): EvidenceInput[] => Array.isArray(v) ? v.map(object) : [];
const treeId = () => randomBytes(16).toString('hex');
const watchLabels = {
    watching: 'Watching', paused: 'Watch paused', not_watching: 'Not watching', unavailable: 'Watch unavailable',
} satisfies Record<import('../generated/i2').IndexWatchState, string>;

function indexWatchLabel(state: unknown): string {
    if (typeof state !== 'string' || !Object.hasOwn(watchLabels, state)) {
        throw Error('AIRK could not read whether this folder updates itself.');
    }
    return watchLabels[state as keyof typeof watchLabels];
}

/** A follow-up is a user-selected pointer from a completed, published member of this exact window grant. */
export function evidenceFollowups(input: EvidenceRequest, raw: EvidenceInput, binding: unknown) {
    const items: { label: string; plan: EvidenceInput }[] = [];
    let omitted = 0;
    const result = { items, get omitted() { return omitted; } };
    if (!['airk_search', 'airk_relationships'].includes(input.tool) || raw.schema !== 'airk.combined-read/1') return result;
    const payload = confirmedNativeMetadata(raw);
    const grant = object(object(binding).window_scope_selection);
    const selection = object(payload.selection), stamp = object(selection.selection);
    if (!Array.isArray(grant.index_ids) || !Array.isArray(grant.project_ids) || stamp.owner !== 'window' ||
        stamp.scope_identity !== object(binding).scope_identity || stamp.catalog_revision !== grant.expected_catalog_revision) return result;
    const prefix = typeof input.arguments.path_prefix === 'string' ? input.arguments.path_prefix : '';
    const heads = records(object(payload.publication_vector).members);
    for (const member of records(payload.members)) {
        if (member.outcome !== 'complete' || member.is_error || !grant.index_ids.includes(member.index_id)) continue;
        const page = evidencePayload(member.result) ?? {};
        const head = heads.filter(row => row.index_id === member.index_id);
        const token = object(head[0]?.publication).token;
        const source = object(page.scope_observation), origin = records(source.members);
        if (head.length !== 1 || head[0].state !== 'published' || typeof token !== 'string' || !token ||
            (typeof page.publication === 'string' ? page.publication : object(page.publication).token) !== token ||
            origin.length !== 1 || origin[0].index_id !== member.index_id || object(source.selection).scope_identity !== stamp.scope_identity ||
            object(source.selection).catalog_revision !== stamp.catalog_revision || object(source.selection).owner !== 'window') continue;
        const projects = [...new Set(records(origin[0].memberships).map(item => item.project_id))];
        if (!projects.length || !projects.every(id => typeof id === 'string' && (grant.project_ids as unknown[]).includes(id))) continue;
        const query_scope = { project_ids: projects, index_ids: [member.index_id], member_availability: 'report' };
        const add = (label: string, tool: string, args: EvidenceInput) => {
            if (items.length >= 100) { omitted++; return; }
            items.push({ label, plan: { schema: 'airk.parse.plan/1', query_scope, path_prefix: prefix,
                steps: [{ id: 'followup', tool, args: { ...args, origin_publication: token } }],
                budgets: { calls: 1, fanout: 1, seconds: 15, max_bytes: 65536 }, output: { view: 'raw', max_bytes: 65536 } } });
        };
        if (input.tool === 'airk_relationships') {
            for (const suggestion of records(page.suggested_targets)) {
                if (typeof suggestion.target === 'string' && suggestion.target)
                    add('Incoming calls to ' + suggestion.target, 'relationships', { symbol: suggestion.target, direction: 'incoming', kind: 'call', path_prefix: prefix });
            }
        } else {
            for (const definition of records(page.definitions)) for (const match of records(definition.matches)) {
                const path = indexedRelativePath(object(match.citation).path);
                if (path && path.startsWith(prefix) && typeof match.symbol_id === 'string' && match.symbol_id)
                    add('Definition of ' + match.symbol_id + ' in ' + path, 'symbols', { name: match.symbol_id, path });
            }
        }
    }
    return result;
}

const sourceListIncomplete: ErrorPresentation = {
    title: 'Some source folders could not be listed',
    message: 'The read stopped before listing every source folder.',
    nextStep: 'Refresh the project tree or search a smaller selection.',
};
type SourcePage = { payload: EvidenceInput; problem?: ErrorPresentation };
type SourceDiscovery = { indexes: PassageIndex[] } | { problem: ErrorPresentation };

async function sourcePage(transport: ToolTransport, binding: Binding, project: string, index: string, cursor?: string): Promise<SourcePage> {
    const singleton = binding.window_scope_selection.index_ids.length === 1;
    const args = {view:'sources',project_id:project,index_id:index,limit:32,max_bytes:singleton ? 16384 : 32768,...(cursor && {cursor})};
    if (!singleton) {
        const { payload } = await readEditorEvidence(transport, { tool: 'airk_query_scope', arguments: args }, {});
        return { payload, problem: payload.truncated === true && !continuationOf(payload) ? sourceListIncomplete : undefined };
    }

    // Explicit plan selection reaches scoped discovery on a one-index window. The
    // direct call on that window is the frozen single-index configuration summary.
    const queryScope = {project_ids:[project],index_ids:[index],member_availability:'report'};
    const result = await transport.request('tools/call',{name:'airk_parse',arguments:{
        schema:'airk.parse.request/1',mode:'execute',verification:'off',response_mode:'full',...queryScope,
        plan:{steps:[{id:'sources',tool:'query_scope',args}],budgets:{calls:1,fanout:1,seconds:15,max_bytes:32768},
            output:{view:'raw',max_bytes:32768}},
    }},30000);
    const body = evidencePayload(result) ?? {}, plan = object(body.plan), selected = object(plan.query_scope);
    const steps = records(body.steps), step = steps[0], page = evidencePayload(step?.result);
    const incomplete = page && (body.truncated === true || page.truncated === true) && !continuationOf(page);
    const only = (ids:unknown, id:string) => Array.isArray(ids) && ids.length === 1 && ids[0] === id;
    if (body.schema!=='airk.workbench.result/1' || body.executed!==true || steps.length!==1 ||
        step.id!=='sources' || step.tool!=='query_scope' || step.status!=='complete' || !only(selected.project_ids,project) ||
        !only(selected.index_ids,index) || selected.member_availability!=='report' || !page ||
        typeof plan.scope_identity!=='string' || page.scope_identity!==plan.scope_identity ||
        (body.status!=='complete' && !(body.status==='partial' && (page.truncated===true || incomplete))) ||
        (body.truncated===true && page.truncated!==true && !incomplete)) {
        throw Error('The list of files for this folder could not be read completely. Try again.');
    }
    return { payload: page, problem: incomplete ? sourceListIncomplete : undefined };
}

export class WindowProjectTree {
    private entries = new Map<string, Branch>();
    private binding?: string;
    private projects: TreeNode[] = [];
    private overview?: string;
    private readonly sourcePages = new Map<string, EvidenceInput[]>();
    constructor(private readonly deps: {
        scope(): Binding | undefined;
        /** One name for the folders of the window while they stay the same, also at a newer catalog revision. */
        folders?(): string | undefined;
        sameFolders?(identity: unknown): boolean;
        names(): { projects: EvidenceInput[]; indexes: EvidenceInput[]; namespace?: string; revision?: number } | undefined;
        projectName?(id: string): Promise<string | undefined>;
        transport(selection: Binding['window_scope_selection']): AirkctlToolSession;
        changed(): void;
    }) {}

    private key(): string | undefined {
        const scope = this.deps.scope(), folders = scope && this.deps.folders?.();
        return folders ? JSON.stringify([folders, scope!.window_scope_selection.project_ids, scope!.window_scope_selection.index_ids]) : JSON.stringify(scope);
    }

    clear() {
        this.binding = undefined;
        this.overview = undefined;
        for (const branch of this.entries.values()) {branch.transport?.close();branch.statusTransport?.close();}
        this.entries.clear();
        this.sourcePages.clear();
        this.projects = [];
    }

    snapshot(): TreeState | undefined {
        const binding = this.deps.scope();
        if (!binding) { this.clear(); return undefined; }
        const key = this.key()!;
        if (key !== this.binding) {
            this.clear();
            this.binding = key;
            const choices = this.deps.names();
            const selected = binding.window_scope_selection;
            for (const project of selected.project_ids) {
                const row = choices?.namespace === selected.namespace && choices.revision === selected.expected_catalog_revision
                    ? choices.projects.find(p => p.id === project) : undefined;
                const node: TreeNode = {kind:'project', id:treeId(), label: workbenchName('project', project, row?.name)};
                this.entries.set(node.id,{node,project});
                this.projects.push(node);
            }
        }
        return {binding:key,label:this.projects.map(p=>p.label).join(', ') || 'Select a project',nodes:this.projects};
    }

    reviewProjects(): import('./reviewIntents').ReviewProject[] {
        const tree=this.snapshot(), scope=this.deps.scope();
        if (!tree || !scope) return [];
        const grant=scope.window_scope_selection;
        return this.projects.flatMap(node=>{
            const project=this.entries.get(node.id);
            if (!project || !grant.project_ids.includes(project.project)) return [];
            const members=(node.children ?? []).flatMap(child=>{
                const entry=this.entries.get(child.id);
                if (child.kind!=='index' || !entry?.index || !grant.index_ids.includes(entry.index)) return [];
                const roots=(child.children ?? []).flatMap(root=>{
                    const source=this.entries.get(root.id);
                    return source?.root && source.path && source.index===entry.index && source.project===project.project
                        ? [{id:source.root,path:source.path,missing:false}] : [];
                });
                return roots.length ? [{id:entry.index,name:child.label,roots}] : [];
            });
            return [{id:project.project,name:node.label,binding:this.deps.folders?.() ?? scope.scope_identity,namespace:grant.namespace,
                revision:grant.expected_catalog_revision,members}];
        });
    }

    /** The projects of this window with the folders that a search can choose. A project that was not opened yet lists them when the window has no other. */
    projectIndexes(): WindowProject[] {
        const tree=this.snapshot(), scope=this.deps.scope();
        if (!tree || !scope) return [];
        const grant=scope.window_scope_selection, names=this.deps.names();
        return this.projects.flatMap(node=>{
            const project=this.entries.get(node.id)?.project;
            if (!project) return [];
            const listed=(node.children ?? []).flatMap(child=>{
                const index=this.entries.get(child.id)?.index;
                return index ? [{id:index,name:child.label}] : [];
            });
            const only=grant.project_ids.length===1 ? grant.index_ids.map(id=>({id,name:workbenchName('index',id,names?.indexes.find(row=>row.id===id)?.name)})) : [];
            return [{id:project,name:node.label,indexes:only.length>listed.length ? only : listed}];
        });
    }

    forDisplay(state: SearchState): TreeState | undefined {
        const tree=this.snapshot(), scope=this.deps.scope(), stamp=state.scope?.selection;
        if (!tree || !scope || !stamp || stamp.owner!=='window' || !this.deps.sameFolders?.(stamp.scope_identity) && (stamp.scope_identity!==scope.scope_identity ||
            stamp.catalog_revision!==scope.window_scope_selection.expected_catalog_revision)) return tree;
        const members=new Map(state.coverage.map(row=>[row.indexId,row]));
        const missing=new Set(state.missing?.map(row=>displayPath(row.root)));
        const nodes=(rows:TreeNode[]):TreeNode[]=>rows.map(node=>{
            const branch=this.entries.get(node.id);
            const row=branch?.index && state.scope?.project_ids.includes(branch.project) ? members.get(branch.index) : undefined;
            const reasons=row?.reasons.map(reason=>reason==='index_unavailable'?'No current index publication':searchCoverageReason(reason)).join(', ');
            const coverage=row && 'Search coverage · '+row.coverage+(reasons?' · '+reasons:'');
            const search=row && (node.kind==='index' || node.kind==='root') ? {state:row.coverage,reasons:row.reasons} : undefined;
            return {...node,search,coverage:branch?.path && missing.has(branch.path) ? 'Missing index' : coverage,
                ...(node.children && {children:nodes(node.children)})};
        });
        return {...tree,nodes:nodes(tree.nodes)};
    }

    async readStatus(id:string) {
        const branch=this.branch(id), scope=this.deps.scope()!;
        if (branch.node.kind!=='index' || !branch.index || branch.statusTransport) return;
        const transport=this.deps.transport(scope.window_scope_selection);
        branch.statusTransport=transport;
        try {
            const {payload}=await readEditorEvidence(transport,{tool:'airk_status',arguments:{}},
                {project_ids:[branch.project],index_ids:[branch.index],member_availability:'report'});
            if (this.branch(id)!==branch) return;
            const selection=object(payload.selection), stamp=object(selection.selection), members=records(payload.members);
            const only=(ids:unknown,expected:string)=>Array.isArray(ids)&&ids.length===1&&ids[0]===expected;
            const member=members[0], body=evidencePayload(member?.result);
            const observation=object(body?.scope_observation), inner=object(observation.selection), origins=records(observation.members);
            const native=object(body?.discovery_readiness).state;
            const known=['pending','partial','paused','ready','failed'];
            branch.node.readiness=payload.schema==='airk.combined-read/1' &&
                stamp.owner==='window' && stamp.scope_identity===scope.scope_identity && stamp.catalog_revision===scope.window_scope_selection.expected_catalog_revision &&
                only(selection.index_ids,branch.index) && only(selection.project_ids,branch.project) && members.length===1 &&
                member.index_id===branch.index && member.outcome==='complete' && member.is_error!==true &&
                inner.owner===stamp.owner && inner.scope_identity===stamp.scope_identity && inner.catalog_revision===stamp.catalog_revision &&
                origins.length===1 && origins[0].index_id===branch.index && records(origins[0].memberships).some(row=>row.project_id===branch.project) &&
                typeof native==='string' && known.includes(native)
                ? 'Discovery readiness · '+native : 'Readiness unavailable';
        } catch {
            if(this.entries.get(id)===branch) branch.node.readiness='Readiness unavailable';
        } finally {
            transport.close();
            if(this.entries.get(id)===branch){branch.statusTransport=undefined;this.deps.changed();}
        }
    }

    /** Load the visible rail labels. Additional index pages and every file page are user-expanded. */
    async prepareOverview() {
        const state = this.snapshot();
        if (!state || this.overview === state.binding) return;
        this.overview = state.binding;
        const projectName = this.deps.projectName;
        if (projectName) {
            await Promise.allSettled(state.nodes.map(async node => {
                const branch = this.entries.get(node.id);
                if (!branch || node.label !== workbenchName('project', branch.project, undefined)) return;
                const name = await projectName(branch.project);
                if (name && this.snapshot()?.binding === state.binding && this.entries.get(node.id) === branch) {
                    node.label = workbenchName('project', branch.project, name);
                    this.deps.changed();
                }
            }));
        }
        let indexes = 0;
        for (const project of state.nodes.slice(0,8)) {
            if (this.binding !== state.binding) return;
            await this.expand(project.id,false);
            for (const index of project.children ?? []) {
                if (this.binding !== state.binding || ++indexes > 8) return;
                await this.expand(index.id,false);
            }
        }
    }

    private branch(id: string) {
        if (!this.binding || this.key() !== this.binding) throw Error(TREE_CHANGED);
        const branch = this.entries.get(id);
        if (!branch) throw Error('This item is no longer in the project files. Refresh them.');
        return branch;
    }

    file(id: string, generation: number): SearchLocation | undefined {
        if (!this.entries.has(id)) return undefined;
        const file = this.branch(id).citation;
        return file && {...file,generation};
    }

    async expand(id: string, more: boolean) {
        const branch = this.branch(id), node = branch.node, scope = this.deps.scope()!;
        if (node.kind==='file' || branch.transport || more && !branch.cursor || !more && node.children && !node.problem) return;
        const transport = this.deps.transport(scope.window_scope_selection);
        branch.transport = transport;
        node.loading = true;
        delete node.problem;
        this.deps.changed();
        try {
            const selection = {project_ids:[branch.project],index_ids:branch.index ? [branch.index] : scope.window_scope_selection.index_ids,member_availability:'report'};
            const cursor = more ? branch.cursor : undefined;
            const page = {limit:32,max_bytes:32768,...(cursor && {cursor})};
            const { payload, problem } = node.kind==='index' && branch.index
                ? await sourcePage(transport,scope,branch.project,branch.index,cursor)
                : { payload: (await readEditorEvidence(transport,node.kind==='root'
                    ? {tool:'airk_list_files',arguments:{prefix:branch.prefix ?? '',...page}}
                    : {tool:'airk_query_scope',arguments:{view:'indexes',project_id:branch.project,include_watch:true,...page}},selection)).payload, problem: undefined };
            if (this.branch(id)!==branch) return;
            const stamp = object(object(payload.selection).selection);
            if (stamp.owner!=='window' || stamp.scope_identity!==scope.scope_identity || stamp.catalog_revision!==scope.window_scope_selection.expected_catalog_revision)
                throw Error(TREE_CHANGED);
            const next: Branch[] = [];
            if (node.kind==='root') {
                if (!branch.index || !branch.path || payload.schema !== 'airk.combined-read/1') throw Error(TREE_UNREADABLE);
                const files=confirmedNativeMetadata(payload);
                validateSearchScope(files,{owner:'window',identity:scope.scope_identity,revision:scope.window_scope_selection.expected_catalog_revision,
                    indexes:[branch.index],projects:[branch.project]});
                const revisions = records(object(payload.publication_vector).members);
                const notice = publicationNotice(revisions[0] ?? {});
                if (notice) throw Error(notice);
                const publication = revisions.length === 1 && revisions[0].index_id === branch.index
                    ? object(revisions[0].publication).token : undefined;
                if (typeof publication !== 'string' || more && publication !== branch.publication) throw Error('This folder was indexed again. Refresh the project files.');
                branch.publication=publication;
                const rows=combinedRows(files);
                if (!rows) throw Error(TREE_UNREADABLE);
                for (const {row,origin} of rows) {
                    if (origin.source_root_id!==branch.root) continue;
                    const relative=indexedRelativePath(row.path ?? object(row.citation).path);
                    const source=indexedRelativePath(origin.source_relative_path);
                    if (!source || !relative || origin.publication.token!==publication || !origin.project_ids.includes(branch.project)) throw Error(TREE_UNREADABLE);
                    const id=treeId(), canonical=origin as unknown as SearchLocation['origin'];
                    const citation: SearchLocation = {id,generation:0,root:branch.path,indexId:branch.index,indexName:node.label,
                        relative,name:source,role:'file',text:'',startLine:1,endLine:1,coverage:payload.partial?'partial':'complete',
                        sourceState:'indexed_only',truncated:false,origin:canonical};
                    next.push({node:{kind:'file',id,label:source,status:'indexed'},project:branch.project,index:branch.index,root:branch.root,
                        path:branch.path,prefix:relative,citation});
                }
            } else {
                if (payload.schema!=='airk.query-scope/1' || payload.view!==(node.kind==='project'?'indexes':'sources') || !Array.isArray(payload.items)) throw Error(String(payload.reason ?? 'The project files are not available now. Refresh them.'));
                for (const row of records(payload.items)) {
                    const index=String(row.index_id);
                    if (!scope.window_scope_selection.index_ids.includes(index)) throw Error(TREE_CHANGED);
                    if (node.kind==='project') {
                        const membership=object(object(row.membership).membership);
                        if (membership.project_id!==branch.project || membership.index_id!==index) throw Error(TREE_CHANGED);
                        next.push({node:{id:treeId(),kind:'index',label:workbenchName('index', index, row.name),watchLabel:indexWatchLabel(row.watch_state)},project:branch.project,index});
                    }
                    else {
                        const path=typeof row.original_root==='string' ? displayPath(row.original_root) : '';
                        if (row.project_id!==branch.project || index!==branch.index || typeof row.source_root_id!=='string' || !isAbsolute(path))
                            throw Error(TREE_UNREADABLE);
                        const aliases=Array.isArray(row.aliases)?row.aliases:[];
                        if (aliases.some(alias=>typeof alias!=='string' || !/^[a-z0-9_-]{1,32}$/.test(alias))) throw Error(TREE_UNREADABLE);
                        next.push({node:{id:treeId(),kind:'root',label:basename(path),path},project:branch.project,index,root:row.source_root_id,path,
                            prefix:typeof aliases[0]==='string'?'@'+aliases[0]+'/':''});
                    }
                }
            }
            if (next.length>32 || this.entries.size+next.length>512) throw Error('This list holds as many items as it can show. Choose fewer folders for this window, or refresh the project files.');
            for (const item of next) this.entries.set(item.node.id,item);
            node.children=[...(node.children ?? []),...next.map(item=>item.node)];
            branch.cursor=continuationOf(payload);
            node.more=!!branch.cursor;
            const members=records(payload.members);
            const pages=[payload,...members.flatMap(member=>[member,object(object(member.result).structuredContent ?? member.result)])];
            node.partial=!!problem || members.some(member=>member.is_error===true || member.outcome!=='complete') || pages.some(page=>
                page.partial===true || page.truncated===true || !!page.cutoff || page.cursor!=null || object(page.page).cursor!=null || !!page.continuation_unavailable);
            if (node.kind==='index') node.path=node.children.length===1 && !node.partial ? node.children[0].path : undefined;
            node.status=problem ? problem.message + ' ' + problem.nextStep : branch.cursor?'More items available':node.partial?'Some items aren\u2019t shown':node.kind==='root'?'Indexed files':
                node.children.length+' '+(node.kind==='project'?(node.children.length===1?'index':'indexes'):(node.children.length===1?'root':'roots'));
        } catch (error) {
            if (this.entries.get(id)===branch) node.problem=error instanceof Error ? error.message : String(error);
        } finally {
            transport.close();
            if (this.entries.get(id)===branch) {branch.transport=undefined;node.loading=false;this.deps.changed();}
        }
    }

    /** Search and tree discovery use the same scoped source identities at the current catalog revision. */
    async passageIndexes(transport: ToolTransport, indexes: readonly string[], projectsByIndex: ReadonlyMap<string, Set<string>>,
        current: () => boolean): Promise<SourceDiscovery> {
        const bound = this.deps.scope(), choices = this.deps.names(), key = this.key();
        if (!bound || !current() || choices?.revision !== bound.window_scope_selection.expected_catalog_revision) {
            throw Error('Choose folders for this window, then search again.');
        }
        const result: PassageIndex[] = [];
        let pages = 0;
        for (const id of indexes) {
            const index = choices?.indexes.find(row=>row.id===id);
            const backing = object(index?.backing);
            if (!bound.window_scope_selection.index_ids.includes(id) || typeof backing.root!=='string' || typeof backing.collection!=='string') {
                throw Error('This folder is no longer in the project files. Refresh them.');
            }
            const sources: EvidenceInput[] = [];
            for (const project of projectsByIndex.get(id) ?? []) {
                if (!bound.window_scope_selection.project_ids.includes(project)) throw Error(TREE_CHANGED);
                const cacheKey=JSON.stringify([key,id,project]);
                let rows=this.sourcePages.get(cacheKey);
                if (!rows) {
                    rows=[];
                    const cursors=new Set<string>();
                    let cursor: string | undefined;
                    do {
                        if (!current() || this.key()!==key) throw Error("The window's folders changed. Search again.");
                        if (++pages>64) throw Error('These folders hold more sources than one search can list. Choose fewer folders, then search again.');
                        const { payload, problem } = await sourcePage(transport,bound,project,id,cursor);
                        const stamp=object(object(payload.selection).selection);
                        if (payload.schema!=='airk.query-scope/1' || payload.view!=='sources' || !current() || this.key()!==key || stamp.owner!=='window' || stamp.scope_identity!==bound.scope_identity ||
                            stamp.catalog_revision!==bound.window_scope_selection.expected_catalog_revision || !Array.isArray(payload.items)) {
                            throw Error("The window's folders changed. Search again.");
                        }
                        if (problem) return { problem };
                        for (const item of payload.items.map(object)) {
                            if (item.project_id!==project || item.index_id!==id) throw Error('AIRK answered for other folders than the ones you searched. Search again.');
                            rows.push(item);
                        }
                        cursor=continuationOf(payload);
                        if (cursor && cursors.has(cursor)) return { problem: sourceListIncomplete };
                        if(cursor)cursors.add(cursor);
                    } while(cursor);
                    if(this.sourcePages.size<128) this.sourcePages.set(cacheKey,rows);
                }
                sources.push(...rows);
            }
            result.push({id,name:typeof index?.name==='string'?index.name:id,root:displayPath(backing.root),collection:backing.collection,sources});
        }
        return { indexes: result };
    }

    managementTarget(selector: {id:string} | {index:string}) {
        const entry = 'id' in selector ? this.branch(selector.id) : [...this.entries.values()].find(branch=>
            branch.node.kind==='index' && branch.index===selector.index);
        if (!entry?.index || !['index','root'].includes(entry.node.kind)) throw Error('Choose a folder in the project files.');
        this.branch(entry.node.id);
        const scope=this.deps.scope()!;
        return {index:entry.index,project:entry.project,identity:scope.scope_identity,revision:scope.window_scope_selection.expected_catalog_revision};
    }

    selection(id: string) {
        const branch=this.branch(id);
        return {label:branch.node.label,project:branch.project,index:branch.index,root:branch.root,path:branch.path,file:branch.citation?.relative,publication:branch.citation?.origin.publication.token};
    }
}
