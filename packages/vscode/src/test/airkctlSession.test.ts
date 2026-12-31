// SPDX-License-Identifier: Apache-2.0
// Session protocol 2 client against the reviewed frames in
// fixtures/wire/airkctl_session_frames.json, plus client behavior over an
// injected child and clock: hello identity, relayed control methods, busy
// retry, deadline cancel, events and the reviewed Admin calls.
import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { PassThrough } from 'node:stream';
import { EventEmitter, once } from 'node:events';
import {
    AirkctlSession, decodeFrame, encodeRequest, FrameReader, MAX_IN_FLIGHT, MAX_REQUEST_FRAME_BYTES, MAX_RESPONSE_FRAME_BYTES, requestFrameValid, SESSION_PROTOCOL, SessionError, type ClientEvent, type SessionChild,
} from '../airkctl/session';
import { exitClass, parseErrorLine, splitErrorLine } from '../airkctl/runner';
import { READ_TRANSPORT_DEADLINE_MS } from '../generated/readBudget';

const repo = path.resolve(__dirname, '../../../..');
type Case = { name: string; json: Record<string, any> };
const frames = JSON.parse(fs.readFileSync(path.join(repo, 'fixtures/wire/airkctl_session_frames.json'), 'utf8')) as
    { schema: string; protocol: number; budgets: Record<string, number>; requests: Case[]; invalid_requests: Case[]; responses: Case[]; events: Case[]; invalid_events: Case[] };
const cases = (key: 'requests' | 'invalid_requests' | 'responses' | 'events' | 'invalid_events') => { assert.ok(frames[key].length > 0, `${key}: zero cases is a failure`); return frames[key]; };

/** The fixture also has the frames of clients that call commands or subscribe. This client sends and reads only these. */
const SENT = ['hello', 'control', 'cancel'], READ = ['hello', 'control', 'failed', 'refused', 'cancelled'];
const kindOf = (item: Case) => Object.keys(item.json.request)[0];

