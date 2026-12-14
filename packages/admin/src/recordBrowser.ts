// SPDX-License-Identifier: Apache-2.0
import type { RecordDetailsRequest, WorkbenchExportPage, WorkReadClass, WorkReadRef } from '../../contracts-gen/i3';
import type { ProjectWorkList, ProjectWorkOmission, ReadWork } from '../../contracts-gen/workbench_reads';
import { callProject } from './api';
import { body } from './operations';
import { recordId } from './browserRoutes';
import { browserResult, composerIndexes, projectSelection, type ProjectSpace } from './projectSpace';
import { array, fields, relativePath, string } from '../../ui/src/workbench/search';
import { searchBody } from './SearchScreen';

export const RECORD_CLASSES = [
  ['decision', 'Decision'], ['brief', 'Brief'], ['review_note', 'Review note'],
  ['selected_evidence', 'Selected evidence'], ['change_report', 'Change report'],
  ['activity', 'Activity'], ['saved_query', 'Saved query'],
  ['reusable_read_plan', 'Reusable read plan'],
] as const satisfies readonly (readonly [WorkReadClass, string])[];
export type KnownSpace = Exclude<ProjectSpace, { state: 'not_found' }>;
export type RecordAddress = { indexId: string; ref: WorkReadRef };
export type RecordDisplay = RecordAddress & { title: string; owner?: string; status: 'found' | 'expired' | 'not_found';
  location?: string; citations: string[] };
export type RecordSummary = RecordDisplay & { retained: WorkbenchExportPage };
type ListedRecord = { kind: 'record'; record: RecordDisplay } | { kind: 'omission'; reason: ProjectWorkOmission };
type RecordFilters = Pick<ProjectWorkList, 'classes' | 'retention'>;
/** AIRK answered and refused the list. A lost connection is not a refusal. */
class ListRefused extends Error {}
export type RecordBrowsePage = { rows: ListedRecord[]; next: string | null; retained: WorkbenchExportPage };

export function recordAddress(value: unknown, project: KnownSpace): RecordAddress | undefined {
  const address = fields(value), ref = fields(address.ref), indexId = string(address.indexId);
  const recordClass = RECORD_CLASSES.find(([key]) => key === ref.class)?.[0];
  if (!recordClass || !recordId(ref.id) || !project.members.some(member => member.id === indexId && member.roots.length)) return undefined;
  return { indexId, ref: { class: recordClass, id: ref.id } };
}

function workPage(value: unknown, ref: WorkReadRef, disclosure: 'titles_only' | 'full_text') {
  const packet = fields(value), page = fields(packet.result), actual = fields(page.ref);
  if (packet.schema !== 'airk.workbench.read-work/1') throw Error('The service did not return a saved-record observation.');
  if (typeof page.reason === 'string') throw Error(page.reason);
  if (actual.class !== ref.class || actual.id !== ref.id || page.view !== 'detail'
      || page.disclosure !== disclosure || page.next_cursor !== null || !Array.isArray(page.references) || page.references.length) {
    throw Error('The service answered for a different saved record or disclosure.');
  }
  return page;
}

function locator(value: unknown, project: KnownSpace): string | undefined {
  const row = fields(value), path = relativePath(row.source_relative_path);
  const member = project.members.find(item => item.id === row.index_id);
  const revision = string(row.publication);
  if (!path || !member?.roots.some(folder => folder.id === row.source_root_id)
      || !/^airk-r1:[0-9a-f]{32}:(0|[1-9][0-9]{0,19}):[0-9a-f]{64}$/.test(revision)) return undefined;
  const first = fields(row.lines).first, last = fields(row.lines).last;
  const line = Number.isSafeInteger(first) && Number(first) > 0 && Number.isSafeInteger(last) && Number(last) >= Number(first)
    ? ':' + first + (first === last ? '' : '–' + last) : '';
  return path + line + ' · ' + revision;
}

