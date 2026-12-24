// SPDX-License-Identifier: Apache-2.0
// Where to search: the draft of the location picker, its request form and its
// words. AIRK resolves the selection. This only writes down what the user chose.
import type { FolderScope, GroupRule, GroupScope, ScopeList } from './host';
import { isRoot, selectorPath } from './locator';
import type { EvidenceBase, Location, LocationRequest, LocationRow, LocationSelector } from './wire';
import { plural } from './words';

export type ChoiceMode = GroupRule['mode'];
/** `path` is how a request names the location, `folder` the name of the indexed folder that holds it. */
export type Choice = { folder: string; path: string; at: Location; mode: ChoiceMode };
/** A location of the current search that the folder list cannot place. It stays visible and blocks Apply and Save. */
export type Unresolved = { mode: ChoiceMode; at: LocationSelector; /** The folders that could hold it. */ folders: string[] };
export type WhereDraft = { base: EvidenceBase | null; entire: boolean; choices: Choice[]; unresolved: Unresolved[] };

const SEPARATOR = /^(folder|group):([\s\S]+)$/;
export function baseParts(base: EvidenceBase | null): { kind: 'folder' | 'group' | 'workspace' | 'name'; name: string } | null {
  if (base === null) return null;
  if (base.kind === 'workspace') return { kind: 'workspace', name: base.path };
  const match = SEPARATOR.exec(base.name);
  return match ? { kind: match[1] as 'folder' | 'group', name: match[2]! } : { kind: 'name', name: base.name };
}
export const folderBase = (name: string): EvidenceBase => ({ kind: 'named', name: `folder:${name}` });
export const groupBase = (name: string): EvidenceBase => ({ kind: 'named', name: `group:${name}` });

export function baseScope(base: EvidenceBase | null, scopes: ScopeList | null): { folder?: FolderScope; group?: GroupScope } {
  const parts = baseParts(base);
  if (!parts || !scopes) return {};
  const byName = <T extends { id: string; name: string }>(items: readonly T[]) =>
    items.find(item => item.name === parts.name || item.id === parts.name);
  if (parts.kind === 'folder') { const folder = byName(scopes.folders); return folder ? { folder } : {}; }
  if (parts.kind === 'group') { const group = byName(scopes.groups); return group ? { group } : {}; }
  if (parts.kind === 'name') {
    const folder = byName(scopes.folders), group = byName(scopes.groups);
    return folder && group ? {} : folder ? { folder } : group ? { group } : {};
  }
  return {};
}
/** The indexed folders that the base reads, in the order of the list. */
export function baseFolders(base: EvidenceBase | null, scopes: ScopeList | null): FolderScope[] {
  const { folder, group } = baseScope(base, scopes);
  if (folder) return [folder];
  if (!group || !scopes) return [];
  const members = new Set(group.rules.filter(rule => rule.mode !== 'exclude').map(rule => rule.at.index_id));
  return scopes.folders.filter(candidate => members.has(candidate.id));
}
/** True when the group is exactly a set of whole folders: every root in full and nothing left out. */
export function wholeFolders(group: GroupScope, scopes: ScopeList): boolean {
  return group.complete && group.rules.length > 0 && group.rules.every(rule => rule.mode === 'subtree' && isRoot(rule.at))
    && baseFolders(groupBase(group.name), scopes).every(folder =>
      folder.complete && folder.roots.every(root => group.rules.some(rule => rule.at.index_id === folder.id && rule.at.source_root_id === root.id)));
}
/** A narrower read never authorizes a refresh of the whole folder without a separate, explicit choice. */
export function isPartial(base: EvidenceBase | null, locations: LocationRequest, scopes: ScopeList | null): boolean {
  if (locations.include !== undefined || locations.exclude?.length) return true;
  const { folder, group } = baseScope(base, scopes);
  if (folder) return false;
  return !group || !scopes || !wholeFolders(group, scopes);
}

export function choiceSummary(choices: readonly Pick<Choice, 'mode'>[]): string {
  const count = (mode: ChoiceMode) => choices.filter(choice => choice.mode === mode).length;
  const included = [
    count('repository') ? plural(count('repository'), 'repository', 'repositories') : '',
    count('subtree') ? plural(count('subtree'), 'folder') : '',
  ].filter(Boolean).join(' + ');
  const excluded = count('exclude') ? plural(count('exclude'), 'exclusion') : '';
  return [included, excluded].filter(Boolean).join(' · ');
}
const requestChoices = (locations: LocationRequest): { mode: ChoiceMode }[] =>
  [...(locations.include ?? []), ...(locations.exclude ?? []).map(() => ({ mode: 'exclude' as const }))];

