// SPDX-License-Identifier: Apache-2.0
import { h, render, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { presentResult } from '../../../ui/src/resultPresenter';
import { AgentActivityHooks, Agents, agentName, agentRecordingClient, type AgentActivityOwner, type AgentConnectionView } from '../../../admin/src/agents';
import { AgentProfiles, type EditorAgentProfiles } from '../../../admin/src/AgentProfiles';
import { ServiceWorkspace } from '../../../admin/src/service';
import { indexStatusView, READINESS_LABEL } from '../../../admin/src/indexStatus';
import { IndexLibrary } from '../../../admin/src/indexLibrary';
import { PageVisible } from '../../../admin/src/pageVisibility';
import { NativeCatalogExport } from '../../../admin/src/WorkbenchExportControls';
import { WorkspaceDefaults, type LiveWorkspace } from '../../../admin/src/workspaceDefaults';
import type { CallResult } from '../../../admin/src/api';
import { parseEnvelope } from '../../../admin/src/envelope';
import { JobsAndLogs } from '../../../admin/src/jobsAndLogs';
import { Usage } from '../../../admin/src/usage';
import { presentationComponents } from '../../../ui/src/presentation';
import { firstUnmet, setupReadiness, type SetupFacts, type SetupRow } from '../../../ui/src/setupReadiness';
import type { AdminUiRequest } from '../adminUiContract';
import { PROJECT_FILES, samePath } from '../airkctl/agents/locations';
import { createManagementPort } from './managementPort';
import { RecordSettings, SavedRunActivity, type RecordPolicyChange } from '../../../admin/src/recordSettings';
import type { AgentCli, AgentSkillInventory, PermissionReview, PermissionUpdate, SettingsDocument, SkillChange } from '../../../contracts-gen/i3';
import { AGENT_CATALOG } from '../../../contracts-gen/i3.agent-catalog';
import { LocalScoring } from '../../../admin/src/localScoring';
import { nativeScoringStatus } from '../scoringPresentation';
import { agentConnectionsNeedCheck, focusedIndexIsPaused } from '../managementStatus';

import type { AgentConnectionWrite, CatalogExportRequest, CopilotRegistration, IndexStatusRequest, LifecycleState, ManagementOverviewChecks, ManagementSetupRequest, ManagementSetupView,
  PublicManagementObservation, ScoringChange, ScoringPanelState } from '../management/pageState';

export { DESTINATIONS } from '../../../ui/src/destinations';

const ui = presentationComponents<JSX.Element>(h);

const technical = (observation: PublicManagementObservation) => ({
  operation: observation.operation,
  observedAt: observation.capturedAt,
  input: observation.input,
  output: observation.output,
});

const diagnostic = (observation: PublicManagementObservation) => ({
  code: observation.nativeError?.code ?? observation.error,
  retryable: observation.retryable ?? undefined,
  retry_after_ms: observation.retryAfterMs,
});

export function renderScoring(root: HTMLElement, state: ScoringPanelState, send: (message: ScoringChange | { type: 'refresh' }) => void) {
  const last = [...state.observations].reverse().find(observation => observation.operation === 'workbench.scoring_status');
  const status = last?.ok ? nativeScoringStatus(last.output) : undefined;
  const change = state.scoringChange;
  const ready = state.ready.trusted && state.ready.nativeEnabled && state.ready.service === 'ready';
  render(<LocalScoring pending={state.busy} refresh={() => send({ type: 'refresh' })}
    applying={state.scoringApplying}
    change={ready ? change => send({ type: 'scoring-setting', ...change }) : undefined}
    observation={last && (status ? { kind: 'ready', status, publicResult: technical(last) }
      : { kind: 'failed', diagnostic: diagnostic(last), publicResult: technical(last) })}
    result={change && {
      label: change.message.setting === 'search' ? 'Sort passage search results' : 'Select screen context',
      confirmed: change.receipt.ok,
      diagnostic: diagnostic(change.receipt),
      publicResult: technical(change.receipt),
      dispatch: change.receipt.nativeError ? 'not-sent' : 'unknown',
    }} />, root);
}



type RecordRequest = { type: 'refresh' | 'recipes' } | ({ type: 'record-settings' } & RecordPolicyChange)
  | { type: 'record-disclosure'; enabled: boolean }
  | { type: 'agent-sessions'; index: string; after?: string }
  | { type: 'run-activity'; index: string; session: string; cursor?: string }
  | { type: 'screen'; screen: 'workspace' };

export function renderRecords(root: HTMLElement, state: SharedState, send: (message: RecordRequest) => void) {
  const row = [...state.observations].reverse().find(observation => observation.operation === 'workbench.records.settings');
  const value = row?.ok ? row.output as Partial<SettingsDocument> | null : undefined;
  const document = value?.section === '' && typeof value.revision === 'string' && Array.isArray(value.entries) ? value as SettingsDocument : undefined;
  const disclosure = [...state.observations].reverse().find(observation => observation.operation === 'workbench.records.settings.disclosure');
  const fullText = disclosure?.ok ? (disclosure.output as { full_text?: unknown })?.full_text : undefined;
  const changed = [...state.observations].reverse().find(observation => observation.operation === 'workbench.records.settings.set'
    || observation.operation === 'workbench.records.settings.disclosure.apply');
  const ready = state.ready.trusted && state.ready.nativeEnabled && state.ready.service === 'ready';
  render(<RecordSettings document={document} pending={state.busy}
    activity={<SavedRunActivity key={JSON.stringify(state.recordActivityScope) ?? ''}
      folders={state.recordActivityScope ? state.workspaceChoices : []} pending={state.busy || state.recordActivityPending === true}
      observations={state.observations}
      scope={state.recordActivityScope}
      chooseFolders={() => send({ type: 'screen', screen: 'workspace' })}
      list={(index, after) => send({ type: 'agent-sessions', index, ...(after ? { after } : {}) })}
      read={(index, session, cursor) => send({ type: 'run-activity', index, session, ...(cursor ? { cursor } : {}) })}
    />}
    diagnostic={row && !document ? diagnostic(row) : undefined}
    publicResult={row && { settings: technical(row), access: disclosure && technical(disclosure) }}
    fullText={typeof fullText === 'boolean' ? fullText : undefined}
    accessUnavailable={disclosure !== undefined && typeof fullText !== 'boolean'}
    refresh={() => send({ type: 'refresh' })} recipes={ready ? () => send({ type: 'recipes' }) : undefined}
    save={ready ? change => send({ type: 'record-settings', ...change }) : undefined}
    disclose={ready ? enabled => send({ type: 'record-disclosure', enabled }) : undefined}
    result={changed && { ok: changed.ok, publicResult: technical(changed) }} />, root);
}

type WorkspaceWire = ScoringPanelState & {
  workspaceChoices: readonly {
    kind: 'index' | 'set'; id: string; name: string; folder?: string; memberNames?: readonly string[]; selected: boolean;
  }[];
  workspaceRevision?: { namespace: string; revision: number };
};

type WorkspaceMessage = { type: 'workspace'; indexIds: string[]; projectIds: string[]; reviewed: NonNullable<WorkspaceWire['workspaceRevision']> };
type SharedState = WorkspaceWire & { screen: string; serviceInstance?: string; workspaceFolders: string[];
  focusedIndex?: string; error?: string; serviceAdmin?: { kind: string };
  setup?: ManagementSetupView<SetupFacts>; overview?: ManagementOverviewChecks;
  indexSetup?: { folder: string; sequence: number };
  lifecycle?: LifecycleState;
  recordActivityScope?: unknown;
  recordActivityPending?: boolean;
  agentCheckPending?: boolean;
  agentConnectionPending?: boolean;
  agentConnectionNotice?: AgentConnectionView['connectionNotice'];
  agentInstallation?: string;
  agentDefaultOffer?: AgentConnectionView['defaultOffer'];
  copilotRegistration?: CopilotRegistration;
  copilotRegistrationPending?: boolean;
};
type AgentRequest = AgentConnectionWrite | { type: 'agent-clients' | 'open-folder' }
  | { type: 'agent-default'; receipt: string }
  | { type: 'agent-skills' | 'agent-level'; agent: AgentCli }
  | { type: 'agent-level-change'; update: PermissionUpdate }
  | { type: 'agent-skill-change'; change: SkillChange }
  | { type: 'agent-hooks'; client: 'claude' | 'codex' | 'copilot'; action: 'status' | 'install' | 'repair' | 'remove' }
  | { type: 'agent-silence'; action: 'list' | 'add' | 'remove'; project?: string }
  | { type: 'agent-sessions'; index: string; after?: string; session?: string; review?: string }
  | { type: 'run-activity'; index: string; session: string; cursor?: string };
type SharedRequest = CatalogExportRequest | AgentRequest | { type: 'service-command' | 'service-reconnect' } | AdminUiRequest | IndexStatusRequest | WorkspaceMessage
  | ManagementSetupRequest
  | { type: 'refresh' | 'open-workbench' | 'open-guides'; }
  | { type: 'screen'; screen: 'indexes' | 'jobs' | 'workspace' | 'service' | 'agents' }
  | { type: 'copilot-status' | 'copilot-manage' | 'copilot-settings' };
type SharedProps = { state: SharedState; send(message: SharedRequest): void };

let sharedPage: { root: HTMLElement; props: SharedProps } | undefined;
const owner = createManagementPort(() => { if (sharedPage) showPage(sharedPage.root, sharedPage.props); });
const libraryParams = new URLSearchParams();
let selectedJob: string | undefined;

function workspaceWindow(state: WorkspaceWire, send: (message: SharedRequest) => void): LiveWorkspace {
  const last = [...state.observations].reverse().find(observation => observation.operation === 'window.scope.apply');
  return {
    choices: state.workspaceChoices,
    reviewed: state.workspaceRevision,
    pending: state.busy,
    apply: (indexIds, projectIds, reviewed) => send({ type: 'workspace', indexIds, projectIds, reviewed }),
    refresh: () => send({ type: 'refresh' }),
    result: last && { ok: last.ok, publicResult: technical(last) },
  };
}

async function indexStatus(id: string, send: SharedProps['send']): Promise<CallResult> {
  const observed = await owner.indexStatus(id, send);
  // Choosing a page again drops the reads under way, so this read ended without a reply.
  if (!observed) return { kind: 'transport', status: null, message: 'AIRK did not return the index status.' };
  if (observed.ok) return { kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', ok: true, operation: 'indexes.status',
    result: { status: 'tool_result', result: observed.output } } };
  const error = observed.nativeError;
  return { kind: 'failed', status: 409, envelope: { schema: 'airk-admin/1', ok: false,
    error: { class: 'refused', code: error?.code ?? 'index_read_unavailable', retryable: error?.retryable ?? false,
      retry_after_ms: error?.retry_after_ms, native: observed.output } } };
}

