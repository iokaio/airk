// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import type { Airkctl } from './airkctl';
import { AirkctlToolSession } from './airkctl/tools';
import type { AirkctlSession } from './airkctl/session';
import type { WindowSelection } from './generated/i2';
import type { WorkbenchExportPage } from './generated/i3';
import type { ImportIntent, RecordReadMessage, TransferAddress } from './workbenchRecordIntents';
import { withheldCitationOrdinals } from './workbench/searchProjection';
import type { ReviewProject } from './workbench/reviewIntents';
import type { RecipeImportRequest } from './workbenchRecipes';

const fields = (value: unknown): Record<string, unknown> =>
    value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};

export async function readProjectRecords(session: AirkctlSession, message: RecordReadMessage, project: ReviewProject,
    selection: WindowSelection, liveScope: () => unknown, current: () => boolean): Promise<WorkbenchExportPage> {
    const readable = project.members.filter(member => member.roots.length).map(member => member.id);
    const wholeProjectRead = message.args.view === 'project_list' || message.tool === 'trail_query';
    if (!current() || selection.namespace !== project.namespace || selection.expected_catalog_revision !== project.revision
        || !selection.project_ids.includes(project.id)
        || !message.indexes.every(index => readable.includes(index) && selection.index_ids.includes(index))
        || (wholeProjectRead && message.indexes.length !== readable.length)) {
        throw Error('The project folders changed. Choose a project and try again.');
    }
    const transport = new AirkctlToolSession(session, { window: true, requireWindowScope: selection }, {
        windowReadScope: () => current() ? liveScope() : undefined,
    });
    const request = { name: message.tool, arguments: { ...message.args, index_ids: message.indexes,
        project_ids: [project.id], response_mode: 'full' } };
    try {
        const response = await transport.request('tools/call', request, 30000);
        if (!current()) throw Error('The project folders changed. Try again.');
        return { request, response };
    } finally {
        transport.close();
    }
}

// The owner transfer accepts the one current project selection. Keep the
// reviewed snapshot in the extension so the page cannot substitute a record.
export class RecordTransfers {
    private reviewed?: { key: string; snapshot: string };
    private generation = 0;

    async run(airkctl: Pick<Airkctl, 'oneShotJson'>, address: TransferAddress, save: boolean,
        project: ReviewProject, selection: WindowSelection, visible: () => boolean): Promise<unknown> {
        const ticket = ++this.generation;
        const current = () => visible() && ticket === this.generation;
        if (!current() || selection.project_ids.length !== 1 || selection.project_ids[0] !== project.id
            || !project.members.some(member => member.id === address.index && member.roots.length)
            || selection.index_ids.length !== project.members.length) {
            throw Error('Choose this project and its folders before exporting the record.');
        }
        const scope = { project: project.id, selection };
        const key = JSON.stringify([project.binding, scope, address]);
        const owner = async (request: object) => {
            if (!current()) throw Error('The project changed. Review the record again.');
            return fields(await airkctl.oneShotJson(['records', 'owner'], {
                input: JSON.stringify({ action: 'project_transfer', scope, request }),
            }));
        };
        if (save) {
            const review = this.reviewed;
            this.reviewed = undefined;
            if (review?.key !== key) throw Error('Review this record before saving it.');
            const target = await vscode.window.showSaveDialog({ title: 'Save Workbench record', filters: { JSON: ['json'] } });
            if (!target) return null;
            if (target.scheme !== 'file') throw Error('Choose a local file for this record.');
            const receipt = await owner({ operation: 'export', classes: [address.class], output: target.fsPath,
                record: { index_id: address.index, id: address.id, class: address.class, kind: 'record', snapshot: review.snapshot } });
            if (receipt.status !== 'exported') throw Error('AIRK could not confirm the export.');
            return target.fsPath;
        }
        this.reviewed = undefined;
        const preview = await owner({ operation: 'preview_export', class: address.class });
        if (!current()) throw Error('The project changed. Review the record again.');
        if (preview.status !== 'previewed' || !Array.isArray(preview.items)) throw Error('AIRK could not review the record export.');
        const rows = preview.items.map(fields).filter(row => row.id === address.id && row.index_id === address.index
            && row.class === address.class && row.kind === 'record');
        const row = rows[0];
        if (rows.length !== 1 || typeof row.snapshot !== 'string' || !/^[a-f0-9]{64}$/.test(row.snapshot))
            throw Error('This record is unavailable for export in the current folders.');
        const omitted = withheldCitationOrdinals(row.citation_omission);
        this.reviewed = { key, snapshot: row.snapshot };
        return { title: typeof row.title === 'string' ? row.title : '', omitted };
    }

