// SPDX-License-Identifier: Apache-2.0
// Open original: the page names a cited place, the window finds the file in the
// folder list and asks AIRK about it once, directly before it opens.
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import test, { type TestContext } from 'node:test';
import { relayRead } from '../evidence';
import type { OriginalAsk } from '../views/protocol';
import { AT, at, CHANGED, catalogPage, code, CONTEXT, documentOf, elsewhere, INDEX, LINKED, LOCATION, refused, ROOT, SHOWN } from './evidenceReplies';
import { fakeVscode, withVscode } from './fakeVscode';

type Rec = Record<string, unknown>;
type Roots = Parameters<typeof catalogPage>[1];
/** A computer with the folder Exporter. `reply` is what the service says about the cited place. */
function computer(t: TestContext, change: { reply?: Rec | ((ended: AbortController) => Rec); roots?: Partial<Roots>; answered?: boolean } = {}) {
    const vscode = fakeVscode(), top = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'airk-original-'))), owner = path.join(top, 'exporter'), linked = path.join(top, 'rules');
    t.after(() => fs.rmSync(top, { recursive: true, force: true }));
    for (const file of ['exporter/src/csv.rs', 'exporter/Payments.xlsx', 'exporter/tool.exe', 'exporter/notes.zip', 'rules/dates.md', 'rules/dates.rs', 'private/key.txt']) {
        fs.mkdirSync(path.dirname(path.join(top, file)), { recursive: true }); fs.writeFileSync(path.join(top, file), 'text');
    }
    const { openOriginal } = withVscode(vscode, () => require('../original') as typeof import('../original')), ended = new AbortController(), reads: Rec[] = [], kinds: unknown[] = [];
    const session = { control: async (method: Rec) => { reads.push((method.evidence_read as { request: Rec }).request); const { reply = code('matched') } = change; return typeof reply === 'function' ? reply(ended) : reply; } } as never;
    // Windows keeps a canonical path in its long form.
    const canonical = (folder: string) => process.platform === 'win32' ? `\\\\?\\${folder}` : folder;
    const ports = {
        catalog: async (request: Rec) => { kinds.push(request.kind); return change.answered === false ? null : catalogPage(String(request.kind), { owner: canonical(owner), linked: canonical(linked), ...change.roots }) as Rec; },
        read: (request: Rec) => relayRead(session, 'evidence', request, ended.signal),
    };
    const open = (ask: Partial<OriginalAsk> = {}) => openOriginal({ at: AT, location: LOCATION, shown: SHOWN as never, ...ask }, ended.signal, ports);
    return { vscode, top, owner, ended, reads, kinds, open, opened: () => [vscode.opened.length, vscode.external.length] };
}
const cited = (file: string) => ({ at: { ...AT, path: file } });

