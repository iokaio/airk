// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { agentFactRequest, MAP_FOCI, RELATED_PURPOSES, type AgentToolRead, type MapFocus, type RelatedPurpose } from '../../../vscode/src/agentFacts';
import type { ScreenOperation, WorkbenchExportPage } from '../../../contracts-gen/i3';
import { callProject } from '../api';
import { body } from '../operations';
import { composerIndexes, projectSelection } from '../projectSpace';
import { composerApi } from '../composerApi';
import { screenContextItem, textBytes, type ContextItem } from '../../../ui/src/workbench/composeDraft';
import type { KnownSpace } from '../recordBrowser';
import { currentSession } from '../session';
import { WorkbenchExportControls } from '../WorkbenchExportControls';
import { fields } from '../../../ui/src/workbench/search';
import { returnedSearchScopeMatches } from '../SearchScreen';
import { createBrowserNativeMetadataCodec } from '../../../ui/src/nativeMetadataCodec';

const modes = [
    ['changes', 'Changed files'], ['impact', 'Impact candidates'], ['tests', 'Test candidates'],
    ['related', 'Related code'], ['map', 'Session map'], ['covering', 'Covering tests'], ['trail', 'Run activity'],
] as const;
type Screen = (typeof modes)[number][0];

export function BrowserImpact({ project, initialScreen = 'changes', onContext }: {
    project: KnownSpace; initialScreen?: Screen; onContext?(item: ContextItem): boolean;
}): JSX.Element {
    const [screen, setScreen] = useState<Screen>(initialScreen);
    const [index, setIndex] = useState('');
    const [format, setFormat] = useState<'paths' | 'diff'>('paths');
    const [source, setSource] = useState('');
    const [changeKind, setChangeKind] = useState('modified');
    const [path, setPath] = useState('');
    const [symbol, setSymbol] = useState('');
    const [line, setLine] = useState('');
    const [change, setChange] = useState('');
    const [detail, setDetail] = useState(false);
    const [focus, setFocus] = useState<MapFocus>('full');
    const [purpose, setPurpose] = useState<RelatedPurpose>('change');
    const [deadline, setDeadline] = useState('');
    const [sessionId, setSessionId] = useState('');
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState('');
    const [pages, setPages] = useState<WorkbenchExportPage[]>([]);
    const [capture, setCapture] = useState<{ item: ContextItem; session: ReturnType<typeof currentSession> }>();
    const [attachment, setAttachment] = useState('');
    const serial = useRef(0);
    const members = project.members.filter(member => member.roots.length);
    const related = screen === 'related';
    const covering = screen === 'covering';
    const review = screen === 'changes' || screen === 'impact' || screen === 'tests';
    const selectable = related ? members : members.filter(member => member.state === 'catalogued');
    const selected = selectable.find(member => member.id === index)?.id;
    const allMembers = related && !index && members.length > 0;
    const result = fields(pages.at(-1)?.response);
    const observation = fields(fields(result.status === 'tool_result' ? result.result : result).structuredContent);
    const next = typeof observation.next_offset === 'number' ? observation.next_offset : undefined;

    useLayoutEffect(() => {
        serial.current++;
        setPages([]);
        setCapture(undefined);
        setAttachment('');
        setProblem('');
        setBusy(false);
        return () => { serial.current++; };
    }, [project, screen, index, format, source, changeKind, path, symbol, line, change, detail, focus, purpose, deadline, sessionId]);

    async function run(offset?: number) {
        if (busy) return;
        const ticket = ++serial.current;
        const session = currentSession();
        const current = () => serial.current === ticket && currentSession() === session;
        setBusy(true);
        setProblem('');
        setCapture(undefined);
        setAttachment('');
        if (offset === undefined) setPages([]);
        try {
            const ids = selected ? [selected] : allMembers ? members.map(member => member.id) : [];
            if (!ids.length) throw Error('Choose a currently available index.');
            const selection = projectSelection(project, ids);
            let tool: string;
            let args: Record<string, unknown>;
            if (review) {
                tool = 'review_changes';
                args = {
                    view: screen, input: { format, text: source, ...(format === 'paths' ? { change: changeKind } : {}) },
                    ...(offset === undefined ? {} : { offset }),
                };
            } else if (screen === 'trail') {
                tool = 'trail_query';
                args = { session: sessionId };
            } else {
                const read: AgentToolRead = covering ? 'tests' : screen === 'map' ? 'map' : 'related';
                const request = agentFactRequest({ read, focus, path, symbol, change, detail, purpose, ...(line ? { line: Number(line) } : {}) });
                tool = request.tool;
                args = { ...request.arguments, ...(related && deadline ? { deadline_ms: Number(deadline) } : {}) };
                if (related && !selected) {
                    args = { ...args, project_ids: [project.id], index_ids: ids, member_availability: 'report' };
                }
            }
            const request = { selection, method: body.searchCall(tool, args, 'full') };
            const operation: ScreenOperation | undefined = review ? 'review_changes'
                : covering ? 'covering_tests' : related ? 'related_code' : screen === 'map' ? 'session_map' : undefined;
            const api = composerApi(project.id, callProject);
            const readScope = await api.scopeIdentity(selection);
            if (!current()) return;
            const indexes = composerIndexes(project).map(index => index.id).sort();
            const scope = operation && onContext && ids.every(id => indexes.includes(id))
                ? JSON.stringify(indexes) === JSON.stringify(ids) ? readScope
                    : await api.scopeIdentity(projectSelection(project, indexes)).catch(() => undefined)
                : undefined;
            if (!current()) return;
            const reply = await callProject(project.id, 'search.call', request);
            if (!current()) return;
            if (reply.kind === 'no_session' || reply.kind === 'transport') {
                throw Error(reply.kind === 'transport' ? reply.message : 'The project session changed.');
            }
            if (reply.kind === 'failed') throw Error(reply.envelope.error.code);
            const response = reply.envelope.result;
            const native = fields(fields(response).result);
            const result = fields(native.structuredContent);
            if (fields(response).status !== 'tool_result' || native.isError !== false) {
                throw Error(String(fields(result.error).code || 'The native read was refused.'));
            }
            const binding = { scopeIdentity: readScope, catalogRevision: selection.expected_catalog_revision,
                indexIds: selection.index_ids, projectIds: selection.project_ids };
            if (result.schema === 'airk.combined-read/1') {
                if (!returnedSearchScopeMatches(result, binding)) throw Error('The result did not match the selected scope.');
                const restored = await createBrowserNativeMetadataCodec().materializeNativeMetadata(result, () => {
                    if (!current()) throw Error('The selected scope changed.');
                });
                if (!current()) return;
                if (!returnedSearchScopeMatches(restored, binding, true)) throw Error('A member result did not match the selected scope.');
            } else if (review) {
                const files = result.files;
                if (!Array.isArray(files) || !files.length || !files.every(value => {
                    const reads = fields(value).reads;
                    return Array.isArray(reads) && reads.length && reads.every(value => {
                        const child = fields(fields(value).response);
                        return child.isError === true || matchesImpactScope(child.structuredContent, binding);
                    });
                })) throw Error('The review result did not match the selected scope.');
            } else if (screen === 'trail') {
                const trail = fields(result.result);
                if (trail.index_id !== selected || trail.session_id !== sessionId
                    || await api.scopeIdentity(selection) !== readScope) throw Error('The run activity did not match the selected scope.');
            } else if (!matchesImpactScope(result, binding)) {
                throw Error('The result did not match the selected scope.');
            }
            if (!current()) return;
            setPages(prior => [...prior, { request, response }]);
            if (scope && operation && fields(response).status === 'tool_result' && native.isError === false && native.structuredContent !== undefined) {
                const text = JSON.stringify({ arguments: args, result: native.structuredContent }, null, 2);
                if (textBytes(text) <= 65536) {
                    setCapture({ item: screenContextItem(operation, scope, text), session });
                } else {
                    setAttachment('This page exceeds the evidence item limit. Narrow the read to attach its result.');
                }
            }
        } catch (error) {
            if (current()) setProblem(error instanceof Error ? error.message : String(error));
        } finally {
            if (current()) setBusy(false);
        }
    }

    return <section aria-label="Workbench impact and agent facts">
        <h2>{initialScreen === 'trail' ? 'Run activity' : 'Evidence desk'}</h2>
        <form onSubmit={event => { event.preventDefault(); void run(); }}>
            <fieldset disabled={busy}>
                <legend>Map impact and agent facts</legend>
                <label>Read <select value={screen} onChange={event => {
                    const nextMode = modes.find(([value]) => value === event.currentTarget.value);
                    if (nextMode) { setScreen(nextMode[0]); setIndex(''); setLine(''); }
                }}>{modes.map(([value, label]) => <option value={value} key={value}>{label}</option>)}</select></label>
                <label>Index <select value={index} onChange={event => setIndex(event.currentTarget.value)}>
                    <option value="">{related ? 'All project members' : 'Choose an index'}</option>
                    {selectable.map(item => <option value={item.id} key={item.id}>{item.name} · {item.state}</option>)}
                </select></label>
                {index && !selected ? <p role="alert">The selected index is unavailable. Choose an index to continue.</p> : null}
                {review ? <>
                    <p>Supply the changed paths or a Git unified diff. Browser Admin cannot observe Git staging or unsaved buffers. The review reads the index and runs zero tests.</p>
                    <label>Input format <select value={format} onChange={event => setFormat(event.currentTarget.value === 'diff' ? 'diff' : 'paths')}>
                        <option value="paths">Exact paths, one per line</option><option value="diff">Git unified diff</option>
                    </select></label>
                    {format === 'paths' ? <label>Change kind <select value={changeKind} onChange={event => setChangeKind(event.currentTarget.value)}>
                        {['modified', 'added', 'deleted', 'untracked', 'conflicted'].map(kind => <option key={kind} value={kind}>{kind}</option>)}
                    </select></label> : null}
                    <label>Changed paths or diff <textarea rows={5} value={source} onInput={event => setSource(event.currentTarget.value)} /></label>
                </> : null}
                {covering || related ? <>
                    <label>Indexed path <input value={path} onInput={event => setPath(event.currentTarget.value)} /></label>
                    <label>Symbol <input value={symbol} onInput={event => setSymbol(event.currentTarget.value)} /></label>
                </> : null}
                {related ? <>
                    <label>Line <input type="number" min={1} value={line} onInput={event => setLine(event.currentTarget.value)} /></label>
                    <label>Described change <input value={change} onInput={event => setChange(event.currentTarget.value)} /></label>
                    <label>Purpose <select value={purpose} onChange={event => {
                        const value = RELATED_PURPOSES.find(item => item === event.currentTarget.value);
                        if (value) setPurpose(value);
                    }}>{RELATED_PURPOSES.map(value => <option value={value} key={value}>{value}</option>)}</select></label>
                    <label>Deadline in milliseconds <input type="number" min={1} max={30000} value={deadline} onInput={event => setDeadline(event.currentTarget.value)} /></label>
                    <label><input type="checkbox" checked={detail} onChange={event => setDetail(event.currentTarget.checked)} /> Include detail</label>
                </> : null}
                {screen === 'map' ? <label>Focus <select value={focus} onChange={event => {
                    const value = MAP_FOCI.find(item => item === event.currentTarget.value);
                    if (value) setFocus(value);
                }}>{MAP_FOCI.map(value => <option value={value} key={value}>{value}</option>)}</select></label> : null}
                {screen === 'trail' ? <label>Session ID <input required value={sessionId} onInput={event => setSessionId(event.currentTarget.value)} /></label> : null}
                <button disabled={(!selected && !allMembers) || project.revision === null || (review && !source.trim())}>Run read</button>
            </fieldset>
        </form>
        {busy ? <p role="status">Reading indexed evidence…</p> : null}
        {problem ? <p role="alert">{problem}</p> : null}
        {pages.length ? <>
            {typeof observation.total === 'number' ? <p>{String(observation.offset ?? 0)} offset · {observation.total} changed files</p> : null}
            {typeof observation.test_path_pattern === 'string' ? <p>Test-path pattern <code>{observation.test_path_pattern}</code></p> : null}
            {Array.isArray(observation.files) ? <ul aria-label="Changed files">{observation.files.map(value => {
                const file = fields(value);
                const changed = fields(file.change);
                return <li key={String(file.path)}><code>{String(file.path)}</code> · {String(changed.change)}
                    {file.test_candidate === true ? ' · test candidate' : ''}
                </li>;
            })}</ul> : null}
            {observation.candidate_basis === 'static_candidates' ? <p>Static candidates. Test commands are suggestions. Zero tests ran.</p> : null}
            {observation.read_errors === true ? <p role="alert">One or more native reads returned a refusal. See the retained results for details.</p> : null}
            {next !== undefined ? <button type="button" disabled={busy} onClick={() => void run(next)}>Load next changed-file page</button> : null}
            <details><summary>Original requests and complete native results</summary><pre>{JSON.stringify(pages, null, 2)}</pre></details>
            {capture && capture.session === currentSession() ? <button type="button" disabled={busy} onClick={() => {
                if (capture.session !== currentSession()) return;
                setAttachment(onContext?.(capture.item) ? 'Added to outgoing context.' : 'Remove an item before adding more context.');
            }}>Add current result to context</button> : null}
            {attachment ? <p role="status">{attachment}</p> : null}
            {review ? <WorkbenchExportControls project={project.id} kind="evidence" pages={pages} /> : null}
        </> : null}
    </section>;
}

function matchesImpactScope(value: unknown, binding: import('../SearchScreen').ReturnedScopeBinding): boolean {
    const observed = fields(fields(value).scope_observation), selection = fields(observed.selection);
    if (selection.owner !== 'admin' || selection.scope_identity !== binding.scopeIdentity
        || selection.catalog_revision !== binding.catalogRevision || !Array.isArray(observed.members)
        || observed.members.length !== binding.indexIds.length) return false;
    const seen = new Set<string>();
    return observed.members.every(member => {
        const row = fields(member);
        if (typeof row.index_id !== 'string' || !binding.indexIds.includes(row.index_id) || seen.has(row.index_id)
            || !Array.isArray(row.memberships) || !row.memberships.length
            || !row.memberships.every(value => binding.projectIds.includes(String(fields(value).project_id)))) return false;
        seen.add(row.index_id);
        return true;
    });
}
