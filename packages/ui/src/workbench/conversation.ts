// SPDX-License-Identifier: Apache-2.0
// The agent conversation beside the Workbench page: who receives the next message, what goes with it,
// what stops it and the turn in progress. Presentation only: each host keeps the draft and starts the turns.
import type { PermissionReview, WorkbenchAgentFailure, WorkbenchOwnerEvent } from '../../../contracts-gen/i3';
import { digestText } from './digestText';
import { EDIT_LEVEL_LABELS, evidenceBytesLine, PERMISSION_SOURCE_LABELS, type ComposerReadiness } from './composeDraft';
import { indexedVersion } from './search';
import { agentDisplayName } from './roleSurface';
import { activityProblems, type ActivityRow } from './turnActivity';

type Child<N> = N | string | null;
type View<N> = (tag: string, attributes: Record<string, unknown> | null, ...children: Child<N>[]) => N;

export type ConversationTab = 'Conversation' | 'Context' | 'Tool activity';

export type ConversationMenu = {
  value: string;
  rows: readonly { id: string; label: string; disabled?: boolean }[];
  disabled: boolean;
  notice?: string;
  choose(id: string): void;
};

export function conversationPermissionNotice(level: PermissionReview['effective']): string {
  return level ? `Permission changed. Now using ${EDIT_LEVEL_LABELS[level]}.`
    : 'The previous permission is unavailable. Choose a permission before you send.';
}

export function agentReplacement(previous: string, next: string): string {
  return `${agentDisplayName(previous)} is no longer available. You chose ${agentDisplayName(next)}.`;
}

/** A command that the person runs in a terminal. */
export type ConversationCommand = { text: string; copy(event: Event): void; /** What came of the copy. */ copied: string };

/** The recorded events of the turn on view. */
export type ConversationActivity = {
  /** Not there until the first read ends. */
  rows?: readonly ActivityRow[];
  /** More events exist than `rows` holds. */
  more?: boolean;
  notices: readonly string[];
  /** Why there are no events to expect. */
  notice?: string;
  /** Why the last read failed. The events of an earlier read stay. */
  failure?: string;
  /** The evidence that went with the message, as its receipt says. */
  sent?: string;
  reading: boolean;
  read(): void;
};

export type ConversationOptions<N> = {
  collapse?(): void;
  /** The browser helper is not running. Only its command is shown; the draft stays in the host. */
  helper?: { message: string; command: ConversationCommand; check(): void; checking: boolean };
  agent: ConversationMenu;
  refresh: { run(): void; disabled: boolean };
  folder: ConversationMenu;
  permission: ConversationMenu;
  /** Reviewed message summary, taking the place of the three menus while the review is open. */
  reviewed?: readonly { label: string; value: string; code?: boolean; command?: string }[];
  /** The agent can write outside the working folder. */
  writesElsewhere: boolean;
  /** A permission request of the running turn. It stays above the tabs. */
  ask?: N | null;
  tab: ConversationTab;
  selectTab(tab: ConversationTab): void;
  selected: number;
  /** The host has tool activity to show, and how many events when it knows. */
  activity?: { count?: number };
  curate?: N | null;
  /** What keeps the agent from starting, with the way out. */
  setup?: N | null;
  body: N;
  /** Opens the one list of evidence for the next message. */
  viewEvidence?(): void;
  evidence?: { attached: boolean; disabled: boolean; sources: readonly { path: string; lines: string }[]; bytes: number | undefined; prepared?: number; attach(value: boolean): void };
  message?: { value: string; disabled: boolean; problem: string; type(value: string): void };
  options?: N | null;
  notices?: readonly (N | null)[];
  problem: string;
  send: {
    readiness: ComposerReadiness;
    /** The page beside the conversation has the primary action, so Preview is a plain button. */
    quiet?: boolean;
    preparing: boolean;
    busy: boolean;
    /** The sources changed after the preview. The person can look again or send what was reviewed. */
    changedSources: boolean;
    hidePreview?: boolean;
    prepare(): void;
    send(): void;
  };
  /** The turn in progress. Its buttons take the place of Preview and Send. */
  running?: {
    stop(): void;
    /** Asks for the state of the turn. Left out where the host follows the turn by itself. */
    check?: { run(): void; checking: boolean; busy?: boolean };
  };
};

