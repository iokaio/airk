// SPDX-License-Identifier: Apache-2.0
// Approved folders: their state, their index and what AI agents may read.
import type { JSX } from 'preact';
import { useRef, useState } from 'preact/hooks';
import { pathOf, topicPath } from '../address';
import { Icon } from '../icons';
import { Link } from '../navigation';
import { pageHost } from '../pageHost';
import { AddFolder } from './AddFolder';
import { LIST, type PageProps } from './AdminPage';
import * as actions from './actions';
import type { Catalog, Folder } from './catalog';
import { Exclusions } from './Exclusions';
import { MoveIndex } from './MoveIndex';
import { progressText, type Health } from './health';
import { Sharing } from './Sharing';
import { Storage } from './Storage';
import { Button, Notice, Pill, plural, Switch, Trouble, useAction } from './parts';

export function Folders(props: PageProps): JSX.Element {
  const { catalog, view, show } = props, back = () => show(LIST), last = useRef<Folder | null>(null);
  if (view.name === 'add') return <AddFolder {...props} />;
  if (view.name === 'sharing') return <Sharing {...props} folder={view.folder} />;
  if (view.name === 'exclusions' || view.name === 'storage' || view.name === 'move') {
    const listed = catalog.folders.find(item => item.id === view.folder) ?? catalog.removed.find(item => item.id === view.folder);
    if (listed) last.current = listed;
    // A removed folder leaves the list for good only when its stored index is deleted, and this page still says so.
    const known = last.current?.id === view.folder ? last.current : null, folder = listed ?? (known?.removed ? { ...known, removed: 'deleted' as const } : undefined);
    if (!folder) return <Notice action={<Button look="link" onClick={back}>All folders</Button>}>This folder is no longer in AIRK.</Notice>;
    if (view.name === 'move' && !folder.removed) return <MoveIndex key={folder.id} {...props} folder={folder} />;
    return view.name === 'exclusions' ? <Exclusions key={folder.id} {...props} folder={folder} /> : <Storage key={folder.id} {...props} folder={folder} />;
  }
  return catalog.folders.length === 0 && stored(catalog).length === 0 ? <FirstFolder {...props} /> : <List {...props} />;
}

/** Removed folders with an index on the disk. Nothing is left to do for the others. */
const stored = (catalog: Catalog) => catalog.removed.filter(folder => folder.removed !== 'deleted');

function FirstFolder({ show, go }: PageProps): JSX.Element {
  return <>
    <section class="card first">
      <span class="tile large"><Icon name="folder" size={36} /></span>
      <h2>Add your first folder</h2>
      <p>Review the location, exclusions and private storage before indexing.<br />New folders stay off for MCP until you enable them.</p>
      <Button look="primary" icon="plus" onClick={() => show({ name: 'add' })}>Add folder</Button>
    </section>
    <footer class="page-foot"><Link to={topicPath('getting-started')} go={go} look="button link"><Icon name="book" /><span>Getting started</span></Link></footer>
  </>;
}

function List(props: PageProps): JSX.Element {
  const { catalog, show, go } = props, removed = stored(catalog), [open, setOpen] = useState<ReadonlySet<string>>(new Set(catalog.folders.slice(0, 1).map(folder => folder.id)));
  const toggle = (id: string) => setOpen(now => { const next = new Set(now); if (!next.delete(id)) next.add(id); return next; });
  return <>
    <header class="page-head"><div><h2 tabIndex={-1}>Indexed folders</h2><p class="muted">Only approved folders are searchable. Your source files stay untouched.</p></div>
      <Button look="primary" icon="plus" onClick={() => show({ name: 'add' })}>Add folder</Button></header>
    {catalog.folders.length === 0 && <p class="muted">No folder is approved.</p>}
    <ul class="cards">{catalog.folders.map(folder => <Card key={folder.id} {...props} folder={folder} state={props.health.get(folder.id) ?? null} open={open.has(folder.id)} toggle={() => toggle(folder.id)} />)}</ul>
    {removed.length > 0 && <section class="removed"><h2>Removed folders</h2>
      <p class="muted">AIRK no longer searches these folders. Their files are untouched.</p>
      <ul class="cards">{removed.map(folder => <li key={folder.id} class="card row">
        <div class="grow"><strong>{folder.name}</strong><p class="path">{folder.path}</p></div>
        <span class="muted">{folder.removed === 'kept' ? 'The index is still stored' : 'AIRK is deleting the index'}</span>
        {folder.removed === 'kept' && <Button look="link" onClick={() => show({ name: 'storage', folder: folder.id })}>Review the stored index</Button>}
      </li>)}</ul></section>}
    <footer class="page-foot"><Link to={pathOf('diagnostics')} go={go} look="button link"><Icon name="service" /><span>Diagnostics</span></Link></footer>
  </>;
}

