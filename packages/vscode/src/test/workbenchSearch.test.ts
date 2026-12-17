// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import Module from 'node:module';
import { Script } from 'node:vm';
import test from 'node:test';
import { setTimeout as simulatedDelay } from 'node:timers/promises';
import { Airkctl, type AirkctlState } from '../airkctl';
import { WorkbenchOwnerError } from '../airkctl/workbenchOwner';

const wire = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../../../fixtures/wire/workbench_scope_evidence_cases.json'), 'utf8'));
const fixture = wire.cases[0];
const packets = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../../../crates/airk-core/tests/fixtures/workbench_packet/cases-v1.json'), 'utf8'));
async function until(predicate: () => boolean, message: string): Promise<void> {
    const deadline = Date.now() + 2000;
    while (!predicate()) {
        if (Date.now() >= deadline) throw new Error(message);
        await new Promise(resolve => setImmediate(resolve));
    }
}
/** What the panel told VS Code about the Setup step "Search", in order. */
function searchedMarks(posted: readonly any[]): unknown[] {
    return posted.filter(item => item.command === 'setContext' && item.args[0] === 'airk.setup.searched').map(item => item.args[1]);
}
const indexIds = fixture.expected.agent_evidence.members.map((member: any) => member.index_id);
const originProject = 'prj_' + '09'.repeat(16);
const selectedScope = { identity: 'ab'.repeat(32), index_ids: [...indexIds], member_availability: 'report', project_ids: [originProject], selection: { catalog_revision: 1, owner: 'window', scope_identity: 'cd'.repeat(32) } };
const roots = indexIds.map((id: string, at: number) => ({ id, name: at === 0 ? 'Exporter' : 'Importer', root: at === 0 ? path.resolve('/workspace/exporter') : path.resolve('/workspace/importer') }));
function combinedPayload() {
    const expected = fixture.expected;
    const agentEvidence = structuredClone(expected.agent_evidence);
    for (const member of agentEvidence.members) {
        for (const location of member.locations) location.origin.project_ids = [originProject];
    }
    return {
        schema: 'airk.combined-read/1', partial: false, truncated: false, agent_evidence: agentEvidence,
        operation: 'find_code', request: { query: 'settlement date', limit: 2 }, selection: structuredClone(selectedScope),
        members: fixture.input.native_member_results.map((result: unknown, offset: number) => ({ index_id: indexIds[offset], result })),
        ranking: [],
        publications: expected.publications, publication_vector: { members: expected.publications.map((publication: unknown) => publication) },
    };
}

test('Workbench code search preserves both member and whole-request startup refusal guidance', () => {
    const { projectSearch } = require('../workbench/model') as typeof import('../workbench/model');
    const error = { code: 'worker_start_exhausted',
        message: 'Review the project worker startup log, then use Restart project to retry.',
        retryable: false, query_submitted: false };
    const expected = 'worker_start_exhausted — Review the project worker startup log, then use Restart project to retry.';
    const raw = combinedPayload();
    raw.members[0].result = { structuredContent: { error }, isError: true };
    Object.assign(raw.agent_evidence.members[0], { coverage: 'unavailable', reasons: [error.code], locations: [] });
    assert.deepEqual(projectSearch(raw, roots, []).coverage[0].reasons, [expected]);
    assert.equal(projectSearch({ error }, roots, []).error, expected);
});

test('one busy Workbench member preserves the other index and explains the coverage', () => {
    const { projectSearch } = require('../workbench/model') as typeof import('../workbench/model');
    const { searchCoverageReason } = require('../workbench/searchProjection') as typeof import('../workbench/searchProjection');
    const error = { code: 'registry_busy', retryable: true, retry_after_ms: 100, query_submitted: false };
    const expected = 'AIRK is already handling other work. Wait for the current work to finish, then try again.';
    const raw = combinedPayload();
    raw.members[0].result = { structuredContent: { error }, isError: true };
    Object.assign(raw.agent_evidence.members[0], { coverage: 'unavailable', reasons: [error.code], locations: [] });
    const view = projectSearch(raw, roots, []);
    assert.equal(view.error, undefined);
    assert.ok(view.partial);
    assert.deepEqual(view.coverage[0].reasons, [expected]);
    assert.ok(view.results.length > 0);
    assert.ok(view.results.every(result => result.indexId === indexIds[1]));
    assert.equal(searchCoverageReason('registry_busy'), expected);
});

test('Workbench preserves the native reindex instruction for a member and for the selection', () => {
    const { projectSearch } = require('../workbench/model') as typeof import('../workbench/model');
    const message = 'This index was built with a previous vector engine. Open Management and reindex it to search again.';
    const error = { code: 'vector_engine_reindex_required', collection: 'local', expected_engine: 'candle-cpu',
      indexed_revision: 'airk-r1:79bfd9a098a3b500afde39b3d79a0305:4:614df4ccbc98515c1da95b5e37b49c9dc4d7aaf44cecea857b0b9aefdeffc476', retryable: false, action: 'reindex', message };
    const raw = combinedPayload();
    raw.members[0].result = { structuredContent: { error }, isError: true };
    Object.assign(raw.agent_evidence.members[0], { coverage: 'unavailable', reasons: [error.code], locations: [] });
    assert.deepEqual(projectSearch(raw, roots, []).coverage[0].reasons, [message]);
    assert.equal(projectSearch({ error }, roots, []).error, message);
});

test('source discovery binds the nested native WindowScope and caches only its catalog revision', async () => {
    const { WindowProjectTree } = require('../workbench/evidencePanel') as typeof import('../workbench/evidencePanel');
    const index = indexIds[0], project = originProject;
    let revision = 1, reportedRevision = 1, calls = 0, truncated = false;
    const scope = () => ({ scope_identity:selectedScope.selection.scope_identity, window_scope_selection:{
        namespace:'fixture',index_ids:[index],project_ids:[project],expected_catalog_revision:revision} });
    const tree = new WindowProjectTree({scope, names:()=>({revision, projects:[],indexes:[{id:index,backing:{root:roots[0].root,collection:'fixture'}}]}),
        transport:()=>{throw Error('unexpected tree expansion');}, changed:()=>{}});
    const transport = {closed:false, async request(_method:string, raw:unknown) {
        calls++;
        assert.equal((raw as {name:string}).name,'airk_parse');
        return {content:[],structuredContent:{schema:'airk.workbench.result/1',executed:true,status: truncated ? 'partial' : 'complete', truncated,
            plan:{query_scope:{index_ids:[index],project_ids:[project],member_availability:'report'},scope_identity:'snapshot'},
            steps:[{id:'sources',tool:'query_scope',status:'complete',result:{schema:'airk.query-scope/1',view:'sources',scope_identity:'snapshot',
                items:[{index_id:index,project_id:project}],selection:{...selectedScope,selection:{...selectedScope.selection,catalog_revision:reportedRevision}}}}]}};
    }, close() {}};
    const read = () => tree.passageIndexes(transport,[index],new Map([[index,new Set([project])]]),()=>true);
    const complete = await read();
    assert.ok('indexes' in complete);
    assert.equal(complete.indexes[0].sources.length, 1);
    await read(); assert.equal(calls,1);
    revision++;
    await assert.rejects(read(),/window's folders changed. Search again/);
    reportedRevision=revision;
    truncated = true;
    assert.deepEqual(await read(), { problem: { title: 'Some source folders could not be listed',
        message: 'The read stopped before listing every source folder.', nextStep: 'Refresh the project tree or search a smaller selection.' } });
    assert.equal(calls, 3);
    truncated = false;
    await read();
    assert.equal(calls, 4, 'an incomplete source page never enters the cached catalog');
});

test('13.5 and 13.7 project a passage from a namespaced Windows index root', () => {
    const { projectEditorPassages } = require('../workbench/searchProjection') as typeof import('../workbench/searchProjection');
    const index = indexIds[0], rootId = 'src_' + '19'.repeat(16), collection = 'fixture';
    const root = 'D:\\indexed\\fixture', relative = 'docs/use.md';
    const incarnation = '39'.repeat(16), revision = '94'.repeat(32);
    const publication = { token: ['airk-r1', incarnation, 3, revision].join(':'), collection, generation: 3, incarnation, revision };
    const origin = { index_id: index, source_root_id: rootId, source_relative_path: relative, project_ids: [], publication_ref: { member: 0 } };
    const payload = {
        schema: 'airk.combined-read/1',
        publication_vector: { members: [{ index_id: index, state: 'published', publication }] },
        members: [{ index_id: index, outcome: 'complete', result: {
            hits: [{ text: 'indexed citation', citation: { path: relative, start_line: 8, end_line: 8, content_hash: '39'.repeat(32) } }],
        } }],
        ranking: [{ index_id: index, origin, result_pointer: '/members/0/result/hits/0' }],
    };
    const backing = '\\\\?\\' + root;
    const sources = [{ id: rootId, index_id: index, canonical_path: backing, aliases: [] }];
    const selected = { id: index, name: 'Fixture', root: backing, collection, sources, open: true as const };
    const project = (value: typeof payload, catalog = selected) =>
        projectEditorPassages(value, [catalog], 'citation', 1);
    const result = project(payload).results[0];
    assert.equal(result.root, root);
    assert.equal(result.startLine, 8);
    assert.deepEqual(result.origin, { index_id: index, source_root_id: rootId, source_relative_path: relative, project_ids: [], publication });
    assert.throws(() => project(payload, { ...selected, root: root + '-other' }), /granted root, indexed revision or locator/);
    for (const change of [
        { source_root_id: 'src_' + '21'.repeat(16) },
        { publication_ref: { member: 1 } },
        { source_relative_path: 'docs/other.md' },
    ]) {
        const bad = structuredClone(payload);
        Object.assign(bad.ranking[0].origin, change);
        assert.throws(() => project(bad), /granted root, indexed revision or locator/);
    }
});

class Disposable { constructor(private readonly action: () => void = () => {}) {} dispose() { this.action(); } }
class Emitter<T> { readonly listeners = new Set<(value: T) => void>(); event = (listener: (value: T) => void) => { this.listeners.add(listener); return new Disposable(() => this.listeners.delete(listener)); }; fire(value: T) { for (const listener of [...this.listeners]) listener(value); } }
function loadWithVscode(stub: any, result?: { show(state: unknown): void }, panelPath = '../workbench/panel') {
    const loader = Module as unknown as { _load: (name: string, ...args: any[]) => any };
    const original = loader._load;
    loader._load = function (name: string, ...args: any[]) {
        if (name === 'vscode') return stub;
        if (result && name === './management/impact/resultPanel') return { HostResultPanel: class { show(state: unknown) { result.show(state); } } };
        return original.call(this, name, ...args);
    };
    try {
        delete require.cache[require.resolve('../workbench/index')];
        delete require.cache[require.resolve(panelPath)];
        delete require.cache[require.resolve('../workbench/export')];
        delete require.cache[require.resolve('../workbenchRecipes')];
        return { api: require('../workbench/index'), panelApi: require(panelPath), exportApi: require('../workbench/export'),
            recipesApi: require('../workbenchRecipes') as typeof import('../workbenchRecipes'),
            recordsApi: require('../workbenchRecordOperations') as typeof import('../workbenchRecordOperations') };
    } finally { loader._load = original; }
}
function vscodeFixture(savedSourceState: 'matched' | 'mismatch' = 'matched') {
    const commands = new Map<string, (...args: any[]) => any>(), posted: any[] = [], invocations: string[][] = [];
    const signals: AbortSignal[] = [];
    let receive: ((value: unknown) => void) | undefined;
    let disposePanel: (() => void) | undefined;
    let changeVisibility: ((visible: boolean) => void) | undefined;
    const panels: any[] = [];
    const workspaceRoot = path.resolve('/workspace');
    const panel = () => ({ webview: { html: '', postMessage: async (value: unknown) => { posted.push(structuredClone(value)); return true; }, onDidReceiveMessage: (listener: (value: unknown) => void) => { receive = listener; return new Disposable(); } },
        onDidDispose: (listener: () => void) => { disposePanel = listener; return new Disposable(); },
        onDidChangeViewState: (listener: (event: { webviewPanel: { visible: boolean } }) => void) => {
            changeVisibility = visible => listener({ webviewPanel: { visible } });
            return new Disposable();
        }, reveal: () => {}, dispose: () => {} });
    const uri = (fsPath: string) => ({ fsPath, scheme: 'file', toString: () => 'file:' + fsPath.replaceAll('\\', '/') });
    const stub = {
        FileType: { Directory: 2, SymbolicLink: 64 },
        Disposable: class { static from(...items: any[]) { return { dispose: () => items.forEach(item => item.dispose?.()) }; } },
        EventEmitter: Emitter, ViewColumn: { Active: 1 }, Range: class { constructor(readonly start: number, readonly startCharacter: number, readonly end: number, readonly endCharacter: number) {} },
        Uri: { file: uri, joinPath: (base: any, ...parts: string[]) => uri(path.join(base.fsPath, ...parts)) },
        window: { activeTextEditor: { selection: {}, document: { getText: () => 'settlement date' } },
            createWebviewPanel: () => { const value = panel(); panels.push(value); return value; },
            showTextDocument: async (target: any, options: any) => { posted.push({ opened: target, options }); return { document: { uri: target } }; } },
        workspace: { isTrusted: true, onDidChangeConfiguration: () => new Disposable(),
            getConfiguration: (section: string) => ({ get: (key: string) => section === 'airk' && key === 'appearance' ? 'light' : undefined }),
            workspaceFolders: [{ uri: uri(workspaceRoot), name: 'workspace' }], fs: { readDirectory: async () => [['contracts', 2], ['exporter', 2], ['importer', 2], ['payments', 2]] }, textDocuments: [{ uri: uri('/workspace/exporter/src/csv.rs'), isDirty: true }] },
        commands: { registerCommand: (name: string, action: (...args: any[]) => any) => { commands.set(name, action); return new Disposable(); },
            executeCommand: async (name: string, ...args: any[]) => { posted.push({ command: name, args }); } },
    };
    const session = { closed: false, invoke: async (argv: string[], options: { signal?: AbortSignal } = {}) => {
        invocations.push([...argv]); if (options.signal) signals.push(options.signal);
        if (argv[2] === 'airk_read_file') {
            const args = JSON.parse(argv[argv.indexOf('--args') + 1]);
            const hit = combinedPayload().agent_evidence.members.find((row: any) => row.index_id === args.index_ids[0]).locations[0].origin;
            const hash = '16'.repeat(32), root = roots.find((entry: { id: string }) => entry.id === args.index_ids[0])?.root;
            const matched = savedSourceState === 'matched';
            const member = { schema: 'airk.read-file/1',
                hits: [{ text: 'original cited line', citation: { path: args.path, content_hash: hash } }],
                read: { requested_path: args.path, resolved_path: args.path, status: 'content', original_root: root },
                source_verification: {
                    schema: 'airk.saved-source-verification/1', method: 'sha256-full-saved-source/1',
                    status: matched ? 'verified' : 'incomplete', requirements_satisfied: matched,
                    inventory_complete: true, all_references_accounted: true, source_rows_omitted: 0,
                    publication_fence: 'current', observed_from_unix_ms: 100, observed_to_unix_ms: 105,
                    counts: { references: 1, requested_sources: 1, checked_sources: 1,
                        matched_sources: Number(matched), mismatched_sources: Number(!matched), unchecked_sources: 0 },
                    origins: [{ id: 'origin-0', publication: args.revision }],
                    sources: [{ id: 'source-0', origin_id: 'origin-0', state: savedSourceState,
                        original_root: root, source_relative_path: hit.source_relative_path, expected_hash: hash,
                        observed_hash: matched ? hash : '17'.repeat(32), reference_ids: ['ref-0'],
                        observed_from_unix_ms: 101, observed_to_unix_ms: 104 }],
                    references: [{ id: 'ref-0', source_id: 'source-0' }],
                } };
            return { exitCode: 0, class: 'success', stdout: JSON.stringify({ content: [{ type: 'text', text: JSON.stringify({
                schema: 'airk.combined-read/1', members: [{ index_id: args.index_ids[0], outcome: 'complete', result: {
                    content: [{ type: 'text', text: JSON.stringify(member) }], structuredContent: member, isError: false,
                } }], ranking: [{ index_id: args.index_ids[0], origin: hit }],
            }) }] }), stderr: '' };
        }
        return { exitCode: 0, class: 'success', stdout: JSON.stringify({ content: [{ type: 'text', text: JSON.stringify(combinedPayload()) }] }), stderr: '' };
    } };
    const choices = { indexes: roots.map((root: { id: string; name: string; root: string }) => ({ id: root.id, name: root.name, tombstone: false, backing: { root: root.root } })) };
    let observedScope: any = structuredClone(selectedScope);
    const host = { ensureWorkspaceScope: async (_source?: { fsPath: string }) => {}, windowScope: {
        automaticIndex: (): { id: string; name: string; root: string } | undefined => undefined, readRoute: () => undefined, loadChoices: async () => {}, readIndexSets: async () => {}, refused: () => {}, searchScopeSummary: () => ({ active: true, scopeIdentity: selectedScope.selection.scope_identity, catalogRevision: 1, indexIds, projectIds: selectedScope.project_ids }), retryScope: () => ({ window_scope_selection: { index_ids: [...indexIds], project_ids: [...selectedScope.project_ids] }, scope_identity: selectedScope.selection.scope_identity }), observeSelectedScope: (value: unknown) => { if (value) observedScope = structuredClone(value); }, selectedScopeObservation: () => structuredClone(observedScope), searchScopeChoices: () => ({ ...choices, indexSets: Object.fromEntries(roots.map((root: { id: string }) => [root.id, ['prj_' + root.id.slice(-32)]])) }) } };
    const remembered = new Map<string, unknown>();
    const context = { extensionUri: uri('/extension'), subscriptions: [],
        globalState: { get: (key: string) => remembered.get(key), update: async (key: string, value: unknown) => { remembered.set(key, value); } } };
    return { stub, commands, posted, panels, invocations, signals, session, host, context, send: (value: unknown) => receive?.(value),
        disposePanel: () => disposePanel?.(), changeVisibility: (visible: boolean) => changeVisibility?.(visible) };
}

function passageSearchFixture(options: {
    beforeNativeReply?(): Promise<void>;
    beforeOutlineReply(file: string): Promise<void>;
    panelPath?: string;
    sourceCount?: number;
}) {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub, undefined, options.panelPath);
    const index = indexIds[0], rootId = 'src_' + '19'.repeat(16), collection = 'fixture';
    const grant = { namespace: collection, project_ids: [originProject], index_ids: [index], expected_catalog_revision: 1 };
    const selection = { ...selectedScope, index_ids: [index] };
    const incarnation = '39'.repeat(16), revision = '94'.repeat(32);
    const publication = { token: ['airk-r1', incarnation, 3, revision].join(':'), collection, generation: 3, incarnation, revision };
    const files = Array.from({ length: options.sourceCount ?? 25 }, (_, i) => 'docs/source-' + (i + 1) + '.md');
    const followUpFiles = files.map((_, i) => 'docs/follow-up-' + (i + 1) + '.md');
    const hash = '16'.repeat(32);
    const origin = (file: string) => ({
        index_id: index, source_root_id: rootId, source_relative_path: file,
        project_ids: [originProject], publication_ref: { member: 0 },
    });
    const scope_observation = {
        selection: selection.selection, members: [{ index_id: index, source_root_ids: [rootId], memberships: [{ project_id: originProject }] }],
    };
    const query_scope = { index_ids: [index], project_ids: [originProject], member_availability: 'report' };
    const combined = (result: unknown, ranking: unknown) => ({
        schema: 'airk.combined-read/1', selection,
        publication_vector: { members: [{ index_id: index, state: 'published', publication }] },
        members: [{ index_id: index, outcome: 'complete', result }], ranking,
    });
    const outlineFiles: string[] = [];
    const outlineSignals = new Map<string, AbortSignal>();
    let inFlight = 0, peak = 0, finished = 0, refusals = 0;
    let startedAt = 0, nativeAt = 0;
    Object.assign(f.host.windowScope, {
        managementSelection: () => grant,
        retryScope: () => ({ scope_identity: selection.selection.scope_identity, window_scope_selection: grant }),
        searchScopeChoices: () => ({ revision: 1, projects: [{ id: originProject, name: 'Project' }],
            indexes: [{ id: index, name: 'Coastal Atlas', backing: { root: roots[0].root, collection } }] }),
        refused: () => { refusals++; },
    });
    f.session.invoke = async (argv, { signal } = {}) => {
        f.invocations.push([...argv]);
        const args = JSON.parse(argv[argv.indexOf('--args') + 1]);
        const reply = (value: Record<string, unknown>) => ({
            exitCode: 0, class: 'success', stdout: JSON.stringify({
                content: [{ type: 'text', text: JSON.stringify(value) }], structuredContent: value,
            }), stderr: '',
        });
        if (argv[2] === 'airk_parse') return reply({
            schema: 'airk.workbench.result/1', executed: true, status: 'complete',
            plan: { query_scope, scope_identity: 'snapshot' },
            steps: [{ id: 'sources', tool: 'query_scope', status: 'complete', result: {
                schema: 'airk.query-scope/1', view: 'sources', selection, scope_identity: 'snapshot',
                items: [{ index_id: index, project_id: originProject, source_root_id: rootId, original_root: roots[0].root,
                    aliases: [], scope: [{ kind: 'subtree', source_root_id: rootId, path: '' }] }],
            } }],
        });
        if (argv[2] === 'airk_search') {
            startedAt = performance.now();
            const found = args.query === 'Follow-up passage' ? followUpFiles : files;
            const hits = [...found, ...found.slice(0, Math.max(0, 32 - found.length))].map((file, i) => ({
                text: args.query + ' ' + (i + 1),
                citation: { path: file, start_line: 8 + i, end_line: 8 + i, content_hash: hash },
            }));
            const result = reply(combined({ scope_observation, hits }, hits.map((hit, i) => ({
                index_id: index, origin: origin(hit.citation.path), result_pointer: '/members/0/result/hits/' + i,
            }))));
            await options.beforeNativeReply?.();
            nativeAt = performance.now();
            return result;
        }
        assert.equal(argv[2], 'airk_outline');
        const { path: file } = args;
        assert.equal(args.origin_publication, publication.token);
        assert.deepEqual(args.index_ids, [index]);
        assert.deepEqual(args.project_ids, [originProject]);
        outlineFiles.push(file);
        assert.ok(signal, 'an outline transport exposes its cancellation signal');
        outlineSignals.set(file, signal);
        peak = Math.max(peak, ++inFlight);
        try {
            await options.beforeOutlineReply(file);
            if (file === files[1]) return reply({ error: { code: 'window_scope_not_granted' } });
            const heading = file === files[0] ? 'Reviewed section' : file === followUpFiles[0] ? 'Follow-up section' : undefined;
            const facts = heading ? [{ kind: 'heading', name: heading,
                citation: { path: file, start_line: 1, end_line: 40, content_hash: hash } }] : [];
            return reply(combined({ facts }, facts.map(() => ({
                index_id: index, origin: origin(file), result_pointer: '/members/0/result/facts/0',
            }))));
        } finally { inFlight--; finished++; }
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine() {} } });
    const renderedStates = (): import('../workbench/contracts').SearchState[] =>
        f.posted.filter(message => message.type === 'state').map(message => message.state);
    return { panel, posted: f.posted, files, followUpFiles, outlineFiles, outlineSignals, renderedStates,
        measurements: () => ({ startedAt, nativeAt, inFlight, peak, finished, refusals }),
        run: (query = 'Indexed passage') => f.send({ type: 'search', kind: 'passages', query }),
        rendered: () => renderedStates().at(-1)! };
}

