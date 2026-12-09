// SPDX-License-Identifier: Apache-2.0
// Shared display pieces. Review M3: every value, including indexed evidence, is
// rendered as text nodes; no HTML sink is used anywhere in this package. Bidi and
// C0/C1 control characters are shown as visible escapes.
import { fields, workerStartRefusal } from '../../ui/src/workbench/search';
import type { ComponentChildren, JSX } from 'preact';
import { useRef, useState } from 'preact/hooks';
import { call, isUnknownOutcome, preparationAdmissionRefused, preparationOf, reviewOf, type CallResult } from './api';
import type { Operation } from './operations';
import { completeEvidenceMarkdown } from './evidenceExports';

import { Text, visible } from './helpText';
export { Text, visible } from './helpText';

/** Exports are attachment-only JSON blobs (M3), never text/html. */
function download(name: string, text: string, type: string): void {
  const blob = new Blob([text], { type });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = name;
  anchor.rel = 'noopener noreferrer';
  anchor.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 0);
}

export function JsonBlock(props: { value: unknown; name: string; markdownHeading?: string; allowDownload?: boolean }): JSX.Element {
  const text = JSON.stringify(props.value, null, 2) ?? 'undefined';
  const [copyError, setCopyError] = useState(false);
  const copy = async (content: string) => {
    try {
      await navigator.clipboard.writeText(content);
      setCopyError(false);
    } catch {
      setCopyError(true);
    }
  };
  const markdown = () => completeEvidenceMarkdown(props.value, undefined, props.markdownHeading);
  return (
    <div class="json">
      <div class="json-actions">
        <button type="button" class="small" onClick={() => void copy(text + '\n')}>
          Copy JSON
        </button>
        {props.allowDownload !== false && <button type="button" class="small" onClick={() => download(props.name, text + '\n', 'application/json')}>
          Download JSON
        </button>}
        {props.markdownHeading ? <>
          <button type="button" class="small" onClick={() => void copy(markdown())}>Copy Markdown</button>
          {props.allowDownload !== false && <button type="button" class="small" onClick={() => download(props.name.replace(/\.json$/, '.md'), markdown(), 'text/markdown')}>Download Markdown</button>}
        </> : null}
      </div>
      {copyError ? <p role="alert">Clipboard access failed.{props.allowDownload !== false ? ' Download the result to keep a copy.' : ''}</p> : null}
      <pre>{visible(text)}</pre>
    </div>
  );
}

/** A `document` string (tool catalog/help, usage reports) shown as its own text. */
function DocumentText(props: { result: unknown }): JSX.Element | null {
  const r = props.result;
  if (typeof r !== 'object' || r === null) return null;
  const doc = (r as Record<string, unknown>).document;
  if (typeof doc !== 'string') return null;
  return (
    <details open>
      <summary>Document text</summary>
      <pre class="doc">{visible(doc)}</pre>
    </details>
  );
}

export type CallState<Name extends string = Operation> =
  | { phase: 'idle' }
  | { phase: 'pending'; operation: Name }
  | { phase: 'done'; operation: Name; result: CallResult; at: number };

export function useCall(invoke: typeof call = call): [CallState, (operation: Operation, body: unknown) => Promise<CallResult>] {
  return useNamedCall(invoke);
}

export function useNamedCall<Name extends string>(invoke: (operation: Name, body: unknown) => Promise<CallResult>):
  [CallState<Name>, (operation: Name, body: unknown) => Promise<CallResult>] {
  const [state, setState] = useState<CallState<Name>>({ phase: 'idle' });
  // Only the newest call shows: an older answer that arrives late is returned
  // to its caller but never replaces the newer one on screen.
  const latest = useRef(0);
  const run = async (operation: Name, body: unknown): Promise<CallResult> => {
    const ticket = ++latest.current;
    setState({ phase: 'pending', operation });
    const result = await invoke(operation, body);
    if (ticket === latest.current) setState({ phase: 'done', operation, result, at: Date.now() });
    return result;
  };
  return [state, run];
}

const REQUEST_STATE_TEXT: Record<string, string> = {
  submitted: 'Submitted; the service has not confirmed it yet.',
  accepted: 'Accepted by the service journal.',
  completed: 'Completed.',
  refused: 'Refused by the service.',
  unknown: 'Outcome unknown. Check Activity → Saved requests before trying again.',
};

/** Reviewed-call codes (contracts §4.3b, U98). */
const ERROR_TEXT: Record<string, string> = {
  admin_review_unknown: 'Review expired; run the review again.',
  admin_review_capacity:
    'The new change was not sent because this session reached its review limit. Existing receipt reads remain available. Keep this session open while an outcome is unresolved.',
  admin_confirmation_mismatch:
    "The typed text did not equal the target's current name exactly, so nothing was sent. Reload the details, then type the name exactly as shown.",
};

