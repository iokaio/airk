// SPDX-License-Identifier: Apache-2.0
// What Admin and Help ask of the program that shows them. The browser is the
// default. An editor sets its own host once, before the first render. Moves to
// another page are not here: each page gets `go` from its caller, and `placeAt`
// in address.ts tells what a path names.
import type { SkillClient } from '../../contracts-gen/i3';
import type { Opening } from '../../ui/src/evidence/host';
import type { Shell } from '../../ui/src/evidence/host';
import { pathOf } from './address';
import { call, type CallResult } from './api';
import type { Go } from './navigation';
import { CALLS } from './operations';
import { openWorkbenchWith } from './workbenchOpening';

/** One request with its body of the contract. The answer is the one that the service or the program gives. */
export type SkillCalls = Readonly<Record<'list' | 'preview' | 'apply' | 'compare', (body: object, signal?: AbortSignal) => Promise<CallResult>>>;
export type AgentSetupCalls = Readonly<Record<'status' | 'config' | 'test' | 'preview' | 'apply' | 'startup' | 'startupSet', (body: object, signal?: AbortSignal) => Promise<CallResult>>>;
export type PageHost = {
  /** An editor has no browser sign-in, and its links have no address. */
  kind: 'browser' | 'editor';
  /** Shows the Workbench with this folder or group chosen. */
  openWorkbench(opening: Opening, go: Go): void;
  /** False when nothing was copied. The page then selects the text for the person. */
  copy(text: string): Promise<boolean>;
  openAgentFile?(client: SkillClient, signal: AbortSignal): Promise<'opened' | 'missing' | null>;
  /** The folders that an editor has open. A browser has none. */
  workspaceFolders?(signal: AbortSignal): Promise<readonly string[] | null>;
  /** False when the file was not saved, also when the person cancelled. */
  saveText(name: string, text: string): Promise<boolean>;
  /** The requests for personal skills and Agent setup. */
  skills: SkillCalls;
  agentSetup: AgentSetupCalls;
};

const browser: PageHost = {
  kind: 'browser',
  openWorkbench(opening, go) { openWorkbenchWith(opening); go(pathOf('workbench')); },
  async copy(text) { try { await navigator.clipboard.writeText(text); return true; } catch { return false; } },
  async saveText(name, text) {
    const link = document.createElement('a'), address = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
    link.href = address; link.download = name; link.click();
    setTimeout(() => URL.revokeObjectURL(address), 60_000);
    return true;
  },
  agentSetup: {
    status: (body, signal) => call(CALLS.agentsStatus, body, signal),
    config: (body, signal) => call(CALLS.agentsConfig, body, signal),
    test: (body, signal) => call(CALLS.agentsTest, body, signal, 46_000),
    preview: (body, signal) => call(CALLS.agentsPreview, body, signal),
    apply: (body, signal) => call(CALLS.agentsApply, body, signal),
    startup: (body, signal) => call(CALLS.startup, body, signal),
    startupSet: (body, signal) => call(CALLS.startupSet, body, signal),
  },
  skills: {
    list: (body, signal) => call(CALLS.skillsList, body, signal), preview: (body, signal) => call(CALLS.skillsPreview, body, signal),
    apply: (body, signal) => call(CALLS.skillsApply, body, signal), compare: (body, signal) => call(CALLS.skillsCompare, body, signal),
  },
};

/** The shell for which this computer's commands are quoted. */
export const thisShell = (): Shell => /Windows/i.test(navigator.userAgent) ? 'powershell' : 'posix';

let host = browser;
export const pageHost = (): PageHost => host;
export function setPageHost(next: PageHost): void { host = next; }
