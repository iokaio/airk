// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import type { BrowserPreview, BrowserTurnAddress, EditMode, HistoryDraft, PermissionChange, PermissionLevel, PermissionReview, VisibleSkill, WorkbenchSnapshotWarning, WorkbenchTurnSnapshot } from '../../contracts-gen/i3';
import { browserId, composerReadiness, conversationPermissionChoices, EDITING_LEVELS, EDIT_LEVEL_LABELS, READ_ONLY_UNAVAILABLE, evidenceText, helperCommand, signInCommand, textBytes, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { contextSources } from '../../ui/src/workbench/contextList';
import { requestLimitMessage, type ContextOverLimit } from '../../ui/src/workbench/contextPage';
import { agentReplacement, agentState, blockedPreviewMessage, conversationPermissionNotice, type ConversationActivity, type ConversationCommand, type ConversationTab } from '../../ui/src/workbench/conversation';
import type { KnownSpace } from './recordBrowser';
import { activityInstructions, baseInstruction, visibleInstruction } from '../../ui/src/workbench/instructions';
import { callProject, capturedBrowserTurn } from './api';
import { AgentRecovery } from './AgentRecovery';
import { workbench } from './graphicalWorkbench';
import { useTurnActivity } from './TurnActivity';
import { freezeContext, turnState, type FrozenContext } from '../../ui/src/workbench/turnActivity';
import { reportRoot } from '../../ui/src/workbench/runReview';
import { AGENT_CATALOG } from '../../contracts-gen/i3.agent-catalog';
import { agentDisplayName } from '../../ui/src/workbench/roleSurface';
import type { WriteAccess } from '../../ui/src/workbench/search';
import { presentError } from '../../ui/src/errorCatalog';
import { composerApi, previewScope, MAX_REQUEST_BYTES, RequestTooLarge, type ComposerClient, type TurnObservation } from './composerApi';
import { readableFolderPath } from './folderPicker';
import { copyCommand as copyText, workbenchPresentation } from './WorkbenchPresentation';
import { appendEvent, emptyTranscript, streamTurn, turnSettled, withTurn, WorkbenchStreamGap, type Transcript } from './composeEvents';
import { catalogMoved, checkProject, onCurrentSelection, ProjectRefusal, projectScopeKey } from './projectScope';
import { composerIndexes, projectSelection } from './projectSpace';
import { snapshotWarningText } from '../../ui/src/workbench/disposition';

export type HeldBrowserTurn = {
  address: BrowserTurnAddress;
  projectName: string;
  scope: string | undefined;
  agent: string;
  prompt: string;
  api: Pick<ReturnType<typeof composerApi>, 'read' | 'stop'>;
};

export type OutgoingReview = {
  preview: BrowserPreview;
  prompt: string;
  history: HistoryDraft[];
  instruction: VisibleSkill | null;
  items: ContextItem[];
  stale: boolean;
};

const message = (error: unknown, fallback: string) => error instanceof Error ? error.message : fallback;

/** The agents that Workbench can start on this system, for the person who has none. */
const SUPPORTED_AGENTS = AGENT_CATALOG[navigator.platform.startsWith('Win') ? 'windows' : navigator.platform.startsWith('Mac') ? 'macos' : 'linux']
  .filter(agent => agent.launch_workbench).map(agent => agent.display_name).sort().join(', ').replace(/, ([^,]+)$/, ' or $1');

function workbenchRefusal(code: string): string {
  switch (code) {
    case 'workbench_send_claim_expired': return 'This Send expired before it started. Preview again.';
    case 'workbench_publication_unverified': return 'Could not confirm the selected indexes are current. Try again.';
    case 'workbench_scope_changed':
    case 'catalog_revision_changed': return 'The folders of this project changed. Preview again before you send.';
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

const FOLDERS_CHANGED = workbenchRefusal('workbench_scope_changed');
const PREVIEW_AGAIN = 'Nothing was sent. The list of projects in AIRK changed after the preview, and the folders of this project are the same. Check the new preview, then press Send.';
const SEND_REFUSED = 'Nothing was sent. AIRK refused the preview, although the folders of this project did not change. Preview again before you send.';

/** A refusal that names only its code becomes a sentence. */
function problemText(error: unknown, fallback: string): string {
  const detail = message(error, fallback);
  const code = /^([a-z][a-z0-9]*(?:_[a-z0-9]+)+)$|\(([a-z][a-z0-9]*(?:_[a-z0-9]+)+)\)$/.exec(detail);
  return code ? workbenchRefusal(code[1] || code[2]) : detail;
}

/** The service names a refusal by its code. Anything else is a reply that never came. */
const refusalOf = (error: unknown): string | undefined => /^([a-z][a-z0-9_]+)$|\(([a-z][a-z0-9_]+)\)$/.exec(message(error, ''))?.slice(1).find(Boolean);

/** Refusals that the helper gives before it saves anything. After any other failure the change may have been saved. */
type ConversationPermission = { agent: PermissionReview['policy']['agent']; saved: PermissionLevel | null; level: PermissionLevel; effective: PermissionLevel | null };
export type BrowserConversationChoice = { client: string; edit: EditMode; readOnly?: boolean; permission?: ConversationPermission; activity: string; includeBase: boolean };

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

export function BrowserComposer(props: {
  scopeKey?: string; project: KnownSpace; visible: boolean;
  choice: { current: BrowserConversationChoice | undefined };
  retainedTurn?: HeldBrowserTurn;
  onTurn?(turn: HeldBrowserTurn, running: boolean): void;
  /** The conversation is on view. Agents are checked the first time it is. */
  shown: boolean; items: ContextItem[];
  /** The same items as the pages may draw them, and whether the folders of the project are read again. */
  shownItems: ContextItem[]; foldersCheck?: 'checking' | 'failed';
  /** Whether the next message takes the selected evidence. The Context page has the same switch. */
  attached: boolean; onAttach(value: boolean): void;
  /** Opens the one list of evidence, at its top or at an item. */
  viewEvidence(): void; openItem(key: string): void;
  onOverLimit(over: ContextOverLimit | undefined): void;
  /** The page beside the conversation has the primary action. */
  quiet?: boolean;
  reportTurn?(report?: import('../../ui/src/workbench/runReview').TurnReport):void;
  reportAccess?(value:WriteAccess):void; openAgents():void; openProfiles():void; reviewSummary?:string; caseActivity?:JSX.Element;
  reviewOpen?: boolean;
  /** The page beside the conversation. A preview that is ready after the person left it does not open. */
  place?: string;
  onReview?(update: OutgoingReview | undefined | ((previous: OutgoingReview | undefined) => OutgoingReview | undefined)): void;
  collapse?(): void;
  /** Reports what waits here, for the collapsed Chat button and project switching. */
  onWaiting?(waiting: { draft: boolean; permission: boolean; message: boolean; items: number; runningAgent?: string }): void;
}): JSX.Element {
  const { project, items } = props;
  const [tab, setTab] = useState<ConversationTab>('Conversation');
  const [curating, setCurating] = useState(false);
  const [history, setHistory] = useState<HistoryDraft[]>([]);
  const retained = props.retainedTurn?.scope === (props.scopeKey ?? projectScopeKey(project)) ? props.retainedTurn : undefined;
  const sentPrompt = useRef(retained?.prompt ?? '');
  const sentAgent = useRef(props.retainedTurn?.agent ?? 'Agent');
  /** The agent of each earlier message, in the order of `history`. */
  const historyAgents = useRef<string[]>([]);
  const sentWork = useRef<{click:string;folder:string}>();
  const sentPacket = useRef<FrozenContext>(), sentScope = useRef<string>();
  const historyScope = useRef(retained?.scope);
  const selectedScope = props.scopeKey ?? projectScopeKey(project);
  const liveScope = useRef(selectedScope);
  // A person who leaves a page and comes back is on another visit, also when the address is the same.
  const livePlace = useRef(props.place), visit = useRef(0);
  if (livePlace.current !== props.place) {
    livePlace.current = props.place;
    visit.current++;
  }
  const scopeEpoch = useRef(0);
  liveScope.current = selectedScope;
  const capturedTurn = useRef<string>();
  const [conversation] = useState(() => props.retainedTurn?.address.conversation_id ?? browserId());
  const [prompt, setPrompt] = useState(retained?.prompt ?? '');
  const [includeBase, setIncludeBase] = useState(props.choice.current?.includeBase ?? true);
  const [activity, setActivity] = useState(props.choice.current?.activity ?? '');
  const selectedActivity = activityInstructions.find(row => row.name === activity);
  const helpChat = activity === 'Help chat';
  const instruction = visibleInstruction(!helpChat && includeBase, selectedActivity);
  const instructionsLabel = helpChat ? 'None' : [!helpChat && includeBase ? 'Base instruction' : '', selectedActivity?.name ?? ''].filter(Boolean).join(', ') || 'None';
  const context = props.attached;
  const indexes = composerIndexes(project);
  const folders = [...new Set(indexes.flatMap(index => index.roots.filter(root => !root.missing).map(root => root.path)))];
  const [folder, setFolder] = useState(folders[0] ?? '');
  const [helper, setHelper] = useState<Awaited<ReturnType<ReturnType<typeof composerApi>['capabilities']>>>();
  const [clientId, setClientId] = useState(props.choice.current?.client ?? '');
  const [edit, setEdit] = useState<EditMode>(props.choice.current?.edit ?? 'ask_before_editing');
  const [conversationReadOnly, setConversationReadOnly] = useState(!!props.choice.current?.readOnly);
  const [permissionNotice, setPermissionNotice] = useState('');
  const [permission, setPermission] = useState<PermissionReview>();
  const permissionTicket = useRef(0), checkTicket = useRef(0);
  /** The agents whose saved permission is not known, each with the last check of the agents that was made before that. */
  const [unknownPermissions, setUnknownPermissions] = useState<ReadonlyMap<string, number>>(new Map());
  /** The agents whose permission was changed here, in order. */
  const permissionChanges = useRef<string[]>([]);
  const effectiveEdit = helpChat || conversationReadOnly ? 'read_only' : edit;
  const [problem, setProblem] = useState('');
  const [hint, setHint] = useState('');
  const [preview, setPreview] = useState<BrowserPreview>();
  const [snapshotWarnings, setSnapshotWarnings] = useState<WorkbenchSnapshotWarning[]>([]);
  const [address, setAddress] = useState(props.retainedTurn?.address);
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
  const currentTurn = useRef(props.retainedTurn?.address);
  const sentTurn = useRef(props.retainedTurn);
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
  const permissionUnknown = unknownPermissions.has(clientId) || !!props.choice.current?.permission && !permission;
  const goneAgent = helper && clientId && !client ? agentDisplayName(clientId) : '';
  const phase = transcript.turn?.phase;
  const failure = transcript.turn?.agent_failure;
  const inFlight = Boolean(address && (failure ? !turnSettled(transcript.turn) : phase !== 'terminal' || transcript.turn?.stop_status === 'stopping'));
  useLayoutEffect(() => {
    if (sentTurn.current) props.onTurn?.(sentTurn.current, inFlight);
  }, [address, inFlight]);
  const keptHistory = helpChat ? [] : history.filter(row=>row.choice==='keep');
  const historyBytes = keptHistory.reduce((size,row)=>size+textBytes(row.entry.text),0);

  useEffect(() => { props.reportAccess?.({folder,enforced:client?.writeRootEnforced ?? false, readOnly:(!!client || helpChat) && effectiveEdit==='read_only'}); }, [folder,client?.writeRootEnforced,client?.id,effectiveEdit,helpChat]);
  useEffect(() => {
    if (phase !== 'terminal' || !address || historyScope.current !== selectedScope || capturedTurn.current === address.click_id) return;
    capturedTurn.current = address.click_id;
    const entries: HistoryDraft[] = [];
    if (sentPrompt.current) entries.push({choice:'exclude',entry:{role:'user',text:sentPrompt.current}});
    if (transcript.text) entries.push({choice:'exclude',entry:{role:'assistant',text:transcript.text}});
    historyAgents.current = [...historyAgents.current, ...entries.map(() => sentAgent.current)].slice(-32);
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
  /** Why the project is read again. It stays on view when the new folders arrive, so that the person knows what to do next. */
  const rereadFor = useRef('');
  useLayoutEffect(() => {
    if (priorScope.current === selectedScope) return;
    priorScope.current = selectedScope;
    scopeEpoch.current++;
    permissionTicket.current++;
    setPermission(undefined);
    setHistory([]);
    historyAgents.current = [];
    setCurating(false);
    historyScope.current = undefined;
    sentPacket.current = undefined;
    sentScope.current = undefined;
    sentWork.current = undefined;
    sentPrompt.current = '';
    setTranscript(emptyTranscript);
    setHelper(undefined);
    setPermissionNotice('');
    setFolder(folders[0] ?? '');
    setCheckingClients(false);
    setCheckFailed(false);
    setProblem(shown => shown && shown === rereadFor.current ? shown : '');
    rereadFor.current = '';
    setHint('');
    setStale(false);
    props.onReview?.(undefined);
    if (!currentTurn.current || phase === 'terminal') {
      currentTurn.current = undefined;
      setAddress(undefined);
      setTranscript(emptyTranscript);
    }
  }, [selectedScope]);
  useLayoutEffect(() => { invalidate(false); }, [items, context]);
  useLayoutEffect(() => { invalidate(true); }, [selectedScope, props.visible]);
  useLayoutEffect(() => () => { mounted.current = false; revision.current++; }, []);

  async function look(turn: BrowserTurnAddress, check: () => void): Promise<Look> {
    let at = 0;
    const observed = await api.read(turn, () => { check(); at = ++order.current; });
    return { ...observed, at };
  }

  function remember(update: Partial<BrowserConversationChoice>) {
    props.choice.current = { client: clientId, edit, activity, includeBase, ...props.choice.current, ...update };
  }

  function showPermission(review?: PermissionReview, mode: EditMode = review?.effective ?? 'read_only', id = clientId) {
    setPermission(review);
    setEdit(mode);
    const held = !props.choice.current?.readOnly && review?.requested.source === 'draft'
      ? { agent: review.policy.agent, saved: review.policy.saved_level ?? null, level: review.requested.level, effective: review.effective ?? null } : undefined;
    remember({ client: id, edit: mode, permission: held });
  }

  function choose(next?: ComposerClient) {
    const { clientId, permission, edit } = live.current;
    invalidate();
    permissionTicket.current++;
    setClientId(next?.id ?? '');
    const choice = next?.id === clientId && permission?.requested.source === 'draft'
      && next.permission?.policy.settings_revision === permission.policy.settings_revision ? { ...permission, action_token: next?.permission?.action_token } : next?.permission;
    const kept = next?.id === clientId && next?.modes.includes(edit) ? edit : undefined;
    setPermissionNotice('');
    showPermission(choice, choice?.effective ?? kept ?? (next?.modes.includes('automatic') ? 'automatic'
      : !next?.modes.length || next.modes.includes('ask_before_editing') ? 'ask_before_editing' : 'read_only'), next?.id ?? '');
  }

  async function restorePermission(held: ConversationPermission, next: ComposerClient, current: () => boolean) {
    const replacement = next.id !== held.agent, policy = next.permission?.policy;
    remember({ client: next.id, permission: held });
    setClientId(next.id);
    setPermission(undefined);
    invalidate(true);
    try {
      if (!policy) throw Error('Missing permission policy');
      const { agent, saved_level: saved } = policy;
      const reconsider = replacement || (saved ?? null) !== held.saved;
      const cap = reconsider ? saved ?? 'full_access' : 'full_access';
      const before = reconsider ? held.effective ?? held.level : held.level;
      const level = cap === 'ask_before_editing' || cap === 'automatic' && before === 'full_access' ? cap : before;
      const review = await api.reviewPermission(agent, level);
      if (review.policy.settings_revision !== policy.settings_revision) throw Error('Permission policy changed');
      if (!current()) return;
      const note = level !== held.level || (review.effective ?? null) !== held.effective ? conversationPermissionNotice(review.effective) : '';
      setPermissionNotice([replacement ? agentReplacement(held.agent, agent) : '', note].filter(Boolean).join(' '));
      showPermission(review, undefined, next.id);
    } catch {
      // Until a fresh review arrives, the remembered choice blocks preparing and sending.
      if (current()) setPermissionNotice('Press Refresh agents to read the permission again.');
    }
  }

  function changePermission(draft?: PermissionLevel, change?: PermissionChange) {
    if (!permission || permissionUnknown || locked.current || inFlight || (conversationReadOnly && change?.action === 'save')) return;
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
        if (present) showPermission(present);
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
      if (draft) {
        setConversationReadOnly(false);
        remember({ readOnly: false });
      }
      setPermissionNotice('');
      showPermission(next);
    });
  }

  /** Looks for the agents again. The chosen agent and the draft stay, and so does a preview that still holds. */
  async function checkClients(keepProblem = false) {
    const ticket = ++checkTicket.current, changes = permissionChanges.current.length;
    const current = () => mounted.current && ticket === checkTicket.current && selectedScope === liveScope.current;
    keepFocus();
    setCheckingClients(true);
    setCheckFailed(false);
    setCopied('');
    if (!keepProblem) setProblem('');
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
      else if (unchanged && (!props.choice.current?.permission || live.current.permission)) {
        setPermission(held => held && { ...held, action_token: next.permission?.action_token });
      }
      else {
        const held = props.choice.current?.permission, change = permissionTicket.current;
        if (held) await restorePermission(held, next, () => current() && change === permissionTicket.current);
        else choose(next);
      }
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
    void checkClients(true);
  }, [selectedScope, props.shown]);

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
        : turn.phase === 'terminal' ? turn.stop_status === 'stopping' : turn.phase !== 'uncertain';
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
      if (!mounted.current) return;
      // The page has taken the new folders, and its notice names them. What to do with the draft stays on view with it.
      const changed = error instanceof ProjectRefusal && error.found === 'changed';
      const why = changed ? FOLDERS_CHANGED : problemText(error, 'The helper request failed.');
      setProblem(why);
      if (changed) rereadFor.current = why;
    }
    finally {
      locked.current = false;
      if (mounted.current) setBusy(false);
    }
  }

  /** `because` says why the page prepares a message again that the person had sent. */
  function prepare(because?: string) {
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
        const next = await onCurrentSelection(projectSelection(project, indexes.map(index => index.id).sort()), selection => api.prepare(selection, conversation, browserId(), client, folder, effectiveEdit, helper.generation,
          { permissionRevision: effectiveEdit === 'read_only' ? undefined : permission?.policy.settings_revision, prompt: draftPrompt, context: !helpChat && context, skill: draftInstruction, history: draftHistory, evidence: helpChat || !context ? [] : draftItems.flatMap(item => item.evidence.removed ? [] : [item.evidence]) }, check));
        if (next.outcome.status === 'blocked') {
          props.onReview?.(undefined);
          setProblem(blockedPreviewMessage(next.outcome));
          const { reason, required_bytes: required, attachment_budget_bytes: allowed } = next.outcome;
          if (reason === 'oversized_pins' && required != null && allowed != null && visit.current === from) props.onOverLimit({ required, allowed });
          return;
        }
        props.onOverLimit(undefined);
        if (visit.current !== from) {
          // Send stays off until the person has seen what goes out.
          props.onReview?.(undefined);
          setProblem('You left the page before the preview was ready. Preview this turn again.');
          return;
        }
        setPreview(next);
        if (because) setProblem(because);
        setTab('Conversation');
        props.onReview?.({
          preview: next, prompt: draftPrompt, history: draftHistory, instruction: draftInstruction,
          items: draftItems, stale: false,
        });
      } catch (error) {
        props.onReview?.(undefined);
        if (!(error instanceof RequestTooLarge)) throw error;
        check();
        const over = { sender: 'The browser' as const, required: error.required, allowed: MAX_REQUEST_BYTES }, evidence = !helpChat && context && draftItems.some(item => !item.evidence.removed);
        setProblem(requestLimitMessage(over, evidence));
        if (evidence && visit.current === from) props.onOverLimit({ ...over, request: true });
      }
    }).finally(() => { if (mounted.current) setPreparing(false); });
  }

  function send() {
    if (!client || !props.visible || !readiness.send || preview?.outcome.status !== 'ready' || !preview.click_id
        || helper?.generation !== preview.owner_generation || locked.current) return;
    const exact: BrowserTurnAddress = {
      owner_generation: preview.owner_generation, conversation_id: conversation, click_id: preview.click_id,
    };
    const retainedApi = composerApi(project.id, capturedBrowserTurn(project.id, exact));
    const frozen = freezeContext(preview, exact), previewed = previewScope(preview);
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
      const found = sent.status === 'refused' && catalogMoved(sent.code) ? await checkProject(project.id, previewed?.revision ?? project.revision) : undefined;
      if (!mounted.current) return;
      if (found === 'same' && sendingRevision === revision.current) {
        // A refused Send is never repeated. A preview only reads, so the page makes the new one, and the person sends it.
        invalidate();
        setPreviewAgain(value => value + 1);
        return;
      }
      if (sendingRevision === revision.current) invalidate(true);
      setStale(false);
      if (sent.status === 'refused') {
        const why = found === 'changed' ? FOLDERS_CHANGED : found === 'unconfirmed' ? 'Nothing was sent. ' + new ProjectRefusal(found, undefined).message
          : found ? SEND_REFUSED : workbenchRefusal(sent.code);
        setProblem(why);
        if (found === 'changed') rereadFor.current = why;
        return;
      }
      const sameScope = sendingEpoch === scopeEpoch.current && selectedScope === liveScope.current;
      historyScope.current = sameScope ? selectedScope : undefined;
      sentPacket.current = sameScope ? frozen : undefined;
      sentScope.current = sameScope ? previewed?.readScope : undefined;
      sentWork.current = sameScope && !helpChat ? {click:exact.click_id,folder:workingDirectory} : undefined;
      sentPrompt.current = sameScope ? prompt : '';
      sentAgent.current = agentDisplayName(client.id);
      sentTurn.current = { address: exact, projectName: project.name, scope: historyScope.current,
        agent: sentAgent.current, prompt: sentPrompt.current, api: retainedApi };
      setTranscript(emptyTranscript);
      submittedPermissions.current.clear();
      unconfirmedAnswers.current.clear();
      currentTurn.current = exact;
      setAddress(exact);
      if (sameScope) setTab('Conversation');
      if (sent.status === 'unknown') setHint('Send is unconfirmed. Check the current turn status.');
    });
  }

  const [previewAgain, setPreviewAgain] = useState(0);
  useEffect(() => { if (previewAgain) prepare(PREVIEW_AGAIN); }, [previewAgain]);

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
  const acknowledge = client && !helpChat && !conversationReadOnly && permission?.acknowledgement_required;
  const readOnlyUnavailable = !!client && conversationReadOnly && !helpChat && !client.modes.includes('read_only');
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
  const unconfirmed = props.foldersCheck && !helpChat && context && included.length > 0 && !inFlight;
  const readiness = unconfirmed ? stopped(props.foldersCheck === 'checking' ? 'Checking the folders of this project…' : 'Check the folders of this project again first.')
    : goneAgent && !inFlight ? stopped(goneAgent + ' is no longer available. Choose an agent.')
    : checkFailed && !inFlight ? stopped('Press Refresh agents to check again.')
    : unread && !inFlight ? stopped('Press Refresh agents to read the permission again.')
    : readOnlyUnavailable && !inFlight ? stopped(READ_ONLY_UNAVAILABLE)
    : !helpChat && !conversationReadOnly && permission && !permission.effective && !inFlight ? stopped('Choose a permission.')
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

  const ask = inFlight && transcript.permissions.length ? workbench.Ask(transcript.permissions, { answer,
    disabled: id => busy || submittedPermissions.current.has(id) }) : null;

  const waitingMessage = !inFlight && !!prompt.trim(), waitingItems = inFlight ? 0 : included.length, runningAgent = inFlight ? sentAgent.current : undefined;
  const waitingDraft = waitingMessage || waitingItems > 0, waitingPermission = transcript.permissions.length > 0;
  useLayoutEffect(() => { props.onWaiting?.({ draft: waitingDraft, permission: waitingPermission, message: waitingMessage, items: waitingItems, runningAgent }); }, [waitingDraft, waitingPermission, waitingMessage, waitingItems, runningAgent]);

  const recorded = useTurnActivity({ project, address: address && transcript.turn && sameScope ? address : undefined, sent: () => ({ packet: sentPacket.current, readScope: sentScope.current }),
    scope: selectedScope, state: observe + '/' + phase + '/' + transcript.turn?.stop_status, progress: transcript.through, running: inFlight });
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
    {failure && sameScope ? workbench.AgentFailure(failure, <AgentRecovery failure={failure} />, phase === 'uncertain',
      { disabled: busy || !readiness.preview, run: () => prepare() }) : null}
  </section>;

  const screens = included.filter(item => 'screen_context' in item.evidence.origin).length;
  const measured = publishedBytes !== undefined ? publishedBytes.toLocaleString() + ' bytes' : sourceBytes.toLocaleString() + ' source bytes';
  const body = <>
    {curating && !reviewingNow && history.length > 0 && workbench.EarlierMessages({ disabled: off, done: () => setCurating(false),
      rows: history.map((row, index) => ({ role: row.entry.role, agent: historyAgents.current[index] ?? sentAgent.current, text: row.entry.text, kept: row.choice === 'keep' })),
      keep: (index, kept) => {
        setHistory(rows => rows.map((item, at) => at === index ? { ...item, choice: kept ? 'keep' : 'exclude' } : item));
        invalidate();
      } })}
    {tab === 'Conversation' && reviewingNow && <p>The message and its evidence are ready for your review.</p>}
    {tab === 'Conversation' && turn}
    {tab === 'Conversation' && toolActivity && workbench.Latest(toolActivity, transcript.permissions.length > 0, () => setTab('Tool activity'))}
    <div hidden={tab !== 'Context'}><h3>Context for the next message</h3>
      <p>{contextSources(included.length - screens, screens) || 'No evidence is selected'} · {preview?.outcome.status === 'ready' ? preview.outcome.receipt.attachment_bytes.toLocaleString() + ' of ' + preview.outcome.receipt.attachment_budget_bytes.toLocaleString() + ' bytes' : measured}</p>
      {workbench.ContextItems(props.shownItems, item => props.openItem(item.key), item => {
        const { origin } = item.evidence;
        return 'screen_context' in origin ? 'Screen' : project.members.find(member => member.id === origin.index_id)?.name ?? 'Indexed source';
      })}</div>
    {tab === 'Tool activity' && props.caseActivity}
    {tab === 'Tool activity' && toolActivity && workbench.Activity(toolActivity, toolActivity.rows?.length
      ? workbenchPresentation.TechnicalDetails({ value: toolActivity.rows, filename: 'airk-turn-activity.json', label: 'Events as JSON' }) : null)}
    {tab === 'Conversation' && props.reviewSummary && <article class="wk-chat-message"><strong>Workbench · review draft</strong><p>{props.reviewSummary}</p></article>}
  </>;

  const options = workbench.Instructions({
    disabled: off, helpChat, activities: activityInstructions, activity,
    base: { on: includeBase, text: baseInstruction, set: on => { setIncludeBase(on); remember({ includeBase: on }); invalidate(); } },
    choose: name => { setActivity(name); remember({ activity: name }); invalidate(); },
    permission: client && permission ? { agent, review: permission, unread, readOnly: conversationReadOnly,
      save: () => changePermission(undefined, { action: 'save', level: permission.requested.level }),
      clear: () => changePermission(undefined, { action: 'clear' }),
      revoke: () => changePermission(undefined, { action: 'revoke_full_access' }) } : undefined,
    status: client && [agent, client.vendorVersion, client.statusLabel].filter(Boolean).join(' · '),
    openProfiles: props.openProfiles,
  });

  const levels: readonly EditMode[] = helpChat ? ['read_only'] : conversationPermissionChoices(client?.modes ?? [], !!permission, conversationReadOnly);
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
      choose: id => {
        const next = agents.find(row => row.id === id), held = props.choice.current?.permission;
        if (!next || !goneAgent || !held) { choose(next); return; }
        const ticket = ++permissionTicket.current, scope = selectedScope;
        void restorePermission(held, next, () => mounted.current && ticket === permissionTicket.current && scope === liveScope.current);
      } },
    refresh: { run: () => void checkClients(), disabled: busy || checkingClients },
    folder: { value: folders.includes(folder) ? folder : '', disabled: recipientOff,
      rows: [...folders.includes(folder) ? [] : [{ id: '', label: folders.length ? 'Choose a folder' : 'No folder yet' }], ...folders.map(path => ({ id: path, label: path }))],
      choose: path => { setFolder(path); invalidate(); } },
    permission: { value: helpChat || conversationReadOnly ? 'read_only' : permission?.requested.level ?? edit, disabled: recipientOff || helpChat || permissionUnknown,
      notice: goneAgent ? `${goneAgent} is no longer available. Choose an agent.` : permissionNotice,
      rows: levels.map(level => ({ id: level, label: EDIT_LEVEL_LABELS[level], disabled: level === 'read_only' && readOnlyUnavailable })),
      choose: id => {
        if (id === 'read_only' && client?.modes.includes(id)) {
          permissionTicket.current++;
          setConversationReadOnly(true);
          remember({ readOnly: true, permission: undefined });
          showPermission(client.permission, edit);
          setPermissionNotice('');
          invalidate();
        } else if (permission) {
          const level = EDITING_LEVELS.find(row => row === id);
          if (level) changePermission(level);
        } else if ((id === 'automatic' || id === 'ask_before_editing') && client?.modes.includes(id)) {
          setConversationReadOnly(false);
          setEdit(id);
          remember({ readOnly: false, edit: id });
          invalidate();
        }
      } },
    writesElsewhere: !!client?.modes.length && !client.writeRootEnforced && !readOnly && folders.includes(folder),
    ask, tab, selected: included.length, activity: address || props.caseActivity ? { count: toolActivity?.rows?.length } : undefined, setup, body,
    selectTab: next => { setTab(next); },
    curate: !reviewingNow && history.length ? <button type="button" class="wk-curate" aria-expanded={curating} onClick={() => setCurating(!curating)}>Curate messages</button> : null,
    evidence: !reviewingNow && !inFlight && !helpChat && included.length ? { attached: context, disabled: off, attach: props.onAttach,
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
    viewEvidence: reviewingNow ? undefined : props.viewEvidence,
    send: { readiness, quiet: props.quiet, preparing, busy, changedSources: snapshotWarnings.length > 0, prepare: () => prepare(), send },
    running: inFlight ? { stop: () => void stop(), check: { checking: checkingTurn, busy, run: () => { setHint(''); setObserve(value => value + 1); } } } : undefined,
  })}</div>;
}
