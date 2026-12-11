// SPDX-License-Identifier: Apache-2.0
import { contextScoringLines } from '../../vscode/src/scoringPresentation';
import type { JSX } from 'preact';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import type { BrowserPreview, BrowserTurnAddress, EditMode, HistoryDraft, PermissionChange, PermissionLevel, PermissionReview, Omission, VisibleSkill, WorkbenchSnapshotWarning, WorkbenchTurnSnapshot } from '../../contracts-gen/i3';
import { browserId, evidenceText, textBytes, type ContextItem } from '../../ui/src/workbench/composeDraft';
import type { KnownSpace } from './recordBrowser';
import { activityInstructions, baseInstruction, visibleInstruction } from '../../ui/src/workbench/instructions';
import { callProject } from './api';
import { ComposerContext } from './ComposerContext';
import { AgentRecovery } from './AgentRecovery';
import { workbench } from './graphicalWorkbench';
import { TurnActivity } from './TurnActivity';
import { freezeContext, turnState, type FrozenContext } from '../../ui/src/workbench/turnActivity';
import { reportRoot } from '../../ui/src/workbench/runReview';
import { agentDestination, agentDisplayName, conversationRoots } from '../../ui/src/workbench/roleSurface';
import { frozenAttachmentRows } from '../../ui/src/workbench/roleReview';
import { indexedVersion, type WriteAccess } from '../../ui/src/workbench/search';
import { createNameResolver } from '../../ui/src/nameResolver';
import { presentError } from '../../ui/src/errorCatalog';
import { workbenchPresentation } from './WorkbenchPresentation';
import type { WorkbenchTab } from '../../ui/src/workbench/shell';
import { composerApi, type ComposerClient } from './composerApi';
import { appendEvent, emptyTranscript, streamTurn, turnSettled, WorkbenchStreamGap } from './composeEvents';
import { composerIndexes, projectSelection } from './projectSpace';
import { snapshotNotice, snapshotWarningText } from '../../ui/src/workbench/disposition';

const MODE_LABELS: Record<EditMode, string> = {
  full_access: 'Full access',
  ask_before_editing: 'Ask before editing',
  read_only: 'Read only',
  automatic: 'Edit automatically',
};
const message = (error: unknown, fallback: string) => error instanceof Error ? error.message : fallback;

function workbenchRefusal(code: string): string {
  switch (code) {
    case 'workbench_send_claim_expired': return 'This Send expired before it started. Preview again.';
    case 'workbench_publication_unverified': return 'Could not confirm the selected indexes are current. Try again.';
    case 'workbench_scope_changed': return 'The Workbench scope changed after Preview. Preview again before Send.';
    case 'workbench_codex_import_timeout': return 'Codex is waiting for its local session import. Wait for it to finish before sending again.';
    case 'workbench_codex_startup_unavailable': return 'Codex did not finish starting. Check the CLI before sending again.';
    case 'workbench_antigravity_startup_timeout': return 'Antigravity did not finish starting within 45 seconds. Workbench did not send your message. Run agy in the working folder to check startup, then preview and send again.';
    case 'workbench_client_not_signed_in': return 'The selected client is not signed in. Use its login command in the client list.';
    case 'workbench_client_auth_unavailable': return 'Could not verify sign-in for the selected client.';
    case 'workbench_help_read_only_unavailable': return 'The selected client could not verify the Help-only tool policy.';
    case 'workbench_help_api_key_required': return 'Claude Help chat requires an Anthropic API key. API usage may be billed.';
    case 'workbench_help_scope_refused': return 'Help chat requires a fresh read-only turn without project context.';
    default: {
      const problem = presentError({ code }, { action: 'this agent turn', dispatch: 'not-sent' });
      return problem.message + ' ' + problem.nextStep;
    }
  }
}

