// SPDX-License-Identifier: Apache-2.0
// Files that a program wrote by itself, such as logs. Reads what the service
// says about them in one index: `generated_files` of the index status and of a
// measurement. A value in another shape is no answer, and never “none found”.
import { visibleText } from '../helpText';
import type { FolderPlace, KeptFolders } from '../operations';
import { count, rec, recs, sizeOf, str, type Rec, type Size } from './native';
import { listOf, plural, size } from './parts';

/** A folder, or the folders of one name in the subfolders of one folder. `root` is the ID of its source folder. */
export type Place = { root: string; alias: string | null; place: FolderPlace };
export type FoundPlace = Place & Size & { folders: number; /** The installed packages of a Python environment. */ packages: boolean };
/** `cut`: `places` does not name every folder. The numbers here count them all. */
export type FoundFiles = Size & { folders: number; places: readonly FoundPlace[]; cut: boolean };
export type GeneratedFiles = {
  /** `suggested`: an earlier version made this index, and nobody chose yet. */
  state: 'on' | 'off' | 'suggested';
  /** No complete check has run with this choice yet. */
  pending: boolean;
  kept: readonly Place[]; leftOut: FoundFiles | null; suggested: FoundFiles | null;
};
/** What the person chose, as the service keeps it. */
export type GeneratedChoice = { on: boolean; kept: readonly Place[] };

export function placeOf(value: unknown): FolderPlace | null {
  const row = rec(value), path = str(row?.path), parent = row?.parent, name = str(row?.name);
  return path ? { path } : typeof parent === 'string' && name ? { parent, name } : null;
}
function every<T>(value: unknown, read: (row: Rec) => T | null): T[] | null {
  const rows = recs(value).map(read);
  return Array.isArray(value) && rows.length === value.length && rows.every((row): row is Awaited<T> & T => row !== null) ? rows : null;
}
function foundOf(value: unknown): FoundFiles | null {
  const row = rec(value), all = sizeOf(row), folders = count(row?.total_folders);
  const places = every(row?.places, (item): FoundPlace | null => {
    const own = sizeOf(item), root = str(item.root), place = placeOf(item.place), named = count(item.folders);
    return own === null || root === null || place === null || named === null ? null : { ...own, root, alias: str(item.alias), place, folders: named, packages: item.reason === 'python_packages' };
  });
  return all === null || folders === null || places === null ? null : { ...all, folders, places, cut: row?.truncated === true };
}
export function generatedOf(value: unknown): GeneratedFiles | null {
  const row = rec(value), state = row?.state, leftOut = foundOf(row?.left_out), suggested = foundOf(row?.suggested);
  const kept = every(row?.kept ?? [], (item): Place | null => { const root = str(item.root), place = placeOf(item.place); return root === null || place === null ? null : { root, alias: str(item.alias), place }; });
  if (state !== 'on' && state !== 'off' && state !== 'suggested') return null;
  if (kept === null || (row?.left_out !== undefined && leftOut === null) || (row?.suggested !== undefined && suggested === null)) return null;
  return { state, pending: row?.pending === true, kept, leftOut, suggested };
}
/** `generated_files` of the exclusions of one index: the choice of the person, if there is one. */
export function choiceOf(value: unknown): GeneratedChoice | null {
  const row = rec(value), kept = every(row?.kept, (item): Place | null => { const root = str(item.root), place = placeOf(item); return root === null || place === null ? null : { root, alias: null, place }; });
  return typeof row?.on !== 'boolean' || kept === null ? null : { on: row.on, kept };
}

/** The present choice, with what the last check found under it. The status can be older than the choice. Without a choice nothing is kept. */
export function withChoice(status: GeneratedFiles, choice: GeneratedChoice | null): GeneratedFiles {
  if (choice === null) return { ...status, kept: [] };
  const state = choice.on ? 'on' : 'off', known = state === status.state && choice.kept.length === status.kept.length && choice.kept.every(own => status.kept.some(other => same(own, other)));
  return { state, kept: choice.kept, leftOut: known ? status.leftOut : null, pending: status.pending || !known, suggested: null };
}

export const samePlace = (left: FolderPlace, right: FolderPlace): boolean => 'path' in left ? 'path' in right && left.path === right.path : 'name' in right && left.name === right.name && left.parent === right.parent;
export const same = (left: Place, right: Place): boolean => left.root === right.root && samePlace(left.place, right.place);
export const sent = ({ root, place }: Place): KeptFolders => ({ root, ...place });

/** The words of a place: its folder, and where else folders of this name are. */
export type PlaceWords = { name: string; where: string };
/** `folders` counts the subfolders. Without it, every one is meant. `of` names a source folder where an index has several. */
export function placeWords({ root, alias, place }: Place, folders: number | null = null, of?: (root: string) => string | null): PlaceWords {
  const source = of?.(root) ?? (alias === null ? null : `@${alias}`), before = source === null ? '' : `${source}: `;
  if ('path' in place) return { name: `${before}${visibleText(place.path)}/`, where: '' };
  return { name: `${before}${visibleText(place.name)}/`, where: ` in ${folders === null ? 'every subfolder' : `${folders} subfolders`}${place.parent && ` of ${visibleText(place.parent)}`}` };
}
export const inWords = (words: PlaceWords): string => words.name + words.where;

export const WHAT = 'files that a program wrote by itself, such as logs';
/** “4,120 files (1.2 GB) in 84 folders”. */
export const foundText = (found: FoundFiles): string => `${plural(found.files, 'file')} (${size(found.bytes)}) in ${plural(found.folders, 'folder')}`;
/** The largest of them, for one sentence. */
export function mostText(found: FoundFiles): string {
  const shown = found.places.slice(0, 3).map(own => `${inWords(placeWords(own, own.folders))} (${plural(own.files, 'file')})`);
  return listOf(found.cut || found.places.length > shown.length ? [...shown, 'others'] : shown);
}