function agentView(state: SharedState, send: SharedProps['send'], openSettings: (agent: AgentCli) => void): AgentConnectionView {
  const find = (operation: string) => [...state.observations].reverse().find(row => row.operation === operation && row.ok)?.output;
  const checkResult = [...state.observations].reverse().find(row => row.operation === 'workbench.clients');
  const checks = (find('workbench.clients') as { clients?: AgentConnectionView['checks'] } | undefined)?.clients;
  const latestConnectionRead = state.observations.reduce<PublicManagementObservation | undefined>((latest, row) =>
    row.operation === 'agents.list' && (!latest || row.capturedAt >= latest.capturedAt) ? row : latest, undefined);
  const lastSuccessfulRead = state.observations.reduce<PublicManagementObservation | undefined>((latest, row) =>
    row.operation === 'agents.list' && row.ok && (!latest || row.capturedAt >= latest.capturedAt) ? row : latest, undefined);
  const entries = (lastSuccessfulRead?.output as {
    entries?: readonly { agent: string; status: string | null; file?: string; scope?: string }[];
  } | undefined)?.entries;
  const connections = entries?.map(entry => {
    const agent = entry.agent === 'vscode' ? 'copilot' : entry.agent;
    const parts = PROJECT_FILES.find(([id]) => id === agent)?.[1];
    const file = entry.file;
    const folder = typeof file === 'string' && parts && entry.scope === 'project' ? state.workspaceFolders.find(path => {
      const windows = /^(?:[A-Za-z]:|\\\\)/.test(path);
      const separator = windows ? '\\' : '/';
      return samePath(path.replace(/[/\\]+$/, '') + separator + parts.join(separator), file, windows);
    }) : undefined;
    return { agent, status: entry.status, folder };
  });
  const checked = (lastSuccessfulRead?.output as { checked?: unknown } | undefined)?.checked;
  const geminiPath = PROJECT_FILES.find(([agent]) => agent === 'gemini')?.[1].join('/');
  const geminiSettingsObserved = !!geminiPath && Array.isArray(checked) && checked.some(path =>
    typeof path === 'string' && path.replaceAll('\\', '/').endsWith('/' + geminiPath));
  const action = [...state.observations].reverse().find(row =>
    row.operation === 'agents.connect' || row.operation === 'agents.repair' || row.operation === 'agents.remove');
  const needsCheck = state.agentConnectionNotice?.kind === 'unknown' || agentConnectionsNeedCheck(state.observations);
  return {
    folders: state.workspaceFolders,
    ready: state.ready.trusted && state.ready.nativeEnabled && state.ready.service === 'ready',
    checks, connections, geminiSettingsObserved, action, needsCheck,
    unavailableReason: !state.ready.trusted ? 'Trust this workspace before changing agent connections.'
      : !state.ready.nativeEnabled ? 'Enable native execution before changing agent connections.'
      : state.ready.service !== 'ready' ? 'AIRK Service must be ready before changing connections.' : undefined,
    installation: state.agentInstallation,
    connectionNotice: state.agentConnectionNotice,
    defaultOffer: state.agentDefaultOffer,
    saveFolderDefault: receipt => send({ type: 'agent-default', receipt }),
    openProjects: () => send({ type: 'screen', screen: 'workspace' }),
    copilotRegistration: state.copilotRegistration?.state,
    copilotRegistrationPending: state.copilotRegistrationPending || state.lifecycle?.phase === 'pending' && state.lifecycle.action === 'start',
    setupActionAvailable: firstGate(managementSetupRows(state))?.action !== undefined,
    checkResult, checkPending: state.agentCheckPending, pending: state.busy || state.agentCheckPending || state.agentConnectionPending,
    readFailed: latestConnectionRead?.ok === false,
    previousConnections: !!connections?.length && (latestConnectionRead?.ok === false
      || !!action && !!lastSuccessfulRead && lastSuccessfulRead.capturedAt <= action.capturedAt),
    results: state.observations.filter(row => row.operation === 'agents.list' || row.operation === 'workbench.clients').map(technical),
    readConnections: () => send({ type: 'refresh' }),
    openService: () => send({ type: 'screen', screen: 'service' }),
    openSettings,
    openFolder: () => send({ type: 'open-folder' }),
    check: () => send({ type: 'agent-clients' }),
    copilotStatus: () => send({ type: 'copilot-status' }),
    manageCopilot: () => send({ type: 'copilot-manage' }),
    openCopilotSettings: () => send({ type: 'copilot-settings' }),
    connect: (client, project, reviewed) => send({ type: 'agent-connect', client, project, reviewed }),
    repair: reviewed => send({ type: 'agent-repair', reviewed }),
    disconnect: reviewed => send({ type: 'agent-disconnect', reviewed }),
  };
}

