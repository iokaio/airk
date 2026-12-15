// SPDX-License-Identifier: Apache-2.0
import { strict as assert } from 'node:assert';
import { createHash } from 'node:crypto';
import * as fs from 'node:fs/promises';
import * as os from 'node:os';
import * as path from 'node:path';
import { test } from 'node:test';
import type { SearchInput } from '../explorerSearch';
import { EvidenceFailure } from '../explorerEvidenceCore';
import { appliedMode, locationLabel, bindOpenScoring, orderSearchHits, passageView, RefRegistry, relativePrefix, scoredSearch, scoringMessage, searchArgs, searchView } from '../explorerSearch';
import { displayPath, inside, liveCheck, sourceFile } from '../explorerSource';

const project = 'ab'.repeat(32), hash = 'ba'.repeat(32);
const message = (fields: Partial<SearchInput> = {}): SearchInput =>
    ({ v: 1, type: 'search.run', requestId: 'r', query: 'refreshSession', mode: 'policy', limit: 2, maxBytes: 16384, fullChunks: false, ...fields });
const failure = (code: string) => (error: unknown) => error instanceof EvidenceFailure && error.error.code === code;
const says = (message: string) => (error: unknown) => failure('EVIDENCE_MISMATCH')(error) && (error as EvidenceFailure).error.message === message;
/** The reply is about other folders, or its scoring cannot be trusted. Each has its own message. */
const otherFolders = says('The search reply does not match the folders that this window searches.');
const unverified = says('The search reply could not be verified. Search again.');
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
        ordinary_count: 2, eligible_count: 2, scored: [{ ordinary_rank: 2, score: 0.8 }, { ordinary_rank: 1, score: 0.1 }] };
    const scoring = scoredSearch(meta, original, capture)!;
    const expired = scoredSearch({ state: 'ordinary', scope, reason: 'timed_out' }, original, capture)!;
    assert.equal(scoringMessage(expired), 'Showing ordinary order because local scoring missed its deadline.');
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
    // Decision 86: the time limit ended scoring after one of two eligible hits, which was scored on a shortened passage.
    const stopped = scoredSearch({ ...meta, scored: [{ ordinary_rank: 1, score: 0.4, scored_passage_tokens: 480 }], scored_query_tokens: 256 },
        original, capture)!;
    assert.equal(scoringMessage(stopped), 'Local scoring · unverified · 1 of 2 passages scored.'
        + ' Scored 1 of the first 2 results before the time limit; the rest are in ordinary order.'
        + ' Long passages were scored on their first tokens: passage 1 (480 tokens).'
        + ' The query was scored on its first 256 tokens.');
    assert.deepEqual(orderSearchHits(original.hits, stopped, false), original.hits);
    assert.deepEqual(searchView(project, message(), original, undefined, new RefRegistry(), {}, original, stopped).scoring?.scores,
        [{ ordinaryRank: 1, score: 0.4, scoredPassageTokens: 480 }]);
    for (const bad of [{ eligible_count: 1 }, { eligible_count: undefined }, { scored_query_tokens: 0 },
        { scored: [{ ordinary_rank: 1, score: 0.4, scored_passage_tokens: 510 }] }, { scored: [{ ordinary_rank: 3, score: 0.4 }] },
        { scored: [] }, { state: 'future' }, { state: 'ordinary', reason: 'Timed out!' }]) {
        assert.throws(() => scoredSearch({ ...meta, ...bad }, original, capture), unverified);
    }
    assert.throws(() => scoredSearch(meta, original, undefined), unverified, 'there is no window to compare it with');
    assert.throws(() => scoredSearch(meta, original, { ...capture, identity: '7'.repeat(64) }), otherFolders);
    assert.throws(() => scoredSearch(meta, original, { ...capture, indexes: ['idx_' + '7'.repeat(32)] }), otherFolders);
    assert.throws(() => scoredSearch({ ...meta, scope: { ...scope, catalog_revision: 6 } }, original, capture), otherFolders);
    assert.throws(() => scoredSearch({ ...meta, ordinary_count: 4, eligible_count: 4 }, original, capture), unverified);
    const twelve = { ...original, hits: Array.from({ length: 12 }, (_, i) => ({ ...original.hits[0], text: String(i + 1) })) };
    const firstTen = { ...meta, ordinary_count: 12, eligible_count: 10 };
    const prefix = scoredSearch(firstTen, twelve, capture)!;
    assert.deepEqual(orderSearchHits(twelve.hits, prefix, false).map(hit => hit.text),
        ['2', '1', '3', '4', '5', '6', '7', '8', '9', '10', '11', '12']);
    assert.match(scoringMessage(prefix), /Scored 2 of the first 10 results before the time limit; the rest are in ordinary order/);
    assert.throws(() => scoredSearch({ ...firstTen, eligible_count: 8 }, twelve, capture), unverified);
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
    const misplaced = { ...native, ranking: [{ ...native.ranking[0], origin: { ...native.ranking[0].origin, source_relative_path: '../payout.rs' } }] };
    assert.throws(() => scoredSearch(undefined, misplaced, expected), unverified, 'a path that cannot be a source path says nothing about folders');
    child.scope_observation = { ...scope, members: [{ ...scope.members[0], source_root_ids: ['src_' + '5'.repeat(32)] }] };
    assert.throws(() => scoredSearch(undefined, native, expected), otherFolders);
    child.scope_observation = { ...scope, selection: { ...stamp, catalog_revision: 9 } };
    assert.throws(() => scoredSearch(undefined, native, expected), otherFolders);
});

