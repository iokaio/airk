// SPDX-License-Identifier: Apache-2.0
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { EXPLORER_ERRORS, explorerError } from '../explorerErrors';

test('errors come from one registry and native codes pass through bounded', () => {
    for (const entry of Object.values(EXPLORER_ERRORS)) { assert.ok(['host', 'service', 'webview'].includes(entry.plane)); }
    assert.equal(explorerError('SCOPE_NOT_GRANTED').code, 'SCOPE_NOT_GRANTED');
    assert.equal(explorerError('console_transport_closed').code, 'console_transport_closed');
    assert.equal(explorerError('<script>').code, 'TOOL_ERROR');
    assert.ok(explorerError('TOOL_ERROR', 'x'.repeat(5000)).message.length < 800);
});