function editorProfiles(state: SharedState, send: SharedProps['send']): EditorAgentProfiles {
  return {
    ready: state.ready.trusted && state.ready.nativeEnabled && state.ready.service === 'ready' && !state.busy,
    observations(agent) {
      const records = state.observations.filter(row => (row.operation === 'agents.skills' || row.operation === 'agents.permission')
        && (row.input as { argv?: unknown[] } | null)?.argv?.includes(agent));
      const permission = [...records].reverse().find(row => row.ok && row.operation === 'agents.permission')?.output as PermissionReview | undefined;
      const skills = [...records].reverse().find(row => row.ok && row.operation === 'agents.skills')?.output;
      const inventory = (Array.isArray(skills) ? skills[0] : skills) as AgentSkillInventory | undefined;
      return {
        permission: permission?.policy?.agent === agent ? permission : undefined,
        inventory: inventory?.agent === agent && Array.isArray(inventory.skills) ? inventory : undefined,
        failed: records.at(-1)?.ok === false,
        receipt: records.length ? records.map(technical) : undefined,
      };
    },
    inspect(agent) { send({ type: 'agent-skills', agent }); send({ type: 'agent-level', agent }); },
    changePermission(agent, expected_revision, change) {
      send({ type: 'agent-level-change', update: { agent, expected_revision, change } });
    },
    changeSkill(agent, row, action) {
      send({ type: 'agent-skill-change', change: { agent, skill: row.skill, expected_revision: row.revision, action } });
    },
  };
}

