// SPDX-License-Identifier: Apache-2.0
import { presentError, type ErrorContext, type NativeDiagnostic } from './errorCatalog';

export type OutcomeFact = { label: string; value: string | number };
export type OutcomeAction = { label: string } & ({ href: string } | { run(): void });
export type OutcomeSummary = {
  title: string;
  status: string;
  facts?: readonly OutcomeFact[];
  nextStep?: string;
  action?: OutcomeAction;
  more?: readonly OutcomeAction[];
};
export type OutcomeView = OutcomeSummary & { phase: 'empty' | 'loading' | 'submitted' | 'accepted' | 'success' | 'error' };
export type OutcomeInput<T> =
  | { phase: 'empty' | 'loading' }
  | { phase: 'submitted' | 'accepted' | 'success'; value: T }
  | { phase: 'error'; diagnostic: NativeDiagnostic; context?: ErrorContext };
export type OutcomeDescription<T> = {
  title: string;
  pending: string;
  empty?: string;
  success(value: T): OutcomeSummary;
  submitted?(value: T): OutcomeSummary;
  accepted?(value: T): OutcomeSummary;
  errorTitle?(diagnostic: NativeDiagnostic): string | undefined;
  recover?(diagnostic: NativeDiagnostic, checkOriginalRequest: boolean): OutcomeAction | undefined;
  /** Further ways on from a failure, shown after the main one. */
  more?: readonly OutcomeAction[];
};

export function presentResult<T>(input: OutcomeInput<T>, description: OutcomeDescription<T>): OutcomeView {
  switch (input.phase) {
    case 'empty':
      return { phase: 'empty', title: description.title, status: description.empty ?? '' };
    case 'loading':
      return { phase: 'loading', title: description.title, status: description.pending };
    case 'submitted':
      return { phase: 'submitted', ...(description.submitted?.(input.value) ?? {
        title: 'Request sent', status: 'Waiting for the service to confirm it.',
      }) };
    case 'accepted':
      return { phase: 'accepted', ...(description.accepted?.(input.value) ?? {
        title: 'Request accepted', status: 'The service accepted the request. Check its progress before continuing.',
      }) };
    case 'success':
      return { phase: 'success', ...description.success(input.value) };
    case 'error': {
      const error = presentError(input.diagnostic, input.context);
      const delay = error.retryAfterSeconds;
      const wait = delay === undefined ? '' : `Wait at least ${delay} ${delay === 1 ? 'second' : 'seconds'} before you try again.`;
      return {
        phase: 'error',
        title: error.checkOriginalRequest ? error.title : description.errorTitle?.(input.diagnostic) ?? error.title,
        status: error.message,
        nextStep: !wait ? error.nextStep : error.nextStep.startsWith('Wait ') ? wait : wait + ' ' + error.nextStep,
        action: description.recover?.(input.diagnostic, error.checkOriginalRequest === true),
        ...(description.more ? { more: description.more } : {}),
      };
    }
  }
}