export async function readRecordSummary(project: KnownSpace, address: RecordAddress): Promise<RecordSummary> {
  const { indexId, ref } = address;
  const input: ReadWork = { ref, view: 'detail' };
  const selection = projectSelection(project, [indexId]);
  const method = body.searchCall('read_work', input, 'full');
  const reply = browserResult(await callProject(project.id, 'search.call', { selection, method }));
  const raw = fields(fields(reply).result);
  if (raw.isError === true) throw Error('The service refused this saved-record read.');
  const page = workPage(searchBody(reply), ref, 'titles_only');
  const record = fields(page.record), status = page.status;
  if (status !== 'found' && status !== 'expired' && status !== 'not_found') throw Error('The service returned an invalid record status.');
  if (record.full_text != null || (status !== 'found' && page.record !== null)) throw Error('The service returned unexpected record contents.');
  return {
    ...recordDisplay(address, record, project, status, string(record.decision_owner)),
    retained: { request: { selection, method }, response: reply }
  };
}

function recordDisplay(address: RecordAddress, record: Record<string, unknown>, project: KnownSpace,
  status: RecordDisplay['status'], owner: string): RecordDisplay {
  const citationLocators = array(record.citations).flatMap(rawCitation => {
    const citation = fields(fields(rawCitation).reference);
    const where = locator(citation.locator, project);
    const kind = string(citation.class);
    return recordId(citation.id) && /^[a-z_]+$/.test(kind)
      ? [kind.replaceAll('_', ' ') + ' · ' + citation.id + (where ? ' · ' + where : '')] : [];
  });
  return { ...address, status, title: string(record.title) || RECORD_CLASSES.find(([key]) => key === address.ref.class)![1],
    owner: owner || undefined, location: locator(record.locator, project), citations: citationLocators };
}

export async function browseRecords(project: KnownSpace, filters: RecordFilters, cursor?: string): Promise<RecordBrowsePage> {
  const indexes = project.members.filter(member => member.roots.length).map(member => member.id);
  const selection = projectSelection(project, indexes);
  const input: ProjectWorkList = { view: 'project_list', project_id: project.id, ...filters, cursor };
  const method = body.searchCall('read_work', input, 'full');
  const request = { selection, method };
  const answer = await callProject(project.id, 'search.call', request);
  if (answer.kind === 'failed') throw new ListRefused(answer.envelope.error.code);
  const reply = browserResult(answer);
  const packet = searchBody(reply), page = fields(packet.result);
  if (fields(fields(reply).result).isError === true || packet.schema !== 'airk.workbench.read-work-list/2') {
    throw new ListRefused('The service refused this saved-record list.');
  }
  if (page.reason === 'cursor_expired') throw Error('This continuation expired. Reload the first page.');
  if (page.reason === 'byte_limit') throw new ListRefused('A saved record exceeds the response size limit.');
  if (page.project_id !== project.id || page.disclosure !== 'titles_only' || !Array.isArray(page.records)
      || page.records.length > 50 || (page.next_cursor !== null && (typeof page.next_cursor !== 'string'
        || !page.next_cursor || page.next_cursor.length > 4096 || page.next_cursor === cursor))) {
    throw Error('The service returned an invalid saved-record list.');
  }

  const rows = page.records.map((raw): ListedRecord => {
    const item = fields(raw);
    if (item.status === 'omitted' && Object.keys(item).length === 2
        && (item.reason === 'outside_scope' || item.reason === 'scope_unverifiable')) {
      return { kind: 'omission', reason: item.reason };
    }
    const address = recordAddress({ indexId: item.index_id, ref: item.ref }, project);
    const record = fields(item.record);
    if (item.status !== 'found' || !address || !string(record.title) || record.full_text !== null) {
      throw Error('The service returned an invalid saved-record row.');
    }
    return { kind: 'record', record: recordDisplay(address, record, project, 'found', string(item.owner)) };
  });
  return { rows, next: page.next_cursor, retained: { request, response: reply } };
}

