// SPDX-License-Identifier: Apache-2.0
// Approving a folder. One review shows the exact folder, its exclusions, its
// private storage and watching. AIRK reads no file before the approval.
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { topicPath } from '../address';
import { call, reviewOf } from '../api';
import { dataLocationOf } from '../dataRootDefault';
import { browse, FolderPicker, joinPath, readableFolderPath } from '../folderPicker';
import { Icon } from '../icons';
import { useDraft, type DraftId } from '../kept';
import { Link } from '../navigation';
import { body, CALLS, type SetupExclusion } from '../operations';
import { pageHost } from '../pageHost';
import { LIST, type PageProps } from './AdminPage';
import { pickReply, type Failure } from './native';
import { PathForm } from './paths';
import { Button, Field, Pill, Switch, Trouble, useAction, useSent } from './parts';
import { approval, setupOf, type Added, type Setup } from './setup';

/** The last part of a path, or '' for a whole drive. */
export function nameOf(path: string): string {
  const last = path.split(/[\\/]+/).filter(Boolean).at(-1) ?? '';
  return /^[a-z]:$/i.test(last) ? '' : last;
}
/** The storage folder of a name: lower case letters, digits and single hyphens. */
export const storageName = (name: string): string => name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 64) || 'index';

type Draft = { root: string; name: string | null; storage: string | null; watch: boolean; exclusions: readonly SetupExclusion[]; editing: boolean; /** The person asked for the review. It is asked for again when they return. */ reviewing: boolean };
const DRAFT = 'add', FORM = 'add-folder', EMPTY: Draft = { root: '', name: null, storage: null, watch: true, exclusions: [], editing: false, reviewing: false };

export function AddFolder({ catalog, show, go, reload }: PageProps): JSX.Element {
  const draft = useDraft(DRAFT, () => EMPTY), { root, name, storage, watch, exclusions, editing, reviewing } = draft.value, [picking, setPicking] = useState<'root' | 'storage' | null>(null);
  const [base, setBase] = useState<string | null>(null), [baseProblem, setBaseProblem] = useState(''), [setup, setSetup] = useState<Setup | null>(null), [added, setAdded] = useState<{ name: string } | null>(null);
  const work = useAction(), folder = useRef<HTMLInputElement>(null);
  const findBase = () => void browse(null, false, null).then(found => {
    const place = 'listing' in found ? dataLocationOf(found.listing) : null;
    setBase(place); setBaseProblem(place === null ? 'AIRK could not find its own storage folder. Choose a storage folder.' : '');
  });
  useEffect(findBase, []);
  useEffect(() => { if (setup === null && added === null && !work.busy) folder.current?.focus(); }, [setup]);
  const shownName = name ?? nameOf(root.trim()), shownStorage = storage ?? (base === null ? '' : readableFolderPath(joinPath(base, storageName(shownName))));
  const ready = root.trim() !== '' && shownName.trim() !== '' && shownStorage.trim() !== '';
  const review = () => {
    const mine = draft.set({ reviewing: true });
    void work.run(async () => {
      const reply = await call(CALLS.setupDraft, body.indexSetupDraft({ expected_catalog_revision: catalog.revision, name: shownName.trim(), primary_root: root.trim(), data_root: shownStorage.trim(),
        collection: storageName(shownName), additional_roots: [], setup_watch: watch, ...(exclusions.length ? { exclusions: [...exclusions] } : {}) }));
      const found = pickReply(reply, `checking ${shownName}`, result => setupOf(result, reviewOf(reply), shownName => `adding ${shownName}`));
      if (!found.ok) draft.set({ reviewing: false }, mine);
      return found;
    }, setSetup);
  };
  const waiting = useRef(reviewing);
  useEffect(() => { if (waiting.current && ready) { waiting.current = false; review(); } }, [ready]);
  const change = () => { setSetup(null); draft.set({ reviewing: false }); }, leave = () => { draft.clear(); show(LIST); };

  if (added !== null) return <Done name={added.name} go={go} back={() => { reload(); show(LIST); }} />;
  return <div class="narrow-page">
    <nav class="crumbs" aria-label="Location"><Button look="link" onClick={() => show(LIST)}>Folders</Button><span aria-hidden="true">/</span><span>Add folder</span></nav>
    <header class="page-head"><div><h2 tabIndex={-1}>Approve a folder</h2><p class="muted">AIRK reads only the folders you approve. Your files stay where they are.</p></div></header>
    {setup ? <Approval setup={setup} onSent={() => draft.set({ reviewing: false })} onBack={change} onAgain={() => { change(); reload(); }} onAdded={() => { setAdded(setup); reload(); }} onPending={() => { reload(); show(LIST); }} />
      : <section class="card form">
        {/* The path to exclude has a form of its own, so this one stands beside the fields. Nothing changes while the service reviews them. */}
        <form id={FORM} onSubmit={event => { event.preventDefault(); if (ready) review(); }} />
        <fieldset disabled={work.busy}>
          <div class="field-row"><Field label="Source folder" wide mono form={FORM} input={folder} value={root} onInput={root => draft.set({ root })} /><Button onClick={() => setPicking('root')}>Browse</Button></div>
          <Field label="Name" form={FORM} value={shownName} onInput={name => draft.set({ name })} note="Searches and commands use this name." />
          <div class="part"><div class="section-head"><h3>Excluded from indexing</h3><Button look="link" disabled={root.trim() === ''} onClick={() => draft.set({ editing: !editing })}>{editing ? 'Done' : 'Edit exclusions'}</Button></div>
            {exclusions.length ? <ul class="chips">{exclusions.map(item => <li key={item.kind + item.path}><span class="mono">{item.path}{item.kind === 'subtree' && '/'}</span>
              {editing && <button type="button" class="button icon" aria-label={`Remove ${item.path}`} onClick={() => draft.set({ exclusions: exclusions.filter(other => other !== item) })}><Icon name="close" /></button>}</li>)}</ul>
              : <p class="muted">Nothing extra is excluded.</p>}
            <p class="muted">AIRK always leaves out .git and what the ignore files of the folder name. Ignore files handle patterns such as *.pdf.</p>
            {editing && <PathForm draft={`${DRAFT}/path`} label="Folder or file to exclude" action="Exclude" files roots={[{ key: '', path: root.trim() }]} onAdd={item => {
              if (!exclusions.some(other => other.path === item.path)) draft.set({ exclusions: [...exclusions, { root: null, kind: item.kind, path: item.path }] });
            }} />}</div>
          <div class="part"><div class="field-row"><Field label="Private index storage" wide mono form={FORM} value={shownStorage} onInput={storage => draft.set({ storage })} note="AIRK keeps the index here, outside your folder." /><Button onClick={() => setPicking('storage')}>Browse</Button></div>
            {baseProblem && storage === null && <p class="problem" role="alert">{baseProblem} <Button look="link" onClick={findBase}>Try again</Button></p>}</div>
          <div class="part halves"><div><div class="switch-row"><strong>Watch for saved changes</strong><Switch label="Watch for saved changes" on={watch} onChange={watch => draft.set({ watch })} /></div><p class="muted">Refresh manually when watching is off.</p></div>
            <div><div class="switch-row"><strong>Available to AI agents</strong><Pill tone="quiet">Off</Pill></div><p class="muted">Enable for all MCP clients later in Admin.</p></div></div>
        </fieldset>
        <Trouble failure={work.failure} />
        <div class="actions spread"><Button look="link" onClick={leave}>Cancel</Button><Button look="primary" type="submit" form={FORM} icon="arrow" busy={work.busy} disabled={!ready}>Review folder</Button></div>
      </section>}
    {picking && <FolderPicker title={picking === 'root' ? 'Choose the folder to index' : 'Choose a storage folder'} initial={picking === 'root' ? root : shownStorage} allowNew={picking === 'storage'} onClose={() => setPicking(null)}
      onPick={path => { draft.set(picking === 'root' ? { root: readableFolderPath(path), exclusions: [] } : { storage: readableFolderPath(path) }); setPicking(null); }} />}
  </div>;
}

