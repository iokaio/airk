// SPDX-License-Identifier: Apache-2.0
// Where a client starts when it opens in a workspace folder. A starting place
// is a choice, not a permission.
import type { JSX } from 'preact';
import { useState } from 'preact/hooks';
import type { WorkspaceDefault, WorkspaceScopeDefaultRequest } from '../../../contracts-gen/i3';
import { FolderPicker, readableFolderPath } from '../folderPicker';
import { useDraft, type DraftId } from '../kept';
import { body, CALLS } from '../operations';
import type { Catalog } from './catalog';
import { ask, recs, type Rec, type Reply } from './native';
import { Button, Field, Notice, Trouble, useRead, useSent } from './parts';

const entriesOf = (result: Rec): readonly WorkspaceDefault[] | null => Array.isArray(result.entries) ? recs(result.entries) as unknown as WorkspaceDefault[] : null;
const read = (signal?: AbortSignal) => ask(CALLS.scopeDefaults, body.scopeDefaults(), 'reading the starting places', entriesOf, signal);
const isNow = (request: WorkspaceScopeDefaultRequest, entries: readonly WorkspaceDefault[]): boolean => {
  const wanted = [...request.index_ids, ...request.index_set_ids], same = (path: string) => readableFolderPath(path).toLowerCase() === readableFolderPath(request.folders[0]!).toLowerCase();
  const entry = entries.find(item => same(item.folder));
  return wanted.length === 0 ? entry === undefined : entry !== undefined && wanted.every(id => entry.index_ids.includes(id) || entry.index_set_ids.includes(id));
};
/** After a lost answer the list says what AIRK holds. */
async function look(request: WorkspaceScopeDefaultRequest): Promise<Reply<readonly WorkspaceDefault[]>> {
  const list = await read();
  return !list.ok ? { ok: false, failure: { ...list.failure, unknown: true } } : isNow(request, list.value) ? list
    : { ok: false, failure: { code: 'not_listed', message: 'The list of AIRK does not show this change. Look at the list before you try again.', unknown: false } };
}

export function Defaults({ catalog, preset, onClose }: { catalog: Catalog; /** The folder or group that the form starts with. */ preset?: string; onClose(): void }): JSX.Element {
  const list = useRead(read, []);
  const draft = useDraft(`defaults/${preset ?? ''}`, () => ({ path: '', target: preset ?? catalog.folders[0]?.id ?? catalog.groups[0]?.id ?? '' })), { path, target } = draft.value, [picking, setPicking] = useState(false), [said, setSaid] = useState(''), [saved, setSaved] = useState(false), work = useSent<readonly WorkspaceDefault[]>();
  const names = new Map([...catalog.folders, ...catalog.groups].map(item => [item.id, item.name]));
  const done = () => { setSaved(true); list.again(); }, blocked = work.busy || !!work.failure?.unknown;
  const clearFailure = () => { setSaved(false); if (!work.failure?.unknown) work.clear(); };
  const send = (request: WorkspaceScopeDefaultRequest, said: string, of: DraftId | null) => {
    setSaid(said); setSaved(false);
    work.send({ doing: `changing where a client starts in ${readableFolderPath(request.folders[0]!)}`, draft: of, send: () => ask(CALLS.scopeDefault, body.scopeDefault(request), 'saving the starting place', entriesOf), check: () => look(request) }, done);
  };
  return <section class="card" aria-label="Client defaults">
    <div class="section-head"><h3>Client defaults</h3><Button look="link" icon="close" onClick={onClose}>Close</Button></div>
    <p class="muted">A client that opens in this workspace folder starts here. It can still choose any other place that you made available. A default never gives access.</p>
    <Trouble failure={list.failure} again={list.again} />
    {list.value && (list.value.length === 0 ? <p class="muted">No workspace folder has a default.</p> : <ul class="lines">{list.value.map(entry => <li key={entry.folder}>
      <span class="mono grow">{readableFolderPath(entry.folder)}</span><span>{[...entry.index_ids, ...entry.index_set_ids].map(id => names.get(id) ?? 'A removed folder or group').join(', ')}</span>
      <Button look="link" disabled={blocked} label={`Clear the default of ${readableFolderPath(entry.folder)}`} onClick={() => send({ folders: [entry.folder], index_ids: [], index_set_ids: [] }, 'The default is cleared.', null)}>Clear</Button></li>)}</ul>)}
    <form class="field-row" onSubmit={event => { event.preventDefault(); send({ folders: [path.trim()], index_ids: target.startsWith('idx_') ? [target] : [], index_set_ids: target.startsWith('prj_') ? [target] : [] }, 'The default is saved.', draft.id); }}>
      <Field label="Workspace folder" wide mono value={path} onInput={path => { clearFailure(); draft.set({ path }); }} /><Button onClick={() => setPicking(true)}>Browse</Button>
      <label class="field"><span>Starts in</span><select value={target} onChange={event => { clearFailure(); draft.set({ target: event.currentTarget.value }); }}>
        {catalog.folders.length > 0 && <optgroup label="Folders">{catalog.folders.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}</optgroup>}
        {catalog.groups.length > 0 && <optgroup label="Groups">{catalog.groups.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}</optgroup>}</select></label>
      <Button type="submit" busy={work.busy} disabled={blocked || path.trim() === '' || target === ''}>Set default</Button></form>
    <Trouble failure={work.failure} check={() => work.check(done)} />
    {saved && <Notice tone="good">{said}</Notice>}
    {picking && <FolderPicker title="Choose a workspace folder" initial={path} onClose={() => setPicking(false)} onPick={chosen => { clearFailure(); draft.set({ path: readableFolderPath(chosen) }); setPicking(false); }} />}
  </section>;
}
