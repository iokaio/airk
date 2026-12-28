// SPDX-License-Identifier: Apache-2.0
// Approving a folder. One review shows the exact folder, its exclusions, its
// private storage and watching. AIRK reads no file before the approval.
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { topicPath } from '../address';
import { call, reviewOf } from '../api';
import { dataLocationOf } from '../dataRootDefault';
import { browse, FolderPicker, joinPath, readableFolderPath } from '../folderPicker';
import { visibleText } from '../helpText';
import { Icon } from '../icons';
import { isCurrentDraft, useDraft, type DraftId } from '../kept';
import { Link } from '../navigation';
import { body, CALLS, type SetupExclusion } from '../operations';
import { pageHost } from '../pageHost';
import { LIST, type PageProps } from './AdminPage';
import { SetupGenerated, type SetupChoice } from './Generated';
import { inWords, placeWords, WHAT } from './generatedFiles';
import { folderOverlaps, type Folder } from './catalog';
import { pickReply, type Failure } from './native';
import { PathForm } from './paths';
import { Button, Field, listOf, Notice, Pill, Switch, Trouble, useAction, useSent } from './parts';
import { SizeReview } from './SizeReview';
import { measureSetup, type Place } from './sizeCheck';
import { CANNOT_TRACK } from './change';
import { approval, setupOf, type Added, type Setup } from './setup';

/** The last part of a path, or '' for a whole drive. */
export function nameOf(path: string): string {
  const last = path.split(/[\\/]+/).filter(Boolean).at(-1) ?? '';
  return /^[a-z]:$/i.test(last) ? '' : last;
}
/** The storage folder of a name: lower case letters, digits and single hyphens. */
export const storageName = (name: string): string => name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 64) || 'index';

const STORAGE_ATTEMPTS = 8;
/** Another automatic place helps only with these. The index of a removed folder is the person's to purge, so AIRK says so and does not step around it. */
const STORAGE_COLLISIONS = new Set(['index_setup_already_registered', 'index_setup_storage_occupied']);
function collectionName(base: string, attempt: number): string {
  if (attempt === 1) return base;
  const suffix = `-${attempt}`;
  return base.slice(0, 64 - suffix.length).replace(/-+$/g, '') + suffix;
}

type Draft = { root: string; name: string | null; storage: string | null; watch: boolean; exclusions: readonly SetupExclusion[]; generated: SetupChoice; editing: boolean; /** The person asked for the review. It is asked for again when they return. */ reviewing: boolean };
const DRAFT = 'add', FORM = 'add-folder', EMPTY: Draft = { root: '', name: null, storage: null, watch: true, exclusions: [], generated: { on: true, kept: [] }, editing: false, reviewing: false };
const FIELD_ERRORS: Record<string, readonly (keyof Draft)[]> = {
  index_setup_path_missing: ['root'],
  index_setup_path_redirected: ['root'],
  index_setup_path_not_a_folder: ['root'],
  index_name_conflict: ['name'],
  automatic_storage_taken: ['name', 'storage'],
  index_setup_already_registered: ['storage'],
  index_setup_storage_occupied: ['storage'],
  index_setup_storage_retained: ['storage'],
  index_setup_paths_overlap: ['root', 'storage'],
  index_setup_exclusion_invalid: ['exclusions'],
  index_setup_exclusion_kind: ['exclusions'],
  index_setup_too_many_exclusions: ['exclusions'],
  generated_files_too_many_places: ['generated', 'exclusions'],
  generated_files_place_invalid: ['generated'],
};
function clearsFailure(code: string, changed: readonly (keyof Draft)[]): boolean {
  const owners = FIELD_ERRORS[code];
  return owners === undefined || owners.some(field => changed.includes(field));
}

