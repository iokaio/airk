// SPDX-License-Identifier: Apache-2.0
// Live indexing progress for one index (U103): `indexes.progress`, the
// ControlMethod Progress answer (service.rs ControlResponse::Progress,
// service_progress.rs ProgressObservation). It refreshes about every two
// seconds while a job runs or waits to run, once otherwise, and never while the
// tab is hidden. The readable summary never replaces the complete native result,
// which stays available below it.
import { h, type JSX } from 'preact';
import { useContext, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { PageVisible } from './pageVisibility';
import { Badge, JOB_STATE, jobKind } from './activity';
import { presentError } from '../../ui/src/errorCatalog';
import { vectorBuildDisplay, workProgressDisplay } from '../../ui/src/indexProgress';
import { presentationComponents } from '../../ui/src/presentation';
import { call } from './api';
import { body, isDigest, OPS } from './operations';
import type { CallState } from './render';

const ui = presentationComponents<JSX.Element>(h);

/** The refresh interval while work is running or queued. */
const POLL_MS = 2000;
const documentHidden = () => document.visibilityState === 'hidden';

type Rec = Record<string, unknown>;
const rec = (value: unknown): Rec | null =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Rec) : null;
const str = (value: unknown): string | null => (typeof value === 'string' ? value : null);
const num = (value: unknown): number | null => (typeof value === 'number' && Number.isFinite(value) ? value : null);
const arr = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);

/** WorkPhase (service_progress.rs), in plain words. */
const PHASE: Record<string, string> = {
  starting: 'Starting',
  discovering: 'Finding files',
  extracting: 'Reading files',
  preparing: 'Preparing changes',
  publishing: 'Publishing',
  embedding: 'Building vectors',
  verifying: 'Verifying',
  recovering: 'Recovering',
  retiring: 'Retiring',
  finished: 'Finished',
};
const phaseText = (phase: unknown): string => PHASE[str(phase) ?? ''] ?? 'Stage unavailable';

/** A millisecond duration as `1 h 2 min`, `3 min 4 s` or `5.6 s`. */
function duration(value: unknown): string {
  const ms = num(value);
  if (ms === null) return '—';
  if (ms < 1000) return `${ms} ms`;
  const seconds = ms / 1000;
  if (seconds < 60) return `${seconds.toFixed(1)} s`;
  const whole = Math.floor(seconds);
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor((whole % 3600) / 60);
  const rest = whole % 60;
  return hours > 0 ? `${hours} h ${minutes} min` : `${minutes} min ${rest} s`;
}

const count = (value: unknown): string => {
  const n = num(value);
  return n === null ? '—' : n.toLocaleString();
};

function localTime(ms: unknown): string {
  const n = num(ms);
  return n === null ? '—' : new Date(n).toLocaleString();
}

/** The progress row outlives its job; only a running or pending job is current work. */
function observedJobActive(result: Rec): boolean {
  const state = str(rec(rec(result.observation)?.job)?.state);
  return state === 'running' || state === 'pending';
}

/** Work is running or waiting to run, so the answer will change soon. */
function isActive(result: Rec): boolean {
  if (observedJobActive(result)) return true;
  const pending = rec(result.pending_job);
  if (str(pending?.state) === 'running') return true;
  if (result.project_paused === true) return false;
  return pending !== null || arr(result.queued_jobs).length > 0;
}

function JobLine({ job }: { job: Rec }): JSX.Element {
  const badge = JOB_STATE[str(job.state) ?? ''] ?? { text: 'Status unavailable', tone: 'muted' };
  const kind = jobKind(job.kind);
  const error = rec(job.outcome);
  const problem = job.state === 'failed'
    ? presentError({ code: str(error?.code) ?? undefined }, { action: 'the indexing job' })
    : null;
  return <>
    {kind === job.kind ? 'Index job' : kind} <Badge tone={badge.tone}>{badge.text}</Badge>
    {num(job.attempts) !== null ? ` · ${count(job.attempts)} attempts` : ''}
    {problem ? <p>{problem.message}</p> : null}
  </>;
}