test('the frame budgets are those of the reviewed fixture', () => {
    assert.equal(frames.schema, 'airk.wire-fixture.airkctl-session-frames/1');
    assert.equal(SESSION_PROTOCOL, 2);
    assert.equal(frames.protocol, 2);
    assert.deepEqual([MAX_REQUEST_FRAME_BYTES, MAX_RESPONSE_FRAME_BYTES, MAX_IN_FLIGHT], [196608, 16777216, 8]);
    assert.deepEqual([frames.budgets.max_request_frame_bytes, frames.budgets.max_response_frame_bytes, frames.budgets.max_in_flight], [196608, 16777216, 8]);
});
const transportBudgets = JSON.parse(fs.readFileSync(path.join(repo, 'fixtures/split/i2/transport_budget.json'), 'utf8')) as {
    schema: string; operation_deadline_ms: number; cases: { name: string; json: { request: Record<string, unknown> }; valid: boolean }[];
};
test('an Admin call has the time of the operation and five seconds for its delivery', () => {
    assert.equal(transportBudgets.schema, 'airk.i2-transport-budget/1');
    assert.equal(transportBudgets.operation_deadline_ms, 120000);
    assert.equal(READ_TRANSPORT_DEADLINE_MS, 125000);
    const rows = transportBudgets.cases.filter(row => row.json.request.admin_call);
    assert.equal(rows.length, 4);
    for (const row of rows) { assert.equal(requestFrameValid(row.json), row.valid, row.name); }
});
test('session requests: every reviewed request of this client encodes to exactly its JSON', () => {
    const own = cases('requests').filter(item => SENT.includes(kindOf(item)));
    assert.deepEqual(own.map(kindOf), ['hello', 'control', 'cancel']);
    for (const item of own) {
        assert.ok(requestFrameValid(item.json), item.name);
        const frame = encodeRequest(item.json.id, item.json.request);
        assert.equal(frame.readUInt32BE(0), frame.length - 4, item.name);
        assert.deepEqual(JSON.parse(frame.subarray(4).toString('utf8')), item.json, item.name);
    }
});
test('session requests: invalid requests and the requests of other clients are refused before sending', () => {
    const refused = [...cases('invalid_requests'), ...cases('requests').filter(item => !SENT.includes(kindOf(item)))];
    assert.equal(refused.length, 18);
    for (const item of refused) {
        assert.equal(requestFrameValid(item.json), false, item.name);
        if (typeof item.json.id === 'string' && item.json.request && Object.keys(item.json).length === 2) {
            assert.throws(() => encodeRequest(item.json.id, item.json.request), { code: 'session_invalid_request', sent: false }, item.name);
        }
    }
});
test('session replies and events: reviewed frames decode; invalid events are refused', () => {
    const replies = cases('responses'), statusOf = (item: Case) => item.json.outcome.status as string;
    assert.equal(replies.filter(item => READ.includes(statusOf(item))).length, 9);
    for (const item of replies) {
        if (READ.includes(statusOf(item))) { assert.equal(decodeFrame(item.json).kind, 'reply', item.name); }
        else { assert.throws(() => decodeFrame(item.json), { code: 'session_invalid_response' }, item.name); }
    }
    for (const item of cases('events')) { assert.equal(decodeFrame(item.json).kind, 'event', item.name); }
    for (const item of cases('invalid_events')) { assert.throws(() => decodeFrame(item.json), SessionError, item.name); }
    assert.throws(() => decodeFrame({ id: '01'.repeat(16), outcome: { status: 'mystery' } }), SessionError);
});
test('exit classes and error lines follow the reviewed I2 fixtures', () => {
    const codes = JSON.parse(fs.readFileSync(path.join(repo, 'fixtures/split/i2/exit_codes.json'), 'utf8')) as { codes: { code: number; class: string }[]; unassigned: number[] };
    for (const item of codes.codes) { assert.equal(exitClass(item.code), item.class); }
    for (const code of codes.unassigned) { assert.equal(exitClass(code), 'internal'); }
    const lines = JSON.parse(fs.readFileSync(path.join(repo, 'fixtures/split/i2/error_lines.json'), 'utf8')) as Record<'valid' | 'invalid' | 'rejected_after_decoding', Case[]>;
    for (const item of lines.valid) { assert.ok(parseErrorLine(item.json), item.name); }
    for (const item of [...lines.invalid, ...lines.rejected_after_decoding]) { assert.equal(parseErrorLine(item.json), undefined, item.name); }
    const line = JSON.stringify(lines.valid[1].json);
    assert.deepEqual(splitErrorLine(`warning\n${line}\n`), { stderr: 'warning\n', error: lines.valid[1].json });
    assert.deepEqual(splitErrorLine('plain failure\n'), { stderr: 'plain failure\n' });
});

// ---- Client behavior over a fake child ------------------------------------------

class FakeChild extends EventEmitter implements SessionChild {
    readonly stdin = new PassThrough(); readonly stdout = new PassThrough(); readonly stderr = new PassThrough();
    exitCode: number | null = null; signalCode: NodeJS.Signals | null = null;
    readonly requests: Record<string, any>[] = [];
    private readonly reader = new FrameReader(MAX_REQUEST_FRAME_BYTES);
    constructor(private readonly answer: (request: Record<string, any>, child: FakeChild) => void) {
        super();
        this.stdin.on('data', (bytes: Buffer) => { for (const frame of this.reader.push(bytes)) { const value = JSON.parse(frame.toString('utf8')); this.requests.push(value); this.answer(value, this); } });
        this.stdin.on('finish', () => { this.exitCode = 0; this.emit('exit'); });
    }
    send(value: unknown): void { const body = Buffer.from(JSON.stringify(value)); const head = Buffer.alloc(4); head.writeUInt32BE(body.length); this.stdout.write(Buffer.concat([head, body])); }
    kill(): boolean { this.signalCode = 'SIGTERM'; this.emit('exit'); return true; }
}
const IMAGE = { path: path.resolve('/opt/airk/bin/airk'), sha256: 'ab'.repeat(32), version: '1.9.0' };
const hello = (request: Record<string, any>, overrides: Record<string, unknown> = {}) => ({ id: request.id, outcome: {
    status: 'hello', protocol: 2, version: '1.9.0', i2_contract: 1, capabilities: ['session/2', 'admin-management/1'], executable_sha256: IMAGE.sha256,
    service_instance: '0a'.repeat(16), window_id: '0b'.repeat(16), ...overrides } });