function agentActivity(state: SharedState, send: SharedProps['send']): AgentActivityOwner {
  const latest = [...state.observations].reverse();
  const hooks = latest.find(row => row.operation === 'agents.hooks');
  const args = (hooks?.input as { argv?: string[] } | undefined)?.argv;
  const action = args?.[2], client = args?.[4] && agentRecordingClient(args[4]);
  const silence = latest.find(row => row.operation === 'agents.silence');
  return {
    ready: state.ready.trusted && state.ready.nativeEnabled && state.ready.service === 'ready' && !state.busy,
    folders: state.workspaceFolders,
    hooks: hooks && client
      && (action === 'status' || action === 'install' || action === 'repair' || action === 'remove')
        ? { client, action, ok: hooks.ok, output: hooks.output } : undefined,
    silence: silence && { ok: silence.ok, output: silence.output },
    read: (client, action) => send({ type: 'agent-hooks', client, action }),
    changeFolder: (action, project) => send({ type: 'agent-silence', action, ...(project ? { project } : {}) }),
  };
}

function EditorAgents({ state, send }: SharedProps): JSX.Element {
  const [selectedAgent, setSelectedAgent] = useState<AgentCli>();
  if (selectedAgent) return <>
    <button type="button" class="secondary" onClick={() => setSelectedAgent(undefined)}>Back to Agents</button>
    <AgentProfiles key={selectedAgent} selectedAgent={selectedAgent} editor={editorProfiles(state, send)} />
    <AgentActivityHooks key={`hooks-${selectedAgent}`} selectedAgent={selectedAgent} owner={agentActivity(state, send)} />
  </>;
  return <Agents editor={agentView(state, send, setSelectedAgent)} personal={
    <SavedRunActivity key={JSON.stringify(state.recordActivityScope) ?? ''}
      folders={state.recordActivityScope ? state.workspaceChoices : []} pending={state.busy || state.recordActivityPending === true}
      observations={state.observations} scope={state.recordActivityScope}
      chooseFolders={() => send({ type: 'screen', screen: 'workspace' })}
      list={(index, after) => send({ type: 'agent-sessions', index, ...(after ? { after } : {}) })}
      read={(index, session, cursor) => send({ type: 'run-activity', index, session, ...(cursor ? { cursor } : {}) })}
      remove={(index, session, review) => send({ type: 'agent-sessions', index, session, ...(review ? { review } : {}) })}
    />
  } />;
}

const setupActions = {
  R1: 'install-service', R2: 'start-service', R3: 'trust-workspace', R4: 'enable-native-execution',
  R5: 'add-folder', R6: 'view-progress',
} as const;

function managementSetupRows(state: SharedState) {
  const ready = state.ready;
  const canCheckService = ready.trusted && ready.nativeEnabled;
  const installed = ['ready', 'stopped', 'refused'].includes(ready.service) ? true
    : ready.service === 'not_installed' ? false : undefined;
  return setupReadiness({
    ...(canCheckService && ready.service === 'ready' ? state.setup?.facts : undefined),
    host: 'vscode', installed: canCheckService ? installed : undefined,
    workspaceTrusted: ready.trusted, nativeExecution: ready.nativeEnabled,
    serviceRunning: canCheckService
      ? ready.service === 'ready' ? true : ['stopped', 'refused'].includes(ready.service) ? false : undefined
      : undefined,
  });
}

function startingSetupService(state: SharedState) {
  return state.setup?.starting || state.lifecycle?.action === 'start'
    && (state.lifecycle.phase === 'pending' || state.lifecycle.phase === 'preparing');
}

