// SPDX-License-Identifier: Apache-2.0
// One shared list of what AI agents may read. A folder is on or off for every
// client, and a subfolder can be left out. A group never changes it.
import type { JSX } from 'preact';
import { useLayoutEffect, useMemo, useState } from 'preact/hooks';
import { pathOf } from '../address';
import { Link } from '../navigation';
import { Icon } from '../icons';
import { useDraft } from '../kept';
import { LIST, type PageProps } from './AdminPage';
import { readSources, sameLocation, type Folder, type Location } from './catalog';
import { review, type Reviewed } from './change';
import { Defaults } from './Defaults';
import { PathForm } from './paths';
import { rec, recs, str, type Rec } from './native';
import { Button, Notice, Pill, plural, Review, Switch, Trouble, useAction, useRead } from './parts';

export type SharingDraft = { on: boolean; exceptions: readonly Location[] };
export const sameSharing = (a: SharingDraft, b: SharingDraft): boolean =>
  a.on === b.on && a.exceptions.length === b.exceptions.length && a.exceptions.every(at => b.exceptions.some(other => sameLocation(at, other)));
export const sharingRequest = (folder: Folder, draft: SharingDraft): Rec & { operation: string } =>
  ({ operation: 'set_agent_availability', id: folder.id, expected_revision: folder.sharing.revision, enabled: draft.on, exclusions: draft.exceptions });

/** What AI agents may read now, from what is saved. A folder that waits for a review stays closed, whatever is saved. */
const inForce = ({ sharing }: Folder): string => !sharing.on || sharing.review ? 'AI agents cannot read this folder.' : sharing.exceptions.length ? 'All indexed content is available except the subfolders listed here.' : 'All indexed content is available.';
/** The same while the list shows choices that are not saved, so the saved exceptions are named here. */
const stillInForce = (folder: Folder): string => !folder.sharing.on || folder.sharing.review || !folder.sharing.exceptions.length ? inForce(folder)
  : `All indexed content is available except ${folder.sharing.exceptions.map(at => at.path || 'the whole folder').join(', ')}.`;

