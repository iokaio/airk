// SPDX-License-Identifier: Apache-2.0
import { h, type ComponentChildren } from 'preact';
import { presentationComponents } from '../../ui/src/presentation';
import { presentError } from '../../ui/src/errorCatalog';

export const workbenchPresentation = presentationComponents<ComponentChildren>(
  (tag, attributes, ...children) => h(tag, attributes, ...children),
);

export function workbenchReadProblem(cause: unknown, action: string): string {
  const message = cause instanceof Error ? cause.message : '';
  const code = /^([a-z][a-z0-9]*_[a-z0-9_]+)(?:\s|:|$)/.exec(message)?.[1];
  if (message && !code) return message;
  const problem = presentError({ code }, { action, dispatch: 'read' });
  return problem.message + ' ' + problem.nextStep;
}
