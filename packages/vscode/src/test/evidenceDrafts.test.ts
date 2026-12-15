// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { evidenceTaskRequest } from '../workbench/evidenceReads';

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
        assert.equal(state?.answer?.request.tool, next === 'symbols' ? 'airk_symbols' : 'airk_relationships');
        const count = calls.length;
        await controller.run({ type: 'evidence.follow', id: handle });
        assert.match(state?.failure?.message ?? '', /Read the evidence again/);
        assert.equal(calls.length, count);
    }
    response.publication_vector.members[0].publication.token = 'moved';
    await controller.run({ type: 'evidence.read', input: { tool: 'airk_search', arguments: {} } });
    assert.deepEqual(state?.followups, []);
});

const index = 'idx_' + '1'.repeat(32), other = 'idx_' + '2'.repeat(32), root = 'src_' + '3'.repeat(32), project = 'prj_' + '4'.repeat(32);
const name = (id: string) => id === index ? 'Survey guides' : 'Harbor notes';
const search = { tool: 'airk_search' as const, arguments: { query: 'tide' } };
/** A combined reply in which the first folder gives `result`. */
const combined = (result: Record<string, unknown>, more: Record<string, unknown> = {}) => ({
    members: [{ index_id: index, outcome: 'complete', result }], publication_vector: { members: [{ index_id: index, state: 'published', publication: { token: '7' } }] }, ...more });

test('an answer names its folders, its passages and what is missing', async () => {
    const { evidenceAnswer } = await import('../workbench/searchProjection');
    const reply = combined({ semantic_readiness: { state: 'partial' }, discovery_readiness: { state: 'ready' }, truncated: true, total: 3,
        hits: [{ title: 'High tide', text: 'Record it.', citation: { path: 'guide.md', start_line: 12, end_line: 14, content_hash: 'ab' } }] },
    { cursor: 'page-two', ranking: [{ index_id: index, result_pointer: '/members/0/result/hits/0', origin: { index_id: index, source_root_id: root, project_ids: [project], source_relative_path: 'guide.md' } }] });
    const found = evidenceAnswer(search, reply, name, 'Survey guides');
    assert.ok('answer' in found);
    const [row, rest] = found.answer.rows;
    assert.deepEqual([row.folder, row.title, row.location, row.text], ['Survey guides', 'High tide', 'guide.md · lines 12–14', 'Record it.']);
    assert.deepEqual([row.source?.origin.source_root_id, row.source?.origin.publication.token, row.source?.start, row.source?.end, row.source?.passage], [root, '7', 12, 14, true]);
    assert.equal(rest.text, 'Showing 1 of 3 results.');
    assert.deepEqual(found.answer.readiness, ['Meaning-based search partly ready', 'Source discovery ready']);
    assert.deepEqual(found.next, { tool: 'airk_search', arguments: { query: 'tide', cursor: 'page-two' } });

    const last = evidenceAnswer(found.next!, { ...combined({ hits: [{ title: 'Low tide', text: 'Later.', citation: { path: 'guide.md', start_line: 40 } }] }),
        members: [{ index_id: index, outcome: 'complete', result: { hits: [{ title: 'Low tide', text: 'Later.', citation: { path: 'guide.md', start_line: 40 } }] } },
            { index_id: other, outcome: 'unqueried' }] }, name, 'the selected folders', found.answer);
    assert.ok('answer' in last);
    assert.deepEqual(last.answer.rows.filter(item => !item.partial).map(item => item.title), ['High tide', 'Low tide']);
    assert.deepEqual([last.answer.request, last.answer.more, last.next], [search, false, undefined]);
    assert.deepEqual(last.answer.folders.map(folder => [folder.name, folder.state]), [['Survey guides', 'complete'], ['Harbor notes', 'unqueried']]);
});

test('a reply in which no folder could be read is a failure, and says whether asking again can help', async () => {
    const { evidenceAnswer, evidenceFolderLabel, evidenceReadFailure } = await import('../workbench/searchProjection');
    const refused = (error: Record<string, unknown>) => {
        const found = evidenceAnswer(search, { members: [{ index_id: index, outcome: 'failed', is_error: true, result: { error } }] }, name, 'Survey guides');
        assert.ok('failure' in found);
        return found.failure;
    };
    const busy = refused({ code: 'publication_busy', retryable: true });
    assert.match(busy.message, /^AIRK could not read Survey guides\. /);
    assert.doesNotMatch(busy.message, /publication_busy/);
    assert.deepEqual([busy.retry, busy.request], [true, search]);
    assert.equal(refused({ class: 'forbidden', retryable: false }).retry, false);
    const folders = [{ id: index, name: 'Survey guides' }, { id: other, name: 'Harbor notes' }];
    assert.equal(evidenceFolderLabel({ ...search, arguments: { index_ids: [other] } }, folders), 'Harbor notes');
    assert.equal(evidenceFolderLabel(search, folders), 'the selected folders');
    assert.equal(evidenceFolderLabel(search, [folders[0]]), 'Survey guides');
    assert.equal(evidenceReadFailure(search, 'Survey guides', { transport: true }).message, 'AIRK could not read Survey guides. AIRK could not reach its local service.');
});

test('compact facts keep the file and the place that they belong to', async () => {
    const { evidenceAnswer } = await import('../workbench/searchProjection');
    const rows = (result: Record<string, unknown>) => {
        const found = evidenceAnswer({ tool: 'airk_symbols', arguments: { name: 'x' } }, combined(result), name, 'Survey guides');
        assert.ok('answer' in found);
        return found.answer.rows.map(row => [row.title, row.location, row.text]);
    };
    assert.deepEqual(rows({ structuredContent: { minimal: { items: [{ name: 'sampleTide', file: 0, lines: [5, 7], signature: 'fn sampleTide()' }, { name: 'unbound', file: 1, lines: [5, 7] }],
        files: [{ path: 'harbor.rs' }], provenance: [] } } }), [['sampleTide', 'harbor.rs · lines 5–7', 'fn sampleTide()']]);
    assert.deepEqual(rows({ structuredContent: { read: { status: 'success' }, content: { representation: 'minimal', items: [{ name: 'section', lines: [3, 3], location: { Page: { number: 4 } } }],
        files: [{ path: 'outline.pdf' }], provenance: [] } } }), [['section', 'outline.pdf · Page 4', '']]);
});
