// SPDX-License-Identifier: Apache-2.0
import { createContext, type JSX } from 'preact';
import { useContext, useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { WorkbenchExportFormat, WorkbenchExportKind, WorkbenchExportPage, WorkbenchExportRequest, WorkbenchExportSelection } from '../../contracts-gen/i3';
import { exportRetainedResult } from './api';
import { currentSession } from './session';
import { workbenchReadProblem } from './WorkbenchPresentation';

export const NativeCatalogExport = createContext<((request: WorkbenchExportRequest) => Promise<string>) | undefined>(undefined);

type Choice = { id: string; label: string };

export async function retainedExportDocument(project: string | undefined, request: WorkbenchExportRequest): Promise<string> {
  const reply = await exportRetainedResult(project, request);
  if (reply.kind !== 'ok') {
    throw Error(reply.kind === 'failed' ? reply.envelope.error.code : 'Workbench export is unavailable.');
  }
  const value = reply.envelope.result;
  if (!value || typeof value !== 'object' || !('document' in value) || typeof value.document !== 'string') {
    throw Error('The native export did not return a document.');
  }
  return value.document;
}

export function WorkbenchExportControls(props: {
  project?: string; kind: WorkbenchExportKind; pages: WorkbenchExportPage[]; filter?: string; label?: string;
}): JSX.Element {
  const nativeCatalogExport = useContext(NativeCatalogExport);
  const [choices, showChoices] = useState<Choice[]>();
  const [selected, choose] = useState<Set<string>>(new Set());
  const [filter, setFilter] = useState(props.filter ?? '');
  const [format, setFormat] = useState<WorkbenchExportFormat>('json');
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState('');
  const generation = useRef(0);
  const [copyFallback, setCopyFallback] = useState<string>();
  const copyField = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    if (copyFallback !== undefined) {
      copyField.current?.focus();
      copyField.current?.select();
    }
  }, [copyFallback]);
  useLayoutEffect(() => {
    generation.current++;
    showChoices(undefined); choose(new Set()); setFilter(props.filter ?? '');
    setMessage(''); setCopyFallback(undefined); setBusy(false);
    return () => { generation.current++; };
  }, [props.project, props.pages, props.filter]);

  async function action(mode: 'select' | 'copy' | 'save') {
    const ticket = ++generation.current, session = currentSession();
    const current = () => generation.current === ticket && currentSession() === session;
    setBusy(true); setMessage(''); setCopyFallback(undefined);
    try {
      const selection: WorkbenchExportSelection = mode === 'select' || choices === undefined
        ? { mode: 'complete' }
        : { mode: 'subset', filter, rows: [...selected] };
      const request: WorkbenchExportRequest = { schema: 'airk.workbench.export-request/1',
        kind: props.kind, format: mode === 'select' ? 'json' : format, selection, pages: props.pages };
      const text = session?.kind === 'native' && props.kind === 'catalog' && nativeCatalogExport
        ? await nativeCatalogExport(request)
        : await retainedExportDocument(props.project, request);
      if (!current()) return;
      if (mode === 'select') {
        const document = JSON.parse(text) as { pages: { rows: Choice[] }[] };
        const rows = document.pages.flatMap(page => page.rows);
        showChoices(rows); choose(new Set(rows.map(row => row.id)));
      } else if (mode === 'copy') {
        try {
          await navigator.clipboard.writeText(text);
          if (current()) setMessage('Copied the export.');
        } catch {
          if (current()) setCopyFallback(text);
        }
      } else {
        const url = URL.createObjectURL(new Blob([text], { type: format === 'json' ? 'application/json' : 'text/markdown' }));
        try {
          const link = document.createElement('a');
          link.href = url;
          link.download = 'airk-workbench-' + props.kind + (format === 'json' ? '.json' : '.md');
          link.rel = 'noopener noreferrer';
          link.click();
        } finally { setTimeout(() => URL.revokeObjectURL(url), 0); }
        if (current()) setMessage('Download started.');
      }
    } catch (error) {
      if (current()) setMessage(workbenchReadProblem(error, 'exporting the retained results'));
    } finally { if (current()) setBusy(false); }
  }

  return <details class="wb-export">
    <summary>{props.label ?? 'Export ' + props.kind}</summary>
    <label>Format <select value={format} disabled={busy} onChange={event => setFormat(event.currentTarget.value === 'markdown' ? 'markdown' : 'json')}>
      <option value="json">JSON</option><option value="markdown">Markdown</option>
    </select></label>
    {choices === undefined
      ? <button type="button" disabled={busy || !props.pages.length} onClick={() => void action('select')}>Select rows</button>
      : <fieldset disabled={busy}>
        <legend>Selected rows</legend>
        <label>Filter rows on export <input value={filter} type="search" onInput={event => setFilter(event.currentTarget.value)} /></label>
        <button type="button" onClick={() => showChoices(undefined)}>Use complete result</button>
        {choices.map(row => <label key={row.id} class="wb-disclosure">
          <input type="checkbox" checked={selected.has(row.id)} onChange={event => {
            const next = new Set(selected);
            if (event.currentTarget.checked) next.add(row.id); else next.delete(row.id);
            choose(next);
          }} /> {row.label}
        </label>)}
      </fieldset>}
    <div class="wb-actions">
      <button type="button" disabled={busy || !props.pages.length} onClick={() => void action('copy')}>Copy {choices ? 'selected' : 'complete'} export</button>
      <button type="button" disabled={busy || !props.pages.length} onClick={() => void action('save')}>Save {choices ? 'selected' : 'complete'} export</button>
    </div>
    {copyFallback !== undefined && <>
      <p role="alert">Could not copy the export. Use your copy shortcut on the selected text or save the export.</p>
      <textarea ref={copyField} aria-label="Export text" readOnly value={copyFallback} />
    </>}
    {message ? <p role="status">{message}</p> : null}
  </details>;
}
