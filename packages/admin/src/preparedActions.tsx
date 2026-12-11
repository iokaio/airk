// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { presentError } from '../../ui/src/errorCatalog';
import { presentationComponents } from '../../ui/src/presentation';
import {
  acknowledgePreparation, isUnknownOutcome, onPreparationChange, pendingPreparations,
  recoverPreparation, type CallResult,
} from './api';
import type { Operation } from './operations';
import type { PreparationView } from './preparedMutations';
import { currentSession } from './session';

const ui = presentationComponents<JSX.Element>(h);
const labels: Partial<Record<Operation, string>> = {
  'jobs.retry': 'Retry indexing job',
  'catalog.policy_resume': 'Resume a source change',
  'recovery.plan_create': 'Prepare an index verification',
  'service.stop': 'Stop the local service',
  'service.restart': 'Stop the local service for restart',
};

const titleOf = (entry: PreparationView) => labels[entry.operation] ?? 'Previous change';
const states = {
  ready: 'Prepared. Waiting to be sent.',
  known: 'The original result is available. Confirm that you received it.',
  unknown: 'AIRK couldn’t confirm the original outcome.',
} as const;

/** Opening previous changes only displays observations already retained for this session. */
export function PreparedActions({ recoveryInPage }: { recoveryInPage?: string } = {}): JSX.Element | null {
  const session = currentSession();
  const [, changed] = useState(0);
  const [observed, setObserved] = useState<{ entry: PreparationView; result: CallResult; at: number } | null>(null);
  useEffect(() => onPreparationChange(() => changed(value => value + 1)), [session]);
  const entries = pendingPreparations().filter(entry => entry.state !== 'unknown' || entry.preparation.preparation !== recoveryInPage);
  if (!entries.length && !observed) return null;
  const recover = async (entry: PreparationView) => {
    const handle = entry.preparation.preparation;
    const result = entry.state === 'known' ? await acknowledgePreparation(handle) : await recoverPreparation(handle);
    if (currentSession() === session) setObserved({ entry, result, at: Date.now() });
  };
  const outcome = observed?.result;
  const diagnostic = outcome?.kind === 'failed' ? outcome.envelope.error : undefined;
  const problem = observed && outcome && (outcome.kind !== 'ok' || isUnknownOutcome(outcome))
    ? presentError({ ...diagnostic, retry_after_ms: diagnostic?.retry_after_ms ?? undefined },
      { action: titleOf(observed.entry).toLowerCase(), dispatch: isUnknownOutcome(outcome) ? 'unknown' : 'read' })
    : undefined;
  return <section class="panel" aria-label="Previous changes">
    <h2>Previous changes</h2>
    {entries.map(entry => <article key={entry.preparation.preparation}>
      <h3>{titleOf(entry)}</h3>
      {entry.preparedAt !== undefined && <p>Prepared {new Date(entry.preparedAt).toLocaleString()}.</p>}
      <p role="status">{entry.pending ? 'Waiting for the service…' : states[entry.state]}</p>
      {entry.state === 'ready' && <p>Open a fresh connection to discard this preparation.</p>}
      <button type="button" disabled={entry.pending} onClick={() => void recover(entry)}>
        {entry.state === 'known' ? 'Retry receipt confirmation' : 'Check original request'}
      </button>
      {ui.TechnicalDetails({
        filename: 'prepared-action.json',
        value: { operation: entry.operation, input: entry.body, acknowledgment: entry.acknowledgment, preparedAt: entry.preparedAt },
      })}
    </article>)}
    {observed && <article>
      <h3>{titleOf(observed.entry)}</h3>
      {problem ? <p role="alert">{problem.message} {problem.nextStep}</p>
        : <p role="status">Original result read {new Date(observed.at).toLocaleString()}.</p>}
      {ui.TechnicalDetails({
        filename: 'prepared-action-outcome.json',
        value: { operation: observed.entry.operation, input: observed.entry.body, acknowledgment: observed.entry.acknowledgment,
          output: observed.result, observedAt: observed.at },
      })}
    </article>}
  </section>;
}
