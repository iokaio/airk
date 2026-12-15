// SPDX-License-Identifier: Apache-2.0
import type { ServiceLifecycleAction } from '../../vscode/src/serviceLifecycle';
import { VerificationPlan } from './verificationPlan';
import { Complete, ProblemLine, useIndexes } from './activity';
import { fields, string } from '../../ui/src/workbench/search';
import { presentError } from '../../ui/src/errorCatalog';
import { CatalogObservation, useCatalogCall } from './CatalogObservation';
// Service and recovery controls shared by browser and editor Management.
import { h, type JSX } from 'preact';
import { presentationComponents } from '../../ui/src/presentation';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { isUnconfirmedChange, isUnknownOutcome, preparationOf, recoverPreparedResult, reviewedCall } from './api';
import { body, isDigest, MAX_INDEX_LIST_LIMIT, OPS } from './operations';
import {
  Confirm,
  Field,
  Panel,
  Text,
  resultOf,
  useCall,
  type CallState,
} from './render';
import { generatedAction } from './generatedActions';
import { currentSession, onSessionChange } from './session';
import { useContext } from 'preact/hooks';
import { PageVisible } from './pageVisibility';
import { CopyButton } from './agents';
import type { CallResult } from './api';
import type { PreviousServiceExit } from '../../contracts-gen/i3';

/** Field `name` of an object result, or undefined. */
function field(value: unknown, name: string): unknown {
  return value !== null && typeof value === 'object' ? (value as Record<string, unknown>)[name] : undefined;
}

const ui = presentationComponents<JSX.Element>(h);

/** One purgeable location (U100): plan, read every file, type the path, purge. */
function PurgeLocation(props: { kind: 'cache' | 'logs'; title: string }): JSX.Element {
  const [plan, runPlan] = useCall();
  const [purge, runPurge] = useCall();
  const [typed, setTyped] = useState('');
  const result = resultOf(plan);
  const review = field(result, 'plan');
  const digest = field(result, 'plan_digest');
  const path = field(review, 'path');
  const files = field(review, 'files');
  const receipt = field(resultOf(purge), 'receipt');
  const changes = field(receipt, 'files');
  const ready = typeof digest === 'string' && isDigest(digest) && typeof path === 'string' && Array.isArray(files);
  return (
    <Panel title={props.title}>
      <p>
        {props.kind === 'cache'
          ? 'Deletes every file in the service cache; the service re-creates what it needs.'
          : 'Deletes closed log files only; the log the service is writing stays.'}{' '}
        Nothing is deleted until you review the plan and type the location&apos;s path.
      </p>
      <button type="button" class="secondary" disabled={plan.phase === 'pending' || purge.phase === 'pending'} onClick={() => {
        setTyped('');
        void runPlan(OPS.storagePurgePlan, body.storagePurgePlan(props.kind));
      }}>
        Review purge plan
      </button>
      <ProblemLine state={plan} /><Complete state={plan} />
      {ready ? (
        <div class="row">
          <p>{path} · {files.length === 1 ? '1 file' : files.length + ' files'} in this cleanup.</p>
          {files.length > 0 && ui.CompactTable({
            label: 'Files in this cleanup', rows: files, key: file => String(field(file, 'relative') ?? 'unavailable'),
            columns: [
              { label: 'File', cell: file => String(field(file, 'relative') ?? 'File name unavailable') },
              { label: 'Size', cell: file => {
                const size = field(file, 'bytes');
                return typeof size === 'number' ? size.toLocaleString() + ' bytes' : 'Not reported';
              } },
              { label: 'Planned action', cell: () => 'Remove file' },
            ],
          })}
          {field(review, 'truncated') === true && <p>Other files are outside this review.</p>}
          <Field label={`Type ${String(path)} to confirm`} wide value={typed} onInput={setTyped} />
          <button
            type="button"
            class="danger"
            disabled={typed !== path || purge.phase === 'pending'}
            onClick={() =>
              void runPurge(
                OPS.storagePurge,
                reviewedCall(body.storagePurge(props.kind, String(digest)), null, typed),
              )
            }
          >
            Remove reviewed files
          </button>
        </div>
      ) : null}
      {Array.isArray(changes) && <>
        <p role="status">{field(receipt, 'complete') === true ? 'The service finished the reviewed cleanup.'
          : 'The service reported a partial cleanup.'}</p>
        {changes.length > 0 && ui.CompactTable({
          label: 'Cleanup results', rows: changes, key: file => String(field(file, 'relative') ?? 'unavailable'),
          columns: [
            { label: 'File', cell: file => String(field(file, 'relative') ?? 'File name unavailable') },
            { label: 'Outcome', cell: file => field(file, 'deleted') === true ? 'Removed'
              : field(file, 'deleted') === false ? 'Kept' : 'Not reported' },
          ],
        })}
      </>}
      <ProblemLine state={purge} /><Complete state={purge} />
    </Panel>
  );
}

