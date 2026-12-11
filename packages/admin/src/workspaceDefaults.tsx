// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import type { WorkspaceDefault, WorkspaceScopeDefaultRequest, WorkspaceScopeDefaultsResult } from '../../contracts-gen/i3';
import { createNameResolver, type NameEntry } from '../../ui/src/nameResolver';
import { presentationComponents } from '../../ui/src/presentation';
import { presentResult } from '../../ui/src/resultPresenter';
import { absoluteRoot, fields } from '../../ui/src/workbench/search';
import { call, isUnknownOutcome, type CallResult } from './api';
import { FolderPicker } from './folderPicker';
import { body, isCatalogId, OPS } from './operations';
import { currentSession } from './session';

const ui = presentationComponents<JSX.Element>(h);
const empty = { folder: '', indexes: [] as string[], sets: [] as string[] };
const change = (values: string[], id: string, checked: boolean) => checked ? [...values, id] : values.filter(value => value !== id);
type Choice = NameEntry & { kind: 'index' | 'set'; memberNames?: readonly string[] };

function defaultEntry(value: unknown): value is WorkspaceDefault {
  const entry = fields(value);
  return typeof entry.folder === 'string'
    && Array.isArray(entry.index_ids) && entry.index_ids.every(id => typeof id === 'string' && isCatalogId('idx_', id))
    && Array.isArray(entry.index_set_ids) && entry.index_set_ids.every(id => typeof id === 'string' && isCatalogId('prj_', id))
    && typeof entry.applied_unix_ms === 'number' && Number.isSafeInteger(entry.applied_unix_ms)
    && entry.applied_unix_ms >= 0;
}

function document(reply: CallResult): WorkspaceScopeDefaultsResult | undefined {
  if (reply.kind !== 'ok') return undefined;
  const result = fields(reply.envelope.result);
  return result.status === 'workspace_scope_defaults' && Array.isArray(result.entries) && result.entries.every(defaultEntry)
    ? { entries: result.entries } : undefined;
}

type ChoicePage = { values: Choice[]; revision: number; cursor: unknown; response: CallResult };

async function readChoices(kind: 'indexes' | 'projects', previous?: ChoicePage): Promise<ChoicePage | undefined> {
  const request = body.catalogPage(kind, {}, previous?.cursor ?? null, previous?.revision ?? null);
  const response = await call(OPS.catalogPage, request);
  if (response.kind !== 'ok') return undefined;
  const page = fields(fields(response.envelope.result).page);
  if (!Array.isArray(page.items) || typeof page.revision !== 'number' || previous && previous.revision !== page.revision) return undefined;
  const values = page.items.flatMap((item): Choice[] => {
    const row = fields(item), value = fields(row.value);
    if (value.tombstone === true || typeof value.id !== 'string') return [];
    const name = typeof value.name === 'string' ? value.name : undefined;
    const root = fields(value.backing).root;
    return row.kind === 'index' && isCatalogId('idx_', value.id) ? [{ kind: 'index', id: value.id, name, folder: typeof root === 'string' ? root : undefined }]
      : row.kind === 'project' && isCatalogId('prj_', value.id) ? [{ kind: 'set', id: value.id, name }] : [];
  });
  return { values: [...previous?.values ?? [], ...values], revision: page.revision, cursor: page.continuation, response };
}

function Choices({ items, indexes, sets, select, disabled }: {
  items: readonly Choice[]; indexes: readonly string[]; sets: readonly string[];
  select(choice: Choice, checked: boolean): void; disabled: boolean;
}): JSX.Element {
  const names = createNameResolver(items);
  return ui.CompactList({ label: 'Available folders and index sets', items: items.map(choice => {
    const named = names.resolve(choice.kind, choice.id);
    return { key: choice.id, content: <div class="row">
      <label>
        <input type="checkbox" value={choice.id} checked={(choice.kind === 'index' ? indexes : sets).includes(choice.id)}
          disabled={disabled || named.unavailable} onChange={event => select(choice, event.currentTarget.checked)} />
        {named.label}
      </label>
      {named.folder && named.folder !== named.label && <span class="muted">{named.folder}</span>}
      {choice.memberNames?.length ? <details><summary>{choice.memberNames.length} member folders</summary>
        <ul>{choice.memberNames.map((member, index) => <li key={index}>{member}</li>)}</ul>
      </details> : null}
    </div> };
  }) });
}