function setupControl(row: SetupRow, { state, send }: SharedProps, primary = false) {
  if (!row.action) return null;
  const style = primary ? 'wk-primary' : undefined;
  const label = row.id === 'R5' && state.setup?.folderOpen === false ? 'Add a folder' : row.action.label;
  if (row.id === 'R8' && state.ready.service === 'ready') {
    return <button class={style} type="button" onClick={() => send({ type: 'screen', screen: 'workspace' })}>{label}</button>;
  }
  const action = setupActions[row.id as keyof typeof setupActions];
  if (!action) return null;
  if ((row.id === 'R5' || row.id === 'R6') && (state.ready.service !== 'ready' || state.setup?.checking || state.setup?.outdated)) return null;
  const starting = row.id === 'R2' && startingSetupService(state);
  return <button class={style} type="button" disabled={starting} onClick={() => send({ type: 'setup-action', action })}>
    {starting ? 'Starting AIRK Service…' : label}</button>;
}

const firstGate = (rows: SetupRow[]) => rows.find(row => row.state === 'next'
  && (row.id === 'R1' || row.id === 'R2' || row.id === 'R3' || row.id === 'R4'));

function setupGate({ state, send }: SharedProps, rows: SetupRow[]) {
  const row = firstGate(rows);
  const service = state.ready.service;
  if (row && (row.id !== 'R2' || service !== 'refused')) return {
    sentence: row.id === 'R2' && startingSetupService(state) ? 'AIRK Service is starting.' : row.sentence,
    control: setupControl(row, { state, send }),
  };
  if (!state.ready.trusted || !state.ready.nativeEnabled || service === 'ready') return;
  if (service === 'checking' || service === 'not_observed' || service === 'updating') return {
    sentence: service === 'updating' ? 'AIRK Service is being updated. Wait for setup to finish.' : 'Checking AIRK Service…',
    control: null,
  };
  const sentence = service === 'refused' ? 'AIRK Service refused the connection.'
    : service === 'incompatible' ? 'This version of AIRK Service cannot connect to this extension.'
      : 'AIRK could not verify the installed service.';
  return { sentence, control: <button type="button" onClick={() => send({ type: 'screen', screen: 'service' })}>
    Service and recovery</button> };
}

function overviewAgentNote(checks: ManagementOverviewChecks['agents']) {
  if (!checks) return { sentence: 'Check this on the Agents page.', done: false };
  const checkable = checks.filter(check => AGENT_CATALOG.windows.some(agent => agent.id === check.id && agent.sign_in_check));
  const signedIn = checkable.find(check => check.state === 'ready');
  if (signedIn) return { sentence: agentName(signedIn.id) + ' is signed in.', done: true };
  const signedOut = checkable.find(check => check.state === 'not_signed_in');
  if (signedOut) return { sentence: agentName(signedOut.id) + ' is not signed in.', done: false };
  if (checkable.length && checkable.every(check => check.state === 'not_installed')) {
    return { sentence: 'No agent with a sign-in check was found.', done: false };
  }
  return { sentence: 'Sign-in could not be confirmed.', done: false };
}

