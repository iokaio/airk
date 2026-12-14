// SPDX-License-Identifier: Apache-2.0
// Shared display pieces. Review M3: every value, including indexed evidence, is
// rendered as text nodes; no HTML sink is used anywhere in this package. Bidi and
// C0/C1 control characters are shown as visible escapes.
import { presentationComponents } from '../../ui/src/presentation';
import { presentResult, type OutcomeDescription, type OutcomeInput, type OutcomeAction } from '../../ui/src/resultPresenter';
import { captureAdminBody } from '../../vscode/src/adminUiContract';
import { h, type ComponentChildren, type JSX } from 'preact';
import { useRef, useState } from 'preact/hooks';
import { call, isUnknownOutcome, preparationAdmissionRefused, preparationOf, type CallResult } from './api';
import type { Operation } from './operations';
import { completeEvidenceMarkdown } from './evidenceExports';

import { visible } from './helpText';
export { Text, visible } from './helpText';

const display = presentationComponents<ComponentChildren>((tag, attributes, ...children) => h(tag, attributes, ...children));

/** Attachments are inert files, including Markdown evidence exports. */
function download(name: string, text: string, type: string): void {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = name;
  anchor.rel = 'noopener noreferrer';
  anchor.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 0);
}

export function JsonBlock(props: { value: unknown; name: string; markdownHeading?: string; allowDownload?: boolean }): JSX.Element {
  const [copyError, setCopyError] = useState(false);
  const markdown = () => completeEvidenceMarkdown(props.value, undefined, props.markdownHeading);
  const copyMarkdown = async () => {
    try {
      await navigator.clipboard.writeText(markdown());
      setCopyError(false);
    } catch {
      setCopyError(true);
    }
  };
  return <>{display.TechnicalDetails({
    value: props.value, filename: props.name, allowDownload: props.allowDownload,
    extraActions: props.markdownHeading ? <>
      <button type="button" onClick={() => void copyMarkdown()}>Copy Markdown</button>
      {props.allowDownload === false ? null : <button type="button"
        onClick={() => download(props.name.replace(/\.json$/, '.md'), markdown(), 'text/markdown')}>Download Markdown</button>}
      {copyError ? <span role="alert">Could not copy Markdown.</span> : null}
    </> : null,
  })}</>;
}

type TypedSuccess = Extract<CallResult, { kind: 'ok' }>;
type TypedCallResult<Value> = Exclude<CallResult, { kind: 'ok' }> | (
  Omit<TypedSuccess, 'envelope'> & { envelope: Omit<TypedSuccess['envelope'], 'result'> & { result: Value } }
);
export type CallState<Name extends string = Operation, Value = unknown> =
  | { phase: 'idle' }
  | { phase: 'pending'; operation: Name }
  | { phase: 'done'; operation: Name; result: TypedCallResult<Value>; at: number; publicInput?: unknown };

type CallOptions = { publicInput?: unknown };
type RunCall<Name extends string> = (operation: Name, body: unknown, options?: CallOptions) => Promise<CallResult>;

export function useCall(invoke: typeof call = call): [CallState, RunCall<Operation>] {
  return useNamedCall(invoke);
}

export function useNamedCall<Name extends string>(invoke: (operation: Name, body: unknown) => Promise<CallResult>):
  [CallState<Name>, RunCall<Name>] {
  const [state, setState] = useState<CallState<Name>>({ phase: 'idle' });
  // Keep the selected attempt and its input paired when a prior answer arrives late.
  const latest = useRef(0);
  const run: RunCall<Name> = async (operation, body, options) => {
    const ticket = ++latest.current;
    const publicInput = captureAdminBody(options?.publicInput)?.value;
    setState({ phase: 'pending', operation });
    const result = await invoke(operation, body);
    if (ticket === latest.current) setState({ phase: 'done', operation, result, at: Date.now(), publicInput });
    return result;
  };
  return [state, run];
}