/** What a person can do next about the state of an index. */
export function NextStep({ folder, state, after }: { folder: Folder; state: Health; after(): void }): JSX.Element {
  const work = useAction(), run = (action: () => ReturnType<typeof actions.refresh>) => void work.run(action, after);
  return <>
    {state.job ? <Button look="link" icon="close" busy={work.busy} onClick={() => run(() => actions.stopJob(state.job!.id))}>Stop indexing</Button>
      : state.paused ? <Button look="link" icon="refresh" busy={work.busy} onClick={() => run(() => actions.pause(folder, false))}>Resume indexing</Button>
      : state.needsRebuild ? <Button look="link" icon="refresh" busy={work.busy} onClick={() => run(() => actions.rebuild(folder))}>Rebuild</Button>
      : <Button look="link" icon="refresh" busy={work.busy} onClick={() => run(() => actions.refresh(folder))}>Refresh now</Button>}
    <Trouble failure={work.failure} />
  </>;
}

function Card({ folder, state, open, toggle, show, go, reloadHealth, checked }: PageProps & { folder: Folder; state: Health | null; open: boolean; toggle(): void }): JSX.Element {
  const watching = useAction(), more = `folder-${folder.id}`;
  const openWorkbench = () => { pageHost().openWorkbench({ base: { kind: 'named', name: `folder:${folder.name}` } }, go); };
  return <li class="card">
    <div class="card-head">
      <span class="tile"><Icon name="folder" size={22} /></span>
      <div class="grow"><h3>{folder.name} {state ? <Pill tone={checked ? 'quiet' : state.tone}>{state.label}</Pill> : <Pill tone="quiet">Checking</Pill>}</h3>
        <p class="path">{folder.path}</p>
        {/* The state arrives later. Its lines and its action keep their place, so that nothing moves under the pointer. */}
        {!state && <><p class="muted">AIRK is reading the state of this index.</p><p class="muted facts"><span>Revision <span class="mono">…</span></span></p></>}
        {state && <p class="muted">{checked && `${checked}. `}{state.text}{state.job && ` ${progressText(state.job)}.`}</p>}
        {state && (state.revision || state.files !== null) && <p class="muted facts">
          {state.revision && <span>Revision <span class="mono">{state.revision}</span></span>}
          {state.files !== null && <span>{plural(state.files, 'file')}</span>}
          {state.leftOut > 0 && <span>{plural(state.leftOut, 'file')} left out</span>}</p>}
      </div>
      <Button look={open ? 'primary' : 'link'} icon="panel" onClick={openWorkbench}>Open Workbench</Button>
      <button type="button" class="button icon" aria-label={`Actions for ${folder.name}`} aria-expanded={open ? 'true' : 'false'} aria-controls={more} onClick={toggle}><Icon name="chevron" /></button>
    </div>
    {open && <div id={more} class="card-more">
      <div class="card-row">
        {state ? <NextStep folder={folder} state={state} after={reloadHealth} /> : <Button look="link" icon="refresh" disabled>Refresh now</Button>}
        <Button look="link" onClick={() => show({ name: 'exclusions', folder: folder.id })}>Review exclusions</Button>
        <Button look="link" onClick={() => show({ name: 'storage', folder: folder.id })}>Storage and removal</Button>
        <span class="grow" />
        {state?.watching && <span class="switch-row"><span>Watch files</span>
          <Switch label={`Watch files in ${folder.name}`} on={state.watching.on} disabled={watching.busy} onChange={next => void watching.run(() => actions.watch(folder, next), reloadHealth)} /></span>}
      </div>
      <Trouble failure={watching.failure} />
      {state?.watching?.on && state.watching.polled && <p class="muted">The system cannot report changes in this folder, so AIRK checks it from time to time.</p>}
      <div class="card-row">
        <strong>Available to AI agents</strong>
        <span class="muted">{folder.sharing.review ? 'No MCP client can read this folder until you review it' : folder.sharing.on ? 'All local MCP clients' : 'No MCP client can read this folder'}{!folder.sharing.review && folder.sharing.on && folder.sharing.exceptions.length > 0 && ` · ${plural(folder.sharing.exceptions.length, 'exception')}`}</span>
        <span class="grow" />
        {checked && <span class="muted">{checked}</span>}
        <Pill tone={checked ? 'quiet' : folder.sharing.review ? 'wait' : folder.sharing.on ? 'good' : 'quiet'}>{folder.sharing.review ? 'Needs review' : folder.sharing.on ? 'On' : 'Off'}</Pill>
        <Button look="link" onClick={() => show({ name: 'sharing', folder: folder.id })}>{folder.sharing.on ? 'Manage exceptions' : 'Change'}</Button>
      </div>
      {folder.sharing.review && <Notice>The folder changed on the disk, so AI agents cannot read it now. Review its sharing.</Notice>}
    </div>}
  </li>;
}
