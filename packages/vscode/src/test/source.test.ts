// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import * as path from 'node:path';
import test from 'node:test';
import { fakeVscode, Position, withVscode } from './fakeVscode';

function fixture() {
    const vscode = fakeVscode();
    return { vscode, ...withVscode(vscode, () => require('../source') as typeof import('../source')) };
}
const FILE = path.resolve('/work/app/src/retry.rs');
/** An editor on one line of text, with the selection from `start` to `end`. */
function editor(text: string, start: number, end: number, change: { dirty?: boolean; scheme?: string } = {}) {
    const at = new Position(41, start), word = /[\w]+/g;
    return { document: { uri: { scheme: change.scheme ?? 'file', fsPath: FILE }, isDirty: change.dirty === true,
        getWordRangeAtPosition: (place: Position) => { for (const found of text.matchAll(word)) {
            if (found.index <= place.character && place.character <= found.index + found[0].length) { return { start: new Position(41, found.index), end: new Position(41, found.index + found[0].length) }; } }
            return undefined; },
        getText: (range: { start: Position; end: Position }) => text.slice(range.start.character, range.end.character) },
        selection: { isEmpty: start === end, start: at, end: new Position(41, end), active: at } } as never;
}

test('a selected symbol goes to Map change with its file and line', () => {
    const { sourceSelection } = fixture();
    assert.deepEqual(sourceSelection(editor('fn retry_limit(count: u32)', 3, 14)), { path: FILE, name: 'retry.rs', line: 42, symbol: 'retry_limit', unsaved: false });
    assert.equal(sourceSelection(editor('Retry::limit()', 0, 12))?.symbol, 'Retry::limit');
});
test('without a selection the word at the cursor is the symbol', () => {
    const { sourceSelection } = fixture();
    assert.equal(sourceSelection(editor('fn retry_limit(count: u32)', 6, 6))?.symbol, 'retry_limit');
    assert.equal(sourceSelection(editor('   ', 1, 1))?.symbol, null);
});
test('a phrase is not a symbol, so the line is the target', () => {
    const { sourceSelection } = fixture();
    assert.deepEqual(sourceSelection(editor('fn retry_limit(count: u32)', 0, 14)), { path: FILE, name: 'retry.rs', line: 42, symbol: null, unsaved: false });
});
test('a buffer with unsaved changes says so, and a buffer that is no file has no target', () => {
    const { sourceSelection } = fixture();
    assert.equal(sourceSelection(editor('retry_limit', 0, 11, { dirty: true }))?.unsaved, true);
    assert.equal(sourceSelection(editor('retry_limit', 0, 11, { scheme: 'untitled' })), null);
});
