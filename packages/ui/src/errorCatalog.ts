// SPDX-License-Identifier: Apache-2.0
import { commonDiagnostics } from './errorMessages';
import { additionalDiagnostics } from './additionalErrorMessages';

export type NativeDiagnostic = {
  code?: string;
  class?: string;
  retryable?: boolean;
  retry_after_ms?: number | null;
};

export type ErrorContext = {
  action?: string;
  target?: string;
  area?: 'help' | 'evidence';
  dispatch?: 'read' | 'not-sent' | 'unknown';
};

export type ErrorPresentation = {
  title: string;
  message: string;
  nextStep: string;
  retryAfterSeconds?: number;
  checkOriginalRequest?: boolean;
};

type Copy = { title?: string; message: string; nextStep: string };
const codes = new Map<string, Copy>([
  ['memory_budget', {
    title: 'Waiting for memory',
    message: 'AIRK will start this index worker when the service has enough memory.',
    nextStep: 'Check index status again shortly.',
  }],
  ['service_health_unavailable', {
    title: 'Service status unavailable',
    message: 'Couldn’t check whether the service is running.',
    nextStep: 'Check again or open Service and recovery.',
  }],
]);
for (const [group, message, nextStep] of [...commonDiagnostics, ...additionalDiagnostics]) {
  for (const code of group.split(' ')) codes.set(code, { message, nextStep });
}

const classes = new Map<string, Copy>([
  ['malformed', { message: 'AIRK couldn’t read the request for [action].', nextStep: 'Keep your draft and reopen the form.' }],
  ['unauthenticated', { message: 'Your local AIRK connection has expired.', nextStep: 'Reopen the local interface, then repeat the read.' }],
  ['forbidden', { message: 'This connection cannot access [target].', nextStep: 'Check your connection, workspace trust or selected folders.' }],
  ['not_found', { message: '[Item] is no longer available here.', nextStep: 'Refresh the list and choose again.' }],
  ['method_not_allowed', { message: 'This action is unavailable on the current connection.', nextStep: 'Open the supported local view or its instructions.' }],
  ['refused', { message: 'AIRK declined [action] for [target].', nextStep: 'Review the current state before continuing.' }],
  ['too_large', { message: 'This selection is too large for one request.', nextStep: 'Narrow the scope or load the next available page.' }],
  ['internal', { message: 'AIRK could not finish [action].', nextStep: 'Check the original outcome, then open Jobs and logs or Report a problem.' }],
  ['unavailable', { message: '[Action] is unavailable on this service right now.', nextStep: 'Check Service and recovery.' }],
]);

const uncertainCodes = new Set([
  'registry_response_unknown_retry_with_key', 'admin_prepared_reply_unavailable',
  'vendor_ack_missing', 'vendor_completion_missing', 'owner_lost_after_fence',
  'feedback_duplicate_risk_unconfirmed', 'catalog_bootstrap_unknown', 'configuration_failed_reinspect',
  'configuration_outcome_unknown_reinspect', 'fence_unknown', 'lifecycle_request_unknown',
  'observed_pending_job_unconfirmed_worker',
]);

function fill(text: string, action: string, target: string): string {
  return text.replace(/\[(action|target|named item|item)\]/gi, (_, slot: string) => {
    const value = slot.toLowerCase() === 'action' ? action : target;
    return /^[A-Z]/.test(slot) ? value.charAt(0).toUpperCase() + value.slice(1) : value;
  });
}

/** Apply dispatch state before exact codes, then fall back to the native class. */
export function presentError(diagnostic: NativeDiagnostic, context: ErrorContext = {}): ErrorPresentation {
  const action = context.action ?? 'this action';
  const target = context.target ?? 'the selected item';
  const code = diagnostic.code ?? '';
  if (context.dispatch === 'unknown' || /(^|_)outcome_unknown($|_)/i.test(code) || uncertainCodes.has(code)) {
    return {
      title: 'Change could not be confirmed',
      message: context.target
        ? `The change for ${target} may already have taken effect.`
        : 'This change may already have taken effect.',
      nextStep: 'Check the original request before making another change.',
      checkOriginalRequest: true,
    };
  }

  const scoped = code === 'unknown_tool' && context.area === 'help'
    ? { message: 'This command or tool has no reference in this Help library.', nextStep: 'Search the release guides by name or browse related topics.' }
    : code === 'malformed' && context.area !== 'evidence' ? undefined : codes.get(code);
  const internalRead = context.dispatch === 'read' && (code === 'admin_internal' || (!scoped && diagnostic.class === 'internal'));
  const copy: Copy = internalRead
    ? { message: 'AIRK could not finish [action].', nextStep: 'Check again or open Jobs and logs.' }
    : scoped ?? classes.get(diagnostic.class ?? '') ?? {
      message: 'AIRK couldn’t finish [action].',
      nextStep: context.dispatch === 'read' ? 'Refresh the current view.' : 'Check the current state before continuing.',
    };
  const retryTime = diagnostic.retry_after_ms;
  const retryAfterSeconds = context.dispatch === 'read' && diagnostic.retryable && typeof retryTime === 'number' &&
    Number.isFinite(retryTime) && retryTime > 0 ? Math.ceil(retryTime / 1000) : undefined;
  return {
    title: copy.title ?? (context.dispatch === 'read' ? 'Could not load the result' : 'Action could not be finished'),
    message: fill(copy.message, action, target),
    nextStep: fill(copy.nextStep, action, target),
    retryAfterSeconds,
  };
}
