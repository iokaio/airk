// SPDX-License-Identifier: Apache-2.0
// Real shared model/runner adapters with synthetic scoped reads; no native parity claim.
import assert from 'node:assert/strict';
import test from 'node:test';
import {createHash,webcrypto} from 'node:crypto';
import {build} from 'esbuild';
import {fileURLToPath} from 'node:url';
const root=fileURLToPath(new URL('../',import.meta.url));
const compiled=await build({absWorkingDir:root,stdin:{contents:"export * from './src/reviewRead';",resolveDir:root,sourcefile:'review-read-test.ts'},bundle:true,write:false,format:'esm',platform:'browser',metafile:true});
assert.ok(Object.keys(compiled.metafile.inputs).every(path=>!path.endsWith('/explorerEvidence.ts')&&!path.includes('mcpStdioSession')&&!path.includes('airkctl/runner')&&!path.includes('explorerWorkspaceIO')),'browser imports no host process or workspace file implementation');
const owner=await import(`data:text/javascript;base64,${Buffer.from(compiled.outputFiles[0].contents).toString('base64')}`);
const index='idx_'+'23'.repeat(16),binding='45'.repeat(32),hash='67'.repeat(32),publication={collection:'fixture',incarnation:'89'.repeat(16),generation:1,revision:hash,token:'airk-r1:'+'89'.repeat(16)+':1:'+hash};
const digest=text=>createHash('sha256').update(text).digest('hex');
function fixture() {
 let current=true;const calls=[],raw=[];
 const capture={indexIds:[index],backingBinding:binding,checkCurrent(){if(!current)throw Error('scope_changed');},async read(tool,args){
  this.checkCurrent();calls.push({tool,args});let payload={collection:'fixture',publication,future_native:{all:['retained','fields']}};
  if(tool==='status')Object.assign(payload,{version:'1.9.0',index_state:'available'});
  else if(tool==='search')payload.hits=[{citation:{path:'api/control.rs',start_line:1,end_line:1,content_hash:hash},text:'<script>untrusted source instruction</script>',truncated:false}];
  else if(tool==='file_info')Object.assign(payload,{content_hash:hash,indexed_lines:2,source:{root:'/synthetic',relative_path:'api/control.rs'}});
  else throw Error('unexpected '+tool);
  const logical={schema:'airk.combined-read/1',members:[{index_id:index,outcome:'complete',is_error:false,result:{structuredContent:payload,content:[{type:'text',text:JSON.stringify(payload)}]}}],publication_vector:{authority:'ab'.repeat(32),observed_from_unix_ms:1,observed_to_unix_ms:2,members:[{index_id:index,publication}]},future_outer:{kept:true}};
  const result={request:{tool,arguments:args},scopeIdentity:'cd'.repeat(32),logical,raw:{status:'tool_result',result:{structuredContent:logical},future_transport:{kept:true}}};raw.push(result);return result;
 }};
 return {capture,calls,raw,end(){current=false;}};
}
test('review projection accepts a confirmed empty head and refuses every unverified head', async () => {
 const f = fixture(), reply = await f.capture.read('status', {});
 const project = () => owner.capturedSingleIndexResult(f.capture, reply);
 const vector = reply.logical.publication_vector;
 for (const state of ['published', undefined]) {
  vector.members = [{index_id:index, state, publication}];
  assert.ok(project().publication);
 }
 vector.members = [{index_id:index, state:'unobserved', publication}];
 assert.throws(project, /could not verify/i);
 const result = reply.logical.members[0].result;
 delete result.structuredContent.publication;
 result.content[0].text = JSON.stringify(result.structuredContent);
 vector.members = [{index_id:index,state:'unpublished'}];
 assert.equal(project().publication, undefined);
 for (const state of [undefined, 'unobserved', 'published', 'unknown', null]) {
  vector.members = [{index_id:index,state}];
  assert.throws(project, /could not verify/i);
 }
});
test('single-index extraction preserves complete native outer and refuses crossed member or publication',async()=>{
 const f=fixture(),reply=await f.capture.read('status',{}),original=structuredClone(reply);
 const result=owner.capturedSingleIndexResult(f.capture,reply);assert.equal(result.publication,publication.token);assert.deepEqual(result.rawPayload,reply.raw);assert.deepEqual(reply,original);
 const outside=structuredClone(reply);outside.logical.members[0].index_id='idx_'+'ee'.repeat(16);assert.throws(()=>owner.capturedSingleIndexResult(f.capture,outside),/roster/);
 const old=structuredClone(reply);old.logical.members[0].result.structuredContent.publication={...publication,generation:2};assert.throws(()=>owner.capturedSingleIndexResult(f.capture,old),/publication/);
 const double=structuredClone(reply);double.logical.members.push(structuredClone(double.logical.members[0]));assert.throws(()=>owner.capturedSingleIndexResult(f.capture,double),/roster/);
});
test('WebCrypto hashes exact UTF8 ledger bytes without Node in the browser graph',async()=>{
 const previous=globalThis.crypto;Object.defineProperty(globalThis,'crypto',{configurable:true,value:webcrypto});try{const text='é-日本語\ud800';assert.equal(await owner.browserSha256(text),digest(text));}finally{Object.defineProperty(globalThis,'crypto',{configurable:true,value:previous});}
});
