// SPDX-License-Identifier: Apache-2.0
// Decision 155. Each request names the revision of the whole catalog, so a change to another project also
// refuses the requests of an open page. The page then reads its own project once. If that still admits the
// same folders, a read goes out again with the new revision, and nothing on view changes.
import type { WindowScopeSelection } from '../../contracts-gen/i3';
import type { CallResult } from './api';
import { fields, string } from '../../ui/src/workbench/search';
import type { ProjectSpace } from './projectSpace';

type OpenProject = Exclude<ProjectSpace, { state: 'not_found' }>;

/** What one more read of the project found. `unchanged` is the revision that was refused. */
export type ProjectCheck = 'same' | 'unchanged' | 'changed' | 'gone' | 'unconfirmed';

/** Refusals that can mean a newer catalog. Some have other causes, which the revision of the next read tells apart. */
const MOVED = new Set(['catalog_revision_changed', 'scoped_read_unavailable', 'scope_refused', 'workbench_scope_changed',
  'workbench_packet_binding_mismatch']);

export const PROJECT_UNCONFIRMED = 'AIRK could not confirm the folders of this project.';
type Refused = Exclude<ProjectCheck, 'same'> | 'repeated';
const OUTCOMES: Record<Refused, string> = {
  unchanged: 'AIRK refused this request, and the folders of this project did not change. Try again. If AIRK refuses it again, check the indexes of this project in Management.',
  changed: 'The folders of this project changed. Search again.',
  gone: 'This project is no longer in AIRK. Choose another project.',
  unconfirmed: PROJECT_UNCONFIRMED + ' Try again.',
  repeated: 'AIRK refused this request again after the page read its project again. Wait until the changes in Management are finished, then try again.',
};
/** With the same folders at the same revision this refusal is about the item that was asked for, and trying again cannot help. */
const OUTSIDE = 'This item is outside the folders of this project. Choose a source inside them.';
/** A request that could not go out again, with what the new read of the project found and the code of the refusal. */
export class ProjectRefusal extends Error {
  constructor(readonly found: Refused, cause: unknown) {
    super(found === 'unchanged' && errorCode(cause) === 'scope_refused' ? OUTSIDE : OUTCOMES[found], { cause });
  }
  get code(): string | undefined { return errorCode(this.cause); }
}
/** A write that AIRK refused before it did anything. The page never sends it a second time. */
export class NothingWritten extends Error {
  /** Review forms read this: the save is settled, and needs no check in Records. */
  readonly noSave = true;
  constructor(cause: unknown) {
    super('Nothing was saved, because the list of projects in AIRK changed. The folders of this project are the same. Try again.', { cause });
  }
}

/** Everything that decides what may be read. The revision, and the names of the project and its indexes, do not. */
export function projectScopeKey(project: OpenProject): string {
  const members = project.members.map(member => JSON.stringify([member.id, member.state,
    member.roots.map(root => JSON.stringify([root.id, root.path, root.missing])).sort()])).sort();
  const paths = project.scope?.map(row => JSON.stringify([row.index, row.folder, row.kind, row.path])).sort();
  return JSON.stringify([project.id, project.namespace, project.state, project.truncated, members, paths]);
}

/** What a project gained and lost, by the names that the page shows. */
export function projectChanges(before: OpenProject, after: OpenProject): string {
  const part = (project: OpenProject, id: string) => projectScopeKey({ ...project, state: 'catalogued', truncated: false,
    members: project.members.filter(member => member.id === id), scope: before.scope && after.scope && project.scope?.filter(row => row.index === id) });
  const names = (project: OpenProject, keep: (id: string) => boolean) =>
    project.members.filter(member => keep(member.id)).map(member => member.name).join(', ');
  const held = (project: OpenProject, id: string) => project.members.some(member => member.id === id);
  return ([['Added', names(after, id => !held(before, id))], ['Removed', names(before, id => !held(after, id))],
    ['Changed', names(after, id => held(before, id) && part(before, id) !== part(after, id))]] as const)
    .flatMap(([what, which]) => which ? [`${what}: ${which}.`] : []).join(' ');
}

