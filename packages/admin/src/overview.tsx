// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useContext, useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { createNameResolver } from '../../ui/src/nameResolver';
import { presentationComponents } from '../../ui/src/presentation';
import { presentResult } from '../../ui/src/resultPresenter';
import { fields, string } from '../../ui/src/workbench/search';
import { callProject, observeBrowserIndexStatus, observeBrowserScoring, observedInstance } from './api';
import { composerApi } from './composerApi';
import { setupReadiness, type SetupFacts } from '../../ui/src/setupReadiness';
import { CopyButton } from './agents';
import { indexActivity, statusBody } from './indexStatus';
import { PageVisible } from './pageVisibility';
import { projectsForIndex, rememberedProject } from './projectSpace';
import { useIndexes } from './activity';
import { CatalogObservation, useCatalogCall } from './CatalogObservation';
import { body, isDigest, MAX_INDEX_LIST_LIMIT, OPS } from './operations';
import { ProgressPanel } from './progress';
import { Panel, resultOf, Text } from './render';

const ui = presentationComponents<JSX.Element>(h);

function ServiceStatus({ state, input, onService }: {
  state: ReturnType<typeof useCatalogCall>[0]; input: unknown; onService?: () => void;
}): JSX.Element {
  const [lastObserved, setLastObserved] = useState<number>();
  const running = state.phase === 'done' && observedInstance(state.result) !== null;
  const busy = state.phase === 'pending';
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
      ...(onService ? [<button type="button" class="link" onClick={onService}>Service and recovery</button>] : []),
    ] })}
    <CatalogObservation state={state} input={input} label="Service check" />
  </Panel>;
}