test('hello names the client and contracts; a different identity is refused and never restarted', async () => {
    let launched = 0;
    const session = new AirkctlSession({ clientVersion: '1.9.0', launch: () => { launched++; return new FakeChild((request, child) => {
        if (request.request.hello) { child.send(hello(request, { executable_sha256: 'cd'.repeat(32) })); }
    }); } });
    session.bind(IMAGE);
    await assert.rejects(session.control('health'), (error: SessionError) => error.code === 'session_identity_mismatch');
    await assert.rejects(session.control('health'), (error: SessionError) => error.code === 'session_identity_mismatch');
    assert.equal(launched, 1, 'an image that answered another identity is not started again');
    session.dispose();
});

test('same-build replacement retires the old child while a compatible rebind keeps it', async () => {
    const children: FakeChild[] = [];
    const session = new AirkctlSession({ clientVersion: '1.9.0', launch: image => {
        const child = new FakeChild((request, me) => {
            if (request.request.hello) { me.send(hello(request, { window_id: image.installId })); return; }
            me.send({ id: request.id, outcome: { status: 'control', response: { status: 'health' } } });
        });
        children.push(child);
        return child;
    } });
    try {
        const predecessor = '41'.repeat(16), successor = '42'.repeat(16);
        session.bind({ ...IMAGE, installId: predecessor });
        await session.control('health');
        assert.equal(session.hello?.windowId, predecessor);
        session.bind({ ...IMAGE, installId: predecessor });
        await session.control('health');
        assert.equal(children.length, 1);
        const predecessorExited = once(children[0], 'exit', { signal: AbortSignal.timeout(2000) });
        session.bind({ ...IMAGE, installId: successor });
        await predecessorExited;
        await session.control('health');
        assert.equal(children.length, 2);
        assert.equal(session.hello?.windowId, successor);
        assert.notEqual(children[0].exitCode ?? children[0].signalCode, null);
    } finally { session.dispose(); }
});

test('a control method returns its complete reply; events reach listeners; busy is retried', async () => {
    let busy = 1;
    const children: FakeChild[] = [], request = { evidence_read: { request: { schema: 'airk.evidence/1' } } };
    const reply = { status: 'evidence_read', reply: { rows: [{ id: 'c1' }], next: null } };
    const session = new AirkctlSession({ clientVersion: '1.9.0', launch: () => { const child = new FakeChild((frame, me) => {
        if (frame.request.hello) {
            assert.deepEqual(frame.request.hello, { protocol: 2, client: { name: 'airk-vscode', version: '1.9.0' }, i2_contracts: [1] });
            me.send(hello(frame)); return;
        }
        if (busy-- > 0) { me.send({ id: frame.id, outcome: { status: 'failed', code: 'session_busy', retryable: true } }); return; }
        me.send({ event: { kind: 'resync', reason: 'overflow' } });
        me.send({ id: frame.id, outcome: { status: 'control', response: reply } });
    }); children.push(child); return child; } });
    session.bind(IMAGE);
    const events: ClientEvent[] = [];
    session.onEvent(event => events.push(event));
    try {
        assert.deepEqual(await session.control(request, 5000), reply);
        assert.deepEqual(events, [{ kind: 'resync', reason: 'overflow' }]);
        assert.equal(session.hello?.windowId, '0b'.repeat(16));
        const sent = children[0].requests.filter(frame => frame.request.control);
        assert.equal(sent.length, 2, 'session_busy alone is retried');
        for (const frame of sent) { assert.deepEqual(frame.request.control, { method: request }); }
    } finally { session.dispose(); }
});