export function Storage(): JSX.Element {
  const [inventory, runInventory] = useCall();
  return (
    <>
      <Panel title="Storage inventory">
        <p>Check space used by indexes, settings, logs and temporary files.</p>
        <button
          type="button"
          onClick={() => void runInventory(OPS.storageInventory, body.storageInventory())}
        >
          Check storage
        </button>
        {inventory.phase === 'pending' && <p role="status">Checking storage…</p>}
        {Array.isArray(field(field(resultOf(inventory), 'inventory'), 'locations')) && <ul>
          {(field(field(resultOf(inventory), 'inventory'), 'locations') as unknown[]).map((item, index) => {
            const path = field(item, 'path'), size = field(item, 'bytes'), complete = field(item, 'complete');
            return typeof path === 'string' && typeof size === 'number' && <li key={index}>{path} · {complete === false ? 'at least ' : ''}{size.toLocaleString()} bytes</li>;
          })}
        </ul>}
        <ProblemLine state={inventory} /><Complete state={inventory} />
      </Panel>
      <PurgeLocation kind="cache" title="Clean up the cache" />
      <PurgeLocation kind="logs" title="Clean up closed logs" />
    </>
  );
}

const checkStages = {
  unobserved: 'Waiting for inspection', inspect_queued: 'Inspection queued', inspecting: 'Inspecting',
  ready: 'Ready for review', action_queued: 'Action queued', running: 'Running',
  succeeded: 'Completed', failed: 'Failed', stale: 'Needs a new inspection', skipped: 'Skipped', canceled: 'Canceled',
};
const checkActions = {
  verify: 'Verify index', recover: 'Recover index', reconcile: 'Reconcile index',
  vectors: 'Rebuild semantic index', rebuild: 'Rebuild index', auto: 'Choose an action after inspection',
};
const checkImpacts = {
  read_only: 'Read-only check', recovery_may_be_unavailable: 'Search may be unavailable during recovery',
  preserves_committed_evidence: 'Keeps existing indexed evidence', replaces_incarnation: 'Replaces the current index',
};
const checkOutcomes = { succeeded: 'Succeeded', failed: 'Failed', canceled: 'Canceled' };

function checkLabel(labels: Record<string, string>, value: unknown, fallback: string): string {
  return typeof value === 'string' && Object.hasOwn(labels, value) ? labels[value] : fallback;
}

