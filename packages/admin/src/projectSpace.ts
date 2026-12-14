// SPDX-License-Identifier: Apache-2.0
import type { WindowScopeSelection } from '../../contracts-gen/i3';
import { call, callProject, type CallResult } from './api';
import { body, isCatalogId, isIncarnation, OPS } from './operations';
import { TERMS } from '../../ui/src/terms';
import { array, absoluteRoot, fields, string } from '../../ui/src/workbench/search';
import { projectId } from './browserRoutes';

export type ProjectFolder = { id: string; path: string; missing: boolean };
export type ProjectMember = { id: string; name: string; state: 'catalogued' | 'unindexed' | 'missing'; roots: ProjectFolder[] };
export type ProjectSpace =
  | { id: string; state: 'not_found' }
  | { id: string; state: 'catalogued' | 'unindexed' | 'partial'; name: string;
      namespace: string; revision: number | null; members: ProjectMember[]; truncated: boolean };

/** Evidence stays with a project for as long as its folder does. */
export function holdsFolder(project: Exclude<ProjectSpace, { state: 'not_found' }>, index: string, folder: string): boolean {
  return project.members.some(member => member.state === 'catalogued' && member.id === index
    && member.roots.some(root => !root.missing && root.id === folder));
}

export function browserResult(reply: CallResult): unknown {
  if (reply.kind === 'ok') return reply.envelope.result;
  if (reply.kind === 'failed') throw Error(reply.envelope.error.code);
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
    throw Error('The service returned an invalid project observation.');
  }
  const members: ProjectMember[] = [], seen = new Set<string>();
  for (const raw of row.members) {
    const member = fields(raw), index = string(member.index_id), status = member.state;
    if (!isCatalogId('idx_', index) || seen.has(index)
        || (status !== 'catalogued' && status !== 'unindexed' && status !== 'missing')) {
      throw Error('The service returned an invalid project member.');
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
export async function listProjects(check: () => void): Promise<KnownProject[]> {
  const result: KnownProject[] = [], seen = new Set<string>(), cursors = new Set<string>();
  let namespace: string | undefined, revision: number | null = null, after: unknown = null;
  for (let page = 0; page < 128; page++) {
    check();
    const response = fields(fields(browserResult(await call(OPS.catalogPage, body.catalogPage('projects', {}, after, revision)))).page);
    check();
    const observed = string(response.namespace);
    if (!isIncarnation(observed) || !Number.isSafeInteger(response.revision) || Number(response.revision) < 0
        || !Array.isArray(response.items) || (namespace && (namespace !== observed || revision !== response.revision))) {
      throw Error('The project catalog changed. Reload this view.');
    }
    namespace = observed;
    revision = Number(response.revision);
    for (const raw of response.items) {
      const item = fields(raw), value = fields(item.value);
      if (item.kind !== 'project' || !projectId(value.id) || seen.has(value.id)) throw Error('The project catalog returned an invalid project.');
      seen.add(value.id);
      result.push({ id: value.id, name: string(value.name) || TERMS.unnamedProject });
    }
    if (response.continuation === null) return result;
    const cursor = fields(response.continuation), key = JSON.stringify(cursor);
    if (cursor.namespace !== namespace || cursor.revision !== revision || cursors.has(key)) throw Error('The project catalog returned an invalid continuation.');
    cursors.add(key);
    after = cursor;
  }
  throw Error('The project catalog exceeds the browser page limit.');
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
    throw Error('This project does not admit the selected index members.');
  }
  return {
    namespace: project.namespace,
    expected_catalog_revision: project.revision,
    index_ids: indexes,
    project_ids: [project.id],
  };
}
