// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

const {build}=createRequire(new URL('../../admin/package.json',import.meta.url))('esbuild');
const output=await build({entryPoints:[fileURLToPath(new URL('../src/workbench/caseReview.ts',import.meta.url))],
  platform:'node',bundle:true,format:'esm',write:false});
const {reviewedCase,caseReviewComponents}=await import('data:text/javascript;base64,'+Buffer.from(output.outputFiles[0].contents).toString('base64'));
const sha=s=>createHash('sha256').update(s).digest('hex');
const source={index_id:'index',source_root_id:'root',source_relative_path:'case.json',publication:'selected',content_sha256:null,lines:null};
const witness={build:{source_root_id:'root',artifact_sha256:sha('prior build'),relative_path:'writer',declared_revision:'label'},
  fixture:{...source,publication:'previous'},output:{locator:'private/output.docx'}};
const inputs={present:'Lumière',absent:'Cut',build:sha('selected executable'),fixture:sha('selected fixture')};

test('independently reviewed inputs carry the build, witnessed publication and literal byte identities',async()=>{
  const selection=await reviewedCase('project',witness,source,inputs);
  assert.deepEqual(selection,{project_id:'project',build:{...witness.build,artifact_sha256:inputs.build},
    fixture:{...source,publication:'previous',content_sha256:inputs.fixture},format:'manuscript_docx',assertions:[
      {expect:'present',literal_sha256:sha('Lumière')},{expect:'absent',literal_sha256:sha('Cut')}]});
  for(const invalid of [{present:'a'.repeat(129)},{present:'A\nB'},{absent:'Lumière'},{build:'abc'}]){
    await assert.rejects(reviewedCase('project',witness,source,{...inputs,...invalid}));
  }
});

test('the receipt presents literal text only for the corresponding qualified native check',async()=>{
  const selection=await reviewedCase('project',witness,source,inputs);
  const assertions=selection.assertions.map((check,i)=>({...check,check_id:String(i),outcome:'passed'}));
  const h=(tag,props,...children)=>({tag,props,children});
  const {Observations}=caseReviewComponents(h);
  const render=checks=>JSON.stringify(Observations({...witness,assertions:checks},{selection,inputs}));
  assert.ok(render(assertions).includes('Lumière'));
  assert.ok(!render([{...assertions[0],literal_sha256:sha('foreign')}]).includes('Lumière'));
  assert.ok(render([{...assertions[1],outcome:'failed'}]).includes('Failed'));
});