type SelectedVerification = { id: string; binding: string; label: string; nameOf(binding: string): string; preparation: readonly CallResult[] };
function VerificationReads({ selected, allowExecute, active, visible, reviewOriginal, claim, release }: {
  selected: SelectedVerification; allowExecute: boolean; active: boolean; visible: boolean;
  reviewOriginal: boolean;
  claim(): boolean; release(mode?: 'review-original'): void;
}): JSX.Element {
  const session = currentSession();
  const [plan, runPlan] = useCall();
  const [items, runItems] = useCall();
  const [execution, runExecution] = useCall();
  const [priorExecutions, setPriorExecutions] = useState<Extract<CallState, { phase: 'done' }>[]>([]);
  const unconfirmedStart = useRef<{ preview: string }>();
  const [listing, setListing] = useState<{ rows: readonly unknown[]; next: string | null; receipts: readonly unknown[];
    plan: unknown }>();
  const [review, setReview] = useState<string>();
  const [invalidItems, setInvalidItems] = useState(false);
  const pending = useRef(false);
  const submitting = useRef(false);
  const resumedWhilePending = useRef(false);
  const startedAt = useRef(performance.now());
  const visibleNow = useRef(visible);
  visibleNow.current = visible;
  const canRead = () => visibleNow.current && session !== null && session === currentSession() && document.visibilityState !== 'hidden';
  const opener = useRef<HTMLButtonElement>(null);
  const reviewPanel = useRef<HTMLElement>(null);
  useEffect(() => { if (review) reviewPanel.current?.querySelector('input')?.focus(); }, [review]);
  function closeReview() { setReview(undefined); opener.current?.focus(); }
  const check = () => void runPlan(OPS.recoveryPlan, body.recoveryPlan(selected.id));
  useEffect(check, [selected.id]);
  async function readItems(cursor: string | null) {
    if (!canRead() || pending.current) return;
    pending.current = true;
    const input = body.recoveryPlanItems(selected.id, cursor, 32);
    const start = unconfirmedStart.current;
    try {
      const result = await runItems(OPS.recoveryPlanItems, input, { publicInput: input });
      if (session !== currentSession() || result.kind !== 'ok') return;
      const page = field(result.envelope.result, 'page');
      const rows = field(page, 'items');
      const after = field(page, 'after');
      const pagePlan = field(page, 'plan');
      if (!Array.isArray(rows) || field(pagePlan, 'id') !== selected.id
        || (after !== null && (typeof after !== 'string' || !isDigest(after) || after === cursor))) {
        setInvalidItems(true);
        return;
      }
      setInvalidItems(false);
      const observedPhase = field(pagePlan, 'phase');
      if (observedPhase === 'finished') release();
      if (start && start === unconfirmedStart.current && field(pagePlan, 'preview_digest') === start.preview) {
        if (observedPhase === 'ready') release('review-original');
        if (reviewOriginal && (observedPhase === 'running' || observedPhase === 'canceling')) claim();
      }
      const next = after;
      const receipt = { input, response: result };
      setListing(previous => ({ rows: cursor && previous ? [...previous.rows, ...rows] : rows, next,
        plan: pagePlan, receipts: cursor && previous ? [...previous.receipts, receipt] : [receipt] }));
    } finally {
      pending.current = false;
      if (resumedWhilePending.current) {
        resumedWhilePending.current = false;
        if (canRead()) void readItems(null);
      }
    }
  }
  const rows = listing?.rows ?? [];
  const preview = field(listing?.plan, 'preview_digest');
  const phase = field(listing?.plan, 'phase');
  const unconfirmed = execution.phase === 'done' && isUnconfirmedChange(execution.result);
  const unknown = unconfirmed && !reviewOriginal;
  const executing = execution.phase === 'pending';
  const accepted = execution.phase === 'done' && execution.result.kind === 'ok'
    && !unknown && execution.result.envelope.request?.state !== 'refused';
  const progressUnavailable = phase !== 'finished' && (active || accepted) && items.phase === 'done'
    && (items.result.kind !== 'ok' || invalidItems);
  const ready = allowExecute && rows.length > 0 && listing?.next === null && phase === 'ready'
    && field(listing.plan, 'operation') === 'verify' && field(listing.plan, 'paused') === false
    && rows.every(row => field(row, 'explicit_fallback_required') === false)
    && typeof preview === 'string' && isDigest(preview)
    && (!reviewOriginal || preview === unconfirmedStart.current?.preview)
    && items.phase === 'done' && items.result.kind === 'ok' && !invalidItems && !active && !executing && !unknown && !accepted;
  useEffect(() => {
    if (!visible || !active || executing) return;
    if (pending.current) resumedWhilePending.current = true;
    else void readItems(null);
  }, [visible]);
  useEffect(() => {
    if (!visible || !active || executing || items.phase !== 'done' || items.result.kind !== 'ok' || invalidItems) return;
    const delay = performance.now() - startedAt.current >= 180_000 ? 10_000 : 1200;
    const timer = window.setTimeout(() => void readItems(null), delay);
    return () => window.clearTimeout(timer);
  }, [visible, active, executing, items, invalidItems, session]);
  async function execute() {
    if (!ready || review !== preview || !canRead() || submitting.current || !claim()) return;
    submitting.current = true;
    startedAt.current = performance.now();
    unconfirmedStart.current = undefined;
    if (execution.phase === 'done') setPriorExecutions(previous => [...previous, execution]);
    closeReview();
    try {
      const result = await runExecution(OPS.recoveryPlanExecute,
        reviewedCall({ plan_execute: { id: selected.id, preview, allow_fallback: false } }, null, selected.id.slice(0, 12)));
      if (session !== currentSession()) return;
      if (isUnconfirmedChange(result) && typeof preview === 'string') {
        unconfirmedStart.current = { preview };
      } else if (result.kind !== 'ok' || result.envelope.request?.state === 'refused') release();
      await readItems(null);
    } finally { submitting.current = false; }
  }
  return <section class="panel">
    <h3>{selected.label}</h3>
    <div class="actions">
      <button type="button" class="secondary" disabled={plan.phase === 'pending'} onClick={check}>Check plan</button>
      <button type="button" class="secondary" disabled={items.phase === 'pending'} onClick={() => void readItems(null)}>
        {progressUnavailable || unknown ? 'Check planned items again' : 'View planned checks'}
      </button>
    </div>
    {plan.phase === 'pending' && <p role="status">Checking the verification plan…</p>}
    {!active && !accepted && !unconfirmed && plan.phase === 'done' && plan.result.kind === 'ok'
      && <p role="status">The verification plan is available. Check the planned items before taking action.</p>}
    <ProblemLine state={plan} />
    {items.phase === 'pending' && <p role="status">Reading planned checks…</p>}
    {executing && <p role="status">Starting verification…</p>}
    {phase === 'running' && !progressUnavailable && <p role="status">Running verification…</p>}
    {phase === 'canceling' && !progressUnavailable && <p role="status">Canceling verification…</p>}
    {progressUnavailable && <p class="error" role="alert">
      AIRK could not check verification progress. Verification may still be running. Choose Check planned items again.
    </p>}
    {phase === 'finished' && <p role="status">Verification finished. Check the result for each index.</p>}
    {reviewOriginal && phase === 'ready' && <p role="status">Verification had not started when AIRK last checked.</p>}
    {unknown && !progressUnavailable && phase !== 'running' && phase !== 'canceling' && phase !== 'finished'
      && <p class="error" role="alert">AIRK could not confirm that verification started. Choose Check planned items again.</p>}
    {listing && <p role="status">{rows.length ? 'Showing the last planned checks AIRK read.'
      : 'The last reply showed no planned checks for this index.'}</p>}
    {rows.length > 0 && ui.CompactTable({
      label: 'Last planned checks read', rows, key: row => String(field(row, 'project') ?? 'unavailable'),
      columns: [
        { label: 'Index', cell: row => {
          const project = field(row, 'project');
          return typeof project === 'string' ? selected.nameOf(project) : 'Index unavailable';
        } },
        { label: 'Stage', cell: row => checkLabel(checkStages, field(row, 'phase'), 'Stage unavailable') },
        { label: 'Proposed action', cell: row => checkLabel(checkActions, field(row, 'action'), 'Not proposed yet') },
        { label: 'Availability impact', cell: row => checkLabel(checkImpacts, field(row, 'availability'), 'Not reported') },
        { label: 'Outcome', cell: row => checkLabel(checkOutcomes, field(field(row, 'outcome'), 'state'), 'Not recorded') },
      ],
    })}
    {listing?.next && <button type="button" class="secondary" disabled={items.phase === 'pending'} onClick={() => void readItems(listing.next)}>Load more</button>}
    {ready && review === undefined && <button ref={opener} type="button" onClick={() => setReview(preview)}>Run verification</button>}
    {review !== undefined && <section class="panel" ref={reviewPanel}>
      <h4>Run verification for {selected.label}</h4>
      {ready && review === preview
        ? <><p>Verification checks the saved index without changing source files and may take time.</p>
          <Confirm phrase={selected.id.slice(0, 12)} action="Run verification" onConfirm={() => void execute()} onCancel={closeReview} /></>
        : <><p>The plan has changed. Check the planned items again before running verification.</p>
          <button type="button" class="secondary" onClick={closeReview}>Close review</button></>}
    </section>}
    {!unconfirmed && <ProblemLine state={execution} />}
    {!progressUnavailable && <ProblemLine state={items} />}
    {ui.TechnicalDetails({ filename: 'airk-verification.json', value: {
      preparation: selected.preparation,
      plan: plan.phase === 'done' ? plan : undefined,
      plannedItems: listing?.receipts ?? [],
      execution: execution.phase === 'done' ? execution : undefined,
      priorExecutions: priorExecutions.length ? priorExecutions : undefined,
      lastItemsRead: items.phase === 'done' && (items.result.kind !== 'ok' || invalidItems) ? items : undefined,
    } })}
  </section>;
}

