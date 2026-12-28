// SPDX-License-Identifier: Apache-2.0
// Approved folders: their state, their index and what AI agents may read.
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { pathOf, topicPath } from '../address';
import { Icon } from '../icons';
import { Link } from '../navigation';
import { pageHost } from '../pageHost';
import { currentSession } from '../session';
import { AddFolder } from './AddFolder';
import { LIST, type PageProps } from './AdminPage';
import * as actions from './actions';
import type { Catalog, Folder } from './catalog';
import { Exclusions } from './Exclusions';
import { MoveIndex } from './MoveIndex';
import { MissingExclusionsNote, RenamedExclusionsNote, useExclusionNotes, type ExclusionNote } from './MissingExclusions';
import { Suggestion } from './Generated';
import { foundText, mostText } from './generatedFiles';
import { healthLine, nextAction, type Health } from './health';
import { leftOutText } from './sizeCheck';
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
  const notes = useExclusionNotes(catalog, 'folders');
  const toggle = (id: string) => setOpen(now => { const next = new Set(now); if (!next.delete(id)) next.add(id); return next; });
  return <>
    <header class="page-head"><div><h2 tabIndex={-1}>Indexed folders</h2><p class="muted">Only approved folders are searchable. Your source files stay untouched.</p></div>
      <Button look="primary" icon="plus" onClick={() => show({ name: 'add' })}>Add folder</Button></header>
    {catalog.folders.length === 0 && <p class="muted">No folder is approved.</p>}
    <ul class="cards">{catalog.folders.map(folder => <Card key={folder.id} {...props} folder={folder} state={props.health.get(folder.id) ?? null} missing={notes.get(folder.id)} open={open.has(folder.id)} toggle={() => toggle(folder.id)} />)}</ul>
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

type FollowedRefresh = { id: string; binding: string; session: ReturnType<typeof currentSession> };

/** What a person can do next about the state of an index. */
export function NextStep({ folder, state, after }: { folder: Folder; state: Health; after(): void }): JSX.Element {
  const work = useAction(), action = nextAction(state);
  const [submitted, setSubmitted] = useState<FollowedRefresh | null>(null);
  const [finished, setFinished] = useState<FollowedRefresh | null>(null);
  const session = currentSession();
  const sameFolder = (job: FollowedRefresh | null) => job && job.binding === folder.binding && job.session === session ? job : null;
  const following = sameFolder(submitted);
  const completed = sameFolder(finished);
  const showFinished = completed !== null && (!state.job || state.job.id === completed.id);
  const run = (action: () => ReturnType<typeof actions.pause>) => void work.run(action, after);
  const refresh = () => {
    const session = currentSession();
    setSubmitted(null);
    setFinished(null);
    void work.run(() => actions.refresh(folder), id => {
      if (currentSession() === session) setSubmitted({ id, binding: folder.binding, session });
      after();
    });
  };

  useEffect(() => {
    if (submitted && !following) setSubmitted(null);
    if (finished && !showFinished) setFinished(null);
  }, [submitted, following, finished, showFinished]);

  useEffect(() => {
    if (!following) return;
    const cancel = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const follow = async () => {
      if (following.session !== currentSession()) return;
      const reply = await actions.refreshState(folder, following.id, cancel.signal);
      if (cancel.signal.aborted || following.session !== currentSession()) return;
      if (reply.ok && (reply.value === 'pending' || reply.value === 'running')) {
        timer = setTimeout(() => void follow(), 2_000);
        return;
      }
      if (reply.ok && reply.value === 'succeeded') setFinished(following);
      setSubmitted(null);
    };
    void follow();
    return () => { cancel.abort(); clearTimeout(timer); };
  }, [following]);
  return <>
    {action === 'stop' ? <Button look="link" icon="close" busy={work.busy} onClick={() => run(() => actions.stopJob(state.job!.id))}>Stop indexing</Button>
      : action === null ? null
      : action === 'resume' ? <Button look="link" icon="refresh" busy={work.busy} onClick={() => run(() => actions.pause(folder, false))}>Resume indexing</Button>
      : action === 'rebuild' ? <Button look="link" icon="refresh" busy={work.busy} onClick={() => run(() => actions.rebuild(folder))}>Rebuild</Button>
      : <Button look="link" icon="refresh" busy={work.busy || following !== null} onClick={refresh}>Refresh now</Button>}
    <span class={showFinished ? 'muted' : 'hidden-text'} role="status" aria-live="polite">{showFinished ? 'Refresh finished.' : ''}</span>
    <Trouble failure={work.failure} />
  </>;
}