function Overview({ state, send }: SharedProps) {
  const rows = managementSetupRows(state);
  const next = firstGate(rows) ?? firstUnmet(rows);
  const gate = setupGate({ state, send }, rows);
  const ready = state.ready.trusted && state.ready.nativeEnabled && state.ready.service === 'ready';
  const health = [...state.observations].reverse().find(row => row.operation === 'service.health');
  const unavailable = ready && (health?.ok === false || Boolean(state.error));
  const pending = ready && (state.busy || state.setup?.checking);
  const complete = ready && health?.ok === true && !pending && !unavailable && !next && !state.setup?.outdated;
  const reviewService = gate && (!firstGate(rows) || next?.id === 'R2' && state.ready.service === 'refused');
  const note = (row: SetupRow) => {
    if (row.id === 'R2' && startingSetupService(state)) return 'AIRK Service is starting.';
    if (row.id === 'R8' && state.setup?.projectName && row.state === 'done') return state.setup.projectName;
    if (row.id === 'R5' && state.setup?.folderOpen === false && row.state === 'next') return 'No folder is open.';
    if (!ready && (row.id === 'R5' || row.id === 'R6' || row.id === 'R8')) return 'When AIRK Service is running.';
    if (row.id === 'R7' && ready && row.state !== 'done') {
      if (state.setup?.meaningSearch === 'not_set_up') return 'Not set up.';
      if (state.setup?.meaningSearch === 'not_ready' || state.setup?.facts.textReady === 'building') return 'Not ready yet.';
    }
    if (row.id === 'R10' && ready) {
      if (state.setup?.facts.agentConnected === false) return 'No agent is connected.';
      const name = state.setup?.connectedAgent && agentName(state.setup.connectedAgent);
      if (row.state === 'done' && name) return name === 'Installed agent' ? 'An agent is connected.' : name + ' is connected.';
    }
    if (row.id === 'R12' && ready) {
      switch (state.overview?.scoring) {
        case 'checking': return 'Checking local scoring…';
        case 'verified': return 'Done';
        case 'not_set_up': return 'Not set up.';
        case 'not_verified': return 'Not verified yet.';
      }
    }
    if (row.state === 'not_known' && row.optional) return 'Not checked yet.';
    return row.state === 'done' ? 'Done' : row.sentence;
  };
  const agent = overviewAgentNote(ready ? state.overview?.agents : undefined);
  return <section class="panel" aria-label="Setup checklist">
    <h2>Setup checklist</h2>
    {complete && <p role="status">{state.setup?.projectName
      ? state.setup.projectName + ' is ready to search.' : 'This window is ready to search.'}</p>}
    {pending && <p role="status">{state.busy ? 'Checking AIRK Service…' : 'Checking setup…'}</p>}
    {unavailable && <p role="alert">AIRK could not check the service.</p>}
    {state.setup?.outdated && <p role="status">Setup information may be out of date.</p>}
    {reviewService && gate && <div class="actions"><p role="status">{gate.sentence}</p>{gate.control}</div>}
    <ul class="management-setup-list">
      {rows.map(row => {
        const done = row.id === 'R9' ? agent.done : row.state === 'done'
          || row.id === 'R12' && ready && state.overview?.scoring === 'verified';
        const sentence = row.id === 'R9' ? agent.sentence : note(row);
        return <li key={row.id}>
          <span>{row.label}{row.optional && <span class="muted"> (optional)</span>}</span>
          {done ? <strong class="management-setup-status">{sentence}</strong> : <span class="muted management-setup-status">{sentence}</span>}
          <div class="management-setup-action">
            {row === next && state.ready.service !== 'refused' && setupControl(row, { state, send }, true)}
            {row.id === 'R8' && row.state === 'done' && <button class="secondary" type="button"
              onClick={() => send({ type: 'screen', screen: 'workspace' })}>Choose folders for this window</button>}
            {(row.id === 'R9' || row.id === 'R10' && ready && state.setup?.facts.agentConnected === false) &&
              <button class="secondary" type="button" onClick={() => send({ type: 'screen', screen: 'agents' })}>Agents</button>}
          </div>
        </li>;
      })}
    </ul>
    <div class="actions">
      {complete && <button type="button" onClick={() => send({ type: 'open-workbench' })}>Open Workbench</button>}
      <button type="button" class="secondary" disabled={pending} onClick={() => send({ type: 'refresh' })}>Check again</button>
      {!reviewService && <button type="button" class="secondary"
        onClick={() => send({ type: 'screen', screen: 'service' })}>Service and recovery</button>}
    </div>
  </section>;
}
function EditorIndexes({ state, send, gated }: SharedProps & { gated: boolean }) {
  const open = owner.isOpen();
  const mounted = useRef(false);
  if (open) mounted.current = true;
  const prefill = state.indexSetup;
  return <>
    {mounted.current && <div hidden={!open}>
      <PageVisible.Provider value={open}>
        <NativeCatalogExport.Provider value={capture => owner.catalogExport(capture, send)}>
          <IndexLibrary key={prefill?.sequence ?? 0} params={prefill ? new URLSearchParams({ root: prefill.folder }) : libraryParams}
            seq={prefill?.sequence ?? 0} keepSetupOnReconnect onOpenItem={prefill ? selection => {
              if (!selection) send({ type: 'screen', screen: 'indexes' });
            } : undefined} onActivity={job => {
              selectedJob = job;
              send({ type: 'screen', screen: 'jobs' });
            }}
            workbench={{ open: () => send({ type: 'open-workbench' }) }} onSetupGuide={() => send({ type: 'open-guides' })}
            readIndexStatus={id => indexStatus(id, send)} />
        </NativeCatalogExport.Provider>
      </PageVisible.Provider>
    </div>}
    {!open && (gated ? <section class="panel"><h2>Indexes</h2><p>Your indexes appear here.</p></section>
      : owner.pending() || state.busy ? ui.LoadingState({ message: 'Checking your indexes…' })
        : ui.EmptyState({ title: 'Indexes are unavailable', description: 'Check the local service to read this page.',
          action: { label: 'Check again', run: () => { owner.reset(); send({ type: 'refresh' }); } } }))}
  </>;
}

