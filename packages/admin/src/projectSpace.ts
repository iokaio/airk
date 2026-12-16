// SPDX-License-Identifier: Apache-2.0
import type { WindowScopeSelection } from '../../contracts-gen/i3';
import type { NativeDiagnostic } from '../../ui/src/errorCatalog';
import { call, callProject, type CallResult } from './api';
import { body, isCatalogId, isDigest, isIncarnation, OPS } from './operations';
import { TERMS } from '../../ui/src/terms';
import { array, absoluteRoot, fields, string } from '../../ui/src/workbench/search';
import { projectId } from './browserRoutes';
import { onCurrentProject } from './projectScope';

export type ProjectFolder = { id: string; path: string; missing: boolean };
export type ProjectMember = { id: string; name: string; state: 'catalogued' | 'unindexed' | 'missing'; roots: ProjectFolder[] };
export type ProjectSpace =
  | { id: string; state: 'not_found' }
  | { id: string; state: 'catalogued' | 'unindexed' | 'partial'; name: string;
      namespace: string; revision: number | null; members: ProjectMember[]; truncated: boolean;
      /** What each membership admits of its folder. Absent when the catalog could not be read. */
      scope?: readonly ScopePath[] };
/** One file, or a folder with everything below it. An empty path is the whole source folder. */
export type ScopePath = { index: string; folder: string; kind: 'exact' | 'subtree'; path: string };

/**
 * Whether evidence still belongs to a project: its folder must be there, and the project must include its file.
 * AIRK applies the same rule to a read: the path itself, or a folder above it, spelled exactly.
 */
export function projectHolds(project: Exclude<ProjectSpace, { state: 'not_found' }>,
    source: { index_id: string; source_root_id: string; source_relative_path: string }): 'held' | 'folder_gone' | 'file_gone' | 'unchecked' {
  const { index_id: index, source_root_id: folder, source_relative_path: file } = source;
  if (!project.members.some(member => member.state === 'catalogued' && member.id === index
    && member.roots.some(root => !root.missing && root.id === folder))) return 'folder_gone';
  if (!project.scope) return 'unchecked';
  return project.scope.some(row => row.index === index && row.folder === folder
    && (row.path === file || row.kind === 'subtree' && (!row.path || file.startsWith(row.path + '/')))) ? 'held' : 'file_gone';
}

export class BrowserReadFailure extends Error {
  constructor(readonly diagnostic: NativeDiagnostic) {
    super(diagnostic.code ?? 'The browser read failed.');
  }
}

export function browserResult(reply: CallResult): unknown {
  if (reply.kind === 'ok') return reply.envelope.result;
  if (reply.kind === 'failed') throw new BrowserReadFailure(reply.envelope.error);
  if (reply.kind === 'transport') throw Error(reply.message);
  throw Error('The project view has changed.');
}

export function projectObservation(value: unknown, id: string): ProjectSpace {
  const row = fields(value);
  if (!projectId(id) || row.project_id !== id) throw Error('The service answered for a different project.');
  if (row.state === 'not_found') return { id, state: 'not_found' };
  const state = row.state, namespace = string(row.namespace), revision = row.catalog_revision;
  if ((state !== 'catalogued' && state !== 'unindexed' && state !== 'partial') || !isIncarnation(namespace)
      || (revision !== null && (!Number.isSafeInteger(revision) || Number(revision) < 0))
      || !Array.isArray(row.members) || row.members.length > 32 || typeof row.members_truncated !== 'boolean') {
    throw Error('AIRK gave an answer about this project that this page cannot use. Reload the page.');
  }
  const members: ProjectMember[] = [], seen = new Set<string>();
  for (const raw of row.members) {
    const member = fields(raw), index = string(member.index_id), status = member.state;
    if (!isCatalogId('idx_', index) || seen.has(index)
        || (status !== 'catalogued' && status !== 'unindexed' && status !== 'missing')) {
      throw Error('AIRK gave an answer about the folders of this project that this page cannot use. Reload the page.');
    }
    seen.add(index);
    const roots: ProjectFolder[] = [], rootIds = new Set<string>();
    for (const rawRoot of array(member.roots)) {
      const root = fields(rawRoot), path = absoluteRoot(root.path), rootId = string(root.id);
      if (!path || !isCatalogId('src_', rootId) || rootIds.has(rootId) || (root.state !== 'present' && root.state !== 'missing')) {
        throw Error('The service returned an invalid project folder.');
      }
      rootIds.add(rootId);
      roots.push({ id: rootId, path, missing: root.state === 'missing' });
    }
    members.push({ id: index, name: string(member.name) || roots[0]?.path || 'Unavailable folder', state: status, roots });
  }
  return { id, state, name: string(row.name) || TERMS.unnamedProject, namespace, revision: revision === null ? null : Number(revision),
    members, truncated: row.members_truncated };
}

