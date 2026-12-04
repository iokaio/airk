// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { Disposition, ProjectDispositionOutcome, ProjectDispositionRequest } from '../../contracts-gen/i3';
import { browserId, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { dispositionEvidence, dispositionLabels, dispositionMessage } from '../../ui/src/workbench/disposition';
import { callProject } from './api';
import { recordId } from './browserRoutes';
import { browserResult, composerIndexes, projectSelection } from './projectSpace';
import type { KnownSpace } from './recordBrowser';

type Summary = Extract<ProjectDispositionOutcome, { status: 'found' }>;

export async function projectDisposition(project: string, request: ProjectDispositionRequest, call = callProject): Promise<ProjectDispositionOutcome> {
  const reply = browserResult(await call(project, 'workbench.record.disposition', request)) as ProjectDispositionOutcome;
  switch (reply?.status) {
    case 'missing':
    case 'expired':
      return reply;
    case 'recording_off':
      if (request.request.action === 'save' || request.request.action === 'accept_case') return reply;
      break;
    case 'found':
      if (reply.id === request.id && request.request.action === 'reopen') return reply;
      break;
    case 'saved':
      if (reply.id === request.id && request.request.action === 'save') return reply;
      break;
    case 'case_unavailable':
      if (['read_case_run','qualify_case','accept_case','reopen_case','read_case_detail'].includes(request.request.action)) return reply;
      break;
    case 'case_qualified':
      if (request.request.action === 'qualify_case' && reply.run_id === request.request.run_id) return reply;
      break;
    case 'case_accepted':
      if (request.request.action === 'accept_case' && reply.id === request.id && reply.run_id === request.request.run_id) return reply;
      break;
    case 'case_found':
      if (request.request.action === 'reopen_case' && reply.id === request.id && recordId(reply.evidence_id)) return reply;
      break;
    case 'case_run_detail':
      if (reply.receipt.project_id === project && reply.receipt.fixture.index_id === request.index_id && recordId(reply.run_id)
          && ((request.request.action === 'read_case_run' && reply.run_id === request.request.run_id)
          || (request.request.action === 'read_case_detail' && request.request.record_id !== request.id))) return reply;
      break;
    case 'note_detail':
      if (request.request.action === 'read_case_detail' && request.request.record_id === request.id && reply.id === request.id) return reply;
      if (request.request.action === 'read_detail' && reply.id === request.request.record_id) return reply;
      break;
    case 'evidence_detail':
      if (request.request.action === 'read_detail' && reply.id === request.request.record_id) return reply;
      break;
  }
  throw Error('The service did not confirm the requested record.');
}

type SaveRequest = Extract<ProjectDispositionRequest['request'], { action: 'save' }>;
export type SaveAttempt = { current?: {content: string; id: string} };

export function saveProjectReview(project: KnownSpace, index: string, request: SaveRequest, attempt: SaveAttempt) {
  const selection = projectSelection(project, composerIndexes(project).map(member => member.id));
  const content = JSON.stringify([index, selection, request]);
  if (attempt.current?.content !== content) attempt.current = {content, id:browserId()};
  return projectDisposition(project.id, {selection, id:attempt.current.id, index_id:index, request});
}

function problem(error: unknown): string {
  return dispositionMessage(error instanceof Error ? error.message : 'The request was not confirmed.');
}

function CitationDetail({ id, label, read }: {
  id: string;
  label: string;
  read: (id: string) => Promise<ProjectDispositionOutcome>;
}): JSX.Element {
  const generation = useRef(0);
  const [visible, setVisible] = useState(false);
  const [text, setText] = useState('');
  function collapse() {
    generation.current++;
    setVisible(false);
    setText('');
  }
  useLayoutEffect(() => {
    window.addEventListener('pagehide', collapse);
    return () => {
      generation.current++;
      window.removeEventListener('pagehide', collapse);
    };
  }, []);
  async function toggle(checked: boolean) {
    if (!checked) { collapse(); return; }
    const ticket = ++generation.current;
    setVisible(true);
    setText('Reading…');
    try {
      const detail = await read(id);
      if (ticket !== generation.current) return;
      if (detail.status === 'note_detail') setText(detail.text);
      else if (detail.status === 'evidence_detail') setText(detail.excerpt ?? 'Only the source location was recorded.');
      else setText('The saved detail is unavailable.');
    } catch (error) {
      if (ticket === generation.current) setText(problem(error));
    }
  }
  return <div><label><input type="checkbox" checked={visible}
    onChange={event => void toggle(event.currentTarget.checked)} /> {label}</label>
    {visible && <p>{text}</p>}
  </div>;
}

export function ProjectDispositions({ project, items }: { project: KnownSpace; items: readonly ContextItem[] }): JSX.Element {
  const members = composerIndexes(project);
  const [index, setIndex] = useState(members[0]?.id ?? '');
  const [kind, setKind] = useState<Disposition>('request_owner_approval');
  const [author, setAuthor] = useState('');
  const [note, setNote] = useState('');
  const [record, setRecord] = useState('');
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState('');
  const [summary, setSummary] = useState<Summary>();
  const attempt = useRef<{ content: string; id: string }>();
  const generation = useRef(0);
  function clear() {
    generation.current++;
    setBusy(false);
    setMessage('');
    setSummary(undefined);
  }
  useLayoutEffect(() => {
    window.addEventListener('pagehide', clear);
    return () => {
      generation.current++;
      window.removeEventListener('pagehide', clear);
    };
  }, []);

  function submit(id: string, request: ProjectDispositionRequest['request']) {
    const selection = projectSelection(project, members.map(member => member.id));
    return projectDisposition(project.id, { selection, id, index_id: index, request });
  }
  async function invoke(action: 'save' | 'reopen') {
    if (busy || !index) return;
    clear();
    const ticket = generation.current;
    setBusy(true);
    try {
      let result: ProjectDispositionOutcome;
      if (action === 'save') {
        const selection = projectSelection(project, members.map(member => member.id));
        result = await saveProjectReview(project, index, { action, disposition: kind, author: author.trim(), text: note.trim(),
          evidence: dispositionEvidence(items, selection) }, attempt);
      } else {
        if (!recordId(record)) throw Error('Enter the saved record ID.');
        result = await submit(record, { action });
      }
      if (ticket !== generation.current) return;
      switch (result.status) {
        case 'saved':
          setRecord(result.id);
          setMessage(`Saved ${result.id} with ${result.evidence.length} citations.${result.evidence_omitted ? ' Recording policy omitted selected evidence.' : ''}`);
          break;
        case 'found': setSummary(result); break;
        case 'recording_off': setMessage('Recording is off for review notes.'); break;
        case 'missing':
        case 'expired': setMessage(`The record is ${result.status}.`); break;
      }
    } catch (error) {
      if (ticket === generation.current) setMessage(problem(error));
    } finally {
      if (ticket === generation.current) setBusy(false);
    }
  }
  const read = (id: string) => submit(record, { action: 'read_detail', record_id: id });
  return <section aria-label="Project dispositions"><h2>Project dispositions</h2>
    <label>Record index <select value={index} onChange={event => { clear(); setIndex(event.currentTarget.value); }}>
      {members.map(member => <option key={member.id} value={member.id}>{member.name}</option>)}</select></label>
    <form onSubmit={event => { event.preventDefault(); void invoke('save'); }}>
      <label>Disposition <select value={kind} onChange={event => setKind(event.currentTarget.value as Disposition)}>
        {Object.entries(dispositionLabels).map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select></label>
      <label>Reviewer <input required value={author} onInput={event => setAuthor(event.currentTarget.value)} /></label>
      <label>Review note <textarea required value={note} onInput={event => setNote(event.currentTarget.value)} /></label>
      <p>{items.filter(item => !item.evidence.removed).length} selected citations from this project</p>
      <button disabled={busy || !index || !note.trim() || !author.trim()}>{dispositionLabels[kind]}</button>
    </form>
    <label>Saved record ID <input value={record} onInput={event => { clear(); setRecord(event.currentTarget.value); }} /></label>
    <button type="button" disabled={busy || !index || !recordId(record)} onClick={() => void invoke('reopen')}>Reopen disposition</button>
    {summary && <div><h3>{dispositionLabels[summary.disposition]} · {summary.author}</h3>
      <CitationDetail id={summary.id} label="Show note text" read={read} />
      <ul>{summary.citations.map(citation => <li key={citation.id}>{citation.status === 'available'
        ? <>{citation.locator.source_relative_path} · {citation.locator.publication}
          <CitationDetail id={citation.id} label="Show citation details" read={read} /></>
        : <>Unavailable citation · {citation.reason.replaceAll('_', ' ')}</>}</li>)}</ul>
    </div>}
    {message && <p role="status">{message}</p>}
  </section>;
}
