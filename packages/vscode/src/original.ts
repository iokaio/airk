// SPDX-License-Identifier: Apache-2.0
//! Opens the file behind a citation. The page names the cited place and the
//! evidence that it shows. This side finds the file in the folder list that it
//! reads itself, and asks AIRK about the place once more directly before it opens.
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import * as vscode from 'vscode';
import type { RelayReply } from './evidence';
import { record } from './views/allowed';
import { withdraws, type OriginalAsk } from './views/protocol';

type Rec = Record<string, unknown>;
export interface OriginalPorts {
    /** The result of one page of the catalog in the Admin session, or null without an answer. */
    catalog(request: Rec): Promise<Rec | null>;
    /** One read through the evidence relay. */
    read(request: Rec): Promise<RelayReply>;
}
/** `access`: the read said that the evidence on the page is over, or that another process answers. */
export type Opened = { opened: true } | { opened: false; reason: string; access?: 'withdrawn' | 'restarted' };
const not = (reason: string, access?: 'withdrawn' | 'restarted'): Opened => ({ opened: false, reason, ...(access ? { access } : {}) });
const ENDED = not('AIRK no longer shows this source.'), SILENT = not('AIRK did not answer, so it could not check the original. Try again.');
const GONE = not('The original is not there. It may have been moved, renamed or deleted.');

const MOST_PAGES = 32;
async function rows(ports: OriginalPorts, kind: 'indexes' | 'sources', index: string | null, revision: unknown): Promise<{ items: Rec[]; revision: unknown } | null> {
    const items: Rec[] = [];
    let after: unknown = null, at = revision;
    for (let page = 0; page < MOST_PAGES; page++) {
        const reply = await ports.catalog({ kind, index_id: index, project_id: null, after, expected_catalog_revision: at, limit: 32, max_bytes: 48 * 1024 });
        if (!reply || !Array.isArray(reply.items)) { return null; }
        items.push(...reply.items.flatMap(item => { const value = record(record(item)?.value); return value ? [value] : []; }));
        at = reply.revision;
        after = reply.continuation ?? null;
        if (after === null) { return { items, revision: at }; }
    }
    return null;
}
/** Windows writes a canonical path in its long form. Keep Volume GUID paths whole. */
const plainPath = (file: string): string => {
    if (file.slice(0, 8).toUpperCase() === '\\\\?\\UNC\\') { return '\\\\' + file.slice(8); }
    if (file.startsWith('\\\\?\\') && /^[A-Za-z]:(?:[\\/]|$)/.test(file.slice(4))) { return file.slice(4); }
    return file;
};
/** The rule of the service for a path below a source root. */
const relative = (file: string): boolean => file !== '' && !/[\\:\0]/.test(file) && file.split('/').every(part => part !== '' && part !== '.' && part !== '..');
type Place = { file: string; root: string; folder: string; spelled: string };
/** The file that VS Code opens: the cited one after every link. */
type Real = { file: string };
/** The cited file by its index and root in the present folder list. */
async function placeOf(at: OriginalAsk['at'], ports: OriginalPorts): Promise<Place | Opened> {
    if (!relative(at.path)) { return not('AIRK did not name a file on this computer.'); }
    const folders = await rows(ports, 'indexes', null, null);
    const folder = folders?.items.find(item => item.id === at.index_id && item.tombstone !== true);
    if (!folders) { return SILENT; }
    const sources = folder && await rows(ports, 'sources', at.index_id, folders.revision);
    if (sources === null) { return SILENT; }
    const root = sources?.items.find(item => item.id === at.source_root_id && item.enabled === true);
    if (!root || typeof root.canonical_path !== 'string' || typeof folder?.name !== 'string') { return not('The folder of this source is no longer approved.', 'withdrawn'); }
    const alias = Array.isArray(root.aliases) && typeof root.aliases[0] === 'string' ? root.aliases[0] : null;
    if (root.owner !== true && alias === null) { return not('AIRK cannot name the folder of this source, so it could not check the original.'); }
    const base = plainPath(root.canonical_path);
    return { file: path.join(base, ...at.path.split('/')), root: base, folder: folder.name, spelled: root.owner === true ? at.path : `@${alias}/${at.path}` };
}
/** The file itself, when it lies below its root after every link. */
async function realOf({ file, root }: Place): Promise<Real | Opened> {
    try {
        const [real, base] = await Promise.all([fs.realpath(file), fs.realpath(root)]), below = path.relative(base, real);
        if (below === '' || path.isAbsolute(below) || below.split(path.sep)[0] === '..') { return not('The original leads out of its folder through a link, so AIRK did not open it.'); }
        return (await fs.stat(real)).isFile() ? { file: real } : not('The original is not a file. It may have been moved or renamed.');
    } catch (error) {
        return (error as NodeJS.ErrnoException).code === 'ENOENT' ? GONE : not('The original could not be read. Check that its drive is available.');
    }
}