export async function describeProject(id: string): Promise<ProjectSpace> {
  return projectObservation(browserResult(await callProject(id, 'project.describe', {})), id);
}

const LAST_PROJECT = 'airk.browser.project';
/** The project that this browser opened last. It may no longer exist. */
export function rememberedProject(): string | null {
  try { return localStorage.getItem(LAST_PROJECT); } catch { return null; }
}
export function rememberProject(id: string): void {
  try { localStorage.setItem(LAST_PROJECT, id); } catch { /* The menu then opens the Projects page. */ }
}

const CONVERSATION = 'airk.browser.conversation';
/** Whether this person keeps the agent conversation collapsed. Only this choice is stored. */
export function conversationCollapsed(): boolean {
  try { return localStorage.getItem(CONVERSATION) === 'collapsed'; } catch { return false; }
}
export function rememberConversation(collapsed: boolean): void {
  try { localStorage.setItem(CONVERSATION, collapsed ? 'collapsed' : 'open'); } catch { /* The choice then lasts until the page is closed. */ }
}

export type KnownProject = { id: string; name: string };
type ProjectCatalogIdentity = { namespace?: string; revision: number | null };

async function projectCatalogRows(kind: 'projects' | 'memberships', check: () => void, identity: ProjectCatalogIdentity, of: { indexId?: string; projectId?: string } = {}) {
  const rows: Record<string, unknown>[] = [], cursors = new Set<string>();
  let after: unknown = null;
  for (let page = 0; page < 128; page++) {
    check();
    const input = body.catalogPage(kind, of, after, identity.revision);
    const response = fields(fields(browserResult(await call(OPS.catalogPage, input))).page);
    check();
    const observed = string(response.namespace);
    if (!isIncarnation(observed) || !Number.isSafeInteger(response.revision) || Number(response.revision) < 0
        || !Array.isArray(response.items) || (identity.namespace && (identity.namespace !== observed || identity.revision !== response.revision))) {
      throw Error('The list of projects changed while it was read. Reload the page.');
    }
    identity.namespace = observed;
    identity.revision = Number(response.revision);
    for (const raw of response.items) {
      const item = fields(raw);
      if (item.kind !== (kind === 'projects' ? 'project' : 'membership')) throw Error('AIRK gave a list of projects that this page cannot use. Reload the page.');
      rows.push(fields(item.value));
    }
    if (response.continuation === null) return rows;
    const cursor = fields(response.continuation), key = JSON.stringify(cursor);
    if (cursor.namespace !== identity.namespace || cursor.revision !== identity.revision || cursors.has(key)) throw Error('AIRK gave a list of projects that this page cannot use. Reload the page.');
    cursors.add(key);
    after = cursor;
  }
  throw Error('There are more projects than this page can list.');
}

/** The project with the paths that it admits. The catalog can change between the two reads, so they are made again once. */
export async function describeProjectScope(id: string, check: () => void): Promise<ProjectSpace> {
  for (let attempt = 0; ; attempt++) {
    const project = await describeProject(id);
    check();
    if (project.state === 'not_found' || project.revision === null || !project.members.length) return project;
    try {
      const rows = await projectCatalogRows('memberships', check, { namespace: project.namespace, revision: project.revision }, { projectId: id });
      const scope = rows.flatMap(row => {
        if (row.project_id !== id || typeof row.index_id !== 'string' || !Array.isArray(row.scope)) throw Error('AIRK answered about another project. Reload the page.');
        const index = row.index_id;
        return row.scope.map((value): ScopePath => {
          const { source_root_id: folder, kind, path } = fields(value);
          if (typeof folder !== 'string' || (kind !== 'exact' && kind !== 'subtree') || typeof path !== 'string') throw Error('The service returned an invalid project folder.');
          return { index, folder, kind, path };
        });
      });
      return { ...project, scope };
    } catch {
      check();
      // Pages that do not use evidence still open. Evidence is not accepted until the paths are known.
      if (attempt) return project;
    }
  }
}

function namedProjects(rows: Record<string, unknown>[]): KnownProject[] {
  const seen = new Set<string>();
  return rows.map(value => {
    if (!projectId(value.id) || seen.has(value.id)) throw Error('AIRK gave an answer about this project that this page cannot use. Reload the page.');
    seen.add(value.id);
    return { id: value.id, name: string(value.name) || TERMS.unnamedProject };
  });
}

