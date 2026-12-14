// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import type { BrowserPreview, BrowserTurnAddress, EditMode, HistoryDraft, PermissionChange, PermissionLevel, PermissionReview, VisibleSkill, WorkbenchSnapshotWarning, WorkbenchTurnSnapshot } from '../../contracts-gen/i3';
import { browserId, composerReadiness, EDIT_LEVEL_LABELS, evidenceText, helperCommand, PERMISSION_SOURCE_LABELS, signInCommand, textBytes, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { agentState, type ConversationActivity, type ConversationCommand, type ConversationTab } from '../../ui/src/workbench/conversation';
import type { KnownSpace } from './recordBrowser';
import { activityInstructions, baseInstruction, visibleInstruction } from '../../ui/src/workbench/instructions';
import { callProject } from './api';
import { ComposerContext } from './ComposerContext';
import { AgentRecovery } from './AgentRecovery';
import { workbench } from './graphicalWorkbench';
import { useTurnActivity } from './TurnActivity';
import { freezeContext, turnState, type FrozenContext } from '../../ui/src/workbench/turnActivity';
import { reportRoot } from '../../ui/src/workbench/runReview';
import { AGENT_CATALOG } from '../../contracts-gen/i3.agent-catalog';
import { agentDisplayName } from '../../ui/src/workbench/roleSurface';
import type { WriteAccess } from '../../ui/src/workbench/search';
import { presentError } from '../../ui/src/errorCatalog';
import { composerApi, type ComposerClient, type TurnObservation } from './composerApi';
import { readableFolderPath } from './folderPicker';
import { copyCommand as copyText, workbenchPresentation } from './WorkbenchPresentation';
import { appendEvent, emptyTranscript, streamTurn, turnSettled, withTurn, WorkbenchStreamGap, type Transcript } from './composeEvents';
import { composerIndexes, projectSelection } from './projectSpace';
import { snapshotWarningText } from '../../ui/src/workbench/disposition';

export type OutgoingReview = {
  preview: BrowserPreview;
  prompt: string;
  history: HistoryDraft[];
  instruction: VisibleSkill | null;
  items: ContextItem[];
  stale: boolean;
};

const message = (error: unknown, fallback: string) => error instanceof Error ? error.message : fallback;

/** The levels of the Permission menu, from the most careful one that can edit. */
const LEVELS = ['ask_before_editing', 'automatic', 'full_access'] as const;
const MODES = ['ask_before_editing', 'automatic', 'read_only'] as const;
/** The agents that Workbench can start on this system, for the person who has none. */
const SUPPORTED_AGENTS = AGENT_CATALOG[navigator.platform.startsWith('Win') ? 'windows' : navigator.platform.startsWith('Mac') ? 'macos' : 'linux']
  .filter(agent => agent.launch_workbench).map(agent => agent.display_name).sort().join(', ').replace(/, ([^,]+)$/, ' or $1');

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

/** A refusal that names only its code becomes a sentence. */
function problemText(error: unknown, fallback: string): string {
  const detail = message(error, fallback);
  const code = /^(workbench_[a-z0-9_]+)$|\((workbench_[a-z0-9_]+)\)$/.exec(detail);
  return code ? workbenchRefusal(code[1] || code[2]) : detail;
}

/** The service names a refusal by its code. Anything else is a reply that never came. */
const refusalOf = (error: unknown): string | undefined => /^([a-z][a-z0-9_]+)$|\(([a-z][a-z0-9_]+)\)$/.exec(message(error, ''))?.slice(1).find(Boolean);

/** Refusals that the helper gives before it saves anything. After any other failure the change may have been saved. */
const UNCHANGED = ['workbench_permission_review_expired', 'settings_revision_changed'];

const ANSWER_ARRIVED = 'The helper received your permission answer.';
const ANSWER_LOST = 'Your answer did not reach the agent. Choose again.';
const ANSWER_UNCONFIRMED = 'Your answer could not be confirmed. Press Check turn status, or stop the turn.';

/** What a look at the turn found, with its place in the order of all that the page learns of the turn. */
type Look = TurnObservation & { at: number };

/** What was found, added to what was shown. A look that went out before a newer state was known does not replace that state. */
function withObservation(shown: Transcript, look: Look): Transcript {
  const next = look.events.reduce((rows, event) => appendEvent(rows, event), shown);
  return withTurn({ ...next, turn: shown.turn, at: shown.at, gap: next.gap || look.gap }, look.turn, look.at);
}

function blockedPreviewMessage(outcome: Extract<BrowserPreview['outcome'], { status: 'blocked' }>): string {
  if (outcome.reason === 'oversized_pins') {
    if (outcome.required_bytes != null && outcome.attachment_budget_bytes != null) {
      return `Pinned items need ${outcome.required_bytes.toLocaleString('en-US')} bytes and the limit is ${outcome.attachment_budget_bytes.toLocaleString('en-US')}. Trim or unpin an item, then preview again.`;
    }
    return 'Pinned items exceed the attachment limit. Trim or unpin an item, then preview again.';
  }
  if (outcome.reason === 'request_too_large') {
    return 'The outgoing message is too large to send. Shorten the message or trim evidence, then preview again.';
  }
  return 'The draft could not be prepared. Check the selected sources and preview again.';
}

export function BrowserComposer(props: {
  scopeKey?: string; project: KnownSpace; visible: boolean;
  /** The conversation is on view. Agents are checked the first time it is. */
  shown: boolean; items: ContextItem[]; onContext(item: ContextItem): void;
  reportTurn?(report?: import('../../ui/src/workbench/runReview').TurnReport):void;
  reportAccess?(value:WriteAccess):void; openAgents():void; openProfiles():void; reviewSummary?:string; caseActivity?:JSX.Element;
  reviewOpen?: boolean;
  /** The page beside the conversation. A preview that is ready after the person left it does not open. */
  place?: string;
  onReview?(update: OutgoingReview | undefined | ((previous: OutgoingReview | undefined) => OutgoingReview | undefined)): void;
  editSelection?: number;
  collapse?(): void;
  /** Reports what waits here, for the collapsed Chat button and project switching. */
  onWaiting?(waiting: { draft: boolean; permission: boolean; message: boolean; items: number; runningAgent?: string }): void;
}): JSX.Element {
  const { project, items } = props;
  const [tab, setTab] = useState<ConversationTab>('Conversation');
  const [curating, setCurating] = useState(false);
  const [history, setHistory] = useState<HistoryDraft[]>([]);
  const sentPrompt = useRef('');
  const sentAgent = useRef('Agent');
  const sentWork = useRef<{click:string;folder:string}>();
  const sentPacket = useRef<FrozenContext>();
  const historyScope = useRef<string>();
  const selectedScope = props.scopeKey ?? JSON.stringify([project.id,project.namespace,project.revision,project.state,project.members,project.truncated]);
  const liveScope = useRef(selectedScope);
  // A person who leaves a page and comes back is on another visit, also when the address is the same.
  const livePlace = useRef(props.place), visit = useRef(0);
  if (livePlace.current !== props.place) {
    livePlace.current = props.place;
    visit.current++;
  }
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
  const [conversation] = useState(browserId);
  const [prompt, setPrompt] = useState('');
  const [includeBase, setIncludeBase] = useState(true);
  const [activity, setActivity] = useState('');
  const selectedActivity = activityInstructions.find(row => row.name === activity);
  const helpChat = activity === 'Help chat';
  const instruction = visibleInstruction(!helpChat && includeBase, selectedActivity);
  const instructionsLabel = helpChat ? 'None' : [!helpChat && includeBase ? 'Base instruction' : '', selectedActivity?.name ?? ''].filter(Boolean).join(', ') || 'None';
  const [context, setContext] = useState(true);
  const indexes = composerIndexes(project);
  const folders = [...new Set(indexes.flatMap(index => index.roots.filter(root => !root.missing).map(root => root.path)))];
  const [folder, setFolder] = useState(folders[0] ?? '');
  const [helper, setHelper] = useState<Awaited<ReturnType<ReturnType<typeof composerApi>['capabilities']>>>();
  const [clientId, setClientId] = useState('');
  const [edit, setEdit] = useState<EditMode>('ask_before_editing');
  const [permission, setPermission] = useState<PermissionReview>();
  const permissionTicket = useRef(0), checkTicket = useRef(0);
  /** The agents whose saved permission is not known, each with the last check of the agents that was made before that. */
  const [unknownPermissions, setUnknownPermissions] = useState<ReadonlyMap<string, number>>(new Map());
  /** The agents whose permission was changed here, in order. */
  const permissionChanges = useRef<string[]>([]);
  const effectiveEdit = helpChat ? 'read_only' : edit;
  const [problem, setProblem] = useState('');
  const [hint, setHint] = useState('');
  const [preview, setPreview] = useState<BrowserPreview>();
  const [snapshotWarnings, setSnapshotWarnings] = useState<WorkbenchSnapshotWarning[]>([]);
  const [address, setAddress] = useState<BrowserTurnAddress>();
  const [transcript, setTranscript] = useState(emptyTranscript);
  const [checkingClients, setCheckingClients] = useState(false);
  const [checkFailed, setCheckFailed] = useState(false);
  const [stale, setStale] = useState(false);
  const [copied, setCopied] = useState('');
  const checkedScope = useRef<string>();
  const [observe, setObserve] = useState(0);
  const [checkingTurn, setCheckingTurn] = useState(false);
  const [busy, setBusy] = useState(false);
  const [preparing, setPreparing] = useState(false);
  const locked = useRef(false), revision = useRef(0), mounted = useRef(true);
  const currentTurn = useRef<BrowserTurnAddress>();
  const stopping = useRef<BrowserTurnAddress>();
  const submittedPermissions = useRef(new Set<string>());
  /** Answers that may or may not have arrived, because the turn could not be read afterwards. */
  const unconfirmedAnswers = useRef(new Set<string>());
  const liveTranscript = useRef(transcript);
  liveTranscript.current = transcript;
  /** Orders what the page learns of the turn: a read counts from when it goes out, and news from when it comes in. */
  const order = useRef(0);
  const api = useMemo(() => composerApi(project.id, callProject), [project.id]);
  // The helper also lists the agents that are not installed. Those have no program to start.
  const agents = helper?.clients.filter(candidate => candidate.executable) ?? [];
  const client = agents.find(candidate => candidate.id === clientId);
  // A reply can arrive after the person chose something else, so it is compared with the choice of that moment.
  const known = useRef<ComposerClient>();
  if (client || known.current?.id !== clientId) known.current = client;
  const live = useRef({ helper, clientId, permission, edit });
  live.current = { helper, clientId, permission, edit };
  const permissionUnknown = unknownPermissions.has(clientId);
  const goneAgent = helper && agents.length && clientId && !client ? agentDisplayName(clientId) : '';
  const phase = transcript.turn?.phase;
  const failure = transcript.turn?.agent_failure;
  const inFlight = Boolean(address && (failure ? !turnSettled(transcript.turn) : phase !== 'terminal'));
  const keptHistory = helpChat ? [] : history.filter(row=>row.choice==='keep');
  const historyBytes = keptHistory.reduce((size,row)=>size+textBytes(row.entry.text),0);

  useEffect(() => { props.reportAccess?.({folder,enforced:client?.writeRootEnforced ?? false, readOnly:(!!client || helpChat) && effectiveEdit==='read_only'}); }, [folder,client?.writeRootEnforced,client?.id,effectiveEdit,helpChat]);
  useEffect(() => {
    if (phase !== 'terminal' || !address || historyScope.current !== selectedScope || capturedTurn.current === address.click_id) return;
    capturedTurn.current = address.click_id;
    const entries: HistoryDraft[] = [];
    if (sentPrompt.current) entries.push({choice:'exclude',entry:{role:'user',text:sentPrompt.current}});
    if (transcript.text) entries.push({choice:'exclude',entry:{role:'assistant',text:transcript.text}});
    setHistory(prior=>[...prior,...entries].slice(-32));
    // An answered message is done. After a stop or a failure it stays, to be sent again.
    if (transcript.turn?.terminal_kind === 'completed') setPrompt(value => value === sentPrompt.current ? '' : value);
  },[address,phase,transcript.text]);

  useLayoutEffect(() => {
    const turn = transcript.turn;
    const completed = turn && sentWork.current?.click===turn.receipt.click_id && turn.phase==='terminal' && turn.terminal_kind==='completed' && !transcript.gap && address && turn.receipt.click_id===address.click_id
      && turn.receipt.conversation_id===address.conversation_id && historyScope.current===selectedScope && transcript.text;
    props.reportTurn?.(completed ? {scope:selectedScope,click:address.click_id,text:transcript.text,agent:sentAgent.current,root:reportRoot(project.members,sentWork.current?.folder)} : undefined);
    return () => props.reportTurn?.(undefined);
  },[phase,address,transcript.turn,transcript.gap,transcript.text,selectedScope,project.members,props.reportTurn]);

  function invalidate(closeReview = false) {
    revision.current++;
    if (preview) setStale(true);
    setPreview(undefined);
    setSnapshotWarnings([]);
    if (closeReview) props.onReview?.(undefined);
    else props.onReview?.(previous => previous ? { ...previous, stale: true } : undefined);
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
    sentPrompt.current = '';
    setTranscript(emptyTranscript);
    setHelper(undefined);
    setClientId('');
    setFolder(folders[0] ?? '');
    setCheckingClients(false);
    setCheckFailed(false);
    setProblem('');
    setHint('');
    setStale(false);
    props.onReview?.(undefined);
    if (!currentTurn.current || phase === 'terminal') {
      currentTurn.current = undefined;
      setAddress(undefined);
      setTranscript(emptyTranscript);
    }
  }, [selectedScope]);
  useLayoutEffect(() => { invalidate(false); }, [items]);
  useLayoutEffect(() => { invalidate(true); }, [selectedScope, props.visible]);
  useLayoutEffect(() => () => { mounted.current = false; revision.current++; }, []);

  async function look(turn: BrowserTurnAddress, check: () => void): Promise<Look> {
    let at = 0;
    const observed = await api.read(turn, () => { check(); at = ++order.current; });
    return { ...observed, at };
  }

  function choose(next?: ComposerClient) {
    const { clientId, permission, edit } = live.current, client = known.current;
    invalidate();
    permissionTicket.current++;
    setClientId(next?.id ?? '');
    const choice = next?.id === clientId && permission?.requested.source === 'draft'
      && next.permission?.policy.settings_revision === permission.policy.settings_revision ? { ...permission, action_token: next?.permission?.action_token } : next?.permission;
    setPermission(choice);
    const kept = client && client.id === next?.id && client.modes.includes(edit) && next.modes.includes(edit) ? edit : undefined;
    setEdit(choice?.effective ?? kept ?? (next?.modes.includes('automatic') ? 'automatic'
      : !next?.modes.length || next.modes.includes('ask_before_editing') ? 'ask_before_editing' : 'read_only'));
  }

  function changePermission(draft?: PermissionLevel, change?: PermissionChange) {
    if (!permission || permissionUnknown || locked.current || inFlight) return;
    const ticket = ++permissionTicket.current, { agent, settings_revision } = permission.policy;
    const forMessage = permission.requested.source === 'draft' ? permission.requested.level : undefined;
    permissionChanges.current.push(agent);
    invalidate();
    void action(async () => {
      const current = () => mounted.current && ticket === permissionTicket.current;
      let saved: PermissionReview | undefined, next: PermissionReview;
      try {
        saved = change ? await api.updatePermission(permission, change) : undefined;
        next = saved ?? await api.reviewPermission(agent, draft);
      } catch (error) {
        // The next try needs the setting as it is now, and the page shows that one.
        const present = change && await api.reviewPermission(agent, forMessage).catch(() => undefined);
        if (change && !present && mounted.current) {
          // What is on view may be out of date, so it is not used until the agents are read again.
          const read = checkTicket.current;
          setUnknownPermissions(shown => new Map(shown).set(agent, read));
          setProblem(UNCHANGED.includes(refusalOf(error) ?? '') ? 'The permission was not changed. Press Refresh agents before you try again.'
            : 'The change could not be confirmed. Press Refresh agents to see the setting that is in effect.');
          return;
        }
        if (!current()) return;
        if (present) { setPermission(present); setEdit(present.effective ?? 'read_only'); }
        setProblem(present && present.policy.settings_revision !== settings_revision
          ? 'The change could not be confirmed. The setting that is in effect now is shown.' : 'The permission was not changed. Try again.');
        return;
      }
      let unread = false;
      if (forMessage && (change?.action === 'acknowledge_full_access' || change?.action === 'revoke_full_access')) {
        next = await api.reviewPermission(agent, forMessage).catch(() => { unread = true; return next; });
      }
      if (!current()) return;
      if (unread) setProblem('The change is saved. The permission for this message could not be read, so choose it again.');
      if (saved) setHelper(current => current ? {...current, clients: current.clients.map(row =>
        row.id === saved.policy.agent ? {...row, permission: saved} : row)} : current);
      setPermission(next);
      setEdit(next.effective ?? 'read_only');
    });
  }

  /** Looks for the agents again. The chosen agent and the draft stay, and so does a preview that still holds. */
  async function checkClients() {
    const ticket = ++checkTicket.current, changes = permissionChanges.current.length;
    const current = () => mounted.current && ticket === checkTicket.current && selectedScope === liveScope.current;
    keepFocus();
    setCheckingClients(true);
    setCheckFailed(false);
    setCopied('');
    setProblem('');
    try {
      const reply = await api.capabilities();
      if (!current()) return;
      const { helper: shown, clientId: chosen } = live.current, before = known.current;
      // A permission that was changed during the check is newer than the one in the reply.
      const changed = new Set(permissionChanges.current.slice(changes));
      const value = reply && { ...reply, clients: reply.clients.map(row => changed.has(row.id)
        ? { ...row, permission: shown?.clients.find(old => old.id === row.id)?.permission ?? row.permission } : row) };
      const installed = value?.clients.filter(candidate => candidate.executable) ?? [];
      // Only a person without an agent gets one. Another choice is never replaced, also when its agent is gone.
      const next = chosen ? installed.find(candidate => candidate.id === chosen)
        : installed.find(candidate => candidate.modes.length > 0) ?? installed[0];
      const revisionOf = (row?: ComposerClient) => row?.permission?.policy.settings_revision;
      const unchanged = value && shown && before && next?.id === before.id && next.version === before.version && value.generation === shown.generation
        && next.modes.join() === before.modes.join() && revisionOf(next) === revisionOf(before);
      setHelper(value);
      if (value) setUnknownPermissions(shown => new Map([...shown].filter(([id, read]) => read >= ticket || !reply.clients.some(row => row.id === id && row.permission))));
      if (!value || !next) invalidate(true);
      else if (changed.has(next.id)) { if (!unchanged) invalidate(); }
      else if (unchanged) setPermission(held => held && { ...held, action_token: next.permission?.action_token });
      else choose(next);
    } catch (error) {
      if (!current()) return;
      invalidate(true);
      setHelper(undefined);
      setCheckFailed(true);
      setProblem('Could not check the agents. ' + problemText(error, 'The Workbench helper did not answer.'));
    } finally {
      if (current()) setCheckingClients(false);
    }
  }

  useEffect(() => {
    if (!props.shown || checkedScope.current === selectedScope) return;
    checkedScope.current = selectedScope;
    void checkClients();
  }, [selectedScope, props.shown]);

  function attach(value: boolean) {
    setContext(value);
    invalidate();
  }

  const copyCommand = (text: string): ConversationCommand => ({ text, copied, copy: event => { void copyText(text, event).then(setCopied); } });

  useEffect(() => {
    if (!address || !props.visible) return;
    // A turn of an earlier scope is followed to its end. Nothing that it says or asks is kept.
    const keep = historyScope.current === selectedScope ? (next: Transcript) => next
      : ({ turn, at }: Transcript): Transcript => ({ ...emptyTranscript, turn, at });
    const stop = new AbortController();
    const hide = () => stop.abort();
    window.addEventListener('pagehide', hide);
    void (async () => {
      setCheckingTurn(true);
      const unconfirmed = [...unconfirmedAnswers.current];
      const result = await look(address, () => stop.signal.throwIfAborted()).finally(() => { if (!stop.signal.aborted) setCheckingTurn(false); });
      if (stop.signal.aborted) return;
      setTranscript(previous => keep(withObservation(previous, result)));
      for (const id of unconfirmed) {
        unconfirmedAnswers.current.delete(id);
        const again = asksAgain(id, withObservation(liveTranscript.current, result));
        setProblem(shown => again ? ANSWER_LOST : shown === ANSWER_UNCONFIRMED ? '' : shown);
      }
      const shouldContinue = (turn: WorkbenchTurnSnapshot) => turn.agent_failure
        ? !turnSettled(turn) && turn.stop_status !== 'stop_unconfirmed'
        : turn.phase !== 'terminal' && turn.phase !== 'uncertain';
      if (!shouldContinue(result.turn)) return;
      await streamTurn(project.id, address, result.turn.receipt.owner_id, stop.signal, event => {
        const at = ++order.current;
        setTranscript(previous => {
          const next = appendEvent(previous, event);
          return keep(next.turn === previous.turn ? next : { ...next, at });
        });
        return event.kind !== 'turn' || shouldContinue(event.turn);
      }, turn => {
        const at = ++order.current;
        setTranscript(previous => keep(withTurn(previous, turn, at)));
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
    return () => { stop.abort(); setCheckingTurn(false); window.removeEventListener('pagehide', hide); };
  }, [address, api, observe, selectedScope, props.visible]);

  // A control goes off while its request runs, and the browser then takes the focus from it. The focus
  // comes back when the control does, unless the person or the page has moved it meanwhile.
  const pressed = useRef<HTMLElement>();
  function keepFocus() {
    const node = document.activeElement;
    pressed.current = node instanceof HTMLElement && node.closest('#project-chat') ? node : undefined;
  }
  useLayoutEffect(() => {
    const node = pressed.current;
    if (busy || checkingClients || !node) return;
    pressed.current = undefined;
    if (document.activeElement === document.body && node.isConnected) node.focus({ preventScroll: true });
  }, [busy, checkingClients]);

  async function action(work: () => Promise<void>) {
    if (locked.current) return;
    locked.current = true;
    keepFocus();
    setBusy(true);
    setProblem('');
    try { await work(); }
    catch (error) {
      if (mounted.current) setProblem(problemText(error, 'The helper request failed.'));
    }
    finally {
      locked.current = false;
      if (mounted.current) setBusy(false);
    }
  }

  function prepare() {
    if (!props.visible || !client || !helper || !readiness.preview || locked.current) return;
    revision.current++;
    setPreview(undefined);
    setSnapshotWarnings([]);
    setStale(false);
    setPreparing(true);
    const ticket = revision.current;
    const check = () => { if (!mounted.current || ticket !== revision.current) throw Error('The draft changed. Prepare a new preview.'); };
    const draftPrompt = prompt, draftHistory = keptHistory, draftInstruction = instruction;
    const draftItems = [...items], from = visit.current;
    void action(async () => {
      try {
        const selection = projectSelection(project, indexes.map(index => index.id).sort());
        const next = await api.prepare(selection, conversation, browserId(), client, folder, effectiveEdit, helper.generation,
          { permissionRevision: permission?.policy.settings_revision, prompt: draftPrompt, context: !helpChat && context, skill: draftInstruction, history: draftHistory, evidence: helpChat ? [] : draftItems.map(item => item.evidence) }, check);
        if (next.outcome.status === 'blocked') {
          props.onReview?.(undefined);
          setProblem(blockedPreviewMessage(next.outcome));
          return;
        }
        if (visit.current !== from) {
          // Send stays off until the person has seen what goes out.
          props.onReview?.(undefined);
          setProblem('You left the page before the preview was ready. Preview this turn again.');
          return;
        }
        setPreview(next);
        setTab('Conversation');
        props.onReview?.({
          preview: next, prompt: draftPrompt, history: draftHistory, instruction: draftInstruction,
          items: draftItems, stale: false,
        });
      } catch (error) {
        props.onReview?.(undefined);
        throw error;
      }
    }).finally(() => { if (mounted.current) setPreparing(false); });
  }

  function send() {
    if (!client || !props.visible || !readiness.send || preview?.outcome.status !== 'ready' || !preview.click_id
        || helper?.generation !== preview.owner_generation || locked.current) return;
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
      if (sendingRevision === revision.current) invalidate(true);
      setStale(false);
      if (sent.status === 'refused') { setProblem(workbenchRefusal(sent.code)); return; }
      const sameScope = sendingEpoch === scopeEpoch.current && selectedScope === liveScope.current;
      historyScope.current = sameScope ? selectedScope : undefined;
      sentPacket.current = sameScope ? frozen : undefined;
      sentWork.current = sameScope && !helpChat ? {click:exact.click_id,folder:workingDirectory} : undefined;
      sentPrompt.current = sameScope ? prompt : '';
      sentAgent.current = agentDisplayName(client.id);
      setTranscript(emptyTranscript);
      submittedPermissions.current.clear();
      unconfirmedAnswers.current.clear();
      currentTurn.current = exact;
      setAddress(exact);
      if (sameScope) setTab('Conversation');
      if (sent.status === 'unknown') setHint('Send is unconfirmed. Check the current turn status.');
    });
  }

  /** What became of an answer or of Stop matters only while the turn goes on. */
  const ended = () => liveTranscript.current.turn?.phase === 'terminal';

  /** Offers a choice again if the turn still waits for it. */
  function asksAgain(id: string, shown: Transcript): boolean {
    const waits = shown.turn?.phase === 'waiting_for_approval' && shown.permissions.some(request => request.permission_id === id);
    if (waits) submittedPermissions.current.delete(id);
    return waits;
  }

  function answer(permissionId: string, choiceId: string) {
    if (!props.visible || !inFlight || !address || historyScope.current !== selectedScope || locked.current || submittedPermissions.current.has(permissionId)) return;
    submittedPermissions.current.add(permissionId);
    void action(async () => {
      setHint(shown => shown === ANSWER_ARRIVED ? '' : shown);
      try {
        await api.decide({ ...address, permission_id: permissionId, choice_id: choiceId });
        if (mounted.current && !ended()) setHint(ANSWER_ARRIVED);
      } catch (error) {
        // The turn knows whether the agent still waits. An answer is never sent again without a press.
        const current = () => mounted.current && currentTurn.current === address && historyScope.current === liveScope.current && !ended();
        if (!current()) return;
        const observed = await look(address, () => { if (!current()) throw Error('superseded'); }).catch(() => undefined), code = refusalOf(error);
        if (!current()) return;
        if (!observed) {
          unconfirmedAnswers.current.add(permissionId);
          setProblem(ANSWER_UNCONFIRMED);
          return;
        }
        const next = withObservation(liveTranscript.current, observed), expired = code === 'workbench_permission_stale';
        const again = !expired && asksAgain(permissionId, next);
        setTranscript(previous => {
          const shown = withObservation(previous, observed);
          return again ? shown : { ...shown, permissions: shown.permissions.filter(request => request.permission_id !== permissionId) };
        });
        setProblem(again ? code === 'workbench_permission_choice_refused' ? 'That answer was refused. Choose another one.' : ANSWER_LOST
          : expired ? 'The permission request changed or expired.' : 'The agent no longer waits for this answer.');
      }
    });
  }

  async function stop() {
    if (!props.visible || !inFlight || !address || stopping.current === address) return;
    stopping.current = address;
    setProblem('');
    try {
      const result = await api.stop(address);
      if (!mounted.current || currentTurn.current !== address) return;
      const at = ++order.current;
      setTranscript(previous => withTurn(previous, result.turn, at));
      setObserve(value => value + 1);
    } catch (error) {
      const code = refusalOf(error);
      if (mounted.current && currentTurn.current === address && !ended()) setProblem(code && code !== 'workbench_helper_unavailable'
        ? 'The turn was not stopped. Press Stop again.' : 'Stop could not be confirmed. Press Stop again.');
    } finally {
      if (stopping.current === address) stopping.current = undefined;
    }
  }

  const agent = client ? agentDisplayName(client.id) : '';
  const off = busy || inFlight;
  const sameScope = historyScope.current === selectedScope;
  const included = items.filter(item => !item.evidence.removed);
  const publishedBytes = preview?.outcome.status === 'ready' ? preview.outcome.receipt.attachment_bytes : undefined;
  const sourceBytes = included.reduce((sum, item) => sum + textBytes(evidenceText(item.evidence)), 0);
  const readOnly = effectiveEdit === 'read_only' && (!!client || helpChat);
  const signIn = client && !client.modes.length ? signInCommand(client.statusLabel) : undefined;
  const acknowledge = client && !helpChat && permission?.acknowledgement_required;
  const unread = permissionUnknown && !helpChat;
  const tooLong = textBytes(prompt) > 8192 ? 'The message exceeds 8,192 bytes.'
    : historyBytes > 16_384 ? 'The kept messages exceed 16,384 bytes. Keep fewer of them.' : '';
  const found = composerReadiness({
    host: 'browser', projectId: project.id, turnRunning: inFlight,
    agentsChecked: !checkingClients && helper !== undefined, helperMissing: helper === null, agentCount: agents.length,
    agent: client && { name: agent, available: client.modes.length > 0, statusLabel: client.statusLabel },
    hasFolders: folders.length > 0, workingFolder: folders.includes(folder) ? folder : '', message: prompt,
    fullAccessNeedsAcknowledgement: !!acknowledge,
    preview: publishedBytes !== undefined ? 'ready' : stale ? 'stale' : 'none',
  });
  const stopped = (reason: string): typeof found => ({ ...found, message: reason, preview: false, send: false });
  const readiness = goneAgent && !inFlight ? stopped(goneAgent + ' is no longer available. Choose an agent.')
    : checkFailed && !inFlight ? stopped('Press Refresh agents to check again.')
    : unread && !inFlight ? stopped('Press Refresh agents to read the permission again.')
    : tooLong && found.preview ? stopped('Shorten the message or keep fewer earlier messages.')
    : found.preview && !helpChat && !client?.modes.includes(effectiveEdit) ? stopped('Choose a permission.') : found;

  const reviewingNow = Boolean(props.reviewOpen && preview?.outcome.status === 'ready' && !stale && !inFlight);
  const reviewedRows = reviewingNow && preview ? [
    { label: 'Agent', value: preview.binding.destination },
    { label: 'Working folder', value: readableFolderPath(preview.binding.working_directory), code: true },
    { label: 'Permission', value: EDIT_LEVEL_LABELS[preview.binding.effective_edit_mode] },
    { label: 'Can read', value: (helpChat ? ['Release guides'] : indexes.map(member => member.name)).join(', ') || 'No readable folders' },
    { label: 'Billing', value: 'Unknown' },
    { label: 'Earlier messages', value: keptHistory.length ? keptHistory.length + (keptHistory.length === 1 ? ' message' : ' messages') : 'None' },
    { label: 'Instructions', value: instructionsLabel },
    { label: 'Sub-agents', value: 'Off. The terminal Workbench can allow them with /subagents on.', command: '/subagents on' },
  ] : undefined;

  const setup = !helper || reviewingNow ? null
    : !agents.length ? workbench.Setup('No supported agents were found. Install ' + SUPPORTED_AGENTS + '.',
      { button: <button type="button" onClick={props.openAgents}>Open Agents in Management</button> })
    : signIn ? workbench.Setup(agent + ' is not signed in. Run this in a terminal, then press Refresh agents.', { command: copyCommand(signIn) })
    : acknowledge && !unread ? workbench.Setup(permission.warning, { button: <button type="button" disabled={off}
      onClick={() => changePermission(undefined, { action: 'acknowledge_full_access' })}>I acknowledge the Full access risk</button> })
    : null;

  const ask = inFlight && transcript.permissions.length ? <section class="ask" aria-label="Permission request" aria-live="polite">
    <strong>Permission requested</strong>
    {transcript.permissions.map(request => <div key={request.permission_id}>
      <p>{request.action}</p>
      {request.target_path ? <p>Target <code>{request.target_path}</code></p> : null}
      {request.outside_write_root ? <p>The target is outside the working folder.</p> : null}
      <div class="row-actions">{request.options.filter(option => option.choice_id === 'allow' || option.choice_id === 'deny')
        .map(option => <button type="button" key={option.choice_id} class={option.choice_id === 'allow' ? 'wk-primary' : undefined}
          disabled={busy || submittedPermissions.current.has(request.permission_id)}
          data-help-action="answer-permission" onClick={() => answer(request.permission_id, option.choice_id)}>{option.label}</button>)}</div>
    </div>)}
  </section> : null;

  const waitingMessage = !inFlight && !!prompt.trim(), waitingItems = inFlight ? 0 : included.length, runningAgent = inFlight ? sentAgent.current : undefined;
  const waitingDraft = waitingMessage || waitingItems > 0, waitingPermission = transcript.permissions.length > 0;
  useLayoutEffect(() => { props.onWaiting?.({ draft: waitingDraft, permission: waitingPermission, message: waitingMessage, items: waitingItems, runningAgent }); }, [waitingDraft, waitingPermission, waitingMessage, waitingItems, runningAgent]);

  const recorded = useTurnActivity({ project, address: address && transcript.turn && sameScope ? address : undefined, packet: () => sentPacket.current,
    scope: selectedScope, state: observe + '/' + phase, progress: transcript.through, running: inFlight });
  const toolActivity: ConversationActivity | undefined = address && transcript.turn && sameScope ? {
    rows: recorded.page?.rows, more: recorded.more, notices: recorded.page?.notices ?? [], notice: recorded.notice, sent: recorded.sent,
    reading: recorded.reading, read: recorded.read,
    failure: recorded.failure === undefined ? undefined : problemText(recorded.failure, 'The service did not answer.'),
  } : undefined;

  const turn = !address ? null : <section aria-label="Current turn">
    {sameScope ? <>
      {workbench.Turn('user', '', sentPrompt.current)}
      {workbench.Turn('assistant', sentAgent.current, transcript.text,
        !transcript.turn ? 'Checking turn status…' : ask ? 'Waiting for permission' : turnState(transcript.turn))}
    </> : <p role="status">{inFlight ? 'Turn started in a previous scope. Stop is available.' : 'The turn from before the project changed has ended.'}</p>}
    {transcript.gap ? <p role="status">Some earlier reply output is unavailable.</p> : null}
    {hint ? <p role="status">{hint}</p> : null}
    {failure && sameScope ? <section aria-label="Agent feedback">
      <h3>{{ folder_trust: 'Folder trust', permission: 'Permission', sign_in: 'Sign-in or account',
        usage_limit: 'Usage limit', configuration: 'Configuration', agent_error: 'Agent error',
        exit_without_diagnostic: 'Agent stopped without a diagnostic' }[failure.reason]}</h3>
      <p>{failure.message}</p>
      <AgentRecovery failure={failure} />
      {phase === 'uncertain' ? <p>The previous turn may have run. Check its activity before approving another Send.</p> : null}
      <button type="button" disabled={busy || !readiness.preview} onClick={prepare}>Retry</button>
    </section> : null}
  </section>;

  const measured = publishedBytes !== undefined ? publishedBytes.toLocaleString() + ' bytes' : sourceBytes.toLocaleString() + ' source bytes';
  const body = <>
    {curating && !reviewingNow && <section aria-label="Curate messages"><h3>Curate messages</h3>
      {history.map((row, index) => <label key={index}><input type="checkbox" checked={row.choice === 'keep'} disabled={off}
        onChange={event => {
          const kept = event.currentTarget.checked;
          setHistory(rows => rows.map((item, at) => at === index ? { ...item, choice: kept ? 'keep' : 'exclude' } : item));
          invalidate();
        }} />{row.entry.role} · {row.entry.text}</label>)}</section>}
    {tab === 'Conversation' && reviewingNow && <p>The message and its evidence are ready for your review.</p>}
    {tab === 'Conversation' && turn}
    {tab === 'Conversation' && toolActivity && workbench.Latest(toolActivity, transcript.permissions.length > 0, () => setTab('Tool activity'))}
    <div hidden={tab !== 'Context'}><h3>Context for the next message</h3>
      <p>{included.length} items you added{included.length && included.every(item => !('screen_context' in item.evidence.origin)) ? ' from search' : ''} · {preview?.outcome.status === 'ready' ? preview.outcome.receipt.attachment_bytes.toLocaleString() + ' of ' + preview.outcome.receipt.attachment_budget_bytes.toLocaleString() + ' bytes' : measured} · <button type="button" class="wk-link" onClick={editContext}>Edit</button></p>
      {workbench.ContextItems(items, editContext, item => {
        const { origin } = item.evidence;
        return 'screen_context' in origin ? 'Screen' : project.members.find(member => member.id === origin.index_id)?.name ?? 'Indexed source';
      })}<details ref={editor} class="wk-edit-context"><summary>Edit context</summary>
        {!helpChat ? <ComposerContext enabled={context} disabled={off} items={items}
          onEnabled={attach} onChange={item => { props.onContext(item); invalidate(); }} /> : null}</details></div>
    {tab === 'Tool activity' && props.caseActivity}
    {tab === 'Tool activity' && toolActivity && workbench.Activity(toolActivity, toolActivity.rows?.length
      ? workbenchPresentation.TechnicalDetails({ value: toolActivity.rows, filename: 'airk-turn-activity.json', label: 'Events as JSON' }) : null)}
    {tab === 'Conversation' && props.reviewSummary && <article class="wk-chat-message"><strong>Workbench · review draft</strong><p>{props.reviewSummary}</p></article>}
  </>;

  const options = <details class="wk-conversation-options"><summary>Instructions and saved permission</summary>
    <fieldset disabled={off}>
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
    {client && !helpChat && permission && <fieldset disabled={off}>
      <legend>Saved permission for {agent}</legend>
      {unread ? <p>This setting could not be read. Press Refresh agents.</p> : <><p>{PERMISSION_SOURCE_LABELS[permission.requested.source]}: {EDIT_LEVEL_LABELS[permission.requested.level]}. In effect: {permission.effective ? EDIT_LEVEL_LABELS[permission.effective] : 'Unavailable'}.</p>
      <div class="row-actions">
        <button type="button" onClick={() => changePermission(undefined, { action: 'save', level: permission.requested.level })}>Save for this agent</button>
        {permission.policy.saved_level && <button type="button" onClick={() => changePermission(undefined, { action: 'clear' })}>Clear saved level</button>}
        {permission.policy.full_access_acknowledged && <button type="button" onClick={() => changePermission(undefined, { action: 'revoke_full_access' })}>Revoke Full access acknowledgement</button>}
      </div></>}
    </fieldset>}
    {client && <p class="muted">{[agent, client.vendorVersion, client.statusLabel].filter(Boolean).join(' · ')}</p>}
    <button type="button" class="wk-link" onClick={props.openProfiles}>Manage agent profiles</button>
  </details>;

  const modes = client?.modes.length ? MODES.filter(mode => client.modes.includes(mode)) : MODES;
  const levels: readonly EditMode[] = helpChat ? ['read_only'] : permission ? LEVELS : modes;
  const recipientOff = off || !client?.modes.length || !folders.length;
  return <div class="wb-compose" id="project-chat">{workbench.Conversation({
    collapse: props.collapse,
    helper: helper === null && !inFlight ? { message: found.message, checking: checkingClients, check: () => void checkClients(),
      command: copyCommand(helperCommand(project.id)) } : undefined,
    reviewed: reviewedRows,
    agent: { value: client?.id ?? '', disabled: off || !agents.length,
      rows: agents.length ? [...client ? [] : [{ id: '', label: 'Choose an agent' }], ...agents.map(row => {
        const state = agentState({ available: row.modes.length > 0, statusLabel: row.statusLabel });
        return { id: row.id, label: agentDisplayName(row.id) + ' · ' + state, disabled: state === 'Not available' && row.id !== clientId };
      })] : [{ id: '', label: helper ? 'No agent found' : checkFailed ? 'Not checked' : 'Checking agents…' }],
      choose: id => choose(agents.find(row => row.id === id)) },
    refresh: { run: () => void checkClients(), disabled: busy || checkingClients },
    folder: { value: folders.includes(folder) ? folder : '', disabled: recipientOff,
      rows: [...folders.includes(folder) ? [] : [{ id: '', label: folders.length ? 'Choose a folder' : 'No folder yet' }], ...folders.map(path => ({ id: path, label: path }))],
      choose: path => { setFolder(path); invalidate(); } },
    permission: { value: helpChat ? 'read_only' : permission?.requested.level ?? edit, disabled: recipientOff || helpChat || permissionUnknown,
      rows: levels.map(level => ({ id: level, label: EDIT_LEVEL_LABELS[level] })),
      choose: id => {
        const level = LEVELS.find(row => row === id), mode = modes.find(row => row === id);
        if (permission) { if (level) changePermission(level); } else if (mode) { setEdit(mode); invalidate(); }
      } },
    writesElsewhere: !!client?.modes.length && !client.writeRootEnforced && !readOnly && folders.includes(folder),
    ask, tab, selected: included.length, activity: address || props.caseActivity ? { count: toolActivity?.rows?.length } : undefined, setup, body,
    selectTab: next => { setTab(next); },
    curate: !reviewingNow && history.length ? <button type="button" class="wk-curate" aria-expanded={curating} onClick={() => setCurating(!curating)}>Curate messages</button> : null,
    evidence: !reviewingNow && !inFlight && !helpChat && included.length ? { attached: context, disabled: off, attach,
      bytes: sourceBytes, prepared: publishedBytes,
      sources: included.map(({ title, evidence: { origin, lines } }) => ({
        path: 'screen_context' in origin ? title : origin.source_relative_path,
        lines: lines ? (lines.first === lines.last ? 'line ' + lines.first : 'lines ' + lines.first + '–' + lines.last) : '' })) } : undefined,
    message: reviewingNow || (inFlight && (ask || tab !== 'Conversation')) ? undefined : {
      // A turn that runs shows its message above. Until the turn is certain, the text stays here too.
      value: inFlight && sameScope && phase && phase !== 'uncertain' ? '' : prompt, disabled: off, problem: tooLong,
      type: value => { setPrompt(value); invalidate(); } },
    options: reviewingNow || inFlight ? null : options,
    notices: [
      helpChat ? <p>Read only. Release documentation only. Claude API usage may be billed.</p> : null,
      !reviewingNow && keptHistory.length > 0 ? <p class="wk-history-count">Curated history · {keptHistory.length} messages · {historyBytes.toLocaleString()} bytes</p> : null,
      snapshotWarnings.length > 0 ? <p role="status">{snapshotWarningText(snapshotWarnings, id => indexes.find(index => index.id === id)?.name)}</p> : null,
    ],
    problem,
    send: { readiness, preparing, busy, changedSources: snapshotWarnings.length > 0, prepare, send },
    running: inFlight ? { stop: () => void stop(), checking: checkingTurn, busy, check: () => { setHint(''); setObserve(value => value + 1); } } : undefined,
  })}</div>;
}