    clear(): void { this.generation++; this.reviewed = undefined; }
}

type ImportPreview = Extract<RecipeImportRequest, { operation: 'preview_bundle' }>;
export class RecordImports {
    private reviewed?: { key: string; request: ImportPreview; token: string; hasNew: boolean; unconfirmed: boolean };
    private busy = false;
    private canceled = false;

    async run(message: ImportIntent, project: ReviewProject, selection: WindowSelection, current: () => boolean,
        mutate: (request: RecipeImportRequest) => Promise<unknown>): Promise<unknown> {
        if (!current() || !selection.index_ids.includes(message.index)
            || selection.project_ids.length !== 1 || selection.project_ids[0] !== project.id
            || !project.members.some(member => member.id === message.index && member.roots.length)) {
            throw Error('Choose a readable destination folder in the current project.');
        }
        const key = JSON.stringify([project.binding, message.index]);
        const previous = this.reviewed?.key === key ? this.reviewed : undefined;
        if (message.type === 'records.import.cancel') {
            if (previous?.unconfirmed) throw Error('Check saved records before closing the review.');
            if (previous) this.reviewed = undefined;
            this.canceled = true;
            return;
        }
        if (this.reviewed?.unconfirmed && (!previous || message.type !== 'records.import.check')) {
            throw Error('The last import was not confirmed. Check saved records before importing again.');
        }
        if (this.busy) throw Error('Wait for the current import request to finish.');
        this.busy = true;
        this.canceled = false;
        try {
            if (message.type === 'records.import.apply') {
                if (!previous) throw Error('Review the selected file before importing it.');
                if (!previous.hasNew) throw Error('No new items can be imported from this review.');
                previous.unconfirmed = true;
                const applied = fields(await mutate({ operation: 'apply_bundle', bundle: previous.request.bundle, review: previous.token }));
                if (!current() || applied.status !== 'applied' || !Array.isArray(fields(applied.result).items)) {
                    throw Error('AIRK could not confirm the import. Check saved records.');
                }
                this.reviewed = undefined;
                return { result: applied.result };
            }
            let request = previous?.request;
            if (message.type === 'records.import.preview') {
                this.reviewed = undefined;
                const offered = fields(fields(JSON.parse(message.bundle)).manifest).classes;
                const classes = message.classes.filter(kind => Array.isArray(offered) && offered.includes(kind));
                if (!classes.length) throw Error('The bundle contains none of the selected recipe classes.');
                request = { operation: 'preview_bundle', bundle: message.bundle, classes };
            }
            if (!request) throw Error('Choose a file to review before checking saved records.');
            const preview = fields(await mutate(request));
            const items = fields(preview.plan).items;
            if (!current() || this.canceled || preview.status !== 'previewed' || typeof preview.review !== 'string'
                || !/^[a-f0-9]{32}$/.test(preview.review) || !Array.isArray(items)) {
                throw Error('AIRK could not review this recipe bundle.');
            }
            this.reviewed = { key, request, token: preview.review, unconfirmed: false,
                hasNew: items.some(item => fields(item).outcome === 'imported') };
            return { plan: preview.plan };
        } finally {
            this.busy = false;
        }
    }
}
