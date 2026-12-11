// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { indexedVersion } from '../../ui/src/workbench/search';
import { readableScreenContext } from '../../ui/src/workbench/roleReview';
import { workbenchPresentation } from './WorkbenchPresentation';
import { useRef, useState } from 'preact/hooks';
import type { EvidenceDraft } from '../../contracts-gen/i3';
import { evidenceState, evidenceText, textBytes, trimSelection, type ContextItem } from '../../ui/src/workbench/composeDraft';

function ContextRow(props: { item: ContextItem; disabled: boolean; onChange(evidence: EvidenceDraft): void }): JSX.Element {
  const { item, onChange, disabled } = props;
  const evidence = item.evidence;
  const [mode, setMode] = useState<'trim' | 'edit'>();
  const [replacement, replace] = useState('');
  const [problem, setProblem] = useState('');
  const original = useRef<HTMLTextAreaElement>(null);
  const patch = (next: Partial<EvidenceDraft>) => onChange({ ...evidence, ...next });
  function trim() {
    const area = original.current;
    if (!area) return;
    const edit = trimSelection(evidence.original_text, area.selectionStart, area.selectionEnd);
    if (!edit) { setProblem('Select text in the original excerpt.'); area.focus(); return; }
    patch({ edit });
    setProblem('');
    setMode(undefined);
  }
  function save() {
    if (textBytes(replacement) > 65536) { setProblem('The edited excerpt exceeds 65,536 bytes.'); return; }
    patch({ edit: { replace: replacement } });
    setProblem('');
    setMode(undefined);
  }
  const lines = evidence.lines;
  const screen = 'screen_context' in evidence.origin;
  const excerptActions = evidence.removed ? null : <>
      <button type="button" class="secondary" disabled={disabled} onClick={() => { setMode('trim'); setProblem(''); }}>Trim excerpt</button>
      <button type="button" class="secondary" disabled={disabled} onClick={() => {
        replace(evidenceText(evidence)); setMode('edit'); setProblem('');
      }}>Edit excerpt</button>
    </>;
  const excerptEditor = <>
    {mode === 'trim' ? <div class="wb-compose-edit">
      <label>Select the text to keep<textarea ref={original} readOnly rows={6} value={evidence.original_text} /></label>
      <button type="button" class="secondary" disabled={disabled} data-help-action="trim-item" onClick={trim}>Keep selection</button>
      <button type="button" onClick={() => { setMode(undefined); setProblem(''); }}>Cancel</button>
    </div> : null}
    {mode === 'edit' ? <div class="wb-compose-edit">
      <label>Edited excerpt<textarea rows={6} value={replacement} disabled={disabled}
        onInput={event => replace(event.currentTarget.value)} /></label>
      <button type="button" class="secondary" disabled={disabled} data-help-action="edit-item" onClick={save}>Save excerpt</button>
    </div> : null}
    {problem ? <p role="alert">{problem}</p> : null}
  </>;
  return <li class="wb-citation">
    <details>
      <summary>{item.title} · {evidenceState(evidence)}{evidence.pinned ? ' · Pinned' : ''}</summary>
      {'screen_context' in evidence.origin ? <p class="wb-locator">From this screen</p> : <>
        <p class="wb-locator"><code>{evidence.origin.source_relative_path}</code>
          {lines ? ' · lines ' + lines.first + '–' + lines.last : ''}</p>
        <p class="wb-locator">{indexedVersion(evidence.origin.publication.token)}</p>
        {workbenchPresentation.TechnicalDetails({ value: evidence.origin, filename: 'airk-source-origin.json' })}
      </>}
      {'screen_context' in evidence.origin ? <>
        <pre class="wb-compose-text">{readableScreenContext(evidence.origin.screen_context.operation, evidenceText(evidence))}</pre>
        {workbenchPresentation.TechnicalDetails({ value: evidenceText(evidence), filename: 'airk-screen-context.json', extraActions: <>{excerptActions}{excerptEditor}</> })}
      </> : <pre class="wb-compose-text">{evidenceText(evidence)}</pre>}
      <div class="wb-actions">
        <button type="button" class="secondary" disabled={disabled} data-help-action="remove-or-restore-item" onClick={() => {
          patch({ removed: !evidence.removed }); setMode(undefined); setProblem('');
        }}>{evidence.removed ? 'Restore item' : 'Remove item'}</button>
        {!evidence.removed ? <>
          <button type="button" class="secondary" disabled={disabled} aria-pressed={evidence.pinned}
            data-help-action="pin-item" onClick={() => patch({ pinned: !evidence.pinned })}>{evidence.pinned ? 'Unpin item' : 'Pin item'}</button>
          {!screen && excerptActions}
          {evidence.edit !== 'original' ? <button type="button" class="secondary" disabled={disabled}
            data-help-action="restore-item-text" onClick={() => { patch({ edit: 'original' }); setMode(undefined); setProblem(''); }}>Restore original excerpt</button> : null}
        </> : null}
      </div>
      {!screen && excerptEditor}
    </details>
  </li>;
}

export function ComposerContext(props: {
  enabled: boolean; disabled: boolean; items: ContextItem[];
  onEnabled(enabled: boolean): void; onChange(item: ContextItem): void;
}): JSX.Element {
  return <section aria-labelledby="wb-context-title">
    <h2 id="wb-context-title">Context</h2>
    <label class="wb-disclosure"><input data-help-action="include-context" type="checkbox" checked={props.enabled} disabled={props.disabled}
      onChange={event => props.onEnabled(event.currentTarget.checked)} /> Include context</label>
    {props.enabled ? props.items.length
      ? <ul class="wb-citations">{props.items.map(item => <ContextRow key={item.key} disabled={props.disabled} item={item}
        onChange={evidence => props.onChange({ ...item, evidence })} />)}</ul>
      : <p>Add a search excerpt or screen result to inspect it here.</p>
      : <p>This turn has no evidence attachment.</p>}
  </section>;
}