export function Recovery({ allowExecute }: { allowExecute: boolean }): JSX.Element {
  const sectionVisible = useContext(PageVisible);
  const [foreground, setForeground] = useState(() => document.visibilityState !== 'hidden');
  const [binding, setBinding] = useState('');
  const checks = useRef(new Map<string, { plan: SelectedVerification; state: 'idle' | 'active' | 'review-original' }>());
  const [, renderChecks] = useState(0);
  const changed = () => renderChecks(value => value + 1);

  useEffect(() => {
    const visibility = () => setForeground(document.visibilityState !== 'hidden');
    document.addEventListener('visibilitychange', visibility);
    const stopSession = onSessionChange(() => {
      checks.current.clear();
      setBinding('');
      changed();
    });
    return () => {
      document.removeEventListener('visibilitychange', visibility);
      stopSession();
    };
  }, []);

  function retain(plan: SelectedVerification) {
    const existing = checks.current.get(plan.binding);
    if (existing && existing.state !== 'idle') return;
    checks.current.set(plan.binding, { plan, state: 'idle' });
    changed();
  }

  function claim(plan: SelectedVerification): boolean {
    const entry = checks.current.get(plan.binding);
    if (!entry || entry.plan.id !== plan.id || entry.state === 'active') return false;
    entry.state = 'active';
    changed();
    return true;
  }

  function release(plan: SelectedVerification, mode?: 'review-original') {
    const entry = checks.current.get(plan.binding);
    if (!entry || entry.plan.id !== plan.id || entry.state === 'idle') return;
    const state = mode ?? 'idle';
    if (entry.state === state) return;
    entry.state = state;
    changed();
  }

  const selected = checks.current.get(binding);
  return <Panel title="Verification and recovery">
    <VerificationPlan binding={binding} onSelectionChange={setBinding}
      hasSelectedPlan={selected !== undefined} verificationActive={selected?.state === 'active'}
      reviewOriginal={selected?.state === 'review-original'}
      onPlan={(id, label, nameOf, preparation, project) => retain({ id, label, nameOf, preparation, binding: project })} />
    {[...checks.current.values()].map(({ plan, state }) => {
      const active = state === 'active';
      const shown = active || plan.binding === binding;
      return <div key={plan.id} hidden={!shown}>
        <VerificationReads selected={plan} active={active} visible={sectionVisible && foreground && shown}
          reviewOriginal={state === 'review-original'} claim={() => claim(plan)} release={mode => release(plan, mode)} allowExecute={allowExecute} />
      </div>;
    })}
  </Panel>;
}

