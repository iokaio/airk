// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import type { LogKind, LogRecord } from '../../contracts-gen/i3';
import { presentError } from '../../ui/src/errorCatalog';
import { createNameResolver } from '../../ui/src/nameResolver';
import { presentationComponents } from '../../ui/src/presentation';
import { Complete, IndexSelect, ProblemLine, StorageProblem, useIndexes, type LogTarget } from './activity';
import { call, callProject } from './api';
import { browserPath, INDEX_LIBRARY, managementBookmark } from './browserRoutes';
import { catalogMoved, onCurrentProject, refusalCode } from './projectScope';
import { projectsForIndex, type KnownProject } from './projectSpace';
import { body, isDigest, OPS } from './operations';
import { Panel, resultOf, useCall } from './render';
import { currentSession } from './session';
import type { KnownSpace } from './recordBrowser';

const ui = presentationComponents<JSX.Element>(h);
const labels: Record<LogKind, string> = {
  service_started: 'Service started',
  shutdown_requested: 'Stop requested',
  idle_exit: 'Service stopped after being idle',
  signal_exit: 'Service stopped after a system request',
  service_stopped: 'Service stopped',
  service_failed: 'Service stopped after a failure',
  previous_instance_ended_without_record: 'The previous service session ended without a recorded stop',
  control_failed: 'A service request failed',
  control_capacity: 'The service reached its request limit',
  peer_rejected: 'A connection was refused',
  connection_failed: 'The connection failed',
  worker_failed: 'Indexing stopped unexpectedly',
  job_failed: 'An indexing job failed',
  worker_stopped: 'Indexing stopped',
  model_failed: 'The scoring model stopped unexpectedly',
  model_recovery: 'The scoring model restarted',
  model_stopped: 'The scoring model stopped',
  source_worker_failed: 'A source check failed',
  source_traversal_unavailable: 'A source folder could not be read',
  source_traversal_recovered: 'The source folder is readable again',
  source_project_removed: 'The service removed a source registration',
  project_removal_completed: 'The service finished removing an index',
  project_removal_failed: 'The service could not finish removing an index',
  metadata_unavailable: 'The service could not read index information',
  records_dropped: 'Some log records were not retained',
};