test('Workbench posts 32 usable passages before the 25 optional outlines and updates completed sources independently', async () => {
    const gates = new Map<string, () => void>();
    const fixture = passageSearchFixture({ beforeOutlineReply(file) {
        return new Promise<void>(resolve => { gates.set(file, resolve); });
    } });
    const { panel, posted, files, outlineFiles, rendered, run, measurements } = fixture;
    await panel.open();
    try {
        assert.deepEqual(searchedMarks(posted), [], 'opening Search is not a search');
        run();
        await until(() => outlineFiles.length >= 4 || !!rendered()?.error, 'four optional reads did not start');
        assert.deepEqual(searchedMarks(posted), [true], 'a passage search that answered completes the Setup step');
        const initial = rendered();
        assert.equal(initial.error, undefined);
        assert.equal(initial.busy, false);
        assert.equal(initial.results.length, 32);
        assert.equal(initial.results[0].name, 'source-1.md');
        assert.ok(initial.searchRead);
        assert.deepEqual(outlineFiles, files.slice(0, 4));
        assert.equal(measurements().finished, 0);

        gates.get(files[1])!();
        await until(() => !!rendered().outlineNotes?.length && outlineFiles.length >= 5, 'refused outline was not disclosed');
        assert.equal(rendered().error, undefined);
        assert.equal(rendered().busy, false);
        assert.equal(rendered().results[1].name, 'source-2.md');
        assert.deepEqual(rendered().outlineNotes, ['Source outline unavailable · docs/source-2.md']);
        assert.equal(measurements().refusals, 0, 'an optional refusal does not invalidate the search scope');

        gates.get(files[0])!();
        await until(() => rendered().results[0]?.name === 'Reviewed section', 'completed outline was not published');
        assert.equal(rendered().results[25].name, 'Reviewed section', 'distinct hits in one source share its read');
        assert.deepEqual(rendered().results.map(hit => hit.id), initial.results.map(hit => hit.id));
        assert.equal(measurements().inFlight, 4);
        for (const file of files.slice(2)) {
            await until(() => gates.has(file), 'optional read was not scheduled: ' + file);
            gates.get(file)!();
        }
        await until(() => rendered().titleReads?.length === 25, 'the optional read receipts were not posted');
        assert.deepEqual(outlineFiles, files);
        assert.equal(measurements().peak, 4);
        assert.equal(rendered().busy, false);
        assert.equal(rendered().results.length, 32);
    } finally {
        panel.dispose();
        for (const release of gates.values()) release();
    }
});

test('A superseded Workbench search closes its outline transports and cannot update the next results', async () => {
    let releaseFirstSearch!: () => void;
    const firstSearchOutlines = new Promise<void>(resolve => { releaseFirstSearch = resolve; });
    const fixture = passageSearchFixture({
        beforeOutlineReply: file => file.startsWith('docs/source-') ? firstSearchOutlines : Promise.resolve(),
    });
    const { panel, files, followUpFiles, outlineFiles, outlineSignals, rendered, renderedStates, run, measurements } = fixture;
    const heldFiles = files.slice(0, 4);
    await panel.open();
    try {
        run();
        await until(() => outlineFiles.length >= 4 || !!rendered()?.error, 'search A did not start its optional reads');
        assert.equal(rendered().error, undefined);
        assert.equal(rendered().results[0].name, 'source-1.md');
        assert.deepEqual(outlineFiles, heldFiles);
        assert.equal(measurements().finished, 0);
        const signals = heldFiles.map(file => outlineSignals.get(file)!);
        assert.ok(signals.every(signal => !signal.aborted));

        run('Follow-up passage');
        await until(() => rendered()?.query === 'Follow-up passage'
            && (rendered().titleReads?.length === 25 || !!rendered().error), 'search B did not settle');
        const second = rendered();
        assert.equal(second.error, undefined);
        assert.equal(second.results.length, 32);
        assert.equal(second.results[0].name, 'Follow-up section');
        assert.equal(second.results[0].text, 'Follow-up passage 1');
        assert.ok(signals.every(signal => signal.aborted), 'all four of A’s active transports were closed');
        assert.deepEqual(outlineFiles, [...heldFiles, ...followUpFiles]);

        // Model a late successful response even after the caller cancelled.
        const beforeLateReplies = renderedStates().length;
        releaseFirstSearch();
        await until(() => measurements().finished === 29, 'the four late outline replies did not return');
        await new Promise<void>(resolve => setImmediate(resolve));
        assert.deepEqual(renderedStates().slice(beforeLateReplies), [], 'the superseded replies posted no updates or errors');
        assert.deepEqual(rendered().results, second.results);
        assert.deepEqual(rendered().titleReads, second.titleReads);
        assert.deepEqual(outlineFiles, [...heldFiles, ...followUpFiles], 'A did not start any new reads');
    } finally {
        panel.dispose();
        releaseFirstSearch();
    }
});

test('Workbench bounds optional outline requests even when a search reply exceeds its requested limit', async () => {
    const fixture = passageSearchFixture({ sourceCount: 35, beforeOutlineReply: async () => {} });
    await fixture.panel.open();
    try {
        fixture.run();
        await until(() => !!fixture.rendered()?.outlineNotes?.length && fixture.rendered().titleReads?.length === 32
            || !!fixture.rendered()?.error, 'capped outline reads did not settle');
        assert.equal(fixture.rendered().error, undefined);
        assert.equal(fixture.rendered().results.length, 35);
        assert.equal(fixture.rendered().results[34].name, 'source-35.md');
        assert.deepEqual(fixture.outlineFiles, fixture.files.slice(0, 32));
        assert.match(fixture.rendered().outlineNotes!.join(' '), /Some sources were left with their original passage titles/);
    } finally { fixture.panel.dispose(); }
});

test('Workbench measures first results with a 32-hit, 25-source scoped latency fixture', async t => {
    const baseline = process.env.AIRK_TEST_SEARCH_LATENCY_BASELINE;
    let releaseOutlines!: () => void;
    const outlines = new Promise<void>(resolve => { releaseOutlines = resolve; });
    const fixture = passageSearchFixture({
        panelPath: baseline,
        beforeNativeReply: () => simulatedDelay(150),
        beforeOutlineReply: () => baseline ? simulatedDelay(40) : outlines,
    });
    await fixture.panel.open();
    try {
        fixture.run();
        await until(() => fixture.rendered()?.results.length > 0 || !!fixture.rendered()?.error, 'search did not post results');
        const first = performance.now();
        const { startedAt, nativeAt, finished, peak } = fixture.measurements();
        assert.equal(fixture.rendered().error, undefined);
        assert.equal(fixture.rendered().busy, false);
        assert.equal(fixture.rendered().results.length, 32);
        assert.equal(finished, baseline ? 25 : 0, 'first results post while all optional reads are gated on the fixed editor');
        t.diagnostic('first results ' + (first - startedAt).toFixed(1) + ' ms · native reply ' + (nativeAt - startedAt).toFixed(1)
            + ' ms · post-reply ' + (first - nativeAt).toFixed(1) + ' ms · ' + finished + ' outlines finished · peak ' + peak);
    } finally {
        fixture.panel.dispose();
        releaseOutlines();
    }
});

test('tree search sends exact native node filters and refuses foreign hits before follow-up reads', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const project=originProject,index=indexIds[0],root='src_'+'3'.repeat(32),other='src_'+'4'.repeat(32);
    const grant={namespace:'neutral',project_ids:[project],index_ids:[index],expected_catalog_revision:1};
    const selection={...selectedScope,index_ids:[index],project_ids:[project]};
    Object.assign(f.host.windowScope,{managementSelection:()=>grant,
        retryScope:()=>({scope_identity:selection.selection.scope_identity,window_scope_selection:grant}),
        searchScopeChoices:()=>({revision:1,projects:[{id:project,name:'Project'}],indexes:[{id:index,name:'Index',backing:{root:roots[0].root,collection:'neutral'}}]})});
    let widenedFile=false,nothingFound=false;
    f.session.invoke=async argv=>{
        f.invocations.push([...argv]);
        const args=JSON.parse(argv[argv.indexOf('--args')+1]),tool=argv[2];
        const file=tool==='airk_list_files'?'a.ts':widenedFile?'a.tsx':'a.ts';
        const source=tool==='airk_search' && !widenedFile?other:root;
        const location={index_id:index,source_root_id:source,source_relative_path:file,project_ids:[project],publication:{token:'revision'}};
        const scope={selection:selection.selection,members:[{index_id:index,source_root_ids:[root,other],memberships:[{project_id:project}]}]};
        const body=tool==='airk_parse'?{schema:'airk.workbench.result/1',executed:true,status:'complete',
            plan:{query_scope:{project_ids:[project],index_ids:[index],member_availability:'report'},scope_identity:'snapshot'},
            steps:[{id:'sources',tool:'query_scope',status:'complete',result:{schema:'airk.query-scope/1',view:'sources',selection,scope_identity:'snapshot',
                items:[{index_id:index,project_id:project,source_root_id:root,original_root:roots[0].root,aliases:[]}]}}]}:tool==='airk_query_scope'?{schema:'airk.query-scope/1',view:args.view,selection,items:args.view==='indexes'?
            [{index_id:index,watch_state:'unavailable',membership:{membership:{index_id:index,project_id:project}}}]:
            [{index_id:index,project_id:project,source_root_id:root,original_root:roots[0].root,aliases:[]}]}:
            {schema:'airk.combined-read/1',selection,publication_vector:{members:[{index_id:index,publication:{token:'revision'}}]},
                members:[{index_id:index,outcome:'complete',result:{scope_observation:scope,hits:nothingFound?[]:[{path:file,citation:{path:file}}]}}],
                ranking:nothingFound?[]:[{index_id:index,origin:location,result_pointer:'/members/0/result/hits/0'}]};
        return {exitCode:0,class:'success',stdout:JSON.stringify({content:[{type:'text',text:JSON.stringify(body)}],structuredContent:body}),stderr:''};
    };
    const managed:unknown[][]=[];
    const panel = new panelApi.WorkbenchSearchPanel(f.context,{session:f.session,host:f.host,output:{appendLine(){}},
        focusIndex:async(...shown:unknown[])=>{managed.push(shown);}});
    try {
        await panel.open();
        const tree=()=>f.posted.filter(item=>item.type==='state').at(-1)?.state.tree?.nodes[0];
        f.send({type:'tree.overview'});
        await until(()=>!!tree()?.children?.[0]?.children?.[0],'expected a scoped source node');
        const source=()=>tree().children[0].children[0];
        for(const screen of ['jobs','indexes']) f.send({type:'tree.manage',id:tree().children[0].id,screen});
        f.send({type:'tree.manage',id:source().id,screen:'jobs'});
        await until(()=>managed.length===3,'the index actions did not reach Management');
        assert.deepEqual(managed.map(([screen,target])=>[screen,(target as {index:string}).index,(target as {project:string}).project]),
            [['jobs',index,project],['indexes',index,project],['jobs',index,project]],'Jobs and logs opens the logs of the index, also from its source folder');
        f.send({type:'tree.expand',id:source().id,more:false});
        await until(()=>!!source().children?.length,'expected the listed source file');
        for(const file of [false,true]){
            widenedFile=file;
            const before=f.invocations.length;
            f.send({type:'tree.search',id:file?source().children[0].id:source().id,query:file?'file query':'root query'});
            await until(()=>f.invocations.length>before && !panel.snapshot().busy,'node search did not settle');
            const calls=f.invocations.slice(before);
            assert.deepEqual(calls.map(call=>call[2]),['airk_search']);
            const args=JSON.parse(calls[0][calls[0].indexOf('--args')+1]);
            assert.deepEqual(args.index_ids,[index]); assert.deepEqual(args.project_ids,[project]);
            assert.equal(args.source_root_id,root); assert.equal(args.exact_path,file?'a.ts':undefined);
            assert.equal(args.origin_publication,file?'revision':undefined);
            assert.match(panel.snapshot().error,/answered for other folders than the ones you searched/);
            assert.deepEqual(panel.snapshot().results,[]);
            assert.deepEqual(searchedMarks(f.posted),[],'a refused answer is not a finished search');
        }
        nothingFound=true;
        f.send({type:'tree.search',id:source().id,query:'nothing here'});
        await until(()=>panel.snapshot().query==='nothing here' && !panel.snapshot().busy,'the empty node search did not settle');
        assert.equal(panel.snapshot().error,undefined);
        assert.deepEqual(panel.snapshot().results,[]);
        assert.deepEqual(searchedMarks(f.posted),[true],'a search inside one folder counts, also when nothing matched');
    } finally {panel.dispose();}
});

test('Search Selection explains a closed gate or missing editor and never searches an empty or cancelled prompt', async () => {
    const f = vscodeFixture();
    const notifications: string[][] = [];
    let prompts = 0;
    const window = f.stub.window as typeof f.stub.window & {
        showInformationMessage(...args: string[]): Promise<undefined>;
        showInputBox(options: { prompt: string; value?: string }): Promise<string | undefined>;
    };
    window.showInformationMessage = async (...args) => { notifications.push(args); return undefined; };
    window.showInputBox = async options => {
        prompts++;
        assert.equal(options.prompt, 'Search AIRK for…');
        assert.equal(options.value, 'settlement');
        return prompts === 1 ? undefined : '  ';
    };
    const editor = window.activeTextEditor;
    const { api } = loadWithVscode(f.stub);
    const airkctl = {
        session: f.session, state: { kind: 'ready' },
        options: { gate: () => f.stub.workspace.isTrusted ? undefined : 'workspace_untrusted' },
        checkForCommand: Airkctl.prototype.checkForCommand,
        check: async () => { assert.fail('A blocked or already ready command must not check the service.'); },
    };
    const owner = api.registerWorkbenchVscode(f.context, f.host, airkctl as any, { appendLine() {} });
    try {
        const search = f.commands.get('airk.workbench2.searchSelection')!;
        f.stub.workspace.isTrusted = false;
        await search();
        assert.deepEqual(notifications.shift(), ['AIRK: AIRK is paused until you trust this workspace.', 'Manage Workspace Trust']);
        f.stub.workspace.isTrusted = true;
        Object.assign(window, { activeTextEditor: undefined });
        await search();
        assert.deepEqual(notifications.shift(), ['Open a file to search from its selection.', 'Open Workbench']);
        Object.assign(window, { activeTextEditor: {
            ...editor, selection: { active: {} }, document: {
                getWordRangeAtPosition: () => ({}),
                getText: (range: unknown) => range === window.activeTextEditor.selection ? '' : 'settlement',
            },
        } });
        await search();
        await search();
        assert.equal(prompts, 2);
        assert.equal(f.invocations.length, 0);
        assert.equal(f.panels.length, 0);
    } finally { owner.dispose(); }
});

/** The open command with two projects in the catalog, of which the window searches the first. */
function openProjectFixture(combined = false) {
    const f = vscodeFixture(), { api, panelApi } = loadWithVscode(f.stub);
    const [payments, checkout] = [originProject, 'prj_' + '0a'.repeat(16)];
    const names = new Map([[payments, 'Payments'], [checkout, 'Checkout']]);
    const asked: { message: string; detail?: string; actions: string[] }[] = [], granted: string[] = [];
    const answers: (string | undefined | Promise<string | undefined>)[] = [];
    let selected = payments;
    const selectedProjects = () => combined ? [payments, checkout] : [selected];
    const ask = async (message: string, ...rest: any[]) => {
        const { detail } = typeof rest[0] === 'object' ? rest.shift() : { detail: undefined };
        asked.push({ message, ...(detail ? { detail } : {}), actions: rest });
        return answers.shift();
    };
    Object.assign(f.stub.window, { showWarningMessage: ask, showErrorMessage: ask, showInformationMessage: ask });
    const scope = {
        managementSelection: () => ({ namespace: 'ab'.repeat(16), expected_catalog_revision: 1, project_ids: selectedProjects(), index_ids: [...indexIds] }),
        searchScopeSummary: () => ({ active: true, label: names.get(selected), scopeIdentity: 'cd'.repeat(32), catalogRevision: 1 }),
        retryScope: () => ({ scope_identity: 'cd'.repeat(32), window_scope_selection: { project_ids: selectedProjects() } }),
        async selectProject(id: string) { granted.push(id); selected = id; },
    };
    Object.assign(f.host.windowScope, scope);
    const session = { ...f.session, control: async (method: any): Promise<Record<string, unknown>> => {
        const { id } = method.catalog_detail.entity, name = names.get(id);
        return { status: 'catalog_detail', detail: { revision: 1, item: name ? { kind: 'project', value: { id, name } } : null } };
    } };
    const airkctl = { session, state: { kind: 'ready' }, checkForCommand: async () => airkctl.state };
    const owner = api.registerWorkbenchVscode(f.context, f.host, airkctl as any, { appendLine() {} });
    const state = () => f.posted.filter(value => value?.type === 'state').at(-1)?.state;
    const commands = () => f.posted.filter(item => item.command && item.command !== 'setContext').map(item => item.command);
    return { ...f, owner, panelApi, payments, checkout, names, asked, granted, answers, airkctl, session, scope, state, commands,
        open: f.commands.get('airk.workbench2.open')! };
}

test('the open command shows a project that this window searches and answers that it opened', async () => {
    const f = openProjectFixture();
    try {
        assert.equal(await f.open(f.payments), true);
        assert.equal(f.panels.length, 1);
        assert.equal(f.state().project, f.payments);
        assert.deepEqual(f.asked, []);
        assert.deepEqual(f.granted, [], 'the folders of the window stay as they are');
        assert.equal(await f.open(), undefined);
        assert.equal(await f.open('Records'), undefined);
        assert.equal(f.state().navigation.destination, 'Records');
        assert.equal(f.state().project, f.payments);
    } finally { f.owner.dispose(); }
});

test('a project outside this window opens only after the person agrees to search its folders', async () => {
    const f = openProjectFixture();
    try {
        f.answers.push(undefined);
        assert.equal(await f.open(f.checkout), false);
        assert.deepEqual(f.asked, [{ message: 'Search Checkout in this window?',
            detail: 'This window searches Payments now. It will search the folders of Checkout instead.', actions: ['Search Checkout'] }]);
        assert.deepEqual([f.granted, f.panels.length], [[], 0]);
        f.answers.push('Search Checkout');
        assert.equal(await f.open(f.checkout), true);
        assert.deepEqual(f.granted, [f.checkout]);
        assert.equal(f.state().project, f.checkout);
    } finally { f.owner.dispose(); }
});

test('opening another project keeps an existing Workbench draft on Stay here', async () => {
    const f = openProjectFixture();
    try {
        assert.equal(await f.open(f.payments), true);
        await f.send({ type: 'composer.prompt', text: 'Keep the proposed test in this window.' });
        f.answers.push('Stay here');
        assert.equal(await f.open(f.checkout), false);
        assert.deepEqual(f.asked.at(-1)?.actions, ['Open in a new tab', 'Switch and discard', 'Stay here']);
        assert.equal(f.state().project, f.payments);
        assert.equal(f.state().composer.prompt, 'Keep the proposed test in this window.');
        assert.deepEqual(f.granted, []);
        f.answers.push('Switch and discard');
        assert.equal(await f.open(f.checkout), true);
        assert.equal(f.state().project, f.checkout);
        assert.equal(f.state().composer.prompt, '');
    } finally { f.owner.dispose(); }
});

