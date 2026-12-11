// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { presentError } from '../../ui/src/errorCatalog';
import { createNameResolver } from '../../ui/src/nameResolver';
import { presentationComponents } from '../../ui/src/presentation';
import { presentResult } from '../../ui/src/resultPresenter';
import { array, fields, string } from '../../ui/src/workbench/search';
import { observedInstance } from './api';
import { useIndexes } from './activity';
import { CatalogObservation, useCatalogCall } from './CatalogObservation';
import { body, isDigest, MAX_INDEX_LIST_LIMIT, OPS } from './operations';
import { ProgressPanel } from './progress';
import { Panel, resultOf, Text } from './render';

const ui = presentationComponents<JSX.Element>(h);

function ServiceStatus(props: { onService?: () => void }): JSX.Element {
  const [state, run, input] = useCatalogCall();
  const [lastObserved, setLastObserved] = useState<number>();
  const check = () => void run(OPS.health, body.health());
  const running = state.phase === 'done' && observedInstance(state.result) !== null;
  const busy = state.phase === 'pending';
  useEffect(check, []);
  useEffect(() => {
    if (running && state.phase === 'done') setLastObserved(state.at);
  }, [state, running]);

  const error = state.phase === 'done' && state.result.kind === 'failed' ? state.result.envelope.error : undefined;
  const presentation = presentResult(state.phase === 'idle' ? { phase: 'empty' }
    : busy ? { phase: 'loading' }
    : running ? { phase: 'success', value: state.at }
    : { phase: 'error', diagnostic: { ...error, retry_after_ms: error?.retry_after_ms ?? undefined },
        context: { action: 'the service check', dispatch: 'read' } }, {
    title: 'The service hasn’t been checked',
    pending: 'Checking the service…',
    success: at => ({ title: 'The service is running', status: `Checked ${new Date(at).toLocaleString()}.` }),
  });

  return <Panel title="Local service">
    {ui.Outcome(presentation.phase === 'error' ? {
      ...presentation,
      title: 'Service status unavailable',
      status: 'Couldn’t check whether the service is running.',
      nextStep: undefined,
    } : presentation)}
    {!running && lastObserved !== undefined && <p class="muted">Last seen running {new Date(lastObserved).toLocaleString()}.</p>}
    {ui.Toolbar({ label: 'Service actions', items: [
      <button type="button" disabled={busy} onClick={check}>Check again</button>,
      ...(props.onService ? [<button type="button" class="link" onClick={props.onService}>Service and recovery</button>] : []),
    ] })}
    <CatalogObservation state={state} input={input} label="Service check" />
  </Panel>;
}

function workerState(value: unknown): string {
  const worker = fields(value);
  if (worker.restarting === true) return 'Restarting';
  if (worker.automatic_start_blocked === true) return 'Starting is blocked';
  if (fields(worker.waiting).reason === 'memory_budget') {
    return presentError({ code: 'memory_budget' }, { dispatch: 'read' }).title;
  }
  if (worker.waiting != null) return 'Waiting for resources';
  if (worker.identity === null) return 'No worker observed';
  return worker.identity ? 'Running' : 'Status unavailable';
}

