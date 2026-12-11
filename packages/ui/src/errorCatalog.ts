// SPDX-License-Identifier: Apache-2.0

export type NativeDiagnostic = {
  code?: string;
  class?: string;
  retryable?: boolean;
  retry_after_ms?: number;
};

export type ErrorContext = {
  action?: string;
  target?: string;
  dispatch?: 'read' | 'not-sent' | 'unknown';
};

export type ErrorPresentation = {
  title: string;
  message: string;
  nextStep: string;
  retryAfterSeconds?: number;
  checkOriginalRequest?: boolean;
};

export function presentError(diagnostic: NativeDiagnostic, context: ErrorContext = {}): ErrorPresentation {
  const title = context.dispatch === 'unknown' ? 'Change could not be confirmed' : 'Action could not be finished';
  const action = context.action ?? 'this action';
  const target = context.target ? ' for ' + context.target : '';
  if (context.dispatch === 'unknown') {
    return {
      title,
      message: `AIRK couldn’t confirm what happened to ${action}${target}.`,
      nextStep: 'Check the original request before making another change.',
      checkOriginalRequest: true,
    };
  }
  const retryTime = diagnostic.retry_after_ms;
  const retryAfterSeconds = context.dispatch === 'read' && diagnostic.retryable && retryTime !== undefined &&
    Number.isFinite(retryTime) && retryTime > 0 ? Math.ceil(retryTime / 1000) : undefined;
  return {
    title,
    message: `AIRK couldn’t finish ${action}${target}.`,
    nextStep: context.dispatch === 'read' ? 'Refresh the current view.' : 'Check the current state before continuing.',
    retryAfterSeconds,
  };
}