/** Takes the new revision and names into the project on view when its folders are the same. */
export function adoptProject(held: OpenProject, next: OpenProject): 'same' | 'unchanged' | 'changed' {
  // Without the paths of one side only the folders can be compared. No item is accepted until the paths are known.
  const known = held.scope && next.scope;
  if (projectScopeKey(known ? held : { ...held, scope: undefined }) !== projectScopeKey(known ? next : { ...next, scope: undefined })) return 'changed';
  if (held.revision !== null && (next.revision === null || next.revision <= held.revision)) {
    held.scope ??= next.scope;
    return 'unchanged';
  }
  const names = (project: OpenProject) => JSON.stringify(project.members.map(member => [member.id, member.name]));
  Object.assign(held, { name: next.name, revision: next.revision, scope: next.scope ?? held.scope },
    names(held) !== names(next) && { members: next.members });
  if (onView?.project === held) onView.revisions.add(next.revision);
  return 'same';
}

type Open = { project: OpenProject; revisions: Set<number | null>; check(): Promise<ProjectCheck> };
/** A page bundle is a classic script, so a name at this level must not be one of `window`. */
let onView: Open | undefined;

/** Names the project of this page, and how to read it again. Requests of an earlier project or scope no longer repeat. */
export function holdProject(project: OpenProject, check: () => Promise<ProjectCheck>): () => void {
  const held: Open = { project, revisions: new Set([project.revision]), check };
  onView = held;
  return () => { if (onView === held) onView = undefined; };
}

/** The refusal of a reply, also when the reply carries it inside a tool result. */
export function refusalCode(reply: CallResult): string | undefined {
  if (reply.kind === 'failed') return reply.envelope.error.code;
  if (reply.kind !== 'ok') return undefined;
  const result = fields(fields(reply.envelope.result).result);
  return result.isError === true ? string(fields(fields(result.structuredContent).error).code) || undefined : undefined;
}

function errorCode(error: unknown): string | undefined {
  const { code, cause, diagnostic, message } = error instanceof Error
    ? error as Error & { code?: unknown; diagnostic?: unknown } : { code: undefined, cause: undefined, diagnostic: undefined, message: '' };
  return [code, fields(diagnostic).code, fields(cause).code, message].map(string).find(value => MOVED.has(value));
}

/** Reads the project on view again after a refusal of `refused`, the revision that the request named. */
export async function checkProject(id: string, refused: number | null): Promise<ProjectCheck> {
  const held = onView;
  if (!held || held.project.id !== id) return 'changed';
  // Another request may have brought the new revision already.
  return held.project.revision !== refused ? 'same' : held.check();
}
/** A refusal that can mean a newer catalog. */
export const catalogMoved = (code: string | undefined) => code !== undefined && MOVED.has(code);

/**
 * Runs a request of the project on view. `run` gets the revision to name, and throws when AIRK refuses it.
 * A `write` is never repeated: the person decides again.
 */
export async function onCurrentProject<T>(id: string, asked: number | null, run: (revision: number | null) => Promise<T>,
  kind: 'read' | 'write' = 'read'): Promise<T> {
  const held = onView;
  if (!held || held.project.id !== id) return run(asked);
  const current = () => {
    if (onView !== held || !held.revisions.has(asked)) throw new ProjectRefusal('changed', undefined);
    return held.project.revision;
  };
  const first = current();
  try { return await run(first); }
  catch (error) {
    if (!errorCode(error)) throw error;
    const found = await checkProject(id, first);
    if (found !== 'same') throw new ProjectRefusal(found, error);
    if (kind === 'write') throw new NothingWritten(error);
    try { return await run(current()); }
    catch (again) { throw errorCode(again) ? new ProjectRefusal('repeated', again) : again; }
  }
}

/** The same for a request, or several, that name one selection. */
export function onCurrentSelection<T>(selection: WindowScopeSelection, run: (selection: WindowScopeSelection) => Promise<T>,
  kind?: 'read' | 'write'): Promise<T> {
  return onCurrentProject(selection.project_ids[0], selection.expected_catalog_revision,
    revision => run(revision === null ? selection : { ...selection, expected_catalog_revision: revision }), kind);
}

/** One call that names a selection. The last reply comes back as it is, so each caller keeps its own words for a refusal. */
export async function selectionCall(selection: WindowScopeSelection,
  send: (selection: WindowScopeSelection) => Promise<CallResult>, kind?: 'read' | 'write'): Promise<{ selection: WindowScopeSelection; reply: CallResult }> {
  return onCurrentSelection(selection, async sent => {
    const reply = await send(sent), code = refusalCode(reply);
    if (catalogMoved(code)) throw Error(code, { cause: reply.kind === 'failed' ? reply.envelope.error : { code } });
    return { selection: sent, reply };
  }, kind);
}
