// SPDX-License-Identifier: Apache-2.0
// Agent settings (agent_assist/CONTRACT.md A14): the owner of the Admin settings page.
// The service owns every key, limit and default and sends them with the read; this file only holds
// local edits, checks them against the limits the read carried, and sends one apply against the
// revision that was read. It imports no session or transport, so the page logic is testable alone.
import type { SettingChange, SettingEntry, SettingsDocument } from '../../contracts-gen/i3';
import { presentError } from '../../ui/src/errorCatalog';
import type { CallResult } from './api';
import { body, OPS, type Operation } from './operations';
import type { CallState } from './render';

/** A local edit: a checkbox state, or the text a person typed. */
export type Draft = boolean | string;
export type Checked = { ok: true; value: unknown } | { ok: false; error: string };
export type Invalid = { key: string; error: string };
export type Plan = { changes: SettingChange[]; invalid: Invalid[] };
export type Notice = { tone: 'ok' | 'warn' | 'error'; text: string };
export type Review = 'restore_all' | 'remove_section' | null;

const encoder = new TextEncoder();
const bytes = (text: string): number => encoder.encode(text).length;
const CONTROL = /\p{Cc}/u;
const WORD_BREAK = /[\s\p{Cc}]/u;
const INTEGER = /^-?\d+$/;
const DECIMAL = /^-?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i;
const PROFILE_NAME = /^[A-Za-z0-9._-]{1,64}$/;

/** `[profile:NAME]` for a new profile name; null when the name cannot be one (letters, digits, . _ -). */
export function profileSectionOf(name: string): string | null {
  return PROFILE_NAME.test(name) ? `[profile:${name}]` : null;
}

export function sameValue(left: unknown, right: unknown): boolean {
  return JSON.stringify(left) === JSON.stringify(right);
}

/** The editable form of a value: what the matching input shows. */
export function draftOf(entry: SettingEntry, value: unknown = entry.value): Draft {
  switch (entry.kind) {
    case 'boolean': return value === true;
    case 'words': return Array.isArray(value) ? value.join(', ') : '';
    default: return value === null || value === undefined ? '' : String(value);
  }
}

/** The default, as the line under a row shows it. */
export function defaultText(entry: SettingEntry): string {
  const value = entry.default;
  if (entry.kind === 'words') return Array.isArray(value) && value.length > 0 ? value.join(', ') : 'none';
  if (typeof value === 'string') return value === '' ? 'empty' : value;
  return String(value);
}

function range(entry: SettingEntry, number: number): string | null {
  const min = entry.minimum ?? null, max = entry.maximum ?? null;
  if ((min !== null && number < min) || (max !== null && number > max)) {
    return `must be from ${min ?? 'any'} to ${max ?? 'any'}`;
  }
  return null;
}

/** Check one edit against the limits the service sent; the service checks again on apply. */
export function checkDraft(entry: SettingEntry, draft: Draft): Checked {
  switch (entry.kind) {
    case 'boolean':
      return typeof draft === 'boolean' ? { ok: true, value: draft } : { ok: false, error: 'expected true or false' };
    case 'integer':
    case 'number': {
      const text = String(draft).trim();
      const shape = entry.kind === 'integer' ? INTEGER : DECIMAL;
      if (!shape.test(text)) return { ok: false, error: entry.kind === 'integer' ? 'expected a whole number' : 'expected a number' };
      const number = Number(text);
      if (!Number.isFinite(number) || (entry.kind === 'integer' && !Number.isSafeInteger(number))) {
        return { ok: false, error: entry.kind === 'integer' ? 'expected a whole number' : 'expected a number' };
      }
      const outside = range(entry, number);
      return outside === null ? { ok: true, value: number } : { ok: false, error: outside };
    }
    case 'choice': {
      const text = String(draft);
      const choices = entry.choices ?? [];
      return choices.includes(text) ? { ok: true, value: text } : { ok: false, error: `must be one of ${choices.join(', ')}` };
    }
    case 'text': {
      const text = String(draft);
      const max = entry.max_length ?? null;
      if ((max !== null && bytes(text) > max) || CONTROL.test(text)) {
        return { ok: false, error: `at most ${max ?? 'a limited number of'} bytes, no control characters` };
      }
      return { ok: true, value: text };
    }
    case 'words': {
      const words = String(draft).split(',').map(word => word.trim()).filter(word => word !== '');
      const items = entry.max_items ?? null, length = entry.max_length ?? null;
      if (items !== null && words.length > items) return { ok: false, error: `at most ${items} words` };
      if (words.some(word => WORD_BREAK.test(word) || (length !== null && bytes(word) > length))) {
        return { ok: false, error: `each word 1 to ${length ?? 'a limited number of'} bytes, no spaces` };
      }
      return { ok: true, value: words };
    }
    default:
      return { ok: false, error: `this page cannot edit a ${entry.kind} setting` };
  }
}

/** Global-only keys are read-only while a profile or repository section is selected. */
export function lockedIn(entry: SettingEntry, section: string): boolean {
  return entry.key.startsWith('workbench.permissions.') || (entry.global_only && section !== '');
}