test('a deadline answers at once, sends cancel and keeps no reply for the caller', async () => {
    const children: FakeChild[] = [];
    const session = new AirkctlSession({ clientVersion: '1.9.0', launch: () => { const child = new FakeChild((request, me) => {
        if (request.request.hello) { me.send(hello(request)); return; }
        if (request.request.cancel) { me.send({ id: request.id, outcome: { status: 'cancelled' } }); }
    }); children.push(child); return child; } });
    session.bind(IMAGE);
    await assert.rejects(session.control('health', 20), (error: SessionError) => error.code === 'session_deadline_exceeded' && error.sent);
    await new Promise(resolve => setImmediate(resolve));
    const target = children[0].requests.find(request => request.request.control)!.id;
    assert.ok(children[0].requests.some(request => request.request.cancel?.target === target));
    session.dispose();
});

test('a new image retires the session child and discards its later events', async () => {
    const children: FakeChild[] = [], seen: ClientEvent[] = [];
    let image = IMAGE;
    const session = new AirkctlSession({ clientVersion: '1.9.0', launch: () => {
        const expected = image, child = new FakeChild((request, me) => {
            if (request.request.hello) { me.send(hello(request, { executable_sha256: expected.sha256 })); }
            else { me.send({ id: request.id, outcome: { status: 'control', response: { status: 'health' } } }); }
        });
        children.push(child); return child;
    } });
    session.onEvent(event => seen.push(event));
    try {
        session.bind(image); await session.control('health');
        image = { ...IMAGE, sha256: 'cd'.repeat(32) }; session.bind(image);
        assert.deepEqual(seen, [{ kind: 'session_lost', code: 'session_image_changed' }]);
        await session.control('health');
        assert.equal(children.length, 2);
        children[0].send({ event: { kind: 'resync', reason: 'overflow' } });
        assert.equal(seen.length, 1, 'detached stdout cannot publish stale events');
        session.unbind(); assert.equal(seen.length, 2, 'unbind retires the generation once');
    } finally { session.dispose(); }
});

test('a queued Admin deadline floors fractional time and never sends after it ended', async () => {
    for (const [observed, expected] of [[8.4, 1], [9.6, 0], [10, 0]] as const) {
        let now = 0, child!: FakeChild;
        const held: Record<string, any>[] = [], answer = (request: Record<string, any>) => ({ id: request.id, outcome: { status: 'control', response: {} } });
        const session = new AirkctlSession({ clientVersion: '1.9.0', timers: { now: () => now, set: callback => callback, clear: () => {} },
            launch: () => child = new FakeChild((request, me) => {
                if (request.request.hello) { me.send(hello(request)); return; }
                if (request.request.control?.method === 'hold') { held.push(request); return; }
                if (request.request.control) { me.send(answer(request)); return; }
                if (request.request.admin_call) { me.send({ id: request.id, outcome: { status: 'admin_chunk', chunk: { http_status: 200, total_bytes: 2, offset: 0, data: [123, 125], done: true } } }); }
            }) });
        const blockers: Promise<unknown>[] = [];
        try {
            session.bind(IMAGE); await session.control('health');
            for (let n = 0; n < MAX_IN_FLIGHT; n++) { const blocked = session.control('hold', 1000); blockers.push(blocked); void blocked.catch(() => {}); }
            assert.equal(held.length, MAX_IN_FLIGHT);
            const pending = session.adminCall(session.captureAdmin(), 'logs.recent', {}, { deadlineMs: 10 });
            void pending.catch(() => {});
            now = observed; child.send(answer(held[0]));
            if (expected === 0) { await assert.rejects(pending, (error: SessionError) => error.code === 'session_deadline_exceeded' && !error.sent); }
            else { await pending; }
            assert.deepEqual(child.requests.flatMap(frame => frame.request.admin_call ? [frame.request.admin_call.deadline_ms] : []), expected === 0 ? [] : [expected], `at ${observed}`);
        } finally { session.dispose(); await Promise.allSettled(blockers); }
    }
});

