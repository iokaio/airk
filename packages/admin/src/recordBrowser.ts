// SPDX-License-Identifier: Apache-2.0
import type { RecordDetailsRequest, WorkbenchExportPage } from '../../contracts-gen/i3';
import type { ReadWork } from '../../contracts-gen/workbench_reads';
import { callProject } from './api';
import { body } from './operations';
import { ProjectRefusal, selectionCall } from './projectScope';
import { browserResult, composerIndexes, projectSelection } from './projectSpace';
import { fields, string } from '../../ui/src/workbench/search';
import { searchBody } from './searchScope';

import { findListedRecord, ListRefused, readRecordsPage, readSelectedRecord, recordDisplay, workPage, type KnownSpace, type RecordAddress, type RecordBrowsePage, type RecordDisplay, type RecordFilters, type RecordRead, type RecordSummary } from './recordReads';
export { RECORD_CLASSES, recordAddress } from './recordReads';
export type { KnownSpace, RecordAddress, RecordBrowsePage, RecordDisplay, RecordRead } from './recordReads';

export const readBrowserRecordTool: RecordRead = async (project, indexes, tool, args) => {
  const method = body.searchCall(tool, args, 'full'), list = tool === 'read_work' && args.view === 'project_list';
  const { selection, reply } = await selectionCall(projectSelection(project, indexes), selection =>
    callProject(project.id, 'search.call', { selection, method })).catch(error => {
    // The same code also refuses a list that covers a folder without whole-folder access.
    throw list && error instanceof ProjectRefusal && (error.found === 'unchanged' || error.found === 'repeated') && error.code ? new ListRefused(error.code) : error;
  });
  if (list && reply.kind === 'failed') throw new ListRefused(reply.envelope.error.code);
  return { request: { selection, method }, response: browserResult(reply) };
};

export function browseRecords(project: KnownSpace, filters: RecordFilters, cursor?: string): Promise<RecordBrowsePage> {
  return readRecordsPage(project, filters, cursor, readBrowserRecordTool);
}

export async function readRecordSummary(project: KnownSpace, address: RecordAddress): Promise<RecordSummary> {
  const { indexId, ref } = address;
  const input: ReadWork = { ref, view: 'detail' };
  const method = body.searchCall('read_work', input, 'full');
  const { selection, reply: answer } = await selectionCall(projectSelection(project, [indexId]), selection =>
    callProject(project.id, 'search.call', { selection, method }));
  const reply = browserResult(answer);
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

export function findBookmarkedRecord(project: KnownSpace, id: string, current: () => boolean,
  firstPage?: (page: RecordBrowsePage) => void): Promise<RecordDisplay | undefined> {
  return findListedRecord(cursor => browseRecords(project, {}, cursor), id, current, firstPage);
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
      ? [{ id: row.record.ref.id, title: row.record.title, savedAt: row.record.savedAt }] : []),
  };
}

/** Only an explicit request for one selected record invokes this function. */
export function readRecordBody(project: KnownSpace, address: RecordAddress,
  retain?: (page: WorkbenchExportPage) => void): Promise<Record<string, unknown> | null> {
  return readSelectedRecord(address, retain, async ({indexId, ref}) => {
    projectSelection(project, [indexId]);
    const request: RecordDetailsRequest = { index_id: indexId, ref };
    const response = browserResult(await callProject(project.id, 'workbench.record.details', request));
    return { request, response };
  });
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