export function Overview(props: {
  onIndexes?: () => void;
  onActivity?: () => void;
  onService?: () => void;
}): JSX.Element {
  const names = useIndexes();
  const [indexes, runIndexes, indexesInput] = useCatalogCall();
  const [workers, runWorkers, workersInput] = useCatalogCall();
  const [selected, setSelected] = useState<string[]>([]);
  const [progress, setProgress] = useState('');
  const lastPage = useRef<ReturnType<typeof fields>>();
  const workerNames = useRef(createNameResolver([]));
  const indexResult = fields(resultOf(indexes));
  const page = fields(indexResult.page);
  const indexObserved = indexResult.status === 'projects' && Array.isArray(page.projects);
  if (indexObserved) lastPage.current = page;
  const rows = array(lastPage.current?.projects).flatMap(value => {
    const registered = fields(value);
    const registration = fields(registered.registration);
    const binding = string(registration.binding);
    return isDigest(binding) ? [{ binding, folder: string(registration.root), collection: string(registration.collection), paused: registered.paused }] : [];
  });
  const namesForPage = createNameResolver(rows.map(row => ({
    kind: 'index', id: row.binding, folder: row.folder,
    name: names.indexes.find(index => index.binding === row.binding)?.name ?? row.collection,
  })));
  const indexLabel = (binding: string) => namesForPage.resolve('index', binding).label;
  const selectFromPage = selected.filter(binding => rows.some(row => row.binding === binding));
  const currentProgress = rows.some(row => row.binding === progress) ? progress : (rows[0]?.binding ?? '');
  const cursor = string(lastPage.current?.after);
  const revision = lastPage.current?.revision;
  const indexesBusy = indexes.phase === 'pending';
  const indexFailed = indexes.phase === 'done' && !indexObserved;
  const load = (after: string | null = null) => {
    if (after !== null && (typeof revision !== 'number' || !Number.isSafeInteger(revision))) return;
    void runIndexes(OPS.indexesList, body.indexesList(after, MAX_INDEX_LIST_LIMIT, after !== null && typeof revision === 'number' ? revision : null));
  };
  const refresh = () => {
    load();
    void names.reload();
  };
  useEffect(refresh, []);
  const checkWorkers = () => {
    workerNames.current = namesForPage;
    void runWorkers(OPS.workers, body.workers(selectFromPage));
  };
  const workerResult = fields(resultOf(workers));
  return <div class="admin-overview">
    <ServiceStatus onService={props.onService} />
    <Panel title="Indexes">
      {ui.Toolbar({ label: 'Index list actions', items: [
        <button type="button" class="secondary" disabled={indexesBusy} onClick={refresh}>Check indexes again</button>,
        ...(props.onIndexes ? [<button type="button" class="link" onClick={props.onIndexes}>Indexes and sources</button>] : []),
      ] })}
      {indexesBusy && ui.LoadingState({ message: rows.length ? 'Checking indexes… Showing the last page read.' : 'Checking indexes…' })}
      {indexFailed && <p role="alert">AIRK couldn’t read the index list.{rows.length ? ' Showing the last page read.' : ''}</p>}
      {rows.length > 0 && ui.CompactTable({ label: 'Registered indexes', rows, key: row => row.binding, columns: [
        { label: 'Index', cell: row => <Text value={indexLabel(row.binding)} /> },
        { label: 'Source folder', cell: row => <Text value={row.folder || 'Folder unavailable'} /> },
        { label: 'Indexing', cell: row => row.paused === true ? 'Paused' : row.paused === false ? 'Enabled' : 'Status unavailable' },
      ] })}
      {indexes.phase === 'done' && !indexFailed && !rows.length && ui.EmptyState({
        title: 'No registered indexes',
        action: props.onIndexes ? { label: 'Open Indexes and sources', run: props.onIndexes } : undefined,
      })}
      {isDigest(cursor) && <button type="button" class="secondary" disabled={indexesBusy} onClick={() => load(cursor)}>Load more indexes</button>}
      <CatalogObservation state={indexes} input={indexesInput} label="Index list" />
    </Panel>
    <Panel title="Indexing activity">
      {props.onActivity && <button type="button" class="link" onClick={props.onActivity}>Jobs and logs</button>}
      {currentProgress ? <>
        <label class="field">Index
          <select value={currentProgress} onChange={event => setProgress(event.currentTarget.value)}>
            {rows.map(row => <option key={row.binding} value={row.binding}>{indexLabel(row.binding)}</option>)}
          </select>
        </label>
        <ProgressPanel binding={currentProgress} />
      </> : <p>{indexesBusy ? 'Checking for indexes to follow…' : indexFailed ? 'Indexing activity is unavailable.' : 'Add an index to follow its activity.'}</p>}
    </Panel>
    {(rows.length > 0 || workers.phase !== 'idle') && <details class="panel">
      <summary>Check index workers</summary>
      {rows.length > 0 && <>
        <fieldset>
          <legend>Folders to check</legend>
          {ui.CompactList({ label: 'Folders', items: rows.map(row => ({
            key: row.binding,
            content: <label>
              <input type="checkbox" checked={selectFromPage.includes(row.binding)} onChange={event => {
                const checked = event.currentTarget.checked;
                setSelected(current => checked ? [...current, row.binding] : current.filter(value => value !== row.binding));
              }} />
              <Text value={indexLabel(row.binding)} />{row.folder && <span class="muted"> · <Text value={row.folder} /></span>}
            </label>,
          })) })}
        </fieldset>
        <div class="actions">
          <button type="button" class="secondary" onClick={() => setSelected(rows.map(row => row.binding))}>Select all shown</button>
          <button type="button" disabled={!selectFromPage.length || workers.phase === 'pending'} onClick={checkWorkers}>Check workers</button>
        </div>
      </>}
      {workers.phase === 'pending' && ui.LoadingState({ message: 'Checking index workers…' })}
      {workers.phase === 'done' && !Array.isArray(workerResult.observations) && <p role="alert">AIRK couldn’t check the selected workers.</p>}
      {Array.isArray(workerResult.observations) && ui.CompactTable({
        label: 'Observed workers', rows: workerResult.observations, key: row => string(fields(row).project),
        columns: [
          { label: 'Index', cell: row => <Text value={workerNames.current.resolve('index', string(fields(row).project)).label} /> },
          { label: 'Status', cell: workerState },
        ],
      })}
      <CatalogObservation state={workers} input={workersInput} label="Worker check" />
    </details>}
  </div>;
}