/** U101: start the service when you sign in to Windows. */
function LoginStartup(): JSX.Element {
  const [login, runLogin] = useCall();
  const [review, setReview] = useState<'install' | 'uninstall'>();
  const confirmed = useRef<HTMLButtonElement>(null);
  const opener = useRef<HTMLButtonElement>();
  useEffect(() => { if (review) confirmed.current?.focus(); }, [review]);
  const observed = field(resultOf(login), 'login');
  const supported = field(observed, 'supported');
  const registered = field(observed, 'registered');
  // The service omits detail only for an observed installation registration.
  const manageable = supported === true && typeof registered === 'boolean' && field(observed, 'detail') === undefined;
  const operation = login.phase === 'idle' ? undefined : login.operation;
  const changing = operation === OPS.loginInstall || operation === OPS.loginUninstall;
  const refused = login.phase === 'done' && login.result.kind !== 'ok';
  const unknown = refused && changing && isUnknownOutcome(login.result);
  const action = operation === OPS.loginInstall ? 'on' : 'off';
  const check = () => void runLogin(OPS.loginStatus, body.loginStartup('status'));
  function close() { setReview(undefined); opener.current?.focus(); }
  return <Panel title="Start at sign-in">
    <p>Starts AIRK Service when you sign in. If this option is in use, stop the service before turning it off.</p>
    <button type="button" disabled={login.phase === 'pending'} onClick={check}>
      {refused && !changing ? 'Check again' : 'Check status'}
    </button>
    {login.phase === 'pending' && <p role="status">
      {changing ? 'Turning ' + action + ' start at sign-in…' : 'Checking the startup setting…'}
    </p>}
    {refused && <p role="alert">
      {unknown ? 'AIRK could not confirm the change. Check status before trying again.'
        : changing ? 'Could not turn ' + action + ' start at sign-in.' : 'Could not check the startup setting.'}
    </p>}
    {manageable && <p role="status">Start at sign-in is {registered ? 'On' : 'Off'}.</p>}
    {observed && !manageable ? <p role="status">This service cannot manage startup at sign-in here.</p> : null}
    {manageable && <div class="actions">
      <button type="button" class="secondary" onClick={event => {
        opener.current = event.currentTarget;
        setReview(registered ? 'uninstall' : 'install');
      }}>{registered ? 'Turn off…' : 'Turn on…'}</button>
    </div>}
    {review && <section class="panel">
      <h3>{review === 'install' ? 'Turn on startup at sign-in' : 'Turn off startup at sign-in'}</h3>
      <p>{review === 'install' ? 'AIRK Service will start automatically the next time you sign in.'
        : 'Future sign-ins will leave AIRK Service stopped until it is started again.'}</p>
      <div class="actions">
        <button ref={confirmed} type="button" onClick={() => {
          const operation = review === 'install' ? OPS.loginInstall : OPS.loginUninstall;
          void runLogin(operation, body.loginStartup(review));
          close();
        }}>{review === 'install' ? 'Turn on' : 'Turn off'}</button>
        <button type="button" class="secondary" onClick={close}>Cancel</button>
      </div>
    </section>}
    <Complete state={login} />
  </Panel>;
}

/** Present observed measurements. The full report and reservation policy stay in Details. */
export function resourceSummaryOf(value: unknown): readonly [string, string][] {
  if (field(value, 'status') !== 'resources') return [];
  const snapshot = field(value, 'observation');
  const count = (value: unknown): string | undefined =>
    typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value.toLocaleString() : undefined;
  const quantity = (name: string): string | undefined => count(field(snapshot, name));
  const memory = (name: string): string | undefined => {
    const value = field(snapshot, name);
    if (typeof value !== 'number' || !Number.isSafeInteger(value) || value < 0) return;
    const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
    let size = value, unit = 0;
    while (size >= 1024 && unit < units.length - 1) { size /= 1024; unit++; }
    return `${unit ? size.toFixed(1) : size} ${units[unit]}`;
  };
  const resident = quantity('resident_workers'), limit = quantity('resident_limit');
  const observations: [string, string | undefined][] = [
    ['Concurrent evidence requests', count(field(field(snapshot, 'configuration'), 'query_concurrency'))],
    ['Logical CPUs', quantity('logical_cpus')],
    ['Resident workers', resident && (limit ? `${resident} of ${limit} slots` : resident)],
    ['Service memory in use', memory('observed_rss_bytes')],
    ['System memory available', memory('available_memory_bytes')],
    ['System memory detected', memory('detected_memory_bytes')],
    ['Running jobs', quantity('running_jobs')],
    ['Waiting indexes', quantity('waiting_projects')],
  ];
  const rows: [string, string][] = observations.map(([label, observed]) => [label, observed ?? 'Unavailable']);
  if (field(snapshot, 'provider_drain_error') === true) rows.push(['Resources', 'Provider recovery needs attention']);
  else if (field(snapshot, 'pressure') === true) rows.push(['Resources', 'Memory pressure. Background work may wait.']);
  return rows;
}

function ResourceSummary(props: { state: CallState }): JSX.Element | null {
  if (props.state.phase === 'pending') return null;
  const rows = resourceSummaryOf(resultOf(props.state));
  if (!rows.length) return <p role="status">AIRK could not read resource measurements. Refresh resources to try again.</p>;
  return <dl class="summary">{rows.map(([label, value]) => <><dt>{label}</dt><dd>{value}</dd></>)}</dl>;
}

