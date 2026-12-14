// SPDX-License-Identifier: Apache-2.0
// What is set up, what is next and what nobody has read yet. Each host supplies facts from its own reads
// and handles the actions; the order and the words are the same everywhere.
import { helperCommand, signInCommand } from './workbench/composeDraft';

export type SetupRowId = 'R1' | 'R2' | 'R3' | 'R4' | 'R5' | 'R6' | 'R7' | 'R8' | 'R9' | 'R10' | 'R11' | 'R12';
export type SetupState = 'done' | 'next' | 'waiting' | 'not_known';
export type SetupAction = { label: string; command?: string };
export type SetupRow = {
  id: SetupRowId; label: string; optional: boolean;
  state: SetupState; sentence: string; action: SetupAction | undefined;
};

/** Leave out a fact that was not read. A fact that is left out is never shown as done. */
export type SetupFacts = {
  host: 'browser' | 'vscode';
  projectId?: string;
  installed?: boolean;
  serviceRunning?: boolean;
  workspaceTrusted?: boolean;
  nativeExecution?: boolean;
  indexCount?: number;
  textReady?: 'ready' | 'building' | 'failed';
  textFilesDone?: number;
  textFilesTotal?: number;
  vectorsReady?: 'ready' | 'building';
  projectHasIndex?: boolean;
  /** VS Code only: the folders that this window may read are chosen. */
  windowScopeReady?: boolean;
  agentReady?: 'ready' | 'not_signed_in' | 'not_installed';
  /** The service's own words about sign-in. The sign-in command comes only from here. */
  agentStatusLabel?: string;
  agentConnected?: boolean;
  helperRunning?: boolean;
  scoringVerified?: boolean;
};

type Step = Pick<SetupRow, 'state' | 'sentence'> & { action?: SetupAction };

export function setupReadiness(facts: SetupFacts): SetupRow[] {
  const browser = facts.host === 'browser';
  const rows: SetupRow[] = [];
  const add = (id: SetupRowId, label: string, step: Step, optional = false) =>
    rows.push({ id, label, optional, state: step.state, sentence: step.sentence, action: step.action });
  const unread = (what: string): Step => ({ state: 'not_known', sentence: 'AIRK has not checked ' + what + ' yet.' });
  const either = (fact: boolean | undefined, what: string, done: string, next: string, action?: SetupAction): Step =>
    fact === undefined ? unread(what) : fact ? { state: 'done', sentence: done } : { state: 'next', sentence: next, action };
  const copy = (command: string): SetupAction => ({ label: 'Copy command', command });

  add('R1', 'AIRK Service is installed', either(facts.installed, 'the installation', 'AIRK Service is installed.',
    'Install AIRK Service to index and search your folders.', { label: 'Install AIRK Service' }));
  add('R2', 'AIRK Service is running', either(facts.serviceRunning, 'the service', 'AIRK Service is running.',
    'Start AIRK Service to search and manage your indexes.', browser ? copy('airk service start') : { label: 'Start AIRK Service' }));
  if (!browser) {
    add('R3', 'This workspace is trusted', either(facts.workspaceTrusted, 'workspace trust', 'This workspace is trusted.',
      'Trust this workspace so that AIRK can work in it.', { label: 'Manage Workspace Trust' }));
    add('R4', 'Native execution is on', either(facts.nativeExecution, 'native execution', 'Native execution is on.',
      'Turn on native execution so that VS Code can use AIRK Service.', { label: 'Enable Native Execution' }));
  }
  const indexed = facts.indexCount;
  add('R5', 'A folder is indexed', either(indexed === undefined ? undefined : indexed > 0, 'your indexes',
    indexed === 1 ? '1 index is registered.' : (indexed ?? 0).toLocaleString('en-US') + ' indexes are registered.',
    browser ? 'Add a folder so that AIRK can index it.' : 'This folder is not indexed.',
    { label: browser ? 'Add a folder' : 'Add this folder' }));
  add('R6', 'Text search is ready', textStep(facts, unread));
  add('R7', 'Meaning-based search is ready', facts.vectorsReady === undefined ? unread('meaning-based search')
    : facts.vectorsReady === 'ready' ? { state: 'done', sentence: 'Meaning-based search is ready.' }
      : { state: 'waiting', sentence: 'Meaning-based search improves when vector building finishes.' }, true);
  add('R8', 'The folder belongs to a project that Workbench and agents can search', projectStep(facts, unread));
  add('R9', 'An agent is installed and signed in', agentStep(facts, unread, copy), true);
  add('R10', 'Your agent can reach AIRK', either(facts.agentConnected, 'your agent’s connection', 'Your agent can reach AIRK.',
    'Connect your agent so that it can search your projects.', { label: 'Connect an agent' }), true);
  if (browser) {
    add('R11', 'Browser chat helper is running', either(facts.helperRunning, 'the Workbench helper', 'The Workbench helper is running.',
      'Agent chat in the browser needs the Workbench helper. Run this in a terminal and keep it open.',
      facts.projectId ? copy(helperCommand(facts.projectId)) : undefined), true);
  }
  add('R12', 'Local scoring model is verified', either(facts.scoringVerified, 'the local scoring model', 'The local scoring model is verified.',
    'Search shows results in their ordinary order until the local scoring model is verified.'), true);
  return rows;
}