test('switching projects asks about a kept completed reply and clears the exchange after discard', async () => {
    const f = openProjectFixture(true);
    const prototype = f.panelApi.WorkbenchSearchPanel.prototype;
    const openProject = prototype.openProject;
    let hostPanel: any;
    prototype.openProject = function (id: string, previousProject: string | undefined) {
        hostPanel = this;
        return openProject.call(this, id, previousProject);
    };
    try {
        assert.equal(await f.open(f.payments), true);
        // The host already received the terminal exchange. No prompt or attached evidence is left.
        const original = hostPanel.state;
        hostPanel.state = { ...original, composer: { ...original.composer,
            history: [{ role: 'assistant', text: 'A reply from Payments', kept: true }] },
            turnActivity: { notice: 'Activity from Payments' } };
        f.answers.push('Stay here');
        assert.equal(await f.open(f.checkout), false);
        assert.deepEqual(f.asked.at(-1)?.actions, ['Open in a new tab', 'Switch and discard', 'Stay here']);
        assert.equal(hostPanel.state.composer.history[0].text, 'A reply from Payments');
        f.answers.push('Switch and discard');
        assert.equal(await f.open(f.checkout), true);
        assert.deepEqual(f.state().composer.history, []);
        assert.equal(f.state().turnActivity, undefined);
        assert.deepEqual(f.granted, [], 'the window still reads both projects');
        f.asked.length = 0;
        hostPanel.state = { ...hostPanel.state, composer: { ...hostPanel.state.composer,
            history: [{ role: 'assistant', text: 'An unchecked reply from Checkout', kept: false }] } };
        assert.equal(await f.open(f.payments), true);
        assert.deepEqual(f.asked, []);
        assert.deepEqual(f.state().composer.history, []);
    } finally { prototype.openProject = openProject; f.owner.dispose(); }
});

test('project changes re-read the chosen agent and keep the conversation permission', async () => {
    const f = openProjectFixture(true);
    const prototype = f.panelApi.WorkbenchSearchPanel.prototype;
    const nativePort = prototype.nativePort;
    type Level = 'full_access' | 'automatic' | 'ask_before_editing';
    let saved: Level = 'full_access', revision = 'first';
    let installed = ['claude', 'codex'];
    const requests: [string, Level | undefined][] = [];
    const review = (agent: string, draft?: Level) => ({
        policy: { agent, settings_revision: revision, saved_level: saved, full_access_acknowledged: revision === 'first' },
        requested: { level: draft ?? saved, source: draft ? 'draft' : 'saved' },
        effective: draft ?? saved, action_token: 'fixture-' + requests.length, acknowledgement_required: false, warning: 'fixture warning',
    });
    prototype.nativePort = () => ({
        clients: async () => installed.map(id => ({
            id, label: id, version: 'fixture', executable: '/fixture/' + id, workingDirectory: '/workspace',
            capabilitiesVerified: true, editModes: ['full_access', 'automatic', 'ask_before_editing', 'read_only'], permission: review(id),
        })),
        permission: async (id: string, draft?: Level) => { requests.push([id, draft]); return review(id, draft); },
        updatePermission: async () => { throw new Error('A conversation permission must not write settings'); },
    });
    async function check() {
        f.send({ type: 'composer.clients' });
        await until(() => f.state().composer.checked && !f.state().composer.checking, 'agent check did not finish');
    }
    async function permission(level: Level) {
        f.send({ type: 'composer.level', level });
        await until(() => f.state().composer.permission?.requested.level === level, 'permission review did not finish');
    }
    try {
        assert.equal(await f.open(f.payments), true);
        await check();
        await f.send({ type: 'composer.client', id: 'codex' });
        await permission('ask_before_editing');
        await f.send({ type: 'composer.helpChat', enabled: true });
        const token = f.state().composer.permission.action_token;
        for (const project of [f.checkout, f.payments]) {
            assert.equal(await f.open(project), true);
            assert.equal(f.state().composer.permission, undefined, 'the earlier review is cleared during switch');
            await check();
            const next = f.state().composer;
            assert.equal(next.selectedClient, 'codex');
            assert.equal(next.permission.effective, 'ask_before_editing');
            assert.notEqual(next.permission.action_token, token);
            assert.equal(next.helpChat, true);
            assert.equal(next.prompt, '');
            assert.deepEqual(requests.at(-1), ['codex', 'ask_before_editing']);
            if (project === f.checkout) {
                assert.deepEqual(f.asked, []);
                await f.send({ type: 'composer.prompt', text: 'Discard this draft.' });
                f.answers.push('Switch and discard');
            }
        }
        assert.deepEqual(f.asked.at(-1)?.actions, ['Open in a new tab', 'Switch and discard', 'Stay here']);
        await permission('automatic');
        revision = 'second';
        saved = 'ask_before_editing';
        assert.equal(await f.open(f.checkout), true);
        await check();
        const next = f.state().composer;
        assert.equal(next.permission.effective, 'ask_before_editing');
        assert.equal(next.permission.policy.full_access_acknowledged, false);
        assert.equal(next.permissionChanged, true);
        assert.deepEqual(requests.at(-1), ['codex', 'ask_before_editing']);

        installed = ['claude'];
        revision = 'third';
        saved = 'full_access';
        await check();
        assert.equal(f.state().composer.selectedClient, 'codex', 'a missing agent is not replaced without a choice');
        assert.equal(f.state().composer.permission, undefined);
        f.send({ type: 'composer.client', id: 'claude' });
        await until(() => f.state().composer.replacedAgent === 'codex', 'replacement permission review did not finish');
        assert.equal(f.state().composer.permission.effective, 'ask_before_editing');
        assert.deepEqual(requests.at(-1), ['claude', 'ask_before_editing']);

        await f.send({ type: 'composer.helpChat', enabled: false });
        await f.send({ type: 'composer.level', level: 'read_only' });
        await until(() => f.state().composer.readOnly, 'Read only was not chosen');
        const readonlyRequests = requests.length;
        await f.send({ type: 'composer.saveLevel' });
        assert.equal(f.state().composer.problem, undefined, 'Read only cannot save the editing policy');
        assert.equal(await f.open(f.payments), true);
        await check();
        const readonly = f.state().composer;
        assert.equal(readonly.readOnly, true);
        assert.equal(readonly.selectedClient, 'claude');
        assert.equal(readonly.permission.policy.saved_level, 'full_access');
        assert.equal(readonly.permission.policy.full_access_acknowledged, false);
        assert.equal(requests.length, readonlyRequests, 'Read only needs no editing-level draft');
    } finally { prototype.nativePort = nativePort; f.owner.dispose(); }
});

test('a project that AIRK no longer knows gives one message and opens the choice of folders', async () => {
    const f = openProjectFixture();
    try {
        for (const id of ['prj_' + 'ee'.repeat(16), 'prj_from-an-old-window']) {
            f.asked.length = 0;
            assert.equal(await f.open(id), false);
            assert.deepEqual(f.asked, [{ message: 'AIRK: This project is no longer in AIRK. Choose another project for this window.', actions: [] }]);
        }
        assert.deepEqual(f.commands(), ['airk.management2.workspace', 'airk.management2.workspace']);
        assert.deepEqual([f.granted, f.panels.length], [[], 0]);
    } finally { f.owner.dispose(); }
});

test('a project whose check or change fails says what is known and leaves one step that works', async () => {
    const f = openProjectFixture(), { WindowScopeError } = require('../airkctl/features/windowScope');
    try {
        const { control } = f.session;
        f.session.control = async () => { f.session.control = control; throw Error('The reply was lost.'); };
        f.answers.push('Try again');
        assert.equal(await f.open(f.payments), true, 'the same press finds the project on the second try');
        assert.equal(f.asked.length, 1);
        assert.deepEqual(f.asked[0].actions, ['Try again']);

        f.asked.length = 0;
        f.answers.push('Search Checkout', undefined);
        f.scope.selectProject = async () => { throw new WindowScopeError('window_scope_empty', 'The selected projects have no readable indexes.'); };
        Object.assign(f.host.windowScope, f.scope);
        assert.equal(await f.open(f.checkout), false);
        assert.equal(f.asked[1].message, 'AIRK: This window does not search Checkout. The selected projects have no readable indexes.');

        f.asked.length = 0;
        f.answers.push('Search Checkout', 'Choose folders for this window…');
        f.scope.selectProject = async () => { throw Error('The session ended.'); };
        Object.assign(f.host.windowScope, f.scope);
        assert.equal(await f.open(f.checkout), false);
        assert.equal(f.asked[1].message, 'AIRK: It is not confirmed that this window searches Checkout. Check the folders of this window.');
        assert.deepEqual(f.commands(), ['airk.management2.workspace']);
        assert.equal(f.state().project, f.payments, 'the project on view did not change');
    } finally { f.owner.dispose(); }
});

test('a project check that arrives after a newer open changes nothing and asks nothing', async () => {
    const f = openProjectFixture(), { control } = f.session;
    let release!: () => void, reads = 0;
    const held = new Promise<void>(resolve => { release = resolve; });
    f.session.control = async method => { if (++reads === 1) await held; return control(method); };
    try {
        const older = f.open(f.checkout);
        await until(() => reads === 1, 'the first project was not checked');
        assert.equal(await f.open(f.payments), true);
        release();
        assert.equal(await older, false);
        assert.deepEqual([f.asked, f.granted], [[], []]);
        assert.equal(f.state().project, f.payments);
    } finally { f.owner.dispose(); }
});

test('Workbench 2 searches once after refreshing a stale stopped service', { timeout: 5000 }, async () => {
    const f = vscodeFixture(), { api } = loadWithVscode(f.stub);
    const output: string[] = [];
    let entered!: () => void, release!: () => void;
    const started = new Promise<void>(resolve => { entered = resolve; });
    const held = new Promise<void>(resolve => { release = resolve; });
    let checks = 0;
    const airkctl = {
        session: f.session,
        state: { kind: 'stopped', version: '1.9.1', explicitlyStopped: false } as AirkctlState,
        options: { gate: () => undefined },
        commandChecks: 0,
        checkForCommand: Airkctl.prototype.checkForCommand,
        async check(): Promise<AirkctlState> {
            checks++;
            entered();
            await held;
            this.state = { kind: 'ready', version: '1.9.1', capabilities: [], disabled: [], signature: 'signed' };
            return this.state;
        },
    };
    const owned = api.registerWorkbenchVscode(f.context, f.host, airkctl as any, { appendLine: (line: string) => output.push(line) });
    assert.deepEqual([...f.commands.keys()], [
        'airk.workbench2.exportRecords', 'airk.workbench2.open',
        'airk.workbench2.searchSelection', 'airk.feedback',
    ]);
    await f.commands.get('airk.workbench2.open')!(); assert.equal(f.panels.length, 1); assert.equal(f.invocations.length, 0);
    assert.match(f.panels[0].webview.html, /<body[^>]*data-airk-appearance="light"/);
    const searching = f.commands.get('airk.workbench2.searchSelection')!();
    await started;
    try {
        assert.equal(f.invocations.length, 0, 'Search waits for the fresh readiness result.');
    } finally { release(); }
    await searching;
    assert.equal(checks, 1);
    assert.equal(f.panels.length, 1, 'the editor panel is a singleton'); assert.equal(f.invocations.length, 1);
    assert.deepEqual(f.invocations[0].slice(0, 4), ['tools', 'call', 'airk_find_code', '--args']);
    const searchArgs = JSON.parse(f.invocations[0][f.invocations[0].indexOf('--args') + 1]);
    assert.deepEqual(searchArgs.index_ids, selectedScope.index_ids); assert.deepEqual(searchArgs.project_ids, selectedScope.project_ids); assert.equal(searchArgs.member_availability, 'report');
    assert.ok(!f.invocations[0].includes('--index') && !f.invocations[0].includes('--set'), 'search uses the exact WindowScope grant'); assert.ok(!JSON.stringify(f.invocations).match(/owner-stdio|agent|claude|codex|copilot/i), 'search starts no agent process');
    const state = f.posted.filter(value => value?.type === 'state').at(-1).state;
    assert.equal(state.query, 'settlement date'); assert.deepEqual(state.results.map((row: any) => [row.relative, row.startLine, row.indexId]), [
        ['src/probe.rs',1,indexIds[0]], ['src/probe.rs',3,indexIds[0]],
        ['src/probe.rs',2,indexIds[1]], ['src/probe.rs',3,indexIds[1]],
    ]);
    assert.ok(state.missing.some((row: any) => row.name === 'payments'), 'unindexed fixture child remains explicit');
    owned.dispose();
});

test('editor recipe paging reads the exact native request and keeps full-text records out of the picker', async () => {
    const f = vscodeFixture();
    const index = 'idx_' + '12'.repeat(16), project = 'prj_' + '34'.repeat(16);
    const namespace = '78'.repeat(16), root = 'src_' + 'ab'.repeat(16);
    const windowScope = { retryScope: () => ({ scope_identity: 'aa'.repeat(32),
        window_scope_selection: { namespace, expected_catalog_revision: 2, index_ids: [index], project_ids: [project] } }),
        searchScopeSummary: () => ({ automatic: false }) };
    let pages = 0;
    const args: unknown[] = [];
    const titles: string[] = [];
    Object.assign(f.stub.window, {
        async showQuickPick(choices: readonly (string | { label: string })[], options: { title: string; placeHolder: string }) {
            titles.push(options.title);
            if (options.title === 'Saved searches and workflow guides') return 'Open a saved search or guide';
            assert.ok(!JSON.stringify(choices).includes('retained query text'));
            assert.equal(options.placeHolder, options.title === 'Saved recipes · page 2' ? '1 shown' : '1 shown · more available');
            if (options.title === 'Saved recipes · page 1' && titles.length === 2) {
                assert.deepEqual(choices.map(choice => typeof choice === 'string' ? choice : choice.label),
                    ['Harbor search', 'Load more saved recipes']);
                return choices[1];
            }
            if (options.title === 'Saved recipes · page 2') {
                assert.deepEqual(choices.map(choice => typeof choice === 'string' ? choice : choice.label),
                    ['Harbor guide', 'Previous page']);
                return choices[1];
            }
            return undefined;
        },
    });
    const resultStates: unknown[] = [];
    const { recipesApi } = loadWithVscode(f.stub, { show: state => resultStates.push(state) });
    const session = {
        hello: { serviceInstance: 'owned-fixture' },
        async control() {
            return { status: 'catalog_page', page: { namespace, revision: 2, continuation: null,
                items: [{ kind: 'membership', value: { index_id: index, project_id: project, scope: [
                    { kind: 'subtree', source_root_id: root, path: '' },
                ] } }] } };
        },
        async invoke(argv: string[]) {
            assert.equal(argv[2], 'read_work');
            args.push(JSON.parse(argv[4]));
            pages++;
            const later = pages === 2;
            const body = { schema: 'airk.workbench.read-work-list/1', result: { project_id: project, index_id: index,
                disclosure: 'full_text', next_cursor: later ? null : 'next-page', records: [{
                    ref: { id: 'cd'.repeat(16), class: later ? 'reusable_read_plan' : 'saved_query' },
                    record: { title: later ? 'Harbor guide' : 'Harbor search', full_text: 'retained query text' },
                }],
            } };
            return { class: 'success', stdout: JSON.stringify({ structuredContent: body }) };
        },
    };
    await recipesApi.manageWorkbenchRecipes({ session } as unknown as import('../airkctl').Airkctl,
        { windowScope, trusted: () => true } as unknown as import('../airkctl/features/explorerHost').AirkctlExplorerHost,
        () => true);
    const expected = { view: 'list', project_id: project, classes: ['saved_query', 'reusable_read_plan'], limit: 32 };
    assert.deepEqual(args, [expected, { ...expected, cursor: 'next-page' }, expected]);
    assert.deepEqual(titles, ['Saved searches and workflow guides', 'Saved recipes · page 1', 'Saved recipes · page 2', 'Saved recipes · page 1']);
    assert.equal(resultStates.length, 3);
});

test('extension reload waits for the native owner and restores Workbench with an interruption notice', async () => {
    const f = vscodeFixture();
    let restore: ((panel: unknown, state: unknown) => Promise<void>) | undefined;
    Object.assign(f.stub.window, { registerWebviewPanelSerializer(view: string, serializer: {
        deserializeWebviewPanel(panel: unknown, state: unknown): Promise<void>;
    }) {
        assert.equal(view, 'airk.workbench2');
        restore = serializer.deserializeWebviewPanel.bind(serializer);
        return new Disposable();
    } });
    const { api, panelApi } = loadWithVscode(f.stub);
    let finishClose!: () => void;
    const ownership = new Promise<void>(resolve => { finishClose = resolve; });
    let closing = false, settled = false;
    const native = { close() { closing = true; return ownership; } };
    const outgoing = new panelApi.WorkbenchSearchPanel(f.context, {
        session: f.session, host: f.host, output: { appendLine() {} }, native,
    });
    await outgoing.open();
    const shutdown = outgoing.prepareForReload().then(() => { settled = true; });
    assert.equal(closing, true);
    assert.equal(settled, false);
    finishClose();
    await shutdown;
    assert.equal(settled, true);
    outgoing.dispose();

    const incoming = api.registerWorkbenchVscode(f.context, f.host, { session: f.session }, { appendLine() {} });
    assert.ok(restore, 'Workbench registers a panel serializer');
    const restoredPanel = f.panels[0];
    restoredPanel.visible = true;
    await restore(restoredPanel, undefined);
    assert.equal(incoming.isOpen(), true);
    assert.ok(f.posted.some(row => row.state?.notices?.some((notice: string) => /interrupted.*Activity/.test(notice))));
    incoming.dispose();
});

test('recorded sessions use the chosen folder’s native owner request under a multi-project grant', async () => {
    const f = vscodeFixture(), { recordsApi } = loadWithVscode(f.stub);
    const [index, other] = indexIds as [string, string];
    const root = 'src_' + '19'.repeat(16), after = 'cd'.repeat(16);
    const project = { id: originProject, name: 'Harbor', namespace: 'ac'.repeat(16), revision: 7, binding: 'ab'.repeat(32),
        members: [{ id: index, name: 'Harbor', roots: [{ id: root, path: '/harbor', missing: false }] }] };
    const grant = { namespace: project.namespace, expected_catalog_revision: project.revision,
        index_ids: [index, other], project_ids: [originProject, 'prj_' + '20'.repeat(16)] };
    const message = { type: 'records.read', ticket: 'ad'.repeat(16), project: project.id, scope: project.binding,
        indexes: [index], tool: 'workbench_trail_sessions', args: { after } };
    const roster = { schema: 'airk.workbench.trail-sessions/1', index_id: index, sessions: [after], next_after: null, scan_limited: false };
    let current = true, requests = 0;
    let reply!: (value: unknown) => void;
    const arrived = new Promise<unknown>(resolve => { reply = resolve; });
    const owner = { async oneShotJson(args: readonly string[], { input }: { input: string }) {
        ++requests;
        assert.deepEqual(args, ['records', 'owner']);
        assert.deepEqual(JSON.parse(input), { action: 'trail_sessions', scope: { index_id: index, roots: [root] }, query: { after } });
        return arrived;
    } };
    const read = () => Reflect.apply(recordsApi.readProjectRecords, undefined, [
        f.session, message, project, grant, () => grant, () => current, owner,
    ]);
    const response = read();
    assert.equal(requests, 1, 'the roster uses the records owner before waiting for the page');
    reply(roster);
    assert.deepEqual((await response).response, roster);
    const delayed = read();
    current = false;
    await assert.rejects(delayed, /folders changed/);
    assert.deepEqual(f.invocations, []);
});

test('recorded session metadata and row opening send the chosen index as a native trail selector', async () => {
    const f = vscodeFixture(), { recordsApi } = loadWithVscode(f.stub);
    const [first, second] = indexIds as [string, string];
    const session = 'cd'.repeat(16);
    for (const indexes of [[first], [first, second]]) {
        const chosen = indexes.at(-1)!;
        const project = { id: originProject, name: 'Harbor', namespace: 'ac'.repeat(16), revision: 7, binding: 'ab'.repeat(32),
            members: indexes.map((id, offset) => ({ id, name: 'Folder ' + offset,
                roots: [{ id: 'src_' + '19'.repeat(16), path: '/folder/' + offset, missing: false }] })) };
        const grant = { namespace: project.namespace, expected_catalog_revision: project.revision,
            index_ids: indexes, project_ids: [project.id] };
        const observed: unknown[] = [];
        f.session.invoke = async (argv: readonly string[]) => {
            assert.deepEqual(argv.slice(0, 4), ['tools', 'call', 'trail_query', '--args']);
            assert.deepEqual(JSON.parse(argv[argv.indexOf('--require-window-scope') + 1]), grant);
            observed.push(JSON.parse(argv[4]));
            return { exitCode: 0, class: 'success', stdout: '{}', stderr: '' };
        };
        for (const limit of [1, undefined]) {
            const args = { session, recording_index: chosen, capture: 'outline', ...(limit && { limit }) };
            const message = { type: 'records.read', ticket: 'ad'.repeat(16), project: project.id, scope: project.binding,
                indexes, tool: 'trail_query', args };
            const page = await Reflect.apply(recordsApi.readProjectRecords, undefined,
                [f.session, message, project, grant, () => grant, () => true]);
            assert.deepEqual(page.request.arguments, args);
        }
        assert.deepEqual(observed, [
            { session, recording_index: chosen, capture: 'outline', limit: 1 },
            { session, recording_index: chosen, capture: 'outline' },
        ]);
    }
});


