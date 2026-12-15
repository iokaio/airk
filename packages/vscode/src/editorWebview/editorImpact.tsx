// SPDX-License-Identifier: Apache-2.0
// Impact on the Evidence page of the VS Code Workbench. Git in VS Code says what changed. Where it cannot, the person
// pastes the changed paths or a diff. The extension host makes each read and holds the place of every row.
import { h, type ComponentChildren, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { impactResultComponents, type ImpactTask } from '../../../ui/src/workbench/impactResult';
import type { SearchState } from '../workbench/contracts';

const element = (tag: string, props: Record<string, unknown> | null, ...children: ComponentChildren[]) => h(tag, props, ...children);
const { ImpactResult } = impactResultComponents<ComponentChildren>(element);
const TASKS: readonly (readonly [ImpactTask, string])[] = [['impact', 'Impact candidates'], ['changes', 'Changed files'], ['tests', 'Test candidates']];
/** A list of paths has none of these lines, and a diff has at least one. */
const isDiff = (text: string) => /^(?:diff --git |--- |\+\+\+ |@@ )/m.test(text);
type Send = (message: Record<string, unknown>) => void;

export function useEditorImpact({ state, send, indexes, blocked }: {
  state: SearchState; send: Send; indexes: readonly { id: string; name: string }[]; blocked?: { why: string; action?: ComponentChildren };
}) {
  const [shown, show] = useState(false);
  const [task, setTask] = useState<ImpactTask>('impact');
  const [folder, setFolder] = useState('');
  const [text, setText] = useState('');
  const [paste, setPaste] = useState(false);
  const heading = useRef<HTMLHeadingElement | null>(null);
  const { impact } = state, { failure, view, busy } = impact ?? {};
  useLayoutEffect(() => {
    if (failure?.paste) setPaste(true);
    else if (view && !busy && !failure && !impact!.asked.pasted) setPaste(false);
  }, [impact]);
  useLayoutEffect(() => { if (shown) heading.current?.focus(); }, [shown]);

  // The only folder needs no choice.
  const index = indexes.find(row => row.id === folder) ?? (indexes.length === 1 ? indexes[0] : undefined);
  const read = (input?: { format: 'paths' | 'diff'; text: string }) => { if (index && !busy) send({ type: 'impact.read', task, index: index.id, ...(input && { input }) }); };
  const opening = Object.entries(impact?.rows ?? {}).find(([, row]) => row.openingFile)?.[0];
  const unopened = Object.values(impact?.rows ?? {}).map(row => row.problems?.file?.message).filter(Boolean);
  const off = !!blocked || !index || !!busy;

  return {
    shown, open: (pasted = false) => { if (pasted) setPaste(true); show(true); }, close: () => show(false),
    page: (back: () => void): JSX.Element => <section class="wk-card project-impact" aria-label="Impact and agent facts">
      <h2 ref={heading} tabIndex={-1}>Impact and agent facts</h2>
      {blocked ? <div class="coverage" role="status"><span>{blocked.why}</span>{blocked.action}</div> : null}
      {failure ? <div class={failure.paste || failure.settings ? 'coverage' : 'alert'} role="alert"><p>{failure.message}{failure.reason ? ' ' + failure.reason : ''}{view ? ' The earlier result is still shown.' : ''}</p></div> : null}
      <form onSubmit={event => { event.preventDefault(); if (!paste) read(); else if (text.trim()) read({ format: isDiff(text) ? 'diff' : 'paths', text }); }}>
        <fieldset class="project-impact-fields" aria-label="Impact inputs">
          <label>Task <select value={task} onChange={event => setTask(event.currentTarget.value as ImpactTask)}>
            {TASKS.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select></label>
          <label>Folder <select value={index?.id ?? ''} disabled={!indexes.length} onChange={event => { setFolder(event.currentTarget.value); setPaste(false); }}>
            {indexes.length !== 1 && <option value="">{indexes.length ? 'Choose a folder' : 'No folders selected'}</option>}
            {indexes.map(row => <option key={row.id} value={row.id}>{row.name}</option>)}</select></label>
          {paste ? <label>Changed paths or diff <textarea rows={5} value={text} aria-describedby="impact-paste-help" onInput={event => setText(event.currentTarget.value)} /></label> : null}
          {paste ? <p class="muted" id="impact-paste-help">Enter one path on each line, or a Git diff.</p> : null}
        </fieldset>
        <div class="row-actions">
          <button type="submit" class="wk-primary" disabled={off || paste && !text.trim()}>{!paste ? 'Review working tree' : task === 'impact' ? 'Read impact' : 'Review changes'}</button>
          {paste ? <button type="button" disabled={off} onClick={() => read()}>Review working tree</button> : null}
          <button type="button" onClick={back}>Back to Evidence</button>
        </div>
      </form>
      {busy ? <p role="status">{busy === 'more' ? 'Reading more changed files…' : `Reading the changes in ${impact!.asked.folder || index?.name || 'the folder'}…`}</p> : null}
      {view && impact?.shown ? <>
        <p class="loc">{impact.shown.folder} · {view.files.length === 1 ? view.files[0].path : `${view.files.length} changed files`}{impact.shown.pasted ? ' · pasted changes' : ' · working tree'}</p>
        {view.files.length ? ImpactResult({ view, opening, open: source => send({ type: 'open', id: source.key }) }) : <p role="status">{view.status}</p>}
        {impact.settings ? <button type="button" class="wk-link" onClick={() => send({ type: 'management.open', screen: 'agents' })}>Open Agents in Management</button> : null}
        {unopened.map(message => <p role="alert" key={message}>{message}</p>)}
        <div class="row-actions">
          {impact.more ? <button type="button" disabled={!!busy} onClick={() => send({ type: 'impact.next' })}>Load more changed files</button> : null}
          {impact.attach?.ready ? <button type="button" disabled={!!busy} onClick={() => send({ type: 'impact.attach' })}>Add current result to context</button> : null}
          {impact.attach ? <button type="button" onClick={() => send({ type: 'impact.export' })}>Export this result</button> : null}
        </div>
        {impact.attach && !impact.attach.ready ? <p role="status">This page exceeds the evidence item limit. Narrow the read to attach its result.</p>
          : impact.attach?.message ? <p role="status">{impact.attach.message}</p> : null}
      </> : null}
      {failure?.settings ? <button type="button" class="wk-link" onClick={() => send({ type: 'management.open', screen: 'agents' })}>Open Agents in Management</button> : null}
      <button type="button" class="wk-link" disabled={!!blocked} onClick={() => send({ type: 'impact.open' })}>Other agent facts and run activity…</button>
    </section>,
  };
}