function Preview(props: { history: HistoryDraft[]; value: BrowserPreview; client: ComposerClient; items: ContextItem[]; prompt: string; instruction: VisibleSkill | null; project: KnownSpace; help: boolean }): JSX.Element {
  const { outcome, binding } = props.value;
  const folders = props.help ? ['Release guides'] : composerIndexes(props.project).map(member => member.name);
  const names = createNameResolver(props.project.members.map(member => ({ kind: 'index', id: member.id, name: member.name, folder: member.roots[0]?.path })));
  const items = new Map(props.items.map(item => [item.evidence.id, item]));
  const attached = outcome.status === 'ready' ? frozenAttachmentRows(outcome.attachment_utf8) : undefined;
  const included = outcome.status === 'ready' ? outcome.receipt.included_item_ids : [];
  const omissions: Omission[] = outcome.status === 'ready' ? outcome.receipt.omissions : outcome.omissions;
  const omitted = (item: Omission) => item.reason === 'secret_redaction'
    ? 'Sensitive content · ' + (item.secret_rule ?? 'redacted').replaceAll('_', ' ')
    : (items.get(item.item_id)?.title ?? 'Context item') + (item.reason === 'budget' ? ' · Outside the attachment budget' : ' · Removed');
  return <section class="panel wb-compose-preview" aria-label="Outgoing preview">
    <h2>Outgoing preview</h2>
    <h3>Message</h3><pre class="wb-compose-text">{props.prompt}</pre>
    {contextScoringLines(props.value.screen_context_scoring, id => items.get(id)?.title).map(line => <p key={line}>{line}</p>)}
    <dl>
      <dt>Destination</dt><dd>{binding.destination}</dd>
      <dt>Can read</dt><dd>{folders.join(', ') || 'No readable folders'}</dd>
      <dt>Working folder</dt><dd><code>{binding.working_directory}</code></dd>
      {binding.intended_write_folder ? <>
        <dt>Intended write folder</dt><dd><code>{binding.intended_write_folder}</code></dd>
      </> : null}
      <dt>Editing</dt><dd>{MODE_LABELS[binding.effective_edit_mode]}</dd>
      <dt>Billing</dt><dd>Unknown</dd>
      <dt>Attachment</dt><dd>{outcome.status === 'ready'
        ? outcome.receipt.attachment_bytes + ' bytes of ' + outcome.receipt.attachment_budget_bytes
        : (outcome.required_bytes ?? 'Unknown') + ' bytes required of ' + (outcome.attachment_budget_bytes ?? 'unknown')}</dd>
    </dl>
    {binding.intended_write_folder && !props.client.writeRootEnforced ? <p>This client can write elsewhere.</p> : null}
    {outcome.status === 'ready' && !outcome.attachment_utf8 ? <p>No attachment will be sent.</p> : null}
    {!props.help && workbenchPresentation.TechnicalDetails({ value: props.value, filename: 'airk-outgoing-preview.json' })}
    {props.history.length > 0 && <section aria-label="Curated history"><h3>Curated history · {props.history.length} messages</h3>
      {props.history.map((row,index)=><div key={index}><strong>{row.entry.role}</strong><pre class="wb-compose-text">{row.entry.text}</pre></div>)}</section>}
    {props.instruction ? <details><summary>Outgoing instructions</summary>
      <pre class="wb-compose-text">{props.instruction.text}</pre>
    </details> : null}
    {outcome.status === 'blocked' ? <p role="alert">{outcome.reason === 'oversized_pins'
      ? 'Pinned items exceed the attachment budget. Trim or unpin an item to prepare again.'
      : 'The draft could not be prepared. Check the selected sources and preview again.'}</p> : null}
    {included.length ? <><h3>Included context</h3><ul aria-label="Included context">{included.map((id, position) => {
      const item = items.get(id);
      const origin = item?.evidence.origin;
      const notice = snapshotNotice(props.value.evidence_warnings?.find(warning => warning.item_id === id)?.status);
      return <li key={id}>
        <strong>{item?.title ?? 'Context item'}</strong>
        {notice && <span class="wk-badge wk-pending">{notice}</span>}
        {origin ? 'screen_context' in origin ? <>
          {' · From this screen'}
        </> : <>
          {' · ' + names.resolve('index', origin.index_id).label + ' · ' + origin.source_relative_path}
          {' · ' + indexedVersion(origin.publication.token)}
        </> : null}
        {attached?.length === included.length && attached[position] && <pre class="wb-compose-text">{attached[position].text}</pre>}
      </li>;
    })}</ul></> : null}
    {omissions.length ? <><h3>Omissions</h3><ul>{omissions.map(item =>
      <li key={item.item_id}>{omitted(item)}</li>)}</ul></> : null}
  </section>;
}

