// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { Complete, IndexSelect, ProblemLine, useIndexes } from './activity';
import { isUnknownOutcome, preparationOf, recoverPreparedResult, type CallResult } from './api';
import { isDigest, type Operation } from './operations';
import { useCall } from './render';
import { currentSession } from './session';

const PLAN_CREATE: Operation = 'recovery.plan_create';

export function VerificationPlan(props: {
  binding: string;
  hasSelectedPlan: boolean;
  verificationActive: boolean;
  reviewOriginal: boolean;
  onPlan(id: string, label: string, nameOf: (binding: string) => string, preparation: readonly CallResult[], binding: string): void;
  onSelectionChange(binding: string): void;
}): JSX.Element {
  const names = useIndexes();
  const session = currentSession();
  const { binding } = props;
  const currentBinding = useRef(binding);
  currentBinding.current = binding;
  const [review, setReview] = useState(false);
  const [outcome, run] = useCall();
  const pending = useRef(false);
  const opener = useRef<HTMLButtonElement>(null);
  const confirm = useRef<HTMLButtonElement>(null);
  const selection = names.indexes.filter(index => index.registered && !index.retired);
  const blocked = outcome.phase === 'done' && isUnknownOutcome(outcome.result);
  const recoverable = blocked && outcome.phase === 'done' ? preparationOf(outcome.result) : undefined;
  useEffect(() => { if (session) void names.reload(); }, [session]);
  useEffect(() => { if (review) confirm.current?.focus(); }, [review]);
  function close() { setReview(false); opener.current?.focus(); }

  async function submit(recover = false): Promise<void> {
    if (!isDigest(binding) || props.verificationActive || props.reviewOriginal || pending.current || (recover ? !recoverable : blocked)) return;
    pending.current = true;
    const selected = binding;
    const label = names.nameOf(selected);
    try {
      const original = recover && outcome.phase === 'done' ? outcome.result : undefined;
      const result = original ? await recoverPreparedResult(original)
        : await run(PLAN_CREATE, { plan_create: { request: { selection: { selected: [selected] }, operation: 'verify' } } });
      if (session !== currentSession() || currentBinding.current !== selected || result?.kind !== 'ok') return;
      const value = result.envelope.result as { plan?: { id?: unknown } } | null;
      if (typeof value?.plan?.id === 'string' && isDigest(value.plan.id)) {
        props.onPlan(value.plan.id, label, names.nameOf, original ? [original, result] : [result], selected);
      }
    } finally { pending.current = false; }
  }
  return <section>
    <h3>Check an index</h3>
    <div class="row">
      <IndexSelect label="Folder" indexes={selection} value={binding} onChange={index => { currentBinding.current = index; setReview(false); props.onSelectionChange(index); }} />
      <button ref={opener} type="button" class="secondary"
        disabled={!selection.some(index => index.binding === binding) || outcome.phase === 'pending' || blocked}
        onClick={() => setReview(true)}>Review verification plan</button>
    </div>
    {review && <section class="panel">
      <h4>Prepare a verification plan for {names.nameOf(binding)}</h4>
      {props.verificationActive
        ? <p>A verification for this folder is already active. Check its progress before starting another.</p>
        : props.reviewOriginal ? <p>Review the existing verification plan below.</p>
          : <p>Review the planned checks before running verification.</p>}
      <div class="actions">
        {!props.verificationActive && !props.reviewOriginal
          && <button ref={confirm} type="button" onClick={() => { void submit(); close(); }}>Prepare plan</button>}
        <button ref={props.verificationActive || props.reviewOriginal ? confirm : undefined} type="button" class="secondary" onClick={close}>Cancel</button>
      </div>
    </section>}
    {outcome.phase === 'pending' && <p role="status">Preparing the verification plan…</p>}
    {recoverable && <button type="button" onClick={() => void submit(true)}>Check original request</button>}
    {!props.hasSelectedPlan && <><ProblemLine state={outcome} /><Complete state={outcome} /></>}
  </section>;
}