type Unread = (what: string) => Step;

function textStep(facts: SetupFacts, unread: Unread): Step {
  const progress = { label: 'View progress' };
  if (facts.textReady === undefined) return unread('text search');
  if (facts.textReady === 'ready') return { state: 'done', sentence: 'Text search is ready.' };
  if (facts.textReady === 'failed') {
    return { state: 'next', sentence: 'Indexing stopped before text search was ready. Open the job to see why.', action: progress };
  }
  const { textFilesDone: done, textFilesTotal: total } = facts;
  return { state: 'waiting', action: progress, sentence: done !== undefined && total !== undefined
    ? 'Reading files ' + done.toLocaleString('en-US') + ' of ' + total.toLocaleString('en-US') + '.' : 'AIRK is reading your files.' };
}

function projectStep(facts: SetupFacts, unread: Unread): Step {
  // A folder has to be indexed before it can join a project, so there is nothing to press here yet.
  if (facts.indexCount === 0) return { state: 'waiting', sentence: 'This follows when a folder is indexed.' };
  if (facts.projectHasIndex === undefined) return unread('your projects');
  if (!facts.projectHasIndex) {
    return facts.host === 'browser'
      ? { state: 'next', sentence: 'Add the folder to a project so that Workbench and agents can search it.', action: { label: 'Make this folder searchable' } }
      : { state: 'next', sentence: 'No project covers this folder.', action: { label: 'Choose folders for this window' } };
  }
  if (facts.host === 'vscode' && facts.windowScopeReady === undefined) return unread('the folders this window can search');
  if (facts.windowScopeReady === false) {
    return { state: 'next', sentence: facts.host === 'browser' ? 'Choose the folders that this window may search.'
      : 'This folder is indexed. Choose it for this window to search it.', action: { label: 'Choose folders for this window' } };
  }
  return { state: 'done', sentence: 'Workbench and agents can search this folder.' };
}

function agentStep(facts: SetupFacts, unread: Unread, copy: (command: string) => SetupAction): Step {
  switch (facts.agentReady) {
    case undefined: return unread('your agents');
    case 'ready': return { state: 'done', sentence: 'An agent is installed and signed in.' };
    case 'not_installed': return { state: 'next', sentence: 'Install an agent to chat about your project. Search works without one.' };
    case 'not_signed_in': {
      const command = signInCommand(facts.agentStatusLabel);
      return { state: 'next', sentence: command ? 'Sign in to your agent. Run this in a terminal.' : 'Sign in to your agent in its own app.',
        action: command ? copy(command) : undefined };
    }
  }
}

/** The first step that still needs something. Optional steps count only when a caller names them, in the caller's order. */
export function firstUnmet(rows: readonly SetupRow[], ids?: readonly SetupRowId[]): SetupRow | undefined {
  const unmet = (row: SetupRow | undefined) => row !== undefined && row.state !== 'done';
  return ids ? ids.map(id => rows.find(row => row.id === id)).find(unmet) : rows.find(row => !row.optional && unmet(row));
}
