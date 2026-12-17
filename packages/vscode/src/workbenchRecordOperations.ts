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
    selection: WindowSelection, liveScope: () => unknown, current: () => boolean,
    owner?: Pick<Airkctl, 'oneShotJson'>): Promise<WorkbenchExportPage> {
    const readable = project.members.filter(member => member.roots.length).map(member => member.id);
    const wholeProjectRead = message.args.view === 'project_list' || message.tool === 'trail_query';
    if (!current() || selection.namespace !== project.namespace || selection.expected_catalog_revision !== project.revision
        || !selection.project_ids.includes(project.id)
        || !message.indexes.every(index => readable.includes(index) && selection.index_ids.includes(index))
        || (wholeProjectRead && message.indexes.length !== readable.length)) {
        throw Error('The project folders changed. Choose a project and try again.');
    }
    if (message.tool === 'workbench_trail_sessions') {
        const index = message.indexes.length === 1 ? message.indexes[0] : undefined;
        const roots = project.members.find(member => member.id === index)?.roots.map(root => root.id);
        if (!owner || !index || !roots?.length) throw Error('Choose a readable folder in this project to find recorded sessions.');
        // The existing owner operation carries the selected index and its admitted roots
        // separately from the native roster query, which accepts only `after`.
        const query = message.args.after === undefined ? {} : { after: message.args.after };
        const request = { name: message.tool, arguments: query };
        const response = await owner.oneShotJson(['records', 'owner'], {
            input: JSON.stringify({ action: 'trail_sessions', scope: { index_id: index, roots }, query }),
            timeoutMs: 30000,
        });
        if (!current()) throw Error('The project folders changed. Try again.');
        return { request, response };
    }
    const transport = new AirkctlToolSession(session, { window: true, requireWindowScope: selection }, {
        windowReadScope: () => current() ? liveScope() : undefined,
    });
    // Scope travels in the session grant. The records owner parses only operation arguments.
    const request = { name: message.tool, arguments: message.args };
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
    private readonly exports = new Map<string, { status: 'pending' | 'saved' | 'unconfirmed'; notice?: string; show?: boolean }>();

    hasUnconfirmed(project?: string): boolean {
        if (!project) return false;
        const status = this.exports.get(project)?.status;
        return status === 'pending' || status === 'unconfirmed';
    }
    dismiss(project?: string): void {
        if (project && this.exports.get(project)?.status !== 'pending') this.exports.delete(project);
    }

    notice(project?: string): string | undefined {
        const receipt = project ? this.exports.get(project) : undefined;
        return receipt?.show ? receipt.notice : undefined;
    }

    async run(airkctl: Pick<Airkctl, 'oneShotJson'>, address: TransferAddress, save: boolean,
        project: ReviewProject, selection: WindowSelection, visible: () => boolean): Promise<unknown> {
        if (this.exports.get(project.id)?.status === 'pending') throw Error('Wait for the current export to finish.');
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
            if (!current()) throw Error('The project changed. Review the record again.');
            this.exports.set(project.id, { status: 'pending' });
            try {
                const receipt = await owner({ operation: 'export', classes: [address.class], output: target.fsPath,
                    record: { index_id: address.index, id: address.id, class: address.class, kind: 'record', snapshot: review.snapshot } });
                if (receipt.status !== 'exported') throw Error('AIRK could not confirm the export.');
                this.exports.set(project.id, { status: 'saved',
                    show: !current(), notice: 'Export saved to ' + target.fsPath + '.' });
                return target.fsPath;
            } catch (error) {
                const notice = 'Export to ' + target.fsPath + ' was not confirmed. Check that file before exporting again.';
                this.exports.set(project.id, { status: 'unconfirmed', show: !current(), notice });
                throw Error(notice, { cause: error });
            }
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

    clear(project?: string): void {
        this.generation++;
        this.reviewed = undefined;
        const prior = project ? this.exports.get(project) : undefined;
        if (prior) prior.show = true;
    }
}

type ImportPreview = Extract<RecipeImportRequest, { operation: 'preview_bundle' }>;
export class RecordImports {
    private reviewed?: {
        project: string; binding: string; index: string; roots: string;
        request: ImportPreview; token: string; hasNew: boolean; unconfirmed: boolean;
    };
    private running?: symbol;
    private canceled = false;

    hasUnconfirmed(): boolean { return this.reviewed?.unconfirmed === true; }

    recovery(project: string): string | undefined {
        return !this.running && this.reviewed?.project === project && this.reviewed.unconfirmed ? this.reviewed.index : undefined;
    }

    discard(): boolean {
        const unknown = this.hasUnconfirmed();
        this.reviewed = undefined;
        this.running = undefined;
        return unknown;
    }

    selectionChanged(selection: WindowSelection): boolean {
        const review = this.reviewed;
        if (review && (!selection.project_ids.includes(review.project) || !selection.index_ids.includes(review.index))) {
            return this.discard();
        }
        return false;
    }

    private roots(project: ReviewProject, index: string): string | undefined {
        const roots = project.members.find(member => member.id === index)?.roots;
        return roots?.length && roots.every(root => !root.missing)
            ? JSON.stringify([project.namespace, roots.map(root => JSON.stringify([root.id, root.path])).sort()]) : undefined;
    }

    reconcile(project: ReviewProject, selection: WindowSelection): boolean {
        if (this.selectionChanged(selection)) return true;
        const review = this.reviewed;
        if (review?.project === project.id && this.roots(project, review.index) !== review.roots) return this.discard();
        return false;
    }

    async run(message: ImportIntent, project: ReviewProject, selection: WindowSelection, current: () => boolean,
        mutate: (request: RecipeImportRequest) => Promise<unknown>): Promise<unknown> {
        if (!current()) throw Error('Open the current project to import records.');
        this.reconcile(project, selection);
        const roots = this.roots(project, message.index);
        if (!selection.index_ids.includes(message.index)
            || selection.project_ids.length !== 1 || selection.project_ids[0] !== project.id || !roots) {
            throw Error('Choose a readable destination folder in the current project.');
        }
        const review = this.reviewed;
        const previous = review?.project === project.id && review.index === message.index && review.roots === roots ? review : undefined;
        if (message.type === 'records.import.cancel') {
            if (previous?.unconfirmed) throw Error('Check saved records before closing the review.');
            if (previous) this.reviewed = undefined;
            this.canceled = true;
            return;
        }
        if (this.reviewed?.unconfirmed && (!previous || message.type !== 'records.import.check')) {
            throw Error('The last import was not confirmed. Check saved records before importing again.');
        }
        if (this.running) throw Error('Wait for the current import request to finish.');
        const operation = this.running = Symbol();
        const active = () => current() && this.running === operation;
        this.canceled = false;
        try {
            if (message.type === 'records.import.apply') {
                if (!previous || previous.binding !== project.binding) throw Error('Review the selected file before importing it.');
                if (!previous.hasNew) throw Error('No new items can be imported from this review.');
                previous.unconfirmed = true;
                const applied = fields(await mutate({ operation: 'apply_bundle', bundle: previous.request.bundle, review: previous.token }));
                if (!active() || applied.status !== 'applied' || !Array.isArray(fields(applied.result).items)) {
                    throw Error('AIRK could not confirm the import. Check saved records.');
                }
                // The owner confirmed the write, but the webview may miss its receipt.
                previous.unconfirmed = false;
                previous.hasNew = false;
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
            if (!active() || this.canceled || preview.status !== 'previewed' || typeof preview.review !== 'string'
                || !/^[a-f0-9]{32}$/.test(preview.review) || !Array.isArray(items)) {
                throw Error('AIRK could not review this recipe bundle.');
            }
            this.reviewed = { project: project.id, binding: project.binding, index: message.index, roots,
                request, token: preview.review, unconfirmed: false, hasNew: items.some(item => fields(item).outcome === 'imported') };
            return { plan: preview.plan, ...(message.type === 'records.import.check' && { bundle: request.bundle }) };
        } finally {
            if (this.running === operation) this.running = undefined;
        }
    }
}