test('record import retains the owner-reviewed bytes and requires a check after an uncertain apply', async () => {
    const { recordsApi } = loadWithVscode(vscodeFixture().stub);
    const imports = new recordsApi.RecordImports();
    const [index, another] = indexIds as [string, string];
    const project = { id: originProject, binding: 'ab'.repeat(32), revision: 7,
        namespace: 'ac'.repeat(16), name: 'Harbor', members: [
            { id: index, name: 'One', roots: [{ id: 'first', path: '/harbor', missing: false }] },
            { id: another, name: 'Two', roots: [{ id: 'second', path: '/wharf', missing: false }] },
        ] };
    const selection = { project_ids: [project.id], index_ids: [index, another],
        namespace: project.namespace, expected_catalog_revision: project.revision };
    const bundle = '{"manifest":{"classes":["saved_query"]}}';
    const token = 'ad'.repeat(16);
    const calls: import('../workbenchRecipes').RecipeImportRequest[] = [];
    let result = 'imported';
    const mutate = async (request: import('../workbenchRecipes').RecipeImportRequest) => {
        calls.push(request);
        if (request.operation === 'apply_bundle') throw Error('The owner reply was lost.');
        return { status: 'previewed', review: token, plan: { items: [{ outcome: result }] } };
    };
    const run = (intent: import('../workbenchRecordIntents').ImportIntent) =>
        imports.run(intent, project, selection, () => true, mutate);
    await run({ type: 'records.import.preview', index, bundle, classes: ['saved_query', 'reusable_read_plan'] });
    await assert.rejects(run({ type: 'records.import.apply', index: another }), /Review the selected file/);
    await assert.rejects(run({ type: 'records.import.apply', index }), /owner reply was lost/);
    await assert.rejects(run({ type: 'records.import.apply', index }), /Check saved records/);
    result = 'already_imported';
    await run({ type: 'records.import.check', index });
    await assert.rejects(run({ type: 'records.import.apply', index }), /No new items/);
    assert.deepEqual(calls, [
        { operation: 'preview_bundle', bundle, classes: ['saved_query'] },
        { operation: 'apply_bundle', bundle, review: token },
        { operation: 'preview_bundle', bundle, classes: ['saved_query'] },
    ]);
});



test('a confirmed import can be checked after its webview receipt is lost', async () => {
    const { recordsApi } = loadWithVscode(vscodeFixture().stub);
    const imports = new recordsApi.RecordImports();
    const [index] = indexIds;
    const project = { id: originProject, name: 'Harbor', binding: 'ab'.repeat(32), namespace: 'ac'.repeat(16), revision: 7,
        members: [{ id: index, name: 'One', roots: [{ id: 'first', path: '/harbor', missing: false }] }] };
    const selection = { project_ids: [project.id], index_ids: [index], namespace: project.namespace, expected_catalog_revision: project.revision };
    const bundle = '{"manifest":{"classes":["saved_query"]}}';
    const operations: string[] = [];
    let saved = false;
    const run = (intent: import('../workbenchRecordIntents').ImportIntent) => imports.run(intent, project, selection, () => true, async request => {
        operations.push(request.operation);
        assert.equal(request.bundle, bundle);
        if (request.operation === 'apply_bundle') {
            saved = true;
            return { status: 'applied', result: { items: [{ outcome: 'imported' }] } };
        }
        return { status: 'previewed', review: 'ad'.repeat(16), plan: { items: [{ outcome: saved ? 'already_imported' : 'imported' }] } };
    });
    await run({ type: 'records.import.preview', index, bundle, classes: ['saved_query'] });
    await run({ type: 'records.import.apply', index });
    assert.deepEqual(await run({ type: 'records.import.check', index }), { bundle, plan: { items: [{ outcome: 'already_imported' }] } });
    assert.deepEqual(operations, ['preview_bundle', 'apply_bundle', 'preview_bundle']);
});

test('unconfirmed recipe import releases a destination that the project no longer admits', async () => {
    const { recordsApi } = loadWithVscode(vscodeFixture().stub);
    const imports = new recordsApi.RecordImports();
    const [first, second] = indexIds as [string, string];
    const original = { id: originProject, binding: 'ab'.repeat(32), revision: 7, namespace: 'ac'.repeat(16), name: 'Project',
        members: [{ id: first, name: 'One', roots: [{ id: 'first', path: '/one', missing: false }] }] };
    const updated = { ...original, binding: 'bc'.repeat(32), revision: 8,
        members: [{ id: second, name: 'Two', roots: [{ id: 'second', path: '/two', missing: false }] }] };
    const bundle = '{"manifest":{"classes":["saved_query"]}}';
    const preview = { status: 'previewed', review: 'ad'.repeat(16), plan: { items: [{ outcome: 'imported' }] } };
    const run = (project: typeof original, intent: import('../workbenchRecordIntents').ImportIntent) =>
        imports.run(intent, project, { namespace: project.namespace, expected_catalog_revision: project.revision,
            project_ids: [project.id], index_ids: project.members.map(member => member.id) }, () => true,
        async request => { if (request.operation === 'apply_bundle') throw Error('Apply reply lost'); return preview; });
    await run(original, { type: 'records.import.preview', index: first, classes: ['saved_query'], bundle });
    await assert.rejects(run(original, { type: 'records.import.apply', index: first }), /Apply reply lost/);
    const stillAdmitted = { ...original, binding: updated.binding, revision: updated.revision };
    assert.equal(imports.recovery(original.id), first);
    await assert.rejects(run(stillAdmitted, { type: 'records.import.apply', index: first }), /not confirmed/);
    assert.deepEqual(await run(stillAdmitted, { type: 'records.import.check', index: first }), { plan: preview.plan, bundle });
    await assert.rejects(run(stillAdmitted, { type: 'records.import.apply', index: first }), /Apply reply lost/);
    await assert.rejects(run(updated, { type: 'records.import.check', index: first }), /destination folder/);
    assert.deepEqual(await run(updated, { type: 'records.import.preview', index: second, classes: ['saved_query'], bundle }),
        { plan: preview.plan });
});

test('returning to Workbench republishes the current scoped state', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { host: f.host, session: f.session, output: { appendLine() {} } });
    try {
        await panel.open('settlement date');
        f.posted.length = 0;
        f.changeVisibility(false);
        assert.equal(f.posted.filter(message => message.type === 'state').length, 0);
        f.changeVisibility(true);
        const state = f.posted.find(message => message.type === 'state')?.state;
        assert.equal(state?.query, 'settlement date');
        assert.deepEqual(state?.scope?.project_ids, selectedScope.project_ids);
        assert.ok(state?.results.length);
    } finally { panel.dispose(); }
});

test('Workbench selection search reads the stored workspace scope without an active window grant', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const workspace = path.resolve('/workspace');
    const openScope = { ...selectedScope, project_ids: [], selection: { ...selectedScope.selection, owner: 'agent' } };
    const scope = { workspace, workspaceDefault: 'stored' };
    Object.assign(f.host.windowScope, {
        readRoute: () => ({ state: 'workspace', ...scope }),
        retryScope: () => scope,
        searchScopeSummary: () => ({ active: false }),
        openIndexRoots: async (ids: string[], revision: number) => {
            assert.deepEqual(ids, indexIds);
            assert.equal(revision, 1);
            return roots;
        },
    });
    f.session.invoke = async argv => {
        f.invocations.push([...argv]);
        const payload = combinedPayload();
        payload.selection = openScope;
        return { exitCode: 0, class: 'success', stderr: '', stdout: JSON.stringify({ content: [{ type: 'text', text: JSON.stringify(payload) }] }) };
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { host: f.host, session: f.session, output: { appendLine() {} } });
    try {
        await panel.open('settlement date');
        const [command] = f.invocations;
        assert.deepEqual(command.slice(0, 4), ['tools', 'call', 'airk_find_code', '--args']);
        assert.deepEqual(command.slice(5), ['--workspace', workspace, '--output', 'json']);
        assert.deepEqual(JSON.parse(command[4]), { query: 'settlement date', limit: 32, max_bytes: 65536, detail: true,
            project_ids: [], member_availability: 'report', response_mode: 'full' });
        assert.equal(panel.snapshot().error, undefined);
        assert.equal(panel.snapshot().results.length, 4);
    } finally { panel.dispose(); }
});

test('a search in a window without folders goes on with the ones that it gets, and the first folders are no change', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub), listeners: (() => void)[] = [], { retryScope, searchScopeSummary } = f.host.windowScope;
    let granted = false;
    Object.assign(f.host.windowScope, {
        follow: async () => granted ? 'unchanged' : 'none',
        onDidChange: (listener: () => void) => { listeners.push(listener); return { dispose() {} }; },
        retryScope: () => granted ? retryScope() : undefined,
        searchScopeSummary: () => granted ? searchScopeSummary() : { active: false },
        identity: () => granted ? 'granted' : undefined,
    });
    f.host.ensureWorkspaceScope = async () => { if (!granted) { granted = true; for (const listener of listeners) listener(); } };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { host: f.host, session: f.session, output: { appendLine() {} } });
    try {
        await panel.open();
        granted = false;
        for (const listener of listeners) listener();
        const before = f.invocations.filter(argv => argv[2] === 'airk_find_code').length;
        await panel.search('settlement date');
        assert.equal(f.invocations.filter(argv => argv[2] === 'airk_find_code').length, before + 1);
        const { results, error, problem, notices, busy } = panel.snapshot();
        assert.deepEqual([results.length, error, problem, notices ?? [], busy], [4, undefined, undefined, [], false]);
    } finally { panel.dispose(); }
});

test('a passage opens and is added in a window that searches the default of its folder', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub), native = f.session.invoke;
    const scope = { workspace: path.resolve('/workspace'), workspaceDefault: 'stored' };
    Object.assign(f.host.windowScope, { readRoute: () => ({ state: 'workspace', ...scope }), retryScope: () => scope,
        searchScopeSummary: () => ({ active: false }), openIndexRoots: async () => roots });
    f.session.invoke = async (argv, ...rest) => {
        if (argv[2] !== 'airk_find_code') return native(argv, ...rest);
        // The request names no project. AIRK answers with the projects of the default.
        const payload = { ...combinedPayload(), selection: { ...selectedScope, selection: { ...selectedScope.selection, owner: 'agent' } } };
        return { exitCode: 0, class: 'success', stderr: '', stdout: JSON.stringify({ content: [{ type: 'text', text: JSON.stringify(payload) }] }) };
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { host: f.host, session: f.session, output: { appendLine() {} } });
    try {
        await panel.open('settlement date');
        const { id, origin } = panel.snapshot().results[0];
        assert.deepEqual(origin.project_ids, [originProject]);
        f.send({ type: 'row.open', id });
        await until(() => !!panel.snapshot().rows?.[id]?.opened, 'the passage did not open: ' + JSON.stringify(panel.snapshot().rows));
        f.send({ type: 'context', id, on: true });
        await until(() => panel.snapshot().context.includes(id), 'the passage was not added');
        assert.deepEqual(Object.values(panel.snapshot().rows?.[id]?.problems ?? {}).filter(Boolean), []);

        // The default goes and comes back. The excerpt waits for AIRK's answer about it.
        const posted = () => f.posted.filter(event => event.type === 'state').at(-1)!.state.composer;
        const { text } = panel.snapshot().composer.items[0];
        assert.equal(posted().items[0].text, text);
        const answers: ((value: unknown) => void)[] = [];
        let now: unknown;
        Object.assign(f.host.windowScope, { retryScope: () => now, admissions: () => new Promise(resolve => answers.push(resolve)) });
        f.send({ type: 'ready' });
        assert.deepEqual([posted().itemsCheck, posted().items[0].text, posted().items[0].withheld], ['no_folders', '', true]);
        now = scope;
        f.send({ type: 'ready' });
        assert.deepEqual([posted().itemsCheck, posted().items[0].text, posted().items[0].withheld], ['checking', '', true]);
        answers[0]([{ projects: [], whole: true }]);
        await until(() => !posted().itemsCheck, 'the check did not end');
        assert.deepEqual([posted().items[0].text, posted().items[0].origin.project_ids], [text, [originProject]]);
    } finally { panel.dispose(); }
});

test('Workbench panel displays the native restart guidance from a whole-request refusal', async () => {
    const body = { error: {
        code: 'worker_start_exhausted',
        message: 'Review the project worker startup log, then use Restart project to retry.',
        retryable: false,
        query_submitted: false,
    } };
    const expected = 'worker_start_exhausted — Review the project worker startup log, then use Restart project to retry.';
    for (const structuredContent of [body, undefined]) {
        const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
        f.session.invoke = async argv => {
            f.invocations.push([...argv]);
            const envelope = { isError: true, structuredContent, content: [{ type: 'text', text: JSON.stringify(body) }] };
            return { exitCode: 1, class: 'refused', stdout: JSON.stringify(envelope), stderr: '' };
        };
        const panel = new panelApi.WorkbenchSearchPanel(f.context, { host: f.host, session: f.session, output: { appendLine() {} } });
        try {
            await panel.open('settlement date');
            const posted = f.posted.filter(event => event.type === 'state').at(-1)?.state;
            assert.equal(posted?.error, expected);
            assert.equal(posted?.busy, false);
            assert.deepEqual(f.invocations.map(argv => argv[2]), ['airk_find_code']);
            assert.deepEqual(searchedMarks(f.posted), []);
        } finally { panel.dispose(); }
    }
});

test('Workbench displays a retained busy result and lets the same search succeed when repeated', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const expected = 'AIRK is already handling other work. Wait for the current work to finish, then try again.';
    const body = { error: { code: 'registry_busy', retryable: true, retry_after_ms: 100, query_submitted: false } };
    let release!: () => void;
    const held = new Promise<void>(resolve => { release = resolve; });
    f.session.invoke = async argv => {
        f.invocations.push([...argv]);
        if (f.invocations.length === 1) {
            await held;
            const envelope = { isError: true, structuredContent: body, content: [{ type: 'text', text: JSON.stringify(body) }] };
            return { exitCode: 1, class: 'refused', stdout: JSON.stringify(envelope), stderr: '' };
        }
        return { exitCode: 0, class: 'success', stderr: '', stdout: JSON.stringify({
            content: [{ type: 'text', text: JSON.stringify(combinedPayload()) }],
        }) };
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { host: f.host, session: f.session, output: { appendLine() {} } });
    try {
        const first = panel.open('settlement date');
        await until(() => f.invocations.length === 1 && panel.snapshot().busy, 'search did not show progress before the reply');
        release();
        await first;
        assert.equal(panel.snapshot().error, expected);
        assert.equal(panel.snapshot().busy, false);
        assert.equal(f.invocations.length, 1);
        assert.deepEqual(searchedMarks(f.posted), [], 'a busy refusal is not a finished search');
        await panel.open('settlement date');
        assert.equal(panel.snapshot().error, undefined);
        assert.equal(panel.snapshot().results.length, 4);
        assert.deepEqual(searchedMarks(f.posted), [true]);
        assert.deepEqual(f.invocations, [f.invocations[0], f.invocations[0]]);
    } finally { release(); panel.dispose(); }
});

test('opening a saved review citation shows the native snapshot bytes and never opens the file URI', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const root = roots[0].root, rootId = 'src_' + '03'.repeat(16), hash = 'ab'.repeat(32);
    const locator = { index_id: indexIds[0], source_root_id: rootId, source_relative_path: 'src/probe.rs',
        content_sha256: hash, lines: { first: 2, last: 2 } };
    let provide: ((uri: { toString(): string }) => string | undefined) | undefined;
    const originalPath = path.join(root, 'src', 'probe.rs');
    const original = 'saved bytes\nsecond line\n';
    const doc = { content: original };
    const calls: string[][] = [];
    let captured: object = { content: original };
    const session = { json: async (argv: string[]) => { calls.push(argv); return captured; } };
    const makeUri = (fsPath: string, scheme: string, query = '') => ({ fsPath, scheme, toString: () => scheme + ':' + fsPath + '?' + query });
    Object.assign(f.stub.Uri, { file: (fsPath: string) => ({
        ...makeUri(fsPath, 'file'),
        with: (parts: { scheme: string; query: string }) => makeUri(fsPath, parts.scheme, parts.query),
    }) });
    Object.assign(f.stub.workspace, {
        registerTextDocumentContentProvider: (_scheme: string, provider: { provideTextDocumentContent: typeof provide }) => {
            provide = provider.provideTextDocumentContent;
            return new Disposable();
        },
        openTextDocument: async (uri: ReturnType<typeof makeUri>) => {
            assert.equal(uri.fsPath, originalPath);
            assert.equal(uri.scheme, 'airk-citation-snapshot');
            assert.equal(provide?.(uri), original);
            return doc;
        },
    });
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { host: f.host, session, output: { appendLine() {} } });
    panel.tree.reviewProjects = () => [{ id: originProject, members: [{ id: indexIds[0], roots: [{ id: rootId, path: root }] }] }];
    try {
        await panel.openReviewSource(locator, originProject, () => true);
        assert.deepEqual(calls, [['--root', root, 'citation', 'snapshot', '--known-hash', hash, '--path=src/probe.rs']]);
        assert.equal(f.posted[0].opened, doc);
        assert.equal(f.posted[0].options.selection.start, 1);
        captured = {};
        await assert.rejects(panel.openReviewSource(locator, originProject, () => true), /could not read the cited version/);
        assert.equal(f.posted.length, 1);
    } finally { panel.dispose(); }
});

test('editor search discloses unverified and unpublished members and excludes their retained locations', () => {
    const { projectSearch } = require('../workbench/model') as typeof import('../workbench/model');
    for (const [state,reason] of [['unobserved','could not verify'],['unpublished','unpublished']]) {
        const payload = combinedPayload();
        const heads = structuredClone(payload.publication_vector.members);
        const index = heads[0].index_id;
        heads[0].state = state;
        if (state === 'unpublished') delete heads[0].publication;
        payload.publication_vector.members = heads;
        const view = projectSearch(payload, roots, []);
        assert.ok(view.partial);
        assert.ok(view.coverage[0].reasons.includes(reason));
        assert.equal(view.coverage[0].coverage, 'unavailable');
        assert.ok(view.results.every(result => result.indexId !== index));
        assert.ok(view.results.some(result => result.indexId === heads[1].index_id));
    }
});

test('Workbench projects scores onto exact original code rows and leaves its ordinary cards unchanged', () => {
    const { projectSearch, projectScoredCode } = require('../workbench/model');
    const payload = combinedPayload();
    const ordinary = projectSearch(payload, roots, []);
    const before = structuredClone(ordinary.results);
    const [first, , second] = ordinary.results;
    const ranked = { ...payload, ranking: [first, second].map(row => ({ index_id: row.indexId, result_pointer: row.resultPointer })) };
    const scoring = { state: 'scored', scope: selectedScope.selection, availability: 'unverified',
        profile_sha256: '09'.repeat(32), ordinary_count: 2, eligible_count: 2,
        scored: [{ ordinary_rank: 2, score: 0.9 }, { ordinary_rank: 1, score: 0.6 }] };
    assert.deepEqual(projectScoredCode(ranked, ordinary.results, scoring).scoredCodeIds, [second.id, first.id]);
    assert.deepEqual(ordinary.results, before);
    assert.deepEqual(projectScoredCode({ ...ranked, ranking: [{ ...ranked.ranking[0], index_id: second.indexId }, ranked.ranking[1]] },
        ordinary.results, scoring).scoredCodeIds, [second.id, null], 'a score that names another index has no row');
    const { workbenchHtml } = require('../workbench/webview');
    const html = workbenchHtml('scoring-nonce');
    assert.match(html, /Show ordinary order/);
    assert.match(html, /Show scored order/);
});

test('Impact relays only the fixed Impact management command', async () => {
    const f = vscodeFixture(), { api } = loadWithVscode(f.stub);
    const owned = api.registerWorkbenchVscode(f.context, f.host, { session: f.session }, { appendLine() {} });
    try {
        await f.commands.get('airk.workbench2.open')!();
        assert.match(f.panels[0].webview.html, /Impact and agent facts/);
        f.send({ type: 'impact.open', command: 'foreign.command' });
        assert.ok(!f.posted.some(message => message.command));
        f.send({ type: 'impact.open' });
        await until(() => f.posted.some(message => message.command === 'airk.management2.impact'), 'impact command was not routed');
        assert.deepEqual(f.posted.filter(message => message.command), [{ command: 'airk.management2.impact', args: ['workbench'] }]);
        assert.equal(f.invocations.length, 0);
    } finally { owned.dispose(); }
});

test('the editor drafts, inspects, trims and removes scoped screen context without preparing or starting an agent', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    Object.assign(f.stub.workspace, { isTrusted: true });
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { host: f.host, session: f.session, output: { appendLine() {} } });
    try {
        const scope = f.host.windowScope.retryScope().scope_identity;
        await assert.rejects(panel.addScreenEvidence({ operation: 'session_map', read_scope_id: 'ff'.repeat(32) },
            'stale scope', 'Session map'), /window's folders changed/);
        const origin = { operation: 'session_map', read_scope_id: scope };
        await panel.addScreenEvidence(origin, 'é\r\nmap', 'Session map');
        const [item] = panel.snapshot().composer.items;
        assert.deepEqual(item.origin, { screen_context: origin });
        assert.match(f.panels[0].webview.html, /From this screen/);
        f.send({ type: 'composer.item', id: item.id, action: 'trim', start: 4, end: 7 });
        await until(() => panel.snapshot().composer.items[0].text === 'map', 'screen trim did not update');
        f.send({ type: 'composer.item', id: item.id, action: 'remove' });
        await until(() => panel.snapshot().composer.items[0].removed, 'screen removal did not update');
        assert.deepEqual(f.invocations, []);
    } finally { panel.dispose(); }
});