/** `Payments` and `3 folders`: the two parts of the Where button. */
export function whereWords(base: EvidenceBase | null, locations: LocationRequest, scopes: ScopeList | null): { name: string; detail: string; group: boolean } {
  const parts = baseParts(base);
  if (!parts) return { name: 'Choose where to search', detail: '', group: false };
  const { group, folder } = baseScope(base, scopes);
  const narrowed = choiceSummary(requestChoices(locations));
  const detail = narrowed || (folder ? 'Indexed folder'
    : group && scopes ? (wholeFolders(group, scopes) ? plural(baseFolders(base, scopes).length, 'folder') : 'Saved group')
      : parts.kind === 'group' ? 'Saved group' : '');
  return { name: folder?.name ?? group?.name ?? parts.name, detail, group: parts.kind === 'group' || group !== undefined };
}

const below = (path: string, parent: string): boolean => parent === '' || path === parent || path.startsWith(`${parent}/`);
const within = (at: Location, parent: Location): boolean =>
  at.index_id === parent.index_id && at.source_root_id === parent.source_root_id && below(at.path, parent.path);
export const atKey = (at: Location): string => `${at.index_id}/${at.source_root_id}/${at.path}`;

export type RowState = {
  /** The choice on this very row, if any. */
  own: ChoiceMode | null;
  check: 'on' | 'off' | 'mixed' | 'excluded';
  /** True when a choice above decides, or when the entire selection is searched. */
  inherited: boolean;
};
/**
 * How one row of the tree is drawn. `repositories` are the repository rows the picker knows, because a
 * repository choice stops at each nested checkout.
 */
export function rowState(draft: WhereDraft, row: Pick<LocationRow, 'at'>, repositories: readonly Location[]): RowState {
  const own = draft.choices.find(choice => atKey(choice.at) === atKey(row.at))?.mode ?? null;
  if (own === 'exclude') return { own, check: 'excluded', inherited: false };
  if (draft.choices.some(choice => choice.mode === 'exclude' && within(row.at, choice.at))) return { own, check: 'excluded', inherited: true };
  if (own !== null) return { own, check: 'on', inherited: false };
  const nearest = repositories.filter(at => within(row.at, at)).sort((a, b) => b.path.length - a.path.length)[0];
  const covered = draft.choices.some(choice => within(row.at, choice.at)
    && (choice.mode === 'subtree' || choice.mode === 'repository' && nearest !== undefined && atKey(nearest) === atKey(choice.at)));
  if (covered || draft.entire) return { own, check: 'on', inherited: true };
  const deeper = draft.choices.some(choice => choice.mode !== 'exclude' && within(choice.at, row.at));
  return { own, check: deeper ? 'mixed' : 'off', inherited: false };
}

/** Sets or clears the choice on one location. Including a location ends "Entire selection"; an exclusion keeps it. */
export function choose(draft: WhereDraft, target: Omit<Choice, 'mode'>, mode: ChoiceMode | null): WhereDraft {
  const others = draft.choices.filter(choice => atKey(choice.at) !== atKey(target.at));
  if (mode === null) return { ...draft, choices: others };
  return { ...draft, entire: mode === 'exclude' && draft.entire, choices: [...others, { ...target, mode }] };
}
/** Apply needs an inclusion or the explicit "Entire selection", and a place for every earlier location. */
export const canApply = (draft: WhereDraft): boolean =>
  draft.base !== null && draft.unresolved.length === 0 && (draft.entire || draft.choices.some(choice => choice.mode !== 'exclude'));

const selector = ({ folder, path }: Choice): LocationSelector => ({ folder, path });
export function toRequest(draft: WhereDraft): LocationRequest {
  const include = draft.choices.flatMap(choice => choice.mode === 'exclude' ? [] : [{ mode: choice.mode, at: selector(choice) }]);
  const exclude = draft.choices.filter(choice => choice.mode === 'exclude').map(selector);
  return { ...(draft.entire ? {} : { include }), ...(exclude.length ? { exclude } : {}) };
}

