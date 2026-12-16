// SPDX-License-Identifier: Apache-2.0
// The one list of evidence in a draft: its limits, and what each change does to it. Each host keeps its own item
// type and its own copy of the list. An item that the person removed stays after the active ones, in the order of
// removal, so that the oldest is the first to go.
import type { EvidenceDraft } from '../../../contracts-gen/i3';
import { evidenceText, textBytes, type ContextItem } from './composeDraft';

/** The packet of one turn holds as many items (`MAX_ENTRIES` in airk-core). Only active items go into it. */
export const MAX_ACTIVE_CONTEXT = 128;
export const MAX_REMOVED_CONTEXT = 32;
export const CONTEXT_FULL = 'Context is full. Remove one active item before restoring or adding another. Nothing was removed.';

export type ContextRules<T> = {
  key(item: T): string;
  removed(item: T): boolean;
  pinned(item: T): boolean;
  mark(item: T, change: { removed?: boolean; pinned?: boolean }): T;
};
export type ContextCounts = { active: number; removed: number; pinned: number };
export type ContextChange<T> = {
  items: T[];
  /** 'present' means that the item was active already. 'full' and 'missing' change nothing. */
  outcome: 'added' | 'present' | 'restored' | 'removed' | 'full' | 'missing';
  /** The removed item that made room for this one. */
  forgotten?: T;
};

export function contextList<T>(rules: ContextRules<T>) {
  const { key, removed, pinned, mark } = rules;
  const active = (items: readonly T[]) => items.filter(item => !removed(item));
  const kept = (items: readonly T[]) => items.filter(removed);
  const find = (items: readonly T[], id: string) => items.find(item => key(item) === id);

  function restore(items: T[], id: string, pin = false): ContextChange<T> {
    const item = find(items, id);
    if (!item || !removed(item)) return { items, outcome: 'missing' };
    if (active(items).length >= MAX_ACTIVE_CONTEXT) return { items, outcome: 'full' };
    return { outcome: 'restored', items: [...active(items), mark(item, { removed: false, pinned: pinned(item) || pin }),
      ...kept(items).filter(row => row !== item)] };
  }
  return {
    restore,
    counts: (items: readonly T[]): ContextCounts => {
      const there = active(items);
      return { active: there.length, removed: items.length - there.length, pinned: there.filter(pinned).length };
    },
    /** Whether one more item fits. An item that is there already needs no room. */
    room: (items: readonly T[], id: string): boolean => {
      const item = find(items, id);
      return item !== undefined && !removed(item) || active(items).length < MAX_ACTIVE_CONTEXT;
    },
    /** Adds an item, or brings back the one that is held under its key. The held text and edits stay. */
    add(items: T[], item: T): ContextChange<T> {
      const held = find(items, key(item));
      if (held && removed(held)) return restore(items, key(item), pinned(item));
      if (held) return { outcome: 'present', items: pinned(item) && !pinned(held)
        ? items.map(row => row === held ? mark(row, { pinned: true }) : row) : items };
      if (active(items).length >= MAX_ACTIVE_CONTEXT) return { items, outcome: 'full' };
      return { outcome: 'added', items: [...active(items), item, ...kept(items)] };
    },
    remove(items: T[], id: string): ContextChange<T> {
      const item = find(items, id);
      if (!item || removed(item)) return { items, outcome: 'missing' };
      const before = kept(items), out = before.length >= MAX_REMOVED_CONTEXT ? before[0] : undefined;
      return { outcome: 'removed', forgotten: out, items: [...active(items).filter(row => row !== item),
        ...before.slice(Math.max(0, before.length - MAX_REMOVED_CONTEXT + 1)), mark(item, { removed: true })] };
    },
    forget(items: readonly T[]): { items: T[]; forgotten: number } {
      const there = active(items);
      return { items: there, forgotten: items.length - there.length };
    },
  };
}

/** The list as the browser and the pages of VS Code hold it. */
export const contextItems = contextList<ContextItem>({ key: item => item.key, removed: item => item.evidence.removed, pinned: item => item.evidence.pinned,
  mark: (item, change) => ({ ...item, evidence: { ...item.evidence, ...change } }) });

export const contextSummary = (counts: ContextCounts): string =>
  `${counts.active} in context · ${counts.removed} removed · ${counts.pinned} pinned`;

/** Where the active items came from. */
export const contextSources = (search: number, screen: number): string =>
  [search ? `${search} from search` : '', screen ? `${screen} from a screen` : ''].filter(Boolean).join(' · ');

/** What the context button of a source card does, from the item that the card names. */
export function contextAction(item: { removed: boolean } | undefined): { id: 'find' | 'show' | 'restore'; label: string } {
  if (!item) return { id: 'find', label: 'Find a source' };
  return item.removed ? { id: 'restore', label: 'Restore to context' } : { id: 'show', label: 'Show in context' };
}

/** Why a source card names no source, although the person chose one. */
export const removedSource = (item: { title: string }): string => item.title + ' was removed from context.';

/** Active items that left with a change of folders: the folder left, only the file did, or the item came from a screen. */
export type ContextDepartures = { folders: number; paths: number; screens: number };

export function contextScopeNotice(scope: 'window' | 'project', gone: ContextDepartures, messageKept: boolean, changes = ''): string {
  const { folders, paths, screens } = gone;
  if (!folders && !paths && !screens && !messageKept && !changes) return '';
  const items = (count: number) => count === 1 ? '1 context item' : count + ' context items';
  const were = (count: number) => count === 1 ? ' was removed' : ' were removed';
  const parts = [
    folders ? `${items(folders)} from the old folders${were(folders)}.` : '',
    paths ? `${items(paths)}${were(paths)} because the ${scope} no longer includes ${paths === 1 ? 'its file' : 'their files'}.` : '',
    screens ? `${screens === 1 ? '1 screen item was' : screens + ' screen items were'} removed. Add ${screens === 1 ? 'it again from its page' : 'them again from their pages'}.` : '',
  ].filter(Boolean).join(' ');
  return (scope === 'window' ? "The window's folders changed." : 'The folders of this project changed.') + (changes && ' ' + changes)
    + (messageKept ? ' Your message was kept' + (parts ? '; ' : '.') : parts ? ' ' : '') + parts + (changes && ' Search again.');
}

/** The bytes that an item takes in the attachment: its origin, lines, state and text as airk-core encodes them. */
export function attachedItemBytes(evidence: EvidenceDraft): number {
  const { origin, lines, edit } = evidence;
  const state = edit === 'original' ? 'original' : 'trim' in edit ? 'trimmed' : 'edited';
  return textBytes(JSON.stringify({ origin, lines, state, text: evidenceText(evidence) }));
}
