// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { presentationComponents } from '../../../ui/src/presentation';
import { type NativeDiagnostic } from '../../../ui/src/errorCatalog';
import { AgentTrailSessions } from '../AgentTrailSessions';
import { Text } from '../render';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { agentFactRequest, agentFactView, AgentFactInputError, MAP_FOCI, RELATED_PURPOSES, type AgentFactRequest, type AgentToolRead, type MapFocus, type RelatedPurpose } from '../../../vscode/src/agentFacts';
import type { ScreenOperation, WorkbenchExportPage } from '../../../contracts-gen/i3';
import type { TrailQueryOutcome } from '../../../contracts-gen/workbench_reads';
import { callProject } from '../api';
import { body } from '../operations';
import { catalogMoved, onCurrentSelection, refusalCode } from '../projectScope';
import { composerIndexes, projectSelection } from '../projectSpace';
import { projectScopeIdentity } from '../projectWorkbenchReads';
import { screenContextItem, textBytes, type ContextItem } from '../../../ui/src/workbench/composeDraft';
import type { KnownSpace } from '../recordBrowser';
import { currentSession } from '../session';
import { WorkbenchExportControls } from '../WorkbenchExportControls';
import { array, fields, string } from '../../../ui/src/workbench/search';
import { returnedSearchScopeMatches } from '../searchScope';
import { createBrowserNativeMetadataCodec } from '../../../ui/src/nativeMetadataCodec';
import { CONTEXT_FULL } from '../../../ui/src/workbench/contextList';
import type { browserWorkbenchSearch } from '../workbenchSearch';
import type { TreeFile } from '../browserProjectTree';
import { workbenchReadFailure } from '../WorkbenchPresentation';
import { CHANGE_KINDS, diagnosticOf, impactRefusal, impactResultComponents, impactView, relatedSources, type ImpactSource } from '../../../ui/src/workbench/impactResult';
import { renderTrailPage, trailReadStatus } from '../../../ui/src/workbench/runActivity';

const modes = [
    ['changes', 'Changed files'], ['impact', 'Impact candidates'], ['tests', 'Test candidates'],
    ['related', 'Related code'], ['map', 'Session map'], ['covering', 'Covering tests'], ['trail', 'Run activity'],
] as const;
type Screen = (typeof modes)[number][0];