export type LiveWorkspace = {
  choices: readonly (Choice & { selected: boolean })[];
  reviewed?: { namespace: string; revision: number };
  pending: boolean;
  apply(indexIds: string[], projectIds: string[], reviewed: NonNullable<LiveWorkspace['reviewed']>): void;
  refresh(): void;
  result?: { ok: boolean; publicResult: unknown };
};

function WindowSelection({ live }: { live: LiveWorkspace }): JSX.Element {
  const actualIndexes = live.choices.filter(row => row.kind === 'index' && row.selected).map(row => row.id);
  const actualSets = live.choices.filter(row => row.kind === 'set' && row.selected).map(row => row.id);
  const selected = JSON.stringify([actualIndexes, actualSets]);
  const [choice, setChoice] = useState({ indexes: actualIndexes, sets: actualSets });
  const [review, setReview] = useState<LiveWorkspace['reviewed']>();
  const start = useRef<HTMLButtonElement>(null);
  const confirm = useRef<HTMLButtonElement>(null);
  useEffect(() => { setChoice({ indexes: actualIndexes, sets: actualSets }); setReview(undefined); }, [selected, live.reviewed?.revision, live.reviewed?.namespace]);
  useEffect(() => { if (review) confirm.current?.focus(); }, [review]);
  const names = createNameResolver(live.choices);
  const labels = [...choice.indexes.map(id => names.resolve('index', id).label), ...choice.sets.map(id => names.resolve('set', id).label)];
  const dirty = JSON.stringify([choice.indexes, choice.sets]) !== selected;
  function close() { setReview(undefined); start.current?.focus(); }
  return <section class="panel" aria-label="This window">
    <h2>This window</h2>
    <p>Choose which folders to search while this window is open.</p>
    {live.pending && ui.LoadingState({ message: 'Checking available folders…' })}
    {!live.pending && live.reviewed && live.choices.length === 0 && ui.EmptyState({ title: 'No indexes are available yet' })}
    {!live.pending && !live.reviewed && <p role="status">Check the index list before choosing folders.</p>}
    <button type="button" class="secondary" disabled={live.pending} onClick={live.refresh}>Check again</button>
    <Choices items={live.choices} {...choice} disabled={live.pending || !live.reviewed} select={(item, checked) =>
      setChoice(previous => item.kind === 'index' ? { ...previous, indexes: change(previous.indexes, item.id, checked) }
        : { ...previous, sets: change(previous.sets, item.id, checked) })} />
    <button ref={start} type="button" disabled={!dirty || live.pending || !live.reviewed} onClick={() => setReview(live.reviewed)}>Review selection</button>
    {review && <div class="panel">
      <h3>Review this window's search folders</h3>
      <p>{labels.length ? labels.join(', ') : 'Clear the selected folders for this window.'}</p>
      <div class="actions">
        <button ref={confirm} type="button" disabled={live.pending || review.revision !== live.reviewed?.revision || review.namespace !== live.reviewed?.namespace}
          onClick={() => { live.apply(choice.indexes, choice.sets, review); close(); }}>Apply to this window</button>
        <button type="button" class="secondary" onClick={close}>Cancel</button>
      </div>
    </div>}
    {live.result && <p role={live.result.ok ? 'status' : 'alert'}>{live.result.ok ? 'The search selection for this window was updated.'
      : 'The window selection could not be updated. Check the current folders before reviewing again.'}</p>}
    {live.result && ui.TechnicalDetails({ filename: 'airk-window-selection.json', value: live.result.publicResult })}
  </section>;
}

