// SPDX-License-Identifier: Apache-2.0
import { h, type ComponentChildren } from 'preact';
import { presentationComponents } from '../../ui/src/presentation';
import { presentError } from '../../ui/src/errorCatalog';
import { failureCause, PLAIN_READS, plainFailure, type ReadFailure } from '../../vscode/src/explorerErrors';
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

/** Why a read failed, in words for a person, and the full text of the failure for Details. */
export function workbenchReadFailure(cause: unknown, action: string): ReadFailure {
  const plain = plainFailure(cause);
  if (plain) return plain;
  const technical = failureCause(cause);
  const message = cause instanceof Error ? cause.message : '';
  // A word on its own, such as busy, is a code too.
  const found = /^(?:([a-z][a-z0-9]*_[a-z0-9_]+)(?:\s|:|$)|[a-z]+$)/.exec(message);
  if (message && !found) return { message, technical };
  const code = found?.[1] ?? found?.[0];
  if (code && Object.hasOwn(PLAIN_READS, code)) return { message: PLAIN_READS[code], technical: technical ?? message };
  const problem = presentError(cause instanceof BrowserReadFailure ? cause.diagnostic : { code }, { action, dispatch: 'read' });
  return { message: problem.message + ' ' + problem.nextStep, technical: technical ?? (message || undefined) };
}
export const workbenchReadProblem = (cause: unknown, action: string): string => workbenchReadFailure(cause, action).message;
