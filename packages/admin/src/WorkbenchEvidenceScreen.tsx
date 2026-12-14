// SPDX-License-Identifier: Apache-2.0
import { h, type ComponentChildren } from 'preact';
import { useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { checkEvidenceCitations, continuationOf, evidenceTaskRequest, type EvidenceRequest, type EvidenceTask } from '../../vscode/src/workbench/evidenceReads';
import { evidenceDeskComponents, initialEvidenceDraft, projectEvidenceRows, type EvidenceBatch, type EvidenceRow } from '../../vscode/src/editorWebview/evidenceDesk';
import { createNameResolver } from '../../ui/src/nameResolver';
import { presentError } from '../../ui/src/errorCatalog';
import type { SearchCitation } from '../../ui/src/workbench/search';
import type { browserWorkbenchSearch, NativePacket } from './workbenchSearch';
import { WorkbenchExportControls } from './WorkbenchExportControls';
import { workbenchPresentation } from './WorkbenchPresentation';
import { currentSession } from './session';
import type { WorkbenchExportPage } from '../../contracts-gen/i3';

export function evidenceExportPages(packets: readonly NativePacket[]): WorkbenchExportPage[] {
  return packets.flatMap(packet => {
    const reply = packet.response;
    return reply.kind === 'ok' ? [{ request: packet.request, response: reply.envelope.result }]
      : reply.kind === 'failed' ? [{ request: packet.request, response: reply.envelope }] : [];
  });
}

type Port = ReturnType<typeof browserWorkbenchSearch>;
type Capture = Awaited<ReturnType<Port['captureEvidence']>>;
const desk = evidenceDeskComponents<ComponentChildren>((tag, props, ...children) => h(tag, props, ...children));

export function WorkbenchEvidenceScreen({ port, project, passages, showHeading = true, initialTask, documentFacts, checkCitations }: {
  port: Port; project: string; passages: readonly SearchCitation[]; showHeading?: boolean;
  initialTask?: EvidenceTask; documentFacts?: boolean; checkCitations?: boolean;
}) {
  const [draft, setDraft] = useState(() => ({ ...initialEvidenceDraft, task: initialTask ?? initialEvidenceDraft.task }));
  const [documentName, setDocumentName] = useState('');
  const citationPanel = useRef<HTMLDivElement>(null);
  const [capture, setCapture] = useState<Capture>();
  const [observations, setObservations] = useState<NativePacket[]>([]);
  const [rows, setRows] = useState<EvidenceRow[]>([]);
  const [batch, setBatch] = useState<EvidenceBatch>();
  const [next, setNext] = useState<EvidenceRequest>();
  const [retry, setRetry] = useState<EvidenceRequest>();
  const [busy, setBusy] = useState(false);
  const [scopeLoading, setScopeLoading] = useState(true);
  const exportPages = useMemo(() => evidenceExportPages(observations), [observations]);
  const [error, setError] = useState('');
  const epoch = useRef(0);
  const bookmark = useRef({ port, project });
  const liveCapture = useRef<Capture>();
  const index = draft.index;

  function clearResults() {
    setNext(undefined);
    setRetry(undefined);
    setObservations([]);
    setRows([]);
    setBatch(undefined);
    setError('');
  }
  function clearScope() {
    epoch.current++;
    liveCapture.current = undefined;
    setCapture(undefined);
    clearResults();
    setBusy(false);
    setScopeLoading(true);
  }
  function present(cause: unknown, action: string) {
    const problem = presentError({ code: cause instanceof Error ? cause.message : undefined }, { action, dispatch: 'read' });
    setError(problem.message + ' ' + problem.nextStep);
  }

  useLayoutEffect(() => {
    const changedBookmark = bookmark.current.port !== port || bookmark.current.project !== project;
    bookmark.current = { port, project };
    clearScope();
    if (changedBookmark && index) {
      setDraft(value => ({ ...value, index: '', passage: '' }));
      return;
    }
    const ticket = epoch.current;
    const session = currentSession();
    const isCurrent = () => ticket === epoch.current && session === currentSession();
    const check = () => {
      if (!isCurrent()) throw Error('The project evidence view has changed.');
    };
    void port.captureEvidence(check).then(value => {
      if (isCurrent()) {
        liveCapture.current = value;
        setCapture(value);
        setScopeLoading(false);
      }
    }, cause => {
      if (isCurrent()) {
        setScopeLoading(false);
        present(cause, 'checking the project folders');
      }
    });
    return () => { epoch.current++; liveCapture.current = undefined; };
  }, [port, project, index]);

  useLayoutEffect(() => {
    if (checkCitations && !scopeLoading && !busy && document.activeElement?.matches('body, main')) {
      citationPanel.current?.querySelector<HTMLTextAreaElement>('textarea')?.focus();
    }
  }, [scopeLoading]);

  const names = createNameResolver((capture?.indexes ?? []).map(row => ({ ...row, kind: 'index' })));
  const name = (id: string) => names.resolve('index', id).label;
  async function run(action: 'read' | 'continue' | 'check', input?: EvidenceRequest, report?: string, folder?: string) {
    if (busy || !capture || capture !== liveCapture.current) return;
    const ticket = ++epoch.current;
    const session = currentSession();
    const isCurrent = () => ticket === epoch.current && session === currentSession();
    const current = () => {
      if (!isCurrent()) throw Error('The project evidence view has changed.');
    };
    const retain = (observation: NativePacket) => {
      current();
      setObservations(prior => [...prior, observation]);
    };
    setBusy(true);
    setError('');
    setNext(undefined);
    if (action !== 'continue') clearResults();
    try {
      if (action === 'check' && report) {
        const result = await checkEvidenceCitations(report, request => capture.read(folder
          ? { ...request, arguments: { ...request.arguments, index_ids: [folder] } } : request, current, retain, true));
        current();
        setBatch(result);
      } else if (input) {
        const result = await capture.read(input, current, retain, true);
        current();
        const selected = input.arguments.index_ids;
        const origin = Array.isArray(selected) && selected.length === 1 && typeof selected[0] === 'string' ? selected[0] : undefined;
        const projected = projectEvidenceRows(result.payload, name, origin);
        setRows(prior => [...prior, ...projected]);
        if (action === 'read' && projected.some(row => row.problem?.retry)) setRetry(input);
        const cursor = continuationOf(result.payload);
        if (cursor) setNext({ ...input, arguments: { ...input.arguments, cursor } });
      }
    } catch (cause) {
      if (isCurrent()) present(cause, 'reading evidence');
    } finally {
      if (isCurrent()) setBusy(false);
    }
  }

  return <section aria-label="Project evidence">
    {showHeading && <h2>Evidence desk</h2>}
    {documentFacts && <form aria-label="Find document facts" onSubmit={event => {
      event.preventDefault();
      if (!capture || busy) return;
      void run('read', { tool: 'airk_document_facts', arguments: { limit: 50, ...(documentName.trim() && { name: documentName.trim() }) } });
    }}>
      <label>Document fact name <input value={documentName} onInput={event => setDocumentName(event.currentTarget.value)}/></label>
      <button type="submit" disabled={busy || !capture}>Find document facts</button>
    </form>}
    <div ref={citationPanel}>{desk.Form({
      draft, change(value) { if (value.index !== index) clearScope(); setRetry(undefined); setDraft(value); },
      indexes: capture?.indexes ?? [], disabled: busy || !capture,
      passages: passages.map(hit => ({ key: hit.key, title: hit.title, path: hit.path, start: hit.range.start,
        end: hit.range.end, index: hit.indexId, revision: hit.revision, hash: hit.hash })),
      request: evidenceTaskRequest, invalid: setError, read: input => void run('read', input),
      check: (report, folder) => void run('check', undefined, report, folder),
    })}</div>
    {scopeLoading || busy ? workbenchPresentation.LoadingState({ message: scopeLoading ? 'Checking available folders…' : 'Reading evidence…' }) : null}
    {error ? <p role="alert">{error}</p> : null}
    {!scopeLoading && !busy && !error ? desk.Results({ rows, batch, name, observed: observations.length > 0,
      retry: retry ? () => void run('read', retry) : undefined }) : null}
    {next && <button type="button" disabled={busy} onClick={() => void run('continue', next)}>Load more evidence</button>}
    {exportPages.length > 0 && <>
      {workbenchPresentation.TechnicalDetails({ value: exportPages, filename: 'airk-evidence.json' })}
      <WorkbenchExportControls project={project} kind="evidence" pages={exportPages} />
    </>}
  </section>;
}