test('the editor copies or saves the exact native export for the chosen retained rows', async () => {
    const pages = [{ request: { argument: 'payout' }, response: { continuation: 'opaque' } }];
    const id = '1:/result/records/0';
    const json = '{ "pages": [{ "rows": [{ "id": "' + id + '", "label": "Payout" }] }] }\n';
    const markdown = '# Fixture export\n\nJosé — selected.\n';
    const target = { scheme: 'file', fsPath: '/chosen/export.md' };
    const menu = ['Complete retained result', 'Copy JSON', 'Select rows', 'rows', 'Save Markdown'];
    const requests: unknown[] = [], copied: string[] = [], saved: Uint8Array[] = [];
    const { exportApi } = loadWithVscode({
        window: {
            showQuickPick: async (choices: unknown[]) => {
                const selected = menu.shift();
                return selected === 'rows' ? choices : selected;
            },
            showInputBox: async () => 'payout',
            showSaveDialog: async () => target,
        },
        env: { clipboard: { writeText: async (text: string) => { copied.push(text); } } },
        workspace: { fs: { writeFile: async (uri: unknown, bytes: Uint8Array) => { assert.equal(uri, target); saved.push(bytes); } } },
    });
    const airkctl = { oneShot: async (argv: string[], options: { input: string }) => {
        assert.deepEqual(argv, ['result', 'export', 'retained', '--output', 'json']);
        const request = JSON.parse(options.input);
        requests.push(request);
        return { class: 'success', stdout: request.format === 'markdown' ? markdown : json };
    } };
    await exportApi.chooseWorkbenchExport(airkctl, 'records', pages, () => true);
    await exportApi.chooseWorkbenchExport(airkctl, 'records', pages, () => true);
    assert.deepEqual(copied, [json]);
    assert.deepEqual(saved, [new TextEncoder().encode(markdown)]);
    const capture = { schema: 'airk.workbench.export-request/1', kind: 'records', pages };
    const complete = { ...capture, format: 'json', selection: { mode: 'complete' } };
    assert.deepEqual(requests, [complete, complete,
        { ...capture, format: 'markdown', selection: { mode: 'subset', filter: 'payout', rows: [id] } }]);
});

test('the Evidence form retains one complete native request and sends its receipt to the shared export', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const exports: unknown[] = [];
    Object.assign(f.stub.workspace, { isTrusted: true });
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host,
        output: { appendLine: () => {} },
        exportEvidence: async (pages: unknown, current: () => boolean) => {
            assert.ok(current());
            exports.push(pages);
        },
    });
    await panel.open();
    const args = { query: 'settlement date', mode: 'hybrid', language: 'rust', path_prefix: 'src/', limit: 6 };
    f.send({ type: 'evidence.read', tool: 'airk_search', arguments: args });
    await until(() => panel.snapshot().evidence?.busy === false, 'evidence read not retained');
    const [call] = f.invocations;
    assert.equal(f.invocations.length, 1);
    assert.deepEqual(call.slice(0, 4), ['tools', 'call', 'airk_search', '--args']);
    const observed = panel.snapshot().evidence?.observations[0];
    assert.deepEqual(observed.request.arguments, { ...args, index_ids: selectedScope.index_ids,
        project_ids: selectedScope.project_ids, member_availability: 'report', response_mode: 'full' });
    assert.deepEqual(observed.response.content[0].type, 'text');
    f.send({ type: 'evidence.export', target: 'evidence' });
    await until(() => exports.length === 1, 'the captured result did not reach the shared export');
    assert.deepEqual(exports, [[observed]]);
    assert.equal(f.invocations.length, 1, 'export never reruns the read');
    panel.dispose();
});

test('the saved-decision request settles when its scope changes during the read', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const project = originProject, index = indexIds[0], scope = '41'.repeat(32);
    const selection = { namespace: 'scope-fixture', project_ids: [project], index_ids: [index], expected_catalog_revision: 1 };
    let identity = scope;
    Object.assign(f.host, { trusted: () => true });
    Object.assign(f.host.windowScope, { identity: () => identity, managementSelection: () => selection,
        retryScope: () => ({ scope_identity: identity, window_scope_selection: selection }) });
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine() {} } });
    await panel.open();
    try {
        f.panels[0].visible = true;
        const internal = panel as unknown as { tree: { reviewProjects(): unknown[] } };
        internal.tree.reviewProjects = () => [{ id: project, binding: scope, members: [{ id: index }] }];
        let finish!: () => void;
        const gate = new Promise<void>(resolve => { finish = resolve; });
        f.session.invoke = async argv => {
            f.invocations.push([...argv]);
            await gate;
            return { exitCode: 0, class: 'success', stderr: '', stdout: JSON.stringify({
                structuredContent: { schema: 'airk.workbench.read-work-list/2', result: {
                    project_id: project, disclosure: 'titles_only', next_cursor: null,
                    records: [{ status: 'found', index_id: index, ref: { class: 'review_note', id: '62'.repeat(16) },
                        record: { title: 'Old workspace decision', full_text: null } }],
                } },
            }) };
        };
        const ticket = '64'.repeat(16);
        f.send({ type: 'review.list', ticket, scope, project, index });
        await until(() => f.invocations.length === 1, 'the native saved-decision read did not start');
        assert.equal(f.invocations[0][2], 'read_work');
        identity = '42'.repeat(32);
        finish();
        const replies = () => f.posted.filter(value => value?.type === 'review.list.result');
        await until(() => replies().length === 1, 'the stale request did not settle');
        assert.deepEqual(replies(), [{ type: 'review.list.result', ticket, scope,
            error: 'The workspace changed. Choose a folder and find saved decisions again.' }]);
    } finally {
        panel.dispose();
    }
});

test('reviewed citation JSON keeps exact verification selectors and shares duplicate metadata reads', async () => {
    const { checkEvidenceCitations } = require('../workbench/evidenceReads');
    const requests: unknown[] = [];
    const hash = '0a'.repeat(32);
    const payload = { members: [{ index_id: indexIds[0], outcome: 'complete',
        result: { read: { status: 'move_candidate', resolved_path: 'src/new.rs' } } }] };
    const report = await checkEvidenceCitations(JSON.stringify([
        { path: 'src/old.rs', start_line: 1, end_line: 2, known_hash: hash, follow_moves: true },
        { path: 'src/old.rs', start_line: 3, end_line: 4, known_hash: hash, follow_moves: true },
        { path: '../external.rs', start_line: 1, end_line: 1 },
    ]), async (request: unknown) => {
        requests.push(request);
        return { observation: { request, response: payload }, payload };
    });
    assert.deepEqual(requests, [{ tool: 'airk_file_info', arguments: {
        path: 'src/old.rs', known_hash: hash, follow_moves: true, verification: 'report',
    } }]);
    assert.equal(report.checks[0].members[0].state, 'move_candidate');
    assert.equal(report.checks[1].members[0].state, 'move_candidate');
    assert.equal(report.checks[2].status, 'outside_collection');
    assert.deepEqual(report.reads[0].response, payload);
});

test('the editor panel preserves query around local indexing and local context/pin actions', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub); const opened: string[] = [];
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, openIndexing: async (root: string) => { opened.push(root); } });
    await panel.open('settlement date'); const first = panel.snapshot().results[0];
    const payments = panel.snapshot().missing.find((item: { name: string }) => item.name === 'payments')!;
    f.send({ type: 'context', id: first.id }); f.send({ type: 'pin', id: first.id }); f.send({ type: 'index', root: payments.root });
    await new Promise(resolve => setImmediate(resolve));
    const state = panel.snapshot(); assert.equal(state.query, 'settlement date'); assert.deepEqual(state.context, [first.id]); assert.deepEqual(state.pinned, [first.id]); assert.deepEqual(opened, [payments.root]);
    f.send({ type: 'index', root: '/workspace/not-missing' });
    f.send({ type: 'index', root: '/workspace/payments\u0007' });
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(opened, [payments.root], 'unknown and control-bearing roots never reach the indexing owner');
    assert.match(panel.snapshot().error ?? '', /current missing-index|invalid|byte limit/i);
    panel.dispose();
});

test('opening a result keeps the dirty editor and the webview uses strict accessible VS Code styling', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub), { workbenchHtml } = require('../workbench/webview');
    const output: string[] = [];
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: (line: string) => output.push(line) } });
    await panel.open('settlement date'); const first = panel.snapshot().results[0];
    const target = path.resolve(first.root, ...first.relative.split('/'));
    f.stub.workspace.textDocuments = [{ uri: f.stub.Uri.file(target), isDirty: true }];
    await panel.openResult(first.id);
    const opened = f.posted.find(value => value?.options?.selection);
    assert.ok(opened, 'the cited line is selected in the existing editor');
    assert.equal(opened.opened.fsPath, target, 'the already-open dirty editor identity is retained');
    assert.match(output.at(-1) ?? '', /unsaved editor content retained/);
    const html = workbenchHtml('fixture-nonce'); assert.match(html, /script-src 'nonce-fixture-nonce'/); assert.match(html, /connect-src 'none'/); assert.match(html, /forced-colors:active/);
    const script = /<script nonce="fixture-nonce">([\s\S]*?)<\/script>/.exec(html)?.[1]; assert.ok(script); new Script(script);
    assert.match(html, /focus-visible/); assert.match(html, /\.wk-shell/);
    assert.match(html, /Message the agent about this project/); assert.match(html, /Attach selected evidence/);
    panel.dispose();
});

test('opening a native Windows citation matches an ordinary workspace URI', { skip: process.platform !== 'win32' }, async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine() {} } });
    try {
        await panel.open('settlement date');
        const current = (panel as unknown as { state: { results: { id: string; root: string; relative: string }[] } }).state;
        const result = current.results[0];
        const expected = path.resolve(result.root, ...result.relative.split('/'));
        result.root = path.toNamespacedPath(result.root);
        assert.ok(result.root.startsWith('\\\\?\\'));
        await panel.openResult(result.id);
        assert.equal(f.posted.find(value => value?.options?.selection)?.opened.fsPath, expected);
    } finally { panel.dispose(); }
});

test('opening a changed saved source retains the native receipt without navigating', async () => {
    const f = vscodeFixture('mismatch'), { panelApi } = loadWithVscode(f.stub);
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    await panel.open('settlement date');
    await assert.rejects(panel.openResult(panel.snapshot().results[0].id), /saved file changed after it was indexed/);
    assert.ok(panel.snapshot().sourceOpen?.observation.response);
    assert.equal(f.posted.find(value => value?.opened), undefined);
    panel.dispose();
});

test('result opening refuses traversal and rejects source or workspace escapes', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    await panel.open('settlement date');
    const internal = panel as unknown as { state: any };
    const first = panel.snapshot().results[0];
    for (const relative of ['../secret.rs', '/absolute.rs', 'src\\\\secret.rs', 'src//secret.rs', 'src/./secret.rs', 'C:\\\\secret.rs', 'src/\u0007secret.rs']) {
        internal.state = { ...panel.snapshot(), results: [{ ...first, relative }] };
        await assert.rejects(panel.openResult(first.id), /could not confirm the source|outside its indexed folder|not open in this VS Code window/);
    }
    internal.state = { ...panel.snapshot(), results: [{ ...first, root: '/outside', relative: 'src/csv.rs' }] };
    await assert.rejects(panel.openResult(first.id), /not open in this VS Code window/);
    panel.dispose();
});

test('a whole indexed workspace is not reported as missing and dot metadata folders are ignored', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const workspaceRoot = f.stub.workspace.workspaceFolders[0].uri.fsPath;
    f.stub.workspace.fs.readDirectory = async () => [['.git', 2], ['.airk', 2], ['exporter', 2], ['payments', 2]];
    f.host.windowScope.searchScopeChoices = () => ({ indexes: [{ id: roots[0].id, name: 'Workspace', tombstone: false, backing: { root: workspaceRoot } }],
        indexSets: { [roots[0].id]: ['prj_' + roots[0].id.slice(-32)] } });
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    const scope = await panel.workspaceIndexes();
    assert.equal(scope.missing.length, 0);
    panel.dispose();
});

test('a workspace folder without any index is offered itself, and not its subfolders', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const workspaceRoot = f.stub.workspace.workspaceFolders[0].uri.fsPath;
    f.stub.workspace.fs.readDirectory = async () => [['docs', 2], ['payments', 2]];
    const folder = { tombstone: false, name: 'Docs', id: roots[0].id }, choices = { indexes: [] as object[], indexSets: {} };
    f.host.windowScope.searchScopeChoices = () => choices;
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    assert.deepEqual((await panel.workspaceIndexes()).missing, [{ root: workspaceRoot, name: path.basename(workspaceRoot) }]);
    choices.indexes = [{ ...folder, backing: { root: path.join(workspaceRoot, 'docs') } }];
    assert.deepEqual((await panel.workspaceIndexes()).missing.map((row: { name: string }) => row.name), ['payments'], 'beside an indexed subfolder, the others are offered');
    panel.dispose();
});

test('the retry advice of a refusal reaches the failed search without its code', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const message = 'Review the project worker startup log, then use Restart project to retry.';
    f.session.invoke = async () => ({ exitCode: 1, class: 'refused', stderr: '', stdout: JSON.stringify({ isError: true,
        content: [{ type: 'text', text: JSON.stringify({ error: { code: 'worker_start_exhausted', message, retryable: false } }) }] }) });
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { host: f.host, session: f.session, output: { appendLine() {} } });
    try {
        await panel.open('settlement date');
        assert.deepEqual(panel.snapshot().failure, { code: 'worker_start_exhausted', message });
    } finally { panel.dispose(); }
});

test('Evidence reads the default of a folder before any search, and its passage can be opened and added', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub), native = f.session.invoke, rootId = 'src_' + '5'.repeat(32);
    const scope = { workspace: path.resolve('/workspace'), workspaceDefault: 'stored' };
    Object.assign(f.host.windowScope, { readRoute: () => ({ state: 'workspace', ...scope }), retryScope: () => scope,
        searchScopeSummary: () => ({ active: false }), openIndexRoots: async () => roots });
    const result = combinedPayload(), location = result.agent_evidence.members[0].locations[0];
    const { origin } = location, cited = { path: origin.source_relative_path, start_line: location.start_line ?? 1, end_line: location.end_line ?? 1 };
    const incarnation = '39'.repeat(16), revision = '94'.repeat(32), collection = 'scope-fixture';
    const publication = { token: ['airk-r1', incarnation, 3, revision].join(':'), collection, generation: 3, incarnation, revision };
    f.session.invoke = async (argv, ...rest) => {
        if (argv[2] !== 'airk_search') return native(argv, ...rest);
        f.invocations.push([...argv]);
        const body = { schema: 'airk.combined-read/1', selection: { ...selectedScope, selection: { ...selectedScope.selection, owner: 'agent' } },
            members: [{ index_id: origin.index_id, outcome: 'complete', result: { hits: [{ text: 'Settlement date.', citation: cited }] } }],
            publication_vector: { members: [{ index_id: origin.index_id, state: 'published', publication }] },
            ranking: [{ index_id: origin.index_id, result_pointer: '/members/0/result/hits/0', origin: { ...origin, source_root_id: origin.source_root_id ?? rootId } }] };
        return { exitCode: 0, class: 'success', stderr: '', stdout: JSON.stringify({ content: [{ type: 'text', text: JSON.stringify(body) }] }) };
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { host: f.host, session: f.session, output: { appendLine() {} } });
    try {
        await panel.open();
        f.send({ type: 'evidence.read', tool: 'airk_search', arguments: { query: 'settlement date' } });
        await until(() => !!panel.snapshot().evidence?.answer, 'the default of the folder gave no answer');
        const args = JSON.parse(f.invocations[0][4]);
        assert.deepEqual([args.project_ids, args.index_ids], [[], undefined], 'the default says which folders are read');
        const { answer, folders } = panel.snapshot().evidence!;
        assert.deepEqual(folders, roots.map(({ id, name }: { id: string; name: string }) => ({ id, name })));
        const id = answer.rows[0].source.key;
        f.send({ type: 'context', id, on: true });
        await until(() => panel.snapshot().context.includes(id), 'the passage was not added');
    } finally { panel.dispose(); }
});

test('selection search uses the admitted index even when the first catalog page omits it', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const workspaceRoot = f.stub.workspace.workspaceFolders[0].uri.fsPath;
    const source = f.stub.Uri.file(path.join(workspaceRoot, 'query.rs'));
    let resolved = false;
    f.host.ensureWorkspaceScope = async requested => {
        assert.equal(requested, source);
        resolved = true;
    };
    f.host.windowScope.automaticIndex = () => resolved ? { id: roots[0].id, name: 'Covering index', root: workspaceRoot } : undefined;
    f.host.windowScope.searchScopeChoices = () => ({ indexes: [], indexSets: {} });
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    await panel.open('settlement date', source);
    assert.equal(panel.snapshot().error, undefined);
    assert.equal(panel.snapshot().roots[0].id, roots[0].id);
    assert.ok(panel.snapshot().results.length > 0);
    panel.dispose();
});

test('context and pin narrow the live WindowScope without an OpenScope selector', async () => {
    const otherProject = 'prj_' + '0b'.repeat(16);
    for (const pin of [false, true]) {
        const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
        const retryScope = f.host.windowScope.retryScope();
        f.host.windowScope.retryScope = () => ({ ...retryScope, window_scope_selection: {
            ...retryScope.window_scope_selection, project_ids: [originProject, otherProject],
        } });
        const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
        await panel.open('settlement date');
        const result = panel.snapshot().results[0];
        await panel.contextResult(result.id, pin);
        const [read] = f.invocations.filter(argv => argv[2] === 'airk_read_file');
        assert.deepEqual(read.slice(5), ['--output', 'json']);
        const args = JSON.parse(read[4]);
        assert.deepEqual(args.index_ids, [result.indexId]);
        assert.deepEqual(args.project_ids, [originProject]);
        assert.equal(args.origin_publication, result.origin.publication.token);
        assert.equal(args.revision, result.origin.publication.token);
        assert.equal(args.path, result.relative);
        assert.equal(panel.snapshot().composer.items[0].pinned, pin);
        panel.dispose();
    }
});

test('a Code search without a usable index list says what is missing, also beside folders that have no index', async () => {
    const list = 'AIRK could not read the list of indexed folders. Search again.';
    for (const [name, selected, choices, expected] of [
        ['nothing is chosen', [], { indexes: [{ id: roots[0].id, name: 'Workspace', tombstone: false, backing: { root: path.resolve('/workspace') } }] }, 'Choose folders for this window first.'],
        ['nothing is indexed', [], { indexes: [] }, 'No indexed folders are available yet. Index a listed workspace folder, then retry; the query is retained.'],
        ['the list could not be read', indexIds, undefined, list],
        ['the chosen folders are not in the list', indexIds, { indexes: [] },
            'AIRK could not find the folders of this window in the list of indexed folders. Choose folders for this window again.'],
    ] as const) for (const unindexed of [false, true]) {
        const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub), { searchScopeSummary } = f.host.windowScope;
        Object.assign(f.host.windowScope, { searchScopeChoices: () => choices,
            searchScopeSummary: () => ({ ...searchScopeSummary(), active: selected.length > 0, indexIds: selected }) });
        f.stub.workspace.fs.readDirectory = async () => unindexed ? [['docs', 2]] : [];
        const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
        await panel.open('settlement date');
        assert.equal(panel.snapshot().error, expected, name);
        assert.equal(f.invocations.length, 0, 'nothing is searched');
        panel.dispose();
    }
});

test('the local scoring link asks for trust in an untrusted window, and for a search otherwise', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    await panel.open();
    f.send({ type: 'scoring.settings' });
    await until(() => !!panel.snapshot().problem, 'the refusal did not show');
    assert.equal(panel.snapshot().problem, 'Search the project before you review local scoring.');
    await panel.open('settlement date');
    f.stub.workspace.isTrusted = false;
    f.send({ type: 'scoring.settings' });
    await until(() => panel.snapshot().problem === 'Trust this workspace first.', 'the page did not ask for trust');
    const opened = () => f.posted.filter(message => message.command === 'airk.management2.scoring').length;
    assert.equal(opened(), 0);
    f.stub.workspace.isTrusted = true;
    await panel.open('settlement date');
    f.send({ type: 'scoring.settings' });
    await until(() => opened() === 1, 'after a search, the link opens Local scoring');
    panel.dispose();
});

test('a cited origin outside the current WindowScope is refused before invoking I2', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    await panel.open('settlement date');
    const result = panel.snapshot().results[0];
    const previous = f.host.windowScope.retryScope();
    f.host.windowScope.retryScope = () => ({ ...previous, window_scope_selection: {
        ...previous.window_scope_selection, project_ids: ['prj_' + '0b'.repeat(16)],
    } });
    // The results of the earlier folders left the page, so the refusal names the passage.
    await panel.contextResult(result.id, true);
    assert.deepEqual(panel.snapshot().results, []);
    assert.match(panel.snapshot().notices?.join() ?? '', /^Not added to context: src\/probe\.rs, line 1\. The folders of this window changed\.$/);
    assert.equal(f.invocations.length, 1);
    assert.deepEqual(panel.snapshot().composer.items, []);
    panel.dispose();
});

