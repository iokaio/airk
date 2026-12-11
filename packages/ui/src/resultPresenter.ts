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
};
export type OutcomeView = OutcomeSummary & { phase: 'empty' | 'loading' | 'success' | 'error' };
export type OutcomeInput<T> =
  | { phase: 'empty' | 'loading' }
  | { phase: 'success'; value: T }
  | { phase: 'error'; diagnostic: NativeDiagnostic; context?: ErrorContext };
export type OutcomeDescription<T> = {
  title: string;
  pending: string;
  empty?: string;
  success(value: T): OutcomeSummary;
  recover?(diagnostic: NativeDiagnostic, checkOriginalRequest: boolean): OutcomeAction | undefined;
};

export function presentResult<T>(input: OutcomeInput<T>, description: OutcomeDescription<T>): OutcomeView {
  switch (input.phase) {
    case 'empty':
      return { phase: 'empty', title: description.title, status: description.empty ?? '' };
    case 'loading':
      return { phase: 'loading', title: description.title, status: description.pending };
    case 'success':
      return { phase: 'success', ...description.success(input.value) };
    case 'error': {
      const error = presentError(input.diagnostic, input.context);
      return {
        phase: 'error',
        title: error.title,
        status: error.message,
        nextStep: error.retryAfterSeconds === undefined ? error.nextStep
          : `Wait at least ${error.retryAfterSeconds} ${error.retryAfterSeconds === 1 ? 'second' : 'seconds'} before you try again. ${error.nextStep}`,
        action: description.recover?.(input.diagnostic, error.checkOriginalRequest === true),
      };
    }
  }
}
