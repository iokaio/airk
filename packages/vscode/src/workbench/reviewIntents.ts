// SPDX-License-Identifier: Apache-2.0
import type { Disposition } from '../generated/i2';

export interface ReviewProject {
    id: string;
    name: string;
    binding: string;
    namespace: string;
    revision: number;
    members: {id: string; name: string; roots: {id: string; path: string; missing: boolean}[]}[];
}

export type CaseInputs = {
    source: string; build: string; fixture: string; present: string; absent: string;
};

export type ReviewIntent =
    | { action: 'save'; disposition: Disposition; author: string; text: string; items: string[] }
    | { action: 'reopen' | 'reopen_case' }
    | { action: 'read_detail' | 'read_case_detail' | 'open_source'; record: string }
    | { action: 'read_case_run'; run: string }
    | { action: 'qualify_case'; run: string; inputs: CaseInputs }
    | { action: 'accept_case'; run: string; inputs: CaseInputs; author: string; text: string };

export interface ReviewMessage {
    type: 'review.call'; ticket: string; scope: string; project: string; index: string; id: string; intent: ReviewIntent;
}

export type ReviewListMessage = Pick<ReviewMessage, 'ticket' | 'scope' | 'project' | 'index'> & { type: 'review.list'; cursor?: string };
export const LIST_CURSOR_BYTES = 4096;
/** Marks the next page of a list that covers the chosen folder alone. */
export const FOLDER_ONLY = 'folder-only:';
export type ReviewListResult = { rows: { id: string; title: string }[]; next: string | null; omitted: number; limited: boolean; technical: unknown };

const object = (value: unknown): Record<string, unknown> | undefined =>
    value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
const keys = (row: Record<string, unknown>, names: string[]) =>
    Object.keys(row).length === names.length && names.every(name => Object.hasOwn(row, name));
const id = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{32}$/.test(value) && /[1-9a-f]/.test(value);
const sha = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);
const textField = (value: unknown, bytes: number): value is string =>
    typeof value === 'string' && value.length <= bytes && !!value.trim() && new TextEncoder().encode(value).length <= bytes;
// The I2 framing owner checks the full encoded native request against the same ceiling.
const frameBytes=192 * 1024;
const dispositions: readonly Disposition[] = ['request_owner_approval', 'offer_patch', 'hold_sign_off', 'accept_wording'];

function caseInputs(value: unknown): CaseInputs | undefined {
    const row = object(value);
    if (!row || !keys(row, ['source','build','fixture','present','absent']) || !id(row.source) || !sha(row.build)
        || !sha(row.fixture) || !sha(row.present) || !sha(row.absent) || row.present === row.absent) return;
    return {source:row.source, build:row.build, fixture:row.fixture, present:row.present, absent:row.absent};
}

function reviewIntent(value: unknown): ReviewIntent | undefined {
    const row = object(value);
    if (!row) return;
    switch (row.action) {
        case 'save':
            if (!keys(row, ['action','disposition','author','text','items']) || !dispositions.includes(row.disposition as Disposition)
                || !textField(row.author, frameBytes) || !textField(row.text, frameBytes) || !Array.isArray(row.items)
                || row.items.length > 64 || !row.items.every(id) || new Set(row.items).size !== row.items.length) return;
            return {action:row.action, disposition:row.disposition as Disposition, author:row.author, text:row.text, items:row.items};
        case 'reopen': case 'reopen_case':
            if (keys(row,['action'])) return {action:row.action};
            return;
        case 'read_detail': case 'read_case_detail': case 'open_source':
            if (keys(row,['action','record']) && id(row.record)) return {action:row.action, record:row.record};
            return;
        case 'read_case_run':
            if (keys(row,['action','run']) && id(row.run)) return {action:row.action, run:row.run};
            return;
        case 'qualify_case': case 'accept_case': {
            const save = row.action === 'accept_case';
            if (!keys(row,['action','run','inputs',...(save ? ['author','text'] : [])]) || !id(row.run)) return;
            const inputs = caseInputs(row.inputs);
            if (!inputs) return;
            if (row.action === 'qualify_case') return {action:row.action, run:row.run, inputs};
            if (textField(row.author,frameBytes) && textField(row.text,frameBytes)) {
                return {action:row.action, run:row.run, inputs, author:row.author, text:row.text};
            }
        }
    }
}

export function parseReviewListMessage(row: Record<string, unknown>): ReviewListMessage | undefined {
    if (row.type !== 'review.list' || !id(row.ticket) || !sha(row.scope)
        || typeof row.project !== 'string' || !/^prj_[a-f0-9]{32}$/.test(row.project)
        || typeof row.index !== 'string' || !/^idx_[a-f0-9]{32}$/.test(row.index)
        || !keys(row, ['type', 'ticket', 'scope', 'project', 'index', ...(Object.hasOwn(row, 'cursor') ? ['cursor'] : [])])
        || Object.hasOwn(row, 'cursor') && !(typeof row.cursor === 'string' && textField(row.cursor, LIST_CURSOR_BYTES + (row.cursor.startsWith(FOLDER_ONLY) ? FOLDER_ONLY.length : 0)))) return;
    return { type: row.type, ticket: row.ticket, scope: row.scope, project: row.project, index: row.index,
        ...(typeof row.cursor === 'string' && { cursor: row.cursor }) };
}

export function parseReviewMessage(row: Record<string, unknown>): ReviewMessage | undefined {
    if (!keys(row,['type','ticket','scope','project','index','id','intent']) || row.type !== 'review.call'
        || !id(row.ticket) || !id(row.id) || !sha(row.scope)
        || typeof row.project !== 'string' || !/^prj_[a-f0-9]{32}$/.test(row.project)
        || typeof row.index !== 'string' || !/^idx_[a-f0-9]{32}$/.test(row.index)) return;
    const intent = reviewIntent(row.intent);
    if (!intent) return;
    const message:ReviewMessage={type:row.type,ticket:row.ticket,scope:row.scope,project:row.project,index:row.index,id:row.id,intent};
    if (new TextEncoder().encode(JSON.stringify(message)).length<=frameBytes) return message;
}
