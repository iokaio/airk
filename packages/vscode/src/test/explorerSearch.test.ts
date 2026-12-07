// SPDX-License-Identifier: Apache-2.0
import { strict as assert } from 'node:assert';
import { createHash } from 'node:crypto';
import * as fs from 'node:fs/promises';
import * as os from 'node:os';
import * as path from 'node:path';
import { test } from 'node:test';
import type { WebviewMessageOf } from '../explorerContracts';
import { EvidenceFailure } from '../explorerEvidence';
import { appliedMode, locationLabel, openSearchScope, orderSearchHits, passageView, RefRegistry, relativePrefix, scoredSearch, scoringMessage, searchArgs, searchView } from '../explorerSearch';
import { displayPath, inside, liveCheck, sourceFile } from '../explorerSource';

const project = 'ab'.repeat(32), hash = 'ba'.repeat(32);
const message = (fields: Partial<WebviewMessageOf<'search.run'>> = {}): WebviewMessageOf<'search.run'> =>
    ({ v: 1, type: 'search.run', requestId: 'r', query: 'refreshSession', mode: 'policy', limit: 2, maxBytes: 16384, fullChunks: false, ...fields });
const failure = (code: string) => (error: unknown) => error instanceof EvidenceFailure && error.error.code === code;
// Shape captured from a real 1.4.4 airk_search reply (vectors disabled, two hits).
const payload = {
    collection: 'probe', truncated: true,
    semantic_readiness: { state: 'disabled', default_search_policy: 'partial_hybrid' },
    publication: { token: 'airk-r1:x:3:y' },
    hits: [
        { citation: { path: 'notes.md', start_line: 1, end_line: 3, content_hash: hash, location: { Lines: { start: 1, end: 3 } } }, text: '# Notes', truncated: false },
        { citation: { path: 'session.ts', start_line: 1, end_line: 3, content_hash: hash, location: { Lines: { start: 1, end: 3 } } }, text: 'export function', truncated: true },
        { citation: { path: 'broken.ts', start_line: 0, end_line: 1, content_hash: hash }, text: 'dropped: invalid line', truncated: false },
    ],
};

test('search arguments keep scope relative and send a mode only when one is chosen', () => {
    assert.deepEqual(searchArgs(message()), { query: 'refreshSession', limit: 2, max_bytes: 16384, full_chunks: false });
    assert.deepEqual(searchArgs(message({ mode: 'lexical', pathPrefix: 'src\\auth\\' })), { query: 'refreshSession', limit: 2, max_bytes: 16384, full_chunks: false, mode: 'lexical', path_prefix: 'src/auth/' });
    assert.equal(relativePrefix('  '), undefined);
    for (const bad of ['/etc', 'C:/Windows', 'src/../../secret', '..', 'a\u0001b']) { assert.throws(() => relativePrefix(bad), failure('INVALID_MESSAGE'), bad); }
});

test('the applied mode and ordering are reported from the reply, never assumed', () => {
    assert.deepEqual(appliedMode('lexical', {}, {}), { mode: 'lexical', ordering: 'index_identity' });
    assert.equal(appliedMode('hybrid', {}, {}).ordering, 'fused_rank');
    assert.deepEqual(appliedMode('policy', payload, {}), { mode: 'partial hybrid → lexical (vectors disabled)', ordering: 'index_identity', semantic: 'disabled' });
    assert.equal(appliedMode('policy', { semantic_readiness: { state: 'partial', default_search_policy: 'partial_hybrid' } }, {}).ordering, 'fused_rank');
    assert.equal(appliedMode('policy', {}, { semantic: 'pending' }).ordering, 'index_identity');
    assert.deepEqual(appliedMode('policy', {}, {}), { mode: 'collection policy', ordering: 'unknown' });
    assert.equal(appliedMode('policy', {}, { vectorsEnabled: false, semantic: 'ready' }).ordering, 'index_identity');
});