export function AddFolder({ catalog, show, go, reload }: PageProps): JSX.Element {
  const draft = useDraft(DRAFT, () => EMPTY), { root, name, storage, watch, exclusions, generated, editing, reviewing } = draft.value, [picking, setPicking] = useState<'root' | 'storage' | null>(null);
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
  const missing = [
    root.trim() === '' ? 'a source folder' : '',
    shownName.trim() === '' && (root.trim() !== '' || name !== null) ? 'a name' : '',
    shownStorage.trim() === '' && (storage !== null || baseProblem !== '') ? 'a storage folder' : '',
  ].filter(Boolean);
  const clearFor = (changed: readonly (keyof Draft)[]) => { if (work.failure && clearsFailure(work.failure.code, changed)) work.clear(); };
  const edit = (patch: Partial<Draft>) => {
    const nextRoot = patch.root !== undefined ? patch.root : root;
    const nextName = patch.name !== undefined ? patch.name : name;
    const nextStorage = patch.storage !== undefined ? patch.storage : storage;
    const nextShownName = nextName ?? nameOf(nextRoot.trim());
    const nextShownStorage = nextStorage ?? (base === null ? '' : readableFolderPath(joinPath(base, storageName(nextShownName))));
    const changed = new Set<keyof Draft>(Object.keys(patch) as (keyof Draft)[]);
    if (nextShownName !== shownName) changed.add('name');
    if (nextShownStorage !== shownStorage) changed.add('storage');
    clearFor([...changed]);
    draft.set(patch);
  };
  const review = ({ exclusions: excluded = exclusions, generated: chosen = generated }: Partial<Pick<Draft, 'exclusions' | 'generated'>> = {}) => {
    const mine = draft.set({ reviewing: true, exclusions: excluded, generated: chosen });
    void work.run(async () => {
      const suggested = storageName(shownName);
      const automatic = storage === null && base !== null;
      for (let attempt = 1; attempt <= STORAGE_ATTEMPTS; attempt++) {
        const collection = collectionName(suggested, attempt);
        const data_root = automatic ? readableFolderPath(joinPath(base, collection)) : shownStorage.trim();
        const reply = await call(CALLS.setupDraft, body.indexSetupDraft({ expected_catalog_revision: catalog.revision, name: shownName.trim(), primary_root: root.trim(), data_root,
          collection, additional_roots: [], setup_watch: watch, ...(excluded.length ? { exclusions: [...excluded] } : {}),
          ...(chosen.on && chosen.kept.length === 0 ? {} : { generated_files: { on: chosen.on, ...(chosen.kept.length ? { kept: chosen.kept.map(place => ({ root: null, place })) } : {}) } }) }));
        const found = pickReply(reply, `checking ${shownName}`, result => setupOf(result, reviewOf(reply), shownName => `adding ${shownName}`));
        if (found.ok) return found;
        if (!automatic || found.failure.unknown || !STORAGE_COLLISIONS.has(found.failure.code) || !isCurrentDraft(mine)) {
          draft.set({ reviewing: false }, mine);
          return found;
        }
      }
      draft.set({ reviewing: false }, mine);
      return { ok: false, failure: { code: 'automatic_storage_taken', message: 'AIRK could not find free storage for this name. Change Name or choose private index storage.', unknown: false } };
    }, setSetup);
  };
  const waiting = useRef(reviewing);
  useEffect(() => { if (waiting.current && ready) { waiting.current = false; review(); } }, [ready]);
  const change = () => { setSetup(null); draft.set({ reviewing: false }); }, leave = () => { draft.clear(); show(LIST); };
  // A new folder has one source folder here. What lies in a folder that is now left out needs no exclusion of its own.
  const leaveOut = (chosen: readonly Place[]) => {
    setSetup(null);
    review({ exclusions: [...exclusions.filter(own => !chosen.some(({ path }) => own.path.startsWith(`${path}/`))), ...chosen.map(({ path }): SetupExclusion => ({ root: null, kind: 'subtree', path }))] });
  };
  const choose = (next: SetupChoice) => { setSetup(null); review({ generated: next }); };

  if (added !== null) return <Done name={added.name} go={go} back={() => { reload(); show(LIST); }} />;
  return <div class="narrow-page">
    <nav class="crumbs" aria-label="Location"><Button look="link" onClick={() => show(LIST)}>Folders</Button><span aria-hidden="true">/</span><span>Add folder</span></nav>
    <header class="page-head"><div><h2 tabIndex={-1}>Approve a folder</h2><p class="muted">AIRK reads only the folders you approve. Your files stay where they are.</p></div></header>
    {setup ? <Approval setup={setup} folders={catalog.folders} onSent={() => draft.set({ reviewing: false })} onBack={change} onLeaveOut={leaveOut} onChoose={choose} onAgain={() => { change(); reload(); }} onAdded={() => { setAdded(setup); reload(); }} onPending={() => { reload(); show(LIST); }} />
      : <section class="card form">
        {/* The path to exclude has a form of its own, so this one stands beside the fields. Nothing changes while the service reviews them. */}
        <form id={FORM} onSubmit={event => { event.preventDefault(); if (ready) review(); }} />
        <fieldset disabled={work.busy}>
          <div class="field-row"><Field label="Source folder" wide mono form={FORM} input={folder} value={root} onInput={root => edit({ root })} /><Button onClick={() => setPicking('root')}>Browse</Button></div>
          <Field label="Name" form={FORM} value={shownName} onInput={name => edit({ name })} note="Searches and commands use this name." />
          <div class="part"><div class="section-head"><h3>Excluded from indexing</h3><Button look="link" disabled={root.trim() === ''} onClick={() => draft.set({ editing: !editing })}>{editing ? 'Done' : 'Edit exclusions'}</Button></div>
            {exclusions.length ? <ul class="chips">{exclusions.map(item => <li key={item.kind + item.path}><span class="mono">{item.path}{item.kind === 'subtree' && '/'}</span>
              {editing && <button type="button" class="button icon" aria-label={`Remove ${item.path}`} onClick={() => edit({ exclusions: exclusions.filter(other => other !== item) })}><Icon name="close" /></button>}</li>)}</ul>
              : <p class="muted">Nothing extra is excluded.</p>}
            <p class="muted">AIRK always leaves out .git and what the ignore files of the folder name. Ignore files handle patterns such as *.pdf.</p>
            {editing && <PathForm draft={`${DRAFT}/path`} label="Folder or file to exclude" action="Exclude" files roots={[{ key: '', path: root.trim() }]} onEdit={() => clearFor(['exclusions'])} onAdd={item => {
              if (!exclusions.some(other => other.path === item.path)) edit({ exclusions: [...exclusions, { root: null, kind: item.kind, path: item.path }] });
            }} />}</div>
          <div class="part"><div class="switch-row spread"><strong>Leave out generated files</strong><Switch label="Leave out generated files" on={generated.on} onChange={on => edit({ generated: { ...generated, on } })} /></div>
            <p class="muted">These are {WHAT}. The review shows what AIRK found.</p>
            {generated.kept.length > 0 && <><p>{generated.on ? 'You keep these in the index:' : 'Kept when you leave them out:'}</p><ul class="chips">{generated.kept.map(place => { const words = inWords(placeWords({ root: '', alias: null, place })); return <li key={words}><span class="mono">{words}</span>
              <button type="button" class="button icon" aria-label={`Do not keep ${words}`} onClick={() => edit({ generated: { ...generated, kept: generated.kept.filter(other => other !== place) } })}><Icon name="close" /></button></li>; })}</ul></>}</div>
          <div class="part"><div class="field-row"><Field label="Private index storage" wide mono form={FORM} value={shownStorage} onInput={storage => edit({ storage })} note="AIRK keeps the index here, outside your folder." /><Button onClick={() => setPicking('storage')}>Browse</Button></div>
            {baseProblem && storage === null && <p class="problem" role="alert">{baseProblem} <Button look="link" onClick={findBase}>Try again</Button></p>}</div>
          <div class="part halves"><div><div class="switch-row"><strong>Watch for saved changes</strong><Switch label="Watch for saved changes" on={watch} onChange={watch => edit({ watch })} /></div><p class="muted">Refresh manually when watching is off.</p></div>
            <div><div class="switch-row"><strong>Available to AI agents</strong><Pill tone="quiet">Off</Pill></div><p class="muted">Enable for all MCP clients later in Admin.</p></div></div>
        </fieldset>
        <Trouble failure={work.failure} />
        {!ready && !work.busy && <p class="muted" role="status">{missing.length ? `Enter ${listOf(missing)} to review this folder.` : 'Finding AIRK’s default storage folder…'}</p>}
        <div class="actions spread"><Button look="link" onClick={leave}>Cancel</Button><Button look="primary" type="submit" form={FORM} icon="arrow" busy={work.busy} disabled={!ready}>Review folder</Button></div>
      </section>}
    {picking && <FolderPicker title={picking === 'root' ? 'Choose the folder to index' : 'Choose a storage folder'} initial={picking === 'root' ? root : shownStorage} allowNew={picking === 'storage'} onClose={() => setPicking(null)}
      onPick={path => { edit(picking === 'root' ? { root: readableFolderPath(path), exclusions: [], generated: { ...generated, kept: [] } } : { storage: readableFolderPath(path) }); setPicking(null); }} />}
  </div>;
}