test('an unchanged file opens in the editor area at the cited lines, after one read of that place', async t => {
    const f = computer(t);
    assert.deepEqual(await f.open(), { opened: true });
    const [{ path: file, options }] = f.vscode.opened;
    assert.equal(file, path.join(f.owner, 'src', 'csv.rs'));
    assert.deepEqual([options.viewColumn, options.selection.start.line, options.selection.end.line], [-1, 86, 88]);
    assert.deepEqual(f.reads, [{ ...SHOWN, operation: { op: 'read', input: { folder: 'Exporter', path: 'src/csv.rs', lines: { start: 87, end: 89 } } } }]);
    assert.deepEqual([f.kinds, f.vscode.messages], [['indexes', 'sources'], []]);
});
test('a file in a second root of the folder is asked for with its alias, and the reply is about that root', async t => {
    const place = at('dates.rs', LINKED), f = computer(t, { reply: code('matched', place, '@rules/dates.rs') });
    assert.deepEqual(await f.open({ at: place }), { opened: true });
    assert.deepEqual((f.reads[0].operation as Rec).input, { folder: 'Exporter', path: '@rules/dates.rs', lines: { start: 87, end: 89 } });
    assert.equal(f.vscode.opened[0].path, path.join(f.top, 'rules', 'dates.rs'));
    const text = at('dates.md', LINKED), document = computer(t, { reply: documentOf('@rules/dates.md') });
    assert.deepEqual(await document.open({ at: text, location: { Block: { number: 2 } } }), { opened: true });
    assert.deepEqual((document.reads[0].operation as Rec).input, { folder: 'Exporter', path: '@rules/dates.md', block: 2 });
    assert.deepEqual([document.vscode.opened[0].path, document.vscode.opened[0].options.selection], [path.join(document.top, 'rules', 'dates.md'), undefined]);
});
test('a reply about another folder, root, file or publication opens nothing', async t => {
    const linked = at('dates.rs', LINKED), primary = at('dates.rs', ROOT), wrong = { opened: false, reason: 'AIRK answered for another source, so it did not open the original. Search again.' };
    const context = code('matched');
    context.reply = { ...context.reply, context: elsewhere.CONTEXT };
    for (const [asked, reply] of [
        [linked, code('matched', primary, 'dates.rs')], [linked, code('matched', linked, '@rules/dates.rs', { ...elsewhere.cited, at: primary })], [linked, code('mismatch', primary, 'dates.rs')],
        [at('dates.md', LINKED), documentOf('dates.md')], [AT, code('matched', AT, AT.path, elsewhere.cited)], [AT, code('matched', AT, AT.path, elsewhere.older)], [AT, context],
    ] as const) {
        const f = computer(t, { reply });
        assert.deepEqual(await f.open({ at: asked }), wrong, JSON.stringify(reply.reply.result.output));
        assert.deepEqual([f.reads.length, f.opened()], [1, [0, 0]]);
    }
});
for (const state of ['mismatch', 'changed_during_check'] as const) {
    test(`a file that differs from the index (${state}) opens without a selection, and VS Code says so`, async t => {
        const f = computer(t, { reply: code(state) });
        assert.deepEqual(await f.open(), { opened: true });
        assert.equal(f.vscode.opened[0].options.selection, undefined);
        assert.deepEqual(f.vscode.messages.map(({ kind, text }) => [kind, text]), [['warning', 'csv.rs changed after it was indexed, so the lines may have moved.']]);
    });
}
test('an editor with unsaved changes is not the file that AIRK compared', async t => {
    const f = computer(t), read = f.vscode.workspace.openTextDocument;
    f.vscode.workspace.openTextDocument = async (uri: Parameters<typeof read>[0]) => Object.assign(await read(uri), { isDirty: true });
    assert.deepEqual(await f.open(), { opened: true });
    assert.deepEqual([f.vscode.opened[0].options.selection, f.vscode.messages[0].text], [undefined, 'csv.rs has unsaved changes, so the lines may have moved.']);
});

