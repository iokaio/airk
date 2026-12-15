// SPDX-License-Identifier: Apache-2.0
// Agents: how a coding agent reaches this service's MCP endpoint (U110). The
// page explains connecting an agent and choosing its scope (per call or from
// stored workspace defaults), reads the
// live endpoint (agents.endpoint, M15a), and shows manual snippets in the exact
// shape `airk agents connect` writes: the endpoint URL and the response-mode
// header only. The endpoint is plain HTTP on 127.0.0.1 (local trust plan C) and
// needs no token, so no certificate, credential, connection id or header helper
// appears here. Every read keeps its complete native result in a collapsed JSON
// block.
import { Fragment, h, type ComponentChildren, type JSX } from 'preact';
import { presentationComponents } from '../../ui/src/presentation';
import { presentError } from '../../ui/src/errorCatalog';
import { presentResult, type OutcomeSummary } from '../../ui/src/resultPresenter';
import { agentConnectHookOutcome, agentConnectRefusalGuidance, agentConnectReview } from '../../vscode/src/managementStatus';
import type { AgentConnectionClient, AgentConnectionNotice, AgentConnectionReviewScope, PublicManagementObservation } from '../../vscode/src/management/pageState';
import { useEffect, useRef, useState } from 'preact/hooks';
import { body, OPS } from './operations';
import type { AgentCatalogRow, AgentCli, AgentManualEntry, SearchSkipReason, WorkbenchClientInstallation } from '../../contracts-gen/i3';
import { AGENT_CATALOG } from '../../contracts-gen/i3.agent-catalog';
import { CLIENT_INVENTORY_OPERATION, observeBrowserClientInventory } from './api';
import { browserPath } from './browserRoutes';
import { folderLabels, readableFolderPath } from './folderPicker';
import { Panel, Text, type CallState, useCall, useNamedCall } from './render';

// ---------------------------------------------------------------------------
// Small readers over untyped native JSON.

type Obj = Record<string, unknown>;

function obj(value: unknown): Obj | undefined {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Obj) : undefined;
}

function str(value: unknown): string | undefined {
  return typeof value === 'string' ? value : undefined;
}

function okResult(state: CallState): Obj | undefined {
  return state.phase === 'done' && state.result.kind === 'ok' ? obj(state.result.envelope.result) : undefined;
}

function problemOf(state: CallState): string | null {
  if (state.phase !== 'done' || state.result.kind === 'ok' && okResult(state)?.status !== 'agent_refused') return null;
  const error = state.result.kind === 'failed' ? state.result.envelope.error : undefined;
  return presentError({ code: error?.code, class: error?.class }, { action: 'checking the agent connection', dispatch: 'read' }).message;
}

function Problem({ state }: { state: CallState }): JSX.Element | null {
  const problem = problemOf(state);
  return problem ? <p class="au-problem" role="alert">{problem}</p> : null;
}

function Complete({ state }: { state: CallState; label?: string }): JSX.Element | null {
  return state.phase === 'done' ? ui.TechnicalDetails({ filename: 'airk-agent-result.json', value: state }) : null;
}

export function CopyButton(props: { text: string; label?: string }): JSX.Element {
  const [message, setMessage] = useState(''), [pending, setPending] = useState(false);
  const current = useRef(props.text); current.current = props.text;
  useEffect(() => { setMessage(''); setPending(false); }, [props.text]);
  const copy = async (): Promise<void> => {
    const text = props.text;
    setMessage(''); setPending(true);
    try {
      if (!navigator.clipboard?.writeText) throw new Error('Clipboard access is unavailable.');
      await navigator.clipboard.writeText(text);
      if (current.current === text) setMessage('Copied');
    } catch {
      if (current.current === text) setMessage('Copy failed. Check clipboard access and try again.');
    } finally { if (current.current === text) setPending(false); }
  };
  return <span class="au-copy"><button type="button" class="small" disabled={pending} onClick={() => void copy()}>
    {pending ? 'Copying...' : message === 'Copied' ? 'Copied' : (props.label ?? 'Copy')}
  </button>{message && message !== 'Copied' ? <span role="alert"> {message}</span> : null}</span>;
}

/** A multi-line snippet with a caption and Copy. */
function Snippet(props: { caption: ComponentChildren; text: string }): JSX.Element {
  return (
    <figure class="au-snippet">
      <figcaption>
        <span>{props.caption}</span>
        <CopyButton text={props.text} label="Copy configuration" />
      </figcaption>
      {ui.TechnicalDetails({ filename: 'airk-agent-configuration.json', value: { configuration: props.text } })}
    </figure>
  );
}

function Facts(props: { rows: [string, ComponentChildren][] }): JSX.Element {
  return (
    <dl class="summary">
      {props.rows.map(([label, value]) => (
        <Fragment key={label}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </Fragment>
      ))}
    </dl>
  );
}

function Badge(props: { tone: 'ok' | 'warn' | 'bad' | 'neutral'; children: ComponentChildren }): JSX.Element {
  return <span class={`au-badge au-${props.tone}`}>{props.children}</span>;
}

// ---------------------------------------------------------------------------
// Native manual entries preserve Rust's escaping and exact bytes.
const ui = presentationComponents<JSX.Element>(h);
const MODE_HEADER = 'X-AIRK-Response-Mode';

function isManualEntry(entry: unknown): entry is AgentManualEntry {
  const value = obj(entry);
  return !!value && typeof value.client === 'string' && agentCatalog.some(agent => agent.connect_client === value.client)
    && ['project', 'user'].includes(String(value.scope)) && ['json', 'toml'].includes(String(value.format))
    && typeof value.file === 'string' && typeof value.text === 'string';
}

export function manualEntriesOf(state: CallState): AgentManualEntry[] {
  const manual = okResult(state)?.manual;
  return Array.isArray(manual) ? manual.filter(isManualEntry) : [];
}

// ---------------------------------------------------------------------------
// (1) Connect an agent.

function ConnectCard(): JSX.Element {
  return <Panel title="How to connect an agent">
    <p>In VS Code, open AIRK Management and choose Agents. Select your client and the workspace folder it should read, then review the connection.</p>
    <p>Open Projects to review which folders AIRK can search.</p>
  </Panel>;
}

// (2) Endpoint.

const STATE_TEXT: Record<string, [string, 'ok' | 'warn' | 'bad']> = {
  ready: ['Ready: agents can connect now.', 'ok'],
  recovering: ['Recovering: the service is restoring its state; connections may be refused briefly.', 'warn'],
  stopping: ['Stopping: the service is shutting down; connections will fail until it starts again.', 'bad'],
};

type Endpoint = { url: string; state?: string; generation?: unknown };