function overlapNote(path: string, folders: readonly Folder[]): string | null {
  const { same, parents, inside } = folderOverlaps(path, folders);
  const lines = [
    same.length ? `This folder is already added as ${listOf(same)}.` : '',
    parents.length ? `This folder is inside ${listOf(parents)}, which ${parents.length === 1 ? 'is' : 'are'} already added.` : '',
    inside.length ? `This folder contains ${listOf(inside)}, which ${inside.length === 1 ? 'is' : 'are'} already added.` : '',
  ].filter(Boolean);
  return lines.length ? `${lines.join(' ')} You can still add it.` : null;
}

/** The addresses as the service resolved them, which is what the approval covers. */
function Approval({ setup, folders, onSent, onBack, onLeaveOut, onChoose, onAgain, onAdded, onPending }: { setup: Setup; folders: readonly Folder[]; onSent(): DraftId; onBack(): void; /** Reviews the folder again without these subfolders. */ onLeaveOut(chosen: readonly Place[]): void; /** Reviews it again with this choice about generated files. */ onChoose(next: SetupChoice): void; onAgain(): void; onAdded(): void; /** AIRK still works on it, and Admin says when it ends. */ onPending(): void }): JSX.Element {
  const work = useSent<Added>(), heading = useRef<HTMLHeadingElement>(null), failure: Failure | null = work.failure;
  const overlap = overlapNote(setup.root, folders);
  useEffect(() => heading.current?.focus(), []);
  return <section class="card" aria-label={`Review ${setup.name}`}>
    <h3 ref={heading} tabIndex={-1}>Review {setup.name}</h3>
    <dl class="summary">
      <dt>Folder</dt><dd class="mono">{setup.root}</dd>
      <dt>Excluded</dt><dd>{setup.exclusions.length ? setup.exclusions.map(item => <span class="line" key={`${item.root}/${item.kind}/${item.path}`}><span class="mono">{item.root && `${visibleText(item.root)}: `}{visibleText(item.path)}{item.kind === 'subtree' && '/'}</span>
        {item.untracked && <><br />{CANNOT_TRACK}</>}</span>) : 'Only .git and what the ignore files name'}</dd>
      <dt>Private storage</dt><dd class="mono">{setup.storage}</dd>
      <dt>Watch for saved changes</dt><dd>{setup.watch ? 'On' : 'Off'}</dd>
      <dt>Available to AI agents</dt><dd>Off</dd>
      {setup.leftOut !== null && <><dt>Files likely left out</dt><dd>{setup.leftOut}</dd></>}
    </dl>
    {overlap && <Notice>{overlap}</Notice>}
    <SizeReview subject={setup} measure={signal => measureSetup(setup, signal)} disabled={work.busy || failure !== null} onLeaveOut={onLeaveOut}
      generated={found => <SetupGenerated choice={setup.generated} generated={found} disabled={work.busy || failure !== null} onChoose={onChoose} />} />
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