function Summary(props: { result: Rec }): JSX.Element {
  const r = props.result;
  const observation = rec(r.observation);
  const progress = rec(observation?.progress);
  const job = rec(observation?.job);
  const pending = rec(r.pending_job);
  const queued = arr(r.queued_jobs).map(rec).filter((j): j is Rec => j !== null);
  const vector = vectorBuildDisplay(r);
  const work = workProgressDisplay({ current: observedJobActive(r), phase: str(progress?.phase) ?? undefined,
    committed: num(progress?.committed_changes) ?? undefined, captured: num(progress?.captured_files) ?? undefined,
    verified: num(progress?.verified_objects) ?? undefined, semanticUnits: num(progress?.completed_semantic_units) ?? undefined,
    publications: num(progress?.publications) ?? undefined, extracted: num(progress?.extracted_files) ?? undefined,
    total: num(progress?.total_files) ?? undefined }, str(job?.kind) ?? undefined, str(job?.state) ?? undefined);
  let status: { text: string; tone: string };
  if (progress !== null && observedJobActive(r)) {
    status = progress.stalled === true
      ? { text: 'Stalled', tone: 'danger' }
      : progress.paused === true
        ? { text: 'Paused', tone: 'warn' }
        : { text: 'Indexing', tone: 'info' };
  } else if (r.project_paused === true) status = { text: 'Paused', tone: 'warn' };
  else if (pending !== null || queued.length > 0) status = { text: 'Waiting to run', tone: 'warn' };
  else status = { text: 'Idle', tone: 'muted' };
  const totals = Object.entries(rec(progress?.phase_totals_ms) ?? {});
  return (
    <dl class="summary">
      <dt>State</dt>
      <dd>
        <Badge tone={status.tone}>{status.text}</Badge>
        {vector ? <> {vector.headline}</> : progress && <> {work.title}</>}
      </dd>
      {progress !== null ? (
        <>
          {!vector && work.metrics.filter(([, value]) => value !== undefined).map(([label, value]) =>
            <><dt>{label}</dt><dd>{count(value)}</dd></>)}
          {vector?.files && <><dt>Vector progress</dt><dd>
            <progress max={vector.files.total} value={vector.files.done} aria-label={vector.headline} />
          </dd></>}
          <dt>Elapsed</dt>
          <dd>
            {duration(progress.elapsed_ms)} in total · {duration(progress.phase_elapsed_ms)} in this phase
          </dd>
          <dt>Last advance</dt>
          <dd>
            {num(progress.last_advance_age_ms) === null
              ? 'no advance recorded yet'
              : `${duration(progress.last_advance_age_ms)} ago`}
            {' · '}idle while unpaused {duration(progress.unpaused_idle_ms)}
          </dd>
          {totals.length > 0 ? (
            <>
              <dt>Time per phase</dt>
              <dd>
                <ul class="summary-lines">
                  {totals.map(([phase, ms]) => (
                    <li key={phase}>
                      {phaseText(phase)}: {duration(ms)}
                    </li>
                  ))}
                </ul>
              </dd>
            </>
          ) : null}
        </>
      ) : null}
      <dt>Current job</dt>
      <dd>{job !== null ? <JobLine job={job} /> : <span class="muted">none running</span>}</dd>
      <dt>Next job</dt>
      <dd>{pending !== null ? <JobLine job={pending} /> : <span class="muted">none</span>}</dd>
      <dt>Queued jobs</dt>
      <dd>
        {queued.length === 0 ? (
          <span class="muted">none</span>
        ) : (
          <ul class="summary-lines">
            {queued.map((j, i) => (
              <li key={str(j.id) ?? i}>
                <JobLine job={j} />
              </li>
            ))}
          </ul>
        )}
        {r.queue_truncated === true ? (
          <p class="muted">There are more queued jobs. Open Jobs and logs to follow them.</p>
        ) : null}
      </dd>
      <dt>Index paused</dt>
      <dd>
        {r.project_paused === true ? 'yes' : r.project_paused === false ? 'no' : 'unknown'}
        {r.pending_paused === true ? ' · the next job is paused' : ''}
      </dd>
      <dt>Observed</dt>
      <dd>
        {localTime(r.observed_unix_ms ?? observation?.observed_unix_ms)}
      </dd>
    </dl>
  );
}

type Live = 'loading' | 'polling' | 'idle' | 'hidden' | 'failed';

const LIVE_TEXT: Record<Live, string> = {
  loading: 'Reading progress…',
  polling: 'Following indexing as it progresses.',
  idle: 'No job is running or waiting.',
  hidden: 'Progress checks are paused while this page is hidden.',
  failed: 'The last progress check failed. Check again to retry.',
};