export async function listProjects(check: () => void): Promise<KnownProject[]> {
  return namedProjects(await projectCatalogRows('projects', check, { revision: null }));
}

/** Resolve names from the same catalog revision as the selected index memberships. */
export async function projectsForIndex(indexId: string, check: () => void): Promise<KnownProject[]> {
  if (!isCatalogId('idx_', indexId)) throw Error('Choose a catalogued index.');
  const identity: ProjectCatalogIdentity = { revision: null };
  const members = await projectCatalogRows('memberships', check, identity, { indexId });
  const projects = new Set<string>();
  for (const member of members) {
    if (member.index_id !== indexId || !projectId(member.project_id)) throw Error('AIRK answered about another project. Reload the page.');
    projects.add(member.project_id);
  }
  if (!projects.size) return [];
  const names = namedProjects(await projectCatalogRows('projects', check, identity));
  const matching = names.filter(project => projects.has(project.id));
  if (matching.length !== projects.size) throw Error('Some projects could not be read.');
  return matching;
}

/** Recent successful indexing activity, scoped to the catalog revision that lists the members. */
export async function lastObservedIndexing(project: Exclude<ProjectSpace, { state: 'not_found' }>, check: () => void): Promise<number | undefined> {
  let last: number | undefined;
  const window = 32;
  for (const member of project.members.filter(row => row.state === 'catalogued')) {
    check();
    const { revision, response } = await onCurrentProject(project.id, project.revision, async revision =>
      ({ revision, response: browserResult(await call(OPS.catalogDetail, body.catalogDetail({ kind: 'index', id: member.id }, revision))) }));
    check();
    const detail = fields(fields(response).detail);
    const item = fields(detail.item), value = fields(item.value);
    const binding = fields(value.backing).binding;
    if (detail.namespace !== project.namespace || detail.revision !== revision || item.kind !== 'index'
        || value.id !== member.id || typeof binding !== 'string' || !isDigest(binding)) {
      throw Error('The index changed while AIRK checked its recent jobs.');
    }
    const probe = fields(fields(browserResult(await call(OPS.eventsPage, body.eventsPage(binding, null, 1)))).page);
    check();
    const through = probe.snapshot_through;
    if (typeof through !== 'number' || !Number.isSafeInteger(through) || through < 0 ||
        typeof probe.namespace !== 'string' || !isIncarnation(probe.namespace)) {
      throw Error('AIRK could not identify the recent event window.');
    }
    if (through === 0) continue;
    const oldest = probe.oldest_sequence;
    const floor = typeof oldest === 'number' && Number.isSafeInteger(oldest) ? oldest - 1 : through;
    const cursor = { namespace: probe.namespace, project: binding, after: Math.max(0, through - window, floor), through };
    if (cursor.after >= through) continue;
    const page = fields(fields(browserResult(await call(OPS.eventsPage, body.eventsPage(binding, cursor, window)))).page);
    check();
    if (page.namespace !== probe.namespace || page.snapshot_through !== through || !Array.isArray(page.events)) {
      throw Error('The index event window changed while AIRK read it.');
    }
    for (const raw of page.events) {
      const event = fields(raw);
      const time = event.observed_unix_ms;
      if (event.project === binding && event.kind === 'job_succeeded'
          && (event.job_kind === 'index' || event.job_kind === 'reconcile' || event.job_kind === 'rebuild')
          && typeof time === 'number' && time > 0 && Number.isSafeInteger(time) && Number.isFinite(new Date(time).getTime())) {
        last = Math.max(last ?? time, time);
      }
    }
  }
  return last;
}

export function composerIndexes(project: { members: readonly ProjectMember[] }): ProjectMember[] {
  return project.members.filter(member => member.state === 'catalogued' && member.roots.some(root => !root.missing));
}

export function projectSelection(
  project: Exclude<ProjectSpace, { state: 'not_found' }>,
  indexes: string[],
): WindowScopeSelection {
  if (project.revision === null || !indexes.length || new Set(indexes).size !== indexes.length
      || !indexes.every(id => project.members.some(member => member.id === id && member.roots.length > 0))) {
    throw Error('A folder that you selected is no longer in this project. Search again.');
  }
  return {
    namespace: project.namespace,
    expected_catalog_revision: project.revision,
    index_ids: indexes,
    project_ids: [project.id],
  };
}
