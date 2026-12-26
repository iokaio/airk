// SPDX-License-Identifier: Apache-2.0
// Approved folders and saved groups as Admin shows them. Every row comes from
// one catalog revision, and a page names that revision with each change.
import { groupRules, itemOf, type GroupRule } from '../catalogRequests';
import { readableFolderPath } from '../folderPicker';
import { body, CALLS, type CatalogKind } from '../operations';
import { ask, num, rec, recs, str, type Rec, type Reply } from './native';

export type Location = { index_id: string; source_root_id: string; path: string };
export type Sharing = {
  /** Null when nobody has decided yet, which means off. */
  revision: number | null;
  on: boolean;
  exceptions: readonly Location[];
  /** Why AIRK holds the folder back until its owner looks at it. */
  review: string | null;
};
export type Folder = {
  id: string; name: string; path: string; storage: string;
  /** The registration that jobs, watching and progress use. */
  binding: string;
  definitionRevision: number;
  policyDigest: string | null;
  /** A removed folder, by what is left of its index: all of it, a part that AIRK deletes now, or nothing. */
  removed: null | 'kept' | 'purging' | 'deleted';
  sharing: Sharing;
};
export type Group = {
  id: string; name: string; definitionRevision: number; scopeRevision: number; defaultsRevision: number;
  rules: readonly GroupRule[] | null;
  repositories: number; exclusions: number; needsReview: boolean;
};
export type Catalog = { namespace: string; revision: number; folders: readonly Folder[]; removed: readonly Folder[]; groups: readonly Group[] };
export type Source = { id: string; path: string; name: string | null };

const MOST_PAGES = 64;
type Rows = { items: Rec[]; revision: number; namespace: string };
async function rows(kind: CatalogKind, indexId: string | null, revision: number | null, signal?: AbortSignal): Promise<Reply<Rows>> {
  const items: Rec[] = [];
  let after: unknown = null, at = revision;
  for (let page = 0; page < MOST_PAGES; page++) {
    const reply = await ask(CALLS.catalogPage, body.catalogPage(kind, { indexId }, after, at), 'reading your folders', result => rec(result.page), signal);
    if (!reply.ok) return reply;
    at = num(reply.value.revision);
    items.push(...recs(reply.value.items).flatMap(item => { const row = itemOf(item); return row ? [row.value] : []; }));
    after = reply.value.continuation ?? null;
    const namespace = str(reply.value.namespace);
    if (at === null || namespace === null) break;
    if (after === null) return { ok: true, value: { items, revision: at, namespace } };
  }
  return { ok: false, failure: { code: 'catalog_too_large', message: 'AIRK has more folders and groups than this page can list. Use airk folder list.', unknown: false } };
}

const OFF: Sharing = { revision: null, on: false, exceptions: [], review: null };
const locationOf = (value: unknown): Location | null => {
  const at = rec(value), index_id = str(at?.index_id), source_root_id = str(at?.source_root_id), path = str(at?.path);
  return index_id === null || source_root_id === null || path === null ? null : { index_id, source_root_id, path };
};
function sharingOf(value: Rec): Sharing {
  return { revision: num(value.revision), on: value.enabled === true, review: str(value.review),
    exceptions: recs(value.exclusions).flatMap(row => locationOf(row.at) ?? []) };
}
function folderOf(value: Rec, sharing: Sharing): Folder | null {
  const backing = rec(value.backing), id = str(value.id), name = str(value.name), path = str(backing?.root), storage = str(backing?.data_root), binding = str(backing?.binding), definitionRevision = num(value.definition_revision);
  if (id === null || name === null || path === null || storage === null || binding === null || definitionRevision === null) return null;
  return { id, name, path: readableFolderPath(path), storage: readableFolderPath(storage), binding, definitionRevision, sharing, policyDigest: str(rec(value.policy)?.digest),
    removed: value.tombstone !== true ? null : value.index_data === 'retained' ? 'kept' : value.index_data === 'purging' ? 'purging' : 'deleted' };
}

