// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { presentationComponents } from '../../../ui/src/presentation';
import { presentError, type NativeDiagnostic } from '../../../ui/src/errorCatalog';
import { AgentTrailSessions } from '../AgentTrailSessions';
import { Text } from '../render';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { agentFactRequest, agentFactView, AgentFactInputError, MAP_FOCI, RELATED_PURPOSES, type AgentFactRequest, type AgentToolRead, type MapFocus, type RelatedPurpose } from '../../../vscode/src/agentFacts';
import type { ScreenOperation, WorkbenchExportPage } from '../../../contracts-gen/i3';
import type { TrailQueryOutcome } from '../../../contracts-gen/workbench_reads';
import { callProject } from '../api';
import { body } from '../operations';
import { composerIndexes, projectSelection } from '../projectSpace';
import { composerApi } from '../composerApi';
import { screenContextItem, textBytes, type ContextItem } from '../../../ui/src/workbench/composeDraft';
import type { KnownSpace } from '../recordBrowser';
import { currentSession } from '../session';
import { WorkbenchExportControls } from '../WorkbenchExportControls';
import { array, fields, string } from '../../../ui/src/workbench/search';
import { returnedSearchScopeMatches } from '../SearchScreen';
import { createBrowserNativeMetadataCodec } from '../../../ui/src/nativeMetadataCodec';
import { renderTrailPage, trailReadStatus } from '../../../ui/src/workbench/runActivity';

const modes = [
    ['changes', 'Changed files'], ['impact', 'Impact candidates'], ['tests', 'Test candidates'],
    ['related', 'Related code'], ['map', 'Session map'], ['covering', 'Covering tests'], ['trail', 'Run activity'],
] as const;
type Screen = (typeof modes)[number][0];

const ui = presentationComponents<JSX.Element>(h);
const purposeLabels: Record<RelatedPurpose, string> = {
    change: 'Investigate a change', trace: 'Trace related code',
};
const focusLabels: Record<MapFocus, string> = {
    full: 'All observed relationships', components: 'Component relationships', testing: 'Test relationships',
};
function reviewReadUnavailable(file: unknown): boolean {
    return array(fields(file).reads).some(read => {
        const response = fields(fields(read).response);
        const status = fields(fields(response.structuredContent).read).status;
        return response.isError === true || typeof status === 'string' && status !== 'content' && status !== 'not_modified';
    });
}

function impactRefusal(error: NativeDiagnostic, target: string): string {
    if (error.code === 'tool_disabled') {
        return 'AIRK reports that this evidence tool is turned off. Keep your inputs and check again when the tool is available.';
    }
    const result = presentError(error, { action: 'reading this evidence', target, area: 'evidence', dispatch: 'read' });
    return [result.message, result.nextStep, result.retryAfterSeconds ? 'Try again in ' + result.retryAfterSeconds + ' seconds.' : '']
        .filter(Boolean).join(' ');
}

const changeNames: Record<string, string> = {
    modified: 'Modified', added: 'Added', deleted: 'Deleted', renamed: 'Renamed',
    untracked: 'Untracked', conflicted: 'Conflict',
};