export function Outcome(props: { state: CallState<string>; receiptOnly?: boolean; allowDownload?: boolean }): JSX.Element | null {
  const s = props.state;
  if (s.phase === 'idle') return null;
  if (s.phase === 'pending') return <p class="muted">Calling {s.operation}…</p>;
  const r = s.result;
  const stamp = new Date(s.at).toISOString().replace(/[:.]/g, '-');
  const file = `airk-${s.operation}-${stamp}.json`;
  switch (r.kind) {
    case 'no_session':
      return <p class="error">No session. Open with <code>airk open</code>.</p>;
    case 'transport':
      if (preparationAdmissionRefused(r)) {
        const prepared = preparationOf(r);
        return <div class="outcome failed"><p class="error"><Text value={r.message} /></p>
          <p>This attempt was not submitted. Any earlier unresolved action keeps its original recovery handle.</p>
          {prepared ? <JsonBlock name={file} allowDownload={props.allowDownload} value={prepared.acknowledgment} /> : null}
        </div>;
      }
      return (
        <div class="outcome failed">
          <p class="error">{r.status === null
            ? 'The service response was not received. If the service stopped, start it with airk service start.'
            : <Text value={r.message} />}</p>
          <p class="error">If this request changes state, its outcome is unknown. Read its original receipt when available, or inspect Activity and status. Do not repeat the change. A lost response cannot provide a new receipt handle.</p>
        </div>
      );
    case 'failed': {
      const e = r.envelope.error;
      const native = fields(e.native);
      const refusal = workerStartRefusal(native.error ?? native);
      return (
        <div class="outcome failed">
          <p class="error">
            {s.operation} failed: <code><Text value={e.code} /></code> ({e.class}, HTTP {r.status})
            {e.retryable ? ' — retryable' : ''}
            {typeof e.retry_after_ms === 'number' ? ` after ${e.retry_after_ms} ms` : ''}
          </p>
          {refusal && <p class="error"><Text value={refusal} /></p>}
          {isUnknownOutcome(r) ? <p class="error">Outcome unknown. Read the matching receipt before starting another operation; status alone does not acknowledge this request.</p> : null}
          {props.receiptOnly && e.code === 'admin_review_unknown'
            ? <p class="error">The receipt handle expired. Read status or Activity for evidence; do not regenerate the unresolved operation.</p>
            : ERROR_TEXT[e.code] !== undefined ? <p class="error">{ERROR_TEXT[e.code]}</p> : null}
          {e.native !== undefined ? <JsonBlock name={file} allowDownload={props.allowDownload} value={e.native} /> : null}
        </div>
      );
    }
    case 'ok': {
      const request = r.envelope.request;
      return (
        <div class="outcome ok">
          {request ? (
            <p class={`request request-${request.state}`}>
              Request <code>{request.nonce}</code>: {request.state}.{' '}
              {REQUEST_STATE_TEXT[request.state] ?? ''}
            </p>
          ) : null}
          {reviewOf(r) !== null ? (
            <p class="muted">
              This review is held by this session; its request identity stays in the service and is not
              part of the result below.
            </p>
          ) : null}
          <DocumentText result={r.envelope.result} />
          <JsonBlock name={file} allowDownload={props.allowDownload} value={r.envelope.result} />
        </div>
      );
    }
  }
}

/** Typed confirmation (plan §7.2): the button stays disabled until the phrase matches. */
export function Confirm(props: {
  phrase: string;
  action: string;
  disabled?: boolean;
  busy?: string;
  danger?: boolean;
  onConfirm: () => void;
}): JSX.Element {
  const [typed, setTyped] = useState('');
  const ready = typed === props.phrase && !props.disabled;
  return (
    <form
      class="confirm"
      onSubmit={(event) => {
        event.preventDefault();
        if (!ready) return;
        setTyped('');
        props.onConfirm();
      }}
    >
      <label>
        Type <code>{props.phrase}</code> to confirm
        <input
          type="text"
          autocomplete="off"
          spellcheck={false}
          value={typed}
          onInput={(event) => setTyped(event.currentTarget.value)}
        />
      </label>
      <button type="submit" class={props.danger ? 'danger' : ''} disabled={!ready} aria-busy={props.busy ? true : undefined}>
        {props.busy ?? props.action}
      </button>
    </form>
  );
}

export function Field(props: {
  label: string;
  value: string;
  onInput: (value: string) => void;
  placeholder?: string;
  invalid?: boolean;
  wide?: boolean;
}): JSX.Element {
  return (
    <label class={props.wide ? 'field wide' : 'field'}>
      {props.label}
      <input
        type="text"
        autocomplete="off"
        spellcheck={false}
        class={props.invalid ? 'invalid' : ''}
        placeholder={props.placeholder ?? ''}
        value={props.value}
        onInput={(event) => props.onInput(event.currentTarget.value)}
      />
    </label>
  );
}

export function NumberField(props: {
  label: string;
  value: number;
  min: number;
  max: number;
  onInput: (value: number) => void;
}): JSX.Element {
  return (
    <label class="field narrow">
      {props.label}
      <input
        type="number"
        min={props.min}
        max={props.max}
        value={props.value}
        onInput={(event) => {
          const n = Number.parseInt(event.currentTarget.value, 10);
          if (Number.isFinite(n)) props.onInput(Math.min(props.max, Math.max(props.min, n)));
        }}
      />
    </label>
  );
}

export function Command(props: { text: string }): JSX.Element {
  return (
    <div class="command">
      <code>{visible(props.text)}</code>
      <button type="button" class="small" onClick={() => void navigator.clipboard?.writeText(props.text)}>
        Copy
      </button>
    </div>
  );
}

export function Panel(props: { title: string; children: ComponentChildren }): JSX.Element {
  return (
    <section class="panel">
      <h2>{props.title}</h2>
      {props.children}
    </section>
  );
}

/** Splits a comma, space or newline separated list. */
export function list(value: string): string[] {
  return value.split(/[\s,]+/).filter((item) => item.length > 0);
}

/** Collects 64-hex `binding` fields from a result, for convenience prefills. */
export function bindingsIn(value: unknown, found: Set<string> = new Set()): string[] {
  if (Array.isArray(value)) {
    for (const item of value) bindingsIn(item, found);
  } else if (typeof value === 'object' && value !== null) {
    for (const [key, item] of Object.entries(value)) {
      if (key === 'binding' && typeof item === 'string' && /^[0-9a-f]{64}$/.test(item)) found.add(item);
      else bindingsIn(item, found);
    }
  }
  return [...found];
}

export function resultOf(state: CallState<string>): unknown {
  return state.phase === 'done' && state.result.kind === 'ok' ? state.result.envelope.result : undefined;
}