for (const [name, reply, expected] of [
    ['access that the service withdrew', refused('scoped_read_unavailable'), { reason: 'You may no longer read this source.', access: 'withdrawn' }],
    ['another scope behind the same names', CHANGED('scope'), { reason: 'You may no longer read this source.', access: 'withdrawn' }],
    ['a new publication', CHANGED('publication'), { reason: 'The index changed after these results were read. Load the current results, then open the original.' }],
    ['another service', { status: 'failure', code: 'service_restarted' }, { reason: 'Another AIRK service answers now. Search again, then open the original.', access: 'restarted' }],
    ['a service that is busy', refused('selection_busy', { retryable: true, retry_after_ms: 200 }), { reason: 'AIRK is busy, so it could not check the original. Try again in a moment.' }],
    ['no service', { status: 'failure', code: 'service_unavailable' }, { reason: 'AIRK did not answer, so it could not check the original. Try again.' }],
    ['a folder that did not start', refused('project_restart_backoff'), { reason: 'AIRK could not start reading this folder. On a Mac, check whether macOS is asking for access, then try again.' }],
    ['a folder whose earlier start has not ended', refused('project_restart_backoff', { retryable: true, retry_after_ms: 100 }), { reason: 'AIRK could not start reading this folder. On a Mac, check whether macOS is asking for access, then try again.' }],
    ['a file that is gone', code('missing'), { reason: 'The original is not there. It may have been moved, renamed or deleted.' }],
    ['a folder that AIRK left out since', refused('left_out_for_size'), { reason: 'This source is no longer in the index. Load the current results.' }],
    ['a file held by another program', code('file_in_use'), { reason: 'Another program is using this file, so AIRK could not check it. The indexed content may be out of date.' }],
    ['a document held by another program', documentOf('src/csv.rs', { staleness: 'file_in_use' }), { reason: 'Another program is using this file, so AIRK could not check it. The indexed content may be out of date.' }],
    ['a format that AIRK does not read', refused('unsupported_format'), { reason: 'AIRK could not check the original, so it did not open it.' }],
    ['a file for other tools', refused('use_file_tools'), { reason: 'AIRK could not check the original, so it did not open it.' }],
    ['a refusal that this build does not know', refused('source_unverified'), { reason: 'AIRK could not check the original, so it did not open it.' }],
    ['a check that did not finish', code('budget_exhausted'), { reason: 'AIRK could not check the original, so it did not open it.' }],
    ['a file outside the locations', code('out_of_scope'), { reason: 'This source is no longer in the locations that you search.' }],
] as const) {
    test(`${name} opens nothing and says why`, async t => {
        const f = computer(t, { reply });
        assert.deepEqual(await f.open(), { opened: false, ...expected });
        assert.deepEqual(f.opened(), [0, 0]);
    });
}
test('a folder that is no longer approved, and a folder list without an answer, open nothing', async t => {
    const gone = { opened: false, reason: 'The folder of this source is no longer approved.', access: 'withdrawn' };
    const removed = computer(t, { roots: { tombstone: true } }), disabled = computer(t, { roots: { enabled: false } }), other = computer(t), silent = computer(t, { answered: false });
    assert.deepEqual([await removed.open(), await disabled.open(), await other.open({ at: { ...AT, source_root_id: 'src_' + '9'.repeat(32) } })], [gone, gone, gone]);
    assert.deepEqual(await silent.open(), { opened: false, reason: 'AIRK did not answer, so it could not check the original. Try again.' });
    for (const f of [removed, disabled, other, silent]) { assert.deepEqual([f.opened(), f.reads], [[0, 0], []]); }
});
test('a path that leaves its root opens nothing, by its spelling or through a link', async t => {
    const f = computer(t);
    for (const file of ['../private/key.txt', 'src/../../private/key.txt', 'src//csv.rs', '.', '', '/etc/passwd', 'C:/Windows/win.ini', 'src\\csv.rs', 'src/csv.rs:stream', 'src/csv.rs\0']) {
        assert.deepEqual(await f.open(cited(file)), { opened: false, reason: 'AIRK did not name a file on this computer.' }, file);
    }
    fs.symlinkSync(path.join(f.top, 'private'), path.join(f.owner, 'shared'), 'junction');
    assert.deepEqual(await f.open(cited('shared/key.txt')), { opened: false, reason: 'The original leads out of its folder through a link, so AIRK did not open it.' });
    assert.deepEqual(await f.open(cited('src')), { opened: false, reason: 'The original is not a file. It may have been moved or renamed.' });
    assert.deepEqual(await f.open(cited('src/gone.rs')), { opened: false, reason: 'The original is not there. It may have been moved, renamed or deleted.' });
    assert.deepEqual([f.opened(), f.reads], [[0, 0], []]);
    assert.equal(ROOT, AT.source_root_id);
});
test('a link that leads elsewhere while AIRK reads opens nothing, and the file behind a link counts', async t => {
    /** `src/now` is a link to a folder of the same root. */
    const linkedTo = (f: { owner: string }, folder: string) => {
        const link = path.join(f.owner, 'src', 'now');
        fs.rmSync(link, { force: true, recursive: true }); fs.symlinkSync(folder, link, 'junction');
    };
    const at = { ...AT, path: 'src/now/csv.rs' }, moved = { opened: false, reason: 'The original moved while AIRK checked it. Try again.' };
    for (const [leads, expected] of [['v2', moved], ['../private', { opened: false, reason: 'The original leads out of its folder through a link, so AIRK did not open it.' }], ['none', { opened: false, reason: 'The original is not there. It may have been moved, renamed or deleted.' }]] as const) {
        const f = computer(t, { reply: () => { linkedTo(f, path.resolve(f.owner, leads)); return code('matched', at); } });
        for (const file of ['exporter/v1/csv.rs', 'exporter/v2/csv.rs', 'private/csv.rs']) { fs.mkdirSync(path.dirname(path.join(f.top, file)), { recursive: true }); fs.writeFileSync(path.join(f.top, file), 'text'); }
        linkedTo(f, path.join(f.owner, 'v1'));
        assert.deepEqual(await f.open({ at }), expected, leads);
        assert.deepEqual([f.reads.length, f.opened()], [1, [0, 0]]);
    }
    const still = computer(t, { reply: code('matched', at) });
    fs.mkdirSync(path.join(still.owner, 'v1')); fs.writeFileSync(path.join(still.owner, 'v1', 'csv.rs'), 'text');
    linkedTo(still, path.join(still.owner, 'v1'));
    assert.deepEqual(await still.open({ at }), { opened: true });
    assert.equal(still.vscode.opened[0].path, path.join(still.owner, 'v1', 'csv.rs'), 'VS Code gets the file that was checked');
});
test('only a document or a picture goes to another program', async t => {
    const f = computer(t, { reply: () => documentOf(String(((f.reads.at(-1)!.operation as Rec).input as Rec).path)) }), read = f.vscode.workspace.openTextDocument;
    assert.deepEqual(await f.open({ ...cited('Payments.xlsx'), location: { WorksheetRow: { sheet: 'Payouts', row: 18 } } }), { opened: true });
    assert.deepEqual([f.vscode.external, (f.reads[0].operation as Rec).input], [[path.join(f.owner, 'Payments.xlsx')], { folder: 'Exporter', path: 'Payments.xlsx', sheet: 'Payouts', row: 18 }]);
    f.vscode.workspace.openTextDocument = async (uri: Parameters<typeof read>[0]) => { if (/\.(exe|zip)$/.test(uri.fsPath)) { throw new Error('File seems to be binary'); } return read(uri); };
    for (const file of ['tool.exe', 'notes.zip']) { assert.deepEqual(await f.open(cited(file)), { opened: false, reason: 'VS Code cannot show this file. Use Copy location, then open it yourself.' }); }
    assert.deepEqual(f.opened(), [0, 1]);
    // An unreadable workbook is not blamed on the user: AIRK reads no text of it, so it does not know.
    const old = computer(t, { reply: refused('stale') });
    assert.deepEqual(await old.open(cited('Payments.xlsx')), { opened: true });
    assert.equal(old.vscode.messages[0].text, 'Payments.xlsx changed after it was indexed, so the lines may have moved.');
});
test('access that ends at any moment before the file is shown opens nothing', async t => {
    const during = computer(t, { reply: ended => { ended.abort(); return code('matched'); } });
    const late = computer(t), read = late.vscode.workspace.openTextDocument;
    late.vscode.workspace.openTextDocument = async (uri: Parameters<typeof read>[0]) => { late.ended.abort(); return read(uri); };
    const before = computer(t);
    before.ended.abort();
    for (const f of [before, during, late]) {
        assert.deepEqual(await f.open(), { opened: false, reason: 'AIRK no longer shows this source.' });
        assert.deepEqual(f.opened(), [0, 0]);
    }
    assert.equal(CONTEXT.publications.length, 1);
});
