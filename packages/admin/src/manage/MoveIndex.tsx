// SPDX-License-Identifier: Apache-2.0
// Other private storage for the index of one folder. AIRK builds the index
// again there and then deletes the old one. The folder itself does not move.
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { call, reviewOf } from '../api';
import { FolderPicker, readableFolderPath } from '../folderPicker';
import { useDraft, type DraftId } from '../kept';
import { body, CALLS } from '../operations';
import { LIST, type PageProps } from './AdminPage';
import type { Folder } from './catalog';
import { NextStep } from './Folders';
import { progressText, type Health } from './health';
import { pickReply, type Failure } from './native';
import { Button, Field, Notice, plural, Trouble, useAction, useSent } from './parts';
import { approval, setupOf, type Added, type Setup } from './setup';

/** A folder brings its exclusions along, so the limit of a new folder has another remedy here. */
const moveFailure = (failure: Failure | null): Failure | null => failure?.code !== 'index_setup_too_many_exclusions' ? failure
  : { ...failure, message: 'This folder has more than 64 exclusions, so AIRK cannot move its index. Combine some of them first.' };

export function MoveIndex({ catalog, folder, health, show, reload, reloadHealth }: PageProps & { folder: Folder }): JSX.Element {
  const draft = useDraft(`move/${folder.id}`, () => ({ storage: '', reviewing: false })), { storage, reviewing } = draft.value, [picking, setPicking] = useState(false), [setup, setSetup] = useState<Setup | null>(null), [moved, setMoved] = useState(false);
  const work = useAction(), old = useRef(folder.storage), field = useRef<HTMLInputElement>(null), state = folder.storage === old.current ? null : health.get(folder.id) ?? null, back = () => show({ name: 'storage', folder: folder.id });
  const review = () => { const mine = draft.set({ reviewing: true }); void work.run(async () => {
    const reply = await call(CALLS.moveDraft, body.indexMoveDraft(catalog.revision, folder.id, storage.trim()));
    const found = pickReply(reply, `checking the new storage of ${folder.name}`, result => setupOf(result, reviewOf(reply), name => `moving the index of ${name}`));
    if (!found.ok) draft.set({ reviewing: false }, mine);
    return found;
  }, setSetup); };
  // A review that was open is asked for again.
  useEffect(() => { if (reviewing) review(); }, []);
  useEffect(() => { if (setup === null && !work.busy) field.current?.focus(); }, [setup]);
  const change = () => { setSetup(null); draft.set({ reviewing: false }); };
  return <div class="narrow-page">
    <nav class="crumbs" aria-label="Location"><Button look="link" onClick={() => show(LIST)}>Folders</Button><span aria-hidden="true">/</span><Button look="link" onClick={back}>{folder.name}</Button><span aria-hidden="true">/</span><span>Move index</span></nav>
    <header class="page-head"><div><h2 tabIndex={-1}>Move the index</h2><p class="muted">Keep the index of {folder.name} in another folder, such as one on a larger drive. Your files stay where they are.</p></div></header>
    {moved && setup ? <section class="card"><Notice tone="good">AIRK now keeps the index of {folder.name} in {setup.storage}.</Notice>
        <Progress folder={folder} old={old.current} state={state} after={() => { reload(); reloadHealth(); }} />
        <div class="actions"><Button look="primary" busy={folder.storage === old.current} onClick={() => show(LIST)}>Follow progress in Folders</Button></div></section>
      : setup ? <Approval setup={setup} old={old.current} onSent={() => draft.set({ reviewing: false })} onBack={change} onAgain={() => { change(); reload(); }} onDone={() => { setMoved(true); reload(); }} onPending={() => { reload(); show(LIST); }} />
      : <form class="card form" onSubmit={event => { event.preventDefault(); if (storage.trim() !== '') review(); }}>
        <dl class="summary"><dt>Stored now in</dt><dd class="mono">{folder.storage}</dd></dl>
        <div class="field-row"><Field label="New index storage" wide mono input={field} disabled={work.busy} value={storage} onInput={storage => { work.clear(); draft.set({ storage }); }} note="Choose an empty or new folder outside your indexed folders." /><Button disabled={work.busy} onClick={() => setPicking(true)}>Browse</Button></div>
        <Trouble failure={moveFailure(work.failure)} />
        {storage.trim() === '' && !work.busy && <p class="muted" role="status">Enter a new index storage folder to review the move.</p>}
        <div class="actions spread"><Button look="link" onClick={() => { draft.clear(); back(); }}>Cancel</Button><Button look="primary" type="submit" icon="arrow" busy={work.busy} disabled={storage.trim() === ''}>Review move</Button></div>
      </form>}
    {picking && <FolderPicker title="Choose a storage folder" initial={storage || folder.storage} allowNew onClose={() => setPicking(false)} onPick={path => { work.clear(); draft.set({ storage: readableFolderPath(path) }); setPicking(false); }} />}
  </div>;
}