test('search results become cited hit views with opaque references and honest counts', () => {
    const refs = new RefRegistry();
    const view = searchView(project, message(), payload, 'airk-r1:x:3:y', refs, {});
    assert.equal(view.returned, 2, 'malformed citations are dropped, not repaired');
    assert.equal(view.truncated, true);
    assert.equal(view.ordering, 'index_identity');
    assert.match(view.warnings.join(' '), /not relevance/);
    assert.match(view.warnings.join(' '), /truncated/);
    assert.deepEqual(view.hits.map(hit => [hit.path, hit.startLine, hit.evidenceClass]), [['notes.md', 1, 'E1'], ['session.ts', 1, 'E1']]);
    for (const hit of view.hits) { assert.match(hit.ref, /^h[0-9a-z]+$/); }
    assert.equal(refs.get(view.hits[1].ref, project).path, 'session.ts');
    assert.throws(() => refs.get(view.hits[1].ref, 'cd'.repeat(32)), failure('UNKNOWN_REFERENCE'));
    assert.throws(() => refs.get('h999', project), failure('UNKNOWN_REFERENCE'));
    const passage = passageView(project, { hits: [payload.hits[1]], truncated: false }, 'airk-r1:x:3:y', refs);
    assert.equal(passage.path, 'session.ts'); assert.equal(passage.truncated, true);
    assert.throws(() => passageView(project, { hits: [] }, undefined, refs), failure('TOOL_ERROR'));
});

test('explicit semantic search keeps vector mode and reports partial coverage with cited results', () => {
    const query = message({ mode: 'vector', query: 'how sessions are renewed', pathPrefix: 'src/' });
    assert.equal(searchArgs(query).mode, 'vector');
    assert.equal(searchArgs(query).query, 'how sessions are renewed');
    assert.equal(searchArgs(query).path_prefix, 'src/');
    const refs = new RefRegistry();
    const view = searchView(project, query, { ...payload, semantic_readiness: { state: 'partial' } }, 'airk-r1:x:3:y', refs, { semantic: 'ready' });
    assert.equal(view.appliedMode, 'vector');
    assert.equal(view.ordering, 'fused_rank');
    assert.equal(view.semantic, 'partial');
    assert.match(view.warnings.join(' '), /coverage is partial/);
    assert.equal(refs.get(view.hits[0].ref, project).publication, 'airk-r1:x:3:y');
    assert.equal(appliedMode('vector', { semantic_readiness: { state: 'pending' } }, {}).mode, 'vector', 'explicit semantic search never silently changes to lexical');
});

test('the reference registry is bounded and expires the oldest handles first', () => {
    const refs = new RefRegistry(2);
    const first = refs.add({ project, path: 'a', startLine: 1, endLine: 1, contentHash: hash });
    refs.add({ project, path: 'b', startLine: 1, endLine: 1, contentHash: hash });
    refs.add({ project, path: 'c', startLine: 1, endLine: 1, contentHash: hash });
    assert.throws(() => refs.get(first, project), failure('UNKNOWN_REFERENCE'));
});

test('live checks hash raw saved bytes and source paths stay inside their root', async () => {
    assert.equal(displayPath('\\\\?\\C:\\work\\repo'), 'C:\\work\\repo');
    assert.equal(displayPath('\\\\?\\UNC\\server\\share'), '\\\\server\\share');
    assert.equal(displayPath('/home/user/repo'), '/home/user/repo');
    const root = await fs.mkdtemp(path.join(os.tmpdir(), 'airk-explorer-source-'));
    try {
        const bytes = Buffer.from('\ufeffexport function a() {}\r\n', 'utf8');
        await fs.writeFile(path.join(root, 'a.ts'), bytes);
        const digest = createHash('sha256').update(bytes).digest('hex');
        const file = await sourceFile(root, 'a.ts');
        assert.ok(inside(root, file) || inside(await fs.realpath(root), file));
        assert.equal(await liveCheck(file, digest, false), 'matches_index', 'BOM and CRLF are part of the hashed bytes');
        assert.equal(await liveCheck(file, digest, true), 'not_saved');
        await fs.writeFile(file, 'export function a() {}\n');
        assert.equal(await liveCheck(file, digest, false), 'changed_since_index');
        assert.equal(await liveCheck(path.join(root, 'missing.ts'), digest, false), 'missing');
        for (const bad of ['../outside.ts', '/etc/passwd', 'sub/../../x']) { await assert.rejects(sourceFile(root, bad), failure('TOOL_ERROR'), bad); }
        await assert.rejects(sourceFile('relative/root', 'a.ts'), failure('TOOL_ERROR'));
    } finally { await fs.rm(root, { recursive: true, force: true }); }
});

test('original document locations become readable labels; plain lines stay as line numbers', () => {
    assert.equal(locationLabel({ Lines: { start: 1, end: 3 } }), undefined);
    assert.equal(locationLabel({ Page: { number: 4 } }), 'page 4');
    assert.equal(locationLabel({ Slide: { number: 2 } }), 'slide 2');
    assert.equal(locationLabel({ TableRow: { table: 1, row: 9 } }), 'table 1 row 9');
    assert.equal(locationLabel({ WorksheetRow: { sheet: 'Budget', row: 12 } }), 'sheet Budget row 12');
    assert.equal(locationLabel({ Mapped: { region: {} } }), 'mapped region');
    assert.equal(locationLabel('nonsense'), undefined);
});


