// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useRef, useState } from 'preact/hooks';
import { isUnknownOutcome } from './api';
import { isDigest, type Operation } from './operations';
import { Field, Outcome, useCall } from './render';

const PLAN_CREATE: Operation = 'recovery.plan_create';

/** The verified binding is explicit. Creating the plan does not execute it. */
export function VerificationPlan(props: { onPlan(id: string): void }): JSX.Element {
    const [binding, setBinding] = useState('');
    const [outcome, run] = useCall();
    const pending = useRef(false);
    const blocked = outcome.phase === 'done' && isUnknownOutcome(outcome.result);

    const prepare = async (): Promise<void> => {
        if (!isDigest(binding) || pending.current || blocked) return;
        pending.current = true;
        try {
            const result = await run(PLAN_CREATE, {
                plan_create: { request: { selection: { selected: [binding] }, operation: 'verify' } },
            });
            const value = result.kind === 'ok' ? result.envelope.result as { plan?: { id?: unknown } } : null;
            if (typeof value?.plan?.id === 'string' && isDigest(value.plan.id)) props.onPlan(value.plan.id);
        } finally { pending.current = false; }
    };
    return <section>
        <h3>Create a verification plan</h3>
        <div class="row">
            <Field label="Index binding" wide value={binding} invalid={binding !== '' && !isDigest(binding)} onInput={setBinding} />
            <button type="button" disabled={!isDigest(binding) || outcome.phase === 'pending' || blocked}
                onClick={() => void prepare()}>Create verification plan</button>
        </div>
        <Outcome state={outcome} />
    </section>;
}
