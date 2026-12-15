// SPDX-License-Identifier: Apache-2.0
// The saved decisions of one folder in a project.
import { ToolCallError, type ToolTransport } from './airkctl/tools';
import { evidencePayload } from './workbench/evidenceReads';
import { FOLDER_ONLY, LIST_CURSOR_BYTES, type ReviewListResult } from './workbench/reviewIntents';

class ListRefused extends Error {}

const record = (value: unknown): Record<string, unknown> =>
    value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};

/**
 * AIRK leaves a decision out of a list that does not cover every folder it cites. So this asks for all of `readable`
 * and keeps the rows of the chosen folder. If AIRK refuses that list, it asks for the chosen folder alone and marks the
 * result `limited`.
 */
export async function savedDecisions(transportFor: (indexes: readonly string[]) => ToolTransport, project: string,
    index: string, readable: readonly string[], cursor?: string): Promise<ReviewListResult> {
    async function read(indexes: readonly string[], after?: string) {
        const request = { name: 'read_work', arguments: { view: 'project_list', project_id: project, classes: ['review_note'],
            cursor: after, index_ids: [...indexes], project_ids: [project], response_mode: 'full' } };
        const transport = transportFor(indexes);
        try {
            const response = await transport.request('tools/call', request, 30_000).catch(error => {
                if (error instanceof ToolCallError && error.result?.class === 'refused') throw new ListRefused(error.message);
                throw error;
            });
            const packet = record(evidencePayload(response)), page = record(packet.result), next = page.next_cursor;
            if (record(response).isError === true || packet.error) throw new ListRefused('AIRK refused the list.');
            if (packet.schema !== 'airk.workbench.read-work-list/2' || page.project_id !== project
                || page.disclosure !== 'titles_only' || !Array.isArray(page.records) || page.records.length > 50
                || (next !== null && (typeof next !== 'string' || !next || next === after || Buffer.byteLength(next) > LIST_CURSOR_BYTES))) {
                throw Error('The service returned an invalid saved-decision list.');
            }
            return { request, response, next, records: page.records.map(record) };
        } finally { transport.close(); }
    }
    let limited = cursor?.startsWith(FOLDER_ONLY) ?? false, page;
    if (limited) page = await read([index], cursor!.slice(FOLDER_ONLY.length));
    else try {
        page = await read(readable, cursor);
    } catch (error) {
        if (cursor || readable.length < 2 || !(error instanceof ListRefused)) throw error;
        page = await read([index]);
        limited = true;
    }
    let omitted = 0;
    const rows = page.records.flatMap(item => {
        if (item.status === 'omitted' && (item.reason === 'outside_scope' || item.reason === 'scope_unverifiable')) {
            if (typeof item.index_id !== 'string' || item.index_id === index) omitted++;
            return [];
        }
        const ref = record(item.ref), note = record(item.record);
        if (item.status !== 'found' || typeof item.index_id !== 'string' || ref.class !== 'review_note'
            || typeof ref.id !== 'string' || !/^[0-9a-f]{32}$/.test(ref.id) || !/[1-9a-f]/.test(ref.id)
            || typeof note.title !== 'string' || !note.title || note.full_text !== null) throw Error('AIRK returned an invalid saved decision.');
        return item.index_id === index ? [{ id: ref.id, title: note.title }] : [];
    });
    return { rows, omitted, limited, next: page.next && limited ? FOLDER_ONLY + page.next : page.next,
        technical: { request: page.request, response: page.response } };
}
