// SPDX-License-Identifier: Apache-2.0
import { contextScoringLines, nativeContextSelection } from '../scoringPresentation';
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { PassThrough } from 'node:stream';
import test from 'node:test';
import { createHash } from 'node:crypto';
import type { SelectedScopeObservation, WorkbenchPublicationBinding } from '../generated/i2';
import { WorkbenchOwnerClient, WorkbenchOwnerError, WorkbenchSnapshotWarningError } from '../airkctl/workbenchOwner';
import { AirkctlSession, FrameReader } from '../airkctl/session';
import { draftFor, initialComposer, nativePreview } from '../workbench/model';

const hex = (value: string) => value.repeat(32);
const scope: SelectedScopeObservation = { identity: 'ab'.repeat(32), index_ids: ['idx_' + hex('1')], project_ids: [], member_availability: 'report',
    selection: { catalog_revision: 1, owner: 'window', scope_identity: 'cd'.repeat(32) } };
const previewBinding: WorkbenchPublicationBinding = { scope, publication_vector: {
    authority: 'ef'.repeat(32), observed_from_unix_ms: 100, observed_to_unix_ms: 110,
    members: [{ index_id: scope.index_ids[0], state: 'unpublished' }],
} };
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
    reply(requestId: string, outcome: unknown): void { this.frame({ id: requestId, outcome }); }
    event(event: unknown): void { this.frame({ event }); }
    private frame(value: unknown): void {
        const body = Buffer.from(JSON.stringify(value), 'utf8');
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
    return { status: 'turn_prepared' as const, billing: 'unknown' as const, binding, preview_binding: previewBinding,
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
function factory(handler: (request: any, owner: FakeOwner) => unknown | undefined = hostHandler,
    timeoutMs = 1500, capabilities = ['workbench-owner-broker/1']) {
    const children: FakeOwner[] = [];
    const image = { path: '/verified/airk', sha256: 'a'.repeat(64), version: 'fixture' };
    const session = new AirkctlSession({ clientVersion: 'fixture', launch: () => {
        const child = new FakeOwner((request, owner) => {
            if (request.hello?.protocol === 2) return {
                status: 'hello', protocol: 2, version: image.version, i2_contract: 1, capabilities,
                executable_sha256: image.sha256, window_id: hex('4'), service_instance: hex('5'),
            };
            if ('control' in request) return { status: 'control', response: { ok: true } };
            return handler(request, owner);
        });
        children.push(child);
        return child;
    } });
    session.bind(image);
    const client = new WorkbenchOwnerClient(session, () => '/workspace', timeoutMs);
    return { client, children, session };
}

test('Workbench owner reuses the W4 session and closes without ending the window', async () => {
    const f = factory(); assert.equal(f.children.length, 0);
    await f.session.control({});
    const clients = await f.client.clients(); assert.equal(f.children.length, 1); assert.equal(clients[0]?.id, 'claude');
    const child = f.children[0];
    assert.equal(child.requests[0].hello.protocol, 2);
    assert.deepEqual(child.requests[2].hello, { protocol: 1, owner_kind: 'vscode_panel' });
    f.client.close(); await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(Object.keys(child.requests.at(-1)!), ['close_owner']);
    assert.equal(child.ended, false);
    assert.deepEqual(await f.session.control({}), { ok: true });
    f.session.dispose();
});

test('an older session without the broker capability receives no Workbench frame', async () => {
    const f = factory(hostHandler, 100, []);
    await assert.rejects(f.client.clients(), error => error instanceof WorkbenchOwnerError && error.code === 'workbench_owner_unverified');
    assert.equal(f.children[0].requests.length, 1);
    f.client.close(); f.session.dispose();
});

test('an expired native Send asks for another preview and consumes its old click', async () => {
    const f = factory(request => 'send' in request
        ? { status: 'refused', code: 'workbench_send_claim_expired', retryable: false }
        : hostHandler(request));
    try {
        const preview = nativePreview(await f.client.prepare(draft, '9'.repeat(32)));
        await assert.rejects(f.client.send(preview, client, false), error =>
            error instanceof WorkbenchOwnerError && error.code === 'workbench_send_claim_expired'
            && error.message === 'This Send expired before it started. Preview again.');
        await assert.rejects(f.client.send(preview, client, false), /already consumed/);
        assert.equal(f.children[0].requests.filter(request => 'send' in request).length, 1);
    } finally {
        f.client.close();
        f.session.dispose();
    }
});

test('prepared packets are claimed once and binding changes never reach the native Send', async () => {
    const f = factory();
    const prepared = nativePreview(await f.client.prepare(draft, '9'.repeat(32)));
    await f.client.send(prepared, client, false);
    await assert.rejects(f.client.send(prepared, client, false), /already consumed/);
    const claims = f.children[0].requests.filter(request => 'workbench_admission_claim' in request);
    assert.equal(claims.length, 1);
    assert.deepEqual(claims[0].workbench_admission_claim.prepared.preview_binding, previewBinding);
    assert.deepEqual(f.children[0].requests.find(request => 'send' in request).send.packet, prepared.request);
    const refreshed = nativePreview(await f.client.prepare(draft, '8'.repeat(32)));
    await assert.rejects(f.client.send(refreshed, { ...client, id: 'other' }, false), /binding changed/);
    assert.equal(f.children[0].requests.filter(request => 'send' in request).length, 1);
});

for (const status of ['changed', 'could_not_verify'] as const) {
    test(`a native ${status} warning offers the same preview for Send anyway`, async t => {
        const sources = scope.index_ids.map(index_id => ({index_id, status}));
        const f = factory(request => {
            if ('workbench_admission_claim' in request) {
                const claim = request.workbench_admission_claim.prepared;
                assert.deepEqual(claim.preview_binding, previewBinding);
                assert.equal(claim.current_binding, undefined);
                if (!claim.send_anyway) return { status: 'snapshot_warning', sources };
            }
            return hostHandler(request);
        });
        t.after(() => { f.client.close(); f.session.dispose(); });
        const preview = nativePreview(await f.client.prepare(draft, hex('9')));
        await assert.rejects(f.client.send(preview, client, false),
            error => error instanceof WorkbenchSnapshotWarningError && (assert.deepEqual(error.sources, sources), true));
        assert.equal(f.children[0].requests.filter(request => 'send' in request).length, 0);
        await f.client.send({...preview, snapshotWarnings: sources}, client, false);
        const sends = f.children[0].requests.filter(request => 'send' in request);
        assert.equal(sends.length, 1);
        assert.deepEqual(sends[0].send.packet, preview.request);
    });
}

test('editor Help freezes a fresh guide-only draft and sends without child authority', async t => {
    const helpClient = { ...client, editModes: ['read_only' as const] };
    const f = factory(request => {
        if ('prepare_turn' in request) {
            const outcome = preparedOutcome(), draft = request.prepare_turn.draft;
            return { ...outcome, binding: { ...outcome.binding, effective_edit_mode: 'read_only', intended_write_folder: null, turn_kind: 'read_only' },
                result: { ...outcome.result, outcome: { ...outcome.result.outcome,
                    request: { ...outcome.result.outcome.request, prompt: draft.prompt, skill: draft.skill, context_enabled: false },
                    receipt: { ...outcome.result.outcome.receipt, context_enabled: false } } } };
        }
        if ('send' in request) {
            const turn = snapshot(request.send.packet.packet_id);
            return { status: 'turn', turn: { ...turn, receipt: { ...turn.receipt,
                effective_edit_mode: 'read_only', intended_write_folder: null, turn_kind: 'read_only' } } };
        }
        return hostHandler(request);
    });
    t.after(() => { f.client.close(); f.session.dispose(); });
    const outgoing = draftFor({ ...initialComposer(), helpChat: true, contextEnabled: true,
        askBeforeEditing: true, prompt: 'Where is Help?', clients: [helpClient], selectedClient: client.id,
    }, scope);
    const preview = nativePreview(await f.client.prepare(outgoing, '8'.repeat(32)));
    await f.client.send(preview, helpClient, true);
    const prepare = f.children[0].requests.find(request => 'prepare_turn' in request).prepare_turn;
    assert.deepEqual(prepare.history, { kind: 'fresh' });
    assert.deepEqual(prepare.draft.history, []);
    assert.equal(prepare.draft.context_enabled, false);
    assert.deepEqual(prepare.draft.evidence, []);
    assert.equal(prepare.draft.skill.name, 'Help chat');
    assert.equal(prepare.edit_mode, 'read_only');
    const send = f.children[0].requests.find(request => 'send' in request).send;
    assert.equal(send.edit_mode, 'read_only');
    assert.equal(send.turn_kind, 'read_only');
    assert.equal(send.allow_subagents, false);
    assert.deepEqual(send.packet, preview.request);
});

test('feedback preparation and Submit use only generated owner frames', async () => {
    const f = factory();
    const form = await f.client.feedbackForm();
    assert.equal(form.destination, 'github.com/iokaio/airk-feedback');
    const review = await f.client.feedbackPrepare({ kind: 'feedback', title: 'Title', fields: [], include_diagnostics: false });
    const result = await f.client.feedbackSubmit(review.review_id);
    assert.equal(result.status, 'posted');
    assert.deepEqual(f.children[0].requests.slice(2).map(request => Object.keys(request)[0]), [
        'feedback_form', 'feedback_prepare', 'feedback_submit',
    ]);
    assert.deepEqual(f.children[0].requests.at(-1), {
        feedback_submit: { review_id: review.review_id, duplicate_risk_digest: null },
    });
});

test('feedback delivery fences composer requests and an admission claim already in flight', async () => {
    let holdClaim = false;
    let claimId!: string, feedbackId!: string;
    let startedClaim!: () => void, startedFeedback!: () => void;
    const claimStarted = new Promise<void>(resolve => { startedClaim = resolve; });
    const feedbackStarted = new Promise<void>(resolve => { startedFeedback = resolve; });
    const f = factory((request, owner) => {
        if (holdClaim && 'workbench_admission_claim' in request) {
            claimId = owner.requestIds.at(-1)!;
            startedClaim();
            return undefined;
        }
        if ('feedback_submit' in request) {
            feedbackId = owner.requestIds.at(-1)!;
            startedFeedback();
            return undefined;
        }
        return hostHandler(request);
    }, 1_000);
    const first = nativePreview(await f.client.prepare(draft, '9'.repeat(32)));
    await f.client.send(first, client, false);
    const next = nativePreview(await f.client.prepare(draft, '8'.repeat(32)));
    holdClaim = true;
    const posting = (error: unknown) => error instanceof WorkbenchOwnerError && error.code === 'workbench_feedback_posting'
        && error.retryable && /still posting/.test(error.message);
    const interrupted = assert.rejects(f.client.send(next, client, false), posting);
    await claimStarted;

    const delivery = f.client.feedbackSubmit('a'.repeat(32));
    await feedbackStarted;
    const owner = f.children[0], frames = owner.requests.length;
    const initialSend = owner.requests.find(request => 'send' in request).send;
    for (const request of [
        () => f.client.clients(),
        () => f.client.prepare(draft, '7'.repeat(32)),
        () => f.client.send(next, client, false),
    ]) await assert.rejects(request(), posting);
    owner.reply(claimId, { status: 'workbench_admission_held' });
    await interrupted;
    assert.equal(owner.requests.length, frames, 'no composer frame is queued behind feedback');

    owner.reply(feedbackId, hostHandler({ feedback_submit: {} }));
    assert.equal((await delivery).status, 'posted');
    await f.client.stop();
    assert.deepEqual(owner.requests.at(-1), { stop: { conversation_id: initialSend.conversation_id, click_id: initialSend.click_id } });
    assert.equal(f.children.length, 1, 'the original owner is still usable after delivery');
    f.client.close();
});

test('repeated Stop during feedback sends one frame and replies before delivery ends', async t => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const f = factory(request => {
        if ('feedback_submit' in request || 'stop' in request) return undefined;
        if ('send' in request) {
            const turn = snapshot(request.send.packet.packet_id);
            return { status: 'turn', turn: { ...turn, phase: 'streaming', stop_status: 'running',
                receipt: { ...turn.receipt, click_id: request.send.click_id, conversation_id: request.send.conversation_id } } };
        }
        return hostHandler(request);
    }, 30_000);
    t.after(() => f.client.close());
    const preview = nativePreview(await f.client.prepare(draft, '9'.repeat(32)));
    const running = await f.client.send(preview, client, false);
    const owner = f.children[0];
    const delivery = f.client.feedbackSubmit('a'.repeat(32));
    const reviewRequestId = owner.requestIds.at(-1)!;
    const first = f.client.stop(running), repeated = f.client.stop(running);
    const stops = Promise.all([first, repeated]);
    const stopId = owner.requestIds.at(-1)!;
    const expectedStop = { stop: { conversation_id: running.receipt.conversation_id, click_id: running.receipt.click_id } };
    assert.deepEqual(owner.requests.slice(-2), [
        { feedback_submit: { review_id: 'a'.repeat(32), duplicate_risk_digest: null } },
        expectedStop,
    ]);

    owner.reply(stopId, { status: 'turn', turn: { ...running, phase: 'terminal', stop_status: 'stopped', terminal_kind: 'cancelled' } });
    const [stopped, sameStop] = await stops;

    t.mock.timers.tick(30_001);
    assert.equal(owner.kills, 0);
    owner.reply(reviewRequestId, hostHandler({ feedback_submit: {} }));
    assert.equal((await delivery).status, 'posted');
    assert.equal(stopped.stop_status, 'stopped');
    assert.equal(stopped.receipt.click_id, running.receipt.click_id);
    assert.deepEqual(sameStop, stopped);
    assert.deepEqual(owner.requests.filter(request => 'stop' in request), [expectedStop]);
    assert.equal(f.children.length, 1);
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
    assert.equal(owner.ended, false, 'panel Close preserves the W4 session');
    assert.equal(owner.kills, 0, 'the bounded native delivery can finish after panel Close');
    assert.deepEqual(owner.requests.slice(-2), [
        { feedback_submit: { review_id: review.review_id, duplicate_risk_digest: review.review_sha256 } },
        { close_owner: {} },
    ]);
    owner.reply(owner.requestIds.at(-2)!, hostHandler({ feedback_submit: {} }));
    assert.deepEqual(await f.session.control({}), { ok: true });
    f.session.dispose();
    await assert.rejects(f.client.feedbackForm(), /owner is closed/);
    assert.equal(f.children.length, 1, 'the closed client cannot respawn an owner');
});

test('a refreshed prepare evicts earlier preview claims', async () => {
    const f = factory();
    const older = nativePreview(await f.client.prepare(draft, '9'.repeat(32)));
    await f.client.prepare(draft, '8'.repeat(32));
    await assert.rejects(f.client.send(older, client, false), /already consumed|lost owner/);
});

test('owner loss between claim and send refuses without dispatching Send on the respawned host', async () => {
    let held: string | undefined, owner: FakeOwner | undefined;
    const handler = (request: any, child: FakeOwner): unknown | undefined => {
        if ('workbench_admission_claim' in request) { owner = child; held = child.requestIds.at(-1); return undefined; }
        return hostHandler(request);
    };
    const f = factory(handler), preview = nativePreview(await f.client.prepare(draft, '9'.repeat(32)));
    const sending = assert.rejects(f.client.send(preview, client, false), /owner changed|lost owner|unavailable/);
    await new Promise(resolve => setImmediate(resolve));
    assert.ok(held && owner);
    const oldOwner = owner;
    oldOwner.reply(held!, { status: 'workbench_admission_held' });
    oldOwner.emit('exit', 1, null);
    await f.client.clients();
    await sending;
    assert.equal(f.children.flatMap(child => child.requests).filter(request => 'send' in request).length, 0);
});

test('owner loss fences stale previews and Stop attempts before a respawn', async () => {
    const f = factory(); const preview = nativePreview(await f.client.prepare(draft, '9'.repeat(32)));
    f.children[0].emit('exit', 1, null);
    await assert.rejects(f.client.send(preview, client, false), /lost owner/);
    await assert.rejects(f.client.stop(), /current owner/);
    await f.client.clients(); assert.equal(f.children.length, 2); assert.ok(f.children[0].kills > 0);
    await assert.rejects(f.client.send(preview, client, false), /lost owner/);
    await assert.rejects(f.client.stop(), /current owner/);
});

test('native refusals and bounded request failures retain their codes', async () => {
    const refused = factory(request => 'hello' in request ? hostHandler(request) : { status: 'refused', code: 'route_refused', retryable: true });
    await assert.rejects(refused.client.clients(), error => error instanceof WorkbenchOwnerError && error.code === 'route_refused' && error.retryable);
    const noReply = factory(request => 'hello' in request ? hostHandler(request) : undefined, 30);
    await assert.rejects(noReply.client.clients(), error => error instanceof WorkbenchOwnerError && error.code === 'workbench_owner_timeout');
    assert.ok(noReply.children[0].kills > 0);
    const badHello = factory(() => ({ status: 'refused', code: 'owner_unverified', retryable: false }));
    await assert.rejects(badHello.client.clients(), error => error instanceof WorkbenchOwnerError && error.code === 'owner_unverified');
    assert.equal(badHello.children[0].kills, 0);
    assert.deepEqual(await badHello.session.control({}), { ok: true });
    for (const f of [refused, noReply, badHello]) { f.client.close(); f.session.dispose(); }
});

test('a service restart on the same native session fences the prepared Send', async () => {
    const f = factory((request, child) => {
        if ('workbench_admission_claim' in request) {
            child.event({ kind: 'resync', reason: 'service_restarted' });
            return { status: 'workbench_admission_held' };
        }
        return hostHandler(request);
    });
    const preview = nativePreview(await f.client.prepare(draft, hex('8')));
    await assert.rejects(f.client.send(preview, client, false),
        error => error instanceof WorkbenchOwnerError && error.code === 'workbench_owner_closed');
    assert.equal(f.children.length, 1);
    assert.equal(f.children[0].requests.filter(request => 'send' in request).length, 0);
    f.client.close(); f.session.dispose();
});

test('the owner frame preserves every field of the native permission cases', async t => {
    const fs = await import('node:fs/promises');
    const path = await import('node:path');
    const fixture = JSON.parse(await fs.readFile(path.resolve(__dirname, '../../../../fixtures/split/i2/workbench_lifecycle/agent_permissions.json'), 'utf8'));
    assert.equal(fixture.cases.length, 10);
    for (const {query, review} of fixture.cases) {
        const f = factory(request => {
            if ('review_permission' in request) {
                assert.deepEqual(request.review_permission, query);
                return {status:'permission_reviewed', review};
            }
            return hostHandler(request);
        });
        t.after(() => {f.client.close(); f.session.dispose();});
        assert.deepEqual(await f.client.permission(query.agent, query.draft), review);
    }
});

test('editor reads one offered choice and refuses unknown or replayed answers', async t => {
    const permissionId = hex('7');
    let lastRead = 0;
    const f = factory((request, owner) => {
        if ('read' in request) {
            const {conversation_id,click_id} = request.read;
            const owner_id = hex('1');
            const turn = snapshot(hex('3'));
            Object.assign(turn.receipt, {owner_id, conversation_id, click_id});
            const cursor = {owner_id,conversation_id,click_id,sequence:1};
            const event = {kind:'permission_request',cursor,permission_id:permissionId,child_id:null,action:'Edit sample.txt',
                target_path:'/fixture/sample.txt',target_root:'/fixture',outside_write_root:false,options:[{choice_id:'deny',label:'Deny'}]};
            return {status:'turn_read',turn,events:lastRead++ ? [] : [event],next_cursor:cursor,gap:false};
        }
        if ('decide_permission' in request) return {status:'permission_relayed',permission_id:permissionId};
        return hostHandler(request);
    });
    t.after(() => {f.client.close(); f.session.dispose();});
    const preview = nativePreview(await f.client.prepare(draft, hex('8')));
    await f.client.send(preview, client, false);
    const [a,b] = await Promise.all([f.client.pendingPermissions(),f.client.pendingPermissions()]);
    assert.deepEqual(a,b);
    assert.equal(lastRead,1);
    assert.equal(a.permissions[0]?.permission_id,permissionId);
    await assert.rejects(f.client.answerPermission(permissionId,'allow'), /no longer offered/);
    await f.client.answerPermission(permissionId,'deny');
    await assert.rejects(f.client.answerPermission(permissionId,'deny'), /no longer offered/);
    assert.equal(f.children[0].requests.filter(request => 'decide_permission' in request).length,1);
});

test('owner Prepare preserves native context fallback and refuses a scored ID outside the submitted draft', async () => {
    const owner = (selection: unknown) => factory(request => 'prepare_turn' in request
        ? { ...preparedOutcome(), screen_context_scoring: selection } : hostHandler(request));
    const fallback = { ordinary_selected_item_ids: [], scoring: { state: 'ordinary', reason: 'timed_out' } };
    const fixture = owner(fallback);
    try {
        const preview = nativePreview(await fixture.client.prepare(draft, hex('9')));
        assert.deepEqual(preview.screenContextScoring, fallback);
        assert.deepEqual(contextScoringLines(preview.screenContextScoring, () => undefined), [
            'Using the unscored selection because local scoring missed its deadline (timed_out).', 'Unscored selection: None.',
        ]);
    } finally { fixture.client.close(); fixture.session.dispose(); }
    const first = hex('1'), second = hex('2');
    const scores = { ordinary_selected_item_ids: [first], scoring: { state: 'scored', ranked_item_ids: [second, first],
        ordinary_count: 12, eligible_count: 10, profile_sha256: 'b'.repeat(64),
        truncated: [{ item_id: second, scored_passage_tokens: 300 }] } };
    const lines = contextScoringLines(nativeContextSelection(scores, new Set([first, second])), id => id === first ? 'History' : 'References');
    assert.deepEqual(lines, [
        'Scored 2 of 12 eligible screen items, in relevance order: References (' + second + '), History (' + first + ').'
            + ' Scored 2 of the first 10 screen items before the time limit; the rest are unscored.'
            + ' Long passages were scored on their first tokens: References (' + second + ') (300 tokens).',
        'Unscored selection: History (' + first + ').',
    ]);
    // An eligible count other than the leading min(10, ordinary) is refused, as is a shortened item that was not scored.
    for (const bad of [{ eligible_count: 8 }, { truncated: [{ item_id: hex('7'), scored_passage_tokens: 300 }] },
        { truncated: [{ item_id: second, scored_passage_tokens: 0 }] }, { scored_query_tokens: 257 }]) {
        assert.throws(() => nativeContextSelection({ ...scores, scoring: { ...scores.scoring, ...bad } }), /does not match this preview/);
    }
    const forged = owner(scores);
    try { await assert.rejects(forged.client.prepare(draft, hex('9')), /does not match this preview/); }
    finally { forged.client.close(); forged.session.dispose(); }
});