/** Live progress of one registered index, by its 64-hex project binding. */
export function ProgressPanel(props: { binding: string }): JSX.Element {
  const visible = useContext(PageVisible);
  const visibleNow = useRef(visible);
  visibleNow.current = visible;
  const [shown, setShown] = useState<{ binding: string; state: CallState } | null>(null);
  const [lastGood, setLastGood] = useState<{ binding: string; value: Rec }>();
  const [live, setLive] = useState<Live>('loading');
  // The newest read wins; a binding change or unmount drops older answers.
  const ticket = useRef(0);
  const timer = useRef<number | null>(null);
  // Set when refreshing stopped only because the tab was hidden.
  const stoppedHidden = useRef(false);
  const stopTimer = (): void => {
    if (timer.current !== null) {
      window.clearTimeout(timer.current);
      timer.current = null;
    }
  };
  const refresh = async (binding: string): Promise<void> => {
    stopTimer();
    if (!visibleNow.current || documentHidden()) {
      stoppedHidden.current = true;
      setLive('hidden');
      return;
    }
    stoppedHidden.current = false;
    const mine = ++ticket.current;
    setLive('loading');
    const result = await call(OPS.indexesProgress, body.indexesProgress(binding));
    if (mine !== ticket.current) return;
    setShown({ binding, state: { phase: 'done', operation: OPS.indexesProgress, result, at: Date.now() } });
    const value = result.kind === 'ok' ? rec(result.envelope.result) : null;
    if (value === null || (str(value.project) !== null && value.project !== binding)) {
      setLive('failed');
      return;
    }
    setLastGood({ binding, value });
    if (!isActive(value)) {
      setLive('idle');
      return;
    }
    if (!visibleNow.current || document.visibilityState === 'hidden') {
      stoppedHidden.current = true;
      setLive('hidden');
      return;
    }
    setLive('polling');
    timer.current = window.setTimeout(() => void refresh(binding), POLL_MS);
  };

  useLayoutEffect(() => {
    if (!isDigest(props.binding)) return undefined;
    if (!visible) { stopTimer(); setLive('hidden'); return undefined; }
    const binding = props.binding;
    stoppedHidden.current = false;
    void refresh(binding);
    const onVisibility = (): void => {
      if (document.visibilityState === 'hidden') {
        if (timer.current !== null) {
          stopTimer();
          stoppedHidden.current = true;
          setLive('hidden');
        }
      } else if (stoppedHidden.current) {
        stoppedHidden.current = false;
        void refresh(binding);
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      ticket.current++;
      stopTimer();
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [props.binding, visible]);

  if (!isDigest(props.binding)) {
    return <p class="muted">Indexing progress is unavailable for this folder.</p>;
  }
  const current = shown !== null && shown.binding === props.binding ? shown.state : null;
  const value =
    current !== null && current.phase === 'done' && current.result.kind === 'ok'
      ? rec(current.result.envelope.result)
      : null;
  const mismatch = value !== null && str(value.project) !== null && value.project !== props.binding;
  const retained = lastGood?.binding === props.binding && (value === null || mismatch) ? lastGood.value : undefined;
  const display = retained ?? (mismatch ? null : value);
  return (
    <div class="progress-panel">
      <div class="row">
        <button
          type="button"
          class="secondary small"
          disabled={live === 'loading'}
          onClick={() => void refresh(props.binding)}
        >
          Check progress
        </button>
        <span class="muted" role="status" aria-live="polite">
          {LIVE_TEXT[live]}
        </span>
      </div>
      {mismatch ? (
        <p class="error" role="alert">
          The result belongs to another index. Check the selected folder again.
        </p>
      ) : null}
      {retained && <p class="muted">Showing the last progress read for this index.</p>}
      {display !== null && (live !== 'idle' || display.observation != null || display.project_paused === true)
        ? <Summary result={display} /> : null}
      {display && num(rec(rec(display.observation)?.progress)?.completed_semantic_units) !== null &&
        <details><summary>Progress details</summary>
          <p>Semantic units: {count(rec(rec(display.observation)?.progress)?.completed_semantic_units)}</p>
        </details>}
      {current?.phase === 'done' ? ui.TechnicalDetails({
        filename: 'airk-indexing-progress.json',
        value: { operation: current.operation, input: body.indexesProgress(props.binding), output: current.result, observedAt: current.at },
      }) : null}
    </div>
  );
}
