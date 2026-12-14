// SPDX-License-Identifier: Apache-2.0
// The agent conversation beside the Workbench page: who receives the next message, what goes with it,
// what stops it and the turn in progress. Presentation only: each host keeps the draft and starts the turns.
import { digestText } from './digestText';
import { evidenceBytesLine, type ComposerReadiness } from './composeDraft';

type Child<N> = N | string | null;
type View<N> = (tag: string, attributes: Record<string, unknown> | null, ...children: Child<N>[]) => N;

export type ConversationTab = 'Conversation' | 'Context' | 'Tool activity';

export type ConversationMenu = {
  value: string;
  rows: readonly { id: string; label: string; disabled?: boolean }[];
  disabled: boolean;
  choose(id: string): void;
};

/** A command that the person runs in a terminal. */
export type ConversationCommand = { text: string; copy(): void; /** What came of the copy. */ copied: string };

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
  /** The host has tool activity to show. */
  activity: boolean;
  curate?: N | null;
  /** What keeps the agent from starting, with the way out. */
  setup?: N | null;
  body: N;
  evidence?: { attached: boolean; disabled: boolean; sources: readonly { path: string; lines: string }[]; bytes: number; prepared?: number; attach(value: boolean): void };
  message?: { value: string; disabled: boolean; problem: string; type(value: string): void };
  options?: N | null;
  notices?: readonly (N | null)[];
  problem: string;
  send: {
    readiness: ComposerReadiness;
    preparing: boolean;
    busy: boolean;
    /** The sources changed after the preview. The person can look again or send what was reviewed. */
    changedSources: boolean;
    prepare(): void;
    send(): void;
  };
  /** The turn in progress. Its buttons take the place of Preview and Send. */
  running?: { stop(): void; check(): void; checking: boolean };
};

const MAX_SOURCES = 3;
const FIELD = 'wk-conversation-';

/** What a person reads beside the agent's name. */
export function agentState(agent: { available: boolean; statusLabel?: string }): string {
  if (agent.available) return /^Sign-in\b.*\bunverified/.test(agent.statusLabel ?? '') ? 'Sign-in not checked' : 'Ready';
  return /^Not signed in\b/.test(agent.statusLabel ?? '') ? 'Not signed in' : 'Not available';
}

export function conversationComponents<N>(h: View<N>) {
  const action = (label: string, run: () => void, options: { primary?: boolean; disabled?: boolean; help?: string } = {}) =>
    h('button', { type: 'button', class: options.primary ? 'wk-primary' : undefined, disabled: options.disabled,
      'data-help-action': options.help, onClick: run }, label);

  function field(label: string, name: string, menu: ConversationMenu, extra: N | null = null): N[] {
    return [h('label', { for: FIELD + name }, label), h('span', null,
      h('select', { id: FIELD + name, value: menu.value, disabled: menu.disabled, 'data-help-action': name,
        onChange: (event: Event) => menu.choose((event.currentTarget as HTMLSelectElement).value) },
      ...menu.rows.map(row => h('option', { key: row.id, value: row.id, disabled: row.disabled, selected: row.id === menu.value }, row.label))), extra)];
  }

  /** The command, a button that copies it and what came of that. */
  function Command(command: ConversationCommand, more: N | null = null): N[] {
    return [h('code', { class: 'command' }, command.text),
      h('div', { class: 'row-actions' }, action('Copy command', command.copy), more,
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
    const why = readiness.message && !send.preparing ? h('p', { class: 'why', role: 'status' }, readiness.message) : null;
    const row = running ? [action('Stop', running.stop, { primary: true, help: 'stop-turn' }),
      action('Check turn status', running.check, { disabled: running.checking, help: 'check-turn' })]
      : [action(send.preparing ? 'Preparing preview…' : send.changedSources ? 'Refresh preview' : 'Preview outgoing turn', send.prepare,
          { primary: send.preparing || !readiness.send, disabled: !readiness.preview || send.busy, help: 'prepare-turn' }),
        action(send.changedSources ? 'Send anyway' : 'Send', send.send,
          { primary: readiness.send && !send.preparing, disabled: !readiness.send || send.busy, help: 'send-turn' })];
    return [h('div', { class: 'row-actions send' }, ...row), ...(why ? [why] : [])];
  }

  function Conversation(options: ConversationOptions<N>): N {
    const heading = h('div', { class: 'wk-agent-heading' }, h('h2', null, 'Agent conversation'),
      options.collapse ? action('› Collapse', options.collapse) : null);
    const pane = (...children: Child<N>[]) => h('section', { class: 'wk-card wk-agent', 'aria-label': 'Agent conversation' }, heading, ...children);
    const { helper, message } = options;
    if (helper) return pane(h('div', { class: 'wk-agent-tabs' }), h('p', null, helper.message),
      ...Command(helper.command, action('Check again', helper.check, { disabled: helper.checking, help: 'check-helper' })),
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
          tab === 'Context' && options.selected ? `Context (${options.selected})` : tab)), options.curate ?? null),
      options.setup ?? null,
      h('div', { class: 'wk-agent-body' }, options.body),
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

  return { Conversation, Setup, Turn };
}
