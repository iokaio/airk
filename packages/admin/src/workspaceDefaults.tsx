// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import type { WorkspaceDefault, WorkspaceScopeDefaultRequest, WorkspaceScopeDefaultsResult } from '../../contracts-gen/i3';
import { fields } from '../../ui/src/workbench/search';
import { call, isUnknownOutcome, type CallResult } from './api';
import { body, isCatalogId, OPS } from './operations';
import { JsonBlock, Text } from './render';

const emptyDraft = { folders: '', indexes: '', sets: '' };
const lines = (text: string) => text.split(/\r?\n/).filter(line => line.length > 0);

function defaultEntry(value: unknown): value is WorkspaceDefault {
  const entry = fields(value);
  return typeof entry.folder === 'string'
    && Array.isArray(entry.index_ids) && entry.index_ids.every(id => typeof id === 'string' && isCatalogId('idx_', id))
    && Array.isArray(entry.index_set_ids) && entry.index_set_ids.every(id => typeof id === 'string' && isCatalogId('prj_', id))
    && typeof entry.applied_unix_ms === 'number' && Number.isSafeInteger(entry.applied_unix_ms)
    && entry.applied_unix_ms >= 0;
}

function document(reply: CallResult): WorkspaceScopeDefaultsResult {
  if (reply.kind === 'transport') throw Error(reply.message);
  if (reply.kind === 'failed') {
    const { code, native } = reply.envelope.error;
    const message = fields(native).message;
    throw Error(typeof message === 'string' ? `${code}: ${message}` : code);
  }
  if (reply.kind !== 'ok') throw Error('The Admin session has closed.');
  const result = fields(reply.envelope.result);
  if (result.status !== 'workspace_scope_defaults' || !Array.isArray(result.entries) || !result.entries.every(defaultEntry)) {
    throw Error('The service returned an invalid workspace defaults document.');
  }
  return { entries: result.entries };
}

export function WorkspaceDefaults(): JSX.Element {
  const [stored, setStored] = useState<WorkspaceScopeDefaultsResult>();
  const [draft, setDraft] = useState(emptyDraft);
  const [busy, setBusy] = useState(false);
  const [needsReload, setNeedsReload] = useState(false);
  const [problem, setProblem] = useState('');
  const [status, setStatus] = useState('');
  const sequence = useRef(0);
  const pending = useRef(false);

  async function exchange(edit?: WorkspaceScopeDefaultRequest) {
    if (pending.current || (edit && (!stored || needsReload))) return;
    pending.current = true;
    const ticket = ++sequence.current;
    setBusy(true);
    setProblem('');
    setStatus('');
    try {
      const reply = edit ? await call(OPS.scopeDefault, body.scopeDefault(edit))
        : await call(OPS.scopeDefaults, body.scopeDefaults());
      if (ticket !== sequence.current) return;
      if (edit && (reply.kind === 'ok' || isUnknownOutcome(reply))) setNeedsReload(true);
      setStored(document(reply));
      setNeedsReload(false);
      if (edit) {
        if (!edit.index_ids.length && !edit.index_set_ids.length) {
          setDraft(previous => ({ ...previous, indexes: '', sets: '' }));
          setStatus('Workspace default cleared.');
        } else setStatus('Workspace default saved.');
      }
    } catch (error) {
      if (ticket === sequence.current) setProblem(error instanceof Error ? error.message : 'Workspace defaults are unavailable.');
    } finally {
      if (ticket === sequence.current) {
        pending.current = false;
        setBusy(false);
      }
    }
  }

  useEffect(() => {
    void exchange();
    return () => { sequence.current++; pending.current = false; };
  }, []);

  const request: WorkspaceScopeDefaultRequest = {
    folders: lines(draft.folders), index_ids: lines(draft.indexes), index_set_ids: lines(draft.sets),
  };
  const canEdit = !busy && !!stored && !needsReload && request.folders.length > 0;
  function reopen(entry: WorkspaceDefault) {
    setDraft({ folders: entry.folder, indexes: entry.index_ids.join('\n'), sets: entry.index_set_ids.join('\n') });
  }

  return <section class="panel" aria-labelledby="workspace-defaults-heading">
    <h2 id="workspace-defaults-heading">Workspace defaults</h2>
    <p>Agents use these whole indexes and sets when a call names a workspace without an explicit scope. Project and window selections are applied separately.</p>
    <button type="button" class="secondary" disabled={busy} onClick={() => void exchange()}>Reload workspace defaults</button>
    {busy ? <p role="status">Working with workspace defaults…</p> : null}
    {status ? <p role="status">{status}</p> : null}
    {problem ? <p role="alert"><Text value={problem} />{needsReload ? ' Reload to check the stored values before submitting again.' : ''}</p> : null}
    {stored?.entries.length ? <ul>
      {stored.entries.map(entry => <li key={entry.folder}>
        <button type="button" class="secondary" disabled={busy} onClick={() => reopen(entry)}>Edit <Text value={entry.folder} /></button>
        {entry.index_ids.length ? <p>Indexes · {entry.index_ids.join(', ')}</p> : null}
        {entry.index_set_ids.length ? <p>Sets · {entry.index_set_ids.join(', ')}</p> : null}
      </li>)}
    </ul> : stored ? <p>No workspace defaults are saved.</p> : null}
    {stored ? <details class="au-complete">
      <summary>Full workspace defaults document</summary>
      <JsonBlock value={{ schema: 1, entries: stored.entries }} name="workspace-defaults.json" />
    </details> : null}
    <form onSubmit={event => { event.preventDefault(); if (canEdit && (request.index_ids.length || request.index_set_ids.length)) void exchange(request); }}>
      <label>Absolute folders, one per line
        <textarea value={draft.folders} rows={2} disabled={busy} onInput={event => setDraft({ ...draft, folders: event.currentTarget.value })} />
      </label>
      <label>Index IDs, one per line in order
        <textarea value={draft.indexes} rows={2} disabled={busy} onInput={event => setDraft({ ...draft, indexes: event.currentTarget.value })} />
      </label>
      <label>Set IDs, one per line in order
        <textarea value={draft.sets} rows={2} disabled={busy} onInput={event => setDraft({ ...draft, sets: event.currentTarget.value })} />
      </label>
      <div class="actions">
        <button type="submit" disabled={!canEdit || (!request.index_ids.length && !request.index_set_ids.length)}>Save workspace defaults</button>
        <button type="button" class="secondary" disabled={!canEdit} onClick={() => void exchange({ ...request, index_ids: [], index_set_ids: [] })}>Clear workspace defaults</button>
      </div>
    </form>
  </section>;
}