test('unavailable semantic policy never invents disabled vectors or a served ranking',()=>{
    const body={...payload,semantic_readiness:{state:'unavailable',failure:'legacy_saved_semantic_conversion_unavailable'},legacy_adoption:{future:{retained:true}}};
    assert.deepEqual(appliedMode('policy',body,{vectorsEnabled:false}),{mode:'collection policy (semantic unavailable)',ordering:'unknown',semantic:'unavailable'});
    assert.deepEqual(appliedMode('vector',body,{vectorsEnabled:false}),{mode:'vector',ordering:'unknown',semantic:'unavailable'});
    assert.equal(appliedMode('lexical',body,{}).ordering,'index_identity');
    const view=searchView(project,message(),body,'airk-r1:x:3:y',new RefRegistry(),{vectorsEnabled:false});assert.deepEqual(view.nativeResult,body);
});

test('local scoring retains the original passages and toggles order without another read', () => {
    const index = 'idx_' + 'a'.repeat(32), projectId = 'prj_' + 'b'.repeat(32), identity = 'c'.repeat(64);
    const capture = { owner: 'window' as const, identity, revision: 5, indexes: [index], projects: [projectId] };
    const scope = { owner: 'window', scope_identity: identity, catalog_revision: 5 };
    const original = { hits: payload.hits.slice(0, 2), scope_observation: {
        selection: scope, members: [{ index_id: index, source_root_ids: ['src_' + 'd'.repeat(32)] }],
    } };
    const meta = { state: 'scored', scope, availability: 'unverified', profile_sha256: 'e'.repeat(64),
        ordinary_count: 2, scored: [{ ordinary_rank: 2, score: 0.8 }, { ordinary_rank: 1, score: 0.1 }] };
    const scoring = scoredSearch(meta, original, capture)!;
    const expired = scoredSearch({ state: 'ordinary', scope, reason: 'timed_out' }, original, capture)!;
    assert.equal(scoringMessage(expired), 'Showing ordinary order because local scoring missed its deadline (timed_out).');
    assert.match(scoringMessage(scoring), /unverified/);
    const verified = scoredSearch({...meta, availability:'verified'}, original, capture)!;
    assert.match(scoringMessage(verified), /Verified: matches this build's fingerprints/);
    assert.deepEqual(orderSearchHits(original.hits, scoring, false).map(hit => [hit.citation.path, hit.text]),
        [['session.ts', 'export function'], ['notes.md', '# Notes']]);
    assert.equal(orderSearchHits(original.hits, scoring, true), original.hits);
    const view = searchView(project, message(), original, undefined, new RefRegistry(), {}, original, scoring);
    assert.deepEqual(view.scoring, {
        message: 'Local scoring · unverified · 2 of 2 passages scored.',
        scores: [{ ordinaryRank: 2, score: 0.8 }, { ordinaryRank: 1, score: 0.1 }],
    });
    assert.equal(view.nativeResult, original);
    assert.throws(() => scoredSearch(meta, original, undefined), failure('EVIDENCE_MISMATCH'));
    assert.throws(() => scoredSearch(meta, original, { ...capture, identity: '7'.repeat(64) }), failure('EVIDENCE_MISMATCH'));
    assert.throws(() => scoredSearch(meta, original, { ...capture, indexes: ['idx_' + '7'.repeat(32)] }), failure('EVIDENCE_MISMATCH'));
    assert.throws(() => scoredSearch({ ...meta, ordinary_count: 4 }, original, capture), failure('EVIDENCE_MISMATCH'));
    original.scope_observation.members[0].source_root_ids = [];
    assert.throws(() => scoredSearch(meta, original, capture), failure('EVIDENCE_MISMATCH'));
});

test('combined Find Code validates the scoped member selected by its native result pointer', () => {
    const index = 'idx_' + '1'.repeat(32), project = 'prj_' + '2'.repeat(32), root = 'src_' + '3'.repeat(32);
    const identity = '4'.repeat(64), stamp = { owner: 'window', scope_identity: identity, catalog_revision: 8 };
    const expected = { owner: 'window' as const, identity, revision: 8, projects: [project], indexes: [index] };
    const scope = { selection: stamp, members: [{ index_id: index, source_root_ids: [root], memberships: [{ project_id: project }] }] };
    const child = { scope_observation: scope, results: [{ path: 'src/payout.rs' }] };
    const native = { schema: 'airk.combined-read/1',
        selection: { selection: stamp, project_ids: [project], index_ids: [index] },
        members: [{ index_id: index, outcome: 'complete', result: { structuredContent: child } }],
        ranking: [{ index_id: index, result_pointer: '/members/0/result/structuredContent/results/0',
            origin: { index_id: index, source_root_id: root, project_ids: [project],
                source_relative_path: 'src/payout.rs', publication: { token: 'revision' } } }] };
    assert.equal(scoredSearch(undefined, native, expected), undefined);
    const directRank = { ...native.ranking[0], result_pointer:'/members/0/result/results/0' };
    const direct = { ...native, ranking:[directRank], members:[{...native.members[0],result:child}] };
    assert.equal(scoredSearch(undefined,direct,expected),undefined);
    const split = { ...direct, members:[{...native.members[0],result:{results:child.results,
        content:[], structuredContent:child, scope_observation:{...scope,selection:{...stamp,catalog_revision:9}}}}] };
    assert.throws(()=>scoredSearch(undefined,split,expected),failure('EVIDENCE_MISMATCH'));
    assert.throws(()=>scoredSearch(undefined,{...native,ranking:[{...directRank,result_pointer:'/members/0/result/missing'}]},expected),failure('EVIDENCE_MISMATCH'));
    child.scope_observation = { ...scope, members: [{ ...scope.members[0], source_root_ids: ['src_' + '5'.repeat(32)] }] };
    assert.throws(() => scoredSearch(undefined, native, expected), failure('EVIDENCE_MISMATCH'));
    child.scope_observation = { ...scope, selection: { ...stamp, catalog_revision: 9 } };
    assert.throws(() => scoredSearch(undefined, native, expected), failure('EVIDENCE_MISMATCH'));
});

test('host-memory fallback is visible and keeps every ordinary passage in order', () => {
    const index = 'idx_' + '1'.repeat(32), scope = { owner: 'admin', catalog_revision: 9, scope_identity: 'c'.repeat(64) };
    const projection = { hits: payload.hits, scope_observation: {
        selection: scope, members: [{ index_id: index, source_root_ids: ['src_' + '2'.repeat(32)] }],
    } };
    const fallback = scoredSearch({ state: 'ordinary', reason: 'insufficient_host_memory', scope }, projection,
        { owner: 'admin', revision: 9, identity: scope.scope_identity, indexes: [index], projects: [] })!;
    assert.match(scoringMessage(fallback), /insufficient_host_memory/);
    assert.equal(orderSearchHits(projection.hits, fallback, false), projection.hits);
});

test('Open scoring binds only to the exact catalog selection of the captured stored default', () => {
    const A = 'idx_' + '6'.repeat(32), B = 'idx_' + '7'.repeat(32);
    const S1 = 'prj_' + '1'.repeat(32), S2 = 'prj_' + '2'.repeat(32), root = 'src_' + '9'.repeat(32), identity = '8'.repeat(64);
    const stamp = { owner: 'agent', scope_identity: identity, catalog_revision: 48 };
    const single = (index: string, memberships: string[]) => ({ hits: payload.hits.slice(0, 2), scope_observation: {
        selection: stamp, members: [{ index_id: index, memberships: memberships.map(project_id => ({ project_id })), source_root_ids: [root] }] } });
    const meta = { state: 'scored', scope: stamp, availability: 'verified', profile_sha256: 'e'.repeat(64),
        ordinary_count: 2, scored: [{ ordinary_rank: 2, score: 0.9 }, { ordinary_rank: 1, score: 0.2 }] };
    // Exact match: a direct default naming A, read as the single index A.
    const direct = { indexes: [A], projects: [], via: {} };
    const expected = openSearchScope(single(A, []), direct);
    assert.deepEqual(expected, { owner: 'agent', identity, revision: 48, indexes: [A], projects: [] });
    assert.deepEqual(scoredSearch(meta, single(A, []), expected)?.state, 'scored');
    // Scoring observed under any other stamp than the admitted reply's is refused.
    assert.throws(() => scoredSearch({ ...meta, scope: { ...stamp, scope_identity: '5'.repeat(64) } }, single(A, []), expected), failure('EVIDENCE_MISMATCH'));
    assert.throws(() => scoredSearch({ ...meta, scope: { ...stamp, catalog_revision: 49 } }, single(A, []), expected), failure('EVIDENCE_MISMATCH'));
    // Subset: the default reads A and B; a reply for A alone is not that default.
    assert.throws(() => openSearchScope(single(A, []), { indexes: [A, B], projects: [], via: {} }), failure('EVIDENCE_MISMATCH'));
    // A different index, or a reply that is not an admitted agent selection.
    assert.throws(() => openSearchScope(single(B, []), direct), failure('EVIDENCE_MISMATCH'));
    assert.throws(() => openSearchScope({ ...single(A, []), scope_observation: { ...single(A, []).scope_observation, selection: { ...stamp, owner: 'window' } } }, direct), failure('EVIDENCE_MISMATCH'));
    assert.throws(() => openSearchScope({ hits: payload.hits }, direct), failure('EVIDENCE_MISMATCH'));
    assert.throws(() => openSearchScope(single(A, []), undefined), failure('EVIDENCE_MISMATCH'));
    // A set-only default reaching A through S1: the reply must carry exactly that grant.
    const viaS1 = { indexes: [A], projects: [S1], via: { [A]: [S1] } };
    assert.equal(openSearchScope(single(A, [S1]), viaS1).indexes[0], A);
    assert.throws(() => openSearchScope(single(A, []), viaS1), failure('EVIDENCE_MISMATCH'), 'read whole instead of through the set');
    assert.throws(() => openSearchScope(single(A, [S2]), viaS1), failure('EVIDENCE_MISMATCH'), 'an unrelated set expansion');
    assert.throws(() => openSearchScope(single(A, [S1, S2]), viaS1), failure('EVIDENCE_MISMATCH'), 'a wider set attribution');
    // The Explorer shows the complete native body of an Open read, scored or not.
    assert.equal(searchView(project, message(), single(A, []), undefined, new RefRegistry(), {}, single(A, []), undefined, true).nativeResult !== undefined, true);
    assert.equal(searchView(project, message(), single(A, []), undefined, new RefRegistry(), {}, single(A, [])).nativeResult, undefined);
});

test('a combined Open read binds scoring only to the exact indexes and set Projects of the stored default', () => {
    const A = 'idx_' + 'a'.repeat(32), B = 'idx_' + 'b'.repeat(32), C = 'idx_' + 'c'.repeat(32);
    const S1 = 'prj_' + '1'.repeat(32), S2 = 'prj_' + '2'.repeat(32), root = 'src_' + '3'.repeat(32), identity = 'd'.repeat(64);
    const stamp = { owner: 'agent', scope_identity: identity, catalog_revision: 3 };
    const reply = (indexes: string[], projects: string[]) => {
        const child = { scope_observation: { selection: stamp, members: [{ index_id: A, source_root_ids: [root], memberships: projects.map(project_id => ({ project_id })) }] },
            results: [{ path: 'src/a.rs' }] };
        return { schema: 'airk.combined-read/1', selection: { selection: stamp, project_ids: projects, index_ids: indexes },
            members: indexes.map(index_id => ({ index_id, outcome: 'complete', result: { structuredContent: child } })),
            ranking: [{ index_id: A, result_pointer: '/members/0/result/structuredContent/results/0',
                origin: { index_id: A, source_root_id: root, project_ids: projects, source_relative_path: 'src/a.rs', publication: { token: 'revision' } } }] };
    };
    // Mixed default: B named directly, A and C reached through S1.
    const mixed = { indexes: [B, A, C], projects: [S1], via: { [A]: [S1], [C]: [S1] } };
    const exact = reply([A, B, C], [S1]);
    const expected = openSearchScope(exact, mixed);
    assert.deepEqual(expected, { owner: 'agent', identity, revision: 3, indexes: [B, A, C], projects: [S1] });
    const meta = { state: 'scored', scope: stamp, availability: 'verified', profile_sha256: 'e'.repeat(64), ordinary_count: 1, scored: [{ ordinary_rank: 1, score: 0.5 }] };
    assert.equal(scoredSearch(meta, exact, expected)?.state, 'scored');
    assert.throws(() => openSearchScope(reply([A, B], [S1]), mixed), failure('EVIDENCE_MISMATCH'), 'subset');
    assert.throws(() => openSearchScope(reply([A, B, C, 'idx_' + 'e'.repeat(32)], [S1]), mixed), failure('EVIDENCE_MISMATCH'), 'superset');
    assert.throws(() => openSearchScope(reply([A, B, C], [S2]), mixed), failure('EVIDENCE_MISMATCH'), 'another set expansion');
    assert.throws(() => openSearchScope(reply([A, B, C], [S1, S2]), mixed), failure('EVIDENCE_MISMATCH'), 'different Project attribution');
    assert.throws(() => openSearchScope(reply([A, B, C], []), mixed), failure('EVIDENCE_MISMATCH'), 'set Projects dropped');
});