const readLabels: Readonly<Record<string, string>> = {
  'service.health': 'Checking the service',
  'service.resources': 'Reading service resources',
  'service.workers': 'Checking indexing workers',
  'service.login_startup_status': 'Checking startup settings',
  'indexes.list': 'Checking your indexes',
  'indexes.status': 'Checking index readiness',
  'indexes.progress': 'Checking indexing progress',
  'indexes.watch_state': 'Checking whether AIRK watches this folder',
  'indexes.inspect': 'Reading index settings',
  'catalog.page': 'Loading the list',
  'catalog.detail': 'Reading the selected item',
  'catalog.receipt': 'Checking the original request',
  'catalog.index_setup_receipt': 'Checking the original setup request',
  'catalog.source_observation': 'Checking the source folders',
  'catalog.pending_source': 'Checking pending source changes',
  'catalog.policy_status': 'Checking source policy',
  'catalog.policy_resume_receipt': 'Checking the original request',
  'catalog.retirement_evidence': 'Checking the retired index',
  'usage.document': 'Preparing the usage report',
  'events.page': 'Loading recent events',
  'jobs.get': 'Checking the job',
  'requests.list': 'Loading saved requests',
  'logs.recent': 'Reading recent logs',
  'logs.project_recent': 'Reading logs for this folder',
  'recovery.plan': 'Reading the recovery plan',
  'recovery.plan_items': 'Reading the recovery targets',
  'storage.inventory': 'Checking storage',
  'files.browse': 'Reading folders',
  'agents.endpoint': 'Checking the connection',
  'agents.settings': 'Reading agent settings',
  'scope.defaults': 'Reading saved folder defaults',
  'tools.catalog': 'Reading available tools',
  'search.call': 'Searching the selected folders',
  'models.catalog': 'Checking local models',
  'workbench.client_inventory': 'Checking installed agents',
  'workbench.scoring_status': 'Checking local scoring',
};

const changeLabels: Readonly<Record<string, string>> = {
  'service.configure_resources': 'Saving resource settings',
  'service.login_startup_install': 'Enabling startup at login',
  'service.login_startup_uninstall': 'Disabling startup at login',
  'service.start': 'Starting the service',
  'service.stop': 'Requesting a service stop',
  'service.restart': 'Requesting a service restart',
  'indexes.pause': 'Changing indexing pause settings',
  'indexes.watch': 'Changing folder monitoring',
  'indexes.prepare_configuration': 'Preparing the index change',
  'indexes.configure': 'Submitting the index change',
  'jobs.enqueue': 'Queueing an indexing job',
  'jobs.retry': 'Requesting a job retry',
  'jobs.cancel': 'Requesting a job cancellation',
  'catalog.preview': 'Preparing the catalog change',
  'catalog.apply': 'Applying the reviewed change',
  'catalog.index_setup_draft': 'Reviewing the source folder',
  'catalog.index_setup_apply': 'Adding the folder',
  'catalog.source_draft': 'Reviewing the source change',
  'catalog.source_resolve': 'Applying the source change',
  'catalog.policy_resume': 'Resuming the source change',
  'recovery.plan_create': 'Preparing a recovery plan',
  'storage.purge_plan': 'Reviewing storage cleanup',
  'storage.purge': 'Requesting storage cleanup',
  'agents.settings_apply': 'Saving agent settings',
  'scope.default': 'Saving the folder default',
  'search.select_scope': 'Selecting the search folders',
};

function publicResponse(result: CallResult): unknown {
  if (result.kind === 'ok' || result.kind === 'failed') {
    const envelope = { ...result.envelope };
    // Review tokens authorize session-held follow-up; they are outside the exported public response.
    delete envelope.review;
    return { ...result, envelope };
  }
  if (result.kind === 'transport') return result;
  return undefined;
}

function omitsReviewToken(result: CallResult): boolean {
  return (result.kind === 'ok' || result.kind === 'failed') && Object.hasOwn(result.envelope, 'review');
}