/** What an apply of the current edits would send, and which edits are invalid. A draft equal to the value in force is no change. */
export function planChanges(document: SettingsDocument, drafts: Readonly<Record<string, Draft>>): Plan {
  const plan: Plan = { changes: [], invalid: [] };
  for (const entry of document.entries) {
    const draft = drafts[entry.key];
    if (draft === undefined || lockedIn(entry, document.section)) continue;
    const checked = checkDraft(entry, draft);
    if (!checked.ok) plan.invalid.push({ key: entry.key, error: checked.error });
    else if (!sameValue(checked.value, entry.value)) plan.changes.push({ key: entry.key, value: checked.value });
  }
  return plan;
}

const record = (value: unknown): Record<string, unknown> | null =>
  value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : null;

/** The document of a successful answer, or null when the answer does not carry one. */
export function settingsDocumentOf(result: CallResult): SettingsDocument | null {
  if (result.kind !== 'ok') return null;
  const document = record(record(result.envelope.result)?.document);
  if (!document || typeof document.revision !== 'string' || typeof document.section !== 'string'
      || typeof document.path !== 'string' || typeof document.digest !== 'string' || typeof document.exists !== 'boolean'
      || !Array.isArray(document.entries) || !Array.isArray(document.sections) || !Array.isArray(document.problems)) return null;
  if (!document.entries.every(entry => typeof record(entry)?.key === 'string' && typeof record(entry)?.kind === 'string')) return null;
  return document as unknown as SettingsDocument;
}

/** Refusal codes of the settings operations (agent_assist/settings.rs and agent_hooks.rs). */
const REFUSALS: Record<string, string> = {
  settings_revision_changed: 'The settings file changed after it was read, so nothing was applied. The file was read again; your edits are still shown. Review them and apply again.',
  settings_invalid_value: 'The service refused a value as invalid. Nothing was applied.',
  settings_unknown_key: 'The service does not know one of the keys. Nothing was applied.',
  settings_global_only: 'A key that only the global part may hold was changed in a section. Nothing was applied.',
  settings_section_invalid: 'The section name is not valid, or the global part cannot be removed. Nothing was applied.',
  settings_write_failed: 'The service could not write the settings file. Nothing was applied.',
  settings_file_unreadable: 'The settings file cannot be read as settings. Fix or remove it by hand, then read it again.',
  settings_too_many_changes: 'Too many changes in one apply. Nothing was applied.',
  settings_too_many_sections: 'The file already holds the most sections it may. Remove one first.',
  settings_too_large: 'The settings file would be too large. Nothing was applied.',
  agent_settings_unavailable: 'This service has no settings store, so settings cannot be read or changed.',
};

/** The refusal code of a failed or refused answer, or null. */
export function refusalCodeOf(result: CallResult): string | null {
  if (result.kind === 'failed') return result.envelope.error.code;
  if (result.kind === 'ok') {
    const native = record(result.envelope.result);
    if (native?.status === 'failure' && typeof native.code === 'string') return native.code;
  }
  return null;
}

/** A sentence for a call that did not succeed, or null when it did. */
export function problemOf(result: CallResult, verb: 'read' | 'apply'): string | null {
  switch (result.kind) {
    case 'no_session': return 'Your admin session has ended. Run airk open to start a new one.';
    case 'transport': return verb === 'apply'
      ? 'The outcome of this change is unknown. Review the current settings before making another change.'
      : 'AIRK could not read agent settings. Check the service and try again.';
    default: {
      const code = refusalCodeOf(result);
      if (code === null) return null;
      const known = REFUSALS[code];
      if (known) return known;
      const diagnostic = result.kind === 'failed' ? result.envelope.error : { code, class: 'refused' };
      const error = presentError(diagnostic, { action: verb === 'read' ? 'reading agent settings' : 'saving agent settings',
        dispatch: verb === 'read' ? 'read' : 'not-sent' });
      return error.message + ' ' + error.nextStep;
    }
  }
}

export type SettingsView = {
  document: SettingsDocument | null;
  reading: boolean;
  applying: boolean;
  /** The native read, complete. */
  readState: CallState;
  /** The native answer of the last apply, complete. */
  applyState: CallState;
  readProblem: string | null;
  notice: Notice | null;
  drafts: Readonly<Record<string, Draft>>;
  plan: Plan;
  review: Review;
  profileName: string;
  profileInvalid: boolean;
};

export type SettingsDeps = {
  run: (operation: Operation, body: unknown) => Promise<CallResult>;
  changed: () => void;
};

export type SettingsWorkspace = ReturnType<typeof createSettingsWorkspace>;