function endpointOf(state: CallState): Endpoint | undefined {
  const result = okResult(state);
  if (str(result?.status) !== 'agent_endpoint') return undefined;
  const endpoint = obj(result?.endpoint);
  const url = str(endpoint?.url);
  if (endpoint === undefined || url === undefined) return undefined;
  const out: Endpoint = { url, generation: endpoint.generation };
  const s = str(endpoint.state);
  if (s !== undefined) out.state = s;
  return out;
}

function EndpointCard(props: { endpoint: CallState; onReload: () => void; showAddress: boolean }): JSX.Element {
  const e = endpointOf(props.endpoint);
  const stateText = e?.state !== undefined ? STATE_TEXT[e.state] : undefined;
  return (
    <Panel title="Local agent connection">
      {e !== undefined ? (
        <>
          <p>
            {stateText !== undefined ? (
              <>
                <Badge tone={stateText[1]}>{stateText[0]}</Badge>
              </>
            ) : (
              'Connection status unavailable.'
            )}
          </p>

          {props.showAddress && <div class="au-url"><code>{e.url}</code><CopyButton text={e.url} label="Copy endpoint" /></div>}
        </>
      ) : props.endpoint.phase !== 'done' ? (
        <p class="muted">Reading the endpoint…</p>
      ) : problemOf(props.endpoint) === null ? (
        <p class="error">AIRK could not read a connection address from the service.</p>
      ) : null}
      <Problem state={props.endpoint} />
      <div class="row">
        <button type="button" class="secondary" onClick={props.onReload}>
          Refresh
        </button>
      </div>
      <details class="au-complete">
        <summary>Details</summary>
        <Facts
          rows={[
            ['Transport', 'Streamable HTTP over plain HTTP (IPv4 loopback only, no certificate)'],
          ]}
        />
        <Complete state={props.endpoint} label="Complete endpoint result (JSON)" />
      </details>
    </Panel>
  );
}

// ---------------------------------------------------------------------------
// (3) Manual configuration.

type Client = AgentManualEntry['client'] | 'other';

const CLIENTS: { id: Client; label: string }[] = [
  ...AGENT_CATALOG.windows.flatMap(agent => agent.connect_client
    ? [{ id: agent.connect_client, label: agent.connect_client === 'vscode' ? 'VS Code / GitHub Copilot Chat' : agent.display_name }]
    : []),
  { id: 'other', label: 'Other MCP clients' },
];