function showPage(root: HTMLElement, { state, send }: SharedProps) {
  const gate = state.screen !== 'service' && state.screen !== 'overview'
    ? setupGate({ state, send }, managementSetupRows(state)) : undefined;
  const present = (page: JSX.Element) => render(<>
    {gate && <section class="panel" aria-label="Set up AIRK">
      <p role="status">{gate.sentence}</p>{gate.control}
    </section>}
    {page}
  </>, root);
  if (state.screen === 'overview') {
    present(<Overview state={state} send={send} />);
    return;
  }
  if (state.screen === 'agents') {
    present(<EditorAgents state={state} send={send} />);
    return;
  }
  if (state.screen === 'service') {
    if (!owner.isOpen() && owner.pending()) render(ui.LoadingState({ message: 'Checking the service…' }), root);
    else {
      const start = state.lifecycle?.action === 'start' ? state.lifecycle : undefined;
      present(<>
        {start?.phase === 'pending' && ui.LoadingState({ message: 'Starting AIRK Service…' })}
        {start?.phase === 'done' && ui.Outcome({ phase: start.failed ? 'error' : 'accepted',
          title: start.failed ? 'Service could not start' : start.outcome,
          status: start.failed ? start.outcome : '' },
        start.diagnostic ? { filename: 'airk-service-start.json', value: start.diagnostic } : undefined)}
        <ServiceWorkspace editor onLifecycle={() => undefined} stopped={state.ready.service === 'stopped'}
          lifecyclePending={state.lifecycle?.phase === 'pending' || state.lifecycle?.phase === 'preparing'}
          startService={() => send({ type: 'service-command' })}
          reconnect={state.serviceAdmin?.kind === 'reconnect' ? () => {
            owner.bind(undefined, send);
            send({ type: 'service-reconnect' });
          } : undefined} />
      </>);
    }
    return;
  }
  if (state.screen === 'workspace') {
    present(<>
      <div class="panel">
        <p>Open a folder in VS Code. Project scope is reviewed in the new window.</p>
        <div class="actions">
          <button type="button" class="secondary" onClick={() => send({ type: 'open-folder' })}>Open folder</button>
          {!gate && !state.busy && state.workspaceRevision && state.workspaceChoices.length === 0
            && <button type="button" onClick={() => send({ type: 'setup-action', action: 'add-folder' })}>
              {state.workspaceFolders.length ? 'Add this folder' : 'Add a folder'}
            </button>}
        </div>
      </div>
      <WorkspaceDefaults live={workspaceWindow(state, send)} />
    </>);
    return;
  }
  if (state.screen === 'indexes') {
    present(<EditorIndexes state={state} send={send} gated={!!gate} />);
  } else if (owner.isOpen()) {
    present(<JobsAndLogs initialJob={selectedJob} usage={<Usage />} />);
    selectedJob = undefined;
  } else if (gate) {
    present(<section class="panel"><h2>Jobs and logs</h2><p>Recent jobs and logs appear here.</p></section>);
  } else {
    present(owner.pending() || state.busy ? ui.LoadingState({ message: 'Checking recent jobs…' })
      : ui.EmptyState({ title: 'Jobs are unavailable', description: 'Check the local service to read this page.',
        action: { label: 'Check again', run: () => { owner.reset(); send({ type: 'refresh' }); } } }));
  }
}

export function renderManagement(root: HTMLElement, state: SharedState, send: SharedProps['send']) {
  sharedPage = { root, props: { state, send } };
  const ready = state.ready.trusted && state.ready.nativeEnabled && state.ready.service === 'ready';
  if (!ready || state.screen === 'overview') owner.bind(undefined, send);
  else if (state.screen !== 'service' || !state.busy && state.serviceAdmin?.kind !== 'reconnect') {
    owner.bind(state.serviceInstance, send);
  }
  showPage(root, sharedPage.props);
}

export function unmount(root: HTMLElement) {
  sharedPage = undefined;
  selectedJob = undefined;
  render(null, root);
}

type FocusRequest = { type: 'refresh' | 'focus.return' | 'focus.resume' | 'focus.reindex' };

const rec = (value: unknown): Record<string, unknown> | undefined =>
  value !== null && typeof value === 'object' && !Array.isArray(value)
    ? value as Record<string, unknown> : undefined;

function focusedStatusCall(observation: PublicManagementObservation | undefined): CallResult | undefined {
  if (!observation) return undefined;
  if (observation.output !== null) return { kind: 'ok', status: 200, envelope: {
    schema: 'airk-admin/1', ok: true, operation: 'indexes.status',
    result: { status: 'tool_result', result: observation.output },
  } };
  return { kind: 'failed', status: 409, envelope: {
    schema: 'airk-admin/1', ok: false,
    error: { code: observation.nativeError?.code ?? 'index_read_unavailable',
      class: 'refused',
      retryable: observation.nativeError?.retryable ?? observation.retryable ?? false,
      native: observation.output },
  } };
}

function focusedProgressCall(observation: PublicManagementObservation | undefined): CallResult | undefined {
  if (!observation || !rec(observation.output)) return undefined;
  return parseEnvelope(observation.ok ? 200 : 409, JSON.stringify(observation.output));
}