export function createSettingsWorkspace(deps: SettingsDeps) {
  let document: SettingsDocument | null = null;
  let reading = false, applying = false, disposed = false;
  let readState: CallState = { phase: 'idle' }, applyState: CallState = { phase: 'idle' };
  let readProblem: string | null = null, notice: Notice | null = null;
  let drafts: Record<string, Draft> = {};
  let review: Review = null, profileName = '';
  let ticket = 0;
  const changed = (): void => { if (!disposed) deps.changed(); };
  const idle = (): boolean => !disposed && !reading && !applying && document !== null;

  /** Read `section`. A newer read supersedes an older one; the page shows only the newest. */
  async function read(section: string, keep = true): Promise<void> {
    const mine = ++ticket;
    reading = true; review = null;
    if (!keep) drafts = {};
    readState = { phase: 'pending', operation: OPS.agentsSettings };
    changed();
    let result: CallResult;
    try { result = await deps.run(OPS.agentsSettings, body.agentSettings(section)); }
    catch { result = { kind: 'transport', status: null, message: 'The settings read did not return a usable answer.' }; }
    if (mine !== ticket || disposed) return;
    reading = false;
    readState = { phase: 'done', operation: OPS.agentsSettings, result, at: Date.now() };
    const next = settingsDocumentOf(result);
    if (next !== null) { document = next; readProblem = null; }
    else readProblem = problemOf(result, 'read') ?? 'AIRK could not read the settings in this reply. Check Technical details for the service response.';
    changed();
  }

  /** One apply against the revision read, then a fresh read. `settled` says which edits the apply used up. */
  async function submit(
    change: { changes?: SettingChange[]; restore_all?: boolean; remove_section?: boolean },
    settled: 'all' | string[],
    success: string,
  ): Promise<void> {
    if (!idle() || document === null) return;
    const { revision, section } = document;
    applying = true; review = null; notice = null;
    applyState = { phase: 'pending', operation: OPS.agentsSettingsApply };
    changed();
    let result: CallResult;
    try {
      result = await deps.run(OPS.agentsSettingsApply, body.agentSettingsApply({
        expected_revision: revision, section, ...change,
      }));
    } catch { result = { kind: 'transport', status: null, message: 'The settings apply did not return a usable answer.' }; }
    if (disposed) return;
    applying = false;
    applyState = { phase: 'done', operation: OPS.agentsSettingsApply, result, at: Date.now() };
    const problem = problemOf(result, 'apply');
    const accepted = problem === null && result.kind === 'ok';
    notice = accepted ? { tone: 'ok', text: success }
      : { tone: result.kind === 'failed' && refusalCodeOf(result) === 'settings_revision_changed' ? 'warn' : 'error',
          text: problem ?? 'The service did not accept the apply.' };
    if (accepted) {
      if (settled === 'all') drafts = {};
      else { drafts = { ...drafts }; for (const key of settled) delete drafts[key]; }
    }
    // The page shows what the file holds now, whatever the outcome was.
    await read(accepted && change.remove_section ? '' : section);
  }

  return {
    view(): SettingsView {
      return {
        document, reading, applying, readState, applyState, readProblem, notice, drafts: { ...drafts },
        plan: document === null ? { changes: [], invalid: [] } : planChanges(document, drafts),
        review, profileName, profileInvalid: profileName !== '' && profileSectionOf(profileName) === null,
      };
    },
    read: (section = document?.section ?? ''): Promise<void> => read(section),
    /** Another part of the file: unsaved edits belong to the part they were made in, so they go. */
    select(section: string): Promise<void> { notice = null; return read(section, false); },
    profileInput(name: string): void { profileName = name; changed(); },
    /** Select a profile by name; the file gains the section with the first change applied to it. */
    useProfile(): Promise<void> {
      const section = profileSectionOf(profileName);
      if (section === null || reading || applying) return Promise.resolve();
      profileName = ''; notice = null;
      return read(section, false);
    },
    edit(key: string, draft: Draft): void {
      if (!idle()) return;
      drafts = { ...drafts, [key]: draft };
      changed();
    },
    discard(): void { drafts = {}; changed(); },
    apply(): Promise<void> {
      if (document === null) return Promise.resolve();
      const plan = planChanges(document, drafts);
      if (plan.invalid.length > 0 || plan.changes.length === 0) return Promise.resolve();
      const count = plan.changes.length;
      return submit({ changes: plan.changes }, 'all', `Applied ${count} change${count === 1 ? '' : 's'}.`);
    },
    /** One change without a value: the service restores that key's default. */
    restoreDefault(key: string): Promise<void> {
      const entry = document?.entries.find(candidate => candidate.key === key);
      if (!document || !entry || !entry.stored || lockedIn(entry, document.section)) return Promise.resolve();
      return submit({ changes: [{ key }] }, [key], `Restored the default for this setting. ${entry.description}`);
    },
    askRestoreAll(): void { if (idle()) { review = 'restore_all'; changed(); } },
    askRemoveSection(): void { if (idle() && document?.section) { review = 'remove_section'; changed(); } },
    cancelReview(): void { review = null; changed(); },
    /** The reviewed action: every value of the section back to its default, or the section itself removed. */
    confirmReview(): Promise<void> {
      if (!document) return Promise.resolve();
      const name = document.section === '' ? 'the global part' : document.section;
      if (review === 'restore_all') return submit({ restore_all: true }, 'all', `Restored every value of ${name} to its default.`);
      if (review === 'remove_section' && document.section !== '') return submit({ remove_section: true }, 'all', `Removed ${name}.`);
      return Promise.resolve();
    },
    dispose(): void { disposed = true; ticket++; },
  };
}