test('closing Workbench during source verification does not navigate the editor', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const invoke = f.session.invoke;
    let release: (() => void) | undefined;
    f.session.invoke = async (argv, options) => {
        if (argv[2] === 'airk_read_file') await new Promise<void>(resolve => { release = resolve; });
        return invoke(argv, options);
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    await panel.open('settlement date');
    const pending = panel.openResult(panel.snapshot().results[0].id);
    await until(() => !!release, 'source verification did not start');
    f.disposePanel();
    release!();
    await assert.rejects(pending, /newer search replaced/);
    assert.equal(f.posted.some(value => value?.opened || value?.command === 'vscode.open'), false);
    panel.dispose();
});

test('superseding and disposing searches abort admitted helper reads', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    let calls = 0;
    const aborted: AbortSignal[] = [];
    f.session.invoke = async (argv: string[], options: { signal?: AbortSignal } = {}) => {
        calls++;
        if (calls === 1 || calls === 3) {
            await new Promise((resolve, reject) => {
                options.signal?.addEventListener('abort', () => { aborted.push(options.signal!); reject(new Error('aborted')); }, { once: true });
            });
        }
        return { exitCode: 0, class: 'success', stdout: JSON.stringify({ content: [{ type: 'text', text: JSON.stringify(combinedPayload()) }] }), stderr: '' };
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    const first = panel.search('first'); await new Promise(resolve => setImmediate(resolve));
    await panel.search('second'); await Promise.allSettled([first]);
    assert.equal(aborted.length, 1, 'the superseded read was aborted');
    assert.deepEqual(searchedMarks(f.posted), [true], 'only the search that answered counts');
    const pending = panel.search('third'); await new Promise(resolve => setImmediate(resolve));
    panel.dispose(); await Promise.allSettled([pending]);
    assert.equal(aborted.length, 2, 'dispose aborts the admitted read');
    assert.deepEqual(searchedMarks(f.posted), [true]);
});

test('a search that no index could answer leaves the Setup step open, and one that found nothing completes it', async () => {
    for (const [coverage, marks] of [['unavailable', []], ['complete', [true]]] as const) {
        const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
        const payload = combinedPayload();
        for (const member of payload.agent_evidence.members) Object.assign(member, { coverage, reasons: [], locations: [] });
        f.session.invoke = async () => ({ exitCode: 0, class: 'success', stderr: '',
            stdout: JSON.stringify({ content: [{ type: 'text', text: JSON.stringify(payload) }] }) });
        const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
        try {
            await panel.open('settlement date');
            assert.equal(panel.snapshot().error, undefined);
            assert.deepEqual(panel.snapshot().results, []);
            assert.deepEqual(searchedMarks(f.posted), marks);
        } finally { panel.dispose(); }
    }
});

test('combined 1A partial and missing coverage remains visible from the fixture', () => {
    const loader = Module as unknown as { _load: (name: string, ...args: any[]) => any };
    const original = loader._load; loader._load = function (name: string, ...args: any[]) { return name === 'vscode' ? {} : original.call(this, name, ...args); };
    let model: typeof import('../workbench/model'); try { model = require('../workbench/model'); } finally { loader._load = original; }
    const unavailable = wire.cases[2], expected = unavailable.expected.agent_evidence;
    const payload = { ...unavailable.expected, publication_vector: { members: unavailable.expected.publications }, agent_evidence: expected, members: unavailable.input.native_member_results.map((result: unknown) => ({ result })), request: { query: 'settlement date' } };
    const state = model.projectSearch(payload, roots.concat([{ id: expected.members[2].index_id, name: 'Missing member', root: '/workspace/payments' }]), [{ root: '/workspace/payments', name: 'payments' }]);
    assert.equal(state.partial, true); assert.deepEqual(state.coverage.map(row => row.coverage), ['complete', 'complete', 'unavailable']); assert.equal(state.missing[0].name, 'payments');
    const incomplete = model.projectSearch({ ...combinedPayload(), agent_evidence: { ...fixture.expected.agent_evidence, continuation: { state: 'unavailable', reason: 'incomplete_member_coverage' } } }, roots, []);
    assert.equal(incomplete.partial, true, 'non-complete continuation is partial even when member coverage is complete');
});

function frozenPreview(caseIndex = 0, itemId = panelId(88), draft?: any) {
    const vector = packets.cases[caseIndex], expected = vector.expected;
    const request = {
        schema: 'airk.workbench.turn-request/1', packet_id: panelId(90),
        read_scope_id: draft?.scope.selection.scope_identity ?? panelHash('51'), destination: draft?.client?.destination ?? 'Verified fixture route',
        prompt: draft?.prompt ?? vector.prompt ?? 'fixture prompt', history: draft ? draft.history.filter((item: any) => item.kept).map(({ role, text }: any) => ({ role, text })) : expected.history ?? [], skill: draft?.skill ?? expected.skill ?? null,
        context_enabled: vector.context_enabled !== false, attachment_budget_bytes: expected.budget ?? 4096,
        attachment_utf8: expected.attachment ?? '', packet_sha256: expected.sha256,
    };
    return expected.reason ? { schema: 'airk.workbench.turn-result/1', outcome: {
        status: 'blocked', reason: expected.reason, pin_ids: (expected.pin_ids ?? []).map(panelId), required_bytes: expected.required_bytes,
        attachment_budget_bytes: expected.budget, omissions: (expected.omissions ?? []).map((row: any) => ({ item_id: panelId(itemId + row.id), reason: row.reason, secret_rule: row.rule })),
    } } : { schema: 'airk.workbench.turn-result/1',
        preview_binding: draft && { scope: draft.scope, publication_vector: {
            authority: panelHash('71'), observed_from_unix_ms: 10, observed_to_unix_ms: 20,
            members: draft.scope.index_ids.map((index_id: string) => ({ index_id, publication: null })),
        } },
        outcome: { status: 'ready', request,
        receipt: { packet_id: request.packet_id, draft_revision: panelId(89), destination: request.destination, packet_sha256: request.packet_sha256,
            attachment_bytes: new TextEncoder().encode(request.attachment_utf8).length, attachment_budget_bytes: request.attachment_budget_bytes,
            context_enabled: request.context_enabled, included_item_ids: (expected.included ?? []).map(panelId), omissions: (expected.omissions ?? []).map((row: any) => ({ item_id: panelId(row.id), reason: row.reason, secret_rule: row.rule })) } } };
}
const panelId = (value: number | string) => typeof value === 'string' ? value : Number(value).toString(16).padStart(32, '0');
const panelHash = (value: string) => value.repeat(64 / value.length);

test('preview names both bound projects and discards names read after the scope changes', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const { WindowScope } = require('../airkctl/features/windowScope') as typeof import('../airkctl/features/windowScope');
    const other = 'prj_' + '0c'.repeat(16), namespace = 'ab'.repeat(16);
    const projectIds = [originProject, other], at = { namespace, revision: 1 };
    const observed = { ...selectedScope, project_ids: projectIds, member_availability: 'report' as const,
        selection: { ...selectedScope.selection, owner: 'window' as const } };
    const bound = { ...observed, project_ids: [other, originProject] };
    const membership = (i: number) => ({ kind: 'membership', value: {
        project_id: projectIds[i], index_id: indexIds[i], revision: 1,
        scope: [{ source_root_id: 'src_' + '8f'.repeat(16), kind: 'subtree', path: '' }],
    } });
    const projects = projectIds.map((id, i) => ({ kind: 'project', value: {
        id, name: ['Payments', 'Checkout'][i], definition_revision: 1, scope_revision: 1, defaults_revision: 1, default_indexes: [],
    } }));
    const folders = indexIds.map((id: string, i: number) => ({ kind: 'index', value: {
        id, name: ['Exporter', 'Importer'][i], tombstone: false, source_revision: 1, definition_revision: 1, backing: { root: roots[i].root },
    } }));
    let enter!: () => void, continueRead!: () => void;
    const entered = new Promise<void>(resolve => { enter = resolve; });
    const release = new Promise<void>(resolve => { continueRead = resolve; });
    let pause = false;
    const scope = new WindowScope({
        async control(method: any) {
            if (method.catalog_detail) {
                const { kind, id } = method.catalog_detail.entity;
                assert.equal(method.catalog_detail.expected_catalog_revision, 1);
                if (id === indexIds[1]) return { status: 'failure', code: 'catalog_unavailable' };
                if (pause && id === other) { enter(); await release; }
                const item = (kind === 'project' ? projects : folders).find((row: any) => row.value.id === id);
                return { status: 'catalog_detail', detail: { ...at, item } };
            }
            const { kind, project_id } = method.catalog_page.request;
            const items = kind === 'indexes' ? folders : kind === 'projects' ? projects
                : projectIds.map((_, i) => membership(i)).filter(row => !project_id || row.value.project_id === project_id);
            return { status: 'catalog_page', page: { ...at, items, continuation: null } };
        },
        async scopeSelect() { return { status: 'scope', scope_identity: observed.selection.scope_identity, catalog_revision: 1, expires_at_ms: 99 }; },
        async scopeRelease() { return { status: 'scope_released' }; },
    }, () => ['session/2', 'tools/1', 'window-scope/1'], { get: () => undefined, update: async () => {} },
    () => ({ command: '/fixture/airk', installDir: '/fixture', root: '/workspace' }));
    await scope.readSearchScope();
    await scope.applyManagementSelection({ project_ids: projectIds, index_ids: indexIds }, at);
    scope.observeSelectedScope(observed);
    let lookedUp: Promise<Awaited<ReturnType<typeof scope.previewScopeNames>>> | undefined;
    const readNames = scope.previewScopeNames.bind(scope);
    scope.previewScopeNames = value => (lookedUp = readNames(value));
    const client = { id: 'claude', executable: '/fixture/claude', version: 'fixture', destination: 'fixture',
        workingDirectory: '/workspace', capabilitiesVerified: true, editModes: ['automatic'] };
    const host = { ...f.host, windowScope: scope };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host, output: { appendLine() {} },
        native: { clients: async () => [client], prepare: async (draft: any) => frozenPreview(0, panelId(88), { ...draft, scope: bound }) } });
    try {
        await panel.open();
        f.send({ type: 'composer.clients' });
        await until(() => panel.snapshot().composer.checked, 'agents did not load');
        f.send({ type: 'composer.prompt', text: 'Discuss the evidence.' });
        f.send({ type: 'composer.preview' });
        await until(() => !!panel.snapshot().composer.preview?.request, 'preview did not settle');
        assert.deepEqual(panel.snapshot().composer.preview?.scopeNames, {
            projects: [{ id: other, name: 'Checkout', members: [indexIds[1]] },
                { id: originProject, name: 'Payments', members: [indexIds[0]] }],
            folders: [{ id: indexIds[0], name: 'Exporter' }, { id: indexIds[1], name: undefined }],
        });
        pause = true;
        f.send({ type: 'composer.preview' });
        await entered;
        scope.lost();
        continueRead();
        assert.equal(await lookedUp, undefined, 'a lost scope must not return late names');
        assert.equal(panel.snapshot().composer.preview, undefined);
    } finally { continueRead(); panel.dispose(); }
});

test('composer preview and Send use only native frozen bytes; non-Send actions start zero agents', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const client = { id: 'claude', label: 'Claude Code', version: 'fixture-1', executable: 'C:/fixture/fake-claude.exe', workingDirectory: '/workspace',
        destination: 'fixture-provider', billingMode: 'subscription', editModes: ['automatic', 'ask_before_editing', 'read_only'], supportsResume: true, capabilitiesVerified: true, permissionRelay: true };
    let starts = 0, statusChecks = 0, prepared: any;
    const native = { clients: async () => { statusChecks++; return [client]; }, prepare: async (draft: any) => { prepared = structuredClone(draft); return frozenPreview(0, panelId(88), draft); },
        send: async (preview: any) => { starts++; return { receipt: { adapter_id: 'claude', adapter_version: 'fixture-1', allow_subagents: false, child_limit: 0, click_id: panelId(91),
            conversation_id: panelId(92), destination: client.destination, effective_edit_mode: 'automatic', executable: client.executable, history: { kind: 'fresh' },
            intended_write_folder: '/workspace', owner_id: panelId(93), packet_id: preview.request.packet_id, packet_sha256: preview.request.packet_sha256, process_owner_id: panelId(94),
            read_scope_id: preview.request.read_scope_id, turn_kind: 'work' }, phase: 'terminal', stop_status: 'stopped', terminal_kind: 'completed', uncertain_reason: null, vendor_session_id: 'fixture', vendor_turn_id: 'turn' }; },
        stop: async (turn: any) => turn };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
    await panel.open('settlement date');
    f.send({ type: 'composer.prompt', text: 'Discuss the evidence.' });
    f.send({ type: 'composer.ask', enabled: false });
    f.send({ type: 'composer.propose' });
    f.send({ type: 'composer.useDraft' });
    f.send({ type: 'composer.context', enabled: true });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(starts, 0, 'composer, client, propose, use and mode actions start no agent');
    assert.equal(statusChecks, 0, 'opening and editing the panel do not check sign-in');
    f.send({ type: 'composer.clients' }); await until(() => panel.snapshot().composer.clients.length > 0, 'client picker did not settle'); f.send({ type: 'composer.preview' }); await new Promise(resolve => setImmediate(resolve));
    const preview = panel.snapshot().composer.preview!;
    assert.equal(preview.request?.attachment_utf8, packets.cases[0].expected.attachment);
    assert.equal(new TextEncoder().encode(preview.request!.attachment_utf8).length, (preview.receipt as any).attachment_bytes);
    assert.equal(prepared.prompt.length > 0, true); assert.equal(starts, 0, 'native preparation is not agent Send');
    f.send({ type: 'composer.send' }); await new Promise(resolve => setImmediate(resolve));
    assert.equal(starts, 1, `only Send starts the fake client once: ${panel.snapshot().error ?? panel.snapshot().composer.previewError}`);
    assert.equal(panel.snapshot().composer.turn?.terminal_kind, 'completed');
    assert.equal(statusChecks, 1, 'Preview and Send reuse the explicit picker observation');
    panel.dispose();
});

test('feedback uses the native form, blocks redactions and posts one reviewed owner preview', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    let redacted = true, prepares = 0, submits = 0, discards = 0;
    const form = {
        destination: 'github.com/iokaio/airk-feedback',
        notice: 'Everything you send will be publicly visible on GitHub.',
        title_limit: 120, field_limit: 4096, body_limit: 16384,
        kinds: [{ kind: 'feedback', title: 'Feedback', fields: [
            { label: 'AIRK area', required: true }, { label: 'What worked or caused friction', required: true },
            { label: 'Why', required: true }, { label: 'Suggested improvement', required: false },
        ] }],
    };
    const native = {
        clients: async () => [], prepare: async () => { throw new Error('not a turn'); },
        send: async () => { throw new Error('not a turn'); }, stop: async (turn: any) => turn,
        feedbackForm: async () => form,
        feedbackPrepare: async (draft: any) => {
            prepares++;
            return { review_id: panelId(70 + prepares), kind: draft.kind, destination: form.destination, notice: form.notice,
                title: draft.title, body: `Report type: Feedback\n\n## AIRK area\n\n${draft.fields[0]}\n`,
                title_bytes: Buffer.byteLength(draft.title, 'utf8'), body_bytes: 40, review_sha256: panelHash('1' + prepares),
                redactions: redacted ? [{ field: 'AIRK area', rule: 'credential_key' }] : [],
                tracker_url: 'https://github.com/iokaio/airk-feedback/issues/new', prefill_url: null };
        },
        feedbackSubmit: async (reviewId: string) => {
            submits++; assert.equal(reviewId, panelId(72));
            return { status: 'posted', message: 'The public issue was posted.', issue_url: 'https://github.com/iokaio/airk-feedback/issues/123' };
        },
        feedbackDiscard: async () => { discards++; },
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
    await panel.openFeedback();
    assert.equal(panel.snapshot().feedback.form?.destination, form.destination);
    const draft = { type: 'feedback.prepare', kind: 'feedback', title: 'Public example', fields: ['Workbench', 'A friction', 'Why it matters', ''], includeDiagnostics: false };
    f.send(draft); await until(() => !!panel.snapshot().feedback.review, 'secret review did not settle');
    assert.equal(panel.snapshot().feedback.review?.redactions.length, 1);
    f.send({ type: 'feedback.submit', reviewId: panel.snapshot().feedback.review!.review_id });
    await until(() => !!panel.snapshot().feedback.error, 'secret Submit was not blocked');
    assert.equal(submits, 0, 'a secret finding never calls the native posting path');
    redacted = false;
    f.send(draft); await until(() => !!panel.snapshot().feedback.review && !panel.snapshot().feedback.review!.redactions.length, 'safe review did not settle');
    f.send({ type: 'feedback.submit', reviewId: panel.snapshot().feedback.review!.review_id });
    await until(() => !!panel.snapshot().feedback.result, 'safe submission did not settle');
    assert.equal(submits, 1); assert.equal(panel.snapshot().feedback.result?.status, 'posted');
    f.send({ type: 'feedback.submit', reviewId: panel.snapshot().feedback.review!.review_id });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(submits, 1, 'the reviewed Submit is consumed once');
    f.send({ type: 'feedback.close' }); await until(() => discards === 1, 'form close did not discard the native review');
    panel.dispose();
});

const duplicateForm = {
    destination: 'github.com/iokaio/airk-feedback', notice: 'public notice', title_limit: 120,
    field_limit: 4096, body_limit: 16384, kinds: [{ kind: 'feedback', title: 'Feedback', fields: [
        { label: 'Area', required: true }, { label: 'Friction', required: true }, { label: 'Why', required: true },
        { label: 'Suggestion', required: false },
    ] }],
};
const duplicateReview = {
    kind: 'feedback', destination: duplicateForm.destination, notice: duplicateForm.notice,
    title: 'Public title', body: 'Exact public body', title_bytes: 12, body_bytes: 17, review_sha256: panelHash('a1'),
    redactions: [], tracker_url: 'https://github.com/iokaio/airk-feedback/issues/new', prefill_url: null,
};
const duplicateDraft = { type: 'feedback.prepare', kind: 'feedback', title: duplicateReview.title,
    fields: ['Workbench', 'Friction', 'Why', ''], includeDiagnostics: false };
const duplicateRefusal = () => new WorkbenchOwnerError('feedback_duplicate_risk_unconfirmed', 'An earlier Submit may have posted.', false);

test('duplicate-risk confirmation is single-use and bound to the warned review, even across identical previews', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const calls: Array<{ reviewId: string; digest?: string }> = [];
    let preparations = 0;
    const native = { clients: async () => [], prepare: async () => { throw new Error('not a turn'); },
        send: async () => { throw new Error('not a turn'); }, stop: async (turn: any) => turn,
        feedbackForm: async () => duplicateForm,
        feedbackPrepare: async () => ({ ...duplicateReview, review_id: panelId(70 + ++preparations) }),
        feedbackSubmit: async (reviewId: string, digest?: string) => {
            calls.push({ reviewId, digest });
            if (!digest) throw duplicateRefusal();
            return { status: 'posted', message: 'posted', issue_url: 'https://github.com/iokaio/airk-feedback/issues/1' };
        },
        feedbackDiscard: async () => {} };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
    const prepare = async (reviewId: string) => {
        f.send(duplicateDraft);
        await until(() => panel.snapshot().feedback.review?.review_id === reviewId, 'review did not settle');
    };
    const confirm = (reviewId: string, digest = duplicateReview.review_sha256) => f.send({ type: 'feedback.confirmUncertain', reviewId, digest });
    const submit = (reviewId: string) => f.send({ type: 'feedback.submit', reviewId });

    await panel.openFeedback();
    const first = panelId(71), second = panelId(72);
    await prepare(first);
    confirm(first);
    assert.equal(panel.snapshot().feedback.confirmedDuplicateDigest, undefined);
    submit(first);
    await until(() => panel.snapshot().feedback.duplicateWarningReviewId === first, 'native refusal did not show the warning');
    confirm(first);
    assert.equal(panel.snapshot().feedback.confirmedDuplicateDigest, duplicateReview.review_sha256);

    await prepare(second);
    assert.equal(panel.snapshot().feedback.confirmedDuplicateDigest, undefined);
    submit(second);
    await until(() => panel.snapshot().feedback.duplicateWarningReviewId === second, 'new review did not show its own warning');
    confirm(first);
    confirm(second, '0'.repeat(64));
    submit(second);
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(calls, [{ reviewId: first, digest: undefined }, { reviewId: second, digest: undefined }]);

    confirm(second);
    submit(second);
    await until(() => panel.snapshot().feedback.result?.status === 'posted', 'explicit duplicate-risk attempt did not settle');
    assert.equal(panel.snapshot().feedback.confirmedDuplicateDigest, undefined);
    confirm(second);
    submit(second);
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(calls.at(-1), { reviewId: second, digest: duplicateReview.review_sha256 });
    assert.equal(calls.length, 3);
    panel.dispose();
});

