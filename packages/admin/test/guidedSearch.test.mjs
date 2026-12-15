// SPDX-License-Identifier: Apache-2.0
// Shared production scope verification and complete evidence export.
import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';
const root = fileURLToPath(new URL('../', import.meta.url));
const bundle = await build({ absWorkingDir: root, stdin: { resolveDir: root,
  contents: "export { returnedSearchScopeMatches, searchBody } from './src/SearchScreen'; export { completeEvidenceMarkdown } from './src/evidenceExports';",
}, bundle: true, write: false, format: 'esm', platform: 'node', jsx: 'automatic', jsxImportSource: 'preact' });
const { returnedSearchScopeMatches, searchBody, completeEvidenceMarkdown } = await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].contents).toString('base64')}`);
const index='idx_'+'23'.repeat(16),other='idx_'+'24'.repeat(16),project='prj_'+'34'.repeat(16),second='prj_'+'35'.repeat(16);
const observation=(digest='56'.repeat(32),ids=[index])=>({selection:{owner:'admin',scope_identity:digest,catalog_revision:7},members:ids.map(index_id=>({index_id}))});
const binding={scopeIdentity:'56'.repeat(32),catalogRevision:7,indexIds:[index],projectIds:[project]};



test('native admin source identity differs from combined authority and binds every exact roster',()=>{
 const digest='56'.repeat(32),aggregate='78'.repeat(32),native={schema:'airk.combined-read/1',selection:{selection:{owner:'admin',scope_identity:digest,catalog_revision:7},project_ids:[project],index_ids:[index]},publication_vector:{authority:aggregate,members:[{index_id:index}]},members:[{index_id:index,outcome:'complete',is_error:false,result:{scope_observation:observation()}}]};
 assert.equal(returnedSearchScopeMatches({scope_observation:observation()},binding),true);
 assert.equal(returnedSearchScopeMatches(native,binding),true);assert.equal(returnedSearchScopeMatches(native,binding,true),true);
 for(const mutate of [value=>value.selection.selection.owner='window',value=>value.selection.selection.scope_identity='99'.repeat(32),value=>value.selection.selection.catalog_revision=8,value=>value.selection.index_ids=[other],value=>value.selection.project_ids=[second],value=>value.members.push(value.members[0]),value=>value.publication_vector.members=[],value=>value.members[0].result.scope_observation.selection.scope_identity='99'.repeat(32)]){const crossed=structuredClone(native);mutate(crossed);assert.equal(returnedSearchScopeMatches(crossed,binding),false);}
 assert.equal(returnedSearchScopeMatches({schema:'airk.combined-read/1',publication_vector:{authority:digest}},binding),false);
 assert.equal(returnedSearchScopeMatches({evidence:{scope_observation:observation()}},binding),false);
 const compressed=structuredClone(native);compressed.members[0].result={$airk_shared_native_header_fields:{id:'ab'.repeat(32),values:[]}};
 assert.equal(returnedSearchScopeMatches(compressed,binding),true);assert.equal(returnedSearchScopeMatches(compressed,binding,true),false);
});

test('the browser scope reader preserves unrecognized fields in a complete native result', () => {
  const raw = { scope_observation: observation(), future: { complete: ['unknown native field'] } };
  const text = { type: 'text', text: JSON.stringify(raw) };
  assert.deepEqual(searchBody({ status: 'tool_result', result: { structuredContent: raw, content: [text] } }), raw);
  assert.deepEqual(searchBody({ status: 'tool_result', result: { content: [text] } }), raw);
});
