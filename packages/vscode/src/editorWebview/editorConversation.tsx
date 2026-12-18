// SPDX-License-Identifier: Apache-2.0
// The agent conversation of the VS Code Workbench, on the same parts as the browser's. The extension host
// keeps the draft, checks the agents and runs the turn; this page shows them and says what the person pressed.
import { h, type ComponentChildren, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { agentReplacement, agentState, blockedPreviewMessage, conversationPermissionNotice, conversationComponents, type ConversationActivity, type ConversationCommand, type ConversationTab } from '../../../ui/src/workbench/conversation';
import { composerReadiness, conversationPermissionChoices, EDITING_LEVELS, EDIT_LEVEL_LABELS, READ_ONLY_UNAVAILABLE, evidenceText, signInCommand, textBytes, type ContextItem } from '../../../ui/src/workbench/composeDraft';
import { turnState } from '../../../ui/src/workbench/turnActivity';
import { turnSettled } from '../../../ui/src/workbench/turnTranscript';
import { agentDisplayName } from '../../../ui/src/workbench/roleSurface';
import { presentationComponents } from '../../../ui/src/presentation';
import { snapshotWarningText } from '../../../ui/src/workbench/disposition';
import { AGENT_CATALOG } from '../../../contracts-gen/i3.agent-catalog';
import { AgentRecovery } from '../../../admin/src/AgentRecovery';
import type { ComposerClient, ComposerState, PreviewProjection, SearchState, WindowStep } from '../workbench/contracts';
import { requestProblem } from './editorContext';
import { stepCard } from './editorSearch';

const element = (tag: string, props: Record<string, unknown> | null, ...children: ComponentChildren[]) => h(tag, props, ...children);
const talk = conversationComponents<ComponentChildren>(element);
const ui = presentationComponents<ComponentChildren>(element);
type Send = (message: Record<string, unknown>) => void;

/** What the page knows of the instructions. The page gets them from its own document, so they are not sent with every state. */
export type InstructionCatalog = { base: string; activities: readonly { name: string; text: string }[] };

const MAX_MESSAGE = 8192, MAX_KEPT = 16_384, MAX_DRAFT = 256 * 1024;
const platform = navigator.platform.startsWith('Win') ? 'windows' : navigator.platform.startsWith('Mac') ? 'macos' : 'linux';
const SUPPORTED_AGENTS = AGENT_CATALOG[platform].filter(agent => agent.launch_workbench).map(agent => agent.display_name)
  .sort().join(', ').replace(/, ([^,]+)$/, ' or $1');

/** An agent that VS Code found the program of. */
const installed = (client: ComposerClient) => !!client.executable && client.executable !== 'Unknown';
const usable = (client: ComposerClient) => client.editModes.length > 0 && client.capabilitiesVerified;

/** The turn goes on: Stop is in view and nothing new is sent. A turn that AIRK no longer holds does not. */
export function turnInFlight(c: ComposerState): boolean {
  if (c.lost) return false;
  if (c.sending) return true;
  const turn = c.turn;
  if (!turn) return !!c.unconfirmed;
  return turn.agent_failure ? !turnSettled(turn) : turn.phase !== 'terminal' || turn.stop_status === 'stopping';
}

async function copyText(text: string): Promise<string> {
  try { await navigator.clipboard.writeText(text); return 'Copied.'; }
  catch { return 'Could not copy. Select the command and copy it.'; }
}

/** Whether the review of the prepared message can be on view: it is ready, current and nothing runs. */
const reviewable = (c: ComposerState) => !!c.preview?.request && !c.preview.blocked && !c.previewStale && !turnInFlight(c);

function readableScope(preview?: PreviewProjection): string {
  const scope = preview?.previewBinding?.scope;
  if (!scope) return 'AIRK could not name the readable folders.';
  if (!scope.project_ids.length && !scope.index_ids.length) return 'No readable folders';
  const names = preview.scopeNames;
  const assigned = new Set<string>();
  const folder = (id: string) => names?.folders.find(row => row.id === id)?.name ?? 'AIRK could not name folder ' + id;
  const projects = scope.project_ids.map(id => {
    const project = names?.projects.find(row => row.id === id);
    const members = scope.index_ids.filter(index => project?.members?.includes(index));
    members.forEach(index => assigned.add(index));
    const name = project?.name ?? 'AIRK could not name project ' + id;
    return name + ': ' + (members.length ? members.map(folder).join(', ')
      : project?.members ? 'No folders in this preview' : 'AIRK could not confirm the folders for this project');
  });
  const remaining = scope.index_ids.filter(id => !assigned.has(id)).map(folder);
  return [...projects, ...(projects.length && remaining.length
    ? ['Folders without a confirmed project: ' + remaining.join(', ')] : remaining)].join(' · ');
}

export function EditorConversation(props: {
  state: SearchState; send: Send; items: readonly ContextItem[]; catalog: InstructionCatalog;
  tab: ConversationTab; selectTab(tab: ConversationTab): void; reviewOpen: boolean;
  context: JSX.Element; collapse(): void; viewEvidence(): void;
  /** A field of another page that has to be corrected before the next preview. */
  blocked?: string;
  /** The page beside the conversation has the primary action. */
  quiet: boolean;
}): JSX.Element {
  const { state, send, items, catalog, tab } = props, c = state.composer, step: WindowStep | undefined = state.step;
  const agents = c.clients.filter(installed), client = agents.find(row => row.id === c.selectedClient);
  const inFlight = turnInFlight(c);
  const [copied, setCopied] = useState('');
  const [curating, setCurating] = useState(false);
  // The message is typed here. The text of the host replaces it only once the host has the last text that was typed.
  const [text, setText] = useState(c.prompt);
  const typed = useRef<string>();
  useLayoutEffect(() => {
    if (typed.current === undefined) setText(c.prompt);
    else if (typed.current === c.prompt) typed.current = undefined;
  }, [c.prompt]);
  // The agents are looked for once the conversation is on view in a window that can start them.
  useLayoutEffect(() => {
    if (!step && !c.checked && !c.checking && !c.checkFailed) send({ type: 'composer.clients' });
  }, [step?.id, c.checked, c.checking]);
  const agent = client ? agentDisplayName(client.id) : '';
  const folders = c.folders ?? [], folder = c.folder && folders.includes(c.folder) ? c.folder : '';
  const included = items.filter(item => !item.evidence.removed);
  const kept = c.helpChat ? [] : c.history.filter(row => row.kept);
  const keptBytes = kept.reduce((sum, row) => sum + textBytes(row.text), 0);
  const messageBytes = textBytes(text);
  const tooLong = messageBytes > MAX_MESSAGE ? 'The message exceeds 8,192 bytes.'
    : keptBytes > MAX_KEPT ? 'The kept messages exceed 16,384 bytes. Keep fewer of them.' : '';
  // A preview that the draft has left behind stays in the review. Here it counts as none.
  const preview = c.previewStale ? undefined : c.preview, blocked = preview?.blocked;
  const ready = !!preview?.request && !blocked;
  const readOnly = c.helpChat || c.readOnly;
  const readOnlyUnavailable = !!client && !c.helpChat && c.readOnly && !client.editModes.includes('read_only');
  const acknowledge = !!client && !readOnly && !!c.permission?.acknowledgement_required;
  const unread = !!c.permissionUnknown && !c.helpChat;
  const goneAgent = c.checked && !c.checkFailed && c.selectedClient && !client ? agentDisplayName(c.selectedClient) : '';
  const found = composerReadiness({
    host: 'vscode', projectId: state.project ?? '', turnRunning: inFlight,
    agentsChecked: !!c.checked && !c.checking, helperMissing: false, agentCount: agents.length,
    agent: client && { name: agent, available: usable(client), statusLabel: client.unavailableReason },
    hasFolders: folders.length > 0, workingFolder: folder, message: text,
    fullAccessNeedsAcknowledgement: acknowledge, preview: ready ? 'ready' : c.previewStale ? 'stale' : 'none',
  });
  const stopped = (reason: string): typeof found => ({ ...found, message: reason, preview: false, send: false });
  const effective = readOnly ? 'read_only' : c.permission?.effective ?? (c.askBeforeEditing ? 'ask_before_editing' : 'automatic');
  const readiness = step && !inFlight ? stopped(stepCard(step).reason)
    : goneAgent && !inFlight ? stopped(goneAgent + ' is no longer available. Choose an agent.')
    : c.checkFailed && !inFlight ? stopped('Press Refresh agents to check again.')
    : unread && !inFlight ? stopped('Press Refresh agents to read the permission again.')
    : readOnlyUnavailable && !inFlight ? stopped(READ_ONLY_UNAVAILABLE)
    : !readOnly && c.permission && !c.permission.effective && !inFlight ? stopped('Choose a permission.')
    : tooLong && found.preview ? stopped('Shorten the message or keep fewer earlier messages.')
    : props.blocked && found.preview && !c.helpChat && c.contextEnabled && included.length ? stopped(props.blocked)
    : found.preview && !c.helpChat && client && !client.editModes.includes(effective) ? stopped('Choose a permission.') : found;
  const reviewingNow = props.reviewOpen && reviewable(c);
  const instructionNames = c.helpChat ? 'None' : [c.includeBase !== false ? 'Base instruction' : '', c.activity ?? ''].filter(Boolean).join(', ') || 'None';
  const binding = preview?.binding;
  const project = state.projects?.find(row => row.id === state.project);
  const reviewed = reviewingNow ? [
    { label: 'Agent', value: binding?.destination ?? preview?.request?.destination ?? agent },
    { label: 'Working folder', value: binding?.working_directory ?? folder, code: true },
    { label: 'Permission', value: EDIT_LEVEL_LABELS[binding?.effective_edit_mode ?? effective] },
    { label: 'Can read', value: c.helpChat ? 'Release guides' : readableScope(preview) },
    { label: 'Billing', value: 'Unknown' },
    { label: 'Earlier messages', value: kept.length ? kept.length + (kept.length === 1 ? ' message' : ' messages') : 'None' },
    { label: 'Instructions', value: instructionNames },
    { label: 'Sub-agents', value: 'Off. The terminal Workbench can allow them with /subagents on.', command: '/subagents on' },
  ] : undefined;
  const command = (value: string): ConversationCommand => ({ text: value, copied, copy: () => { void copyText(value).then(setCopied); } });
  const signIn = client && !client.editModes.length ? signInCommand(client.unavailableReason) : undefined;
  const busy = c.sending || !!c.changingPermission || !!state.feedback.submitting;
  const off = busy || inFlight;
  const setup = step || !c.checked || reviewingNow ? null
    : !agents.length ? talk.Setup('No supported agents were found. Install ' + SUPPORTED_AGENTS + '.',
      { button: <button type="button" onClick={() => send({ type: 'management.open', screen: 'agents' })}>Open Agents in Management</button> })
    : signIn ? talk.Setup(agent + ' is not signed in. Run this in a terminal, then press Refresh agents.', { command: command(signIn) })
    : acknowledge && !unread ? talk.Setup(c.permission!.warning, { button: <button type="button" disabled={off}
      onClick={() => send({ type: 'composer.acknowledge' })}>I acknowledge the Full access risk</button> })
    : null;
  const pending = inFlight ? c.pendingPermissions ?? [] : [];
  const answering = new Set(c.answering ?? []);
  const ask = pending.length ? talk.Ask(pending, { disabled: id => answering.has(id),
    answer: (permissionId, choiceId) => send({ type: 'composer.answer', permissionId, choiceId }) }) : null;
  const turn = c.turn, sentAgent = c.submission ? agentDisplayName(c.submission.client.id) : agent;
  const failure = turn?.agent_failure;
  const activityRead = state.turnActivity && turn && state.turnActivity.click === turn.receipt.click_id ? state.turnActivity : undefined;
  const toolActivity: ConversationActivity | undefined = turn && !c.earlierScope ? {
    rows: activityRead?.page?.rows, more: activityRead?.more, notices: activityRead?.page?.notices ?? [], notice: activityRead?.notice,
    reading: !!activityRead?.reading, read: () => send({ type: 'turn.activity' }), failure: activityRead?.failure,
  } : undefined;
  const turnView = !turn && !c.sending && !c.unconfirmed && !c.lost ? null : <section aria-label="Current turn">
    {c.earlierScope ? <p role="status">{inFlight ? 'Turn started in a previous scope. Stop is available.' : 'The turn from before the project changed has ended.'}</p> : <>
      {talk.Turn('user', '', c.submission?.preview.request?.prompt ?? '')}
      {talk.Turn('assistant', sentAgent, c.transcript?.text ?? '',
        c.lost ? 'Not known' : !turn ? (c.sending ? 'Sending…' : 'Checking turn status…') : ask ? 'Waiting for permission' : turnState(turn))}
    </>}
    {c.transcript?.gap ? <p role="status">Some earlier reply output is unavailable.</p> : null}
    {c.hint ? <p role="status">{c.hint}</p> : null}
    {failure && !c.earlierScope ? talk.AgentFailure(failure, <AgentRecovery failure={failure} />, turn!.phase === 'uncertain',
      { disabled: busy || !readiness.preview, run: () => send({ type: 'composer.preview' }) }) : null}
  </section>;
  const body = <>
    {curating && !reviewingNow && c.history.length ? talk.EarlierMessages({ disabled: off, done: () => setCurating(false),
      rows: c.history.map(row => ({ role: row.role, agent: row.agent ? agentDisplayName(row.agent) : sentAgent, text: row.text, kept: row.kept })),
      keep: (index, kept) => send({ type: 'composer.history', index, kept }) }) : null}
    {tab === 'Conversation' && reviewingNow ? <p>The message and its evidence are ready for your review.</p> : null}
    {tab === 'Conversation' ? turnView : null}
    {tab === 'Conversation' && toolActivity ? talk.Latest(toolActivity, pending.length > 0, () => props.selectTab('Tool activity')) : null}
    <div hidden={tab !== 'Context'}>{props.context}</div>
    {tab === 'Tool activity' && toolActivity ? talk.Activity(toolActivity, toolActivity.rows?.length
      ? ui.TechnicalDetails({ value: toolActivity.rows, filename: 'airk-turn-activity.json', allowDownload: false }) : null) : null}
  </>;
  const sourceBytes = included.some(item => item.withheld) ? undefined : included.reduce((sum, item) => sum + textBytes(evidenceText(item.evidence)), 0);
  const prepared = ready ? textBytes(preview!.request!.attachment_utf8) : undefined;
  const levels = c.helpChat ? ['read_only'] as const : conversationPermissionChoices(client?.editModes ?? [], !!c.permission, c.readOnly);
  const recipientOff = off || !!step || !client || !usable(client) || !folders.length;
  const problem = c.problem ?? (blocked ? blockedPreviewMessage({ reason: blocked.reason, required_bytes: blocked.requiredBytes, attachment_budget_bytes: blocked.budget })
    : requestProblem(c) ?? c.previewError ?? '');
  const options = talk.Instructions({
    disabled: off, helpChat: c.helpChat, activities: catalog.activities, activity: c.activity ?? '',
    base: { on: c.includeBase !== false, text: catalog.base, set: on => send({ type: 'composer.instructions', base: on, activity: c.activity ?? '' }) },
    choose: name => send({ type: 'composer.instructions', base: c.includeBase !== false, activity: name }),
    permission: client && c.permission ? { agent, review: c.permission, unread, readOnly: c.readOnly,
      save: () => send({ type: 'composer.saveLevel' }), clear: () => send({ type: 'composer.clearLevel' }), revoke: () => send({ type: 'composer.revoke' }) } : undefined,
    status: client ? [agent, client.vendorVersion, client.statusLabel ?? client.unavailableReason].filter(Boolean).join(' · ') : undefined,
    openProfiles: () => send({ type: 'composer.manageProfiles' }),
  });
  const agentRows = agents.length ? [...client ? [] : [{ id: '', label: 'Choose an agent' }], ...agents.map(row => {
    const said = agentState({ available: usable(row), statusLabel: row.statusLabel ?? row.unavailableReason });
    return { id: row.id, label: agentDisplayName(row.id) + ' · ' + said, disabled: said === 'Not available' && row.id !== c.selectedClient };
  })] : [{ id: '', label: step?.id === 'connecting' ? 'Checking agents…' : step ? 'Not checked yet' : c.checking || !c.checked && !c.checkFailed ? 'Checking agents…' : c.checkFailed ? 'Not checked' : 'No agent found' }];
  return <div class="wb-compose" id="project-chat">{talk.Conversation({
    collapse: props.collapse, reviewed,
    agent: { value: client?.id ?? '', disabled: off || !!step || !agents.length, rows: agentRows, choose: id => send({ type: 'composer.client', id }) },
    refresh: { run: () => send({ type: 'composer.clients' }), disabled: busy || !!c.checking || !!step },
    folder: { value: folder, disabled: recipientOff || folders.length < 2,
      rows: folders.length ? [...folder ? [] : [{ id: '', label: 'Choose a folder' }], ...folders.map(path => ({ id: path, label: path }))]
        : [{ id: '', label: step ? 'No folder yet' : 'No local folder' }],
      choose: path => send({ type: 'composer.folder', path }) },
    permission: { value: readOnly ? 'read_only' : c.permission?.requested.level ?? effective, disabled: recipientOff || c.helpChat || unread,
      notice: goneAgent ? `${goneAgent} is no longer available. Choose an agent.` : [
        c.replacedAgent ? agentReplacement(c.replacedAgent, c.selectedClient) : '',
        c.permissionChanged ? conversationPermissionNotice(c.permission?.effective) : '',
      ].filter(Boolean).join(' '),
      rows: levels.map(level => ({ id: level, label: EDIT_LEVEL_LABELS[level], disabled: level === 'read_only' && !!readOnlyUnavailable })),
      choose: id => {
        if (id === 'read_only') send({ type: 'composer.level', level: id });
        else if (c.permission) {
          const level = EDITING_LEVELS.find(row => row === id);
          if (level) send({ type: 'composer.level', level });
        } else if (id === 'ask_before_editing' || id === 'automatic') send({ type: 'composer.ask', enabled: id === 'ask_before_editing' });
      } },
    writesElsewhere: !!client && usable(client) && !client.writeRootEnforced && effective !== 'read_only' && !!folder,
    ask, tab, selected: included.length, selectTab: props.selectTab,
    activity: turn && !c.earlierScope ? { count: toolActivity?.rows?.length } : undefined, setup, body,
    curate: !reviewingNow && c.history.length ? <button type="button" class="wk-curate" aria-expanded={curating} onClick={() => setCurating(!curating)}>Curate messages</button> : null,
    evidence: !reviewingNow && !inFlight && !c.helpChat && included.length ? {
      attached: c.contextEnabled, disabled: off, attach: value => send({ type: 'composer.context', enabled: value }),
      bytes: sourceBytes, prepared,
      sources: included.map(({ title, evidence: { origin, lines } }) => ({ path: 'screen_context' in origin ? title : origin.source_relative_path,
        lines: lines ? (lines.first === lines.last ? 'line ' + lines.first : 'lines ' + lines.first + '–' + lines.last) : '' })) } : undefined,
    message: reviewingNow || (inFlight && (ask || tab !== 'Conversation')) ? undefined : {
      value: inFlight && !c.earlierScope && turn && turn.phase !== 'uncertain' ? '' : text, disabled: off || !!step,
      problem: messageBytes > MAX_DRAFT ? 'The message is too long to keep. Shorten it.' : tooLong,
      type: value => { setText(value); if (textBytes(value) <= MAX_DRAFT) { typed.current = value; send({ type: 'composer.prompt', text: value }); } } },
    options: reviewingNow || inFlight ? null : options,
    notices: [
      c.helpChat ? <p>Read only. Release documentation only. Claude API usage may be billed.</p> : null,
      !reviewingNow && kept.length ? <p class="wk-history-count">Curated history · {kept.length} messages · {keptBytes.toLocaleString('en-US')} bytes</p> : null,
      preview?.snapshotWarnings?.length ? <p role="status">{snapshotWarningText(preview.snapshotWarnings, id => project?.indexes.find(index => index.id === id)?.name)}</p> : null,
      inFlight && c.admissionWarnings?.length ? <p role="status">{snapshotWarningText(c.admissionWarnings, id => project?.indexes.find(index => index.id === id)?.name)}</p> : null,
      state.feedback.submitting ? <p class="notice" role="status">Feedback is still posting. Preview and Send are available when it finishes.</p> : null,
    ],
    problem,
    viewEvidence: reviewingNow ? undefined : props.viewEvidence,
    send: { readiness, hidePreview: !state.project && !c.helpChat, quiet: props.quiet, preparing: !!c.preparing, busy: busy || !!c.preparing, changedSources: !!preview?.snapshotWarnings?.length,
      prepare: () => send({ type: 'composer.preview' }), send: () => send({ type: 'composer.send' }) },
    running: inFlight ? { stop: () => send({ type: 'composer.stop' }) } : undefined,
  })}</div>;
}