export function ManualCard(props: { entries: readonly AgentManualEntry[]; url: string | undefined }): JSX.Element {
  const [client, setClient] = useState<Client>('claude');
  const url = props.url;
  const manual = props.entries.find(entry => entry.client === client);
  const snippet = manual ? <Snippet caption={manual.file} text={manual.text} /> : <p role="status">The service has not reported a manual entry for this agent. Refresh the endpoint, or run <code>airk agents manual --client {client} --project-folder &lt;folder&gt;</code>.</p>;
  let panel: JSX.Element;
  switch (client) {
    case 'claude':
      panel = (
        <>
          <p>
            Add this to <code>.mcp.json</code> in your project folder (or merge the <code>airk</code> entry into an
            existing <code>mcpServers</code>).
          </p>
          {snippet}
        </>
      );
      break;
    case 'codex':
      panel = (
        <>
          <p>
            Add this to <code>~/.codex/config.toml</code> (or the project's <code>.codex/config.toml</code>).
          </p>
          {snippet}
        </>
      );
      break;
    case 'vscode':
      panel = (
        <>
          <p>
            Add this to <code>.vscode/mcp.json</code> (or your user <code>mcp.json</code>).
          </p>
          {snippet}
        </>
      );
      break;
    case 'other':
      panel = (
        <>
          <p>Give the client these settings:</p>
          <Facts
            rows={[
              ['Transport', 'Streamable HTTP (plain HTTP on 127.0.0.1). Stdio and SSE are not offered.'],
              [
                'Header',
                <>
                  Optionally <code>{MODE_HEADER}: terse</code>. No authorization header is needed.
                </>,
              ],
              ['Certificate', 'None: the endpoint is plain HTTP on the loopback address, so there is nothing to trust.'],
            ]}
          />
        </>
      );
      break;
  }

  return (
    <Panel title="Set up manually">
      <p>
        The service supplies these complete entries for the current endpoint. Merge the AIRK entry into any existing file, preserving other settings, so{' '}
        <code>airk agents list</code> recognizes them by their URL.
      </p>
      {url && <div class="au-url"><code><Text value={url} /></code><CopyButton text={url} label="Copy URL" /></div>}
      <p class="muted">Connections use the local address without a token. Check this address after a service restart because the port can change.</p>
      <div class="au-tabs" role="tablist" aria-label="Agent">
        {CLIENTS.map((c) => (
          <button
            type="button"
            role="tab"
            id={`au-tab-${c.id}`}
            aria-selected={client === c.id}
            aria-controls="au-tabpanel"
            class={client === c.id ? 'au-tab current' : 'au-tab'}
            onClick={() => setClient(c.id)}
          >
            {c.label}
          </button>
        ))}
      </div>
      <div class="au-tabpanel" role="tabpanel" id="au-tabpanel" aria-labelledby={`au-tab-${client}`}>
        {panel}
        <h4>Check it</h4>
        <p class="muted">
          Reload the agent connection, then ask the agent which folders AIRK can search.
        </p>
      </div>
    </Panel>
  );
}

// ---------------------------------------------------------------------------

const agentCatalog: readonly AgentCatalogRow[] = AGENT_CATALOG.windows;
const agentDefinition = (id: string) => agentCatalog.find(agent => agent.id === id || agent.aliases.includes(id));
export const agentName = (id: string): string => agentDefinition(id)?.display_name ?? 'Installed agent';
const geminiWorkbenchReason = agentDefinition('gemini')?.workbench_unavailable_reason;

function publicInstalledAgentReport(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(publicInstalledAgentReport);
  const record = obj(value);
  return record ? Object.fromEntries(Object.entries(record).filter(([key]) => key !== 'searched')
    .map(([key, child]) => [key, publicInstalledAgentReport(child)])) : value;
}

const inventorySkipReasons: Record<SearchSkipReason, string> = {
  invalid_folder: 'The folder could not be checked.',
  current_directory: 'AIRK does not search the current folder.',
  non_local_folder: 'AIRK searches local folders only.',
  folder_limit: 'The search reached its folder limit.',
  lookup_timed_out: 'The file search took too long.',
  saved_user_path_unavailable: 'AIRK could not read the saved user PATH.',
  shell_unsupported: 'AIRK could not use this login shell to find folders.',
  shell_not_trusted: 'AIRK could not verify the login shell.',
  shell_terminal_present: 'AIRK skipped the login shell because it needs a terminal.',
  shell_timed_out: 'The login shell took too long to answer.',
  shell_failed: 'The login shell could not report its search folders.',
  shell_output_not_usable: 'AIRK could not read the folders the login shell returned.',
};

function FoldersSearched({ search }: { search: Obj }): JSX.Element {
  const folders = Array.isArray(search.folders) ? search.folders.filter(folder => typeof folder === 'string') : [];
  const skips = Array.isArray(search.skipped) ? search.skipped.map(obj) : [];
  return <details>
    <summary>Folders searched</summary>
    {folders.length > 0 ? <ul>{folders.map(folder => <li key={folder}>{folder}</li>)}</ul>
      : <p>No searched folders were reported.</p>}
    {skips.length > 0 && <ul>{skips.map((skip, index) => {
      const reason = str(skip?.reason);
      const detail = reason && Object.hasOwn(inventorySkipReasons, reason)
        ? inventorySkipReasons[reason as SearchSkipReason] : 'AIRK skipped part of the search.';
      const folder = str(skip?.folder);
      return <li key={index}>{folder && <div>{folder}</div>}{detail}</li>;
    })}</ul>}
  </details>;
}

function BrowserAgentDiscovery({ manual }: { manual: readonly AgentManualEntry[] }): JSX.Element {
  const [state, run] = useNamedCall<typeof CLIENT_INVENTORY_OPERATION>(observeBrowserClientInventory);
  const [selected, setSelected] = useState<string>();
  const installed = installationsOf(state);
  const result = state.phase === 'done' ? state.result : undefined;
  const search = result?.kind === 'ok' ? obj(obj(result.envelope.result)?.searched) : undefined;
  const locations = new Map(installed?.map(row => [row.adapter_id, row.executable]));
  const absent = agentCatalog.filter(agent => agent.detect_installed && agent.id !== 'gemini' && !locations.has(agent.id));
  const clients = installed ? [...locations.keys(), ...absent.map(agent => agent.id)] : [];
  const problem = !installed && result
    ? presentError({ code: result.kind === 'failed' ? result.envelope.error.code : undefined },
      { action: 'finding installed agents', dispatch: 'read' }).message
    : undefined;
  const agent = selected ? agentDefinition(selected) : undefined;
  if (selected && locations.has(selected)) {
    const connectionCommand = agent?.connect_client ? 'airk agents connect --client ' + agent.connect_client : undefined;
    const manualEntry = agent?.connect_client ? manual.find(entry => entry.client === agent.connect_client) : undefined;
    const hook = agentRecordingClient(selected);
    const commands = [
      agent?.manage_skills && { title: 'Skills', command: 'airk agents skills list --agent ' + agent.id,
        guidance: 'Read this agent’s installed AIRK skills.' },
      agent?.manage_permissions && { title: 'Policy', command: 'airk settings permission ' + agent.id + ' show',
        guidance: 'Review the current policy. Use VS Code to change it.' },
      hook && { title: 'Activity recording', command: 'airk agents hooks status --client ' + hook,
        guidance: 'Review recording hooks in a terminal or manage them in VS Code.' },
    ];
    return <Panel title={agentName(selected) + ' details'}>
      <button type="button" class="secondary" onClick={() => setSelected(undefined)}>Back to Agents</button>
      <Facts rows={[[ 'Location', locations.get(selected) ]]} />
      {agent?.workbench_unavailable_reason && <p>{agent.workbench_unavailable_reason}</p>}
      {connectionCommand && <>
        <p>Run this command from the project folder to connect the agent. You can also connect it in VS Code Management.</p>
        <div class="row"><code>{connectionCommand}</code><CopyButton text={connectionCommand} label="Copy command" /></div>
        {manualEntry ? <Snippet caption={manualEntry.file} text={manualEntry.text} />
          : <p role="status">Check the local endpoint to get this agent’s manual configuration.</p>}
      </>}
      {commands.map(section => section && <section key={section.title} aria-label={section.title}>
        <h3>{section.title}</h3><p>{section.guidance}</p>
        <div class="row"><code>{section.command}</code><CopyButton text={section.command} label="Copy command" /></div>
      </section>)}
    </Panel>;
  }
  return <Panel title="Installed agents">
    <div aria-label="Agent discovery">
      <button type="button" class="secondary" disabled={state.phase === 'pending'}
        onClick={() => void run(CLIENT_INVENTORY_OPERATION, {})}>Find installed agents</button>
      {state.phase === 'pending' && ui.LoadingState({ message: 'Checking installed agents…' })}
      {problem && <div role="alert" class="au-problem">
        <p>{problem}</p>
        <a href={browserPath({ space: 'service', area: 'manage', view: 'service' })}>Service and recovery</a>
      </div>}
      {installed && <p role="status">{installed.length === 0 ? 'No supported agents found.'
        : installed.length === 1 ? '1 installed agent found.' : installed.length + ' installed agents found.'}</p>}
    </div>
    {clients.length > 0 && ui.CompactTable({ label: 'Detected agents', rows: clients, key: id => id, columns: [
      { label: 'Client', cell: (id: string) => <>
        {id !== 'gemini' && locations.has(id) ? <button type="button" class="link" aria-label={'Details for ' + agentName(id)}
          onClick={() => setSelected(id)}>{agentName(id)}</button> : agentName(id)}
        {id === 'gemini' && <div class="muted">{geminiWorkbenchReason}</div>}
      </> },
      { label: 'Location', cell: (id: string) => locations.get(id) ?? 'Not found' },
    ] })}
    {search && <FoldersSearched search={search} />}
    {result && ui.TechnicalDetails({ filename: 'airk-installed-agents.json', value: publicInstalledAgentReport(result),
      description: 'Searched folders are left out because they can include directories from your PATH.' })}
  </Panel>;
}

function installationsOf(state: CallState<string>): WorkbenchClientInstallation[] | undefined {
  if (state.phase !== 'done' || state.result.kind !== 'ok'
      || state.result.envelope.operation !== CLIENT_INVENTORY_OPERATION) return undefined;
  const clients: unknown = obj(state.result.envelope.result)?.clients;
  if (!Array.isArray(clients) || !clients.every(candidate => {
    const row = obj(candidate);
    return typeof row?.adapter_id === 'string' && typeof row.executable === 'string';
  })) return undefined;
  return clients;
}

export type AgentConnectionView = {
  folders: readonly string[];
  ready: boolean;
  installed?: readonly WorkbenchClientInstallation[];
  checks?: readonly {
    adapter_id: string;
    executable?: string | null;
    available: boolean;
    status_label?: string | null;
  }[];
  connections?: readonly { agent: string; status: string | null; folder?: string }[];
  unavailableReason?: string;
  defaultOffer?: { receipt: string; state: 'available' | 'saving' | 'saved' | 'changed' | 'unconfirmed' };
  saveFolderDefault(receipt: string): void;
  openProjects(): void;
  geminiSettingsObserved?: boolean;
  results?: readonly unknown[];
  action?: PublicManagementObservation & { id?: string };
  readFailed?: boolean;
  previousConnections?: boolean;
  needsCheck?: boolean;
  pending?: boolean;
  checkPending?: boolean;
  installation?: string;
  connectionNotice?: AgentConnectionNotice;
  checkResult?: PublicManagementObservation;
  copilotRegistration?: string;
  copilotRegistrationPending?: boolean;
  setupActionAvailable?: boolean;
  readConnections(): void;
  openService(): void;
  openSettings(agent: AgentCli): void;
  openFolder(): void;
  check(): void;
  copilotStatus(): void;
  manageCopilot(): void;
  openCopilotSettings(): void;
  connect(client: AgentConnectionClient, folder: string, reviewed: AgentConnectionReviewScope): void;
  repair(reviewed: AgentConnectionReviewScope): void;
  disconnect(reviewed: AgentConnectionReviewScope): void;
};

function WorkspaceFolderSelect({ folders, selected, onSelect }: {
  folders: readonly string[]; selected: string; onSelect(path: string): void;
}): JSX.Element {
  const paths = folderLabels(folders);
  return <div class="agent-workspace-folder">
    <label class="field">Workspace folder <select value={selected} title={selected} onChange={event => onSelect(event.currentTarget.value)}>
      {[...paths].map(([path, label]) => <option key={path} value={path} title={path}>{label}</option>)}
    </select></label>
    {paths.has(selected) && <details><summary>Show folder path</summary><p>{selected}</p></details>}
  </div>;
}

function RecoveryCopy({ value }: { value: unknown }): JSX.Element | null {
  const recovery = obj(value), message = str(recovery?.message), path = str(recovery?.path);
  return message && path ? <div>
    <p>{message}</p>
    <CopyButton label="Copy recovery path" text={path} />
  </div> : null;
}

function ConnectionOutcome({ editor, observation }: {
  editor: AgentConnectionView; observation: PublicManagementObservation & { id?: string };
}): JSX.Element {
  const output = obj(observation.output);
  const connect = observation.operation === 'agents.connect';
  const repair = observation.operation === 'agents.repair';
  const action = connect ? 'adding the connection' : repair ? 'repairing connections' : 'disconnecting agents';
  const changedLabel = repair ? 'Repaired' : 'Removed';
  const manualChange = repair ? 'Update the AIRK entry manually in this configuration.' : 'Remove the AIRK entry manually from this configuration.';
  const reviewed = obj(output?.reviewedList);
  const entries = Array.isArray(reviewed?.entries) ? reviewed.entries.map(obj) : [];
  const result = obj(output?.result) ?? output;
  const recovery = observation.ok ? obj(result?.recovery) : undefined;
  const connectRefusal = connect && !observation.ok ? obj(observation.nativeError?.native) : undefined;
  const connectRecoveryRefused = connectRefusal?.reason === 'recovery_copy_unavailable';
  const manualRequired = connectRecoveryRefused || connectRefusal?.reason === 'automatic_policy';
  const manual = manualRequired && isManualEntry(connectRefusal?.manual) ? connectRefusal.manual : undefined;
  const changes = Array.isArray(result?.actions) ? result.actions.map(obj) : [];
  const blocked = Array.isArray(result?.blockers) ? result.blockers.map(obj) : [];
  const rows = changes.map(row => {
    const found = entries.find(entry => entry?.file === row?.file && entry?.serverKey === row?.serverKey);
    const error = str(row?.error);
    const recoveryRefused = error !== undefined && row?.changed === null && row?.reason === 'recovery_copy_unavailable';
    return { file: str(row?.file), agent: str(found?.agent), changed: row?.changed === true, error, recoveryRefused,
      recovery: row?.changed === true ? row.recovery : undefined,
      reason: error !== undefined && row?.changed === null ? str(row.reason) : undefined };
  });
  const count = rows.filter(row => row.changed).length;
  const remaining = rows.filter(row => row.error !== undefined).length + blocked.length;
  const recoveryRefusal = rows.find(row => row.recoveryRefused);
  const input = obj(observation.input);
  const argv = Array.isArray(input?.argv) ? input.argv : [];
  const argument = (flag: string) => argv.includes(flag) ? str(argv[argv.indexOf(flag) + 1]) : undefined;
  const client = str(output?.client) ?? argument('--client');
  const folder = argument('--project-folder');
  const config = str(output?.file);
  const target = connect && client ? agentName(client) : 'the workspace agent connections';
  const hook = obj(output?.hooks);
  const hookRecovery = hook?.changed === true ? hook.recovery : undefined;
  const check = editor.pending ? undefined : { label: 'Check connections again', run: editor.readConnections };
  const summary: OutcomeSummary = connect ? {
    title: output?.changed === true ? 'Connection added' : 'Connections checked',
    status: output?.changed === true ? 'AIRK saved the workspace connection.' : 'The workspace connection was already configured.',
    facts: [
      { label: 'Client', value: target },
      ...(folder ? [{ label: 'Workspace folder', value: readableFolderPath(folder) }] : []),
      ...(config ? [{ label: 'Configuration', value: readableFolderPath(config) }] : []),
      ...(hook ? [{ label: 'User-level activity recording',
        value: agentConnectHookOutcome(hook) }] : []),
    ],
  } : {
    action: observation.ok ? undefined : check,
    title: !observation.ok ? 'Some connections still need attention'
      : count > 0 ? (repair ? 'Repaired agent connections' : 'Connections removed') : 'Connections checked',
    status: !observation.ok ? count + (count === 1 ? ' connection ' : ' connections ') + (repair ? 'repaired' : 'removed')
      + '. ' + remaining + (remaining === 1 ? ' configuration needs follow-up.' : ' configurations need follow-up.')
      : count > 0 ? (repair ? 'AIRK repaired the listed configurations.' : 'AIRK disconnected the listed configurations.')
      : entries.length ? 'AIRK found no configuration that needed this change.' : 'AIRK found no workspace connections to change.',
  };
  const unknown = observation.error === 'session_outcome_unknown';
  const view = presentResult(observation.ok || count > 0 ? { phase: 'success', value: summary } : {
    phase: 'error',
    diagnostic: { code: observation.nativeError?.code, class: 'refused' },
    context: { action, target, dispatch: unknown ? 'unknown' : undefined },
  }, {
    title: 'Agent connections', pending: 'Checking agent connections…',
    success: value => value,
    recover: () => check,
  });
  if (unknown) view.nextStep = editor.needsCheck ? 'Check which workspace connections are configured before changing them again.'
    : 'AIRK checked the current configurations. Review the connection table before trying another change.';
  if (unknown && !editor.needsCheck) view.action = undefined;
  if (rows.some(row => row.reason === 'conflict_retained' || row.reason === 'outcome_unknown')) {
    view.title = 'Some connections still need attention';
    view.status = 'Review each result before changing a configuration again.';
    view.nextStep = undefined;
  }
  if (!unknown && connect && !observation.ok) {
    const guidance = agentConnectRefusalGuidance(connectRefusal?.reason);
    view.status = (guidance ? str(connectRefusal?.detail) : observation.nativeError?.message) ?? view.status;
    if (guidance) Object.assign(view, guidance);
  }
  if (!unknown && count === 0 && recoveryRefusal?.file) {
    view.title = 'Could not save a recovery copy';
    view.status = readableFolderPath(recoveryRefusal.file);
    view.nextStep = 'Save a copy of the configuration before editing it manually.';
  }
  const cells = rows.length ? rows.map(row => ({
    client: row.agent ? agentName(row.agent) : 'Workspace connection',
    file: row.file,
    status: row.reason === 'outcome_unknown' ? 'AIRK could not confirm the change'
      : row.reason === 'conflict_retained' ? 'Changed, but another edit happened at the same time'
      : row.recoveryRefused ? 'Could not save a recovery copy'
      : row.error !== undefined ? 'Could not change' : row.changed ? changedLabel : 'No change needed',
    next: row.reason === 'outcome_unknown' ? 'The file may have changed. Check connections again before trying again.'
      : row.reason === 'conflict_retained' ? 'Compare the file with the kept copy before changing it again.'
      : row.recoveryRefused ? manualChange : row.error !== undefined ? 'Check the configuration and review again.' : 'No further action needed.',
    error: row.error, recovery: row.recovery,
  })) : repair && observation.ok ? entries.map(entry => ({
    client: agentName(str(entry?.agent) ?? ''),
    file: str(entry?.file),
    status: entry?.status === 'ok' ? 'Connected' : 'Configuration inspected',
    next: entry?.status === 'ok' ? 'No further action needed.' : 'Check the connection in the client.',
    error: undefined, recovery: undefined,
  })) : [];
  for (const blocker of blocked) {
    const file = str(blocker?.file) ?? str(blocker?.path);
    cells.push({ client: 'Workspace configuration', file, status: 'Could not inspect',
      next: 'Check that AIRK can read this configuration, then check connections again.', error: undefined, recovery: undefined });
  }
  return <section aria-label="Connection result" class="panel agent-connection-result">
    {ui.Outcome(view)}
    {!unknown && manual && <>
      {connectRecoveryRefused && <p>Add the AIRK entry to this file and keep the other entries.</p>}
      <figure class="au-snippet">
        <figcaption><span>{manual.file}</span><CopyButton label="Copy entry" text={manual.text} /></figcaption>
        <pre>{manual.text}</pre>
      </figure>
    </>}
    <RecoveryCopy value={recovery} />
    <RecoveryCopy value={hookRecovery} />
    {!!cells.length && ui.CompactTable({ label: 'Connection outcomes', rows: cells,
      key: row => [row.file, row.client, row.status].join('|'), columns: [
        { label: 'Agent', cell: row => row.client },
        { label: 'Result', cell: row => row.status },
        { label: 'Next action', cell: row => <>{row.next}{row.error && <div>{row.error}</div>}
          {row.file && <details><summary>Configuration</summary><p>{readableFolderPath(row.file)}</p></details>}
          <RecoveryCopy value={row.recovery} /></> },
      ] })}
    {connect && observation.ok && output?.changed === true && <p>Restart {target} so it reads the new configuration, then ask it which folders AIRK can search.</p>}
    {connect && observation.ok && observation.id && <FolderDefaultOffer editor={editor} receipt={observation.id} />}
    {ui.TechnicalDetails({ filename: 'airk-agent-connection-result.json',
      description: 'The downloaded result includes local paths.', value: {
        operation: observation.operation, observedAt: observation.capturedAt, input: observation.input, output: observation.output,
      } })}
  </section>;
}

function FolderDefaultOffer({ editor, receipt }: { editor: AgentConnectionView; receipt: string }): JSX.Element {
  const state = editor.defaultOffer?.receipt === receipt ? editor.defaultOffer.state : undefined;
  if (state === 'saved') return <p role="status">AIRK saved the default selection for this folder.</p>;
  if (state === 'saving') return <p role="status">Saving the default scope…</p>;
  if (state === 'changed' || state === 'unconfirmed') return <p role="status">{state === 'changed'
    ? 'The folder, installation or window scope changed. Review the default scope in Projects.'
    : 'AIRK could not confirm what to search by default. Check the folder default in Projects.'} <button type="button"
    class="secondary" onClick={editor.openProjects}>Open Projects</button></p>;
  if (state === 'available') {
    const reason = writeBlock(editor);
    return <section class="agent-feedback" aria-label="Default scope">
      <h4>Choose a default scope</h4>
      <p>Save this window’s search selection for the connected folder.</p>
      <div class="actions">
        <button type="button" disabled={!!reason} onClick={() => editor.saveFolderDefault(receipt)}>Save this folder as the default scope</button>
        {reason && <span>{reason}</span>}
      </div>
    </section>;
  }
  return <p>Choose what AIRK searches by default for this folder. <button type="button" class="secondary"
    onClick={editor.openProjects}>Open Projects</button></p>;
}

function AgentCheck({ editor, reviewing }: { editor: AgentConnectionView; reviewing: boolean }): JSX.Element {
  const problem = editor.checkResult?.ok === false ? editor.checkResult : undefined;
  const reason = editor.unavailableReason ?? (editor.pending && !editor.checkPending ? 'Wait for the current action to finish.' : undefined);
  return <div role="group" aria-label="Agent check">
    <div class="actions">
      <button type="button" class={reviewing ? "secondary" : "wk-primary"} disabled={!editor.ready || editor.pending} onClick={editor.check}>
        Check installed agents and sign-in
      </button>
      {reason && <span>{reason}</span>}
    </div>
    {editor.checkPending ? ui.LoadingState({ message: 'Checking installed agents and sign-in…' })
      : problem ? <div role="alert" class="au-problem">
        <p><strong>The agent check failed.</strong></p>
        <p>{problem.nativeError?.message ?? 'AIRK could not complete the check.'}</p>
        <div class="actions">
          <button type="button" class="secondary" disabled={!editor.ready || editor.pending} onClick={editor.check}>Try again</button>
          <button type="button" class="secondary" onClick={editor.openService}>Service and recovery</button>
        </div>
      </div>
        : editor.checkResult?.ok ? <p role="status">Check complete.</p> : null}
  </div>;
}

function CopilotRegistration({ editor }: { editor: AgentConnectionView }): JSX.Element {
  const state = editor.copilotRegistration;
  const ready = state === 'ready';
  const blocked = !state || state === 'untrusted' || state === 'registration_disabled' || state === 'service_not_ready';
  const text = ready ? 'On. AIRK is available to Copilot in this window.'
    : state === 'untrusted' ? 'This workspace must be trusted before AIRK can be offered to Copilot.'
    : state === 'registration_disabled' ? 'AIRK registration is disabled in VS Code settings.'
    : state === 'service_not_ready' ? 'AIRK Service must be ready before it can be offered to Copilot.'
    : state === 'installation_changed' ? 'The AIRK installation changed. Enable Copilot again for this window.'
    : state === 'endpoint_unavailable' ? 'AIRK could not verify the Copilot endpoint.'
    : state === 'not_enabled' ? 'Off. Turn this on to make AIRK available to Copilot Chat.'
    : 'AIRK has not checked Copilot registration in this window.';
  return <section class="panel" aria-label="Copilot in this window">
    <h3>GitHub Copilot in this window</h3>
    <label class="actions"><input type="checkbox" role="switch" checked={ready} disabled={blocked || editor.copilotRegistrationPending}
      onClick={event => { event.preventDefault(); editor.manageCopilot(); }} />Make AIRK available to Copilot in this window</label>
    {editor.copilotRegistrationPending ? <p role="status">Checking the Copilot connection…</p> : <p>{text}</p>}
    {!editor.copilotRegistrationPending && state === 'registration_disabled'
      && <button type="button" class="secondary" onClick={editor.openCopilotSettings}>Open Settings</button>}
    {!editor.copilotRegistrationPending && state === 'service_not_ready' && !editor.setupActionAvailable
      && <button type="button" class="secondary" onClick={editor.openService}>Service and recovery</button>}
    {!editor.copilotRegistrationPending && state === 'endpoint_unavailable'
      && <button type="button" class="secondary" onClick={editor.copilotStatus}>Check again</button>}
  </section>;
}

type ConnectionReview = AgentConnectionReviewScope & (
  { kind: 'connect'; client: AgentConnectionClient; folder: string } | { kind: 'repair' | 'disconnect' }
);

function ConnectionNotice({ notice, check }: { notice: AgentConnectionNotice; check(): void }): JSX.Element {
  return <section class="panel agent-connection-result" aria-label="Connection result" role="alert">
    <h3>{notice.kind === 'unchanged' ? 'No connections changed' : 'AIRK could not confirm the change'}</h3>
    <p>{notice.message}</p>
    {notice.kind === 'unknown' && <button type="button" class="secondary" onClick={check}>Check connections again</button>}
  </section>;
}

const missingAgentDirections = 'The agent may still be installed. In AIRK Management in the browser, open Agents, select Find installed agents, then open Folders searched.';
const repairableConnectionStatuses = new Set([
  'https_endpoint_mismatch', 'https_unknown_connection', 'https_helper_missing', 'stdio_retired', 'stdio_missing_command',
]);

function writeBlock(editor: AgentConnectionView): string | undefined {
  if (editor.checkPending) return 'Wait for the check to finish.';
  if (editor.unavailableReason) return editor.unavailableReason;
  if (!editor.ready) return 'AIRK Service must be ready before changing connections.';
  if (editor.needsCheck) return 'AIRK could not confirm the previous change. Check connections again first.';
  if (editor.pending) return 'Wait for the current action to finish.';
  if (!editor.folders.length) return 'Open a folder first.';
  if (editor.readFailed) return 'Check connections again before changing them.';
}

function connectInput(observation?: PublicManagementObservation): { client?: string; folder?: string } {
  if (observation?.operation !== 'agents.connect') return {};
  const argv = obj(observation.input)?.argv;
  const argument = (flag: string) => Array.isArray(argv) && argv.includes(flag) ? str(argv[argv.indexOf(flag) + 1]) : undefined;
  return { client: argument('--client') ?? str(obj(observation.output)?.client), folder: argument('--project-folder') };
}

function Connections({ editor, endpoint, manualSetup }: {
  editor: AgentConnectionView; endpoint: JSX.Element; manualSetup: JSX.Element;
}): JSX.Element {
  const geminiObserved = editor.geminiSettingsObserved
    || editor.installed?.some(row => row.adapter_id === 'gemini' && row.executable)
    || editor.checks?.some(row => row.adapter_id === 'gemini' && row.executable)
    || editor.connections?.some(row => row.agent === 'gemini');
  const agents = agentCatalog.filter(agent => agent.connect_client || (agent.id === 'gemini' && geminiObserved));
  const otherAgents = agentCatalog.filter(agent => !agent.connect_client && agent.id !== 'gemini');
  const [review, setReview] = useState<ConnectionReview>();
  const [folder, setFolder] = useState(editor.folders[0] ?? '');
  const trigger = useRef<HTMLButtonElement>();
  const confirm = useRef<HTMLButtonElement>(null);
  const currentFolder = editor.folders.includes(folder) ? folder : editor.folders[0] ?? '';
  const currentReview = review && review.installation === editor.installation
    && review.folders.length === editor.folders.length && review.folders.every((path, index) => path === editor.folders[index])
    && (review.kind !== 'connect' || review.folder === currentFolder) ? review : undefined;
  useEffect(() => {
    if (review && !currentReview) setReview(undefined);
    else if (currentReview) confirm.current?.focus();
  }, [review, currentReview]);

  const result = connectInput(editor.action);
  const reason = writeBlock(editor);
  const reviewScope = () => ({ folders: [...editor.folders], installation: editor.installation });
  const notice = editor.connectionNotice;
  function changeFolder(path: string) {
    setReview(undefined);
    setFolder(path);
  }
  function openReview(event: JSX.TargetedMouseEvent<HTMLButtonElement>, next: ConnectionReview) {
    trigger.current = event.currentTarget;
    setReview(next);
  }
  function closeReview() {
    setReview(undefined);
    trigger.current?.focus();
  }
  function reviewPanel(active: ConnectionReview, blocked?: string) {
    const connect = active.kind === 'connect';
    const copy = connect ? agentConnectReview(agentName(active.client)) : undefined;
    const action = connect ? 'Connect' : active.kind === 'repair' ? 'Repair connections' : 'Disconnect agents';
    return <section class="panel agent-feedback" aria-label={copy?.title ?? action}>
      <h3>{copy?.title ?? action}</h3>
      {connect ? <p>Workspace folder: {readableFolderPath(active.folder)}</p> : <ul>
        {active.folders.map(path => <li key={path}>{readableFolderPath(path)}</li>)}
      </ul>}
      <p>{copy ? copy.entry
        : active.kind === 'repair' ? 'Check and repair AIRK entries for these workspace folders.'
        : 'Remove the matching AIRK connections from these workspace folders.'}</p>
      {copy && <p>{copy.hooks}</p>}
      <div class="actions">
        <button ref={confirm} type="button" class="wk-primary" disabled={!!blocked} onClick={() => {
          const reviewed = { folders: active.folders, installation: active.installation };
          if (active.kind === 'connect') editor.connect(active.client, active.folder, reviewed);
          else if (active.kind === 'repair') editor.repair(reviewed);
          else editor.disconnect(reviewed);
          closeReview();
        }}>{action}</button>
        <button type="button" class="secondary" onClick={closeReview}>Cancel</button>
        {blocked && <span>{blocked}</span>}
      </div>
    </section>;
  }
  return <>
  <Panel title="Agent connections">
    <AgentCheck editor={editor} reviewing={!!currentReview} />
    {editor.folders.length
      ? <WorkspaceFolderSelect folders={editor.folders} selected={currentFolder} onSelect={changeFolder} />
      : ui.EmptyState({ title: 'Open a workspace folder to connect an agent', action: { label: 'Open folder', run: editor.openFolder } })}
    {editor.previousConnections && <p role="status">Showing connections from the last successful check.</p>}
    {editor.readFailed && <p role="alert">AIRK could not check the current connections. <button type="button"
      class="secondary" disabled={editor.pending} onClick={editor.readConnections}>Check connections again</button></p>}
    <ul class="agent-list" aria-label="Agents">
      {agents.map(agent => {
        const check = editor.checks?.find(row => row.adapter_id === agent.id);
        const connected = editor.connections?.find(row => agentDefinition(row.agent)?.id === agent.id && row.folder === currentFolder);
        const connection = connected?.status === 'ok' ? 'Connected'
          : connected?.status && repairableConnectionStatuses.has(connected.status) ? 'Needs repair'
          : connected ? 'Configuration found'
          : editor.connections && currentFolder ? 'Not connected' : 'Connection not checked';
        const signIn = check?.executable === null ? 'Not found' : !agent.sign_in_check ? undefined
          : check?.status_label?.toLowerCase().includes('sign in') ? 'Sign-in needed'
          : check?.available ? 'Signed in' : check ? 'Needs attention' : 'Not checked';
        const client = agent.connect_client;
        const connectResult = result.client && agentDefinition(result.client)?.id === agent.id ? editor.action : undefined;
        const existingConnection = connection === 'Connected' && connectResult?.ok === false && result.folder === currentFolder;
        const blocked = reason ?? (agent.id === 'copilot' && editor.copilotRegistration !== 'ready'
          ? 'Make AIRK available to Copilot in this window first.' : undefined);
        return <li class="agent-line" key={agent.id} aria-label={agent.display_name}>
          <strong>{agent.display_name}</strong>
          <div class="agent-state">
            {agent.id === 'gemini' ? (check?.executable || editor.installed?.some(row => row.adapter_id === 'gemini')
              ? 'Found' : 'Settings found') : <>
              <span class={connection === 'Connected' ? 'agent-connected' : undefined}>
                {existingConnection ? 'Existing connection' : connection}
              </span>{signIn && ' · ' + signIn}
            </>}
            {agent.id === 'copilot' && <p class="muted">AIRK cannot check this agent's sign-in.</p>}
            {client && connection !== 'Connected' && blocked && <p class="muted">{blocked}</p>}
          </div>
          {client && <div class="actions agent-actions">
            {connection !== 'Connected' && <button type="button" disabled={!!blocked}
              onClick={event => openReview(event, { kind: 'connect', client, folder: currentFolder, ...reviewScope() })}>Connect</button>}
            <button type="button" class="secondary" aria-label={'Agent settings for ' + agent.display_name}
              onClick={() => editor.openSettings(agent.id as AgentCli)}>Agent settings</button>
          </div>}
          {agent.id === 'gemini' && <p>{agent.workbench_unavailable_reason}</p>}
          {signIn === 'Not found' && <p>{missingAgentDirections}</p>}
          {signIn === 'Sign-in needed' && agent.sign_in_command && <div class="actions agent-feedback">
            <span>Run <code>{agent.sign_in_command}</code> in a terminal, then check again.</span>
            <CopyButton text={agent.sign_in_command} label="Copy command" />
          </div>}
          {client && currentReview?.kind === 'connect' && currentReview.client === client && reviewPanel(currentReview, blocked)}
          {notice?.client && notice.client === client && <ConnectionNotice notice={notice} check={editor.readConnections} />}
          {!notice && connectResult && <ConnectionOutcome editor={editor} observation={connectResult} />}
        </li>;
      })}
    </ul>
    <div class="actions">
      <button type="button" class="secondary" disabled={!!reason}
        onClick={event => openReview(event, { kind: 'repair', ...reviewScope() })}>Review repairs</button>
      <button type="button" class="secondary" disabled={!!reason}
        onClick={event => openReview(event, { kind: 'disconnect', ...reviewScope() })}>Review disconnection</button>
      {reason && <span>{reason}</span>}
    </div>
    {currentReview && currentReview.kind !== 'connect' && reviewPanel(currentReview, reason)}
    {editor.pending && !editor.checkPending && ui.LoadingState({ message: 'Checking agent connections…' })}
    {notice && !notice.client && <ConnectionNotice notice={notice} check={editor.readConnections} />}
    {!notice && editor.action && editor.action.operation !== 'agents.connect' && <ConnectionOutcome editor={editor} observation={editor.action} />}
    <details><summary>Other agents</summary><dl>{otherAgents.map(agent => {
      const check = editor.checks?.find(row => row.adapter_id === agent.id);
      return <Fragment key={agent.id}><dt>{agent.display_name}{check?.executable === null ? ' · Not found' : ''}</dt>
        <dd>AIRK cannot edit this client’s MCP configuration. {check?.executable === null ? missingAgentDirections
          : !agent.detect_installed ? 'AIRK does not check for an executable for this agent.'
          : !agent.sign_in_check ? 'AIRK cannot check this agent’s sign-in.' : null}</dd></Fragment>;
    })}</dl></details>
    {manualSetup}
    <details><summary>Connection details</summary>
      {endpoint}
      {!!editor.results?.length && ui.TechnicalDetails({ filename: 'airk-agent-connections.json', value: editor.results,
        label: 'Connection and sign-in checks', description: 'The downloaded result includes local paths.' })}
    </details>
  </Panel>
  <CopilotRegistration editor={editor} />
  </>;
}

type HookClient = Exclude<import('../../contracts-gen/i3').HookClient, 'claude-code'> | 'claude';
type HookAction = 'status' | 'install' | 'repair' | 'remove';

export function agentRecordingClient(agent: string): HookClient | undefined {
  const client = agentDefinition(agent)?.hook_client;
  return client === 'claude-code' ? 'claude' : client ?? undefined;
}
type HookObservation = { client: HookClient; action: HookAction; ok: boolean; output: unknown };
export type AgentActivityOwner = {
  ready: boolean;
  folders: readonly string[];
  hooks?: HookObservation;
  silence?: { ok: boolean; output: unknown };
  read(client: HookClient, action: HookAction): void;
  changeFolder(action: 'list' | 'add' | 'remove', folder?: string): void;
};

const hookEventNames: Readonly<Record<string, string>> = {
  sessionstart: 'Session started', subagentstart: 'Sub-agent started',
  userpromptsubmit: 'Prompt submitted', userpromptsubmitted: 'Prompt submitted',
  pretooluse: 'Before tool use', posttooluse: 'After tool use',
  posttoolusefailure: 'Tool failed', precompact: 'Before context is compacted', sessionend: 'Session ended',
};

export function AgentActivityHooks({ owner, selectedAgent }: {
  owner: AgentActivityOwner;
  selectedAgent: AgentCli;
}): JSX.Element {
  const client = agentRecordingClient(selectedAgent);
  const [folder, setFolder] = useState('');
  const [review, setReview] = useState<'install' | 'repair' | 'remove' | 'silence' | 'resume'>();
  const trigger = useRef<HTMLButtonElement>();
  const confirm = useRef<HTMLButtonElement>(null);
  useEffect(() => { if (review) confirm.current?.focus(); }, [review]);
  const close = () => { setReview(undefined); trigger.current?.focus(); };
  const currentFolder = owner.folders.includes(folder) ? folder : owner.folders[0];
  const hooks = owner.hooks?.client === client ? owner.hooks : undefined;
  const hookResult = obj(hooks?.output);
  const events = Array.isArray(hookResult?.events) ? hookResult.events : undefined;
  const installed = events?.filter(row => obj(row)?.installed === true);
  const actions = {
    install: 'Enable activity recording', repair: 'Repair activity recording', remove: 'Disable activity recording',
    silence: 'Pause activity for this folder', resume: 'Resume activity for this folder',
  };
  const routes = Object.entries(actions) as [keyof typeof actions, string][];
  const folderAction = review === 'silence' || review === 'resume';
  const silent = obj(owner.silence?.output)?.silent_folders;
  if (!client) return <details class="panel">
    <summary>Activity recording</summary>
    <p>AIRK does not manage hooks for this agent.</p>
  </details>;
  return <details class="panel">
    <summary>Activity recording</summary>
    <p>Activity hooks let AIRK record supported agent events for later review.</p>
    <div class="row">
      <button type="button" class="secondary" disabled={!owner.ready} onClick={() => owner.read(client, 'status')}>Check recording hooks</button>
    </div>
    {hooks && (hooks.ok
      ? <p role="status">{installed ? `${installed.length} activity ${installed.length === 1 ? 'hook' : 'hooks'} installed for ${agentName(client)}.`
        : hookResult?.changed === true ? 'The client configuration was updated.' : 'AIRK reported no configuration changes.'}</p>
      : <p role="alert">AIRK could not check or change activity hooks for {agentName(client)}.</p>)}
    {hooks?.ok && hookResult?.changed === true && <RecoveryCopy value={hookResult.recovery} />}
    {hooks?.ok && events?.length ? ui.CompactTable({
      label: 'Agent recording hooks', rows: events, key: row => String(obj(row)?.event),
      columns: [
        { label: 'Agent event', cell: row => {
          const event = obj(row)?.event;
          return typeof event === 'string' ? hookEventNames[event.toLowerCase()] ?? 'Event unavailable' : 'Event unavailable';
        } },
        { label: 'Recording hook', cell: row => {
          const observed = obj(row);
          return observed?.installed === false ? 'Not installed'
            : observed?.installed === true ? observed.current === true ? 'Installed' : 'Installed · update available'
              : 'Status unavailable';
        } },
      ],
    }) : null}
    {hookResult?.trust && client === 'codex' ? <p>Review and trust the updated hooks in Codex before they run.</p> : null}
    <div class="actions">{routes.slice(0, 3).map(([id, label]) => <button key={id} type="button" class="secondary" disabled={!owner.ready}
      onClick={event => { trigger.current = event.currentTarget; setReview(id); }}>{label}…</button>)}</div>
    {currentFolder && <div class="row">
      <WorkspaceFolderSelect folders={owner.folders} selected={currentFolder} onSelect={path => { setFolder(path); close(); }} />
      <button type="button" class="secondary" disabled={!owner.ready} onClick={() => owner.changeFolder('list')}>Check paused folders</button>
      {routes.slice(3).map(([id, label]) => <button key={id} type="button" class="secondary" disabled={!owner.ready}
        onClick={event => { trigger.current = event.currentTarget; setReview(id); }}>{label}…</button>)}
    </div>}
    {Array.isArray(silent) && (silent.length ? ui.CompactList({ label: 'Folders with activity paused', items:
      silent.filter((path): path is string => typeof path === 'string').map(path => ({ key: path, content: path })) })
      : <p role="status">No workspace folders have activity paused.</p>)}
    {owner.silence?.ok === false && <p role="alert">AIRK could not check or change activity recording for the workspace.</p>}
    {review && <section class="panel">
      <h3>{actions[review]}</h3>
      <p>{folderAction ? currentFolder : agentName(client)}</p>
      <p>{folderAction ? 'This changes whether AIRK records future hook events for this folder.'
        : 'This changes AIRK activity hooks in your local client configuration.'}</p>
      <div class="actions">
        <button ref={confirm} type="button" disabled={!owner.ready} onClick={() => {
          if (review === 'silence' || review === 'resume') owner.changeFolder(review === 'silence' ? 'add' : 'remove', currentFolder);
          else owner.read(client, review);
          close();
        }}>{actions[review]}</button>
        <button type="button" class="secondary" onClick={close}>Cancel</button>
      </div>
    </section>}
    {(hooks || owner.silence) && ui.TechnicalDetails({ filename: 'airk-activity-recording.json', value: { hooks, paused: owner.silence } })}
  </details>;
}

export function Agents({ showInventory = false, editor, personal }: { showInventory?: boolean; editor?: AgentConnectionView; personal?: import('preact').ComponentChildren }): JSX.Element {
  const [endpoint, runEndpoint] = useCall();
  const reload = (): void => {
    void runEndpoint(OPS.agentsEndpoint, body.agentsEndpoint());
  };
  useEffect(reload, []);
  const e = endpointOf(endpoint);
  const manual = manualEntriesOf(endpoint);
  const manualSetup = <details><summary>Manual setup</summary><ManualCard entries={manual} url={e?.url} /></details>;
  return editor ? <>
    <Connections editor={editor} endpoint={<EndpointCard endpoint={endpoint} onReload={reload} showAddress={false} />}
      manualSetup={manualSetup} />
    {personal}
  </> : <>
    {showInventory && <BrowserAgentDiscovery manual={manual} />}
    <ConnectCard />
    <EndpointCard endpoint={endpoint} onReload={reload} showAddress />
    {personal}
    {manualSetup}
  </>;
}
