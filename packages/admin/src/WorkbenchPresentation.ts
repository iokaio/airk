// SPDX-License-Identifier: Apache-2.0
import { h, type ComponentChildren } from 'preact';
import { presentationComponents } from '../../ui/src/presentation';
import { presentError } from '../../ui/src/errorCatalog';
import { BrowserReadFailure } from './projectSpace';

export const workbenchPresentation = presentationComponents<ComponentChildren>(
  (tag, attributes, ...children) => h(tag, attributes, ...children),
);

/** Copies a command that stands above its row of buttons. If the browser refuses, the command is selected, ready for the keyboard. */
export async function copyCommand(text: string, event: Event): Promise<string> {
  const command = (event.currentTarget as HTMLElement).closest('.row-actions')?.previousElementSibling;
  try {
    await navigator.clipboard.writeText(text);
    return 'Copied.';
  } catch {
    if (command) window.getSelection()?.selectAllChildren(command);
    return 'Could not copy. The command is selected, so press your copy key.';
  }
}

export function workbenchReadProblem(cause: unknown, action: string): string {
  const message = cause instanceof Error ? cause.message : '';
  const code = /^([a-z][a-z0-9]*_[a-z0-9_]+)(?:\s|:|$)/.exec(message)?.[1];
  if (message && !code) return message;
  const problem = presentError(cause instanceof BrowserReadFailure ? cause.diagnostic : { code }, { action, dispatch: 'read' });
  return problem.message + ' ' + problem.nextStep;
}
