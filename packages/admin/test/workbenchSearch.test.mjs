// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';
import { describe, indexes, namespace, project, query, respond, revision, scopeIdentity, workspace } from '../../ui/test/fixtures/workbenchSearch.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const compiled = await build({ absWorkingDir: root,
  stdin: { contents: "export {browserWorkbenchSearch, completeLines} from './src/workbenchSearch'; export {projectObservation} from './src/projectSpace'; export {searchResultOrder} from '../ui/src/workbench/search';", resolveDir: root },
  bundle: true, write: false, platform: 'node', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact' });
const { browserWorkbenchSearch, completeLines, projectObservation, searchResultOrder } = await import('data:text/javascript;base64,' + Buffer.from(compiled.outputFiles[0].contents).toString('base64'));
const unchanged = () => {};
const ok = (operation, result) => ({ kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', operation, ok: true, result } });

test('a scoped singleton uses the combined owner and keeps its complete I3 evidence', async () => {
  const reads = [];
  const port = browserWorkbenchSearch(projectObservation(describe([indexes[0]]), project), async (operation, request) => {
    assert.notEqual(operation, 'search.select_scope');
    return ok(operation, respond(operation, request));
  }, async (id, operation, request) => {
    assert.equal(id, project);
    const reply = ok(operation, respond(operation, request));
    reads.push({ request, reply });
    return reply;
  });
  const result = await port.search(query, unchanged);
  assert.equal(result.partial, false);
  assert.equal(result.citations[0].title, 'write_payout_row');
  const selection = { namespace, expected_catalog_revision: revision, index_ids: [indexes[0].id], project_ids: [project] };
  assert.deepEqual(reads.map(read => read.request.selection), [selection]);
  assert.deepEqual(reads.map(read => read.request.method.tools_call.arguments), [{
    query, limit: 32, max_bytes: 65536, detail: true,
    project_ids: [project], index_ids: [indexes[0].id], member_availability: 'report',
  }]);
  assert.deepEqual(result.native.map(packet => packet.response), reads.map(read => read.reply));
});

test('Workbench retains an I3 worker refusal and presents the original restart guidance', async () => {
  const error = { code: 'worker_start_exhausted',
    message: 'Review the project worker startup log, then use Restart project to retry.',
    retryable: false, query_submitted: false };
  const response = ok('search.call', { status: 'tool_result',
    result: { isError: true, structuredContent: { error }, content: [{ type: 'text', text: JSON.stringify({ error }) }] } });
  const port = browserWorkbenchSearch(projectObservation(describe([indexes[0]]), project),
    async (operation, request) => ok(operation, respond(operation, request)), async () => response);
  await assert.rejects(port.search(query, unchanged), failure => {
    assert.deepEqual(failure.cause, error);
    assert.deepEqual(failure.result.native.map(packet => packet.response), [response]);
    assert.deepEqual(failure.result.coverage[0].reasons,
      ['worker_start_exhausted — Review the project worker startup log, then use Restart project to retry.']);
    return true;
  });
});

test('Code search binds scores to their native locations and discloses ordinary fallback', async () => {
  const scope = { owner: 'admin', scope_identity: scopeIdentity, catalog_revision: revision };
  const metadata = { state: 'scored', scope, availability: 'verified', profile_sha256: '09'.repeat(32),
    ordinary_count: 2, eligible_count: 2, scored: [{ ordinary_rank: 2, score: 0.9 }, { ordinary_rank: 1, score: 0.6 }] };
  let annotation = metadata;
  const port = browserWorkbenchSearch(projectObservation(describe(), project),
    async (operation, request) => ok(operation, respond(operation, request)),
    async (_id, operation, request) => {
      const value = respond(operation, request), body = value.result.structuredContent;
      body.ranking = indexes.slice(0, 2).map((index, position) => {
        const member = body.members[position].result.structuredContent.scope_observation.members[0];
        member.source_root_ids = [index.rootId];
        member.memberships = [{ project_id: project }];
        return { index_id: index.id, result_pointer: '/members/' + position + '/result/structuredContent/results/0',
          origin: { index_id: index.id, project_ids: [project], source_root_id: index.rootId,
            source_relative_path: ['src/csv.rs', 'tests/payout.rs'][position], publication: index.publication } };
      });
      value.result._meta = { 'airk.workbench.search-scoring/1': annotation };
      return ok(operation, value);
    });
  const rated = await port.search(query, unchanged);
  assert.deepEqual(rated.scoring, metadata);
  assert.deepEqual(rated.scoredCodeIds.map(id => rated.citations.find(row => row.key === id)?.title),
    ['reads_v1_payout', 'write_payout_row']);
  assert.equal(rated.citations.length, 4, 'the two supporting locations remain in ordinary order');
  annotation = { state: 'ordinary', scope, reason: 'timed_out' };
  const fallback = await port.search(query, unchanged);
  assert.deepEqual(fallback.scoring, annotation);
  assert.deepEqual(fallback.citations, rated.citations);
  assert.equal(fallback.scoredCodeIds, undefined);
});

test('a definition and its use in the same lines are one Code result, and the other scores stay', async () => {
  const scope = { owner: 'admin', scope_identity: scopeIdentity, catalog_revision: revision };
  // The service scores four rows: the definition, its use, a row that the page cannot verify, and the other file.
  const scoring = { state: 'scored', scope, availability: 'verified', profile_sha256: '09'.repeat(32), ordinary_count: 4, eligible_count: 4,
    scored: [{ ordinary_rank: 2, score: 0.9 }, { ordinary_rank: 3, score: 0.8 }, { ordinary_rank: 4, score: 0.7 }, { ordinary_rank: 1, score: 0.4 }] };
  const port = browserWorkbenchSearch(projectObservation(describe(), project),
    async (operation, request) => ok(operation, respond(operation, request)),
    async (_id, operation, request) => {
      const value = respond(operation, request), body = value.result.structuredContent;
      const rows = body.members[1].result.structuredContent.results, locations = body.agent_evidence.members[1].locations;
      rows.push({ ...rows[0], kind: 'uses', signature: undefined }, { ...rows[0], kind: 'text' });
      rows[0].signature = 'fn reads_v1_payout()';
      locations.push({ ...locations[0], result_pointer: '/members/1/result/structuredContent/results/1' });
      indexes.slice(0, 2).forEach((index, position) => {
        const member = body.members[position].result.structuredContent.scope_observation.members[0];
        member.source_root_ids = [index.rootId];
        member.memberships = [{ project_id: project }];
      });
      body.ranking = [[0, 0], [1, 0], [1, 1], [1, 2]].map(([position, row]) => ({ index_id: indexes[position].id,
        result_pointer: '/members/' + position + '/result/structuredContent/results/' + row,
        origin: { index_id: indexes[position].id, project_ids: [project], source_root_id: indexes[position].rootId,
          source_relative_path: ['src/csv.rs', 'tests/payout.rs'][position], publication: indexes[position].publication } }));
      value.result._meta = { 'airk.workbench.search-scoring/1': scoring };
      return ok(operation, value);
    });
  const result = await port.search(query, unchanged);
  const payout = result.citations.filter(row => row.relative === 'tests/payout.rs');
  assert.deepEqual(payout.map(row => row.excerpt), ['fn reads_v1_payout()'], 'the definition is the row that stays');
  assert.deepEqual(result.scoredCodeIds.map(id => result.citations.find(row => row.key === id)?.relative),
    ['tests/payout.rs', undefined, undefined, 'src/csv.rs']);
  const { ordered, scores, canToggle } = searchResultOrder(result.citations, row => row.key, result.scoring, result.scoredCodeIds, false);
  assert.equal(canToggle, true);
  assert.deepEqual(ordered.slice(0, 2).map(row => [row.relative, scores.get(row.key).score]), [['tests/payout.rs', 0.9], ['src/csv.rs', 0.4]]);
});

test('an unrelated project reply cannot surface in the bookmark or dispatch a stale follow-up', async () => {
  let calls = [];
  const port = browserWorkbenchSearch(projectObservation(describe(), project), async (operation, request) => {
    calls.push(operation);
    return ok(operation, respond(operation, request));
  }, async (id, operation, request) => {
    assert.equal(id, project);
    calls.push(operation);
    const value = respond(operation, request);
    if (request.method.tools_call.tool === 'airk_find_code') {
      value.result.structuredContent.selection.project_ids = ['prj_' + 'fe'.repeat(16)];
    }
    return ok(operation, value);
  });
  const folders = await port.missingFolders(workspace, unchanged);
  assert.deepEqual(folders.missing.map(folder => folder.name), ['payments']);
  assert.equal(folders.partial, false);
  await assert.rejects(port.search(query, unchanged), ({ result }) => {
    assert.equal(result.citations.length, 0);
    assert.equal(result.native.length, 0);
    assert.ok(result.coverage.some(row => row.kind === 'Code' && row.state === 'unavailable'));
    return true;
  });

  calls = [];
  await assert.rejects(port.search(query, () => {
    if (calls.length) throw Error('View changed');
  }), /View changed/);
  assert.deepEqual(calls, ['catalog.page']);
});

test('an answer for other folders or one that cannot be confirmed is refused in plain words', async () => {
  let fault;
  const port = browserWorkbenchSearch(projectObservation(describe(), project), async (operation, request) => ok(operation, respond(operation, request)),
    async (id, operation, request) => ok(operation, passages(operation, request, body => {
      if (fault === 'folders') body.selection.project_ids = ['prj_' + 'fe'.repeat(16)];
      else body.ranking[0].origin.publication_ref = { member: 1 };
    })));
  for (const [kind, message] of [['folders', 'AIRK answered for other folders than the ones you searched. Search again.'],
    ['version', 'AIRK gave an answer that this page could not confirm. Try again.']]) {
    fault = kind;
    await assert.rejects(port.search(query, unchanged, undefined, 'passages'), { message });
  }
});

test('an explicit index sends only its project-bound selection and never widens on a missing choice', async () => {
  const requests = [];
  const port = browserWorkbenchSearch(projectObservation(describe(), project),
    async (operation, request) => ok(operation, respond(operation, request)),
    async (id, operation, request) => {
      assert.equal(id, project);
      requests.push(request);
      return ok(operation, respond(operation, request));
    });
  const selected = indexes[1].id;
  const result = await port.search(query, unchanged, selected);
  const selection = { namespace, expected_catalog_revision: revision, index_ids: [selected], project_ids: [project] };
  assert.deepEqual(result.selection, selection);
  assert.equal(requests.length, 1);
  for (const request of requests) {
    assert.deepEqual(request.selection, selection);
    assert.deepEqual(request.method.tools_call.arguments.index_ids, [selected]);
    assert.deepEqual(request.method.tools_call.arguments.project_ids, [project]);
  }
  await assert.rejects(port.search(query, unchanged, 'idx_' + 'fe'.repeat(16)), /no longer in this project/);
  assert.equal(requests.length, 1);
});

test('the browser evidence port retains the exact scoped document fact request and reply', async () => {
  const reads = [];
  const port = browserWorkbenchSearch(projectObservation(describe([indexes[0]]), project), async (operation, request) =>
    ok(operation, respond(operation, request)), async (id, operation, request) => {
    assert.equal(id, project);
    const response = ok(operation, respond(operation, request));
    reads.push({ operation: request.method.tools_call.tool, request, response });
    return response;
  });
  const capture = await port.captureEvidence(unchanged);
  const retained = [];
  const arguments_ = { kind: 'requirement', name: query, path_prefix: 'docs/', limit: 7, compact: false };
  const result = await capture.read({ tool: 'airk_document_facts', arguments: arguments_ }, unchanged, receipt => retained.push(receipt));
  assert.equal(reads.length, 1);
  assert.equal(reads[0].operation, 'airk_document_facts');
  assert.deepEqual(reads[0].request.method.tools_call.arguments, { ...arguments_, project_ids: [project],
    index_ids: [indexes[0].id], member_availability: 'report' });
  assert.deepEqual(result.observation, reads[0]);
  assert.deepEqual(retained, reads);
});

test('Passages keeps the native order and host-memory fallback inside the bookmarked root grant', async () => {
  const used = [];
  let crossedRoot = false, stale = false;
  const port = browserWorkbenchSearch(projectObservation(describe(), project),
    async (operation, request) => ok(operation, respond(operation, request)),
    async (id, operation, request) => {
      assert.equal(id, project);
      assert.equal(request.method.tools_call.tool, 'airk_search');
      const value = respond(operation, request);
      const body = value.result.structuredContent;
      body.ranking = indexes.slice(0, 2).map((index, position) => {
        const member = body.members[position].result.structuredContent;
        member.scope_observation.members[0].source_root_ids = [index.rootId];
        member.scope_observation.members[0].memberships = [{ project_id: project }];
        body.members[position].result.content = [{ type: 'text', text: JSON.stringify(member) }];
        return { index_id: index.id, result_pointer: '/members/' + position + '/result/structuredContent/hits/0',
          origin: { index_id: index.id, source_root_id: crossedRoot ? 'src_' + 'ed'.repeat(16) : index.rootId,
            project_ids: [project], source_relative_path: member.hits[0].citation.path, publication_ref: { member: position } } };
      });
      value.result._meta = { 'airk.workbench.search-scoring/1': {
        state: 'ordinary', reason: 'insufficient_host_memory', scope: body.selection.selection,
      } };
      used.push(request.selection);
      return ok(operation, value);
    });
  const visible = await port.search(query, unchanged, undefined, 'passages');
  assert.deepEqual(visible.citations.map(item => item.indexId), indexes.slice(0, 2).map(index => index.id));
  assert.equal(visible.scoring.reason, 'insufficient_host_memory');
  assert.deepEqual(used[0].project_ids, [project]);
  crossedRoot = true;
  await assert.rejects(port.search(query, unchanged, undefined, 'passages'),
    { message: 'The search reply does not match the folders that this window searches.' });
  crossedRoot = false;
  await assert.rejects(port.search(query, () => {
    if (used.length === 3) stale = true;
    if (stale) throw Error('Selection superseded');
  }, undefined, 'passages'), /Selection superseded/);
});


test('browser Workbench keeps four outline reads in flight and caps a 35-source reply at 32 reads', { timeout: 5000 }, async () => {
  const index = indexes[0];
  const files = Array.from({ length: 35 }, (_, offset) => 'docs/guide-' + (offset + 1) + '.md');
  const outlineRequests = [];
  const release = Promise.withResolvers();
  const firstBatch = Promise.withResolvers();
  const snapshots = [];
  let active = 0, peak = 0, completed = 0;
  const origin = file => ({ index_id: index.id, project_ids: [project], source_root_id: index.rootId,
    source_relative_path: file, publication_ref: { member: 0 } });
  const citation = file => ({ path: file, start_line: 8, end_line: 8, content_hash: '56'.repeat(32) });
  const port = browserWorkbenchSearch(projectObservation(describe([index]), project),
    async (operation, request) => ok(operation, respond(operation, request)),
    async (id, operation, request) => {
      assert.equal(id, project);
      assert.deepEqual(request.selection.index_ids, [index.id]);
      assert.deepEqual(request.selection.project_ids, [project]);
      const { tool, arguments: args } = request.method.tools_call;
      const reply = respond(operation, request);
      const data = reply.result.structuredContent;
      const member = data.members[0].result.structuredContent;
      member.scope_observation.members[0].source_root_ids = [index.rootId];
      member.scope_observation.members[0].memberships = [{ project_id: project }];
      if (tool === 'airk_search') {
        assert.equal(args.limit, 32);
        member.hits = files.map((file, i) => ({ text: 'Indexed passage ' + (i + 1), citation: citation(file) }));
        data.ranking = files.map((file, i) => ({ index_id: index.id, origin: origin(file),
          result_pointer: '/members/0/result/structuredContent/hits/' + i }));
      } else {
        assert.equal(tool, 'airk_outline');
        assert.equal(args.origin_publication, index.publication.token);
        outlineRequests.push(args.path);
        peak = Math.max(peak, ++active);
        if (active === 4) firstBatch.resolve();
        await release.promise;
        active--;
        completed++;
        member.facts = [{ kind: 'heading', name: 'Reviewed ' + args.path, citation: citation(args.path) }];
        data.ranking = [{ index_id: index.id, origin: origin(args.path), result_pointer: '/members/0/result/structuredContent/facts/0' }];
      }
      data.members[0].result.content = [{ type: 'text', text: JSON.stringify(member) }];
      reply.result.content = [{ type: 'text', text: JSON.stringify(data) }];
      return ok(operation, reply);
    });

  const search = port.search(query, unchanged, index.id, 'passages', undefined, snapshot => snapshots.push(snapshot));
  try {
    await Promise.race([firstBatch.promise, search]);
    assert.deepEqual(outlineRequests, files.slice(0, 4));
    assert.equal(completed, 0);
    assert.equal(snapshots[0].citations.length, 35);
    assert.equal(snapshots[0].citations[0].title, 'guide-1.md');
  } finally {
    release.resolve();
    await search;
  }
  const result = await search;
  assert.equal(peak, 4);
  assert.deepEqual(outlineRequests, files.slice(0, 32));
  assert.equal(result.titleReads.length, 32);
  assert.equal(result.citations.length, 35);
  assert.equal(result.citations[31].title, 'Reviewed docs/guide-32.md');
  assert.equal(result.citations[32].title, 'guide-33.md');
  assert.match(result.notices.join(' '), /Some sources were left with their original passage titles/);
});

test('the browser tree reads watch state only for selected indexes and validates each page', async () => {
  const space=projectObservation(describe(),project), identity='5a'.repeat(32);
  const [first,second]=indexes, requests=[];
  const row=(index,watch_state)=>({index_id:index.id,membership:{membership:{project_id:project,index_id:index.id}},watch_state});
  let fault;
  const port=browserWorkbenchSearch(space,async ()=>{throw Error('Unexpected unscoped read');},async (id,operation,request)=>{
    assert.equal(id,project);
    assert.deepEqual(request.selection.index_ids,[first.id,second.id]);
    assert.deepEqual(request.selection.project_ids,[project]);
    const {tool,arguments:args}=request.method.tools_call;
    assert.equal(tool,'airk_query_scope');
    assert.equal(args.include_watch,true);
    assert.equal(args.project_id,project);
    requests.push(args.cursor ?? null);
    const firstPage=!args.cursor;
    const body={schema:'airk.query-scope/1',view:'indexes',catalog_revision:revision,scope_identity:'98'.repeat(32),
      selection:{selection:{owner:'admin',catalog_revision:revision,scope_identity:identity},identity:'73'.repeat(32),
        project_ids:[project],index_ids:[first.id,second.id]},
      items:[firstPage?row(first,'paused'):row(fault==='index'?indexes[2]:second,'not_watching')],cursor:firstPage?'next':null,truncated:firstPage};
    if(fault==='selection')body.selection.project_ids=['prj_'+'fc'.repeat(16)];
    if(fault==='generation' && !firstPage)body.selection.identity='fc'.repeat(32);
    return ok(operation,{status:'tool_result',result:{structuredContent:body}});
  });
  assert.deepEqual(await port.treeWatch(unchanged),{[first.id]:'Watch paused',[second.id]:'Not watching'});
  assert.deepEqual(requests,[null,'next']);
  fault='index';
  await assert.rejects(port.treeWatch(unchanged),/answer about another folder/);
  fault='selection';
  await assert.rejects(port.treeWatch(unchanged),/folders of this project changed/);
  fault='generation';
  await assert.rejects(port.treeWatch(unchanged),/changed while they were checked/);
});

test('a file search keeps the index, root, path and issuing publication on the native request',async ()=>{
  const index=indexes[0],space=projectObservation(describe([index]),project),reads=[];
  const origin={index_id:index.id,source_root_id:index.rootId,source_relative_path:'src/csv.rs',project_ids:[project],publication:index.publication};
  const tree={label:'CSV writer',index:index.id,root:index.rootId,file:{path:'src/csv.rs',indexedPath:'src/csv.rs',origin}};
  const port=browserWorkbenchSearch(space,async (operation,request)=>ok(operation,respond(operation,request)),async (id,operation,request)=>{
    assert.equal(id,project);
    reads.push(request);
    return ok(operation,respond(operation,request));
  });
  await port.search('date',unchanged,index.id,'passages',tree);
  assert.equal(reads.length,1);
  assert.deepEqual(reads[0].selection.index_ids,[index.id]);
  const args=reads[0].method.tools_call.arguments;
  assert.equal(args.exact_path,'src/csv.rs');
  assert.equal(args.source_root_id,index.rootId);
  assert.equal(args.origin_publication,index.publication.token);
  await assert.rejects(port.search('date',unchanged,indexes[1].id,'passages',tree),/Select the tree item again/);
  const search = selection => port.search('date', unchanged, index.id, 'passages', selection);
  await assert.rejects(search({ ...tree, file: undefined, root: indexes[1].rootId }), /folder that you selected is unavailable/);
  for (const change of [{ index_id: indexes[1].id }, { source_root_id: indexes[1].rootId },
    { project_ids: [] }, { source_relative_path: 'another.rs' }]) {
    await assert.rejects(search({ ...tree, file: { ...tree.file, origin: { ...origin, ...change } } }), /does not belong/);
  }
  assert.equal(reads.length,1);
});


test('a line of a listed file requires the same file, root and publication as the listing', async ()=>{
  const index=indexes[0], space=projectObservation(describe([index]),project);
  const origin={index_id:index.id,source_root_id:index.rootId,source_relative_path:'src/csv.rs',project_ids:[project],publication:index.publication};
  const file={path:'src/csv.rs',indexedPath:'src/csv.rs',origin};
  let relative=file.path;
  const port=browserWorkbenchSearch(space,async ()=>{throw Error('Unexpected unscoped read');},async (id,operation,request)=>{
    assert.equal(id,project);
    assert.equal(request.method.tools_call.tool,'airk_read_file');
    assert.deepEqual(request.selection.index_ids,[index.id]);
    const args=request.method.tools_call.arguments;
    assert.equal(args.start_line,1);assert.equal(args.end_line,1);
    assert.equal(args.origin_publication,file.origin.publication.token);
    const reply=respond(operation,request);
    const packet=reply.result.structuredContent;
    packet.members[0].result.structuredContent.hits[0].text='Verified first line';
    packet.ranking=[{index_id:index.id,result_pointer:'/members/0/result/structuredContent/hits/0',
      origin:{index_id:index.id,project_ids:[project],source_relative_path:relative,source_root_id:index.rootId,publication_ref:{member:0}}}];
    return ok(operation,reply);
  });
  const noRead = browserWorkbenchSearch(space, async () => assert.fail('unexpected catalog read'),
    async () => assert.fail('unexpected citation read'));
  await assert.rejects(noRead.treeLines({ ...file, origin: { ...origin, project_ids: [project, 'prj_' + 'ab'.repeat(16)] } }, 1, 1, unchanged), /outside this project/);
  await assert.rejects(noRead.treeLines({ ...file, origin: { ...origin, source_root_id: indexes[1].rootId } }, 1, 1, unchanged), /outside this project/);
  const excerpt=await port.treeLines(file,1,1,unchanged);
  assert.equal(excerpt.text,'Verified first line');
  assert.deepEqual(excerpt.origin,origin);
  relative='other.rs';
  await assert.rejects(port.treeLines(file,1,1,unchanged),/did not match the listed file/);
  relative=file.path;
  const stale={...file,origin:{...origin,publication:indexes[1].publication}};
  file.origin=stale.origin;
  await assert.rejects(port.treeLines(file,1,1,unchanged),/did not match the listed file/);
});

test('lines keep their count whatever ends them, and a cut line waits for the next read', () => {
  assert.deepEqual(completeLines('one\ntwo\n', false), { lines: ['one', 'two'], cut: false });
  assert.deepEqual(completeLines('one\ntwo', false), { lines: ['one', 'two'], cut: false });
  assert.deepEqual(completeLines('one\n\n', false), { lines: ['one', ''], cut: false });
  assert.deepEqual(completeLines('one\r\ntwo\r\n', false), { lines: ['one', 'two'], cut: false });
  assert.deepEqual(completeLines('\n', false), { lines: [''], cut: false });
  assert.deepEqual(completeLines('one\ntw', true), { lines: ['one'], cut: false });
  assert.deepEqual(completeLines('one\n', true), { lines: ['one'], cut: false });
  assert.deepEqual(completeLines('on', true), { lines: ['on'], cut: true });
});

/** Passages of the first two indexes, with an origin that the project's grant accepts. */
function passages(operation, request, change = () => {}) {
  const value = respond(operation, request), body = value.result.structuredContent;
  body.ranking = request.selection.index_ids.map((id, position) => {
    const index = indexes.find(row => row.id === id), member = body.members[position].result.structuredContent;
    member.scope_observation.members[0].source_root_ids = [index.rootId];
    member.scope_observation.members[0].memberships = [{ project_id: project }];
    return { index_id: id, result_pointer: '/members/' + position + '/result/structuredContent/hits/0',
      origin: { index_id: id, source_root_id: index.rootId, project_ids: [project],
        source_relative_path: member.hits[0].citation.path, publication_ref: { member: position } } };
  });
  change(body);
  value.result.content = [{ type: 'text', text: JSON.stringify(body) }];
  return value;
}

/** A search of the project whose replies the test writes. Outline reads for titles are refused and leave the passages as they are. */
function searching(reply) {
  const sent = [];
  const port = browserWorkbenchSearch(projectObservation(describe(), project),
    async (operation, request) => ok(operation, respond(operation, request)),
    async (_id, operation, request) => {
      const { tool, arguments: args } = request.method.tools_call;
      if (tool === 'airk_outline') return { kind: 'transport', message: 'No outline in this test.' };
      sent.push({ tool, args, selection: request.selection });
      return ok(operation, reply(operation, request, sent.length));
    });
  return { port, sent };
}

test('the next page repeats the same question with the cursor and adds to the list', async () => {
  const { port, sent } = searching((operation, request, at) => passages(operation, request, body => {
    if (at === 1) Object.assign(body, { cursor: 'page-two', truncated: true });
    else for (const member of body.members) member.result.structuredContent.hits[0].citation.start_line = 89;
  }));
  const first = await port.search(query, unchanged, undefined, 'passages');
  assert.equal(first.citations.length, 2);
  assert.equal(first.rest, 'more');
  assert.deepEqual(first.notices.filter(note => note.startsWith('Truncated')), [], 'the status line says it');

  const second = await port.more(first, unchanged);
  const { cursor, ...question } = sent[1].args;
  assert.equal(cursor, 'page-two');
  assert.deepEqual(question, sent[0].args);
  assert.deepEqual(sent[1].selection, sent[0].selection);
  assert.deepEqual(second.citations.map(row => [row.indexName, row.range.start]),
    [['Exporter', 88], ['Importer', 88], ['Exporter', 89], ['Importer', 89]]);
  assert.equal(new Set(second.citations.map(row => row.key)).size, 4);
  assert.equal(second.rest, undefined);
  assert.equal(second.native.length, 2, 'the raw result keeps both replies');
  assert.equal(first.citations.length, 2, 'the list on screen does not change until the reply is used');
  await assert.rejects(port.more(second, unchanged), /no more results/i);
});

test('a refreshed project continues the list on view', async () => {
  const reply = (operation, request, at) => passages(operation, request, body => { if (at === 1) body.cursor = 'page-two'; });
  const before = searching(reply), after = searching((operation, request) => reply(operation, request, 2));
  const first = await before.port.search(query, unchanged, undefined, 'passages');
  const second = await after.port.more(first, unchanged);
  assert.deepEqual(after.sent.map(read => read.args.cursor), ['page-two']);
  assert.equal(second.citations.length, 4);
  assert.equal(second.rest, undefined);
});

test('Details adds up the pages of one folder and takes only from the last page whether more follows', async () => {
  const { port } = searching((operation, request, at) => passages(operation, request, body => {
    const packet = body.members[0].result.structuredContent;
    packet.total = 3;
    if (at < 3) { body.cursor = 'page-' + (at + 1); packet.cursor = 'member-' + at; }
    if (at === 1) packet.warnings = [{ message: 'One file could not be read.' }];
    if (at === 2) packet.stop = { reason: 'deadline' };
    packet.freshness = { live_source_verified: at !== 2 };
  }));
  const summary = result => result.coverage.find(row => row.name === 'Exporter').summary;
  const first = await port.search(query, unchanged, undefined, 'passages');
  assert.equal(summary(first), 'Exporter · Indexed version 1 · Up to date · Searched · Showing 1 of 3 passages · More passages available'
    + ' · Text not checked · 1 warning · One file could not be read.');
  const second = await port.more(first, unchanged);
  assert.equal(summary(second), 'Exporter · Indexed version 1 · Couldn’t confirm whether the index is up to date · Partly searched (time limit reached)'
    + ' · Showing 2 of 3 passages · More passages available · Text not checked · 1 warning · One file could not be read.');
  const third = await port.more(second, unchanged);
  assert.equal(summary(third), 'Exporter · Indexed version 1 · Couldn’t confirm whether the index is up to date · Partly searched (time limit reached)'
    + ' · Text not checked · 1 warning · One file could not be read.');
  assert.equal(summary(first).includes('Showing 1 of 3'), true, 'the earlier list does not change');
});

test('a later page that fails leaves the list, and the same page can be asked for again', async () => {
  let fail = true;
  const { port, sent } = searching((operation, request, at) => {
    if (at === 2 && fail) return { status: 'tool_result', result: { isError: true, structuredContent: {
      error: { code: 'deadline', message: 'The search reached its time limit.' } }, content: [] } };
    return passages(operation, request, body => { if (at === 1) body.cursor = 'page-two'; });
  });
  const first = await port.search(query, unchanged, undefined, 'passages');
  await assert.rejects(port.more(first, unchanged));
  assert.equal(first.rest, 'more');
  fail = false;
  const second = await port.more(first, unchanged);
  assert.deepEqual(sent.map(read => read.args.cursor), [undefined, 'page-two', 'page-two']);
  assert.equal(second.citations.length, 4);
});

test('a passage that comes again on the next page keeps its own row', async () => {
  const { port } = searching((operation, request, at) => passages(operation, request, body => { if (at === 1) body.cursor = 'page-two'; }));
  const first = await port.search(query, unchanged, undefined, 'passages');
  const second = await port.more(first, unchanged);
  assert.equal(second.citations.length, 4);
  assert.equal(new Set(second.citations.map(row => row.key)).size, 4);
});

test('a search that never reached the service says so', async () => {
  const port = browserWorkbenchSearch(projectObservation(describe(), project),
    async (operation, request) => ok(operation, respond(operation, request)),
    async () => ({ kind: 'transport', status: null, message: 'No reply.' }));
  for (const kind of ['code', 'documents', 'passages']) {
    await assert.rejects(port.search(query, unchanged, undefined, kind), error => {
      assert.equal(error.cause.transport, true, kind);
      return true;
    });
  }
});

test('results that stop without a next page are cut short, and say so', async () => {
  const { port } = searching((operation, request) => passages(operation, request, body => {
    body.truncated = true;
    const [member] = body.members;
    member.result.structuredContent.truncated = true;
    member.allocation = { limit: 1, max_bytes: 65536 };
  }));
  const result = await port.search(query, unchanged, undefined, 'passages');
  assert.deepEqual([result.rest, result.cut], ['cut', ['count_limit']]);
  await assert.rejects(port.more(result, unchanged), /no more results/i);
});

test('a search that no index could run fails with the reason, and keeps the reply for Details', async () => {
  for (const kind of ['code', 'documents', 'passages']) {
    const { port } = searching(() => ({ status: 'tool_result', result: { isError: true, structuredContent: {
      error: { code: 'worker_start_exhausted', message: 'Read the startup log, then restart the project.' } }, content: [] } }));
    await assert.rejects(port.search(query, unchanged, undefined, kind), error => {
      assert.equal(error.cause.code, 'worker_start_exhausted', kind);
      assert.equal(error.cause.message, 'Read the startup log, then restart the project.', kind);
      assert.equal(error.result.native.length, 1, kind);
      return true;
    });
  }
  // Each index answered for itself, and each one failed.
  const each = searching((operation, request) => passages(operation, request, body => {
    body.ranking = [];
    for (const member of body.members) Object.assign(member, { outcome: 'failed', is_error: true,
      result: { structuredContent: { error: { code: 'root_unavailable', message: 'The folder could not be read.' } } } });
  }));
  await assert.rejects(each.port.search(query, unchanged, undefined, 'passages'), error => {
    assert.equal(error.cause.code, 'root_unavailable');
    assert.deepEqual(error.result.coverage.map(row => [row.name, row.state]), [['Exporter', 'unavailable'], ['Importer', 'unavailable']]);
    return true;
  });
});

test('a passage that cannot be attached says why', async () => {
  let change = () => {};
  const { port } = searching((operation, request) => request.method.tools_call.tool === 'airk_search'
    ? passages(operation, request) : (() => { const value = respond(operation, request); change(value.result.structuredContent); return value; })());
  const result = await port.search(query, unchanged, undefined, 'passages');
  const [hit] = result.citations;
  const whole = await port.open(result, hit, unchanged);
  assert.equal(whole.refused, undefined);
  assert.equal(whole.origin.index_id, indexes[0].id);

  change = body => { body.members[0].result.structuredContent.hits[0].truncated = true; };
  const long = await port.open(result, hit, unchanged);
  assert.ok(long.content.text, 'the passage can still be read');
  assert.equal(long.origin, undefined);
  assert.equal(long.refused, 'This passage is too long to add whole. Open the file and choose fewer lines.');

  change = body => { body.publication_vector.members[0].publication.collection = ''; };
  const unknown = await port.open(result, hit, unchanged);
  assert.equal(unknown.refused, 'AIRK could not confirm where this passage came from, so it cannot be added.');
});