export function Overview(props: {
  onIndexes?: () => void;
  onActivity?: () => void;
  onService?: () => void;
  onAddFolder?: () => void;
  onOpenIndex?: (index: string) => void;
  onAgents?: () => void;
  onWorkbench?: () => void;
  onWorkbenchReason?: (reason: string | undefined) => void;
}): JSX.Element {
  const visible = useContext(PageVisible);
  const [health, runHealth, healthInput] = useCatalogCall();
  const names = useIndexes();
  const [indexes, runIndexes, indexesInput] = useCatalogCall();
  const [progress, setProgress] = useState('');
  const [kept, setKept] = useState<{ rows: unknown[]; page: ReturnType<typeof fields>; checkedAt: number }>();
  const listTicket = useRef(0);
  useLayoutEffect(() => () => { listTicket.current++; }, [visible]);
  const [continuationInvalid, setContinuationInvalid] = useState(false);
  const [setupExpanded, setSetupExpanded] = useState<boolean>();
  const [setupSample, setSetupSample] = useState<{ index: string; facts: Partial<SetupFacts> }>();
  const [setupRevision, setSetupRevision] = useState(0);
  const [scoringVerified, setScoringVerified] = useState<boolean>();
  const indexResult = fields(resultOf(indexes));
  const page = fields(indexResult.page);
  const indexObserved = indexResult.status === 'projects' && Array.isArray(page.projects);
  const rows = (kept?.rows ?? []).flatMap(value => {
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
  const currentProgress = rows.some(row => row.binding === progress) ? progress : (rows[0]?.binding ?? '');
  const cursor = string(kept?.page.after);
  const revision = kept?.page.revision;
  const indexesBusy = indexes.phase === 'pending';
  const indexFailed = indexes.phase === 'done' && (!indexObserved || continuationInvalid);
  const load = async (after: string | null = null) => {
    if (after !== null && !Number.isSafeInteger(revision)) return;
    const ticket = ++listTicket.current;
    setContinuationInvalid(false);
    const reply = await runIndexes(OPS.indexesList, body.indexesList(after, MAX_INDEX_LIST_LIMIT, after === null ? null : Number(revision)));
    if (ticket !== listTicket.current || reply.kind !== 'ok') return;
    const result = fields(reply.envelope.result), fetched = fields(result.page);
    if (result.status !== 'projects' || !Array.isArray(fetched.projects)) return;
    if (after !== null && (fetched.revision !== revision || fetched.after === after)) {
      setContinuationInvalid(true);
      return;
    }
    const byBinding = new Map<string, unknown>();
    for (const row of [...(after === null ? [] : kept?.rows ?? []), ...fetched.projects]) {
      const binding = string(fields(fields(row).registration).binding);
      if (isDigest(binding)) byBinding.set(binding, row);
    }
    setKept({ rows: [...byBinding.values()], page: fetched, checkedAt: after === null ? Date.now() : kept!.checkedAt });
  };
  const refresh = () => {
    void runHealth(OPS.health, body.health());
    void load();
    void names.reload();
    setSetupSample(undefined);
    setSetupRevision(n => n + 1);
  };
  useEffect(() => { if (visible) refresh(); }, [visible]);
  useEffect(() => {
    if (!visible) return;
    let live = true;
    void observeBrowserScoring().then(reply => {
      if (!live) return;
      const status = reply.kind === 'ok' ? fields(fields(reply.envelope.result).scoring) : {};
      setScoringVerified(typeof status.verification === 'string' ? status.verification === 'verified' : undefined);
    });
    return () => { live = false; };
  }, [visible, setupRevision]);
  const focusedIndex = names.indexes.find(index => index.binding === currentProgress)?.id ?? '';
  useLayoutEffect(() => {
    if (!visible || !focusedIndex) return;
    let live = true;
    const check = () => { if (!live) throw Error('The Overview selection changed.'); };
    void observeBrowserIndexStatus(focusedIndex).then(reply => {
      if (!live) return;
      const status = statusBody(reply);
      if (!status) return;
      const activity = indexActivity(reply);
      const semantic = fields(status.semantic_readiness).state;
      const { done, total } = activity.work ?? {};
      const facts: Partial<SetupFacts> = {
        textReady: activity.searchable ? 'ready' : activity.changes === 'failed' ? 'failed'
          : activity.changes === 'running' || activity.changes === 'pending' ? 'building' : undefined,
        textFilesDone: done != null && total != null && done <= total ? done : undefined,
        textFilesTotal: total ?? undefined,
        vectorsReady: semantic === 'ready' ? 'ready' : semantic === 'pending' || semantic === 'partial' ? 'building' : undefined,
      };
      setSetupSample(previous => ({ index: focusedIndex, facts: { ...(previous?.index === focusedIndex ? previous.facts : {}), ...facts } }));
    });
    void projectsForIndex(focusedIndex, check).then(async projects => {
      const containing = (projects.find(project => project.id === rememberedProject()) ?? projects[0])?.id;
      if (!live) return;
      const setFacts = (facts: Partial<SetupFacts>) => {
        if (live) setSetupSample(previous => ({ index: focusedIndex,
          facts: { ...(previous?.index === focusedIndex ? previous.facts : {}), ...facts } }));
      };
      setFacts({ projectHasIndex: Boolean(containing), projectId: containing });
      if (containing) {
        const capabilities = await composerApi(containing, callProject).capabilities();
        setFacts({ helperRunning: capabilities !== null,
          agentReady: capabilities?.clients.some(client => client.modes.length > 0) ? 'ready' : undefined });
      }
    }).catch(() => { /* An incomplete project read cannot establish that the index has no project. */ });
    return () => { live = false; };
  }, [visible, focusedIndex, setupRevision]);
  const setupRows = setupReadiness({
    host: 'browser',
    installed: health.phase === 'done' && observedInstance(health.result) ? true : undefined,
    serviceRunning: health.phase === 'done' && observedInstance(health.result) ? true : undefined,
    indexCount: indexesBusy || indexFailed || !kept ? undefined : rows.length,
    scoringVerified,
    ...(setupSample?.index === focusedIndex ? setupSample.facts : {}),
  });
  const required = setupRows.filter(row => !row.optional);
  const next = required.find(row => row.state === 'next');
  const ready = required.every(row => row.state === 'done');
  const openSetup = setupExpanded ?? !ready;
  const primary = openSetup && next && (next.id === 'R5' && props.onAddFolder ||
    next.id === 'R8' && focusedIndex && props.onOpenIndex) ? next.id : undefined;
  const reason = indexesBusy || indexFailed || health.phase !== 'done' || observedInstance(health.result) === null
    ? undefined : setupRows.find(row => (row.id === 'R5' || row.id === 'R8') && row.state === 'next')?.sentence;
  useLayoutEffect(() => {
    props.onWorkbenchReason?.(visible ? reason : undefined);
    return () => props.onWorkbenchReason?.(undefined);
  }, [reason, visible]);
  return <div class="admin-overview">
    <Panel title="Setup checklist">
      <p>{ready ? 'AIRK is set up.' : next?.sentence ?? 'Check the steps that AIRK has observed.'}</p>
      <button type="button" class="secondary" aria-expanded={openSetup}
        onClick={() => setSetupExpanded(!openSetup)}>{openSetup ? 'Hide setup' : 'Show setup'}</button>
      {openSetup && <ul class="overview-checklist" aria-label="Setup steps">
        {setupRows.map(row => {
          const run = row.id === 'R5' ? props.onAddFolder : row.id === 'R6' ? props.onActivity
            : row.id === 'R8' && focusedIndex ? () => props.onOpenIndex?.(focusedIndex)
            : row.id === 'R10' ? props.onAgents : undefined;
          return <li key={row.id}><span>{row.label}{row.optional ? ' (optional)' : ''}</span>
            <span class="muted">{row.state === 'done' ? <strong class="overview-done">Done</strong> : row.sentence}</span>
            <span>{row.action?.command ? <><code>{row.action.command}</code><CopyButton text={row.action.command} label={row.action.label} /></>
              : row.action && run ? <button class={row.id === primary ? undefined : 'secondary'} type="button" onClick={run}>{row.action.label}</button> : null}</span>
          </li>;
        })}
      </ul>}
      {!reason && props.onWorkbench && <button type="button" class="secondary" onClick={props.onWorkbench}>Open Workbench</button>}
    </Panel>
    <ServiceStatus state={health} input={healthInput} onService={props.onService} />
    <Panel title="Indexes">
      {ui.Toolbar({ label: 'Index list actions', items: [
        <button type="button" class={primary ? 'secondary' : undefined} disabled={indexesBusy || health.phase === 'pending'} onClick={refresh}>Refresh</button>,
        ...(props.onIndexes ? [<button type="button" class="link" onClick={props.onIndexes}>Indexes and sources</button>] : []),
      ] })}
      {indexesBusy && ui.LoadingState({ message: rows.length ? 'Checking indexes… Showing the last page read.' : 'Checking indexes…' })}
      {indexFailed && <p role="alert">{continuationInvalid ? 'The index list changed. Refresh to read it again.'
        : 'AIRK couldn’t read the index list.'}{rows.length ? ' Showing the last indexes read.' : ''}</p>}
      {kept && <p class="muted">Index list first checked {new Date(kept.checkedAt).toLocaleString()}.</p>}
      {rows.length > 0 && ui.CompactTable({ label: 'Registered indexes', rows, key: row => row.binding, columns: [
        { label: 'Index', cell: row => <Text value={indexLabel(row.binding)} /> },
        { label: 'Source folder', cell: row => <Text value={row.folder || 'Folder unavailable'} /> },
        { label: 'Indexing', cell: row => row.paused === true ? 'Paused' : row.paused === false ? 'Enabled' : 'Status unavailable' },
      ] })}
      {indexes.phase === 'done' && !indexFailed && !rows.length && ui.EmptyState({
        title: 'No registered indexes',
        action: props.onIndexes ? { label: 'Open Indexes and sources', run: props.onIndexes } : undefined,
      })}
      {isDigest(cursor) && <button type="button" class="secondary" disabled={indexesBusy || continuationInvalid} onClick={() => void load(cursor)}>Load more indexes</button>}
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
  </div>;
}
