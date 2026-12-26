// SPDX-License-Identifier: Apache-2.0
// The name, the storage and the end of one folder. Removing a folder keeps its
// files and its index. Deleting the stored index is a step of its own.
import type { JSX } from 'preact';
import { useState } from 'preact/hooks';
import { LIST, type PageProps } from './AdminPage';
import * as actions from './actions';
import { oneStep, review, reviewSource, type Applied, type Reviewed } from './change';
import { readableFolderPath } from '../folderPicker';
import { useDraft } from '../kept';
import type { Folder } from './catalog';
import { num, recs, str, type Rec } from './native';
import { Button, Command, Field, Notice, plural, Review, size, Trouble, useAction, useSent } from './parts';

/** Every storage folder that a purge empties. An index that was moved and never built there has files in two. */
export const storedIn = (preview: Rec): { path: string; size: string }[] => recs(preview.retained_index).flatMap(kept => {
  const path = str(kept.data_root), bytes = num(kept.bytes), files = num(kept.files);
  // "at least" says that AIRK stopped counting.
  return path === null || bytes === null || files === null ? [] : [{ path: readableFolderPath(path), size: `${kept.complete === false ? 'at least ' : ''}${size(bytes)} in ${plural(files, 'file')}` }];
});
export function Storage({ catalog, folder, health, show, reload, reloadHealth, purging }: PageProps & { folder: Folder }): JSX.Element {
  const renamed = `rename/${folder.id}`, draft = useDraft(renamed, () => ({ name: folder.name, from: folder.name })), { name, from } = draft.value, [staged, setStaged] = useState<{ kind: 'remove' | 'purge'; change: Reviewed } | null>(null), [saved, setSaved] = useState('');
  const renaming = useSent<Applied>(), work = useAction(), state = health.get(folder.id) ?? null, done = (text: string) => { setStaged(null); setSaved(text); reload(); reloadHealth(); };
  const renameConflict = draft.id !== null && folder.name !== from && name.trim() !== folder.name;
  const purge = () => void work.run(() => review(catalog.revision, { operation: 'purge_index', id: folder.id, expected_definition_revision: folder.definitionRevision }, `deleting the stored index of ${folder.name}`), value => setStaged({ kind: 'purge', change: value }));
  const remove = () => void work.run(() => reviewSource(catalog.revision, folder.id, { operation: 'retire_index' }, `removing ${folder.name}`), value => setStaged({ kind: 'remove', change: value }));
  const rename = () => { if (!renameConflict) renaming.send(oneStep(catalog.revision, { operation: 'rename_index', id: folder.id, expected_definition_revision: folder.definitionRevision, name: name.trim() }, `renaming ${folder.name}`, draft.id), named); };
  const named = () => { done(`The folder is now called ${name.trim()}.`); };
  return <div class="narrow-page">
    <nav class="crumbs" aria-label="Location"><Button look="link" onClick={() => show(LIST)}>Folders</Button><span aria-hidden="true">/</span><span>{folder.name}</span></nav>
    <header class="page-head"><div><h2 tabIndex={-1}>Storage and removal</h2><p class="muted">{folder.name} · <span class="mono">{folder.path}</span></p></div></header>
    {saved && <Notice tone="good">{saved}</Notice>}
    {staged ? <Review opener={`${staged.kind}-index`} change={staged.change} confirm={folder.name} title={staged.kind === 'remove' ? `Remove ${folder.name}` : `Delete the stored index of ${folder.name}`}
      action={staged.kind === 'remove' ? 'Remove folder' : 'Delete stored index'} onCancel={() => setStaged(null)} onAgain={() => { setStaged(null); reload(); }}
      onDone={() => {
        if (staged.kind === 'purge') purging(folder.id);
        done(staged.kind === 'remove' ? `${folder.name} is removed. Its index is still stored. Delete it below when you no longer need it.` : '');
      }}>
      {staged.kind === 'remove' ? <ul class="effects">
        <li>You and AI agents can no longer search {folder.name}.</li>
        <li>Groups lose the locations of this folder. A group that held nothing else stays, empty, until you delete it under Groups.</li>
        <li>Your files in <span class="mono">{folder.path}</span> stay untouched.</li>
        <li>The index stays in <span class="mono">{folder.storage}</span> until you delete it.</li></ul>
        : <ul class="effects">
          {storedIn(staged.change.preview).map(kept => <li key={kept.path}>AIRK deletes the index in <span class="mono">{kept.path}</span> ({kept.size}).</li>)}
          <li>AIRK deletes this folder’s usage counts. The total of each agent stays.</li>
          <li>Your files in <span class="mono">{folder.path}</span> stay untouched.</li>
          <li>To search this folder again, add it. AIRK then builds a new index.</li></ul>}</Review>
      : folder.removed ? <section class="card"><h3>Stored index</h3>
        {folder.removed === 'kept' ? <><p>This folder is removed, but its index still takes space in <span class="mono">{folder.storage}</span>.</p>
          <Trouble failure={work.failure} /><div class="actions"><Button id="purge-index" busy={work.busy} onClick={purge}>Review and delete</Button></div>
          <p class="muted">In a terminal:</p><Command>{`airk index purge --in ${folder.id}`}</Command></>
          : folder.removed === 'purging' ? <p role="status">AIRK is deleting the stored index. This page can be closed.</p>
          : <p role="status">AIRK has deleted the stored index. Your files in <span class="mono">{folder.path}</span> are untouched. To search this folder again, add it.</p>}</section>
      : <>
        <section class="card"><h3>Name</h3>
          <form class="field-row" onSubmit={event => { event.preventDefault(); rename(); }}>
            <Field label="Folder name" value={name} onInput={name => { if (!renaming.failure?.unknown) renaming.clear(); draft.set({ name }); }} /><Button type="submit" busy={renaming.busy} disabled={renameConflict || name.trim() === '' || name.trim() === folder.name || !!renaming.failure?.unknown}>Rename</Button></form>
          {renameConflict && !renaming.busy && <Notice action={<><Button look="link" onClick={() => { draft.set({ from: folder.name }); if (!renaming.failure?.unknown) renaming.clear(); }}>Keep my name</Button><Button look="link" onClick={() => { draft.clear(); renaming.clear(); }}>Keep {folder.name}</Button></>}>
            This folder was renamed to {folder.name} in another window. Your draft name is {name.trim() || name}.
          </Notice>}
          <Trouble failure={renaming.failure} check={() => renaming.check(named)} /></section>
        <section class="card"><h3>Index</h3>
          <dl class="summary">
            <dt>Private storage</dt><dd class="mono">{folder.storage}</dd>
            <dt>State</dt><dd class="storage-state">{state ? `${state.label}. ${state.text}` : 'Checking…'}</dd>
          </dl>
          <div class="actions storage-actions">
            <Button busy={work.busy} disabled={!state || state.job !== null} onClick={() => void work.run(() => actions.rebuild(folder), () => done('AIRK is building the index again.'))}>Rebuild index</Button>
            <Button onClick={() => show({ name: 'move', folder: folder.id })}>Move index</Button>
            <Button look="link" busy={work.busy} disabled={!state} onClick={() => state && void work.run(() => actions.pause(folder, !state.paused), () => done(state.paused ? 'Indexing continues.' : 'Indexing is paused. Searches use the last index.'))}>{state?.paused ? 'Resume indexing' : 'Pause indexing'}</Button>
          </div></section>
        <section class="card"><h3>Remove folder</h3><p>AIRK stops searching the folder. Your files and the stored index stay.</p>
          <div class="actions"><Button id="remove-index" busy={work.busy} onClick={remove}>Review removal</Button></div></section>
        <Trouble failure={work.failure} />
      </>}
  </div>;
}
