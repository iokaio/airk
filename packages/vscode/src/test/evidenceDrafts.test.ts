// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { evidenceTaskRequest } from '../workbench/evidenceReads';
import { projectEvidenceRows } from '../editorWebview/evidenceDesk';

test('evidence fields produce the existing scoped requests and reject invalid fields', () => {
    const index = 'idx_' + '2'.repeat(32);
    assert.deepEqual(evidenceTaskRequest('airk_search', { query: 'shoreline' }, ''), {
        tool: 'airk_search', arguments: { query: 'shoreline', limit: 32 },
    });
    assert.deepEqual(evidenceTaskRequest('airk_search', { query: 'shoreline', path_prefix: 'guide/' }, index), {
        tool: 'airk_search', arguments: { query: 'shoreline', limit: 32, path_prefix: 'guide/', index_ids: [index] },
    });
    assert.deepEqual(evidenceTaskRequest('airk_symbols', { name: 'Harbor', path_prefix: '  ' }, index), {
        tool: 'airk_symbols', arguments: { name: 'Harbor', limit: 50, index_ids: [index] },
    });
    assert.deepEqual(evidenceTaskRequest('airk_read_file', { path: 'notes.md', start_line: '2', end_line: '5' }, index), {
        tool: 'airk_read_file', arguments: { path: 'notes.md', start_line: 2, end_line: 5, index_ids: [index] },
    });
    assert.throws(() => evidenceTaskRequest('airk_symbols', { name: '' }, ''), /symbol name/);
    assert.throws(() => evidenceTaskRequest('airk_outline', { path: 'notes.md' }, ''), /choose the folder/i);
    assert.throws(() => evidenceTaskRequest('airk_read_file', { path: 'notes.md', start_line: '5', end_line: '2' }, index), /last line/);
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

test('compact evidence binds actual symbol and outline rows to their returned source files', () => {
    const index = 'idx_' + '3'.repeat(32);
    const minimal = { items: [
        { name: 'sampleTide', file: 0, lines: [5, 7], signature: 'fn sampleTide()' },
        { name: 'unbound', file: 1, lines: [5, 7] },
    ], files: [{ path: 'harbor.rs' }], provenance: [] };
    const members = [{ index_id: index, outcome: 'complete', result: { structuredContent: { minimal } } }];
    const rows = projectEvidenceRows({ members }, () => 'Harbor');
    assert.equal(rows.length, 1);
    assert.deepEqual([rows[0].title, rows[0].folder, rows[0].location, rows[0].text],
        ['sampleTide', 'Harbor', 'harbor.rs · lines 5–7', 'fn sampleTide()']);
    const outline = { read: { status: 'success' }, content: { representation: 'minimal',
        items: [{ name: 'sampleTide', lines: [5, 7] }], files: [{ path: 'harbor.rs' }], provenance: [] } };
    assert.equal(projectEvidenceRows(outline, () => 'Harbor')[0].location, 'harbor.rs · lines 5–7');
});