export function WorkspaceDefaults({ live, activeProject }: { live?: LiveWorkspace; activeProject?: { name: string; href: string } } = {}): JSX.Element {
  const [stored, setStored] = useState<WorkspaceScopeDefaultsResult>();
  const [draft, setDraft] = useState(empty);
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [needsReload, setNeedsReload] = useState(false);
  const [reply, setReply] = useState<CallResult>();
  const [outcome, setOutcome] = useState<'saved' | 'cleared'>();
  const [review, setReview] = useState<{ request: WorkspaceScopeDefaultRequest; revision: number }>();
  const [catalog, setCatalog] = useState<{ indexes: ChoicePage; projects: ChoicePage }>();
  const [catalogFailed, setCatalogFailed] = useState(false);
  const sequence = useRef(0);
  const pending = useRef(false);
  const original = useRef<HTMLButtonElement>();
  const confirm = useRef<HTMLButtonElement>(null);
  const session = currentSession();
  const choices = [...catalog?.indexes.values ?? [], ...catalog?.projects.values ?? []];
  const names = createNameResolver(choices);
  useEffect(() => { if (review) confirm.current?.focus(); }, [review]);

  async function refresh() {
    if (pending.current) return;
    pending.current = true;
    const ticket = ++sequence.current;
    setBusy(true);
    setOutcome(undefined);
    try {
      const response = await call(OPS.scopeDefaults, body.scopeDefaults());
      const indexes = await readChoices('indexes');
      const projects = await readChoices('projects');
      if (ticket !== sequence.current || session !== currentSession()) return;
      setReply(response);
      const received = document(response);
      if (received) { setStored(received); setNeedsReload(false); }
      const coherent = indexes && projects && indexes.revision === projects.revision;
      if (coherent) setCatalog({ indexes, projects });
      setCatalogFailed(!coherent);
    } finally {
      if (ticket === sequence.current) { pending.current = false; setBusy(false); }
    }
  }

  useEffect(() => {
    setStored(undefined);
    setCatalog(undefined);
    setDraft(empty);
    setPicking(false);
    setReview(undefined);
    if (session) void refresh();
    return () => { sequence.current++; pending.current = false; };
  }, [session]);

  async function apply() {
    if (!review || !stored || needsReload || catalogFailed || pending.current) return;
    const { request, revision } = review;
    pending.current = true;
    const ticket = ++sequence.current;
    const liveRequest = () => ticket === sequence.current && session === currentSession();
    setBusy(true);
    setOutcome(undefined);
    try {
      const current = await readChoices('indexes');
      if (!liveRequest()) return;
      if (!current || current.revision !== revision) { setCatalogFailed(true); return; }
      const response = await call(OPS.scopeDefault, body.scopeDefault(request));
      if (!liveRequest()) return;
      setReply(response);
      const received = document(response);
      setNeedsReload(!received && isUnknownOutcome(response));
      if (received) {
        setStored(received);
        const cleared = !request.index_ids.length && !request.index_set_ids.length;
        if (cleared) setDraft(previous => ({ ...previous, indexes: [], sets: [] }));
        setOutcome(cleared ? 'cleared' : 'saved');
      }
    } finally {
      if (liveRequest()) { pending.current = false; setBusy(false); setReview(undefined); original.current?.focus(); }
    }
  }

  async function more(kind: 'indexes' | 'projects') {
    if (!catalog || pending.current) return;
    pending.current = true;
    setBusy(true);
    const ticket = sequence.current;
    try {
      const received = await readChoices(kind, catalog[kind]);
      if (ticket !== sequence.current || session !== currentSession()) return;
      if (received) setCatalog({ ...catalog, [kind]: received });
      else setCatalogFailed(true);
    } finally {
      if (ticket === sequence.current) { pending.current = false; setBusy(false); }
    }
  }

  function namesOf(indexes: readonly string[], sets: readonly string[]) {
    return [...indexes.map(id => names.resolve('index', id).label), ...sets.map(id => names.resolve('set', id).label)].join(', ');
  }

  const path = /^[a-z]:\//i.test(draft.folder) ? draft.folder.replaceAll('/', '\\') : draft.folder;
  const folder = absoluteRoot(path) ? draft.folder : undefined;
  const canReview = !!folder && !!stored && !!catalog && !busy && !needsReload && !catalogFailed;
  const canClear = canReview && stored?.entries.some(row => row.folder === folder);
  const error = reply?.kind === 'failed' ? reply.envelope.error : undefined;
  const latestResult = reply?.kind === 'ok' || reply?.kind === 'failed' ? reply.envelope : undefined;
  return <>
    {live && <WindowSelection live={live} />}
    {activeProject && <section class="panel"><h2>Current project</h2><a href={activeProject.href}>{activeProject.name}</a></section>}
    <section class="panel" aria-labelledby="workspace-defaults-heading">
      <h2 id="workspace-defaults-heading">Saved folder defaults</h2>
      <p>These defaults apply when AIRK opens this folder without a specified search selection.</p>
      {busy && ui.LoadingState({ message: 'Checking saved folder defaults…' })}
      {catalogFailed && <p role="alert">Check the current indexes and sets before reviewing a change.</p>}
      <button type="button" class="secondary" disabled={busy || !session} onClick={() => void refresh()}>
        {needsReload ? 'Check current settings' : 'Check again'}
      </button>
      {outcome && <p role="status">Workspace default {outcome}.</p>}
      {reply && !document(reply) && ui.Outcome(presentResult({ phase: 'error', diagnostic: { code: error?.code, class: error?.class },
        context: { action: 'checking the folder default', dispatch: needsReload ? 'unknown' : 'read' } }, {
        title: 'Saved folder defaults', pending: 'Checking saved folder defaults…', success: () => ({ title: '', status: '' }),
      }))}
      {stored && (stored.entries.length ? ui.CompactTable({
        label: 'Stored defaults', rows: stored.entries, key: entry => entry.folder,
        columns: [
          { label: 'Folder', cell: entry => <button type="button" class="link" disabled={busy} onClick={() =>
            setDraft({ folder: entry.folder, indexes: entry.index_ids, sets: entry.index_set_ids })}>Edit {entry.folder}</button> },
          { label: 'Search selection', cell: entry => namesOf(entry.index_ids, entry.index_set_ids) },
        ],
      }) : ui.EmptyState({ title: 'No workspace defaults are saved.' }))}
      <div class="row">
        <label class="field">Folder path <input value={draft.folder} disabled={busy} onInput={event => setDraft({ ...draft, folder: event.currentTarget.value })} /></label>
        <button type="button" class="secondary" disabled={busy || !session} onClick={() => setPicking(true)}>Browse for folder…</button>
      </div>
      {picking && <FolderPicker title="Choose a folder for saved defaults" initial={draft.folder}
        onPick={folder => { setDraft(previous => ({ ...previous, folder })); setReview(undefined); setPicking(false); }}
        onClose={() => setPicking(false)} />}
      <Choices items={choices} indexes={draft.indexes} sets={draft.sets} disabled={busy || needsReload}
        select={(choice, checked) => setDraft(previous => choice.kind === 'index'
          ? { ...previous, indexes: change(previous.indexes, choice.id, checked) } : { ...previous, sets: change(previous.sets, choice.id, checked) })} />
      {catalog?.indexes.cursor != null && <button type="button" disabled={busy} onClick={() => void more('indexes')}>Load more folders</button>}
      {catalog?.projects.cursor != null && <button type="button" disabled={busy} onClick={() => void more('projects')}>Load more index sets</button>}
      <div class="actions">
        {[false, true].map(clear => <button key={String(clear)} type="button" disabled={clear ? !canClear : !canReview || (!draft.indexes.length && !draft.sets.length)}
          onClick={event => {
            original.current = event.currentTarget;
            if (folder && catalog) setReview({ revision: catalog.indexes.revision,
              request: { folders: [folder], index_ids: clear ? [] : [...draft.indexes], index_set_ids: clear ? [] : [...draft.sets] } });
          }}>{clear ? 'Review removal' : 'Review folder default'}</button>)}
      </div>
      {review && <section class="panel">
        <h3>{review.request.index_ids.length || review.request.index_set_ids.length ? 'Save folder default' : 'Clear folder default'}</h3>
        <p>{review.request.folders[0]}</p>
        <p>{namesOf(review.request.index_ids, review.request.index_set_ids) || 'Future opens will use the ordinary folder selection.'}</p>
        <div class="actions">
          <button ref={confirm} type="button" disabled={busy} onClick={() => void apply()}>Apply folder default</button>
          <button type="button" class="secondary" disabled={busy} onClick={() => { setReview(undefined); original.current?.focus(); }}>Cancel</button>
        </div>
      </section>}
      {latestResult !== undefined && ui.TechnicalDetails({ filename: 'airk-workspace-defaults.json', value: latestResult })}
    </section>
  </>;
}