type LifecycleAction = Exclude<ServiceLifecycleAction, 'start'>;
export type ServiceTab = 'runtime' | 'storage' | 'verification';
export type ServiceObservation = {
  state: 'checking' | 'unavailable' | 'original' | 'restarted' | 'sign_in';
  lastSeenRunningAt?: number;
};
type LifecycleProps = {
  onLifecycle(action: LifecycleAction): void;
  onBrowserLifecycle?: (action: LifecycleAction, result: CallResult, unknown: boolean, accepted: boolean) => void;
  lifecyclePending?: boolean;
  editor?: boolean;
  startService?(): void;
  reconnect?(): void;
  stopped?: boolean;
  serviceObservation?: ServiceObservation;
  openingHealth?: Extract<CallState, { phase: 'done' }>;
  openVerification?(): void;
};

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

export function IndexWorkers(): JSX.Element {
  const names = useIndexes();
  const [workers, runWorkers, workersInput] = useCatalogCall();
  const [selected, setSelected] = useState<string[]>([]);
  const rows = names.indexes.filter(row => row.registered && !row.retired);
  const selectFromPage = selected.filter(binding => rows.some(row => row.binding === binding));
  const workerResult = fields(resultOf(workers));
  const workerNames = useRef(names.nameOf);
  const checkWorkers = () => {
    workerNames.current = names.nameOf;
    if (selectFromPage.length <= MAX_INDEX_LIST_LIMIT) void runWorkers(OPS.workers, body.workers(selectFromPage));
  };
  useEffect(() => { void names.reload(); }, []);
  return <Panel title="Index workers">
    {names.problem && <p role="alert">AIRK could not load index names. <button type="button" class="secondary"
      onClick={() => void names.reload()}>Check indexes again</button></p>}
    {!names.registryKnown && !names.problem && <p role="status">Checking indexes…</p>}
    {names.registryKnown && rows.length === 0 && <p>No indexes to check.</p>}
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
              <Text value={names.nameOf(row.binding)} />{row.folder && <span class="muted"> · <Text value={row.folder} /></span>}
            </label>,
          })) })}
        </fieldset>
        <div class="actions">
          <button type="button" class="secondary" onClick={() => setSelected(rows.map(row => row.binding))}>Select all shown</button>
          <button type="button" disabled={!selectFromPage.length || selectFromPage.length > MAX_INDEX_LIST_LIMIT || workers.phase === 'pending'}
            onClick={checkWorkers}>Check index workers</button>
          {!selectFromPage.length && <p class="muted">Choose the indexes to check.</p>}
          {selectFromPage.length > MAX_INDEX_LIST_LIMIT && <p role="status">Choose up to {MAX_INDEX_LIST_LIMIT} indexes per check.</p>}
        </div>
      </>}
      {workers.phase === 'pending' && ui.LoadingState({ message: 'Checking index workers…' })}
      {workers.phase === 'done' && !Array.isArray(workerResult.observations) && <p role="alert">AIRK couldn’t check the selected workers.</p>}
      {Array.isArray(workerResult.observations) && ui.CompactTable({
        label: 'Observed workers', rows: workerResult.observations, key: row => string(fields(row).project),
        columns: [
          { label: 'Index', cell: row => <Text value={workerNames.current(string(fields(row).project))} /> },
          { label: 'Status', cell: workerState },
        ],
      })}
      <CatalogObservation state={workers} input={workersInput} label="Worker check" />
  </Panel>;
}

function PreviousServiceExitNotice({ exit }: { exit: PreviousServiceExit }): JSX.Element {
  return <p role="status">The previous service session ended without a recorded stop. Its last log was at {new Date(exit.last_log_unix_ms).toLocaleString()}.</p>;
}

export function ServiceCommand({ command }: { command: string }): JSX.Element {
  return <div class="row"><code class="command">{command}</code><CopyButton text={command} label={'Copy ' + command} /></div>;
}

