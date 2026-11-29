// SPDX-License-Identifier: Apache-2.0
import { Notice, noticeKey } from './notices';
import { useEffect, useState } from 'preact/hooks';
import { CitationCheckView, InspectView } from '../explorerContracts';
import { request } from './api';
import { CompleteNativeResponse, Facts } from './components';
import { OpenButton, useAsync } from './facts';
import { ago, observed, shortToken } from './format';
import type { ScreenProps } from './workspaces';
import { navigationFilters } from '../explorerDrafts';

const LIVE_CLASS: Record<string, string> = { matches_index: 'ok', changed_since_index: 'warn', not_saved: 'warn', missing: 'error', unchecked: 'info', outside_workspace: 'info' };

export function InspectorScreen(props: ScreenProps) {
    const [selectedInsteadOf, setSelectedInsteadOf] = useState<string>();
    const [refresh, setRefresh] = useState(0);
    const ref = props.inspectRef !== selectedInsteadOf ? props.inspectRef : undefined;
    const target = ref ?? props.state.sourceFile;
    const [view, setView] = useState<{ target?: string; value?: InspectView; busy?: boolean; error?: string }>({});
    useEffect(() => {
        let current = true;
        setView({ target, busy: !!target });
        if (target) {
            void request<InspectView>('evidence.inspect', ref ? { ref } : {}).then(
                value => { if (current) { setView({ target, value }); } },
                failure => { if (current) { setView({ target, error: failure instanceof Error ? failure.message : String(failure) }); } },
            );
        }
        return () => { current = false; };
    }, [ref, target, refresh]);
    return (
        <div>
            <section class="card" aria-label="How to use Inspector">
                <h2>Inspect a file or a search citation</h2>
                <p>The source file in the header is used by Code › Outline and this Inspector. Search has its own query and scope; choosing a file above does not run or filter a search.</p>
                <ol>
                    <li>For a file: choose it above, then use <strong>Inspect selected file</strong>. Its indexed record loads automatically here when no citation is selected.</li>
                    <li>For search evidence: open <strong>Search</strong>, run a query, then choose <strong>Inspect</strong> on a result. Facts in Code or Documents and checked citations in Evidence › Checker also offer Inspect.</li>
                    <li>Read the saved-file comparison below. <strong>Open source</strong> opens the displayed file or cited lines in the editor.</li>
                </ol>
                <p class="muted">Inspector shows index metadata and whether saved bytes match it. It does not display the file contents or establish that the code is correct. Unsaved editor changes are not indexed.</p>
                <button type="button" class="ghost" onClick={() => props.go({ workspace: 'search', tab: 'query' })}>Search for evidence</button>
            </section>
            <div class="actions">
                <button type="button" disabled={view.busy || !props.state.sourceFile} onClick={() => { setSelectedInsteadOf(props.inspectRef); setRefresh(value => value + 1); }}>Inspect selected file</button>
                <span class="muted">{props.state.sourceFile ? <>Selected file: <code class="path">{props.state.sourceFile}</code></> : 'Choose a source file in the header to enable this action.'}</span>
            </div>
            {target && <p class="muted">{ref ? 'Inspecting a citation selected from a result. To return to the header’s file, use Inspect selected file.' : 'Inspecting the source file selected in the header.'}</p>}
            {!target && <p class="callout">Choose a source file above to inspect its indexed record, or go to Search and choose Inspect on a result.</p>}
            {view.busy && <p class="muted">Reading the indexed record…</p>}
            {view.error && <Notice noticeKey={noticeKey("evidence-error", view.error)} role="alert"><p>{view.error}</p></Notice>}
            {view.target === target && view.value && (
                <article class="card">
                    <div class="hit-head">
                        <code class="path">{view.value.path}:{view.value.startLine}{view.value.endLine !== view.value.startLine ? `–${view.value.endLine}` : ''}</code>
                        <span class={`pill ${LIVE_CLASS[view.value.live] ?? 'info'}`}>{view.value.live.replaceAll('_', ' ')}</span>
                        <span class="spacer" /><OpenButton ref_={view.value.ref} />
                    </div>
                    <p>{view.value.liveMessage}</p>
                    {view.value.nativeFailure && <p class="callout" role="alert">The native read failed its requested verification requirements. The complete attempted result is retained below.</p>}
                    {view.value.sourceVerification && <details><summary>Dated native source check</summary><pre>{JSON.stringify(view.value.sourceVerification, null, 2)}</pre></details>}
                    {view.value.legacySavedEvidence && <>
                        <p class="callout">{view.value.legacyAvailabilityMessage}</p>
                        <details><summary>Saved predecessor evidence</summary><pre>{JSON.stringify(view.value.legacySavedEvidence, null, 2)}</pre></details>
                    </>}
                    <CompleteNativeResponse value={view.value.nativeResult} />
                    <Facts rows={[
                        ['Publication', <span title={view.value.publication}>{shortToken(view.value.publication)}</span>],
                        ['Indexed content hash', <code>{view.value.contentHash}</code>],
                        ['Language · parse', `${observed(view.value.language)} · ${observed(view.value.parseStatus)}`],
                        ['Extraction · line basis', `${observed(view.value.extractionMethod)} · ${observed(view.value.lineBasis)}`],
                        ['Indexed lines · bytes', `${observed(view.value.indexedLines)} · ${observed(view.value.sourceBytes)}`],
                        ['Chunks · facts', `${observed(view.value.chunks)} · ${observed(view.value.facts)}`],
                        ['Source root', <code class="path">{view.value.sourceRoot ?? 'not observed'}</code>],
                    ]} />
                    <p class="muted">A match records saved-byte agreement during the displayed native observation interval. Later changes and code behavior need their own checks.</p>
                </article>
            )}
        </div>
    );
}

