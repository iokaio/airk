// SPDX-License-Identifier: Apache-2.0
import type { EditMode, DispositionEvidence, EvidenceDraft, EvidenceEdit, QualifiedOrigin, ScreenOperation, WindowScopeSelection } from '../../../contracts-gen/i3';

const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { fatal: true });
export const textBytes = (text: string): number => encoder.encode(text).length;

export type ContextItem = {
  key: string;
  title: string;
  evidence: EvidenceDraft;
  excerpt?: string;
  sourceHash?: string;
  /** The path that a read of the index takes, where it differs from the path in the source folder. */
  indexedPath?: string;
  /** The host has not confirmed that its folder can still be read, so no page shows its text: for a VS Code window, or for the project of a browser page. */
  withheld?: boolean | 'project';
};

export function browserId(): string {
  return crypto.randomUUID().replaceAll('-', '');
}

export function contextItem(key: string, title: string, origin: QualifiedOrigin, text: string,
    lines: EvidenceDraft['lines'], pinned = false): ContextItem {
  return {
    key, title,
    evidence: {
      id: browserId(), origin, lines, original_text: text,
      edit: 'original', pinned, removed: false,
    },
  };
}

export function screenContextItem(operation: ScreenOperation, readScope: string, original: string): ContextItem {
  const labels: Record<ScreenOperation, string> = {
    review_changes: 'Changed-file review', covering_tests: 'Covering tests',
    related_code: 'Related code', session_map: 'Session map',
  };
  const key = browserId();
  return {
    key, title: labels[operation],
    evidence: {
      id: key, origin: { screen_context: { operation, read_scope_id: readScope } },
      lines: null, original_text: original, edit: 'original', pinned: false, removed: false,
    },
  };
}

export function evidenceText(evidence: EvidenceDraft): string {
  const edit = evidence.edit;
  if (edit === 'original') return evidence.original_text;
  if ('replace' in edit) return edit.replace;
  return decoder.decode(encoder.encode(evidence.original_text).subarray(edit.trim.start, edit.trim.end));
}

export const EXCERPT_WITHHELD = 'Excerpt hidden until AIRK confirms that this window can read it.';
export const withheldReason = (item: Pick<ContextItem, 'withheld'>): string =>
  item.withheld === 'project' ? 'Excerpt hidden until AIRK confirms the folders of this project.' : EXCERPT_WITHHELD;
/** What a page may show of an item: its excerpt, or why that is hidden. */
export const shownExcerpt = (item: ContextItem, text = evidenceText(item.evidence)): string => item.withheld ? withheldReason(item) : text;

/** Keep the selected text and recorded source identity for each saved citation. */
export function dispositionEvidence(items: readonly ContextItem[], selection: WindowScopeSelection): DispositionEvidence[] {
  const result: DispositionEvidence[] = [];
  for (const { evidence, sourceHash } of items) {
    if (evidence.removed) continue;
    const { origin } = evidence;
    if (!('index_id' in origin)) throw Error('A saved citation requires an indexed source. Remove the screen item or select its source.');
    if (!selection.index_ids.includes(origin.index_id) || !origin.project_ids.some(id => selection.project_ids.includes(id))) {
      throw Error('A selected passage belongs to another project. Select it again in this project.');
    }
    result.push({ id: evidence.id, excerpt: evidenceText(evidence), locator: {
      index_id: origin.index_id, source_root_id: origin.source_root_id, source_relative_path: origin.source_relative_path,
      publication: origin.publication.token, lines: evidence.lines, content_sha256: sourceHash ?? null,
    } });
  }
  return result;
}

export function evidenceState(evidence: EvidenceDraft): string {
  if (evidence.removed) return 'Removed';
  if (evidence.edit === 'original') return 'Original';
  return 'trim' in evidence.edit ? 'Trimmed' : 'Edited';
}

function originalOffset(text: string, position: number): number | undefined {
  let original = 0;
  for (let visible = 0; visible < position; visible++) {
    if (original === text.length) return undefined;
    original += text[original] === '\r' && text[original + 1] === '\n' ? 2 : 1;
  }
  const before = text.charCodeAt(original - 1), after = text.charCodeAt(original);
  if (before >= 0xd800 && before <= 0xdbff && after >= 0xdc00 && after <= 0xdfff) return undefined;
  return original;
}

/** Textarea offsets count UTF-16 code units after newline normalization. Rust trims original UTF-8 bytes. */
export function trimSelection(text: string, first: number, last: number): Extract<EvidenceEdit, { trim: { start: number; end: number } }> | undefined {
  if (!Number.isInteger(first) || !Number.isInteger(last) || first < 0 || first >= last) return undefined;
  const start = originalOffset(text, first), end = originalOffset(text, last);
  return start !== undefined && end !== undefined
    ? { trim: { start: textBytes(text.slice(0, start)), end: textBytes(text.slice(0, end)) } }
    : undefined;
}

export const EDITING_LEVELS = ['ask_before_editing', 'automatic', 'full_access'] as const;

/** The conversation can use a mode that cannot become a saved editing level. */
export function conversationPermissionChoices(modes: readonly EditMode[], reviewed: boolean, readOnly?: boolean): readonly EditMode[] {
  const editing = reviewed ? EDITING_LEVELS : EDITING_LEVELS.filter(level => level !== 'full_access' && modes.includes(level));
  return readOnly || modes.includes('read_only') ? [...editing, 'read_only'] : editing;
}