const ui = presentationComponents<JSX.Element>(h);
const { ImpactResult } = impactResultComponents<JSX.Element>(h, value => <Text value={value} />);
const purposeLabels: Record<RelatedPurpose, string> = {
    change: 'Investigate a change', trace: 'Trace related code',
};
const focusLabels: Record<MapFocus, string> = {
    full: 'All observed relationships', components: 'Component relationships', testing: 'Test relationships',
};
export function BrowserImpact({ project, initialScreen = 'changes', onContext, port, openFile, back }: {
    project: KnownSpace; initialScreen?: Screen; onContext?(item: ContextItem): boolean;
    port: Pick<ReturnType<typeof browserWorkbenchSearch>, 'openCitation'>;
    openFile(file: TreeFile, cited?: { first: number; last: number }, superseded?: boolean): void;
    /** Returns to the page that opened this one. */
    back?(): void;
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
    const [off, setOff] = useState(false);
    const [rejected, setRejected] = useState<{ request: unknown; reply: unknown }>();
    const [lastFact, setLastFact] = useState<{ request: AgentFactRequest; result: Record<string, unknown> }>();
    const [pages, setPages] = useState<WorkbenchExportPage[]>([]);
    const [trailOutcome, setTrailOutcome] = useState<TrailQueryOutcome>();
    const [capture, setCapture] = useState<{ item: ContextItem; session: ReturnType<typeof currentSession> }>();
    const [attachment, setAttachment] = useState('');
    const [opening, setOpening] = useState<{ key: string; problem?: string; technical?: string }>();
    const serial = useRef(0), heading = useRef<HTMLHeadingElement>(null);
    const members = project.members.filter(member => member.roots.length);
    const related = screen === 'related';
    const covering = screen === 'covering';
    const review = screen === 'changes' || screen === 'impact' || screen === 'tests';
    const selectable = related ? members : members.filter(member => member.state === 'catalogued');
    // The only folder needs no choice.
    const selectedMember = selectable.find(member => member.id === index) ?? (!index && selectable.length === 1 ? selectable[0] : undefined);
    const selected = selectedMember?.id;
    const allMembers = related && !selected && !index && members.length > 0;
    const result = fields(pages.at(-1)?.response);
    const observation = fields(fields(result.status === 'tool_result' ? result.result : result).structuredContent);
    const next = typeof observation.next_offset === 'number' ? observation.next_offset : undefined;
    const factViews = lastFact ? (Array.isArray(lastFact.result.members)
        ? lastFact.result.members.map(raw => {
            const member = fields(raw), payload = fields(member.result);
            return { title: project.members.find(index => index.id === member.index_id)?.name ?? 'Selected folder', index: string(member.index_id), payload: fields(payload.structuredContent ?? payload),
                facts: member.is_error === true || member.outcome === 'unqueried' ? undefined
                    : agentFactView(lastFact.request, fields(payload.structuredContent ?? payload)) };
        })
        : [{ title: selectedMember?.name ?? project.name, index: selected ?? '', payload: lastFact.result, facts: agentFactView(lastFact.request, lastFact.result) }]) : [];
    const files = review ? pages.flatMap(page => array(fields(fields(fields(page.response).result).structuredContent).files).map(fields)) : [];
    const view = review && selected ? impactView({ task: screen, project, index: selected, files, reply: observation }) : undefined;
    /** Every press reads the passage again from the version that the row names, and opens nothing if that is refused. */
    async function open(source: ImpactSource, lines: boolean) {
        if (opening && !opening.problem) return;
        const ticket = serial.current, session = currentSession();
        const current = () => serial.current === ticket && currentSession() === session;
        setOpening({ key: source.key });
        try {
            const { range } = source;
            const found = await port.openCitation({ ...source, range: { start: range.start, end: range.start } }, () => { if (!current()) throw Error('The result is no longer shown.'); });
            if (!current()) return;
            if (found.newer) {
                setOpening(undefined);
                openFile({ path: source.relative, indexedPath: source.path, origin: found.newer.origin }, undefined, true);
                return;
            }
            if (!found.origin) throw found.failure ?? Error(found.error ?? found.refused);
            setOpening(undefined);
            openFile({ path: source.relative, indexedPath: source.path, origin: found.origin, hash: source.hash }, lines ? { first: range.start, last: range.end } : undefined);
        } catch (cause) {
            const { message, technical } = workbenchReadFailure(cause, 'opening this file');
            if (current()) setOpening({ key: source.key, problem: `AIRK could not open ${source.path}. ${message}`, technical });
        }
    }
    const openButton = (source: ImpactSource | undefined, lines = true) => source && <button type="button" class="wk-link" aria-label={'Open file ' + source.path}
        disabled={!!opening && !opening.problem} onClick={() => void open(source, lines)}>{opening?.key === source.key && !opening.problem ? 'Opening file…' : 'Open file'}</button>;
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
        setOpening(undefined);
        return () => { serial.current++; };
    }, [project, screen, index, format, source, changeKind, path, symbol, line, change, detail, focus, purpose, sessionId]);

    useLayoutEffect(() => { if (back) heading.current?.focus(); }, []);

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
            if (!ids.length) throw Error('Choose a folder.');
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
            const method = body.searchCall(tool, args, 'full');
            const operation: ScreenOperation | undefined = review ? 'review_changes'
                : covering ? 'covering_tests' : related ? 'related_code' : screen === 'map' ? 'session_map' : undefined;
            const indexes = composerIndexes(project).map(index => index.id).sort();
            const answered = await onCurrentSelection(projectSelection(project, ids), async selection => {
                const readScope = await projectScopeIdentity(project.id, selection);
                if (!current()) return undefined;
                const scope = operation && onContext && ids.every(id => indexes.includes(id))
                    ? JSON.stringify(indexes) === JSON.stringify(ids) ? readScope
                        : await projectScopeIdentity(project.id, { ...projectSelection(project, indexes), expected_catalog_revision: selection.expected_catalog_revision }).catch(() => undefined)
                    : undefined;
                if (!current()) return undefined;
                const request = { selection, method };
                const reply = await callProject(project.id, 'search.call', request), code = refusalCode(reply);
                if (!current()) return undefined;
                if (catalogMoved(code)) {
                    seen = { request, reply };
                    throw Error(code);
                }
                return { selection, readScope, scope, request, reply, after: screen === 'trail' ? await projectScopeIdentity(project.id, selection) : readScope };
            });
            if (!answered || !current()) return;
            const { selection, readScope, scope, request, reply } = answered;
            seen = { request, reply };
            if (reply.kind === 'no_session' || reply.kind === 'transport') {
                throw Error(reply.kind === 'transport' ? reply.message : 'The project session changed.');
            }
            if (reply.kind === 'failed') {
                refusal = reply.envelope.error;
                throw Error('AIRK refused this read. Try again.');
            }
            const response = reply.envelope.result;
            const native = fields(fields(response).result);
            const result = fields(native.structuredContent);
            let logical = result;
            if (fields(response).status !== 'tool_result' || native.isError !== false) {
                const error = fields(result.error);
                refusal = diagnosticOf(error);
                throw Error('AIRK refused this read. Try again.');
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
                    || answered.after !== readScope) {
                    throw Error('AIRK answered for another run or folder than the one you chose. Try again.');
                }
                trail = result.result as TrailQueryOutcome;
            } else if (result.schema === 'airk.combined-read/1') {
                if (!returnedSearchScopeMatches(result, binding)) throw Error('AIRK answered for another folder than the one you chose. Try again.');
                const restored = await createBrowserNativeMetadataCodec().materializeNativeMetadata(result, () => {
                    if (!current()) throw Error('The folders of this project changed. Try again.');
                });
                if (!current()) return;
                if (!returnedSearchScopeMatches(restored, binding, true)) throw Error('AIRK answered for another folder than the one you chose. Try again.');
                logical = restored;
            } else if (review) {
                const files = result.files;
                if (!Array.isArray(files) || !files.length || !files.every(value => {
                    const reads = fields(value).reads;
                    return Array.isArray(reads) && reads.length && reads.every(value => {
                        const child = fields(fields(value).response);
                        return child.isError === true || matchesImpactScope(child.structuredContent, binding);
                    });
                })) throw Error('AIRK answered for another folder than the one you chose. Try again.');
            } else if (!matchesImpactScope(result, binding)) {
                throw Error('AIRK answered for another folder than the one you chose. Try again.');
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
                setOff(refusal?.code === 'tool_disabled');
                setProblem(error instanceof AgentFactInputError ? error.message
                    : refusal ? impactRefusal(refusal, selectedMember?.name ?? project.name)
                    : 'AIRK could not finish this evidence read. Check again or open Jobs and logs.');
                setRejected(seen);
            }
        } finally {
            if (current()) setBusy(false);
        }
    }

    // On the Evidence page this is a card of its own, as in VS Code.
    return <section class={back ? 'wk-card project-impact' : 'project-impact'} aria-label="Workbench impact and agent facts">
        {back && <h2 ref={heading} tabIndex={-1}>Impact and agent facts</h2>}
        {problem ? <div class={off ? 'coverage' : 'alert'} role="alert"><p>{problem}{pages.length ? ' Showing the last available results.' : ''}</p></div> : null}
        <form onSubmit={event => { event.preventDefault(); void run(); }}>
            <fieldset class="project-impact-fields" aria-label="Task inputs">
                <label>Task <select value={screen} onChange={event => {
                    const nextMode = modes.find(([value]) => value === event.currentTarget.value);
                    if (nextMode) { setScreen(nextMode[0]); setIndex(''); setLine(''); setSessionId(''); }
                }}>{modes.map(([value, label]) => <option value={value} key={value}>{label}</option>)}</select></label>
                <label>Folder <select value={selected ?? index} onChange={event => { setIndex(event.currentTarget.value); setSessionId(''); }}>
                    {selectable.length !== 1 && <option value="">{related ? 'All project folders' : 'Choose a folder'}</option>}
                    {selectable.map(item => <option value={item.id} key={item.id}>{item.name}</option>)}
                </select></label>
                {index && !selected ? <p role="alert">The selected folder is unavailable. Choose a folder to continue.</p> : null}
                {review ? <>
                    <label>Input format <select value={format} onChange={event => setFormat(event.currentTarget.value === 'diff' ? 'diff' : 'paths')}>
                        <option value="paths">Exact paths, one per line</option><option value="diff">Git unified diff</option>
                    </select></label>
                    {format === 'paths' ? <label>Change kind <select value={changeKind} onChange={event => setChangeKind(event.currentTarget.value)}>
                        {CHANGE_KINDS.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
                    </select></label> : null}
                    <label>Review pasted changes <textarea rows={5} value={source} onInput={event => setSource(event.currentTarget.value)} /></label>
                    <p class="muted">To review your working tree directly, open this project in VS Code.</p>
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
                {screen === 'trail' && <p>See what happened during this run.</p>}
                <button class="wk-primary" disabled={busy || (!selected && !allMembers) || project.revision === null || (review && !source.trim()) || (screen === 'trail' && !sessionId)}>
                    {screen === 'impact' ? 'Read impact' : review ? 'Review changes' : screen === 'trail' ? 'Load activity' : 'Find evidence'}
                </button>
            </fieldset>
        </form>
        {back && <div class="row-actions"><button type="button" onClick={back}>Back to Evidence</button></div>}
        {screen === 'trail' && trailPicker && <AgentTrailSessions {...trailPicker} />}
        {busy ? ui.LoadingState({ message: screen === 'trail' ? 'Reading recorded activity…' : 'Reading indexed evidence…' }) : null}
        {opening?.problem && <><p role="alert">{opening.problem}</p>{ui.FailureDetails(opening.technical)}</>}
        {pages.length ? <>
            {view && Array.isArray(observation.files) && ImpactResult({ view, opening: opening && !opening.problem ? opening.key : undefined, open: (source, lines) => void open(source, lines) })}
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
                    {view.facts.sections.map((section, place) => <section key={section.title}>
                        <h4>{section.title}</h4>
                        {section.rows.length ? ui.CompactTable({
                            label: section.title,
                            rows: section.rows.map((row, key) => ({ ...row, key })),
                            key: row => String(row.key),
                            columns: [
                                { label: 'Result', cell: row => <Text value={row.title} /> },
                                { label: 'Location', cell: row => <Text value={row.location ?? ''} /> },
                                { label: 'Why it appears', cell: row => <Text value={row.lines.join(' · ')} /> },
                                { label: 'Source', cell: row => openButton(place === 0 ? relatedSources(project, view.index, view.payload)[row.key] : undefined) ?? '' },
                            ],
                        }) : section.empty && <p><Text value={section.empty} /></p>}
                    </section>)}
                    {view.facts.text && <pre><Text value={view.facts.text} /></pre>}
                </> : <p role="status">AIRK couldn’t read this part of the selection.</p>}
            </section>)}
            {next !== undefined && <button type="button" disabled={busy} onClick={() => void run({ offset: next })}>Load more changed files</button>}
            {capture && capture.session === currentSession() && <button type="button" disabled={busy} onClick={() => {
                if (capture.session !== currentSession()) return;
                setAttachment(onContext?.(capture.item) ? 'Added to context.' : CONTEXT_FULL);
            }}>Add current result to context</button>}
            {attachment && <p role="status">{attachment}</p>}
        </> : !busy && !problem && (screen === 'trail' && !selected
            ? <p>Choose a folder to see its recorded sessions.</p>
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

function matchesImpactScope(value: unknown, binding: import('../searchScope').ReturnedScopeBinding): boolean {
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
