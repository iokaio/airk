// SPDX-License-Identifier: Apache-2.0
import type { WorkReadClass, WorkbenchExportRequest } from './generated/i3';

const classes: readonly WorkReadClass[] = ['decision', 'brief', 'review_note', 'selected_evidence', 'change_report',
    'activity', 'saved_query', 'reusable_read_plan'];
const recordId = (value: unknown): value is string =>
    typeof value === 'string' && /^[a-f0-9]{32}$/.test(value) && /[1-9a-f]/.test(value);
const cursor = (value: unknown) => value === undefined ||
    (typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 4096);
const fields = (value: unknown): Record<string, unknown> =>
    value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};

export const roleReviews = ['review-architecture', 'review-change', 'review-case', 'review-wording'] as const;
export type RoleReview = typeof roleReviews[number];

export type TransferAddress = { index: string; id: string; class: WorkReadClass };
export type ImportIntent =
    | { type: 'records.import.preview'; index: string; bundle: string; classes: ('saved_query' | 'reusable_read_plan')[] }
    | { type: 'records.import.apply' | 'records.import.check' | 'records.import.cancel'; index: string };
export type RecordActionMessage = {
    ticket: string; project: string; scope: string;
} & (
    | { type: 'records.copy'; exportRequest: WorkbenchExportRequest }
    | { type: 'records.preview' | 'records.save'; record: TransferAddress }
    | { type: 'records.recipes' | 'records.cancel-transfer' | 'records.dismiss-transfer' }
    | ImportIntent
);

export function parseRecordAction(row: Record<string, unknown>): RecordActionMessage | undefined {
    if (!recordId(row.ticket) || typeof row.scope !== 'string' || !/^[a-f0-9]{64}$/.test(row.scope)
        || typeof row.project !== 'string' || !/^prj_[a-f0-9]{32}$/.test(row.project)) return;
    const base = { ticket: row.ticket, project: row.project, scope: row.scope };
    switch (row.type) {
        case 'records.import.preview': {
            if (Object.keys(row).length !== 7 || typeof row.index !== 'string' || !/^idx_[a-f0-9]{32}$/.test(row.index)
                || typeof row.bundle !== 'string' || new TextEncoder().encode(row.bundle).length > 60 * 1024
                || !Array.isArray(row.classes) || row.classes.length < 1 || row.classes.length > 2
                || new Set(row.classes).size !== row.classes.length
                || !row.classes.every(kind => kind === 'saved_query' || kind === 'reusable_read_plan')) return;
            return { ...base, type: row.type, index: row.index, bundle: row.bundle, classes: row.classes };
        }
        case 'records.import.apply': case 'records.import.check': case 'records.import.cancel':
            if (Object.keys(row).length === 5 && typeof row.index === 'string' && /^idx_[a-f0-9]{32}$/.test(row.index))
                return { ...base, type: row.type, index: row.index };
            break;
        case 'records.recipes': case 'records.cancel-transfer': case 'records.dismiss-transfer':
            if (Object.keys(row).length === 4) return { ...base, type: row.type };
            break;
        case 'records.preview': case 'records.save': {
            const record = fields(row.record);
            if (Object.keys(row).length === 5 && Object.keys(record).length === 3 && recordId(record.id)
                && typeof record.index === 'string' && /^idx_[a-f0-9]{32}$/.test(record.index)
                && classes.includes(record.class as WorkReadClass)) {
                return { ...base, type: row.type, record: { index: record.index, id: record.id, class: record.class as WorkReadClass } };
            }
            break;
        }
        case 'records.copy': {
            const request = fields(row.exportRequest), selection = fields(request.selection);
            if (Object.keys(row).length === 5 && request.schema === 'airk.workbench.export-request/1' && request.kind === 'records'
                && request.format === 'json' && selection.mode === 'subset' && selection.filter === ''
                && Array.isArray(selection.rows) && selection.rows.length <= 50
                && selection.rows.every(id => typeof id === 'string' && /^0:\/result\/records\/(?:[0-9]|[1-4][0-9])$/.test(id))
                && Array.isArray(request.pages) && request.pages.length === 1
                && new TextEncoder().encode(JSON.stringify(request)).length <= 1024 * 1024) {
                return { ...base, type: row.type, exportRequest: request as unknown as WorkbenchExportRequest };
            }
        }
    }
}

export interface RecordReadMessage {
    type: 'records.read';
    ticket: string;
    project: string;
    scope: string;
    indexes: string[];
    tool: 'read_work' | 'trail_query' | 'workbench_trail_sessions';
    args: Record<string, unknown>;
}

export function parseRecordRead(row: Record<string, unknown>): RecordReadMessage | undefined {
    if (Object.keys(row).length !== 7 || !recordId(row.ticket)
        || typeof row.scope !== 'string' || !/^[a-f0-9]{64}$/.test(row.scope)
        || typeof row.project !== 'string' || !/^prj_[a-f0-9]{32}$/.test(row.project)
        || !Array.isArray(row.indexes) || row.indexes.length < 1 || row.indexes.length > 32
        || !row.indexes.every(index => typeof index === 'string' && /^idx_[a-f0-9]{32}$/.test(index))
        || new Set(row.indexes).size !== row.indexes.length) return;
    const args = fields(row.args);
    const admitted = (keys: string[]) => Object.keys(args).every(key => keys.includes(key));
    const recordClass = (value: unknown) => classes.includes(value as WorkReadClass);
    switch (row.tool) {
        case 'read_work': {
            if (args.view === 'project_list') {
                if (!admitted(['view', 'project_id', 'classes', 'retention', 'cursor']) ||
                    args.project_id !== row.project || !cursor(args.cursor)
                    || (args.classes !== undefined && (!Array.isArray(args.classes) || args.classes.length !== 1 || !recordClass(args.classes[0])))
                    || (args.retention !== undefined && args.retention !== 'days_90' && args.retention !== 'until_removed')) return;
            } else {
                const ref = fields(args.ref);
                if (args.view !== 'detail' || !admitted(['view', 'ref']) || row.indexes.length !== 1
                    || Object.keys(ref).length !== 2 || !recordClass(ref.class) || !recordId(ref.id)) return;
            }
            break;
        }
        case 'trail_query':
            if (!admitted(['session', 'recording_index', 'capture', 'cursor', 'limit', 'kinds'])
                || !recordId(args.session) || !row.indexes.includes(args.recording_index) || args.capture !== 'outline'
                || !cursor(args.cursor) || (args.limit !== undefined && args.limit !== 1)
                || (args.kinds !== undefined && (!Array.isArray(args.kinds) || args.kinds.length !== 1 || args.kinds[0] !== 'case_witness'))) return;
            break;
        case 'workbench_trail_sessions':
            if (!admitted(['after']) || row.indexes.length !== 1 || (args.after !== undefined && !recordId(args.after))) return;
            break;
        default: return;
    }
    return { type: 'records.read', ticket: row.ticket, project: row.project, scope: row.scope,
        indexes: row.indexes, tool: row.tool, args };
}