export type InstructionOptions<N> = {
  disabled: boolean;
  helpChat: boolean;
  base: { on: boolean; text: string; set(on: boolean): void };
  activities: readonly { name: string; text: string }[];
  activity: string;
  choose(activity: string): void;
  permission?: { agent: string; review: PermissionReview; unread: boolean; readOnly?: boolean; save(): void; clear(): void; revoke(): void };
  /** The agent, its version and what the service says of it. */
  status?: string;
  openProfiles(): void;
  extra?: N | null;
};

/** Why a preview cannot be sent, and what makes room. */
export function blockedPreviewMessage(outcome: { reason: string; required_bytes?: number | null; attachment_budget_bytes?: number | null }): string {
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

const FAILURE_HEADINGS: Record<WorkbenchAgentFailure['reason'], string> = {
  folder_trust: 'Folder trust', permission: 'Permission', sign_in: 'Sign-in or account', usage_limit: 'Usage limit',
  configuration: 'Configuration', agent_error: 'Agent error', exit_without_diagnostic: 'Agent stopped without a diagnostic',
};

const MAX_SOURCES = 3;
const FIELD = 'wk-conversation-';

/** What a person reads beside the agent's name. */
export function agentState(agent: { available: boolean; statusLabel?: string }): string {
  if (agent.available) return /^Sign-in\b.*\bunverified/.test(agent.statusLabel ?? '') ? 'Sign-in not checked' : 'Ready';
  return /^Not signed in\b/.test(agent.statusLabel ?? '') ? 'Not signed in' : 'Not available';
}

export function conversationComponents<N>(h: View<N>) {
  const action = (label: string, run: (event: Event) => void, options: { primary?: boolean; disabled?: boolean; help?: string } = {}) =>
    h('button', { type: 'button', class: options.primary ? 'wk-primary' : undefined, disabled: options.disabled,
      'data-help-action': options.help, onClick: run }, label);

  function field(label: string, name: string, menu: ConversationMenu, extra: N | null = null): N[] {
    return [h('label', { for: FIELD + name }, label), h('span', null,
      h('select', { id: FIELD + name, value: menu.value, disabled: menu.disabled, 'data-help-action': name,
        onChange: (event: Event) => menu.choose((event.currentTarget as HTMLSelectElement).value) },
      ...menu.rows.map(row => h('option', { key: row.id, value: row.id, disabled: row.disabled, selected: row.id === menu.value }, row.label))), extra,
      menu.notice ? h('small', { role: 'status' }, menu.notice) : null)];
  }

  /** The command, a button that copies it and what came of that. */
  function Command(command: ConversationCommand, more: N | null = null, primary = false): N[] {
    return [h('code', { class: 'command' }, command.text),
      h('div', { class: 'row-actions' }, action('Copy command', command.copy, { primary }), more,
        h('span', { class: 'muted', role: 'status' }, command.copied))];
  }

  /** What is missing before an agent can start, with the way out. */
  function Setup(message: string, options: { button?: N | null; command?: ConversationCommand } = {}): N {
    return h('div', { class: 'setup' }, h('div', { class: 'coverage' }, h('span', null, message), options.button ?? null),
      ...(options.command ? Command(options.command) : []));
  }

  /** One message of a turn. The agent's own text is never read as markup. */
  function Turn(who: 'user' | 'assistant', name: string, text: string, state = ''): N | null {
    if (!text && !state) return null;
    return h('div', { class: 'turn' }, h('strong', null, who === 'user' ? 'You' : name),
      state ? h('span', { class: 'muted' }, ' · ', h('span', { role: 'status' }, state)) : null,
      text || who === 'assistant' ? h('p', who === 'assistant' ? { role: 'log', 'aria-label': 'Agent reply' } : null,
        ...(who === 'assistant' ? digestText(h, text) : [text])) : null);
  }

  function Evidence(evidence: NonNullable<ConversationOptions<N>['evidence']>): N[] {
    const { sources } = evidence;
    return [h('label', { class: 'attach' }, h('input', { type: 'checkbox', checked: evidence.attached, disabled: evidence.disabled,
      'data-help-action': 'include-context', onChange: (event: Event) => evidence.attach((event.currentTarget as HTMLInputElement).checked) }),
    ` Attach selected evidence (${sources.length} ${sources.length === 1 ? 'item' : 'items'})`),
    h('div', { class: 'attached' }, sources.length === 1
      ? h('div', null, h('code', null, sources[0].path), sources[0].lines ? ' · ' + sources[0].lines : null, ' · ' + evidenceBytesLine(evidence.bytes, evidence.attached, evidence.prepared)) : null,
      ...(sources.length === 1 ? [] : [...sources.slice(0, MAX_SOURCES).map((source, at) => h('div', { key: at }, h('code', null, source.path), source.lines ? ' · ' + source.lines : null)),
        sources.length > MAX_SOURCES ? h('div', null, `and ${sources.length - MAX_SOURCES} more under Context`) : null,
        h('div', null, evidenceBytesLine(evidence.bytes, evidence.attached, evidence.prepared))]))];
  }

  function Send(options: ConversationOptions<N>): N[] {
    const { send, running } = options, { readiness } = send;
    // A permission request hides the message box, and what it asks for comes first.
    const why = readiness.message && !send.preparing && !(running && options.ask) ? h('p', { class: 'why', role: 'status' }, readiness.message) : null;
    const row = running ? [action('Stop', running.stop, { primary: !options.ask, help: 'stop-turn' }),
      ...(running.check ? [action(running.check.checking ? 'Checking turn status…' : 'Check turn status', running.check.run,
        { disabled: running.check.checking || running.check.busy, help: 'check-turn' })] : [])]
      : [...!send.hidePreview ? [action(send.preparing ? 'Preparing preview…' : send.changedSources ? 'Refresh preview' : 'Preview outgoing turn', send.prepare,
          { primary: !send.quiet && (send.preparing || !readiness.send), disabled: !readiness.preview || send.busy, help: 'prepare-turn' })] : [],
        action(send.changedSources ? 'Send anyway' : 'Send', send.send,
          { primary: !send.quiet && readiness.send && !send.preparing, disabled: !readiness.send || send.busy, help: 'send-turn' })];
    return [h('div', { class: 'row-actions send' }, ...row), ...(why ? [why] : [])];
  }

  function Conversation(options: ConversationOptions<N>): N {
    const heading = h('div', { class: 'wk-agent-heading' }, h('h2', null, 'Agent conversation'),
      options.collapse ? action('› Collapse', options.collapse, { help: 'collapse-conversation' }) : null);
    const pane = (...children: Child<N>[]) => h('section', { class: 'wk-card wk-agent', 'aria-label': 'Agent conversation' }, heading, ...children);
    const { helper, message } = options;
    if (helper) return pane(h('div', { class: 'wk-agent-tabs' }), h('p', null, helper.message),
      ...Command(helper.command, action('Check again', helper.check, { disabled: helper.checking, help: 'check-helper' }), true),
      h('p', { class: 'why', role: 'status' }, helper.checking ? 'Checking agents…' : 'Your message and selected evidence are kept.'));
    const tabs: ConversationTab[] = ['Conversation', 'Context', ...(options.activity ? ['Tool activity' as const] : [])];
    return pane(
      options.reviewed
        ? h('dl', { class: 'reviewed' }, ...options.reviewed.flatMap(row => [
            h('dt', { key: row.label + '-dt' }, row.label),
            h('dd', { key: row.label + '-dd' },
              ...(row.code ? [h('code', null, row.value)]
                : row.command ? [row.value.split(row.command)[0], h('code', null, row.command), row.value.split(row.command)[1] ?? '']
                : [row.value])),
          ]))
        : h('div', { class: 'recipient' },
            ...field('Agent', 'client', options.agent, action('Refresh agents', options.refresh.run, { disabled: options.refresh.disabled, help: 'check-helper' })),
            ...field('Working folder', 'working-folder', options.folder), ...field('Permission', 'permission-level', options.permission)),
      options.writesElsewhere ? h('p', { class: 'caution' }, 'This client can write elsewhere.') : null,
      options.ask ?? null,
      h('div', { class: 'wk-agent-tabs', role: 'group', 'aria-label': 'Agent views' },
        ...tabs.map(tab => h('button', { key: tab, type: 'button', 'aria-pressed': String(options.tab === tab), onClick: () => options.selectTab(tab) },
          tab === 'Context' && options.selected ? `Context (${options.selected})`
            : tab === 'Tool activity' && options.activity?.count ? `Tool activity (${options.activity.count})` : tab)), options.curate ?? null),
      options.setup ?? null,
      h('div', { class: 'wk-agent-body' }, options.body),
      options.viewEvidence ? h('div', { class: 'row-actions' }, h('button', { type: 'button', class: 'wk-link', 'data-help-action': 'view-selected-evidence',
        onClick: options.viewEvidence }, 'View selected evidence')) : null,
      ...(options.evidence ? Evidence(options.evidence) : []),
      message ? h('label', { class: 'message' }, h('span', null, 'Message'),
        h('textarea', { value: message.value, disabled: message.disabled, placeholder: 'Message the agent about this project…', 'data-help-action': 'message',
          onInput: (event: Event) => message.type((event.currentTarget as HTMLTextAreaElement).value) })) : null,
      message?.problem ? h('div', { class: 'alert', role: 'alert' }, message.problem) : null,
      options.options ?? null,
      ...(options.notices ?? []),
      options.problem ? h('div', { class: 'alert', role: 'alert' }, options.problem) : null,
      ...Send(options));
  }

  const events = (count: number) => count === 1 ? '1 event' : count.toLocaleString('en-US') + ' events';

  /** What happened in one event, with the files in the code font. */
  const Summary = (row: ActivityRow): N => h('span', null,
    ...(row.files && row.summary.endsWith(row.files) ? [row.summary.slice(0, -row.files.length), h('code', null, row.files)] : [row.summary]),
    ...row.gaps.map(gap => ' · ' + gap));

  /** The latest event of the turn, what was refused or failed, and the way to the one list of them all. */
  function Latest(activity: ConversationActivity, asking: boolean, show: () => void): N {
    const { rows = [], failure } = activity, last = rows[rows.length - 1], problems = activityProblems(rows);
    const text = asking ? 'Permission requested' : activity.more ? 'This turn has more events than this page reads'
      : last || failure ? '' : activity.notice || (activity.rows ? 'No tool activity yet' : 'Reading tool activity…');
    const what = text ? h('span', null, text) : last ? Summary(last) : null;
    return h('div', { class: 'latest', role: 'status', 'aria-label': 'Latest tool activity' },
      what ? h('span', { class: 'muted' }, 'Latest') : null, what,
      problems ? h('span', { class: 'refused' }, problems) : null,
      rows.length ? h('button', { type: 'button', class: 'wk-link', onClick: show },
        (activity.more ? 'Show the first ' : rows.length === 1 ? 'Show ' : 'Show all ') + events(rows.length)) : null,
      failure ? h('span', { class: 'refused' }, 'Tool activity could not be read.') : null,
      failure ? h('button', { type: 'button', class: 'wk-link', disabled: activity.reading, onClick: activity.read }, 'Try again') : null);
  }

  /** Every event of the turn once, oldest first. Details says who saw each one and the indexed version it used. */
  function Activity(activity: ConversationActivity, technical: N | null = null): N {
    const { rows = [], failure, notices } = activity;
    return h('section', { class: 'activity', 'aria-label': 'Recorded tool activity', 'aria-busy': String(activity.reading) },
      failure ? h('div', { class: 'coverage', role: 'alert' }, h('span', null, 'Tool activity could not be read. ' + failure),
        h('button', { type: 'button', disabled: activity.reading, onClick: activity.read }, 'Try again')) : null,
      activity.more ? h('div', { class: 'coverage' }, h('span', null, `Only the first ${events(rows.length)} of this turn are shown.`)) : null,
      ...notices.map((text, at) => h('p', { key: 'n-' + at, class: 'muted' }, text)),
      rows.length ? h('ol', { class: 'events', 'aria-label': 'Recorded events' }, ...rows.map(row => h('li', { key: row.id },
        Summary(row), row.problem ? h('span', { class: 'refused' }, ' ' + row.problem) : null)))
        : failure ? null : h('p', { role: 'status' }, activity.notice || (activity.rows ? 'No tool activity yet' : 'Reading tool activity…')),
      h('details', null, h('summary', null, 'Details'),
        activity.sent ? h('p', null, activity.sent) : null,
        rows.length ? h('ol', { class: 'detail-list' }, ...rows.map(row => h('li', { key: row.id },
          (row.witness === 'Workbench' ? 'Seen by Workbench' : row.witness) + (row.revision ? ' · ' + indexedVersion(row.revision) : '')))) : null,
        h('div', { class: 'row-actions' }, h('button', { type: 'button', class: 'wk-link', disabled: activity.reading, onClick: activity.read }, 'Refresh')),
        technical));
  }

  /** What the agent asks for, above the tabs. Each request keeps its buttons until the answer is settled. */
  const changeLabels = { before: 'Before', after: 'After', content: 'New content', patch: 'Proposed patch' };

  function Ask(requests: readonly Extract<WorkbenchOwnerEvent, { kind: 'permission_request' }>[], options: {
      disabled(permission: string): boolean; answer(permission: string, choice: string): void }): N {
    return h('section', { class: 'ask', 'aria-label': 'Permission request', 'aria-live': 'polite' }, h('strong', null, 'Permission requested'),
      ...requests.map(request => {
        const files = request.review?.files;
        return h('div', { key: request.permission_id }, h('p', null, request.action),
          files ? h('div', null, h('p', null, files.paths.length + ' files'),
            h('ul', null, ...files.paths.map((path, index) => h('li', { key: index }, h('code', null, path)))),
            files.refusal ? h('p', null, files.refusal) : null)
            : request.target_path ? h('p', null, 'Target ', h('code', null, request.target_path)) : null,
          request.outside_write_root ? h('p', null, 'The target is outside the working folder.') : null,
          request.review && (request.review.sections.length > 0 || request.review.total_bytes > 0)
            ? h('div', { 'aria-label': 'Proposed change' },
            request.review.shown_bytes < request.review.total_bytes
              ? h('p', null, `Showing ${request.review.shown_bytes.toLocaleString()} of ${request.review.total_bytes.toLocaleString()} bytes.`) : null,
            ...request.review.sections.map(section => h('div', { key: section.file_index ?? section.label },
              h('strong', null, (section.file_index == null ? undefined : files?.paths[section.file_index]) ?? changeLabels[section.label]),
              h('pre', { class: 'wb-compose-text', tabIndex: 0, style: { maxHeight: '12rem', overflow: 'auto' } }, section.text))))
            : h('p', null, 'The agent did not send the proposed change.'),
          h('div', { class: 'row-actions' }, ...request.options.filter(option => option.choice_id === 'allow' || option.choice_id === 'deny')
            .map(option => h('button', { key: option.choice_id, type: 'button', class: option.choice_id === 'allow' ? 'wk-primary' : undefined,
              disabled: options.disabled(request.permission_id), 'data-help-action': 'answer-permission',
              onClick: () => options.answer(request.permission_id, option.choice_id) }, option.label))));
      }));
  }

  /** Why the agent stopped and how to go on. `recovery` holds the steps with their command. */
  function AgentFailure(failure: WorkbenchAgentFailure, recovery: N, uncertain: boolean, retry: { disabled: boolean; run(): void }): N {
    return h('section', { 'aria-label': 'Agent feedback' }, h('h3', null, FAILURE_HEADINGS[failure.reason]), h('p', null, failure.message), recovery,
      uncertain ? h('p', null, 'The previous turn may have run. Check its activity before approving another Send.') : null,
      action('Retry', retry.run, { disabled: retry.disabled }));
  }

  function Instructions(options: InstructionOptions<N>): N {
    const { base, helpChat, permission } = options, selected = options.activities.find(row => row.name === options.activity);
    const review = permission?.review;
    return h('details', { class: 'wk-conversation-options' }, h('summary', null, 'Instructions and saved permission'),
      h('fieldset', { disabled: options.disabled }, h('legend', null, 'Outgoing instructions'),
        h('label', { class: 'wb-disclosure' }, h('input', { type: 'checkbox', 'data-help-action': 'base-instruction', disabled: helpChat, checked: !helpChat && base.on,
          onChange: (event: Event) => base.set((event.currentTarget as HTMLInputElement).checked) }), ' Include base instruction'),
        !helpChat && base.on ? h('pre', { class: 'wb-compose-text' }, base.text) : null,
        h('label', null, 'Activity skill', h('select', { 'data-help-action': 'activity-skill', value: options.activity,
          onChange: (event: Event) => options.choose((event.currentTarget as HTMLSelectElement).value) },
          h('option', { value: '', selected: !options.activity }, 'None'),
          ...options.activities.map(row => h('option', { key: row.name, value: row.name, selected: row.name === options.activity }, row.name)))),
        selected ? h('pre', { class: 'wb-compose-text' }, selected.text) : null),
      permission && review && !helpChat ? h('fieldset', { disabled: options.disabled }, h('legend', null, 'Saved permission for ' + permission.agent),
        ...(permission.unread ? [h('p', null, 'This setting could not be read. Press Refresh agents.')] : [
          h('p', null, permission.readOnly ? 'Read only applies to this conversation and cannot be saved as the default.'
            : `${PERMISSION_SOURCE_LABELS[review.requested.source]}: ${EDIT_LEVEL_LABELS[review.requested.level]}. In effect: ${review.effective ? EDIT_LEVEL_LABELS[review.effective] : 'Unavailable'}.`),
          h('div', { class: 'row-actions' }, permission.readOnly ? null : action('Save for this agent', permission.save),
            review.policy.saved_level ? action('Clear saved level', permission.clear) : null,
            review.policy.full_access_acknowledged ? action('Revoke Full access acknowledgement', permission.revoke) : null)])) : null,
      options.status ? h('p', { class: 'muted' }, options.status) : null,
      options.extra ?? null,
      h('button', { type: 'button', class: 'wk-link', onClick: options.openProfiles }, 'Manage agent profiles'));
  }

  /** The messages of finished turns. Each one that is kept goes out again with the next message. */
  function EarlierMessages(options: { rows: readonly { role: 'user' | 'assistant'; agent: string; text: string; kept: boolean }[]; disabled: boolean;
      keep(index: number, kept: boolean): void; done(): void }): N {
    return h('section', { class: 'earlier', 'aria-label': 'Earlier messages' }, h('h3', null, 'Earlier messages'),
      ...options.rows.flatMap((row, index) => [
        h('label', { key: 'k-' + index, class: 'attach' }, h('input', { type: 'checkbox', checked: row.kept, disabled: options.disabled,
          onChange: (event: Event) => options.keep(index, (event.currentTarget as HTMLInputElement).checked) }),
        row.role === 'user' ? ' Keep my previous question' : ` Keep ${row.agent}’s previous answer`),
        h('p', { key: 't-' + index, class: 'muted wb-compose-text' }, row.text)]),
      h('div', { class: 'row-actions' }, action('Done', options.done, { primary: true })));
  }

  return { Conversation, EarlierMessages, Setup, Turn, Latest, Activity, Ask, AgentFailure, Instructions };
}
