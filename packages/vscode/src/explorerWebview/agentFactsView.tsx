// SPDX-License-Identifier: Apache-2.0
// One renderer of the agent facts for the Explorer and the Workbench (step 5.2). Every string below is
// index or service text; it is only ever a Preact text node, never markup. The complete native
// response stays one disclosure away, and every cut the reply reports is stated above the rows.
import type { AgentFactView } from '../agentFacts';

export function AgentFacts(props: { view: AgentFactView }) {
    const { view } = props;
    return (
        <section class="agent-facts" aria-label={view.headline}>
            <h3>{view.headline}</h3>
            <p class="muted agent-facts-source">{view.source}{view.schema ? ` · ${view.schema}` : ''}</p>
            {view.error && <p class="callout warning" role="alert"><strong>{view.error.code ?? 'error'}</strong>{view.error.message ? `: ${view.error.message}` : ''}</p>}
            {view.cuts.map(cut => <p key={cut} class="callout warning" role="status">{cut}</p>)}
            {view.facts.length > 0 && <dl class="agent-facts-list">{view.facts.map(fact => <div key={fact.label}><dt>{fact.label}</dt><dd>{fact.value}</dd></div>)}</dl>}
            {view.note && <p class="note" role="note">{view.note}</p>}
            {view.text !== undefined && <pre class="agent-map-text">{view.text}</pre>}
            {!view.error && view.sections.map(section => (
                <section key={section.title} class="agent-facts-section">
                    <h4>{section.title} <span class="muted">({section.rows.length})</span></h4>
                    {!section.rows.length && section.empty && <p class="muted">{section.empty}</p>}
                    <ol class="hits">{section.rows.map((row, index) => (
                        <li key={`${row.title}-${index}`} class="hit card">
                            <div class="hit-head">
                                <code class="path">{row.title}</code>
                                {row.tags.map(tag => <span key={tag} class="tag">{tag}</span>)}
                            </div>
                            {row.location && row.location !== row.title && <p class="muted"><code>{row.location}</code></p>}
                            {row.lines.map(line => <p key={line} class="source-text">{line}</p>)}
                        </li>
                    ))}</ol>
                </section>
            ))}
            <details class="complete-native"><summary>Complete native response</summary>
                <p class="muted">Requested: <code>{JSON.stringify(view.requested)}</code></p>
                <pre>{JSON.stringify(view.nativeResult, null, 2)}</pre>
            </details>
        </section>
    );
}