const whole = (value: unknown): number | null => Number.isSafeInteger(value) && (value as number) > 0 ? value as number : null;
/** The lines of a cited passage in the file itself, or null when its place is not a line. */
export function linesOf(location: unknown): { start: number; end: number } | null {
    const lines = record(record(location)?.Lines), start = whole(lines?.start), end = whole(lines?.end);
    return start === null || end === null || end < start ? null : { start, end };
}
/** One read returns at most this many lines. */
const MOST_LINES = 2000;
/** The selector of the cited place. A place inside a script or a notebook has none, so its file is read. */
function selector(location: unknown): Rec {
    const lines = linesOf(location), place = record(location), part = (name: string) => record(place?.[name]);
    if (lines) { return { lines: { start: lines.start, end: Math.min(lines.end, lines.start + MOST_LINES - 1) } }; }
    const block = part('Block'), slide = part('Slide'), row = part('TableRow'), cells = part('WorksheetRow');
    return block ? { block: block.number } : slide ? { slide: slide.number } : row ? { table: row.table, row: row.row } : cells ? { sheet: cells.sheet, row: cells.row } : {};
}
/** What AIRK says about the saved file. Without one of the two, nothing opens. */
type Checked = { state: 'unchanged' | 'changed' };
const CHECKS: Readonly<Record<string, Checked['state']>> = { matched: 'unchanged', mismatch: 'changed', changed_during_check: 'changed' };
const UNCHECKED = not('AIRK could not check the original, so it did not open it.');
const LEFT = not('This source is no longer in the locations that you search.'), WITHDRAWN = not('You may no longer read this source.', 'withdrawn');
const revisionOf = (context: unknown, index: string): unknown => {
    const { publications } = record(context) ?? {};
    return Array.isArray(publications) ? record(publications.find(item => record(item)?.index_id === index))?.revision : undefined;
};
/** The reply is about the cited file in the publication that the page shows. The spelled path of a document names its root by the alias. */
function answersFor(output: Rec, context: unknown, { at, shown }: OriginalAsk, spelled: string): boolean {
    const revision = revisionOf(shown.context, at.index_id), citation = record(output.citation);
    const cited = (value: unknown) => { const place = record(value); return place?.index_id === at.index_id && place.source_root_id === at.source_root_id && place.path === at.path; };
    if (typeof revision !== 'string' || revisionOf(context, at.index_id) !== revision || record(context)?.scope !== record(shown.context)?.scope) { return false; }
    return output.kind === 'code' ? cited(output.at) && cited(citation?.at) && citation?.revision === revision
        : output.kind === 'document' && output.path === spelled && output.revision === revision;
}
function verdict(reply: RelayReply, ask: OriginalAsk, spelled: string): Checked | Opened {
    if (reply.kind === 'cut_off' || reply.kind === 'refused' && reply.code === 'read_interrupted') {
        return not('The read was interrupted. Run a new read.', 'withdrawn');
    }
    if (withdraws(reply)) { return WITHDRAWN; }
    switch (reply.kind) {
        case 'ok': {
            const value = record(reply.value), result = record(value?.result), output = record(result?.output);
            if (result?.op !== 'read' || !output) { return SILENT; }
            if (!answersFor(output, value?.context, ask, spelled)) { return not('AIRK answered for another source, so it did not open the original. Search again.'); }
            // A document whose file changed is refused as stale, so its reply is about the present file —
            // unless it carries `staleness: 'file_in_use'` (kept earlier content while another program holds it).
            if (output.kind === 'document') {
                return output.staleness === 'file_in_use'
                    ? not('Another program is using this file, so AIRK could not check it. The indexed content may be out of date.')
                    : { state: 'unchanged' };
            }
            const check = String(output.verification);
            if (Object.hasOwn(CHECKS, check)) { return { state: CHECKS[check] }; }
            return check === 'missing' ? GONE
                : check === 'out_of_scope' ? LEFT
                : check === 'file_in_use' ? not('Another program is using this file, so AIRK could not check it. The indexed content may be out of date.')
                : check === 'unreadable' ? not('AIRK could not read the original. Check that its drive is available.')
                : UNCHECKED;
        }
        case 'refused':
            if (reply.code === 'catalog_admission_pending') { return not('AIRK is saving a change to your folders or access. Try again in a few seconds.'); }
            if (reply.code === 'policy_applying') { return not('AIRK is applying a change to this folder. Try again when its job has finished.'); }
            if (reply.code === 'project_restart_backoff') { return not('AIRK could not start reading this folder. On a Mac, check whether macOS is asking for access, then try again.'); }
            if (reply.code === 'catalog_revision_changed') { return not('The folder list changed. Reload it, then try again.'); }
            if (reply.code === 'stale') { return { state: 'changed' }; }
            if (reply.code === 'source_missing') { return GONE; }
            if (reply.code === 'scope_refused') { return LEFT; }
            if (reply.code === 'location_not_found' || reply.code === 'left_out_for_size') { return not('This source is no longer in the index. Load the current results.'); }
            if (reply.code === 'read_context_changed') { return not('The index changed after these results were read. Load the current results, then open the original.'); }
            return reply.retryable ? not('AIRK is busy, so it could not check the original. Try again in a moment.') : UNCHECKED;
        case 'restarted': return not('Another AIRK service answers now. Search again, then open the original.', 'restarted');
        case 'cancelled': return ENDED;
        default: return SILENT;
    }
}