async function readOnce(signal?: AbortSignal): Promise<Reply<Catalog>> {
  const indexes = await rows('indexes', null, null, signal);
  if (!indexes.ok) return indexes;
  const { namespace, revision } = indexes.value;
  const rest = await Promise.all((['projects', 'memberships', 'availability'] as const).map(kind => rows(kind, null, revision, signal)));
  const failed = rest.find(reply => !reply.ok);
  if (failed && !failed.ok) return failed;
  const [projects, members, sharing] = rest.map(reply => reply.ok ? reply.value.items : []);
  const choices = new Map(sharing!.map(row => [str(row.index_id), sharingOf(row)]));
  const folders = indexes.value.items.flatMap(item => folderOf(item, choices.get(str(item.id)) ?? OFF) ?? []);
  const groups = projects!.flatMap((project): Group[] => {
    const id = str(project.id), name = str(project.name), summary = rec(project.group);
    const definitionRevision = num(project.definition_revision), scopeRevision = num(project.scope_revision), defaultsRevision = num(project.defaults_revision);
    if (id === null || name === null || definitionRevision === null || scopeRevision === null || defaultsRevision === null) return [];
    const own = members!.filter(member => member.project_id === id).map(member => groupRules(member));
    const rules = own.every(rule => rule !== null) ? own.flat() as GroupRule[] : null;
    // A saved set replaces every rule, so an incomplete list must never be sent back.
    const complete = rules !== null && rules.length === num(summary?.rules);
    return [{ id, name, definitionRevision, scopeRevision, defaultsRevision, rules: complete ? rules : null,
      repositories: num(summary?.repositories) ?? 0, exclusions: num(summary?.exclusions) ?? 0, needsReview: recs(summary?.review).length > 0 }];
  });
  const byName = (a: { name: string }, b: { name: string }) => a.name.localeCompare(b.name);
  return { ok: true, value: { namespace, revision, folders: folders.filter(folder => folder.removed === null).sort(byName),
    removed: folders.filter(folder => folder.removed !== null).sort(byName), groups: groups.sort(byName) } };
}
/** A change by somebody else during the read starts it again once. */
export async function readCatalog(signal?: AbortSignal): Promise<Reply<Catalog>> {
  const first = await readOnce(signal);
  return !first.ok && first.failure.code === 'catalog_revision_changed' ? readOnce(signal) : first;
}
/** How many folders are approved. The first page is enough for the landing rule. */
export async function approvedFolders(): Promise<Reply<number>> {
  const indexes = await rows('indexes', null, null);
  return indexes.ok ? { ok: true, value: indexes.value.items.filter(item => item.tombstone !== true).length } : indexes;
}

export async function readSources(folder: string, signal?: AbortSignal): Promise<Reply<readonly Source[]>> {
  const reply = await rows('sources', folder, null, signal);
  if (!reply.ok) return reply;
  return { ok: true, value: reply.value.items.filter(item => item.enabled === true).flatMap((item): Source[] => {
    const id = str(item.id), path = str(item.canonical_path);
    return id === null || path === null ? [] : [{ id, path: readableFolderPath(path), name: item.owner === true ? null : str((item.aliases as unknown[] | undefined)?.[0]) }];
  }) };
}

type RootKind = 'drive' | 'unc' | 'posix' | 'other';
function rootKind(path: string): RootKind {
  if (/^[a-z]:/i.test(path)) return 'drive';
  if (path.startsWith('\\\\') || path.startsWith('//')) return 'unc';
  if (path.startsWith('/')) return 'posix';
  return 'other';
}
/** The part of `path` below `root` with forward slashes, '' for the root itself, or null when it is elsewhere. */
export function below(root: string, path: string, foldCase = true): string | null {
  const a = readableFolderPath(root), b = readableFolderPath(path), kind = rootKind(a);
  if (kind !== rootKind(b) || kind === 'other') return null;
  const windows = kind === 'drive' || kind === 'unc', parts = (value: string) => value.split(windows ? /[\\/]+/ : /\/+/).filter(Boolean);
  const base = parts(a), whole = parts(b), same = (x: string, y: string) => windows && foldCase ? x.toLowerCase() === y.toLowerCase() : x === y;
  if (whole.length < base.length || !base.every((part, at) => same(part, whole[at]!))) return null;
  return whole.slice(base.length).join('/');
}
export type FolderOverlaps = { same: string[]; parents: string[]; inside: string[] };
/** Added folders whose service-resolved primary root matches `path`, contains it (`parents`), or lies below it (`inside`). */
export function folderOverlaps(path: string, folders: readonly Pick<Folder, 'name' | 'path'>[]): FolderOverlaps {
  const same: string[] = [], parents: string[] = [], inside: string[] = [];
  for (const folder of folders) {
    const under = below(folder.path, path, false);
    if (under === '') same.push(folder.name);
    else if (under !== null) parents.push(folder.name);
    else if (below(path, folder.path, false) !== null) inside.push(folder.name);
  }
  return { same, parents, inside };
}
/** The source root and relative path that an absolute path names in one folder. */
export function locate(folder: string, sources: readonly Source[], path: string): Location | null {
  const found = sources.map(source => ({ source, path: below(source.path, path) })).filter(item => item.path !== null)
    .sort((a, b) => b.source.path.length - a.source.path.length)[0];
  return found ? { index_id: folder, source_root_id: found.source.id, path: found.path! } : null;
}
export const sameLocation = (a: Location, b: Location): boolean => a.index_id === b.index_id && a.source_root_id === b.source_root_id && a.path === b.path;