export function Outcome<Value>(props: {
  state: CallState<string, Value>;
  receiptOnly?: boolean;
  allowDownload?: boolean;
  description?: OutcomeDescription<Value>;
  checkOriginalRequest?: OutcomeAction;
  technical?: boolean;
}): JSX.Element | null {
  const state = props.state;
  if (state.phase === 'idle') return null;
  const isRead = Object.hasOwn(readLabels, state.operation);
  const label = isRead ? readLabels[state.operation] :
    Object.hasOwn(changeLabels, state.operation) ? changeLabels[state.operation] : 'Waiting for the service';
  const description: OutcomeDescription<Value> = props.description ?? {
    title: label,
    pending: label + '…',
    success: () => ({ title: isRead ? 'Result available' : 'Response received', status: '' }),
  };
  if (state.phase === 'pending') return <>{display.Outcome(presentResult({ phase: 'loading' }, description))}</>;

  const result = state.result;
  const request = result.kind === 'ok' ? result.envelope.request : undefined;
  const preparation = preparationOf(result);
  const admissionRefused = preparationAdmissionRefused(result);
  const requestState = request?.state;
  const unconfirmedRequest = request != null && requestState !== 'submitted' && requestState !== 'accepted' &&
    requestState !== 'completed' && requestState !== 'refused';
  const unknown = !admissionRefused && (unconfirmedRequest ||
    (isUnknownOutcome(result) && (result.kind !== 'transport' || !isRead)));
  const action = (description.title === label ? label : description.title).toLowerCase();
  let input: OutcomeInput<Value>;
  if (unknown) input = { phase: 'error', diagnostic: {}, context: { action, dispatch: 'unknown' } };
  else if (result.kind === 'ok' && requestState !== 'refused') input = {
    phase: requestState === 'submitted' || requestState === 'accepted' ? requestState : 'success',
    value: result.envelope.result,
  };
  else input = {
    phase: 'error',
    diagnostic: result.kind === 'failed' ? result.envelope.error : result.kind === 'no_session'
      ? { code: 'admin_session_required' } : admissionRefused ? { code: 'admin_review_capacity' }
      : { class: requestState === 'refused' ? 'refused' : 'unavailable' },
    context: { action, dispatch: isRead ? 'read' : 'not-sent' },
  };
  const view = presentResult(input, {
    ...description,
    success: !props.description && requestState === 'completed' ? () => ({
      title: 'Request completed', status: 'The service recorded the request as complete.',
    }) : description.success,
    recover: (diagnostic, checkOriginal) => checkOriginal
      ? props.checkOriginalRequest ?? description.recover?.(diagnostic, true)
      : description.recover?.(diagnostic, false),
  });
  if (props.receiptOnly && result.kind === 'failed' && result.envelope.error.code === 'admin_review_unknown') {
    view.nextStep = 'The original request is no longer available here. Check Saved requests and the current status before continuing.';
  }
  if (admissionRefused) {
    view.status = 'This attempt was not submitted.';
    view.nextStep = 'Check the receipt for any earlier unresolved request in Saved requests before continuing.';
  }
  const publicReply = publicResponse(result);
  const acknowledgment = preparation?.acknowledgment;
  const omittedFields = [
    ...(omitsReviewToken(result) ? ['response.envelope.review'] : []),
    ...(acknowledgment && omitsReviewToken(acknowledgment) ? ['preparation.envelope.review'] : []),
  ];
  const observedAt = new Date(state.at).toISOString();
  const technical = props.technical === false || publicReply === undefined ? undefined : {
    value: {
      operation: state.operation,
      observedAt,
      input: state.publicInput,
      response: publicReply,
      preparation: acknowledgment ? publicResponse(acknowledgment) : undefined,
      omittedFields: omittedFields.length ? omittedFields : undefined,
    },
    filename: 'airk-result-' + observedAt.replace(/[:.]/g, '-') + '.json',
    description: 'The JSON below contains the public result or transport diagnostic and any retained public request and preparation details. Session review tokens are excluded.',
    allowDownload: props.allowDownload,
  };
  return <>{display.Outcome(view, technical)}</>;
}

/** Typed confirmation (plan §7.2): the button stays disabled until the phrase matches. */
export function Confirm(props: {
  phrase: string;
  action: string;
  disabled?: boolean;
  busy?: string;
  danger?: boolean;
  onConfirm: () => void;
  onCancel?: () => void;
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
        <span>Type <code>{props.phrase}</code> to confirm</span>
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
      {props.onCancel && <button type="button" class="secondary" onClick={props.onCancel}>Cancel</button>}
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
  disabled?: boolean;
  onLeave?: () => void;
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
        disabled={props.disabled}
        onInput={(event) => props.onInput(event.currentTarget.value)}
        onBlur={props.onLeave}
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