function FocusedIndex({ state, send }: { state: SharedState; send(message: FocusRequest): void }) {
  const [review, setReview] = useState<'focus.resume' | 'focus.reindex'>();
  const trigger = useRef<HTMLButtonElement>();
  const confirm = useRef<HTMLButtonElement>(null);
  const observation = state.observations.at(-1);
  const job = state.screen === 'jobs';
  const statusRead = [...state.observations].reverse().find(row => row.operation === 'airk_status');
  const progressRead = [...state.observations].reverse().find(row => row.operation === 'indexes.progress');
  const change = [...state.observations].reverse().find(row => row.operation === 'jobs.enqueue' || row.operation === 'indexes.pause');
  const unknown = !!change && !change.ok && !change.nativeError;
  useLayoutEffect(() => { if (review) confirm.current?.focus(); }, [review]);
  const close = () => { setReview(undefined); trigger.current?.focus(); };
  const value = observation?.output as { structuredContent?: unknown; result?: { page?: { records?: unknown[] } } } | undefined;
  const statusCall = focusedStatusCall(statusRead);
  const status = !job && statusCall ? indexStatusView(statusCall, focusedProgressCall(progressRead)) : undefined;
  const progressEnvelope = rec(progressRead?.output);
  const progressResult = rec(progressEnvelope?.result);
  const progressObservation = rec(progressResult?.observation);
  const progress = rec(progressObservation?.progress);
  const jobObservation = rec(progressObservation?.job);
  const canResume = focusedIndexIsPaused(state.observations);
  const observedVectorBuild = jobObservation?.kind === 'vectors' && jobObservation.state === 'running';
  const pendingJob = rec(progressResult?.pending_job);
  const pendingVectorBuild = pendingJob?.kind === 'vectors' && pendingJob.state === 'running';
  const vectorBuild = !job && progressRead?.ok === true && (observedVectorBuild || pendingVectorBuild);
  const time = (elapsed: unknown) => {
    const observed = progressObservation?.observed_unix_ms;
    const value = typeof observed === 'number' && typeof elapsed === 'number' && elapsed >= 0 && observed >= elapsed
      ? new Date(observed - elapsed) : undefined;
    return value && Number.isFinite(value.getTime()) ? value.toLocaleString() : 'not yet reported';
  };
  const vectorCounts = rec(progressResult?.vector_counts);
  const done = vectorCounts?.vector_completed_files, total = vectorCounts?.vector_selected_files;
  const hasVectorCounts = observedVectorBuild && typeof done === 'number' && typeof total === 'number'
    && Number.isSafeInteger(done) && Number.isSafeInteger(total)
    && done >= 0 && total > 0 && done <= total;
  const count = job && observation?.ok && Array.isArray(value?.result?.page?.records) ? value.result.page.records.length : undefined;
  return <section class="panel">
    <h2>{state.focusedIndex}</h2>
    {ui.Toolbar({ label: 'Selected index actions', items: [
      <button type="button" disabled={state.busy} onClick={() => send({ type: 'refresh' })}>{job ? 'Check folder logs' : 'Check index'}</button>,
      ...(!job && !state.error ? (canResume ? ['focus.resume', 'focus.reindex'] as const : ['focus.reindex'] as const).map(type =>
        <button key={type} type="button" class="secondary" disabled={state.busy || unknown}
          onClick={event => { trigger.current = event.currentTarget; setReview(type); }}>
          {type === 'focus.resume' ? 'Review resume' : 'Review index update'}
        </button>) : []),
    ] })}
    {review && <section class="panel">
      <h3>{review === 'focus.resume' ? 'Resume indexing' : 'Queue an index update'} for {state.focusedIndex}</h3>
      <p>{review === 'focus.resume' ? 'Allow indexing to continue for this folder.' : 'Check the source folders for changes and queue work to update the index. The original files stay in place.'}</p>
      <div class="actions">
        <button ref={confirm} type="button" disabled={state.busy || unknown || !!state.error
          || review === 'focus.resume' && !canResume} onClick={() => { send({ type: review }); close(); }}>
          {review === 'focus.resume' ? 'Resume indexing' : 'Queue index update'}
        </button>
        <button type="button" class="secondary" onClick={close}>Cancel</button>
      </div>
    </section>}
    {state.busy && ui.LoadingState({ message: job ? 'Checking folder logs…' : 'Checking index status…' })}
    {state.error && <p role="alert">{state.error}</p>}
    {status && <p role="status">{status.reindexRequired ? 'Rebuild required' : READINESS_LABEL[status.readiness]}
      {status.files === null ? '' : ' · ' + status.files.toLocaleString() + ' indexed files'}</p>}
    {status?.reason && <p role="alert">{status.reason}</p>}
    {vectorBuild && <p role="status">{hasVectorCounts ? 'Vectors: ' + done + ' of ' + total + ' files'
      : 'Building vectors · started ' + time(observedVectorBuild ? progress?.elapsed_ms : undefined)
        + ' · last activity ' + time(observedVectorBuild ? progress?.last_advance_age_ms : undefined)}</p>}
    {count !== undefined && <p role="status">{count} recent log entries for this folder.</p>}
    {job && observation?.ok === false && <p role="alert">AIRK could not read folder logs. Check again or return to Workbench.</p>}
    {progressRead?.ok === false && !change && !status?.reason
      && <p role="alert">AIRK could not read indexing progress. Check again or return to Workbench.</p>}
    {change && ui.Outcome(presentResult(change.ok
      ? { phase: change.operation === 'jobs.enqueue' ? 'accepted' : 'success', value: state.focusedIndex }
      : { phase: 'error', diagnostic: diagnostic(change), context: { dispatch: unknown ? 'unknown' : 'not-sent' } }, {
      title: 'Update the selected folder',
      pending: 'Waiting for AIRK…',
      accepted: name => ({ title: 'Index update queued', status: 'Follow the indexing job in Jobs and logs for ' + name + '.' }),
      success: name => ({ title: 'Indexing resumed', status: 'AIRK can index ' + name + ' again.' }),
    }))}
    {observation && ui.TechnicalDetails({ filename: 'airk-selected-folder.json', value: state.observations.map(technical) })}
  </section>;
}

export function renderFocused(root: HTMLElement, state: SharedState, send: (message: FocusRequest) => void) {
  render(<FocusedIndex state={state} send={send} />, root);
}