export function Service(props: LifecycleProps): JSX.Element {
  const visible = useContext(PageVisible);
  const [checkedHealth, runHealth] = useCall();
  const health = checkedHealth.phase === 'idle' && props.openingHealth ? props.openingHealth : checkedHealth;
  const reusedOpeningHealth = useRef<LifecycleProps['openingHealth']>();
  const [resources, runResources] = useCall();
  const [showWorkers, setShowWorkers] = useState(false);
  const refreshResources = async () => {
    await runResources(OPS.resources, body.resources());
  };
  const [lifecycle, runLifecycle] = useCall();
  const [review, setReview] = useState<LifecycleAction>();
  const initiatingControl = useRef<HTMLButtonElement>();
  const confirmation = useRef<HTMLElement>(null);
  useEffect(() => { if (review) confirmation.current?.querySelector('input')?.focus(); }, [review]);
  const closeReview = () => { setReview(undefined); initiatingControl.current?.focus(); };
  const [, changed] = useState(0);
  const session = currentSession();
  const previous = session?.kind === 'browser' ? session.previousExit
    : (resultOf(health) as { observation?: { previous_exit?: PreviousServiceExit } } | undefined)?.observation?.previous_exit;
  useEffect(() => {
    if (visible && session !== null) {
      void refreshResources();
      if (props.openingHealth && reusedOpeningHealth.current !== props.openingHealth) {
        reusedOpeningHealth.current = props.openingHealth;
      } else void runHealth(OPS.health, body.health());
    }
  }, [visible, session, props.openingHealth]);
  const lifetime = useRef<{ session: unknown; owner: ReturnType<typeof generatedAction> | null } | null>(null);
  if (lifetime.current?.session !== session) {
    lifetime.current?.owner?.dispose();
    lifetime.current = { session, owner: session === null ? null : generatedAction(session, 'service.lifecycle', () => changed(value => value + 1)) };
  }
  const owner = lifetime.current?.owner ?? null;
  useLayoutEffect(() => () => owner?.dispose(), [owner]);
  const retained = owner?.snapshot();
  const lifecycleState = retained?.intent && (retained.pending || retained.result !== null)
    ? retained.pending ? { phase: 'pending' as const, operation: retained.intent.operation }
      : { phase: 'done' as const, operation: retained.intent.operation, result: retained.result!, at: retained.at,
          publicInput: { request: retained.intent.method, preparation: preparationOf(retained.result!)?.preparation } }
    : lifecycle;
  const blocked = Boolean(props.reconnect) || props.lifecyclePending || retained?.pending === true || retained?.unknown === true || retained?.capacity === true;
  const lifecycleCall = async (action: 'stop' | 'restart'): Promise<void> => {
    if (blocked || session === null || session !== currentSession() || !owner || lifetime.current?.owner !== owner) return;
    const intent = owner.begin(action === 'stop' ? OPS.serviceStop : OPS.serviceRestart, action === 'stop' ? body.serviceStop() : body.serviceRestart());
    if (!intent) return;
    let result: CallResult;
    try { result = await runLifecycle(intent.operation, intent.method); }
    catch { result = { kind: 'transport', status: null, message: 'The original lifecycle request did not return a usable outcome. Inspect the service status before another lifecycle action.' }; }
    owner.settle(intent, result, Date.now());
    if (session !== currentSession()) return;
    const unknown = isUnknownOutcome(result);
    const accepted = result.kind === 'ok' && !unknown && result.envelope.request?.state !== 'refused';
    if (props.onBrowserLifecycle) props.onBrowserLifecycle(action, result, unknown, accepted);
    else if (accepted) props.onLifecycle(action);
  };
  const checkOriginal = async () => {
    const intent = retained?.intent, result = retained?.result;
    if (!owner || !intent || !result || !preparationOf(result) || !owner.beginObservation(intent)) return;
    let recovered: CallResult;
    try { recovered = await recoverPreparedResult(result); }
    catch { recovered = result; }
    owner.settle(intent, recovered, Date.now());
    if (session !== currentSession()) return;
    const action = intent.operation === OPS.serviceRestart ? 'restart' : 'stop';
    const unknown = isUnknownOutcome(recovered);
    const accepted = recovered.kind === 'ok' && !unknown && recovered.envelope.request?.state !== 'refused';
    if (props.onBrowserLifecycle) props.onBrowserLifecycle(action, recovered, unknown, accepted);
    else if (accepted) props.onLifecycle(action);
  };
  const service = props.serviceObservation;
  const restartAccepted = !props.editor && lifecycleState.phase === 'done' && lifecycleState.operation === 'service.restart'
    && lifecycleState.result.kind === 'ok' && lifecycleState.result.envelope.request?.state === 'accepted' && !retained?.unknown;
  const lastRunning = service?.lastSeenRunningAt ?? (health.phase === 'done' && health.result.kind === 'ok' ? health.at : undefined);
  const serviceStatus = service ? {
    checking: 'Checking whether the service still answers…',
    unavailable: 'Service unavailable at this address.',
    original: 'The service is running.',
    restarted: 'A new service session is running.',
    sign_in: 'The service is reachable. Sign in again to continue.',
  }[service.state] : props.stopped ? 'The service has stopped.'
    : health.phase === 'pending' ? 'Checking the service…'
      : lastRunning !== undefined ? 'The service is running.' : 'The service has not been checked.';
  return (
    <>
      <Panel title="Service status">
        <p role="status">{serviceStatus} {lastRunning !== undefined && (service?.state === 'unavailable' || service?.state === 'checking'
          ? <>Last seen running {new Date(lastRunning).toLocaleString()}.</>
          : !service || service.state === 'original' ? <>Checked {new Date(lastRunning).toLocaleString()}.</> : null)}</p>
        {props.stopped && props.startService ? <button type="button" disabled={props.lifecyclePending} onClick={props.startService}>Start AIRK Service</button>
          : <button type="button" class="secondary" disabled={health.phase === 'pending' || Boolean(props.reconnect)} onClick={() => void runHealth(OPS.health, body.health())}>Check again</button>}
        {props.reconnect && <p role="status">AIRK could not open the management session. Reconnect before reviewing another service action.</p>}
        {props.reconnect && <button type="button" onClick={props.reconnect}>Reconnect</button>}
        <div class="actions">
          {(props.editor ? ['restart', 'stop'] as const : ['stop'] as const).map(action => <button key={action} type="button" class="secondary"
            disabled={blocked || props.stopped || health.phase !== 'done' || health.result.kind !== 'ok'}
            onClick={event => { initiatingControl.current = event.currentTarget; setReview(action); }}>
            {action === 'restart' ? 'Review restart' : props.editor ? 'Review stop' : 'Stop the service…'}
          </button>)}
          {props.openVerification && <button type="button" class="secondary" onClick={props.openVerification}>Review recovery options</button>}
        </div>
        <ProblemLine state={health} /><Complete state={health} />
      </Panel>
      {previous && <PreviousServiceExitNotice exit={previous} />}
      {review && <section class="panel" ref={confirmation}>
        <h2>{review === 'restart' ? 'Stop AIRK Service for restart' : 'Stop AIRK Service'}</h2>
        {props.editor ? <p>Stopping ends the service connection. {review === 'restart' &&
          'Use Start AIRK Service in the VS Code Command Palette, then reconnect.'}</p> : <>
          <p>This page will disconnect. Start the service again in a terminal or use Start AIRK Service in VS Code, then reopen Management.</p>
          <ServiceCommand command="airk service start" />
          <ServiceCommand command="airk open" />
        </>}
        <div class="actions">
          <Confirm key={review} phrase={review === 'restart' ? 'restart service' : 'stop service'}
            action={review === 'restart' ? 'Stop for restart' : 'Stop AIRK Service'} danger disabled={blocked}
            busy={retained?.pending ? 'Stopping AIRK…' : undefined}
            onConfirm={() => { void lifecycleCall(review).finally(closeReview); }} />
          <button type="button" class="secondary" disabled={retained?.pending} onClick={closeReview}>Cancel</button>
        </div>
      </section>}
      {retained?.unknown && <p role="alert">AIRK could not confirm the original request. Check the service before trying again.</p>}
      {retained?.unknown && retained.result && preparationOf(retained.result) && <button type="button" class="secondary"
        disabled={retained.pending} onClick={() => void checkOriginal()}>Check original request</button>}
      {retained?.capacity && <p role="status">Check saved requests before starting another service action.</p>}
      {!props.onBrowserLifecycle && lifecycleState.phase === 'done' && lifecycleState.result.kind === 'ok' && !retained?.unknown
        && <p role="status">The service accepted the stop request.</p>}
      {restartAccepted && service?.state !== 'restarted' && service?.state !== 'sign_in' && <p>
        After the service exits, run <code>airk service start</code> locally and reload this bookmark.
        {' '}If the endpoint changed, run <code>airk open</code> to reconnect.
      </p>}
      {!props.reconnect && <ProblemLine state={lifecycleState} />}<Complete state={lifecycleState} />
      <Panel title="Resources">
        <button type="button" class="secondary" disabled={resources.phase === 'pending'} onClick={() => void refreshResources()}>
          Refresh resources
        </button>
        {resources.phase === 'pending' && <p role="status">Reading resources…</p>}
        {resources.phase === 'done' ? <p class="muted">Last observed {new Date(resources.at).toLocaleTimeString()}. Refresh after changing models or service settings.</p> : null}
        <ResourceSummary state={resources} />
        <Complete state={resources} />
      </Panel>
      {!props.editor && <details class="panel" onToggle={event => setShowWorkers(event.currentTarget.open)}>
        <summary>Check index workers</summary>
        {showWorkers && <IndexWorkers />}
      </details>}
      <details><summary>Start AIRK when I sign in</summary>
      <LoginStartup />
      </details>
    </>
  );
}

