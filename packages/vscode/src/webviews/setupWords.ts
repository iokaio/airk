// SPDX-License-Identifier: Apache-2.0
// What local setup says about each state. The installer names the action.
import type { Completed, Reviewed, SetupAction, SetupView } from '../setup/view';

export type Words = { title: string; lead: string; pill: string; tone: 'good' | 'wait' | 'quiet' };
const INSTALL: Words = { title: 'Install AIRK on this computer', lead: 'The extension includes both programs. No download is needed.', pill: 'No installation found', tone: 'good' };
const REPAIR: Words = { title: 'Repair AIRK', lead: 'An installed program is missing or changed. Setup puts the original files back.', pill: 'Action needed', tone: 'wait' };
const UPGRADE: Words = { title: 'Update the service and CLI', lead: 'Setup replaces both programs together. Your folders and indexes stay.', pill: 'Update available', tone: 'wait' };
const REUSE: Words = { title: 'Use your existing installation', lead: 'AIRK is already set up on this computer. Keep the service and CLI in place.', pill: 'Compatible', tone: 'good' };
const BY_ACTION: Record<SetupAction, Words> = {
  install: INSTALL, reuse: REUSE, repair: REPAIR, upgrade: UPGRADE,
  replace: { title: 'Replace the installed AIRK', lead: 'The installed release stores its indexes in another format. Setup replaces the programs, and AIRK indexes your folders again.', pill: 'Choice needed', tone: 'wait' },
  resume: { title: 'Resume an interrupted install', lead: 'An earlier setup did not finish. Continue it with this extension.', pill: 'Action needed', tone: 'wait' },
};
/** This package has no installer for this computer, so the page promises none. */
const WITHOUT: Partial<Record<SetupView['offer'], Words>> = {
  install: { title: 'AIRK is not installed', lead: 'This extension cannot set up AIRK here. Help still works.', pill: 'No installation found', tone: 'quiet' },
  repair: { title: 'AIRK is damaged', lead: 'This extension cannot repair AIRK here. Help still works.', pill: 'Action needed', tone: 'wait' },
  upgrade: { title: 'AIRK needs an update', lead: 'This extension cannot update AIRK here. Help still works.', pill: 'Incompatible', tone: 'wait' },
};
/** The one button that approves the reviewed action. After `reuse` it places the same files again. */
export const APPROVE: Record<SetupAction, string> = { install: 'Install', reuse: 'Place files again', repair: 'Repair', upgrade: 'Upgrade', replace: 'Replace', resume: 'Continue setup' };

export function wordsFor(view: SetupView): Words {
  const { step } = view;
  if (step.kind === 'done' && view.offer === 'connected') return { title: 'AIRK is ready', lead: 'The service and CLI are installed and passed their check.', pill: 'Ready', tone: 'good' };
  if (step.kind === 'reviewed') return BY_ACTION[step.review.action];
  if (step.kind === 'working' && step.action !== 'start') return BY_ACTION[step.action];
  const without = WITHOUT[view.offer];
  if (without && view.unavailable !== undefined) return without;
  if (without && view.bundle !== 'present') return { title: without.title, lead: 'Looking for AIRK setup in this extension.', pill: 'Checking', tone: 'quiet' };
  switch (view.offer) {
    case 'standalone': return { title: 'Install AIRK 1.10 separately', lead: view.sentence, pill: 'Incompatible', tone: 'wait' };
    case 'connected': return REUSE;
    case 'install': return INSTALL;
    case 'repair': return REPAIR;
    case 'upgrade': return { ...UPGRADE, lead: 'The extension needs a newer connection protocol. Update both programs together.', pill: 'Incompatible' };
    case 'start': return { title: 'Start the local service', lead: 'Start the service to search approved folders.', pill: 'Stopped', tone: 'wait' };
    case 'update_extension': return { title: 'Update the extension', lead: 'The installed AIRK is newer than this extension. AIRK never replaces a newer service with an older one.', pill: 'Incompatible', tone: 'wait' };
    case 'wait': return { title: 'Checking this computer', lead: 'Looking for an installed service.', pill: 'Checking', tone: 'quiet' };
    case 'none': return { title: 'AIRK setup is not available now', lead: view.sentence, pill: 'Unavailable', tone: 'quiet' };
  }
}
/** Offers for which the installer can say what it would do. */
export const reviews = (offer: SetupView['offer']): boolean => offer === 'install' || offer === 'repair' || offer === 'upgrade';
/** What a finished setup did. The page above it says how AIRK is now. */
export const receiptFor = ({ action, packageVersion, state }: Completed | Reviewed): string =>
  state === 'reviewed' ? `AIRK ${packageVersion} was already installed. Setup changed nothing.` : `Setup finished: AIRK ${packageVersion} ${{ install: 'is installed', reuse: 'is installed', repair: 'is repaired', upgrade: 'replaced the earlier version', replace: 'replaced the earlier version', resume: 'is installed' }[action]}.`;
