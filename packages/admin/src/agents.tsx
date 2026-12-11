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
import { useEffect, useRef, useState } from 'preact/hooks';
import { body, OPS } from './operations';
import type { AgentManualEntry, WorkbenchClientInstallation } from '../../contracts-gen/i3';
import { CLIENT_INVENTORY_OPERATION, observeBrowserClientInventory } from './api';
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

function CopyButton(props: { text: string; label?: string }): JSX.Element {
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

export function manualEntriesOf(state: CallState): AgentManualEntry[] {
  const manual = okResult(state)?.manual;
  return Array.isArray(manual) ? manual.filter((entry): entry is AgentManualEntry => {
    const value = obj(entry);
    return !!value && ['claude', 'codex', 'vscode'].includes(String(value.client))
      && ['project', 'user'].includes(String(value.scope)) && ['json', 'toml'].includes(String(value.format))
      && typeof value.file === 'string' && typeof value.text === 'string';
  }) : [];
}

// ---------------------------------------------------------------------------
// (1) Connect an agent.

function ConnectCard(): JSX.Element {
  return <Panel title="How to connect an agent">
    <p>In VS Code, open AIRK Management and choose Agents. Select your client and the workspace folder it should read, then review the connection.</p>
    <p>Use Workspace switching to review the folders AIRK makes available.</p>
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

function EndpointCard(props: { endpoint: CallState; onReload: () => void }): JSX.Element {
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
        <summary>Technical details</summary>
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

type Client = 'claude' | 'codex' | 'vscode' | 'other';

const CLIENTS: { id: Client; label: string }[] = [
  { id: 'claude', label: 'Claude Code' },
  { id: 'codex', label: 'Codex' },
  { id: 'vscode', label: 'VS Code / Copilot' },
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

const CLIENT_NAMES: Readonly<Record<string, string>> = {
  claude: 'Claude Code', copilot: 'GitHub Copilot', grok: 'Grok',
  agy: 'Google Antigravity', codex: 'Codex', vscode: 'GitHub Copilot', gemini: 'Gemini CLI',
};
export const agentName = (id: string): string => Object.hasOwn(CLIENT_NAMES, id) ? CLIENT_NAMES[id] : 'Installed agent';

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
  checks?: readonly { adapter_id: string; available: boolean; status_label?: string | null }[];
  connections?: readonly { agent: string; status: string | null }[];
  results?: readonly unknown[];
  openFolder(): void;
  check(): void;
  connect(client: 'claude' | 'codex' | 'vscode', folder: string): void;
  repair(): void;
  disconnect(): void;
};

function WorkspaceFolderSelect({ folders, selected, onSelect }: {
  folders: readonly string[]; selected: string; onSelect(path: string): void;
}): JSX.Element {
  const paths = [...new Set(folders)].map(path => ({ path, parts: path.split(/[\\/]+/).filter(Boolean) }));
  const selectedName = paths.find(entry => entry.path === selected);
  const labelFor = ({ path, parts }: (typeof paths)[number]): string => {
    const name = parts.at(-1) ?? path;
    let depth = 1;
    while (depth < parts.length && paths.some(other => other.path !== path &&
      other.parts.slice(-depth).join('/') === parts.slice(-depth).join('/'))) {
      depth++;
    }
    return depth === 1 ? name : name + ' — ' + parts.slice(-depth, -1).join('/');
  };
  return <div class="agent-workspace-folder">
    <label class="field">Workspace folder <select value={selected} title={selected} onChange={event => onSelect(event.currentTarget.value)}>
      {paths.map(entry => <option key={entry.path} value={entry.path} title={entry.path}>{labelFor(entry)}</option>)}
    </select></label>
    {selectedName && <details><summary>Show folder path</summary><p>{selectedName.path}</p></details>}
  </div>;
}

function Connections({ editor }: { editor?: AgentConnectionView }): JSX.Element {
  const [state, run] = useNamedCall<typeof CLIENT_INVENTORY_OPERATION>(observeBrowserClientInventory);
  const [checkedInstalled, setCheckedInstalled] = useState(false);
  const read = () => { if (editor) editor.check(); else void run(CLIENT_INVENTORY_OPERATION, {}); };
  useEffect(() => { if (!editor) read(); }, []);
  const installed = editor?.installed ?? installationsOf(state);
  const clients = [...new Set([...(installed?.map(row => row.adapter_id) ?? []), ...(editor?.checks?.map(row => row.adapter_id) ?? []),
    ...(editor?.connections?.map(row => row.agent) ?? [])])];
  const [review, setReview] = useState<'connect' | 'repair' | 'disconnect'>();
  const [client, setClient] = useState<'claude' | 'codex' | 'vscode'>('codex');
  const [folder, setFolder] = useState(editor?.folders[0] ?? '');
  const trigger = useRef<HTMLButtonElement>();
  const confirm = useRef<HTMLButtonElement>(null);
  const currentFolder = editor?.folders.includes(folder) ? folder : editor?.folders[0] ?? '';
  useEffect(() => { if (review) confirm.current?.focus(); }, [review]);
  const checkLabel = (id: string) => {
    const found = editor?.checks?.find(row => row.adapter_id === id);
    if (!found) return 'Not checked';
    if (found.status_label?.toLowerCase().includes('sign in')) return 'Sign-in needed';
    return found.available ? 'Ready to use' : 'Needs attention';
  };
  function connectionOf(id: string): string {
    const configured = editor?.connections?.find(row => row.agent === id || (id === 'copilot' && row.agent === 'vscode'));
    if (!configured) return editor ? 'Available to connect' : 'Not checked';
    if (configured.status === 'ok') return 'Connected';
    if (configured.status && ['https_endpoint_mismatch', 'https_unknown_connection', 'https_helper_missing', 'stdio_retired', 'stdio_missing_command'].includes(configured.status)) return 'Needs repair';
    return 'Configuration found';
  }
  function close() { setReview(undefined); trigger.current?.focus(); }
  const actions = { connect: 'Connect', repair: 'Repair connections', disconnect: 'Disconnect agents' };
  const reviewLabels = { connect: 'Review connection', repair: 'Review repairs', disconnect: 'Review disconnection' };
  return <Panel title="Agent connections">
    {!editor && checkedInstalled && !!installed?.length && <p role="status">
      {installed.length} installed {installed.length === 1 ? 'agent' : 'agents'} found.
    </p>}
    {clients.length ? ui.CompactTable({
      label: 'Detected agents', rows: clients, key: id => id, columns: [
        { label: 'Client', cell: agentName },
        { label: 'Connection', cell: connectionOf },
        { label: 'Sign-in', cell: checkLabel },
      ],
    }) : installed ? ui.EmptyState({ title: 'No supported agents found', description: 'Open setup help or check again after installing an agent.' })
      : state.phase === 'done' ? <p role="alert">AIRK could not check installed agents.</p> : null}
    <button type="button" class="secondary" disabled={editor ? !editor.ready : state.phase === 'pending'} onClick={() => { if (!editor) setCheckedInstalled(true); read(); }}>
      {editor ? 'Check installed agents and sign-in' : 'Check installed agents'}
    </button>
    {state.phase === 'pending' && ui.LoadingState({ message: 'Checking installed agents…' })}
    {editor && (editor.folders.length ? <>
      <div class="row">
        <label class="field">Client <select value={client} onChange={event => setClient(event.currentTarget.value as typeof client)}>
          <option value="claude">Claude Code</option><option value="codex">Codex</option><option value="vscode">GitHub Copilot</option>
        </select></label>
        <WorkspaceFolderSelect folders={editor.folders} selected={currentFolder} onSelect={setFolder} />
      </div>
      <div class="actions">{(Object.entries(reviewLabels) as [keyof typeof reviewLabels, string][]).map(([action, label]) =>
        <button key={action} type="button" class="secondary" disabled={!editor.ready} onClick={event => {
          trigger.current = event.currentTarget;
          setReview(action);
        }}>{label}</button>)}
      </div>
      {review && <section class="panel">
        <h3>{actions[review]}</h3>
        <p>{review === 'connect' ? currentFolder : editor.folders.join(', ')}</p>
        <p>{review === 'connect' ? 'Add the AIRK connection to the selected client configuration.'
          : review === 'repair' ? 'Check and repair AIRK entries for these workspace folders.'
          : 'Remove the matching AIRK connections from these workspace folders.'}</p>
        <div class="actions">
          <button ref={confirm} type="button" disabled={!editor.ready} onClick={() => {
            if (review === 'connect') editor.connect(client, currentFolder);
            else if (review === 'repair') editor.repair();
            else editor.disconnect();
            close();
          }}>{actions[review]}</button>
          <button type="button" class="secondary" onClick={close}>Cancel</button>
        </div>
      </section>}
    </> : ui.EmptyState({ title: 'Open a workspace folder to connect an agent', action: { label: 'Open folder', run: editor.openFolder } }))}
    {editor?.results?.length ? ui.TechnicalDetails({ filename: 'airk-agent-connections.json', value: editor.results })
      : state.phase === 'done' && ui.TechnicalDetails({ filename: 'airk-installed-agents.json', value: state.result })}
  </Panel>;
}


type HookClient = 'claude' | 'codex' | 'copilot';
type HookAction = 'status' | 'install' | 'repair' | 'remove';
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

export function AgentActivityHooks({ owner }: { owner: AgentActivityOwner }): JSX.Element {
  const [client, setClient] = useState<HookClient>('codex');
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
  return <details class="panel">
    <summary>Activity recording</summary>
    <p>Activity hooks let AIRK record supported agent events for later review.</p>
    <div class="row">
      <label class="field">Agent <select value={client} onChange={event => { setClient(event.currentTarget.value as HookClient); close(); }}>
        {(['claude', 'codex', 'copilot'] as const).map(id => <option value={id} key={id}>{agentName(id)}</option>)}
      </select></label>
      <button type="button" class="secondary" disabled={!owner.ready} onClick={() => owner.read(client, 'status')}>Check recording hooks</button>
    </div>
    {hooks && (hooks.ok
      ? <p role="status">{installed ? `${installed.length} activity ${installed.length === 1 ? 'hook' : 'hooks'} installed for ${agentName(client)}.`
        : hookResult?.changed === true ? 'The client configuration was updated.' : 'AIRK reported no configuration changes.'}</p>
      : <p role="alert">AIRK could not check or change activity hooks for {agentName(client)}.</p>)}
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
  return (
    <>
      {(showInventory || editor) && <Connections editor={editor} />}
      {!editor && <ConnectCard />}
      <EndpointCard endpoint={endpoint} onReload={reload} />
      {personal}
      <details><summary>Manual setup</summary><ManualCard entries={manualEntriesOf(endpoint)} url={e?.url} /></details>
    </>
  );
}