function Card({ folder, state, missing, open, toggle, show, go, reloadHealth, checked }: PageProps & { folder: Folder; state: Health | null; missing: ExclusionNote | undefined; open: boolean; toggle(): void }): JSX.Element {
  const watching = useAction(), more = `folder-${folder.id}`;
  // A note that names the folder that AIRK misses replaces the usual advice, to remove this folder. Without such a note, the advice stays.
  const unplaced = state?.sourceChanged === true && (missing?.renamed?.unplacedPaths.length ?? 0) > 0;
  const openExclusions = <Button look="link" onClick={() => show({ name: 'exclusions', folder: folder.id })}>Open Exclusions</Button>;
  const noteLabel = (at: { source_root_id: string }) => missing?.labels.get(at.source_root_id) ?? null;
  const openWorkbench = () => { pageHost().openWorkbench({ base: { kind: 'named', name: `folder:${folder.name}` } }, go); };
  return <li class="card">
    <div class="card-head">
      <span class="tile"><Icon name="folder" size={22} /></span>
      <div class="grow"><h3>{folder.name} {state ? <Pill tone={checked ? 'quiet' : state.tone}>{state.label}</Pill> : <Pill tone="quiet">Checking</Pill>}</h3>
        <p class="path">{folder.path}</p>
        {/* The state arrives later. Its lines and its action keep their place, so that nothing moves under the pointer. */}
        {!state && <><p class="muted">AIRK is reading the state of this index.</p><p class="muted facts"><span>Revision <span class="mono">…</span></span></p></>}
        {state && <p class="muted">{checked && `${checked}. `}{!unplaced && healthLine(state)}</p>}
        {state && (state.revision || state.files !== null) && <p class="muted facts">
          {state.revision && <span>Revision <span class="mono">{state.revision}</span></span>}
          {state.files !== null && <span>{plural(state.files, 'file')}</span>}
          {state.leftOut > 0 && <span>{plural(state.leftOut, 'file')} left out</span>}
          {state.generated?.leftOut && <span>{plural(state.generated.leftOut.files, 'generated file')} left out</span>}
          {state.inUseCount > 0 && <span>{plural(state.inUseCount, 'file')} in use</span>}
          {state.skippedLinksCount > 0 && <span>{plural(state.skippedLinksCount, 'link')} skipped</span>}</p>}
      </div>
      <Button look={open ? 'primary' : 'link'} icon="panel" onClick={openWorkbench}>Open Workbench</Button>
      <button type="button" class="button icon" aria-label={`Actions for ${folder.name}`} aria-expanded={open ? 'true' : 'false'} aria-controls={more} onClick={toggle}><Icon name="chevron" /></button>
    </div>
    {state?.tooLarge && <Notice action={<Button look="link" onClick={() => show({ name: 'exclusions', folder: folder.id })}>Choose what to leave out</Button>}>{leftOutText(state.tooLarge, !!missing?.report)}</Notice>}
    {state?.generated?.suggested && <Suggestion found={state.generated.suggested} onOpen={() => show({ name: 'exclusions', folder: folder.id })} />}
    {missing?.renamed && <RenamedExclusionsNote report={missing.renamed} folder={folder.name} label={noteLabel} action={openExclusions} />}
    {missing?.report && <MissingExclusionsNote report={missing.report} label={noteLabel} action={openExclusions} />}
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
      {state?.watching?.note && <p class="muted">{state.watching.note}</p>}
      {state?.generated?.leftOut && <div class="card-omissions">
        <strong>Generated files left out of the index</strong>
        <p class="muted">{foundText(state.generated.leftOut)} that a program wrote by itself, such as logs: {mostText(state.generated.leftOut)}.</p>
      </div>}
      {state?.omissions && <div class="card-omissions">
        {(state.omissions.formats || state.omissions.folders.length > 0 || state.omissions.notes.length > 0) && <>
          {/* Only the list of files is closed. What makes an index incomplete stays in view. */}
          {state.omissions.formats && state.omissions.formats.rows.length > 0 ? <details>
            <summary><strong>Left out of the index</strong><span class="muted">{state.omissions.formats.summary}</span></summary>
            <ul class="plain">{state.omissions.formats.rows.map(row => <li key={row} class="mono">{row}</li>)}</ul>
            {state.omissions.formats.tip && <p class="muted">{state.omissions.formats.tip}</p>}
          </details> : <>
            <strong>Left out of the index</strong>
            {state.omissions.formats && <p class="muted">{state.omissions.formats.summary}</p>}
            {state.omissions.formats?.tip && <p class="muted">{state.omissions.formats.tip}</p>}
          </>}
          {state.omissions.folders.length > 0 && <p class="muted">Folders left out because their ignore rules could not be read: <span class="mono">{state.omissions.folders.join(', ')}</span></p>}
          {state.omissions.notes.map(note => <p key={note} class="muted">{note}</p>)}
        </>}
        {state.omissions.inUse && <>
          <strong>Files in use by another program</strong>
          <p class="muted">{state.omissions.inUse.summary}</p>
          {state.omissions.inUse.paths.length > 0 && <ul class="plain">{state.omissions.inUse.paths.map(path => <li key={path} class="mono">{path}</li>)}</ul>}
          {state.omissions.inUse.note && <p class="muted">{state.omissions.inUse.note}</p>}
        </>}
        {state.omissions.skippedLinks && <details>
          <summary><strong>Skipped links</strong><span class="muted">{state.omissions.skippedLinks.summary}</span></summary>
          {state.omissions.skippedLinks.paths.length > 0 && <ul class="plain">{state.omissions.skippedLinks.paths.map(path => <li key={path} class="mono">{path}</li>)}</ul>}
          {state.omissions.skippedLinks.note && <p class="muted">{state.omissions.skippedLinks.note}</p>}
          <p class="muted">{state.omissions.skippedLinks.detail}</p>
        </details>}
      </div>}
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