/** The addresses as the service resolved them, which is what the approval covers. */
function Approval({ setup, onSent, onBack, onAgain, onAdded, onPending }: { setup: Setup; onSent(): DraftId; onBack(): void; onAgain(): void; onAdded(): void; /** AIRK still works on it, and Admin says when it ends. */ onPending(): void }): JSX.Element {
  const work = useSent<Added>(), heading = useRef<HTMLHeadingElement>(null), failure: Failure | null = work.failure;
  useEffect(() => heading.current?.focus(), []);
  return <section class="card" aria-label={`Review ${setup.name}`}>
    <h3 ref={heading} tabIndex={-1}>Review {setup.name}</h3>
    <dl class="summary">
      <dt>Folder</dt><dd class="mono">{setup.root}</dd>
      <dt>Excluded</dt><dd>{setup.exclusions.length ? setup.exclusions.map(item => <span class="mono line" key={item.path}>{item.path}{item.kind === 'subtree' && '/'}</span>) : 'Only .git and what the ignore files name'}</dd>
      <dt>Private storage</dt><dd class="mono">{setup.storage}</dd>
      <dt>Watch for saved changes</dt><dd>{setup.watch ? 'On' : 'Off'}</dd>
      <dt>Available to AI agents</dt><dd>Off</dd>
      {setup.leftOut !== null && <><dt>Files likely left out</dt><dd>{setup.leftOut}</dd></>}
    </dl>
    <Trouble failure={failure} />
    <div class="actions spread"><Button look="link" disabled={work.busy} onClick={onBack}>Change</Button>
      {failure?.unknown ? <Button look="primary" busy={work.busy} onClick={() => work.check(onAdded, onPending)}>Check what happened</Button>
        : failure ? <Button look="primary" onClick={onAgain}>Review again</Button>
        : <Button look="primary" icon="arrow" busy={work.busy} onClick={() => work.send(approval(setup, onSent()), onAdded, onPending)}>Approve and index</Button>}</div>
  </section>;
}

function Done({ name, go, back }: { name: string; go: PageProps['go']; back(): void }): JSX.Element {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), []);
  return <section class="card first">
    <span class="tile large"><Icon name="check" size={36} /></span>
    <h2 ref={heading} tabIndex={-1}>{name} is approved</h2><p>AIRK is building its first index. You can open the Workbench now. Results appear when the index is ready.</p>
    <div class="actions"><Button look="primary" icon="panel" onClick={() => { pageHost().openWorkbench({ base: { kind: 'named', name: `folder:${name}` } }, go); }}>Open Workbench</Button><Button look="link" onClick={back}>Follow progress in Folders</Button></div>
    <p class="muted">AI agents cannot read it yet. <Link to={topicPath('mcp')} go={go}>How sharing works</Link></p>
  </section>;
}
