// SPDX-License-Identifier: Apache-2.0
import type { RecordDetailsRequest, WorkbenchExportPage, WorkReadClass, WorkReadRef } from '../../contracts-gen/i3';
import type { ReadWork } from '../../contracts-gen/workbench_reads';
import { callProject } from './api';
import { body } from './operations';
import { recordId } from './browserRoutes';
import { browserResult, projectSelection, type ProjectSpace } from './projectSpace';
import { array, fields, relativePath, string } from '../../ui/src/workbench/search';
import { searchBody } from './SearchScreen';

export const RECORD_CLASSES = [
  ['decision', 'Decision'], ['brief', 'Brief'], ['review_note', 'Review note'],
  ['selected_evidence', 'Selected evidence'], ['saved_query', 'Saved query'],
  ['reusable_read_plan', 'Reusable read plan'],
] as const satisfies readonly (readonly [WorkReadClass, string])[];
export type KnownSpace = Exclude<ProjectSpace, { state: 'not_found' }>;
export type RecordAddress = { indexId: string; ref: WorkReadRef };
export type RecordSummary = RecordAddress & { title: string; owner?: string; status: 'found' | 'expired' | 'not_found';
  location?: string; citations: string[]; retained: WorkbenchExportPage };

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
  const citationLocators = array(record.citations).flatMap(rawCitation => {
    const citation = fields(fields(rawCitation).reference);
    const where = locator(citation.locator, project);
    const kind = string(citation.class);
    return recordId(citation.id) && /^[a-z_]+$/.test(kind)
      ? [kind.replaceAll('_', ' ') + ' · ' + citation.id + (where ? ' · ' + where : '')] : [];
  });
  return { ...address, status, title: string(record.title) || RECORD_CLASSES.find(([key]) => key === ref.class)![1],
    owner: string(record.decision_owner) || undefined, location: locator(record.locator, project), citations: citationLocators,
    retained: { request: { selection, method }, response: reply } };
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
  const prose = address.ref.class === 'selected_evidence' ? saved.excerpt : saved.text;
  if (prose === null || typeof prose === 'string') return prose;
  throw Error('The service returned invalid saved record text.');
}
