// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { PassThrough } from 'node:stream';
import test from 'node:test';
import type { ChildProcess } from 'node:child_process';
import { createHash } from 'node:crypto';
import type { SelectedScopeObservation } from '../generated/i2';
import { WorkbenchOwnerClient, WorkbenchOwnerError } from '../airkctl/workbenchOwner';
import { FrameReader } from '../airkctl/session';
import { nativePreview } from '../workbench/model';

const hex = (value: string) => value.repeat(32);
const scope: SelectedScopeObservation = { identity: 'ab'.repeat(32), index_ids: ['idx_' + hex('1')], project_ids: [], member_availability: 'report',
    selection: { catalog_revision: 1, owner: 'window', scope_identity: 'cd'.repeat(32) } };
const client = { id: 'claude', label: 'Claude', version: '1', executable: '/fixture/claude', workingDirectory: '/workspace', destination: 'fixture',
    billingMode: 'unknown' as const, editModes: ['automatic' as const], supportsResume: true, capabilitiesVerified: true, permissionRelay: false };
const binding = { adapter_id: client.id, adapter_version: client.version, destination: client.destination, effective_edit_mode: 'automatic' as const,
    executable: client.executable, history: { kind: 'fresh' as const }, intended_write_folder: client.workingDirectory, turn_kind: 'work' as const, working_directory: client.workingDirectory };
const draft = { prompt: 'fixture prompt', skill: null, history: [], contextEnabled: true, attachmentBudgetBytes: 4096, items: [], client,
    askBeforeEditing: false, scope };
const receipt = (packetId: string) => ({ adapter_id: client.id, adapter_version: client.version, allow_subagents: false, child_limit: 0,
    click_id: 'd'.repeat(32), conversation_id: 'e'.repeat(32), destination: client.destination, effective_edit_mode: 'automatic' as const,
    executable: client.executable, history: { kind: 'fresh' as const }, intended_write_folder: client.workingDirectory, owner_id: 'f'.repeat(32),
    packet_id: packetId, packet_sha256: createHash('sha256').update('', 'utf8').digest('hex'), process_owner_id: 'a'.repeat(32),
    read_scope_id: scope.selection.scope_identity, turn_kind: 'work' as const });
const snapshot = (packetId: string) => ({ receipt: receipt(packetId), phase: 'admitted' as const, stop_status: 'not_started' as const,
    terminal_kind: null, uncertain_reason: null, vendor_session_id: null, vendor_turn_id: null });

class FakeOwner extends EventEmitter {
    readonly stdin = new PassThrough();
    readonly stdout = new PassThrough();
    readonly stderr = new PassThrough();
    exitCode: number | null = null;
    signalCode = null;
    kills = 0;
    ended = false;
    readonly requests: any[] = [];
    readonly requestIds: string[] = [];
    private readonly reader = new FrameReader(1024 * 1024);
    constructor(private readonly handler: (request: any, owner: FakeOwner) => unknown | undefined) {
        super();
        this.stdin.on('data', bytes => {
            for (const body of this.reader.push(Buffer.from(bytes))) {
                const frame = JSON.parse(body.toString('utf8'));
                this.requests.push(frame.request); this.requestIds.push(frame.id);
                const outcome = this.handler(frame.request, this);
                if (outcome !== undefined) this.reply(frame.id, outcome);
            }
        });
        this.stdin.on('end', () => { this.ended = true; });
    }
    reply(requestId: string, outcome: unknown): void {
        const body = Buffer.from(JSON.stringify({ id: requestId, outcome }), 'utf8');
        const frame = Buffer.alloc(4 + body.length); frame.writeUInt32BE(body.length); body.copy(frame, 4);
        this.stdout.write(frame.subarray(0, 2)); this.stdout.write(frame.subarray(2));
    }
    kill(): boolean { this.kills++; this.exitCode = 1; return true; }
}