export { BrowserScoringStatus } from './localScoring';

export function ServiceWorkspace(props: LifecycleProps & { tab?: ServiceTab; onTab?(tab: ServiceTab): void }): JSX.Element {
  const [tab, setTab] = useState(props.tab ?? 'runtime');
  const visible = useContext(PageVisible);
  const visitedVerification = useRef(false);
  if (tab === 'verification') visitedVerification.current = true;
  useEffect(() => { if (props.tab) setTab(props.tab); }, [props.tab]);
  const select = (tab: ServiceTab) => { setTab(tab); props.onTab?.(tab); };
  return <>
    <div class="airk-toolbar actions" role="group" aria-label="Service and recovery views">
      {([['runtime', 'Service'], ['storage', 'Storage'], ['verification', 'Verification']] as const).map(([id, label]) =>
        <button key={id} type="button" class={tab === id ? 'wk-primary' : 'secondary'} aria-pressed={tab === id} onClick={() => select(id)}>{label}</button>)}
    </div>
    <section hidden={tab !== 'runtime'}><Service {...props} openVerification={() => select('verification')} /></section>
    {tab === 'storage' && <Storage />}
    {visitedVerification.current && <section hidden={tab !== 'verification'}>
      <PageVisible.Provider value={visible && tab === 'verification'}>
        <Recovery allowExecute={!props.editor} />
      </PageVisible.Provider>
    </section>}
  </>;
}
