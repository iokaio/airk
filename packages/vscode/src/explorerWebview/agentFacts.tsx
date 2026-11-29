// SPDX-License-Identifier: Apache-2.0
// Step 5.2: the facts AIRK gives agents, for people. Code › Outline shows, for the chosen source file or
// one of its outline rows, the tests that cover it and what belongs with it, and the map of the current
// index; Management › Agents shows the client sessions AIRK tracks. Each read goes through the host's
// `airkctl tools call` like every other read; the view is the shared one (../agentFacts.ts), so the
// Workbench shows the same fields and cut notices. Native text is rendered as escaped Preact text.
import { useEffect, useState } from 'preact/hooks';
import { MAP_FOCI, type AgentFactView, type MapFocus, type RelatedPurpose } from '../agentFacts';
import { AgentFacts } from './agentFactsView';
import type { FactItemView } from '../explorerContracts';
import { request } from './api';
import { useAsync } from './facts';
import { Notice, noticeKey } from './notices';
import type { ScreenProps } from './workspaces';

export interface AgentFactsRun { readonly value?: AgentFactView; readonly error?: string; readonly busy: boolean; run(work: () => Promise<AgentFactView>): Promise<void> }
/** One shared result for the file panel and the outline-row buttons. */
export function useAgentFacts(): AgentFactsRun { return useAsync<AgentFactView>(); }

const readable = (props: ScreenProps) => props.state.trusted && props.state.nativeExecutionEnabled !== false && (props.state.connection === 'ready' || props.state.connection === 'degraded');

/** Buttons of one outline row: the tests that cover that definition and what belongs with it. */
export function AgentRowActions(props: { item: FactItemView; facts: AgentFactsRun }) {
    const { item, facts } = props;
    if (!item.ref) { return null; }
    return <>
        {item.name && <button type="button" class="ghost" disabled={facts.busy} title="The tests that cover this definition"
            onClick={() => { void facts.run(() => request<AgentFactView>('agent.tests', { ref: item.ref!, symbol: item.name })); }}>Tests</button>}
        <button type="button" class="ghost" disabled={facts.busy} title="What belongs with this definition"
            onClick={() => { void facts.run(() => request<AgentFactView>('agent.related', { ref: item.ref! })); }}>Related</button>
    </>;
}

/** The chosen file's agent facts and the index's session map. */
export function AgentFilePanel(props: ScreenProps & { facts: AgentFactsRun }) {
    const { facts } = props, file = props.state.sourceFile;
    const [symbol, setSymbol] = useState(''), [change, setChange] = useState(''), [purpose, setPurpose] = useState<RelatedPurpose>('change'), [detail, setDetail] = useState(false);
    const [focus, setFocus] = useState<MapFocus>('full');
    const ready = readable(props);
    const name = symbol.trim();
    return (
        <section class="agent-panel" aria-label="What AIRK gives agents">
            <h2>What AIRK gives agents</h2>
            <p class="muted">The same reads agents and hooks make: covering tests, what belongs together, and the session map. They come from the saved index and are checked against the working files.</p>
            <form class="search-form" onSubmit={event => { event.preventDefault(); }}>
                <label class="grow">Symbol (optional)<input value={symbol} maxLength={512} placeholder="A name the file defines, e.g. refreshSession" onInput={event => setSymbol((event.target as HTMLInputElement).value)} /></label>
                <button type="button" disabled={facts.busy || !ready || !file} title={file ? `Tests that cover ${file}${name ? ` · ${name}` : ''}` : 'Choose a source file above'}
                    onClick={() => { void facts.run(() => request<AgentFactView>('agent.tests', name ? { symbol: name } : {})); }}>Covering tests</button>
                <label class="check"><input type="checkbox" checked={purpose === 'trace'} onChange={event => setPurpose((event.target as HTMLInputElement).checked ? 'trace' : 'change')} /> Call path</label>
                <label class="check"><input type="checkbox" checked={detail} onChange={event => setDetail((event.target as HTMLInputElement).checked)} /> Detail</label>
                <button type="button" disabled={facts.busy || !ready || !file && !name} title="Definition, callers, callees, configuration, documents and tests"
                    onClick={() => { void facts.run(() => request<AgentFactView>('agent.related', { ...(name ? { symbol: name } : {}), purpose, ...(detail ? { detail: true } : {}) })); }}>Related code</button>
            </form>
            <form class="search-form" onSubmit={event => { event.preventDefault(); if (change.trim()) { void facts.run(() => request<AgentFactView>('agent.related', { change: change.trim(), purpose, ...(detail ? { detail: true } : {}) })); } }}>
                <label class="grow">Or describe a change<input value={change} maxLength={1024} placeholder="One or two sentences: what is to be changed" onInput={event => setChange((event.target as HTMLInputElement).value)} /></label>
                <button type="submit" disabled={facts.busy || !ready || !change.trim()}>Related to this change</button>
            </form>
            <form class="search-form" onSubmit={event => { event.preventDefault(); void facts.run(() => request<AgentFactView>('agent.map', { focus })); }}>
                <label>Session map for<select value={focus} onChange={event => setFocus((event.target as HTMLSelectElement).value as MapFocus)}>
                    {MAP_FOCI.map(value => <option key={value} value={value}>{value === 'full' ? 'full (session start)' : value === 'components' ? 'components (explorer sub-agent)' : 'testing (sub-agent that changes code)'}</option>)}
                </select></label>
                <button type="submit" disabled={facts.busy || !ready}>Show session map</button>
            </form>
            <p class="muted">{file ? <>Reads about <code>{file}</code> unless a symbol is typed.</> : 'Choose a source file above to read its tests and related code; the session map needs none.'}</p>
            {facts.busy && <p role="status">Reading…</p>}
            {facts.error && <Notice noticeKey={noticeKey('agent-facts-error', facts.error)} role="alert"><p>{facts.error}</p></Notice>}
            {facts.value && <AgentFacts view={facts.value} />}
        </section>
    );
}

/** Management › Agents: the client sessions AIRK is tracking and what each was given. Reading only; clearing stays `airkctl agents sessions --clear`. */
export function TrackedSessions(props: ScreenProps) {
    const sessions = useAsync<AgentFactView>();
    const ready = readable(props);
    const read = () => sessions.run(() => request<AgentFactView>('work.sessions', {}));
    useEffect(() => { if (ready) { void read(); } }, [ready]);
    return (
        <article class="card tracked-sessions">
            <div class="section-head"><h2>Tracked sessions</h2>
                <button type="button" class="ghost" disabled={sessions.busy || !ready} onClick={() => { void read(); }}>Refresh sessions</button></div>
            <p class="muted">The agent sessions AIRK's hooks are tracking, and what each was given (the map, tests, related code). This is read only; to clear them, run <code>airkctl agents sessions --clear</code>.</p>
            {sessions.busy && <p role="status">Reading sessions…</p>}
            {sessions.error && <Notice noticeKey={noticeKey('tracked-sessions-error', sessions.error)} role="alert"><p>{sessions.error}</p></Notice>}
            {sessions.value && <AgentFacts view={sessions.value} />}
        </article>
    );
}
