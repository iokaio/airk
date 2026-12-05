// SPDX-License-Identifier: Apache-2.0
import { Notice, noticeKey } from './notices';
import catalog from 'airk-explorer-help';
import { h, type ComponentChildren, type VNode } from 'preact';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { ABOUT_LINKS, EngineHelpView } from '../explorerContracts';
import { parseRoute } from '../explorerRoutes';
import { request } from './api';
import type { ScreenProps } from './workspaces';
import { SharedPilotPane } from './pilotPane';
import { HELP_STARTING_TASKS, helpStartingTopic } from '../../../ui/src/helpRoute';
import { counted } from '../../../ui/src/searchCounts';
import { helpExcerpt, helpScore } from '../../../ui/src/helpSearch';
import { blocks, helpSections, type Block } from '../../../ui/src/helpMarkdown';
import { helpToolPresentation, renderHelpNode } from '../../../ui/src/helpToolPresentation';

/** Inline `code` and **bold** only; everything renders as text, never HTML. */
function inline(text: string): ComponentChildren[] {
    return text.split(/(`[^`]+`|\*\*[^*]+\*\*)/).filter(Boolean).map((part, index) =>
        part.startsWith('`') ? <code key={index}>{part.slice(1, -1)}</code> : part.startsWith('**') ? <strong key={index}>{part.slice(2, -2)}</strong> : part);
}

/** Shared safe block parser; text and inline spans use this host's Preact runtime. */
export function Markdown(props: { text: string }) {
    return <MarkdownBlocks values={blocks(props.text)} />;
}
function MarkdownBlocks(props: { values: readonly Block[] }) {
    const sections = helpSections(props.values);
    return <div class="markdown">{props.values.map(block => {
        switch (block.kind) {
            case 'heading': {
                const Tag = block.level === 1 ? 'h2' : 'h3';
                return <Tag data-help-section={sections.get(block)} tabIndex={-1}>{inline(block.text)}</Tag>;
            }
            case 'para': return <p>{inline(block.text)}</p>;
            case 'code': return <pre class="log">{block.text}</pre>;
            case 'list': {
                const items = block.items.map(item => <li>{inline(item.text)}<MarkdownBlocks values={item.children} /></li>);
                return block.ordered ? <ol start={block.start}>{items}</ol> : <ul>{items}</ul>;
            }
            case 'table': return <div class="help-table"><table><thead><tr>{block.headers.map(cell => <th>{inline(cell)}</th>)}</tr></thead>
                <tbody>{block.rows.map(row => <tr>{row.map(cell => <td>{inline(cell)}</td>)}</tr>)}</tbody></table></div>;
        }
    })}</div>;
}

export { helpScore } from '../../../ui/src/helpSearch';

export function HelpScreen(props: ScreenProps) {
    const [query, setQuery] = useState('');
    const [bundledTool, setBundledTool] = useState('');
    const [area, setArea] = useState('');
    const [referenceType, setReferenceType] = useState<'topic' | 'command' | 'tool'>('tool');
    const [reference, setReference] = useState('airk_search');
    const [lastQuery, setLastQuery] = useState<{ topic?: string; command?: string; tool?: string }>({});
    const [linkError, setLinkError] = useState<string>();
    const [selected, setSelected] = useState<(typeof catalog.topics)[number]>(catalog.topics.find(topic => topic.id.replaceAll('.', '-') === props.route.focus) ?? catalog.topics.find(topic => topic.route === 'help') ?? catalog.topics[0]);
    const search = useRef<HTMLInputElement>(null), article = useRef<HTMLElement>(null), previousTopic = useRef(selected.id);
    const [taskSelection, setTaskSelection] = useState(0);
    const previousTaskSelection = useRef(0);
    useLayoutEffect(() => {
        if (previousTopic.current === selected.id && previousTaskSelection.current === taskSelection) return;
        previousTopic.current = selected.id;
        previousTaskSelection.current = taskSelection;
        article.current?.focus(); article.current?.scrollIntoView({ block: 'start' });
    }, [selected.id, taskSelection]);
    const [engine, setEngine] = useState<{ value?: EngineHelpView; error?: string; busy: boolean }>({ busy: false });
    const [showEngine, setShowEngine] = useState(false);
    const referenceEpoch = useRef(0);
    const closeReference = () => { referenceEpoch.current++; setShowEngine(false); setEngine({ busy: false }); };
    useEffect(() => () => { referenceEpoch.current++; }, []);
    useLayoutEffect(() => {
        const topic = props.route.focus ? catalog.topics.find(entry => entry.id.replaceAll('.', '-') === props.route.focus) : catalog.topics.find(entry => entry.route === 'help');
        if (topic) { setSelected(topic); setQuery(''); setArea(''); closeReference(); }
    }, [props.route.focus]);
    const topics = useMemo(() => catalog.topics.filter(topic => !area || topic.area === area).map(topic => ({ topic, score: query.trim() ? helpScore(topic, query) : 1 }))
        .filter(entry => entry.score > 0).sort((a, b) => b.score - a.score || a.topic.id.localeCompare(b.topic.id)).map(entry => entry.topic), [query, area]);
    const loadEngine = async (query: { topic?: string; command?: string; tool?: string }, startLine = 1) => {
        const epoch = ++referenceEpoch.current;
        setLastQuery(query); setShowEngine(true); setEngine({ busy: true });
        try { const value = await request<EngineHelpView>('help.engine', { ...query, startLine }); if (epoch === referenceEpoch.current) { setEngine({ value, busy: false }); } }
        catch (failure) { if (epoch === referenceEpoch.current) { setEngine({ error: failure instanceof Error ? failure.message : String(failure), busy: false }); } }
    };
    const openEngine = (topic?: string) => loadEngine(topic ? { topic } : {});
    const openLink = async (destination: string) => {
        setLinkError(undefined);
        try { const reply = await request<{ opened: boolean }>('help.openExternal', { destination }); if (!reply.opened) { setLinkError('The browser could not open this link. Use the address shown in About AIRK.'); } }
        catch (failure) { setLinkError(failure instanceof Error ? failure.message : String(failure)); }
    };
    const route = selected.route ? parseRoute(selected.route) : undefined;
    return (
        <div class="help">
            <aside class="help-index">
                <h2>Find a guide</h2>
                <p>Bundled guidance for index setup, agent connections and missing results. Available without a service connection.</p>
                <div class="chips" aria-label="Help starting tasks">{HELP_STARTING_TASKS.map(([id,label])=>{
                    const topic=helpStartingTopic(catalog.topics,id);
                    return <button type="button" class="chip" disabled={!topic} key={id} onClick={()=>{if(topic){setTaskSelection(count=>count+1);setSelected(topic);setQuery('');setArea('');closeReference();}}}>{label}</button>;
                })}</div>
                <input ref={search} value={query} maxLength={256} aria-label="Search help" placeholder="Search guides and command reference" onInput={event => setQuery((event.target as HTMLInputElement).value)} />
                <label>Area <select value={area} onChange={event => setArea((event.target as HTMLSelectElement).value)}><option value="">All topics</option>
                    {[...new Set(catalog.topics.map(topic => topic.area))].sort().map(value => <option key={value} value={value}>{value}</option>)}</select></label>
                <p class="muted" role="status">{counted(topics.length, 'matching topic')}</p>
                <div class="chips" aria-label="Help starting points">{['role-developer', 'role-tester', 'role-architect', 'role-writer', 'indexing-choices', 'document-types', 'assistance-tools', 'agent-handoffs', 'recovering-errors', 'about-airk'].map(id => {
                    const topic = catalog.topics.find(entry => entry.id === id);
                    return topic && <button type="button" class="chip" key={id} onClick={() => { setSelected(topic); setQuery(''); setArea(''); closeReference(); }}>{topic.title}</button>;
                })}</div>
                <ul>{topics.map(topic => (
                    <li key={topic.id}><button type="button" class={topic.id === selected.id ? 'link current' : 'link'} onClick={() => { setSelected(topic); closeReference(); }}>
                        {topic.title}{topic.applicability !== 'implemented' && <span class="tag">planned</span>}</button>
                        {query.trim() && <p class="muted">{topic.area} · Preview: {helpExcerpt(topic.body, query)}</p>}</li>
                ))}</ul>
                {!topics.length && <p class="muted">No bundled topic matches. Try fewer words or choose a role above.</p>}
                <button type="button" class="ghost" disabled={!props.state.trusted || !props.state.selectedProject} onClick={() => { void openEngine(); }}>Live AIRK engine reference</button>
                <form onSubmit={event => { event.preventDefault(); if (reference.trim()) { void loadEngine({ [referenceType]: reference.trim() }); } }}>
                    <label>Live reference type<select value={referenceType} onChange={event => setReferenceType((event.target as HTMLSelectElement).value as 'topic' | 'command' | 'tool')}>
                        <option value="tool">MCP tool schema</option><option value="command">CLI command help</option><option value="topic">Engine topic</option></select></label>
                    <label>Exact name<input value={reference} maxLength={referenceType === 'command' ? 160 : 128} placeholder="airk_search, collections extraction detail, or indexing" onInput={event => setReference((event.target as HTMLInputElement).value)} /></label>
                    <button type="submit" class="ghost" disabled={engine.busy || !reference.trim() || !props.state.trusted || !props.state.selectedProject}>Read live reference</button>
                </form>
                <p class="muted">Bundled Explorer and engine guidance {catalog.extensionVersion}. Available offline; live reference needs an authorized project connection.</p>
            </aside>
            <article ref={article} tabIndex={-1} class="help-topic">
                <details><summary>Bundled public tool reference</summary>
                    <label>Tool<select value={bundledTool} onChange={event => setBundledTool(event.currentTarget.value)}><option value="">Choose a tool</option>
                        {catalog.tools.map(tool => <option key={tool.name} value={tool.name}>{tool.name}</option>)}</select></label>
                    {catalog.tools.filter(tool => tool.name === bundledTool).map(tool => renderHelpNode<VNode>((tag, children) => h(tag, null, ...children), helpToolPresentation(tool)))}
                </details>
                <SharedPilotPane state={props.state} read={{ kind: 'help-topic', topic: selected.id.startsWith('engine.') ? selected.id.slice(7) : selected.relatedAirkHelp[0] ?? '', startLine: 1 }} />
                {showEngine ? (
                    <section>
                        {engine.busy && <p class="muted">Reading airk_help…</p>}
                        {engine.error && <Notice noticeKey={noticeKey("help-error", engine.error)} role="alert"><p>{engine.error} Bundled guidance remains available below.</p></Notice>}
                        {engine.value && <>
                            <p class="muted">AIRK engine help · {engine.value.topic}{engine.value.version ? ` · runtime ${engine.value.version}` : ''}</p>
                            <h2>{engine.value.title}</h2>
                            <pre class="log">{engine.value.content}</pre>
                            <p class="muted">{engine.value.tool ?? engine.value.command ?? engine.value.topic} · from line {engine.value.startLine ?? 1}</p>
                            {engine.value.nextLine ? <button type="button" class="ghost" disabled={engine.busy} onClick={() => { void loadEngine(lastQuery, engine.value!.nextLine); }}>Next page</button>
                                : engine.value.truncated && <p class="muted">The runtime reported incomplete help without a continuation. Check its version and retry.</p>}
                            {(engine.value.startLine ?? 1) > 1 && <button type="button" class="ghost" onClick={() => { void loadEngine(lastQuery); }}>First page</button>}
                            {engine.value.topics.length > 0 && <div class="chips">{engine.value.topics.map(topic => (
                                <button type="button" class="chip" key={topic.id} onClick={() => { void openEngine(topic.id); }}>{topic.title}</button>
                            ))}</div>}
                        </>}
                        <button type="button" class="ghost" onClick={closeReference}>Back to {selected.title}</button>
                    </section>
                ) : (
                    <section>
                        <p class="muted">{selected.area} · bundled {catalog.extensionVersion} · {selected.applicability === 'implemented' ? 'available in this version' : 'planned; not built in this version'}</p>
                        {selected.id.startsWith('workbench-') ? <nav aria-label="Guide sections">{[...helpSections(blocks(selected.body))]
                            .filter(([heading]) => heading.level > 1)
                            .map(([heading, section]) => <button type="button" class="link" key={section}
                                onClick={() => article.current?.querySelector<HTMLElement>(`[data-help-section="${section}"]`)?.focus()}>{heading.text}</button>)}</nav> : null}
                        <Markdown text={selected.body} />
                        <button type="button" class="ghost" onClick={()=>{search.current?.focus();search.current?.scrollIntoView({block:'start'});}}>Back to guides</button>
                        {selected.id === 'about-airk' && <nav class="actions" aria-label="AIRK public links">{Object.entries(ABOUT_LINKS).map(([destination, link]) =>
                            <button type="button" class="ghost" key={destination} onClick={() => { void openLink(destination); }}>{link.title} ↗</button>)}</nav>}
                        {linkError && <p role="alert">{linkError}</p>}
                        <div class="actions">
                            {route && selected.applicability === 'implemented' && <button type="button" onClick={() => props.go(route)}>Open this screen</button>}
                            {selected.relatedAirkHelp.filter(id => selected.id !== `engine.${id}`).map(id => <button type="button" class="ghost" key={id} onClick={() => { const topic = catalog.topics.find(entry => entry.id === `engine.${id}`); if (topic) { setSelected(topic); } }}>Engine guide: {id}</button>)}
                            {selected.relatedAirkHelp.map(id => <button type="button" class="ghost" key={`live-${id}`} disabled={!props.state.trusted || !props.state.selectedProject} onClick={() => { void openEngine(id); }}>Live reference: {id}</button>)}
                        </div>
                    </section>
                )}
            </article>
        </div>
    );
}
