// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import Module from 'node:module';

test('Help replies to a rejected numeric request without calling the native session', () => {
    const loader = Module as unknown as { _load(name: string, ...args: unknown[]): unknown };
    const load = loader._load;
    loader._load = function (name, ...args) { return name === 'vscode' ? {} : load.call(this, name, ...args); };
    let dispatch: typeof import('../management/helpPanel').dispatchHelpRead;
    try { ({ dispatchHelpRead: dispatch } = require('../management/helpPanel')); }
    finally { loader._load = load; }

    const replies: unknown[] = [];
    const requests: unknown[] = [];
    const read = (request: unknown): void => { requests.push(request); };
    const post = (reply: unknown): void => { replies.push(reply); };
    dispatch({ type: 'read', id: 41, arguments: { topic: 'tools' } }, read, post);
    dispatch({ type: 'read', id: 42, arguments: { question: 'é'.repeat(251) } }, read, post);
    dispatch({ type: 'read', id: 43, arguments: { question: 'How do I index a folder?' } }, read, post);
    dispatch({ type: 'navigate', id: 44 }, read, post);
    assert.deepEqual(replies, [41, 42].map(id => ({ type: 'reply', id, result: { unavailable: true } })));
    assert.deepEqual(requests, [{ id: 43, arguments_: { question: 'How do I index a folder?' } }]);
});