/** Documents and pictures that another program of this computer may open. VS Code shows no text of them. */
const DOCUMENTS = /\.(docx?|pptx?|xlsx?|xlsm|xlsb|pdf|odt|ods|odp|epub|png|jpe?g|gif|bmp|ico|webp)$/i;
const tell = (sentence: string): void => { void vscode.window.showWarningMessage(sentence); };

/** Opens one cited original. `signal` ends when the access of the page ends, and nothing opens after that. */
export async function openOriginal(ask: OriginalAsk, signal: AbortSignal, ports: OriginalPorts): Promise<Opened> {
    const { at, location, shown } = ask, place = await placeOf(at, ports);
    if (signal.aborted) { return ENDED; }
    if ('opened' in place) { return place; }
    const real = await realOf(place);
    if (signal.aborted) { return ENDED; }
    if ('opened' in real) { return real; }
    const reply = await ports.read({ base: shown.base, locations: shown.locations, operation: { op: 'read', input: { folder: place.folder, path: place.spelled, ...selector(location) } }, context: shown.context });
    const check = verdict(reply, ask, place.spelled);
    // This read itself can end the access, and then it says why.
    if ('access' in check && check.access) { return check; }
    if (signal.aborted) { return ENDED; }
    if ('opened' in check) { return check; }
    // A link can lead elsewhere since the first look, which was before the read.
    const now = await realOf(place);
    if (signal.aborted) { return ENDED; }
    if ('opened' in now) { return now; }
    if (now.file !== real.file) { return not('The original moved while AIRK checked it. Try again.'); }
    const uri = vscode.Uri.file(real.file), name = path.basename(place.file);
    const moved = check.state === 'changed' ? `${name} changed after it was indexed, so the lines may have moved.` : null;
    if (DOCUMENTS.test(real.file)) {
        if (!await vscode.env.openExternal(uri)) { return not('No program on this computer opened the file.'); }
        if (moved) { tell(moved); }
        return { opened: true };
    }
    let document: vscode.TextDocument;
    try { document = await vscode.workspace.openTextDocument(uri); }
    catch { return not('VS Code cannot show this file. Use Copy location, then open it yourself.'); }
    if (signal.aborted) { return ENDED; }
    // The text of an open editor counts, not the file that AIRK compared.
    const unsaved = moved === null && document.isDirty ? `${name} has unsaved changes, so the lines may have moved.` : moved;
    const cited = unsaved === null ? linesOf(location) : null;
    const range = cited && cited.start <= document.lineCount ? new vscode.Range(cited.start - 1, 0, Math.min(cited.end, document.lineCount) - 1, Number.MAX_SAFE_INTEGER) : undefined;
    try { await vscode.window.showTextDocument(document, { viewColumn: vscode.ViewColumn.Active, preview: true, ...(range ? { selection: document.validateRange(range) } : {}) }); }
    catch { return not('VS Code could not open the original.'); }
    if (unsaved) { tell(unsaved); }
    return { opened: true };
}
