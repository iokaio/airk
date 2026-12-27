// SPDX-License-Identifier: Apache-2.0
// What a person typed into a form, and the changes that were sent, while
// another page is open. Both are in the memory of this page only: no address,
// no history entry and no browser storage holds them, and the end of the
// session clears them.
import { useState } from 'preact/hooks';
import type { Reply } from './manage/native';
import { onSessionChange } from './session';

/** One state of one draft. Every edit gives it another number, and no number comes back, so what ends late never touches a newer draft or another sign-in. */
export type DraftId = Readonly<{ name: string; number: number }>;
const drafts = new Map<string, { number: number; value: unknown }>();
let edits = 0;
export const isCurrentDraft = ({ name, number }: DraftId): boolean => drafts.get(name)?.number === number;
/** Also forgets the parts of the form, whose names start with this one and a slash. */
function drop(name: string): void {
  for (const key of drafts.keys()) if (key === name || key.startsWith(name + '/')) drafts.delete(key);
}
export function forgetDraft(draft: DraftId): void { if (isCurrentDraft(draft)) drop(draft.name); }

export const hasDraft = (name: string): boolean => drafts.has(name);

/** The values of one form. They are there again when the form opens the next time, until it is cleared. Before something is typed, `initial` gives them. */
export function useDraft<T extends object>(name: string, initial: () => T): {
  value: T;
  /** Null until something is typed. */
  id: DraftId | null;
  /** With `only`, a draft that was edited or cleared since stays as it is. */
  set(change: Partial<T>, only?: DraftId): DraftId; clear(): void;
} {
  const [, draw] = useState({}), held = drafts.get(name);
  return {
    value: held?.value as T | undefined ?? initial(), id: held ? { name, number: held.number } : null,
    set(change, only) {
      if (only && !isCurrentDraft(only)) return only;
      const number = ++edits;
      drafts.set(name, { number, value: { ...(drafts.get(name)?.value as T | undefined ?? initial()), ...change } }); draw({});
      return { name, number };
    },
    clear() { drop(name); draw({}); },
  };
}

/** One change. It is sent once, and `check` looks up what the service holds of it. */
export type Sendable<T> = { /** For example "adding ledger". */ doing: string; send(): Promise<Reply<T>>; check(): Promise<Reply<T>>; /** The draft that ends with it. */ draft?: DraftId | null; /** What a finished change left undone, in words. */ undone?(value: T): string | null };
export type Sent = { /** Two changes can do the same. */ number: number; doing: string; outcome: Promise<Reply<unknown>>; check(): Promise<Reply<unknown>>; draft?: DraftId | null; undone?(value: unknown): string | null };
/** AIRK took the change and still works on it, which is no success yet. */
export const unfinished = (value: unknown): boolean => value === 'unfinished' || (value as { state?: unknown } | null)?.state === 'running';
/** Changes without a known outcome, and those among them that Admin follows: their page was left, or AIRK still works on them. */
const open = new Set<Sent>();
let left: readonly Sent[] = [];
const listeners = new Set<() => void>();
const tell = () => { for (const listener of listeners) listener(); };

let opened = 0;
export function openSent(of: Omit<Sent, 'number'>): Sent { const sent = { ...of, number: ++opened }; open.add(sent); return sent; }
export const closeSent = (sent: Sent): void => { open.delete(sent); };
/** Admin follows this change from now on and shows its outcome. */
export function leaveSent(sent: Sent): void { if (open.has(sent) && !left.includes(sent)) { left = [...left, sent]; tell(); } }
export function dropLeft(sent: Sent): void { closeSent(sent); left = left.filter(item => item !== sent); tell(); }
export const leftChanges = (): readonly Sent[] => left;
export function onLeftChanges(listener: () => void): () => void { listeners.add(listener); return () => { listeners.delete(listener); }; }

export type Discarded = { drafts: boolean; /** What the changes without a known outcome were doing. */ unsure: readonly string[] };
let discarded: Discarded = { drafts: false, unsure: [] };
let signedIn = false;
onSessionChange(session => {
  if (session !== null) { signedIn = session.kind === 'browser'; discarded = { drafts: false, unsure: [] }; return; }
  // Nobody signs in to an editor. Its session ends when the service stops, and the same person goes on with the next one.
  if (!signedIn) return;
  discarded = { drafts: discarded.drafts || drafts.size > 0, unsure: [...discarded.unsure, ...[...open].map(sent => sent.doing)] };
  drafts.clear(); open.clear(); left = [];
  tell();
});
/** What the last end of a session took away. */
export const discardedAtEnd = (): Discarded => discarded;
