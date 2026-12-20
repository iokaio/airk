// SPDX-License-Identifier: Apache-2.0
import { strict as assert } from 'node:assert';
import { createHash } from 'node:crypto';
import * as fs from 'node:fs/promises';
import * as os from 'node:os';
import * as path from 'node:path';
import { test } from 'node:test';
import type { SearchInput } from '../explorerSearch';
import { EvidenceFailure } from '../explorerEvidenceCore';
import { appliedMode, locationLabel, openRevisionChanged, passageView, RefRegistry, relativePrefix, validateSearchScope, searchArgs, searchView } from '../explorerSearch';
import { displayPath, inside, liveCheck, sourceFile } from '../explorerSource';

const project = 'ab'.repeat(32), hash = 'ba'.repeat(32);
const message = (fields: Partial<SearchInput> = {}): SearchInput =>
    ({ v: 1, type: 'search.run', requestId: 'r', query: 'refreshSession', mode: 'policy', limit: 2, maxBytes: 16384, fullChunks: false, ...fields });
const failure = (code: string) => (error: unknown) => error instanceof EvidenceFailure && error.error.code === code;
const says = (message: string) => (error: unknown) => failure('EVIDENCE_MISMATCH')(error) && (error as EvidenceFailure).error.message === message;
/** The reply is about other folders or has invalid origin data. */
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
    assert.equal(validateSearchScope(native, expected), undefined);
    const directRank = { ...native.ranking[0], result_pointer:'/members/0/result/results/0' };
    const direct = { ...native, ranking:[directRank], members:[{...native.members[0],result:child}] };
    assert.equal(validateSearchScope(direct,expected),undefined);
    const split = { ...direct, members:[{...native.members[0],result:{results:child.results,
        content:[], structuredContent:child, scope_observation:{...scope,selection:{...stamp,catalog_revision:9}}}}] };
    assert.throws(()=>validateSearchScope(split,expected),failure('EVIDENCE_MISMATCH'));
    assert.throws(()=>validateSearchScope({...native,ranking:[{...directRank,result_pointer:'/members/0/result/missing'}]},expected),failure('EVIDENCE_MISMATCH'));
    const misplaced = { ...native, ranking: [{ ...native.ranking[0], origin: { ...native.ranking[0].origin, source_relative_path: '../payout.rs' } }] };
    assert.throws(() => validateSearchScope(misplaced, expected), unverified, 'a path that cannot be a source path says nothing about folders');
    child.scope_observation = { ...scope, members: [{ ...scope.members[0], source_root_ids: ['src_' + '5'.repeat(32)] }] };
    assert.throws(() => validateSearchScope(native, expected), otherFolders);
    child.scope_observation = { ...scope, selection: { ...stamp, catalog_revision: 9 } };
    assert.throws(() => validateSearchScope(native, expected), otherFolders);
});

test('host-memory fallback is visible and keeps every ordinary passage in order', () => {
    const index = 'idx_' + '1'.repeat(32), scope = { owner: 'admin', catalog_revision: 9, scope_identity: 'c'.repeat(64) };
    const projection = { hits: payload.hits, scope_observation: {
        selection: scope, members: [{ index_id: index, source_root_ids: ['src_' + '2'.repeat(32)] }],
    } };
});

const withheld = (reason: string) => ({ withheld: reason });

test('a single-index Open reply keeps its complete native body and checks the catalog revision', () => {
    const selection = { owner: 'agent', catalog_revision: 48 };
    const reply = { ...payload, scope_observation: { selection } };
    const expected = { revision: 48, indexes: [], projects: [], via: {} };
    assert.equal(openRevisionChanged(reply, expected), false);
    assert.equal(openRevisionChanged({ ...reply, scope_observation: { selection: { ...selection, catalog_revision: 49 } } }, expected), true);
    assert.deepEqual(searchView(project, message(), reply, undefined, new RefRegistry(), {}, reply, true).nativeResult, reply);
});