export function Sharing(props: PageProps & { folder: string; fromUsage?: boolean }): JSX.Element {
  const { catalog, show, reload, checked } = props, folder = catalog.folders.find(item => item.id === props.folder) ?? catalog.folders[0];
  const kept = useDraft('sharing', () => ({ of: new Map() as ReadonlyMap<string, SharingDraft> })), drafts = kept.value.of, [adding, setAdding] = useState(false), [defaults, setDefaults] = useState(false);
  const [staged, setStaged] = useState<{ folder: Folder; draft: SharingDraft; change: Reviewed }[]>([]), [saved, setSaved] = useState(''), work = useAction();
  const draftOf = (item: Folder): SharingDraft => drafts.get(item.id) ?? { on: item.sharing.on, exceptions: item.sharing.exceptions };
  // A folder in review is saved again even when nothing else changed: that is how its owner settles it.
  const changed = catalog.folders.filter(item => drafts.has(item.id) && (item.sharing.review !== null || !sameSharing(draftOf(item), { on: item.sharing.on, exceptions: item.sharing.exceptions })));
  const set = (item: Folder, draft: SharingDraft) => { setSaved(''); work.clear(); kept.set({ of: new Map(drafts).set(item.id, draft) }); };
  const drop = () => { kept.clear(); setStaged([]); setAdding(false); work.clear(); };
  // Every change moves the catalog revision, so changes to several folders are reviewed and saved one after the other.
  const next = changed[0];
  const start = () => next && void work.run(() => review(catalog.revision, sharingRequest(next, draftOf(next)), `changing what AI agents may read in ${next.name}`),
    change => setStaged([{ folder: next, draft: draftOf(next), change }]));
  const now = staged[0];
  useLayoutEffect(() => { if (props.fromUsage) document.querySelector<HTMLElement>('.choice[aria-pressed="true"] ~ [role="switch"]')?.focus(); }, [props.folder, props.fromUsage]);
  const names = useMemo(() => new Map([...catalog.folders].map(item => [item.id, item.name])), [catalog]);
  if (!folder) return <Notice action={<Button look="link" onClick={() => show(LIST)}>All folders</Button>}>Add a folder first.</Notice>;
  const draft = draftOf(folder), unsaved = (item: Folder) => changed.includes(item) && <Pill tone="wait">Not saved</Pill>;
  const held = folder.sharing.exceptions, settled = (at: Location) => held.some(other => sameLocation(at, other)), dropped = held.filter(at => !draft.exceptions.some(other => sameLocation(at, other)));
  return <>
    <nav class="crumbs" aria-label="Location">{props.fromUsage ? <Link to={pathOf('usage')} go={props.go} look="button link">Back to Usage</Link> : <Button look="link" onClick={() => show(LIST)}>Folders</Button>}<span aria-hidden="true">/</span><span>Available to AI agents</span></nav>
    <header class="page-head"><div><h2 tabIndex={-1}>Available to AI agents</h2><p class="muted">Any local program that can reach the MCP or HTTP tools can read what you enable here.</p></div>
      <Button look="link" icon="person" onClick={() => setDefaults(open => !open)}>Set client defaults</Button></header>
    {defaults && <Defaults {...props} onClose={() => setDefaults(false)} />}
    {now ? <Review opener="review-sharing" key={now.change.review} change={now.change} title={`Review sharing for ${now.folder.name}`} action="Save sharing" onCancel={() => setStaged([])}
        onAgain={() => { setStaged([]); reload(); }}
        onDone={() => {
          setStaged([]); const rest = new Map(drafts), draft = rest.get(now.folder.id);
          if (draft && sameSharing(draft, now.draft)) rest.delete(now.folder.id);
          if (rest.size) kept.set({ of: rest }); else kept.clear();
          setSaved(`Sharing for ${now.folder.name} is saved. New reads follow it now.`); reload();
        }}><Impact folder={now.folder} draft={now.draft} preview={now.change.preview} names={names} />
        {changed.length > 1 && <p class="muted">You review {plural(changed.length - 1, 'more folder')} after this one.</p>}</Review>
      // Nothing changes while the service reviews the choices.
      : <><fieldset disabled={work.busy}>
        <div class="split">
          <section class="card" aria-label="Indexed folders"><h3>Indexed folders</h3>
            <ul class="choices">{catalog.folders.map(item => { const of = draftOf(item); return <li key={item.id} class={item.id === folder.id ? 'chosen' : undefined}>
              <button type="button" class="choice" aria-pressed={item.id === folder.id ? 'true' : 'false'} onClick={() => { setAdding(false); show({ name: 'sharing', folder: item.id }); }}>
                <Icon name="folder" /><span class="grow"><strong>{item.name}</strong><span class="path">{item.path}</span></span></button>
              {unsaved(item)}<Switch label={`${item.name} is available to AI agents`} on={of.on} onChange={on => set(item, { ...of, on })} /></li>; })}</ul>
            <p class="muted">New folders start with MCP off.<br />Your own Workbench stays unchanged.</p>
          </section>
          <section class="card" aria-label={folder.name}>
            <h3>{folder.name} {folder.sharing.review ? <Pill tone="wait">Needs review</Pill> : <Pill tone={folder.sharing.on && !checked ? 'good' : 'quiet'}>{folder.sharing.on ? 'All clients' : 'Off'}</Pill>}</h3>
            {changed.includes(folder) ? <><p class="muted">{checked ?? 'Now'}: {stillInForce(folder)}</p>
              <p>{unsaved(folder)} {draft.on === folder.sharing.on ? 'Your changes to the exceptions take' : draft.on ? 'Your choice to make this folder available takes' : 'Your choice to close this folder takes'} effect when you review and save.</p></>
              : <p class="muted">{checked && `${checked}: `}{inForce(folder)}</p>}
            {folder.sharing.review && <Notice action={<Button look="link" onClick={() => set(folder, { ...draft })}>Keep these choices</Button>}>{REVIEW[folder.sharing.review] ?? 'The folder changed on the disk. Check these choices again.'}</Notice>}
            <div class="section-head"><h4>Manage exceptions</h4><Button id="add-exception" look="link" icon="plus" onClick={() => setAdding(open => !open)}>Add subfolder</Button></div>
            {adding && <ExceptionForm key={folder.id} folder={folder} onAdd={at => { if (!draft.exceptions.some(other => sameLocation(at, other))) set(folder, { ...draft, exceptions: [...draft.exceptions, at] }); setAdding(false); }} />}
            {draft.exceptions.length === 0 ? <p class="muted">No exceptions.</p>
              : <ul class="lines">{draft.exceptions.map(at => <li key={at.source_root_id + at.path}><Icon name="folder" /><span class="mono grow">{at.path || 'The whole folder'}</span>{settled(at) ? <Pill tone="wait">Excluded</Pill> : <Pill tone="wait">Not saved</Pill>}
                <Button look="link" label={`Remove the exception ${at.path}`} onClick={() => set(folder, { ...draft, exceptions: draft.exceptions.filter(other => !sameLocation(at, other)) })}>Remove</Button></li>)}</ul>}
            {dropped.length > 0 && <p class="muted">Still excluded until you save: {dropped.map(at => at.path || 'the whole folder').join(', ')}</p>}
            <p class="muted">Changing a group cannot override this exception.</p>
          </section>
        </div></fieldset>
        <Trouble failure={work.failure} />
        {saved && <Notice tone="good">{saved}</Notice>}
        {changed.length > 0 && <div class="save-bar"><Notice>Review sharing before saving. This changes future reads for all clients.</Notice>
          <Button look="link" disabled={work.busy} onClick={drop}>Cancel</Button><Button id="review-sharing" look="primary" icon="arrow" busy={work.busy} onClick={start}>Review changes</Button></div>}
      </>}
  </>;
}
const REVIEW: Record<string, string> = {
  root_replaced: 'Another folder is now at this path, so AI agents cannot read it. Check these choices again.',
  roots_changed: 'The folder has other source folders now, so AI agents cannot read it. Check these choices again.',
  exclusion_missing: 'An exception names a subfolder that is gone, so AI agents cannot read this folder. Check these choices again.',
};

