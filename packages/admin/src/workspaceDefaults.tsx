// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import type { WorkspaceDefault, WorkspaceScopeDefaultRequest, WorkspaceScopeDefaultsResult } from '../../contracts-gen/i3';
import { createNameResolver, type NameEntry } from '../../ui/src/nameResolver';
import { presentationComponents } from '../../ui/src/presentation';
import { presentResult } from '../../ui/src/resultPresenter';
import { absoluteRoot, fields } from '../../ui/src/workbench/search';
import { call, isUnconfirmedChange, type CallResult } from './api';
import { TERMS } from '../../ui/src/terms';
import { useKeptPages } from './catalogList';
import { FolderPicker, readableFolderPath } from './folderPicker';
import { FolderPath, MoreDetails } from './pageParts';
import { Field } from './render';
import { body, isCatalogId, OPS } from './operations';
import { currentSession } from './session';

const ui = presentationComponents<JSX.Element>(h);
const empty = { folder: '', indexes: [] as string[], sets: [] as string[] };
const change = (values: string[], id: string, checked: boolean) => checked ? [...values, id] : values.filter(value => value !== id);
type Choice = NameEntry & { kind: 'index' | 'set'; memberNames?: readonly string[]; members?: number };

/** One folder however it is written: Windows ignores case, a final separator and its long-path prefix. */
function folderKey(path: string): string {
  const readable = readableFolderPath(path);
  return /^(?:[a-z]:|\\\\)/i.test(readable) ? readable.replaceAll('/', '\\').replace(/\\+$/, '').toLowerCase() : readable;
}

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
  return <ul class="airk-compact-list choices" aria-label="Projects and indexes">{items.map(choice => {
    const named = names.resolve(choice.kind, choice.id);
    return <li key={choice.id}>
      <label>
        <input type="checkbox" value={choice.id} checked={(choice.kind === 'index' ? indexes : sets).includes(choice.id)}
          disabled={disabled || named.unavailable} onChange={event => select(choice, event.currentTarget.checked)} />
        {named.label}
      </label>
      {choice.kind === 'set' && choice.members !== undefined && <span class="muted">Project · {choice.members} index{choice.members === 1 ? '' : 'es'}</span>}
      {named.folder && named.folder !== named.label && <FolderPath value={readableFolderPath(named.folder)} />}
      {choice.memberNames?.length ? <details><summary>{choice.memberNames.length} {choice.memberNames.length === 1 ? 'folder' : 'folders'}</summary>
        <ul>{choice.memberNames.map((member, index) => <li key={index}>{member}</li>)}</ul>
      </details> : null}
    </li>;
  })}</ul>;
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

