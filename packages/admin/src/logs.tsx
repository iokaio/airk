// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import type { LogKind, LogRecord } from '../../contracts-gen/i3';
import { presentError } from '../../ui/src/errorCatalog';
import { presentationComponents } from '../../ui/src/presentation';
import { Complete, IndexSelect, ProblemLine, useIndexes, type LogTarget } from './activity';
import { call, callProject } from './api';
import { PICKER } from './browserRoutes';
import { body, isDigest, OPS } from './operations';
import { Panel, resultOf, useCall } from './render';
import { currentSession } from './session';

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

export function Logs({ target, space, onTargetChange }: { target?: LogTarget; space?: string; onTargetChange?(target: LogTarget): void } = {}): JSX.Element {
  const session = currentSession();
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
  useEffect(() => { setFilter(target); }, [target?.job, target?.project, target?.label]);
  useEffect(() => { if (!space && session) void names.reload(); }, [space, session]);
  const showingRequest = requestedProject === filter?.project;
  const result = resultOf(logs) as { page?: { project?: string; records?: unknown; tail_truncated?: boolean; malformed_records?: number } } | null;
  const page = showingRequest && result?.page?.project === requestedProject ? result?.page : undefined;
  const records = Array.isArray(page?.records) ? page.records.filter((entry): entry is LogRecord =>
    entry !== null && typeof entry === 'object' && !Array.isArray(entry)) : [];
  const matches = records.filter(entry => (!filter?.job || entry.job === filter.job) && (!filter?.project || entry.project === filter.project));
  const pending = logs.phase === 'pending';
  const canRead = !pending && !!session && (!filter?.project ? !space : isDigest(filter.project) && !browserOwner);
  return <Panel title="Recent service logs">
    <div class="row">
      {!space && <IndexSelect label="Folder" allLabel="All service logs"
        indexes={names.indexes.filter(index => index.registered && !index.retired)} value={filter?.project ?? ''}
        onChange={project => selectFilter({ project: project || undefined })} />}
      <button type="button" disabled={!canRead} onClick={() => {
        const project = filter?.project;
        setRequestedProject(project);
        if (project) void runLogs(OPS.logsProjectRecent, body.logsProjectRecent({ project, limit: 32 }));
        else void runLogs(OPS.logsRecent, body.logsRecent(32));
      }}> {filter?.project ? 'Check folder logs' : 'Check recent service logs'} </button>
    </div>
    {browserOwner && filter?.project && <p><a href={PICKER}>Open a project space</a> to check logs for {names.nameOf(filter.project)}.</p>}
    {filter?.job && <p>{filter.label || 'Selected job'}{' '}
      <button type="button" class="secondary" onClick={() => selectFilter({ project: filter.project })}>Clear job filter</button>
    </p>}
    {pending && ui.LoadingState({ message: 'Checking recent logs…' })}
    {page && <>
      <p role="status">{matches.length} of {records.length} loaded entries shown.
        {page.tail_truncated ? ' Older entries are outside this view.' : ''}
        {page.malformed_records ? ' Some entries could not be read.' : ''}</p>
      {matches.length > 0 ? ui.CompactTable({
        label: 'Log entries', rows: matches, key: (entry) => String(records.indexOf(entry)),
        columns: [
          { label: 'Time', cell: entry => typeof entry.observed_unix_ms === 'number' ? new Date(entry.observed_unix_ms).toLocaleString() : '—' },
          { label: 'Event', cell: entry => labels[entry.kind] ?? 'Service event' },
          { label: 'Folder', cell: entry => entry.project ? names.nameOf(entry.project) : 'Local service' },
          { label: 'Details', cell: entry => entry.previous_exit?.last_log_unix_ms
            ? 'Last seen ' + new Date(entry.previous_exit.last_log_unix_ms).toLocaleString()
            : entry.code ? presentError({ code: entry.code }, { action: 'this service request' }).message : '—' },
        ],
      }) : ui.EmptyState({ title: filter?.job ? 'No loaded entries match this job' : 'No recent logs' })}
    </>}
    {showingRequest && <><ProblemLine state={logs} /><Complete state={logs} /></>}
  </Panel>;
}