function ExceptionForm({ folder, onAdd }: { folder: Folder; onAdd(at: Location): void }): JSX.Element {
  const sources = useRead(signal => readSources(folder.id, signal), [folder.id]);
  if (sources.failure) return <Trouble failure={sources.failure} again={sources.again} />;
  return sources.value === null ? <p class="muted" role="status">Reading the folder…</p>
    : <PathForm draft={`exception/${folder.id}`} label="Subfolder" action="Add exception" files={false} roots={sources.value.map(source => ({ key: source.id, path: source.path }))}
      onAdd={chosen => onAdd({ index_id: folder.id, source_root_id: chosen.root, path: chosen.path })} />;
}

/** The effect that the service calculated for this change. */
function Impact({ folder, draft, preview, names }: { folder: Folder; draft: SharingDraft; preview: Rec; names: ReadonlyMap<string, string> }): JSX.Element {
  const impact = rec(preview.availability_impact), denied = recs(impact?.denied), others = Array.isArray(impact?.folders) ? impact.folders.map(str).filter(id => id !== null) : [];
  const defaults = Array.isArray(impact?.defaults) ? impact.defaults.length : 0, before = impact?.visible_before === true, after = impact?.visible_after === true;
  return <ul class="effects">
    <li>{after ? before ? `Every local MCP client can still read ${folder.name}.` : `Every local MCP client can read ${folder.name}.`
      : draft.on ? `AI agents still cannot read ${folder.name}, because all of it stays closed.` : `AI agents can no longer read ${folder.name}.`}</li>
    {draft.on && denied.map((row, at) => <li key={at}><span class="mono">{str(rec(row.at)?.path) || 'The whole folder'}</span> stays closed{str(row.folder) && str(row.folder) !== folder.id ? `, because of ${names.get(str(row.folder)!) ?? 'another folder'}` : ''}.</li>)}
    {others.length > 0 && <li>This also changes what agents can read in {others.map(id => names.get(id) ?? 'another folder').join(', ')}, because the folders overlap.</li>}
    {defaults > 0 && <li>{plural(defaults, 'saved starting place')} of a client is in a folder that changes.</li>}
    {impact?.truncated === true && <li>AIRK lists only a part of the effects here.</li>}
    <li>Reads that are already answered are not taken back.</li>
  </ul>;
}