// The native service runs two Admin calls at once and refuses a third before it starts.
// Each test answers the fake child itself and moves the clock itself.
async function adminFixture() {
    const alarms = new Map<number, { at: number; run(): void }>();
    const clock = {
        now: 0, next: 1,
        advance(ms: number) {
            clock.now += ms;
            for (const [id, alarm] of [...alarms]) if (alarm.at <= clock.now && alarms.delete(id)) alarm.run();
        },
    };
    const children: FakeChild[] = [];
    const session = new AirkctlSession({ clientVersion: '1.9.0',
        timers: { now: () => clock.now, set: (run, ms) => { alarms.set(clock.next, { at: clock.now + ms, run }); return clock.next++; }, clear: id => { alarms.delete(id as number); } },
        launch: () => {
            const child = new FakeChild((request, me) => {
                if (request.request.hello) me.send(hello(request));
                if (request.request.control) me.send({ id: request.id, outcome: { status: 'control', response: {} } });
                if (request.request.admin_close) me.send({ id: request.id, outcome: { status: 'admin_closed' } });
            });
            children.push(child);
            return child;
        } });
    session.bind(IMAGE);
    await session.control('health');
    const identity = session.captureAdmin();
    const ended: Record<string, string> = {};
    return {
        session, identity, clock, children, ended,
        turn: () => new Promise(resolve => setImmediate(resolve)),
        call(name: string, options: Parameters<AirkctlSession['adminCall']>[3] = {}, by = identity) {
            void session.adminCall(by, name, {}, options).then(reply => { ended[name] = reply.body; },
                (error: SessionError) => { ended[name] = `${error.code}, ${error.sent ? 'sent' : 'not sent'}, ${error.outcomeUnknown ? 'unknown' : 'definite'}`; });
        },
        /** The operations that reached this child, in order. */
        sent: (child = children[0]) => child.requests.flatMap(frame => frame.request.admin_call ? [frame.request.admin_call.operation] : []),
        frame: (name: string, child = children[0]) => child.requests.find(frame => frame.request.admin_call?.operation === name)!,
        chunk(id: string, text: string, offset = 0, total = text.length, child = children[0]) {
            child.send({ id, outcome: { status: 'admin_chunk', chunk: { http_status: 200, total_bytes: total, offset,
                data: [...Buffer.from(text)], done: offset + text.length === total } } });
        },
    };
}

test('a third Admin call waits for a place, in order of arrival, and is sent once with its remaining time', async () => {
    const at = await adminFixture();
    try {
        for (const name of ['first', 'second', 'third', 'fourth']) at.call(name, { deadlineMs: 1000 });
        assert.deepEqual(at.sent(), ['first', 'second']);
        at.clock.advance(250);
        at.chunk(at.frame('second').id, '{"a":2}');
        await at.turn();
        assert.deepEqual(at.sent(), ['first', 'second', 'third']);
        assert.equal(at.frame('first').request.admin_call.deadline_ms, 1000);
        assert.equal(at.frame('third').request.admin_call.deadline_ms, 750);
        at.chunk(at.frame('third').id, '{"a":3}');
        await at.turn();
        at.chunk(at.frame('first').id, '{"a":1}');
        at.chunk(at.frame('fourth').id, '{"a":4}');
        await at.turn();
        assert.deepEqual(at.sent(), ['first', 'second', 'third', 'fourth']);
        assert.deepEqual(at.ended, { first: '{"a":1}', second: '{"a":2}', third: '{"a":3}', fourth: '{"a":4}' });
    } finally { at.session.dispose(); }
});