const STATUS_CLASS: Record<string, string> = { valid: 'ok', changed_since_index: 'warn', not_saved: 'warn', line_out_of_range: 'error', not_found: 'error', missing: 'error', outside_collection: 'error', unchecked: 'warn' };

export function CheckerScreen(props: ScreenProps) {
    const [text, setText] = useState(navigationFilters(props, 'evidence/checker').text ?? '');
    const view = useAsync<CitationCheckView>();
    return (
        <div>
            <form onSubmit={event => { event.preventDefault(); if (text.trim()) { void view.run(() => request<CitationCheckView>('evidence.check', { text })); } }}>
                <label class="block">Paste an agent report, plan or PR description
                    <textarea rows={8} value={text} maxLength={65536} placeholder="Citations like src/auth/session.ts:84-103 or docs/spec.md#L3-L9"
                        onInput={event => setText((event.target as HTMLTextAreaElement).value)} />
                </label>
                <button type="submit" disabled={view.busy || !text.trim()}>{view.busy ? 'Checking…' : 'Check citations'}</button>
            </form>
            <p class="muted">Supported forms: <code>path:line</code>, <code>path:start-end</code>, <code>path#Lx-Ly</code>. Prose without citations is unsupported, never a pass.</p>
            {view.error && <Notice noticeKey={noticeKey("evidence-error", view.error)} role="alert"><p>{view.error}</p></Notice>}
            {view.value && !view.value.supported && <p class="callout">No supported citation was found. Nothing was verified.</p>}
            {view.value && view.value.supported && (
                <div class="table-wrap">
                    <p class="result-meta"><strong>{view.value.citations.length} citations checked</strong>{view.value.limited ? ' · more were present and not checked' : ''}
                        {' · '}publication <span title={view.value.publication}>{shortToken(view.value.publication)}</span></p>
                    <table class="grid">
                        <thead><tr><th scope="col">Citation</th><th scope="col">Result</th><th scope="col">Detail</th><th scope="col"><span class="sr-only">Actions</span></th></tr></thead>
                        <tbody>{view.value.citations.map((entry, index) => (
                            <tr key={`${entry.text}-${index}`}>
                                <th scope="row"><code class="path">{entry.path}:{entry.startLine}{entry.endLine !== entry.startLine ? `–${entry.endLine}` : ''}</code></th>
                                <td><span class={`pill ${STATUS_CLASS[entry.status] ?? 'info'}`}>{entry.status.replaceAll('_', ' ')}</span></td>
                                <td>{entry.message}</td>
                                <td class="actions">{entry.ref && <><button type="button" class="ghost" onClick={() => props.inspect(entry.ref!)}>Inspect</button><OpenButton ref_={entry.ref} /></>}</td>
                            </tr>
                        ))}</tbody>
                    </table>
                    {!!view.value.sourceVerifications?.length && <details><summary>Dated native source checks</summary><pre>{JSON.stringify(view.value.sourceVerifications, null, 2)}</pre></details>}
                </div>
            )}
        </div>
    );
}