test('Preview and Send stay paused through feedback Close while Stop reaches the running turn', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const client = { id: 'claude', label: 'Claude', version: 'fixture-1', executable: '/fixture/claude',
        workingDirectory: '/workspace', destination: 'Verified fixture route', billingMode: 'unknown',
        editModes: ['automatic'], supportsResume: false, capabilitiesVerified: true, permissionRelay: false };
    const reviewId = panelId(71);
    let started!: () => void, finish!: () => void;
    const startedPosting = new Promise<void>(resolve => { started = resolve; });
    const finishPosting = new Promise<void>(resolve => { finish = resolve; });
    const requests: string[] = [];
    const native = {
        clients: async () => [client],
        prepare: async (draft: any) => { requests.push('preview'); return frozenPreview(0, panelId(88), draft); },
        send: async (preview: any) => {
            requests.push('send');
            return { receipt: { adapter_id: client.id, adapter_version: client.version, allow_subagents: false, child_limit: 0,
                click_id: panelId(91), conversation_id: panelId(92), destination: client.destination, effective_edit_mode: 'automatic',
                executable: client.executable, history: { kind: 'fresh' }, intended_write_folder: client.workingDirectory,
                owner_id: panelId(93), packet_id: preview.request.packet_id, packet_sha256: preview.request.packet_sha256,
                process_owner_id: panelId(94), read_scope_id: preview.request.read_scope_id, turn_kind: 'work' },
                phase: 'streaming', stop_status: 'running', terminal_kind: null, uncertain_reason: null, vendor_session_id: null, vendor_turn_id: null };
        },
        stop: async (turn: any) => {
            requests.push('stop');
            assert.equal(turn.receipt.click_id, panelId(91));
            return { ...turn, phase: 'terminal', stop_status: 'stopped', terminal_kind: 'cancelled' };
        },
        feedbackForm: async () => duplicateForm,
        feedbackPrepare: async () => ({ ...duplicateReview, review_id: reviewId }),
        feedbackSubmit: async () => {
            started();
            await finishPosting;
            return { status: 'posted', message: 'posted', issue_url: 'https://github.com/iokaio/airk-feedback/issues/1' };
        },
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
    await panel.openFeedback();
    f.send({ type: 'composer.prompt', text: 'Keep this draft' });
    f.send({ type: 'composer.clients' });
    await until(() => panel.snapshot().composer.selectedClient === client.id, 'client picker did not settle');
    f.send({ type: 'composer.preview' });
    await until(() => !!panel.snapshot().composer.preview?.request, 'valid preview did not settle');
    f.send({ type: 'composer.send' });
    await until(() => panel.snapshot().composer.turn?.stop_status === 'running', 'turn did not start');
    f.send({ type: 'composer.preview' });
    await until(() => !!panel.snapshot().composer.preview?.request, 'new preview did not settle');
    const preview = panel.snapshot().composer.preview;
    f.send(duplicateDraft);
    await until(() => panel.snapshot().feedback.review?.review_id === reviewId, 'feedback review did not settle');
    f.send({ type: 'feedback.submit', reviewId });
    await startedPosting;

    const html = f.panels[0].webview.html;
    assert.match(html, /Feedback is still posting\. Preview and Send are available when it finishes\./);
    for (const closed of [false, true]) {
        if (closed) f.send({ type: 'feedback.close' });
        for (const action of ['preview', 'send']) f.send({ type: 'composer.' + action });
        const state = panel.snapshot();
        assert.equal(state.feedback.open, !closed);
        assert.equal(state.feedback.submitting, true);
        assert.deepEqual(state.composer.preview, preview);
        assert.deepEqual(requests, ['preview', 'send', 'preview']);
    }

    f.send({ type: 'composer.stop' });
    await until(() => panel.snapshot().composer.turn?.stop_status === 'stopped', 'Stop did not reach the running turn');
    assert.deepEqual(requests, ['preview', 'send', 'preview', 'stop']);
    assert.equal(panel.snapshot().feedback.submitting, true);
    finish();
    await until(() => !panel.snapshot().feedback.submitting, 'posting status did not clear');
    f.send({ type: 'composer.send' });
    await until(() => requests.at(-1) === 'send' && requests.length === 5, 'composer did not resume after posting');
    assert.equal(panel.snapshot().composer.prompt, 'Keep this draft');
    panel.dispose();
});

test('form Close and webview disposal during Submit discard UI authority and ignore the late receipt', async () => {
    for (const closeMode of ['form', 'webview'] as const) {
        const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
        let started!: () => void, finish!: () => void;
        const start = new Promise<void>(resolve => { started = resolve; });
        const completion = new Promise<void>(resolve => { finish = resolve; });
        let preparations = 0, submits = 0, discards = 0, closes = 0, dispatched = false;
        const native = { clients: async () => [], prepare: async () => { throw new Error('not a turn'); },
            send: async () => { throw new Error('not a turn'); }, stop: async (turn: any) => turn,
            feedbackForm: async () => duplicateForm,
            feedbackPrepare: async () => ({ ...duplicateReview, review_id: panelId(72 + ++preparations) }),
            feedbackDiscard: async () => { discards++; }, close: () => { closes++; },
            feedbackSubmit: async () => {
                submits++;
                if (dispatched) throw duplicateRefusal();
                dispatched = true;
                started();
                await completion;
                return { status: 'posted', message: 'posted', issue_url: 'https://github.com/iokaio/airk-feedback/issues/1' };
            } };
        const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
        await panel.openFeedback();
        f.send(duplicateDraft);
        await until(() => !!panel.snapshot().feedback.review, 'review did not settle');
        const first = panel.snapshot().feedback.review!.review_id;
        f.send({ type: 'feedback.submit', reviewId: first });
        await start;
        if (closeMode === 'form') f.send({ type: 'feedback.close' });
        else f.disposePanel();
        assert.equal(panel.snapshot().feedback.open, false);
        assert.equal(discards, 0, 'Close does not queue a Discard behind delivery');
        assert.equal(closes, closeMode === 'webview' ? 1 : 0);
        finish();
        await new Promise(resolve => setImmediate(resolve));
        assert.equal(panel.snapshot().feedback.result, undefined, 'a closed form cannot see the old receipt');

        await panel.openFeedback();
        f.send(duplicateDraft);
        await until(() => !!panel.snapshot().feedback.review, 'reopened review did not settle');
        const reviewId = panel.snapshot().feedback.review!.review_id;
        assert.notEqual(reviewId, first);
        f.send({ type: 'feedback.submit', reviewId });
        await until(() => panel.snapshot().feedback.duplicateWarningReviewId === reviewId, 'new review did not display native custody');
        assert.equal(submits, 2);
        assert.equal(panel.snapshot().feedback.confirmedDuplicateDigest, undefined);
        panel.dispose();
    }
});

test('removed evidence contributes zero bytes and an oversized explicit pin blocks Send', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    let starts = 0, draft: any;
    const native = { clients: async () => [{ id: 'claude', label: 'Claude', version: '1', executable: '/fixture/claude', workingDirectory: '/workspace', destination: 'fixture', billingMode: 'unknown',
        editModes: ['automatic'], supportsResume: false, capabilitiesVerified: true, permissionRelay: false }],
        prepare: async (value: any) => { draft = structuredClone(value); return frozenPreview(value.items.some((item: any) => item.pinned && !item.removed) ? 6 : 5, panelId(88), value); },
        send: async () => { starts++; throw new Error('must be blocked'); }, stop: async (turn: any) => turn };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
    await panel.open('settlement date'); const first = panel.snapshot().results[0];
    f.send({ type: 'context', id: first.id }); await until(() => panel.snapshot().composer.items.length === 1, 'context read did not complete');
    const read = f.invocations.find(argv => argv[2] === 'airk_read_file');
    assert.deepEqual(read?.slice(5), ['--output', 'json'], 'context reads keep the current WindowScope transport');
    const args = JSON.parse(read![read!.indexOf('--args') + 1]);
    assert.deepEqual(args.index_ids, [first.indexId]);
    assert.deepEqual(args.project_ids, first.origin.project_ids);
    assert.equal(args.origin_publication, first.origin.publication.token);
    f.send({ type: 'composer.item', id: first.id, action: 'remove' }); f.send({ type: 'composer.clients' }); await until(() => panel.snapshot().composer.clients.length > 0, 'client picker did not settle'); f.send({ type: 'composer.preview' }); await until(() => !!panel.snapshot().composer.preview || !!panel.snapshot().composer.previewError, 'removed preview did not complete');
    assert.equal(panel.snapshot().composer.previewError, undefined);
    assert.deepEqual(draft.items, [], 'a removed item stays with the draft and is not sent'); assert.equal(panel.snapshot().composer.preview?.request?.attachment_utf8, ''); assert.equal(starts, 0);
    f.send({ type: 'composer.item', id: first.id, action: 'restore' }); f.send({ type: 'composer.item', id: first.id, action: 'pin' }); f.send({ type: 'composer.preview' });
    await until(() => !!panel.snapshot().composer.preview?.blocked, 'oversized pin preview did not complete');
    assert.equal(panel.snapshot().composer.preview?.blocked?.reason, 'oversized_pins');
    f.send({ type: 'composer.send' }); await until(() => !!panel.snapshot().composer.problem, 'blocked Send did not report refusal');
    assert.match(panel.snapshot().composer.problem ?? '', /This preview is blocked/);
    assert.equal(starts, 0);
    panel.dispose();
});


test('completed, refused, crossed and failed Sends consume the preview before native dispatch', async () => {
    for (const mode of ['completed', 'refused', 'crossed', 'failed'] as const) {
        const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
        const client = { id: 'claude', label: 'Claude', version: '1', executable: '/fixture/claude', workingDirectory: '/workspace', destination: 'fixture', billingMode: 'unknown',
            editModes: ['automatic'], supportsResume: false, capabilitiesVerified: true, permissionRelay: false };
        let sends = 0;
        const native = { clients: async () => [client], prepare: async (draft: any) => frozenPreview(0, panelId(88), draft), send: async (preview: any) => {
            sends++;
            if (mode === 'refused') throw new Error('workbench_send_refused');
            if (mode === 'failed') throw new Error('native Send failed');
            const received = mode === 'crossed' ? 'f'.repeat(32) : preview.request.packet_id;
            return { receipt: { adapter_id: client.id, adapter_version: client.version, allow_subagents: false, child_limit: 0, click_id: panelId(91),
                conversation_id: panelId(92), destination: client.destination, effective_edit_mode: 'automatic', executable: client.executable, history: { kind: 'fresh' },
                intended_write_folder: client.workingDirectory, owner_id: panelId(93), packet_id: received, packet_sha256: preview.request.packet_sha256,
                process_owner_id: panelId(94), read_scope_id: preview.request.read_scope_id, turn_kind: 'work' }, phase: 'admitted', stop_status: 'not_started',
                terminal_kind: null, uncertain_reason: null, vendor_session_id: null, vendor_turn_id: null };
        }, stop: async (turn: any) => turn };
        const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
        await panel.open('settlement date'); f.send({ type: 'composer.clients' }); await until(() => panel.snapshot().composer.clients.length > 0, 'client picker did not settle'); f.send({ type: 'composer.preview' }); await until(() => !!panel.snapshot().composer.preview?.request, 'preview did not settle');
        await panel.sendTurn();
        assert.equal(sends, 1); assert.equal(panel.snapshot().composer.preview, undefined, `${mode} preview is consumed`);
        assert.equal(panel.snapshot().composer.consumedPacketId, panelId(90)); assert.ok(panel.snapshot().composer.submission);
        // A running turn refuses a second Send before it looks at the preview.
        await assert.rejects(panel.sendTurn(), mode === 'completed' ? /still running/ : /Preview this turn before you send it|already sent/);
        assert.equal(sends, 1, `${mode} Send cannot replay without a fresh preview`);
        panel.dispose();
    }
});

test('panel disposal closes its owner without consuming or launching anything else', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub); let closes = 0;
    const native = { clients: async () => [], prepare: async () => ({ outcome: { status: 'blocked' } }),
        send: async () => { throw new Error('not reached'); }, stop: async (turn: any) => turn, close: () => { closes++; } };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
    await panel.open(); assert.equal(closes, 0); panel.dispose(); assert.equal(closes, 1);
});

test('Preview and Send refuse a window without a local workspace folder', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native: {
        clients: async () => [], prepare: async () => { throw new Error('not reached'); }, send: async () => { throw new Error('not reached'); }, stop: async (turn: any) => turn,
    } });
    await panel.open(); f.stub.workspace.workspaceFolders = [];
    f.send({ type: 'composer.preview' }); await until(() => !!panel.snapshot().composer.previewError, 'missing-workspace Preview did not settle');
    assert.match(panel.snapshot().composer.previewError ?? '', /Open a folder in VS Code before/);
    await assert.rejects(panel.sendTurn(), /Open a folder in VS Code before/);
    panel.dispose();
});

test('same-length packet mismatch and Ask without relay are refused before Send', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const client = { id: 'claude', label: 'Claude', version: '1', executable: '/fixture/claude', workingDirectory: '/workspace', destination: 'fixture', billingMode: 'unknown',
        editModes: ['automatic'], supportsResume: false, capabilitiesVerified: true, permissionRelay: false };
    let starts = 0, mismatch = false;
    const native = { clients: async () => [client], prepare: async (draft: any) => {
        const frozen = frozenPreview(0, panelId(88), draft) as any;
        if (mismatch) {
            const bytes = Buffer.from(frozen.outcome.request.attachment_utf8);
            if (bytes.length) bytes[bytes.length - 1] ^= 1;
            frozen.outcome.request.attachment_utf8 = bytes.toString('utf8');
        }
        return frozen;
    }, send: async () => { starts++; throw new Error('unexpected'); }, stop: async (turn: any) => turn };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
    await panel.open('settlement date'); await new Promise(resolve => setImmediate(resolve));
    f.send({ type: 'composer.prompt', text: 'Preview this evidence.' }); f.send({ type: 'composer.clients' }); await until(() => panel.snapshot().composer.clients.length > 0, 'client picker did not settle'); f.send({ type: 'composer.preview' }); await new Promise(resolve => setImmediate(resolve));
    mismatch = true; f.send({ type: 'composer.preview' }); await until(() => !!panel.snapshot().composer.preview?.request, 'mismatched preview did not settle');
    f.send({ type: 'composer.send' }); await new Promise(resolve => setImmediate(resolve));
    assert.match(panel.snapshot().composer.problem ?? '', /differs from what you reviewed/); assert.equal(starts, 0);
    mismatch = false; f.send({ type: 'composer.preview' }); await new Promise(resolve => setImmediate(resolve));
    f.send({ type: 'composer.ask', enabled: true }); f.send({ type: 'composer.preview' }); await new Promise(resolve => setImmediate(resolve));
    f.send({ type: 'composer.send' }); await new Promise(resolve => setImmediate(resolve));
    assert.match(panel.snapshot().composer.problem ?? '', /Ask before editing|automatic edit mode/); assert.equal(starts, 0);
    panel.dispose();
});

test('Ask before editing requires an actual ask-mode admission receipt', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const client = { id: 'claude', label: 'Claude', version: '1', executable: '/fixture/claude', workingDirectory: '/workspace', destination: 'fixture', billingMode: 'unknown',
        editModes: ['automatic', 'ask_before_editing'], supportsResume: false, capabilitiesVerified: true, permissionRelay: true };
    let starts = 0;
    const native = { clients: async () => [client], prepare: async (draft: any) => frozenPreview(0, panelId(88), draft),
        send: async (preview: any) => { starts++; return { receipt: { adapter_id: client.id, adapter_version: client.version, allow_subagents: false, child_limit: 0, click_id: panelId(91),
            conversation_id: panelId(92), destination: client.destination, effective_edit_mode: 'automatic', executable: client.executable, history: { kind: 'fresh' },
            intended_write_folder: client.workingDirectory, owner_id: panelId(93), packet_id: preview.request.packet_id, packet_sha256: preview.request.packet_sha256,
            process_owner_id: panelId(94), read_scope_id: preview.request.read_scope_id, turn_kind: 'work' }, phase: 'admitted', stop_status: 'not_started',
            terminal_kind: null, uncertain_reason: null, vendor_session_id: null, vendor_turn_id: null }; }, stop: async (turn: any) => turn };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
    await panel.open('settlement date'); f.send({ type: 'composer.ask', enabled: true }); f.send({ type: 'composer.prompt', text: 'Ask permission.' });
    f.send({ type: 'composer.clients' }); await until(() => panel.snapshot().composer.clients.length > 0, 'client picker did not settle'); f.send({ type: 'composer.preview' }); await until(() => !!panel.snapshot().composer.preview?.request, 'Ask preview did not settle');
    f.send({ type: 'composer.send' }); await until(() => !!panel.snapshot().composer.previewError, 'Ask admission mismatch was not refused');
    assert.match(panel.snapshot().composer.previewError ?? '', /effective edit mode|confirmed another message/);
    assert.equal(starts, 1, 'the fake adapter was invoked, but its unrelated automatic receipt is refused');
    assert.equal(panel.snapshot().composer.submission?.preview.request?.packet_id, panelId(90), 'crossed attempt remains available for reconciliation/Stop');
    panel.dispose();
});

test('two Send callbacks cannot both cross the same-preview handoff', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const client = { id: 'claude', label: 'Claude', version: '1', executable: '/fixture/claude', workingDirectory: '/workspace', destination: 'fixture', billingMode: 'unknown',
        editModes: ['automatic'], supportsResume: false, capabilitiesVerified: true, permissionRelay: false };
    let starts = 0, release: (() => void) | undefined;
    const native = { clients: async () => [client], prepare: async (draft: any) => frozenPreview(0, panelId(88), draft),
        send: async (preview: any) => {
            starts++; await new Promise<void>(resolve => { release = resolve; });
            return { receipt: { adapter_id: client.id, adapter_version: client.version, allow_subagents: false, child_limit: 0, click_id: panelId(91),
                conversation_id: panelId(92), destination: client.destination, effective_edit_mode: 'automatic', executable: client.executable, history: { kind: 'fresh' },
                intended_write_folder: client.workingDirectory, owner_id: panelId(93), packet_id: preview.request.packet_id, packet_sha256: preview.request.packet_sha256,
                process_owner_id: panelId(94), read_scope_id: preview.request.read_scope_id, turn_kind: 'work' }, phase: 'admitted', stop_status: 'not_started',
                terminal_kind: null, uncertain_reason: null, vendor_session_id: null, vendor_turn_id: null };
        }, stop: async (turn: any) => turn };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
    await panel.open('settlement date');
    f.send({ type: 'composer.clients' }); await until(() => panel.snapshot().composer.clients.length > 0, 'client picker did not settle'); f.send({ type: 'composer.preview' }); await until(() => !!panel.snapshot().composer.preview?.request, 'preview did not settle');
    const first = panel.sendTurn(); await until(() => starts === 1, 'first Send did not cross the port');
    // A second press while the first is on its way does nothing.
    await panel.sendTurn();
    assert.equal(starts, 1); release!(); await first;
    assert.equal(panel.snapshot().composer.turn?.receipt.packet_id, panel.snapshot().composer.submission?.preview.request?.packet_id);
    panel.dispose();
});

test('a late preview cannot restore stale bytes after draft, client or mode changes', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    let release: ((value: unknown) => void) | undefined;
    const clients = [{ id: 'a', label: 'Client A', version: '1', executable: '/fixture/a', workingDirectory: '/workspace', destination: 'fixture-a', billingMode: 'unknown',
        editModes: ['automatic', 'ask_before_editing'], supportsResume: false, capabilitiesVerified: true, permissionRelay: true },
        { id: 'b', label: 'Client B', version: '1', executable: '/fixture/b', workingDirectory: '/workspace', destination: 'fixture-b', billingMode: 'unknown',
        editModes: ['automatic'], supportsResume: false, capabilitiesVerified: true, permissionRelay: false }];
    const native = { clients: async () => clients, prepare: async (draft: any) => new Promise(resolve => { release = resolve; }),
        send: async () => { throw new Error('not reached'); }, stop: async (turn: any) => turn };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
    await panel.open('settlement date'); f.send({ type: 'composer.prompt', text: 'old draft' }); f.send({ type: 'composer.clients' }); await until(() => panel.snapshot().composer.clients.length > 0, 'client picker did not settle'); f.send({ type: 'composer.preview' });
    await until(() => !!release, 'preview was not started');
    f.send({ type: 'composer.prompt', text: 'new draft' });
    f.send({ type: 'composer.client', id: 'b' });
    f.send({ type: 'composer.ask', enabled: true });
    release!(frozenPreview(0));
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(panel.snapshot().composer.preview, undefined, 'the stale completion is ignored');
    assert.equal(panel.snapshot().composer.prompt, 'new draft');
    panel.dispose();
});

test('Use in draft and Propose Options expose no context-off or natively omitted paths', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const client = { id: 'claude', label: 'Claude', version: '1', executable: '/fixture/claude', workingDirectory: '/workspace', destination: 'fixture', billingMode: 'unknown',
        editModes: ['automatic'], supportsResume: false, capabilitiesVerified: true, permissionRelay: false };
    let omit = false;
    const native = { clients: async () => [client], prepare: async (draft: any) => {
        const value = frozenPreview(0, panelId(88), draft) as any;
        if (value.outcome.status === 'ready') value.outcome.receipt.included_item_ids = omit ? [] : draft.items.filter((item: any) => !item.removed).map((item: any) => item.nativeId);
        return value;
    }, send: async () => { throw new Error('not reached'); }, stop: async (turn: any) => turn };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} }, native });
    await panel.open('settlement date'); const result = panel.snapshot().results[0];
    f.send({ type: 'context', id: result.id }); await until(() => panel.snapshot().composer.items.length === 1, 'context read did not complete');
    f.send({ type: 'composer.context', enabled: false }); f.send({ type: 'composer.useDraft' });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(panel.snapshot().composer.prompt, '');
    assert.ok(!panel.snapshot().composer.items.some((item: { removed: boolean }) => !item.removed) || !panel.snapshot().composer.contextEnabled);
    assert.ok(!panel.snapshot().composer.prompt.includes(result.relative));
    f.send({ type: 'composer.context', enabled: true }); omit = true; f.send({ type: 'composer.clients' }); await until(() => panel.snapshot().composer.clients.length > 0, 'client picker did not settle'); f.send({ type: 'composer.preview' });
    await until(() => !!panel.snapshot().composer.preview?.request, 'native omission preview did not complete');
    f.send({ type: 'composer.useDraft' }); await new Promise(resolve => setImmediate(resolve));
    assert.equal(panel.snapshot().composer.prompt, '');
    assert.ok(!panel.snapshot().composer.prompt.includes(result.relative));
    f.send({ type: 'composer.propose' }); await new Promise(resolve => setImmediate(resolve));
    assert.equal(panel.snapshot().composer.prompt, '');
    panel.dispose();
});