test('host-memory fallback is visible and keeps every ordinary passage in order', () => {
    const index = 'idx_' + '1'.repeat(32), scope = { owner: 'admin', catalog_revision: 9, scope_identity: 'c'.repeat(64) };
    const projection = { hits: payload.hits, scope_observation: {
        selection: scope, members: [{ index_id: index, source_root_ids: ['src_' + '2'.repeat(32)] }],
    } };
    const fallback = scoredSearch({ state: 'ordinary', reason: 'insufficient_host_memory', scope }, projection,
        { owner: 'admin', revision: 9, identity: scope.scope_identity, indexes: [index], projects: [] })!;
    assert.equal(fallback?.state === 'ordinary' && fallback.reason, 'insufficient_host_memory');
    assert.equal(fallback && scoringMessage(fallback), 'Showing ordinary order because local scoring needs more system memory.');
    assert.equal(orderSearchHits(projection.hits, fallback, false), projection.hits);
});

const withheld = (reason: string) => ({ withheld: reason });

test('Open scoring binds only at the request-time revision to the exact request-time selection of a single-index reply', () => {
    const A = 'idx_' + '6'.repeat(32), B = 'idx_' + '7'.repeat(32);
    const S1 = 'prj_' + '1'.repeat(32), S2 = 'prj_' + '2'.repeat(32), root = 'src_' + '9'.repeat(32), identity = '8'.repeat(64);
    const stamp = { owner: 'agent', scope_identity: identity, catalog_revision: 48 };
    const single = (index: string, memberships: string[], selection: object = stamp) => ({ hits: payload.hits.slice(0, 2), scope_observation: {
        selection, members: [{ index_id: index, memberships: memberships.map(project_id => ({ project_id })), source_root_ids: [root] }] } });
    const meta = { state: 'scored', scope: stamp, availability: 'verified', profile_sha256: 'e'.repeat(64),
        ordinary_count: 2, eligible_count: 2, scored: [{ ordinary_rank: 2, score: 0.9 }, { ordinary_rank: 1, score: 0.2 }] };
    // Resolved before sending at revision 48: a direct default naming A.
    const direct = { revision: 48, indexes: [A], projects: [], via: {} };
    const bound = bindOpenScoring(single(A, []), direct);
    assert.deepEqual(bound, { scope: { owner: 'agent', identity, revision: 48, indexes: [A], projects: [] } });
    const scope = (bound as { scope: any }).scope;
    assert.equal(scoredSearch(meta, single(A, []), scope)?.state, 'scored');
    assert.throws(() => scoredSearch({ ...meta, scope: { ...stamp, scope_identity: '5'.repeat(64) } }, single(A, []), scope), failure('EVIDENCE_MISMATCH'));
    // Revision race: the catalog moved to 49 between the request-time resolution and admission.
    assert.deepEqual(bindOpenScoring(single(A, [], { ...stamp, catalog_revision: 49 }), direct), withheld('catalog_changed'));
    assert.deepEqual(bindOpenScoring(single(A, [], { ...stamp, catalog_revision: 47 }), direct), withheld('catalog_changed'));
    // Subset of a default naming A and B, another index, a non-agent stamp, nothing resolved.
    assert.deepEqual(bindOpenScoring(single(A, []), { revision: 48, indexes: [A, B], projects: [], via: {} }), withheld('selection_differs'));
    assert.deepEqual(bindOpenScoring(single(B, []), direct), withheld('selection_differs'));
    assert.deepEqual(bindOpenScoring(single(A, [], { ...stamp, owner: 'window' }), direct), withheld('selection_differs'));
    assert.deepEqual(bindOpenScoring({ hits: payload.hits }, direct), withheld('selection_differs'));
    assert.deepEqual(bindOpenScoring(single(A, []), undefined), withheld('selection_differs'));
    // A set-only default reaching A through S1: exactly that grant.
    const viaS1 = { revision: 48, indexes: [A], projects: [S1], via: { [A]: [S1] } };
    assert.ok('scope' in bindOpenScoring(single(A, [S1]), viaS1));
    assert.deepEqual(bindOpenScoring(single(A, []), viaS1), withheld('selection_differs'), 'read whole instead of through the set');
    assert.deepEqual(bindOpenScoring(single(A, [S2]), viaS1), withheld('selection_differs'), 'an unrelated set expansion');
    assert.deepEqual(bindOpenScoring(single(A, [S1, S2]), viaS1), withheld('selection_differs'), 'a wider set attribution');
    // The Explorer shows the complete native body of an Open read, scored or not.
    assert.notEqual(searchView(project, message(), single(A, []), undefined, new RefRegistry(), {}, single(A, []), undefined, true).nativeResult, undefined);
    assert.equal(searchView(project, message(), single(A, []), undefined, new RefRegistry(), {}, single(A, [])).nativeResult, undefined);
});