export const READ_ONLY_UNAVAILABLE = 'Read only is unavailable for this agent. Choose another permission or agent.';

export const EDIT_LEVEL_LABELS = {
  read_only: 'Read only',
  ask_before_editing: 'Ask before editing',
  automatic: 'Edit automatically',
  full_access: 'Full access',
} as const;

export const PERMISSION_SOURCE_LABELS = {
  factory: 'Default setting',
  saved: 'Saved setting',
  draft: 'This review',
} as const;

const bytes = (count: number): string => count.toLocaleString('en-US') + (count === 1 ? ' byte' : ' bytes');

/**
 * The size of the selected evidence. `selected` counts its text. `prepared` is the size that the service
 * gives for the evidence of a preview that is still valid: only that one is the size that will be sent.
 */
/** `selected` is missing while an excerpt is hidden. */
export function evidenceBytesLine(selected: number | undefined, attached: boolean, prepared?: number): string {
  if (selected === undefined) return EXCERPT_WITHHELD;
  if (!attached) return '0 bytes will be sent' + (selected ? ' · ' + bytes(selected) + ' kept in the draft' : '');
  return prepared === undefined ? bytes(selected) + ' of selected text' : bytes(prepared) + ' will be sent';
}
/** The saves of reviews whose answer is not known. Only their own project can check them. */
export const unsettledSaveLine = (saves: number, project: string): string =>
  `AIRK could not confirm ${saves} review ${saves === 1 ? 'save' : 'saves'} in ${project}. Use Check Records there.`;
/** Names what is waiting in a project, and the choice, before the person switches to another one. */
export function waitingDraftLine(waiting: { message: boolean; items: number; saves?: number; project: string; next: string }): string | undefined {
  const { message, items, saves = 0, project, next } = waiting;
  if (saves > 0) return `${unsettledSaveLine(saves, project)} ${waitingDraftLine({ ...waiting, saves: 0 }) ?? `Open ${next} in a new tab, or switch without checking ${saves === 1 ? 'it' : 'them'}.`}`;
  if (!message && items <= 0) return undefined;
  const choice = (it: string) => ` Open ${next} in a new tab, or switch and discard ${it}.`;
  if (items <= 0) return `Your message belongs to ${project}.` + choice('it');
  if (!message) return `${items} ${items === 1 ? 'item belongs' : 'items belong'} to ${project}.` + choice(items === 1 ? 'it' : 'them');
  return `Your message and ${items} ${items === 1 ? 'item' : 'items'} belong to ${project}.` + choice('them');
}

/** The sign-in command that the service names in an agent's status, if it names one. */
export function signInCommand(statusLabel: string | undefined): string | undefined {
  return /\bRun `([^`]+)`/.exec(statusLabel ?? '')?.[1];
}

export const helperCommand = (projectId: string): string => 'airk workbench --web --project ' + projectId;

export type ComposerFacts = {
  host: 'browser' | 'vscode';
  projectId: string;
  turnRunning: boolean;
  agentsChecked: boolean;
  helperMissing: boolean;
  agentCount: number;
  agent?: { name: string; available: boolean; statusLabel?: string };
  hasFolders: boolean;
  workingFolder: string;
  message: string;
  fullAccessNeedsAcknowledgement: boolean;
  /** 'stale' means that the draft changed after its preview. */
  preview: 'none' | 'stale' | 'ready';
};

export type ComposerReadiness = {
  message: string;
  /** What the person can do about it: run a command, check the agents again, set up an agent or choose a folder. */
  way: 'command' | 'refresh' | 'agents' | 'folder' | undefined;
  command: string | undefined;
  preview: boolean;
  send: boolean;
};

/** The first thing that stops this turn. Both buttons show it as their reason. */
export function composerReadiness(facts: ComposerFacts): ComposerReadiness {
  const blocked = (message: string, way?: ComposerReadiness['way'], command?: string): ComposerReadiness =>
    ({ message, way, command, preview: false, send: false });
  if (facts.turnRunning) return blocked('You can write the next message when this turn ends.');
  if (!facts.agentsChecked) return blocked('Checking agents…');
  if (facts.helperMissing) {
    return blocked('Agent chat in the browser needs the Workbench helper. Run this in a terminal and keep it open.',
      'command', helperCommand(facts.projectId));
  }
  if (!facts.agentCount) return blocked('Install an agent, then press Refresh agents.', 'agents');
  if (!facts.agent) return blocked('Choose an agent.');
  if (!facts.agent.available) {
    const command = signInCommand(facts.agent.statusLabel);
    return command ? blocked('Sign in to ' + facts.agent.name + ' to preview this turn.', 'command', command)
      : blocked(facts.agent.statusLabel || facts.agent.name + ' is not available. Press Refresh agents.', 'refresh');
  }
  if (!facts.hasFolders) return blocked(facts.host === 'browser' ? 'Add a folder to this project first.' : 'Open a local workspace folder.', 'folder');
  if (!facts.workingFolder) return blocked('Choose a working folder for the agent.', 'folder');
  if (!facts.message.trim()) return blocked('Type a message.');
  if (facts.fullAccessNeedsAcknowledgement) return blocked('Acknowledge the Full access risk.');
  const previewed = facts.preview === 'ready';
  return {
    message: previewed ? 'Send this reviewed message and its evidence.'
      : facts.preview === 'stale' ? 'The draft changed. Preview it again before sending.' : 'Preview this turn before sending.',
    way: undefined, command: undefined, preview: true, send: previewed,
  };
}
