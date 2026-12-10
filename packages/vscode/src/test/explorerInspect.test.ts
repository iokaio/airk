// SPDX-License-Identifier: Apache-2.0
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { parseCitations } from '../explorerContracts';

test('citation parsing accepts the supported forms, skips URLs and flags paths outside the collection', () => {
    const text = 'See src/a.ts:12, `src/b.ts:3-9` and docs/c.md#L4-L6 plus C:\\work\\d.ts:2, /etc/e.txt:1 and ../f.ts:2.'
        + ' Link https://example.com/repo/blob/main/g.ts:7 is not a citation. Repeat src/a.ts:12.';
    const { citations, limited } = parseCitations(text);
    assert.equal(limited, false);
    assert.deepEqual(citations.map(entry => [entry.path, entry.startLine, entry.endLine, entry.absolute]), [
        ['src/a.ts', 12, 12, false], ['src/b.ts', 3, 9, false], ['docs/c.md', 4, 6, false],
        ['C:/work/d.ts', 2, 2, true], ['/etc/e.txt', 1, 1, true], ['../f.ts', 2, 2, true],
    ]);
    assert.deepEqual(parseCitations('No citations here, only prose about session.ts.').citations, []);
    const many = Array.from({ length: 60 }, (_, index) => `f${index}.ts:1`).join(' ');
    assert.equal(parseCitations(many).citations.length, 50);
    assert.equal(parseCitations(many).limited, true);
});