/** Resolve an address from native, project-admitted title pages. No browser history is authority. */
export async function findBookmarkedRecord(project: KnownSpace, id: string, current: () => boolean,
  firstPage?: (page: RecordBrowsePage) => void): Promise<RecordDisplay | undefined> {
  const seen = new Set<string>();
  let cursor: string | undefined;
  let match: RecordDisplay | undefined;
  do {
    if (!current()) return;
    const page = await browseRecords(project, {}, cursor);
    if (!current()) return;
    if (!cursor) firstPage?.(page);
    for (const row of page.rows) {
      if (row.kind !== 'record' || row.record.ref.id !== id) continue;
      if (match && (match.indexId !== row.record.indexId || match.ref.class !== row.record.ref.class)) {
        throw Error('More than one record has this address. Open the record by its title in Records.');
      }
      match = row.record;
    }
    cursor = page.next ?? undefined;
    if (cursor) {
      if (seen.has(cursor) || seen.size >= 100) throw Error('AIRK could not finish checking this address. Open Records to look for the title.');
      seen.add(cursor);
    }
  } while (cursor);
  return match;
}

const FOLDER_ONLY = 'folder only ';
/**
 * The decisions saved under one folder. A decision can cite sources in several folders, and AIRK omits it from a list
 * that does not cover them all. So this asks for every folder that the project can read and keeps the rows of the chosen one.
 * If AIRK refuses that list, it asks for the chosen folder alone and marks the page `limited`.
 */
export async function savedDecisions(project: KnownSpace, index: string, cursor?: string) {
  const readable = composerIndexes(project);
  const read = (members: typeof readable, after?: string) => browseRecords({ ...project, members }, { classes: ['review_note'] }, after);
  const chosen = readable.filter(member => member.id === index);
  let limited = cursor?.startsWith(FOLDER_ONLY) ?? false, page: RecordBrowsePage;
  if (limited) page = await read(chosen, cursor!.slice(FOLDER_ONLY.length));
  else try {
    page = await read(readable, cursor);
  } catch (error) {
    if (cursor || readable.length < 2 || !(error instanceof ListRefused)) throw error;
    page = await read(chosen);
    limited = true;
  }
  return {
    limited, technical: page.retained, next: page.next && limited ? FOLDER_ONLY + page.next : page.next,
    // AIRK does not say which folder an omitted record has, so each one counts.
    omitted: page.rows.filter(row => row.kind === 'omission').length,
    rows: page.rows.flatMap(row => row.kind === 'record' && row.record.indexId === index
      ? [{ id: row.record.ref.id, title: row.record.title }] : []),
  };
}

/** Only an explicit request for one selected record invokes this function. */
export async function readRecordBody(project: KnownSpace, address: RecordAddress,
  retain?: (page: WorkbenchExportPage) => void): Promise<Record<string, unknown> | null> {
  const { indexId, ref } = address;
  projectSelection(project, [indexId]);
  const request: RecordDetailsRequest = { index_id: indexId, ref };
  const reply = browserResult(await callProject(project.id, 'workbench.record.details', request));
  const page = workPage(reply, ref, 'full_text');
  if (page.status === 'expired' || page.status === 'not_found') return null;
  const saved = fields(fields(fields(page.record).full_text).body);
  if (page.status !== 'found' || saved.class !== ref.class) throw Error('The service returned details for a different record.');
  retain?.({ request, response: reply });
  return saved;
}

export async function readRecordDetails(project: KnownSpace, address: RecordAddress,
  retain?: (page: WorkbenchExportPage) => void): Promise<string | null> {
  const saved = await readRecordBody(project, address, retain);
  if (!saved) return null;
  if (address.ref.class === 'saved_query' || address.ref.class === 'reusable_read_plan') {
    return JSON.stringify(saved.recipe, null, 2);
  }
  if (address.ref.class === 'change_report' || address.ref.class === 'activity') return JSON.stringify(saved, null, 2);
  const prose = address.ref.class === 'selected_evidence' ? saved.excerpt : saved.text;
  if (prose === null || typeof prose === 'string') return prose;
  throw Error('The service returned invalid saved record text.');
}