let packetSequence = 0;
function preparedOutcome() {
    const packetId = (++packetSequence).toString(16).padStart(32, '0'), attachment = '', packet = { schema: 'airk.workbench.turn-request/1' as const, packet_id: packetId,
        read_scope_id: scope.selection.scope_identity, destination: client.destination, prompt: draft.prompt, history: [], skill: null,
        context_enabled: true, attachment_budget_bytes: 4096, attachment_utf8: attachment, packet_sha256: createHash('sha256').update(attachment).digest('hex') };
    return { status: 'turn_prepared' as const, billing: 'unknown' as const, binding,
        result: { schema: 'airk.workbench.turn-result/1' as const, outcome: { status: 'ready' as const, request: packet,
            receipt: { packet_id: packetId, draft_revision: 'b'.repeat(32), destination: client.destination, packet_sha256: packet.packet_sha256,
                attachment_bytes: 0, attachment_budget_bytes: 4096, context_enabled: true, included_item_ids: [], omissions: [] } } } };
}
function hostHandler(request: any): unknown | undefined {
    if ('hello' in request) return { status: 'hello', protocol: 1, owner_id: hex('1'), lease_ms: 30_000 };
    if ('capabilities' in request) return { status: 'capabilities', clients: [{ adapter_id: 'claude', adapter_version: '1', available: true,
        billing: 'unknown', children_available: false, destination: 'fixture', edit_modes: ['automatic'], executable: '/fixture/claude', status_label: 'Claude', write_root_enforced: false }] };
    if ('prepare_turn' in request) return preparedOutcome();
    if ('workbench_admission_claim' in request) return { status: 'workbench_admission_held' };
    if ('send' in request) return { status: 'turn', turn: snapshot(request.send.packet.packet_id) };
    if ('stop' in request) return { status: 'turn', turn: snapshot('c'.repeat(32)) };
    if ('feedback_form' in request) return { status: 'feedback_form', form: {
        destination: 'github.com/iokaio/airk-feedback', notice: 'public notice', kinds: [], title_limit: 120, field_limit: 4096, body_limit: 16384,
    } };
    if ('feedback_prepare' in request) return { status: 'feedback_prepared', review: {
        review_id: 'a'.repeat(32), kind: 'feedback', destination: 'github.com/iokaio/airk-feedback', notice: 'public notice',
        title: request.feedback_prepare.title, body: 'exact body', title_bytes: 5, body_bytes: 10, review_sha256: 'b'.repeat(64),
        redactions: [], tracker_url: 'https://github.com/iokaio/airk-feedback/issues/new', prefill_url: null,
    } };
    if ('feedback_submit' in request) return { status: 'feedback_submitted', result: {
        status: 'posted', message: 'posted', issue_url: 'https://github.com/iokaio/airk-feedback/issues/1',
    } };
    if ('renew_owner' in request) return { status: 'owner_renewed', lease_ms: 30_000 };
    if ('close_owner' in request) return { status: 'owner_closed' };
    if ('feedback_discard' in request) return { status: 'feedback_discarded' };
    return { status: 'refused', code: 'unexpected_request', retryable: false };
}
function factory(handler: (request: any, owner: FakeOwner) => unknown | undefined = hostHandler, requestTimeoutMs = 30) {
    const children: FakeOwner[] = [];
    const client = new WorkbenchOwnerClient(() => ({ path: '/verified/airkctl', sha256: 'a'.repeat(64), version: 'fixture' }), () => '/workspace', {
        launch: () => { const child = new FakeOwner(handler); children.push(child); return child as unknown as ChildProcess; }, requestTimeoutMs,
    });
    return { client, children };
}

test('Workbench owner opens lazily, frames requests and closes on panel teardown', async () => {
    const f = factory(); assert.equal(f.children.length, 0);
    const clients = await f.client.clients(); assert.equal(f.children.length, 1); assert.equal(clients[0]?.id, 'claude');
    assert.deepEqual(Object.keys(f.children[0].requests[0]), ['hello']);
    f.client.close(); await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(Object.keys(f.children[0].requests.at(-1)!), ['close_owner']); assert.equal(f.children[0].ended, true);
});

test('prepared packets are claimed once and binding changes never reach the native Send', async () => {
    const f = factory();
    const prepared = nativePreview(await f.client.prepare(draft, '9'.repeat(32)));
    await f.client.send(prepared, client, false, scope);
    await assert.rejects(f.client.send(prepared, client, false, scope), /already consumed/);
    assert.equal(f.children[0].requests.filter(request => 'workbench_admission_claim' in request).length, 1);
    const refreshed = nativePreview(await f.client.prepare(draft, '8'.repeat(32)));
    await assert.rejects(f.client.send(refreshed, { ...client, id: 'other' }, false, scope), /binding changed/);
    assert.equal(f.children[0].requests.filter(request => 'send' in request).length, 1);
});

test('feedback preparation and Submit use only generated owner frames', async () => {
    const f = factory();
    const form = await f.client.feedbackForm();
    assert.equal(form.destination, 'github.com/iokaio/airk-feedback');
    const review = await f.client.feedbackPrepare({ kind: 'feedback', title: 'Title', fields: [], include_diagnostics: false });
    const result = await f.client.feedbackSubmit(review.review_id);
    assert.equal(result.status, 'posted');
    assert.deepEqual(f.children[0].requests.slice(1).map(request => Object.keys(request)[0]), [
        'feedback_form', 'feedback_prepare', 'feedback_submit',
    ]);
    assert.deepEqual(f.children[0].requests.at(-1), {
        feedback_submit: { review_id: review.review_id, duplicate_risk_digest: null },
    });
});