export function WorkspaceDefaults({ live, reload = 0, initialFolder }: {
  /** The VS Code window whose folders this page can also choose. */
  live?: LiveWorkspace;
  /** Counts the Refresh button of a host that has one. */
  reload?: number;
  /** The folder passed by a host when the form opens. */
  initialFolder?: string;
} = {}): JSX.Element {
  const startingDraft = initialFolder ? { ...empty, folder: readableFolderPath(initialFolder) } : empty;
  const [stored, setStored] = useState<WorkspaceScopeDefaultsResult>();
  const [draft, setDraft] = useState(startingDraft);
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(() => currentSession() !== null);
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
  const memberships = useKeptPages({ kind: 'memberships', reload: catalog?.projects.revision ?? 0, skip: !catalog, onRevision: () => undefined });
  const sets = (catalog?.projects.values ?? []).map(set => ({ ...set,
    members: memberships.rows?.filter(row => row.kind === 'membership' && row.value.project_id === set.id).length }));
  const choices: Choice[] = [...sets, ...catalog?.indexes.values ?? []];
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
    setDraft(startingDraft);
    setPicking(false);
    setReview(undefined);
    if (session) void refresh();
    return () => { sequence.current++; pending.current = false; };
  }, [session]);
  const asked = useRef(reload);
  useEffect(() => {
    if (asked.current === reload) return;
    asked.current = reload;
    if (session) void refresh();
  }, [reload]);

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
      setNeedsReload(!received && isUnconfirmedChange(response));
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

  // Completing a path with Tab leaves a separator at its end; a drive's own root keeps it.
  const typed = draft.folder.trim().replace(/^((?:[a-z]:|\\\\).*[^\\/:])[\\/]+$/i, '$1');
  const path = /^[a-z]:\//i.test(typed) ? typed.replaceAll('/', '\\') : typed;
  const full = absoluteRoot(path) !== undefined;
  const row = full ? stored?.entries.find(entry => folderKey(entry.folder) === folderKey(path)) : undefined;
  // A saved default keeps the exact folder the service recorded.
  const folder = row?.folder ?? (full ? typed : undefined);
  const ready = !!stored && !!catalog && !busy && !needsReload && !catalogFailed;
  const needs = [...!typed ? ['enter a folder path'] : !full ? ['enter a full folder path'] : [],
    ...!draft.indexes.length && !draft.sets.length ? ['choose at least one project or index'] : []];
  const error = reply?.kind === 'failed' ? reply.envelope.error : undefined;
  const latestResult = reply?.kind === 'ok' || reply?.kind === 'failed' ? reply.envelope : undefined;
  function start(clear: boolean, button: HTMLButtonElement) {
    original.current = button;
    if (folder && catalog) setReview({ revision: catalog.indexes.revision,
      request: { folders: [folder], index_ids: clear ? [] : [...draft.indexes], index_set_ids: clear ? [] : [...draft.sets] } });
  }
  return <>
    {live && <WindowSelection live={live} />}
    <section aria-labelledby="workspace-defaults-heading">
      <div class="panel">
        <h2 id="workspace-defaults-heading">{TERMS.folderDefaults}</h2>
        <p>A folder default is what AIRK searches when it opens a folder and nothing else is chosen. A change applies the next time the folder is opened.</p>
        {busy && !stored && ui.LoadingState({ message: 'Reading saved folder defaults…' })}
        {reply && !document(reply) && ui.Outcome(presentResult({ phase: 'error', diagnostic: { code: error?.code, class: error?.class },
          context: { action: 'checking the folder default', dispatch: needsReload ? 'unknown' : 'read' } }, {
          title: 'Folder defaults', pending: 'Reading saved folder defaults…', success: () => ({ title: '', status: '' }),
        }))}
        {catalogFailed && <p role="alert">The projects and indexes changed or could not be read. Check them again before you review a change.</p>}
        {(live || needsReload || catalogFailed || reply && !document(reply)) && <div class="actions">
          <button type="button" class="secondary" disabled={busy || !session} onClick={() => void refresh()}>
            {needsReload ? 'Check current settings' : 'Check again'}
          </button>
        </div>}
        {outcome && <p role="status">{outcome === 'saved' ? 'Folder default saved.' : 'Folder default removed.'}</p>}
        {stored && (stored.entries.length ? ui.CompactTable({
          label: 'Saved folder defaults', rows: stored.entries, key: entry => entry.folder,
          columns: [
            { label: 'Folder', cell: entry => <FolderPath value={readableFolderPath(entry.folder)} /> },
            { label: 'Searches', cell: entry => namesOf(entry.index_ids, entry.index_set_ids) },
            { label: 'Action', cell: entry => <button type="button" class="link" aria-label={'Edit ' + readableFolderPath(entry.folder)} disabled={busy}
              onClick={() => { setReview(undefined); setOutcome(undefined);
                setDraft({ folder: readableFolderPath(entry.folder), indexes: entry.index_ids, sets: entry.index_set_ids }); }}>Edit</button> },
          ],
        }) : <p class="muted">No folder defaults are saved.</p>)}
      </div>
      <div class="panel">
        <h2>{row ? 'Change a default' : 'Set a default'}</h2>
        <div class="form">
          <div class="row">
            <Field label="Folder path" wide value={draft.folder} disabled={busy} invalid={!!typed && !full}
              onInput={folder => { setDraft({ ...draft, folder }); setReview(undefined); }} />
            <button type="button" class="secondary" disabled={busy || !session} onClick={() => setPicking(true)}>Browse…</button>
          </div>
          {typed && !full && <p class="need">Enter a full folder path, for example {navigator.platform.startsWith('Win') ? 'C:\\work\\payments' : '/home/me/payments'}.</p>}
        </div>
        {picking && <FolderPicker title="Choose a folder for saved defaults" initial={draft.folder}
          onPick={folder => { setDraft(previous => ({ ...previous, folder: readableFolderPath(folder) })); setReview(undefined); setPicking(false); }}
          onClose={() => setPicking(false)} />}
        <Choices items={choices} indexes={draft.indexes} sets={draft.sets} disabled={busy || needsReload}
          select={(choice, checked) => { setReview(undefined); setDraft(previous => choice.kind === 'index'
            ? { ...previous, indexes: change(previous.indexes, choice.id, checked) } : { ...previous, sets: change(previous.sets, choice.id, checked) }); }} />
        {(catalog?.indexes.cursor != null || catalog?.projects.cursor != null) && <div class="actions">
          {catalog?.projects.cursor != null && <button type="button" class="secondary" disabled={busy} onClick={() => void more('projects')}>Show more projects</button>}
          {catalog?.indexes.cursor != null && <button type="button" class="secondary" disabled={busy} onClick={() => void more('indexes')}>Show more indexes</button>}
        </div>}
        {stored && needs.length > 0 && <p class="need">To continue, {needs.join(' and ')}.</p>}
        <div class="actions">
          <button type="button" disabled={!ready || needs.length > 0} onClick={event => start(false, event.currentTarget)}>Review folder default</button>
          {row && <button type="button" class="secondary" disabled={!ready} onClick={event => start(true, event.currentTarget)}>Review removal</button>}
        </div>
        {review && <section class="panel">
          <h3>{review.request.index_ids.length || review.request.index_set_ids.length ? 'Save folder default' : 'Remove folder default'}</h3>
          <dl class="summary">
            <dt>Folder</dt><dd><FolderPath value={readableFolderPath(review.request.folders[0])} /></dd>
            <dt>Searches</dt><dd>{namesOf(review.request.index_ids, review.request.index_set_ids) || 'What AIRK finds for the folder when it opens.'}</dd>
          </dl>
          <div class="actions">
            <button ref={confirm} type="button" disabled={busy} onClick={() => void apply()}>Apply folder default</button>
            <button type="button" class="secondary" disabled={busy} onClick={() => { setReview(undefined); original.current?.focus(); }}>Cancel</button>
          </div>
        </section>}
        {latestResult !== undefined && <MoreDetails filename="airk-folder-defaults.json" value={latestResult} />}
      </div>
    </section>
  </>;
}
