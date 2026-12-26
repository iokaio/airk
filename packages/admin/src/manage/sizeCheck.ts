// SPDX-License-Identifier: Apache-2.0
// Whether a folder under review is within the limits on the size of one index:
// `size_check` of catalog.index_setup_measure and catalog.policy_measure. A
// value in another shape is refused, so it never becomes a claim that the
// folder fits. Also the folders that AIRK left out for size, in words.
import { call, reviewedCall } from '../api';
import { visibleText } from '../helpText';
import { body, CALLS } from '../operations';
import type { Reviewed } from './change';
import { generatedOf, type GeneratedFiles } from './generatedFiles';
import { count, pickReply, rec, recs, sizeOf, str, type Rec, type Reply, type Size } from './native';
import { listOf, plural, size } from './parts';
import type { Setup } from './setup';

export type { Size };
/** `source` is the path of its source folder, or its ID. An index can have several. */
export type Place = { source: string; path: string };
export type SizedFolder = Size & Place;
export type SizeCheck =
  | { state: 'fits'; limits: Size; measured: Size }
  /** `suggested` names the folders without which the rest is within the limits. It is empty when no choice that can still be excluded is enough. */
  | { state: 'over'; limits: Size; measured: Size; suggested: readonly SizedFolder[]; folders: readonly SizedFolder[] }
  /** The time ended first. The sizes are upper bounds, and null when the files were not even counted. */
  | { state: 'incomplete'; limits: Size; measured: Size | null; folders: readonly SizedFolder[] }
  | { state: 'unavailable' };

function foldersOf(value: unknown): SizedFolder[] | null {
  if (!Array.isArray(value)) return null;
  const rows = value.map((item): SizedFolder | null => { const own = sizeOf(item), row = rec(item), path = str(row?.path), source = str(row?.source); return own === null || !path || !source ? null : { ...own, source, path }; });
  return rows.every((row): row is SizedFolder => row !== null) ? rows : null;
}

export const keyOf = ({ source, path }: Place): string => `${source}\n${path}`;
/** Whether `outer` holds `inner`, which is another folder or file. */
export const holds = (outer: Place, inner: Place): boolean => outer.source === inner.source && inner.path.startsWith(`${outer.path}/`);

export function sizeCheckOf(result: Rec): SizeCheck | null {
  const check = rec(result.size_check);
  if (check?.state === 'unavailable') return { state: 'unavailable' };
  const limits = sizeOf(check?.limits), measured = sizeOf(check?.measured), folders = foldersOf(check?.largest ?? []);
  if (check === null || limits === null || folders === null) return null;
  if (check.state === 'incomplete') return check.measured !== undefined && measured === null ? null : { state: 'incomplete', limits, measured, folders };
  if (measured === null) return null;
  if (check.state === 'fits') return { state: 'fits', limits, measured };
  const suggested = foldersOf(check.suggested);
  if (check.state !== 'over' || suggested === null || check.fits_after !== (suggested.length > 0)) return null;
  // A folder that is enough can lie below the largest ones, or be smaller than all of them. What is marked leads the list.
  const missing = suggested.filter(own => !folders.some(other => keyOf(other) === keyOf(own)));
  return { state: 'over', limits, measured, suggested, folders: [...missing, ...folders] };
}

/** What one look at a folder found. `generated` is null if it did not finish. */
export type Measured = { size: SizeCheck; generated: GeneratedFiles | null };
function measuredOf(result: Rec): Measured | null {
  const size = sizeCheckOf(result);
  return size && { size, generated: generatedOf(result.generated_files) };
}

/** The words of a size: “1.5 GB in 2,000 files”. */
export const sized = ({ bytes, files }: Size): string => `${size(bytes)} in ${plural(files, 'file')}`;
export const within = (own: Size, limits: Size): boolean => own.bytes <= limits.bytes && own.files <= limits.files;
/** What stays when these folders are left out. */
export const rest = (measured: Size, left: readonly Size[]): Size => left.reduce<Size>((all, own) => ({ bytes: Math.max(0, all.bytes - own.bytes), files: Math.max(0, all.files - own.files) }), measured);
export const together = (folders: readonly Size[]): Size => folders.reduce<Size>((all, own) => ({ bytes: all.bytes + own.bytes, files: all.files + own.files }), { bytes: 0, files: 0 });

