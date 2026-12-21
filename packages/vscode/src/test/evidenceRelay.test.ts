// SPDX-License-Identifier: Apache-2.0
// Evidence reads cross the window session unread. Expected values follow
// P202 T08 map-r2 and packages/ui/src/evidence/host.ts.
import assert from 'node:assert/strict';
import test from 'node:test';
import { SessionError } from '../airkctl/session';
import { AirkctlUnavailable } from '../airkctl/index';
import { relayRead } from '../evidence';
import { CONTEXT, FOUND, INDEX, PLACES, refused, SEARCH, TREE } from './evidenceReplies';

type Rec = Record<string, unknown>;
const answering = (reply: Rec | Error) => {
    const calls: unknown[][] = [];
    return { calls, session: { control: async (...args: unknown[]) => { calls.push(args.slice(0, 1)); if (reply instanceof Error) { throw reply; } return reply; } } as never };
};
const signal = () => new AbortController().signal;

test('a request and its reply pass through unchanged', async () => {
    const f = answering({ status: 'evidence_read', reply: FOUND });
    assert.deepEqual(await relayRead(f.session, 'evidence', SEARCH, signal()), { kind: 'ok', value: FOUND });
    assert.deepEqual(f.calls, [[{ evidence_read: { request: SEARCH } }]]);
});

test('a field that this build does not know stays in the reply and in the request', async () => {
    const later = { ...FOUND, added_later: { kept: true } }, f = answering({ status: 'evidence_read', reply: later });
    assert.deepEqual(await relayRead(f.session, 'evidence', SEARCH, signal()), { kind: 'ok', value: { ...FOUND, added_later: { kept: true } } });
    // The service refuses what it does not know, not this window.
    const sentinel = { anything: Symbol.for('unread') };
    const g = answering(refused('invalid_arguments'));
    assert.deepEqual(await relayRead(g.session, 'evidence', sentinel, signal()), { kind: 'refused', code: 'invalid_arguments', message: 'invalid_arguments.', retryable: false });
    assert.equal(((g.calls[0][0] as Rec).evidence_read as Rec).request, sentinel);
});

test('the location list has its own method', async () => {
    const f = answering({ status: 'location_tree', reply: PLACES });
    assert.deepEqual(await relayRead(f.session, 'tree', TREE, signal()), { kind: 'ok', value: PLACES });
    assert.deepEqual(f.calls, [[{ location_tree: { request: TREE } }]]);
});

test('a refusal keeps its code, details, context and waiting time', async () => {
    const context = { ...CONTEXT, publications: [{ index_id: INDEX, revision: null }] };
    const f = answering(refused('publication_busy', { retryable: true, retry_after_ms: 200, details: { kind: 'changed', what: 'publication' }, context }));
    assert.deepEqual(await relayRead(f.session, 'evidence', SEARCH, signal()),
        { kind: 'refused', code: 'publication_busy', message: 'publication_busy.', retryable: true, retryAfterMs: 200, details: { kind: 'changed', what: 'publication' }, context });
});

test('lost access is a refusal, never an empty answer', async () => {
    const f = answering(refused('scoped_read_unavailable'));
    assert.deepEqual(await relayRead(f.session, 'evidence', SEARCH, signal()), { kind: 'refused', code: 'scoped_read_unavailable', message: 'scoped_read_unavailable.', retryable: false });
});

for (const [name, reply, expected] of [
    ['the connection closed after the request', { status: 'failure', code: 'service_channel_disconnected' }, { kind: 'cut_off' }],
    ['the service is stopping', { status: 'failure', code: 'service_stopping' }, { kind: 'unreachable' }],
    ['another service took the place of this one', { status: 'failure', code: 'service_restarted' }, { kind: 'restarted' }],
    ['another service took the place of this one, said by the read', { status: 'evidence_read_failed', error: { code: 'service_restarted', message: 'The service was restarted.', retryable: true } }, { kind: 'restarted' }],
    ['another service took the place of this one, said by the session', new SessionError('service_restarted', true, true), { kind: 'restarted' }],
    ['the service does not know the read', { status: 'failure', code: 'control_method_refused' }, { kind: 'not_served' }],
    ['a reply of another method', { status: 'location_tree', reply: {} }, { kind: 'refused', code: 'location_tree', message: '', retryable: false }],
    ['the program is not verified', new AirkctlUnavailable('service_stopped'), { kind: 'unreachable' }],
    ['the child ended before it took the request', new SessionError('session_closed', false), { kind: 'unreachable' }],
    ['the child ended after it took the request', new SessionError('session_closed', true), { kind: 'cut_off' }],
    ['the read took too long', new SessionError('session_deadline_exceeded', true, true), { kind: 'refused', code: 'read_attempt_expired', message: 'The read did not finish in time.', retryable: true }],
    ['too many reads wait', new SessionError('session_queue_full', true, false), { kind: 'refused', code: 'session_queue_full', message: 'AIRK is busy with other reads. Try again.', retryable: true }],
] as const) {
    test(`${name}: ${expected.kind}`, async () => {
        const noted: string[] = [];
        assert.deepEqual(await relayRead(answering(reply as Rec | Error).session, 'evidence', SEARCH, signal(), code => noted.push(code)), expected);
        // The native code goes to the AIRK log. A reply of another method has none.
        const { code, error } = reply as { code?: string; error?: { code: string } }, native = reply instanceof AirkctlUnavailable ? 'service_stopped' : code ?? error?.code;
        assert.deepEqual(noted, native === undefined ? [] : [native]);
    });
}

test('a question that the page ended gives no late answer', async () => {
    const ended = new AbortController();
    let answer!: (reply: Rec) => void;
    const session = { control: () => new Promise<Rec>(resolve => { answer = resolve; }) } as never;
    const read = relayRead(session, 'evidence', {}, ended.signal);
    ended.abort(); answer({ status: 'evidence_read', reply: { search: { items: ['secret'] } } });
    assert.deepEqual(await read, { kind: 'cancelled' });
    const f = answering({ status: 'evidence_read', reply: {} });
    assert.deepEqual(await relayRead(f.session, 'evidence', {}, ended.signal), { kind: 'cancelled' });
    assert.equal(f.calls.length, 0, 'an ended question starts no read');
});