test('a combined Open read binds scoring only when every member carries exactly its request-time set grants', () => {
    const A = 'idx_' + 'a'.repeat(32), B = 'idx_' + 'b'.repeat(32), C = 'idx_' + 'c'.repeat(32);
    const S1 = 'prj_' + '1'.repeat(32), S2 = 'prj_' + '2'.repeat(32), root = 'src_' + '3'.repeat(32), identity = 'd'.repeat(64);
    const stamp = { owner: 'agent', scope_identity: identity, catalog_revision: 3 };
    // Each member body observes its own index and the sets that grant it.
    const body = (index: string, grants: string[]) => ({ structuredContent: { scope_observation: { selection: stamp,
        members: [{ index_id: index, source_root_ids: [root], memberships: grants.map(project_id => ({ project_id })) }] }, results: [{ path: 'src/a.rs' }] } });
    const reply = (members: [string, object][], indexes = members.map(([index]) => index), projects = [S1], selection: object = stamp) => ({
        schema: 'airk.combined-read/1', selection: { selection, project_ids: projects, index_ids: indexes },
        members: members.map(([index_id, result]) => ({ index_id, outcome: 'complete', result })),
        ranking: [{ index_id: A, result_pointer: '/members/0/result/structuredContent/results/0',
            origin: { index_id: A, source_root_id: root, project_ids: [S1], source_relative_path: 'src/a.rs', publication: { token: 'revision' } } }] });
    // Resolved before sending at revision 3: B named directly; A and C reached through S1.
    const mixed = { revision: 3, indexes: [B, A, C], projects: [S1], via: { [A]: [S1], [C]: [S1] } };
    const exact = reply([[A, body(A, [S1])], [B, body(B, [])], [C, body(C, [S1])]]);
    const bound = bindOpenScoring(exact, mixed);
    assert.deepEqual(bound, { scope: { owner: 'agent', identity, revision: 3, indexes: [B, A, C], projects: [S1] } });
    const meta = { state: 'scored', scope: stamp, availability: 'verified', profile_sha256: 'e'.repeat(64), ordinary_count: 1, eligible_count: 1, scored: [{ ordinary_rank: 1, score: 0.5 }] };
    assert.equal(scoredSearch(meta, exact, (bound as { scope: any }).scope)?.state, 'scored');
    // Revision race on a combined reply.
    assert.deepEqual(bindOpenScoring(reply([[A, body(A, [S1])], [B, body(B, [])], [C, body(C, [S1])]], undefined, [S1], { ...stamp, catalog_revision: 4 }), mixed),
        withheld('catalog_changed'));
    // Mismatched per-index grants with the same top-level union.
    assert.deepEqual(bindOpenScoring(reply([[A, body(A, [])], [B, body(B, [S1])], [C, body(C, [S1])]]), mixed), withheld('selection_differs'), 'grants swapped between A and B');
    assert.deepEqual(bindOpenScoring(reply([[A, body(A, [S1])], [B, body(B, [])], [C, body(C, [])]]), mixed), withheld('selection_differs'), 'C read whole');
    assert.deepEqual(bindOpenScoring(reply([[A, body(A, [S1, S2])], [B, body(B, [])], [C, body(C, [S1])]]), mixed), withheld('selection_differs'), 'A attributed to another set');
    // Unverifiable per-index grants.
    assert.deepEqual(bindOpenScoring(reply([[A, body(A, [S1])], [B, body(B, [])], [C, { content: [{ type: 'text', text: '{}' }] }]]), mixed), withheld('selection_differs'), 'C body has no scope observation');
    assert.deepEqual(bindOpenScoring(reply([[A, body(A, [S1])], [B, body(B, [])], [C, body(A, [S1])]]), mixed), withheld('selection_differs'), 'C body observes another index');
    assert.deepEqual(bindOpenScoring(reply([[A, body(A, [S1])], [B, body(B, [])]], [A, B, C]), mixed), withheld('selection_differs'), 'a selected member is missing');
    // A member with no ranking row (only A is ranked) must still observe the reply's exact agent stamp.
    const stamped = (index: string, grants: string[], selection: object | undefined) => ({ structuredContent: { scope_observation: { ...(selection ? { selection } : {}),
        members: [{ index_id: index, source_root_ids: [root], memberships: grants.map(project_id => ({ project_id })) }] }, results: [] } });
    for (const [label, selection] of [
        ['another owner', { ...stamp, owner: 'window' }],
        ['another scope identity', { ...stamp, scope_identity: 'f'.repeat(64) }],
        ['another catalog revision', { ...stamp, catalog_revision: 2 }],
        ['no stamp', undefined],
    ] as const) {
        assert.deepEqual(bindOpenScoring(reply([[A, body(A, [S1])], [B, stamped(B, [], selection)], [C, body(C, [S1])]]), mixed),
            withheld('selection_differs'), 'unranked member B with ' + label);
    }
    // Top-level selection differences.
    assert.deepEqual(bindOpenScoring(reply([[A, body(A, [S1])], [B, body(B, [])]]), mixed), withheld('selection_differs'), 'subset');
    assert.deepEqual(bindOpenScoring(reply([[A, body(A, [S1])], [B, body(B, [])], [C, body(C, [S1])], ['idx_' + 'e'.repeat(32), body('idx_' + 'e'.repeat(32), [S1])]]), mixed), withheld('selection_differs'), 'superset');
    assert.deepEqual(bindOpenScoring(reply([[A, body(A, [S1])], [B, body(B, [])], [C, body(C, [S1])]], undefined, [S2]), mixed), withheld('selection_differs'), 'another set');
    assert.deepEqual(bindOpenScoring(reply([[A, body(A, [S1])], [B, body(B, [])], [C, body(C, [S1])]], undefined, [S1, S2]), mixed), withheld('selection_differs'), 'wider Projects');
});