/** Folders with one name in the subfolders of one folder, such as `logs` in every folder of `runs`. */
export type Kind<T extends Place> = { key: string; /** The folder that holds those subfolders, or '' for the source folder. */ above: string; name: string; folders: readonly T[] };
/** Puts such folders together, where the first of them stood. Every other folder is alone. */
export function kindsOf<T extends Place>(folders: readonly T[]): Kind<T>[] {
  const kinds = new Map<string, Kind<T> & { folders: T[] }>();
  for (const folder of folders) {
    const parts = folder.path.split('/'), name = parts.at(-1)!, above = parts.slice(0, -2).join('/');
    const key = parts.length < 2 ? keyOf(folder) : `${folder.source}\n${above}\n${name}`, kind = kinds.get(key);
    if (kind) kind.folders.push(folder); else kinds.set(key, { key, above, name, folders: [folder] });
  }
  return [...kinds.values()];
}
/** “in 12 subfolders of runs”, for the words after the name. */
export const kindPlace = ({ above, folders }: Kind<Place>): string => `in ${folders.length} subfolders${above && ` of ${visibleText(above)}`}`;

/** What AIRK left out of one index because of its size, from the index status. */
export type LeftOut = { /** All of them, also where `folders` names only the largest. */ total: number; /** “4.0 GB limit”. */ limit: string; folders: readonly SizedFolder[] };
export function limitText(limit: unknown, allowed: number): string | null {
  return limit === 'source_bytes' ? `${size(allowed)} limit` : limit === 'extracted_bytes' ? `${size(allowed)} limit for extracted text` : limit === 'files' ? `limit of ${plural(allowed, 'file')}` : null;
}
export function leftOutOf(value: unknown): LeftOut | null {
  const row = rec(value), total = count(row?.total), folders = recs(row?.folders).flatMap((item): SizedFolder[] => { const own = sizeOf(item), path = str(item.path); return own === null || !path ? [] : [{ ...own, source: '', path }]; });
  const first = recs(row?.folders)[0], allowed = count(first?.allowed), limit = first && allowed !== null ? limitText(first.limit, allowed) : null;
  return total === null || total === 0 || folders.length === 0 || limit === null ? null : { total, limit, folders };
}
/** The same from the reply about the exclusions of the index, which names every one. */
export function allLeftOut(reply: Rec | null): LeftOut | null {
  const policy = rec(rec(reply?.snapshot)?.policy), roots = recs(policy?.roots);
  const folders = recs(policy?.denies).filter(rule => rule.reason === 'size').map(rule => {
    const root = roots.find(item => item.id === rule.source_root_id), alias = root?.owner === false && Array.isArray(root.aliases) ? str(root.aliases[0]) : null;
    return { ...rec(rule.size), path: `${alias ? `@${alias}/` : ''}${str(rule.path) ?? ''}` };
  });
  const found = leftOutOf({ total: folders.length, folders });
  return found === null || found.folders.length < folders.length ? null : { ...found, folders: [...found.folders].sort((a, b) => b.bytes - a.bytes || b.files - a.files) };
}
/** The note about them on the folder. Only a complete list can say how many folders of one name there are. */
export function leftOutText({ total, limit, folders }: LeftOut, hasMissing = false): string {
  const because = `because the folder is over the ${limit}`, named = (own: Size & { words: string }) => `${own.words} (${size(own.bytes)}, ${plural(own.files, 'file')})`;
  const kinds = total > folders.length ? folders.map(own => ({ ...own, words: visibleText(own.path) }))
    : kindsOf(folders).map(kind => ({ ...together(kind.folders), words: kind.folders.length === 1 ? visibleText(kind.folders[0]!.path) : `${visibleText(kind.name)} ${kindPlace(kind)}` }));
  kinds.sort((a, b) => b.bytes - a.bytes);
  const shown = kinds.slice(0, 3).map(named);
  if (hasMissing) return `Saved exclusions for the ${limit}: ${listOf(shown)}${kinds.length > 3 || total > folders.length ? ', and others' : ''}.`;
  if (total === 1) return `${named(kinds[0]!)} is left out ${because}.`;
  return `${plural(total, 'subfolder')} are left out ${because}${kinds.length > 3 || total > folders.length ? `, among them ${listOf(shown)}` : `: ${listOf(shown)}`}.`;
}

/** Measures the folder of this review. It changes nothing, and the review stays open. */
export async function measureSetup(setup: Setup, signal: AbortSignal): Promise<Reply<Measured>> {
  return pickReply(await call(CALLS.setupMeasure, reviewedCall(body.indexSetupMeasure(setup.draft), setup.review), signal), `measuring ${setup.name}`, measuredOf);
}
/** The same for an index, with the exclusions that this review would give it. */
export async function measureChange(change: Reviewed, name: string, signal: AbortSignal): Promise<Reply<Measured>> {
  const { catalog_apply: sent } = change.method as ReturnType<typeof body.catalogApply>;
  return pickReply(await call(CALLS.policyMeasure, reviewedCall(body.policyMeasure(sent.request, sent.preview_digest), change.review), signal), `measuring ${name}`, measuredOf);
}
