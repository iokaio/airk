// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import type { Airkctl } from '../airkctl';
import type { WorkbenchExportFormat, WorkbenchExportKind, WorkbenchExportPage, WorkbenchExportRequest, WorkbenchExportSelection } from '../generated/i3';

export async function nativeExportDocument(airkctl: Pick<Airkctl, 'oneShot'>, request: WorkbenchExportRequest): Promise<string> {
    const outcome = await airkctl.oneShot(['workbench', 'result', 'export', 'retained', '--json'], { input: JSON.stringify(request) });
    if (outcome.class !== 'success') throw new Error(outcome.error?.message ?? 'The native Workbench export failed.');
    return outcome.stdout;
}

export async function chooseWorkbenchExport(airkctl: Pick<Airkctl, 'oneShot'>, kind: WorkbenchExportKind,
    pages: WorkbenchExportPage[], current: () => boolean): Promise<void> {
    const scope = await vscode.window.showQuickPick(['Complete retained result', 'Select rows'], { title: 'Workbench export' });
    if (!scope || !current()) return;
    const request: WorkbenchExportRequest = { schema: 'airk.workbench.export-request/1', kind,
        pages, selection: { mode: 'complete' }, format: 'json' };
    let selection: WorkbenchExportSelection = request.selection;
    if (scope === 'Select rows') {
        const options = JSON.parse(await nativeExportDocument(airkctl, request)) as {
            pages: { rows: { id: string; label: string }[] }[];
        };
        if (!current()) return;
        const rows = await vscode.window.showQuickPick(options.pages.flatMap(page =>
            page.rows.map(row => ({ label: row.label, description: row.id, id: row.id, picked: true }))),
        { canPickMany: true, title: 'Choose the loaded rows to export' });
        if (!rows || !current()) return;
        const filter = await vscode.window.showInputBox({ title: 'Filter selected rows on export',
            prompt: 'Leave blank to keep every selected row.' });
        if (filter === undefined || !current()) return;
        selection = { mode: 'subset', filter, rows: rows.map(row => row.id) };
    }
    const delivery = await vscode.window.showQuickPick(['Copy JSON', 'Copy Markdown', 'Save JSON', 'Save Markdown'],
        { title: 'Copy or save Workbench export' });
    if (!delivery || !current()) return;
    const format: WorkbenchExportFormat = delivery.endsWith('Markdown') ? 'markdown' : 'json';
    const text = await nativeExportDocument(airkctl, { ...request, selection, format });
    if (!current()) return;
    if (delivery.startsWith('Copy')) {
        if (Buffer.byteLength(text, 'utf8') > 1024 * 1024) throw new Error('Clipboard export exceeds 1 MiB. Choose Save export.');
        await vscode.env.clipboard.writeText(text);
        return;
    }
    const target = await vscode.window.showSaveDialog({
        title: 'Save Workbench export',
        filters: format === 'json' ? { JSON: ['json'] } : { Markdown: ['md'] },
    });
    if (target && current()) await vscode.workspace.fs.writeFile(target, new TextEncoder().encode(text));
}