export function BrowserComposer(props: {
  scopeKey?: string; project: KnownSpace; conversationId?: string; visible: boolean; items: ContextItem[]; onContext(item: ContextItem): void;
  reportTurn?(report?: import('../../ui/src/workbench/runReview').TurnReport):void;
  localSelection?: import('../../ui/src/workbench/roleReview').SelectionCoverage;
  reportAccess?(value:WriteAccess):void; attachSource?():void; reviewSummary?:string; caseActivity?:JSX.Element;
  inspectPacket?(value: BrowserPreview | undefined, prompt?: string):void; packetOpen?:boolean; editSelection?:number;
}): JSX.Element {
  const { project, items } = props;
  const [tab, setTab] = useState<WorkbenchTab>('Conversation');
  const [curating, setCurating] = useState(false);
  const [inspectPreview, setInspectPreview] = useState(false);
  const [history, setHistory] = useState<HistoryDraft[]>([]);
  const sentPrompt = useRef('');
  const sentAgent = useRef('Agent');
  const sentWork = useRef<{click:string;folder:string}>();
  const sentPacket = useRef<FrozenContext>();
  const historyScope = useRef<string>();
  const selectedScope = props.scopeKey ?? JSON.stringify([project.id,project.namespace,project.revision,project.state,project.members,project.truncated]);
  const liveScope = useRef(selectedScope);
  const scopeEpoch = useRef(0);
  liveScope.current = selectedScope;
  const editor = useRef<HTMLDetailsElement>(null);
  function editContext() {
    if (editor.current) {
      editor.current.open = true;
      editor.current.querySelector('summary')?.focus();
    }
  }
  useLayoutEffect(() => { if (props.editSelection) { setTab('Context'); editContext(); } }, [props.editSelection]);
  const capturedTurn = useRef<string>();
  const [conversation] = useState(() => props.conversationId ?? browserId());
  const [prompt, setPrompt] = useState('');
  const [includeBase, setIncludeBase] = useState(true);
  const [activity, setActivity] = useState('');
  const selectedActivity = activityInstructions.find(row => row.name === activity);
  const helpChat = activity === 'Help chat';
  const instruction = visibleInstruction(!helpChat && includeBase, selectedActivity);
  const [context, setContext] = useState(true);
  const indexes = composerIndexes(project);
  const folders = [...new Set(indexes.flatMap(index => index.roots.filter(root => !root.missing).map(root => root.path)))];
  const [folder, setFolder] = useState(folders[0] ?? '');
  const [helper, setHelper] = useState<Awaited<ReturnType<ReturnType<typeof composerApi>['capabilities']>>>();
  const [clientId, setClientId] = useState('');
  const [edit, setEdit] = useState<EditMode>('ask_before_editing');
  const [permission, setPermission] = useState<PermissionReview>();
  const permissionTicket = useRef(0);
  const effectiveEdit = helpChat ? 'read_only' : edit;
  const [problem, setProblem] = useState('');
  const [hint, setHint] = useState('');
  const [preview, setPreview] = useState<BrowserPreview>();
  const [snapshotWarnings, setSnapshotWarnings] = useState<WorkbenchSnapshotWarning[]>([]);
  const [address, setAddress] = useState<BrowserTurnAddress>();
  const [transcript, setTranscript] = useState(emptyTranscript);
  const [recordedClick,setRecordedClick] = useState<string>();
  const [checkingClients, setCheckingClients] = useState(false);
  const [observe, setObserve] = useState(0);
  const [busy, setBusy] = useState(false);
  const locked = useRef(false), revision = useRef(0), mounted = useRef(true);
  const currentTurn = useRef<BrowserTurnAddress>();
  const stopping = useRef<BrowserTurnAddress>();
  const submittedPermissions = useRef(new Set<string>());
  const api = useMemo(() => composerApi(project.id, callProject), [project.id]);
  const client = helper?.clients.find(candidate => candidate.id === clientId);
  const phase = transcript.turn?.phase;
  const failure = transcript.turn?.agent_failure;
  const inFlight = Boolean(address && (failure ? !turnSettled(transcript.turn) : phase !== 'terminal'));
  const keptHistory = helpChat ? [] : history.filter(row=>row.choice==='keep');
  const historyBytes = keptHistory.reduce((size,row)=>size+textBytes(row.entry.text),0);
  const ready = Boolean(historyBytes <= 16_384 && prompt.trim() && textBytes(prompt) <= 8192 && client && (helpChat || client.modes.includes(effectiveEdit)) && folders.includes(folder));

  useEffect(() => { props.reportAccess?.({folder,enforced:client?.writeRootEnforced ?? false, readOnly:(!!client || helpChat) && effectiveEdit==='read_only'}); }, [folder,client?.writeRootEnforced,client?.id,effectiveEdit,helpChat]);
  useEffect(() => {
    if (phase !== 'terminal' || !address || historyScope.current !== selectedScope || capturedTurn.current === address.click_id) return;
    capturedTurn.current = address.click_id;
    const entries: HistoryDraft[] = [];
    if (sentPrompt.current) entries.push({choice:'exclude',entry:{role:'user',text:sentPrompt.current}});
    if (transcript.text) entries.push({choice:'exclude',entry:{role:'assistant',text:transcript.text}});
    setHistory(prior=>[...prior,...entries].slice(-32));
  },[address,phase,transcript.text]);

  useLayoutEffect(() => {
    const turn = transcript.turn;
    const completed = turn && sentWork.current?.click===turn.receipt.click_id && turn.phase==='terminal' && turn.terminal_kind==='completed' && !transcript.gap && address && turn.receipt.click_id===address.click_id
      && turn.receipt.conversation_id===address.conversation_id && historyScope.current===selectedScope && transcript.text;
    props.reportTurn?.(completed ? {scope:selectedScope,click:address.click_id,text:transcript.text,agent:sentAgent.current,root:reportRoot(project.members,sentWork.current?.folder)} : undefined);
    return () => props.reportTurn?.(undefined);
  },[phase,address,transcript.turn,transcript.gap,transcript.text,selectedScope,project.members,props.reportTurn]);

  function invalidate() {
    revision.current++;
    setPreview(undefined);
    setSnapshotWarnings([]);
    props.inspectPacket?.(undefined);
  }
  const priorScope = useRef(selectedScope);
  useLayoutEffect(() => {
    if (priorScope.current === selectedScope) return;
    priorScope.current = selectedScope;
    scopeEpoch.current++;
    permissionTicket.current++;
    setPermission(undefined);
    setHistory([]);
    setCurating(false);
    historyScope.current = undefined;
    sentPacket.current = undefined;
    sentWork.current = undefined;
    setRecordedClick(undefined);
    sentPrompt.current = '';
    setTranscript(emptyTranscript);
    setHelper(undefined);
    setClientId('');
    setFolder(folders[0] ?? '');
    setCheckingClients(false);
    setProblem('');
    setHint('');
    if (!currentTurn.current || phase === 'terminal') {
      currentTurn.current = undefined;
      setAddress(undefined);
      setTranscript(emptyTranscript);
    }
  }, [selectedScope]);
  useLayoutEffect(() => { invalidate(); }, [selectedScope, items, props.visible]);
  useLayoutEffect(() => () => { mounted.current = false; revision.current++; }, []);

  function choose(next?: ComposerClient) {
    invalidate();
    permissionTicket.current++;
    setClientId(next?.id ?? '');
    const choice = next?.id === clientId && permission?.requested.source === 'draft'
      && next.permission?.policy.settings_revision === permission.policy.settings_revision ? { ...permission, action_token: next?.permission?.action_token } : next?.permission;
    setPermission(choice);
    setEdit(choice?.effective ?? (next?.modes.includes('automatic') ? 'automatic'
      : next?.modes.includes('ask_before_editing') ? 'ask_before_editing' : 'read_only'));
  }

  function changePermission(draft?: PermissionLevel, change?: PermissionChange) {
    if (!permission || locked.current || inFlight) return;
    const ticket = ++permissionTicket.current;
    invalidate();
    void action(async () => {
      const saved = change ? await api.updatePermission(permission, change) : undefined;
      let next = saved ?? await api.reviewPermission(permission.policy.agent, draft);
      if (change && (change.action === 'acknowledge_full_access' || change.action === 'revoke_full_access')
          && permission.requested.source === 'draft') next = await api.reviewPermission(permission.policy.agent, permission.requested.level);
      if (!mounted.current || ticket !== permissionTicket.current) return;
      if (saved) setHelper(current => current ? {...current, clients: current.clients.map(row =>
        row.id === saved.policy.agent ? {...row, permission: saved} : row)} : current);
      setPermission(next);
      setEdit(next.effective ?? 'read_only');
    });
  }

  async function checkClients() {
    const current = () => mounted.current && selectedScope === liveScope.current;
    setCheckingClients(true);
    setProblem('');
    invalidate();
    try {
      const value = await api.capabilities();
      if (!current()) return;
      setHelper(value);
      choose(value?.clients.find(candidate => candidate.id === clientId && candidate.modes.length > 0)
        ?? value?.clients.find(candidate => candidate.modes.length > 0));
    } catch (error) {
      if (current()) {
        setHelper(undefined);
        setProblem(message(error, 'The project helper could not be checked.'));
      }
    } finally {
      if (current()) setCheckingClients(false);
    }
  }

  useEffect(() => {
    if (!address || !props.visible || historyScope.current !== selectedScope) return;
    const stop = new AbortController();
    const hide = () => stop.abort();
    window.addEventListener('pagehide', hide);
    void (async () => {
      const result = await api.read(address);
      if (stop.signal.aborted) return;
      setRecordedClick(result.turn.recording_address ? address.click_id : undefined);
      setTranscript(previous => {
        const next = result.events.reduce(appendEvent, previous);
        return { ...next, turn: result.turn, gap: next.gap || result.gap,
          permissions: result.turn.phase === 'terminal' ? [] : next.permissions };
      });
      const shouldContinue = (turn: WorkbenchTurnSnapshot) => turn.agent_failure
        ? !turnSettled(turn) && turn.stop_status !== 'stop_unconfirmed'
        : turn.phase !== 'terminal' && turn.phase !== 'uncertain';
      if (!shouldContinue(result.turn)) return;
      await streamTurn(project.id, address, result.turn.receipt.owner_id, stop.signal, event => {
        setTranscript(previous => appendEvent(previous, event));
        return event.kind !== 'turn' || shouldContinue(event.turn);
      }, turn => {
        setTranscript(previous => ({ ...previous, turn, permissions: turn.phase === 'terminal' ? [] : previous.permissions }));
        return shouldContinue(turn);
      });
    })().catch(error => {
      if (stop.signal.aborted) return;
      if (error instanceof Error && ['workbench_codex_import_timeout', 'workbench_codex_startup_unavailable',
          'workbench_antigravity_startup_timeout', 'workbench_client_not_signed_in',
          'workbench_client_auth_unavailable', 'workbench_help_read_only_unavailable'].includes(error.message)) {
        currentTurn.current = undefined;
        setAddress(undefined);
        setProblem(workbenchRefusal(error.message));
      } else {
        if (error instanceof WorkbenchStreamGap) setTranscript(previous => ({ ...previous, gap: true }));
        setHint('Live replies paused. Check turn status to catch up.');
      }
    });
    return () => { stop.abort(); window.removeEventListener('pagehide', hide); };
  }, [address, api, observe, selectedScope, props.visible]);

  async function action(work: () => Promise<void>) {
    if (locked.current) return;
    locked.current = true;
    setBusy(true);
    setProblem('');
    try { await work(); }
    catch (error) {
      if (mounted.current) {
        const detail = message(error, 'The helper request failed.');
        const code = /^(workbench_[a-z0-9_]+)$|\((workbench_[a-z0-9_]+)\)$/.exec(detail);
        setProblem(code ? workbenchRefusal(code[1] || code[2]) : detail);
      }
    }
    finally {
      locked.current = false;
      if (mounted.current) setBusy(false);
    }
  }

  function prepare() {
    if (!props.visible || !client || !helper || !ready || inFlight || locked.current) return;
    invalidate();
    const ticket = revision.current;
    const check = () => { if (!mounted.current || ticket !== revision.current) throw Error('The draft changed. Prepare a new preview.'); };
    void action(async () => {
      const selection = projectSelection(project, indexes.map(index => index.id).sort());
      const next = await api.prepare(selection, conversation, browserId(), client, folder, effectiveEdit, helper.generation,
        { permissionRevision: permission?.policy.settings_revision, prompt, context: !helpChat && context, skill: instruction, history:keptHistory, evidence: helpChat ? [] : items.map(item => item.evidence) }, check);
      setPreview(next);
      setInspectPreview(true);
    });
  }

  function send() {
    if (!client || (!helpChat && permission?.acknowledgement_required) || !props.visible || !preview || preview.outcome.status !== 'ready' || !preview.click_id
        || helper?.generation !== preview.owner_generation || !ready || inFlight || locked.current) return;
    const exact: BrowserTurnAddress = {
      owner_generation: preview.owner_generation, conversation_id: conversation, click_id: preview.click_id,
    };
    const frozen = freezeContext(preview, exact);
    const workingDirectory = preview.binding.working_directory;
    const sendingEpoch = scopeEpoch.current, sendingRevision = revision.current;
    void action(async () => {
      setHint('');
      let sent;
      try { sent = await api.send(exact, snapshotWarnings.length > 0); } catch { sent = { status: 'unknown' as const }; }
      if (!mounted.current) return;
      if (sent.status === 'snapshot_warning') {
        if (sendingRevision === revision.current && sendingEpoch === scopeEpoch.current) setSnapshotWarnings(sent.sources);
        return;
      }
      if (sendingRevision === revision.current) invalidate();
      if (sent.status === 'refused') { setProblem(workbenchRefusal(sent.code)); return; }
      const sameScope = sendingEpoch === scopeEpoch.current && selectedScope === liveScope.current;
      historyScope.current = sameScope ? selectedScope : undefined;
      sentPacket.current = sameScope ? frozen : undefined;
      sentWork.current = sameScope && !helpChat ? {click:exact.click_id,folder:workingDirectory} : undefined;
      sentPrompt.current = sameScope ? prompt : '';
      sentAgent.current = agentDisplayName(client.id);
      setRecordedClick(undefined);
      setTranscript(emptyTranscript);
      submittedPermissions.current.clear();
      currentTurn.current = exact;
      setAddress(exact);
      if (sameScope) setTab('Conversation');
      if (sent.status === 'unknown') setHint('Send is unconfirmed. Check the current turn status.');
    });
  }

  function answer(permissionId: string, choiceId: string) {
    if (!props.visible || !inFlight || !address || historyScope.current !== selectedScope || locked.current || submittedPermissions.current.has(permissionId)) return;
    submittedPermissions.current.add(permissionId);
    void action(async () => {
      await api.decide({ ...address, permission_id: permissionId, choice_id: choiceId });
      if (mounted.current) setHint('The helper received your permission answer.');
    });
  }

  async function stop() {
    if (!props.visible || !inFlight || !address || stopping.current === address) return;
    stopping.current = address;
    try {
      const result = await api.stop(address);
      if (!mounted.current || currentTurn.current !== address) return;
      setTranscript(previous => ({ ...previous, turn: result.turn, permissions: result.turn.phase === 'terminal' ? [] : previous.permissions }));
      setObserve(value => value + 1);
    } catch (error) {
      if (mounted.current && currentTurn.current === address) setProblem(message(error, 'Stop could not be confirmed.'));
    } finally {
      if (stopping.current === address) stopping.current = undefined;
    }
  }

  const agent = client ? agentDisplayName(client.id) : '';
  const clientPicker = <div class="wb-compose-controls wk-client-picker"><label><span class="wk-sr">Agent client</span><select data-help-action="client" value={clientId} disabled={busy || inFlight || !helper?.clients.length}
        onChange={event => choose(helper?.clients.find(candidate => candidate.id === event.currentTarget.value))}>
        <option value="">Choose a client</option>
        {helper?.clients.map(candidate => <option key={candidate.id} value={candidate.id} disabled={!candidate.modes.length}>
          {agentDisplayName(candidate.id)}
        </option>)}
      </select></label></div>;
  const included = items.filter(item => !item.evidence.removed);
  const publishedBytes = preview?.outcome.status === 'ready' ? preview.outcome.receipt.attachment_bytes : undefined;
  const readOnly = effectiveEdit === 'read_only' && (!!client || helpChat);
  const boundary = readOnly ? 'Read-only turn.' : folder && client ? (client.writeRootEnforced ? 'Client enforces the write boundary.' : 'This client can write elsewhere.') : '';
  const writeAccess = {folder,enforced:client?.writeRootEnforced ?? false,readOnly};
  const roots = project.members.flatMap(member => member.roots.filter(root => !root.missing).map(root => ({
    id: member.id + '/' + root.id, path: root.path, name: member.roots.length === 1 ? member.name : root.path,
  })));
  const { writeName } = conversationRoots(roots, writeAccess);
  const sourceBytes = included.reduce((sum,item)=>sum+textBytes(evidenceText(item.evidence)),0);
  const measured = publishedBytes !== undefined ? publishedBytes.toLocaleString()+' bytes' : sourceBytes.toLocaleString()+' source bytes';
  const permissionControls = helpChat ? <p>Read only. Release documentation only. Claude API usage may be billed.</p> : permission ? <fieldset disabled={busy || inFlight}>
        <legend>Agent permissions</legend>
        <label>Editing<select data-help-action="permission-level" value={permission.requested.level} onChange={event => {
          const level = event.currentTarget.value;
          if (level === 'full_access' || level === 'automatic' || level === 'ask_before_editing') changePermission(level);
        }}>{(['full_access', 'automatic', 'ask_before_editing'] as const).map(level =>
          <option key={level} value={level}>{MODE_LABELS[level]}</option>)}</select></label>
        <p>Source: {permission.requested.source}. Effective: {permission.effective ? MODE_LABELS[permission.effective] : 'Unavailable'}.</p>
        <button type="button" onClick={() => changePermission(undefined, { action: 'save', level: permission.requested.level })}>Save for this agent</button>
        {permission.policy.saved_level && <button type="button" onClick={() => changePermission(undefined, { action: 'clear' })}>Clear saved level</button>}
        {permission.acknowledgement_required && <><p>{permission.warning}</p><button type="button"
          onClick={() => changePermission(undefined, { action: 'acknowledge_full_access' })}>I acknowledge the Full access risk</button></>}
        {permission.policy.full_access_acknowledged && <button type="button" onClick={() => changePermission(undefined, { action: 'revoke_full_access' })}>Revoke Full access acknowledgement</button>}
      </fieldset> : <label>Editing<select data-help-action="edit-mode" value={edit} disabled={busy || inFlight || !client}
        onChange={event => { const mode = client?.modes.find(value => value === event.currentTarget.value); if (mode) { setEdit(mode); invalidate(); } }}>
        {client?.modes.filter(mode => mode !== 'full_access').map(mode => <option key={mode} value={mode}>{MODE_LABELS[mode]}</option>)}
      </select></label>;
  const permissionLabel = permission?.effective ? MODE_LABELS[permission.effective] : MODE_LABELS[effectiveEdit];
  const boundaryInfo = workbench.Boundaries({
    access: writeAccess, roots, client: !!client, help: helpChat,
    permission: client && <details class="wk-permissions" open={!!permission?.acknowledgement_required && !helpChat}>
      <summary>{helpChat ? 'Read only' : permissionLabel}{!helpChat && permission?.acknowledgement_required ? ' · Risk acknowledgement required' : ''}</summary>{permissionControls}
    </details>,
  });
  const contextEditor = <>{!helpChat ? <ComposerContext enabled={context} disabled={busy || inFlight} items={items}
      onEnabled={value => { setContext(value); invalidate(); }}
      onChange={item => { props.onContext(item); invalidate(); }} /> : null}</>;
  const summary = workbench.Summary(agent, activity, context ? included.length + ' selected items' : 'Excluded',
    publishedBytes === undefined ? 'Preview to measure the attachment' : publishedBytes + ' bytes', !address);
  const turnControls = <div class="wb-actions wk-turn-secondary">
        <button type="button" class="secondary" disabled={busy} data-help-action="check-turn" onClick={() => { setHint(''); setObserve(value => value + 1); }}>Check turn status</button>
        <button type="button" disabled={!inFlight} data-help-action="stop-turn" onClick={stop}>Stop</button>
      </div>;
  const showActivity = address && transcript.turn && historyScope.current === selectedScope
    && (tab === 'Conversation' || tab === 'Tool activity');
  const permissionPrompt = inFlight && transcript.permissions.length ? <section class="wk-permission" aria-label="Permission request" aria-live="polite">
      <h3>Permission requested</h3>
      {transcript.permissions.map(permission => <div key={permission.permission_id}>
        <p>{permission.action}</p>
        {permission.target_path ? <p>Target <code>{permission.target_path}</code></p> : null}
        {permission.outside_write_root ? <p>The target is outside the intended write folder.</p> : null}
        <div class="wb-actions">{permission.options.filter(option => option.choice_id === 'allow' || option.choice_id === 'deny')
          .map(option => <button type="button" key={option.choice_id}
            disabled={busy || !inFlight || submittedPermissions.current.has(permission.permission_id)}
            data-help-action="answer-permission" onClick={() => answer(permission.permission_id, option.choice_id)}>{option.label}</button>)}</div>
      </div>)}
    </section> : null;
  const agentBody = <>{curating && <section aria-label="Curate messages">
    <h3>Curate messages</h3>{history.length ? history.map((row,index)=><label key={index}><input type="checkbox"
      checked={row.choice==='keep'} disabled={busy || inFlight} onChange={e=>{const kept=e.currentTarget.checked;
        setHistory(items=>items.map((item,i)=>i===index?{...item,choice:kept?'keep':'exclude'}:item));invalidate();}}/>
      {row.entry.role} · {row.entry.text}</label>) : <p>No completed messages in this draft.</p>}</section>}
    {tab === 'Conversation' && (!address || historyScope.current !== selectedScope) && (props.localSelection
      ? workbench.LocalSearch(props.localSelection) : summary)}
    {tab === 'Conversation' && address && historyScope.current === selectedScope &&
      workbench.ConversationMessage('user',sentPrompt.current,sentAgent.current)}
    {tab==='Context' && props.packetOpen && preview && <div class="wk-context-summary">
      <h3>You · message draft</h3><p>{prompt}</p>
      <h3>Agent destination</h3><p>{agentDestination(agent, preview.binding.destination)} · Billing unknown. Send sends the reviewed message and evidence to this destination.</p>
      <h3>Workbench session</h3><p>{keptHistory.length ? keptHistory.length+' curated messages in this turn.' : 'Fresh session. No prior messages selected.'}</p>
    </div>}
    <div hidden={tab !== 'Context' || props.packetOpen}><h3>Context for the next message</h3>
      <p>{included.length} items you added{included.length && included.every(item=>!('screen_context' in item.evidence.origin)) ? ' from search' : ''} · {preview?.outcome.status==='ready' ? preview.outcome.receipt.attachment_bytes.toLocaleString()+' of '+preview.outcome.receipt.attachment_budget_bytes.toLocaleString()+' bytes' : measured} · <button type="button" class="wk-link" onClick={editContext}>Edit</button></p>
      {workbench.ContextItems(items, editContext, item => {
      const {origin} = item.evidence;
      return 'screen_context' in origin ? 'Screen' : project.members.find(member=>member.id===origin.index_id)?.name ?? 'Indexed source';
    })}<details ref={editor} class="wk-edit-context"><summary>Edit context</summary>{contextEditor}</details></div>
    {tab === 'Tool activity' && props.caseActivity}
    {tab === 'Tool activity' && !props.caseActivity && !address && <p>No agent has run for this view.</p>}
    {address ? <section aria-label="Current turn">
      <h2 class={tab==='Conversation'?'wk-sr':''}>Current turn</h2>
      <p role="status">{transcript.turn ? turnState(transcript.turn) : historyScope.current !== selectedScope ? 'Turn started in a previous scope. Stop is available.' : 'Checking turn status…'}</p>
      {hint ? <p role="status">{hint}</p> : null}
      {failure && historyScope.current === selectedScope ? <section aria-label="Agent feedback">
        <h3>{{folder_trust:'Folder trust',permission:'Permission',sign_in:'Sign-in or account',
          usage_limit:'Usage limit',configuration:'Configuration',agent_error:'Agent error',
          exit_without_diagnostic:'Agent stopped without a diagnostic'}[failure.reason]}</h3>
        <p>{failure.message}</p>
        <AgentRecovery failure={failure} />
        {phase === 'uncertain' ? <p>The previous turn may have run. Check its activity before approving another Send.</p> : null}
        <button type="button" disabled={busy || !ready || inFlight} onClick={prepare}>Retry</button>
      </section> : null}
      {transcript.gap ? <p role="status">Some earlier reply output is unavailable.</p> : null}
      {historyScope.current === selectedScope && workbench.ConversationMessage('assistant',transcript.text,sentAgent.current)}
      {showActivity ? <TurnActivity key={JSON.stringify([selectedScope,address.owner_generation,address.conversation_id,address.click_id,observe,phase])}
        project={project} address={address} refresh={String(observe)+'/'+phase} packet={sentPacket.current} controls={turnControls}/>
        : turnControls}
    </section> : null}
    {tab==='Conversation' && props.reviewSummary && <article class="wk-chat-message"><strong>Workbench · review draft</strong><p>{props.reviewSummary}</p></article>}
    {preview && client && <details class="wk-preview-inspector" open={inspectPreview} onToggle={e=>setInspectPreview(e.currentTarget.open)}>
      <summary>Outgoing preview · {preview.outcome.status === 'ready' ? 'Ready to send' : 'Blocked'}</summary>
      {preview.outcome.status === 'ready' && props.inspectPacket && <button type="button" data-help-action="open-packet"
        onClick={()=>{props.inspectPacket?.(preview,prompt);setTab('Context');setInspectPreview(false);}}>Inspect packet in workspace</button>}
      <Preview history={keptHistory} value={preview} client={client} items={items} prompt={prompt} instruction={instruction} project={project} help={helpChat}/>
    </details>}
    {problem && <p role="alert">{problem}</p>}
  </>;
  const draft = workbench.Composer({
    prompt: <><label><span class="wk-sr">Message</span><textarea placeholder={'Message '+(agent || 'the agent')+' about this screen…'} data-help-action="message" rows={1} value={prompt} disabled={busy || inFlight}
        onInput={event => { setPrompt(event.currentTarget.value); invalidate(); }} /></label>
      {textBytes(prompt) > 8192 ? <p role="alert">The message exceeds 8,192 bytes.</p> : null}
    </>,
    context: <label><input type="checkbox" checked={context} disabled={helpChat || busy || inFlight}
      onChange={event => { setContext(event.currentTarget.checked); invalidate(); }} /> Send screen context</label>,
    bytes: measured, edit: () => setTab('Context'), attach: props.attachSource,
    instructions: <details><summary>Client, folder and instructions</summary>
      {helper && <ul class="wk-client-status" aria-label="Installed agent status">{helper.clients.map(candidate=>
        <li key={candidate.id}>{agentDisplayName(candidate.id)} · {candidate.statusLabel || candidate.version}</li>)}</ul>}
      {checkingClients ? <p role="status">Checking client sign-in…</p> : null}
    {helper === null ? <p role="status">Agent chat needs a local Workbench session for {project.name}. Open the project from the local AIRK command line, then check the available clients again.</p> : null}
    {helper && !helper.clients.some(candidate => candidate.modes.length) ? <p role="status">No configured client is available from this helper.</p> : null}
    <div class="wb-actions"><button type="button" class="secondary" disabled={busy || checkingClients}
      data-help-action="check-helper" onClick={checkClients}>Choose or refresh clients</button></div>
            <label>Working folder<select data-help-action="working-folder" value={folder} disabled={busy || inFlight}
        onChange={event => { setFolder(event.currentTarget.value); invalidate(); }}>
        <option value="">Choose a project folder</option>
        {folders.map(path => <option key={path} value={path}>{path}</option>)}
      </select></label>
      <fieldset disabled={busy || inFlight}>
      <legend>Outgoing instructions</legend>
      <label class="wb-disclosure"><input type="checkbox" data-help-action="base-instruction"
        disabled={helpChat} checked={!helpChat && includeBase} onChange={event => { setIncludeBase(event.currentTarget.checked); invalidate(); }} /> Include base instruction</label>
      {!helpChat && includeBase ? <pre class="wb-compose-text">{baseInstruction}</pre> : null}
      <label>Activity skill<select data-help-action="activity-skill" value={activity}
        onChange={event => { setActivity(event.currentTarget.value); invalidate(); }}>
        <option value="">None</option>
        {activityInstructions.map(row => <option key={row.name} value={row.name}>{row.name}</option>)}
      </select></label>
      {selectedActivity ? <pre class="wb-compose-text">{selectedActivity.text}</pre> : null}
    </fieldset>
    </details>,
    folder: <div class="wk-composer-scope"><span>{readOnly ? 'Read-only turn' : <>✎ {client?.writeRootEnforced?'Edits go to':'Intended folder'} · <strong title={folder}>{writeName || 'Choose a folder'}</strong></>}</span>
      <label title="Sub-agents are off for browser turns"><input type="checkbox" disabled/> Allow sub-agents</label></div>,
    permission: client ? 'Effective permission · ' + (helpChat ? 'Read only' : permissionLabel)
      + (!helpChat && permission?.acknowledgement_required ? ' · Risk acknowledgement required' : '') : '',
    boundary,
    actions: <>
    {keptHistory.length > 0 && <p class="wk-history-count">Curated history · {keptHistory.length} messages · {historyBytes.toLocaleString()} bytes</p>}
    {historyBytes > 16_384 && <p role="alert">Curated history exceeds 16,384 bytes. Exclude messages before preparing this turn.</p>}
    {snapshotWarnings.length > 0 && <p role="status">{snapshotWarningText(snapshotWarnings, id => indexes.find(index => index.id === id)?.name)}</p>}
    <div class="wb-actions wk-send-row">
      <button type="button" disabled={busy || inFlight} onClick={()=>{setPrompt(previous=>previous?previous+'\n\nCompare the available options and cite the evidence for each.':'Compare the available options and cite the evidence for each.');invalidate();}}>Propose Options</button>
      <button type="button" class="secondary" disabled={!ready || busy || checkingClients || inFlight} data-help-action="prepare-turn" onClick={prepare}>{snapshotWarnings.length ? 'Refresh preview' : 'Preview outgoing turn'}</button>
      <button type="button" disabled={(!helpChat && permission?.acknowledgement_required) || preview?.outcome.status !== 'ready' || !ready || busy || checkingClients || inFlight} data-help-action="send-turn" onClick={send}>{snapshotWarnings.length ? 'Send anyway' : 'Send'}</button>
    </div></>,
  });
  return <div class="wb-compose" id="project-chat">{workbench.Agent({
    picker: clientPicker, boundaries: boundaryInfo, active: tab, select: next=>{setTab(next);setInspectPreview(false);}, body: agentBody,
    curate:<button type="button" class="wk-curate" aria-expanded={curating} onClick={()=>setCurating(!curating)}>Curate messages</button>,
    permission: permissionPrompt, composer: draft, status: 'Agent access · '+(address ? (recordedClick===address.click_id?'Recorded activity':'Recording unavailable')+' · '+(transcript.turn ? turnState(transcript.turn) : 'Checking turn') : 'Recording starts with Send · No turn recorded'),
  })}</div>;
}
