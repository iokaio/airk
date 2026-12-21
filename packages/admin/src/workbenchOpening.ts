// SPDX-License-Identifier: Apache-2.0
// What the Workbench asks first when another page opened it. This module has no
// view and no host, so an Admin page can import it in the browser and in VS Code.
import type { Opening } from '../../ui/src/evidence/host';

let waiting: Opening | null = null;
/** Folders and Groups leave their choice here, then go to the Workbench. The address never holds it. */
export function openWorkbenchWith(opening: Opening): void { waiting = opening; }
/** The Workbench takes the choice once. */
export function takeWaitingOpening(): Opening | null {
  const opening = waiting;
  waiting = null;
  return opening;
}