test('an Admin call that ends while it waits was never sent and fails definitely', async () => {
    const at = await adminFixture();
    try {
        const stop = new AbortController();
        let admitted = true;
        at.call('first');
        at.call('second');
        at.call('expires', { deadlineMs: 100 });
        at.call('stopped', { signal: stop.signal });
        at.call('refused', { admit: () => admitted });
        at.clock.advance(100);
        stop.abort();
        await at.turn();
        assert.deepEqual({ ...at.ended }, { expires: 'session_deadline_exceeded, not sent, definite', stopped: 'session_aborted, not sent, definite' });
        // Whether a call is still wanted is asked again when its turn comes.
        admitted = false;
        at.chunk(at.frame('first').id, '{}');
        await at.turn();
        assert.equal(at.ended.refused, 'admin_context_changed, not sent, definite');
        at.call('last');
        await at.turn();
        assert.deepEqual(at.sent(), ['first', 'second', 'last']);
        assert.deepEqual(at.children[0].requests.filter(frame => frame.request.admin_cancel), []);
    } finally { at.session.dispose(); }
});

test('an Admin reply in several parts keeps its place until the last part', async () => {
    const at = await adminFixture();
    try {
        for (const name of ['long', 'second', 'third']) at.call(name);
        const { id } = at.frame('long');
        at.chunk(id, '{"a"', 0, 7);
        await at.turn();
        const read = at.children[0].requests.at(-1)!;
        assert.deepEqual(read.request, { admin_read: { target: id, offset: 4 } });
        assert.deepEqual(at.sent(), ['long', 'second']);
        at.chunk(read.id, ':1}', 4, 7);
        await at.turn();
        assert.deepEqual(at.sent(), ['long', 'second', 'third']);
        assert.deepEqual(at.ended, { long: '{"a":1}' });
    } finally { at.session.dispose(); }
});

test('a failed, expired or stopped Admin call gives its place to the next one', async () => {
    const at = await adminFixture();
    try {
        const stop = new AbortController();
        at.call('failed');
        at.call('expires', { deadlineMs: 100 });
        for (const name of ['third', 'fourth', 'fifth']) at.call(name, name === 'third' ? { signal: stop.signal } : {});
        at.children[0].send({ id: at.frame('failed').id, outcome: { status: 'failed', code: 'admin_outcome_unknown', retryable: false } });
        await at.turn();
        assert.deepEqual(at.sent(), ['failed', 'expires', 'third']);
        at.clock.advance(100);
        await at.turn();
        assert.deepEqual(at.sent(), ['failed', 'expires', 'third', 'fourth']);
        stop.abort();
        await at.turn();
        assert.deepEqual(at.sent(), ['failed', 'expires', 'third', 'fourth', 'fifth']);
        assert.deepEqual(at.ended, { failed: 'admin_outcome_unknown, sent, unknown', expires: 'session_deadline_exceeded, sent, unknown',
            third: 'session_aborted, sent, unknown' });
    } finally { at.session.dispose(); }
});

test('closing Admin does not wait for a place, and the waiting calls are not sent', async () => {
    const at = await adminFixture();
    try {
        for (const name of ['first', 'second', 'third']) at.call(name);
        await at.session.adminClose(at.identity);
        assert.ok(at.children[0].requests.some(frame => frame.request.admin_close));
        at.chunk(at.frame('first').id, '{}');
        await at.turn();
        assert.deepEqual(at.sent(), ['first', 'second']);
        assert.equal(at.ended.third, 'admin_context_changed, not sent, definite');
    } finally { at.session.dispose(); }
});

