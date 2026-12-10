// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { runInNewContext } from 'node:vm';
import test from 'node:test';
import { evidenceScript } from '../workbench/evidenceWebview';

function panel() {
    const listeners = new Map<string, () => void>();
    const elements = new Map<string, { value: string }>();
    const sent: unknown[] = [];
    const get = (id: string) => {
        if (!elements.has(id)) elements.set(id, { value: '', addEventListener: (event: string, fn: () => void) => listeners.set(id + event, fn),
            append(option: { value: string }) { if (!this.value) this.value = option.value; } } as { value: string });
        return elements.get(id)!;
    };
    runInNewContext(evidenceScript, { $: get, document: { createElement: () => ({}) }, send: (message: unknown) => sent.push(message) });
    return { get, fire(id: string, event: string) { listeners.get(id + event)!(); }, sent };
}

test('unfinished native arguments survive tool switches in one panel and Reset affects only the active tool', () => {
    const first = panel();
    const tool = first.get('evidenceTool'), args = first.get('evidenceArgs'), initialTool = tool.value, initialArgs = args.value;
    args.value = '{"limit":17';
    first.fire('evidenceArgs', 'input');
    tool.value = 'airk_references'; first.fire('evidenceTool', 'change');
    args.value = '{"name":"reference"}'; first.fire('evidenceArgs', 'input');
    tool.value = initialTool; first.fire('evidenceTool', 'change');
    assert.equal(args.value, '{"limit":17');
    first.fire('resetEvidence', 'click');
    assert.equal(args.value, initialArgs);
    tool.value = 'airk_references'; first.fire('evidenceTool', 'change');
    assert.equal(args.value, '{"name":"reference"}');
    assert.deepEqual(first.sent, []);
    assert.equal(panel().get('evidenceArgs').value, initialArgs);
});

test('following a retained target executes one scoped plan and rejects a handle from an earlier read', async () => {
    const { WorkbenchEvidenceController } = await import('../workbench/evidencePanel');
    const index = 'idx_' + '1'.repeat(32), project = 'prj_' + '2'.repeat(32);
    const stamp = { owner: 'window', scope_identity: 'a'.repeat(64), catalog_revision: 7 };
    const grant = { scope_identity: stamp.scope_identity, window_scope_selection: { index_ids: [index], project_ids: [project], expected_catalog_revision: 7 } };
    const scope = { index_ids: [index], project_ids: [project], member_availability: 'report' };
    const response = { schema: 'airk.combined-read/1', selection: { selection: stamp }, publication_vector: {
        members: [{ index_id: index, state: 'published', publication: { token: 'original' } }] },
        members: [{ index_id: index, outcome: 'complete', result: { publication: 'original', scope_observation: {
            selection: stamp, members: [{ index_id: index, memberships: [{ project_id: project }] }] },
            suggested_targets: [{ target: 'caller' }], definitions: [{ matches: [{ symbol_id: 'theDefinition', citation: { path: 'src/file.rs' } }] }] } }] };
    let state: NonNullable<import('../workbench/contracts').SearchState['evidence']> | undefined;
    const calls: unknown[] = [];
    const controller = new WorkbenchEvidenceController({ readScope: () => grant, scopeArguments: () => scope,
        current: () => state, changed: value => { state = value; }, transport: () => ({
            close() {}, async request(_method: string, request: unknown) {
                calls.push(request);
                return { structuredContent: response, content: [{ type: 'text', text: JSON.stringify(response) }] };
            },
        } as unknown as import('../airkctl/tools').AirkctlToolSession) });
    for (const [tool, next, args] of [
        ['airk_search', 'symbols', { name: 'theDefinition', path: 'src/file.rs' }],
        ['airk_relationships', 'relationships', { symbol: 'caller', direction: 'incoming', kind: 'call', path_prefix: 'src/' }],
    ] as const) {
        await controller.run({ type: 'evidence.read', input: { tool, arguments: { path_prefix: 'src/' } } });
        const handle = state?.followups?.[0]?.id;
        assert.ok(handle, JSON.stringify(state));
        await controller.run({ type: 'evidence.follow', id: handle });
        assert.deepEqual(calls.at(-1), { name: 'airk_parse', arguments: { schema: 'airk.parse.request/1', mode: 'execute',
            response_mode: 'full', ...scope, plan: { schema: 'airk.parse.plan/1', query_scope: scope, path_prefix: 'src/',
                steps: [{ id: 'followup', tool: next, args: { ...args, origin_publication: 'original' } }],
                budgets: { calls: 1, fanout: 1, seconds: 15, max_bytes: 65536 }, output: { view: 'raw', max_bytes: 65536 } } } });
        assert.equal(state?.observations.length, 2);
        const count = calls.length;
        await controller.run({ type: 'evidence.follow', id: handle });
        assert.match(state?.error ?? '', /original evidence/);
        assert.equal(calls.length, count);
    }
    response.publication_vector.members[0].publication.token = 'moved';
    await controller.run({ type: 'evidence.read', input: { tool: 'airk_search', arguments: {} } });
    assert.deepEqual(state?.followups, []);
});