test('loss of workspace trust refuses a cited read before native I/O', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine() {} } });
    await panel.open('settlement date');
    const result = panel.snapshot().results[0], calls = f.invocations.length;
    f.stub.workspace.isTrusted = false;
    await panel.contextResult(result.id, false);
    assert.deepEqual(panel.snapshot().results, []);
    assert.match(panel.snapshot().notices?.join() ?? '', /^Not added to context: src\/probe\.rs, line 1\. The folders of this window changed\.$/);
    assert.equal(f.invocations.length, calls);
    assert.deepEqual(panel.snapshot().context, []);
    panel.dispose();
});

test('a context read that ends after a new search adds its own passage and marks no new row', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    let release: (() => void) | undefined;
    f.session.invoke = async (argv: string[], options: { signal?: AbortSignal } = {}) => {
        f.invocations.push([...argv]);
        if (argv[2] === 'airk_read_file') {
            await new Promise<void>(resolve => { release = resolve; });
            return { exitCode: 0, class: 'success', stdout: JSON.stringify({ content: [{ type: 'text', text: JSON.stringify({ hits: [{ text: 'old excerpt' }] }) }] }), stderr: '' };
        }
        return { exitCode: 0, class: 'success', stdout: JSON.stringify({ content: [{ type: 'text', text: JSON.stringify(combinedPayload()) }] }), stderr: '' };
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} } });
    await panel.open('settlement date'); const first = panel.snapshot().results[0];
    const pending = panel.contextResult(first.id, false);
    await until(() => !!release, 'context read was not started');
    await panel.search('settlement date again');
    // The person asked for that passage; a new search does not take the request back.
    release!(); await pending;
    const items = panel.snapshot().composer.items;
    assert.equal(items.length, 1);
    assert.equal(items[0].origin.source_relative_path, first.relative);
    assert.equal(items[0].text, 'old excerpt');
    assert.deepEqual(Object.keys(panel.snapshot().rows ?? {}).filter(id => panel.snapshot().results.some((row: any) => row.id === id)), [],
        'no row of the new search shows the late passage as added by its own id');
    panel.dispose();
});

test('Records reports a framed scope refusal without waiting for notification dismissal', async () => {
    const f = vscodeFixture();
    const messages: string[] = [], refusals: string[] = [];
    const request = { view: 'project_list', project_id: originProject, classes: ['review_note'], limit: 32 };
    const error = { airkctl_error: 1, class: 'refused', code: 'scoped_read_unavailable', retryable: false,
        message: 'The selected project, index or service registration could not be admitted together.' };
    let scope: string | undefined = 'reviewed-set';
    let dismiss!: () => void;
    const notification = new Promise<void>(resolve => { dismiss = resolve; });
    f.stub.window.activeTextEditor.document.getText = () => assert.fail('Records must not consume an active editor request.');
    Object.assign(f.stub.window, {
        showErrorMessage: (message: string) => { messages.push(message); return notification; },
        showQuickPick: (options: { key?: string }[]) => {
            const kind = options.find(option => option.key === 'review_note');
            assert.ok(kind, 'a refusal must reach Records before the export picker');
            return Promise.resolve([kind]);
        },
    });
    Object.assign(f.host, { trusted: () => true });
    Object.assign(f.host.windowScope, {
        identity: () => scope,
        searchScopeSummary: () => ({ projectIds: [originProject] }),
        refused: (code: string) => { refusals.push(code); scope = undefined; },
    });
    const schema = JSON.parse(fs.readFileSync(path.resolve(__dirname,
        '../../../contracts-gen/workbench_reads.schema.json'), 'utf8'));
    const allowed = schema.$defs.ProjectWorkList;
    Object.assign(f.session, { invoke: async (argv: string[]) => {
        assert.deepEqual(argv, ['tools', 'call', 'read_work', '--args',
            JSON.stringify(request), '--output', 'json']);
        const sent = JSON.parse(argv[4]);
        assert.ok(Object.keys(sent).every(key => Object.hasOwn(allowed.properties, key)));
        assert.ok(allowed.required.every((key: string) => Object.hasOwn(sent, key)));
        return { exitCode: 1, class: 'refused', error, stdout: '', stderr: '' };
    } });
    const { api } = loadWithVscode(f.stub);
    const owner = api.registerWorkbenchVscode(f.context, f.host, { session: f.session }, { appendLine() {} });
    try {
        let settled = false;
        const pending = f.commands.get('airk.workbench2.exportRecords')!().then(() => { settled = true; });
        await new Promise(resolve => setImmediate(resolve));
        assert.equal(settled, true, 'the command waited for notification dismissal');
        await pending;
        assert.deepEqual(refusals, [error.code]);
        assert.equal(messages.length, 1);
        assert.doesNotMatch(messages[0], /scoped_read_unavailable/);
        assert.ok(!messages[0].includes(error.message));
        assert.match(messages[0], /unavailable for this folder.*review which folders/i);
    } finally {
        dismiss();
        owner.dispose();
    }
});

test('Records reports a transport failure without a native error line or a dismissal', async () => {
    const f = vscodeFixture();
    const messages: string[] = [];
    const transportMessage = 'The session connection closed.';
    let dismiss!: () => void;
    const notification = new Promise<void>(resolve => { dismiss = resolve; });
    f.stub.window.activeTextEditor.document.getText = () => assert.fail('Records must not consume an active editor request.');
    Object.assign(f.stub.window, {
        showErrorMessage: (message: string) => { messages.push(message); return notification; },
        showQuickPick: (options: { key?: string }[]) => {
            const kind = options.find(option => option.key === 'review_note');
            assert.ok(kind, 'a failed read cannot enter export');
            return Promise.resolve([kind]);
        },
    });
    Object.assign(f.host, { trusted: () => true });
    Object.assign(f.host.windowScope, { identity: () => 'reviewed-set', searchScopeSummary: () => ({ projectIds: [originProject] }) });
    Object.assign(f.session, { invoke: async () => { throw new Error(transportMessage); } });
    const { api } = loadWithVscode(f.stub);
    const owner = api.registerWorkbenchVscode(f.context, f.host, { session: f.session }, { appendLine() {} });
    try {
        let settled = false;
        const pending = f.commands.get('airk.workbench2.exportRecords')!().then(() => { settled = true; });
        await new Promise(resolve => setImmediate(resolve));
        assert.equal(settled, true, 'the command waited for notification dismissal');
        await pending;
        assert.equal(messages.length, 1);
        assert.match(messages[0], /couldn.t finish reading the selected records/i);
        assert.ok(!messages[0].includes(transportMessage));
    } finally {
        dismiss();
        owner.dispose();
    }
});

test('Records displays an in-band cursor refusal before entering export', async () => {
    const f = vscodeFixture();
    const messages: string[] = [];
    f.stub.window.activeTextEditor.document.getText = () => assert.fail('Records must not consume an active editor request.');
    Object.assign(f.stub.window, {
        showErrorMessage: (message: string) => { messages.push(message); },
        showQuickPick: (options: { key?: string }[]) => {
            const kind = options.find(option => option.key === 'review_note');
            assert.ok(kind, 'a cursor refusal cannot enter export');
            return Promise.resolve([kind]);
        },
    });
    Object.assign(f.host, { trusted: () => true });
    Object.assign(f.host.windowScope, { identity: () => 'reviewed-set', searchScopeSummary: () => ({ projectIds: [originProject] }) });
    const body = { schema: 'airk.workbench.read-work-list/2', result: { reason: 'cursor_expired' } };
    Object.assign(f.session, { invoke: async () => ({ exitCode: 1, class: 'refused', stderr: '',
        stdout: JSON.stringify({ isError: false, content: [{ type: 'text', text: JSON.stringify(body) }],
            structuredContent: body }) }) });
    const { api } = loadWithVscode(f.stub);
    const owner = api.registerWorkbenchVscode(f.context, f.host, { session: f.session }, { appendLine() {} });
    try {
        await f.commands.get('airk.workbench2.exportRecords')!();
        assert.equal(messages.length, 1);
        assert.match(messages[0], /saved position.*first page/i);
        assert.doesNotMatch(messages[0], /cursor_expired/);
    } finally {
        owner.dispose();
    }
});

test('Workbench opens its Help panel with an empty editor workspace', async () => {
    const f = vscodeFixture(), { api } = loadWithVscode(f.stub);
    f.stub.workspace.workspaceFolders.length = 0;
    const owner = api.registerWorkbenchVscode(f.context, f.host, f.session, { appendLine: () => {} });
    try {
        await f.commands.get('airk.workbench2.open')!();
        assert.match(f.panels[0].webview.html, /<div id="editorShell"><\/div>/);
        f.send({ type: 'help' });
        assert.ok(f.posted.some(message => message.command === 'airk.management2.help' && message.args.length === 0));
        assert.deepEqual(f.invocations, []);
    } finally {
        owner.dispose();
    }
});

test('switching from Claude Auto to Copilot Auto selects its stricter native Ask mode', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const fixturePath = path.resolve(__dirname, '../../../../fixtures/split/i2/workbench_lifecycle/agent_permissions.json');
    const rows = JSON.parse(fs.readFileSync(fixturePath, 'utf8')).cases as { query: { agent: string; draft?: string }; review: unknown }[];
    const clients = ['claude', 'copilot'].map(id => ({
        id, label: id, version: 'fixture', executable: '/fixture/' + id, workingDirectory: '/workspace',
        destination: 'fixture-' + id, billingMode: 'subscription', supportsResume: false,
        capabilitiesVerified: true, permissionRelay: true,
        editModes: id === 'claude' ? ['automatic', 'ask_before_editing'] : ['ask_before_editing'],
        permission: rows.find(row => row.query.agent === id && row.query.draft === 'automatic')!.review,
    }));
    const panel = new panelApi.WorkbenchSearchPanel(f.context, {
        session: f.session, host: f.host, output: { appendLine: () => {} }, native: { clients: async () => clients },
    });
    await panel.open('fixture');
    f.send({ type: 'composer.clients' });
    await until(() => panel.snapshot().composer.selectedClient === 'claude', 'Claude review did not arrive');
    assert.equal(panel.snapshot().composer.permission.effective, 'automatic');
    f.send({ type: 'composer.client', id: 'copilot' });
    await until(() => panel.snapshot().composer.selectedClient === 'copilot', 'Copilot selection did not arrive');
    assert.equal(panel.snapshot().composer.askBeforeEditing, true);
    assert.deepEqual(panel.snapshot().composer.permission, clients[1].permission);
    assert.equal(panel.snapshot().composer.preview, undefined);
    panel.dispose();
});

test('a composer webview cannot write the Full access acknowledgement without a current trusted modal', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const fixture = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../../../fixtures/split/i2/workbench_lifecycle/agent_permissions.json'), 'utf8'));
    const review = fixture.cases.find((row: any) => row.query.agent === 'claude' && !row.query.draft).review;
    const client = { id: 'claude', version: 'fixture', executable: '/fixture/claude', workingDirectory: '/workspace',
        destination: 'fixture', capabilitiesVerified: true, permissionRelay: true, editModes: ['full_access'], permission: review };
    let writes = 0, confirmations = 0, resolveConfirmation: ((value?: string) => void) | undefined;
    Object.assign(f.stub.workspace, { isTrusted: true });
    Object.assign(f.stub.window, { showWarningMessage: (warning: string, options: any) => {
        assert.match(warning, /edit files and run commands without asking/); assert.equal(options.modal, true);
        confirmations++; return new Promise<string | undefined>(resolve => { resolveConfirmation = resolve; });
    } });
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session: f.session, host: f.host, output: { appendLine: () => {} },
        native: { clients: async () => [client], permission: async () => review, updatePermission: async () => { writes++; return review; } } });
    await panel.open('fixture');
    f.panels[0].visible = true;
    f.send({ type: 'composer.clients' });
    await until(() => panel.snapshot().composer.selectedClient === 'claude', 'client unavailable');
    f.send({ type: 'composer.acknowledge' });
    await until(() => confirmations === 1, 'trusted confirmation missing');
    assert.equal(writes, 0);
    resolveConfirmation!();
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(writes, 0);
    f.send({ type: 'composer.acknowledge' });
    await until(() => confirmations === 2, 'second trusted confirmation missing');
    Object.assign(f.stub.workspace, { isTrusted: false });
    resolveConfirmation!('Acknowledge Full access');
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(writes, 0);
    panel.dispose();
});

test('editor Send refuses a prepared Full preview without human acknowledgement before native dispatch', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const source = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../../../fixtures/split/i2/workbench_lifecycle/agent_permissions.json'), 'utf8'));
    const review = source.cases.find((x: any) => x.query.agent === 'codex' && !x.query.draft).review;
    let launches = 0;
    const client = { id:'codex', version:'fixture', executable:'/fixture/codex', workingDirectory:'/workspace',
        destination:'fixture', billingMode:'subscription', supportsResume:false, capabilitiesVerified:true,
        permissionRelay:true, editModes:['full_access'], permission:review };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { session:f.session, host:f.host, output:{appendLine:()=>{}},
        native:{clients:async()=>[client], prepare:async (draft:any)=>frozenPreview(0, panelId(88), draft),
            send:async()=>{launches++; throw Error('unapproved vendor launch');}} });
    await panel.open('fixture'); f.send({type:'composer.prompt', text:'Fixture message'});
    f.send({type:'composer.clients'}); await until(()=>panel.snapshot().composer.selectedClient==='codex','client review missing');
    f.send({type:'composer.preview'}); await until(()=>!!panel.snapshot().composer.preview,'Full preview missing');
    f.send({type:'composer.send'});
    await until(()=>JSON.stringify(panel.snapshot()).includes('Acknowledge the Full access warning before you send.'),'ack refusal missing');
    assert.equal(launches,0); panel.dispose();
});

test('Workbench search under a stored workspace default binds scoring only to the request-time selection and otherwise keeps results unscored', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const workspace = path.resolve('/workspace');
    const openScope = { ...selectedScope, project_ids: [], selection: { ...selectedScope.selection, owner: 'agent' } };
    const stored = JSON.stringify({ folder: workspace, index_ids: [...indexIds], index_set_ids: [], applied_unix_ms: 1 });
    const scope = { workspace, workspaceDefault: stored };
    // Each member body observes its own index, read whole (a direct default).
    const memberBody = (index: string, native: any) => ({ structuredContent: { ...native.structuredContent, scope_observation: { selection: openScope.selection,
        members: [{ index_id: index, source_root_ids: ['src_' + '03'.repeat(16)], memberships: [] }] } } });
    let scoringScope: object = openScope.selection, confirmed = true, resolvedRevision = 1, catalogIndexes: string[] = [...indexIds];
    const log: unknown[] = [];
    Object.assign(f.host.windowScope, {
        readRoute: () => ({ state: 'workspace', ...scope }),
        retryScope: () => scope,
        searchScopeSummary: () => ({ active: false }),
        openIndexRoots: async () => roots,
        openDefaultSelection: async (value: string) => { log.push(['resolve', value]); return { revision: resolvedRevision, indexes: catalogIndexes, projects: [], via: {} }; },
        confirmWorkspaceDefault: async (captured: unknown) => { log.push(['confirm', captured]); return confirmed; },
    });
    f.session.invoke = async argv => {
        f.invocations.push([...argv]); log.push(['send']);
        const payload: any = combinedPayload();
        payload.selection = openScope;
        payload.members = payload.members.map((member: any) => ({ ...member, outcome: 'complete', result: memberBody(member.index_id, member.result) }));
        const meta = { 'airk.workbench.search-scoring/1': { state: 'ordinary', reason: 'timed_out', scope: scoringScope } };
        return { exitCode: 0, class: 'success', stderr: '', stdout: JSON.stringify({ _meta: meta, content: [{ type: 'text', text: JSON.stringify(payload) }] }) };
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { host: f.host, session: f.session, output: { appendLine() {} } });
    const unscored = (pattern: RegExp, label: string) => {
        assert.equal(panel.snapshot().error, undefined, label);
        assert.equal(panel.snapshot().codeScoring, undefined, label);
        assert.match(String(panel.snapshot().scoringWithheld), pattern, label);
    };
    try {
        await panel.open('settlement date');
        assert.equal(panel.snapshot().error, undefined, 'scoring of the exact request-time selection is not a scope mismatch');
        assert.deepEqual(panel.snapshot().codeScoring, { state: 'ordinary', reason: 'timed_out', scope: openScope.selection });
        assert.equal(panel.snapshot().scoringWithheld, undefined);
        assert.equal(panel.snapshot().resultStale, undefined, 'an exactly bound read is current');
        assert.equal(panel.snapshot().results.length, 4);
        assert.deepEqual(log, [['resolve', stored], ['send'], ['confirm', { state: 'workspace', ...scope }]], 'resolved before sending');
        // Revision race: resolved at 2, the reply was admitted at 1.
        resolvedRevision = 2;
        await panel.open('settlement date');
        unscored(/index library changed during the read/, 'revision race');
        assert.equal(panel.snapshot().resultStale, true, 'revision drift marks the ordinary results stale');
        assert.equal(panel.snapshot().results.length, 4, 'the ordinary results still show');
        resolvedRevision = 1;
        scoringScope = { ...openScope.selection, scope_identity: 'ef'.repeat(32) };
        await panel.open('settlement date');
        unscored(/could not be matched exactly/, 'scoring from another selection');
        assert.equal(panel.snapshot().resultStale, undefined, 'a mismatch at the same revision is not stale');
        scoringScope = openScope.selection;
        catalogIndexes = [indexIds[0]];
        await panel.open('settlement date');
        unscored(/could not be matched exactly/, 'a reply wider than the request-time selection');
        catalogIndexes = [...indexIds]; confirmed = false;
        await panel.open('settlement date');
        unscored(/stored workspace default changed during the read/, 'a default replaced during the read');
        assert.equal(panel.snapshot().resultStale, true, 'a replaced default marks the ordinary results stale');
    } finally { panel.dispose(); }
});

test('an unscored Workbench Open reply is still marked stale after a catalog revision change or a replaced default', async () => {
    const f = vscodeFixture(), { panelApi } = loadWithVscode(f.stub);
    const workspace = path.resolve('/workspace');
    const openScope = { ...selectedScope, project_ids: [], selection: { ...selectedScope.selection, owner: 'agent' } };
    const stored = JSON.stringify({ folder: workspace, index_ids: [...indexIds], index_set_ids: [], applied_unix_ms: 1 });
    const scope = { workspace, workspaceDefault: stored };
    // Scoring is off: the native reply carries no scoring metadata. The reply is admitted at revision 1.
    let confirmed = true, resolvedRevision = 1;
    const log: unknown[] = [];
    Object.assign(f.host.windowScope, {
        readRoute: () => ({ state: 'workspace', ...scope }),
        retryScope: () => scope,
        searchScopeSummary: () => ({ active: false }),
        openIndexRoots: async () => roots,
        openDefaultSelection: async (value: string) => { log.push(['resolve', value]); return { revision: resolvedRevision, indexes: [...indexIds], projects: [], via: {} }; },
        confirmWorkspaceDefault: async (captured: unknown) => { log.push(['confirm', captured]); return confirmed; },
    });
    f.session.invoke = async argv => {
        f.invocations.push([...argv]); log.push(['send']);
        const payload = combinedPayload();
        payload.selection = openScope;
        return { exitCode: 0, class: 'success', stderr: '', stdout: JSON.stringify({ content: [{ type: 'text', text: JSON.stringify(payload) }] }) };
    };
    const panel = new panelApi.WorkbenchSearchPanel(f.context, { host: f.host, session: f.session, output: { appendLine() {} } });
    const settled = (stale: true | undefined, label: string) => {
        assert.equal(panel.snapshot().error, undefined, label);
        assert.equal(panel.snapshot().results.length, 4, label + ': the ordinary results still show');
        assert.equal(panel.snapshot().codeScoring, undefined, label);
        assert.equal(panel.snapshot().resultStale, stale, label);
    };
    try {
        await panel.open('settlement date');
        settled(undefined, 'same revision and default');
        assert.deepEqual(log, [['resolve', stored], ['send'], ['confirm', { state: 'workspace', ...scope }]], 'resolved before sending, confirmed after the read');
        resolvedRevision = 2;
        await panel.open('settlement date');
        settled(true, 'catalog revision changed between request and reply');
        resolvedRevision = 1; confirmed = false;
        await panel.open('settlement date');
        settled(true, 'stored default replaced during the read');
    } finally { panel.dispose(); }
});
