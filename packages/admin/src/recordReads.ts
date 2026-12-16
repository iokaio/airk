// SPDX-License-Identifier: Apache-2.0
import type { WorkbenchExportPage, WorkReadClass, WorkReadRef } from '../../contracts-gen/i3';
import type { ProjectWorkList, ProjectWorkOmission } from '../../contracts-gen/workbench_reads';
import type { ContextItem } from '../../ui/src/workbench/composeDraft';
import { recordId } from '../../ui/src/workbench/disposition';
import { array, fields, relativePath, string } from '../../ui/src/workbench/search';
import type { ProjectSpace } from './projectSpace';
import { searchBody } from '../../ui/src/workbench/search';

export type RecordRead = (project: KnownSpace, indexes: string[], tool: string, args: Record<string, unknown>) => Promise<WorkbenchExportPage>;

export class ListRefused extends Error {}

export const RECORD_CLASSES = [
  ['decision', 'Decision'], ['brief', 'Brief'], ['review_note', 'Review note'],
  ['selected_evidence', 'Selected evidence'], ['change_report', 'Change report'],
  ['activity', 'Activity'], ['saved_query', 'Saved query'],
  ['reusable_read_plan', 'Reusable read plan'],
] as const satisfies readonly (readonly [WorkReadClass, string])[];
export type KnownSpace = Exclude<ProjectSpace, { state: 'not_found' }>;
type Admission = Pick<KnownSpace, 'id' | 'namespace'> & { binding?: string; members: readonly {
  id: string; state?: string; roots: readonly { id: string; path: string; missing: boolean }[];
}[] };

/** Retained results may include citations from any folder admitted to the read. A newer catalog with the same folders admits the same. */
export function recordScope(project: Admission) {
  const members = project.members.map(member => JSON.stringify([member.id, member.state,
    member.roots.map(root => JSON.stringify([root.id, root.path, root.missing])).sort()])).sort();
  return JSON.stringify([project.id, project.namespace, project.binding, members]);
}

export function admittedReviewItems(project: Admission, items: readonly ContextItem[]) {
  const admitted = items.filter(({ evidence: { origin } }) => 'index_id' in origin &&
    project.members.some(member => member.id === origin.index_id && (member.state ?? 'catalogued') === 'catalogued'
      && member.roots.some(root => root.id === origin.source_root_id && !root.missing)));
  return admitted.length === items.length ? items : admitted;
}

export type RecordAddress = { indexId: string; ref: WorkReadRef };
export type RecordDisplay = RecordAddress & { title: string; owner?: string; status: 'found' | 'expired' | 'not_found';
  location?: string; citations: string[]; savedAt?: number };
export type RecordSummary = RecordDisplay & { retained: WorkbenchExportPage };
type ListedRecord = { kind: 'record'; record: RecordDisplay } | { kind: 'omission'; reason: ProjectWorkOmission };
export type RecordFilters = Pick<ProjectWorkList, 'classes' | 'retention'>;
export type RecordBrowsePage = { rows: ListedRecord[]; next: string | null; retained: WorkbenchExportPage };

export function recordAddress(value: unknown, project: KnownSpace): RecordAddress | undefined {
  const address = fields(value), ref = fields(address.ref), indexId = string(address.indexId);
  const recordClass = RECORD_CLASSES.find(([key]) => key === ref.class)?.[0];
  if (!recordClass || !recordId(ref.id) || !project.members.some(member => member.id === indexId && member.roots.length)) return undefined;
  return { indexId, ref: { class: recordClass, id: ref.id } };
}

export function workPage(value: unknown, ref: WorkReadRef, disclosure: 'titles_only' | 'full_text') {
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

/** When a record was saved. Only a reply with the full text has it. */
export function savedAt(record: unknown): number | undefined {
  const value = fields(fields(record).full_text).saved_at_ms;
  return typeof value === 'number' && Number.isSafeInteger(value) && value > 0 && value <= 8.64e15 ? value : undefined;
}

export function recordDisplay(address: RecordAddress, record: Record<string, unknown>, project: KnownSpace,
  status: RecordDisplay['status'], owner: string): RecordDisplay {
  const citationLocators = array(record.citations).flatMap(rawCitation => {
    const citation = fields(fields(rawCitation).reference);
    const where = locator(citation.locator, project);
    const kind = string(citation.class);
    return recordId(citation.id) && /^[a-z_]+$/.test(kind)
      ? [kind.replaceAll('_', ' ') + ' · ' + citation.id + (where ? ' · ' + where : '')] : [];
  });
  return { ...address, status, title: string(record.title) || RECORD_CLASSES.find(([key]) => key === address.ref.class)![1],
    owner: owner || undefined, location: locator(record.locator, project), citations: citationLocators, savedAt: savedAt(record) };
}

export async function readRecordsPage(project: KnownSpace, filters: RecordFilters, cursor: string | undefined,
  read: RecordRead, disclosure: 'titles_only' | 'full_text' = 'titles_only'): Promise<RecordBrowsePage> {
  const indexes = project.members.filter(member => member.roots.length).map(member => member.id);
  const input: ProjectWorkList = { view: 'project_list', project_id: project.id, ...filters, cursor };
  const retained = await read(project, indexes, 'read_work', input);
  const packet = searchBody(retained.response), page = fields(packet.result);
  if (fields(fields(retained.response).result ?? retained.response).isError === true || packet.schema !== 'airk.workbench.read-work-list/2') {
    throw new ListRefused('The service refused this saved-record list.');
  }
  if (page.reason === 'cursor_expired') throw Error('This continuation expired. Reload the first page.');
  if (page.reason === 'byte_limit') throw new ListRefused('A saved record exceeds the response size limit.');
  if (page.project_id !== project.id || page.disclosure !== disclosure || !Array.isArray(page.records)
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
    if (item.status !== 'found' || !address || !string(record.title) || (disclosure === 'titles_only' && record.full_text !== null)) {
      throw Error('The service returned an invalid saved-record row.');
    }
    return { kind: 'record', record: recordDisplay(address, record, project, 'found', string(item.owner)) };
  });
  return { rows, next: page.next_cursor, retained };
}

/** Only an explicit request for one selected record invokes this function. */
export async function readSelectedRecord(address: RecordAddress,
  retain: ((page: WorkbenchExportPage) => void) | undefined, read: (address: RecordAddress) => Promise<WorkbenchExportPage>): Promise<Record<string, unknown> | null> {
  const { ref } = address;
  const retained = await read(address);
  const page = workPage(searchBody(retained.response), ref, 'full_text');
  if (page.status === 'expired' || page.status === 'not_found') return null;
  const saved = fields(fields(fields(page.record).full_text).body);
  if (page.status !== 'found' || saved.class !== ref.class) throw Error('The service returned details for a different record.');
  retain?.(retained);
  return saved;
}


/** Resolve an address from native, project-admitted title pages. No browser history is authority. */
export async function findListedRecord(read: (cursor?: string) => Promise<RecordBrowsePage>, id: string, current: () => boolean,
  firstPage?: (page: RecordBrowsePage) => void): Promise<RecordDisplay | undefined> {
  const seen = new Set<string>();
  let cursor: string | undefined;
  let match: RecordDisplay | undefined;
  do {
    if (!current()) return;
    const page = await read(cursor);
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