export function Logs({ target, project, initialIndexId, onTargetChange }: { target?: LogTarget; project?: KnownSpace; initialIndexId?: string; onTargetChange?(target: LogTarget): void } = {}): JSX.Element {
  const session = currentSession();
  const space = project?.id;
  const members = project?.members.filter(item => item.state === 'catalogued') ?? [];
  const [memberId, setMemberId] = useState(initialIndexId ?? '');
  const member = members.find(item => item.id === memberId);
  const unavailable = !!memberId && !member;
  const memberNames = createNameResolver(members.map(item => ({
    kind: 'index', id: item.id, name: item.name, folder: item.roots.find(root => !root.missing)?.path,
  })));
  const [lookup, setLookup] = useState<{ id: string; owner: typeof session; binding?: string }>();
  useEffect(() => {
    if (!member || !project || !session) return;
    let current = true;
    void onCurrentProject(project.id, project.revision, async revision => {
      const reply = await call(OPS.catalogDetail, body.catalogDetail({ kind: 'index', id: member.id }, revision)), code = refusalCode(reply);
      if (catalogMoved(code)) throw Error(code);
      return { revision, reply };
    }).then(({ revision, reply }) => {
      if (!current || currentSession() !== session) return;
      const result = reply.kind === 'ok' ? reply.envelope.result as {
        detail?: { namespace?: string; revision?: number; item?: { kind?: string; value?: { id?: string; backing?: { binding?: string } } } };
      } : undefined;
      const detail = result?.detail, item = detail?.item;
      const binding = detail?.namespace === project.namespace && detail?.revision === revision
        && item?.kind === 'index' && item.value?.id === member.id ? item.value.backing?.binding : undefined;
      setLookup({ id: member.id, owner: session, binding: typeof binding === 'string' && isDigest(binding) ? binding : undefined });
    }, () => { if (current && currentSession() === session) setLookup({ id: member.id, owner: session }); });
    return () => { current = false; };
  }, [member, project, session]);
  const selected = lookup?.id === memberId && lookup.owner === session ? lookup : undefined;
  const browserOwner = !space && session?.kind === 'browser';
  const [logs, runLogs] = useCall(space ? (operation, input) =>
    operation === OPS.logsProjectRecent ? callProject(space, operation, input) : Promise.resolve({ kind: 'no_session' }) : call);
  const [filter, setFilter] = useState(target);
  const selectFilter = (next: LogTarget) => {
    setFilter(next);
    onTargetChange?.(next);
  };
  const [requestedProject, setRequestedProject] = useState<string>();
  const names = useIndexes();
  // Project bookmarks remount this view with both parts of the selection.
  useEffect(() => { if (!space) setFilter(target); }, [space, target?.job, target?.project, target?.label]);
  useEffect(() => { if (!space && session) void names.reload(); }, [space, session]);
  const selection = space ? selected?.binding : filter?.project;
  const showingRequest = (!space || !!selected?.binding) && requestedProject === selection;
  const result = resultOf(logs) as { page?: { project?: string; records?: unknown; tail_truncated?: boolean; malformed_records?: number } } | null;
  const page = showingRequest && result?.page?.project === requestedProject ? result?.page : undefined;
  const records = Array.isArray(page?.records) ? page.records.filter((entry): entry is LogRecord =>
    entry !== null && typeof entry === 'object' && !Array.isArray(entry)) : [];
  const matches = records.filter(entry => (!filter?.job || entry.job === filter.job) && (!selection || entry.project === selection));
  const selectedName = member ? memberNames.resolve('index', member.id).label : selection ? names.nameOf(selection) : undefined;
  const catalogIndex = browserOwner ? names.indexes.find(index => index.binding === selection)?.id : undefined;
  const [projectLinks, setProjectLinks] = useState<{ index: string; rows: KnownProject[]; failed: boolean }>();
  const [findProjects, setFindProjects] = useState(0);
  useEffect(() => {
    if (!catalogIndex) return;
    let live = true;
    const ensure = () => { if (!live || currentSession() !== session) throw Error('The log selection changed.'); };
    setProjectLinks(undefined);
    void projectsForIndex(catalogIndex, ensure).then(rows => {
      ensure();
      setProjectLinks({ index: catalogIndex, rows, failed: false });
    }).catch(() => {
      if (live && currentSession() === session) setProjectLinks({ index: catalogIndex, rows: [], failed: true });
    });
    return () => { live = false; };
  }, [catalogIndex, findProjects, session]);
  const linked = projectLinks?.index === catalogIndex ? projectLinks : undefined;
  const needsProject = browserOwner && !!filter?.project;
  const pending = showingRequest && logs.phase === 'pending';
  const canRead = !pending && !!session && (space ? !!selected?.binding : !filter?.project || isDigest(filter.project) && !browserOwner);
  return <Panel title="Recent service logs">
    <div class="row">
      {!space && <IndexSelect label="Folder" allLabel="All service logs"
        indexes={names.indexes.filter(index => index.registered && !index.retired)} value={filter?.project ?? ''}
        onChange={project => selectFilter({ project: project || undefined })} />}
      {project && <label class="field">Folder
        <select value={member?.id ?? ''} onChange={event => {
          setLookup(undefined);
          setRequestedProject(undefined);
          setMemberId(event.currentTarget.value);
          selectFilter({});
        }}>
          <option value="">Choose a folder</option>
          {members.map(item => <option key={item.id} value={item.id}>{memberNames.resolve('index', item.id).label}</option>)}
        </select>
      </label>}
      {!needsProject && <button type="button" disabled={!canRead} onClick={() => {
        setRequestedProject(selection);
        if (selection) void runLogs(OPS.logsProjectRecent, body.logsProjectRecent({ project: selection, limit: 32 }));
        else void runLogs(OPS.logsRecent, body.logsRecent(32));
      }}> {space || filter?.project ? 'Check folder logs' : 'Check recent service logs'} </button>}
    </div>
    {project && unavailable && <p role="alert">The folder in this bookmark is unavailable in this project. Choose another folder.</p>}
    {project && member && !selected && ui.LoadingState({ message: 'Checking the selected folder…' })}
    {selected && !selected.binding && <p role="alert">AIRK could not identify this folder. Reload the project and choose it again.</p>}
    {needsProject && <div>
      {!catalogIndex ? names.problem ? <p role="alert">AIRK could not read the selected index. <button class="secondary" type="button"
        onClick={() => void names.reload()}>Check indexes again</button></p> : names.registryKnown ? <p>
        This index has no catalog entry. <a href={INDEX_LIBRARY}>Open Indexes and sources</a>.</p>
        : <p role="status">Checking the selected index…</p>
      : !linked ? <p role="status">Checking which projects contain this index…</p>
      : linked.failed ? <p role="alert">AIRK could not read its projects. <button class="secondary" type="button"
        onClick={() => setFindProjects(n => n + 1)}>Check projects again</button></p>
      : linked.rows.length ? <ul>{linked.rows.map(item => {
        const query = new URLSearchParams({ index: catalogIndex });
        if (filter?.job) query.set('job', filter.job);
        return <li key={item.id}><a href={managementBookmark(browserPath({ space: item.id, area: 'manage', view: 'logs' }), query)}>Open logs in {item.name}</a></li>;
      })}</ul> : <p>No project contains this index. <a href={INDEX_LIBRARY + '#index-library?' + new URLSearchParams({ index: catalogIndex })}>Open index details</a>.</p>}
    </div>}
    {filter?.job && <p>{filter.label || 'Selected job'}{' '}
      <button type="button" class="secondary" onClick={() => selectFilter({ project: filter.project })}>Clear job filter</button>
    </p>}
    {pending && ui.LoadingState({ message: 'Checking recent logs…' })}
    {page && <>
      {(records.length > 0 || page.tail_truncated || !!page.malformed_records) && <p role="status">
        {records.length > 0 && `${matches.length} of ${records.length} loaded entries shown. `}
        {page.tail_truncated && 'Older entries are outside this view. '}
        {!!page.malformed_records && 'Some entries could not be read.'}</p>}
      {matches.length > 0 ? ui.CompactTable({
        label: 'Log entries', rows: matches, key: (entry) => String(records.indexOf(entry)),
        columns: [
          { label: 'Time', cell: entry => typeof entry.observed_unix_ms === 'number' ? new Date(entry.observed_unix_ms).toLocaleString() : '—' },
          { label: 'Event', cell: entry => labels[entry.kind] ?? 'Service event' },
          { label: 'Folder', cell: entry => entry.project ? member ? memberNames.resolve('index', member.id).label : names.nameOf(entry.project) : 'Local service' },
          { label: 'Details', cell: entry => entry.previous_exit?.last_log_unix_ms
            ? 'Last seen ' + new Date(entry.previous_exit.last_log_unix_ms).toLocaleString()
            : entry.code ? StorageProblem({ code: entry.code }) ?? presentError({ code: entry.code }, { action: 'this service request' }).message : '—' },
        ],
      }) : ui.EmptyState({ title: filter?.job ? 'No loaded entries match this job'
        : selectedName ? `No recent log entries for ${selectedName}.` : 'No recent logs' })}
    </>}
    {showingRequest && <><ProblemLine state={logs} /><Complete state={logs} /></>}
  </Panel>;
}