// The service ends an Admin session after 30 minutes without a call. Its session process then answers no
// further Admin call, so the window ends its own session and takes another process for the next one.
test('an Admin session that the service ended is replaced with another session process', async () => {
    const at = await adminFixture();
    try {
        const statuses: number[] = [];
        at.call('first', { onStatus: status => statuses.push(status) });
        at.call('second', { onStatus: status => statuses.push(status) });
        // As the session process says when the service refuses the session of a call.
        at.children[0].send({ id: at.frame('first').id, outcome: { status: 'failed', code: 'admin_session_ended_outcome_unknown', retryable: false } });
        // It refuses what it gets after that, and sends nothing of it to the service.
        at.children[0].send({ id: at.frame('second').id, outcome: { status: 'refused', code: 'admin_session_closing', retryable: false } });
        await at.turn();
        assert.deepEqual({ ...at.ended }, { first: 'admin_session_ended_outcome_unknown, sent, unknown', second: 'admin_context_changed, not sent, definite' });
        assert.deepEqual(statuses, [401]);
        assert.equal(at.session.adminCurrent(at.identity), false);
        // The process of the ended session gives no other session.
        assert.throws(() => at.session.captureAdmin(), (error: SessionError) => error.code === 'admin_close_unconfirmed');
        at.session.alignAdminService(undefined, true);
        assert.throws(() => at.session.captureAdmin(), (error: SessionError) => error.code === 'admin_context_unavailable');
        await at.session.control('health');
        assert.equal(at.children.length, 2);
        const next = at.session.captureAdmin();
        assert.notEqual(next, at.identity);
        at.call('third', {}, next);
        at.chunk(at.frame('third', at.children[1]).id, '{"a":3}', 0, 7, at.children[1]);
        await at.turn();
        assert.equal(at.ended.third, '{"a":3}');
        // A second page that asks for the same finds the new session and leaves its process alone.
        at.session.alignAdminService(undefined, true);
        assert.equal(at.session.adminCurrent(next), true);
        assert.equal(at.session.launches, 2);
        assert.deepEqual(at.sent(), ['first', 'second']);
    } finally { at.session.dispose(); }
});

test('only a session process that closes its Admin session ends the session of the window', async () => {
    const at = await adminFixture();
    try {
        const statuses: number[] = [];
        // Another refusal leaves the session as it is. What became of the call is not known.
        at.call('other', { onStatus: status => statuses.push(status) });
        at.children[0].send({ id: at.frame('other').id, outcome: { status: 'refused', code: 'admin_response_unavailable', retryable: false } });
        await at.turn();
        assert.equal(at.ended.other, 'session_cancelled, sent, unknown');
        assert.equal(at.session.adminCurrent(at.identity), true);
        at.call('closing', { onStatus: status => statuses.push(status) });
        at.children[0].send({ id: at.frame('closing').id, outcome: { status: 'refused', code: 'admin_session_closing', retryable: false } });
        await at.turn();
        // The process sent nothing, so the call has no status and its failure is definite.
        assert.equal(at.ended.closing, 'admin_context_changed, not sent, definite');
        assert.deepEqual(statuses, []);
        assert.equal(at.session.adminCurrent(at.identity), false);
        at.call('late');
        await at.turn();
        assert.equal(at.ended.late, 'admin_context_changed, not sent, definite');
        assert.deepEqual(at.sent(), ['other', 'closing']);
        at.session.alignAdminService(undefined, true);
        await at.session.control('health');
        assert.equal(at.session.launches, 2);
    } finally { at.session.dispose(); }
});

test('a lost child and a disposed session end every Admin call and free both places', async () => {
    const at = await adminFixture();
    try {
        for (const name of ['first', 'second', 'third']) at.call(name);
        at.children[0].kill();
        await at.turn();
        assert.deepEqual({ ...at.ended }, { first: 'session_closed, sent, unknown', second: 'session_closed, sent, unknown',
            third: 'admin_context_changed, not sent, definite' });
        const restarted = at.session.control('health');
        at.clock.advance(500);
        await restarted;
        const identity = at.session.captureAdmin();
        for (const name of ['fourth', 'fifth', 'sixth']) at.call(name, {}, identity);
        assert.deepEqual(at.sent(at.children[1]), ['fourth', 'fifth']);
        at.session.dispose();
        await at.turn();
        assert.equal(at.ended.fifth, 'session_disposed, sent, unknown');
        assert.equal(at.ended.sixth, 'session_disposed, not sent, definite');
    } finally { at.session.dispose(); }
});
