// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { retainedUsageDocument, type NativeObservation } from '../management/contracts';

test('Jobs copies the complete native usage document in its requested format', () => {
    for (const [format, document, extension] of [
        ['csv', 'a,b\r\n"one,two",3\r\n', 'csv'],
        ['markdown', '# Usage\n\n é \n', 'md'],
        ['json', { project: 'fixture', scope_publication: { token: 'r1' } }, 'json'],
    ] as const) {
        const read = { ok: true, screen: 'jobs', operation: 'usage.document',
            input: { usage_document: { read: { report: { days: 7, format } } } },
            output: { ok: true, operation: 'usage.document', result: { status: 'usage_document', document } } } as unknown as NativeObservation;
        assert.deepEqual(retainedUsageDocument(read), { text: typeof document === 'string' ? document : JSON.stringify(document, null, 2), extension });
        assert.equal(retainedUsageDocument({ ...read, ok: false }), undefined);
        assert.equal(retainedUsageDocument({ ...read, input: {} }), undefined);
    }
});