test('closing during feedback ends the native connection without queuing Discard or retaining an owner', async () => {
    let dispatched!: () => void;
    const started = new Promise<void>(resolve => { dispatched = resolve; });
    const f = factory(request => {
        if ('feedback_submit' in request) { dispatched(); return undefined; }
        return hostHandler(request);
    }, 1_000);
    const review = await f.client.feedbackPrepare({ kind: 'feedback', title: 'Title', fields: [], include_diagnostics: false });
    const delivery = f.client.feedbackSubmit(review.review_id, review.review_sha256);
    const ended = assert.rejects(delivery, /owner closed/);
    await started;

    const owner = f.children[0];
    await f.client.feedbackDiscard();
    f.client.close();
    await ended;
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(f.client.isClosed(), true);
    assert.equal(owner.ended, true);
    assert.equal(owner.kills, 0, 'the bounded native delivery can finish during transport shutdown');
    assert.deepEqual(owner.requests.slice(-2), [
        { feedback_submit: { review_id: review.review_id, duplicate_risk_digest: review.review_sha256 } },
        { close_owner: {} },
    ]);
    owner.exitCode = 0;
    owner.emit('exit', 0, null);
    await assert.rejects(f.client.feedbackForm(), /owner is closed/);
    assert.equal(f.children.length, 1, 'the closed client cannot respawn an owner');
});

test('a refreshed prepare evicts earlier preview claims', async () => {
    const f = factory();
    const older = nativePreview(await f.client.prepare(draft, '9'.repeat(32)));
    await f.client.prepare(draft, '8'.repeat(32));
    await assert.rejects(f.client.send(older, client, false, scope), /already consumed|lost owner/);
});

test('owner loss between claim and send refuses without dispatching Send on the respawned host', async () => {
    let held: string | undefined, owner: FakeOwner | undefined;
    const handler = (request: any, child: FakeOwner): unknown | undefined => {
        if ('workbench_admission_claim' in request) { owner = child; held = child.requestIds.at(-1); return undefined; }
        return hostHandler(request);
    };
    const f = factory(handler), preview = nativePreview(await f.client.prepare(draft, '9'.repeat(32)));
    const sending = f.client.send(preview, client, false, scope);
    await new Promise(resolve => setImmediate(resolve));
    assert.ok(held && owner);
    const oldOwner = owner;
    oldOwner.reply(held!, { status: 'workbench_admission_held' });
    oldOwner.emit('exit', 1, null);
    await f.client.clients();
    await assert.rejects(sending, /owner changed|lost owner|unavailable/);
    assert.equal(f.children.flatMap(child => child.requests).filter(request => 'send' in request).length, 0);
});

test('owner loss fences stale previews and Stop attempts before a respawn', async () => {
    const f = factory(); const preview = nativePreview(await f.client.prepare(draft, '9'.repeat(32)));
    f.children[0].emit('exit', 1, null);
    await assert.rejects(f.client.send(preview, client, false, scope), /lost owner/);
    await assert.rejects(f.client.stop(), /current owner/);
    await f.client.clients(); assert.equal(f.children.length, 2); assert.ok(f.children[0].kills > 0);
    await assert.rejects(f.client.send(preview, client, false, scope), /lost owner/);
    await assert.rejects(f.client.stop(), /current owner/);
});

test('native refusals and bounded request failures retain their codes', async () => {
    const refused = factory(request => 'hello' in request ? hostHandler(request) : { status: 'refused', code: 'route_refused', retryable: true });
    await assert.rejects(refused.client.clients(), error => error instanceof WorkbenchOwnerError && error.code === 'route_refused' && error.retryable);
    const noReply = factory(request => 'hello' in request ? hostHandler(request) : undefined);
    await assert.rejects(noReply.client.clients(), error => error instanceof WorkbenchOwnerError && error.code === 'workbench_owner_timeout');
    assert.ok(noReply.children[0].kills > 0);
    const badHello = factory(() => ({ status: 'refused', code: 'owner_unverified', retryable: false }));
    await assert.rejects(badHello.client.clients(), error => error instanceof WorkbenchOwnerError && error.code === 'owner_unverified');
    assert.ok(badHello.children[0].kills > 0);
});