export function BrowserImpact({ project, initialScreen = 'changes', onContext, showHeading = true }: {
    project: KnownSpace; initialScreen?: Screen; onContext?(item: ContextItem): boolean; showHeading?: boolean;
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
    const [sessionId, setSessionId] = useState('');
    const [busy, setBusy] = useState(false);
    const [problem, setProblem] = useState('');
    const [rejected, setRejected] = useState<{ request: unknown; reply: unknown }>();
    const [lastFact, setLastFact] = useState<{ request: AgentFactRequest; result: Record<string, unknown> }>();
    const [pages, setPages] = useState<WorkbenchExportPage[]>([]);
    const [trailOutcome, setTrailOutcome] = useState<TrailQueryOutcome>();
    const [capture, setCapture] = useState<{ item: ContextItem; session: ReturnType<typeof currentSession> }>();
    const [attachment, setAttachment] = useState('');
    const serial = useRef(0);
    const members = project.members.filter(member => member.roots.length);
    const related = screen === 'related';
    const covering = screen === 'covering';
    const review = screen === 'changes' || screen === 'impact' || screen === 'tests';
    const selectable = related ? members : members.filter(member => member.state === 'catalogued');
    const selectedMember = selectable.find(member => member.id === index);
    const selected = selectedMember?.id;
    const allMembers = related && !index && members.length > 0;
    const result = fields(pages.at(-1)?.response);
    const observation = fields(fields(result.status === 'tool_result' ? result.result : result).structuredContent);
    const next = typeof observation.next_offset === 'number' ? observation.next_offset : undefined;
    const factViews = lastFact ? (Array.isArray(lastFact.result.members)
        ? lastFact.result.members.map(raw => {
            const member = fields(raw), payload = fields(member.result);
            return { title: project.members.find(index => index.id === member.index_id)?.name ?? 'Selected index',
                facts: member.is_error === true || member.outcome === 'unqueried' ? undefined
                    : agentFactView(lastFact.request, fields(payload.structuredContent ?? payload)) };
        })
        : [{ title: selectedMember?.name ?? project.name, facts: agentFactView(lastFact.request, lastFact.result) }]) : [];
    const trailPicker = selected ? {
        project, indexId: selected, selectedSessionId: sessionId || undefined, onSelect: ({ indexId, sessionId }: { indexId: string; sessionId: string }) => {
            if (indexId === selected) setSessionId(sessionId);
        },
    } : undefined;

    useLayoutEffect(() => {
        serial.current++;
        setPages([]);
        setTrailOutcome(undefined);
        setRejected(undefined);
        setLastFact(undefined);
        setCapture(undefined);
        setAttachment('');
        setProblem('');
        setBusy(false);
        return () => { serial.current++; };
    }, [project, screen, index, format, source, changeKind, path, symbol, line, change, detail, focus, purpose, sessionId]);

    async function run(continuation?: { offset: number } | { cursor: string }) {
        const offset = continuation && 'offset' in continuation ? continuation.offset : undefined;
        const cursor = continuation && 'cursor' in continuation ? continuation.cursor : undefined;
        if (busy) return;
        const ticket = ++serial.current;
        const session = currentSession();
        const current = () => serial.current === ticket && currentSession() === session;
        setBusy(true);
        setProblem('');
        setCapture(undefined);
        setAttachment('');
        setRejected(undefined);
        let seen: { request: unknown; reply: unknown } | undefined;
        let refusal: NativeDiagnostic | undefined;
        try {
            const ids = selected ? [selected] : allMembers ? members.map(member => member.id) : [];
            if (!ids.length) throw Error('Choose a currently available index.');
            const selection = projectSelection(project, ids);
            let tool: string;
            let args: Record<string, unknown>;
            let fact: AgentFactRequest | undefined;
            if (review) {
                tool = 'review_changes';
                args = {
                    view: screen, input: { format, text: source, ...(format === 'paths' ? { change: changeKind } : {}) },
                    ...(offset === undefined ? {} : { offset }),
                };
            } else if (screen === 'trail') {
                tool = 'trail_query';
                args = { session: sessionId, ...(cursor ? { cursor } : {}) };
            } else {
                const read: AgentToolRead = covering ? 'tests' : screen === 'map' ? 'map' : 'related';
                const request = agentFactRequest({ read, focus, path, symbol, change, detail, purpose, ...(line ? { line: Number(line) } : {}) });
                fact = request;
                tool = request.tool;
                args = { ...request.arguments };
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
            seen = { request, reply };
            if (reply.kind === 'no_session' || reply.kind === 'transport') {
                throw Error(reply.kind === 'transport' ? reply.message : 'The project session changed.');
            }
            if (reply.kind === 'failed') {
                refusal = reply.envelope.error;
                throw Error('The native read was refused.');
            }
            const response = reply.envelope.result;
            const native = fields(fields(response).result);
            const result = fields(native.structuredContent);
            let logical = result;
            if (fields(response).status !== 'tool_result' || native.isError !== false) {
                const error = fields(result.error);
                refusal = { code: string(error.code), class: string(error.class), retryable: error.retryable === true,
                    retry_after_ms: typeof error.retry_after_ms === 'number' ? error.retry_after_ms : undefined };
                throw Error('The native read was refused.');
            }
            const binding = { scopeIdentity: readScope, catalogRevision: selection.expected_catalog_revision,
                indexIds: selection.index_ids, projectIds: selection.project_ids };
            let trail: TrailQueryOutcome | undefined;
            if (screen === 'trail') {
                const observedTrail = fields(result.result);
                if (result.schema !== 'airk.workbench.trail-query/1'
                    || ('status' in observedTrail
                        ? observedTrail.index_id !== selected || observedTrail.session_id !== sessionId
                            || !Array.isArray(observedTrail.events) || !Array.isArray(observedTrail.gaps)
                        : observedTrail.reason !== 'cursor_expired' && observedTrail.reason !== 'byte_limit')
                    || await api.scopeIdentity(selection) !== readScope) {
                    throw Error('The run activity did not match the selected scope.');
                }
                trail = result.result as TrailQueryOutcome;
            } else if (result.schema === 'airk.combined-read/1') {
                if (!returnedSearchScopeMatches(result, binding)) throw Error('The result did not match the selected scope.');
                const restored = await createBrowserNativeMetadataCodec().materializeNativeMetadata(result, () => {
                    if (!current()) throw Error('The selected scope changed.');
                });
                if (!current()) return;
                if (!returnedSearchScopeMatches(restored, binding, true)) throw Error('A member result did not match the selected scope.');
                logical = restored;
            } else if (review) {
                const files = result.files;
                if (!Array.isArray(files) || !files.length || !files.every(value => {
                    const reads = fields(value).reads;
                    return Array.isArray(reads) && reads.length && reads.every(value => {
                        const child = fields(fields(value).response);
                        return child.isError === true || matchesImpactScope(child.structuredContent, binding);
                    });
                })) throw Error('The review result did not match the selected scope.');
            } else if (!matchesImpactScope(result, binding)) {
                throw Error('The result did not match the selected scope.');
            }
            if (!current()) return;
            setPages(prior => continuation ? [...prior, { request, response }] : [{ request, response }]);
            if (trail) setTrailOutcome(trail);
            if (fact) setLastFact({ request: fact, result: logical });
            if (scope && operation && fields(response).status === 'tool_result' && native.isError === false && native.structuredContent !== undefined) {
                const text = JSON.stringify({ arguments: args, result: native.structuredContent }, null, 2);
                if (textBytes(text) <= 65536) {
                    setCapture({ item: screenContextItem(operation, scope, text), session });
                } else {
                    setAttachment('This page exceeds the evidence item limit. Narrow the read to attach its result.');
                }
            }
        } catch (error) {
            if (current()) {
                setProblem(error instanceof AgentFactInputError ? error.message
                    : refusal ? impactRefusal(refusal, selectedMember?.name ?? project.name)
                    : 'AIRK could not finish this evidence read. Check again or open Jobs and logs.');
                setRejected(seen);
            }
        } finally {
            if (current()) setBusy(false);
        }
    }

    return <section class="project-impact" aria-label="Workbench impact and agent facts">
        {showHeading && <h2>{initialScreen === 'trail' ? 'Run activity' : 'Evidence desk'}</h2>}
        <form onSubmit={event => { event.preventDefault(); void run(); }}>
            <fieldset class="project-impact-fields" aria-label="Task inputs">
                <label>Task <select value={screen} onChange={event => {
                    const nextMode = modes.find(([value]) => value === event.currentTarget.value);
                    if (nextMode) { setScreen(nextMode[0]); setIndex(''); setLine(''); setSessionId(''); }
                }}>{modes.map(([value, label]) => <option value={value} key={value}>{label}</option>)}</select></label>
                <label>Index <select value={index} onChange={event => { setIndex(event.currentTarget.value); setSessionId(''); }}>
                    <option value="">{related ? 'All project members' : 'Choose an index'}</option>
                    {selectable.map(item => <option value={item.id} key={item.id}>{item.name}</option>)}
                </select></label>
                {index && !selected ? <p role="alert">The selected index is unavailable. Choose an index to continue.</p> : null}
                {review ? <>
                    <p>Supply changed paths or a Git unified diff to review the indexed version. Browser Admin cannot observe Git staging or unsaved editor buffers.</p>
                    <label>Input format <select value={format} onChange={event => setFormat(event.currentTarget.value === 'diff' ? 'diff' : 'paths')}>
                        <option value="paths">Exact paths, one per line</option><option value="diff">Git unified diff</option>
                    </select></label>
                    {format === 'paths' ? <label>Change kind <select value={changeKind} onChange={event => setChangeKind(event.currentTarget.value)}>
                        {Object.entries(changeNames).filter(([key]) => key !== 'renamed').map(([value, label]) => <option key={value} value={value}>{label}</option>)}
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
                    }}>{RELATED_PURPOSES.map(value => <option value={value} key={value}>{purposeLabels[value]}</option>)}</select></label>
                    <label><input type="checkbox" checked={detail} onChange={event => setDetail(event.currentTarget.checked)} /> Include detail</label>
                </> : null}
                {screen === 'map' ? <label>Focus <select value={focus} onChange={event => {
                    const value = MAP_FOCI.find(item => item === event.currentTarget.value);
                    if (value) setFocus(value);
                }}>{MAP_FOCI.map(value => <option value={value} key={value}>{focusLabels[value]}</option>)}</select></label> : null}
                {screen === 'trail' && (showHeading || initialScreen !== 'trail') && <p>See what happened during this run.</p>}
                <button disabled={busy || (!selected && !allMembers) || project.revision === null || (review && !source.trim()) || (screen === 'trail' && !sessionId)}>
                    {review ? 'Review changes' : screen === 'trail' ? 'Load activity' : 'Find evidence'}
                </button>
            </fieldset>
        </form>
        {screen === 'trail' && trailPicker && <AgentTrailSessions {...trailPicker} />}
        {busy ? ui.LoadingState({ message: screen === 'trail' ? 'Reading recorded activity…' : 'Reading indexed evidence…' }) : null}
        {problem ? <p role="alert">{problem}{pages.length ? ' Showing the last available results.' : ''}</p> : null}
        {pages.length ? <>
            {typeof observation.total === 'number' && <p>
                Showing {Array.isArray(observation.files) ? observation.files.length : 0} of {observation.total} supplied files.
            </p>}
            {Array.isArray(observation.files) && ui.CompactTable({
                label: 'Changed files',
                rows: observation.files.map(fields),
                key: file => string(file.path),
                columns: [
                    { label: 'File', cell: file => <Text value={string(file.path) || 'Unavailable file'} /> },
                    { label: 'Change', cell: file => changeNames[string(fields(file.change).change)] ?? 'Change unavailable' },
                    { label: 'Observation', cell: file => file.test_candidate === true ? 'Test candidate · Not run'
                        : reviewReadUnavailable(file) ? 'Some checks unavailable'
                        : 'Indexed evidence read' },
                ],
            })}
            {observation.candidate_basis === 'static_candidates' && <p>Proposed tests are marked Not run.</p>}
            {(observation.read_errors === true || array(observation.files).some(reviewReadUnavailable)) && <p role="alert">
                Some files could not be read in {selectedMember?.name ?? 'the selected index'}. Review the file observations and refresh if needed.
            </p>}
            {trailOutcome && <>
                <h3>{trailReadStatus(trailOutcome)}</h3>
                {'status' in trailOutcome && renderTrailPage<JSX.Element>(h, trailOutcome, {
                    pending: busy, onMore: cursor => void run({ cursor }),
                })}
            </>}
            {factViews.map((view, index) => <section key={index} aria-label="Related evidence">
                <h3><Text value={view.title} /></h3>
                {view.facts?.error ? <p role="alert">{impactRefusal(view.facts.error, view.title)}</p>
                    : view.facts ? <>
                    <p><Text value={screen === 'map' ? focusLabels[focus] : view.facts.headline} /></p>
                    {view.facts.cuts.length > 0 && <p role="status">Some evidence was omitted or could not be checked. See Details for the limits of this result.</p>}
                    {view.facts.sections.map(section => <section key={section.title}>
                        <h4>{section.title}</h4>
                        {section.rows.length ? ui.CompactTable({
                            label: section.title,
                            rows: section.rows.map((row, key) => ({ ...row, key })),
                            key: row => String(row.key),
                            columns: [
                                { label: 'Result', cell: row => <Text value={row.title} /> },
                                { label: 'Location', cell: row => <Text value={row.location ?? ''} /> },
                                { label: 'Observation', cell: row => <Text value={row.lines.join(' · ')} /> },
                            ],
                        }) : section.empty && <p><Text value={section.empty} /></p>}
                    </section>)}
                    {view.facts.text && <pre><Text value={view.facts.text} /></pre>}
                </> : <p role="status">AIRK couldn’t read this part of the selection.</p>}
            </section>)}
            {next !== undefined && <button type="button" disabled={busy} onClick={() => void run({ offset: next })}>Load more changed files</button>}
            {capture && capture.session === currentSession() && <button type="button" disabled={busy} onClick={() => {
                if (capture.session !== currentSession()) return;
                setAttachment(onContext?.(capture.item) ? 'Added to outgoing context.' : 'Remove an item before adding more context.');
            }}>Add current result to context</button>}
            {attachment && <p role="status">{attachment}</p>}
        </> : !busy && !problem && (screen === 'trail' && !selected
            ? <p>Choose an index to see its recorded sessions.</p>
            : related ? <p>Enter a file, symbol or change to find related code.</p> : null)}
        {(pages.length > 0 || rejected) && (() => {
            const details = {
                filename: 'airk-project-review.json',
                value: { pages, failedRead: rejected },
                extraActions: review && pages.length > 0 ? <WorkbenchExportControls project={project.id} kind="evidence" pages={pages} /> : undefined,
            };
            return ui.TechnicalDetails(details);
        })()}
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