/**
 * What the index in the new storage does now. Two things follow each other there and are said apart: searches use the new
 * index as soon as a part of it answers, and AIRK deletes the old one only after a complete build. No reply says that the
 * build was complete, so the page states the rule, and a build that was stopped or failed keeps its next step.
 */
function Progress({ folder, old, state, after }: { folder: Folder; old: string; state: Health | null; after(): void }): JSX.Element {
  if (state === null) return <p role="status">AIRK is reading the state of the new index…</p>;
  const settled = state.job !== null || state.searchable && state.label === 'Ready';
  return <><p role="status">{state.searchable ? 'Searches use the new index now.' : `Searches cannot read ${folder.name} until the new index is ready.`}{state.job && ` AIRK is building the index there. ${progressText(state.job)}.`}</p>
    <p>AIRK deletes the old index in <span class="mono">{old}</span> after the new one is built completely.</p>
    {!settled && <><Notice tone={state.tone === 'bad' ? 'bad' : 'wait'}>{state.text}</Notice><div class="actions"><NextStep folder={folder} state={state} after={after} /></div></>}</>;
}

function Approval({ setup, old, onSent, onBack, onAgain, onDone, onPending }: { setup: Setup; old: string; onSent(): DraftId; onBack(): void; onAgain(): void; onDone(): void; /** AIRK still works on it, and Admin says when it ends. */ onPending(): void }): JSX.Element {
  const work = useSent<Added>(), heading = useRef<HTMLHeadingElement>(null), failure = moveFailure(work.failure);
  useEffect(() => heading.current?.focus(), []);
  return <section class="card" aria-label={`Review the move of ${setup.name}`}>
    <h3 ref={heading} tabIndex={-1}>Review the move of {setup.name}</h3>
    <dl class="summary"><dt>From</dt><dd class="mono">{old}</dd><dt>To</dt><dd class="mono">{setup.storage}</dd></dl>
    <ul class="effects">
      <li>AIRK builds the index again in the new folder. Until it is ready, searches and the Workbench cannot read {setup.name}.</li>
      <li>AIRK then deletes the old index.</li>
      <li>The name, the groups, sharing with AI agents{setup.exclusions.length > 0 ? `, watching and ${plural(setup.exclusions.length, 'exclusion')}` : ' and watching'} stay as they are.</li>
      <li>Limits that were set only for this folder return to the default.</li>
      <li>Your files in <span class="mono">{setup.root}</span> stay untouched.</li></ul>
    <Trouble failure={failure} />
    <div class="actions spread"><Button look="link" disabled={work.busy} onClick={onBack}>Change</Button>
      {failure?.unknown ? <Button look="primary" busy={work.busy} onClick={() => work.check(onDone, onPending)}>Check what happened</Button>
        : failure ? <Button look="primary" onClick={onAgain}>Review again</Button>
        : <Button look="primary" icon="arrow" busy={work.busy} onClick={() => work.send(approval(setup, onSent()), onDone, onPending)}>Move index</Button>}</div>
  </section>;
}