/** The location in one folder, or null when the folder list does not hold that root. */
export function choiceIn(folder: FolderScope, mode: ChoiceMode, path: string): Choice | null {
  const alias = /^@([^/]+)(?:\/([\s\S]+))?$/.exec(path);
  const root = folder.roots.find(candidate => alias ? !candidate.primary && candidate.alias === alias[1] : candidate.primary);
  return root ? { folder: folder.name, path, mode, at: { index_id: folder.id, source_root_id: root.id, path: alias ? alias[2] ?? '' : path === '.' ? '' : path } } : null;
}
/** The picker opens with the current selection. A location that it cannot place is kept as unresolved, never dropped. */
export function draftOf(base: EvidenceBase | null, locations: LocationRequest, scopes: ScopeList | null): WhereDraft {
  const members = baseFolders(base, scopes), unresolved: Unresolved[] = [], choices: Choice[] = [];
  const add = (mode: ChoiceMode, at: LocationSelector) => {
    const folder = at.folder == null ? (members.length === 1 ? members[0] : undefined)
      : members.find(member => `folder:${member.id}` === at.folder || member.name === at.folder || member.id === at.folder);
    const choice = folder && choiceIn(folder, mode, at.path);
    if (choice) choices.push(choice); else unresolved.push({ mode, at, folders: folder ? [] : members.map(member => member.name) });
  };
  for (const { mode, at } of locations.include ?? []) add(mode, at);
  for (const at of locations.exclude ?? []) add('exclude', at);
  return { base, entire: locations.include === undefined, choices, unresolved };
}

/**
 * The rules of a new group. A group is resolved on its own, so nothing that the base left out may come back:
 * the exclusions of a base group are carried over, and a choice that the base only covers in part is refused.
 */
export function groupRules(draft: WhereDraft, scopes: ScopeList): { rules: GroupRule[] } | { problem: string } {
  const { folder, group } = baseScope(draft.base, scopes);
  const excluded: GroupRule[] = draft.choices.filter(choice => choice.mode === 'exclude').map(({ at }) => ({ at, mode: 'exclude' }));
  const included = draft.choices.filter(choice => choice.mode !== 'exclude');
  if (draft.unresolved.length > 0) return { problem: 'Place or remove each location that AIRK could not find first.' };
  if (folder && !folder.complete) return { problem: `AIRK could not read every source of ${folder.name}. Try again, or save the group in Admin.` };
  if (group && !group.complete) return { problem: `AIRK could not read every rule of ${group.name}, so a copy could search more than it. Edit the group in Admin.` };
  if (group?.needs_review) return { problem: `${group.name} needs review first. Review it in Admin, then save the new group.` };
  const unique = (rules: GroupRule[]) => rules.filter((rule, index) =>
    rules.findIndex(other => other.mode === rule.mode && atKey(other.at) === atKey(rule.at)) === index);
  if (folder) {
    const all = folder.roots.map((root): GroupRule => ({ at: { index_id: folder.id, source_root_id: root.id, path: '' }, mode: 'subtree' }));
    return { rules: unique([...(draft.entire ? all : included.map(({ at, mode }) => ({ at, mode }))), ...excluded]) };
  }
  if (!group) return { problem: 'Choose an indexed folder or a saved group first.' };
  if (draft.entire) return { rules: unique([...group.rules.map(({ at, mode }) => ({ at, mode })), ...excluded]) };
  for (const choice of included) {
    const held = group.rules.some(rule => rule.mode === 'subtree' && within(choice.at, rule.at)
      || rule.mode === 'repository' && choice.mode === 'repository' && atKey(rule.at) === atKey(choice.at));
    if (!held) return { problem: `${group.name} holds only part of ${isRoot(choice.at) ? choice.folder : `${choice.folder}: ${choice.path}`}. Start from the folder ${choice.folder} to save it.` };
  }
  const kept = group.rules.filter(rule => rule.mode === 'exclude' && included.some(choice => within(rule.at, choice.at) || within(choice.at, rule.at)))
    .map(({ at, mode }) => ({ at, mode }));
  return { rules: unique([...included.map(({ at, mode }) => ({ at, mode })), ...kept, ...excluded]) };
}

/** The row's own spelling names it in a request. */
export const choiceOf = (row: LocationRow, folder: string): Omit<Choice, 'mode'> => ({ folder, path: row.path || '.', at: row.at });

const parent = (path: string): string => path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '';
/** The folder that holds a file, as a choice. */
export function folderOfFile(at: Location, scopes: ScopeList | null): Omit<Choice, 'mode'> | null {
  const folder = scopes?.folders.find(candidate => candidate.id === at.index_id), place = { ...at, path: parent(at.path) };
  const path = selectorPath(place, scopes);
  return folder && path !== null ? { folder: folder.name, path, at: place } : null;
}
/** The nearest known repository around a file. */
export const repositoryOfFile = (at: Location, rows: readonly LocationRow[]): LocationRow | null =>
  rows.filter(row => row.kind === 'repository' && within(at, row.at)).sort((a, b) => b.at.path.length - a.at.path.length)[0] ?? null;
